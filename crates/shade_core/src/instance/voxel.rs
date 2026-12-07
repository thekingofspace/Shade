use super::class::{ClassMeta, ServiceScope};
use super::classes::{BASE_INSTANCE, SERVICE_INSTANCE, read, write};
use super::props::{asset_property, bool_property, cframe_property, enum_property, instance_ref_property, int_property, number_property, state_handle, tracked_fields, vector3_property};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant, WeakInstance};
use crate::datatypes::{CFrame, Vector3};
use crate::enums::{BLADE_STYLE, BladeStyle, TERRAIN_MODE, TerrainMode, VOXEL_SHAPE, VoxelShape};
use crate::shading::parameters::{ShaderParameters, ShaderTextures};
use super::props::color_property;
use crate::datatypes::Color3;
use crate::voxel::field::{MAX_WAVE_DETAIL, SharedField, WaveLayer, WaveSource, WaveSpec, new_shared};
use crate::voxel::shape::LayerRule;

pub const CATEGORY: &str = "Voxels";

pub struct VoxelServiceState {
    pub voxel_size: f32,
    pub field: SharedField,
}

impl Clone for VoxelServiceState {
    fn clone(&self) -> Self {
        Self { voxel_size: self.voxel_size, field: new_shared(self.voxel_size) }
    }
}

impl Default for VoxelServiceState {
    fn default() -> Self {
        Self { voxel_size: 1.0, field: new_shared(1.0) }
    }
}

impl crate::instance::TrackedState for VoxelServiceState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before.voxel_size != after.voxel_size { vec!["VoxelSize"] } else { Vec::new() }
    }
}

pub static VOXEL_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "VoxelService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧊").scope(ServiceScope::Client).hidden(),
    properties: &[PropertyDescriptor {
        name: "VoxelSize",
        kind: PropertyKind::Number,
        category: "Voxels",
        read_only: false,
        serialized: false,
        get: |instance| Variant::Number(read(instance, |state: &VoxelServiceState| state.voxel_size) as f64),
        set: Some(|instance, value| {
            let size = (value.number_value()? as f32).clamp(0.25, 8.0);
            let field = read(instance, |state: &VoxelServiceState| state.field.clone());
            crate::tasks::spawn_blocking(move || field.write().set_voxel_size(size));
            write(instance, |state: &mut VoxelServiceState| state.voxel_size = size)
        }),
    }],
    new_state: || Box::new(VoxelServiceState::default()),
};

state_handle!(VoxelService: Instance => VOXEL_SERVICE, VoxelServiceState);

impl VoxelService {
    pub fn field(&self) -> SharedField {
        self.read(|state| state.field.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoxelChunkState {
    pub position: Vector3,
    pub size: Vector3,
    pub shape: VoxelShape,
    pub smoothness: f32,
    pub jaggedness: f32,
    pub seed: i32,
    pub material: WeakInstance,
    pub can_collide: bool,
}

impl Default for VoxelChunkState {
    fn default() -> Self {
        Self {
            position: Vector3::ZERO,
            size: Vector3::new(16.0, 16.0, 16.0),
            shape: VoxelShape::Block,
            smoothness: 0.25,
            jaggedness: 0.0,
            seed: 1,
            material: WeakInstance::new(),
            can_collide: true,
        }
    }
}

tracked_fields!(VoxelChunkState {
    position => "Position",
    size => "Size",
    shape => "Shape",
    smoothness => "Smoothness",
    jaggedness => "Jaggedness",
    seed => "Seed",
    material => "Material",
    can_collide => "CanCollide",
});

pub static VOXEL_CHUNK: ClassDescriptor = ClassDescriptor {
    name: "VoxelChunk",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧱").creatable(CATEGORY),
    properties: &[
        vector3_property!(VoxelChunkState, "Position", "Shape", position),
        vector3_property!(VoxelChunkState, "Size", "Shape", size),
        enum_property!(VoxelChunkState, "Shape", "Shape", shape, VoxelShape, VOXEL_SHAPE),
        number_property!(VoxelChunkState, "Smoothness", "Shape", smoothness, 0.0, 1.0),
        number_property!(VoxelChunkState, "Jaggedness", "Shape", jaggedness, 0.0, 1.0),
        int_property!(VoxelChunkState, "Seed", "Shape", seed, -2147483647, 2147483647),
        instance_ref_property!(VoxelChunkState, "Material", "Surface", material, "Material"),
        bool_property!(VoxelChunkState, "CanCollide", "Surface", can_collide),
    ],
    new_state: || Box::new(VoxelChunkState::default()),
};

state_handle!(VoxelChunk: Instance => VOXEL_CHUNK, VoxelChunkState, creatable);

pub static VOXEL_MODIFIER: ClassDescriptor = ClassDescriptor {
    name: "VoxelModifier",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("〰"),
    properties: &[],
    new_state: super::classes::no_state_box,
};

#[derive(Clone, Debug, PartialEq)]
pub struct WaveModifierState {
    pub enabled: bool,
    pub amplitude: f32,
    pub wavelength: f32,
    pub speed: f32,
    pub direction: Vector3,
    pub choppiness: f32,
    pub detail: i32,
}

impl Default for WaveModifierState {
    fn default() -> Self {
        Self { enabled: true, amplitude: 0.5, wavelength: 12.0, speed: 4.0, direction: Vector3::new(1.0, 0.0, 0.0), choppiness: 0.6, detail: MAX_WAVE_DETAIL as i32 }
    }
}

impl WaveModifierState {
    pub fn layer(&self) -> WaveLayer {
        WaveLayer {
            amplitude: self.amplitude,
            wavelength: self.wavelength,
            speed: self.speed,
            direction: bevy::math::Vec2::new(self.direction.x, self.direction.z),
            choppiness: self.choppiness,
            detail: self.detail.clamp(1, MAX_WAVE_DETAIL as i32) as u32,
            phase: 0.0,
        }
    }
}

pub fn resolve_waves(sources: &[WaveSource]) -> Option<WaveSpec> {
    let layers: Vec<WaveLayer> = sources
        .iter()
        .filter_map(|source| match source {
            WaveSource::Modifier(modifier) => modifier.upgrade().and_then(|modifier| modifier.with_state(|state: &WaveModifierState| state.enabled.then(|| state.layer()))).flatten(),
            WaveSource::Layer(layer) => Some(*layer),
        })
        .collect();
    WaveSpec::from_layers(&layers)
}

tracked_fields!(WaveModifierState {
    enabled => "Enabled",
    amplitude => "Amplitude",
    wavelength => "Wavelength",
    speed => "Speed",
    direction => "Direction",
    choppiness => "Choppiness",
    detail => "Detail",
});

pub static WAVE_MODIFIER: ClassDescriptor = ClassDescriptor {
    name: "WaveModifier",
    superclass: Some(&VOXEL_MODIFIER),
    is_abstract: false,
    meta: ClassMeta::new("🌊").creatable(CATEGORY).parents(&["VoxelChunk"]),
    properties: &[
        bool_property!(WaveModifierState, "Enabled", "Wave", enabled),
        number_property!(WaveModifierState, "Amplitude", "Wave", amplitude, 0.0, 100.0),
        number_property!(WaveModifierState, "Wavelength", "Wave", wavelength, 0.1, 10000.0),
        number_property!(WaveModifierState, "Speed", "Wave", speed, -1000.0, 1000.0),
        vector3_property!(WaveModifierState, "Direction", "Wave", direction),
        number_property!(WaveModifierState, "Choppiness", "Wave", choppiness, 0.0, 1.0),
        int_property!(WaveModifierState, "Detail", "Wave", detail, 1, MAX_WAVE_DETAIL),
    ],
    new_state: || Box::new(WaveModifierState::default()),
};

state_handle!(WaveModifier: Instance => WAVE_MODIFIER, WaveModifierState, creatable);

#[derive(Clone, Debug, PartialEq)]
pub struct BladeModifierState {
    pub enabled: bool,
    pub density: f32,
    pub height: f32,
    pub height_variation: f32,
    pub width: f32,
    pub style: BladeStyle,
    pub color: Color3,
    pub tip_color: Color3,
    pub color_variation: f32,
    pub material: WeakInstance,
    pub affected_by_wind: bool,
    pub stiffness: f32,
    pub max_slope: f32,
    pub lod_distance: f32,
    pub draw_distance: f32,
    pub bend_around_parts: bool,
    pub seed: i32,
}

impl Default for BladeModifierState {
    fn default() -> Self {
        Self {
            enabled: true,
            density: 6.0,
            height: 1.2,
            height_variation: 0.4,
            width: 0.09,
            style: BladeStyle::Blade,
            color: Color3::new(0.22, 0.45, 0.12),
            tip_color: Color3::new(0.55, 0.75, 0.3),
            color_variation: 0.25,
            material: WeakInstance::new(),
            affected_by_wind: true,
            stiffness: 0.5,
            max_slope: 45.0,
            lod_distance: 60.0,
            draw_distance: 180.0,
            bend_around_parts: true,
            seed: 1,
        }
    }
}

tracked_fields!(BladeModifierState {
    enabled => "Enabled",
    density => "Density",
    height => "Height",
    height_variation => "HeightVariation",
    width => "Width",
    style => "Style",
    color => "Color",
    tip_color => "TipColor",
    color_variation => "ColorVariation",
    material => "Material",
    affected_by_wind => "AffectedByWind",
    stiffness => "Stiffness",
    max_slope => "MaxSlope",
    lod_distance => "LodDistance",
    draw_distance => "DrawDistance",
    bend_around_parts => "BendAroundParts",
    seed => "Seed",
});

pub static BLADE_MODIFIER: ClassDescriptor = ClassDescriptor {
    name: "BladeModifier",
    superclass: Some(&VOXEL_MODIFIER),
    is_abstract: false,
    meta: ClassMeta::new("🌾").creatable(CATEGORY).parents(&["VoxelChunk", "VoxelService"]),
    properties: &[
        bool_property!(BladeModifierState, "Enabled", "Blades", enabled),
        number_property!(BladeModifierState, "Density", "Blades", density, 0.0, 64.0),
        number_property!(BladeModifierState, "Height", "Blades", height, 0.01, 100.0),
        number_property!(BladeModifierState, "HeightVariation", "Blades", height_variation, 0.0, 1.0),
        number_property!(BladeModifierState, "Width", "Blades", width, 0.005, 10.0),
        enum_property!(BladeModifierState, "Style", "Blades", style, BladeStyle, BLADE_STYLE),
        number_property!(BladeModifierState, "MaxSlope", "Blades", max_slope, 0.0, 180.0),
        int_property!(BladeModifierState, "Seed", "Blades", seed, -2147483647, 2147483647),
        color_property!(BladeModifierState, "Color", "Look", color),
        color_property!(BladeModifierState, "TipColor", "Look", tip_color),
        number_property!(BladeModifierState, "ColorVariation", "Look", color_variation, 0.0, 1.0),
        instance_ref_property!(BladeModifierState, "Material", "Look", material, "Material"),
        bool_property!(BladeModifierState, "AffectedByWind", "Motion", affected_by_wind),
        number_property!(BladeModifierState, "Stiffness", "Motion", stiffness, 0.0, 1.0),
        bool_property!(BladeModifierState, "BendAroundParts", "Motion", bend_around_parts),
        number_property!(BladeModifierState, "LodDistance", "Detail", lod_distance, 1.0, 100000.0),
        number_property!(BladeModifierState, "DrawDistance", "Detail", draw_distance, 1.0, 100000.0),
    ],
    new_state: || Box::new(BladeModifierState::default()),
};

state_handle!(BladeModifier: Instance => BLADE_MODIFIER, BladeModifierState, creatable);

#[derive(Clone, Debug, PartialEq)]
pub struct GraphBlades {
    pub chunk: WeakInstance,
    pub blades: WeakInstance,
    pub material: WeakInstance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphLayer {
    pub chunk: WeakInstance,
    pub material: WeakInstance,
    pub rule: LayerRule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphWaves {
    pub chunk: WeakInstance,
    pub sources: Vec<WaveSource>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoxelGraphState {
    pub members: Vec<WeakInstance>,
    pub links: Vec<(WeakInstance, WeakInstance, f32)>,
    pub layers: Vec<GraphLayer>,
    pub blades: Vec<GraphBlades>,
    pub waves: Vec<GraphWaves>,
}

impl crate::instance::TrackedState for VoxelGraphState {
    fn changed_properties(_: &Self, _: &Self) -> Vec<&'static str> {
        Vec::new()
    }
}

pub static VOXEL_GRAPH: ClassDescriptor = ClassDescriptor {
    name: "VoxelGraph",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🕸").creatable(CATEGORY),
    properties: &[],
    new_state: || Box::new(VoxelGraphState::default()),
};

state_handle!(VoxelGraph: Instance => VOXEL_GRAPH, VoxelGraphState, creatable);

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainGeneratorState {
    pub graph: String,
    pub seed: i32,
    pub enabled: bool,
    pub mode: TerrainMode,
    pub cframe: CFrame,
    pub size: Vector3,
    pub streaming_radius: f32,
    pub unload_radius: f32,
    pub focus: WeakInstance,
    pub parameters: ShaderParameters,
    pub textures: ShaderTextures,
}

impl Default for TerrainGeneratorState {
    fn default() -> Self {
        Self {
            graph: String::new(),
            seed: 1,
            enabled: true,
            mode: TerrainMode::Region,
            cframe: CFrame::IDENTITY,
            size: Vector3::new(256.0, 128.0, 256.0),
            streaming_radius: 256.0,
            unload_radius: 384.0,
            focus: WeakInstance::new(),
            parameters: ShaderParameters::new(),
            textures: ShaderTextures::new(),
        }
    }
}

tracked_fields!(TerrainGeneratorState {
    graph => "Graph",
    seed => "Seed",
    enabled => "Enabled",
    mode => "Mode",
    cframe => "CFrame",
    size => "Size",
    streaming_radius => "StreamingRadius",
    unload_radius => "UnloadRadius",
    focus => "FocusPart",
});

pub static TERRAIN_GENERATOR: ClassDescriptor = ClassDescriptor {
    name: "TerrainGenerator",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("⛰").creatable(CATEGORY),
    properties: &[
        asset_property!(TerrainGeneratorState, "Graph", "Generation", graph, TerrainGraph),
        int_property!(TerrainGeneratorState, "Seed", "Generation", seed, -2147483647, 2147483647),
        bool_property!(TerrainGeneratorState, "Enabled", "Generation", enabled),
        enum_property!(TerrainGeneratorState, "Mode", "Generation", mode, TerrainMode, TERRAIN_MODE),
        cframe_property!(TerrainGeneratorState, "CFrame", "Region", cframe),
        vector3_property!(TerrainGeneratorState, "Size", "Region", size),
        number_property!(TerrainGeneratorState, "StreamingRadius", "Streaming", streaming_radius, 16.0, 100000.0),
        number_property!(TerrainGeneratorState, "UnloadRadius", "Streaming", unload_radius, 16.0, 100000.0),
        instance_ref_property!(TerrainGeneratorState, "FocusPart", "Streaming", focus, "BasePart"),
    ],
    new_state: || Box::new(TerrainGeneratorState::default()),
};

state_handle!(TerrainGenerator: Instance => TERRAIN_GENERATOR, TerrainGeneratorState, creatable);

pub static VOXEL_CLASSES: [&ClassDescriptor; 7] = [&VOXEL_SERVICE, &VOXEL_CHUNK, &VOXEL_MODIFIER, &WAVE_MODIFIER, &BLADE_MODIFIER, &VOXEL_GRAPH, &TERRAIN_GENERATOR];
