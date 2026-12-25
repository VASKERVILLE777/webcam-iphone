mod simulado;

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use openh264::encoder::Encoder;
use openh264::formats::YUVBuffer;
use webcam_iphone::protocol::{self, Control, Hello, Message, State};
use webcam_iphone::stream::{Status, Stream};

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Some(value) = check() {
            return value;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("no llegó: {what}");
}

fn expect_status(address: SocketAddr, expected: Status) {
    let stream = Stream::start(address, || {});
    wait_for(&format!("{expected:?}"), || (stream.status() == expected).then_some(()));
}

fn send_hello(socket: &mut TcpStream, proto: u32) {
    let hello = Hello { app: protocol::APP_ID.into(), proto, name: "iPhone de prueba".into() };
    protocol::write(socket, &Message::Hello(hello)).unwrap();
}

fn send_state(socket: &mut TcpStream, camera: &str, height: u32) {
    let state = State { camera: camera.into(), height, torch: false, running: true };
    protocol::write(socket, &Message::State(state)).unwrap();
}

/// Un fotograma clave de un solo color, dado en YUV.
fn solid_color(width: usize, height: usize, yuv: [u8; 3]) -> Message {
    let mut planes = vec![yuv[0]; width * height];
    planes.extend(vec![yuv[1]; width * height / 4]);
    planes.extend(vec![yuv[2]; width * height / 4]);
    let h264 = Encoder::new()
        .unwrap()
        .encode(&YUVBuffer::from_vec(planes, width, height))
        .unwrap()
        .to_vec();
    Message::Video { keyframe: true, micros: 0, h264 }
}

#[test]
fn explains_what_is_missing() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    expect_status(free, Status::NoAppleService);
    expect_status(simulado::start("127.0.0.1:0", &[], None), Status::NoPhone);
    expect_status(simulado::start("127.0.0.1:0", &["USB"], None), Status::AppNotOpen);
}

#[test]
fn ignores_phones_that_are_only_on_wifi() {
    expect_status(simulado::start("127.0.0.1:0", &["Network"], Some(drop)), Status::NoPhone);
}

#[test]
fn rejects_another_protocol_version() {
    let address = simulado::start("127.0.0.1:0", &["USB"], Some(|mut socket| {
        send_hello(&mut socket, protocol::VERSION + 1);
        thread::sleep(Duration::from_secs(5));
    }));
    expect_status(address, Status::WrongVersion);
}

#[test]
fn shows_video_with_correct_colors_and_size_changes() {
    // Rojo puro en BT.709 de rango limitado.
    const RED: [u8; 3] = [63, 102, 240];
    let address = simulado::start("127.0.0.1:0", &["Network", "USB"], Some(|mut socket| {
        send_hello(&mut socket, protocol::VERSION);
        protocol::write(&mut socket, &solid_color(320, 180, RED)).unwrap();
        // El teléfono gira: la PC pide algo y la imagen pasa a vertical.
        let Message::Control(_) = protocol::read(&mut socket).unwrap() else { panic!() };
        protocol::write(&mut socket, &solid_color(180, 320, RED)).unwrap();
        let _ = protocol::read(&mut socket);
    }));

    let stream = Stream::start(address, || {});
    let frame = wait_for("primera imagen", || stream.take_frame());
    assert_eq!((frame.width, frame.height), (320, 180));
    let pixel = &frame.rgba[(90 * 320 + 160) * 4..][..4];
    for (value, expected) in pixel.iter().zip([255, 0, 0, 255]) {
        assert!(value.abs_diff(expected) <= 4, "color {pixel:?}");
    }

    stream.send(Control::default());
    let frame = wait_for("imagen girada", || stream.take_frame());
    assert_eq!((frame.width, frame.height), (180, 320));
}

#[test]
fn sends_controls_and_receives_state() {
    let address = simulado::start("127.0.0.1:0", &["USB"], Some(|mut socket| {
        send_hello(&mut socket, protocol::VERSION);
        send_state(&mut socket, "back", 1080);
        while let Ok(Message::Control(control)) = protocol::read(&mut socket) {
            send_state(&mut socket, &control.camera.unwrap(), control.height.unwrap());
        }
    }));

    let stream = Stream::start(address, || {});
    wait_for("estado inicial", || stream.state().filter(|state| state.camera == "back"));
    stream.send(Control { camera: Some("front".into()), height: Some(720), ..Control::default() });
    let state = wait_for("estado nuevo", || stream.state().filter(|state| state.camera == "front"));
    assert_eq!(state.height, 720);
}

#[test]
fn recovers_from_broken_video_and_cut_cable() {
    let address = simulado::start("127.0.0.1:0", &["USB"], Some(|mut socket| {
        send_hello(&mut socket, protocol::VERSION);
        let Message::Video { mut h264, .. } = solid_color(320, 180, [128; 3]) else { panic!() };
        h264.truncate(12);
        h264.extend([0xff; 200]);
        protocol::write(&mut socket, &Message::Video { keyframe: true, micros: 0, h264 }).unwrap();
        let Message::Control(control) = protocol::read(&mut socket).unwrap() else { panic!() };
        assert_eq!(control.keyframe, Some(true));
        protocol::write(&mut socket, &solid_color(320, 180, [128; 3])).unwrap();
        // Al terminar se cierra el socket, como si se soltara el cable.
        thread::sleep(Duration::from_millis(100));
    }));

    let stream = Stream::start(address, || {});
    for _ in 0..2 {
        wait_for("imagen", || stream.take_frame());
        wait_for("desconexión", || (stream.status() == Status::Searching).then_some(()));
    }
}
