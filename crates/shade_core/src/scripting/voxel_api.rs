use bevy::math::{Vec2, Vec3};
use mlua::{FromLua, Function, Lua, Table, Thread};

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::datatypes::Vector3;
use crate::enums::VoxelShape;
use crate::instance::voxel::{BladeModifierState, GraphBlades, GraphLayer, GraphWaves, VOXEL_CHUNK, VOXEL_GRAPH, VoxelChunkState, VoxelGraphState, VoxelServiceState, WaveModifierState, resolve_waves};
use crate::instance::{Instance, Variant, WeakInstance};
use crate::voxel::field::{MAX_WAVE_DETAIL, PaletteEntry, SharedField, VoxelField, WaveLayer, WaveSource};
use crate::voxel::shape::{ChunkSpec, DrawPlan, LayerRule, Shape};

const MAX_LINKS: usize = 4096;

struct ChunkDraft {
    spec: ChunkSpec,
    entry: PaletteEntry,
    layers: Vec<(PaletteEntry, LayerRule)>,
}

struct PlanDraft {
    chunks: Vec<ChunkDraft>,
    links: Vec<(usize, usize, f32)>,
}

impl PlanDraft {
    fn resolve(self, field: &mut VoxelField) -> DrawPlan {
        let chunks = self
            .chunks
            .into_iter()
            .map(|draft| {
                let mut spec = draft.spec;
                spec.palette = field.palette_index(draft.entry);
                spec.layers = draft
                    .layers
                    .into_iter()
                    .map(|(entry, mut rule)| {
                        rule.palette = field.palette_index(entry);
                        rule
                    })
                    .collect();
                spec
            })
            .collect();
        DrawPlan { chunks, links: self.links }
    }
}

fn shape_of(shape: VoxelShape) -> Shape {
    match shape {
        VoxelShape::Block => Shape::Block,
        VoxelShape::Ball => Shape::Ball,
        VoxelShape::Cylinder => Shape::Cylinder,
        VoxelShape::Wedge => Shape::Wedge,
        VoxelShape::Terrain => Shape::Terrain,
    }
}

fn wave_sources(chunk: &Instance, rules: &[GraphWaves]) -> Option<Vec<WaveSource>> {
    if let Some(rule) = rules.iter().rev().find(|rule| rule.chunk.upgrade().as_ref() == Some(chunk)) {
        return Some(rule.sources.clone());
    }
    let modifiers: Vec<Instance> = chunk.children().into_iter().filter(|child| child.class_name() == "WaveModifier").collect();
    if !modifiers.iter().any(|modifier| modifier.with_state(|state: &WaveModifierState| state.enabled).unwrap_or(false)) {
        return None;
    }
    Some(modifiers.iter().map(|modifier| WaveSource::Modifier(WeakInstance::from(Some(modifier)))).collect())
}

fn blades_for(chunk: &Instance, material: &WeakInstance, rules: &[GraphBlades]) -> WeakInstance {
    let own: Vec<&GraphBlades> = rules.iter().filter(|rule| rule.chunk.upgrade().as_ref() == Some(chunk)).collect();
    if !own.is_empty() {
        return own
            .iter()
            .find(|rule| rule.material.upgrade().is_none() || rule.material == *material)
            .map(|rule| rule.blades.clone())
            .unwrap_or_default();
    }
    chunk
        .children()
        .iter()
        .find(|child| child.with_state(|state: &BladeModifierState| state.enabled).unwrap_or(false))
        .map(|child| WeakInstance::from(Some(child)))
        .unwrap_or_default()
}

fn draft_of(chunk: &Instance, layers: &[GraphLayer], rules: &[GraphBlades], waves: &[GraphWaves]) -> mlua::Result<ChunkDraft> {
    let state = chunk.with_state(|state: &VoxelChunkState| state.clone()).ok_or_else(|| mlua::Error::runtime(format!("expected a VoxelChunk, got {}", chunk.class_name())))?;
    let sources = wave_sources(chunk, waves);
    let water = sources.is_some();
    let wave_sources = sources.unwrap_or_default();
    let wave = resolve_waves(&wave_sources);
    let entry = PaletteEntry { material: state.material.clone(), wave, can_collide: state.can_collide, blades: blades_for(chunk, &state.material, rules), water, wave_sources: wave_sources.clone(), ..PaletteEntry::default() };
    let spec = ChunkSpec {
        center: state.position.to_vec3(),
        size: state.size.to_vec3().max(Vec3::splat(0.1)),
        shape: shape_of(state.shape),
        smoothness: state.smoothness,
        jaggedness: state.jaggedness,
        seed: state.seed as u32,
        palette: 0,
        layers: Vec::new(),
    };
    let layers = layers
        .iter()
        .filter(|layer| layer.chunk.upgrade().as_ref() == Some(chunk))
        .map(|layer| (PaletteEntry { material: layer.material.clone(), wave, can_collide: state.can_collide, blades: blades_for(chunk, &layer.material, rules), water, wave_sources: wave_sources.clone(), ..PaletteEntry::default() }, layer.rule.clone()))
        .collect();
    Ok(ChunkDraft { spec, entry, layers })
}

fn plan_of(target: &Instance) -> mlua::Result<PlanDraft> {
    if target.class_name() == "VoxelChunk" {
        return Ok(PlanDraft { chunks: vec![draft_of(target, &[], &[], &[])?], links: Vec::new() });
    }
    let state = target.with_state(|state: &VoxelGraphState| state.clone()).ok_or_else(|| mlua::Error::runtime(format!("Draw expects a VoxelChunk or a VoxelGraph, got {}", target.class_name())))?;
    let members: Vec<Instance> = state.members.iter().filter_map(WeakInstance::upgrade).filter(|chunk| !chunk.is_destroyed()).collect();
    let mut chunks = Vec::with_capacity(members.len());
    for member in &members {
        chunks.push(draft_of(member, &state.layers, &state.blades, &state.waves)?);
    }
    let index_of = |weak: &WeakInstance| weak.upgrade().and_then(|chunk| members.iter().position(|member| *member == chunk));
    let links = state.links.iter().filter_map(|(a, b, blend)| Some((index_of(a)?, index_of(b)?, *blend))).collect();
    Ok(PlanDraft { chunks, links })
}

fn service_field(service: &Instance) -> mlua::Result<SharedField> {
    service.with_state(|state: &VoxelServiceState| state.field.clone()).ok_or_else(|| mlua::Error::runtime("expected VoxelService"))
}

fn field_of_chunk(chunk: &Instance) -> mlua::Result<SharedField> {
    let service = chunk
        .ancestors()
        .find(|ancestor| ancestor.class_name() == "VoxelService")
        .or_else(|| chunk.ancestors().last().and_then(|root| root.find_first_child_of_class("VoxelService")))
        .ok_or_else(|| mlua::Error::runtime(format!("{} must be inside the game to draw; use VoxelService:Draw", chunk.class_name())))?;
    service_field(&service)
}

fn run_edit(lua: &Lua, thread: Thread, field: SharedField, work: impl FnOnce(&mut VoxelField) -> Result<ResumeArgs, String> + Send + 'static) -> mlua::Result<bool> {
    let remote = runtime_handle(lua)?.scheduler.remote();
    crate::tasks::spawn_blocking(move || {
        let result = {
            let mut field = field.write();
            work(&mut field)
        };
        let args = match result {
            Ok(args) => ResumeArgs::success(args),
            Err(message) => ResumeArgs::Failure(message),
        };
        remote.resume(thread, args);
    });
    Ok(false)
}

fn draw(lua: &Lua, thread: Thread, field: SharedField, plan: PlanDraft) -> mlua::Result<bool> {
    run_edit(lua, thread, field, move |field| {
        let plan = plan.resolve(field);
        let Some((low, high)) = plan.bounds() else {
            return Ok(ResumeArgs::Variants(Vec::new()));
        };
        let smoothing = plan.merge_smoothing();
        field.union(low, high, smoothing, |point| plan.sample(point)).map_err(|error| format!("Draw failed: {error}"))?;
        Ok(ResumeArgs::Variants(Vec::new()))
    })
}

fn material_entry(material: Option<Instance>) -> mlua::Result<Option<WeakInstance>> {
    match material {
        Some(material) if material.class_name() != "Material" => Err(mlua::Error::runtime(format!("expected a Material, got {}", material.class_name()))),
        Some(material) => Ok(Some(WeakInstance::from(Some(&material)))),
        None => Ok(None),
    }
}

fn query<R: Send + 'static>(
    lua: &Lua,
    thread: Thread,
    field: SharedField,
    reader: impl FnOnce(&VoxelField) -> R + Send + 'static,
    finish: impl FnOnce(R) -> Vec<Variant> + Send + 'static,
) -> mlua::Result<(bool, mlua::MultiValue)> {
    if let Some(guard) = field.try_read() {
        let values = finish(reader(&guard));
        drop(guard);
        return Ok((true, super::convert::variants_to_multi(lua, values)?));
    }
    let remote = runtime_handle(lua)?.scheduler.remote();
    crate::tasks::spawn_blocking(move || {
        let values = finish(reader(&field.read()));
        remote.resume(thread, ResumeArgs::success(ResumeArgs::Variants(values)));
    });
    Ok((false, mlua::MultiValue::new()))
}

fn material_instance(field: &VoxelField, id: Option<u8>) -> Variant {
    Variant::Instance(id.and_then(|id| field.palette().get(id as usize)).and_then(|entry| entry.material.upgrade()))
}

pub fn service_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let new_chunk = lua.create_function(|_, (this, position, size): (Instance, Vector3, Vector3)| {
        let chunk = Instance::new_of(&VOXEL_CHUNK);
        chunk.update_state(|state: &mut VoxelChunkState| {
            state.position = position;
            state.size = size;
        });
        chunk.set_parent(Some(&this)).map_err(|error| mlua::Error::runtime(error.to_string()))?;
        Ok(chunk)
    })?;
    let new_graph = lua.create_function(|_, this: Instance| {
        let graph = Instance::new_of(&VOXEL_GRAPH);
        graph.set_parent(Some(&this)).map_err(|error| mlua::Error::runtime(error.to_string()))?;
        Ok(graph)
    })?;
    let draw_target = lua.create_function(|lua, (thread, this, target): (Thread, Instance, Instance)| {
        let field = service_field(&this)?;
        let plan = plan_of(&target)?;
        draw(lua, thread, field, plan)
    })?;
    let remove = lua.create_function(|lua, (thread, this, position, size): (Thread, Instance, Vector3, Vector3)| {
        let field = service_field(&this)?;
        let center = position.to_vec3();
        let half = (size.to_vec3() * 0.5).abs();
        run_edit(lua, thread, field, move |field| {
            field
                .subtract(center - half - Vec3::ONE, center + half + Vec3::ONE, |point| {
                    let q = (point - center).abs() - half;
                    Some(q.max(Vec3::ZERO).length() + q.max_element().min(0.0))
                })
                .map_err(|error| format!("Remove failed: {error}"))?;
            Ok(ResumeArgs::Variants(Vec::new()))
        })
    })?;
    let warp = lua.create_function(|lua, (thread, this, position, radius, amount, material): (Thread, Instance, Vector3, f32, f32, Option<Instance>)| {
        let field = service_field(&this)?;
        let material = material_entry(material)?;
        let center = position.to_vec3();
        run_edit(lua, thread, field, move |field| {
            let palette = material.map(|material| field.palette_index(PaletteEntry { material, ..PaletteEntry::default() }));
            field.warp(center, radius, amount, palette).map_err(|error| format!("Warp failed: {error}"))?;
            Ok(ResumeArgs::Variants(Vec::new()))
        })
    })?;
    let smooth = lua.create_function(|lua, (thread, this, position, radius, strength): (Thread, Instance, Vector3, f32, Option<f32>)| {
        let field = service_field(&this)?;
        let center = position.to_vec3();
        run_edit(lua, thread, field, move |field| {
            field.smooth(center, radius, strength.unwrap_or(0.5)).map_err(|error| format!("Smooth failed: {error}"))?;
            Ok(ResumeArgs::Variants(Vec::new()))
        })
    })?;
    let clear = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        let field = service_field(&this)?;
        run_edit(lua, thread, field, |field| {
            field.clear();
            Ok(ResumeArgs::Variants(Vec::new()))
        })
    })?;
    let replace_material = lua.create_function(|lua, (thread, this, from, to): (Thread, Instance, Instance, Option<Instance>)| {
        let field = service_field(&this)?;
        let from = material_entry(Some(from))?.unwrap_or_default();
        let to = material_entry(to)?.unwrap_or_default();
        run_edit(lua, thread, field, move |field| Ok(ResumeArgs::Variants(vec![Variant::Number(field.replace_material(&from, &to) as f64)])))
    })?;
    let get_material = lua.create_function(|lua, (thread, this, position): (Thread, Instance, Vector3)| {
        let field = service_field(&this)?;
        let point = position.to_vec3();
        query(lua, thread, field, move |field| material_instance(field, field.material_at(point)), |value| vec![value])
    })?;
    let water_level = lua.create_function(|lua, (thread, this, position): (Thread, Instance, Vector3)| {
        let field = service_field(&this)?;
        let point = position.to_vec3();
        let now = crate::voxel::field::wave_clock();
        query(lua, thread, field, move |field| field.water_surface(point, now), |level| vec![level.map(|level| Variant::Number(level as f64)).unwrap_or(Variant::Nil)])
    })?;
    let is_solid = lua.create_function(|lua, (thread, this, position): (Thread, Instance, Vector3)| {
        let field = service_field(&this)?;
        let point = position.to_vec3();
        query(lua, thread, field, move |field| field.density_at(point) < 0.0, |solid| vec![Variant::Bool(solid)])
    })?;
    let raycast = lua.create_function(|lua, (thread, this, origin, direction): (Thread, Instance, Vector3, Vector3)| {
        let field = service_field(&this)?;
        let origin = origin.to_vec3();
        let direction = direction.to_vec3();
        query(
            lua,
            thread,
            field,
            move |field| {
                field.raycast(origin, direction, direction.length()).map(|(distance, normal)| {
                    let position = origin + direction.normalize_or_zero() * distance;
                    (position, normal, material_instance(field, field.material_at(position - normal * field.voxel_size() * 0.5)))
                })
            },
            |hit| match hit {
                Some((position, normal, material)) => vec![Variant::Vector3(Vector3::from_vec3(position)), Variant::Vector3(Vector3::from_vec3(normal)), material],
                None => vec![Variant::Nil],
            },
        )
    })?;
    let add_foam = lua.create_function(|_, (_this, position, radius, amount): (Instance, Vector3, f32, Option<f32>)| {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(mlua::Error::runtime("radius must be a positive number"));
        }
        crate::voxel::foam::queue(crate::voxel::foam::FoamStamp::circle(position.to_vec3(), radius.min(64.0), amount.unwrap_or(1.0).clamp(0.0, 4.0)));
        Ok(())
    })?;
    let get_foam = lua.create_function(|_, (_this, position): (Instance, Vector3)| Ok(crate::voxel::foam::sample(position.to_vec3()) as f64))?;
    Ok(vec![
        ("NewChunk", new_chunk),
        ("AddFoam", add_foam),
        ("GetFoam", get_foam),
        ("NewGraph", new_graph),
        ("Draw", wrap_yielding.call(draw_target)?),
        ("Remove", wrap_yielding.call(remove)?),
        ("Warp", wrap_yielding.call(warp)?),
        ("Smooth", wrap_yielding.call(smooth)?),
        ("Clear", wrap_yielding.call(clear)?),
        ("ReplaceMaterial", wrap_yielding.call(replace_material)?),
        ("GetMaterial", wrap_yielding.call(get_material)?),
        ("IsSolid", wrap_yielding.call(is_solid)?),
        ("GetWaterLevel", wrap_yielding.call(water_level)?),
        ("Raycast", wrap_yielding.call(raycast)?),
    ])
}

pub fn chunk_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let draw_self = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        let field = field_of_chunk(&this)?;
        let plan = plan_of(&this)?;
        draw(lua, thread, field, plan)
    })?;
    Ok(vec![("Draw", wrap_yielding.call(draw_self)?)])
}

fn chunk_argument(value: &Instance) -> mlua::Result<()> {
    if value.class_name() == "VoxelChunk" { Ok(()) } else { Err(mlua::Error::runtime(format!("expected a VoxelChunk, got {}", value.class_name()))) }
}

fn wave_source(lua: &Lua, value: mlua::Value) -> mlua::Result<WaveSource> {
    if let mlua::Value::Table(table) = value {
        let number = |key: &str, default: f32| -> mlua::Result<f32> {
            let value = table.get::<Option<f32>>(key)?.unwrap_or(default);
            if value.is_finite() { Ok(value) } else { Err(mlua::Error::runtime(format!("wave {key} must be a finite number"))) }
        };
        let direction = table.get::<Option<Vector3>>("Direction")?.unwrap_or(Vector3::new(1.0, 0.0, 0.0));
        return Ok(WaveSource::Layer(WaveLayer {
            amplitude: number("Amplitude", 0.5)?.clamp(0.0, 100.0),
            wavelength: number("Wavelength", 12.0)?.clamp(0.1, 10000.0),
            speed: number("Speed", 4.0)?.clamp(-1000.0, 1000.0),
            direction: Vec2::new(direction.x, direction.z),
            choppiness: number("Choppiness", 0.6)?.clamp(0.0, 1.0),
            detail: number("Detail", 1.0)?.round().clamp(1.0, MAX_WAVE_DETAIL as f32) as u32,
            phase: number("Phase", 0.0)?,
        }));
    }
    let instance = Instance::from_lua(value, lua).map_err(|_| mlua::Error::runtime("expected a WaveModifier or a wave table"))?;
    if instance.class_name() != "WaveModifier" {
        return Err(mlua::Error::runtime(format!("expected a WaveModifier or a wave table, got {}", instance.class_name())));
    }
    Ok(WaveSource::Modifier(WeakInstance::from(Some(&instance))))
}

fn rule_of(rules: Option<Table>) -> mlua::Result<LayerRule> {
    let mut rule = LayerRule::default();
    if let Some(rules) = rules {
        let number = |key: &str| -> mlua::Result<Option<f32>> { rules.get::<Option<f32>>(key) };
        if let Some(value) = number("MinHeight")? {
            rule.min_height = value;
        }
        if let Some(value) = number("MaxHeight")? {
            rule.max_height = value;
        }
        if let Some(value) = number("MinSlope")? {
            rule.min_slope = value;
        }
        if let Some(value) = number("MaxSlope")? {
            rule.max_slope = value;
        }
        if let Some(value) = number("Depth")? {
            rule.depth = value.max(0.0);
        }
        if let Some(value) = number("Blend")? {
            rule.blend = value.max(0.0);
        }
    }
    Ok(rule)
}

fn add_member(state: &mut VoxelGraphState, chunk: &Instance) {
    let weak = WeakInstance::from(Some(chunk));
    if !state.members.contains(&weak) {
        state.members.push(weak);
    }
}

pub fn graph_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let add = lua.create_function(|_, (this, chunk): (Instance, Instance)| {
        chunk_argument(&chunk)?;
        this.update_state(|state: &mut VoxelGraphState| add_member(state, &chunk));
        Ok(())
    })?;
    let link = lua.create_function(|_, (this, a, b, blend): (Instance, Instance, Instance, Option<f32>)| {
        chunk_argument(&a)?;
        chunk_argument(&b)?;
        if a == b {
            return Err(mlua::Error::runtime("cannot link a chunk to itself"));
        }
        let blend = blend.unwrap_or(2.0).max(0.0);
        let stored = this.update_state(|state: &mut VoxelGraphState| {
            add_member(state, &a);
            add_member(state, &b);
            let (wa, wb) = (WeakInstance::from(Some(&a)), WeakInstance::from(Some(&b)));
            if let Some(existing) = state.links.iter_mut().find(|(first, second, _)| (*first == wa && *second == wb) || (*first == wb && *second == wa)) {
                existing.2 = blend;
                return true;
            }
            if state.links.len() >= MAX_LINKS {
                return false;
            }
            state.links.push((wa, wb, blend));
            true
        });
        if stored == Some(true) { Ok(()) } else { Err(mlua::Error::runtime(format!("a VoxelGraph holds at most {MAX_LINKS} links"))) }
    })?;
    let unlink = lua.create_function(|_, (this, a, b): (Instance, Instance, Instance)| {
        let (wa, wb) = (WeakInstance::from(Some(&a)), WeakInstance::from(Some(&b)));
        this.update_state(|state: &mut VoxelGraphState| state.links.retain(|(first, second, _)| !((*first == wa && *second == wb) || (*first == wb && *second == wa))));
        Ok(())
    })?;
    let layer = lua.create_function(|_, (this, chunk, material, rules): (Instance, Instance, Instance, Option<Table>)| {
        chunk_argument(&chunk)?;
        let material = material_entry(Some(material))?.unwrap_or_default();
        let rule = rule_of(rules)?;
        this.update_state(|state: &mut VoxelGraphState| {
            add_member(state, &chunk);
            state.layers.push(GraphLayer { chunk: WeakInstance::from(Some(&chunk)), material, rule });
        });
        Ok(())
    })?;
    let clear_layers = lua.create_function(|_, (this, chunk): (Instance, Option<Instance>)| {
        let target = chunk.as_ref().map(|chunk| WeakInstance::from(Some(chunk)));
        this.update_state(|state: &mut VoxelGraphState| state.layers.retain(|layer| target.as_ref().is_some_and(|target| layer.chunk != *target)));
        Ok(())
    })?;
    let blades = lua.create_function(|_, (this, chunk, blades, rules): (Instance, Instance, Instance, Option<Table>)| {
        chunk_argument(&chunk)?;
        if blades.class_name() != "BladeModifier" {
            return Err(mlua::Error::runtime(format!("expected a BladeModifier, got {}", blades.class_name())));
        }
        let material = match rules {
            Some(rules) => material_entry(rules.get::<Option<Instance>>("Material")?)?.unwrap_or_default(),
            None => WeakInstance::new(),
        };
        this.update_state(|state: &mut VoxelGraphState| {
            add_member(state, &chunk);
            state.blades.push(GraphBlades { chunk: WeakInstance::from(Some(&chunk)), blades: WeakInstance::from(Some(&blades)), material });
        });
        Ok(())
    })?;
    let waves = lua.create_function(|lua, (this, chunk, layers): (Instance, Instance, Table)| {
        chunk_argument(&chunk)?;
        let sources = layers.sequence_values::<mlua::Value>().map(|value| wave_source(lua, value?)).collect::<mlua::Result<Vec<_>>>()?;
        let target = WeakInstance::from(Some(&chunk));
        this.update_state(|state: &mut VoxelGraphState| {
            add_member(state, &chunk);
            state.waves.retain(|rule| rule.chunk != target);
            state.waves.push(GraphWaves { chunk: target.clone(), sources });
        });
        Ok(())
    })?;
    let clear_waves = lua.create_function(|_, (this, chunk): (Instance, Option<Instance>)| {
        let target = chunk.as_ref().map(|chunk| WeakInstance::from(Some(chunk)));
        this.update_state(|state: &mut VoxelGraphState| state.waves.retain(|rule| target.as_ref().is_some_and(|target| rule.chunk != *target)));
        Ok(())
    })?;
    let get_chunks = lua.create_function(|_, this: Instance| {
        Ok(this
            .with_state(|state: &VoxelGraphState| state.members.iter().filter_map(WeakInstance::upgrade).filter(|chunk| !chunk.is_destroyed()).collect::<Vec<_>>())
            .unwrap_or_default())
    })?;
    let draw_graph = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        let field = field_of_chunk(&this)?;
        let plan = plan_of(&this)?;
        draw(lua, thread, field, plan)
    })?;
    Ok(vec![
        ("Add", add),
        ("Link", link),
        ("Unlink", unlink),
        ("Layer", layer),
        ("ClearLayers", clear_layers),
        ("Blades", blades),
        ("Waves", waves),
        ("ClearWaves", clear_waves),
        ("GetChunks", get_chunks),
        ("Draw", wrap_yielding.call(draw_graph)?),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("VoxelService"), 0, r#"
function NewChunk(self, position: Vector3, size: Vector3): VoxelChunk
function NewGraph(self): VoxelGraph
function Draw(self, target: VoxelChunk | VoxelGraph): ()
function Remove(self, position: Vector3, size: Vector3): ()
function Warp(self, position: Vector3, radius: number, amount: number, material: Material?): ()
function Smooth(self, position: Vector3, radius: number, strength: number?): ()
function Clear(self): ()
function ReplaceMaterial(self, from: Material, to: Material?): number
function GetMaterial(self, position: Vector3): Material?
function IsSolid(self, position: Vector3): boolean
function GetWaterLevel(self, position: Vector3): number?
function AddFoam(self, position: Vector3, radius: number, amount: number?): ()
function GetFoam(self, position: Vector3): number
Splash: GameBindableInput<(BasePart, Vector3, number)>
function Raycast(self, origin: Vector3, direction: Vector3): (Vector3?, Vector3?, Material?)
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("VoxelChunk"), 0, r#"
function Draw(self): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("VoxelGraph"), 0, r#"
function Add(self, chunk: VoxelChunk): ()
function Link(self, a: VoxelChunk, b: VoxelChunk, blend: number?): ()
function Unlink(self, a: VoxelChunk, b: VoxelChunk): ()
function Layer(self, chunk: VoxelChunk, material: Material, rules: { MinHeight: number?, MaxHeight: number?, MinSlope: number?, MaxSlope: number?, Depth: number?, Blend: number? }?): ()
function ClearLayers(self, chunk: VoxelChunk?): ()
function Blades(self, chunk: VoxelChunk, blades: BladeModifier, rules: { Material: Material? }?): ()
function Waves(self, chunk: VoxelChunk, waves: { WaveModifier | { Amplitude: number?, Wavelength: number?, Speed: number?, Direction: Vector3?, Choppiness: number?, Detail: number?, Phase: number? } }): ()
function ClearWaves(self, chunk: VoxelChunk?): ()
function GetChunks(self): { VoxelChunk }
function Draw(self): ()
"#);
