use std::collections::{HashMap, HashSet};

use bevy::math::Vec3;

use super::dsp::{OPEN_CUTOFF, Occlusion};
use crate::datatypes::Vector3;
use crate::instance::parts::BasePartState;
use crate::instance::sound::{SoundBehaviourState, SoundServiceState};
use crate::instance::voxel::VoxelServiceState;
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::raycast::{RayFilter, raycast_all_in};

pub const REFRESH_INTERVAL: f32 = 0.1;
const TERRAIN_MARGIN: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OcclusionSettings {
    pub volume_reduction: f32,
    pub muffling: f32,
    pub cutoff: f32,
    pub default_dampening: f32,
    pub smoothing: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blocker {
    pub dampening: f32,
    pub muffle: f32,
}

impl Blocker {
    pub fn uniform(amount: f32) -> Self {
        Self { dampening: amount, muffle: amount }
    }
}

pub fn combine(blockers: &[Blocker], settings: &OcclusionSettings) -> Occlusion {
    let mut gain = 1.0f32;
    let mut clarity = 1.0f32;
    for blocker in blockers {
        gain *= 1.0 - blocker.dampening.clamp(0.0, 1.0) * settings.volume_reduction.clamp(0.0, 1.0);
        clarity *= 1.0 - blocker.muffle.clamp(0.0, 1.0) * settings.muffling.clamp(0.0, 1.0);
    }
    let floor = settings.cutoff.clamp(20.0, OPEN_CUTOFF);
    let cutoff = OPEN_CUTOFF * (floor / OPEN_CUTOFF).powf(1.0 - clarity);
    Occlusion { gain, cutoff, smoothing: settings.smoothing.max(0.0) }
}

pub fn behaviour(instance: &Instance) -> Option<Blocker> {
    instance.children().iter().find_map(|child| {
        child.with_state(|state: &SoundBehaviourState| state.enabled.then_some(Blocker { dampening: state.dampening, muffle: state.muffle })).flatten()
    })
}

pub fn resolve(part: &Instance, overrides: &impl Fn(&Instance) -> Option<f32>, default: f32) -> Blocker {
    if let Some(blocker) = behaviour(part) {
        return blocker;
    }
    if let Some(amount) = overrides(part) {
        return Blocker::uniform(amount);
    }
    let material = part.with_state(BasePartState::material).flatten();
    resolve_material(material.as_ref(), overrides, default)
}

pub fn resolve_material(material: Option<&Instance>, overrides: &impl Fn(&Instance) -> Option<f32>, default: f32) -> Blocker {
    if let Some(material) = material {
        if let Some(blocker) = behaviour(material) {
            return blocker;
        }
        if let Some(amount) = overrides(material) {
            return Blocker::uniform(amount);
        }
    }
    Blocker::uniform(default)
}

pub fn emitter(instance: &Instance) -> Option<BasePart> {
    std::iter::once(instance.clone()).chain(instance.ancestors()).find_map(|ancestor| BasePart::cast(&ancestor))
}

#[derive(Default)]
pub struct SourceCache {
    age: Option<f32>,
    targets: HashMap<String, Occlusion>,
}

impl SourceCache {
    pub fn reset(&mut self) {
        self.age = None;
        self.targets.clear();
    }

    pub fn strongest(&self) -> Option<Occlusion> {
        self.targets.values().copied().min_by(|a, b| a.gain.total_cmp(&b.gain).then(a.cutoff.total_cmp(&b.cutoff)))
    }
}

struct Scene {
    groups: HashMap<usize, usize>,
}

impl Scene {
    fn build(game: &Instance) -> Self {
        let (parts, welds) = crate::physics::workspace_parts(game);
        let mut groups = HashMap::new();
        for (group, members) in crate::physics::assemblies(&parts, &welds).into_iter().enumerate() {
            for index in members {
                groups.insert(parts[index].ptr_id(), group);
            }
        }
        Self { groups }
    }
}

pub struct Pass {
    game: Instance,
    service: Instance,
    settings: OcclusionSettings,
    listener: Vec3,
    delta: f32,
    scene: Option<Scene>,
}

impl Pass {
    pub fn new(game: &Instance, service: &Instance, settings: OcclusionSettings, listener: Vec3, delta: f32) -> Self {
        Self { game: game.clone(), service: service.clone(), settings, listener, delta: delta.max(0.0), scene: None }
    }

    pub fn targets(&mut self, cache: &mut SourceCache, seed: u128, emitters: &[(&str, Option<&BasePart>)]) -> Vec<Option<Occlusion>> {
        let due = match cache.age.as_mut() {
            None => {
                cache.age = Some((seed % 1024) as f32 / 1024.0 * REFRESH_INTERVAL);
                true
            }
            Some(age) => {
                *age += self.delta;
                let due = *age >= REFRESH_INTERVAL;
                if due {
                    *age %= REFRESH_INTERVAL;
                }
                due
            }
        };
        if due {
            cache.targets.clear();
        }
        emitters
            .iter()
            .map(|(key, part)| {
                let part = (*part)?;
                if let Some(target) = cache.targets.get(*key) {
                    return Some(*target);
                }
                let target = self.occlusion(part);
                cache.targets.insert((*key).to_string(), target);
                Some(target)
            })
            .collect()
    }

    pub fn occlusion(&mut self, emitter: &BasePart) -> Occlusion {
        let origin = Vector3::from_vec3(self.listener);
        let direction = Vector3::from_vec3(emitter.cframe().position) - origin;
        let length = direction.magnitude();
        if length < 1e-3 {
            return combine(&[], &self.settings);
        }
        let service = &self.service;
        let overrides = |instance: &Instance| service.with_state(|state: &SoundServiceState| state.overrides.get(instance)).flatten();
        let default = self.settings.default_dampening;
        let game = &self.game;
        let scene = self.scene.get_or_insert_with(|| Scene::build(game));
        let mut ignored_parts = HashSet::new();
        let mut ignored_groups = HashSet::new();
        for owner in std::iter::once(emitter.instance().clone()).chain(emitter.ancestors()).filter(|owner| owner.is_a("BasePart")) {
            ignored_parts.insert(owner.ptr_id());
            ignored_groups.extend(scene.groups.get(&owner.ptr_id()).copied());
        }
        let ignored = |part: &BasePart| ignored_parts.contains(&part.ptr_id()) || scene.groups.get(&part.ptr_id()).is_some_and(|group| ignored_groups.contains(group));
        let mut blockers: Vec<Blocker> = raycast_all_in(game, origin, direction, &RayFilter::default())
            .into_iter()
            .filter(|hit| !ignored(&hit.part))
            .map(|hit| resolve(hit.part.instance(), &overrides, default))
            .collect();
        blockers.extend(terrain(game, origin, direction, length, &overrides, default));
        combine(&blockers, &self.settings)
    }
}

fn terrain(game: &Instance, origin: Vector3, direction: Vector3, length: f32, overrides: &impl Fn(&Instance) -> Option<f32>, default: f32) -> Option<Blocker> {
    let service = game.find_first_child_of_class("VoxelService")?;
    let field = service.with_state(|state: &VoxelServiceState| state.field.clone())?;
    let material = {
        let guard = field.try_read()?;
        if guard.block_count() == 0 {
            return None;
        }
        let (distance, normal) = guard.raycast(origin.to_vec3(), direction.to_vec3(), length)?;
        if distance > length - TERRAIN_MARGIN {
            return None;
        }
        let position = origin.to_vec3() + direction.to_vec3() / length * distance;
        guard.material_at(position - normal * guard.voxel_size() * 0.5).and_then(|id| guard.palette().get(id as usize)).and_then(|entry| entry.material.upgrade())
    };
    Some(resolve_material(material.filter(|material| !material.is_destroyed()).as_ref(), overrides, default))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::sound::SoundBehaviour;
    use crate::instance::{DataModel, Material, Part, Variant};

    const SETTINGS: OcclusionSettings = OcclusionSettings { volume_reduction: 0.5, muffling: 1.0, cutoff: 400.0, default_dampening: 0.5, smoothing: 0.25 };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3 * b.abs().max(1.0)
    }

    #[test]
    fn dampening_combines_multiplicatively() {
        let open = combine(&[], &SETTINGS);
        assert_eq!(open.gain, 1.0);
        assert!(close(open.cutoff, OPEN_CUTOFF));
        assert!(open.is_open());
        let one = combine(&[Blocker::uniform(1.0)], &SETTINGS);
        assert!(close(one.gain, 0.5));
        assert!(close(one.cutoff, 400.0), "a fully muffling part reaches the floor cutoff: {}", one.cutoff);
        let two = combine(&[Blocker::uniform(0.5), Blocker::uniform(0.5)], &SETTINGS);
        assert!(close(two.gain, 0.75 * 0.75));
        let muffle = 1.0 - 0.5f32 * 0.5;
        assert!(close(two.cutoff, OPEN_CUTOFF * (400.0 / OPEN_CUTOFF).powf(muffle)));
        let half = combine(&[Blocker::uniform(0.5)], &SETTINGS);
        assert!(half.cutoff > two.cutoff && two.cutoff > one.cutoff, "more walls muffle more");
        let clear = combine(&[Blocker::uniform(0.0), Blocker::uniform(0.0)], &SETTINGS);
        assert!(clear.is_open(), "parts with no dampening let sound through");
        let independent = combine(&[Blocker { dampening: 1.0, muffle: 0.0 }], &SETTINGS);
        assert!(close(independent.gain, 0.5) && close(independent.cutoff, OPEN_CUTOFF));
        let silent = combine(&[Blocker::uniform(1.0)], &OcclusionSettings { volume_reduction: 1.0, ..SETTINGS });
        assert_eq!(silent.gain, 0.0);
        let clamped = combine(&[Blocker::uniform(4.0)], &SETTINGS);
        assert_eq!(clamped, one);
        assert_eq!(one.smoothing, 0.25);
    }

    #[test]
    fn precedence_runs_from_part_to_material_to_default() {
        let material = Material::new();
        let part = Part::new();
        part.set_material(Some(&material));
        let overrides = crate::instance::sound::DampeningOverrides::default();
        let lookup_with = |overrides: &crate::instance::sound::DampeningOverrides| {
            let overrides = overrides.clone();
            move |instance: &Instance| overrides.get(instance)
        };
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.3));
        let mut overrides = overrides;
        overrides.set(material.instance(), 0.4);
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.4));
        let material_behaviour = SoundBehaviour::new();
        material_behaviour.set_property("Dampening", Variant::Number(0.6)).unwrap();
        material_behaviour.set_property("Muffle", Variant::Number(0.1)).unwrap();
        material_behaviour.set_parent(Some(material.instance())).unwrap();
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker { dampening: 0.6, muffle: 0.1 });
        overrides.set(part.instance(), 0.7);
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.7));
        let part_behaviour = SoundBehaviour::new();
        part_behaviour.set_property("Dampening", Variant::Number(0.9)).unwrap();
        part_behaviour.set_property("Muffle", Variant::Number(0.2)).unwrap();
        part_behaviour.set_parent(Some(part.instance())).unwrap();
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker { dampening: 0.9, muffle: 0.2 });
        part_behaviour.set_property("Enabled", Variant::Bool(false)).unwrap();
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.7), "a disabled SoundBehaviour is skipped");
        assert!(overrides.clear(part.instance()));
        assert!(!overrides.clear(part.instance()));
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker { dampening: 0.6, muffle: 0.1 });
        material_behaviour.destroy().unwrap();
        assert_eq!(resolve(part.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.4));
        let other = Part::new();
        assert_eq!(resolve(other.instance(), &lookup_with(&overrides), 0.3), Blocker::uniform(0.3), "overrides belong to one instance");
    }

    fn wall(workspace: &Instance, position: Vector3, size: Vector3) -> Part {
        let part = Part::new();
        part.set_anchored(true);
        part.set_size(size);
        part.set_position(position);
        part.set_parent(Some(workspace)).unwrap();
        part
    }

    #[test]
    fn rays_from_the_listener_collect_blocking_parts() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap().instance().clone();
        let service = game.sound().unwrap().instance().clone();
        let speaker = wall(&workspace, Vector3::new(0.0, 0.0, -20.0), Vector3::new(1.0, 1.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(pass.occlusion(&speaker).is_open(), "nothing between the camera and the speaker");
        let first = wall(&workspace, Vector3::new(0.0, 0.0, -10.0), Vector3::new(8.0, 8.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        let blocked = pass.occlusion(&speaker);
        assert!(close(blocked.gain, 0.75), "one default wall: {blocked:?}");
        let second = wall(&workspace, Vector3::new(0.0, 0.0, -15.0), Vector3::new(8.0, 8.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&speaker).gain, 0.75 * 0.75), "two walls");
        let behind = wall(&workspace, Vector3::new(0.0, 0.0, -30.0), Vector3::new(8.0, 8.0, 1.0));
        let beside = wall(&workspace, Vector3::new(20.0, 0.0, -10.0), Vector3::new(8.0, 8.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&speaker).gain, 0.75 * 0.75), "parts behind the speaker or off the line don't count");
        second.set_property("CanQuery", Variant::Bool(false)).unwrap();
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&speaker).gain, 0.75), "CanQuery false parts never block");
        let weld = Instance::new("Weld").unwrap();
        weld.set_property("Part0", Variant::Instance(Some(speaker.instance().clone()))).unwrap();
        weld.set_property("Part1", Variant::Instance(Some(first.instance().clone()))).unwrap();
        weld.set_parent(Some(&workspace)).unwrap();
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(pass.occlusion(&speaker).is_open(), "the speaker's own assembly is ignored");
        weld.destroy().unwrap();
        let holder = wall(&workspace, Vector3::new(0.0, 0.0, -12.0), Vector3::new(8.0, 8.0, 1.0));
        let child = wall(holder.instance(), Vector3::new(2.0, 0.0, -20.0), Vector3::new(1.0, 1.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&child).gain, 0.75), "the speaker's ancestor parts are ignored, the other wall still blocks");
        service.with_state_mut(|state: &mut SoundServiceState| state.overrides.set(first.instance(), 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&speaker).gain, 0.5 * 0.75), "SetPartDampening applies to the wall, the holder stays at the default");
        service.with_state_mut(|state: &mut SoundServiceState| state.overrides.set(first.instance(), 0.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.0);
        assert!(close(pass.occlusion(&speaker).gain, 0.75), "a wall at 0 dampening lets sound through");
        drop((behind, beside));
    }

    #[test]
    fn tuning_properties_show_only_while_occlusion_is_on() {
        use crate::instance::ClassExt;
        let game = DataModel::new(None);
        let service = game.sound().unwrap().instance().clone();
        let class = service.class();
        assert!(class.property_shown(&service, "SoundOcclusion"));
        assert!(class.property_shown(&service, "SoundDampeningMode"));
        for name in crate::instance::sound::OCCLUSION_TUNING {
            assert!(class.find_property(name).is_some(), "{name} exists");
            assert!(!class.property_shown(&service, name), "{name} is hidden while occlusion is off");
        }
        service.set_property("SoundOcclusion", Variant::Bool(true)).unwrap();
        assert!(crate::instance::sound::OCCLUSION_TUNING.iter().all(|name| class.property_shown(&service, name)));
        assert_eq!(service.with_state(|state: &SoundServiceState| state.occlusion_settings().map(|settings| settings.default_dampening)).flatten(), Some(0.5));
    }

    #[test]
    fn caches_refresh_on_an_interval_and_skip_flat_sources() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap().instance().clone();
        let service = game.sound().unwrap().instance().clone();
        let speaker = wall(&workspace, Vector3::new(0.0, 0.0, -20.0), Vector3::new(1.0, 1.0, 1.0));
        let mut cache = SourceCache::default();
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.02);
        let first = pass.targets(&mut cache, 0, &[("direct", Some(&speaker)), ("flat", None)]);
        assert!(first[0].is_some_and(|target| target.is_open()));
        assert!(first[1].is_none(), "flat outputs are never occluded");
        wall(&workspace, Vector3::new(0.0, 0.0, -10.0), Vector3::new(8.0, 8.0, 1.0));
        let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.02);
        assert!(pass.targets(&mut cache, 0, &[("direct", Some(&speaker))])[0].unwrap().is_open(), "cached until the next refresh");
        for _ in 0..5 {
            let mut pass = Pass::new(game.instance(), &service, SETTINGS, Vec3::ZERO, 0.02);
            pass.targets(&mut cache, 0, &[("direct", Some(&speaker))]);
        }
        assert!(close(cache.strongest().unwrap().gain, 0.75), "refreshed after {REFRESH_INTERVAL} seconds");
    }
}
