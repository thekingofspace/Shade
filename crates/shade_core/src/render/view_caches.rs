use std::collections::HashSet;

use bevy::pbr::{BinUnpackingBindGroups, UniformAllocationBindGroups, ViewKeyPrepassCache};
use bevy::prelude::*;
use bevy::render::view::{ExtractedView, RetainedViewEntity};
use bevy::render::{Render, RenderApp, RenderSystems};

pub struct ViewCachePlugin;

impl Plugin for ViewCachePlugin {
    fn build(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, prune_view_caches.in_set(RenderSystems::Cleanup));
        }
    }
}

pub fn prune_view_caches(
    views: Query<&ExtractedView>,
    bins: Option<ResMut<BinUnpackingBindGroups>>,
    uniforms: Option<ResMut<UniformAllocationBindGroups>>,
    keys: Option<ResMut<ViewKeyPrepassCache>>,
) {
    let live: HashSet<RetainedViewEntity> = views.iter().map(|view| view.retained_view_entity).collect();
    if let Some(mut bins) = bins
        && bins.keys().any(|key| !live.contains(&key.view))
    {
        bins.retain(|key, _| live.contains(&key.view));
    }
    if let Some(mut uniforms) = uniforms
        && uniforms.keys().any(|key| !live.contains(&key.view))
    {
        uniforms.retain(|key, _| live.contains(&key.view));
    }
    if let Some(mut keys) = keys
        && keys.keys().any(|view| !live.contains(view))
    {
        keys.retain(|view, _| live.contains(view));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::pbr::MeshPipelineKey;
    use bevy::render::render_resource::TextureFormat;
    use bevy::render::sync_world::MainEntity;
    use bevy::render::view::ColorGrading;

    use super::*;

    fn view(retained: RetainedViewEntity) -> ExtractedView {
        ExtractedView {
            retained_view_entity: retained,
            clip_from_view: Mat4::IDENTITY,
            world_from_view: GlobalTransform::IDENTITY,
            clip_from_world: None,
            target_format: TextureFormat::Rgba8UnormSrgb,
            viewport: UVec4::new(0, 0, 64, 64),
            color_grading: ColorGrading::default(),
            invert_culling: false,
        }
    }

    #[test]
    fn caches_of_views_that_are_gone_are_dropped() {
        let mut world = World::new();
        let live = RetainedViewEntity::new(MainEntity::from(Entity::from_raw_u32(1).unwrap()), None, 0);
        let gone = RetainedViewEntity::new(MainEntity::from(Entity::from_raw_u32(2).unwrap()), None, 0);
        let mut keys = ViewKeyPrepassCache::default();
        keys.insert(live, MeshPipelineKey::empty());
        keys.insert(gone, MeshPipelineKey::empty());
        world.insert_resource(keys);
        world.spawn(view(live));
        world.run_system_once(prune_view_caches).expect("system runs");
        let keys = world.resource::<ViewKeyPrepassCache>();
        assert_eq!(keys.len(), 1);
        assert!(keys.contains_key(&live));
    }
}
