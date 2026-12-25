//! Cliente mínimo de usbmuxd, el servicio de Apple que lleva conexiones TCP
//! por el cable USB. En Windows lo instalan iTunes o "Dispositivos Apple".

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use plist::{Dictionary, Value};

const HEADER_LEN: usize = 16;
const PLIST_VERSION: u32 = 1;
const PLIST_MESSAGE: u32 = 8;
const MAX_REPLY_LEN: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    /// El servicio no está instalado o no está en marcha.
    ServiceUnavailable,
    /// El iPhone respondió, pero nadie escucha en ese puerto.
    ConnectionRefused,
    /// Otro código de usbmuxd.
    Rejected(u64),
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn invalid(text: &str) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::InvalidData, text))
}

/// Dirección habitual del servicio en Windows.
pub fn default_address() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 27015))
}

/// Identificadores de los iPhone conectados por cable (no por Wi-Fi).
pub fn usb_devices(address: SocketAddr) -> Result<Vec<u64>, Error> {
    let mut socket = open(address)?;
    let reply = request(&mut socket, "ListDevices", Dictionary::new())?;
    let list = reply
        .get("DeviceList")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("respuesta sin DeviceList"))?;
    Ok(list
        .iter()
        .filter_map(Value::as_dictionary)
        .filter(|device| {
            device
                .get("Properties")
                .and_then(Value::as_dictionary)
                .and_then(|properties| properties.get("ConnectionType"))
                .and_then(Value::as_string)
                == Some("USB")
        })
        .filter_map(|device| device.get("DeviceID")?.as_unsigned_integer())
        .collect())
}

/// Abre un puerto TCP del iPhone. El socket devuelto ya habla con la app.
pub fn connect(address: SocketAddr, device: u64, port: u16) -> Result<TcpStream, Error> {
    let mut socket = open(address)?;
    let mut arguments = Dictionary::new();
    arguments.insert("DeviceID".into(), device.into());
    // usbmuxd espera el puerto con los bytes en orden de red.
    arguments.insert("PortNumber".into(), u64::from(port.swap_bytes()).into());
    let reply = request(&mut socket, "Connect", arguments)?;
    match reply.get("Number").and_then(Value::as_unsigned_integer) {
        Some(0) => {
            socket.set_read_timeout(None)?;
            Ok(socket)
        }
        Some(3) => Err(Error::ConnectionRefused),
        Some(code) => Err(Error::Rejected(code)),
        None => Err(invalid("respuesta sin resultado")),
    }
}

fn open(address: SocketAddr) -> Result<TcpStream, Error> {
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .map_err(|_| Error::ServiceUnavailable)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(socket)
}

fn request(socket: &mut TcpStream, kind: &str, mut message: Dictionary) -> Result<Dictionary, Error> {
    message.insert("MessageType".into(), kind.into());
    message.insert("ProgName".into(), "webcam-iphone".into());
    message.insert("ClientVersionString".into(), "webcam-iphone".into());
    message.insert("kLibUSBMuxVersion".into(), 3u64.into());

    let mut body = Vec::new();
    Value::Dictionary(message)
        .to_writer_xml(&mut body)
        .map_err(|_| invalid("no se pudo crear el mensaje"))?;

    let mut packet = Vec::with_capacity(HEADER_LEN + body.len());
    for field in [(HEADER_LEN + body.len()) as u32, PLIST_VERSION, PLIST_MESSAGE, 1] {
        packet.extend_from_slice(&field.to_le_bytes());
    }
    packet.extend_from_slice(&body);
    socket.write_all(&packet)?;

    let mut header = [0; HEADER_LEN];
    socket.read_exact(&mut header)?;
    let length = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
    if !(HEADER_LEN..=MAX_REPLY_LEN).contains(&length) {
        return Err(invalid("longitud de respuesta no válida"));
    }
    let mut body = vec![0; length - HEADER_LEN];
    socket.read_exact(&mut body)?;
    plist::from_bytes::<Value>(&body)
        .ok()
        .and_then(Value::into_dictionary)
        .ok_or_else(|| invalid("respuesta ilegible"))
}
