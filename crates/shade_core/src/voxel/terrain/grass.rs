use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::math::Vec3;

use super::eval::{PlanInstance, evaluate_points};
use super::plan::Scalar;
use crate::datatypes::Color3;
use crate::instance::WeakInstance;
use crate::instance::voxel::BladeModifierState;
use crate::voxel::field::PaletteEntry;
use crate::voxel::mesh::BladeSeed;

static GRASS_IDS: AtomicU64 = AtomicU64::new(1);

pub struct GrassLayer {
    pub key: u64,
    pub state: BladeModifierState,
    pub mask: Scalar,
    pub height_scale: Scalar,
    pub tint: [Scalar; 3],
}

pub struct GrassSet {
    pub id: u64,
    pub instance: Arc<PlanInstance>,
    pub layers: Vec<GrassLayer>,
}

fn color(values: [f32; 3]) -> Color3 {
    Color3::new(values[0].clamp(0.0, 1.0), values[1].clamp(0.0, 1.0), values[2].clamp(0.0, 1.0))
}

impl GrassSet {
    pub fn build(instance: Arc<PlanInstance>, materials: &HashMap<String, WeakInstance>) -> Option<Arc<Self>> {
        if instance.plan.grass.is_empty() {
            return None;
        }
        let id = GRASS_IDS.fetch_add(1, Ordering::Relaxed);
        let layers = instance
            .plan
            .grass
            .iter()
            .enumerate()
            .map(|(index, layer)| GrassLayer {
                key: (id << 8) | index as u64,
                state: BladeModifierState {
                    enabled: true,
                    density: instance.scalar(layer.density).clamp(0.0, 64.0),
                    height: instance.scalar(layer.height).clamp(0.01, 100.0),
                    height_variation: instance.scalar(layer.height_variation).clamp(0.0, 1.0),
                    width: instance.scalar(layer.width).clamp(0.005, 10.0),
                    style: layer.style,
                    color: color(instance.vector(layer.color)),
                    tip_color: color(instance.vector(layer.tip_color)),
                    color_variation: instance.scalar(layer.color_variation).clamp(0.0, 1.0),
                    material: materials.get(&layer.material).cloned().unwrap_or_default(),
                    affected_by_wind: layer.affected_by_wind,
                    stiffness: instance.scalar(layer.stiffness).clamp(0.0, 1.0),
                    max_slope: instance.scalar(layer.max_slope).clamp(0.0, 180.0),
                    lod_distance: instance.scalar(layer.lod_distance).clamp(1.0, 100000.0),
                    draw_distance: instance.scalar(layer.draw_distance).clamp(1.0, 100000.0),
                    bend_around_parts: layer.bend_around_parts,
                    seed: instance.scalar(layer.seed).round().clamp(-16_777_215.0, 16_777_215.0) as i32,
                },
                mask: layer.mask,
                height_scale: layer.height_scale,
                tint: layer.tint,
            })
            .collect();
        Some(Arc::new(Self { id, instance, layers }))
    }

    pub fn densities(&self) -> impl Iterator<Item = (u8, f32, u32)> + '_ {
        self.layers.iter().enumerate().filter(|(_, layer)| layer.state.density > 0.0).map(|(index, layer)| (index as u8 + 1, layer.state.density, layer.state.seed as u32))
    }
}

fn keep_roll(position: [f32; 3], layer: u8) -> f32 {
    crate::voxel::terrain::noise::white(position[0], position[1], position[2], 0x9a55 ^ layer as u32)
}

pub fn has_graph_seeds(seeds: &[BladeSeed]) -> bool {
    seeds.iter().any(|seed| seed.kind > 0)
}

pub fn shade_seeds(seeds: &mut Vec<BladeSeed>, palette: &[PaletteEntry], origin: Vec3) {
    let mut groups: HashMap<u64, (Arc<GrassSet>, Vec<usize>)> = HashMap::new();
    for (index, seed) in seeds.iter().enumerate() {
        if seed.kind == 0 {
            continue;
        }
        if let Some(handle) = palette.get(seed.palette as usize).and_then(|entry| entry.grass.as_ref()) {
            groups.entry(handle.0.id).or_insert_with(|| (handle.0.clone(), Vec::new())).1.push(index);
        }
    }
    let mut keep = vec![true; seeds.len()];
    for seed in seeds.iter().enumerate().filter(|(_, seed)| seed.kind > 0).map(|(index, _)| index) {
        let palette_has = palette.get(seeds[seed].palette as usize).is_some_and(|entry| entry.grass.is_some());
        if !palette_has {
            keep[seed] = false;
        }
    }
    for (set, indices) in groups.into_values() {
        let points: Vec<Vec3> = indices.iter().map(|index| origin + Vec3::from_array(seeds[*index].position)).collect();
        let results = evaluate_points(&set.instance, &set.instance.plan.grass_program, &points);
        for (slot, index) in indices.iter().enumerate() {
            let seed = &mut seeds[*index];
            let Some(layer) = set.layers.get(seed.kind as usize - 1) else {
                keep[*index] = false;
                continue;
            };
            let mask = results.get(&set.instance, layer.mask, slot);
            let mask = if mask.is_finite() { mask.clamp(0.0, 1.0) } else { 0.0 };
            if keep_roll(seed.position, seed.kind) >= mask {
                keep[*index] = false;
                continue;
            }
            let scale = results.get(&set.instance, layer.height_scale, slot);
            seed.scale = if scale.is_finite() { scale.clamp(0.0, 16.0) } else { 1.0 };
            seed.tint = layer.tint.map(|component| {
                let value = results.get(&set.instance, component, slot);
                if value.is_finite() { value.clamp(0.0, 4.0) } else { 1.0 }
            });
        }
    }
    let mut index = 0;
    seeds.retain(|_| {
        let kept = keep[index];
        index += 1;
        kept
    });
}
