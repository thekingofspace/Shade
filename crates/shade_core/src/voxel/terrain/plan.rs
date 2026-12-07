use super::noise::{FractalKind, NoiseKind};
use crate::enums::BladeStyle;

pub const REG_X: u32 = 0;
pub const REG_Y: u32 = 1;
pub const REG_Z: u32 = 2;
pub const NONE_ID: f32 = -1.0;
pub const FAR: f32 = 1.0e5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Domain {
    Uniform,
    Column,
    Voxel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scalar {
    Const(f32),
    Reg(u32),
}

impl Scalar {
    pub fn key(self) -> (u8, u32) {
        match self {
            Scalar::Const(value) => (0, value.to_bits()),
            Scalar::Reg(reg) => (1, reg),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompareOp {
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Equal,
    NotEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaskMode {
    Multiply,
    Min,
    Max,
    Add,
    Subtract,
    Screen,
    Difference,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Pow,
    Mod,
    Neg,
    Abs,
    Sqrt,
    Exp,
    Sin,
    Cos,
    Floor,
    Fract,
    Round,
    Sign,
    OneMinus,
    Saturate,
    Clamp,
    Lerp,
    Smoothstep,
    Step,
    Select,
    Compare(CompareOp),
    SmoothMin,
    SmoothMax,
    Remap(bool),
    Terrace,
    Quantize,
    RangeMask,
    Noise(NoiseKind, bool),
    White,
    Fractal(FractalKind, NoiseKind, bool),
    Worley(u8, bool),
    Voronoi(u8),
    Warp(u8, bool),
    Curve(u32),
    Image(u32, u8),
    Region(u32, u8),
    Param(u32, u8),
    Seed,
    MixSeed,
    Sphere,
    Box,
    Cylinder,
    Capsule,
    Torus,
    Cone,
    Arch,
    Mountain,
    Ridge,
    Crater,
    Mesa,
    SlopeDegrees,
    PathDistance,
    BiomeMask,
    MaskCombine(MaskMode),
    MaterialLayer,
    LayerRules,
    BiomeBlend,
    MaterialByNoise(u8),
    MaskedWater,
    RiverProfile,
    Waterfall,
}

impl Op {
    pub fn foldable(self) -> bool {
        !matches!(self, Op::Curve(_) | Op::Image(..) | Op::Region(..) | Op::Param(..) | Op::Seed)
    }
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub op: Op,
    pub args: Vec<Scalar>,
    pub out: u32,
    pub domain: Domain,
}

#[derive(Clone, Debug)]
pub struct MaterialDef {
    pub node: u32,
    pub name: String,
    pub color: [Scalar; 3],
    pub roughness: Scalar,
    pub metalness: Scalar,
    pub repeat: Scalar,
    pub color_map: String,
    pub can_collide: bool,
}

#[derive(Clone, Debug)]
pub struct WaveDef {
    pub amplitude: Scalar,
    pub wavelength: Scalar,
    pub speed: Scalar,
    pub direction: [Scalar; 3],
    pub choppiness: Scalar,
    pub detail: Scalar,
    pub phase: Scalar,
}

#[derive(Clone, Debug)]
pub struct LookDef {
    pub shallow: [Scalar; 3],
    pub deep: [Scalar; 3],
    pub clarity: Scalar,
    pub whitecaps: Scalar,
    pub shore_foam: Scalar,
    pub ripples: Scalar,
    pub scatter: Scalar,
    pub reflectance: Scalar,
    pub foam_color: [Scalar; 3],
}

#[derive(Clone, Debug)]
pub struct WaterDef {
    pub node: u32,
    pub color: [Scalar; 3],
    pub roughness: Scalar,
    pub material: String,
    pub waves: Vec<WaveDef>,
    pub look: Option<LookDef>,
}

#[derive(Clone, Debug)]
pub struct GrassDef {
    pub node: u32,
    pub mask: Scalar,
    pub height_scale: Scalar,
    pub tint: [Scalar; 3],
    pub density: Scalar,
    pub height: Scalar,
    pub height_variation: Scalar,
    pub width: Scalar,
    pub max_slope: Scalar,
    pub color: [Scalar; 3],
    pub tip_color: [Scalar; 3],
    pub color_variation: Scalar,
    pub stiffness: Scalar,
    pub lod_distance: Scalar,
    pub draw_distance: Scalar,
    pub seed: Scalar,
    pub style: BladeStyle,
    pub affected_by_wind: bool,
    pub bend_around_parts: bool,
    pub material: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Number,
    Vector,
    Color,
    Bool,
    Material,
}

impl ParamKind {
    pub fn name(self) -> &'static str {
        match self {
            ParamKind::Number => "Number",
            ParamKind::Vector => "Vector3",
            ParamKind::Color => "Color3",
            ParamKind::Bool => "Bool",
            ParamKind::Material => "Material",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParameterDef {
    pub name: String,
    pub kind: ParamKind,
    pub default: [f32; 3],
    pub default_material: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CurveDef {
    pub points: Vec<(f32, f32)>,
    pub smooth: bool,
}

impl CurveDef {
    pub fn sample(&self, t: f32) -> f32 {
        let points = &self.points;
        match points.len() {
            0 => t,
            1 => points[0].1,
            _ => {
                if t <= points[0].0 {
                    return points[0].1;
                }
                let last = points[points.len() - 1];
                if t >= last.0 {
                    return last.1;
                }
                let index = points.partition_point(|point| point.0 <= t).max(1) - 1;
                let (a, b) = (points[index], points[(index + 1).min(points.len() - 1)]);
                let span = (b.0 - a.0).max(1e-6);
                let mut f = ((t - a.0) / span).clamp(0.0, 1.0);
                if self.smooth {
                    f = f * f * (3.0 - 2.0 * f);
                }
                a.1 + (b.1 - a.1) * f
            }
        }
    }

    pub fn parse(values: &[f32]) -> Self {
        let mut points: Vec<(f32, f32)> = values.chunks_exact(2).map(|pair| (pair[0], pair[1])).filter(|(t, v)| t.is_finite() && v.is_finite()).collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        if points.is_empty() {
            points = vec![(0.0, 0.0), (1.0, 1.0)];
        }
        Self { points, smooth: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageDef {
    pub path: String,
    pub repeat: bool,
    pub channel: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegionKind {
    Thermal,
    Hydraulic,
    Blur,
    Basin,
}

impl RegionKind {
    pub fn channels(self) -> usize {
        match self {
            RegionKind::Hydraulic => 3,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RegionDef {
    pub node: u32,
    pub kind: RegionKind,
    pub input: Scalar,
    pub program: Vec<u32>,
    pub params: Vec<Scalar>,
}

#[derive(Clone, Debug)]
pub struct FoamDef {
    pub decay: Scalar,
    pub spread: Scalar,
}

#[derive(Clone, Debug, Default)]
pub struct TerrainPlan {
    pub id: u64,
    pub instructions: Vec<Inst>,
    pub domains: Vec<Domain>,
    pub uniform_program: Vec<u32>,
    pub terrain_program: Vec<u32>,
    pub shape_program: Vec<u32>,
    pub paint_program: Vec<u32>,
    pub grass_program: Vec<u32>,
    pub density: Option<Scalar>,
    pub material: Option<Scalar>,
    pub water: Option<(Scalar, Scalar)>,
    pub materials: Vec<MaterialDef>,
    pub water_bodies: Vec<WaterDef>,
    pub grass: Vec<GrassDef>,
    pub parameters: Vec<ParameterDef>,
    pub curves: Vec<CurveDef>,
    pub images: Vec<ImageDef>,
    pub regions: Vec<RegionDef>,
    pub foam: Option<FoamDef>,
    pub warnings: Vec<String>,
    pub node_count: usize,
}

impl TerrainPlan {
    pub fn register_count(&self) -> usize {
        self.domains.len()
    }

    pub fn parameter(&self, name: &str) -> Option<(usize, &ParameterDef)> {
        self.parameters.iter().enumerate().find(|(_, parameter)| parameter.name == name)
    }

    pub fn voxel_instructions(&self) -> usize {
        self.terrain_program.iter().filter(|index| self.instructions[**index as usize].domain == Domain::Voxel).count()
    }
}
