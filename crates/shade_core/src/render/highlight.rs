use std::collections::{HashMap, HashSet};

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::camera::{Hdr, ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureFormat};
use bevy::render::view::{DebandDither, Msaa, Tonemapping};
use bevy::shader::ShaderRef;

use super::ActiveGame;
use super::parts::PartVisual;
use crate::enums::HighlightDepthMode;
use crate::instance::{ClassHandle, Highlight, Instance};

pub const MAX_HIGHLIGHTS: usize = 31;
const MASK_LAYER: usize = 28;
const SLOTS: usize = 32;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct MaskUniform {
    pub slot: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaskKey {
    pub overlap: bool,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(MaskKey)]
pub struct HighlightMaskMaterial {
    #[uniform(0)]
    pub uniform: MaskUniform,
    #[storage(1, read_only)]
    pub overlap_data: Handle<bevy::render::storage::ShaderBuffer>,
    pub overlap: bool,
}

impl From<&HighlightMaskMaterial> for MaskKey {
    fn from(material: &HighlightMaskMaterial) -> Self {
        Self { overlap: material.overlap }
    }
}

impl HighlightMaskMaterial {
    fn new(slot: usize, key: Option<crate::overlap_box::LayerKey>) -> Self {
        Self {
            uniform: MaskUniform { slot: Vec4::new(slot as f32, super::overlap_box::encode_key(key), 0.0, 0.0) },
            overlap_data: super::overlap_box::OVERLAP_DATA,
            overlap: key.is_some(),
        }
    }
}

impl Material for HighlightMaskMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(super::overlap_box::HIGHLIGHT_SHADER)
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.overlap
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader_defs.push("SHADE_OVERLAP".into());
            fragment.shader = super::overlap_box::HIGHLIGHT_OVERLAP_SHADER;
        }
        Ok(())
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct CompositeUniform {
    pub fill: [Vec4; SLOTS],
    pub outline: [Vec4; SLOTS],
    pub flags: [Vec4; SLOTS],
    pub settings: Vec4,
    pub viewport: Vec4,
}

impl Default for CompositeUniform {
    fn default() -> Self {
        Self { fill: [Vec4::ZERO; SLOTS], outline: [Vec4::ZERO; SLOTS], flags: [Vec4::ZERO; SLOTS], settings: Vec4::new(2.0, 0.0, 0.0, 0.0), viewport: Vec4::new(0.0, 0.0, 1.0, 1.0) }
    }
}

fn viewport_rect(camera: &Camera, size: UVec2) -> Vec4 {
    match &camera.viewport {
        Some(viewport) => Vec4::new(viewport.physical_position.x as f32, viewport.physical_position.y as f32, viewport.physical_size.x as f32, viewport.physical_size.y as f32),
        None => Vec4::new(0.0, 0.0, size.x as f32, size.y as f32),
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct HighlightCompositeMaterial {
    #[uniform(0)]
    pub uniform: CompositeUniform,
    #[texture(1)]
    pub mask: Handle<Image>,
}

impl Material for HighlightCompositeMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("highlight_composite.wesl")).with_source("embedded"))
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("highlight_composite.wesl")).with_source("embedded"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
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
pub struct HighlightVisual;

#[derive(Component)]
pub struct HighlightComposite;

struct Silhouette {
    entity: Entity,
}

struct Pass {
    camera: Entity,
    composite: Entity,
    image: Handle<Image>,
    size: UVec2,
    material: Handle<HighlightCompositeMaterial>,
}

#[derive(Resource, Default)]
pub struct HighlightRenderer {
    silhouettes: HashMap<(usize, usize), Silhouette>,
    masks: HashMap<(usize, Option<crate::overlap_box::LayerKey>), Handle<HighlightMaskMaterial>>,
    pass: Option<Pass>,
}

pub struct HighlightPlugin;

impl Plugin for HighlightPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "highlight_composite.wesl");
        app.add_plugins((MaterialPlugin::<HighlightMaskMaterial>::default(), MaterialPlugin::<HighlightCompositeMaterial>::default()))
            .init_resource::<HighlightRenderer>();
    }
}

fn highlighted_part(instance: &Instance) -> bool {
    instance.is_a("BasePart") && instance.class_name() != "Union"
}

struct Target {
    highlight: Highlight,
    root: Option<Instance>,
    parts: std::sync::Arc<Vec<Instance>>,
}

impl Target {
    fn parts(&self) -> impl Iterator<Item = &Instance> {
        self.root.iter().chain(self.parts.iter())
    }
}

fn targets(game: &Instance) -> Vec<Target> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace
        .cached_class_matching("highlights", &["Highlight"], |instance| Highlight::cast(instance).is_some())
        .iter()
        .filter_map(Highlight::cast)
        .filter(|highlight| highlight.read(|state| state.enabled))
        .filter_map(|highlight| {
            let target = highlight.read(|state| state.target(highlight.instance()))?;
            let parts = target.cached_matching("highlight_parts", highlighted_part);
            let root = highlighted_part(&target).then_some(target);
            Some(Target { highlight, root, parts })
        })
        .take(MAX_HIGHLIGHTS)
        .collect()
}

fn color(color: crate::datatypes::Color3, transparency: f32) -> Vec4 {
    let linear = color.to_bevy().to_linear();
    Vec4::new(linear.red, linear.green, linear.blue, (1.0 - transparency).clamp(0.0, 1.0))
}

fn mask_image(size: UVec2) -> Image {
    Image::new_target_texture(size.x.max(1), size.y.max(1), TextureFormat::Rgba16Float, None)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn render_highlights(
    mut commands: Commands,
    game: Res<ActiveGame>,
    part_renderer: Res<super::parts::PartRenderer>,
    mut renderer: ResMut<HighlightRenderer>,
    mut masks: ResMut<Assets<HighlightMaskMaterial>>,
    mut composites: ResMut<Assets<HighlightCompositeMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts: Query<(&PartVisual, &Mesh3d, &Transform, &Visibility, Option<&super::batches::BatchedPart>, Option<&RenderLayers>), Without<HighlightVisual>>,
    mut silhouettes: Query<(&mut Mesh3d, &mut Transform, &mut Visibility, &mut MeshMaterial3d<HighlightMaskMaterial>), (With<HighlightVisual>, Without<HighlightComposite>, Without<PartVisual>, Without<super::GameCamera>)>,
    game_cameras: Query<(Entity, &Camera, &Transform, &Projection, Has<DepthPrepass>), (With<super::GameCamera>, Without<HighlightVisual>, Without<HighlightComposite>)>,
    mut pass_entities: Query<(&mut Transform, &mut Projection, &mut Camera, &mut RenderTarget), (Without<super::GameCamera>, Without<HighlightVisual>, Without<HighlightComposite>, Without<PartVisual>)>,
    mut composite_entities: Query<(&mut Transform, &mut Visibility), (With<HighlightComposite>, Without<HighlightVisual>, Without<PartVisual>, Without<super::GameCamera>, Without<Camera>)>,
) {
    let renderer = &mut *renderer;
    let highlights = game.0.as_ref().map(targets).unwrap_or_default();
    let visual = |part: &Instance| {
        let entity = part_renderer.visual_entity(part.ptr_id())?;
        let (_, mesh, transform, visibility, batched, layers) = parts.get(entity).ok()?;
        if layers.is_some_and(|layers| layers.iter().any(|layer| layer >= super::viewport_frames::FIRST_LAYER)) {
            return None;
        }
        Some((mesh.0.clone(), *transform, *visibility != Visibility::Hidden || batched.is_some()))
    };
    let mut uniform = CompositeUniform::default();
    let mut seen = HashSet::new();
    let mut live_masks = HashSet::new();
    let mut needs_depth = false;
    let overlap = (!highlights.is_empty() && crate::overlap_box::active()).then(crate::overlap_box::snapshot);
    for (index, target) in highlights.iter().enumerate() {
        let highlight = &target.highlight;
        let state = highlight.read(Clone::clone);
        let slot = index + 1;
        let on_top = state.depth_mode == HighlightDepthMode::AlwaysOnTop;
        needs_depth |= !on_top;
        uniform.fill[index] = color(state.fill_color, state.fill_transparency);
        uniform.outline[index] = color(state.outline_color, state.outline_transparency);
        uniform.flags[index] = Vec4::new(if on_top { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0);
        let key = highlight.ptr_id();
        for part in target.parts() {
            let Some((mesh, transform, shown)) = visual(part) else {
                continue;
            };
            let layer = overlap.as_ref().and_then(|snapshot| snapshot.part_key(part));
            live_masks.insert((key, layer));
            let mask = renderer.masks.entry((key, layer)).or_insert_with(|| masks.add(HighlightMaskMaterial::new(slot, layer))).clone();
            if let Some(existing) = masks.get(&mask)
                && existing.uniform.slot.x != slot as f32
                && let Some(mut existing) = masks.get_mut(&mask)
            {
                existing.uniform.slot.x = slot as f32;
            }
            let pair = (key, part.ptr_id());
            seen.insert(pair);
            let silhouette = renderer.silhouettes.entry(pair).or_insert_with(|| {
                let entity = commands
                    .spawn((
                        HighlightVisual,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(mask.clone()),
                        transform,
                        Visibility::default(),
                        RenderLayers::layer(MASK_LAYER),
                        NotShadowCaster,
                        NotShadowReceiver,
                    ))
                    .id();
                Silhouette { entity }
            });
            if let Ok((mut silhouette_mesh, mut silhouette_transform, mut visibility, mut material)) = silhouettes.get_mut(silhouette.entity) {
                if material.0 != mask {
                    material.0 = mask.clone();
                }
                if silhouette_mesh.0 != mesh {
                    silhouette_mesh.0 = mesh.clone();
                }
                if *silhouette_transform != transform {
                    *silhouette_transform = transform;
                }
                let desired = if shown { Visibility::Inherited } else { Visibility::Hidden };
                if *visibility != desired {
                    *visibility = desired;
                }
            }
        }
    }
    renderer.silhouettes.retain(|pair, silhouette| {
        let keep = seen.contains(pair);
        if !keep {
            commands.entity(silhouette.entity).try_despawn();
        }
        keep
    });
    renderer.masks.retain(|key, mask| {
        let keep = live_masks.contains(key);
        if !keep {
            masks.remove(mask);
        }
        keep
    });
    let active = !highlights.is_empty();
    let Some((camera_entity, camera, camera_transform, projection, has_depth)) = game_cameras.iter().next() else {
        return;
    };
    if active && needs_depth && !has_depth {
        commands.entity(camera_entity).insert(DepthPrepass);
    }
    let size = camera.physical_target_size().unwrap_or(UVec2::new(1, 1)).max(UVec2::ONE);
    uniform.settings.x = (size.y as f32 / 540.0).clamp(1.5, 6.0);
    uniform.viewport = viewport_rect(camera, size);
    if renderer.pass.is_none() {
        if !active {
            return;
        }
        let image = images.add(mask_image(size));
        let material = composites.add(HighlightCompositeMaterial { uniform, mask: image.clone() });
        let camera = commands
            .spawn((
                Camera3d::default(),
                Camera { order: -30, clear_color: ClearColorConfig::Custom(Color::NONE), output_mode: super::mask_output(), viewport: camera.viewport.clone(), ..default() },
                RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
                Hdr,
                Tonemapping::None,
                DebandDither::Disabled,
                Msaa::Off,
                RenderLayers::layer(MASK_LAYER),
                *camera_transform,
                projection.clone(),
            ))
            .id();
        let quad = meshes.add(Rectangle::new(1.0, 1.0));
        let composite = commands
            .spawn((HighlightComposite, Mesh3d(quad), MeshMaterial3d(material.clone()), *camera_transform, Visibility::Inherited, NoFrustumCulling, NotShadowCaster, NotShadowReceiver))
            .id();
        renderer.pass = Some(Pass { camera, composite, image, size, material });
        return;
    }
    let pass = renderer.pass.as_mut().expect("pass exists");
    let resized = pass.size != size;
    if resized {
        pass.size = size;
        let image = images.add(mask_image(size));
        images.remove(&pass.image);
        pass.image = image;
    }
    if let Ok((mut transform, mut camera_projection, mut mask_camera, mut target)) = pass_entities.get_mut(pass.camera) {
        if *transform != *camera_transform {
            *transform = *camera_transform;
        }
        *camera_projection = projection.clone();
        if mask_camera.is_active != active {
            mask_camera.is_active = active;
        }
        let viewport = |viewport: &Option<bevy::camera::Viewport>| viewport.as_ref().map(|viewport| (viewport.physical_position, viewport.physical_size));
        if viewport(&mask_camera.viewport) != viewport(&camera.viewport) {
            mask_camera.viewport = camera.viewport.clone();
        }
        if resized {
            *target = RenderTarget::Image(ImageRenderTarget { handle: pass.image.clone(), scale_factor: 1.0 });
        }
    }
    if let Ok((mut transform, mut visibility)) = composite_entities.get_mut(pass.composite) {
        if *transform != *camera_transform {
            *transform = *camera_transform;
        }
        let desired = if active { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != desired {
            *visibility = desired;
        }
    }
    if active && let Some(mut material) = composites.get_mut(&pass.material) {
        material.uniform = uniform;
        if material.mask != pass.image {
            material.mask = pass.image.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::Viewport;

    use super::*;

    #[test]
    fn composite_viewport_matches_the_camera() {
        let full = Camera::default();
        assert_eq!(viewport_rect(&full, UVec2::new(1280, 720)), Vec4::new(0.0, 0.0, 1280.0, 720.0));
        let studio = Camera { viewport: Some(Viewport { physical_position: UVec2::new(300, 80), physical_size: UVec2::new(977, 608), ..default() }), ..default() };
        assert_eq!(viewport_rect(&studio, UVec2::new(1920, 1080)), Vec4::new(300.0, 80.0, 977.0, 608.0));
    }

    #[test]
    fn mask_cameras_never_clear_to_the_sky_colour() {
        match crate::render::mask_output() {
            bevy::camera::CameraOutputMode::Write { blend_state, clear_color } => {
                assert!(blend_state.is_none());
                assert!(matches!(clear_color, ClearColorConfig::Custom(color) if color == Color::NONE), "the area outside the viewport must decode as no slot");
            }
            bevy::camera::CameraOutputMode::Skip => panic!("mask cameras write their image"),
        }
    }
}
