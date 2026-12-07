use std::collections::HashMap;

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;

use crate::instance::lighting::{CloudsState, DEFAULT_CLOUD_ALTITUDE};
use crate::instance::{ClassHandle, Clouds, Instance};

pub const MAX_CLOUD_LAYERS: usize = 4;
const OFFSET_WRAP: f32 = 4096.0;
const DRIFT: f32 = 0.004;

#[derive(Clone, Debug, PartialEq)]
pub struct CloudLayer {
    pub key: usize,
    pub state: CloudsState,
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct CloudLayerUniform {
    pub color: Vec4,
    pub shape: Vec4,
    pub motion: Vec4,
}

pub fn gather(children: &[Instance]) -> Vec<CloudLayer> {
    let mut layers: Vec<CloudLayer> = children
        .iter()
        .filter_map(Clouds::cast)
        .map(|clouds| CloudLayer { key: clouds.instance().ptr_id(), state: clouds.read(Clone::clone) })
        .filter(|layer| layer.state.enabled)
        .take(MAX_CLOUD_LAYERS)
        .collect();
    order(&mut layers);
    layers
}

pub fn order(layers: &mut [CloudLayer]) {
    layers.sort_by(|a, b| b.state.altitude.total_cmp(&a.state.altitude));
}

pub fn altitude_factor(altitude: f32) -> f32 {
    (altitude / DEFAULT_CLOUD_ALTITUDE).max(0.01)
}

#[derive(Default)]
pub struct CloudOffsets(HashMap<usize, Vec2>);

impl CloudOffsets {
    pub fn advance(&mut self, layers: &[CloudLayer], seconds: f32) {
        self.0.retain(|key, _| layers.iter().any(|layer| layer.key == *key));
        for layer in layers {
            let angle = layer.state.wind_angle.to_radians();
            let offset = self.0.entry(layer.key).or_default();
            *offset += Vec2::new(angle.cos(), angle.sin()) * layer.state.speed * seconds * DRIFT;
            *offset = Vec2::new(offset.x.rem_euclid(OFFSET_WRAP), offset.y.rem_euclid(OFFSET_WRAP));
        }
    }

    pub fn get(&self, key: usize) -> Vec2 {
        self.0.get(&key).copied().unwrap_or_default()
    }
}

pub fn layer_uniform(layer: &CloudLayer, lit: Vec3, offset: Vec2) -> CloudLayerUniform {
    let state = &layer.state;
    CloudLayerUniform {
        color: lit.extend(1.0),
        shape: Vec4::new(state.cover, state.density, state.scale, altitude_factor(state.altitude)),
        motion: Vec4::new(offset.x, offset.y, state.stretch.max(1.0), state.wind_angle.to_radians()),
    }
}

pub fn uniforms(layers: &[CloudLayer], mut lit: impl FnMut(&CloudsState) -> Vec3, offsets: &CloudOffsets) -> [CloudLayerUniform; MAX_CLOUD_LAYERS] {
    let mut out = [CloudLayerUniform::default(); MAX_CLOUD_LAYERS];
    for (slot, layer) in out.iter_mut().zip(layers) {
        *slot = layer_uniform(layer, lit(&layer.state), offsets.get(layer.key));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(key: usize, altitude: f32) -> CloudLayer {
        CloudLayer { key, state: CloudsState { altitude, ..CloudsState::default() } }
    }

    #[test]
    fn layers_draw_highest_first_and_keep_child_order_on_ties() {
        let mut layers = vec![layer(1, 800.0), layer(2, 6000.0), layer(3, 800.0), layer(4, 2000.0)];
        order(&mut layers);
        assert_eq!(layers.iter().map(|layer| layer.key).collect::<Vec<_>>(), vec![2, 4, 1, 3]);
    }

    #[test]
    fn default_layer_matches_the_single_cloud_dome() {
        assert_eq!(altitude_factor(CloudsState::default().altitude), 1.0);
        let only = layer(7, DEFAULT_CLOUD_ALTITUDE);
        let mut offsets = CloudOffsets::default();
        offsets.advance(std::slice::from_ref(&only), 2.0);
        let angle = 30f32.to_radians();
        let expected = Vec2::new(angle.cos(), angle.sin()) * 2.0 * DRIFT;
        assert!((offsets.get(7) - expected).length() < 1e-6);
        let uniform = layer_uniform(&only, Vec3::ONE, offsets.get(7));
        assert_eq!(uniform.shape, Vec4::new(0.45, 0.8, 1.0, 1.0));
        assert_eq!(uniform.motion.z, 1.0);
    }

    #[test]
    fn gather_skips_disabled_layers_and_caps_the_count() {
        let skybox = Instance::new("Skybox").unwrap();
        for index in 0..6 {
            let clouds = Clouds::new();
            clouds.update(|state| {
                state.altitude = 1000.0 + index as f32 * 100.0;
                state.enabled = index != 0;
            });
            clouds.set_parent(Some(&skybox)).unwrap();
        }
        let layers = gather(&skybox.children());
        assert_eq!(layers.len(), MAX_CLOUD_LAYERS);
        let altitudes: Vec<f32> = layers.iter().map(|layer| layer.state.altitude).collect();
        assert_eq!(altitudes, vec![1400.0, 1300.0, 1200.0, 1100.0]);
        let mut offsets = CloudOffsets::default();
        offsets.advance(&layers, 1.0);
        offsets.advance(&layers[..1], 1.0);
        assert_eq!(offsets.0.len(), 1);
    }
}
