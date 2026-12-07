use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::av1::{Av1Decoder, Sent};
use super::media::{AudioCodec, AudioDecoder, Container, Layout, Matrix, Packet, Planes, downmix_weights, is_video_path, to_rgba};
use super::worker::{Event, Options, Session};
use super::{StepContext, audio_estimate, step};
use crate::instance::Instance;
use crate::instance::gui::GuiObjectState;

const OPUS_CLIP: &[u8] = include_bytes!("testdata/tiny.webm");
const VORBIS_CLIP: &[u8] = include_bytes!("testdata/tiny_vorbis.mkv");

fn clip(bytes: &[u8]) -> Arc<[u8]> {
    Arc::from(bytes.to_vec())
}

fn scratch_dir(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("shade-video-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("tiny.webm"), OPUS_CLIP).unwrap();
    directory
}

fn decode_all(bytes: &[u8]) -> Vec<(f64, Vec<u8>)> {
    let mut container = Container::open(clip(bytes)).unwrap();
    let mut decoder = Av1Decoder::new(1).unwrap();
    let mut frames = Vec::new();
    let collect = |decoder: &mut Av1Decoder, frames: &mut Vec<(f64, Vec<u8>)>| {
        while let Some(picture) = decoder.picture().unwrap() {
            let planes = picture.planes().unwrap();
            let mut rgba = vec![0u8; planes.width * planes.height * 4];
            to_rgba(&planes, &mut rgba);
            frames.push((picture.timestamp() as f64 / 1.0e6, rgba));
        }
    };
    while let Some(packet) = container.next().unwrap() {
        if let Packet::Video { time, data } = packet {
            decoder.queue(&data, (time * 1.0e6).round() as i64).unwrap();
            loop {
                let sent = decoder.send().unwrap();
                collect(&mut decoder, &mut frames);
                if matches!(sent, Sent::Consumed) && !decoder.has_pending() {
                    break;
                }
            }
        }
    }
    for _ in 0..4 {
        collect(&mut decoder, &mut frames);
    }
    frames
}

fn center(rgba: &[u8]) -> [u8; 3] {
    let index = (24 * 64 + 32) * 4;
    [rgba[index], rgba[index + 1], rgba[index + 2]]
}

fn tone_frequency(samples: &[f32], rate: f64) -> f64 {
    let left: Vec<f32> = samples.chunks_exact(2).map(|frame| frame[0]).collect();
    let body = &left[left.len() / 10..left.len() * 9 / 10];
    let crossings = body.windows(2).filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0).count();
    crossings as f64 * rate / body.len() as f64
}

#[test]
fn recognises_video_paths() {
    assert!(is_video_path("intro.webm"));
    assert!(is_video_path("videos/Intro.MKV"));
    assert!(!is_video_path("intro.mp4"));
    assert!(!is_video_path("music.ogg"));
    assert!(crate::instance::AssetFilter::Video.accepts("cutscenes/intro.webm"));
    assert_eq!(crate::assets::AssetKind::from_extension("webm"), crate::assets::AssetKind::Video);
}

#[test]
fn container_reads_tracks_length_and_keyframes() {
    let container = Container::open(clip(OPUS_CLIP)).unwrap();
    assert_eq!((container.video().width, container.video().height), (64, 48));
    let audio = container.audio().unwrap();
    assert_eq!(audio.codec, AudioCodec::Opus);
    assert_eq!(audio.rate, 48_000);
    assert!(audio.delay > 0.0);
    assert!((container.duration() - 1.0).abs() < 0.05, "{}", container.duration());
    assert!((container.frame_duration() - 0.1).abs() < 1.0e-3);
    assert_eq!(container.keyframe_before(0.3), 0.0);
    assert!((container.keyframe_before(0.75) - 0.5).abs() < 1.0e-6);
    assert!(Container::open(clip(b"not a video at all")).is_err());
}

#[test]
fn seeking_starts_at_the_keyframe_before_the_target() {
    let mut container = Container::open(clip(OPUS_CLIP)).unwrap();
    let start = container.seek(0.75).unwrap();
    assert!((start - 0.5).abs() < 1.0e-6);
    let first = std::iter::from_fn(|| container.next().unwrap()).find_map(|packet| match packet {
        Packet::Video { time, .. } => Some(time),
        Packet::Audio { .. } => None,
    });
    assert!((first.unwrap() - 0.5).abs() < 1.0e-6);
    assert_eq!(container.seek(0.2).unwrap(), 0.0);
    let first = std::iter::from_fn(|| container.next().unwrap()).find_map(|packet| match packet {
        Packet::Video { time, .. } => Some(time),
        Packet::Audio { .. } => None,
    });
    assert_eq!(first, Some(0.0));
}

#[test]
fn decodes_every_frame_with_its_colors() {
    let frames = decode_all(OPUS_CLIP);
    assert_eq!(frames.len(), 10);
    for (index, (time, rgba)) in frames.iter().enumerate() {
        assert!((time - index as f64 * 0.1).abs() < 1.0e-3, "frame {index} at {time}");
        let [red, green, blue] = center(rgba);
        if *time < 0.45 {
            assert!(red > 200 && green < 70 && blue < 70, "frame {index} should be red, got {red} {green} {blue}");
        } else {
            assert!(blue > 200 && red < 70 && green < 70, "frame {index} should be blue, got {red} {green} {blue}");
        }
    }
}

#[test]
fn opus_and_vorbis_tracks_decode_to_the_tone() {
    for (bytes, codec, rate) in [(OPUS_CLIP, AudioCodec::Opus, 48_000.0), (VORBIS_CLIP, AudioCodec::Vorbis, 44_100.0)] {
        let mut container = Container::open(clip(bytes)).unwrap();
        let track = container.audio().unwrap().clone();
        assert_eq!(track.codec, codec);
        let mut decoder = AudioDecoder::new(&track).unwrap();
        assert_eq!(decoder.rate() as f64, rate);
        let mut samples = Vec::new();
        while let Some(packet) = container.next().unwrap() {
            if let Packet::Audio { data, .. } = packet {
                decoder.decode(&data, &mut samples).unwrap();
            }
        }
        let frames = samples.len() / 2;
        assert!(frames as f64 > rate * 0.9 && (frames as f64) < rate * 1.1, "{codec:?}: {frames} frames");
        let frequency = tone_frequency(&samples, rate);
        assert!((frequency - 440.0).abs() < 15.0, "{codec:?}: {frequency} Hz");
        assert!(samples.chunks_exact(2).all(|frame| frame[0] == frame[1]));
    }
}

fn planes<'a>(luma: &'a [u8], blue: &'a [u8], red: &'a [u8], layout: Layout, bits: u32, matrix: Matrix, full_range: bool) -> Planes<'a> {
    let bytes = if bits > 8 { 2 } else { 1 };
    let (chroma_width, _) = layout.chroma_size(2, 2);
    Planes { width: 2, height: 2, layout, bits, luma, blue, red, luma_stride: 2 * bytes, chroma_stride: chroma_width.max(1) * bytes, matrix, full_range }
}

#[test]
fn converts_limited_and_full_range_yuv() {
    let mut out = [0u8; 16];
    to_rgba(&planes(&[81; 4], &[90], &[240], Layout::I420, 8, Matrix::Bt601, false), &mut out);
    assert!(out[0] >= 250 && out[1] <= 5 && out[2] <= 5 && out[3] == 255, "{out:?}");
    assert_eq!(&out[0..4], &out[12..16]);
    to_rgba(&planes(&[235; 4], &[128], &[128], Layout::I420, 8, Matrix::Bt709, false), &mut out);
    assert_eq!(&out[0..4], &[255, 255, 255, 255]);
    to_rgba(&planes(&[16; 4], &[128], &[128], Layout::I420, 8, Matrix::Bt709, false), &mut out);
    assert_eq!(&out[0..4], &[0, 0, 0, 255]);
    to_rgba(&planes(&[128; 4], &[], &[], Layout::I400, 8, Matrix::Bt709, true), &mut out);
    assert_eq!(&out[0..4], &[128, 128, 128, 255]);
    let wide = |value: u16| value.to_le_bytes().repeat(4);
    to_rgba(&planes(&wide(940), &wide(512)[..2], &wide(512)[..2], Layout::I420, 10, Matrix::Bt709, false), &mut out);
    assert_eq!(&out[0..4], &[255, 255, 255, 255]);
    to_rgba(&planes(&[200, 10, 20, 30], &[50, 60, 70, 80], &[90, 100, 110, 120], Layout::I444, 8, Matrix::Identity, true), &mut out);
    assert_eq!(&out[0..4], &[90, 200, 50, 255]);
    assert_eq!(&out[12..16], &[120, 30, 80, 255]);
}

#[test]
fn downmix_keeps_left_and_right_apart() {
    assert_eq!(downmix_weights(1), vec![(1.0, 1.0)]);
    assert_eq!(downmix_weights(2), vec![(1.0, 0.0), (0.0, 1.0)]);
    let surround = downmix_weights(6);
    assert_eq!(surround.len(), 6);
    assert!(surround[0].0 > 0.0 && surround[0].1 == 0.0);
    assert!(surround[2].1 > 0.0 && surround[2].0 == 0.0);
    assert_eq!(surround[1].0, surround[1].1);
    assert_eq!(surround[5], (0.0, 0.0));
    let total: f32 = surround.iter().map(|weight| weight.0).sum();
    assert!((total - 1.0).abs() < 1.0e-5);
}

#[test]
fn audio_clock_estimate_moves_between_device_callbacks() {
    let mut mark = None;
    assert_eq!(audio_estimate(&mut mark, None, 1.0), None);
    assert_eq!(audio_estimate(&mut mark, Some(2.0), 1.0), Some(2.0));
    std::thread::sleep(Duration::from_millis(30));
    let moved = audio_estimate(&mut mark, Some(2.0), 1.0).unwrap();
    assert!(moved > 2.02 && moved < 2.25, "{moved}");
    std::thread::sleep(Duration::from_millis(300));
    let capped = audio_estimate(&mut mark, Some(2.0), 2.0).unwrap();
    assert!((capped - 2.5).abs() < 1.0e-9, "{capped}");
    assert_eq!(audio_estimate(&mut mark, Some(2.1), 1.0), Some(2.1));
}

fn wait_for<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn options(start: f64) -> Options {
    Options { start, serial: 1, audio: false, speed: 1.0, looped: false, display: true, paused: false, volume: 0.0, threads: 2 }
}

#[test]
fn session_delivers_frames_in_order_then_ends_and_seeks() {
    let directory = scratch_dir("session");
    let session = Session::start(directory.join("tiny.webm"), options(0.0));
    let info = wait_for(|| session.events().into_iter().find_map(|event| match event {
        Event::Info(info) => Some(info),
        _ => None,
    }));
    assert_eq!((info.width, info.height), (64, 48));
    assert!(info.audio);
    let mut times = Vec::new();
    let mut ended = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ended {
        assert!(Instant::now() < deadline, "timed out");
        if let Some(frame) = session.try_frame() {
            assert_eq!(frame.serial, 1);
            assert_eq!(frame.rgba.len(), 64 * 48 * 4);
            session.set_clock(frame.time);
            times.push(frame.time);
        }
        ended = session.events().iter().any(|event| matches!(event, Event::Ended { serial: 1 }));
        std::thread::sleep(Duration::from_millis(1));
    }
    while let Some(frame) = session.try_frame() {
        times.push(frame.time);
    }
    assert_eq!(times.len(), 10, "{times:?}");
    assert!(times.windows(2).all(|pair| pair[1] > pair[0]));
    session.seek(0.65, 2);
    let first = wait_for(|| session.try_frame().filter(|frame| frame.serial == 2));
    assert!((first.time - 0.6).abs() < 1.0e-3, "{}", first.time);
    let second = wait_for(|| session.try_frame().filter(|frame| frame.serial == 2));
    assert!((second.time - 0.7).abs() < 1.0e-3, "{}", second.time);
    drop(session);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn session_loops_with_growing_times() {
    let directory = scratch_dir("loop");
    let session = Session::start(directory.join("tiny.webm"), Options { looped: true, ..options(0.0) });
    let mut times = Vec::new();
    while times.len() < 15 {
        let time = wait_for(|| session.try_frame()).time;
        session.set_clock(time);
        times.push(time);
    }
    assert!(times.windows(2).all(|pair| pair[1] > pair[0]), "{times:?}");
    assert!(times[10] >= 0.99 && times[10] < 1.05, "{times:?}");
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn late_frames_are_skipped_but_the_picture_still_refreshes() {
    let directory = scratch_dir("late");
    let session = Session::start(directory.join("tiny.webm"), options(0.0));
    session.set_clock(50.0);
    let mut delivered = 0;
    wait_for(|| {
        while session.try_frame().is_some() {
            delivered += 1;
        }
        session.events().into_iter().any(|event| matches!(event, Event::Ended { serial: 1 })).then_some(())
    });
    while session.try_frame().is_some() {
        delivered += 1;
    }
    assert_eq!(session.decoded_frames(), 10);
    assert!((1..10).contains(&delivered), "{delivered}");
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn session_reports_missing_files() {
    let session = Session::start(std::env::temp_dir().join(format!("missing-{}.webm", uuid::Uuid::new_v4())), options(0.0));
    let message = wait_for(|| session.events().into_iter().find_map(|event| match event {
        Event::Failed(message) => Some(message),
        _ => None,
    }));
    assert!(message.contains("could not read"), "{message}");
}

fn counter(instance: &Instance, name: &str) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let _ = super::signal(instance, name).unwrap().bind_native(None, move |_| {
        seen.fetch_add(1, Ordering::AcqRel);
    });
    count
}

#[test]
fn video_frame_plays_to_the_end_and_shows_a_poster_when_stopped() {
    let directory = scratch_dir("frame");
    let frame = Instance::new("VideoFrame").unwrap();
    let loaded = counter(&frame, "Loaded");
    let ended = counter(&frame, "Ended");
    frame.update_state(|state: &mut GuiObjectState| {
        state.video = String::from("tiny.webm");
        state.video_volume = 0.0;
        state.video_playing = true;
    });
    let mut shown = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut has_texture = false;
    while frame.with_state(|state: &GuiObjectState| state.video_playing).unwrap() {
        assert!(Instant::now() < deadline, "the video never ended");
        let context = StepContext { delta: 0.02, simulating: true, root: Some(&directory), drawn: true, has_texture, gain: 1.0 };
        if let Some(image) = step(&frame, &context).frame {
            has_texture = true;
            shown.push(image.time);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(loaded.load(Ordering::Acquire), 1);
    assert_eq!(ended.load(Ordering::Acquire), 1);
    let state = frame.with_state(|state: &GuiObjectState| state.clone()).unwrap();
    assert!(state.is_loaded);
    assert_eq!((state.video_resolution.x, state.video_resolution.y), (64.0, 48.0));
    assert!((state.video_length - 1.0).abs() < 0.05);
    assert!((state.video_time - state.video_length).abs() < 1.0e-3);
    assert!(shown.len() >= 3, "{shown:?}");
    assert!(shown.windows(2).all(|pair| pair[1] > pair[0]), "{shown:?}");
    super::stop(&frame);
    let context = StepContext { delta: 0.02, simulating: false, root: Some(&directory), drawn: true, has_texture: true, gain: 1.0 };
    let poster = wait_for(|| {
        std::thread::sleep(Duration::from_millis(2));
        step(&frame, &context).frame
    });
    assert!(poster.time.abs() < 1.0e-3);
    assert_eq!(frame.with_state(|state: &GuiObjectState| state.video_time).unwrap(), 0.0);
    let idle = StepContext { delta: 1.0, ..context };
    for _ in 0..4 {
        step(&frame, &idle);
    }
    assert!(!super::has_session(&frame));
    super::release(&frame);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn looped_video_frame_fires_did_loop_and_keeps_playing() {
    let directory = scratch_dir("looped");
    let frame = Instance::new("VideoFrame").unwrap();
    let looped = counter(&frame, "DidLoop");
    let ended = counter(&frame, "Ended");
    frame.update_state(|state: &mut GuiObjectState| {
        state.video = String::from("tiny.webm");
        state.video_volume = 0.0;
        state.video_looped = true;
        state.video_playing = true;
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut has_texture = false;
    let mut times = Vec::new();
    while looped.load(Ordering::Acquire) < 2 {
        assert!(Instant::now() < deadline, "the video never looped twice");
        let context = StepContext { delta: 0.02, simulating: true, root: Some(&directory), drawn: true, has_texture, gain: 1.0 };
        has_texture |= step(&frame, &context).frame.is_some();
        times.push(frame.with_state(|state: &GuiObjectState| state.video_time).unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ended.load(Ordering::Acquire), 0);
    assert!(frame.with_state(|state: &GuiObjectState| state.video_playing).unwrap());
    assert!(times.iter().all(|time| (0.0..=1.0 + 1.0e-3).contains(time)), "{times:?}");
    assert!(times.windows(2).filter(|pair| pair[1] < pair[0]).count() >= 2, "{times:?}");
    super::release(&frame);
    let _ = std::fs::remove_dir_all(directory);
}
