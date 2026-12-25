//! Descompresión de H.264 y conversión a color de pantalla.

use openh264::decoder::Decoder;
use openh264::formats::YUVSource;

/// Una imagen lista para mostrar, en RGBA.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub struct VideoDecoder {
    decoder: Decoder,
    waiting_for_keyframe: bool,
}

/// El video llegó dañado; hace falta un fotograma clave para seguir.
#[derive(Debug)]
pub struct Damaged;

impl VideoDecoder {
    pub fn new() -> Result<Self, openh264::Error> {
        Ok(Self { decoder: Decoder::new()?, waiting_for_keyframe: true })
    }

    /// Tras un error, los fotogramas se ignoran (`None`) hasta el siguiente
    /// fotograma clave, para no mostrar una imagen rota.
    pub fn decode(&mut self, keyframe: bool, h264: &[u8]) -> Result<Option<Frame>, Damaged> {
        if self.waiting_for_keyframe {
            if !keyframe {
                return Ok(None);
            }
            self.decoder = Decoder::new().map_err(|_| Damaged)?;
        }
        // Sin fotogramas B, cada paquete da una imagen; si no la da, está dañado.
        let frame = self.decoder.decode(h264).ok().flatten().map(|picture| to_rgba(&picture));
        self.waiting_for_keyframe = frame.is_none();
        frame.map(Some).ok_or(Damaged)
    }
}

/// Convierte YUV 4:2:0 a RGBA con la matriz BT.709 de rango limitado, que es
/// la que usa la app del iPhone. Los coeficientes están multiplicados por 2^13.
fn to_rgba(picture: &impl YUVSource) -> Frame {
    const LUMA: i32 = 9539;
    const V_TO_R: i32 = 14688;
    const U_TO_G: i32 = -1747;
    const V_TO_G: i32 = -4366;
    const U_TO_B: i32 = 17307;
    const SHIFT: i32 = 13;
    const ROUND: i32 = 1 << (SHIFT - 1);

    let (width, height) = picture.dimensions();
    let (y_stride, u_stride, v_stride) = picture.strides();
    let (y_plane, u_plane, v_plane) = (picture.y(), picture.u(), picture.v());

    let mut rgba = vec![255; width * height * 4];
    for (row, line) in rgba.chunks_exact_mut(width * 4).enumerate() {
        let luma = &y_plane[row * y_stride..][..width];
        let u_line = &u_plane[row / 2 * u_stride..][..width.div_ceil(2)];
        let v_line = &v_plane[row / 2 * v_stride..][..width.div_ceil(2)];
        let chroma = u_line.iter().zip(v_line);
        for ((pixels, luma), (&u, &v)) in line.chunks_mut(8).zip(luma.chunks(2)).zip(chroma) {
            let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
            let red = V_TO_R * v + ROUND;
            let green = U_TO_G * u + V_TO_G * v + ROUND;
            let blue = U_TO_B * u + ROUND;
            for (pixel, &y) in pixels.chunks_exact_mut(4).zip(luma) {
                let y = (i32::from(y) - 16) * LUMA;
                pixel[0] = ((y + red) >> SHIFT).clamp(0, 255) as u8;
                pixel[1] = ((y + green) >> SHIFT).clamp(0, 255) as u8;
                pixel[2] = ((y + blue) >> SHIFT).clamp(0, 255) as u8;
            }
        }
    }
    Frame { width, height, rgba }
}
