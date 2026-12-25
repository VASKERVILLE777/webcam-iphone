//! Hilo que busca el iPhone, se conecta, recibe el video y lo descomprime.
//! Si algo falla, vuelve a intentarlo solo.

use std::io::{self, BufReader};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::protocol::{self, Control, Message, State};
use crate::usbmux;
use crate::video::{Damaged, Frame, VideoDecoder};

const RETRY_DELAY: Duration = Duration::from_secs(1);
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Searching,
    /// Falta el servicio USB de Apple.
    NoAppleService,
    /// No hay ningún iPhone conectado por cable.
    NoPhone,
    /// Hay un iPhone, pero la app no está abierta.
    AppNotOpen,
    /// La app y este programa son de versiones que no se entienden.
    WrongVersion,
    Failed(String),
    Connected { name: String },
}

struct Shared {
    status: Status,
    state: Option<State>,
    frame: Option<Frame>,
    received: u64,
    writer: Option<TcpStream>,
}

/// Acceso al video desde la ventana. Más adelante lo usará también la cámara virtual.
#[derive(Clone)]
pub struct Stream {
    shared: Arc<Mutex<Shared>>,
}

impl Stream {
    /// `on_change` se llama desde el hilo de video cuando hay algo nuevo.
    pub fn start(address: SocketAddr, on_change: impl Fn() + Send + 'static) -> Self {
        let stream = Self {
            shared: Arc::new(Mutex::new(Shared {
                status: Status::Searching,
                state: None,
                frame: None,
                received: 0,
                writer: None,
            })),
        };
        let worker = stream.clone();
        thread::spawn(move || {
            loop {
                let status = worker.run_once(address, &on_change);
                {
                    let mut shared = worker.lock();
                    shared.status = status;
                    shared.state = None;
                    shared.frame = None;
                    shared.writer = None;
                }
                on_change();
                thread::sleep(RETRY_DELAY);
            }
        });
        stream
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn state(&self) -> Option<State> {
        self.lock().state.clone()
    }

    /// La imagen más reciente, si hay una nueva desde la última llamada.
    pub fn take_frame(&self) -> Option<Frame> {
        self.lock().frame.take()
    }

    /// Imágenes recibidas desde que se abrió el programa.
    pub fn received(&self) -> u64 {
        self.lock().received
    }

    pub fn send(&self, control: Control) {
        let writer = self.lock().writer.as_ref().and_then(|socket| socket.try_clone().ok());
        if let Some(mut socket) = writer {
            // Si falla, el hilo de lectura detecta el corte y reconecta.
            let _ = protocol::write(&mut socket, &Message::Control(control));
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Una conexión completa. Devuelve el motivo por el que terminó.
    fn run_once(&self, address: SocketAddr, on_change: &impl Fn()) -> Status {
        let devices = match usbmux::usb_devices(address) {
            Ok(devices) => devices,
            Err(error) => return describe(error),
        };
        let mut result = Status::NoPhone;
        for device in devices {
            match usbmux::connect(address, device, protocol::PORT) {
                Ok(socket) => {
                    return self.receive(socket, on_change).unwrap_or_else(|error| match error.kind() {
                        io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted => Status::Searching,
                        _ => Status::Failed(error.to_string()),
                    });
                }
                Err(error) => result = describe(error),
            }
        }
        result
    }

    fn receive(&self, socket: TcpStream, on_change: &impl Fn()) -> io::Result<Status> {
        socket.set_read_timeout(Some(HELLO_TIMEOUT))?;
        let writer = socket.try_clone()?;
        let mut reader = BufReader::with_capacity(256 * 1024, socket);

        let name = match protocol::read(&mut reader)? {
            Message::Hello(hello) if hello.app == protocol::APP_ID && hello.proto == protocol::VERSION => hello.name,
            _ => return Ok(Status::WrongVersion),
        };
        // La app puede no enviar nada un rato, por ejemplo sin permiso de cámara.
        reader.get_ref().set_read_timeout(None)?;
        {
            let mut shared = self.lock();
            shared.status = Status::Connected { name };
            shared.writer = Some(writer);
        }
        on_change();

        let mut decoder = VideoDecoder::new().map_err(io::Error::other)?;
        loop {
            match protocol::read(&mut reader)? {
                Message::Video { keyframe, h264, .. } => match decoder.decode(keyframe, &h264) {
                    Ok(Some(frame)) => {
                        let mut shared = self.lock();
                        shared.frame = Some(frame);
                        shared.received += 1;
                    }
                    Ok(None) => continue,
                    Err(Damaged) => {
                        self.send(Control { keyframe: Some(true), ..Control::default() });
                        continue;
                    }
                },
                Message::State(state) => self.lock().state = Some(state),
                _ => continue,
            }
            on_change();
        }
    }
}

fn describe(error: usbmux::Error) -> Status {
    match error {
        usbmux::Error::ServiceUnavailable => Status::NoAppleService,
        usbmux::Error::ConnectionRefused => Status::AppNotOpen,
        // Código 2: el iPhone se desconectó entre la búsqueda y la conexión.
        usbmux::Error::Rejected(2) => Status::NoPhone,
        usbmux::Error::Rejected(code) => Status::Failed(format!("código {code} del servicio USB")),
        usbmux::Error::Io(error) => Status::Failed(error.to_string()),
    }
}
