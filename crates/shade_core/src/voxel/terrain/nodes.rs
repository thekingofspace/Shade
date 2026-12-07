#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PinType {
    Number,
    Vector,
    Color,
    Any,
    Material,
    Water,
    Waves,
    Look,
    Grass,
}

impl PinType {
    pub fn name(self) -> &'static str {
        match self {
            PinType::Number => "Number",
            PinType::Vector => "Vector",
            PinType::Color => "Color",
            PinType::Any => "Number or Vector",
            PinType::Material => "Material",
            PinType::Water => "Water",
            PinType::Waves => "Waves",
            PinType::Look => "Water Look",
            PinType::Grass => "Grass",
        }
    }

    pub fn accepts(self, from: PinType) -> bool {
        match self {
            PinType::Number => matches!(from, PinType::Number | PinType::Any),
            PinType::Vector | PinType::Color => matches!(from, PinType::Number | PinType::Vector | PinType::Color | PinType::Any),
            PinType::Any => matches!(from, PinType::Number | PinType::Vector | PinType::Color | PinType::Any),
            other => other == from,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinDefault {
    Number(f32),
    Vector([f32; 3]),
    Color([f32; 3]),
    Position,
    Y,
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct InputSpec {
    pub name: &'static str,
    pub ty: PinType,
    pub default: PinDefault,
    pub min: f32,
    pub max: f32,
    pub uniform: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct OutputSpec {
    pub name: &'static str,
    pub ty: PinType,
}

#[derive(Clone, Copy, Debug)]
pub enum FieldKind {
    Text(&'static str),
    Choice(&'static [&'static str]),
    Toggle(bool),
    Curve,
    Image,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    pub name: &'static str,
    pub kind: FieldKind,
}

#[derive(Debug)]
pub struct NodeSpec {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub inputs: &'static [InputSpec],
    pub outputs: &'static [OutputSpec],
    pub fields: &'static [FieldSpec],
}

impl NodeSpec {
    pub fn input_index(&self, name: &str) -> Option<usize> {
        self.inputs.iter().position(|port| port.name == name)
    }

    pub fn output_index(&self, name: &str) -> Option<usize> {
        self.outputs.iter().position(|port| port.name == name)
    }

    pub fn input(&self, name: &str) -> Option<&InputSpec> {
        self.inputs.iter().find(|port| port.name == name)
    }

    pub fn field(&self, name: &str) -> Option<&FieldSpec> {
        self.fields.iter().find(|field| field.name == name)
    }

    pub fn is_root(&self) -> bool {
        self.outputs.is_empty()
    }
}

const BIG: f32 = 1.0e6;

const fn num(name: &'static str, default: f32, min: f32, max: f32) -> InputSpec {
    InputSpec { name, ty: PinType::Number, default: PinDefault::Number(default), min, max, uniform: false }
}

const fn uni(name: &'static str, default: f32, min: f32, max: f32) -> InputSpec {
    InputSpec { name, ty: PinType::Number, default: PinDefault::Number(default), min, max, uniform: true }
}

const fn vector(name: &'static str, default: [f32; 3]) -> InputSpec {
    InputSpec { name, ty: PinType::Vector, default: PinDefault::Vector(default), min: -BIG, max: BIG, uniform: false }
}

const fn uvector(name: &'static str, default: [f32; 3]) -> InputSpec {
    InputSpec { name, ty: PinType::Vector, default: PinDefault::Vector(default), min: -BIG, max: BIG, uniform: true }
}

const fn color(name: &'static str, default: [f32; 3]) -> InputSpec {
    InputSpec { name, ty: PinType::Color, default: PinDefault::Color(default), min: 0.0, max: 1.0, uniform: false }
}

const fn ucolor(name: &'static str, default: [f32; 3]) -> InputSpec {
    InputSpec { name, ty: PinType::Color, default: PinDefault::Color(default), min: 0.0, max: 1.0, uniform: true }
}

const fn position() -> InputSpec {
    InputSpec { name: "Position", ty: PinType::Vector, default: PinDefault::Position, min: -BIG, max: BIG, uniform: false }
}

const fn height_y(name: &'static str) -> InputSpec {
    InputSpec { name, ty: PinType::Number, default: PinDefault::Y, min: -BIG, max: BIG, uniform: false }
}

const fn any(name: &'static str, default: f32) -> InputSpec {
    InputSpec { name, ty: PinType::Any, default: PinDefault::Number(default), min: -BIG, max: BIG, uniform: false }
}

const fn typed(name: &'static str, ty: PinType) -> InputSpec {
    InputSpec { name, ty, default: PinDefault::None, min: 0.0, max: 0.0, uniform: false }
}

const fn out(name: &'static str, ty: PinType) -> OutputSpec {
    OutputSpec { name, ty }
}

const fn text(name: &'static str, default: &'static str) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Text(default) }
}

const fn choice(name: &'static str, options: &'static [&'static str]) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Choice(options) }
}

const fn toggle(name: &'static str, default: bool) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Toggle(default) }
}

const fn node(name: &'static str, category: &'static str, description: &'static str, inputs: &'static [InputSpec], outputs: &'static [OutputSpec], fields: &'static [FieldSpec]) -> NodeSpec {
    NodeSpec { name, category, description, inputs, outputs, fields }
}

pub const DIMENSIONS: &[&str] = &["2D", "3D"];
pub const DIMENSIONS_3D: &[&str] = &["3D", "2D"];
pub const BASE_NOISES: &[&str] = &["Perlin", "Simplex", "Value"];
pub const COMPARISONS: &[&str] = &["Greater", "Less", "GreaterOrEqual", "LessOrEqual", "Equal", "NotEqual"];
pub const MASK_MODES: &[&str] = &["Multiply", "Min", "Max", "Add", "Subtract", "Screen", "Difference"];
pub const BLADE_STYLES: &[&str] = &["Blade", "Flat", "Cross"];
pub const AXES: &[&str] = &["X", "Y", "Z"];
pub const WRAPS: &[&str] = &["Clamp", "Repeat"];
pub const CHANNELS: &[&str] = &["Luminance", "Red", "Green", "Blue", "Alpha"];
pub const COUNTS: &[&str] = &["2", "3", "4"];

const SCALE: InputSpec = num("Scale", 64.0, 0.01, BIG);
const SEED: InputSpec = uni("Seed", 0.0, -16_777_215.0, 16_777_215.0);
const OCTAVES: InputSpec = uni("Octaves", 5.0, 1.0, 12.0);
const LACUNARITY: InputSpec = uni("Lacunarity", 2.0, 1.0, 8.0);
const GAIN: InputSpec = uni("Gain", 0.5, 0.0, 1.0);
const WATER_COLOR: InputSpec = ucolor("Color", [0.06, 0.24, 0.32]);
const WATER_ROUGHNESS: InputSpec = uni("Roughness", 0.05, 0.0, 1.0);

const NUMBER_OUT: &[OutputSpec] = &[out("Value", PinType::Number)];
const ANY_OUT: &[OutputSpec] = &[out("Result", PinType::Any)];
const RESULT_OUT: &[OutputSpec] = &[out("Result", PinType::Number)];
const SHAPE_OUT: &[OutputSpec] = &[out("Shape", PinType::Number)];
const HEIGHT_OUT: &[OutputSpec] = &[out("Height", PinType::Number)];
const MASK_OUT: &[OutputSpec] = &[out("Mask", PinType::Number)];
const MATERIAL_OUT: &[OutputSpec] = &[out("Material", PinType::Material)];
const WATER_OUT: &[OutputSpec] = &[out("Water", PinType::Water)];
const BINARY_ANY: &[InputSpec] = &[any("A", 0.0), any("B", 0.0)];
const UNARY_ANY: &[InputSpec] = &[any("Value", 0.0)];
const NOISE_FIELDS: &[FieldSpec] = &[choice("Dimensions", DIMENSIONS)];
const FRACTAL_FIELDS: &[FieldSpec] = &[choice("Base", BASE_NOISES), choice("Dimensions", DIMENSIONS)];
const MATERIAL_FIELD: FieldSpec = text("Material", "");
const SHAPE_TRANSFORM: InputSpec = num("Shape", 1000.0, -BIG, BIG);

pub static NODES: &[NodeSpec] = &[
    node(
        "Terrain Output",
        "Output",
        "The finished terrain. Density is a signed distance in studs (negative = solid). Material colours the solid part, Water fills where the terrain is air, and up to four Grass layers grow on top.",
        &[
            num("Density", 1000.0, -BIG, BIG),
            typed("Material", PinType::Material),
            typed("Water", PinType::Water),
            typed("Grass1", PinType::Grass),
            typed("Grass2", PinType::Grass),
            typed("Grass3", PinType::Grass),
            typed("Grass4", PinType::Grass),
        ],
        &[],
        &[],
    ),
    node(
        "Foam Settings",
        "Output",
        "Global foam tuning for every water body: Decay is how many seconds foam takes to fade, Spread how fast it diffuses. The first generator with this node sets them.",
        &[uni("Decay", 4.0, 0.1, 60.0), uni("Spread", 3.0, 0.0, 20.0)],
        &[],
        &[],
    ),
    node("Position", "Inputs", "The point being generated, in the generator's space (its CFrame position and yaw). Y is height above the generator.", &[], &[out("Position", PinType::Vector), out("X", PinType::Number), out("Y", PinType::Number), out("Z", PinType::Number)], &[]),
    node("Height", "Inputs", "The Y coordinate of the point being generated (studs above the generator's CFrame).", &[], &[out("Height", PinType::Number)], &[]),
    node("Seed", "Inputs", "The generator's Seed property as a number, for custom hashing.", &[], &[out("Seed", PinType::Number)], &[]),
    node("Constant", "Inputs", "A fixed number.", &[uni("Value", 0.0, -BIG, BIG)], NUMBER_OUT, &[]),
    node("Constant Vector", "Inputs", "A fixed vector.", &[uvector("Vector", [0.0, 0.0, 0.0])], &[out("Vector", PinType::Vector)], &[]),
    node("Constant Color", "Inputs", "A fixed colour.", &[ucolor("Color", [1.0, 1.0, 1.0])], &[out("Color", PinType::Color)], &[]),
    node("Parameter", "Inputs", "A number scripts and the Properties panel can change with SetParameter(Name, value). Default is used until then.", &[uni("Default", 0.0, -BIG, BIG)], NUMBER_OUT, &[text("Name", "Parameter")]),
    node("Vector Parameter", "Inputs", "A Vector3 parameter (SetParameter with a Vector3).", &[uvector("Default", [0.0, 0.0, 0.0])], &[out("Vector", PinType::Vector)], &[text("Name", "Offset")]),
    node("Color Parameter", "Inputs", "A Color3 parameter (SetParameter with a Color3).", &[ucolor("Default", [1.0, 1.0, 1.0])], &[out("Color", PinType::Color)], &[text("Name", "Tint")]),
    node("Bool Parameter", "Inputs", "A true/false parameter, 1 or 0 in the graph.", &[uni("Default", 1.0, 0.0, 1.0)], NUMBER_OUT, &[text("Name", "Enabled")]),
    node("Material Parameter", "Inputs", "A material scripts can swap with SetParameter(Name, materialInstance); Default is used until then.", &[typed("Default", PinType::Material)], MATERIAL_OUT, &[text("Name", "Ground")]),
    node(
        "Curve",
        "Inputs",
        "Remaps Value through a curve: Value is mapped from [InMin, InMax] to 0..1, looked up on the curve's keypoints (time, value) and returned.",
        &[num("Value", 0.0, -BIG, BIG), uni("InMin", 0.0, -BIG, BIG), uni("InMax", 1.0, -BIG, BIG)],
        NUMBER_OUT,
        &[FieldSpec { name: "Curve", kind: FieldKind::Curve }, toggle("Smooth", true)],
    ),
    node(
        "Heightmap",
        "Inputs",
        "Samples an image from assets as a heightmap. Scale is the image width in studs, Offset moves it (X/Z), Height scales the 0..1 value and Base is added.",
        &[position(), num("Scale", 512.0, 0.01, BIG), uvector("Offset", [0.0, 0.0, 0.0]), num("Height", 64.0, -BIG, BIG), num("Base", 0.0, -BIG, BIG)],
        &[out("Height", PinType::Number), out("Value", PinType::Number)],
        &[FieldSpec { name: "Image", kind: FieldKind::Image }, choice("Wrap", WRAPS), choice("Channel", CHANNELS)],
    ),
    node("Perlin Noise", "Noise", "Gradient noise in -1..1. Scale is the feature size in studs; 3D also varies with height (caves).", &[position(), SCALE, SEED], NUMBER_OUT, NOISE_FIELDS),
    node("Simplex Noise", "Noise", "Simplex gradient noise in -1..1, smoother and less grid-aligned than Perlin.", &[position(), SCALE, SEED], NUMBER_OUT, NOISE_FIELDS),
    node("Value Noise", "Noise", "Blocky interpolated random values in -1..1.", &[position(), SCALE, SEED], NUMBER_OUT, NOISE_FIELDS),
    node("White Noise", "Noise", "An independent random number in 0..1 for every point (good for scattering and dithering).", &[position(), SEED], NUMBER_OUT, &[]),
    node(
        "Worley Noise",
        "Noise",
        "Cellular noise. F1 is the distance to the nearest cell point, F2 to the second, Edge = F2 - F1 (0 on cell borders), Cell a random 0..1 per cell. Distances are in cells.",
        &[position(), SCALE, uni("Jitter", 1.0, 0.0, 1.0), SEED],
        &[out("F1", PinType::Number), out("F2", PinType::Number), out("Edge", PinType::Number), out("Cell", PinType::Number)],
        NOISE_FIELDS,
    ),
    node("FBM", "Noise", "Fractal Brownian motion: Octaves layers of the Base noise, each Lacunarity times finer and Gain times weaker. -1..1.", &[position(), SCALE, OCTAVES, LACUNARITY, GAIN, SEED], NUMBER_OUT, FRACTAL_FIELDS),
    node(
        "Ridged Multifractal",
        "Noise",
        "Sharp mountain ridges: inverted absolute noise, each octave weighted by the previous. 0..1; Sharpness sharpens the crests.",
        &[position(), SCALE, OCTAVES, LACUNARITY, GAIN, uni("Sharpness", 2.0, 0.1, 8.0), SEED],
        NUMBER_OUT,
        FRACTAL_FIELDS,
    ),
    node("Billow", "Noise", "Puffy rounded hills: absolute-value fractal noise in -1..1.", &[position(), SCALE, OCTAVES, LACUNARITY, GAIN, SEED], NUMBER_OUT, FRACTAL_FIELDS),
    node("Turbulence", "Noise", "Sum of absolute noise octaves in 0..1, creased and cloud-like.", &[position(), SCALE, OCTAVES, LACUNARITY, GAIN, SEED], NUMBER_OUT, FRACTAL_FIELDS),
    node(
        "Domain Warp",
        "Noise",
        "Offsets Position by fractal noise of Strength studs. Feed the result into another node's Position for swirling, eroded-looking shapes.",
        &[position(), num("Strength", 16.0, -BIG, BIG), SCALE, uni("Octaves", 3.0, 1.0, 12.0), SEED],
        &[out("Position", PinType::Vector)],
        NOISE_FIELDS,
    ),
    node(
        "Voronoi Regions",
        "Noise",
        "Splits the world into cells for biomes. Index is the cell's biome (0..Count-1), Neighbor the biome across the nearest border, Edge the distance to that border in studs, Blend 0..1 rising towards the border.",
        &[position(), num("Scale", 256.0, 1.0, BIG), uni("Count", 4.0, 1.0, 64.0), num("Blend", 24.0, 0.0, BIG), uni("Jitter", 1.0, 0.0, 1.0), SEED],
        &[out("Index", PinType::Number), out("Neighbor", PinType::Number), out("Edge", PinType::Number), out("Blend", PinType::Number), out("Cell", PinType::Number)],
        &[],
    ),
    node("Add", "Math", "A + B (numbers or vectors).", BINARY_ANY, ANY_OUT, &[]),
    node("Subtract", "Math", "A - B (numbers or vectors).", BINARY_ANY, ANY_OUT, &[]),
    node("Multiply", "Math", "A × B (numbers or vectors, per component).", &[any("A", 1.0), any("B", 1.0)], ANY_OUT, &[]),
    node("Divide", "Math", "A ÷ B; dividing by zero gives 0.", &[any("A", 1.0), any("B", 1.0)], ANY_OUT, &[]),
    node("Min", "Math", "The smaller of A and B (a hard union of two shapes).", BINARY_ANY, ANY_OUT, &[]),
    node("Max", "Math", "The larger of A and B (a hard intersection of two shapes).", BINARY_ANY, ANY_OUT, &[]),
    node("Power", "Math", "A raised to B (sign kept for negative A).", &[any("A", 1.0), any("B", 2.0)], ANY_OUT, &[]),
    node("Modulo", "Math", "A modulo B, always positive.", &[any("A", 0.0), any("B", 1.0)], ANY_OUT, &[]),
    node("Abs", "Math", "Absolute value.", UNARY_ANY, ANY_OUT, &[]),
    node("Negate", "Math", "-Value.", UNARY_ANY, ANY_OUT, &[]),
    node("One Minus", "Math", "1 - Value (inverts a 0..1 mask).", UNARY_ANY, ANY_OUT, &[]),
    node("Sqrt", "Math", "Square root (negative values give 0).", UNARY_ANY, ANY_OUT, &[]),
    node("Exp", "Math", "e raised to Value.", UNARY_ANY, ANY_OUT, &[]),
    node("Sin", "Math", "Sine of Value (radians).", UNARY_ANY, ANY_OUT, &[]),
    node("Cos", "Math", "Cosine of Value (radians).", UNARY_ANY, ANY_OUT, &[]),
    node("Floor", "Math", "Rounds down.", UNARY_ANY, ANY_OUT, &[]),
    node("Fract", "Math", "Value - Floor(Value).", UNARY_ANY, ANY_OUT, &[]),
    node("Round", "Math", "Rounds to the nearest whole number.", UNARY_ANY, ANY_OUT, &[]),
    node("Sign", "Math", "-1, 0 or 1.", UNARY_ANY, ANY_OUT, &[]),
    node("Clamp", "Math", "Keeps Value between Min and Max.", &[any("Value", 0.0), any("Min", 0.0), any("Max", 1.0)], ANY_OUT, &[]),
    node("Saturate", "Math", "Clamps to 0..1.", UNARY_ANY, ANY_OUT, &[]),
    node("Lerp", "Math", "Blends from A (T = 0) to B (T = 1).", &[any("A", 0.0), any("B", 1.0), any("T", 0.5)], ANY_OUT, &[]),
    node("Smoothstep", "Math", "0 below Edge0, 1 above Edge1, a smooth S-curve between.", &[num("Edge0", 0.0, -BIG, BIG), num("Edge1", 1.0, -BIG, BIG), num("Value", 0.5, -BIG, BIG)], RESULT_OUT, &[]),
    node("Remap", "Math", "Maps Value from [InMin, InMax] to [OutMin, OutMax]; Clamp keeps the result inside.", &[num("Value", 0.0, -BIG, BIG), num("InMin", -1.0, -BIG, BIG), num("InMax", 1.0, -BIG, BIG), num("OutMin", 0.0, -BIG, BIG), num("OutMax", 1.0, -BIG, BIG)], RESULT_OUT, &[toggle("Clamp", true)]),
    node("Step", "Math", "1 when Value ≥ Edge, else 0.", &[num("Edge", 0.0, -BIG, BIG), num("Value", 0.0, -BIG, BIG)], RESULT_OUT, &[]),
    node("Select", "Math", "If: A when Condition > 0.5, otherwise B.", &[num("Condition", 1.0, -BIG, BIG), any("A", 1.0), any("B", 0.0)], ANY_OUT, &[]),
    node("Compare", "Math", "1 when A compares true against B (Equal uses Tolerance), else 0.", &[num("A", 0.0, -BIG, BIG), num("B", 0.0, -BIG, BIG), num("Tolerance", 0.001, 0.0, BIG)], RESULT_OUT, &[choice("Operation", COMPARISONS)]),
    node("Terrace", "Math", "Steps Value into flat terraces Step apart; Sharpness 0 is smooth, 1 is hard steps.", &[num("Value", 0.0, -BIG, BIG), num("Step", 8.0, 0.001, BIG), num("Sharpness", 0.8, 0.0, 1.0), num("Offset", 0.0, -BIG, BIG)], RESULT_OUT, &[]),
    node("Quantize", "Math", "Rounds Value down to a multiple of Step.", &[num("Value", 0.0, -BIG, BIG), num("Step", 1.0, 0.001, BIG)], RESULT_OUT, &[]),
    node("Smooth Min", "Math", "Polynomial smooth minimum: blends A and B over Smoothness (a soft union).", &[num("A", 0.0, -BIG, BIG), num("B", 0.0, -BIG, BIG), num("Smoothness", 4.0, 0.0, BIG)], RESULT_OUT, &[]),
    node("Smooth Max", "Math", "Smooth maximum of A and B (a soft intersection).", &[num("A", 0.0, -BIG, BIG), num("B", 0.0, -BIG, BIG), num("Smoothness", 4.0, 0.0, BIG)], RESULT_OUT, &[]),
    node("Split Vector", "Vector", "Splits a vector into X, Y and Z.", &[vector("Vector", [0.0, 0.0, 0.0])], &[out("X", PinType::Number), out("Y", PinType::Number), out("Z", PinType::Number)], &[]),
    node("Combine Vector", "Vector", "Builds a vector from X, Y and Z.", &[num("X", 0.0, -BIG, BIG), num("Y", 0.0, -BIG, BIG), num("Z", 0.0, -BIG, BIG)], &[out("Vector", PinType::Vector)], &[]),
    node("Combine Color", "Vector", "Builds a colour from R, G, B (0..1).", &[num("R", 1.0, 0.0, 1.0), num("G", 1.0, 0.0, 1.0), num("B", 1.0, 0.0, 1.0)], &[out("Color", PinType::Color)], &[]),
    node("Length", "Vector", "The length of a vector.", &[vector("Vector", [0.0, 0.0, 0.0])], RESULT_OUT, &[]),
    node("Distance", "Vector", "The distance between A and B.", &[vector("A", [0.0, 0.0, 0.0]), vector("B", [0.0, 0.0, 0.0])], RESULT_OUT, &[]),
    node("Dot", "Vector", "The dot product of A and B.", &[vector("A", [0.0, 1.0, 0.0]), vector("B", [0.0, 1.0, 0.0])], RESULT_OUT, &[]),
    node("Cross", "Vector", "The cross product of A and B.", &[vector("A", [1.0, 0.0, 0.0]), vector("B", [0.0, 1.0, 0.0])], &[out("Vector", PinType::Vector)], &[]),
    node("Normalize", "Vector", "The vector scaled to length 1.", &[vector("Vector", [0.0, 1.0, 0.0])], &[out("Vector", PinType::Vector)], &[]),
    node("Heightfield", "Shapes", "Turns a 2D Height (studs) into solid ground: everything below Height is solid.", &[num("Height", 0.0, -BIG, BIG), position()], SHAPE_OUT, &[]),
    node("Plane", "Shapes", "Solid below a plane through Height along Normal.", &[position(), num("Height", 0.0, -BIG, BIG), vector("Normal", [0.0, 1.0, 0.0])], SHAPE_OUT, &[]),
    node("Sphere", "Shapes", "A ball of Radius around Center.", &[position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 16.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Box", "Shapes", "A box of Size around Center with rounded edges.", &[position(), vector("Center", [0.0, 0.0, 0.0]), vector("Size", [32.0, 32.0, 32.0]), num("Rounding", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Cylinder", "Shapes", "An upright cylinder of Radius and Height centred on Center.", &[position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 16.0, 0.0, BIG), num("Height", 32.0, 0.0, BIG), num("Rounding", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Capsule", "Shapes", "A tube of Radius from A to B with round ends.", &[position(), vector("A", [0.0, 0.0, 0.0]), vector("B", [0.0, 32.0, 0.0]), num("Radius", 8.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Torus", "Shapes", "A flat ring: Radius from Center to the tube's middle, Thickness the tube radius.", &[position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 24.0, 0.0, BIG), num("Thickness", 6.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Cone", "Shapes", "An upright cone standing on Center with base Radius and Height.", &[position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 24.0, 0.0, BIG), num("Height", 40.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node(
        "Arch",
        "Shapes",
        "A natural arch: an elliptical span of Span studs between its feet, Height tall, with a Thickness × Depth cross-section, turned by Yaw degrees.",
        &[position(), vector("Center", [0.0, 0.0, 0.0]), num("Span", 48.0, 0.0, BIG), num("Height", 28.0, 0.0, BIG), num("Thickness", 7.0, 0.1, BIG), num("Depth", 10.0, 0.1, BIG), num("Yaw", 0.0, -BIG, BIG)],
        SHAPE_OUT,
        &[],
    ),
    node(
        "Cave Tunnels",
        "Shapes",
        "Winding worm tunnels where two 3D noises cross zero. Negative inside the tunnels: Smooth Subtract it from the ground. Scale sets the spacing, Radius the tunnel radius.",
        &[position(), num("Scale", 96.0, 1.0, BIG), num("Radius", 4.0, 0.0, BIG), uni("Octaves", 2.0, 1.0, 6.0), SEED],
        SHAPE_OUT,
        &[],
    ),
    node(
        "Caverns",
        "Shapes",
        "Large 3D noise chambers: negative where the noise is above Threshold. Subtract from the ground for open caverns.",
        &[position(), num("Scale", 80.0, 1.0, BIG), num("Threshold", 0.35, -1.0, 1.0), uni("Octaves", 3.0, 1.0, 8.0), SEED],
        SHAPE_OUT,
        &[],
    ),
    node(
        "Overhangs",
        "Shapes",
        "Pushes a shape around with 3D noise so cliffs lean out into overhangs and arches. Band limits it to heights between Bottom and Top.",
        &[num("Shape", 0.0, -BIG, BIG), position(), num("Amplitude", 8.0, -BIG, BIG), num("Scale", 24.0, 0.01, BIG), num("Bottom", -BIG, -BIG, BIG), num("Top", BIG, -BIG, BIG), SEED],
        SHAPE_OUT,
        &[],
    ),
    node("Union", "Shapes", "Combines two shapes (Smoothness blends the seam).", &[num("A", 1000.0, -BIG, BIG), num("B", 1000.0, -BIG, BIG), num("Smoothness", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Subtract Shape", "Shapes", "Carves B out of A (Smoothness rounds the cut).", &[num("A", 1000.0, -BIG, BIG), num("B", 1000.0, -BIG, BIG), num("Smoothness", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Intersect", "Shapes", "Keeps only where A and B overlap (Smoothness rounds it).", &[num("A", 1000.0, -BIG, BIG), num("B", 1000.0, -BIG, BIG), num("Smoothness", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Shell", "Shapes", "Hollows a shape into a crust Thickness studs thick.", &[num("Shape", 0.0, -BIG, BIG), num("Thickness", 2.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Translate", "Transform", "Moves Shape by Offset (Shape is evaluated at Position - Offset).", &[SHAPE_TRANSFORM, vector("Offset", [0.0, 0.0, 0.0])], SHAPE_OUT, &[]),
    node("Rotate", "Transform", "Rotates Shape by Angles (degrees, Y then X then Z) about Pivot.", &[SHAPE_TRANSFORM, vector("Angles", [0.0, 0.0, 0.0]), vector("Pivot", [0.0, 0.0, 0.0])], SHAPE_OUT, &[]),
    node("Scale", "Transform", "Scales Shape by Factor about Pivot (distances scale too).", &[SHAPE_TRANSFORM, num("Factor", 1.0, 0.001, BIG), vector("Pivot", [0.0, 0.0, 0.0])], SHAPE_OUT, &[]),
    node("Twist", "Transform", "Twists Shape around the vertical axis through Pivot by Rate degrees per stud of height.", &[SHAPE_TRANSFORM, num("Rate", 2.0, -BIG, BIG), vector("Pivot", [0.0, 0.0, 0.0])], SHAPE_OUT, &[]),
    node("Bend", "Transform", "Bends Shape along X by Rate degrees per stud, around Pivot.", &[SHAPE_TRANSFORM, num("Rate", 1.0, -BIG, BIG), vector("Pivot", [0.0, 0.0, 0.0])], SHAPE_OUT, &[]),
    node("Repeat", "Transform", "Repeats Shape every Spacing studs on each axis (0 = no repeat). Limit > 0 stops after that many copies each way.", &[SHAPE_TRANSFORM, vector("Spacing", [64.0, 0.0, 64.0]), num("Limit", 0.0, 0.0, BIG)], SHAPE_OUT, &[]),
    node("Mirror", "Transform", "Mirrors Shape across the plane through Pivot facing Axis.", &[SHAPE_TRANSFORM, vector("Pivot", [0.0, 0.0, 0.0])], SHAPE_OUT, &[choice("Axis", AXES)]),
    node("Warp", "Transform", "Evaluates Shape at a noise-warped position: Strength studs of fractal noise at Scale.", &[SHAPE_TRANSFORM, num("Strength", 8.0, -BIG, BIG), num("Scale", 48.0, 0.01, BIG), uni("Octaves", 3.0, 1.0, 12.0), SEED], SHAPE_OUT, NOISE_FIELDS),
    node(
        "Mountain",
        "Landforms",
        "Adds a mountain to Height: Peak studs tall over Radius, Sharpness > 1 for pointier peaks, Roughness warps its outline.",
        &[num("Height", 0.0, -BIG, BIG), position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 160.0, 0.1, BIG), num("Peak", 90.0, -BIG, BIG), num("Sharpness", 1.6, 0.1, 8.0), num("Roughness", 0.3, 0.0, 1.0), SEED],
        HEIGHT_OUT,
        &[],
    ),
    node(
        "Ridge",
        "Landforms",
        "Adds a ridge line from A to B (X/Z) to Height, Peak tall and Width wide.",
        &[num("Height", 0.0, -BIG, BIG), position(), vector("A", [-100.0, 0.0, 0.0]), vector("B", [100.0, 0.0, 0.0]), num("Width", 48.0, 0.1, BIG), num("Peak", 50.0, -BIG, BIG), num("Sharpness", 1.4, 0.1, 8.0)],
        HEIGHT_OUT,
        &[],
    ),
    node(
        "Crater",
        "Landforms",
        "Punches a crater into Height: a bowl Depth deep inside Radius with a raised Rim of RimWidth (fraction of Radius).",
        &[num("Height", 0.0, -BIG, BIG), position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 48.0, 0.1, BIG), num("Depth", 24.0, -BIG, BIG), num("Rim", 8.0, -BIG, BIG), num("RimWidth", 0.35, 0.01, 4.0)],
        HEIGHT_OUT,
        &[],
    ),
    node(
        "Mesa",
        "Landforms",
        "Raises a flat-topped mesa of Radius whose top sits at Top studs; Steepness 1 is a sheer wall, Roughness frays the outline.",
        &[num("Height", 0.0, -BIG, BIG), position(), vector("Center", [0.0, 0.0, 0.0]), num("Radius", 64.0, 0.1, BIG), num("Top", 40.0, -BIG, BIG), num("Steepness", 0.85, 0.0, 1.0), num("Roughness", 0.25, 0.0, 1.0), SEED],
        HEIGHT_OUT,
        &[],
    ),
    node("Plateau", "Landforms", "Flattens everything above Level into a plateau; Smoothness rounds the edge.", &[num("Height", 0.0, -BIG, BIG), num("Level", 40.0, -BIG, BIG), num("Smoothness", 4.0, 0.0, BIG)], HEIGHT_OUT, &[]),
    node(
        "Cliffs",
        "Landforms",
        "Turns slopes into stepped cliffs Step studs high; Steepness sets how sheer the cliff faces are and Variation jitters each ledge with noise.",
        &[num("Height", 0.0, -BIG, BIG), position(), num("Step", 16.0, 0.1, BIG), num("Steepness", 0.85, 0.0, 1.0), num("Variation", 4.0, 0.0, BIG), SEED],
        HEIGHT_OUT,
        &[],
    ),
    node(
        "Canyon",
        "Landforms",
        "Carves a winding canyon Depth deep and Width wide along the zero line of Path (default: built-in noise at Scale). Steepness shapes the walls.",
        &[num("Height", 0.0, -BIG, BIG), position(), num("Path", f32::NAN, -BIG, BIG), num("Scale", 300.0, 1.0, BIG), num("Width", 32.0, 0.1, BIG), num("Depth", 40.0, -BIG, BIG), num("Steepness", 0.7, 0.0, 1.0), SEED],
        &[out("Height", PinType::Number), out("Mask", PinType::Number)],
        &[],
    ),
    node(
        "Thermal Erosion",
        "Erosion",
        "Slope-based erosion on a 2D Height: material slides down slopes steeper than Talus degrees, softening cliffs into scree. Works on CellSize-stud tiles.",
        &[num("Height", 0.0, -BIG, BIG), uni("Iterations", 20.0, 1.0, 64.0), uni("Talus", 35.0, 0.0, 89.0), uni("Strength", 0.5, 0.0, 1.0), uni("CellSize", 2.0, 0.5, 32.0)],
        HEIGHT_OUT,
        &[],
    ),
    node(
        "Hydraulic Erosion",
        "Erosion",
        "Rain-driven erosion on a 2D Height: water flows downhill, carving valleys and dropping sediment. Flow is where water gathered (0..1, good for river masks), Deposit where sediment settled.",
        &[
            num("Height", 0.0, -BIG, BIG),
            uni("Iterations", 40.0, 1.0, 96.0),
            uni("Rain", 0.02, 0.0, 1.0),
            uni("Erosion", 0.3, 0.0, 1.0),
            uni("Deposition", 0.3, 0.0, 1.0),
            uni("Evaporation", 0.04, 0.0, 1.0),
            uni("Strength", 1.0, 0.0, 8.0),
            uni("CellSize", 2.0, 0.5, 32.0),
        ],
        &[out("Height", PinType::Number), out("Flow", PinType::Number), out("Deposit", PinType::Number)],
        &[],
    ),
    node("Blur Height", "Erosion", "Smooths a 2D Height over Radius studs.", &[num("Height", 0.0, -BIG, BIG), uni("Radius", 8.0, 0.0, 128.0), uni("CellSize", 2.0, 0.5, 32.0)], HEIGHT_OUT, &[]),
    node("Terrace Height", "Erosion", "Cuts Height into terraces Step studs apart, like farmed hillsides.", &[num("Height", 0.0, -BIG, BIG), num("Step", 6.0, 0.01, BIG), num("Sharpness", 0.85, 0.0, 1.0), num("Offset", 0.0, -BIG, BIG)], HEIGHT_OUT, &[]),
    node(
        "Beach",
        "Erosion",
        "Flattens Height within Width studs of WaterLevel into gentle beaches. Mask is 1 on the beach band (use it for sand).",
        &[num("Height", 0.0, -BIG, BIG), num("WaterLevel", 0.0, -BIG, BIG), num("Width", 4.0, 0.0, BIG), num("Flatness", 0.8, 0.0, 1.0)],
        &[out("Height", PinType::Number), out("Mask", PinType::Number)],
        &[],
    ),
    node("Displace", "Erosion", "Adds Amplitude × fractal noise to Value (heights or shapes).", &[num("Value", 0.0, -BIG, BIG), position(), num("Amplitude", 6.0, -BIG, BIG), num("Scale", 32.0, 0.01, BIG), uni("Octaves", 3.0, 1.0, 12.0), SEED], RESULT_OUT, NOISE_FIELDS),
    node("Height Clamp", "Erosion", "Keeps Height between Min and Max with Softness studs of rounding.", &[num("Height", 0.0, -BIG, BIG), num("Min", -32.0, -BIG, BIG), num("Max", 96.0, -BIG, BIG), num("Softness", 4.0, 0.0, BIG)], HEIGHT_OUT, &[]),
    node("Height Mask", "Masks", "1 between Min and Max, fading over Falloff studs. Value defaults to the point's height.", &[height_y("Value"), num("Min", 0.0, -BIG, BIG), num("Max", 32.0, -BIG, BIG), num("Falloff", 4.0, 0.0, BIG)], MASK_OUT, &[]),
    node(
        "Slope",
        "Masks",
        "The steepness of Shape (a density) in degrees from flat, its surface Normal, and a Mask that is 1 between MinAngle and MaxAngle.",
        &[num("Shape", 0.0, -BIG, BIG), num("MinAngle", 0.0, 0.0, 180.0), num("MaxAngle", 35.0, 0.0, 180.0), num("Falloff", 5.0, 0.0, 90.0)],
        &[out("Slope", PinType::Number), out("Mask", PinType::Number), out("Normal", PinType::Vector)],
        &[],
    ),
    node(
        "Curvature",
        "Masks",
        "How cupped Value is around the point over Radius studs (wire a 2D Height). Cavity is 1 in hollows and valleys, Peaks on ridges and tops.",
        &[num("Value", 0.0, -BIG, BIG), num("Radius", 4.0, 0.1, BIG), num("Strength", 1.0, 0.0, BIG)],
        &[out("Curvature", PinType::Number), out("Cavity", PinType::Number), out("Peaks", PinType::Number)],
        &[],
    ),
    node("Depth Below Surface", "Masks", "How far below the surface of Shape the point is, and a Mask for Min..Max studs deep.", &[num("Shape", 0.0, -BIG, BIG), num("Min", 0.0, 0.0, BIG), num("Max", 4.0, 0.0, BIG), num("Falloff", 1.0, 0.0, BIG)], &[out("Depth", PinType::Number), out("Mask", PinType::Number)], &[]),
    node("Distance To Water", "Masks", "Height above WaterLevel of a 2D surface Height, and a Mask fading from 1 at the waterline to 0 Range studs above it.", &[num("Height", 0.0, -BIG, BIG), num("WaterLevel", 0.0, -BIG, BIG), num("Range", 8.0, 0.01, BIG)], &[out("Distance", PinType::Number), out("Mask", PinType::Number)], &[]),
    node("Noise Mask", "Masks", "Patches of 1 where fractal noise is above Threshold, with Falloff softness. Good for scattering flowers, rocks and biomes.", &[position(), num("Scale", 48.0, 0.01, BIG), num("Threshold", 0.0, -1.0, 1.0), num("Falloff", 0.15, 0.0, 2.0), uni("Octaves", 3.0, 1.0, 12.0), SEED], MASK_OUT, NOISE_FIELDS),
    node("Biome Mask", "Masks", "Weight of Biome from Voronoi Regions outputs, blended across borders within Blend studs.", &[num("Index", 0.0, -BIG, BIG), num("Neighbor", 0.0, -BIG, BIG), num("Edge", BIG, 0.0, BIG), num("Biome", 0.0, 0.0, 64.0), num("Blend", 24.0, 0.0, BIG)], MASK_OUT, &[]),
    node("Combine Masks", "Masks", "Combines masks A and B (Multiply, Min, Max, Add, Subtract, Screen, Difference), clamped to 0..1.", &[num("A", 1.0, -BIG, BIG), num("B", 1.0, -BIG, BIG)], MASK_OUT, &[choice("Mode", MASK_MODES)]),
    node("Invert Mask", "Masks", "1 - Mask.", &[num("Mask", 0.0, -BIG, BIG)], MASK_OUT, &[]),
    node("Material Mask", "Masks", "1 where Material is the same material as Match, else 0.", &[typed("Material", PinType::Material), typed("Match", PinType::Material)], MASK_OUT, &[]),
    node(
        "Material",
        "Materials",
        "A terrain material. Name a Material instance (searched under the generator, VoxelService, then the game) or leave it empty and use Color, Roughness, Metalness and an optional ColorMap image.",
        &[ucolor("Color", [0.42, 0.40, 0.36]), uni("Roughness", 0.9, 0.0, 1.0), uni("Metalness", 0.0, 0.0, 1.0), uni("Repeat", 1.0, 0.01, 1000.0)],
        MATERIAL_OUT,
        &[text("Name", ""), FieldSpec { name: "ColorMap", kind: FieldKind::Image }, toggle("CanCollide", true)],
    ),
    node("Material Layer", "Materials", "Layer where Mask is above Threshold, otherwise Base. Blend dithers the border with noise of that many studs.", &[typed("Base", PinType::Material), typed("Layer", PinType::Material), num("Mask", 0.0, -BIG, BIG), num("Threshold", 0.5, -BIG, BIG), num("Blend", 0.0, 0.0, BIG), SEED], MATERIAL_OUT, &[]),
    node(
        "Layer Rules",
        "Materials",
        "VoxelGraph:Layer's rules as a node: Layer where Height is between MinHeight and MaxHeight, the slope of Shape is between MinSlope and MaxSlope and the point is within Depth of the surface (0 = any). Blend jitters the edges.",
        &[
            typed("Base", PinType::Material),
            typed("Layer", PinType::Material),
            num("Shape", 0.0, -BIG, BIG),
            height_y("Height"),
            num("MinHeight", -BIG, -BIG, BIG),
            num("MaxHeight", BIG, -BIG, BIG),
            num("MinSlope", 0.0, 0.0, 180.0),
            num("MaxSlope", 180.0, 0.0, 180.0),
            num("Depth", 0.0, 0.0, BIG),
            num("Blend", 0.0, 0.0, BIG),
            SEED,
        ],
        MATERIAL_OUT,
        &[],
    ),
    node(
        "Biome Blend",
        "Materials",
        "Picks the material with the largest weight (WeightA..D), dithering transitions over Blend studs so biomes interleave.",
        &[
            typed("A", PinType::Material),
            num("WeightA", 1.0, -BIG, BIG),
            typed("B", PinType::Material),
            num("WeightB", 0.0, -BIG, BIG),
            typed("C", PinType::Material),
            num("WeightC", 0.0, -BIG, BIG),
            typed("D", PinType::Material),
            num("WeightD", 0.0, -BIG, BIG),
            num("Blend", 4.0, 0.0, BIG),
            SEED,
        ],
        MATERIAL_OUT,
        &[],
    ),
    node(
        "Material By Noise",
        "Materials",
        "Splits Value (-1..1, e.g. noise) into Count equal bands and picks A, B, C or D; Blend dithers between bands.",
        &[num("Value", 0.0, -BIG, BIG), typed("A", PinType::Material), typed("B", PinType::Material), typed("C", PinType::Material), typed("D", PinType::Material), num("Blend", 0.1, 0.0, 2.0), SEED],
        MATERIAL_OUT,
        &[choice("Count", COUNTS)],
    ),
    node("Select Material", "Materials", "A when Condition > 0.5, otherwise B.", &[num("Condition", 1.0, -BIG, BIG), typed("A", PinType::Material), typed("B", PinType::Material)], MATERIAL_OUT, &[]),
    node(
        "Wave Layer",
        "Water",
        "One WaveModifier's worth of Gerstner waves: Amplitude studs high, Wavelength studs long, Speed studs/s along Direction, Choppiness 0..1 sharpens crests, Detail 1..8 adds smaller trains, Phase shifts the pattern.",
        &[
            uni("Amplitude", 0.5, 0.0, 100.0),
            uni("Wavelength", 12.0, 0.1, 10000.0),
            uni("Speed", 4.0, -1000.0, 1000.0),
            uvector("Direction", [1.0, 0.0, 0.0]),
            uni("Choppiness", 0.6, 0.0, 1.0),
            uni("Detail", 8.0, 1.0, 8.0),
            uni("Phase", 0.0, -BIG, BIG),
        ],
        &[out("Waves", PinType::Waves)],
        &[],
    ),
    node("Combine Waves", "Water", "Stacks up to four wave layers (16 wave trains in total; Detail counts trains).", &[typed("A", PinType::Waves), typed("B", PinType::Waves), typed("C", PinType::Waves), typed("D", PinType::Waves)], &[out("Waves", PinType::Waves)], &[]),
    node(
        "Water Look",
        "Water",
        "How water renders: ShallowColor fades to DeepColor over Clarity studs of depth; Whitecaps, ShoreFoam, Ripples and Scatter scale those effects (1 = default); Reflectance is the Fresnel base; FoamColor tints foam.",
        &[
            ucolor("ShallowColor", [0.22, 0.62, 0.62]),
            ucolor("DeepColor", [0.03, 0.12, 0.2]),
            uni("Clarity", 10.0, 0.0, 1000.0),
            uni("Whitecaps", 1.0, 0.0, 4.0),
            uni("ShoreFoam", 1.0, 0.0, 4.0),
            uni("Ripples", 1.0, 0.0, 4.0),
            uni("Scatter", 1.0, 0.0, 4.0),
            uni("Reflectance", 0.36, 0.0, 1.0),
            ucolor("FoamColor", [0.9, 0.94, 0.96]),
        ],
        &[out("Look", PinType::Look)],
        &[],
    ),
    node(
        "Ocean",
        "Water",
        "Sea water up to Level wherever the terrain is lower (and Mask > 0.5). Level also comes out for beaches.",
        &[uni("Level", 0.0, -BIG, BIG), num("Mask", 1.0, -BIG, BIG), WATER_COLOR, WATER_ROUGHNESS, typed("Waves", PinType::Waves), typed("Look", PinType::Look)],
        &[out("Water", PinType::Water), out("Level", PinType::Number)],
        &[MATERIAL_FIELD],
    ),
    node(
        "Lake",
        "Water",
        "Fills basins of a 2D Height with still water up to their rim, never above MaxLevel and only where at least MinDepth deep. Depth and Mask describe the lake bed per column.",
        &[num("Height", 0.0, -BIG, BIG), uni("MaxLevel", 24.0, -BIG, BIG), uni("MinDepth", 0.5, 0.0, BIG), uni("CellSize", 2.0, 0.5, 32.0), WATER_COLOR, WATER_ROUGHNESS, typed("Waves", PinType::Waves), typed("Look", PinType::Look)],
        &[out("Water", PinType::Water), out("Depth", PinType::Number), out("Mask", PinType::Number)],
        &[MATERIAL_FIELD],
    ),
    node(
        "River",
        "Water",
        "Carves a river along the zero line of Path (default: built-in noise at Scale) into a 2D Height: Width wide, Depth deep with Bank-wide sloped banks, filled WaterDepth studs. Smoothing levels the water surface; Flow points downstream.",
        &[
            num("Height", 0.0, -BIG, BIG),
            num("Path", f32::NAN, -BIG, BIG),
            uni("Scale", 400.0, 1.0, BIG),
            uni("Width", 12.0, 0.5, BIG),
            uni("Depth", 6.0, 0.0, BIG),
            uni("Bank", 10.0, 0.0, BIG),
            uni("WaterDepth", 4.0, 0.0, BIG),
            uni("Smoothing", 24.0, 0.0, 128.0),
            WATER_COLOR,
            WATER_ROUGHNESS,
            typed("Waves", PinType::Waves),
            typed("Look", PinType::Look),
            SEED,
        ],
        &[out("Height", PinType::Number), out("Water", PinType::Water), out("Mask", PinType::Number), out("Flow", PinType::Vector)],
        &[MATERIAL_FIELD],
    ),
    node(
        "Waterfall",
        "Water",
        "A falling sheet of water: starts at Top, drops Drop studs, Width wide and Thickness thick, facing Yaw degrees, curving outwards by Curve studs.",
        &[uvector("Top", [0.0, 30.0, 0.0]), uni("Drop", 30.0, 0.0, BIG), uni("Width", 12.0, 0.1, BIG), uni("Thickness", 2.0, 0.1, BIG), uni("Yaw", 0.0, -BIG, BIG), uni("Curve", 4.0, 0.0, BIG), WATER_COLOR, WATER_ROUGHNESS, typed("Waves", PinType::Waves), typed("Look", PinType::Look)],
        WATER_OUT,
        &[MATERIAL_FIELD],
    ),
    node("Water Volume", "Water", "Fills any Shape with water (pools, ponds, aquariums).", &[num("Shape", 1000.0, -BIG, BIG), WATER_COLOR, WATER_ROUGHNESS, typed("Waves", PinType::Waves), typed("Look", PinType::Look)], WATER_OUT, &[MATERIAL_FIELD]),
    node("Combine Water", "Water", "Merges two water outputs (the deeper one wins where both are).", &[typed("A", PinType::Water), typed("B", PinType::Water)], WATER_OUT, &[]),
    node(
        "Grass",
        "Grass",
        "A grass type (all BladeModifier settings). Mask (0..1) is where it grows, HeightScale and Tint vary it per point; everything else is the same for the whole layer.",
        &[
            num("Mask", 1.0, -BIG, BIG),
            num("HeightScale", 1.0, 0.0, 16.0),
            color("Tint", [1.0, 1.0, 1.0]),
            uni("Density", 6.0, 0.0, 64.0),
            uni("Height", 1.2, 0.01, 100.0),
            uni("HeightVariation", 0.4, 0.0, 1.0),
            uni("Width", 0.09, 0.005, 10.0),
            uni("MaxSlope", 45.0, 0.0, 180.0),
            ucolor("Color", [0.22, 0.45, 0.12]),
            ucolor("TipColor", [0.55, 0.75, 0.3]),
            uni("ColorVariation", 0.25, 0.0, 1.0),
            uni("Stiffness", 0.5, 0.0, 1.0),
            uni("LodDistance", 60.0, 1.0, 100000.0),
            uni("DrawDistance", 180.0, 1.0, 100000.0),
            uni("Seed", 1.0, -16_777_215.0, 16_777_215.0),
        ],
        &[out("Grass", PinType::Grass)],
        &[choice("Style", BLADE_STYLES), toggle("AffectedByWind", true), toggle("BendAroundParts", true), text("Material", "")],
    ),
    node("Combine Grass", "Grass", "Groups up to four grass layers into one Grass pin (8 layers per terrain at most).", &[typed("A", PinType::Grass), typed("B", PinType::Grass), typed("C", PinType::Grass), typed("D", PinType::Grass)], &[out("Grass", PinType::Grass)], &[]),
];

pub fn spec(name: &str) -> Option<&'static NodeSpec> {
    NODES.iter().find(|spec| spec.name == name)
}

pub fn categories() -> Vec<&'static str> {
    let mut categories: Vec<&'static str> = Vec::new();
    for spec in NODES {
        if !categories.contains(&spec.category) {
            categories.push(spec.category);
        }
    }
    categories
}

pub fn is_noise(name: &str) -> bool {
    spec(name).is_some_and(|spec| spec.inputs.iter().any(|input| input.name == "Seed"))
}
