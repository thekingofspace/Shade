use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

use crate::instance::{Instance, WeakInstance};

pub const PREFIX: &str = "editable://";
pub const MAX_SIDE: u32 = 4096;
pub const MAX_TEXT_SIZE: f32 = 1024.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    BlendSourceOver,
    Overwrite,
    Add,
    Multiply,
}

#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub revision: u64,
    pub pixelated: bool,
}

static REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");
static BOLD: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Bold.ttf");

impl Pixels {
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
        Self { width, height, data: vec![0; (width * height * 4) as usize], revision: 1, pixelated: false }
    }

    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Self {
        Self { width, height, data, revision: 1, pixelated: false }
    }

    fn index(&self, x: i64, y: i64) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height).then(|| ((y as u32 * self.width + x as u32) * 4) as usize)
    }

    pub fn get(&self, x: i64, y: i64) -> Option<[f32; 4]> {
        let index = self.index(x, y)?;
        Some([0, 1, 2, 3].map(|channel| self.data[index + channel] as f32 / 255.0))
    }

    pub fn put(&mut self, x: i64, y: i64, color: [f32; 4], coverage: f32, combine: Combine) {
        let Some(index) = self.index(x, y) else {
            return;
        };
        let dst = [0, 1, 2, 3].map(|channel| self.data[index + channel] as f32 / 255.0);
        let alpha = (color[3] * coverage).clamp(0.0, 1.0);
        let out = match combine {
            Combine::Overwrite => {
                let keep = 1.0 - coverage.clamp(0.0, 1.0);
                [0, 1, 2, 3].map(|channel| dst[channel] * keep + color[channel] * (1.0 - keep))
            }
            Combine::BlendSourceOver => {
                let out_alpha = alpha + dst[3] * (1.0 - alpha);
                if out_alpha <= 0.0 {
                    [0.0; 4]
                } else {
                    let out = [0, 1, 2].map(|channel| (color[channel] * alpha + dst[channel] * dst[3] * (1.0 - alpha)) / out_alpha);
                    [out[0], out[1], out[2], out_alpha]
                }
            }
            Combine::Add => [dst[0] + color[0] * alpha, dst[1] + color[1] * alpha, dst[2] + color[2] * alpha, dst[3].max(alpha)],
            Combine::Multiply => [dst[0] * (1.0 - alpha + color[0] * alpha), dst[1] * (1.0 - alpha + color[1] * alpha), dst[2] * (1.0 - alpha + color[2] * alpha), dst[3]],
        };
        for channel in 0..4 {
            self.data[index + channel] = (out[channel].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }

    pub fn fill(&mut self, color: [f32; 4]) {
        let bytes = color.map(|value| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        for pixel in self.data.chunks_exact_mut(4) {
            pixel.copy_from_slice(&bytes);
        }
    }

    pub fn rectangle(&mut self, x: f32, y: f32, width: f32, height: f32, color: [f32; 4], combine: Combine) {
        let (x0, y0) = (x.floor() as i64, y.floor() as i64);
        let (x1, y1) = ((x + width).ceil() as i64, (y + height).ceil() as i64);
        for py in y0.max(0)..y1.min(self.height as i64) {
            for px in x0.max(0)..x1.min(self.width as i64) {
                let cover_x = ((px as f32 + 1.0).min(x + width) - (px as f32).max(x)).clamp(0.0, 1.0);
                let cover_y = ((py as f32 + 1.0).min(y + height) - (py as f32).max(y)).clamp(0.0, 1.0);
                self.put(px, py, color, cover_x * cover_y, combine);
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, color: [f32; 4], combine: Combine) {
        let (x0, y0) = ((cx - radius - 1.0).floor() as i64, (cy - radius - 1.0).floor() as i64);
        let (x1, y1) = ((cx + radius + 1.0).ceil() as i64, (cy + radius + 1.0).ceil() as i64);
        for py in y0.max(0)..y1.min(self.height as i64) {
            for px in x0.max(0)..x1.min(self.width as i64) {
                let distance = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
                let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.put(px, py, color, coverage, combine);
                }
            }
        }
    }

    pub fn line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, thickness: f32, color: [f32; 4], combine: Combine) {
        let half = (thickness.max(0.1)) * 0.5;
        let (x0, y0) = ((ax.min(bx) - half - 1.0).floor() as i64, (ay.min(by) - half - 1.0).floor() as i64);
        let (x1, y1) = ((ax.max(bx) + half + 1.0).ceil() as i64, (ay.max(by) + half + 1.0).ceil() as i64);
        let (dx, dy) = (bx - ax, by - ay);
        let length_squared = (dx * dx + dy * dy).max(1e-6);
        for py in y0.max(0)..y1.min(self.height as i64) {
            for px in x0.max(0)..x1.min(self.width as i64) {
                let (qx, qy) = (px as f32 + 0.5 - ax, py as f32 + 0.5 - ay);
                let t = ((qx * dx + qy * dy) / length_squared).clamp(0.0, 1.0);
                let distance = ((qx - dx * t).powi(2) + (qy - dy * t).powi(2)).sqrt();
                let coverage = (half - distance + 0.5).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.put(px, py, color, coverage, combine);
                }
            }
        }
    }

    pub fn image(&mut self, x: i64, y: i64, source: &Pixels, combine: Combine) {
        let (left, top) = ((-x).max(0), (-y).max(0));
        let right = (source.width as i64).min(self.width as i64 - x);
        let bottom = (source.height as i64).min(self.height as i64 - y);
        for sy in top..bottom {
            for sx in left..right {
                if let Some(color) = source.get(sx, sy) {
                    self.put(x + sx, y + sy, color, 1.0, combine);
                }
            }
        }
    }

    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: [f32; 4], bold: bool, combine: Combine) -> (f32, f32) {
        let font = FontRef::try_from_slice(if bold { BOLD } else { REGULAR }).expect("bundled font parses");
        let size = if size.is_finite() { size.clamp(1.0, MAX_TEXT_SIZE) } else { 1.0 };
        let scaled = font.as_scaled(PxScale::from(size));
        let line_height = scaled.height() + scaled.line_gap();
        let mut caret_y = y + scaled.ascent();
        let mut widest: f32 = 0.0;
        for line in text.split('\n') {
            let mut caret_x = x;
            let mut previous = None;
            for character in line.chars() {
                let id = scaled.glyph_id(character);
                if let Some(previous) = previous {
                    caret_x += scaled.kern(previous, id);
                }
                let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(caret_x, caret_y));
                caret_x += scaled.h_advance(id);
                previous = Some(id);
                if let Some(outline) = font.outline_glyph(glyph) {
                    let bounds = outline.px_bounds();
                    if bounds.max.x < 0.0 || bounds.max.y < 0.0 || bounds.min.x > self.width as f32 || bounds.min.y > self.height as f32 {
                        continue;
                    }
                    outline.draw(|gx, gy, coverage| {
                        if coverage > 0.0 {
                            self.put(bounds.min.x as i64 + gx as i64, bounds.min.y as i64 + gy as i64, color, coverage, combine);
                        }
                    });
                }
            }
            widest = widest.max(caret_x - x);
            caret_y += line_height;
        }
        (widest, caret_y - y - scaled.ascent() + scaled.descent().abs())
    }

    pub fn read(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        if x + width > self.width || y + height > self.height {
            return Err(format!("region {x},{y} {width}x{height} is outside the {}x{} image", self.width, self.height));
        }
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for row in y..y + height {
            let start = ((row * self.width + x) * 4) as usize;
            out.extend_from_slice(&self.data[start..start + (width * 4) as usize]);
        }
        Ok(out)
    }

    pub fn write(&mut self, x: u32, y: u32, width: u32, height: u32, bytes: &[u8]) -> Result<(), String> {
        if x + width > self.width || y + height > self.height {
            return Err(format!("region {x},{y} {width}x{height} is outside the {}x{} image", self.width, self.height));
        }
        if bytes.len() != (width * height * 4) as usize {
            return Err(format!("expected {} bytes (RGBA for {width}x{height}), got {}", width * height * 4, bytes.len()));
        }
        for row in 0..height {
            let target = (((y + row) * self.width + x) * 4) as usize;
            let source = (row * width * 4) as usize;
            self.data[target..target + (width * 4) as usize].copy_from_slice(&bytes[source..source + (width * 4) as usize]);
        }
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
        let mut data = vec![0u8; (width * height * 4) as usize];
        for y in 0..height.min(self.height) {
            for x in 0..width.min(self.width) {
                let from = ((y * self.width + x) * 4) as usize;
                let to = ((y * width + x) * 4) as usize;
                data[to..to + 4].copy_from_slice(&self.data[from..from + 4]);
            }
        }
        self.width = width;
        self.height = height;
        self.data = data;
    }
}

struct Entry {
    owner: WeakInstance,
    pixels: Arc<RwLock<Pixels>>,
}

static STORE: LazyLock<Mutex<HashMap<Uuid, Entry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn path_for(uuid: Uuid) -> String {
    format!("{PREFIX}{uuid}")
}

pub fn lookup(path: &str) -> Option<Arc<RwLock<Pixels>>> {
    let uuid = Uuid::parse_str(path.strip_prefix(PREFIX)?).ok()?;
    STORE.lock().get(&uuid).map(|entry| entry.pixels.clone())
}

pub fn all() -> Vec<(String, Arc<RwLock<Pixels>>)> {
    let mut store = STORE.lock();
    store.retain(|_, entry| entry.owner.upgrade().is_some_and(|owner| !owner.is_destroyed()));
    store.iter().map(|(uuid, entry)| (path_for(*uuid), entry.pixels.clone())).collect()
}

pub fn pixels(instance: &Instance, current: &str) -> Arc<RwLock<Pixels>> {
    let uuid = instance.uuid();
    let mut store = STORE.lock();
    if let Some(entry) = store.get(&uuid) {
        return entry.pixels.clone();
    }
    let copied = current.strip_prefix(PREFIX).and_then(|id| Uuid::parse_str(id).ok()).and_then(|source| store.get(&source)).map(|entry| entry.pixels.read().clone());
    let pixels = Arc::new(RwLock::new(copied.unwrap_or_else(|| Pixels::new(256, 256))));
    store.insert(uuid, Entry { owner: WeakInstance::from(Some(instance)), pixels: pixels.clone() });
    pixels
}

pub fn adopt(instance: &Instance, pixels: Pixels) -> Arc<RwLock<Pixels>> {
    let pixels = Arc::new(RwLock::new(pixels));
    STORE.lock().insert(instance.uuid(), Entry { owner: WeakInstance::from(Some(instance)), pixels: pixels.clone() });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_reading_and_writing_pixels() {
        let mut pixels = Pixels::new(32, 16);
        pixels.fill([0.0, 0.0, 0.0, 1.0]);
        pixels.rectangle(2.0, 2.0, 4.0, 4.0, [1.0, 0.0, 0.0, 1.0], Combine::BlendSourceOver);
        assert_eq!(pixels.get(3, 3), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(pixels.get(7, 7), Some([0.0, 0.0, 0.0, 1.0]));
        pixels.circle(20.0, 8.0, 4.0, [0.0, 1.0, 0.0, 0.5], Combine::BlendSourceOver);
        let blended = pixels.get(20, 8).unwrap();
        assert!((blended[1] - 0.5).abs() < 0.02 && blended[3] > 0.99);
        pixels.line(0.0, 15.5, 31.0, 15.5, 1.0, [0.0, 0.0, 1.0, 1.0], Combine::Overwrite);
        assert!(pixels.get(10, 15).unwrap()[2] > 0.9);
        let region = pixels.read(2, 2, 2, 2).unwrap();
        assert_eq!(region.len(), 16);
        assert_eq!(&region[0..4], &[255, 0, 0, 255]);
        pixels.write(0, 0, 1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(&pixels.data[0..4], &[1, 2, 3, 4]);
        assert!(pixels.write(31, 15, 2, 2, &[0; 16]).is_err());
        let before: u32 = pixels.data.iter().map(|value| *value as u32).sum();
        let (width, height) = pixels.text("Hi", 0.0, 0.0, 12.0, [1.0, 1.0, 1.0, 1.0], false, Combine::BlendSourceOver);
        assert!(width > 5.0 && height > 8.0);
        let after: u32 = pixels.data.iter().map(|value| *value as u32).sum();
        assert!(after > before);
        pixels.resize(8, 8);
        assert_eq!((pixels.width, pixels.height, pixels.data.len()), (8, 8, 256));
    }
}
