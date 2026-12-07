use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
pub const SOCKET_COUNT: u32 = 10;
const MAX_FRAME: usize = 256 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(5);

pub trait Pipe: Read + Write + Send {}

impl<T: Read + Write + Send> Pipe for T {}

pub fn encode(op: u32, payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

pub fn read_frame(reader: &mut dyn Read) -> io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Discord sent an oversized frame"));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

pub fn unix_candidates(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for name in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(value) = env(name).filter(|value| !value.trim().is_empty()) {
            let root = PathBuf::from(value.trim());
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    if !roots.contains(&PathBuf::from("/tmp")) {
        roots.push(PathBuf::from("/tmp"));
    }
    let folders = [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/com.discordapp.DiscordPTB",
        "app/dev.vencord.Vesktop",
        ".flatpak/com.discordapp.Discord/xdg-run",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
        "snap.discord",
        "snap.discord-canary",
    ];
    let mut paths = Vec::new();
    for index in 0..SOCKET_COUNT {
        for root in &roots {
            for folder in folders {
                let base = if folder.is_empty() { root.clone() } else { root.join(folder) };
                paths.push(base.join(format!("discord-ipc-{index}")));
            }
        }
    }
    paths
}

pub fn windows_candidates() -> Vec<PathBuf> {
    (0..SOCKET_COUNT).map(|index| PathBuf::from(format!(r"\\?\pipe\discord-ipc-{index}"))).collect()
}

pub fn candidates() -> Vec<PathBuf> {
    if cfg!(windows) { windows_candidates() } else { unix_candidates(&|name| std::env::var(name).ok()) }
}

pub type Probe = Box<dyn FnMut() -> bool + Send>;

pub struct Connection {
    pub pipe: Box<dyn Pipe>,
    pub probe: Option<Probe>,
}

#[cfg(unix)]
pub fn open(path: &std::path::Path) -> io::Result<Connection> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let watcher = stream.try_clone()?;
    let probe: Probe = Box::new(move || peer_open(&watcher));
    Ok(Connection { pipe: Box::new(stream), probe: Some(probe) })
}

#[cfg(unix)]
fn peer_open(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut byte = 0u8;
    let received = unsafe { libc::recv(stream.as_raw_fd(), (&mut byte as *mut u8).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
    match received {
        0 => false,
        count if count > 0 => true,
        _ => matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
    }
}

#[cfg(windows)]
pub fn open(path: &std::path::Path) -> io::Result<Connection> {
    let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    Ok(Connection { pipe: Box::new(file), probe: None })
}

#[cfg(not(any(unix, windows)))]
pub fn open(_path: &std::path::Path) -> io::Result<Connection> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Discord IPC is not supported on this platform"))
}

#[derive(Debug)]
pub enum Failure {
    NotRunning,
    Rejected(String),
    Discord(String),
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRunning => formatter.write_str("Discord isn't running"),
            Self::Rejected(message) | Self::Discord(message) => formatter.write_str(message),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

pub struct Client {
    pipe: Box<dyn Pipe>,
    probe: Option<Probe>,
    nonce: u64,
    pub user: Option<String>,
}

fn close_message(value: &Value) -> String {
    match (value["code"].as_i64(), value["message"].as_str()) {
        (Some(code), Some(message)) => format!("{message} (code {code})"),
        (None, Some(message)) => message.to_string(),
        _ => String::from("Discord closed the connection"),
    }
}

impl Client {
    pub fn connect(paths: &[PathBuf], client_id: &str) -> Result<Self, Failure> {
        let mut last = Failure::NotRunning;
        for path in paths {
            if !cfg!(windows) && !path.exists() {
                continue;
            }
            match open(path) {
                Ok(connection) => match Self::handshake(connection, client_id) {
                    Ok(client) => return Ok(client),
                    Err(Failure::Rejected(message)) => return Err(Failure::Rejected(message)),
                    Err(error) => last = error,
                },
                Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {}
                Err(error) => last = Failure::Io(error),
            }
        }
        Err(last)
    }

    pub fn handshake(connection: Connection, client_id: &str) -> Result<Self, Failure> {
        let Connection { mut pipe, probe } = connection;
        pipe.write_all(&encode(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id })))?;
        loop {
            let (op, value) = read_frame(&mut pipe)?;
            match op {
                OP_FRAME if value["evt"] == "READY" => {
                    let user = value["data"]["user"]["global_name"].as_str().or_else(|| value["data"]["user"]["username"].as_str()).map(str::to_string);
                    return Ok(Self { pipe, probe, nonce: 0, user });
                }
                OP_CLOSE => return Err(Failure::Rejected(close_message(&value))),
                OP_PING => pipe.write_all(&encode(OP_PONG, &value))?,
                _ => {}
            }
        }
    }

    pub fn alive(&mut self) -> bool {
        self.probe.as_mut().is_none_or(|probe| probe())
    }

    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<(), Failure> {
        self.nonce += 1;
        let nonce = format!("shade-{}-{}", std::process::id(), self.nonce);
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": nonce,
        });
        self.pipe.write_all(&encode(OP_FRAME, &payload))?;
        loop {
            let (op, value) = read_frame(&mut self.pipe)?;
            match op {
                OP_FRAME if value["nonce"] == nonce.as_str() => {
                    if value["evt"] == "ERROR" {
                        let message = value["data"]["message"].as_str().unwrap_or("unknown error");
                        return Err(Failure::Discord(message.to_string()));
                    }
                    return Ok(());
                }
                OP_CLOSE => return Err(Failure::Io(io::Error::new(io::ErrorKind::ConnectionAborted, close_message(&value)))),
                OP_PING => self.pipe.write_all(&encode(OP_PONG, &value))?,
                _ => {}
            }
        }
    }
}
