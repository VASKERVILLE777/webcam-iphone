//! Simula un iPhone conectado, para ver la ventana sin teléfono:
//!
//!     ffmpeg -f lavfi -i testsrc2=s=1920x1080:r=30 -t 10 -pix_fmt yuv420p \
//!         -c:v libx264 -profile:v baseline -g 60 -x264-params aud=1 prueba.h264
//!     cargo run --example iphone_simulado -- prueba.h264
//!     USBMUXD_SOCKET_ADDRESS=127.0.0.1:27115 cargo run

#[path = "../tests/simulado/mod.rs"]
mod simulado;

use std::net::TcpStream;
use std::thread;
use std::time::{Duration, Instant};

use webcam_iphone::protocol::{self, Hello, Message, State};

fn stream_file(mut socket: TcpStream) {
    let path = std::env::args().nth(1).expect("falta el archivo .h264");
    let data = std::fs::read(path).expect("no se pudo leer el archivo");
    // Cada imagen empieza con un delimitador (NAL 9).
    let mut starts: Vec<usize> =
        (0..data.len().saturating_sub(5)).filter(|&i| data[i..].starts_with(&[0, 0, 0, 1, 9])).collect();
    starts.push(data.len());

    let hello = Hello { app: protocol::APP_ID.into(), proto: protocol::VERSION, name: "iPhone simulado".into() };
    let state = State { camera: "back".into(), height: 1080, torch: false, running: true };
    if protocol::write(&mut socket, &Message::Hello(hello)).is_err()
        || protocol::write(&mut socket, &Message::State(state)).is_err()
    {
        return;
    }
    let started = Instant::now();
    for (number, range) in (0u32..).zip(starts.windows(2).cycle()) {
        let h264 = data[range[0]..range[1]].to_vec();
        let keyframe = h264.windows(4).any(|bytes| bytes[..3] == [0, 0, 1] && bytes[3] & 31 == 7);
        thread::sleep((Duration::from_secs(1) * number / 30).saturating_sub(started.elapsed()));
        let micros = started.elapsed().as_micros() as u64;
        if protocol::write(&mut socket, &Message::Video { keyframe, micros, h264 }).is_err() {
            return;
        }
    }
}

fn main() {
    println!("Simulando en {}", simulado::start("127.0.0.1:27115", &["USB"], Some(stream_file)));
    loop {
        thread::park();
    }
}
