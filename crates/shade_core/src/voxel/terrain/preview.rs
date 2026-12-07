use std::sync::Arc;

use bevy::math::{Vec2, Vec3};
use rayon::prelude::*;

use super::eval::{ParamValue, PlanInstance, Space, evaluate_local_points};
use super::plan::{FAR, Scalar, TerrainPlan};

const LEVELS: usize = 48;
const REFINE: usize = 6;

pub struct Preview {
    pub size: usize,
    pub pixels: Vec<[u8; 4]>,
    pub low: f32,
    pub high: f32,
    pub water: f32,
}

#[derive(Clone, Copy, Default)]
struct Column {
    height: f32,
    material: f32,
    water: Option<f32>,
}

fn srgb_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

pub fn render(plan: Arc<TerrainPlan>, seed: i32, parameters: &[(String, ParamValue)], size: Vec3, resolution: usize, root: Option<&std::path::Path>) -> Preview {
    let channels: Vec<(String, u8)> = plan.images.iter().map(|image| (image.path.clone(), image.channel)).collect();
    let owned = PlanInstance::new(plan.clone(), seed, parameters, Space::default(), |path| {
        let channel = channels.iter().find(|(candidate, _)| candidate == path).map(|(_, channel)| *channel).unwrap_or(0);
        super::generate::load_image(root, path, channel)
    });
    let instance = &owned;
    let resolution = resolution.clamp(16, 512);
    let half = (size.abs() * 0.5).max(Vec3::splat(1.0));
    let (bottom, top) = (-half.y, half.y);
    let density = plan.density.unwrap_or(Scalar::Const(FAR));
    let material = plan.material.unwrap_or(Scalar::Const(0.0));
    let (water, _) = plan.water.unwrap_or((Scalar::Const(FAR), Scalar::Const(-1.0)));
    let step = (top - bottom) / (LEVELS - 1) as f32;
    let columns: Vec<Column> = (0..resolution)
        .into_par_iter()
        .flat_map_iter(|row| {
            let z = -half.z + (row as f32 + 0.5) / resolution as f32 * half.z * 2.0;
            let xs: Vec<f32> = (0..resolution).map(|column| -half.x + (column as f32 + 0.5) / resolution as f32 * half.x * 2.0).collect();
            let count = resolution * LEVELS;
            let mut px = Vec::with_capacity(count);
            let mut py = Vec::with_capacity(count);
            for x in &xs {
                for level in 0..LEVELS {
                    px.push(*x);
                    py.push(top - level as f32 * step);
                }
            }
            let coarse = evaluate_local_points(instance, &plan.terrain_program, px, py, vec![z; count]);
            let mut low = vec![bottom; resolution];
            let mut high = vec![top; resolution];
            let mut wet: Vec<Option<f32>> = vec![None; resolution];
            for column in 0..resolution {
                let mut found = false;
                for level in 0..LEVELS {
                    let index = column * LEVELS + level;
                    let y = top - level as f32 * step;
                    let d = coarse.get(instance, density, index);
                    if wet[column].is_none() && coarse.get(instance, water, index) < 0.0 && !(d < 0.0) {
                        wet[column] = Some(y);
                    }
                    if d < 0.0 {
                        low[column] = y;
                        high[column] = (y + step).min(top);
                        found = true;
                        break;
                    }
                }
                if !found {
                    high[column] = bottom;
                    low[column] = bottom;
                }
            }
            for _ in 0..REFINE {
                let middle: Vec<f32> = low.iter().zip(&high).map(|(a, b)| (a + b) * 0.5).collect();
                let refine = evaluate_local_points(instance, &plan.terrain_program, xs.clone(), middle.clone(), vec![z; resolution]);
                for column in 0..resolution {
                    if refine.get(instance, density, column) < 0.0 {
                        low[column] = middle[column];
                    } else {
                        high[column] = middle[column];
                    }
                }
            }
            let surface: Vec<f32> = low.iter().zip(&high).map(|(a, b)| (a + b) * 0.5).collect();
            let probe: Vec<f32> = surface.iter().map(|height| height - 0.5).collect();
            let materials = evaluate_local_points(instance, &plan.terrain_program, xs.clone(), probe, vec![z; resolution]);
            (0..resolution).map(move |column| Column { height: surface[column], material: materials.get(instance, material, column), water: wet[column] }).collect::<Vec<_>>()
        })
        .collect();
    let low = columns.iter().map(|column| column.height).fold(f32::MAX, f32::min);
    let high = columns.iter().map(|column| column.height).fold(f32::MIN, f32::max);
    let colors: Vec<Vec3> = instance.plan.materials.iter().map(|definition| Vec3::from_array(instance.vector(definition.color))).collect();
    let water_color = instance.plan.water_bodies.first().map(|body| Vec3::from_array(instance.vector(body.color))).unwrap_or(Vec3::new(0.1, 0.3, 0.45));
    let cell = Vec2::new(size.x.abs(), size.z.abs()) / resolution as f32;
    let at = |x: usize, z: usize| columns[z.min(resolution - 1) * resolution + x.min(resolution - 1)].height;
    let mut water_total = 0.0;
    let pixels = (0..resolution * resolution)
        .map(|index| {
            let (x, z) = (index % resolution, index / resolution);
            let column = columns[index];
            let dx = (at(x + 1, z) - at(x.saturating_sub(1), z)) / (cell.x.max(0.01) * 2.0);
            let dz = (at(x, z + 1) - at(x, z.saturating_sub(1))) / (cell.y.max(0.01) * 2.0);
            let normal = Vec3::new(-dx, 1.0, -dz).normalize();
            let light = normal.dot(Vec3::new(-0.5, 0.75, -0.45).normalize()).clamp(0.0, 1.0) * 0.75 + 0.3;
            let base = if column.material >= 0.0 { colors.get(column.material.round() as usize).copied().unwrap_or(Vec3::splat(0.5)) } else { Vec3::splat(0.5) };
            let mut color = base * light;
            if let Some(level) = column.water.filter(|level| *level > column.height) {
                water_total += 1.0;
                let depth = (level - column.height).max(0.0);
                let murk = 1.0 - (-depth / 6.0).exp();
                color = color.lerp(water_color * 0.9 + Vec3::splat(0.05), 0.45 + 0.5 * murk);
            }
            [srgb_byte(color.x), srgb_byte(color.y), srgb_byte(color.z), 255]
        })
        .collect();
    Preview { size: resolution, pixels, low, high, water: water_total / (resolution * resolution) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_show_land_and_water() {
        let graph = super::super::templates::island();
        let plan = Arc::new(super::super::compile(&graph).unwrap());
        let preview = render(plan, 1, &[], Vec3::new(512.0, 96.0, 512.0), 48, None);
        assert_eq!(preview.pixels.len(), 48 * 48);
        assert!(preview.high > 5.0 && preview.low < -5.0, "{} {}", preview.low, preview.high);
        assert!(preview.water > 0.3 && preview.water < 0.95, "{}", preview.water);
    }
}
