use std::io::Cursor;
use std::sync::Arc;

use matroska_demuxer::{Frame, MatroskaFile, TrackType};
use rayon::prelude::*;

pub const VIDEO_EXTENSIONS: [&str; 2] = ["webm", "mkv"];

pub fn is_video_path(path: &str) -> bool {
    let file = path.split('#').next().unwrap_or(path);
    std::path::Path::new(file)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| VIDEO_EXTENSIONS.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    I400,
    I420,
    I422,
    I444,
}

impl Layout {
    pub fn chroma_size(self, width: usize, height: usize) -> (usize, usize) {
        match self {
            Self::I400 => (0, 0),
            Self::I420 => (width.div_ceil(2), height.div_ceil(2)),
            Self::I422 => (width.div_ceil(2), height),
            Self::I444 => (width, height),
        }
    }

    fn shifts(self) -> (usize, usize) {
        match self {
            Self::I400 | Self::I444 => (0, 0),
            Self::I420 => (1, 1),
            Self::I422 => (1, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Identity,
    Bt601,
    Bt709,
    Bt2020,
}

impl Matrix {
    pub fn from_av1(code: u32) -> Self {
        match code {
            0 => Self::Identity,
            1 => Self::Bt709,
            9 | 10 => Self::Bt2020,
            _ => Self::Bt601,
        }
    }

    fn weights(self) -> (f32, f32) {
        match self {
            Self::Identity | Self::Bt709 => (0.2126, 0.0722),
            Self::Bt601 => (0.299, 0.114),
            Self::Bt2020 => (0.2627, 0.0593),
        }
    }
}

pub struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    pub layout: Layout,
    pub bits: u32,
    pub luma: &'a [u8],
    pub blue: &'a [u8],
    pub red: &'a [u8],
    pub luma_stride: usize,
    pub chroma_stride: usize,
    pub matrix: Matrix,
    pub full_range: bool,
}

const FRACTION: i32 = 12;
const PARALLEL_ROWS: usize = 32;
const PARALLEL_PIXELS: usize = 320 * 240;

struct Coefficients {
    luma_offset: i32,
    luma_scale: i32,
    red_from_red: i32,
    green_from_blue: i32,
    green_from_red: i32,
    blue_from_blue: i32,
}

impl Coefficients {
    fn new(matrix: Matrix, full_range: bool) -> Self {
        let one = (1 << FRACTION) as f32;
        let (luma_offset, luma_scale, chroma_scale) = if full_range { (0, 1.0, 1.0) } else { (16, 255.0 / 219.0, 255.0 / 224.0) };
        let (red, blue) = matrix.weights();
        let green = 1.0 - red - blue;
        let fixed = |value: f32| (value * one).round() as i32;
        Self {
            luma_offset,
            luma_scale: fixed(luma_scale),
            red_from_red: fixed(2.0 * (1.0 - red) * chroma_scale),
            green_from_blue: fixed(-2.0 * blue * (1.0 - blue) / green * chroma_scale),
            green_from_red: fixed(-2.0 * red * (1.0 - red) / green * chroma_scale),
            blue_from_blue: fixed(2.0 * (1.0 - blue) * chroma_scale),
        }
    }
}

#[inline(always)]
fn rgba(k: &Coefficients, value: u8, red_add: i32, green_add: i32, blue_add: i32) -> [u8; 4] {
    let base = (value as i32 - k.luma_offset) * k.luma_scale + (1 << (FRACTION - 1));
    [
        ((base + red_add) >> FRACTION).clamp(0, 255) as u8,
        ((base + green_add) >> FRACTION).clamp(0, 255) as u8,
        ((base + blue_add) >> FRACTION).clamp(0, 255) as u8,
        255,
    ]
}

#[inline(always)]
fn chroma_adds(k: &Coefficients, cb: u8, cr: u8) -> (i32, i32, i32) {
    let cb = cb as i32 - 128;
    let cr = cr as i32 - 128;
    (k.red_from_red * cr, k.green_from_blue * cb + k.green_from_red * cr, k.blue_from_blue * cb)
}

fn convert_row(k: &Coefficients, luma: &[u8], blue: &[u8], red: &[u8], shift_x: usize, mono: bool, out: &mut [u8]) {
    if mono {
        for (out, value) in out.chunks_exact_mut(4).zip(luma) {
            out.copy_from_slice(&rgba(k, *value, 0, 0, 0));
        }
        return;
    }
    if shift_x == 0 {
        for (((out, value), cb), cr) in out.chunks_exact_mut(4).zip(luma).zip(blue).zip(red) {
            let (r, g, b) = chroma_adds(k, *cb, *cr);
            out.copy_from_slice(&rgba(k, *value, r, g, b));
        }
        return;
    }
    let pairs = luma.len() / 2;
    let (out_pairs, out_tail) = out.split_at_mut((pairs * 8).min(out.len()));
    for (((out, values), cb), cr) in out_pairs.chunks_exact_mut(8).zip(luma.chunks_exact(2)).zip(blue).zip(red) {
        let (r, g, b) = chroma_adds(k, *cb, *cr);
        out[..4].copy_from_slice(&rgba(k, values[0], r, g, b));
        out[4..].copy_from_slice(&rgba(k, values[1], r, g, b));
    }
    if luma.len() % 2 == 1 && out_tail.len() >= 4 {
        let (r, g, b) = chroma_adds(k, blue.get(pairs).copied().unwrap_or(128), red.get(pairs).copied().unwrap_or(128));
        out_tail[..4].copy_from_slice(&rgba(k, luma[luma.len() - 1], r, g, b));
    }
}

fn narrow(plane: &[u8], start: usize, count: usize, shift: u32, row: &mut Vec<u8>) {
    row.clear();
    let end = ((start + count) * 2).min(plane.len());
    row.extend(plane.get(start * 2..end).unwrap_or(&[]).chunks_exact(2).map(|pair| (u16::from_le_bytes([pair[0], pair[1]]) >> shift).min(255) as u8));
    row.resize(count, 0);
}

fn pick_row(plane: &[u8], start: usize, count: usize) -> &[u8] {
    plane.get(start..start + count).unwrap_or(&[])
}

fn convert_rows(planes: &Planes, k: &Coefficients, first: usize, out: &mut [u8]) {
    let width = planes.width;
    let wide = planes.bits > 8;
    let shift = planes.bits.saturating_sub(8);
    let bytes = if wide { 2 } else { 1 };
    let luma_row = planes.luma_stride / bytes;
    let chroma_row = planes.chroma_stride / bytes;
    let (shift_x, shift_y) = planes.layout.shifts();
    let (chroma_width, _) = planes.layout.chroma_size(width, planes.height);
    let mono = planes.layout == Layout::I400;
    let (mut luma, mut blue, mut red) = (Vec::new(), Vec::new(), Vec::new());
    for (offset, row) in out.chunks_exact_mut(width * 4).enumerate() {
        let y = first + offset;
        let chroma = (y >> shift_y) * chroma_row;
        let (luma_values, blue_values, red_values): (&[u8], &[u8], &[u8]) = if wide {
            narrow(planes.luma, y * luma_row, width, shift, &mut luma);
            if !mono {
                narrow(planes.blue, chroma, chroma_width, shift, &mut blue);
                narrow(planes.red, chroma, chroma_width, shift, &mut red);
            }
            (&luma, &blue, &red)
        } else if mono {
            (pick_row(planes.luma, y * luma_row, width), &[], &[])
        } else {
            (pick_row(planes.luma, y * luma_row, width), pick_row(planes.blue, chroma, chroma_width), pick_row(planes.red, chroma, chroma_width))
        };
        if planes.matrix == Matrix::Identity && !mono {
            for (x, out) in row.chunks_exact_mut(4).enumerate() {
                let c = x >> shift_x;
                out.copy_from_slice(&[
                    red_values.get(c).copied().unwrap_or(0),
                    luma_values.get(x).copied().unwrap_or(0),
                    blue_values.get(c).copied().unwrap_or(0),
                    255,
                ]);
            }
        } else {
            convert_row(k, luma_values, blue_values, red_values, shift_x, mono, row);
        }
    }
}

pub fn to_rgba(planes: &Planes, out: &mut [u8]) {
    let width = planes.width;
    let height = planes.height;
    if width == 0 || height == 0 || out.len() < width * height * 4 {
        return;
    }
    let k = Coefficients::new(planes.matrix, planes.full_range);
    let out = &mut out[..width * height * 4];
    if width * height < PARALLEL_PIXELS {
        convert_rows(planes, &k, 0, out);
        return;
    }
    out.par_chunks_mut(width * 4 * PARALLEL_ROWS).enumerate().for_each(|(index, chunk)| convert_rows(planes, &k, index * PARALLEL_ROWS, chunk));
}

#[derive(Clone, Debug)]
pub struct VideoTrack {
    pub number: u64,
    pub width: u32,
    pub height: u32,
    pub private: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodec {
    Opus,
    Vorbis,
}

#[derive(Clone, Debug)]
pub struct AudioTrack {
    pub number: u64,
    pub codec: AudioCodec,
    pub rate: u32,
    pub channels: usize,
    pub private: Vec<u8>,
    pub delay: f64,
}

#[derive(Debug, PartialEq)]
pub enum Packet {
    Video { time: f64, data: Vec<u8> },
    Audio { time: f64, data: Vec<u8> },
}

pub struct Container {
    file: MatroskaFile<Cursor<Arc<[u8]>>>,
    bytes: Arc<[u8]>,
    scale: f64,
    video: VideoTrack,
    audio: Option<AudioTrack>,
    duration: f64,
    frame_duration: f64,
    keyframes: Vec<u64>,
    frame: Frame,
}

fn demux_error(error: matroska_demuxer::DemuxError) -> String {
    format!("the video file is damaged: {error}")
}

fn tracks(file: &MatroskaFile<Cursor<Arc<[u8]>>>) -> Result<(VideoTrack, Option<AudioTrack>), String> {
    let mut video = None;
    let mut audio = None;
    let mut unsupported = Vec::new();
    for track in file.tracks() {
        match track.track_type() {
            TrackType::Video if video.is_none() => {
                let Some(settings) = track.video() else {
                    continue;
                };
                if track.codec_id() != "V_AV1" {
                    unsupported.push(track.codec_id().to_string());
                    continue;
                }
                video = Some(VideoTrack {
                    number: track.track_number().get(),
                    width: settings.pixel_width().get().min(u32::MAX as u64) as u32,
                    height: settings.pixel_height().get().min(u32::MAX as u64) as u32,
                    private: track.codec_private().map(<[u8]>::to_vec).unwrap_or_default(),
                });
            }
            TrackType::Audio if audio.is_none() => {
                let Some(settings) = track.audio() else {
                    continue;
                };
                let codec = match track.codec_id() {
                    "A_OPUS" => AudioCodec::Opus,
                    "A_VORBIS" => AudioCodec::Vorbis,
                    other => {
                        unsupported.push(other.to_string());
                        continue;
                    }
                };
                audio = Some(AudioTrack {
                    number: track.track_number().get(),
                    codec,
                    rate: settings.sampling_frequency().round().clamp(1.0, 384_000.0) as u32,
                    channels: settings.channels().get().min(255) as usize,
                    private: track.codec_private().map(<[u8]>::to_vec).unwrap_or_default(),
                    delay: if codec == AudioCodec::Opus { track.codec_delay().unwrap_or(0) as f64 / 1.0e9 } else { 0.0 },
                });
            }
            _ => {}
        }
    }
    match video {
        Some(video) => Ok((video, audio)),
        None if unsupported.is_empty() => Err(String::from("the file has no video track")),
        None => Err(format!("unsupported codec {}: Shade plays AV1 video with Opus or Vorbis audio in WebM or Matroska", unsupported.join(", "))),
    }
}

impl Container {
    pub fn open(bytes: Arc<[u8]>) -> Result<Self, String> {
        let mut file = MatroskaFile::open(Cursor::new(bytes.clone())).map_err(|error| format!("not a WebM or Matroska video: {error}"))?;
        let scale = file.info().timestamp_scale().get() as f64 / 1.0e9;
        let header_duration = file.info().duration().map(|ticks| ticks * scale).filter(|seconds| seconds.is_finite() && *seconds > 0.0);
        let (video, audio) = tracks(&file)?;
        let mut frame = Frame::default();
        let mut keyframes = vec![0];
        let mut video_times = Vec::new();
        let mut end = 0.0f64;
        while file.next_frame(&mut frame).map_err(demux_error)? {
            let time = frame.timestamp as f64 * scale;
            if frame.track == video.number {
                video_times.push(time);
                if frame.is_keyframe == Some(true) {
                    keyframes.push(frame.timestamp);
                }
            }
            if let Some(duration) = frame.duration {
                end = end.max(time + duration as f64 * scale);
            }
            end = end.max(time);
        }
        if video_times.is_empty() {
            return Err(String::from("the video track has no frames"));
        }
        keyframes.sort_unstable();
        keyframes.dedup();
        video_times.sort_by(f64::total_cmp);
        let gaps: Vec<f64> = video_times.windows(2).map(|pair| pair[1] - pair[0]).filter(|gap| *gap > 1.0e-4).collect();
        let mut sorted = gaps.clone();
        sorted.sort_by(f64::total_cmp);
        let frame_duration = sorted.get(sorted.len() / 2).copied().unwrap_or(1.0 / 30.0).clamp(1.0 / 240.0, 1.0);
        let last = video_times.last().copied().unwrap_or(0.0) + frame_duration;
        let duration = header_duration.unwrap_or(last.max(end));
        let file = MatroskaFile::open(Cursor::new(bytes.clone())).map_err(demux_error)?;
        Ok(Self { file, bytes, scale, video, audio, duration, frame_duration, keyframes, frame })
    }

    pub fn video(&self) -> &VideoTrack {
        &self.video
    }

    pub fn audio(&self) -> Option<&AudioTrack> {
        self.audio.as_ref()
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn frame_duration(&self) -> f64 {
        self.frame_duration
    }

    pub fn next(&mut self) -> Result<Option<Packet>, String> {
        loop {
            if !self.file.next_frame(&mut self.frame).map_err(demux_error)? {
                return Ok(None);
            }
            let time = self.frame.timestamp as f64 * self.scale;
            if self.frame.track == self.video.number {
                return Ok(Some(Packet::Video { time, data: std::mem::take(&mut self.frame.data) }));
            }
            if self.audio.as_ref().is_some_and(|audio| audio.number == self.frame.track) {
                return Ok(Some(Packet::Audio { time, data: std::mem::take(&mut self.frame.data) }));
            }
        }
    }

    pub fn keyframe_before(&self, time: f64) -> f64 {
        let target = (time.max(0.0) / self.scale).floor() as u64;
        self.keyframes.iter().copied().take_while(|keyframe| *keyframe <= target).last().unwrap_or(0) as f64 * self.scale
    }

    pub fn seek(&mut self, time: f64) -> Result<f64, String> {
        let start = self.keyframe_before(time);
        let ticks = (start / self.scale).round() as u64;
        if ticks == 0 {
            self.file = MatroskaFile::open(Cursor::new(self.bytes.clone())).map_err(demux_error)?;
        } else {
            self.file.seek(ticks).map_err(demux_error)?;
        }
        Ok(start)
    }
}

fn opus_head(private: &[u8], channels: usize) -> (usize, u8) {
    if private.len() >= 19 && &private[..8] == b"OpusHead" {
        (private[9].max(1) as usize, private[18])
    } else {
        (channels.clamp(1, 2), 0)
    }
}

fn xiph_headers(private: &[u8]) -> Option<[&[u8]; 3]> {
    if private.first().copied()? != 2 {
        return None;
    }
    let mut position = 1;
    let mut sizes = [0usize; 2];
    for size in &mut sizes {
        loop {
            let byte = *private.get(position)?;
            position += 1;
            *size += byte as usize;
            if byte != 255 {
                break;
            }
        }
    }
    let first = private.get(position..position + sizes[0])?;
    let second = private.get(position + sizes[0]..position + sizes[0] + sizes[1])?;
    let third = private.get(position + sizes[0] + sizes[1]..)?;
    Some([first, second, third])
}

pub fn downmix_weights(channels: usize) -> Vec<(f32, f32)> {
    const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let names: &[u8] = match channels {
        1 => b"M",
        2 => b"LR",
        3 => b"LCR",
        4 => b"LRlr",
        5 => b"LCRlr",
        6 => b"LCRlrE",
        7 => b"LCRlrcE",
        8 => b"LCRlrlrE",
        _ => b"",
    };
    let mut weights: Vec<(f32, f32)> = (0..channels)
        .map(|index| match names.get(index).copied().unwrap_or(if index % 2 == 0 { b'L' } else { b'R' }) {
            b'M' => (1.0, 1.0),
            b'L' => (1.0, 0.0),
            b'R' => (0.0, 1.0),
            b'C' | b'c' => (SIDE, SIDE),
            b'l' => (SIDE, 0.0),
            b'r' => (0.0, SIDE),
            _ => (0.0, 0.0),
        })
        .collect();
    if channels > 2 {
        let total = weights.iter().map(|weight| weight.0).sum::<f32>().max(1.0);
        for weight in &mut weights {
            weight.0 /= total;
            weight.1 /= total;
        }
    }
    weights
}

enum Codec {
    Opus(Box<opus_pure::OpusDecoder>),
    OpusMulti(Box<opus_pure::OpusMSDecoder>),
    Vorbis { ident: Box<lewton::header::IdentHeader>, setup: Box<lewton::header::SetupHeader>, window: lewton::audio::PreviousWindowRight },
}

pub struct AudioDecoder {
    codec: Codec,
    track: AudioTrack,
    channels: usize,
    weights: Vec<(f32, f32)>,
    scratch: Vec<f32>,
}

const OPUS_RATE: u32 = 48_000;
const OPUS_MAX_FRAME: usize = 5760;

fn codec_for(track: &AudioTrack) -> Result<(Codec, usize), String> {
    match track.codec {
        AudioCodec::Opus => {
            let (channels, family) = opus_head(&track.private, track.channels);
            let codec = if channels <= 2 && family == 0 {
                Codec::Opus(Box::new(opus_pure::OpusDecoder::new(OPUS_RATE as i32, channels).map_err(|error| format!("Opus: {error}"))?))
            } else {
                Codec::OpusMulti(Box::new(opus_pure::OpusMSDecoder::new(OPUS_RATE as i32, channels, family).map_err(|error| format!("Opus: {error}"))?))
            };
            Ok((codec, channels))
        }
        AudioCodec::Vorbis => {
            let [ident, _, setup] = xiph_headers(&track.private).ok_or_else(|| String::from("the Vorbis headers are damaged"))?;
            let ident = lewton::header::read_header_ident(ident).map_err(|error| format!("Vorbis: {error:?}"))?;
            let setup = lewton::header::read_header_setup(setup, ident.audio_channels, (ident.blocksize_0, ident.blocksize_1)).map_err(|error| format!("Vorbis: {error:?}"))?;
            let channels = ident.audio_channels.max(1) as usize;
            Ok((Codec::Vorbis { ident: Box::new(ident), setup: Box::new(setup), window: lewton::audio::PreviousWindowRight::new() }, channels))
        }
    }
}

impl AudioDecoder {
    pub fn new(track: &AudioTrack) -> Result<Self, String> {
        let (codec, channels) = codec_for(track)?;
        Ok(Self { codec, track: track.clone(), channels, weights: downmix_weights(channels), scratch: Vec::new() })
    }

    pub fn rate(&self) -> u32 {
        match &self.codec {
            Codec::Opus(_) | Codec::OpusMulti(_) => OPUS_RATE,
            Codec::Vorbis { ident, .. } => ident.audio_sample_rate.max(1),
        }
    }

    pub fn delay(&self) -> f64 {
        self.track.delay
    }

    pub fn reset(&mut self) {
        if let Ok((codec, _)) = codec_for(&self.track) {
            self.codec = codec;
        }
    }

    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<usize, String> {
        let channels = self.channels;
        let frames = match &mut self.codec {
            Codec::Opus(decoder) => {
                self.scratch.resize(OPUS_MAX_FRAME * channels, 0.0);
                decoder.decode(packet, OPUS_MAX_FRAME, &mut self.scratch).map_err(|error| format!("Opus: {error}"))?
            }
            Codec::OpusMulti(decoder) => {
                self.scratch.resize(OPUS_MAX_FRAME * channels, 0.0);
                decoder.decode(packet, OPUS_MAX_FRAME, &mut self.scratch).map_err(|error| format!("Opus: {error}"))?
            }
            Codec::Vorbis { ident, setup, window } => {
                let decoded: Vec<Vec<f32>> = lewton::audio::read_audio_packet_generic(ident, setup, packet, window).map_err(|error| format!("Vorbis: {error:?}"))?;
                let frames = decoded.first().map(Vec::len).unwrap_or(0);
                self.scratch.clear();
                self.scratch.reserve(frames * channels);
                for index in 0..frames {
                    for channel in 0..channels {
                        self.scratch.push(decoded.get(channel).and_then(|samples| samples.get(index)).copied().unwrap_or(0.0));
                    }
                }
                frames
            }
        };
        let frames = frames.min(self.scratch.len() / channels.max(1));
        out.reserve(frames * 2);
        for frame in self.scratch[..frames * channels].chunks_exact(channels) {
            let (mut left, mut right) = (0.0, 0.0);
            for (sample, weight) in frame.iter().zip(&self.weights) {
                left += sample * weight.0;
                right += sample * weight.1;
            }
            out.push(left);
            out.push(right);
        }
        Ok(frames)
    }
}
