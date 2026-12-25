//! Mensajes entre el iPhone y la PC. El formato está en PROTOCOLO.md.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

pub const PORT: u16 = 48620;
pub const VERSION: u32 = 1;
pub const APP_ID: &str = "webcam-iphone";

const HELLO: u8 = 1;
const VIDEO: u8 = 2;
const STATE: u8 = 3;
const CONTROL: u8 = 16;
const MAX_LEN: usize = 16 * 1024 * 1024;
const VIDEO_HEADER_LEN: usize = 9;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub app: String,
    pub proto: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub camera: String,
    pub height: u32,
    pub torch: bool,
    /// `false` si la app no tiene permiso para usar la cámara.
    pub running: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyframe: Option<bool>,
}

#[derive(Debug)]
pub enum Message {
    Hello(Hello),
    Video { keyframe: bool, micros: u64, h264: Vec<u8> },
    State(State),
    Control(Control),
    Unknown,
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

pub fn read(reader: &mut impl Read) -> io::Result<Message> {
    let mut header = [0; 5];
    reader.read_exact(&mut header)?;
    let length = u32::from_be_bytes([header[1], header[2], header[3], header[4]]) as usize;
    if length > MAX_LEN {
        return Err(invalid("mensaje demasiado largo"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;

    Ok(match header[0] {
        HELLO => Message::Hello(serde_json::from_slice(&body)?),
        STATE => Message::State(serde_json::from_slice(&body)?),
        CONTROL => Message::Control(serde_json::from_slice(&body)?),
        VIDEO => {
            if length < VIDEO_HEADER_LEN {
                return Err(invalid("video sin cabecera"));
            }
            let h264 = body.split_off(VIDEO_HEADER_LEN);
            let micros = u64::from_be_bytes(body[1..].try_into().map_err(invalid)?);
            Message::Video { keyframe: body[0] & 1 != 0, micros, h264 }
        }
        _ => Message::Unknown,
    })
}

pub fn write(writer: &mut impl Write, message: &Message) -> io::Result<()> {
    let (kind, body) = match message {
        Message::Hello(hello) => (HELLO, serde_json::to_vec(hello)?),
        Message::State(state) => (STATE, serde_json::to_vec(state)?),
        Message::Control(control) => (CONTROL, serde_json::to_vec(control)?),
        Message::Video { keyframe, micros, h264 } => {
            let mut body = Vec::with_capacity(VIDEO_HEADER_LEN + h264.len());
            body.push(u8::from(*keyframe));
            body.extend_from_slice(&micros.to_be_bytes());
            body.extend_from_slice(h264);
            (VIDEO, body)
        }
        Message::Unknown => return Ok(()),
    };
    let mut packet = Vec::with_capacity(5 + body.len());
    packet.push(kind);
    packet.extend_from_slice(&(body.len() as u32).to_be_bytes());
    packet.extend_from_slice(&body);
    writer.write_all(&packet)
}
