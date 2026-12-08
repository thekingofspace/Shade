use std::collections::VecDeque;
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;

use crate::datatypes::CFrame;
use crate::instance::{Instance, WeakInstance};

const STREAM_CHUNK: usize = 256;
const STREAM_BUFFER_SECONDS: u32 = 2;
const TAP_BLOCK_FRAMES: usize = 480;
const GAIN_SMOOTHING: f32 = 0.002;
const INPUT_SYNC: u32 = 32;
const INPUT_BUFFER: usize = 512;
const INPUT_FADE_SECONDS: f32 = 0.004;
const INPUT_TAIL_SECONDS: f32 = 0.003;

struct StreamShared {
    queue: Mutex<VecDeque<[f32; 2]>>,
    rate: u32,
    target: Mutex<([f32; 2], Option<super::dsp::Occlusion>)>,
    occlusion: Mutex<super::occlusion::SourceCache>,
    volume: AtomicU32,
    emitter: Mutex<Option<WeakInstance>>,
    range: Mutex<(f32, f32)>,
    alive: AtomicBool,
    attached: AtomicBool,
    bound: AtomicUsize,
    paused: AtomicBool,
    consumed: AtomicU64,
}

impl StreamShared {
    fn is_bound(&self) -> bool {
        self.bound.load(Ordering::Acquire) > 0
    }
}

struct StreamHandle(Arc<StreamShared>);

impl Drop for StreamHandle {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct AudioStream(Arc<StreamHandle>);

impl PartialEq for AudioStream {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for AudioStream {}

impl std::fmt::Debug for AudioStream {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("AudioStream").field("sample_rate", &self.shared().rate).field("bound", &self.is_bound()).finish()
    }
}

static STREAMS: Mutex<Vec<Weak<StreamShared>>> = Mutex::new(Vec::new());

impl AudioStream {
    pub fn new(sample_rate: u32) -> Self {
        super::start_engine();
        let shared = Arc::new(StreamShared {
            queue: Mutex::new(VecDeque::new()),
            rate: sample_rate.clamp(1_000, 384_000),
            target: Mutex::new(([1.0, 1.0], None)),
            occlusion: Mutex::new(super::occlusion::SourceCache::default()),
            volume: AtomicU32::new(1.0f32.to_bits()),
            emitter: Mutex::new(None),
            range: Mutex::new((10.0, 100.0)),
            alive: AtomicBool::new(true),
            attached: AtomicBool::new(false),
            bound: AtomicUsize::new(0),
            paused: AtomicBool::new(false),
            consumed: AtomicU64::new(0),
        });
        STREAMS.lock().push(Arc::downgrade(&shared));
        attach(&shared);
        Self(Arc::new(StreamHandle(shared)))
    }

    fn shared(&self) -> &Arc<StreamShared> {
        &self.0.0
    }

    pub fn sample_rate(&self) -> u32 {
        self.shared().rate
    }

    pub fn push(&self, samples: &[f32], channels: usize) {
        let channels = channels.max(1);
        let capacity = (self.shared().rate * STREAM_BUFFER_SECONDS) as usize;
        let mut queue = self.shared().queue.lock();
        for frame in samples.chunks_exact(channels) {
            let pair = if channels == 1 { [frame[0], frame[0]] } else { [frame[0], frame[1]] };
            queue.push_back(pair.map(|sample| if sample.is_finite() { sample.clamp(-4.0, 4.0) } else { 0.0 }));
        }
        let excess = queue.len().saturating_sub(capacity);
        queue.drain(..excess);
    }

    pub fn buffered(&self) -> Duration {
        Duration::from_secs_f64(self.shared().queue.lock().len() as f64 / self.shared().rate as f64)
    }

    pub fn clear(&self) {
        self.shared().queue.lock().clear();
    }

    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() { volume.clamp(0.0, 10.0) } else { 0.0 };
        self.shared().volume.store(volume.to_bits(), Ordering::Release);
    }

    pub fn set_emitter(&self, instance: Option<&Instance>) {
        *self.shared().emitter.lock() = instance.map(|instance| WeakInstance::from(Some(instance)));
    }

    pub fn set_range(&self, minimum: f32, maximum: f32) {
        *self.shared().range.lock() = (minimum.max(0.01), maximum.max(minimum + 0.01));
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared().paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.shared().paused.load(Ordering::Acquire)
    }

    pub fn consumed_frames(&self) -> u64 {
        self.shared().consumed.load(Ordering::Acquire)
    }

    pub fn buffered_frames(&self) -> usize {
        self.shared().queue.lock().len()
    }

    pub fn is_playing(&self) -> bool {
        self.shared().attached.load(Ordering::Acquire) || self.shared().is_bound()
    }

    pub fn is_bound(&self) -> bool {
        self.shared().is_bound()
    }

    pub fn bind(&self, instance: &Instance) {
        super::bind_stream(instance, Some(self));
    }

    pub fn bind_input(&self, wired: &Instance, input: &str) -> Result<(), String> {
        bind_graph_input(wired, input, Some(self))
    }

    pub(crate) fn set_bound(&self, bound: bool) {
        if bound {
            self.shared().bound.fetch_add(1, Ordering::AcqRel);
        } else {
            let bound = &self.shared().bound;
            let mut count = bound.load(Ordering::Acquire);
            while count > 0 {
                match bound.compare_exchange_weak(count, count - 1, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => break,
                    Err(actual) => count = actual,
                }
            }
        }
    }

    pub(crate) fn take_frames(&self) -> Vec<[f32; 2]> {
        self.shared().queue.lock().drain(..).collect()
    }
}

pub(crate) struct LiveQueue {
    shared: Arc<LiveShared>,
}

struct LiveShared {
    queue: Mutex<VecDeque<[f32; 2]>>,
    rate: u32,
}

impl LiveQueue {
    pub(crate) fn new(rate: u32) -> Self {
        Self { shared: Arc::new(LiveShared { queue: Mutex::new(VecDeque::new()), rate }) }
    }

    pub(crate) fn push(&self, frames: &[[f32; 2]]) {
        let mut queue = self.shared.queue.lock();
        queue.extend(frames.iter().copied());
        let excess = queue.len().saturating_sub((self.shared.rate * STREAM_BUFFER_SECONDS) as usize);
        queue.drain(..excess);
    }

    pub(crate) fn clear(&self) {
        self.shared.queue.lock().clear();
    }

    pub(crate) fn reader(&self) -> LiveReader {
        LiveReader { shared: self.shared.clone(), fraction: 0.0, current: [0.0; 2], next: [0.0; 2], local: VecDeque::new() }
    }
}

pub(crate) struct LiveReader {
    shared: Arc<LiveShared>,
    fraction: f64,
    current: [f32; 2],
    next: [f32; 2],
    local: VecDeque<[f32; 2]>,
}

impl LiveReader {
    fn pull(&mut self) -> [f32; 2] {
        if self.local.is_empty()
            && let Some(mut queue) = self.shared.queue.try_lock()
        {
            let count = queue.len().min(STREAM_CHUNK);
            self.local.extend(queue.drain(..count));
        }
        self.local.pop_front().unwrap_or([0.0; 2])
    }

    pub(crate) fn next_frame(&mut self, speed: f32, output_rate: f32) -> [f32; 2] {
        let fraction = self.fraction as f32;
        let frame = [self.current[0] + (self.next[0] - self.current[0]) * fraction, self.current[1] + (self.next[1] - self.current[1]) * fraction];
        self.fraction += speed.clamp(0.01, 8.0) as f64 * self.shared.rate as f64 / output_rate.max(1.0) as f64;
        while self.fraction >= 1.0 {
            self.fraction -= 1.0;
            self.current = self.next;
            self.next = self.pull();
        }
        frame
    }
}

#[derive(Default)]
pub(crate) struct InputSlot {
    stream: Mutex<Option<AudioStream>>,
    serial: AtomicU64,
}

impl InputSlot {
    pub(crate) fn stream(&self) -> Option<AudioStream> {
        self.stream.lock().clone()
    }

    pub(crate) fn replace(&self, stream: Option<&AudioStream>) -> Option<Option<AudioStream>> {
        let mut slot = self.stream.lock();
        if slot.as_ref() == stream {
            return None;
        }
        let previous = std::mem::replace(&mut *slot, stream.cloned());
        self.serial.fetch_add(1, Ordering::AcqRel);
        Some(previous)
    }

    pub(crate) fn take(&self) -> Option<AudioStream> {
        let previous = self.stream.lock().take();
        if previous.is_some() {
            self.serial.fetch_add(1, Ordering::AcqRel);
        }
        previous
    }

    pub(crate) fn clear_queue(&self) {
        if let Some(stream) = self.stream.lock().as_ref() {
            stream.clear();
        }
    }
}

pub(crate) struct InputReader {
    slot: Arc<InputSlot>,
    serial: u64,
    rate: u32,
    paused: bool,
    local: VecDeque<[f32; 2]>,
    taken: u64,
    fraction: f64,
    current: [f32; 2],
    next: [f32; 2],
    flowing: bool,
    level: f32,
    tail: [f32; 2],
    last: [f32; 2],
    counter: u32,
    coefficients: (f32, f32, f32),
}

impl InputReader {
    pub(crate) fn new(slot: Arc<InputSlot>) -> Self {
        Self {
            slot,
            serial: u64::MAX,
            rate: 48_000,
            paused: false,
            local: VecDeque::with_capacity(INPUT_BUFFER),
            taken: 0,
            fraction: 0.0,
            current: [0.0; 2],
            next: [0.0; 2],
            flowing: false,
            level: 0.0,
            tail: [0.0; 2],
            last: [0.0; 2],
            counter: 0,
            coefficients: (0.0, 0.0, 0.0),
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.flowing
    }

    fn sync(&mut self) {
        let Some(slot) = self.slot.stream.try_lock() else {
            return;
        };
        let serial = self.slot.serial.load(Ordering::Acquire);
        if serial != self.serial {
            self.serial = serial;
            self.local.clear();
            self.taken = 0;
            if self.flowing {
                self.flowing = false;
                self.level = 0.0;
                self.tail = self.last;
            }
        }
        let Some(shared) = slot.as_ref().map(AudioStream::shared).filter(|shared| shared.alive.load(Ordering::Acquire)) else {
            self.paused = false;
            self.local.clear();
            return;
        };
        if self.taken > 0 {
            shared.consumed.fetch_add(std::mem::take(&mut self.taken), Ordering::AcqRel);
        }
        self.rate = shared.rate;
        self.paused = shared.paused.load(Ordering::Acquire);
        if self.paused || self.local.len() >= INPUT_BUFFER / 2 {
            return;
        }
        if let Some(mut queue) = shared.queue.try_lock() {
            let count = queue.len().min(INPUT_BUFFER - self.local.len());
            self.local.extend(queue.drain(..count));
        }
    }

    fn take(&mut self) -> Option<[f32; 2]> {
        if self.local.is_empty() {
            self.sync();
        }
        if self.paused {
            return None;
        }
        let frame = self.local.pop_front()?;
        self.taken += 1;
        Some(frame)
    }

    fn halt(&mut self, last: [f32; 2]) {
        self.flowing = false;
        self.level = 0.0;
        self.tail = last;
    }

    pub(crate) fn next_frame(&mut self, output_rate: f32) -> [f32; 2] {
        if self.counter % INPUT_SYNC == 0 {
            self.sync();
        }
        self.counter = self.counter.wrapping_add(1);
        if self.coefficients.0 != output_rate {
            self.coefficients = (output_rate, super::kit::smoothing(INPUT_FADE_SECONDS, output_rate), (-1.0 / (INPUT_TAIL_SECONDS * output_rate.max(1.0))).exp());
        }
        let (_, fade, decay) = self.coefficients;
        if !self.flowing && !self.paused && self.local.len() >= 2 {
            self.current = self.take().unwrap_or_default();
            self.next = self.take().unwrap_or(self.current);
            self.fraction = 0.0;
            self.flowing = true;
        }
        let mut output = self.tail;
        if self.flowing {
            let t = self.fraction as f32;
            self.level += (1.0 - self.level) * fade;
            for (channel, sample) in output.iter_mut().enumerate() {
                *sample += (self.current[channel] + (self.next[channel] - self.current[channel]) * t) * self.level;
            }
            self.fraction += self.rate as f64 / output_rate.max(1.0) as f64;
            while self.fraction >= 1.0 {
                self.fraction -= 1.0;
                self.current = self.next;
                match self.take() {
                    Some(frame) => self.next = frame,
                    None => {
                        self.halt(output);
                        break;
                    }
                }
            }
        }
        self.tail = self.tail.map(|sample| super::kit::flush(sample * decay));
        self.last = output;
        output
    }
}

fn wired_target(wired: &Instance, input: &str) -> Result<String, String> {
    if !super::is_wired(wired) {
        return Err(format!("{} is a {}; graph inputs belong to a WiredSound", wired.name(), wired.class_name()));
    }
    let input = input.trim();
    if input.is_empty() {
        return Err(String::from("a graph input needs the Name of a StreamInput node"));
    }
    Ok(input.to_string())
}

pub fn bind_graph_input(wired: &Instance, input: &str, stream: Option<&AudioStream>) -> Result<(), String> {
    let input = wired_target(wired, input)?;
    if let Some(stream) = stream {
        stream.set_bound(true);
    }
    match super::with_runtime(wired, |runtime| runtime.wired.input_slot(&input).replace(stream)) {
        Some(Some(previous)) => previous.set_bound(false),
        Some(None) => {}
        None => {
            if let Some(stream) = stream {
                stream.set_bound(false);
            }
        }
    }
    Ok(())
}

pub fn graph_input_stream(wired: &Instance, input: &str) -> Option<AudioStream> {
    let input = input.trim();
    super::existing_runtime(wired, |runtime| runtime.wired.bound_input(input)).flatten()
}

pub fn bound_graph_inputs(wired: &Instance) -> Vec<String> {
    let mut names = super::existing_runtime(wired, |runtime| runtime.wired.bound_inputs()).unwrap_or_default();
    names.sort();
    names
}

pub fn graph_input_names(wired: &Instance) -> Vec<String> {
    super::existing_runtime(wired, |runtime| runtime.wired.input_names()).unwrap_or_default()
}

fn attach(shared: &Arc<StreamShared>) {
    if shared.attached.load(Ordering::Acquire) || shared.is_bound() {
        return;
    }
    if let Some(engine) = super::ENGINE.get()
        && !shared.attached.swap(true, Ordering::AcqRel)
    {
        engine.mixer.add(StreamVoice::new(shared.clone(), engine.sample_rate));
    }
}

pub(crate) fn update_streams(listener: CFrame, mut pass: Option<&mut super::occlusion::Pass>) {
    let live: Vec<Arc<StreamShared>> = {
        let mut streams = STREAMS.lock();
        streams.retain(|stream| stream.upgrade().is_some_and(|stream| stream.alive.load(Ordering::Acquire)));
        streams.iter().filter_map(Weak::upgrade).collect()
    };
    for shared in live {
        attach(&shared);
        let volume = f32::from_bits(shared.volume.load(Ordering::Acquire));
        let emitter = shared.emitter.lock().clone().and_then(|emitter| emitter.upgrade());
        let part = emitter.as_ref().and_then(super::occlusion::emitter);
        let gains = match emitter {
            Some(_) => {
                let (minimum, maximum) = *shared.range.lock();
                super::spatial_gains_of(part.as_ref(), listener, minimum, maximum).map(|gain| gain * volume)
            }
            None => [volume; 2],
        };
        let occlusion = match pass.as_deref_mut() {
            Some(pass) if part.is_some() => {
                let mut cache = std::mem::take(&mut *shared.occlusion.lock());
                let target = pass.targets(&mut cache, Arc::as_ptr(&shared) as u128, &[("stream", part.as_ref())])[0];
                *shared.occlusion.lock() = cache;
                target
            }
            _ => {
                shared.occlusion.lock().reset();
                None
            }
        };
        *shared.target.lock() = (gains, occlusion);
    }
}

struct StreamVoice {
    shared: Arc<StreamShared>,
    rate: u32,
    step: f64,
    fraction: f64,
    current: [f32; 2],
    next: [f32; 2],
    local: VecDeque<[f32; 2]>,
    gains: [f32; 2],
    target: [f32; 2],
    occlusion: Option<super::dsp::Occlusion>,
    occluder: super::dsp::Occluder,
    counter: u32,
    frame: [f32; 2],
    channel: usize,
}

impl StreamVoice {
    fn new(shared: Arc<StreamShared>, rate: u32) -> Self {
        let step = shared.rate as f64 / rate.max(1) as f64;
        let occlusion = shared.target.lock().1;
        Self {
            shared,
            rate,
            step,
            fraction: 0.0,
            current: [0.0; 2],
            next: [0.0; 2],
            local: VecDeque::new(),
            gains: [0.0; 2],
            target: [0.0; 2],
            occlusion,
            occluder: super::dsp::Occluder::new(occlusion),
            counter: 0,
            frame: [0.0; 2],
            channel: 0,
        }
    }

    fn pull(&mut self) -> [f32; 2] {
        if self.local.is_empty()
            && let Some(mut queue) = self.shared.queue.try_lock()
        {
            let count = queue.len().min(STREAM_CHUNK);
            self.local.extend(queue.drain(..count));
        }
        match self.local.pop_front() {
            Some(frame) => {
                self.shared.consumed.fetch_add(1, Ordering::AcqRel);
                frame
            }
            None => [0.0; 2],
        }
    }

    fn next_frame(&mut self) -> [f32; 2] {
        if self.counter % 256 == 0
            && let Some(target) = self.shared.target.try_lock()
        {
            (self.target, self.occlusion) = *target;
        }
        self.counter = self.counter.wrapping_add(1);
        let paused = self.shared.paused.load(Ordering::Acquire);
        let fraction = self.fraction as f32;
        let mut frame = [self.current[0] + (self.next[0] - self.current[0]) * fraction, self.current[1] + (self.next[1] - self.current[1]) * fraction];
        if !paused {
            self.fraction += self.step;
            while self.fraction >= 1.0 {
                self.fraction -= 1.0;
                self.current = self.next;
                self.next = self.pull();
            }
        }
        frame = self.occluder.process(frame, self.occlusion, self.rate as f32);
        for channel in 0..2 {
            let target = if paused { 0.0 } else { self.target[channel] };
            self.gains[channel] += (target - self.gains[channel]) * GAIN_SMOOTHING;
            frame[channel] *= self.gains[channel];
        }
        frame
    }
}

impl Iterator for StreamVoice {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if !self.shared.alive.load(Ordering::Acquire) {
            return None;
        }
        if self.channel == 0 && self.shared.is_bound() {
            self.shared.attached.store(false, Ordering::Release);
            return None;
        }
        if self.channel == 0 {
            self.frame = self.next_frame();
        }
        let sample = self.frame[self.channel];
        self.channel ^= 1;
        Some(sample)
    }
}

impl rodio::Source for StreamVoice {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(2).expect("two channels")
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(self.rate).unwrap_or(NonZero::new(48_000).expect("non-zero rate"))
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[derive(Clone, Debug)]
pub struct AudioBlock {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

struct TapSlot {
    id: u64,
    sender: Sender<AudioBlock>,
}

static TAPS: Mutex<Vec<TapSlot>> = Mutex::new(Vec::new());
static TAP_COUNT: AtomicUsize = AtomicUsize::new(0);
static NEXT_TAP: AtomicU64 = AtomicU64::new(1);

pub struct OutputTap {
    id: u64,
    receiver: Receiver<AudioBlock>,
}

impl OutputTap {
    pub fn receiver(&self) -> &Receiver<AudioBlock> {
        &self.receiver
    }

    pub fn drain(&self) -> Vec<AudioBlock> {
        self.receiver.try_iter().collect()
    }
}

impl Drop for OutputTap {
    fn drop(&mut self) {
        let mut taps = TAPS.lock();
        let before = taps.len();
        taps.retain(|tap| tap.id != self.id);
        TAP_COUNT.fetch_sub(before - taps.len(), Ordering::AcqRel);
    }
}

pub fn tap_output(capacity: usize) -> OutputTap {
    super::start_engine();
    let (sender, receiver) = bounded(capacity.max(1));
    let id = NEXT_TAP.fetch_add(1, Ordering::Relaxed);
    TAPS.lock().push(TapSlot { id, sender });
    TAP_COUNT.fetch_add(1, Ordering::AcqRel);
    OutputTap { id, receiver }
}

pub(crate) struct TapBuffer {
    samples: Vec<f32>,
    rate: u32,
}

impl TapBuffer {
    pub(crate) fn new(rate: u32) -> Self {
        Self { samples: Vec::new(), rate }
    }

    pub(crate) fn push(&mut self, frame: [f32; 2]) {
        if TAP_COUNT.load(Ordering::Relaxed) == 0 {
            self.samples.clear();
            return;
        }
        self.samples.extend_from_slice(&frame);
        if self.samples.len() < TAP_BLOCK_FRAMES * 2 {
            return;
        }
        let block = std::mem::replace(&mut self.samples, Vec::with_capacity(TAP_BLOCK_FRAMES * 2));
        if let Some(taps) = TAPS.try_lock() {
            for tap in taps.iter() {
                let _ = tap.sender.try_send(AudioBlock { sample_rate: self.rate, samples: block.clone() });
            }
        }
    }
}

pub fn output_sample_rate() -> Option<u32> {
    super::ENGINE.get().map(|engine| engine.sample_rate)
}

pub struct Microphone {
    receiver: Receiver<Vec<f32>>,
    sample_rate: u32,
    channels: u16,
    name: String,
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

fn device_name(device: &rodio::cpal::Device) -> Option<String> {
    use rodio::cpal::traits::DeviceTrait;
    device.description().ok().map(|description| description.name().to_string())
}

pub fn input_devices() -> Vec<String> {
    use rodio::cpal::traits::HostTrait;
    rodio::cpal::default_host().input_devices().map(|devices| devices.filter_map(|device| device_name(&device)).collect()).unwrap_or_default()
}

fn open_input(wanted: Option<&str>, sender: Sender<Vec<f32>>) -> Result<(rodio::cpal::Stream, u32, u16, String), String> {
    use rodio::cpal::SampleFormat;
    use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = rodio::cpal::default_host();
    let device = match wanted {
        Some(name) => host
            .input_devices()
            .map_err(|error| error.to_string())?
            .find(|device| device_name(device).as_deref() == Some(name))
            .ok_or_else(|| format!("no microphone named {name}"))?,
        None => host.default_input_device().ok_or_else(|| String::from("no microphone found"))?,
    };
    let name = device_name(&device).unwrap_or_default();
    let supported = device.default_input_config().map_err(|error| error.to_string())?;
    let config = supported.config();
    let errors = AtomicU64::new(0);
    let failed = move |error: rodio::cpal::StreamError| super::report_stream_error("microphone", &errors, &error);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => device.build_input_stream(&config, move |data: &[f32], _: &_| drop(sender.try_send(data.to_vec())), failed, None),
        SampleFormat::I16 => device.build_input_stream(&config, move |data: &[i16], _: &_| drop(sender.try_send(data.iter().map(|sample| *sample as f32 / 32_768.0).collect())), failed, None),
        SampleFormat::U16 => device.build_input_stream(&config, move |data: &[u16], _: &_| drop(sender.try_send(data.iter().map(|sample| (*sample as f32 - 32_768.0) / 32_768.0).collect())), failed, None),
        SampleFormat::I32 => device.build_input_stream(&config, move |data: &[i32], _: &_| drop(sender.try_send(data.iter().map(|sample| *sample as f32 / 2_147_483_648.0).collect())), failed, None),
        other => return Err(format!("unsupported microphone sample format {other:?}")),
    }
    .map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok((stream, config.sample_rate, config.channels, name))
}

impl Microphone {
    pub fn open(device: Option<&str>) -> Result<Self, String> {
        let (ready_tx, ready_rx) = bounded::<Result<(u32, u16, String), String>>(1);
        let (sender, receiver) = bounded::<Vec<f32>>(256);
        let stop = Arc::new(AtomicBool::new(false));
        let wanted = device.map(str::to_string);
        let stopping = stop.clone();
        let handle = std::thread::Builder::new()
            .name(String::from("shade-microphone"))
            .spawn(move || match open_input(wanted.as_deref(), sender) {
                Ok((stream, rate, channels, name)) => {
                    let _ = ready_tx.send(Ok((rate, channels, name)));
                    while !stopping.load(Ordering::Acquire) {
                        std::thread::park_timeout(Duration::from_millis(250));
                    }
                    drop(stream);
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        let (sample_rate, channels, name) = ready_rx.recv_timeout(Duration::from_secs(5)).map_err(|_| String::from("the microphone did not start"))??;
        Ok(Self { receiver, sample_rate, channels, name, stop, thread: handle.thread().clone() })
    }

    pub async fn open_async(device: Option<String>) -> Result<Self, String> {
        crate::tasks::spawn_blocking(move || Self::open(device.as_deref())).await.map_err(|error| error.to_string())?
    }

    pub fn receiver(&self) -> &Receiver<Vec<f32>> {
        &self.receiver
    }

    pub fn read(&self) -> Vec<f32> {
        self.receiver.try_iter().flatten().collect()
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared_stream(target: ([f32; 2], Option<super::super::dsp::Occlusion>)) -> Arc<StreamShared> {
        Arc::new(StreamShared {
            queue: Mutex::new(VecDeque::new()),
            rate: 24_000,
            target: Mutex::new(target),
            occlusion: Mutex::new(super::super::occlusion::SourceCache::default()),
            volume: AtomicU32::new(1.0f32.to_bits()),
            emitter: Mutex::new(None),
            range: Mutex::new((10.0, 100.0)),
            alive: AtomicBool::new(true),
            attached: AtomicBool::new(true),
            bound: AtomicUsize::new(0),
            paused: AtomicBool::new(false),
            consumed: AtomicU64::new(0),
        })
    }

    #[test]
    fn stream_voices_apply_occlusion() {
        let occluded = super::super::dsp::Occlusion { gain: 0.5, cutoff: super::super::dsp::OPEN_CUTOFF, smoothing: 0.0 };
        let shared = shared_stream(([1.0, 1.0], Some(occluded)));
        shared.queue.lock().extend(std::iter::repeat_n([1.0, -1.0], 2_400));
        let mut voice = StreamVoice::new(shared.clone(), 48_000);
        voice.gains = [1.0, 1.0];
        let samples: Vec<f32> = (&mut voice).take(4_000).collect();
        assert!(samples[200..].chunks_exact(2).all(|frame| (frame[0] - 0.5).abs() < 1e-3 && (frame[1] + 0.5).abs() < 1e-3), "occlusion halves a 3D stream");
    }

    #[test]
    fn stream_voices_resample_and_follow_their_gain() {
        let shared = shared_stream(([0.5, 0.5], None));
        shared.queue.lock().extend(std::iter::repeat_n([1.0, -1.0], 2_400));
        let mut voice = StreamVoice::new(shared.clone(), 48_000);
        voice.gains = [0.5, 0.5];
        let samples: Vec<f32> = (&mut voice).take(10_400).collect();
        assert!(samples[200..9_000].chunks_exact(2).all(|frame| (frame[0] - 0.5).abs() < 1e-3 && (frame[1] + 0.5).abs() < 1e-3));
        assert!(samples[9_800..].iter().all(|sample| sample.abs() < 1e-3), "silence after the buffer runs out");
        shared.alive.store(false, Ordering::Release);
        assert!(voice.next().is_none());
    }

    #[test]
    fn paused_streams_hold_their_queue_and_count_what_they_play() {
        let shared = shared_stream(([1.0, 1.0], None));
        shared.queue.lock().extend(std::iter::repeat_n([0.5, 0.5], 1_000));
        let mut voice = StreamVoice::new(shared.clone(), 24_000);
        voice.gains = [1.0, 1.0];
        let _: Vec<f32> = (&mut voice).take(200).collect();
        let played = shared.consumed.load(Ordering::Acquire);
        assert!((99..=101).contains(&played), "{played}");
        shared.paused.store(true, Ordering::Release);
        let quiet: Vec<f32> = (&mut voice).take(20_000).collect();
        assert_eq!(shared.consumed.load(Ordering::Acquire), played);
        assert!(quiet[19_000..].iter().all(|sample| sample.abs() < 1e-3), "a paused stream fades to silence");
        shared.paused.store(false, Ordering::Release);
        let _: Vec<f32> = (&mut voice).take(200).collect();
        assert!(shared.consumed.load(Ordering::Acquire) > played);
        assert!(shared.queue.lock().len() + voice.local.len() + shared.consumed.load(Ordering::Acquire) as usize >= 999);
    }

    #[test]
    fn live_readers_resample_and_bound_streams_leave_the_bus() {
        let queue = LiveQueue::new(24_000);
        queue.push(&[[0.5, -0.5]; 1_000]);
        let mut reader = queue.reader();
        let frames: Vec<[f32; 2]> = (0..1_900).map(|_| reader.next_frame(1.0, 48_000.0)).collect();
        assert!(frames[10..1_900].iter().all(|frame| (frame[0] - 0.5).abs() < 1e-4 && (frame[1] + 0.5).abs() < 1e-4));
        let stream = AudioStream::new(24_000);
        stream.set_bound(true);
        let mut voice = StreamVoice::new(stream.shared().clone(), 48_000);
        assert!(voice.next().is_none());
        assert!(stream.is_playing());
        stream.push(&[0.25, 0.5], 2);
        assert_eq!(stream.take_frames(), vec![[0.25, 0.5]]);
    }

    #[test]
    fn output_taps_receive_blocks_only_while_open() {
        let mut buffer = TapBuffer::new(48_000);
        for _ in 0..TAP_BLOCK_FRAMES {
            buffer.push([0.25, -0.25]);
        }
        let tap = tap_output(4);
        for _ in 0..TAP_BLOCK_FRAMES * 2 {
            buffer.push([0.25, -0.25]);
        }
        let blocks = tap.drain();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].samples.len(), TAP_BLOCK_FRAMES * 2);
        assert_eq!(blocks[0].samples[1], -0.25);
        drop(tap);
        assert_eq!(TAP_COUNT.load(Ordering::Acquire), 0);
    }
}
