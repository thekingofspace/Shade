use std::io;

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::codes::{ANY, ChannelDirection, Reliability};
use crate::varint::{DecodeError, Reader, Writer, encoded_len, put};

pub const KIND_HELLO: u8 = 1;
pub const KIND_WELCOME: u8 = 2;
pub const KIND_CLOSE: u8 = 3;
pub const KIND_PING: u8 = 4;
pub const KIND_PONG: u8 = 5;
pub const KIND_OPEN: u8 = 16;
pub const KIND_OPENED: u8 = 17;
pub const KIND_REJECT: u8 = 18;
pub const KIND_LEAVE: u8 = 19;
pub const KIND_SHUT: u8 = 20;
pub const KIND_DATA: u8 = 21;
pub const RESERVED_KINDS: std::ops::RangeInclusive<u8> = 64..=127;

pub const MAX_REASON: usize = 1024;
pub const MAX_NAME: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Hello { max_version: u32, min_version: u32, data: Vec<u8> },
    Welcome { version: u32, client_id: u64, max_frame: u32, max_channels: u32, ping_interval_ms: u32, timeout_ms: u32 },
    Close { code: u32, reason: String },
    Ping { nonce: u64 },
    Pong { nonce: u64 },
    Open {
        request: u64,
        name: String,
        direction: Option<ChannelDirection>,
        reliability: Option<Reliability>,
        max_message: u32,
        wait_ms: u32,
    },
    Opened { request: u64, channel: u64, direction: ChannelDirection, reliability: Reliability, max_message: u32 },
    Reject { request: u64, code: u32, reason: String },
    Leave { channel: u64, reason: String },
    Shut { channel: u64, code: u32, reason: String },
    Data { channel: u64, payload: Vec<u8> },
    Unknown { kind: u8 },
}

fn clip(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn framed(body: Writer) -> Vec<u8> {
    let body = body.into_inner();
    let mut out = Vec::with_capacity(body.len() + encoded_len(body.len() as u64));
    put(&mut out, body.len() as u64);
    out.extend_from_slice(&body);
    out
}

pub fn encode(frame: &Frame) -> Vec<u8> {
    let mut body = Writer::default();
    match frame {
        Frame::Hello { max_version, min_version, data } => {
            body.u8(KIND_HELLO);
            body.varint(*max_version as u64);
            body.varint(*min_version as u64);
            body.bytes(data);
        }
        Frame::Welcome { version, client_id, max_frame, max_channels, ping_interval_ms, timeout_ms } => {
            body.u8(KIND_WELCOME);
            body.varint(*version as u64);
            body.varint(*client_id);
            body.varint(*max_frame as u64);
            body.varint(*max_channels as u64);
            body.varint(*ping_interval_ms as u64);
            body.varint(*timeout_ms as u64);
        }
        Frame::Close { code, reason } => {
            body.u8(KIND_CLOSE);
            body.varint(*code as u64);
            body.string(clip(reason, MAX_REASON));
        }
        Frame::Ping { nonce } => {
            body.u8(KIND_PING);
            body.varint(*nonce);
        }
        Frame::Pong { nonce } => {
            body.u8(KIND_PONG);
            body.varint(*nonce);
        }
        Frame::Open { request, name, direction, reliability, max_message, wait_ms } => {
            body.u8(KIND_OPEN);
            body.varint(*request);
            body.string(clip(name, MAX_NAME));
            body.u8(direction.map(|direction| direction as u8).unwrap_or(ANY));
            body.u8(reliability.map(|reliability| reliability as u8).unwrap_or(ANY));
            body.varint(*max_message as u64);
            body.varint(*wait_ms as u64);
        }
        Frame::Opened { request, channel, direction, reliability, max_message } => {
            body.u8(KIND_OPENED);
            body.varint(*request);
            body.varint(*channel);
            body.u8(*direction as u8);
            body.u8(*reliability as u8);
            body.varint(*max_message as u64);
        }
        Frame::Reject { request, code, reason } => {
            body.u8(KIND_REJECT);
            body.varint(*request);
            body.varint(*code as u64);
            body.string(clip(reason, MAX_REASON));
        }
        Frame::Leave { channel, reason } => {
            body.u8(KIND_LEAVE);
            body.varint(*channel);
            body.string(clip(reason, MAX_REASON));
        }
        Frame::Shut { channel, code, reason } => {
            body.u8(KIND_SHUT);
            body.varint(*channel);
            body.varint(*code as u64);
            body.string(clip(reason, MAX_REASON));
        }
        Frame::Data { channel, payload } => return encode_data(*channel, payload),
        Frame::Unknown { kind } => body.u8(*kind),
    }
    framed(body)
}

pub fn encode_data(channel: u64, payload: &[u8]) -> Vec<u8> {
    let body_length = 1 + encoded_len(channel) + payload.len();
    let mut out = Vec::with_capacity(body_length + encoded_len(body_length as u64));
    put(&mut out, body_length as u64);
    out.push(KIND_DATA);
    put(&mut out, channel);
    out.extend_from_slice(payload);
    out
}

fn direction(value: u8) -> Result<Option<ChannelDirection>, DecodeError> {
    if value == ANY {
        return Ok(None);
    }
    ChannelDirection::from_u8(value).map(Some).ok_or_else(|| DecodeError::new(format!("unknown channel direction {value}")))
}

fn reliability(value: u8) -> Result<Option<Reliability>, DecodeError> {
    if value == ANY {
        return Ok(None);
    }
    Reliability::from_u8(value).map(Some).ok_or_else(|| DecodeError::new(format!("unknown reliability {value}")))
}

pub fn decode(mut body: Vec<u8>) -> Result<Frame, DecodeError> {
    let mut reader = Reader::new(&body);
    let kind = reader.u8()?;
    let frame = match kind {
        KIND_HELLO => {
            let max_version = reader.varint_u32()?;
            let min_version = reader.varint_u32()?;
            let data = reader.bytes()?.to_vec();
            Frame::Hello { max_version, min_version, data }
        }
        KIND_WELCOME => Frame::Welcome {
            version: reader.varint_u32()?,
            client_id: reader.varint()?,
            max_frame: reader.varint_u32()?,
            max_channels: reader.varint_u32()?,
            ping_interval_ms: reader.varint_u32()?,
            timeout_ms: reader.varint_u32()?,
        },
        KIND_CLOSE => Frame::Close { code: reader.varint_u32()?, reason: reader.string()? },
        KIND_PING => Frame::Ping { nonce: reader.varint()? },
        KIND_PONG => Frame::Pong { nonce: reader.varint()? },
        KIND_OPEN => {
            let request = reader.varint()?;
            let name = reader.string()?;
            if name.is_empty() || name.len() > MAX_NAME {
                return Err(DecodeError::new("channel names must be 1 to 128 bytes"));
            }
            let direction = direction(reader.u8()?)?;
            let reliability = reliability(reader.u8()?)?;
            let max_message = reader.varint_u32()?;
            let wait_ms = reader.varint_u32()?;
            Frame::Open { request, name, direction, reliability, max_message, wait_ms }
        }
        KIND_OPENED => {
            let request = reader.varint()?;
            let channel = reader.varint()?;
            let direction = direction(reader.u8()?)?.ok_or_else(|| DecodeError::new("an opened channel needs a direction"))?;
            let reliability = reliability(reader.u8()?)?.ok_or_else(|| DecodeError::new("an opened channel needs a reliability"))?;
            let max_message = reader.varint_u32()?;
            Frame::Opened { request, channel, direction, reliability, max_message }
        }
        KIND_REJECT => Frame::Reject { request: reader.varint()?, code: reader.varint_u32()?, reason: reader.string()? },
        KIND_LEAVE => Frame::Leave { channel: reader.varint()?, reason: reader.string()? },
        KIND_SHUT => Frame::Shut { channel: reader.varint()?, code: reader.varint_u32()?, reason: reader.string()? },
        KIND_DATA => {
            let channel = reader.varint()?;
            let start = reader.position();
            body.drain(..start);
            return Ok(Frame::Data { channel, payload: body });
        }
        kind if RESERVED_KINDS.contains(&kind) => return Ok(Frame::Unknown { kind }),
        other => return Err(DecodeError::new(format!("unknown frame kind {other}"))),
    };
    if !reader.is_empty() {
        return Err(DecodeError::new("trailing bytes after a frame"));
    }
    Ok(frame)
}

pub async fn read_varint(reader: &mut (impl AsyncRead + Unpin)) -> io::Result<u64> {
    let mut value: u64 = 0;
    for index in 0..10 {
        let byte = reader.read_u8().await?;
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "frame length varint is too long"))
}

pub async fn read_body(reader: &mut (impl AsyncRead + Unpin), max_frame: usize) -> io::Result<Vec<u8>> {
    let length = read_varint(reader).await?;
    if length == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "empty frame"));
    }
    if length > max_frame as u64 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a frame of {length} bytes is larger than the limit of {max_frame}")));
    }
    let mut body = vec![0u8; length as usize];
    reader.read_exact(&mut body).await?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(frame: Frame) {
        let bytes = encode(&frame);
        let mut reader = Reader::new(&bytes);
        let length = reader.varint().unwrap() as usize;
        assert_eq!(length, reader.remaining());
        assert_eq!(decode(reader.rest().to_vec()).unwrap(), frame);
    }

    #[test]
    fn frames_round_trip() {
        round_trip(Frame::Hello { max_version: 1, min_version: 1, data: vec![1, 2] });
        round_trip(Frame::Welcome { version: 1, client_id: 7, max_frame: 1 << 20, max_channels: 64, ping_interval_ms: 2000, timeout_ms: 15000 });
        round_trip(Frame::Close { code: 1, reason: "bye".into() });
        round_trip(Frame::Ping { nonce: 99 });
        round_trip(Frame::Pong { nonce: 99 });
        round_trip(Frame::Open {
            request: 3,
            name: "Chat".into(),
            direction: None,
            reliability: Some(Reliability::Unreliable),
            max_message: 0,
            wait_ms: 5000,
        });
        round_trip(Frame::Opened { request: 3, channel: 9, direction: ChannelDirection::ServerToClient, reliability: Reliability::Reliable, max_message: 4096 });
        round_trip(Frame::Reject { request: 3, code: 4, reason: "no".into() });
        round_trip(Frame::Leave { channel: 9, reason: String::new() });
        round_trip(Frame::Shut { channel: 9, code: 0, reason: "done".into() });
        round_trip(Frame::Data { channel: 300, payload: vec![1, 2, 3] });
        assert_eq!(encode_data(1, &[7]), vec![3, KIND_DATA, 1, 7]);
        assert!(decode(vec![200]).is_err());
        assert_eq!(decode(vec![70, 1, 2]).unwrap(), Frame::Unknown { kind: 70 });
        assert!(decode(vec![KIND_PING, 1, 2]).is_err());
    }
}
