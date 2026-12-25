//! Un usbmuxd y un iPhone simulados, para probar sin teléfono ni cable.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

use plist::{Dictionary, Value};

fn read_request(socket: &mut TcpStream) -> Option<Dictionary> {
    let mut header = [0; 16];
    socket.read_exact(&mut header).ok()?;
    let length = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let mut body = vec![0; length - 16];
    socket.read_exact(&mut body).ok()?;
    plist::from_bytes::<Value>(&body).ok()?.into_dictionary()
}

fn write_reply(socket: &mut TcpStream, reply: Dictionary) {
    let mut body = Vec::new();
    Value::Dictionary(reply).to_writer_xml(&mut body).unwrap();
    let mut packet = Vec::new();
    for field in [body.len() as u32 + 16, 1, 8, 1] {
        packet.extend_from_slice(&field.to_le_bytes());
    }
    packet.extend_from_slice(&body);
    socket.write_all(&packet).unwrap();
}

/// `connection_types` es un dispositivo por elemento ("USB" o "Network").
/// `phone` recibe cada conexión aceptada; si es `None`, la app está cerrada.
pub fn start(
    address: &str,
    connection_types: &'static [&'static str],
    phone: Option<fn(TcpStream)>,
) -> SocketAddr {
    let listener = TcpListener::bind(address).unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            thread::spawn(move || {
                let Some(request) = read_request(&mut socket) else { return };
                let mut reply = Dictionary::new();
                match request["MessageType"].as_string().unwrap() {
                    "ListDevices" => {
                        let devices = connection_types.iter().zip(1u64..).map(|(kind, id)| {
                            let mut properties = Dictionary::new();
                            properties.insert("ConnectionType".into(), (*kind).into());
                            let mut device = Dictionary::new();
                            device.insert("DeviceID".into(), id.into());
                            device.insert("Properties".into(), properties.into());
                            Value::from(device)
                        });
                        reply.insert("DeviceList".into(), Value::Array(devices.collect()));
                        write_reply(&mut socket, reply);
                    }
                    "Connect" => {
                        // 48620 = 0xBDEC, que en orden de red se lee 0xECBD.
                        let port_ok = request["PortNumber"].as_unsigned_integer() == Some(0xECBD);
                        let phone = phone.filter(|_| port_ok);
                        reply.insert("MessageType".into(), "Result".into());
                        reply.insert("Number".into(), if phone.is_some() { 0u64 } else { 3 }.into());
                        write_reply(&mut socket, reply);
                        if let Some(phone) = phone {
                            phone(socket);
                        }
                    }
                    other => panic!("petición inesperada: {other}"),
                }
            });
        }
    });
    address
}
