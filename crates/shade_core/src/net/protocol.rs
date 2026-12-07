use std::fmt;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

const KIND_HELLO: u8 = 1;
const KIND_STREAM: u8 = 2;
const KIND_RAW: u8 = 3;
const KIND_WELCOME: u8 = 4;
const KIND_DENIED: u8 = 5;
const KIND_KICKED: u8 = 6;
const KIND_STREAM_CLOSED: u8 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError(pub String);

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProtocolError {}

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Hello { version: u32, payload: Vec<u8> },
    Welcome { peer: u64 },
    Denied { reason: String },
    Kicked { reason: String },
    Stream { name: String, count: u32, payload: Vec<u8> },
    Raw { channel: String, payload: Vec<u8> },
    StreamClosed { name: String, reason: String },
}

#[derive(Default)]
pub struct ByteWriter(pub Vec<u8>);

impl ByteWriter {
    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn f64(&mut self, value: f64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn bytes(&mut self, value: &[u8]) {
        self.u32(value.len() as u32);
        self.0.extend_from_slice(value);
    }

    pub fn string(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }
}

pub struct ByteReader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> ByteReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.position >= self.data.len()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], ProtocolError> {
        let end = self
            .position
            .checked_add(count)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(|| ProtocolError("unexpected end of message".into()))?;
        let slice = &self.data[self.position..end];
        self.position = end;
        Ok(slice)
    }

    pub fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }

    pub fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("length checked")))
    }

    pub fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("length checked")))
    }

    pub fn f32(&mut self) -> Result<f32, ProtocolError> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().expect("length checked")))
    }

    pub fn f64(&mut self) -> Result<f64, ProtocolError> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().expect("length checked")))
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], ProtocolError> {
        let length = self.u32()? as usize;
        self.take(length)
    }

    pub fn string(&mut self) -> Result<String, ProtocolError> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| ProtocolError("invalid UTF-8 string".into()))
    }

    pub fn rest(&mut self) -> &'a [u8] {
        let slice = &self.data[self.position..];
        self.position = self.data.len();
        slice
    }
}

fn with_length_prefix(body: ByteWriter) -> Vec<u8> {
    let mut framed = Vec::with_capacity(body.0.len() + 4);
    framed.extend_from_slice(&(body.0.len() as u32).to_le_bytes());
    framed.extend_from_slice(&body.0);
    framed
}

pub fn encode_hello(payload: &[u8]) -> Vec<u8> {
    let mut body = ByteWriter::default();
    body.u8(KIND_HELLO);
    body.u32(PROTOCOL_VERSION);
    body.0.extend_from_slice(payload);
    with_length_prefix(body)
}

pub fn encode_welcome(peer: u64) -> Vec<u8> {
    let mut body = ByteWriter::default();
    body.u8(KIND_WELCOME);
    body.u64(peer);
    with_length_prefix(body)
}

pub fn encode_denied(reason: &str) -> Vec<u8> {
    let mut body = ByteWriter::default();
    body.u8(KIND_DENIED);
    body.string(reason);
    with_length_prefix(body)
}

pub fn encode_kicked(reason: &str) -> Vec<u8> {
    let mut body = ByteWriter::default();
    body.u8(KIND_KICKED);
    body.string(reason);
    with_length_prefix(body)
}

pub fn encode_stream(name: &str, count: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = ByteWriter(Vec::with_capacity(payload.len() + name.len() + 16));
    body.u8(KIND_STREAM);
    body.string(name);
    body.u32(count);
    body.0.extend_from_slice(payload);
    with_length_prefix(body)
}

pub fn encode_raw(channel: &str, payload: &[u8]) -> Vec<u8> {
    let mut body = ByteWriter(Vec::with_capacity(payload.len() + channel.len() + 12));
    body.u8(KIND_RAW);
    body.string(channel);
    body.0.extend_from_slice(payload);
    with_length_prefix(body)
}

pub fn encode_stream_closed(name: &str, reason: &str) -> Vec<u8> {
    let mut body = ByteWriter::default();
    body.u8(KIND_STREAM_CLOSED);
    body.string(name);
    body.string(reason);
    with_length_prefix(body)
}

pub fn decode(body: &[u8]) -> Result<Frame, ProtocolError> {
    let mut reader = ByteReader::new(body);
    match reader.u8()? {
        KIND_HELLO => {
            let version = reader.u32()?;
            Ok(Frame::Hello { version, payload: reader.rest().to_vec() })
        }
        KIND_WELCOME => Ok(Frame::Welcome { peer: reader.u64()? }),
        KIND_DENIED => Ok(Frame::Denied { reason: reader.string()? }),
        KIND_KICKED => Ok(Frame::Kicked { reason: reader.string()? }),
        KIND_STREAM => {
            let name = reader.string()?;
            let count = reader.u32()?;
            Ok(Frame::Stream { name, count, payload: reader.rest().to_vec() })
        }
        KIND_RAW => {
            let channel = reader.string()?;
            Ok(Frame::Raw { channel, payload: reader.rest().to_vec() })
        }
        KIND_STREAM_CLOSED => {
            let name = reader.string()?;
            Ok(Frame::StreamClosed { name, reason: reader.string()? })
        }
        other => Err(ProtocolError(format!("unknown frame kind {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let framed = encode_stream("Chat", 2, &[1, 2, 3]);
        let length = u32::from_le_bytes(framed[..4].try_into().unwrap()) as usize;
        assert_eq!(length, framed.len() - 4);
        assert_eq!(
            decode(&framed[4..]).unwrap(),
            Frame::Stream { name: "Chat".into(), count: 2, payload: vec![1, 2, 3] }
        );
        assert_eq!(decode(&encode_raw("voice", b"pcm")[4..]).unwrap(), Frame::Raw {
            channel: "voice".into(),
            payload: b"pcm".to_vec()
        });
        assert!(decode(&[KIND_STREAM, 9, 0]).is_err());
        assert_eq!(decode(&encode_hello(b"token")[4..]).unwrap(), Frame::Hello {
            version: PROTOCOL_VERSION,
            payload: b"token".to_vec()
        });
        assert_eq!(decode(&encode_kicked("bye")[4..]).unwrap(), Frame::Kicked { reason: "bye".into() });
        assert_eq!(decode(&encode_stream_closed("Match", "over")[4..]).unwrap(), Frame::StreamClosed { name: "Match".into(), reason: "over".into() });
    }
}
