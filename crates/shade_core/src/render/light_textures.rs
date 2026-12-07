use std::collections::{HashMap, HashSet};

use bevy::camera::primitives::CubemapLayout;
use bevy::light::{DirectionalLightTexture, PointLight, PointLightTexture, SpotLight, SpotLightTexture};
use bevy::prelude::*;
use bevy::render::renderer::{RenderAdapter, RenderDevice};

use super::lights::LightRenderer;
use super::textures::{TextureCache, TextureKey};
use super::{ActiveGame, SunLight};
use crate::enums::LightTextureLayout;
use crate::instance::light_effects::LightTextureState;
use crate::instance::{ClassHandle, Instance, TimeOfDay};
use crate::output::OutputSink;
use crate::scene::ActiveProject;

#[derive(Clone, PartialEq)]
struct Wanted {
    image: Handle<Image>,
    layout: LightTextureLayout,
    tiled: bool,
    tile_size: f32,
}

#[derive(Default)]
pub struct LightTextureTracker {
    applied: HashSet<Entity>,
    sun_applied: bool,
    support: Option<bool>,
    warned: bool,
}

pub fn cubemap_layout(layout: LightTextureLayout) -> CubemapLayout {
    match layout {
        LightTextureLayout::CrossVertical => CubemapLayout::CrossVertical,
        LightTextureLayout::CrossHorizontal => CubemapLayout::CrossHorizontal,
        LightTextureLayout::SequenceVertical => CubemapLayout::SequenceVertical,
        LightTextureLayout::SequenceHorizontal => CubemapLayout::SequenceHorizontal,
    }
}

fn first_texture(holder: &Instance) -> Option<LightTextureState> {
    holder
        .children()
        .iter()
        .filter(|child| child.class_name() == "LightTexture")
        .filter_map(|child| child.with_state(|state: &LightTextureState| state.clone()))
        .find(|state| state.enabled && !state.texture.trim().is_empty())
}

fn wanted(state: &LightTextureState, cache: &mut TextureCache, root: &std::path::Path) -> Option<Wanted> {
    let image = cache.get(TextureKey::Image { path: root.join(state.texture.trim()), srgb: false })?;
    Some(Wanted { image, layout: state.layout, tiled: state.tiled, tile_size: state.tile_size.max(0.5) })
}

fn light_holders(game: &Instance) -> Vec<Instance> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace
        .cached_class_matching("light_textures", &["LightTexture"], |instance| instance.class_name() == "LightTexture")
        .iter()
        .filter_map(Instance::parent)
        .collect()
}

fn sun_holder(game: &ActiveGame) -> Option<Instance> {
    let skybox = game.data_model()?.lighting()?.skybox()?;
    skybox.children().iter().find_map(TimeOfDay::cast).map(|clock| clock.instance().clone())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn render_light_textures(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<super::environment::Environment>,
    project: Option<Res<ActiveProject>>,
    lights: Res<LightRenderer>,
    output: Res<OutputSink>,
    device: Option<Res<RenderDevice>>,
    adapter: Option<Res<RenderAdapter>>,
    mut cache: ResMut<TextureCache>,
    mut tracker: Local<LightTextureTracker>,
    entities: Query<(Has<SpotLight>, Has<PointLight>, Option<&SpotLightTexture>, Option<&PointLightTexture>)>,
    mut suns: Query<(Entity, &mut Transform, Option<&DirectionalLightTexture>), With<SunLight>>,
) {
    let Some(root) = project.as_ref().map(|project| project.vfs.root().to_path_buf()) else {
        return;
    };
    let enabled = environment.manager.light_textures_enabled;
    let holders = game.0.as_ref().filter(|_| enabled).map(light_holders).unwrap_or_default();
    let sun = sun_holder(&game).filter(|_| enabled);
    let sun_state = sun.as_ref().and_then(first_texture);
    if holders.is_empty() && tracker.applied.is_empty() && sun_state.is_none() && !tracker.sun_applied {
        return;
    }
    let supported = *tracker.support.get_or_insert_with(|| match (&device, &adapter) {
        (Some(device), Some(adapter)) => bevy::pbr::decal::clustered::clustered_decals_are_usable(device, adapter),
        _ => false,
    });
    if !supported {
        if !tracker.warned && (!holders.is_empty() || sun_state.is_some()) {
            tracker.warned = true;
            output.warn("LightTexture is not supported on this GPU; lights shine without their texture.");
        }
        return;
    }
    let mut desired: HashMap<Entity, Wanted> = HashMap::new();
    for holder in holders {
        let Some(entity) = lights.entity(&holder) else {
            continue;
        };
        if let Some(wanted) = first_texture(&holder).and_then(|state| wanted(&state, &mut cache, &root)) {
            desired.insert(entity, wanted);
        }
    }
    let sun_wanted = sun_state.and_then(|state| wanted(&state, &mut cache, &root));
    tracker.sun_applied = sun_wanted.is_some();
    for (entity, mut transform, texture) in &mut suns {
        match &sun_wanted {
            Some(wanted) => {
                let scale = Vec3::splat(wanted.tile_size);
                if transform.scale != scale {
                    transform.scale = scale;
                }
                if texture.is_none_or(|texture| texture.image != wanted.image || texture.tiled != wanted.tiled) {
                    commands.entity(entity).insert(DirectionalLightTexture { image: wanted.image.clone(), tiled: wanted.tiled });
                }
            }
            None => {
                if texture.is_some() {
                    commands.entity(entity).remove::<DirectionalLightTexture>();
                }
                if transform.scale != Vec3::ONE {
                    transform.scale = Vec3::ONE;
                }
            }
        }
    }
    for entity in tracker.applied.iter().filter(|entity| !desired.contains_key(entity)) {
        commands.entity(*entity).try_remove::<(SpotLightTexture, PointLightTexture)>();
    }
    for (entity, wanted) in &desired {
        let Ok((spot, point, spot_texture, point_texture)) = entities.get(*entity) else {
            continue;
        };
        if spot {
            if spot_texture.is_none_or(|texture| texture.image != wanted.image) {
                commands.entity(*entity).try_insert(SpotLightTexture { image: wanted.image.clone() });
            }
        } else if point {
            let layout = cubemap_layout(wanted.layout);
            if point_texture.is_none_or(|texture| texture.image != wanted.image || texture.cubemap_layout as u8 != layout as u8) {
                commands.entity(*entity).try_insert(PointLightTexture { image: wanted.image.clone(), cubemap_layout: layout });
            }
        }
    }
    tracker.applied = desired.into_keys().collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::light_effects::LightTexture;
    use crate::instance::{Part, PointLight as PointLightInstance, Variant};

    #[test]
    fn first_enabled_texture_wins() {
        let part = Part::new();
        let light = PointLightInstance::new();
        light.set_parent(Some(part.instance())).unwrap();
        assert!(first_texture(light.instance()).is_none());
        let empty = LightTexture::new();
        empty.set_parent(Some(light.instance())).unwrap();
        assert!(first_texture(light.instance()).is_none());
        let disabled = LightTexture::new();
        disabled.set_property("Texture", Variant::String("gobo.png".into())).unwrap();
        disabled.set_property("Enabled", Variant::Bool(false)).unwrap();
        disabled.set_parent(Some(light.instance())).unwrap();
        assert!(first_texture(light.instance()).is_none());
        let used = LightTexture::new();
        used.set_property("Texture", Variant::String("window.png".into())).unwrap();
        used.set_parent(Some(light.instance())).unwrap();
        assert_eq!(first_texture(light.instance()).map(|state| state.texture), Some("window.png".to_string()));
        assert!(matches!(cubemap_layout(LightTextureLayout::SequenceHorizontal), CubemapLayout::SequenceHorizontal));
    }
}
