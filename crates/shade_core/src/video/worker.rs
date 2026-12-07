use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError, bounded, unbounded};
use parking_lot::Mutex;

use super::av1::{Av1Decoder, Picture, Sent};
use super::media::{AudioDecoder, Container, Packet, to_rgba};
use crate::sound::AudioStream;

const FRAME_QUEUE: usize = 3;
const VIDEO_AHEAD: f64 = 0.25;
const AUDIO_AHEAD: f64 = 0.5;
const MIN_PACKETS: usize = 4;
const MAX_PACKETS: usize = 512;
const WAIT: Duration = Duration::from_millis(4);
const MATCH: f64 = 1.0e-3;
const AUDIO_SLACK: f64 = 0.01;
const MAX_GAP: f64 = 1.0;
const LATE_FRAMES: f64 = 1.5;
const LATE_REFRESH: Duration = Duration::from_millis(100);

pub struct Frame {
    pub serial: u64,
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub length: f64,
    pub frame_duration: f64,
    pub audio: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Info(Info),
    Ended { serial: u64 },
    Failed(String),
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub start: f64,
    pub serial: u64,
    pub audio: bool,
    pub speed: f32,
    pub looped: bool,
    pub display: bool,
    pub paused: bool,
    pub volume: f32,
    pub threads: usize,
}

#[derive(Clone)]
pub struct AudioLink {
    pub stream: AudioStream,
    origin: Option<(f64, u64)>,
    rate: f64,
    serial: u64,
}

enum Command {
    Seek { time: f64, serial: u64 },
    Speed { speed: f32, time: f64, serial: u64 },
}

struct Shared {
    closed: AtomicBool,
    clock: AtomicU64,
    display: AtomicBool,
    looped: AtomicBool,
    paused: AtomicBool,
    volume: AtomicU32,
    decoded: AtomicU32,
    audio: Mutex<Option<AudioLink>>,
}

impl Shared {
    fn clock(&self) -> f64 {
        f64::from_bits(self.clock.load(Ordering::Acquire))
    }
}

pub struct Session {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    frames: Receiver<Frame>,
    events: Receiver<Event>,
}

static FILES: LazyLock<Mutex<HashMap<PathBuf, Weak<[u8]>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn load(path: &Path) -> Result<Arc<[u8]>, String> {
    if let Some(bytes) = FILES.lock().get(path).and_then(Weak::upgrade) {
        return Ok(bytes);
    }
    let bytes: Arc<[u8]> = crate::pack::read(path).map_err(|error| format!("could not read {}: {error}", path.display()))?.into();
    let mut files = FILES.lock();
    files.retain(|_, weak| weak.strong_count() > 0);
    files.insert(path.to_path_buf(), Arc::downgrade(&bytes));
    Ok(bytes)
}

pub fn decoder_threads(playing: bool) -> usize {
    let cores = std::thread::available_parallelism().map(|count| count.get()).unwrap_or(4);
    if playing { (cores / 2).clamp(1, 4) } else { cores.clamp(1, 2) }
}

impl Session {
    pub fn start(path: PathBuf, options: Options) -> Self {
        let shared = Arc::new(Shared {
            closed: AtomicBool::new(false),
            clock: AtomicU64::new(options.start.to_bits()),
            display: AtomicBool::new(options.display),
            looped: AtomicBool::new(options.looped),
            paused: AtomicBool::new(options.paused),
            volume: AtomicU32::new(options.volume.to_bits()),
            decoded: AtomicU32::new(0),
            audio: Mutex::new(None),
        });
        let (commands, command_receiver) = unbounded();
        let (frame_sender, frames) = bounded(FRAME_QUEUE);
        let (event_sender, events) = unbounded();
        let worker_shared = shared.clone();
        let spawned = std::thread::Builder::new().name(String::from("shade-video")).spawn(move || {
            let failure = event_sender.clone();
            if let Err(message) = run(&path, options, worker_shared, command_receiver, frame_sender, event_sender) {
                let _ = failure.send(Event::Failed(message));
            }
        });
        if let Err(error) = spawned {
            let (sender, receiver) = unbounded();
            let _ = sender.send(Event::Failed(format!("could not start the video thread: {error}")));
            return Self { shared, commands, frames, events: receiver };
        }
        Self { shared, commands, frames, events }
    }

    pub fn seek(&self, time: f64, serial: u64) {
        self.shared.clock.store(time.to_bits(), Ordering::Release);
        let _ = self.commands.send(Command::Seek { time, serial });
    }

    pub fn set_speed(&self, speed: f32, time: f64, serial: u64) {
        self.shared.clock.store(time.to_bits(), Ordering::Release);
        let _ = self.commands.send(Command::Speed { speed, time, serial });
    }

    pub fn set_clock(&self, clock: f64) {
        self.shared.clock.store(clock.to_bits(), Ordering::Release);
    }

    pub fn set_display(&self, display: bool) {
        self.shared.display.store(display, Ordering::Release);
    }

    pub fn set_looped(&self, looped: bool) {
        self.shared.looped.store(looped, Ordering::Release);
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
        if let Some(link) = self.shared.audio.lock().as_ref() {
            link.stream.set_paused(paused);
        }
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared.volume.store(volume.to_bits(), Ordering::Release);
        if let Some(link) = self.shared.audio.lock().as_ref() {
            link.stream.set_volume(volume);
        }
    }

    pub fn audio(&self) -> Option<AudioStream> {
        self.shared.audio.lock().as_ref().map(|link| link.stream.clone())
    }

    pub fn audio_clock(&self, serial: u64) -> Option<f64> {
        let link = self.shared.audio.lock().clone()?;
        let (origin, baseline) = link.origin?;
        if link.serial != serial {
            return None;
        }
        let consumed = link.stream.consumed_frames();
        (consumed > baseline).then(|| origin + (consumed - baseline) as f64 / link.rate)
    }

    pub fn try_frame(&self) -> Option<Frame> {
        self.frames.try_recv().ok()
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    pub fn decoded_frames(&self) -> u32 {
        self.shared.decoded.load(Ordering::Acquire)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        if let Some(link) = self.shared.audio.lock().take() {
            link.stream.clear();
        }
    }
}

struct Worker {
    container: Container,
    video: Av1Decoder,
    audio: Option<AudioDecoder>,
    audio_enabled: bool,
    speed: f32,
    shared: Arc<Shared>,
    frames: Sender<Frame>,
    events: Sender<Event>,
    packets: VecDeque<(f64, Vec<u8>)>,
    held: Option<Picture>,
    ready: VecDeque<Frame>,
    target: f64,
    offset: f64,
    serial: u64,
    demuxed: bool,
    finished: bool,
    misses: u8,
    latest: f64,
    frame_duration: f64,
    presented: Option<Instant>,
    audio_time: Option<f64>,
    pcm: Vec<f32>,
}

fn micros(time: f64) -> i64 {
    (time * 1.0e6).round() as i64
}

fn run(path: &Path, options: Options, shared: Arc<Shared>, commands: Receiver<Command>, frames: Sender<Frame>, events: Sender<Event>) -> Result<(), String> {
    let bytes = load(path)?;
    let container = Container::open(bytes)?;
    let info = Info {
        width: container.video().width,
        height: container.video().height,
        length: container.duration(),
        frame_duration: container.frame_duration(),
        audio: container.audio().is_some(),
    };
    let _ = events.send(Event::Info(info));
    let video = Av1Decoder::new(options.threads)?;
    let audio = match container.audio() {
        Some(track) if options.audio => match AudioDecoder::new(track) {
            Ok(decoder) => Some(decoder),
            Err(message) => {
                bevy::log::warn!("{}: the audio track can't be played: {message}", path.display());
                None
            }
        },
        _ => None,
    };
    let mut worker = Worker {
        container,
        video,
        audio,
        audio_enabled: options.audio,
        speed: options.speed,
        shared,
        frames,
        events,
        packets: VecDeque::new(),
        held: None,
        ready: VecDeque::new(),
        target: 0.0,
        offset: 0.0,
        serial: options.serial,
        demuxed: false,
        finished: false,
        misses: 0,
        latest: f64::NEG_INFINITY,
        frame_duration: info.frame_duration,
        presented: None,
        audio_time: None,
        pcm: Vec::new(),
    };
    worker.restart(options.start, options.serial)?;
    loop {
        if worker.shared.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut command = commands.try_recv().ok();
        if command.is_none() && !worker.step()? {
            command = match commands.recv_timeout(WAIT) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
        }
        match command {
            Some(Command::Seek { time, serial }) => worker.restart(time, serial)?,
            Some(Command::Speed { speed, time, serial }) => {
                worker.speed = speed;
                *worker.shared.audio.lock() = None;
                worker.restart(time, serial)?;
            }
            None => {}
        }
    }
}

impl Worker {
    fn restart(&mut self, time: f64, serial: u64) -> Result<(), String> {
        let time = time.max(0.0);
        self.container.seek(time)?;
        self.video.flush();
        if let Some(audio) = &mut self.audio {
            audio.reset();
        }
        self.packets.clear();
        self.held = None;
        self.ready.clear();
        self.target = time;
        self.offset = 0.0;
        self.serial = serial;
        self.demuxed = false;
        self.finished = false;
        self.misses = 0;
        self.latest = f64::NEG_INFINITY;
        self.presented = None;
        self.audio_time = None;
        if let Some(link) = self.shared.audio.lock().as_mut() {
            link.stream.clear();
            link.origin = None;
            link.serial = serial;
        }
        Ok(())
    }

    fn next_loop(&mut self) -> Result<(), String> {
        let length = self.container.duration();
        self.container.seek(0.0)?;
        self.video.flush();
        if let Some(audio) = &mut self.audio {
            audio.reset();
        }
        self.packets.clear();
        self.held = None;
        self.offset += length;
        self.target = self.offset;
        self.demuxed = false;
        self.misses = 0;
        Ok(())
    }

    fn display(&self) -> bool {
        self.shared.display.load(Ordering::Acquire)
    }

    fn wants_audio(&self) -> bool {
        let Some(audio) = &self.audio else {
            return false;
        };
        match self.shared.audio.lock().as_ref() {
            Some(link) => (link.stream.buffered_frames() as f64) < audio.rate() as f64 * AUDIO_AHEAD,
            None => true,
        }
    }

    fn wants_video(&self) -> bool {
        self.ready.is_empty() && self.frames.len() < FRAME_QUEUE && self.latest <= self.shared.clock() + VIDEO_AHEAD
    }

    fn step(&mut self) -> Result<bool, String> {
        let mut progress = self.flush_ready()?;
        while !self.demuxed && self.packets.len() < MAX_PACKETS && (self.packets.len() < MIN_PACKETS || self.wants_audio()) {
            match self.container.next()? {
                None => self.demuxed = true,
                Some(Packet::Video { time, data }) => self.packets.push_back((time + self.offset, data)),
                Some(Packet::Audio { time, data }) => self.push_audio(time + self.offset, &data),
            }
            progress = true;
        }
        if self.wants_video() {
            progress |= self.decode_video()?;
        }
        if self.demuxed && self.packets.is_empty() && !self.video.has_pending() && self.ready.is_empty() && self.misses >= 2 {
            if let Some(held) = self.held.take() {
                self.present(held)?;
                return Ok(true);
            }
            if self.shared.looped.load(Ordering::Acquire) && self.container.duration() > 0.0 {
                self.next_loop()?;
                return Ok(true);
            }
            if !self.finished {
                self.finished = true;
                let _ = self.events.send(Event::Ended { serial: self.serial });
            }
        }
        Ok(progress)
    }

    fn flush_ready(&mut self) -> Result<bool, String> {
        let mut progress = false;
        while let Some(frame) = self.ready.pop_front() {
            match self.frames.try_send(frame) {
                Ok(()) => progress = true,
                Err(TrySendError::Full(frame)) => {
                    self.ready.push_front(frame);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => return Err(String::from("the video was closed")),
            }
        }
        Ok(progress)
    }

    fn decode_video(&mut self) -> Result<bool, String> {
        let mut progress = false;
        loop {
            match self.video.picture()? {
                Some(picture) => {
                    self.misses = 0;
                    progress = true;
                    self.accept(picture)?;
                    if !self.ready.is_empty() {
                        return Ok(true);
                    }
                }
                None => {
                    self.misses = self.misses.saturating_add(1);
                    break;
                }
            }
        }
        if self.video.has_pending() {
            if let Sent::Consumed = self.video.send()? {
                self.misses = 0;
                progress = true;
            }
        } else if let Some((time, data)) = self.packets.pop_front() {
            self.video.queue(&data, micros(time))?;
            self.video.send()?;
            self.misses = 0;
            progress = true;
        }
        Ok(progress)
    }

    fn accept(&mut self, picture: Picture) -> Result<(), String> {
        self.shared.decoded.fetch_add(1, Ordering::AcqRel);
        let time = picture.timestamp() as f64 / 1.0e6;
        self.latest = self.latest.max(time);
        if time < self.target - MATCH {
            self.held = Some(picture);
            return Ok(());
        }
        if let Some(held) = self.held.take()
            && time > self.target + MATCH
        {
            self.present(held)?;
        }
        let late = time + self.frame_duration * LATE_FRAMES < self.shared.clock();
        if late && self.presented.is_some_and(|at| at.elapsed() < LATE_REFRESH) {
            return Ok(());
        }
        self.present(picture)
    }

    fn present(&mut self, picture: Picture) -> Result<(), String> {
        if !self.display() {
            return Ok(());
        }
        let time = picture.timestamp() as f64 / 1.0e6;
        let Some(planes) = picture.planes() else {
            return Err(String::from("the video uses a picture format Shade can't show"));
        };
        let (width, height) = (planes.width as u32, planes.height as u32);
        let mut rgba = vec![0u8; planes.width * planes.height * 4];
        to_rgba(&planes, &mut rgba);
        drop(picture);
        self.presented = Some(Instant::now());
        self.ready.push_back(Frame { serial: self.serial, time, width, height, rgba });
        Ok(())
    }

    fn push_audio(&mut self, time: f64, data: &[u8]) {
        let Some(decoder) = self.audio.as_mut() else {
            return;
        };
        self.pcm.clear();
        let frames = match decoder.decode(data, &mut self.pcm) {
            Ok(frames) => frames,
            Err(message) => {
                bevy::log::debug!("skipped a damaged audio packet: {message}");
                return;
            }
        };
        if frames == 0 || !self.audio_enabled {
            return;
        }
        let rate = decoder.rate() as f64;
        let mut start = time - decoder.delay();
        let mut gap = 0usize;
        if let Some(cursor) = self.audio_time {
            let drift = start - cursor;
            if drift.abs() <= AUDIO_SLACK {
                start = cursor;
            } else if drift > 0.0 && drift < MAX_GAP {
                gap = (drift * rate).round() as usize;
            }
        }
        let floor = self.audio_time.unwrap_or(f64::NEG_INFINITY).max(self.target);
        let skip = (((floor - start) * rate - 1.0e-6).ceil().max(0.0) as usize).min(frames);
        if skip >= frames {
            return;
        }
        let mut link = self.shared.audio.lock();
        if link.is_none() {
            let stream = AudioStream::new(((rate * self.speed as f64).round() as u32).max(1));
            stream.set_paused(self.shared.paused.load(Ordering::Acquire));
            stream.set_volume(f32::from_bits(self.shared.volume.load(Ordering::Acquire)));
            *link = Some(AudioLink { stream, origin: None, rate, serial: self.serial });
        }
        let Some(link) = link.as_mut() else {
            return;
        };
        if link.origin.is_none() {
            gap = 0;
            link.origin = Some((start + skip as f64 / rate, link.stream.consumed_frames() + link.stream.buffered_frames() as u64));
            link.serial = self.serial;
        }
        if gap > 0 {
            link.stream.push(&vec![0.0; gap * 2], 2);
        }
        link.stream.push(&self.pcm[skip * 2..frames * 2], 2);
        self.audio_time = Some(start + frames as f64 / rate);
    }
}
