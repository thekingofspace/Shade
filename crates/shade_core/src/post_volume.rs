use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::datatypes::Color3;
use crate::instance::post_volume::{PostEffectState, PostProcessingVolumeState, VOLUME_NAME};
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::shading::parameters::{ShaderParameters, ShaderTextures};

pub const MAX_VOLUMES: usize = 31;
pub const MAX_EFFECTS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum EffectKind {
    Outline { color: Color3, thickness: f32, depth_threshold: f32, normal_threshold: f32 },
    Cel { bands: i32, smoothness: f32, shadow_tint: Color3 },
    Posterize { levels: i32 },
    Pixelate { size: i32 },
    Grade { exposure: f32, brightness: f32, contrast: f32, saturation: f32, temperature: f32, tint: f32, hue: f32, tint_color: Color3 },
    Blur { radius: f32 },
    Shader { path: String, parameters: ShaderParameters, textures: ShaderTextures },
}

impl EffectKind {
    pub fn name(&self) -> &'static str {
        match self {
            EffectKind::Outline { .. } => "OutlineEffect",
            EffectKind::Cel { .. } => "CelShadingEffect",
            EffectKind::Posterize { .. } => "PosterizeEffect",
            EffectKind::Pixelate { .. } => "PixelateEffect",
            EffectKind::Grade { .. } => "ColorGradeEffect",
            EffectKind::Blur { .. } => "BlurEffect",
            EffectKind::Shader { .. } => "ShaderEffect",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub kind: EffectKind,
    pub intensity: f32,
}

pub fn effect_of(instance: &Instance) -> Option<Effect> {
    let state = instance.with_state(|state: &PostEffectState| (state.enabled && state.intensity > 0.0).then(|| state.clone()))??;
    let kind = match instance.class_name() {
        "OutlineEffect" if state.thickness > 0.0 => EffectKind::Outline {
            color: state.color,
            thickness: state.thickness,
            depth_threshold: state.depth_threshold,
            normal_threshold: state.normal_threshold,
        },
        "CelShadingEffect" => EffectKind::Cel { bands: state.bands.max(2), smoothness: state.smoothness, shadow_tint: state.shadow_tint },
        "PosterizeEffect" => EffectKind::Posterize { levels: state.levels.max(2) },
        "PixelateEffect" if state.pixel_size > 1 => EffectKind::Pixelate { size: state.pixel_size },
        "ColorGradeEffect" => EffectKind::Grade {
            exposure: state.exposure,
            brightness: state.brightness,
            contrast: state.contrast,
            saturation: state.saturation,
            temperature: state.temperature,
            tint: state.tint,
            hue: state.hue,
            tint_color: state.tint_color,
        },
        "BlurEffect" if state.radius >= 0.5 => EffectKind::Blur { radius: state.radius },
        "ShaderEffect" if !state.shader.trim().is_empty() => EffectKind::Shader { path: state.shader.trim().to_string(), parameters: state.parameters, textures: state.textures },
        _ => return None,
    };
    Some(Effect { kind, intensity: state.intensity.min(1.0) })
}

pub fn effects(volume: &Instance) -> Vec<Effect> {
    volume.children().iter().filter_map(effect_of).take(MAX_EFFECTS).collect()
}

pub fn is_target_class(instance: &Instance) -> bool {
    instance.is_a("Model") || instance.is_a("Folder") || instance.is_a("BasePart") || instance.class_name() == "Workspace"
}

pub fn target(volume: &Instance) -> Option<Instance> {
    let adornee = volume.with_state(|state: &PostProcessingVolumeState| state.adornee.upgrade())?.filter(|adornee| !adornee.is_destroyed());
    adornee.or_else(|| volume.parent()).filter(is_target_class)
}

pub fn enabled(volume: &Instance) -> bool {
    volume.with_state(|state: &PostProcessingVolumeState| state.enabled).unwrap_or(false)
}

fn in_workspace(instance: &Instance, workspace: &Instance) -> bool {
    instance == workspace || instance.is_descendant_of(workspace)
}

pub fn volumes_in(workspace: &Instance) -> std::sync::Arc<Vec<Instance>> {
    workspace.cached_class_matching("post_volumes", &[VOLUME_NAME], |instance| instance.class_name() == VOLUME_NAME)
}

#[derive(Clone, Debug)]
pub struct Volume {
    pub instance: Instance,
    pub target: Instance,
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, Default)]
pub struct Resolution {
    pub volumes: Vec<Volume>,
    pub parts: Vec<(BasePart, usize)>,
}

impl Resolution {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn owner_of(&self, part: &Instance) -> Option<&Volume> {
        self.parts.iter().find(|(candidate, _)| candidate.instance() == part).map(|(_, volume)| &self.volumes[*volume])
    }
}

pub fn resolve(workspace: &Instance) -> Resolution {
    let mut volumes: Vec<Volume> = Vec::new();
    let mut seen_targets: HashMap<usize, usize> = HashMap::new();
    for instance in volumes_in(workspace).iter() {
        if !enabled(instance) {
            continue;
        }
        let Some(target) = target(instance).filter(|target| in_workspace(target, workspace)) else {
            continue;
        };
        if seen_targets.contains_key(&target.ptr_id()) {
            continue;
        }
        seen_targets.insert(target.ptr_id(), volumes.len());
        volumes.push(Volume { instance: instance.clone(), target, effects: effects(instance) });
    }
    let mut order: Vec<usize> = (0..volumes.len()).collect();
    order.sort_by_key(|index| volumes[*index].target.ancestors().count());
    let mut owners: HashMap<usize, usize> = HashMap::new();
    let mut parts: Vec<BasePart> = Vec::new();
    let excluded = if volumes.is_empty() { Default::default() } else { crate::raycast::excluded_parts(workspace) };
    for index in order {
        let target = &volumes[index].target;
        let mut claim = |part: BasePart| {
            if excluded.contains(&part.ptr_id()) {
                return;
            }
            if owners.insert(part.ptr_id(), index).is_none() {
                parts.push(part);
            }
        };
        if let Some(part) = target.cast::<BasePart>() {
            claim(part);
        }
        for descendant in target.cached_descendants().iter() {
            if let Some(part) = descendant.cast::<BasePart>() {
                claim(part);
            }
        }
    }
    let parts = parts
        .into_iter()
        .filter_map(|part| {
            let owner = *owners.get(&part.ptr_id())?;
            (!volumes[owner].effects.is_empty()).then_some((part, owner))
        })
        .collect();
    Resolution { volumes, parts }
}

pub fn revision_key(workspace: &Instance) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    workspace.ptr_id().hash(&mut hasher);
    for volume in volumes_in(workspace).iter() {
        volume.ptr_id().hash(&mut hasher);
        volume.revision().hash(&mut hasher);
        for child in volume.children() {
            child.ptr_id().hash(&mut hasher);
            child.revision().hash(&mut hasher);
        }
        if let Some(target) = target(volume) {
            target.ptr_id().hash(&mut hasher);
            target.revision().hash(&mut hasher);
            target.subtree_revision().hash(&mut hasher);
            in_workspace(&target, workspace).hash(&mut hasher);
        }
    }
    hasher.finish()
}

#[derive(Clone, Debug, Default)]
pub struct SlotTable {
    slots: HashMap<usize, u8>,
}

impl SlotTable {
    pub fn assign(&mut self, volumes: &[usize]) -> Vec<Option<u8>> {
        self.slots.retain(|volume, _| volumes.contains(volume));
        volumes
            .iter()
            .map(|volume| {
                if let Some(slot) = self.slots.get(volume) {
                    return Some(*slot);
                }
                let free = (1..=MAX_VOLUMES as u8).find(|slot| !self.slots.values().any(|used| used == slot))?;
                self.slots.insert(*volume, free);
                Some(free)
            })
            .collect()
    }

    pub fn slot(&self, volume: usize) -> Option<u8> {
        self.slots.get(&volume).copied()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests;
