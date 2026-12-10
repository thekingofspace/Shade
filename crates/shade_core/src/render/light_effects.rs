use bevy::prelude::*;

use super::{display, environment, fog_volumes, lens_flare, light_textures, lights, post_extras, reflection_probes};

pub struct LightEffectsPlugin;

impl Plugin for LightEffectsPlugin {
    fn build(&self, app: &mut App) {
        fog_volumes::override_fog_shader(app);
        app.init_resource::<fog_volumes::FogVolumeRenderer>()
            .add_plugins((lens_flare::LensFlarePlugin, post_extras::PostExtrasPlugin, reflection_probes::ReflectionProbePlugin))
            .add_systems(
                Update,
                (
                    light_textures::render_light_textures,
                    fog_volumes::render_fog_volumes,
                    post_extras::apply_post_extras,
                    post_extras::apply_deferred_parts,
                    reflection_probes::render_reflection_probes,
                    lens_flare::render_lens_flares,
                )
                    .chain()
                    .after(environment::apply_camera_effects)
                    .after(lights::render_lights)
                    .before(display::apply_anti_aliasing),
            );
    }
}
