use bevy::math::{Vec2, Vec3};

use super::noise::{fbm2, fbm3, value3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Block,
    Ball,
    Cylinder,
    Wedge,
    Terrain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerRule {
    pub palette: u8,
    pub min_height: f32,
    pub max_height: f32,
    pub min_slope: f32,
    pub max_slope: f32,
    pub depth: f32,
    pub blend: f32,
}

impl Default for LayerRule {
    fn default() -> Self {
        Self { palette: 0, min_height: f32::NEG_INFINITY, max_height: f32::INFINITY, min_slope: 0.0, max_slope: 180.0, depth: 0.0, blend: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChunkSpec {
    pub center: Vec3,
    pub size: Vec3,
    pub shape: Shape,
    pub smoothness: f32,
    pub jaggedness: f32,
    pub seed: u32,
    pub palette: u8,
    pub layers: Vec<LayerRule>,
}

fn rounded_box(q: Vec3, half: Vec3, radius: f32) -> f32 {
    let d = q.abs() - (half - Vec3::splat(radius));
    d.max(Vec3::ZERO).length() + d.max_element().min(0.0) - radius
}

impl ChunkSpec {
    pub fn half(&self) -> Vec3 {
        (self.size * 0.5).max(Vec3::splat(0.05))
    }

    fn amplitude(&self) -> f32 {
        self.jaggedness.clamp(0.0, 1.0) * self.size.min_element().max(0.1) * 0.18
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let margin = Vec3::splat(self.amplitude() + 0.5);
        (self.center - self.half() - margin, self.center + self.half() + margin)
    }

    pub fn contains(&self, point: Vec3) -> bool {
        let (low, high) = self.bounds();
        point.cmpge(low).all() && point.cmple(high).all()
    }

    pub fn distance(&self, point: Vec3) -> f32 {
        let q = point - self.center;
        let half = self.half();
        let smoothness = self.smoothness.clamp(0.0, 1.0);
        let base = match self.shape {
            Shape::Block => rounded_box(q, half, smoothness * half.min_element()),
            Shape::Ball => {
                let k0 = (q / half).length();
                let k1 = (q / (half * half)).length();
                if k1 > 0.0 { k0 * (k0 - 1.0) / k1 } else { -half.min_element() }
            }
            Shape::Cylinder => {
                let radius = half.x.min(half.z);
                let radial = Vec2::new(q.x / half.x, q.z / half.z).length() * radius;
                let round = smoothness * radius.min(half.y);
                let d = Vec2::new(radial - radius + round, q.y.abs() - half.y + round);
                d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - round
            }
            Shape::Wedge => {
                let normal = Vec3::new(0.0, half.z, half.y).normalize();
                rounded_box(q, half, smoothness * half.min_element() * 0.5).max(q.dot(normal))
            }
            Shape::Terrain => {
                let scale = (self.size.x.max(self.size.z) * 0.45).max(8.0);
                let octaves = 2 + ((1.0 - smoothness) * 4.0).round() as u32;
                let raw = fbm2(Vec2::new(point.x, point.z) / scale, octaves, self.seed);
                let height = ((raw - 0.5) * 1.8 + 0.5).clamp(0.08, 1.0);
                let surface = -half.y + self.size.y * height;
                ((q.y - surface) * 0.7).max(rounded_box(q, half, 0.0))
            }
        };
        let amplitude = self.amplitude();
        if amplitude <= 0.0 {
            return base;
        }
        let frequency = 1.0 / (self.size.min_element() * 0.22).max(1.5);
        base + amplitude * (fbm3(point * frequency, 3, self.seed.wrapping_add(101)) * 2.0 - 1.0) * 2.0
    }

    pub fn material(&self, point: Vec3, distance: f32) -> u8 {
        if self.layers.is_empty() {
            return self.palette;
        }
        let e = 0.35;
        let gradient = Vec3::new(
            self.distance(point + Vec3::X * e) - distance,
            self.distance(point + Vec3::Y * e) - distance,
            self.distance(point + Vec3::Z * e) - distance,
        );
        let slope = gradient.try_normalize().map(|normal| normal.y.clamp(-1.0, 1.0).acos().to_degrees()).unwrap_or(0.0);
        let depth = (-distance).max(0.0);
        for (index, layer) in self.layers.iter().enumerate() {
            let jitter = if layer.blend > 0.0 { (value3(point / layer.blend.max(0.5), self.seed.wrapping_add(index as u32 * 31)) - 0.5) * layer.blend } else { 0.0 };
            let height = point.y + jitter;
            if height < layer.min_height || height > layer.max_height {
                continue;
            }
            let slope = slope + jitter * 4.0;
            if slope < layer.min_slope || slope > layer.max_slope {
                continue;
            }
            if layer.depth > 0.0 && depth > layer.depth + jitter * 0.5 {
                continue;
            }
            return layer.palette;
        }
        self.palette
    }
}

#[derive(Clone, Debug, Default)]
pub struct DrawPlan {
    pub chunks: Vec<ChunkSpec>,
    pub links: Vec<(usize, usize, f32)>,
}

impl DrawPlan {
    pub fn single(chunk: ChunkSpec) -> Self {
        Self { chunks: vec![chunk], links: Vec::new() }
    }

    fn link(&self, a: usize, b: usize) -> f32 {
        self.links
            .iter()
            .filter(|(first, second, _)| (*first == a && *second == b) || (*first == b && *second == a))
            .map(|(_, _, blend)| *blend)
            .fold(0.0, f32::max)
    }

    pub fn max_blend(&self) -> f32 {
        self.links.iter().map(|(_, _, blend)| *blend).fold(0.0, f32::max)
    }

    pub fn merge_smoothing(&self) -> f32 {
        self.chunks.iter().map(|chunk| chunk.smoothness.clamp(0.0, 1.0) * 2.0).fold(0.0, f32::max)
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let margin = Vec3::splat(self.max_blend());
        self.chunks.iter().map(ChunkSpec::bounds).reduce(|(low, high), (other_low, other_high)| (low.min(other_low), high.max(other_high))).map(|(low, high)| (low - margin, high + margin))
    }

    pub fn sample(&self, point: Vec3) -> Option<(f32, u8)> {
        let mut combined: Option<f32> = None;
        let mut owner: Option<(usize, f32, f32)> = None;
        for (index, chunk) in self.chunks.iter().enumerate() {
            if !chunk.contains(point) {
                continue;
            }
            let distance = chunk.distance(point);
            let blend = (0..index).filter(|other| self.chunks[*other].contains(point)).map(|other| self.link(index, other)).fold(0.0, f32::max);
            combined = Some(match combined {
                None => distance,
                Some(current) if blend > 0.0 => {
                    let h = (0.5 + 0.5 * (distance - current) / blend).clamp(0.0, 1.0);
                    distance + (current - distance) * h - blend * h * (1.0 - h)
                }
                Some(current) => current.min(distance),
            });
            let score = match owner {
                Some((current, _, _)) => {
                    let blend = self.link(index, current);
                    distance + if blend > 0.0 { (value3(point / blend.max(0.5), chunk.seed ^ 0x5bd1) - 0.5) * blend } else { 0.0 }
                }
                None => distance,
            };
            if owner.is_none_or(|(_, best, _)| score < best) {
                owner = Some((index, score, distance));
            }
        }
        let combined = combined?;
        let (index, _, distance) = owner?;
        Some((combined, self.chunks[index].material(point, distance)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(center: Vec3, size: Vec3, shape: Shape, palette: u8) -> ChunkSpec {
        ChunkSpec { center, size, shape, smoothness: 0.0, jaggedness: 0.0, seed: 1, palette, layers: Vec::new() }
    }

    #[test]
    fn shapes_and_plans_report_distances_and_materials() {
        let block = chunk(Vec3::ZERO, Vec3::splat(4.0), Shape::Block, 1);
        assert!((block.distance(Vec3::new(3.0, 0.0, 0.0)) - 1.0).abs() < 1e-4);
        assert!(block.distance(Vec3::ZERO) < 0.0);
        let ball = chunk(Vec3::ZERO, Vec3::splat(4.0), Shape::Ball, 1);
        assert!((ball.distance(Vec3::new(0.0, 3.0, 0.0)) - 1.0).abs() < 0.05);
        let terrain = chunk(Vec3::ZERO, Vec3::new(40.0, 10.0, 40.0), Shape::Terrain, 1);
        assert!(terrain.distance(Vec3::new(0.0, -4.9, 0.0)) < 0.0);
        assert!(terrain.distance(Vec3::new(0.0, 4.99, 0.0)) >= -0.01);

        let mut layered = chunk(Vec3::ZERO, Vec3::splat(4.0), Shape::Block, 1);
        layered.layers.push(LayerRule { palette: 2, max_slope: 30.0, depth: 0.5, ..LayerRule::default() });
        assert_eq!(layered.material(Vec3::new(0.0, 1.9, 0.0), layered.distance(Vec3::new(0.0, 1.9, 0.0))), 2);
        assert_eq!(layered.material(Vec3::new(1.9, 0.0, 0.0), layered.distance(Vec3::new(1.9, 0.0, 0.0))), 1);
        assert_eq!(layered.material(Vec3::new(0.0, 0.0, 0.0), layered.distance(Vec3::ZERO)), 1);

        let plan = DrawPlan { chunks: vec![chunk(Vec3::ZERO, Vec3::splat(4.0), Shape::Block, 1), chunk(Vec3::new(4.0, 0.0, 0.0), Vec3::splat(4.0), Shape::Block, 2)], links: vec![(0, 1, 2.0)] };
        let (distance, material) = plan.sample(Vec3::new(-1.0, 0.0, 0.0)).unwrap();
        assert!(distance < 0.0);
        assert_eq!(material, 1);
        assert_eq!(plan.sample(Vec3::new(5.0, 0.0, 0.0)).unwrap().1, 2);
        assert!(plan.sample(Vec3::new(50.0, 0.0, 0.0)).is_none());
        let (low, high) = plan.bounds().unwrap();
        assert!(low.x < -2.0 && high.x > 6.0);
    }
}
