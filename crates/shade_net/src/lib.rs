pub mod client;
pub mod codes;
pub mod frame;
pub mod limits;
pub mod packet;
pub mod server;
pub mod stream;
pub mod value;
pub mod varint;

pub use client::{ChannelError, ChannelRequest, Client, ClientConfig, ClientHandler, ConnectError, Welcome};
pub use codes::{ChannelCode, ChannelDirection, CloseCode, Reliability};
pub use packet::Packet;
pub use server::{ChannelInfo, ChannelSpec, ClientInfo, Endpoint, JoinInfo, SendError, ServerConfig, ServerHandler, Target, refuse_stream};
pub use stream::{Sniffed, TransportReader, TransportStream, TransportWriter, sniff};
pub use value::{Decoder, Encoder, Table, Value, ValueError, decode_tuple, decode_value, encode_tuple, encode_value};

pub type ClientId = u64;
pub type ChannelId = u64;

pub const MAGIC: [u8; 4] = *b"SHCP";
pub const PROTOCOL_VERSION: u32 = 1;
pub const MIN_PROTOCOL_VERSION: u32 = 1;

pub async fn connect_tcp(
    runtime: tokio::runtime::Handle,
    address: &str,
    config: ClientConfig,
    handler: std::sync::Arc<dyn ClientHandler>,
) -> Result<Client, ConnectError> {
    let timeout = config.connect_timeout;
    let stream = match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(address)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => return Err(ConnectError { code: CloseCode::Lost, reason: format!("could not reach {address}: {error}") }),
        Err(_) => return Err(ConnectError { code: CloseCode::Timeout, reason: format!("could not reach {address} in time") }),
    };
    Client::connect(runtime, TransportStream::tcp(stream), config, handler).await
}
