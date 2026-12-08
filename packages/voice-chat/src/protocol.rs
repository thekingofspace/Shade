use shade_core::connection::{ClientId, Value, decode_tuple, encode_tuple};

pub const VERSION: u8 = 1;
pub const FLAG_END: u8 = 1;
pub const CLIENT_HEADER: usize = 5;
pub const SERVER_HEADER: usize = 13;
pub const VOICE_MESSAGE_LIMIT: usize = 4096;
pub const CONTROL_MESSAGE_LIMIT: usize = 64 * 1024;
pub const CHUNK_SIZE: usize = 48 * 1024;
pub const MAX_TRANSFER: usize = 16 * 1024 * 1024;
pub const CONTROL_SUFFIX: &str = "/VoiceControl";
pub const MAX_NAME: usize = 128 - CONTROL_SUFFIX.len();

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub speaker: ClientId,
    pub seq: u16,
    pub flags: u8,
    pub level: u8,
    pub packet: Vec<u8>,
}

impl Frame {
    pub fn is_end(&self) -> bool {
        self.flags & FLAG_END != 0
    }
}

pub fn control_name(name: &str) -> String {
    format!("{name}{CONTROL_SUFFIX}")
}

pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME {
        return Err(format!("a voice channel name has 1 to {MAX_NAME} bytes"));
    }
    if name.ends_with(CONTROL_SUFFIX) {
        return Err(format!("a voice channel name can't end with {CONTROL_SUFFIX}"));
    }
    Ok(())
}

fn wrap(bytes: Vec<u8>) -> Vec<u8> {
    encode_tuple(&[Value::Buffer(bytes)]).unwrap_or_default()
}

pub fn client_frame(seq: u16, flags: u8, level: u8, packet: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CLIENT_HEADER + packet.len());
    bytes.push(VERSION);
    bytes.push(flags);
    bytes.extend_from_slice(&seq.to_le_bytes());
    bytes.push(level);
    bytes.extend_from_slice(packet);
    wrap(bytes)
}

pub fn parse_client_frame(speaker: ClientId, bytes: &[u8]) -> Option<Frame> {
    if bytes.len() < CLIENT_HEADER || bytes[0] != VERSION {
        return None;
    }
    Some(Frame { speaker, flags: bytes[1], seq: u16::from_le_bytes([bytes[2], bytes[3]]), level: bytes[4], packet: bytes[CLIENT_HEADER..].to_vec() })
}

pub fn server_frame(frame: &Frame) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(SERVER_HEADER + frame.packet.len());
    bytes.push(VERSION);
    bytes.extend_from_slice(&frame.speaker.to_le_bytes());
    bytes.push(frame.flags);
    bytes.extend_from_slice(&frame.seq.to_le_bytes());
    bytes.push(frame.level);
    bytes.extend_from_slice(&frame.packet);
    wrap(bytes)
}

pub fn parse_server_frame(bytes: &[u8]) -> Option<Frame> {
    if bytes.len() < SERVER_HEADER || bytes[0] != VERSION {
        return None;
    }
    let mut speaker = [0u8; 8];
    speaker.copy_from_slice(&bytes[1..9]);
    Some(Frame {
        speaker: ClientId::from_le_bytes(speaker),
        flags: bytes[9],
        seq: u16::from_le_bytes([bytes[10], bytes[11]]),
        level: bytes[12],
        packet: bytes[SERVER_HEADER..].to_vec(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Hello,
    Join { speaker: ClientId, muted: bool },
    Leave { speaker: ClientId },
    Muted { speaker: ClientId, muted: bool },
    Chunk { transfer: u32, index: u32, count: u32, bytes: Vec<u8> },
}

impl Control {
    pub fn encode(&self) -> Vec<u8> {
        let text = |value: &str| Value::String(value.as_bytes().to_vec());
        let id = |speaker: &ClientId| Value::Number(*speaker as f64);
        let values = match self {
            Self::Hello => vec![text("hello"), Value::Number(VERSION as f64)],
            Self::Join { speaker, muted } => vec![text("join"), id(speaker), Value::Bool(*muted)],
            Self::Leave { speaker } => vec![text("leave"), id(speaker)],
            Self::Muted { speaker, muted } => vec![text("muted"), id(speaker), Value::Bool(*muted)],
            Self::Chunk { transfer, index, count, bytes } => {
                vec![text("chunk"), Value::Number(*transfer as f64), Value::Number(*index as f64), Value::Number(*count as f64), Value::Buffer(bytes.clone())]
            }
        };
        encode_tuple(&values).unwrap_or_default()
    }

    pub fn decode(payload: &[u8]) -> Option<Self> {
        let values = decode_tuple(payload).ok()?;
        let kind = match values.first()? {
            Value::String(kind) => String::from_utf8_lossy(kind).into_owned(),
            _ => return None,
        };
        let number = |index: usize| match values.get(index) {
            Some(Value::Number(value)) if value.is_finite() && *value >= 0.0 => Some(*value),
            _ => None,
        };
        let flag = |index: usize| matches!(values.get(index), Some(Value::Bool(true)));
        match kind.as_str() {
            "hello" => Some(Self::Hello),
            "join" => Some(Self::Join { speaker: number(1)? as ClientId, muted: flag(2) }),
            "leave" => Some(Self::Leave { speaker: number(1)? as ClientId }),
            "muted" => Some(Self::Muted { speaker: number(1)? as ClientId, muted: flag(2) }),
            "chunk" => {
                let bytes = match values.get(4)? {
                    Value::Buffer(bytes) | Value::String(bytes) => bytes.clone(),
                    _ => return None,
                };
                Some(Self::Chunk { transfer: number(1)? as u32, index: number(2)? as u32, count: number(3)? as u32, bytes })
            }
            _ => None,
        }
    }
}

pub fn chunks(transfer: u32, bytes: &[u8]) -> Vec<Vec<u8>> {
    let pieces: Vec<&[u8]> = if bytes.is_empty() { vec![&[][..]] } else { bytes.chunks(CHUNK_SIZE).collect() };
    let count = pieces.len() as u32;
    pieces
        .into_iter()
        .enumerate()
        .map(|(index, piece)| Control::Chunk { transfer, index: index as u32, count, bytes: piece.to_vec() }.encode())
        .collect()
}

pub fn seq_distance(previous: u16, next: u16) -> u16 {
    next.wrapping_sub(previous)
}
