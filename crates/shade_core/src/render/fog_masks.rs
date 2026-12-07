use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use crossbeam_channel::{Receiver, TryRecvError};
use rayon::prelude::*;

use super::fog_volumes::noise_amount;
use crate::enums::LayerShape;
use crate::overlap_box::{BASE, HIDDEN, LayerKey, Snapshot, claim, shape_distance};

pub const MIN_RESOLUTION: u32 = 32;
pub const MAX_RESOLUTION: u32 = 64;
const TEXEL_STUDS: f32 = 2.0;
const SOFTEN_TEXELS: f32 = 0.75;
const OFFSET_STEPS: f32 = 512.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaskRegion {
    pub code: u16,
    pub center: Vec3,
    pub rotation: Mat3,
    pub half: Vec3,
    pub shape: LayerShape,
    pub band: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaskBake {
    pub dims: UVec3,
    pub transform: Transform,
    pub frame: Transform,
    pub code: u16,
    pub regions: Vec<MaskRegion>,
    pub soften: f32,
    pub noise: Option<(u8, Vec3)>,
}

#[derive(Debug, PartialEq)]
pub enum MaskPlan {
    Empty,
    Full,
    Bake(Vec<MaskRegion>),
}

pub enum Display {
    Hidden,
    Plain,
    Masked(Transform, Handle<Image>),
}

pub fn resolution(size: Vec3) -> UVec3 {
    let axis = |extent: f32| ((extent.abs() / TEXEL_STUDS).ceil() as u32).clamp(MIN_RESOLUTION, MAX_RESOLUTION);
    UVec3::new(axis(size.x), axis(size.y), axis(size.z))
}

pub fn soften(size: Vec3, dims: UVec3) -> f32 {
    (size.abs() / dims.max(UVec3::ONE).as_vec3()).max_element() * SOFTEN_TEXELS
}

pub fn quantize(offset: Vec3) -> Vec3 {
    let stepped = (offset * OFFSET_STEPS).round() / OFFSET_STEPS;
    Vec3::new(stepped.x.rem_euclid(1.0), stepped.y.rem_euclid(1.0), stepped.z.rem_euclid(1.0))
}

fn reach(rotation: Mat3, half: Vec3) -> Vec3 {
    Vec3::new(rotation.row(0).abs().dot(half), rotation.row(1).abs().dot(half), rotation.row(2).abs().dot(half))
}

pub fn plan(snapshot: &Snapshot, key: LayerKey, transform: &Transform, soften: f32) -> MaskPlan {
    if key.code == HIDDEN {
        return MaskPlan::Empty;
    }
    let rotation = Mat3::from_quat(transform.rotation);
    let half = transform.scale.abs() * 0.5;
    let extent = reach(rotation, half);
    let corners: [Vec3; 8] = std::array::from_fn(|index| {
        let sign = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
        transform.translation + rotation * (Vec3::new(sign(1), sign(2), sign(4)) * half)
    });
    let mut regions = Vec::new();
    for region in snapshot.ordered(key.slot) {
        let own = region.code == key.code;
        let band = region.band().max(soften);
        let region_extent = reach(region.cframe.rotation, region.half.abs() + Vec3::splat(band));
        if (region.cframe.position - transform.translation).abs().cmpgt(extent + region_extent).any() {
            if own {
                return MaskPlan::Empty;
            }
            continue;
        }
        let covers = corners.iter().all(|corner| region.distance(*corner) <= -band);
        if covers && !own {
            return MaskPlan::Empty;
        }
        if covers && regions.is_empty() {
            return MaskPlan::Full;
        }
        regions.push(MaskRegion { code: region.code, center: region.cframe.position, rotation: region.cframe.rotation, half: region.half, shape: region.shape, band: region.band() });
        if own {
            return MaskPlan::Bake(regions);
        }
    }
    match (key.is_base(), regions.is_empty()) {
        (true, true) => MaskPlan::Full,
        (true, false) => MaskPlan::Bake(regions),
        (false, _) => MaskPlan::Empty,
    }
}

pub fn support(transform: &Transform, region: &MaskRegion, soften: f32) -> Option<Transform> {
    let rotation = Mat3::from_quat(transform.rotation);
    let inverse = rotation.transpose();
    let center = inverse * (region.center - transform.translation);
    let extent = reach(inverse * region.rotation, region.half.abs() + Vec3::splat(region.band.max(soften)));
    let half = transform.scale.abs() * 0.5;
    let low = (center - extent).max(-half);
    let high = (center + extent).min(half);
    if (high - low).cmple(Vec3::splat(1.0e-3)).any() {
        return None;
    }
    Some(Transform { translation: transform.translation + rotation * ((low + high) * 0.5), rotation: transform.rotation, scale: high - low })
}

struct Prepared {
    inverse: Mat3,
    center: Vec3,
    half: Vec3,
    shape: LayerShape,
    band: f32,
    code: u16,
    reach: f32,
}

fn span(region: &Prepared, row: Vec3, step: Vec3, count: usize) -> (usize, usize) {
    let offset = row - region.center;
    let a = step.length_squared();
    let b = 2.0 * step.dot(offset);
    let c = offset.length_squared() - region.reach * region.reach;
    if a <= 0.0 {
        return if c <= 0.0 { (0, count) } else { (0, 0) };
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return (0, 0);
    }
    let root = discriminant.sqrt();
    let low = ((-b - root) / (2.0 * a)).floor().clamp(0.0, count as f32);
    let high = (((-b + root) / (2.0 * a)).ceil() + 1.0).clamp(0.0, count as f32);
    (low as usize, high as usize)
}

fn weight(regions: &[Prepared], spans: &[(usize, usize)], x: usize, code: u16, point: Vec3) -> f32 {
    let mut remaining = 1.0;
    for (region, (low, high)) in regions.iter().zip(spans) {
        let claim = if x < *low || x >= *high { 0.0 } else { claim(shape_distance(region.shape, region.inverse * (point - region.center), region.half), region.band) };
        if region.code == code {
            return remaining * claim;
        }
        remaining *= 1.0 - claim;
        if remaining <= 0.0 {
            return 0.0;
        }
    }
    if code == BASE { remaining } else { 0.0 }
}

struct Tap {
    low: usize,
    high: usize,
    fraction: f32,
}

fn tap(coordinate: f32, size: usize) -> Tap {
    let point = coordinate * size as f32 - 0.5;
    let floor = point.floor();
    let low = (floor as i64).rem_euclid(size as i64) as usize;
    Tap { low, high: (low + 1) % size, fraction: point - floor }
}

fn taps(count: usize, start: f32, step: f32, size: usize) -> Vec<Tap> {
    (0..count).map(|index| tap(start + step * index as f32, size)).collect()
}

fn tapped(base: &[u8], size: usize, x: &Tap, y: &Tap, z: &Tap) -> f32 {
    let at = |x: usize, y: usize, z: usize| base[(z * size + y) * size + x] as f32;
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(at(x.low, y.low, z.low), at(x.high, y.low, z.low), x.fraction);
    let x10 = lerp(at(x.low, y.high, z.low), at(x.high, y.high, z.low), x.fraction);
    let x01 = lerp(at(x.low, y.low, z.high), at(x.high, y.low, z.high), x.fraction);
    let x11 = lerp(at(x.low, y.high, z.high), at(x.high, y.high, z.high), x.fraction);
    lerp(lerp(x00, x10, y.fraction), lerp(x01, x11, y.fraction), z.fraction) / 255.0
}

pub fn sample_noise(base: &[u8], size: usize, uvw: Vec3) -> f32 {
    tapped(base, size, &tap(uvw.x, size), &tap(uvw.y, size), &tap(uvw.z, size))
}

pub fn bake(job: &MaskBake, noise: Option<&[u8]>) -> Vec<u8> {
    let dims = job.dims.max(UVec3::ONE);
    let (nx, ny, nz) = (dims.x as usize, dims.y as usize, dims.z as usize);
    let regions: Vec<Prepared> = job
        .regions
        .iter()
        .map(|region| {
            let band = region.band.max(job.soften);
            Prepared { inverse: region.rotation.transpose(), center: region.center, half: region.half, shape: region.shape, band, code: region.code, reach: region.half.abs().length() + 2.0 * band + 1.0e-3 }
        })
        .collect();
    let rotation = Mat3::from_quat(job.transform.rotation);
    let scale = job.transform.scale;
    let cell = scale / dims.as_vec3();
    let (step_x, step_y, step_z) = (rotation.x_axis * cell.x, rotation.y_axis * cell.y, rotation.z_axis * cell.z);
    let origin = job.transform.translation + rotation * (cell * 0.5 - scale * 0.5);
    let size = noise.map_or(0, |base| (base.len() as f64).cbrt().round() as usize);
    let noise = match (job.noise, noise) {
        (Some((level, offset)), Some(base)) if level > 0 && size > 0 && size * size * size == base.len() => {
            let shift = Mat3::from_quat(job.frame.rotation).transpose() * (job.transform.translation - job.frame.translation);
            let start = (shift + cell * 0.5 - scale * 0.5) / job.frame.scale + Vec3::splat(0.5) + offset;
            let step = cell / job.frame.scale;
            let axes = [taps(nx, start.x, step.x, size), taps(ny, start.y, step.y, size), taps(nz, start.z, step.z, size)];
            Some((noise_amount(level), axes, base))
        }
        _ => None,
    };
    let mut data = vec![0u8; nx * ny * nz];
    data.par_chunks_mut(nx * ny).enumerate().for_each(|(z, slice)| {
        let mut spans = Vec::with_capacity(regions.len());
        for y in 0..ny {
            let row = origin + step_y * y as f32 + step_z * z as f32;
            spans.clear();
            spans.extend(regions.iter().map(|region| span(region, row, step_x, nx)));
            for x in 0..nx {
                let mut value = weight(&regions, &spans, x, job.code, row + step_x * x as f32);
                if value > 0.0
                    && let Some((amount, axes, base)) = &noise
                {
                    value *= (1.0 - amount) + amount * tapped(base, size, &axes[0][x], &axes[1][y], &axes[2][z]);
                }
                slice[y * nx + x] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    });
    data
}

pub fn mask_image(dims: UVec3, data: Vec<u8>) -> Image {
    let mut image = Image::new(Extent3d { width: dims.x, height: dims.y, depth_or_array_layers: dims.z }, TextureDimension::D3, data, TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.set_address_mode(ImageAddressMode::ClampToEdge);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

pub fn compatible(done: &MaskBake, wanted: &MaskBake) -> bool {
    done.code == wanted.code && done.noise.map(|(level, _)| level) == wanted.noise.map(|(level, _)| level)
}

#[derive(Default)]
pub struct MaskState {
    image: Option<Handle<Image>>,
    dims: UVec3,
    shown: Option<MaskBake>,
    flight: Option<(MaskBake, Receiver<Vec<u8>>)>,
}

impl MaskState {
    pub fn reset(&mut self) {
        self.shown = None;
        self.flight = None;
    }

    pub fn shown(&self) -> Option<&MaskBake> {
        self.shown.as_ref()
    }

    pub fn in_flight(&self) -> bool {
        self.flight.is_some()
    }

    pub fn take_image(&mut self) -> Option<Handle<Image>> {
        self.reset();
        self.image.take()
    }

    pub fn receive(&mut self) -> Option<(MaskBake, Vec<u8>)> {
        let result = self.flight.as_ref()?.1.try_recv();
        match result {
            Ok(data) => self.flight.take().map(|(bake, _)| (bake, data)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.flight = None;
                None
            }
        }
    }

    pub fn wants(&self, wanted: &MaskBake) -> bool {
        self.flight.is_none() && self.shown.as_ref() != Some(wanted)
    }

    pub fn start(&mut self, job: MaskBake, receiver: Receiver<Vec<u8>>) {
        self.flight = Some((job, receiver));
    }

    pub fn accept(&mut self, done: MaskBake) {
        self.dims = done.dims;
        self.shown = Some(done);
    }

    fn apply(&mut self, done: MaskBake, data: Vec<u8>, images: &mut Assets<Image>) {
        let same = self.dims == done.dims;
        match self.image.as_ref().filter(|handle| images.contains(*handle)).cloned() {
            Some(handle) => {
                if let Some(mut image) = images.get_mut(&handle) {
                    if same {
                        image.data = Some(data);
                    } else {
                        *image = mask_image(done.dims, data);
                    }
                }
            }
            None => self.image = Some(images.add(mask_image(done.dims, data))),
        }
        self.accept(done);
    }
}

pub struct Request<'a> {
    pub snapshot: &'a Snapshot,
    pub key: LayerKey,
    pub transform: Transform,
    pub noise: Option<(u8, Vec3)>,
    pub base: Option<&'a Arc<Vec<u8>>>,
    pub displayed: bool,
}

pub fn wanted_bake(request: &Request) -> Result<MaskBake, Display> {
    let frame = request.transform;
    let blur = soften(frame.scale, resolution(frame.scale));
    let regions = match plan(request.snapshot, request.key, &frame, blur) {
        MaskPlan::Empty => return Err(Display::Hidden),
        MaskPlan::Full => return Err(Display::Plain),
        MaskPlan::Bake(regions) => regions,
    };
    let transform = match regions.last() {
        Some(own) if !request.key.is_base() => support(&frame, own, blur).ok_or(Display::Hidden)?,
        _ => frame,
    };
    let dims = resolution(transform.scale);
    Ok(MaskBake {
        dims,
        transform,
        frame,
        code: request.key.code,
        regions,
        soften: soften(transform.scale, dims),
        noise: request.noise.filter(|_| request.base.is_some()).map(|(level, offset)| (level, quantize(offset))),
    })
}

pub fn update(mask: &mut MaskState, request: Request, images: &mut Assets<Image>) -> Display {
    let wanted = match wanted_bake(&request) {
        Ok(wanted) => wanted,
        Err(display) => {
            mask.reset();
            return display;
        }
    };
    if let Some((done, data)) = mask.receive()
        && compatible(&done, &wanted)
    {
        mask.apply(done, data, images);
    }
    if mask.wants(&wanted) {
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let base = request.base.cloned();
        let job = wanted.clone();
        crate::tasks::spawn_blocking(move || {
            let _ = sender.send(bake(&job, base.as_deref().map(Vec::as_slice)));
        });
        mask.start(wanted, receiver);
    }
    match (&mask.shown, &mask.image) {
        (Some(done), Some(image)) => Display::Masked(done.transform, image.clone()),
        _ if request.displayed => Display::Plain,
        _ => Display::Hidden,
    }
}

#[cfg(test)]
mod tests;
