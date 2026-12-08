use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::TimeUpdateStrategy;
use bevy::window::PrimaryWindow;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use parking_lot::Mutex;

use super::ActiveGame;
use super::view_gate::ViewGate;
use crate::scene::SceneDirector;

const IN_FLIGHT: u64 = 6;
const GAP_LIMIT: usize = 24;
const STALL: Duration = Duration::from_secs(5);
const REPORT_EVERY: u64 = 120;
const SETTLE_LIMIT: u32 = 600;

#[derive(Clone, Debug, PartialEq)]
pub enum CaptureTarget {
    Frames(PathBuf),
    Stream(PathBuf),
    Stdout,
}

impl CaptureTarget {
    pub fn parse(text: &str) -> Self {
        if text == "-" {
            return Self::Stdout;
        }
        let path = PathBuf::from(text);
        let folder = path.is_dir() || text.ends_with('/') || text.ends_with('\\') || (!path.exists() && path.extension().is_none());
        if folder { Self::Frames(path) } else { Self::Stream(path) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureSettings {
    pub target: CaptureTarget,
    pub fps: u32,
    pub duration: f64,
    pub size: UVec2,
    pub warmup: u32,
}

impl CaptureSettings {
    pub fn frames(&self) -> u64 {
        (self.duration * self.fps as f64).round().max(1.0) as u64
    }

    pub fn step(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.fps.max(1) as f64)
    }

    pub fn parse(args: &[String]) -> Result<Option<Self>, String> {
        let mut target = None;
        let mut fps = 60u32;
        let mut duration = None;
        let mut size = UVec2::new(1920, 1080);
        let mut warmup = 60u32;
        let mut index = 0;
        while index < args.len() {
            let flag = args[index].as_str();
            let value = || args.get(index + 1).map(String::as_str).ok_or_else(|| format!("{flag} needs a value"));
            match flag {
                "--capture" => target = Some(CaptureTarget::parse(value()?)),
                "--fps" => fps = value()?.parse().ok().filter(|fps: &u32| (1..=1000).contains(fps)).ok_or("--fps takes a whole number from 1 to 1000")?,
                "--duration" => duration = Some(value()?.parse::<f64>().ok().filter(|seconds| seconds.is_finite() && *seconds > 0.0).ok_or("--duration takes a positive number of seconds")?),
                "--size" => size = parse_size(value()?).ok_or("--size takes WIDTHxHEIGHT, for example 1920x1080")?,
                "--warmup" => warmup = value()?.parse().map_err(|_| "--warmup takes a whole number of frames")?,
                _ => {
                    index += 1;
                    continue;
                }
            }
            index += 2;
        }
        let Some(target) = target else {
            return Ok(None);
        };
        let duration = duration.ok_or("--capture needs --duration <seconds>")?;
        Ok(Some(Self { target, fps, duration, size, warmup }))
    }
}

fn parse_size(text: &str) -> Option<UVec2> {
    let (width, height) = text.split_once(['x', 'X'])?;
    let size = UVec2::new(width.trim().parse().ok()?, height.trim().parse().ok()?);
    (size.x >= 16 && size.y >= 16 && size.x <= 8192 && size.y <= 8192).then_some(size)
}

#[derive(Default)]
struct Progress {
    requested: AtomicU64,
    written: AtomicU64,
    finished: AtomicBool,
    failure: Mutex<Option<String>>,
}

struct Captured {
    index: u64,
    image: Image,
}

#[derive(Resource)]
pub struct CaptureState {
    settings: CaptureSettings,
    ready: u32,
    requested: u64,
    sender: Sender<Captured>,
    progress: Arc<Progress>,
    reported: u64,
    started: Option<Instant>,
    settling: u32,
}

pub struct CapturePlugin(pub CaptureSettings);

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        crate::clock::set_manual();
        let (sender, receiver) = unbounded();
        let progress = Arc::new(Progress::default());
        let writer = Writer { settings: self.0.clone(), receiver, progress: progress.clone() };
        std::thread::Builder::new().name("shade-capture".into()).spawn(move || writer.run()).expect("could not start the capture writer");
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .insert_resource(CaptureState { settings: self.0.clone(), ready: 0, requested: 0, sender, progress, reported: 0, started: None, settling: 0 })
            .add_systems(Last, step_capture);
    }
}

pub fn step_capture(
    mut commands: Commands,
    mut state: ResMut<CaptureState>,
    mut strategy: ResMut<TimeUpdateStrategy>,
    game: Res<ActiveGame>,
    director: Res<SceneDirector>,
    gate: Res<ViewGate>,
    windows: Query<(), With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some(failure) = state.progress.failure.lock().take() {
        bevy::log::error!("Capture failed: {failure}");
        exit.write(AppExit::error());
        return;
    }
    let total = state.settings.frames();
    let written = state.progress.written.load(Ordering::Acquire);
    if state.progress.finished.load(Ordering::Acquire) {
        *strategy = TimeUpdateStrategy::ManualDuration(Duration::ZERO);
        state.settling += 1;
        if state.settling == 1 {
            let seconds = state.started.map_or(0.0, |started| started.elapsed().as_secs_f64());
            bevy::log::info!("Capture finished: {written} frames in {seconds:.1} s");
        }
        if super::view_gate::ready(0) || state.settling > SETTLE_LIMIT {
            exit.write(AppExit::Success);
        }
        return;
    }
    if written >= state.reported + REPORT_EVERY {
        state.reported = written;
        bevy::log::info!("Captured {written}/{total} frames");
    }
    let ready = game.0.is_some() && !director.is_switching() && !gate.is_closed() && !windows.is_empty();
    let mut step = Duration::ZERO;
    if ready && state.requested < total && state.requested < written + IN_FLIGHT {
        if state.ready < state.settings.warmup {
            state.ready += 1;
        } else {
            let index = state.requested;
            state.requested += 1;
            state.started.get_or_insert_with(Instant::now);
            state.progress.requested.store(state.requested, Ordering::Release);
            let sender = state.sender.clone();
            commands.spawn(Screenshot::primary_window()).observe(move |captured: On<ScreenshotCaptured>| {
                let _ = sender.send(Captured { index, image: captured.image.clone() });
            });
            step = state.settings.step();
        }
    }
    *strategy = TimeUpdateStrategy::ManualDuration(step);
    crate::clock::advance(step);
}

enum Sink {
    Frames(PathBuf),
    Stream(Box<dyn Write + Send>),
}

impl Sink {
    fn open(target: &CaptureTarget) -> Result<Self, String> {
        match target {
            CaptureTarget::Frames(folder) => {
                std::fs::create_dir_all(folder).map_err(|error| format!("could not create {}: {error}", folder.display()))?;
                Ok(Self::Frames(folder.clone()))
            }
            CaptureTarget::Stream(path) => {
                let file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(path).map_err(|error| format!("could not open {}: {error}", path.display()))?;
                Ok(Self::Stream(Box::new(std::io::BufWriter::with_capacity(1 << 23, file))))
            }
            CaptureTarget::Stdout => Ok(Self::Stream(Box::new(std::io::BufWriter::with_capacity(1 << 23, std::io::stdout())))),
        }
    }

    fn write(&mut self, index: u64, size: UVec2, pixels: &[u8]) -> Result<(), String> {
        match self {
            Self::Frames(folder) => save_png(&folder.join(format!("frame_{index:06}.png")), size, pixels),
            Self::Stream(stream) => stream.write_all(pixels).map_err(|error| format!("could not write frame {index}: {error}")),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        match self {
            Self::Frames(_) => Ok(()),
            Self::Stream(stream) => stream.flush().map_err(|error| format!("could not flush the capture stream: {error}")),
        }
    }
}

fn save_png(path: &Path, size: UVec2, pixels: &[u8]) -> Result<(), String> {
    use image::ImageEncoder;
    let file = std::fs::File::create(path).map_err(|error| format!("could not create {}: {error}", path.display()))?;
    let encoder = image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(file), image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Sub);
    encoder.write_image(pixels, size.x, size.y, image::ExtendedColorType::Rgba8).map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn to_rgba(image: Image, size: UVec2, warned: &mut bool) -> Option<Vec<u8>> {
    let (width, height) = (image.width(), image.height());
    let format = image.texture_descriptor.format;
    let mut pixels = match format {
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => {
            let mut data = image.data?;
            for pixel in data.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            data
        }
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => image.data?,
        _ => image.try_into_dynamic().ok()?.to_rgba8().into_raw(),
    };
    for pixel in pixels.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    if width == size.x && height == size.y {
        return Some(pixels);
    }
    if !*warned {
        *warned = true;
        bevy::log::warn!("The window is {width}x{height}, capture frames are resized to {}x{}", size.x, size.y);
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(image::imageops::resize(&buffer, size.x, size.y, image::imageops::FilterType::Triangle).into_raw())
}

struct Writer {
    settings: CaptureSettings,
    receiver: Receiver<Captured>,
    progress: Arc<Progress>,
}

impl Writer {
    fn run(self) {
        if let Err(failure) = self.write_all() {
            *self.progress.failure.lock() = Some(failure);
        }
    }

    fn write_all(&self) -> Result<(), String> {
        let total = self.settings.frames();
        let size = self.settings.size;
        let mut sink = Sink::open(&self.settings.target)?;
        let mut pending: BTreeMap<u64, Captured> = BTreeMap::new();
        let mut last: Option<Vec<u8>> = None;
        let mut next = 0u64;
        let mut warned = false;
        let mut waiting_since = Instant::now();
        while next < total {
            match self.receiver.recv_timeout(Duration::from_millis(250)) {
                Ok(captured) => {
                    if captured.index >= next {
                        pending.insert(captured.index, captured);
                    }
                    waiting_since = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(String::from("the engine stopped before every frame was captured")),
            }
            let requested = self.progress.requested.load(Ordering::Acquire);
            let stalled = waiting_since.elapsed() > STALL && (!pending.is_empty() || (requested >= total && next < total));
            while next < total {
                let pixels = match pending.remove(&next) {
                    Some(captured) => to_rgba(captured.image, size, &mut warned).ok_or_else(|| format!("frame {next} has no readable pixels"))?,
                    None if pending.len() > GAP_LIMIT || stalled => {
                        let Some(previous) = last.clone() else {
                            return Err(format!("frame {next} was never captured"));
                        };
                        bevy::log::warn!("Capture frame {next} was lost, repeating the previous frame");
                        previous
                    }
                    None => break,
                };
                sink.write(next, size, &pixels)?;
                last = Some(pixels);
                next += 1;
                self.progress.written.store(next, Ordering::Release);
            }
        }
        sink.finish()?;
        self.progress.finished.store(true, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn capture_flags_parse() {
        assert_eq!(CaptureSettings::parse(&args("Game")).unwrap(), None);
        let settings = CaptureSettings::parse(&args("Game --capture out.rgba --fps 30 --duration 2.5 --size 1280x720 --warmup 10")).unwrap().unwrap();
        assert_eq!(settings.target, CaptureTarget::Stream(PathBuf::from("out.rgba")));
        assert_eq!((settings.fps, settings.size, settings.warmup, settings.frames()), (30, UVec2::new(1280, 720), 10, 75));
        assert_eq!(CaptureSettings::parse(&args("--capture - --duration 1")).unwrap().unwrap().target, CaptureTarget::Stdout);
        assert!(CaptureSettings::parse(&args("--capture frames/")).is_err());
        assert!(CaptureSettings::parse(&args("--capture frames/ --duration 1 --size 12")).is_err());
    }
}
