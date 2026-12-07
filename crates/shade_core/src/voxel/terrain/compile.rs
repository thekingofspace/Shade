use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::eval::{PlanInstance, Space, kernel};
use super::graph::{NodeValue, TerrainGraph};
use super::noise::{FractalKind, NoiseKind};
use super::nodes::{FieldKind, NodeSpec, PinDefault, PinType, spec};
use super::plan::*;
use crate::enums::BladeStyle;

pub const MAX_GRASS_LAYERS: usize = 8;
const GRADIENT_STEP: f32 = 0.5;

static PLAN_IDS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq)]
pub struct CompileError {
    pub node: Option<u32>,
    pub message: String,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

type Result<T> = std::result::Result<T, CompileError>;

#[derive(Clone, Debug)]
enum Value {
    Number(Scalar),
    Vector([Scalar; 3]),
    Material(Scalar),
    Water(Scalar, Scalar),
    Waves(Vec<WaveDef>),
    Look(Option<LookDef>),
    Grass(Vec<usize>),
}

impl Value {
    fn component(&self, index: usize) -> Scalar {
        match self {
            Value::Number(scalar) | Value::Material(scalar) => *scalar,
            Value::Vector(values) => values[index.min(2)],
            _ => Scalar::Const(0.0),
        }
    }

    fn is_vector(&self) -> bool {
        matches!(self, Value::Vector(_))
    }

    fn kind(&self) -> &'static str {
        match self {
            Value::Number(_) => "Number",
            Value::Vector(_) => "Vector",
            Value::Material(_) => "Material",
            Value::Water(..) => "Water",
            Value::Waves(_) => "Waves",
            Value::Look(_) => "Water Look",
            Value::Grass(_) => "Grass",
        }
    }
}

#[derive(Clone, Copy)]
struct Context {
    p: [Scalar; 3],
}

struct Lowering<'g> {
    graph: &'g TerrainGraph,
    specs: Vec<&'static NodeSpec>,
    incoming: HashMap<(usize, usize), (usize, usize)>,
    insts: Vec<Inst>,
    domains: Vec<Domain>,
    cse: HashMap<(Op, Vec<(u8, u32)>), u32>,
    memo: HashMap<(usize, u32), Vec<Value>>,
    contexts: Vec<Context>,
    context_ids: HashMap<[(u8, u32); 3], u32>,
    folder: PlanInstance,
    material_nodes: HashMap<usize, usize>,
    water_nodes: HashMap<usize, usize>,
    grass_nodes: HashMap<usize, usize>,
    region_nodes: HashMap<(usize, u8), usize>,
    materials: Vec<MaterialDef>,
    water_bodies: Vec<WaterDef>,
    grass: Vec<GrassDef>,
    parameters: Vec<ParameterDef>,
    parameter_nodes: Vec<(String, ParamKind)>,
    curves: Vec<CurveDef>,
    images: Vec<ImageDef>,
    regions: Vec<RegionDef>,
    warnings: Vec<String>,
}

fn node_error(graph: &TerrainGraph, position: usize, message: impl Into<String>) -> CompileError {
    let node = &graph.nodes[position];
    CompileError { node: Some(node.id), message: format!("{} (#{}): {}", node.kind, node.id, message.into()) }
}

fn number_value(value: &NodeValue) -> Option<f32> {
    match value {
        NodeValue::Number(number) => Some(*number),
        NodeValue::Vector(values) => values.first().copied(),
        NodeValue::Text(text) => text.trim().parse().ok(),
    }
}

fn vector_value(value: &NodeValue) -> Option<[f32; 3]> {
    match value {
        NodeValue::Vector(values) if !values.is_empty() => Some([values[0], values.get(1).copied().unwrap_or(values[0]), values.get(2).copied().unwrap_or(values[0])]),
        NodeValue::Number(number) => Some([*number; 3]),
        _ => None,
    }
}

fn kind_salt(name: &str) -> f32 {
    (name.bytes().fold(0u32, |hash, byte| hash.wrapping_mul(31).wrapping_add(byte as u32)) & 0xffff) as f32
}

impl<'g> Lowering<'g> {
    fn new(graph: &'g TerrainGraph, specs: Vec<&'static NodeSpec>, incoming: HashMap<(usize, usize), (usize, usize)>) -> Self {
        let mut lowering = Self {
            graph,
            specs,
            incoming,
            insts: Vec::new(),
            domains: vec![Domain::Column, Domain::Voxel, Domain::Column],
            cse: HashMap::new(),
            memo: HashMap::new(),
            contexts: Vec::new(),
            context_ids: HashMap::new(),
            folder: PlanInstance::new(Arc::new(TerrainPlan::default()), 0, &[], Space::default(), |_| None),
            material_nodes: HashMap::new(),
            water_nodes: HashMap::new(),
            grass_nodes: HashMap::new(),
            region_nodes: HashMap::new(),
            materials: Vec::new(),
            water_bodies: Vec::new(),
            grass: Vec::new(),
            parameters: Vec::new(),
            parameter_nodes: Vec::new(),
            curves: Vec::new(),
            images: Vec::new(),
            regions: Vec::new(),
            warnings: Vec::new(),
        };
        lowering.context([Scalar::Reg(REG_X), Scalar::Reg(REG_Y), Scalar::Reg(REG_Z)]);
        lowering
    }

    fn context(&mut self, p: [Scalar; 3]) -> u32 {
        let key = p.map(Scalar::key);
        if let Some(id) = self.context_ids.get(&key) {
            return *id;
        }
        let id = self.contexts.len() as u32;
        self.contexts.push(Context { p });
        self.context_ids.insert(key, id);
        id
    }

    fn domain(&self, scalar: Scalar) -> Domain {
        match scalar {
            Scalar::Const(_) => Domain::Uniform,
            Scalar::Reg(reg) => self.domains[reg as usize],
        }
    }

    fn emit(&mut self, op: Op, args: Vec<Scalar>) -> Scalar {
        if op.foldable() && args.iter().all(|arg| matches!(arg, Scalar::Const(_))) {
            let values: Vec<f32> = args.iter().map(|arg| if let Scalar::Const(value) = arg { *value } else { 0.0 }).collect();
            let slices: Vec<&[f32]> = values.iter().map(std::slice::from_ref).collect();
            let mut out = [0.0f32];
            kernel(op, &slices, &mut out, &self.folder);
            return Scalar::Const(out[0]);
        }
        let key = (op, args.iter().map(|arg| arg.key()).collect::<Vec<_>>());
        if let Some(reg) = self.cse.get(&key) {
            return Scalar::Reg(*reg);
        }
        let domain = match op {
            Op::Param(..) | Op::Seed => Domain::Uniform,
            _ => args.iter().map(|arg| self.domain(*arg)).max().unwrap_or(Domain::Uniform),
        };
        let out = self.domains.len() as u32;
        self.domains.push(domain);
        self.insts.push(Inst { op, args, out, domain });
        self.cse.insert(key, out);
        Scalar::Reg(out)
    }

    fn op1(&mut self, op: Op, a: Scalar) -> Scalar {
        self.emit(op, vec![a])
    }

    fn op2(&mut self, op: Op, a: Scalar, b: Scalar) -> Scalar {
        self.emit(op, vec![a, b])
    }

    fn op3(&mut self, op: Op, a: Scalar, b: Scalar, c: Scalar) -> Scalar {
        self.emit(op, vec![a, b, c])
    }

    fn add(&mut self, a: Scalar, b: Scalar) -> Scalar {
        match (a, b) {
            (Scalar::Const(x), other) | (other, Scalar::Const(x)) if x == 0.0 => other,
            _ => self.op2(Op::Add, a, b),
        }
    }

    fn producer(&self, scalar: Scalar) -> Option<(Op, Scalar, Scalar)> {
        let Scalar::Reg(reg) = scalar else {
            return None;
        };
        let index = (reg as usize).checked_sub(3)?;
        let inst = self.insts.get(index).filter(|inst| inst.out == reg && inst.args.len() == 2)?;
        Some((inst.op, inst.args[0], inst.args[1]))
    }

    fn sub(&mut self, a: Scalar, b: Scalar) -> Scalar {
        if b == Scalar::Const(0.0) {
            return a;
        }
        if a == b {
            return Self::c(0.0);
        }
        match (self.producer(a), self.producer(b)) {
            (Some((Op::Sub, a1, a2)), Some((Op::Sub, b1, b2))) if a1 == b1 => return self.sub(b2, a2),
            (Some((Op::Sub, a1, a2)), Some((Op::Sub, b1, b2))) if a2 == b2 => return self.sub(a1, b1),
            (Some((Op::Add, a1, a2)), _) if a1 == b => return a2,
            (Some((Op::Add, a1, a2)), _) if a2 == b => return a1,
            _ => {}
        }
        self.op2(Op::Sub, a, b)
    }

    fn mul(&mut self, a: Scalar, b: Scalar) -> Scalar {
        match (a, b) {
            (Scalar::Const(x), other) | (other, Scalar::Const(x)) if x == 1.0 => other,
            _ => self.op2(Op::Mul, a, b),
        }
    }

    fn div(&mut self, a: Scalar, b: Scalar) -> Scalar {
        if b == Scalar::Const(1.0) { a } else { self.op2(Op::Div, a, b) }
    }

    fn c(value: f32) -> Scalar {
        Scalar::Const(value)
    }

    fn error(&self, position: usize, message: impl Into<String>) -> CompileError {
        node_error(self.graph, position, message)
    }

    fn values(&self, position: usize) -> &'g std::collections::BTreeMap<String, NodeValue> {
        &self.graph.nodes[position].values
    }

    fn text(&self, position: usize, name: &str) -> String {
        let default = match self.specs[position].field(name).map(|field| field.kind) {
            Some(FieldKind::Text(default)) => default,
            Some(FieldKind::Choice(options)) => options[0],
            _ => "",
        };
        self.values(position).get(name).and_then(NodeValue::text).map(str::trim).filter(|text| !text.is_empty()).unwrap_or(default).to_string()
    }

    fn choice(&self, position: usize, name: &str) -> usize {
        let Some(FieldKind::Choice(options)) = self.specs[position].field(name).map(|field| field.kind) else {
            return 0;
        };
        let chosen = self.values(position).get(name).and_then(NodeValue::text).unwrap_or(options[0]);
        options.iter().position(|option| *option == chosen).unwrap_or(0)
    }

    fn toggle(&self, position: usize, name: &str) -> bool {
        let default = match self.specs[position].field(name).map(|field| field.kind) {
            Some(FieldKind::Toggle(default)) => default,
            _ => false,
        };
        self.values(position).get(name).and_then(number_value).map(|value| value > 0.5).unwrap_or(default)
    }

    fn dims3(&self, position: usize) -> bool {
        match self.specs[position].field("Dimensions").map(|field| field.kind) {
            Some(FieldKind::Choice(options)) => options.get(self.choice(position, "Dimensions")).is_some_and(|option| *option == "3D"),
            _ => true,
        }
    }

    fn connected(&self, position: usize, name: &str) -> bool {
        self.specs[position].input_index(name).is_some_and(|input| self.incoming.contains_key(&(position, input)))
    }

    fn input(&mut self, position: usize, name: &str, context: u32) -> Result<Value> {
        let spec = self.specs[position];
        let Some(index) = spec.input_index(name) else {
            return Err(self.error(position, format!("has no input {name}")));
        };
        let port = spec.inputs[index];
        let value = match self.incoming.get(&(position, index)).copied() {
            Some((from, output)) => {
                let value = self.lower_output(from, output, context)?;
                let converted = match (port.ty, &value) {
                    (PinType::Number, Value::Number(_)) => value,
                    (PinType::Number, Value::Vector(_)) => {
                        return Err(self.error(position, format!("{name} needs a Number but {} gives a Vector; use Split Vector or Length", self.graph.node_label(self.graph.nodes[from].id))));
                    }
                    (PinType::Vector | PinType::Color, Value::Number(scalar)) => Value::Vector([*scalar; 3]),
                    (PinType::Vector | PinType::Color | PinType::Any, Value::Vector(_)) | (PinType::Any, Value::Number(_)) => value,
                    (PinType::Material, Value::Material(_)) | (PinType::Water, Value::Water(..)) | (PinType::Waves, Value::Waves(_)) | (PinType::Look, Value::Look(_)) | (PinType::Grass, Value::Grass(_)) => value,
                    (expected, got) => return Err(self.error(position, format!("{name} needs {} but got {}", expected.name(), got.kind()))),
                };
                converted
            }
            None => {
                let stored = self.values(position).get(name);
                match port.default {
                    PinDefault::Position => Value::Vector(self.contexts[context as usize].p),
                    PinDefault::Y => Value::Number(self.contexts[context as usize].p[1]),
                    PinDefault::Number(default) => {
                        let value = stored.and_then(number_value).unwrap_or(default);
                        let value = if value.is_nan() { value } else { value.clamp(port.min.min(default), port.max.max(default)) };
                        Value::Number(Scalar::Const(value))
                    }
                    PinDefault::Vector(default) | PinDefault::Color(default) => Value::Vector(stored.and_then(vector_value).unwrap_or(default).map(Scalar::Const)),
                    PinDefault::None => match port.ty {
                        PinType::Material => Value::Material(Scalar::Const(NONE_ID)),
                        PinType::Water => Value::Water(Scalar::Const(FAR), Scalar::Const(NONE_ID)),
                        PinType::Waves => Value::Waves(Vec::new()),
                        PinType::Look => Value::Look(None),
                        PinType::Grass => Value::Grass(Vec::new()),
                        _ => Value::Number(Scalar::Const(0.0)),
                    },
                }
            }
        };
        if port.uniform {
            let varying = match &value {
                Value::Number(scalar) => self.domain(*scalar) != Domain::Uniform,
                Value::Vector(values) => values.iter().any(|scalar| self.domain(*scalar) != Domain::Uniform),
                _ => false,
            };
            if varying {
                return Err(self.error(position, format!("{name} must be the same everywhere (a value, Constant or Parameter), not a per-point value")));
            }
        }
        Ok(value)
    }

    fn number(&mut self, position: usize, name: &str, context: u32) -> Result<Scalar> {
        match self.input(position, name, context)? {
            Value::Number(scalar) => Ok(scalar),
            Value::Vector(_) => Err(self.error(position, format!("{name} needs a Number, not a Vector"))),
            other => Err(self.error(position, format!("{name} needs a Number, not {}", other.kind()))),
        }
    }

    fn vector(&mut self, position: usize, name: &str, context: u32) -> Result<[Scalar; 3]> {
        match self.input(position, name, context)? {
            Value::Vector(values) => Ok(values),
            Value::Number(scalar) => Ok([scalar; 3]),
            other => Err(self.error(position, format!("{name} needs a Vector, not {}", other.kind()))),
        }
    }

    fn material(&mut self, position: usize, name: &str, context: u32) -> Result<Scalar> {
        match self.input(position, name, context)? {
            Value::Material(scalar) => Ok(scalar),
            other => Err(self.error(position, format!("{name} needs a Material, not {}", other.kind()))),
        }
    }

    fn water(&mut self, position: usize, name: &str, context: u32) -> Result<(Scalar, Scalar)> {
        match self.input(position, name, context)? {
            Value::Water(sdf, body) => Ok((sdf, body)),
            other => Err(self.error(position, format!("{name} needs Water, not {}", other.kind()))),
        }
    }

    fn any(&mut self, position: usize, name: &str, context: u32) -> Result<Value> {
        match self.input(position, name, context)? {
            value @ (Value::Number(_) | Value::Vector(_)) => Ok(value),
            other => Err(self.error(position, format!("{name} needs a Number or Vector, not {}", other.kind()))),
        }
    }

    fn uniform(&mut self, position: usize, name: &str) -> Result<Scalar> {
        let scalar = self.number(position, name, 0)?;
        if self.domain(scalar) != Domain::Uniform {
            return Err(self.error(position, format!("{name} must be the same everywhere")));
        }
        Ok(scalar)
    }

    fn uniform_vector(&mut self, position: usize, name: &str) -> Result<[Scalar; 3]> {
        let values = self.vector(position, name, 0)?;
        if values.iter().any(|scalar| self.domain(*scalar) != Domain::Uniform) {
            return Err(self.error(position, format!("{name} must be the same everywhere")));
        }
        Ok(values)
    }

    fn noise_seed(&mut self, position: usize, context: u32) -> Result<Scalar> {
        let local = self.number(position, "Seed", context)?;
        let salt = kind_salt(self.specs[position].name);
        let global = self.emit(Op::Seed, Vec::new());
        let mixed = self.add(local, Self::c(salt));
        Ok(self.op2(Op::MixSeed, global, mixed))
    }

    fn with_position(&mut self, position: usize, context: u32) -> Result<[Scalar; 3]> {
        self.vector(position, "Position", context)
    }

    fn noise_at(&mut self, position: usize, context: u32, dims3: bool) -> Result<[Scalar; 3]> {
        let at = self.with_position(position, context)?;
        Ok(if dims3 { at } else { [at[0], Self::c(0.0), at[2]] })
    }

    fn offset_context(&mut self, context: u32, offset: [Scalar; 3]) -> u32 {
        let p = self.contexts[context as usize].p;
        let moved = [self.add(p[0], offset[0]), self.add(p[1], offset[1]), self.add(p[2], offset[2])];
        self.context(moved)
    }

    fn gradient(&mut self, position: usize, name: &str, context: u32) -> Result<[Scalar; 3]> {
        let e = Self::c(GRADIENT_STEP);
        let zero = Self::c(0.0);
        let center = self.number(position, name, context)?;
        let mut gradient = [zero; 3];
        for axis in 0..3 {
            let mut offset = [zero; 3];
            offset[axis] = e;
            let shifted = self.offset_context(context, offset);
            let value = self.number(position, name, shifted)?;
            let difference = self.sub(value, center);
            gradient[axis] = self.div(difference, e);
        }
        Ok(gradient)
    }

    fn rotate_pair(&mut self, a: Scalar, b: Scalar, angle: Scalar) -> (Scalar, Scalar) {
        let (sin, cos) = (self.op1(Op::Sin, angle), self.op1(Op::Cos, angle));
        let (a_cos, b_sin, a_sin, b_cos) = (self.mul(a, cos), self.mul(b, sin), self.mul(a, sin), self.mul(b, cos));
        (self.sub(a_cos, b_sin), self.add(a_sin, b_cos))
    }

    fn length3(&mut self, v: [Scalar; 3]) -> Scalar {
        let squares: Vec<Scalar> = v.iter().map(|value| self.mul(*value, *value)).collect();
        let sum = self.add(squares[0], squares[1]);
        let sum = self.add(sum, squares[2]);
        self.op1(Op::Sqrt, sum)
    }

    fn componentwise(&mut self, op: Op, values: Vec<Value>) -> Value {
        if values.iter().any(Value::is_vector) {
            Value::Vector([0, 1, 2].map(|component| {
                let args = values.iter().map(|value| value.component(component)).collect();
                self.emit(op, args)
            }))
        } else {
            Value::Number(self.emit(op, values.iter().map(|value| value.component(0)).collect()))
        }
    }

    fn lower_output(&mut self, position: usize, output: usize, context: u32) -> Result<Value> {
        if let Some(values) = self.memo.get(&(position, context)) {
            return Ok(values[output.min(values.len().saturating_sub(1))].clone());
        }
        let values = self.lower_node(position, context)?;
        self.memo.insert((position, context), values.clone());
        values.get(output).cloned().ok_or_else(|| self.error(position, "has no such output"))
    }

    fn parameter(&mut self, position: usize, kind: ParamKind, default: [f32; 3], default_material: Option<String>) -> Result<u32> {
        let name = self.text(position, "Name");
        if name.is_empty() {
            return Err(self.error(position, "needs a Name"));
        }
        if let Some(index) = self.parameter_nodes.iter().position(|(existing, _)| *existing == name) {
            if self.parameter_nodes[index].1 != kind {
                return Err(self.error(position, format!("parameter {name} is declared twice with different types")));
            }
            return Ok(index as u32);
        }
        self.parameter_nodes.push((name.clone(), kind));
        self.parameters.push(ParameterDef { name, kind, default, default_material });
        Ok((self.parameters.len() - 1) as u32)
    }

    fn material_def(&mut self, position: usize) -> Result<usize> {
        if let Some(index) = self.material_nodes.get(&position) {
            return Ok(*index);
        }
        let color = self.uniform_vector(position, "Color")?;
        let roughness = self.uniform(position, "Roughness")?;
        let metalness = self.uniform(position, "Metalness")?;
        let repeat = self.uniform(position, "Repeat")?;
        let definition = MaterialDef {
            node: self.graph.nodes[position].id,
            name: self.text(position, "Name"),
            color,
            roughness,
            metalness,
            repeat,
            color_map: self.values(position).get("ColorMap").and_then(NodeValue::text).map(|path| path.trim().replace('\\', "/")).unwrap_or_default(),
            can_collide: self.toggle(position, "CanCollide"),
        };
        self.materials.push(definition);
        let index = self.materials.len() - 1;
        self.material_nodes.insert(position, index);
        Ok(index)
    }

    fn waves(&mut self, position: usize) -> Result<Vec<WaveDef>> {
        match self.input(position, "Waves", 0)? {
            Value::Waves(waves) => Ok(waves),
            _ => Ok(Vec::new()),
        }
    }

    fn look(&mut self, position: usize) -> Result<Option<LookDef>> {
        match self.input(position, "Look", 0)? {
            Value::Look(look) => Ok(look),
            _ => Ok(None),
        }
    }

    fn water_body(&mut self, position: usize) -> Result<Scalar> {
        if let Some(index) = self.water_nodes.get(&position) {
            return Ok(Self::c(*index as f32));
        }
        let color = self.uniform_vector(position, "Color")?;
        let roughness = self.uniform(position, "Roughness")?;
        let waves = self.waves(position)?;
        let look = self.look(position)?;
        let trains: f32 = waves.iter().map(|wave| if let Scalar::Const(detail) = wave.detail { detail.round().clamp(1.0, 8.0) } else { 8.0 }).sum();
        if trains > crate::voxel::field::MAX_WAVE_TRAINS as f32 {
            self.warnings.push(format!("{}: more than {} wave trains; the extra ones are dropped", self.graph.node_label(self.graph.nodes[position].id), crate::voxel::field::MAX_WAVE_TRAINS));
        }
        self.water_bodies.push(WaterDef { node: self.graph.nodes[position].id, color, roughness, material: self.text(position, "Material"), waves, look });
        let index = self.water_bodies.len() - 1;
        self.water_nodes.insert(position, index);
        Ok(Self::c(index as f32))
    }

    fn region(&mut self, position: usize, kind: RegionKind, input: &str, params: &[&str], slot: u8) -> Result<usize> {
        if let Some(index) = self.region_nodes.get(&(position, slot)) {
            return Ok(*index);
        }
        let source = self.number(position, input, 0)?;
        if self.domain(source) == Domain::Voxel {
            return Err(self.error(position, format!("{input} must be a 2D height (it can't depend on Y or 3D noise)")));
        }
        let mut values = Vec::with_capacity(params.len());
        for name in params {
            values.push(self.uniform(position, name)?);
        }
        self.regions.push(RegionDef { node: self.graph.nodes[position].id, kind, input: source, program: Vec::new(), params: values });
        let index = self.regions.len() - 1;
        self.region_nodes.insert((position, slot), index);
        Ok(index)
    }

    fn region_with(&mut self, position: usize, kind: RegionKind, source: Scalar, params: Vec<Scalar>, slot: u8) -> Result<usize> {
        if let Some(index) = self.region_nodes.get(&(position, slot)) {
            return Ok(*index);
        }
        if self.domain(source) == Domain::Voxel {
            return Err(self.error(position, "Height must be a 2D height (it can't depend on Y or 3D noise)"));
        }
        self.regions.push(RegionDef { node: self.graph.nodes[position].id, kind, input: source, program: Vec::new(), params });
        let index = self.regions.len() - 1;
        self.region_nodes.insert((position, slot), index);
        Ok(index)
    }

    fn sample_region(&mut self, index: usize, channel: u8, context: u32) -> Scalar {
        let p = self.contexts[context as usize].p;
        self.emit(Op::Region(index as u32, channel), vec![p[0], p[2]])
    }

    fn path(&mut self, position: usize, context: u32) -> Result<Scalar> {
        if self.connected(position, "Path") {
            return self.number(position, "Path", context);
        }
        let p = self.contexts[context as usize].p;
        let scale = self.number(position, "Scale", 0)?;
        let seed = self.noise_seed(position, 0)?;
        Ok(self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, false), vec![p[0], Self::c(0.0), p[2], scale, seed, Self::c(3.0), Self::c(2.0), Self::c(0.5), Self::c(2.0)]))
    }

    fn path_distance(&mut self, position: usize, context: u32) -> Result<(Scalar, Scalar, Scalar)> {
        let e = Self::c(GRADIENT_STEP * 2.0);
        let zero = Self::c(0.0);
        let n = self.path(position, context)?;
        let x_context = self.offset_context(context, [e, zero, zero]);
        let nx = self.path(position, x_context)?;
        let z_context = self.offset_context(context, [zero, zero, e]);
        let nz = self.path(position, z_context)?;
        let distance = self.emit(Op::PathDistance, vec![n, nx, nz, e]);
        Ok((distance, self.sub(nx, n), self.sub(nz, n)))
    }

    fn shape_in(&mut self, position: usize, p: [Scalar; 3]) -> Result<Scalar> {
        let context = self.context(p);
        self.number(position, "Shape", context)
    }

    #[allow(clippy::too_many_lines)]
    fn lower_node(&mut self, position: usize, context: u32) -> Result<Vec<Value>> {
        let name = self.specs[position].name;
        let p = self.contexts[context as usize].p;
        use Value::{Material, Number, Vector};
        let values = match name {
            "Position" => vec![Vector(p), Number(p[0]), Number(p[1]), Number(p[2])],
            "Height" => vec![Number(p[1])],
            "Seed" => vec![Number(self.emit(Op::Seed, Vec::new()))],
            "Constant" => vec![Number(self.number(position, "Value", context)?)],
            "Constant Vector" => vec![Vector(self.vector(position, "Vector", context)?)],
            "Constant Color" => vec![Vector(self.vector(position, "Color", context)?)],
            "Parameter" | "Bool Parameter" => {
                let default = self.uniform(position, "Default")?;
                let constant = if let Scalar::Const(value) = default { value } else { f32::NAN };
                let kind = if name == "Parameter" { ParamKind::Number } else { ParamKind::Bool };
                let slot = self.parameter(position, kind, [constant, 0.0, 0.0], None)?;
                vec![Number(self.emit(Op::Param(slot, 0), vec![default]))]
            }
            "Vector Parameter" | "Color Parameter" => {
                let default = self.uniform_vector(position, "Default")?;
                let constant = default.map(|scalar| if let Scalar::Const(value) = scalar { value } else { f32::NAN });
                let kind = if name == "Vector Parameter" { ParamKind::Vector } else { ParamKind::Color };
                let slot = self.parameter(position, kind, constant, None)?;
                vec![Vector([0u8, 1, 2].map(|component| self.emit(Op::Param(slot, component), vec![default[component as usize]])))]
            }
            "Material Parameter" => {
                let default = self.material(position, "Default", 0)?;
                let Scalar::Const(index) = default else {
                    return Err(self.error(position, "Default must come straight from a Material node"));
                };
                let default_name = (index >= 0.0).then(|| self.materials.get(index as usize).map(|material| material.name.clone())).flatten();
                let slot = self.parameter(position, ParamKind::Material, [index, 0.0, 0.0], default_name)?;
                vec![Material(self.emit(Op::Param(slot, 0), vec![default]))]
            }
            "Curve" => {
                let points = match self.values(position).get("Curve") {
                    Some(NodeValue::Vector(values)) => values.clone(),
                    _ => vec![0.0, 0.0, 1.0, 1.0],
                };
                let mut curve = CurveDef::parse(&points);
                curve.smooth = self.toggle(position, "Smooth");
                let index = match self.curves.iter().position(|existing| *existing == curve) {
                    Some(index) => index,
                    None => {
                        self.curves.push(curve);
                        self.curves.len() - 1
                    }
                };
                let value = self.number(position, "Value", context)?;
                let low = self.number(position, "InMin", context)?;
                let high = self.number(position, "InMax", context)?;
                vec![Number(self.emit(Op::Curve(index as u32), vec![value, low, high]))]
            }
            "Heightmap" => {
                let path = self.values(position).get("Image").and_then(NodeValue::text).map(|path| path.trim().replace('\\', "/")).unwrap_or_default();
                if path.is_empty() {
                    self.warnings.push(format!("{} has no image", self.graph.node_label(self.graph.nodes[position].id)));
                }
                let image = ImageDef { path, repeat: self.choice(position, "Wrap") == 1, channel: self.choice(position, "Channel") as u8 };
                let index = match self.images.iter().position(|existing| *existing == image) {
                    Some(index) => index,
                    None => {
                        self.images.push(image);
                        self.images.len() - 1
                    }
                };
                let at = self.with_position(position, context)?;
                let scale = self.number(position, "Scale", context)?;
                let offset = self.vector(position, "Offset", context)?;
                let height = self.number(position, "Height", context)?;
                let base = self.number(position, "Base", context)?;
                let args = vec![at[0], at[2], scale, offset[0], offset[2], height, base];
                vec![Number(self.emit(Op::Image(index as u32, 0), args.clone())), Number(self.emit(Op::Image(index as u32, 1), args))]
            }
            "Perlin Noise" | "Simplex Noise" | "Value Noise" => {
                let kind = match name {
                    "Perlin Noise" => NoiseKind::Perlin,
                    "Simplex Noise" => NoiseKind::Simplex,
                    _ => NoiseKind::Value,
                };
                let dims3 = self.dims3(position);
                let at = self.noise_at(position, context, dims3)?;
                let scale = self.number(position, "Scale", context)?;
                let seed = self.noise_seed(position, context)?;
                vec![Number(self.emit(Op::Noise(kind, dims3), vec![at[0], at[1], at[2], scale, seed]))]
            }
            "White Noise" => {
                let at = self.with_position(position, context)?;
                let seed = self.noise_seed(position, context)?;
                vec![Number(self.emit(Op::White, vec![at[0], at[1], at[2], seed]))]
            }
            "Worley Noise" => {
                let dims3 = self.dims3(position);
                let at = self.noise_at(position, context, dims3)?;
                let scale = self.number(position, "Scale", context)?;
                let jitter = self.number(position, "Jitter", context)?;
                let seed = self.noise_seed(position, context)?;
                (0..4u8).map(|channel| Number(self.emit(Op::Worley(channel, dims3), vec![at[0], at[1], at[2], scale, seed, jitter]))).collect()
            }
            "FBM" | "Ridged Multifractal" | "Billow" | "Turbulence" => {
                let kind = match name {
                    "FBM" => FractalKind::Fbm,
                    "Ridged Multifractal" => FractalKind::Ridged,
                    "Billow" => FractalKind::Billow,
                    _ => FractalKind::Turbulence,
                };
                let base = [NoiseKind::Perlin, NoiseKind::Simplex, NoiseKind::Value][self.choice(position, "Base").min(2)];
                let dims3 = self.dims3(position);
                let at = self.noise_at(position, context, dims3)?;
                let scale = self.number(position, "Scale", context)?;
                let octaves = self.number(position, "Octaves", context)?;
                let lacunarity = self.number(position, "Lacunarity", context)?;
                let gain = self.number(position, "Gain", context)?;
                let sharpness = if kind == FractalKind::Ridged { self.number(position, "Sharpness", context)? } else { Self::c(2.0) };
                let seed = self.noise_seed(position, context)?;
                vec![Number(self.emit(Op::Fractal(kind, base, dims3), vec![at[0], at[1], at[2], scale, seed, octaves, lacunarity, gain, sharpness]))]
            }
            "Domain Warp" => {
                let dims3 = self.dims3(position);
                let full = self.with_position(position, context)?;
                let at = if dims3 { full } else { [full[0], Self::c(0.0), full[2]] };
                let strength = self.number(position, "Strength", context)?;
                let scale = self.number(position, "Scale", context)?;
                let octaves = self.number(position, "Octaves", context)?;
                let seed = self.noise_seed(position, context)?;
                vec![Vector([0u8, 1, 2].map(|component| if !dims3 && component == 1 { full[1] } else { self.emit(Op::Warp(component, dims3), vec![at[0], at[1], at[2], scale, seed, octaves, strength]) }))]
            }
            "Voronoi Regions" => {
                let at = self.with_position(position, context)?;
                let scale = self.number(position, "Scale", context)?;
                let count = self.number(position, "Count", context)?;
                let blend = self.number(position, "Blend", context)?;
                let jitter = self.number(position, "Jitter", context)?;
                let seed = self.noise_seed(position, context)?;
                (0..5u8).map(|channel| Number(self.emit(Op::Voronoi(channel), vec![at[0], at[2], scale, count, blend, jitter, seed]))).collect()
            }
            "Add" | "Subtract" | "Multiply" | "Divide" | "Min" | "Max" | "Power" | "Modulo" => {
                let op = match name {
                    "Add" => Op::Add,
                    "Subtract" => Op::Sub,
                    "Multiply" => Op::Mul,
                    "Divide" => Op::Div,
                    "Min" => Op::Min,
                    "Max" => Op::Max,
                    "Power" => Op::Pow,
                    _ => Op::Mod,
                };
                let a = self.any(position, "A", context)?;
                let b = self.any(position, "B", context)?;
                vec![self.componentwise(op, vec![a, b])]
            }
            "Abs" | "Negate" | "One Minus" | "Sqrt" | "Exp" | "Sin" | "Cos" | "Floor" | "Fract" | "Round" | "Sign" | "Saturate" => {
                let op = match name {
                    "Abs" => Op::Abs,
                    "Negate" => Op::Neg,
                    "One Minus" => Op::OneMinus,
                    "Sqrt" => Op::Sqrt,
                    "Exp" => Op::Exp,
                    "Sin" => Op::Sin,
                    "Cos" => Op::Cos,
                    "Floor" => Op::Floor,
                    "Fract" => Op::Fract,
                    "Round" => Op::Round,
                    "Sign" => Op::Sign,
                    _ => Op::Saturate,
                };
                let value = self.any(position, "Value", context)?;
                vec![self.componentwise(op, vec![value])]
            }
            "Clamp" => {
                let args = vec![self.any(position, "Value", context)?, self.any(position, "Min", context)?, self.any(position, "Max", context)?];
                vec![self.componentwise(Op::Clamp, args)]
            }
            "Lerp" => {
                let args = vec![self.any(position, "A", context)?, self.any(position, "B", context)?, self.any(position, "T", context)?];
                vec![self.componentwise(Op::Lerp, args)]
            }
            "Select" => {
                let condition = Value::Number(self.number(position, "Condition", context)?);
                let args = vec![condition, self.any(position, "A", context)?, self.any(position, "B", context)?];
                vec![self.componentwise(Op::Select, args)]
            }
            "Smoothstep" => {
                let (e0, e1, x) = (self.number(position, "Edge0", context)?, self.number(position, "Edge1", context)?, self.number(position, "Value", context)?);
                vec![Number(self.op3(Op::Smoothstep, e0, e1, x))]
            }
            "Remap" => {
                let mut args = Vec::with_capacity(5);
                for input in ["Value", "InMin", "InMax", "OutMin", "OutMax"] {
                    args.push(self.number(position, input, context)?);
                }
                vec![Number(self.emit(Op::Remap(self.toggle(position, "Clamp")), args))]
            }
            "Step" => {
                let (edge, value) = (self.number(position, "Edge", context)?, self.number(position, "Value", context)?);
                vec![Number(self.op2(Op::Step, edge, value))]
            }
            "Compare" => {
                let operation = [CompareOp::Greater, CompareOp::Less, CompareOp::GreaterOrEqual, CompareOp::LessOrEqual, CompareOp::Equal, CompareOp::NotEqual][self.choice(position, "Operation").min(5)];
                let (a, b, tolerance) = (self.number(position, "A", context)?, self.number(position, "B", context)?, self.number(position, "Tolerance", context)?);
                vec![Number(self.op3(Op::Compare(operation), a, b, tolerance))]
            }
            "Terrace" | "Terrace Height" => {
                let value = self.number(position, if name == "Terrace" { "Value" } else { "Height" }, context)?;
                let (step, sharpness, offset) = (self.number(position, "Step", context)?, self.number(position, "Sharpness", context)?, self.number(position, "Offset", context)?);
                vec![Number(self.emit(Op::Terrace, vec![value, step, sharpness, offset]))]
            }
            "Quantize" => {
                let (value, step) = (self.number(position, "Value", context)?, self.number(position, "Step", context)?);
                vec![Number(self.op2(Op::Quantize, value, step))]
            }
            "Smooth Min" | "Smooth Max" => {
                let (a, b, k) = (self.number(position, "A", context)?, self.number(position, "B", context)?, self.number(position, "Smoothness", context)?);
                vec![Number(self.op3(if name == "Smooth Min" { Op::SmoothMin } else { Op::SmoothMax }, a, b, k))]
            }
            "Split Vector" => {
                let v = self.vector(position, "Vector", context)?;
                vec![Number(v[0]), Number(v[1]), Number(v[2])]
            }
            "Combine Vector" => vec![Vector([self.number(position, "X", context)?, self.number(position, "Y", context)?, self.number(position, "Z", context)?])],
            "Combine Color" => vec![Vector([self.number(position, "R", context)?, self.number(position, "G", context)?, self.number(position, "B", context)?])],
            "Length" => {
                let v = self.vector(position, "Vector", context)?;
                vec![Number(self.length3(v))]
            }
            "Distance" => {
                let (a, b) = (self.vector(position, "A", context)?, self.vector(position, "B", context)?);
                let d = [self.sub(a[0], b[0]), self.sub(a[1], b[1]), self.sub(a[2], b[2])];
                vec![Number(self.length3(d))]
            }
            "Dot" => {
                let (a, b) = (self.vector(position, "A", context)?, self.vector(position, "B", context)?);
                let terms: Vec<Scalar> = (0..3).map(|axis| self.mul(a[axis], b[axis])).collect();
                let sum = self.add(terms[0], terms[1]);
                vec![Number(self.add(sum, terms[2]))]
            }
            "Cross" => {
                let (a, b) = (self.vector(position, "A", context)?, self.vector(position, "B", context)?);
                let mut out = [Self::c(0.0); 3];
                for axis in 0..3 {
                    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
                    let (first, second) = (self.mul(a[i], b[j]), self.mul(a[j], b[i]));
                    out[axis] = self.sub(first, second);
                }
                vec![Vector(out)]
            }
            "Normalize" => {
                let v = self.vector(position, "Vector", context)?;
                let length = self.length3(v);
                vec![Vector(v.map(|component| self.div(component, length)))]
            }
            "Heightfield" => {
                let height = self.number(position, "Height", context)?;
                let at = self.with_position(position, context)?;
                vec![Number(self.sub(at[1], height))]
            }
            "Plane" => {
                let at = self.with_position(position, context)?;
                let height = self.number(position, "Height", context)?;
                let normal = self.vector(position, "Normal", context)?;
                let length = self.length3(normal);
                let terms: Vec<Scalar> = (0..3).map(|axis| self.mul(at[axis], normal[axis])).collect();
                let sum = self.add(terms[0], terms[1]);
                let sum = self.add(sum, terms[2]);
                let sum = self.div(sum, length);
                vec![Number(self.sub(sum, height))]
            }
            "Sphere" | "Box" | "Cylinder" | "Capsule" | "Torus" | "Cone" | "Arch" => {
                let at = self.with_position(position, context)?;
                let mut args = vec![at[0], at[1], at[2]];
                let (op, vectors, numbers): (Op, &[&str], &[&str]) = match name {
                    "Sphere" => (Op::Sphere, &["Center"], &["Radius"]),
                    "Box" => (Op::Box, &["Center", "Size"], &["Rounding"]),
                    "Cylinder" => (Op::Cylinder, &["Center"], &["Radius", "Height", "Rounding"]),
                    "Capsule" => (Op::Capsule, &["A", "B"], &["Radius"]),
                    "Torus" => (Op::Torus, &["Center"], &["Radius", "Thickness"]),
                    "Cone" => (Op::Cone, &["Center"], &["Radius", "Height"]),
                    _ => (Op::Arch, &["Center"], &["Span", "Height", "Thickness", "Depth", "Yaw"]),
                };
                for input in vectors {
                    args.extend(self.vector(position, input, context)?);
                }
                for input in numbers {
                    args.push(self.number(position, input, context)?);
                }
                vec![Number(self.emit(op, args))]
            }
            "Cave Tunnels" => {
                let at = self.with_position(position, context)?;
                let scale = self.number(position, "Scale", context)?;
                let radius = self.number(position, "Radius", context)?;
                let octaves = self.number(position, "Octaves", context)?;
                let seed = self.noise_seed(position, context)?;
                let second_seed = self.op2(Op::MixSeed, seed, Self::c(977.0));
                let args = |seed: Scalar| vec![at[0], at[1], at[2], scale, seed, octaves, Self::c(2.0), Self::c(0.5), Self::c(2.0)];
                let a = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, true), args(seed));
                let b = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, true), args(second_seed));
                let (aa, bb) = (self.mul(a, a), self.mul(b, b));
                let sum = self.add(aa, bb);
                let length = self.op1(Op::Sqrt, sum);
                let factor = self.div(scale, Self::c(2.2));
                let distance = self.mul(length, factor);
                vec![Number(self.sub(distance, radius))]
            }
            "Caverns" => {
                let at = self.with_position(position, context)?;
                let scale = self.number(position, "Scale", context)?;
                let threshold = self.number(position, "Threshold", context)?;
                let octaves = self.number(position, "Octaves", context)?;
                let seed = self.noise_seed(position, context)?;
                let n = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, true), vec![at[0], at[1], at[2], scale, seed, octaves, Self::c(2.0), Self::c(0.5), Self::c(2.0)]);
                let difference = self.sub(threshold, n);
                let factor = self.div(scale, Self::c(2.5));
                vec![Number(self.mul(difference, factor))]
            }
            "Overhangs" => {
                let shape = self.number(position, "Shape", context)?;
                let at = self.with_position(position, context)?;
                let amplitude = self.number(position, "Amplitude", context)?;
                let scale = self.number(position, "Scale", context)?;
                let (bottom, top) = (self.number(position, "Bottom", context)?, self.number(position, "Top", context)?);
                let seed = self.noise_seed(position, context)?;
                let n = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Simplex, true), vec![at[0], at[1], at[2], scale, seed, Self::c(3.0), Self::c(2.0), Self::c(0.5), Self::c(2.0)]);
                let band = self.emit(Op::RangeMask, vec![at[1], bottom, top, Self::c(8.0)]);
                let push = self.mul(n, amplitude);
                let push = self.mul(push, band);
                vec![Number(self.add(shape, push))]
            }
            "Union" | "Subtract Shape" | "Intersect" => {
                let (a, b, k) = (self.number(position, "A", context)?, self.number(position, "B", context)?, self.number(position, "Smoothness", context)?);
                let result = match name {
                    "Union" => self.op3(Op::SmoothMin, a, b, k),
                    "Intersect" => self.op3(Op::SmoothMax, a, b, k),
                    _ => {
                        let negated = self.op1(Op::Neg, b);
                        self.op3(Op::SmoothMax, a, negated, k)
                    }
                };
                vec![Number(result)]
            }
            "Shell" => {
                let shape = self.number(position, "Shape", context)?;
                let thickness = self.number(position, "Thickness", context)?;
                let magnitude = self.op1(Op::Abs, shape);
                let half = self.mul(thickness, Self::c(0.5));
                vec![Number(self.sub(magnitude, half))]
            }
            "Translate" => {
                let offset = self.vector(position, "Offset", context)?;
                let moved = [self.sub(p[0], offset[0]), self.sub(p[1], offset[1]), self.sub(p[2], offset[2])];
                vec![Number(self.shape_in(position, moved)?)]
            }
            "Rotate" => {
                let angles = self.vector(position, "Angles", context)?;
                let pivot = self.vector(position, "Pivot", context)?;
                let radians = angles.map(|angle| self.mul(angle, Self::c(-std::f32::consts::PI / 180.0)));
                let mut q = [self.sub(p[0], pivot[0]), self.sub(p[1], pivot[1]), self.sub(p[2], pivot[2])];
                let (x, y) = self.rotate_pair(q[0], q[1], radians[2]);
                q[0] = x;
                q[1] = y;
                let (y, z) = self.rotate_pair(q[1], q[2], radians[0]);
                q[1] = y;
                q[2] = z;
                let (z, x) = self.rotate_pair(q[2], q[0], radians[1]);
                q[2] = z;
                q[0] = x;
                let back = [self.add(q[0], pivot[0]), self.add(q[1], pivot[1]), self.add(q[2], pivot[2])];
                vec![Number(self.shape_in(position, back)?)]
            }
            "Scale" => {
                let factor = self.number(position, "Factor", context)?;
                let pivot = self.vector(position, "Pivot", context)?;
                let mut q = [Self::c(0.0); 3];
                for axis in 0..3 {
                    let local = self.sub(p[axis], pivot[axis]);
                    let scaled = self.div(local, factor);
                    q[axis] = self.add(scaled, pivot[axis]);
                }
                let shape = self.shape_in(position, q)?;
                vec![Number(self.mul(shape, factor))]
            }
            "Twist" | "Bend" => {
                let rate = self.number(position, "Rate", context)?;
                let pivot = self.vector(position, "Pivot", context)?;
                let local = [self.sub(p[0], pivot[0]), self.sub(p[1], pivot[1]), self.sub(p[2], pivot[2])];
                let radians = self.mul(rate, Self::c(-std::f32::consts::PI / 180.0));
                let mut q = local;
                if name == "Twist" {
                    let angle = self.mul(radians, local[1]);
                    let (x, z) = self.rotate_pair(local[0], local[2], angle);
                    q[0] = x;
                    q[2] = z;
                } else {
                    let angle = self.mul(radians, local[0]);
                    let (x, y) = self.rotate_pair(local[0], local[1], angle);
                    q[0] = x;
                    q[1] = y;
                }
                let back = [self.add(q[0], pivot[0]), self.add(q[1], pivot[1]), self.add(q[2], pivot[2])];
                vec![Number(self.shape_in(position, back)?)]
            }
            "Repeat" => {
                let spacing = self.vector(position, "Spacing", context)?;
                let limit = self.number(position, "Limit", context)?;
                let mut q = p;
                for axis in 0..3 {
                    if spacing[axis] == Scalar::Const(0.0) {
                        continue;
                    }
                    let ratio = self.div(p[axis], spacing[axis]);
                    let cell = self.op1(Op::Round, ratio);
                    let negative = self.op1(Op::Neg, limit);
                    let clamped = self.op3(Op::Clamp, cell, negative, limit);
                    let bounded = self.op2(Op::Step, Self::c(0.5), limit);
                    let cell = self.op3(Op::Select, bounded, clamped, cell);
                    let shift = self.mul(cell, spacing[axis]);
                    q[axis] = self.sub(p[axis], shift);
                }
                vec![Number(self.shape_in(position, q)?)]
            }
            "Mirror" => {
                let axis = self.choice(position, "Axis").min(2);
                let pivot = self.vector(position, "Pivot", context)?;
                let mut q = p;
                let local = self.sub(p[axis], pivot[axis]);
                let folded = self.op1(Op::Abs, local);
                q[axis] = self.add(folded, pivot[axis]);
                vec![Number(self.shape_in(position, q)?)]
            }
            "Warp" => {
                let strength = self.number(position, "Strength", context)?;
                let scale = self.number(position, "Scale", context)?;
                let octaves = self.number(position, "Octaves", context)?;
                let seed = self.noise_seed(position, context)?;
                let dims3 = self.dims3(position);
                let flat_y = if dims3 { p[1] } else { Self::c(0.0) };
                let q = [0u8, 1, 2].map(|component| if !dims3 && component == 1 { p[1] } else { self.emit(Op::Warp(component, dims3), vec![p[0], flat_y, p[2], scale, seed, octaves, strength]) });
                vec![Number(self.shape_in(position, q)?)]
            }
            "Mountain" | "Mesa" => {
                let height = self.number(position, "Height", context)?;
                let at = self.with_position(position, context)?;
                let center = self.vector(position, "Center", context)?;
                let radius = self.number(position, "Radius", context)?;
                let (op, inputs): (Op, [&str; 3]) = if name == "Mountain" { (Op::Mountain, ["Peak", "Sharpness", "Roughness"]) } else { (Op::Mesa, ["Top", "Steepness", "Roughness"]) };
                let mut args = vec![height, at[0], at[2], center[0], center[2], radius];
                for input in inputs {
                    args.push(self.number(position, input, context)?);
                }
                args.push(self.noise_seed(position, context)?);
                vec![Number(self.emit(op, args))]
            }
            "Ridge" => {
                let height = self.number(position, "Height", context)?;
                let at = self.with_position(position, context)?;
                let (a, b) = (self.vector(position, "A", context)?, self.vector(position, "B", context)?);
                let (width, peak, sharpness) = (self.number(position, "Width", context)?, self.number(position, "Peak", context)?, self.number(position, "Sharpness", context)?);
                vec![Number(self.emit(Op::Ridge, vec![height, at[0], at[2], a[0], a[2], b[0], b[2], width, peak, sharpness]))]
            }
            "Crater" => {
                let height = self.number(position, "Height", context)?;
                let at = self.with_position(position, context)?;
                let center = self.vector(position, "Center", context)?;
                let mut args = vec![height, at[0], at[2], center[0], center[2]];
                for input in ["Radius", "Depth", "Rim", "RimWidth"] {
                    args.push(self.number(position, input, context)?);
                }
                vec![Number(self.emit(Op::Crater, args))]
            }
            "Plateau" => {
                let (height, level, smoothness) = (self.number(position, "Height", context)?, self.number(position, "Level", context)?, self.number(position, "Smoothness", context)?);
                vec![Number(self.op3(Op::SmoothMin, height, level, smoothness))]
            }
            "Cliffs" => {
                let height = self.number(position, "Height", context)?;
                let at = self.with_position(position, context)?;
                let (step, steepness, variation) = (self.number(position, "Step", context)?, self.number(position, "Steepness", context)?, self.number(position, "Variation", context)?);
                let seed = self.noise_seed(position, context)?;
                let scale = self.mul(step, Self::c(4.0));
                let n = self.emit(Op::Noise(NoiseKind::Perlin, false), vec![at[0], Self::c(0.0), at[2], scale, seed]);
                let jitter = self.mul(n, variation);
                let shifted = self.add(height, jitter);
                vec![Number(self.emit(Op::Terrace, vec![shifted, step, steepness, Self::c(0.0)]))]
            }
            "Canyon" => {
                let height = self.number(position, "Height", context)?;
                let (distance, _, _) = self.path_distance(position, context)?;
                let (width, depth, steepness) = (self.number(position, "Width", context)?, self.number(position, "Depth", context)?, self.number(position, "Steepness", context)?);
                let half = self.mul(width, Self::c(0.5));
                let inner = self.mul(half, steepness);
                let softness = self.op1(Op::OneMinus, steepness);
                let spread = self.mul(softness, width);
                let outer = self.add(half, spread);
                let falloff = self.op3(Op::Smoothstep, inner, outer, distance);
                let mask = self.op1(Op::OneMinus, falloff);
                let carve = self.mul(mask, depth);
                vec![Number(self.sub(height, carve)), Number(mask)]
            }
            "Thermal Erosion" => {
                let index = self.region(position, RegionKind::Thermal, "Height", &["Iterations", "Talus", "Strength", "CellSize"], 0)?;
                vec![Number(self.sample_region(index, 0, context))]
            }
            "Hydraulic Erosion" => {
                let index = self.region(position, RegionKind::Hydraulic, "Height", &["Iterations", "Rain", "Erosion", "Deposition", "Evaporation", "Strength", "CellSize"], 0)?;
                (0..3u8).map(|channel| Number(self.sample_region(index, channel, context))).collect()
            }
            "Blur Height" => {
                let index = self.region(position, RegionKind::Blur, "Height", &["Radius", "CellSize"], 0)?;
                vec![Number(self.sample_region(index, 0, context))]
            }
            "Beach" => {
                let height = self.number(position, "Height", context)?;
                let (level, width, flatness) = (self.number(position, "WaterLevel", context)?, self.number(position, "Width", context)?, self.number(position, "Flatness", context)?);
                let offset = self.sub(height, level);
                let distance = self.op1(Op::Abs, offset);
                let band = self.op3(Op::Smoothstep, Self::c(0.0), width, distance);
                let inside = self.op1(Op::OneMinus, band);
                let flatten = self.mul(flatness, inside);
                let keep = self.op1(Op::OneMinus, flatten);
                let scaled = self.mul(offset, keep);
                let half = self.mul(width, Self::c(0.5));
                let edge = self.op3(Op::Smoothstep, half, width, distance);
                let mask = self.op1(Op::OneMinus, edge);
                vec![Number(self.add(level, scaled)), Number(mask)]
            }
            "Displace" => {
                let value = self.number(position, "Value", context)?;
                let dims3 = self.dims3(position);
                let at = self.noise_at(position, context, dims3)?;
                let (amplitude, scale, octaves) = (self.number(position, "Amplitude", context)?, self.number(position, "Scale", context)?, self.number(position, "Octaves", context)?);
                let seed = self.noise_seed(position, context)?;
                let n = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, dims3), vec![at[0], at[1], at[2], scale, seed, octaves, Self::c(2.0), Self::c(0.5), Self::c(2.0)]);
                let push = self.mul(n, amplitude);
                vec![Number(self.add(value, push))]
            }
            "Height Clamp" => {
                let height = self.number(position, "Height", context)?;
                let (low, high, softness) = (self.number(position, "Min", context)?, self.number(position, "Max", context)?, self.number(position, "Softness", context)?);
                let capped = self.op3(Op::SmoothMin, height, high, softness);
                vec![Number(self.op3(Op::SmoothMax, capped, low, softness))]
            }
            "Height Mask" => {
                let mut args = Vec::with_capacity(4);
                for input in ["Value", "Min", "Max", "Falloff"] {
                    args.push(self.number(position, input, context)?);
                }
                vec![Number(self.emit(Op::RangeMask, args))]
            }
            "Slope" => {
                let gradient = self.gradient(position, "Shape", context)?;
                let slope = self.emit(Op::SlopeDegrees, gradient.to_vec());
                let (low, high, falloff) = (self.number(position, "MinAngle", context)?, self.number(position, "MaxAngle", context)?, self.number(position, "Falloff", context)?);
                let mask = self.emit(Op::RangeMask, vec![slope, low, high, falloff]);
                let length = self.length3(gradient);
                let normal = gradient.map(|component| self.div(component, length));
                vec![Number(slope), Number(mask), Vector(normal)]
            }
            "Curvature" => {
                let center = self.number(position, "Value", context)?;
                let radius = self.number(position, "Radius", context)?;
                let strength = self.number(position, "Strength", context)?;
                let zero = Self::c(0.0);
                let negative = self.op1(Op::Neg, radius);
                let mut sum = Self::c(0.0);
                for offset in [[radius, zero, zero], [negative, zero, zero], [zero, zero, radius], [zero, zero, negative]] {
                    let shifted = self.offset_context(context, offset);
                    let value = self.number(position, "Value", shifted)?;
                    sum = self.add(sum, value);
                }
                let average = self.mul(sum, Self::c(0.25));
                let curvature = self.sub(average, center);
                let scale = self.div(strength, radius);
                let scale = self.mul(scale, Self::c(4.0));
                let weighted = self.mul(curvature, scale);
                let cavity = self.op1(Op::Saturate, weighted);
                let flipped = self.op1(Op::Neg, weighted);
                let peaks = self.op1(Op::Saturate, flipped);
                vec![Number(curvature), Number(cavity), Number(peaks)]
            }
            "Depth Below Surface" => {
                let shape = self.number(position, "Shape", context)?;
                let negated = self.op1(Op::Neg, shape);
                let depth = self.op2(Op::Max, negated, Self::c(0.0));
                let (low, high, falloff) = (self.number(position, "Min", context)?, self.number(position, "Max", context)?, self.number(position, "Falloff", context)?);
                vec![Number(depth), Number(self.emit(Op::RangeMask, vec![depth, low, high, falloff]))]
            }
            "Distance To Water" => {
                let (height, level, range) = (self.number(position, "Height", context)?, self.number(position, "WaterLevel", context)?, self.number(position, "Range", context)?);
                let distance = self.sub(height, level);
                let above = self.op2(Op::Max, distance, Self::c(0.0));
                let fade = self.op3(Op::Smoothstep, Self::c(0.0), range, above);
                vec![Number(distance), Number(self.op1(Op::OneMinus, fade))]
            }
            "Noise Mask" => {
                let dims3 = self.dims3(position);
                let at = self.noise_at(position, context, dims3)?;
                let (scale, threshold, falloff, octaves) = (self.number(position, "Scale", context)?, self.number(position, "Threshold", context)?, self.number(position, "Falloff", context)?, self.number(position, "Octaves", context)?);
                let seed = self.noise_seed(position, context)?;
                let n = self.emit(Op::Fractal(FractalKind::Fbm, NoiseKind::Perlin, dims3), vec![at[0], at[1], at[2], scale, seed, octaves, Self::c(2.0), Self::c(0.5), Self::c(2.0)]);
                let half = self.mul(falloff, Self::c(0.5));
                let (low, high) = (self.sub(threshold, half), self.add(threshold, half));
                vec![Number(self.op3(Op::Smoothstep, low, high, n))]
            }
            "Biome Mask" => {
                let mut args = Vec::with_capacity(5);
                for input in ["Index", "Neighbor", "Edge", "Biome", "Blend"] {
                    args.push(self.number(position, input, context)?);
                }
                vec![Number(self.emit(Op::BiomeMask, args))]
            }
            "Combine Masks" => {
                let mode = [MaskMode::Multiply, MaskMode::Min, MaskMode::Max, MaskMode::Add, MaskMode::Subtract, MaskMode::Screen, MaskMode::Difference][self.choice(position, "Mode").min(6)];
                let (a, b) = (self.number(position, "A", context)?, self.number(position, "B", context)?);
                vec![Number(self.op2(Op::MaskCombine(mode), a, b))]
            }
            "Invert Mask" => {
                let mask = self.number(position, "Mask", context)?;
                vec![Number(self.op1(Op::OneMinus, mask))]
            }
            "Material Mask" => {
                let (a, b) = (self.material(position, "Material", context)?, self.material(position, "Match", context)?);
                vec![Number(self.op3(Op::Compare(CompareOp::Equal), a, b, Self::c(0.5)))]
            }
            "Material" => vec![Material(Self::c(self.material_def(position)? as f32))],
            "Material Layer" => {
                let (base, layer) = (self.material(position, "Base", context)?, self.material(position, "Layer", context)?);
                let (mask, threshold, blend) = (self.number(position, "Mask", context)?, self.number(position, "Threshold", context)?, self.number(position, "Blend", context)?);
                let seed = self.noise_seed(position, context)?;
                vec![Material(self.emit(Op::MaterialLayer, vec![base, layer, mask, threshold, blend, p[0], p[1], p[2], seed]))]
            }
            "Layer Rules" => {
                let (base, layer) = (self.material(position, "Base", context)?, self.material(position, "Layer", context)?);
                let height = self.number(position, "Height", context)?;
                let gradient = self.gradient(position, "Shape", context)?;
                let slope = self.emit(Op::SlopeDegrees, gradient.to_vec());
                let shape = self.number(position, "Shape", context)?;
                let negated = self.op1(Op::Neg, shape);
                let depth = self.op2(Op::Max, negated, Self::c(0.0));
                let mut args = vec![base, layer, height, slope, depth];
                for input in ["MinHeight", "MaxHeight", "MinSlope", "MaxSlope", "Depth", "Blend"] {
                    args.push(self.number(position, input, context)?);
                }
                args.extend([p[0], p[1], p[2]]);
                args.push(self.noise_seed(position, context)?);
                vec![Material(self.emit(Op::LayerRules, args))]
            }
            "Biome Blend" => {
                let mut args = Vec::with_capacity(13);
                for (material, weight) in [("A", "WeightA"), ("B", "WeightB"), ("C", "WeightC"), ("D", "WeightD")] {
                    args.push(self.material(position, material, context)?);
                    args.push(self.number(position, weight, context)?);
                }
                args.push(self.number(position, "Blend", context)?);
                args.extend([p[0], p[1], p[2]]);
                args.push(self.noise_seed(position, context)?);
                vec![Material(self.emit(Op::BiomeBlend, args))]
            }
            "Material By Noise" => {
                let count = (self.choice(position, "Count") + 2) as u8;
                let mut args = vec![self.number(position, "Value", context)?];
                for material in ["A", "B", "C", "D"] {
                    args.push(self.material(position, material, context)?);
                }
                args.push(self.number(position, "Blend", context)?);
                args.extend([p[0], p[1], p[2]]);
                args.push(self.noise_seed(position, context)?);
                vec![Material(self.emit(Op::MaterialByNoise(count), args))]
            }
            "Select Material" => {
                let condition = self.number(position, "Condition", context)?;
                let (a, b) = (self.material(position, "A", context)?, self.material(position, "B", context)?);
                vec![Material(self.op3(Op::Select, condition, a, b))]
            }
            "Wave Layer" => {
                let wave = WaveDef {
                    amplitude: self.uniform(position, "Amplitude")?,
                    wavelength: self.uniform(position, "Wavelength")?,
                    speed: self.uniform(position, "Speed")?,
                    direction: self.uniform_vector(position, "Direction")?,
                    choppiness: self.uniform(position, "Choppiness")?,
                    detail: self.uniform(position, "Detail")?,
                    phase: self.uniform(position, "Phase")?,
                };
                vec![Value::Waves(vec![wave])]
            }
            "Combine Waves" => {
                let mut waves = Vec::new();
                for input in ["A", "B", "C", "D"] {
                    if let Value::Waves(more) = self.input(position, input, context)? {
                        waves.extend(more);
                    }
                }
                vec![Value::Waves(waves)]
            }
            "Water Look" => {
                let look = LookDef {
                    shallow: self.uniform_vector(position, "ShallowColor")?,
                    deep: self.uniform_vector(position, "DeepColor")?,
                    clarity: self.uniform(position, "Clarity")?,
                    whitecaps: self.uniform(position, "Whitecaps")?,
                    shore_foam: self.uniform(position, "ShoreFoam")?,
                    ripples: self.uniform(position, "Ripples")?,
                    scatter: self.uniform(position, "Scatter")?,
                    reflectance: self.uniform(position, "Reflectance")?,
                    foam_color: self.uniform_vector(position, "FoamColor")?,
                };
                vec![Value::Look(Some(look))]
            }
            "Ocean" => {
                let body = self.water_body(position)?;
                let level = self.uniform(position, "Level")?;
                let mask = self.number(position, "Mask", context)?;
                let above = self.sub(p[1], level);
                let sdf = self.op2(Op::MaskedWater, above, mask);
                vec![Value::Water(sdf, body), Number(level)]
            }
            "Lake" => {
                let body = self.water_body(position)?;
                let index = self.region(position, RegionKind::Basin, "Height", &["CellSize"], 0)?;
                let fill = self.sample_region(index, 0, context);
                let height = self.number(position, "Height", context)?;
                let (max_level, min_depth) = (self.uniform(position, "MaxLevel")?, self.uniform(position, "MinDepth")?);
                let level = self.op2(Op::Min, fill, max_level);
                let depth = self.sub(level, height);
                let mask = self.op2(Op::Step, min_depth, depth);
                let above = self.sub(p[1], level);
                let sdf = self.op2(Op::MaskedWater, above, mask);
                let positive = self.op2(Op::Max, depth, Self::c(0.0));
                vec![Value::Water(sdf, body), Number(self.mul(positive, mask)), Number(mask)]
            }
            "River" => {
                let body = self.water_body(position)?;
                let height = self.number(position, "Height", context)?;
                let smoothing = self.uniform(position, "Smoothing")?;
                let surface_at = |lowering: &mut Self, at: u32| -> Result<Scalar> {
                    if smoothing == Scalar::Const(0.0) {
                        return lowering.number(position, "Height", at);
                    }
                    let source = lowering.number(position, "Height", 0)?;
                    let index = lowering.region_with(position, RegionKind::Blur, source, vec![smoothing, Self::c(2.0)], 1)?;
                    Ok(lowering.sample_region(index, 0, at))
                };
                let surface = surface_at(self, context)?;
                let (distance, dnx, dnz) = self.path_distance(position, context)?;
                let (width, depth, bank, water_depth) = (self.uniform(position, "Width")?, self.uniform(position, "Depth")?, self.uniform(position, "Bank")?, self.uniform(position, "WaterDepth")?);
                let profile = self.op3(Op::RiverProfile, distance, width, bank);
                let bed = self.sub(surface, depth);
                let excess = self.sub(height, bed);
                let excess = self.op2(Op::Max, excess, Self::c(0.0));
                let cut = self.mul(profile, excess);
                let carved = self.sub(height, cut);
                let level = self.add(bed, water_depth);
                let ratio = self.div(water_depth, depth);
                let keep = self.op1(Op::OneMinus, ratio);
                let threshold = self.mul(keep, Self::c(0.9));
                let wet = self.op2(Op::Step, threshold, profile);
                let above = self.sub(p[1], level);
                let sdf = self.op2(Op::MaskedWater, above, wet);
                let e = Self::c(GRADIENT_STEP * 2.0);
                let zero = Self::c(0.0);
                let x_context = self.offset_context(context, [e, zero, zero]);
                let z_context = self.offset_context(context, [zero, zero, e]);
                let surface_x = surface_at(self, x_context)?;
                let surface_z = surface_at(self, z_context)?;
                let downhill_x = self.sub(surface, surface_x);
                let downhill_z = self.sub(surface, surface_z);
                let tangent_x = self.op1(Op::Neg, dnz);
                let tangent_z = dnx;
                let along = {
                    let a = self.mul(tangent_x, downhill_x);
                    let b = self.mul(tangent_z, downhill_z);
                    self.add(a, b)
                };
                let direction = self.op1(Op::Sign, along);
                let length = self.length3([tangent_x, zero, tangent_z]);
                let scale = self.div(direction, length);
                let flow = [self.mul(tangent_x, scale), zero, self.mul(tangent_z, scale)];
                vec![Number(carved), Value::Water(sdf, body), Number(profile), Vector(flow)]
            }
            "Waterfall" => {
                let body = self.water_body(position)?;
                let top = self.uniform_vector(position, "Top")?;
                let mut args = vec![p[0], p[1], p[2], top[0], top[1], top[2]];
                for input in ["Drop", "Width", "Thickness", "Yaw", "Curve"] {
                    args.push(self.uniform(position, input)?);
                }
                vec![Value::Water(self.emit(Op::Waterfall, args), body)]
            }
            "Water Volume" => {
                let body = self.water_body(position)?;
                vec![Value::Water(self.number(position, "Shape", context)?, body)]
            }
            "Combine Water" => {
                let ((a, body_a), (b, body_b)) = (self.water(position, "A", context)?, self.water(position, "B", context)?);
                let first = self.op3(Op::Compare(CompareOp::LessOrEqual), a, b, Self::c(0.0));
                vec![Value::Water(self.op2(Op::Min, a, b), self.op3(Op::Select, first, body_a, body_b))]
            }
            "Grass" => {
                if let Some(index) = self.grass_nodes.get(&position) {
                    vec![Value::Grass(vec![*index])]
                } else {
                    let style = [BladeStyle::Blade, BladeStyle::Flat, BladeStyle::Cross][self.choice(position, "Style").min(2)];
                    let definition = GrassDef {
                        node: self.graph.nodes[position].id,
                        mask: self.number(position, "Mask", 0)?,
                        height_scale: self.number(position, "HeightScale", 0)?,
                        tint: self.vector(position, "Tint", 0)?,
                        density: self.uniform(position, "Density")?,
                        height: self.uniform(position, "Height")?,
                        height_variation: self.uniform(position, "HeightVariation")?,
                        width: self.uniform(position, "Width")?,
                        max_slope: self.uniform(position, "MaxSlope")?,
                        color: self.uniform_vector(position, "Color")?,
                        tip_color: self.uniform_vector(position, "TipColor")?,
                        color_variation: self.uniform(position, "ColorVariation")?,
                        stiffness: self.uniform(position, "Stiffness")?,
                        lod_distance: self.uniform(position, "LodDistance")?,
                        draw_distance: self.uniform(position, "DrawDistance")?,
                        seed: self.uniform(position, "Seed")?,
                        style,
                        affected_by_wind: self.toggle(position, "AffectedByWind"),
                        bend_around_parts: self.toggle(position, "BendAroundParts"),
                        material: self.text(position, "Material"),
                    };
                    self.grass.push(definition);
                    let index = self.grass.len() - 1;
                    self.grass_nodes.insert(position, index);
                    vec![Value::Grass(vec![index])]
                }
            }
            "Combine Grass" => {
                let mut layers = Vec::new();
                for input in ["A", "B", "C", "D"] {
                    if let Value::Grass(more) = self.input(position, input, context)? {
                        layers.extend(more);
                    }
                }
                vec![Value::Grass(layers)]
            }
            "Terrain Output" | "Foam Settings" => Vec::new(),
            other => return Err(self.error(position, format!("{other} can't be lowered"))),
        };
        Ok(values)
    }
}

fn closure(insts: &[Inst], producers: &HashMap<u32, usize>, roots: impl IntoIterator<Item = Scalar>) -> Vec<u32> {
    let mut seen = vec![false; insts.len()];
    let mut stack: Vec<usize> = roots.into_iter().filter_map(|scalar| if let Scalar::Reg(reg) = scalar { producers.get(&reg).copied() } else { None }).collect();
    while let Some(index) = stack.pop() {
        if std::mem::replace(&mut seen[index], true) {
            continue;
        }
        for arg in &insts[index].args {
            if let Scalar::Reg(reg) = arg
                && let Some(producer) = producers.get(reg)
                && !seen[*producer]
            {
                stack.push(*producer);
            }
        }
    }
    seen.iter().enumerate().filter(|(_, live)| **live).map(|(index, _)| index as u32).collect()
}

fn link_problems(graph: &TerrainGraph, specs: &[&'static NodeSpec], positions: &HashMap<u32, usize>) -> std::result::Result<(HashMap<(usize, usize), (usize, usize)>, Vec<String>), CompileError> {
    let mut incoming = HashMap::new();
    let mut warnings = Vec::new();
    for link in &graph.links {
        let (Some(&from), Some(&to)) = (positions.get(&link.from.node), positions.get(&link.to.node)) else {
            warnings.push(String::from("a wire points at a missing node and was ignored"));
            continue;
        };
        let Some(output) = specs[from].output_index(&link.from.port) else {
            warnings.push(format!("{} has no output {}; that wire was ignored", graph.node_label(link.from.node), link.from.port));
            continue;
        };
        let Some(input) = specs[to].input_index(&link.to.port) else {
            warnings.push(format!("{} has no input {}; that wire was ignored", graph.node_label(link.to.node), link.to.port));
            continue;
        };
        let (from_type, to_type) = (specs[from].outputs[output].ty, specs[to].inputs[input].ty);
        if !to_type.accepts(from_type) {
            return Err(node_error(
                graph,
                to,
                format!("{} needs {} but {}'s {} output is {}", link.to.port, to_type.name(), graph.node_label(link.from.node), link.from.port, from_type.name()),
            ));
        }
        incoming.insert((to, input), (from, output));
    }
    Ok((incoming, warnings))
}

fn find_cycle(graph: &TerrainGraph, specs: &[&'static NodeSpec], incoming: &HashMap<(usize, usize), (usize, usize)>) -> Option<usize> {
    let mut state = vec![0u8; graph.nodes.len()];
    for root in 0..graph.nodes.len() {
        if state[root] != 0 {
            continue;
        }
        let mut stack = vec![(root, false)];
        while let Some((node, expanded)) = stack.pop() {
            if expanded {
                state[node] = 2;
                continue;
            }
            match state[node] {
                2 => continue,
                1 => return Some(node),
                _ => {}
            }
            state[node] = 1;
            stack.push((node, true));
            for input in 0..specs[node].inputs.len() {
                if let Some(&(from, _)) = incoming.get(&(node, input)) {
                    match state[from] {
                        1 => return Some(from),
                        0 => stack.push((from, false)),
                        _ => {}
                    }
                }
            }
        }
    }
    None
}

pub fn compile(graph: &TerrainGraph) -> std::result::Result<TerrainPlan, CompileError> {
    let mut specs = Vec::with_capacity(graph.nodes.len());
    let mut positions = HashMap::new();
    for (position, node) in graph.nodes.iter().enumerate() {
        let found = spec(&node.kind).ok_or_else(|| CompileError { node: Some(node.id), message: format!("Unknown terrain node {} (#{})", node.kind, node.id) })?;
        if positions.insert(node.id, position).is_some() {
            return Err(CompileError { node: Some(node.id), message: format!("Two nodes share the id #{}", node.id) });
        }
        specs.push(found);
    }
    let (incoming, mut warnings) = link_problems(graph, &specs, &positions)?;
    if let Some(node) = find_cycle(graph, &specs, &incoming) {
        return Err(node_error(graph, node, "feeds back into itself; break the loop"));
    }
    let outputs: Vec<usize> = (0..graph.nodes.len()).filter(|position| specs[*position].name == "Terrain Output").collect();
    let output = match outputs.as_slice() {
        [] => return Err(CompileError { node: None, message: String::from("Add a Terrain Output node") }),
        [single] => *single,
        [_, second, ..] => return Err(node_error(graph, *second, "there can only be one Terrain Output")),
    };
    let foams: Vec<usize> = (0..graph.nodes.len()).filter(|position| specs[*position].name == "Foam Settings").collect();
    let mut lowering = Lowering::new(graph, specs, incoming);
    let density = lowering.number(output, "Density", 0)?;
    let material = lowering.material(output, "Material", 0)?;
    let (water, body) = lowering.water(output, "Water", 0)?;
    let mut layers = Vec::new();
    for pin in ["Grass1", "Grass2", "Grass3", "Grass4"] {
        if let Value::Grass(more) = lowering.input(output, pin, 0)? {
            for layer in more {
                if !layers.contains(&layer) {
                    layers.push(layer);
                }
            }
        }
    }
    if layers.len() > MAX_GRASS_LAYERS {
        return Err(node_error(graph, output, format!("has {} grass layers; the limit is {MAX_GRASS_LAYERS}", layers.len())));
    }
    let foam = match foams.first() {
        Some(position) => Some(FoamDef { decay: lowering.uniform(*position, "Decay")?, spread: lowering.uniform(*position, "Spread")? }),
        None => None,
    };
    if lowering.materials.is_empty() {
        lowering.materials.push(MaterialDef {
            node: 0,
            name: String::new(),
            color: [Scalar::Const(0.36), Scalar::Const(0.33), Scalar::Const(0.29)],
            roughness: Scalar::Const(0.9),
            metalness: Scalar::Const(0.0),
            repeat: Scalar::Const(1.0),
            color_map: String::new(),
            can_collide: true,
        });
        if !lowering.connected(output, "Material") {
            warnings.push(String::from("Terrain Output has no Material; the ground uses a plain grey"));
        }
    }
    if !lowering.connected(output, "Density") && !lowering.connected(output, "Water") {
        warnings.push(String::from("Terrain Output's Density isn't connected, so nothing solid is generated"));
    }
    let grass: Vec<GrassDef> = layers.iter().map(|index| lowering.grass[*index].clone()).collect();
    let producers: HashMap<u32, usize> = lowering.insts.iter().enumerate().map(|(index, inst)| (inst.out, index)).collect();
    let terrain_roots = [density, material, water, body];
    let grass_roots: Vec<Scalar> = grass.iter().flat_map(|layer| [layer.mask, layer.height_scale, layer.tint[0], layer.tint[1], layer.tint[2]]).collect();
    let mut uniform_roots: Vec<Scalar> = terrain_roots.to_vec();
    uniform_roots.extend(grass_roots.iter().copied());
    for material in &lowering.materials {
        uniform_roots.extend(material.color);
        uniform_roots.extend([material.roughness, material.metalness, material.repeat]);
    }
    for body in &lowering.water_bodies {
        uniform_roots.extend(body.color);
        uniform_roots.push(body.roughness);
        for wave in &body.waves {
            uniform_roots.extend([wave.amplitude, wave.wavelength, wave.speed, wave.choppiness, wave.detail, wave.phase]);
            uniform_roots.extend(wave.direction);
        }
        if let Some(look) = &body.look {
            uniform_roots.extend(look.shallow);
            uniform_roots.extend(look.deep);
            uniform_roots.extend(look.foam_color);
            uniform_roots.extend([look.clarity, look.whitecaps, look.shore_foam, look.ripples, look.scatter, look.reflectance]);
        }
    }
    for layer in &grass {
        uniform_roots.extend([layer.density, layer.height, layer.height_variation, layer.width, layer.max_slope, layer.color_variation, layer.stiffness, layer.lod_distance, layer.draw_distance, layer.seed]);
        uniform_roots.extend(layer.color);
        uniform_roots.extend(layer.tip_color);
    }
    if let Some(foam) = &foam {
        uniform_roots.extend([foam.decay, foam.spread]);
    }
    let mut regions = std::mem::take(&mut lowering.regions);
    for region in &regions {
        uniform_roots.push(region.input);
        uniform_roots.extend(region.params.iter().copied());
    }
    let insts = std::mem::take(&mut lowering.insts);
    let domains = std::mem::take(&mut lowering.domains);
    let not_uniform = |indices: Vec<u32>| indices.into_iter().filter(|index| insts[*index as usize].domain != Domain::Uniform).collect::<Vec<u32>>();
    let all_live = closure(&insts, &producers, uniform_roots);
    let uniform_program: Vec<u32> = all_live.iter().copied().filter(|index| insts[*index as usize].domain == Domain::Uniform).collect();
    let terrain_program = not_uniform(closure(&insts, &producers, terrain_roots));
    let shape_program = not_uniform(closure(&insts, &producers, [density, water]));
    let shaped: std::collections::HashSet<u32> = shape_program.iter().copied().collect();
    let paint_program: Vec<u32> = terrain_program.iter().copied().filter(|index| !shaped.contains(index)).collect();
    let grass_program = not_uniform(closure(&insts, &producers, grass_roots));
    for region in &mut regions {
        region.program = not_uniform(closure(&insts, &producers, [region.input]));
    }
    let mut reachable: std::collections::HashSet<usize> = lowering.memo.keys().map(|(position, _)| *position).collect();
    reachable.insert(output);
    reachable.extend(foams.iter().copied());
    let unused = graph.nodes.len().saturating_sub(reachable.len());
    if unused > 0 {
        warnings.push(format!("{unused} node{} not connected to the Terrain Output", if unused == 1 { " is" } else { "s are" }));
    }
    warnings.extend(std::mem::take(&mut lowering.warnings));
    Ok(TerrainPlan {
        id: PLAN_IDS.fetch_add(1, Ordering::Relaxed),
        instructions: insts,
        domains,
        uniform_program,
        terrain_program,
        shape_program,
        paint_program,
        grass_program,
        density: Some(density),
        material: Some(material),
        water: Some((water, body)),
        materials: lowering.materials,
        water_bodies: lowering.water_bodies,
        grass,
        parameters: lowering.parameters,
        curves: lowering.curves,
        images: lowering.images,
        regions,
        foam,
        warnings,
        node_count: graph.nodes.len(),
    })
}
