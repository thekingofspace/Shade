use std::sync::{Arc, OnceLock};

use shade_net::{ChannelCode, ChannelSpec, ClientId, CloseCode, Endpoint, JoinInfo, ServerConfig, ServerHandler, Target, decode_tuple};

struct Echo(OnceLock<Endpoint>);

impl ServerHandler for Echo {
    fn joining(&self, info: JoinInfo) {
        println!("joining {} from {}", info.client, info.address.unwrap_or_default());
        if let Some(endpoint) = self.0.get() {
            endpoint.admit(info.client);
        }
    }

    fn left(&self, client: ClientId, _admitted: bool, code: CloseCode, reason: &str) {
        println!("left {client}: {reason} ({})", code.name());
    }

    fn channel_left(&self, channel: u64, client: ClientId, code: ChannelCode, reason: &str) {
        println!("client {client} left channel {channel}: {reason} ({})", code.name());
    }

    fn message(&self, channel: u64, client: ClientId, payload: Vec<u8>) {
        println!("message from {client} on {channel}: {:?}", decode_tuple(&payload));
        if let Some(endpoint) = self.0.get() {
            let _ = endpoint.send(channel, Target::Client(client), &payload);
        }
    }
}

fn main() {
    let bind = std::env::args().nth(1).unwrap_or_else(|| String::from("127.0.0.1:7800"));
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    let handler = Arc::new(Echo(OnceLock::new()));
    let endpoint = Endpoint::new(ServerConfig::default(), handler.clone(), runtime.handle().clone());
    let _ = handler.0.set(endpoint.clone());
    endpoint.open_channel(ChannelSpec::new("Echo")).expect("open Echo");
    let address = endpoint.bind(&bind).expect("bind");
    println!("echo server listening on {address}");
    runtime.block_on(async {
        let _ = tokio::signal::ctrl_c().await;
    });
    endpoint.close("The echo server stopped");
}
