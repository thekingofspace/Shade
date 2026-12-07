use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use shade_core::crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};

use crate::ipc::{Client, Failure};

const RETRY: Duration = Duration::from_secs(5);
const RATE_WINDOW: Duration = Duration::from_secs(20);
const RATE_LIMIT: usize = 5;
const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub application_id: String,
    pub activity: Option<Value>,
}

pub enum Command {
    Set(Wanted),
    Clear,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Info(String),
    Warning(String),
}

#[derive(Default)]
pub struct Shared {
    pub connected: AtomicBool,
    pub messages: Mutex<Vec<Message>>,
}

impl Shared {
    fn say(&self, message: Message) {
        if let Ok(mut messages) = self.messages.lock() {
            messages.push(message);
        }
    }

    pub fn drain(&self) -> Vec<Message> {
        self.messages.lock().map(|mut messages| std::mem::take(&mut *messages)).unwrap_or_default()
    }
}

pub struct Worker {
    pub sender: Sender<Command>,
    pub shared: Arc<Shared>,
}

pub fn spawn(candidates: fn() -> Vec<PathBuf>) -> Worker {
    spawn_with(candidates, RETRY)
}

pub fn spawn_with(candidates: fn() -> Vec<PathBuf>, retry: Duration) -> Worker {
    let (sender, receiver) = unbounded();
    let shared = Arc::new(Shared::default());
    let state = shared.clone();
    let started = std::thread::Builder::new().name(String::from("shade-discord")).spawn(move || run(receiver, &state, candidates, retry));
    if let Err(error) = started {
        shared.say(Message::Warning(format!("DiscordService could not start its thread: {error}")));
    }
    Worker { sender, shared }
}

struct Session {
    client: Client,
    application_id: String,
}

fn run(receiver: Receiver<Command>, shared: &Shared, candidates: fn() -> Vec<PathBuf>, retry: Duration) {
    let mut wanted: Option<Wanted> = None;
    let mut shown: Option<Option<Value>> = None;
    let mut session: Option<Session> = None;
    let mut retry_at = Instant::now();
    let mut sends: VecDeque<Instant> = VecDeque::new();
    let mut warned_missing = false;
    let mut rejected: Option<String> = None;
    let mut wait = IDLE;
    loop {
        let mut commands = Vec::new();
        let timeout = if session.is_some() { wait.min(retry) } else { wait };
        match receiver.recv_timeout(timeout) {
            Ok(command) => commands.push(command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        commands.extend(receiver.try_iter());
        for command in commands {
            match command {
                Command::Set(next) => {
                    if wanted.as_ref().map(|current| &current.application_id) != Some(&next.application_id) {
                        warned_missing = false;
                    }
                    wanted = Some(next);
                }
                Command::Clear => {
                    if let Some(current) = wanted.as_mut() {
                        current.activity = None;
                    }
                }
                Command::Stop => return,
            }
        }
        wait = IDLE;
        if session.as_mut().is_some_and(|active| !active.client.alive()) {
            shared.say(Message::Warning(String::from("Lost the connection to Discord; DiscordService reconnects when it is back")));
            session = None;
            shown = None;
            shared.connected.store(false, Ordering::Release);
            retry_at = Instant::now();
            warned_missing = true;
        }
        let Some(target) = wanted.clone() else {
            continue;
        };
        let now = Instant::now();
        if session.as_ref().is_some_and(|session| session.application_id != target.application_id) {
            session = None;
            shown = None;
            shared.connected.store(false, Ordering::Release);
        }
        if session.is_none() {
            if target.activity.is_none() || rejected.as_deref() == Some(target.application_id.as_str()) {
                continue;
            }
            if now < retry_at {
                wait = retry_at - now;
                continue;
            }
            match Client::connect(&candidates(), &target.application_id) {
                Ok(client) => {
                    let who = client.user.as_deref().map(|user| format!(" as {user}")).unwrap_or_default();
                    shared.say(Message::Info(format!("DiscordService connected to Discord{who}")));
                    session = Some(Session { client, application_id: target.application_id.clone() });
                    shown = None;
                    warned_missing = false;
                    shared.connected.store(true, Ordering::Release);
                }
                Err(Failure::Rejected(message)) => {
                    shared.say(Message::Warning(format!("Discord refused ApplicationId {}: {message}. Check DiscordService.ApplicationId.", target.application_id)));
                    rejected = Some(target.application_id.clone());
                    continue;
                }
                Err(error) => {
                    if !warned_missing {
                        let detail = match error {
                            Failure::NotRunning => String::from("Discord isn't running"),
                            other => format!("Discord isn't reachable ({other})"),
                        };
                        shared.say(Message::Warning(format!("{detail}; DiscordService will show the activity once it starts")));
                        warned_missing = true;
                    }
                    retry_at = now + retry;
                    wait = retry;
                    continue;
                }
            }
        }
        if shown.as_ref() == Some(&target.activity) {
            continue;
        }
        while sends.front().is_some_and(|sent| now.duration_since(*sent) >= RATE_WINDOW) {
            sends.pop_front();
        }
        if sends.len() >= RATE_LIMIT {
            wait = sends.front().map(|oldest| (*oldest + RATE_WINDOW).saturating_duration_since(now)).unwrap_or(retry).max(Duration::from_millis(50));
            continue;
        }
        let Some(active) = session.as_mut() else {
            continue;
        };
        sends.push_back(now);
        match active.client.set_activity(target.activity.as_ref()) {
            Ok(()) => shown = Some(target.activity.clone()),
            Err(Failure::Discord(message)) => {
                shared.say(Message::Warning(format!("Discord rejected the activity: {message}")));
                shown = Some(target.activity.clone());
            }
            Err(error) => {
                shared.say(Message::Warning(format!("Lost the connection to Discord ({error}); DiscordService reconnects when it is back")));
                session = None;
                shown = None;
                shared.connected.store(false, Ordering::Release);
                retry_at = now + retry;
                wait = retry;
                warned_missing = true;
            }
        }
    }
}
