use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};

use crate::MAGIC;

pub type TransportReader = Box<dyn AsyncRead + Send + Unpin>;
pub type TransportWriter = Box<dyn AsyncWrite + Send + Unpin>;

pub struct TransportStream {
    pub reader: TransportReader,
    pub writer: TransportWriter,
    pub peer_address: Option<String>,
}

impl TransportStream {
    pub fn new(reader: impl AsyncRead + Send + Unpin + 'static, writer: impl AsyncWrite + Send + Unpin + 'static) -> Self {
        Self { reader: Box::new(reader), writer: Box::new(writer), peer_address: None }
    }

    pub fn tcp(stream: tokio::net::TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        let peer = stream.peer_addr().ok().map(|address| address.to_string());
        let (reader, writer) = stream.into_split();
        Self::new(reader, writer).with_address(peer)
    }

    pub fn pair(buffer: usize) -> (Self, Self) {
        let (first, second) = tokio::io::duplex(buffer.max(1024));
        let (first_reader, first_writer) = tokio::io::split(first);
        let (second_reader, second_writer) = tokio::io::split(second);
        (Self::new(first_reader, first_writer), Self::new(second_reader, second_writer))
    }

    pub fn with_address(mut self, address: Option<String>) -> Self {
        self.peer_address = address;
        self
    }

    pub fn prepend(self, bytes: Vec<u8>) -> Self {
        let Self { reader, writer, peer_address } = self;
        Self { reader: Box::new(io::Cursor::new(bytes).chain(reader)), writer, peer_address }
    }
}

pub enum Sniffed {
    Connection(TransportStream),
    Other(TransportStream),
}

pub async fn sniff(mut stream: TransportStream, wait: Duration) -> io::Result<Sniffed> {
    let mut header = [0u8; 4];
    let mut filled = 0;
    let read = async {
        while filled < header.len() {
            let count = stream.reader.read(&mut header[filled..]).await?;
            if count == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the connection closed before it said hello"));
            }
            filled += count;
            if header[..filled] != MAGIC[..filled] {
                break;
            }
        }
        Ok::<(), io::Error>(())
    };
    tokio::time::timeout(wait, read).await.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the connection did not say hello in time"))??;
    if filled == header.len() && header == MAGIC {
        Ok(Sniffed::Connection(stream.prepend(MAGIC.to_vec())))
    } else {
        Ok(Sniffed::Other(stream.prepend(header[..filled].to_vec())))
    }
}
