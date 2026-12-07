use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use parking_lot::Mutex;
use shade_net::{
    ChannelCode, ChannelDirection, ChannelInfo, ChannelRequest, ChannelSpec, Client, ClientConfig, ClientHandler, ClientId, CloseCode, Endpoint,
    JoinInfo, Packet, Reliability, SendError, ServerConfig, ServerHandler, Table, Target, TransportStream, Value, decode_tuple, encode_tuple,
};
use tokio::runtime::Handle;

#[derive(Debug, Clone, PartialEq)]
enum Server {
    Joining(ClientId, Vec<u8>),
    Joined(ClientId),
    Left(ClientId, CloseCode, String),
    ChannelJoined(u64, ClientId),
    ChannelLeft(u64, ClientId, ChannelCode),
    Message(u64, ClientId, Vec<Value>),
    Closed(String),
}

struct ServerLog {
    events: Mutex<Sender<Server>>,
    endpoint: Mutex<Option<Endpoint>>,
    deny: Option<&'static str>,
}

impl ServerHandler for ServerLog {
    fn joining(&self, info: JoinInfo) {
        let _ = self.events.lock().send(Server::Joining(info.client, info.data.clone()));
        let endpoint = self.endpoint.lock().clone().unwrap();
        match self.deny {
            Some(reason) if info.data == b"bad" => {
                endpoint.reject(info.client, reason);
            }
            _ => {
                endpoint.admit(info.client);
            }
        }
    }

    fn joined(&self, client: ClientId) {
        let _ = self.events.lock().send(Server::Joined(client));
    }

    fn left(&self, client: ClientId, _admitted: bool, code: CloseCode, reason: &str) {
        let _ = self.events.lock().send(Server::Left(client, code, reason.to_string()));
    }

    fn channel_joined(&self, channel: u64, client: ClientId) {
        let _ = self.events.lock().send(Server::ChannelJoined(channel, client));
    }

    fn channel_left(&self, channel: u64, client: ClientId, code: ChannelCode, _reason: &str) {
        let _ = self.events.lock().send(Server::ChannelLeft(channel, client, code));
    }

    fn message(&self, channel: u64, client: ClientId, payload: Vec<u8>) {
        let _ = self.events.lock().send(Server::Message(channel, client, decode_tuple(&payload).unwrap()));
    }

    fn closed(&self, reason: &str) {
        let _ = self.events.lock().send(Server::Closed(reason.to_string()));
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Remote {
    Opened(u64),
    Message(u64, Vec<Value>),
    ChannelClosed(u64, ChannelCode, String),
    Disconnected(CloseCode, String),
}

struct ClientLog(Mutex<Sender<Remote>>);

impl ClientHandler for ClientLog {
    fn channel_opened(&self, info: &ChannelInfo) {
        let _ = self.0.lock().send(Remote::Opened(info.id));
    }

    fn message(&self, channel: u64, payload: Vec<u8>) {
        let _ = self.0.lock().send(Remote::Message(channel, decode_tuple(&payload).unwrap()));
    }

    fn channel_closed(&self, channel: u64, code: ChannelCode, reason: &str) {
        let _ = self.0.lock().send(Remote::ChannelClosed(channel, code, reason.to_string()));
    }

    fn disconnected(&self, code: CloseCode, reason: &str) {
        let _ = self.0.lock().send(Remote::Disconnected(code, reason.to_string()));
    }
}

fn host(config: ServerConfig, deny: Option<&'static str>) -> (Endpoint, Receiver<Server>, String) {
    let (sender, receiver) = channel();
    let log = Arc::new(ServerLog { events: Mutex::new(sender), endpoint: Mutex::new(None), deny });
    let endpoint = Endpoint::new(config, log.clone(), Handle::current());
    *log.endpoint.lock() = Some(endpoint.clone());
    let address = endpoint.bind("127.0.0.1:0").unwrap().to_string();
    (endpoint, receiver, address)
}

async fn join(address: &str, data: &[u8]) -> Result<(Client, Receiver<Remote>), shade_net::ConnectError> {
    let (sender, receiver) = channel();
    let config = ClientConfig { data: data.to_vec(), ..ClientConfig::default() };
    let client = shade_net::connect_tcp(Handle::current(), address, config, Arc::new(ClientLog(Mutex::new(sender)))).await?;
    Ok((client, receiver))
}

async fn next<T: Send + 'static>(receiver: &Receiver<T>) -> T {
    for _ in 0..500 {
        if let Ok(value) = receiver.try_recv() {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for an event");
}

async fn until<T: Send + std::fmt::Debug + 'static>(receiver: &Receiver<T>, mut matches: impl FnMut(&T) -> bool) -> T {
    loop {
        let event = next(receiver).await;
        if matches(&event) {
            return event;
        }
    }
}

fn values(values: &[Value]) -> Vec<u8> {
    encode_tuple(values).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clients_join_open_channels_and_exchange_values() {
    let (endpoint, server, address) = host(ServerConfig::default(), None);
    let chat = endpoint
        .open_channel(ChannelSpec { name: "Chat".into(), direction: ChannelDirection::Both, reliability: Reliability::Reliable, max_message: 1024 })
        .unwrap();
    let (client, remote) = join(&address, b"hello").await.unwrap();
    assert_eq!(next(&server).await, Server::Joining(client.id(), b"hello".to_vec()));
    assert_eq!(next(&server).await, Server::Joined(client.id()));
    let info = client.open_channel(ChannelRequest::new("Chat")).await.unwrap();
    assert_eq!((info.id, info.name.as_str(), info.max_message), (chat.id, "Chat", 1024));
    assert_eq!(next(&remote).await, Remote::Opened(chat.id));
    assert_eq!(next(&server).await, Server::ChannelJoined(chat.id, client.id()));
    let tuple = vec![
        Value::from("hi"),
        Value::Vector3([1.0, 2.0, 3.0]),
        Value::Table(Table::new().with("Score", 10).with("Tags", Table::array(vec!["a".into(), "b".into()]))),
        Value::Packet(Packet::encode(&Value::Table(Table::new().with("Nested", true))).unwrap()),
    ];
    assert!(client.send(chat.id, &values(&tuple)).unwrap());
    assert_eq!(next(&server).await, Server::Message(chat.id, client.id(), tuple.clone()));
    assert_eq!(endpoint.send(chat.id, Target::All, &values(&[Value::from("welcome")])).unwrap(), 1);
    assert_eq!(next(&remote).await, Remote::Message(chat.id, vec![Value::from("welcome")]));
    assert_eq!(endpoint.send(chat.id, Target::Client(client.id()), &values(&[Value::Number(5.0)])).unwrap(), 1);
    assert_eq!(next(&remote).await, Remote::Message(chat.id, vec![Value::Number(5.0)]));
    assert_eq!(endpoint.send(chat.id, Target::AllExcept(client.id()), &values(&[])).unwrap(), 0);
    let too_large = vec![0u8; 2000];
    assert_eq!(client.send(chat.id, &too_large), Err(SendError::TooLarge { size: 2000, limit: 1024 }));
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(client.rtt().is_some());
    assert!(endpoint.client_info(client.id()).unwrap().rtt.is_some());
    client.close("bye");
    assert_eq!(next(&remote).await, Remote::ChannelClosed(chat.id, ChannelCode::ConnectionClosed, "bye".into()));
    assert_eq!(next(&remote).await, Remote::Disconnected(CloseCode::Closed, "bye".into()));
    assert_eq!(next(&server).await, Server::ChannelLeft(chat.id, client.id(), ChannelCode::ConnectionClosed));
    assert_eq!(next(&server).await, Server::Left(client.id(), CloseCode::Closed, "bye".into()));
    endpoint.close("done");
    assert_eq!(next(&server).await, Server::Closed("done".into()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn channels_close_shut_down_and_report_who_left() {
    let (endpoint, server, address) = host(ServerConfig::default(), None);
    let (first, first_events) = join(&address, b"").await.unwrap();
    let (second, second_events) = join(&address, b"").await.unwrap();
    let waiting = {
        let first = first.clone();
        tokio::spawn(async move {
            let mut request = ChannelRequest::new("Lobby");
            request.wait = Duration::from_secs(5);
            first.open_channel(request).await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let lobby = endpoint
        .open_channel(ChannelSpec { name: "Lobby".into(), direction: ChannelDirection::ServerToClient, reliability: Reliability::Reliable, max_message: 512 })
        .unwrap();
    let opened = waiting.await.unwrap().unwrap();
    assert_eq!(opened.id, lobby.id);
    assert_eq!(opened.direction, ChannelDirection::ServerToClient);
    let mut mismatch = ChannelRequest::new("Lobby");
    mismatch.direction = Some(ChannelDirection::ClientToServer);
    assert_eq!(second.open_channel(mismatch).await.unwrap_err().code, ChannelCode::Mismatch);
    let mut missing = ChannelRequest::new("Nowhere");
    missing.wait = Duration::ZERO;
    assert_eq!(second.open_channel(missing).await.unwrap_err().code, ChannelCode::NotFound);
    second.open_channel(ChannelRequest::new("Lobby")).await.unwrap();
    assert_eq!(first.send(lobby.id, &values(&[])), Err(SendError::WrongDirection(ChannelDirection::ServerToClient)));
    until(&server, |event| matches!(event, Server::ChannelJoined(_, client) if *client == second.id())).await;
    assert_eq!(endpoint.members(lobby.id), vec![first.id(), second.id()]);
    assert!(second.leave(lobby.id, "done here"));
    assert_eq!(
        until(&server, |event| matches!(event, Server::ChannelLeft(..))).await,
        Server::ChannelLeft(lobby.id, second.id(), ChannelCode::Left)
    );
    assert_eq!(endpoint.members(lobby.id), vec![first.id()]);
    assert!(endpoint.remove_member(lobby.id, first.id(), "removed"));
    assert_eq!(
        until(&first_events, |event| matches!(event, Remote::ChannelClosed(..))).await,
        Remote::ChannelClosed(lobby.id, ChannelCode::Removed, "removed".into())
    );
    let party = endpoint.open_channel(ChannelSpec::new("Party")).unwrap();
    first.open_channel(ChannelRequest::new("Party")).await.unwrap();
    second.open_channel(ChannelRequest::new("Party")).await.unwrap();
    assert!(endpoint.close_channel(party.id, "party over"));
    for events in [&first_events, &second_events] {
        assert_eq!(
            until(events, |event| matches!(event, Remote::ChannelClosed(id, ..) if *id == party.id)).await,
            Remote::ChannelClosed(party.id, ChannelCode::Closed, "party over".into())
        );
    }
    assert_eq!(first.send(party.id, &values(&[])), Err(SendError::NoChannel));
    assert!(endpoint.channel_named("Party").is_none());
    endpoint.open_channel(ChannelSpec::new("Party")).unwrap();
    assert!(endpoint.open_channel(ChannelSpec::new("Party")).is_err());
    endpoint.close("bye");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kicks_rejections_and_limits() {
    let config = ServerConfig { max_clients: 2, ..ServerConfig::default() };
    let (endpoint, server, address) = host(config, Some("Bad token"));
    let denied = join(&address, b"bad").await.unwrap_err();
    assert_eq!((denied.code, denied.reason.as_str()), (CloseCode::Rejected, "Bad token"));
    let (first, first_events) = join(&address, b"ok").await.unwrap();
    let (_second, _second_events) = join(&address, b"ok").await.unwrap();
    let full = join(&address, b"ok").await.unwrap_err();
    assert_eq!(full.code, CloseCode::ServerFull);
    assert!(endpoint.kick(first.id(), CloseCode::Kicked, "Cheating"));
    assert_eq!(next(&first_events).await, Remote::Disconnected(CloseCode::Kicked, "Cheating".into()));
    let left = until(&server, |event| matches!(event, Server::Left(client, ..) if *client == first.id())).await;
    assert_eq!(left, Server::Left(first.id(), CloseCode::Kicked, "Cheating".into()));
    assert!(!first.is_connected());
    endpoint.close("Server stopping");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hosted_endpoints_are_isolated_and_close_their_ports() {
    let (red, red_events, red_address) = host(ServerConfig::default(), None);
    let (blue, blue_events, blue_address) = host(ServerConfig::default(), None);
    red.open_channel(ChannelSpec::new("Game")).unwrap();
    blue.open_channel(ChannelSpec::new("Game")).unwrap();
    let (red_client, _) = join(&red_address, b"red").await.unwrap();
    let (blue_client, blue_remote) = join(&blue_address, b"blue").await.unwrap();
    assert_eq!(next(&red_events).await, Server::Joining(red_client.id(), b"red".to_vec()));
    assert_eq!(next(&blue_events).await, Server::Joining(blue_client.id(), b"blue".to_vec()));
    let red_game = red_client.open_channel(ChannelRequest::new("Game")).await.unwrap();
    let blue_game = blue_client.open_channel(ChannelRequest::new("Game")).await.unwrap();
    red_client.send(red_game.id, &values(&[Value::from("red only")])).unwrap();
    until(&red_events, |event| matches!(event, Server::Message(..))).await;
    assert_eq!(red.clients(), vec![red_client.id()]);
    assert_eq!(blue.clients(), vec![blue_client.id()]);
    assert!(red.kick(red_client.id(), CloseCode::Kicked, "red kick"));
    blue.send(blue_game.id, Target::All, &values(&[Value::from("blue still here")])).unwrap();
    assert_eq!(
        until(&blue_remote, |event| matches!(event, Remote::Message(..))).await,
        Remote::Message(blue_game.id, vec![Value::from("blue still here")])
    );
    assert!(blue_client.is_connected());
    while blue_events.try_recv().is_ok() {}
    assert!(red_events.try_iter().all(|event| !matches!(event, Server::Message(_, _, ref values) if values[0] == Value::from("blue"))));
    red.close("red closed");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(tokio::net::TcpStream::connect(&red_address).await.is_err());
    assert!(join(&blue_address, b"again").await.is_ok());
    assert!(blue_client.is_connected());
    blue.close("blue closed");
    assert_eq!(
        until(&blue_remote, |event| matches!(event, Remote::Disconnected(..))).await,
        Remote::Disconnected(CloseCode::ServerShutdown, "blue closed".into())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn version_mismatch_and_garbage_are_refused() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (endpoint, _server, address) = host(ServerConfig::default(), None);
    let mut stream = tokio::net::TcpStream::connect(&address).await.unwrap();
    stream.write_all(&shade_net::MAGIC).await.unwrap();
    stream.write_all(&shade_net::frame::encode(&shade_net::frame::Frame::Hello { max_version: 9, min_version: 9, data: Vec::new() })).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let mut reader = shade_net::varint::Reader::new(&answer);
    let length = reader.varint().unwrap() as usize;
    match shade_net::frame::decode(reader.take(length).unwrap().to_vec()).unwrap() {
        shade_net::frame::Frame::Close { code, reason } => {
            assert_eq!(CloseCode::from_u32(code), CloseCode::VersionMismatch);
            assert!(reason.contains("versions 1 to 1"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
    let mut garbage = tokio::net::TcpStream::connect(&address).await.unwrap();
    garbage.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), garbage.read_to_end(&mut answer)).await.unwrap();
    endpoint.close("done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rate_limits_push_back_on_floods() {
    let config = ServerConfig { messages_per_second: 50, bytes_per_second: 1_000_000, ..ServerConfig::default() };
    let (endpoint, server, address) = host(config, None);
    let flood = endpoint.open_channel(ChannelSpec::new("Flood")).unwrap();
    let (client, _remote) = join(&address, b"").await.unwrap();
    client.open_channel(ChannelRequest::new("Flood")).await.unwrap();
    for index in 0..400 {
        client.send(flood.id, &values(&[Value::Number(index as f64)])).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let received = server.try_iter().filter(|event| matches!(event, Server::Message(..))).count();
    assert!(received >= 100 && received < 250, "received {received} messages in one second");
    endpoint.close("done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_streams_carry_the_protocol() {
    let (sender, events) = channel();
    let log = Arc::new(ServerLog { events: Mutex::new(sender), endpoint: Mutex::new(None), deny: None });
    let endpoint = Endpoint::new(ServerConfig::default(), log.clone(), Handle::current());
    *log.endpoint.lock() = Some(endpoint.clone());
    let voice = endpoint
        .open_channel(ChannelSpec { name: "Voice".into(), direction: ChannelDirection::Both, reliability: Reliability::Unreliable, max_message: 4000 })
        .unwrap();
    let (client_end, server_end) = TransportStream::pair(64 * 1024);
    endpoint.accept(server_end.with_address(Some("loopback://player".into())));
    let (remote_sender, _remote) = channel();
    let client = Client::connect(Handle::current(), client_end, ClientConfig::default(), Arc::new(ClientLog(Mutex::new(remote_sender)))).await.unwrap();
    let info = client.open_channel(ChannelRequest::new("Voice")).await.unwrap();
    assert_eq!(info.reliability, Reliability::Unreliable);
    let frame = vec![7u8; 320];
    client.send(voice.id, &values(&[Value::Buffer(frame.clone())])).unwrap();
    let message = until(&events, |event| matches!(event, Server::Message(..))).await;
    assert_eq!(message, Server::Message(voice.id, client.id(), vec![Value::Buffer(frame)]));
    assert_eq!(endpoint.client_info(client.id()).unwrap().address.as_deref(), Some("loopback://player"));
    endpoint.close("done");
}
