use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use shade_core::connection::{self, ClientConfig, ServerConfig};
use shade_core::extension::{HostInfo, HostKind, register_extension, set_host};
use shade_core::instance::{ClassHandle, DataModel, Instance};
use shade_core::net::NetworkRole;
use shade_core::output::OutputSink;
use shade_core::scene::SceneDirector;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};
use shade_core::sound;

use crate::capture::{CaptureHub, Settings};
use crate::client::VoiceClient;
use crate::codec::{Decoder, Encoder, FRAME, RATE, Resampler, level_of};
use crate::protocol::{Control, FLAG_END, Frame, client_frame, parse_client_frame, parse_server_frame, server_frame};
use crate::recording::{Recorder, Recording};
use crate::routing::{Router, Targets};
use crate::server::VoiceServer;
use crate::{VoiceChatExtension, VoiceRouting, VoiceTransmitMode, storage};

static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("shade-voice-test-{}-{name}-{}", std::process::id(), crate::recording::new_id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn tone(frames: usize, frequency: f32, amplitude: f32, offset: usize) -> Vec<f32> {
    (0..frames * FRAME)
        .map(|index| ((offset + index) as f32 / RATE as f32 * frequency * std::f32::consts::TAU).sin() * amplitude)
        .collect()
}

fn radio_graph() -> Arc<sound::graph::CompiledGraph> {
    use sound::graph::{NodeValue, SOUND_GRAPH_FORMAT, SoundGraph, compile};
    let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
    let voice = graph.add_node("StreamInput", [0.0, 0.0]);
    graph.set_value(voice, "Name", NodeValue::Text(String::from("Voice")));
    let band = graph.add_node("Filter", [0.0, 0.0]);
    graph.set_value(band, "Type", NodeValue::Text(String::from("BandPass")));
    graph.set_value(band, "Cutoff", NodeValue::Number(330.0));
    graph.connect(voice, "Audio", band, "Audio");
    let output = graph.add_node("Output", [0.0, 0.0]);
    graph.connect(band, "Audio", output, "Audio");
    Arc::new(compile(&graph).expect("the radio graph compiles"))
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn opus_frames_round_trip_with_loss_recovery() {
    let mut encoder = Encoder::new(32_000).unwrap();
    let mut decoder = Decoder::new().unwrap();
    let signal = tone(30, 440.0, 0.3, 0);
    let packets: Vec<Vec<u8>> = signal.chunks_exact(FRAME).map(|frame| encoder.encode(frame).unwrap()).collect();
    assert!(packets.iter().all(|packet| !packet.is_empty() && packet.len() < 400), "32 kb/s keeps 20 ms packets small");
    let mut decoded = Vec::new();
    for (index, packet) in packets.iter().enumerate() {
        if index == 10 {
            continue;
        }
        if index == 11 {
            decoded.extend(decoder.recover(packet));
        }
        decoded.extend(decoder.decode(packet));
    }
    assert_eq!(decoded.len(), signal.len());
    let level = level_of(&decoded[FRAME * 5..]);
    assert!((level - level_of(&signal)).abs() < 0.05, "decoded level {level} matches the input {}", level_of(&signal));
    assert_eq!(decoder.conceal().len(), FRAME);
    assert!(encoder.encode(&[0.0; 10]).is_err());
    assert!(level_of(&[0.0; FRAME]) < 0.01);
    assert!(level_of(&tone(1, 440.0, 1.0, 0)) > 0.9);
}

#[test]
fn resampler_converts_device_rates_to_48k() {
    let mut resampler = Resampler::new(44_100);
    let input: Vec<f32> = (0..44_100).map(|index| (index as f32 / 44_100.0 * 300.0 * std::f32::consts::TAU).sin()).collect();
    let mut output = Vec::new();
    for block in input.chunks(441) {
        resampler.process(block, &mut output);
    }
    assert!((output.len() as i64 - 48_000).abs() <= 2, "{}", output.len());
    let mut same = Resampler::new(48_000);
    let mut copy = Vec::new();
    same.process(&[0.5, -0.5], &mut copy);
    assert_eq!(copy, vec![0.5, -0.5]);
    assert_eq!(crate::codec::downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
}

#[test]
fn voice_frames_and_control_messages_round_trip() {
    let payload = client_frame(65_535, FLAG_END, 200, &[1, 2, 3]);
    let bytes = match shade_core::connection::decode_tuple(&payload).unwrap().remove(0) {
        shade_core::connection::Value::Buffer(bytes) => bytes,
        other => panic!("{other:?}"),
    };
    let frame = parse_client_frame(42, &bytes).unwrap();
    assert_eq!(frame, Frame { speaker: 42, seq: 65_535, flags: FLAG_END, level: 200, packet: vec![1, 2, 3] });
    assert!(frame.is_end());
    let relayed = server_frame(&Frame { speaker: u64::MAX - 7, ..frame.clone() });
    let bytes = match shade_core::connection::decode_tuple(&relayed).unwrap().remove(0) {
        shade_core::connection::Value::Buffer(bytes) => bytes,
        other => panic!("{other:?}"),
    };
    assert_eq!(parse_server_frame(&bytes).unwrap().speaker, u64::MAX - 7);
    assert!(parse_client_frame(1, &[9, 0, 0, 0, 0]).is_none());
    for message in [
        Control::Hello,
        Control::Join { speaker: 7, muted: true },
        Control::Leave { speaker: 9 },
        Control::Muted { speaker: 3, muted: false },
        Control::Chunk { transfer: 2, index: 1, count: 3, bytes: vec![5; 10] },
    ] {
        assert_eq!(Control::decode(&message.encode()), Some(message));
    }
    let pieces = crate::protocol::chunks(4, &vec![1u8; crate::protocol::CHUNK_SIZE * 2 + 5]);
    assert_eq!(pieces.len(), 3);
    assert!(crate::protocol::check_name("Voice").is_ok());
    assert!(crate::protocol::check_name("").is_err());
    assert!(crate::protocol::check_name(&"x".repeat(200)).is_err());
}

#[test]
fn routing_follows_mode_mutes_groups_and_listener_lists() {
    let mut router = Router::new(VoiceRouting::Everyone);
    for client in [1, 2, 3] {
        router.add(client);
    }
    assert_eq!(router.targets(1), Targets::AllExcept(1));
    assert!(router.can_hear(2, 1) && !router.can_hear(1, 1));
    router.set_muted(1, true);
    assert_eq!(router.targets(1), Targets::Nobody);
    assert!(!router.can_hear(2, 1));
    router.set_muted(1, false);
    router.set_deafened(3, true);
    assert_eq!(router.targets(1), Targets::Some(vec![2]));
    router.set_deafened(3, false);
    router.mode = VoiceRouting::Groups;
    router.set_group(1, Some(String::from("Red")));
    router.set_group(2, Some(String::from("Red")));
    router.set_group(3, Some(String::from("Blue")));
    assert_eq!(router.targets(1), Targets::Some(vec![2]));
    assert_eq!(router.targets(3), Targets::Nobody);
    router.set_listeners(3, Some(vec![1, 3]));
    assert_eq!(router.targets(3), Targets::Some(vec![1, 3]), "an explicit list can include the speaker for an echo test");
    router.set_listeners(3, None);
    router.mode = VoiceRouting::Filter;
    assert_eq!(router.targets(1), Targets::Nobody);
    router.set_filter_results(HashSet::from([(1, 3)]));
    assert_eq!(router.targets(1), Targets::Some(vec![3]));
    router.mode = VoiceRouting::Manual;
    assert_eq!(router.targets(1), Targets::Nobody);
    router.set_listeners(1, Some(vec![2]));
    assert_eq!(router.targets(1), Targets::Some(vec![2]));
    router.remove(2);
    assert_eq!(router.targets(1), Targets::Nobody);
    assert_eq!(router.members(), vec![1, 3]);
    assert_eq!(router.pairs().len(), 2);
}

#[test]
fn recorders_keep_pauses_and_stop_at_their_limit() {
    let mut encoder = Encoder::new(32_000).unwrap();
    let packet = encoder.encode(&tone(1, 300.0, 0.3, 0)).unwrap();
    let recorder = Recorder::new(5, Some(String::from("take")), 0.2);
    assert!(recorder.push(65_534, &packet).is_none());
    assert!(recorder.push(65_535, &packet).is_none());
    assert!(recorder.push(65_535, &packet).is_none(), "duplicates are ignored");
    assert!(recorder.push(2, &packet).is_none(), "seq wraps; the two missing frames become silence");
    assert!((recorder.duration() - 0.1).abs() < 1e-9);
    let finished = recorder.push(8, &packet).expect("the limit stops the recorder");
    assert_eq!(finished.packets.len(), 10);
    assert_eq!(finished.id(), "take");
    assert_eq!(finished.speaker, 5);
    assert!(!recorder.is_recording());
    let (again, stopped) = recorder.stop();
    assert!(!stopped && Arc::ptr_eq(&again, &finished));
}

#[test]
fn recordings_save_as_ogg_opus_and_load_by_id() {
    let mut encoder = Encoder::new(24_000).unwrap();
    let packets: Vec<Vec<u8>> = tone(50, 500.0, 0.25, 0).chunks_exact(FRAME).map(|frame| encoder.encode(frame).unwrap()).collect();
    let recording = Recording::new(String::from("Greeting/ä 1"), 77, packets.clone());
    assert!((recording.duration() - (1.0 - recording.pre_skip as f64 / RATE as f64)).abs() < 1e-6);
    let file = recording.to_ogg().unwrap();
    assert_eq!(&file[..4], b"OggS");
    let parsed = Recording::from_ogg(&file, None).unwrap();
    assert_eq!(parsed.packets, packets);
    assert_eq!((parsed.id(), parsed.speaker, parsed.created), (recording.id(), 77, recording.created));
    assert_eq!(parsed.samples, recording.samples);
    let root = scratch("storage");
    let saved = storage::save(&root, &recording, "Greeting/ä 1").unwrap();
    assert!(saved.starts_with(&root) && saved.extension().unwrap() == "opus");
    storage::save(&root, &recording, "greeting/ä 1").unwrap();
    assert_eq!(storage::list(&root), vec![String::from("Greeting/ä 1"), String::from("greeting/ä 1")], "ids are case-sensitive on every OS");
    let loaded = storage::load(&root, "Greeting/ä 1").unwrap().unwrap();
    assert_eq!(loaded.packets, packets);
    assert!(storage::load(&root, "missing").unwrap().is_none());
    assert!(storage::delete(&root, "greeting/ä 1").unwrap());
    assert!(!storage::delete(&root, "greeting/ä 1").unwrap());
    assert!(storage::path_of(&root, "").is_err());
    assert!(storage::path_of(&root, &"x".repeat(101)).is_err());
    assert!(Recording::from_ogg(b"not a file", None).is_err());
    assert_eq!(storage::root_for(&root, true), root.join(".shade").join("voice-recordings"));
    assert_eq!(storage::root_for(&root, false), root.join("voice-recordings"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn capture_gates_by_mode_and_reports_the_local_speaker() {
    let _serial = SERIAL.lock();
    let capture = CaptureHub::new();
    capture.begin(RATE, String::from("Synthetic"));
    capture.set_settings(Settings { mode: VoiceTransmitMode::VoiceActivation, threshold: 0.3, bitrate: 24_000 });
    let local = capture.local();
    let recorder = local.start_recording(None, 10.0).unwrap();
    capture.feed(&vec![0.0; FRAME * 5], 1);
    assert!(!capture.is_transmitting() && !local.is_speaking());
    capture.feed(&tone(5, 440.0, 0.3, 0), 1);
    assert!(capture.is_transmitting() && local.is_speaking());
    assert!(capture.level() > 0.6, "{}", capture.level());
    capture.feed(&vec![0.0; FRAME * 25], 1);
    assert!(!capture.is_transmitting(), "the hangover ends after 400 ms of quiet");
    capture.set_settings(Settings { mode: VoiceTransmitMode::PushToTalk, threshold: 0.3, bitrate: 24_000 });
    capture.feed(&tone(3, 440.0, 0.3, 0), 1);
    assert!(!capture.is_transmitting());
    capture.set_push_to_talk(true);
    capture.feed(&vec![0.0; FRAME], 1);
    assert!(capture.is_transmitting());
    local.set_muted(true);
    capture.feed(&tone(2, 440.0, 0.3, 0), 1);
    assert!(!capture.is_transmitting(), "a muted local speaker never transmits");
    local.set_muted(false);
    capture.set_push_to_talk(false);
    capture.feed(&tone(1, 440.0, 0.3, 0), 1, );
    let (recording, stopped) = recorder.stop();
    assert!(stopped);
    assert!(recording.packets.len() >= 26, "{} packets, pauses filled", recording.packets.len());
    capture.stop();
    assert!(!capture.is_open());
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    shade_core::tasks::async_runtime().block_on(future)
}

fn feed_live(capture: &CaptureHub, seconds: f64, offset: &mut usize) {
    let frames = (seconds / 0.02).round() as usize;
    for _ in 0..frames / 2 {
        capture.feed(&tone(2, 330.0, 0.3, *offset), 1);
        *offset += FRAME * 2;
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[test]
fn loopback_server_relays_routes_records_and_sends_recordings() {
    let _serial = SERIAL.lock();
    let host = connection::host("127.0.0.1:0", ServerConfig::default()).unwrap();
    let address = host.address();
    let server = VoiceServer::open(&host, String::from("Voice"), VoiceRouting::Everyone, 0.0).unwrap();
    assert!(VoiceServer::open(&host, String::from("Voice"), VoiceRouting::Everyone, 0.0).is_err());
    let ann = block_on(connection::connect(&address, ClientConfig::default())).unwrap();
    let bob = block_on(connection::connect(&address, ClientConfig::default())).unwrap();
    let ann_voice = block_on(VoiceClient::open(ann.clone(), String::from("Voice"), Duration::from_secs(5), true, false)).unwrap();
    let bob_voice = block_on(VoiceClient::open(bob.clone(), String::from("Voice"), Duration::from_secs(5), false, false)).unwrap();
    let ann_id = ann.client_id().unwrap();
    let bob_id = bob.client_id().unwrap();
    wait_for("both clients to join", || server.members() == {
        let mut ids = vec![ann_id, bob_id];
        ids.sort();
        ids
    });
    wait_for("the rosters", || bob_voice.speaker(ann_id).is_some() && ann_voice.speaker(bob_id).is_some());
    let heard = bob_voice.speaker(ann_id).unwrap();
    assert_eq!(heard.id, ann_id, "frames and rosters carry the ConnectionService client id");
    let received = Arc::new(AtomicUsize::new(0));
    let counter = received.clone();
    let _binding = bob_voice.signals.recording_received.signal.bind_native(None, move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    let speaker_sound = Instance::new_of(&shade_core::instance::sound::SOUND);
    heard.bind_sound(&speaker_sound).unwrap();
    assert!(sound::bound_stream(&speaker_sound).is_some());
    let radio = Instance::new_of(&shade_core::instance::sound::WIRED_SOUND);
    heard.bind_graph_input(&radio, "Voice").unwrap();
    heard.bind_graph_input(&radio, "Voice").unwrap();
    assert!(heard.bind_graph_input(&speaker_sound, "Voice").is_err(), "graph inputs belong to WiredSounds");
    assert!(heard.bind_graph_input(&radio, " ").is_err());
    assert_eq!(sound::bound_graph_inputs(&radio), vec![String::from("Voice")]);
    let graph = radio_graph();
    assert_eq!(graph.inputs, vec![String::from("Voice")]);
    let mut radio_player = sound::graph::GraphPlayer::new(graph, RATE as f32, &HashMap::new());
    radio_player.connect_inputs_of(&radio);
    let capture = CaptureHub::new();
    capture.set_settings(Settings { mode: VoiceTransmitMode::Open, threshold: 0.3, bitrate: 32_000 });
    capture.attach(&ann_voice);
    capture.begin(RATE, String::from("Synthetic"));
    let server_take = server.start_recording(ann_id, Some(String::from("server-take")), 30.0).unwrap();
    let bob_take = heard.start_recording(Some(String::from("bob-take")), 30.0).unwrap();
    let mut offset = 0;
    feed_live(&capture, 0.6, &mut offset);
    wait_for("Bob to hear Ann", || heard.is_speaking() && heard.level() > 0.5);
    wait_for("the server to see Ann speaking", || server.is_speaking(ann_id));
    let bound = sound::bound_stream(&speaker_sound).unwrap();
    wait_for("decoded audio in the bound Sound's stream", || bound.buffered_frames() > RATE as usize / 4);
    assert!(!server.is_speaking(bob_id));
    let fed = sound::graph_input_stream(&radio, "Voice").expect("the speaker feeds the radio's StreamInput");
    wait_for("decoded audio at the graph input", || fed.buffered_frames() > RATE as usize / 4);
    let rendered: Vec<f32> = (0..RATE as usize / 4).map(|_| radio_player.next_frame()[0]).collect();
    assert!(rms(&rendered[RATE as usize / 10..]) > 0.05, "Ann's voice comes out of the graph's band-pass: rms {}", rms(&rendered[RATE as usize / 10..]));
    assert!(fed.consumed_frames() >= RATE as u64 / 5, "the graph read the voice: {}", fed.consumed_frames());
    assert_eq!(heard.graph_inputs().len(), 1);

    capture.stop();
    wait_for("the end of Ann's talk spurt", || !heard.is_speaking() && !server.is_speaking(ann_id));
    let (server_recording, _) = server_take.stop();
    let (bob_recording, _) = bob_take.stop();
    assert!(server_recording.duration() > 0.4, "server recorded {} s", server_recording.duration());
    assert_eq!(server_recording.speaker, ann_id);
    assert!(bob_recording.packets.len() + 3 >= server_recording.packets.len(), "{} vs {}", bob_recording.packets.len(), server_recording.packets.len());
    let root = scratch("loopback");
    storage::save(&root, &server_recording, "server-take").unwrap();
    let restored = storage::load(&root, "server-take").unwrap().unwrap();
    assert_eq!(restored.packets, server_recording.packets);
    assert_eq!(server.send_recording(&restored, Some(vec![bob_id])).unwrap(), 1);
    wait_for("Bob to receive the recording", || received.load(Ordering::SeqCst) == 1);

    server.set_muted(ann_id, true);
    wait_for("Ann to learn she is muted", || ann_voice.is_muted() && heard.is_muted_by_server());
    let before = bound.buffered_frames();
    capture.begin(RATE, String::from("Synthetic"));
    feed_live(&capture, 0.3, &mut offset);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(bound.buffered_frames(), before, "a muted speaker reaches nobody");
    server.set_muted(ann_id, false);
    wait_for("the unmute", || !ann_voice.is_muted() && !heard.is_muted_by_server());

    server.set_routing(VoiceRouting::Groups);
    server.set_group(ann_id, Some(String::from("Red")));
    server.set_group(bob_id, Some(String::from("Blue")));
    assert!(!server.with_router(|router| router.can_hear(bob_id, ann_id)));
    feed_live(&capture, 0.3, &mut offset);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(bound.buffered_frames(), before, "different groups don't hear each other");
    server.set_group(bob_id, Some(String::from("Red")));
    feed_live(&capture, 0.3, &mut offset);
    wait_for("the same group to hear again", || bound.buffered_frames() > before);

    server.set_listeners(ann_id, Some(vec![ann_id]));
    feed_live(&capture, 0.3, &mut offset);
    wait_for("Ann to hear her own echo", || ann_voice.speaker(ann_id).is_some_and(|echo| echo.level() > 0.3));

    let replacement = sound::AudioStream::new(RATE);
    replacement.set_volume(0.0);
    sound::bind_graph_input(&radio, "Voice", Some(&replacement)).unwrap();
    wait_for("the speaker to let go of an input someone else took", || heard.graph_inputs().is_empty());
    assert_eq!(sound::graph_input_stream(&radio, "Voice"), Some(replacement.clone()), "the speaker never unbinds a stream it doesn't own");
    assert!(!heard.unbind_graph_input(&radio, "Voice"));
    heard.bind_graph_input(&radio, "Voice").unwrap();
    assert!(!replacement.is_bound());
    assert!(heard.unbind_graph_input(&radio, "Voice"));
    assert!(sound::graph_input_stream(&radio, "Voice").is_none());

    capture.stop();
    let _ = speaker_sound.destroy();
    server.remove(bob_id, "test over");
    wait_for("Bob to be removed", || !bob_voice.is_open() && !server.members().contains(&bob_id));
    assert!(heard.is_closed());
    server.close("done");
    wait_for("Ann's channel to close", || !ann_voice.is_open());
    host.close("done");
    let _ = std::fs::remove_dir_all(root);
}

struct Peer {
    runtime: ScriptRuntime,
    output: OutputSink,
    root: PathBuf,
}

impl Peer {
    fn server(hub: &shade_core::net::NetworkHub) -> Self {
        let output = OutputSink::new();
        let root = scratch("server");
        let runtime = ScriptRuntime::new(
            shade_core::instance::game::new_server_game(),
            RuntimeConfig::new(root.clone(), output.clone(), SceneDirector::default()).with_role(NetworkRole::Server).with_network(Some(hub.clone())),
        )
        .unwrap();
        Self { runtime, output, root }
    }

    fn client(name: &str) -> Self {
        let output = OutputSink::new();
        let root = scratch(name);
        let runtime = ScriptRuntime::new(
            DataModel::new(None).into_instance(),
            RuntimeConfig::new(root.clone(), output.clone(), SceneDirector::default()).with_connection(Some(shade_core::net::connection_slot(None))),
        )
        .unwrap();
        Self { runtime, output, root }
    }

    fn run(&self, source: &str) {
        self.runtime.execute("Test", source).unwrap();
    }

    fn lines(&self) -> Vec<String> {
        self.output.snapshot().into_iter().map(|entry| entry.message).collect()
    }

    fn has(&self, line: &str) -> bool {
        self.lines().iter().any(|existing| existing == line)
    }

    fn starts(&self, prefix: &str) -> Option<String> {
        self.lines().into_iter().find(|line| line.starts_with(prefix))
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn pump(peers: &[&Peer], done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        let report: Vec<Vec<String>> = peers.iter().map(|peer| peer.lines()).collect();
        assert!(Instant::now() < deadline, "timed out: {report:#?}");
        for peer in peers {
            peer.runtime.step();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn luau_voice_channels_bind_sounds_and_share_recordings() {
    let _serial = SERIAL.lock();
    let _ = register_extension(Arc::new(VoiceChatExtension));
    set_host(HostInfo::new(HostKind::Player));
    let hub = shade_core::net::NetworkHub::host("127.0.0.1:0").unwrap();
    let address = hub.local_addr().unwrap().to_string();
    let server = Peer::server(&hub);
    server.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local VoiceChatService = game:GetService("VoiceChatService")
        local server = ConnectionService:Connect()
        local voice = VoiceChatService:OpenChannel(server, { Name = "Voice", Routing = "Everyone" })
        print("server channel", typeof(voice), voice.Name, voice.Routing.Name, VoiceChatService.LocalSpeaker == nil)
        print("bad option", pcall(function() return VoiceChatService:OpenChannel(server, { Name = "Other", Timeout = 3 }) end) == false)
        voice.SpeakerJoined:BindAction("joined", function(client)
            print("joined", client.Data.Name, client.Id)
            if client.Data.Name == "Ann" then
                local recorder = voice:StartRecording(client, { Id = "ann-take", MaxDuration = 0.6 })
                recorder.Stopped:BindAction("done", function(recording)
                    print("server recorded", recording.Id, recording.SpeakerId == client.Id, recording.Duration > 0.5)
                    recording:Save()
                    print("listed", table.find(VoiceChatService:ListRecordings(), "ann-take") ~= nil)
                    print("sent", voice:SendRecording("ann-take"))
                end)
            end
        end)
        voice.SpeakingChanged:BindAction("speaking", function(client, speaking)
            print("speaking", client.Data.Name, speaking, voice:IsSpeaking(client))
        end)
        "#,
    );
    let ann = Peer::client("ann");
    ann.run(&format!(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local VoiceChatService = game:GetService("VoiceChatService")
        local connection = ConnectionService:Connect("{address}", {{ Data = {{ Name = "Ann" }} }})
        local voice = VoiceChatService:OpenChannel(connection, {{ Name = "Voice", DefaultPlayback = false }})
        print("ann channel", typeof(voice), voice.Transmit, VoiceChatService:OpenChannel(connection, {{ Name = "Voice" }}) == voice)
        VoiceChatService.TransmitMode = Enum.VoiceTransmitMode.Open
        print("mic", VoiceChatService:StartMicrophone({{ TestTone = 440 }}))
        task.wait(0.1)
        print("mic open", VoiceChatService.MicrophoneOpen, VoiceChatService.MicrophoneName, VoiceChatService.LocalSpeaker.IsLocal)
        voice.RecordingReceived:BindAction("got", function(recording)
            print("ann got", recording.Id)
        end)
        "#
    ));
    let bob = Peer::client("bob");
    bob.run(&format!(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local VoiceChatService = game:GetService("VoiceChatService")
        local connection = ConnectionService:Connect("{address}", {{ Data = {{ Name = "Bob" }} }})
        local voice = VoiceChatService:OpenChannel(connection, {{ Name = "Voice", Transmit = false, DefaultPlayback = false }})
        local sound = Instance.new("Sound")
        local radio = Instance.new("WiredSound")
        local reported = false
        voice.SpeakerAdded:BindAction("added", function(speaker)
            print("bob hears", speaker.Id, typeof(speaker), voice:GetSpeaker(speaker.Id) == speaker)
            speaker:BindSound(sound)
            print("bound", #speaker:GetSounds(), sound.Playing)
            speaker:BindGraphInput(radio, "Voice")
            print("graph bound", radio.Playing, pcall(function() speaker:BindGraphInput(sound, "Voice") end) == false)
            print("graph unbound", speaker:UnbindGraphInput(radio, "Voice"), speaker:UnbindGraphInput(radio, "Voice"))
            speaker.SpeakingChanged:BindAction("talk", function(speaking)
                if speaking and not reported then
                    reported = true
                    task.wait(0.1)
                    print("bob speaking", speaker.IsSpeaking, speaker.Level > 0.3)
                end
            end)
        end)
        voice.RecordingReceived:BindAction("got", function(recording)
            print("bob got", recording.Id, recording.Duration > 0.5)
            recording:Save("bob-copy")
            local loaded = VoiceChatService:LoadRecording("bob-copy")
            print("bob loaded", loaded ~= nil and loaded.Id, loaded ~= nil and math.abs(loaded.Duration - recording.Duration) < 1e-6)
            local copy = VoiceChatService:LoadRecordingFromBuffer(loaded:ToBuffer())
            print("buffer copy", copy.Id, copy.SpeakerId == recording.SpeakerId)
            local into = loaded:PlayInto(radio, "Voice")
            print("into", into.IsPlaying, radio:GetInputNames()[1] == nil)
            into:Stop()
            print("into stopped", into.IsPlaying)
            local playback = loaded:Play(sound)
            print("playing", playback.IsPlaying, playback.Recording == loaded)
            print("deleted", VoiceChatService:DeleteRecording("bob-copy"), VoiceChatService:LoadRecording("bob-copy") == nil)
        end)
        "#
    ));
    pump(&[&server, &ann, &bob], || bob.starts("playing").is_some() && bob.starts("deleted").is_some() && ann.has("ann got ann-take") && bob.starts("bob speaking").is_some());
    let server_lines = server.lines();
    let ann_id = server.starts("joined Ann ").expect("Ann joined").trim_start_matches("joined Ann ").to_string();
    for expected in [
        "server channel VoiceServerChannel Voice Everyone true",
        "bad option true",
        "speaking Ann true true",
        "server recorded ann-take true true",
        "listed true",
        "sent 2",
    ] {
        assert!(server_lines.iter().any(|line| line == expected), "missing {expected:?} in {server_lines:#?}");
    }
    assert!(server.starts("joined Bob ").is_some());
    let ann_lines = ann.lines();
    for expected in ["ann channel VoiceClientChannel true true", "mic Test tone 440 Hz", "mic open true Test tone 440 Hz true", "ann got ann-take"] {
        assert!(ann_lines.iter().any(|line| line == expected), "missing {expected:?} in {ann_lines:#?}");
    }
    let bob_lines = bob.lines();
    for expected in [
        format!("bob hears {ann_id} VoiceSpeaker true"),
        String::from("bound 1 true"),
        String::from("graph bound true true"),
        String::from("graph unbound true false"),
        String::from("into true true"),
        String::from("into stopped false"),
        String::from("bob speaking true true"),
        String::from("bob got ann-take true"),
        String::from("bob loaded bob-copy true"),
        String::from("buffer copy bob-copy true"),
        String::from("playing true true"),
        String::from("deleted true true"),
    ] {
        assert!(bob_lines.iter().any(|line| *line == expected), "missing {expected:?} in {bob_lines:#?}");
    }
    assert!(server.root.join("voice-recordings").read_dir().unwrap().count() == 1);
    ann.run(r#"game:GetService("VoiceChatService"):StopMicrophone()"#);
    pump(&[&server, &ann, &bob], || server.has("speaking Ann false false"));
    drop(bob);
    drop(ann);
    drop(server);
    hub.shutdown();
}

#[test]
fn luau_types_cover_the_service_and_its_objects() {
    let _ = register_extension(Arc::new(VoiceChatExtension));
    let types = shade_core::typedefs::generate();
    for needle in [
        "declare extern type VoiceSpeaker with",
        "declare extern type VoiceServerChannel with",
        "declare extern type VoiceClientChannel with",
        "declare extern type VoiceRecording with",
        "function OpenChannel(self, connection: ClientConnection, options: VoiceChannelOptions?): VoiceClientChannel",
        "function StartMicrophone(self, options: VoiceMicrophoneOptions?): string",
        "function BindGraphInput(self, wiredSound: Instance, input: string): ()",
        "function PlayInto(self, wiredSound: Instance, input: string, volume: number?): VoicePlayback",
        "function GetInputNames(self): { string }",
        "declare extern type EnumVoiceRouting extends EnumItem with end",
        "declare extern type EnumVoiceTransmitMode extends EnumItem with end",
    ] {
        assert!(types.contains(needle), "types.d.luau lacks {needle:?}");
    }
    let class = types.find("declare extern type VoiceChatService extends ServiceInstance with").expect("VoiceChatService is declared");
    let body = &types[class..class + types[class..].find("\nend").unwrap()];
    for member in ["TransmitMode: EnumVoiceTransmitMode", "ActivationThreshold: number", "MicrophoneOpen: boolean", "LocalSpeaker: VoiceSpeaker"] {
        assert!(body.contains(member), "VoiceChatService lacks {member:?} in {body}");
    }
    assert!(types.find("declare extern type ServerConnection with").unwrap() < types.find("declare extern type VoiceServerChannel with").unwrap());
}
