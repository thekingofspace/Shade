use std::collections::HashMap;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use super::environment::Environment;
use super::{ActiveGame, GameCamera};
use crate::datatypes::Vector3;
use crate::enums::LensFlareStyle;
use crate::instance::lighting::LightState;
use crate::instance::light_effects::{LensFlareState, MAX_GHOSTS};
use crate::instance::{BasePart, ClassHandle, Instance, Light, TimeOfDay};
use crate::raycast::{FilterMode, RayFilter};

pub const MAX_FLARES: usize = 8;
const SPRITES: usize = 2 + MAX_GHOSTS as usize;
const FADE_RATE: f32 = 10.0;
const SUN_DISTANCE: f32 = 5000.0;
const LIGHT_REACH: f32 = 8.0;

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct FlareUniform {
    pub sources: [Vec4; MAX_FLARES],
    pub colors: [Vec4; MAX_FLARES],
    pub params: [Vec4; MAX_FLARES],
    pub camera: Vec4,
    pub screen: Vec4,
}

impl Default for FlareUniform {
    fn default() -> Self {
        Self { sources: [Vec4::ZERO; MAX_FLARES], colors: [Vec4::ZERO; MAX_FLARES], params: [Vec4::ZERO; MAX_FLARES], camera: Vec4::ZERO, screen: Vec4::ONE }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct LensFlareMaterial {
    #[uniform(0)]
    pub uniform: FlareUniform,
}

fn shader() -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("lens_flare.wesl")).with_source("embedded"))
}

impl Material for LensFlareMaterial {
    fn vertex_shader() -> ShaderRef {
        shader()
    }

    fn fragment_shader() -> ShaderRef {
        shader()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(false);
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

#[derive(Component)]
pub struct LensFlareVisual;

struct Pass {
    entity: Entity,
    material: Handle<LensFlareMaterial>,
}

#[derive(Resource, Default)]
pub struct LensFlareRenderer {
    pass: Option<Pass>,
    fades: HashMap<usize, f32>,
}

pub struct LensFlarePlugin;

impl Plugin for LensFlarePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lens_flare.wesl");
        app.add_plugins(MaterialPlugin::<LensFlareMaterial>::default()).init_resource::<LensFlareRenderer>();
    }
}

pub fn flare_mesh() -> Mesh {
    let quads = MAX_FLARES * SPRITES;
    let mut positions = Vec::with_capacity(quads * 4);
    let mut indices = Vec::with_capacity(quads * 6);
    for quad in 0..quads {
        let base = (quad * 4) as u32;
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            positions.push([corner[0], corner[1], quad as f32]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlareSource {
    pub key: usize,
    pub world: Vec3,
    pub directional: bool,
    pub color: Vec3,
    pub size: f32,
    pub ghosts: u32,
    pub style: LensFlareStyle,
    pub occlusion: bool,
    pub ignore: Option<Instance>,
}

fn first_flare(holder: &Instance) -> Option<(usize, LensFlareState)> {
    holder
        .children()
        .iter()
        .filter(|child| child.class_name() == "LensFlare")
        .filter_map(|child| child.with_state(|state: &LensFlareState| (child.ptr_id(), state.clone())))
        .find(|(_, state)| state.enabled && state.intensity > 0.0)
}

fn linear(color: crate::datatypes::Color3) -> Vec3 {
    let linear = color.to_bevy().to_linear();
    Vec3::new(linear.red, linear.green, linear.blue)
}

fn cone_factor(light: &LightState, part: &BasePart, camera: Vec3) -> f32 {
    let cframe = part.read(|state| state.cframe);
    let direction = (cframe.rotation * light.face.local_direction().to_vec3()).normalize_or_zero();
    let toward = (camera - cframe.position).normalize_or_zero();
    let half = (light.angle.to_radians() * 0.5).clamp(0.01, std::f32::consts::FRAC_PI_2);
    let outer = (half + 0.15).min(std::f32::consts::PI).cos();
    let inner = (half * 0.6).cos();
    let alignment = direction.dot(toward);
    ((alignment - outer) / (inner - outer).max(1e-3)).clamp(0.0, 1.0)
}

pub fn light_sources(game: &Instance, camera: Vec3, manager: &crate::instance::lighting::LightManagerState) -> Vec<FlareSource> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    if !manager.enabled {
        return Vec::new();
    }
    let flares = workspace.cached_class_matching("lens_flares", &["LensFlare"], |instance| instance.class_name() == "LensFlare");
    let mut sources = Vec::new();
    for holder in flares.iter().filter_map(Instance::parent) {
        let Some(light) = Light::cast(&holder) else {
            continue;
        };
        let Some(part) = holder.parent().and_then(|parent| BasePart::cast(&parent)) else {
            continue;
        };
        let Some((key, flare)) = first_flare(&holder) else {
            continue;
        };
        if sources.iter().any(|source: &FlareSource| source.key == key) {
            continue;
        }
        let state: LightState = light.read(Clone::clone);
        if !state.enabled {
            continue;
        }
        let position = part.read(|part| part.cframe.position);
        let reach = (state.range * manager.range_scale).max(1.0) * LIGHT_REACH;
        let distance = position.distance(camera);
        let mut strength = (1.0 - distance / reach).clamp(0.0, 1.0);
        if matches!(holder.class_name(), "SpotLight" | "SurfaceLight") {
            strength *= cone_factor(&state, &part, camera);
        }
        let brightness = (state.brightness * manager.brightness).max(0.0);
        let strength = strength * flare.intensity * (brightness / (1.0 + brightness)) * 2.0;
        if strength <= 0.0005 {
            continue;
        }
        sources.push(FlareSource {
            key,
            world: position,
            directional: false,
            color: linear(flare.color) * linear(state.color) * strength,
            size: flare.size,
            ghosts: flare.ghost_count.clamp(0, MAX_GHOSTS) as u32,
            style: flare.style,
            occlusion: flare.occlusion,
            ignore: Some(part.instance().clone()),
        });
    }
    sources
}

pub fn sun_source(game: &ActiveGame, environment: &Environment) -> Option<FlareSource> {
    if !environment.has_time {
        return None;
    }
    let skybox = game.data_model()?.lighting()?.skybox()?;
    let clock = skybox.children().iter().find_map(TimeOfDay::cast)?;
    let (key, flare) = first_flare(clock.instance())?;
    let time = &environment.time;
    let (direction, light, brightness) = if environment.sun.y > -0.03 {
        (environment.sun, time.sun_color, time.sun_brightness)
    } else {
        (environment.moon, time.moon_color, time.moon_brightness * 0.5)
    };
    let horizon = ((direction.y + 0.03) / 0.08).clamp(0.0, 1.0);
    let strength = flare.intensity * brightness.min(2.0) * horizon * (1.0 - environment.fog_cover() * 0.85);
    if strength <= 0.0005 {
        return None;
    }
    Some(FlareSource {
        key,
        world: direction,
        directional: true,
        color: linear(flare.color) * linear(light) * strength,
        size: flare.size,
        ghosts: flare.ghost_count.clamp(0, MAX_GHOSTS) as u32,
        style: flare.style,
        occlusion: flare.occlusion,
        ignore: None,
    })
}

pub fn project(clip_from_world: Mat4, source: &FlareSource) -> Option<Vec2> {
    let point = if source.directional { source.world.extend(0.0) } else { source.world.extend(1.0) };
    let clip = clip_from_world * point;
    if clip.w <= 1e-4 {
        return None;
    }
    Some(Vec2::new(clip.x / clip.w, clip.y / clip.w))
}

pub fn edge_fade(ndc: Vec2) -> f32 {
    let outside = ndc.abs().max_element();
    (1.0 - (outside - 1.0) / 0.25).clamp(0.0, 1.0)
}

fn occluded(game: &Instance, camera: Vec3, source: &FlareSource) -> bool {
    if !source.occlusion {
        return false;
    }
    let Some(workspace) = crate::raycast::workspace_of(game) else {
        return false;
    };
    let (direction, limit) = if source.directional {
        (source.world.normalize_or_zero() * SUN_DISTANCE, SUN_DISTANCE)
    } else {
        let offset = source.world - camera;
        (offset, offset.length())
    };
    if limit <= 0.01 {
        return false;
    }
    let filter = RayFilter { instances: source.ignore.iter().cloned().collect(), mode: FilterMode::Exclude, ..RayFilter::default() };
    crate::raycast::cast(&workspace, Vector3::from_vec3(camera), Vector3::from_vec3(direction), &filter).is_some_and(|hit| hit.distance < limit - 0.05)
}

#[allow(clippy::too_many_arguments)]
pub fn render_lens_flares(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    time: Res<Time>,
    mut renderer: ResMut<LensFlareRenderer>,
    mut materials: ResMut<Assets<LensFlareMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    cameras: Query<(&Camera, &Transform), (With<GameCamera>, Without<LensFlareVisual>)>,
    mut visuals: Query<(&mut Transform, &mut Visibility), (With<LensFlareVisual>, Without<GameCamera>)>,
) {
    let Some((camera, camera_transform)) = cameras.iter().next() else {
        return;
    };
    let renderer = &mut *renderer;
    if !environment.manager.lens_flares_enabled {
        renderer.fades.clear();
        if let Some(pass) = renderer.pass.take() {
            commands.entity(pass.entity).try_despawn();
            materials.remove(&pass.material);
        }
        return;
    }
    let eye = camera_transform.translation;
    let mut sources = match game.0.as_ref() {
        Some(root) => light_sources(root, eye, &environment.manager),
        None => Vec::new(),
    };
    sources.extend(sun_source(&game, &environment));
    if sources.is_empty() {
        renderer.fades.clear();
        if let Some(pass) = &renderer.pass
            && let Ok((_, mut visibility)) = visuals.get_mut(pass.entity)
            && *visibility != Visibility::Hidden
        {
            *visibility = Visibility::Hidden;
        }
        return;
    }
    let clip_from_world = camera.clip_from_view() * camera_transform.to_matrix().inverse();
    let delta = time.delta_secs();
    let mut uniform = FlareUniform::default();
    let mut ranked: Vec<(f32, Vec2, FlareSource)> = Vec::new();
    let mut live = HashMap::new();
    for source in sources {
        let Some(ndc) = project(clip_from_world, &source) else {
            continue;
        };
        let target = if edge_fade(ndc) > 0.0 && game.0.as_ref().is_some_and(|root| !occluded(root, eye, &source)) { edge_fade(ndc) } else { 0.0 };
        let fade = renderer.fades.get(&source.key).copied().unwrap_or(target);
        let step = (FADE_RATE * delta).min(1.0);
        let fade = fade + (target - fade) * step;
        live.insert(source.key, fade);
        if fade > 0.001 {
            ranked.push((fade * source.color.max_element(), ndc, source));
        }
    }
    renderer.fades = live;
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.truncate(MAX_FLARES);
    for (slot, (_, ndc, source)) in ranked.iter().enumerate() {
        let fade = renderer.fades.get(&source.key).copied().unwrap_or(0.0);
        uniform.sources[slot] = Vec4::new(ndc.x, ndc.y, fade, source.size);
        let style = match source.style {
            LensFlareStyle::Glow => 0.0,
            LensFlareStyle::Ghosts => 1.0,
            LensFlareStyle::Anamorphic => 2.0,
        };
        uniform.colors[slot] = source.color.extend(style);
        uniform.params[slot] = Vec4::new(source.ghosts as f32, 0.0, 0.0, 0.0);
    }
    let size = camera.logical_viewport_size().unwrap_or(Vec2::ONE);
    uniform.camera = eye.extend(ranked.len() as f32);
    uniform.screen = Vec4::new(size.x / size.y.max(1.0), 0.0, 0.0, 0.0);
    let shown = !ranked.is_empty();
    match &renderer.pass {
        Some(pass) => {
            if let Ok((mut transform, mut visibility)) = visuals.get_mut(pass.entity) {
                if transform.translation != eye {
                    transform.translation = eye;
                }
                let desired = if shown { Visibility::Visible } else { Visibility::Hidden };
                if *visibility != desired {
                    *visibility = desired;
                }
            }
            if shown && let Some(mut material) = materials.get_mut(&pass.material) {
                material.uniform = uniform;
            }
        }
        None => {
            if !shown {
                return;
            }
            let material = materials.add(LensFlareMaterial { uniform });
            let entity = commands
                .spawn((
                    LensFlareVisual,
                    Mesh3d(meshes.add(flare_mesh())),
                    MeshMaterial3d(material.clone()),
                    Transform::from_translation(eye),
                    Visibility::Visible,
                    NoFrustumCulling,
                    NotShadowCaster,
                    NotShadowReceiver,
                ))
                .id();
            renderer.pass = Some(Pass { entity, material });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::CFrame;
    use crate::instance::light_effects::LensFlare;
    use crate::instance::{DataModel, Part, PointLight, SpotLight, Variant};

    fn source(world: Vec3, directional: bool) -> FlareSource {
        FlareSource { key: 1, world, directional, color: Vec3::ONE, size: 1.0, ghosts: 4, style: LensFlareStyle::Ghosts, occlusion: true, ignore: None }
    }

    #[test]
    fn projection_handles_points_and_directions() {
        let view = Transform::from_xyz(0.0, 0.0, 0.0).looking_to(Vec3::NEG_Z, Vec3::Y);
        let projection = bevy::camera::PerspectiveProjection { fov: 1.2, aspect_ratio: 1.0, near: 0.1, ..default() };
        let clip = bevy::camera::CameraProjection::get_clip_from_view(&projection) * view.to_matrix().inverse();
        let ahead = project(clip, &source(Vec3::new(0.0, 0.0, -10.0), false)).unwrap();
        assert!(ahead.length() < 1e-4);
        assert!(project(clip, &source(Vec3::new(0.0, 0.0, 10.0), false)).is_none());
        let sun = project(clip, &source(Vec3::new(0.0, 0.2, -1.0).normalize(), true)).unwrap();
        assert!(sun.y > 0.0 && sun.x.abs() < 1e-4);
        assert_eq!(edge_fade(Vec2::new(0.5, 0.5)), 1.0);
        assert_eq!(edge_fade(Vec2::new(1.5, 0.0)), 0.0);
        assert!(edge_fade(Vec2::new(1.1, 0.0)) > 0.0);
        assert_eq!(flare_mesh().count_vertices(), MAX_FLARES * SPRITES * 4);
    }

    #[test]
    fn flares_follow_lights_and_occlusion() {
        let game = DataModel::new(None);
        let workspace = game.instance().find_first_child_of_class("Workspace").unwrap();
        let lamp = Part::new();
        lamp.update(|state| state.cframe = CFrame::from_position(0.0, 0.0, -20.0));
        lamp.set_parent(Some(&workspace)).unwrap();
        let light = PointLight::new();
        light.set_parent(Some(lamp.instance())).unwrap();
        let flare = LensFlare::new();
        flare.set_parent(Some(light.instance())).unwrap();
        let manager = crate::instance::lighting::LightManagerState::default();
        let sources = light_sources(game.instance(), Vec3::ZERO, &manager);
        assert_eq!(sources.len(), 1);
        assert!(!occluded(game.instance(), Vec3::ZERO, &sources[0]));
        let wall = Part::new();
        wall.update(|state| {
            state.cframe = CFrame::from_position(0.0, 0.0, -10.0);
            state.size = Vector3::new(10.0, 10.0, 1.0);
        });
        wall.set_parent(Some(&workspace)).unwrap();
        assert!(occluded(game.instance(), Vec3::ZERO, &sources[0]));
        flare.set_property("Occlusion", Variant::Bool(false)).unwrap();
        let sources = light_sources(game.instance(), Vec3::ZERO, &manager);
        assert!(!occluded(game.instance(), Vec3::ZERO, &sources[0]));
        assert!(light_sources(game.instance(), Vec3::new(0.0, 0.0, 5000.0), &manager).is_empty());

        let spot_lamp = Part::new();
        spot_lamp.set_parent(Some(&workspace)).unwrap();
        let spot = SpotLight::new();
        spot.set_property("Face", Variant::String("Back".into())).unwrap();
        spot.set_parent(Some(spot_lamp.instance())).unwrap();
        let state = spot.read(Clone::clone);
        assert!(cone_factor(&state, &spot_lamp, Vec3::new(0.0, 0.0, 10.0)) > 0.99);
        assert_eq!(cone_factor(&state, &spot_lamp, Vec3::new(0.0, 0.0, -10.0)), 0.0);
    }
}
