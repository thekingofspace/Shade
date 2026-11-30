use bevy::asset::{Handle, RenderAssetUsages, uuid_handle};
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::GameCamera;
use crate::voxel::foam::{FOAM_SIZE, FoamField};

pub const FOAM_MAP: Handle<Image> = uuid_handle!("2f9c6e14-7a3b-4d58-b1e0-94c2a7d6f835");

#[derive(Resource, Default)]
struct FoamSimulation(FoamField);

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FoamSimulation>().add_systems(PostUpdate, step_foam);
        if let Some(mut images) = app.world_mut().get_resource_mut::<Assets<Image>>() {
            images.insert(FOAM_MAP.id(), foam_image(vec![0; (FOAM_SIZE * FOAM_SIZE * 2) as usize])).expect("foam map handle is free");
        }
    }
}

fn foam_image(data: Vec<u8>) -> Image {
    let size = Extent3d { width: FOAM_SIZE as u32, height: FOAM_SIZE as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, data, TextureFormat::Rg8Unorm, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

fn step_foam(time: Res<Time>, mut simulation: ResMut<FoamSimulation>, cameras: Query<&GlobalTransform, With<GameCamera>>, mut images: ResMut<Assets<Image>>) {
    let focus = cameras.iter().next().map(|transform| transform.translation()).unwrap_or(Vec3::ZERO);
    if !simulation.0.step(time.delta_secs(), Vec2::new(focus.x, focus.z)) {
        return;
    }
    let bytes = simulation.0.publish();
    if let Some(mut image) = images.get_mut(&FOAM_MAP) {
        image.data = Some(bytes.as_ref().clone());
    }
}
