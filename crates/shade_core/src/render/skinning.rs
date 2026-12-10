use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::math::Mat4;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;

use super::parts::PartRenderer;
use crate::animation::Pose;

#[derive(Component)]
pub struct SkinJoint;

struct Posed {
    binds: Arc<[Mat4]>,
    serial: u64,
}

struct Skin {
    joints: Vec<Entity>,
    needed: usize,
    posed: Option<Posed>,
}

#[derive(Default)]
pub struct Skins {
    skins: HashMap<Entity, Skin>,
    identity: HashMap<usize, Handle<SkinnedMeshInverseBindposes>>,
    bindposes: HashMap<usize, (Arc<[Mat4]>, Handle<SkinnedMeshInverseBindposes>)>,
}

fn joint_transform(pose: &Pose) -> Transform {
    Transform { translation: pose.position, rotation: pose.rotation, scale: pose.scale }
}

fn joints_needed(mesh: &Mesh) -> Option<usize> {
    mesh.skinned_mesh_bounds().map(|bounds| bounds.iter().map(|(index, _)| index.0 as usize + 1).max().unwrap_or(1))
}

fn bind_key(binds: &Arc<[Mat4]>) -> usize {
    Arc::as_ptr(binds) as *const Mat4 as usize
}

impl Skins {
    fn identity(&mut self, count: usize, inverse: &mut Assets<SkinnedMeshInverseBindposes>) -> Handle<SkinnedMeshInverseBindposes> {
        self.identity.entry(count).or_insert_with(|| inverse.add(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY; count]))).clone()
    }

    fn posed(&mut self, binds: &Arc<[Mat4]>, inverse: &mut Assets<SkinnedMeshInverseBindposes>) -> Handle<SkinnedMeshInverseBindposes> {
        self.bindposes
            .entry(bind_key(binds))
            .or_insert_with(|| (binds.clone(), inverse.add(SkinnedMeshInverseBindposes::from(binds.to_vec()))))
            .1
            .clone()
    }
}

fn despawn_joints(commands: &mut Commands, joints: &[Entity]) {
    for joint in joints {
        if let Ok(mut entity) = commands.get_entity(*joint) {
            entity.try_despawn();
        }
    }
}

fn spawn_joints(commands: &mut Commands, entity: Entity, transforms: impl Iterator<Item = Transform>) -> Vec<Entity> {
    transforms.map(|transform| commands.spawn((SkinJoint, transform, ChildOf(entity))).id()).collect()
}

pub fn sync_skins(
    mut commands: Commands,
    renderer: Option<Res<PartRenderer>>,
    meshes: Res<Assets<Mesh>>,
    mut inverse: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut state: Local<Skins>,
    changed: Query<(Entity, &Mesh3d), Changed<Mesh3d>>,
    alive: Query<(), With<Mesh3d>>,
    mut joints: Query<&mut Transform, With<SkinJoint>>,
) {
    let state = &mut *state;
    for (entity, mesh) in &changed {
        let needed = meshes.get(&mesh.0).and_then(joints_needed);
        let held = state.skins.get(&entity).map(|skin| skin.joints.len());
        match (needed, held) {
            (Some(count), Some(length)) if length >= count => {
                if let Some(skin) = state.skins.get_mut(&entity) {
                    skin.needed = count;
                }
            }
            (Some(count), _) => {
                if let Some(old) = state.skins.remove(&entity) {
                    despawn_joints(&mut commands, &old.joints);
                }
                let spawned = spawn_joints(&mut commands, entity, (0..count).map(|_| Transform::IDENTITY));
                let handle = state.identity(count, &mut inverse);
                commands.entity(entity).insert(SkinnedMesh { inverse_bindposes: handle, joints: spawned.clone() }).remove::<DynamicSkinnedMeshBounds>();
                state.skins.insert(entity, Skin { joints: spawned, needed: count, posed: None });
            }
            (None, Some(_)) => {
                if let Some(old) = state.skins.remove(&entity) {
                    despawn_joints(&mut commands, &old.joints);
                }
                commands.entity(entity).try_remove::<(SkinnedMesh, DynamicSkinnedMeshBounds)>();
            }
            (None, None) => {}
        }
    }
    if !state.skins.is_empty() {
        state.skins.retain(|entity, _| alive.contains(*entity));
    }
    let parts = crate::animation::skinned_parts();
    let mut posed = HashSet::with_capacity(parts.len());
    if let Some(renderer) = renderer.as_deref() {
        for part in &parts {
            let Some(entity) = renderer.visual_entity(part.ptr_id()) else {
                continue;
            };
            let Some(skin) = state.skins.get(&entity) else {
                continue;
            };
            let Some((serial, binds, count)) = crate::animation::read_skin_pose(part, |pose| (pose.serial, pose.inverse_bindposes.clone(), pose.joints.len())) else {
                continue;
            };
            if count < skin.needed || binds.len() != count {
                continue;
            }
            posed.insert(entity);
            let current = skin.posed.as_ref().map(|posed| (Arc::ptr_eq(&posed.binds, &binds), posed.serial));
            match current {
                Some((true, last)) if last == serial => {}
                Some((true, _)) if skin.joints.len() == count => {
                    crate::animation::read_skin_pose(part, |pose| {
                        for (joint, placed) in skin.joints.iter().zip(&pose.joints) {
                            if let Ok(mut transform) = joints.get_mut(*joint) {
                                *transform = joint_transform(placed);
                            }
                        }
                    });
                    if let Some(skin) = state.skins.get_mut(&entity)
                        && let Some(posed) = skin.posed.as_mut()
                    {
                        posed.serial = serial;
                    }
                }
                _ => {
                    let Some(transforms) = crate::animation::read_skin_pose(part, |pose| pose.joints.iter().map(joint_transform).collect::<Vec<_>>()) else {
                        continue;
                    };
                    let handle = state.posed(&binds, &mut inverse);
                    let Some(skin) = state.skins.get_mut(&entity) else {
                        continue;
                    };
                    if skin.joints.len() == count {
                        for (joint, transform) in skin.joints.iter().zip(transforms) {
                            if let Ok(mut current) = joints.get_mut(*joint) {
                                *current = transform;
                            }
                        }
                    } else {
                        despawn_joints(&mut commands, &skin.joints);
                        skin.joints = spawn_joints(&mut commands, entity, transforms.into_iter());
                    }
                    skin.posed = Some(Posed { binds, serial });
                    commands.entity(entity).insert((SkinnedMesh { inverse_bindposes: handle, joints: skin.joints.clone() }, DynamicSkinnedMeshBounds));
                }
            }
        }
    }
    let resting: Vec<Entity> = state.skins.iter().filter(|(entity, skin)| skin.posed.is_some() && !posed.contains(*entity)).map(|(entity, _)| *entity).collect();
    for entity in resting {
        let Some(count) = state.skins.get(&entity).map(|skin| skin.joints.len()) else {
            continue;
        };
        let handle = state.identity(count, &mut inverse);
        if let Some(skin) = state.skins.get_mut(&entity) {
            skin.posed = None;
            for joint in &skin.joints {
                if let Ok(mut transform) = joints.get_mut(*joint) {
                    *transform = Transform::IDENTITY;
                }
            }
            commands.entity(entity).insert(SkinnedMesh { inverse_bindposes: handle, joints: skin.joints.clone() }).remove::<(DynamicSkinnedMeshBounds, Aabb)>();
        }
    }
    let used: HashSet<usize> = state.skins.values().filter_map(|skin| skin.posed.as_ref()).map(|posed| bind_key(&posed.binds)).collect();
    state.bindposes.retain(|key, _| used.contains(key));
}
