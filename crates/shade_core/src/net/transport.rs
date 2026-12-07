use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;

use parking_lot::RwLock;

use super::NetworkHub;
pub use shade_net::stream::{TransportReader, TransportStream, TransportWriter};

pub type ConnectFuture = Pin<Box<dyn Future<Output = io::Result<TransportStream>> + Send>>;

#[derive(Clone)]
pub struct ConnectionAcceptor(shade_net::Endpoint);

impl ConnectionAcceptor {
    pub fn new(endpoint: shade_net::Endpoint) -> Self {
        Self(endpoint)
    }

    pub fn accept(&self, stream: TransportStream) -> Result<(), String> {
        if !self.0.is_open() {
            return Err(String::from("the connection is closed"));
        }
        self.0.accept(stream);
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.0.is_open()
    }

    pub async fn closed(&self) {
        let mut signal = self.0.closed_signal();
        let _ = signal.wait_for(|closed| *closed).await;
    }

    pub fn endpoint(&self) -> &shade_net::Endpoint {
        &self.0
    }
}

pub trait NetworkTransport: Send + Sync + 'static {
    fn scheme(&self) -> &'static str;

    fn connect(&self, address: &str) -> ConnectFuture;

    fn listen(&self, address: &str, hub: NetworkHub) -> io::Result<()> {
        let _ = (address, hub);
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("the {} transport cannot host a server", self.scheme())))
    }

    fn listen_connections(&self, address: &str, acceptor: ConnectionAcceptor) -> io::Result<()> {
        let _ = (address, acceptor);
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("the {} transport cannot host ConnectionService endpoints", self.scheme())))
    }
}

static TRANSPORTS: RwLock<Vec<Arc<dyn NetworkTransport>>> = RwLock::new(Vec::new());

pub fn register_transport(transport: Arc<dyn NetworkTransport>) {
    let mut transports = TRANSPORTS.write();
    transports.retain(|existing| !existing.scheme().eq_ignore_ascii_case(transport.scheme()));
    transports.push(transport);
}

pub fn transports() -> Vec<Arc<dyn NetworkTransport>> {
    TRANSPORTS.read().clone()
}

pub enum Route {
    Tcp(String),
    Custom(Arc<dyn NetworkTransport>, String),
}

pub fn route(address: &str) -> io::Result<Route> {
    let Some((scheme, rest)) = address.split_once("://") else {
        return Ok(Route::Tcp(address.to_string()));
    };
    if scheme.eq_ignore_ascii_case("tcp") {
        return Ok(Route::Tcp(rest.to_string()));
    }
    TRANSPORTS
        .read()
        .iter()
        .find(|transport| transport.scheme().eq_ignore_ascii_case(scheme))
        .map(|transport| Route::Custom(transport.clone(), rest.to_string()))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no network transport handles {scheme}://")))
}

pub async fn open(address: &str) -> io::Result<TransportStream> {
    match route(address)? {
        Route::Tcp(address) => Ok(TransportStream::tcp(tokio::net::TcpStream::connect(address).await?)),
        Route::Custom(transport, rest) => transport.connect(&rest).await,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;

    use super::*;
    use crate::net::{Destination, NetEvent};

    struct Loopback {
        server: Mutex<Option<NetworkHub>>,
    }

    impl NetworkTransport for Loopback {
        fn scheme(&self) -> &'static str {
            "loopback"
        }

        fn connect(&self, _address: &str) -> ConnectFuture {
            let hub = self.server.lock().clone();
            Box::pin(async move {
                let hub = hub.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no loopback server"))?;
                let (client, server) = TransportStream::pair(64 * 1024);
                hub.accept_stream(server).map_err(io::Error::other)?;
                Ok(client)
            })
        }

        fn listen(&self, _address: &str, hub: NetworkHub) -> io::Result<()> {
            *self.server.lock() = Some(hub);
            Ok(())
        }
    }

    fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(value) = check() {
                return value;
            }
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn custom_transports_carry_connections_and_raw_channels() {
        register_transport(Arc::new(Loopback { server: Mutex::new(None) }));
        let server = NetworkHub::host("loopback://game").unwrap();
        let client = NetworkHub::connect("loopback://game");
        let peer = wait_for(|| server.drain_events().into_iter().find_map(|event| if let NetEvent::Request { peer, .. } = event { Some(peer) } else { None }));
        assert!(server.accept(peer));
        wait_for(|| client.is_connected().then_some(()));
        let (sender, receiver) = crossbeam_channel::bounded(4);
        server.on_raw("voice", move |from, payload| drop(sender.send((from, payload.to_vec()))));
        client.send_raw("voice", &[1, 2, 3], Destination::Server).unwrap();
        let (from, payload) = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((from, payload), (peer, vec![1, 2, 3]));
        assert!(NetworkHub::host("nowhere://game").is_err());
        assert!(client.accept_stream(TransportStream::pair(1024).0).is_err());
        client.shutdown();
        server.shutdown();
    }
}

