use std::path::PathBuf;

use mlua::{Function, IntoLua, Lua, Thread, Value};

use super::convert::lua_to_variant;
use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::datatypes::{CFrame, Color3, Vector2, Vector3};
use crate::enums::TerrainMode;
use crate::instance::voxel::{TerrainGeneratorState, VoxelServiceState};
use crate::instance::{Instance, Variant};
use crate::shading::parameters::{ParameterKind, ShaderParameter};
use crate::signal::GameBindableInput;
use crate::voxel::field::SharedField;
use crate::voxel::terrain::eval::{ParamValue, Space};
use crate::voxel::terrain::generate::{self, Request, Settings};

pub const MATERIAL_PREFIX: &str = "material://";

pub struct TerrainSignals {
    pub progress: GameBindableInput,
    pub generated: GameBindableInput,
}

impl Default for TerrainSignals {
    fn default() -> Self {
        Self { progress: GameBindableInput::new("Progress"), generated: GameBindableInput::new("Generated") }
    }
}

pub fn signal(instance: &Instance, key: &str) -> Option<GameBindableInput> {
    if instance.class_name() != "TerrainGenerator" {
        return None;
    }
    match key {
        "Progress" => Some(instance.with_extra(|signals: &mut TerrainSignals| signals.progress.clone())),
        "Generated" => Some(instance.with_extra(|signals: &mut TerrainSignals| signals.generated.clone())),
        _ => None,
    }
}

pub fn space_of(cframe: &CFrame) -> Space {
    Space::new(cframe.position().to_vec3(), cframe.right_vector().to_vec3())
}

pub fn parameter_values(state: &TerrainGeneratorState) -> Vec<(String, ParamValue)> {
    let mut values: Vec<(String, ParamValue)> = state.parameters.iter().map(|(name, parameter)| (name.clone(), ParamValue::Values([parameter.value[0], parameter.value[1], parameter.value[2]]))).collect();
    values.extend(state.textures.iter().filter_map(|(name, value)| value.strip_prefix(MATERIAL_PREFIX).map(|material| (name.clone(), ParamValue::Material(material.to_string())))));
    values
}

pub fn settings_of(state: &TerrainGeneratorState, root: PathBuf) -> Settings {
    Settings {
        path: root.join(&state.graph),
        root: Some(root),
        seed: state.seed,
        space: space_of(&state.cframe),
        size: state.size.to_vec3(),
        streaming: state.mode == TerrainMode::Streaming,
        parameters: parameter_values(state),
    }
}

pub fn generator_field(generator: &Instance) -> Option<SharedField> {
    let service = generator
        .ancestors()
        .find(|ancestor| ancestor.class_name() == "VoxelService")
        .or_else(|| generator.ancestors().last().and_then(|root| root.find_first_child_of_class("VoxelService")))?;
    service.with_state(|state: &VoxelServiceState| state.field.clone())
}

fn state_of(generator: &Instance) -> mlua::Result<TerrainGeneratorState> {
    generator.with_state(|state: &TerrainGeneratorState| state.clone()).ok_or_else(|| mlua::Error::runtime(format!("expected a TerrainGenerator, got {}", generator.class_name())))
}

fn field_of(generator: &Instance) -> mlua::Result<SharedField> {
    generator_field(generator).ok_or_else(|| mlua::Error::runtime("TerrainGenerator must be inside a game that has a VoxelService to generate"))
}

fn start(lua: &Lua, thread: Thread, generator: Instance, region: Option<(CFrame, Vector3)>) -> mlua::Result<bool> {
    let state = state_of(&generator)?;
    if state.graph.trim().is_empty() {
        return Err(mlua::Error::runtime("TerrainGenerator has no Graph; set it to a .shadterrain asset"));
    }
    let field = field_of(&generator)?;
    let root = super::asset_api::asset_root(lua)?.root().to_path_buf();
    let settings = settings_of(&state, root);
    let focus = state.focus.upgrade().and_then(|part| part.cast::<crate::instance::BasePart>()).map(|part| part.read(|part| part.cframe.position().to_vec3()));
    let request = Request { region: region.map(|(cframe, size)| (space_of(&cframe), size.to_vec3())), focus, radius: state.streaming_radius };
    let runtime = generate::runtime_of(&generator);
    let remote = runtime_handle(lua)?.scheduler.remote();
    crate::tasks::spawn_blocking(move || {
        let args = match generate::generate_now(&generator, &runtime, &field, &settings, request) {
            Ok(count) => ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Number(count as f64)])),
            Err(message) => ResumeArgs::Failure(format!("Terrain generation failed: {message}")),
        };
        remote.resume(thread, args);
    });
    Ok(false)
}

fn parameter(value: &Value) -> mlua::Result<Result<ShaderParameter, String>> {
    if let Value::UserData(userdata) = value {
        if let Ok(vector) = userdata.borrow::<Vector2>() {
            return Ok(Ok(ShaderParameter::new(ParameterKind::Vector2, [vector.x, vector.y, 0.0, 0.0])));
        }
        if let Ok(instance) = userdata.borrow::<super::instance_api::LuaInstance>().map(|instance| instance.0.clone()) {
            if instance.class_name() != "Material" {
                return Err(mlua::Error::runtime(format!("SetParameter takes a Material instance, not a {}", instance.class_name())));
            }
            return Ok(Err(instance.name()));
        }
    }
    if let Value::String(text) = value {
        return Ok(Err(text.to_str()?.to_string()));
    }
    match lua_to_variant(value) {
        Variant::Number(number) if number.is_finite() => Ok(Ok(ShaderParameter::new(ParameterKind::Number, [number as f32, 0.0, 0.0, 0.0]))),
        Variant::Bool(on) => Ok(Ok(ShaderParameter::new(ParameterKind::Bool, [if on { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]))),
        Variant::Vector3(vector) => Ok(Ok(ShaderParameter::new(ParameterKind::Vector3, [vector.x, vector.y, vector.z, 0.0]))),
        Variant::Color3(color) => Ok(Ok(ShaderParameter::new(ParameterKind::Color3, [color.r, color.g, color.b, 1.0]))),
        _ => Err(mlua::Error::runtime("SetParameter expects a number, boolean, Vector3, Color3, or a Material (instance or name)")),
    }
}

fn read_parameter(lua: &Lua, generator: &Instance, name: &str) -> mlua::Result<Value> {
    let state = state_of(generator)?;
    if let Some(parameter) = state.parameters.get(name) {
        let [x, y, z, _] = parameter.value;
        return match parameter.kind {
            ParameterKind::Number => Ok(Value::Number(x as f64)),
            ParameterKind::Bool => Ok(Value::Boolean(x > 0.5)),
            ParameterKind::Vector2 => Vector2::new(x, y).into_lua(lua),
            ParameterKind::Vector3 => Vector3::new(x, y, z).into_lua(lua),
            ParameterKind::Color3 => Color3::new(x, y, z).into_lua(lua),
        };
    }
    if let Some(material) = state.textures.get(name).and_then(|value| value.strip_prefix(MATERIAL_PREFIX)) {
        let found = generate::find_materials(generator, &[material.to_string()]).remove(material).and_then(|weak| weak.upgrade());
        return match found {
            Some(instance) => instance.into_lua(lua),
            None => material.into_lua(lua),
        };
    }
    Ok(Value::Nil)
}

pub fn generator_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let generate = lua.create_function(|lua, (thread, this): (Thread, Instance)| start(lua, thread, this, None))?;
    let generate_region = lua.create_function(|lua, (thread, this, cframe, size): (Thread, Instance, CFrame, Vector3)| start(lua, thread, this, Some((cframe, size))))?;
    let clear = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        state_of(&this)?;
        let field = field_of(&this)?;
        let runtime = generate::runtime_of(&this);
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            let count = generate::clear(&runtime, &field);
            remote.resume(thread, ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Number(count as f64)])));
        });
        Ok(false)
    })?;
    let set_parameter = lua.create_function(|_, (this, name, value): (Instance, String, Value)| {
        state_of(&this)?;
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(mlua::Error::runtime("SetParameter needs a parameter name"));
        }
        let parsed = if matches!(value, Value::Nil) { None } else { Some(parameter(&value)?) };
        this.update_state(|state: &mut TerrainGeneratorState| {
            state.parameters.remove(&name);
            state.textures.remove(&name);
            match parsed {
                Some(Ok(parameter)) => {
                    state.parameters.insert(name, parameter);
                }
                Some(Err(material)) => {
                    state.textures.insert(name, format!("{MATERIAL_PREFIX}{material}"));
                }
                None => {}
            }
        });
        Ok(())
    })?;
    let get_parameter = lua.create_function(|lua, (this, name): (Instance, String)| read_parameter(lua, &this, name.trim()))?;
    let clear_parameter = lua.create_function(|_, (this, name): (Instance, String)| {
        state_of(&this)?;
        this.update_state(|state: &mut TerrainGeneratorState| {
            state.parameters.remove(name.trim());
            state.textures.remove(name.trim());
        });
        Ok(())
    })?;
    let blocks = lua.create_function(|_, this: Instance| {
        state_of(&this)?;
        Ok(generate::runtime_of(&this).owned_count())
    })?;
    Ok(vec![
        ("GenerateAsync", wrap_yielding.call(generate)?),
        ("GenerateRegionAsync", wrap_yielding.call(generate_region)?),
        ("Clear", wrap_yielding.call(clear)?),
        ("SetParameter", set_parameter),
        ("GetParameter", get_parameter),
        ("ClearParameter", clear_parameter),
        ("GetGeneratedBlockCount", blocks),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("TerrainGenerator"), 0, r#"
function GenerateAsync(self): number
function GenerateRegionAsync(self, cframe: CFrame, size: Vector3): number
function Clear(self): number
function SetParameter(self, name: string, value: number | boolean | Vector3 | Vector2 | Color3 | Material | string | nil): ()
function GetParameter(self, name: string): any
function ClearParameter(self, name: string): ()
function GetGeneratedBlockCount(self): number
Progress: GameBindableInput<(number, number)>
Generated: GameBindableInput<(number, number)>
"#);
