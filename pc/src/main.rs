#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, RichText, Shape, TextureHandle, TextureOptions, Vec2};
use webcam_iphone::protocol::Control;
use webcam_iphone::stream::{Status, Stream};
use webcam_iphone::usbmux;

fn main() -> eframe::Result {
    // Solo para pruebas: apunta a un usbmuxd simulado.
    let address = std::env::var("USBMUXD_SOCKET_ADDRESS")
        .ok()
        .and_then(|address| address.parse().ok())
        .unwrap_or_else(usbmux::default_address);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 600.0])
            .with_min_inner_size([480.0, 320.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Webcam iPhone",
        options,
        Box::new(move |creation| {
            creation.egui_ctx.set_theme(egui::Theme::Dark);
            let context = creation.egui_ctx.clone();
            let stream = Stream::start(address, move || context.request_repaint());
            Ok(Box::new(App::new(stream)))
        }),
    )
}

struct App {
    stream: Stream,
    texture: Option<TextureHandle>,
    quarter_turns: usize,
    mirrored: bool,
    fps: u64,
    fps_since: Instant,
    fps_base: u64,
}

impl App {
    fn new(stream: Stream) -> Self {
        Self {
            stream,
            texture: None,
            quarter_turns: 0,
            mirrored: false,
            fps: 0,
            fps_since: Instant::now(),
            fps_base: 0,
        }
    }

    fn update_texture(&mut self, context: &egui::Context) {
        let Some(frame) = self.stream.take_frame() else { return };
        let image = egui::ColorImage::from_rgba_unmultiplied([frame.width, frame.height], &frame.rgba);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => self.texture = Some(context.load_texture("video", image, TextureOptions::LINEAR)),
        }
    }

    fn update_fps(&mut self) {
        let elapsed = self.fps_since.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let received = self.stream.received();
            self.fps = ((received - self.fps_base) as f64 / elapsed.as_secs_f64()).round() as u64;
            self.fps_base = received;
            self.fps_since = Instant::now();
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, status: &Status) {
        ui.horizontal_wrapped(|ui| {
            let (color, text) = match status {
                Status::Connected { name } => (Color32::from_rgb(80, 200, 120), name.clone()),
                _ => (Color32::from_rgb(240, 160, 60), "Sin conexión".to_owned()),
            };
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
            ui.label(text);

            if let Some(state) = self.stream.state() {
                ui.separator();
                let front = state.camera == "front";
                if ui.button(if front { "Usar cámara trasera" } else { "Usar cámara frontal" }).clicked() {
                    let camera = if front { "back" } else { "front" };
                    self.stream.send(Control { camera: Some(camera.into()), ..Control::default() });
                }
                for height in [720, 1080] {
                    if ui.selectable_label(state.height == height, format!("{height}p")).clicked() {
                        self.stream.send(Control { height: Some(height), ..Control::default() });
                    }
                }
                let torch = ui.add_enabled(!front, egui::Button::selectable(state.torch, "Linterna"));
                if torch.clicked() {
                    self.stream.send(Control { torch: Some(!state.torch), ..Control::default() });
                }
            }

            ui.separator();
            if ui.button("Girar").clicked() {
                self.quarter_turns = (self.quarter_turns + 1) % 4;
            }
            ui.toggle_value(&mut self.mirrored, "Espejo");

            if let Some(texture) = &self.texture {
                ui.separator();
                let [width, height] = texture.resolution();
                ui.weak(format!("{width}×{height} · {} fps", self.fps));
            }
        });
    }

    fn paint_video(&self, ui: &egui::Ui, area: Rect, texture: &TextureHandle) {
        let mut size = texture.resolution_vec2();
        if self.quarter_turns % 2 == 1 {
            size = Vec2::new(size.y, size.x);
        }
        let scale = (area.width() / size.x).min(area.height() / size.y);
        let target = Rect::from_center_size(area.center(), size * scale);

        // Esquinas en sentido horario; girar la imagen es desplazar esta lista.
        let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let mut corners = [target.left_top(), target.right_top(), target.right_bottom(), target.left_bottom()];
        if self.mirrored {
            corners.swap(0, 1);
            corners.swap(2, 3);
        }
        let mut mesh = Mesh::with_texture(texture.id());
        for (index, pos) in corners.into_iter().enumerate() {
            let (u, v) = uv[(index + 4 - self.quarter_turns) % 4];
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: Pos2::new(u, v), color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(Shape::mesh(mesh));
    }
}

fn help_text(status: &Status, camera_allowed: bool) -> (&'static str, String) {
    match status {
        Status::Searching => ("Buscando el iPhone…", String::new()),
        Status::NoAppleService => (
            "Falta el servicio USB de Apple",
            "Instala \"Dispositivos Apple\" o iTunes desde Microsoft Store y ábrelo una vez.".into(),
        ),
        Status::NoPhone => (
            "Conecta el iPhone con el cable USB",
            "Si el iPhone pregunta si confías en esta computadora, toca Confiar.".into(),
        ),
        Status::AppNotOpen => ("Abre la app Webcam en el iPhone", "Debe quedarse abierta en pantalla.".into()),
        Status::WrongVersion => (
            "La app del iPhone es de otra versión",
            "Instala la misma versión en el iPhone y en la PC.".into(),
        ),
        Status::Failed(reason) => ("Se cortó la conexión, reintentando…", reason.clone()),
        Status::Connected { .. } if !camera_allowed => (
            "La app no tiene permiso para usar la cámara",
            "En el iPhone: Ajustes, Webcam, y activa Cámara.".into(),
        ),
        Status::Connected { .. } => ("Esperando el video…", String::new()),
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let status = self.stream.status();
        if matches!(status, Status::Connected { .. }) {
            self.update_texture(ui.ctx());
        } else {
            self.texture = None;
        }
        self.update_fps();
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        egui::Panel::bottom("controles").show(ui, |ui| {
            ui.add_space(4.0);
            self.controls(ui, &status);
            ui.add_space(4.0);
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
            let area = ui.max_rect();
            if let Some(texture) = &self.texture {
                self.paint_video(ui, area, texture);
                return;
            }
            let camera_allowed = self.stream.state().is_none_or(|state| state.running);
            let (title, detail) = help_text(&status, camera_allowed);
            ui.vertical_centered(|ui| {
                ui.add_space(area.height() * 0.4);
                ui.label(RichText::new(title).size(24.0).color(Color32::WHITE));
                ui.add_space(8.0);
                ui.label(RichText::new(detail).size(15.0));
            });
        });
    }
}
