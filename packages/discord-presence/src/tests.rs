use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shade_core::mlua::Lua;

use crate::activity::{check_application_id, from_table};
use crate::ipc::{OP_FRAME, OP_HANDSHAKE, encode, read_frame, unix_candidates, windows_candidates};

const APP: &str = "123456789012345678";

#[test]
fn frames_round_trip() {
    let payload = json!({ "v": 1, "client_id": APP });
    let frame = encode(OP_HANDSHAKE, &payload);
    assert_eq!(&frame[..4], &0u32.to_le_bytes());
    assert_eq!(u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]) as usize, frame.len() - 8);
    let (op, value) = read_frame(&mut frame.as_slice()).unwrap();
    assert_eq!((op, value), (OP_HANDSHAKE, payload));
    let mut oversized = Vec::new();
    oversized.extend_from_slice(&OP_FRAME.to_le_bytes());
    oversized.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(read_frame(&mut oversized.as_slice()).is_err());
}

#[test]
fn socket_candidates_cover_runtime_dir_flatpak_snap_and_tmp() {
    let paths = unix_candidates(&|name| match name {
        "XDG_RUNTIME_DIR" => Some(String::from("/run/user/1000")),
        "TMPDIR" => Some(String::from("/run/user/1000")),
        _ => None,
    });
    let expected = [
        "/run/user/1000/discord-ipc-0",
        "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0",
        "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0",
        "/run/user/1000/snap.discord/discord-ipc-0",
        "/tmp/discord-ipc-0",
        "/run/user/1000/discord-ipc-9",
    ];
    for path in expected {
        assert!(paths.contains(&PathBuf::from(path)), "missing {path}");
    }
    assert_eq!(paths.iter().filter(|path| path.ends_with("discord-ipc-0")).count(), 18);
    assert_eq!(paths[0], PathBuf::from("/run/user/1000/discord-ipc-0"));
    assert_eq!(windows_candidates()[0], PathBuf::from(r"\\?\pipe\discord-ipc-0"));
}

#[test]
fn application_ids_are_checked() {
    assert!(check_application_id("").unwrap_err().contains("ApplicationId first"));
    assert!(check_application_id("abc").is_err());
    assert!(check_application_id("12345").is_err());
    assert!(check_application_id(APP).is_ok());
}

#[test]
fn activity_tables_become_discord_json() {
    let lua = Lua::new();
    let table = lua
        .load(
            r#"return {
                Details = "Exploring",
                State = "  In the caves  ",
                LargeImage = "cave",
                LargeText = "Crystal Caves",
                SmallImage = "torch",
                SmallText = string.rep("x", 200),
                Elapsed = true,
                PartySize = 2,
                PartyMax = 4,
                Buttons = { { Label = "Play", Url = "https://example.com/play" } },
            }"#,
        )
        .eval()
        .unwrap();
    let activity = from_table(&table, 1000, &|now| now - 10).unwrap();
    assert_eq!(activity["details"], "Exploring");
    assert_eq!(activity["state"], "In the caves");
    assert_eq!(activity["assets"]["large_image"], "cave");
    assert_eq!(activity["assets"]["small_text"].as_str().unwrap().len(), 128);
    assert_eq!(activity["timestamps"]["start"], 990);
    assert_eq!(activity["party"]["size"], json!([2, 4]));
    assert_eq!(activity["buttons"], json!([{ "label": "Play", "url": "https://example.com/play" }]));
    let explicit = from_table(&lua.load("return { StartTimestamp = 1700000000000, EndTimestamp = 1700000600, Elapsed = true }").eval().unwrap(), 5, &|_| 1).unwrap();
    assert_eq!(explicit["timestamps"], json!({ "start": 1700000000, "end": 1700000600 }));
    assert_eq!(from_table(&lua.create_table().unwrap(), 0, &|now| now).unwrap(), json!({}));
    for (source, message) in [
        ("return { Detail = 'typo' }", "unknown activity field"),
        ("return { Details = {} }", "must be a string"),
        ("return { Elapsed = 1 }", "must be a boolean"),
        ("return { Buttons = { {Label='a', Url='https://a'}, {Label='b', Url='https://b'}, {Label='c', Url='https://c'} } }", "at most 2"),
        ("return { Buttons = { {Label='a', Url='ftp://a'} } }", "http(s)"),
        ("return { PartySize = 1 }", "go together"),
    ] {
        let table = lua.load(source).eval().unwrap();
        let error = from_table(&table, 0, &|now| now).unwrap_err().to_string();
        assert!(error.contains(message), "{source}: {error}");
    }
}

#[cfg(unix)]
mod fake_discord {
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::thread::JoinHandle;

    use super::*;
    use crate::ipc::{OP_CLOSE, open};
    use crate::worker::{Command, Message, Wanted, spawn_with};

    static SOCKET: OnceLock<PathBuf> = OnceLock::new();
    static REJECT_SOCKET: OnceLock<PathBuf> = OnceLock::new();

    fn socket() -> Vec<PathBuf> {
        SOCKET.get().cloned().into_iter().collect()
    }

    fn reject_socket() -> Vec<PathBuf> {
        REJECT_SOCKET.get().cloned().into_iter().collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("shade-discord-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    type Log = Arc<Mutex<Vec<(u32, Value)>>>;

    fn serve(path: PathBuf, log: Log, frames: usize, reject: bool) -> JoinHandle<()> {
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (op, hello) = read_frame(&mut stream).unwrap();
            log.lock().unwrap().push((op, hello));
            use std::io::Write;
            if reject {
                stream.write_all(&encode(OP_CLOSE, &json!({ "code": 4000, "message": "Invalid Client ID" }))).unwrap();
                return;
            }
            stream.write_all(&encode(OP_FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "user": { "username": "tester" } } }))).unwrap();
            for _ in 0..frames {
                let Ok((op, value)) = read_frame(&mut stream) else {
                    return;
                };
                log.lock().unwrap().push((op, value.clone()));
                let reply = json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": value["nonce"], "data": {} });
                stream.write_all(&encode(OP_FRAME, &reply)).unwrap();
            }
        })
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn set(details: &str) -> Command {
        Command::Set(Wanted { application_id: APP.to_string(), activity: Some(json!({ "details": details })) })
    }

    #[test]
    fn worker_waits_for_discord_sends_activities_and_reconnects() {
        let folder = scratch("ipc");
        let path = folder.join("discord-ipc-0");
        SOCKET.set(path.clone()).unwrap();
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        let worker = spawn_with(socket, Duration::from_millis(50));
        let mut messages = Vec::new();
        worker.sender.send(set("Waiting")).unwrap();
        wait_for("the not-running warning", || {
            messages.extend(worker.shared.drain());
            messages.iter().any(|message| matches!(message, Message::Warning(text) if text.contains("Discord isn't running")))
        });
        assert!(!worker.shared.connected.load(Ordering::Acquire));

        let log: Log = Arc::default();
        let server = serve(path.clone(), log.clone(), 2, false);
        wait_for("the first activity", || log.lock().unwrap().len() >= 2);
        wait_for("Connected", || worker.shared.connected.load(Ordering::Acquire));
        {
            let log = log.lock().unwrap();
            assert_eq!(log[0], (OP_HANDSHAKE, json!({ "v": 1, "client_id": APP })));
            assert_eq!(log[1].1["cmd"], "SET_ACTIVITY");
            assert_eq!(log[1].1["args"]["pid"], std::process::id());
            assert_eq!(log[1].1["args"]["activity"], json!({ "details": "Waiting" }));
        }
        worker.sender.send(Command::Clear).unwrap();
        wait_for("the clear", || log.lock().unwrap().len() >= 3);
        assert_eq!(log.lock().unwrap()[2].1["args"]["activity"], Value::Null);
        server.join().unwrap();
        messages.extend(worker.shared.drain());
        assert!(messages.iter().any(|message| matches!(message, Message::Info(text) if text.contains("as tester"))), "{messages:?}");

        worker.sender.send(set("Back")).unwrap();
        wait_for("the lost-connection warning", || {
            messages.extend(worker.shared.drain());
            messages.iter().any(|message| matches!(message, Message::Warning(text) if text.contains("Lost the connection")))
        });
        wait_for("Connected to drop", || !worker.shared.connected.load(Ordering::Acquire));
        let again: Log = Arc::default();
        let server = serve(path.clone(), again.clone(), 1, false);
        wait_for("the activity after reconnecting", || again.lock().unwrap().len() >= 2);
        assert_eq!(again.lock().unwrap()[1].1["args"]["activity"], json!({ "details": "Back" }));
        wait_for("Connected again", || worker.shared.connected.load(Ordering::Acquire));
        server.join().unwrap();
        wait_for("the closed connection to be noticed without a command", || !worker.shared.connected.load(Ordering::Acquire));
        let restarted: Log = Arc::default();
        let server = serve(path.clone(), restarted.clone(), 1, false);
        wait_for("the activity to be shown again after Discord restarts", || restarted.lock().unwrap().len() >= 2);
        assert_eq!(restarted.lock().unwrap()[1].1["args"]["activity"], json!({ "details": "Back" }));
        server.join().unwrap();
        worker.sender.send(Command::Stop).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn rejected_application_ids_warn_once() {
        let folder = scratch("reject");
        let path = folder.join("discord-ipc-0");
        REJECT_SOCKET.set(path.clone()).unwrap();
        let log: Log = Arc::default();
        let server = serve(path.clone(), log.clone(), 0, true);
        let worker = spawn_with(reject_socket, Duration::from_millis(50));
        worker.sender.send(set("Hi")).unwrap();
        let mut messages = Vec::new();
        wait_for("the refusal", || {
            messages.extend(worker.shared.drain());
            messages.iter().any(|message| matches!(message, Message::Warning(text) if text.contains("refused ApplicationId") && text.contains("Invalid Client ID")))
        });
        server.join().unwrap();
        assert!(!worker.shared.connected.load(Ordering::Acquire));
        assert!(open(&folder.join("missing")).is_err());
        worker.sender.send(Command::Stop).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
