use std::collections::HashSet;
use std::sync::LazyLock;

use bevy::math::{Vec2, Vec3};
use mlua::{Function, Lua, MultiValue, Table, Thread, Value};
use parking_lot::Mutex;

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::datatypes::{CFrame, Color3, Vector2, Vector3};
use crate::editable::image::{Combine, Pixels};
use crate::editable::mesh::Geometry;
use crate::enums::{ImageCombineType, ShadeEnum};
use crate::instance::editable::{EDITABLE_IMAGE, EDITABLE_MESH, image_pixels};
use crate::instance::gui::{GuiObjectState, IMAGE_LABEL};
use crate::instance::parts::{BasePartState, MESH_PART};
use crate::instance::{Instance, Variant, WeakInstance};

#[derive(Default)]
struct Dirty {
    order: Vec<WeakInstance>,
    queued: HashSet<usize>,
}

static DIRTY: LazyLock<Mutex<Dirty>> = LazyLock::new(|| Mutex::new(Dirty::default()));

pub fn flush_meshes() {
    let pending = {
        let mut dirty = DIRTY.lock();
        if dirty.order.is_empty() {
            return;
        }
        dirty.queued.clear();
        std::mem::take(&mut dirty.order)
    };
    for weak in pending {
        if let Some(instance) = weak.upgrade().filter(|instance| !instance.is_destroyed()) {
            crate::editable::mesh::commit(&instance);
        }
    }
}

fn take_pending(instance: &Instance) -> bool {
    let mut dirty = DIRTY.lock();
    if !dirty.queued.remove(&instance.ptr_id()) {
        return false;
    }
    let target = instance.downgrade();
    dirty.order.retain(|weak| *weak != target);
    true
}

fn touch(instance: &Instance) {
    let mut dirty = DIRTY.lock();
    if dirty.queued.insert(instance.ptr_id()) {
        dirty.order.push(WeakInstance::from(Some(instance)));
    }
}

fn edit<R>(this: &Instance, action: impl FnOnce(&mut Geometry) -> R) -> R {
    let geometry = crate::editable::mesh::geometry(this);
    let result = action(&mut geometry.write());
    touch(this);
    result
}

fn view<R>(this: &Instance, action: impl FnOnce(&Geometry) -> R) -> R {
    let geometry = crate::editable::mesh::geometry(this);
    let result = action(&geometry.read());
    result
}

fn missing(id: u32) -> mlua::Error {
    mlua::Error::runtime(format!("vertex {id} does not exist"))
}

fn v3(vector: Vec3) -> Vector3 {
    Vector3::from_vec3(vector)
}

pub fn editable_mesh_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("AddVertex", lua.create_function(|_, (this, position): (Instance, Vector3)| edit(&this, |geometry| geometry.add_vertex(position.to_vec3())).map_err(mlua::Error::runtime))?),
        ("RemoveVertex", lua.create_function(|_, (this, id): (Instance, u32)| Ok(edit(&this, |geometry| geometry.remove_vertex(id))))?),
        ("AddTriangle", lua.create_function(|_, (this, a, b, c): (Instance, u32, u32, u32)| edit(&this, |geometry| geometry.add_face([a, b, c])).map_err(mlua::Error::runtime))?),
        ("RemoveFace", lua.create_function(|_, (this, id): (Instance, u32)| Ok(edit(&this, |geometry| geometry.remove_face(id))))?),
        ("RemoveUnused", lua.create_function(|_, this: Instance| Ok(edit(&this, |geometry| geometry.remove_unused())))?),
        ("Clear", lua.create_function(|_, this: Instance| Ok(edit(&this, Geometry::clear)))?),
        ("ResetNormals", lua.create_function(|_, this: Instance| Ok(edit(&this, Geometry::reset_normals)))?),
        ("GetVertices", lua.create_function(|_, this: Instance| Ok(view(&this, Geometry::vertex_ids)))?),
        ("GetFaces", lua.create_function(|_, this: Instance| Ok(view(&this, Geometry::face_ids)))?),
        (
            "GetPosition",
            lua.create_function(|_, (this, id): (Instance, u32)| view(&this, |geometry| geometry.vertex(id).map(|vertex| v3(vertex.position))).ok_or_else(|| missing(id)))?,
        ),
        (
            "SetPosition",
            lua.create_function(|_, (this, id, position): (Instance, u32, Vector3)| {
                edit(&this, |geometry| geometry.vertex_mut(id).map(|vertex| vertex.position = position.to_vec3())).ok_or_else(|| missing(id))
            })?,
        ),
        (
            "GetNormal",
            lua.create_function(|_, (this, id): (Instance, u32)| view(&this, |geometry| geometry.vertex(id).map(|vertex| vertex.normal.map(v3))).ok_or_else(|| missing(id)))?,
        ),
        (
            "SetNormal",
            lua.create_function(|_, (this, id, normal): (Instance, u32, Option<Vector3>)| {
                edit(&this, |geometry| geometry.vertex_mut(id).map(|vertex| vertex.normal = normal.and_then(|normal| normal.to_vec3().try_normalize()))).ok_or_else(|| missing(id))
            })?,
        ),
        (
            "GetUV",
            lua.create_function(|_, (this, id): (Instance, u32)| view(&this, |geometry| geometry.vertex(id).map(|vertex| Vector2::new(vertex.uv.x, vertex.uv.y))).ok_or_else(|| missing(id)))?,
        ),
        (
            "SetUV",
            lua.create_function(|_, (this, id, uv): (Instance, u32, Vector2)| {
                edit(&this, |geometry| geometry.vertex_mut(id).map(|vertex| vertex.uv = Vec2::new(uv.x, uv.y))).ok_or_else(|| missing(id))
            })?,
        ),
        (
            "GetColor",
            lua.create_function(|_, (this, id): (Instance, u32)| {
                view(&this, |geometry| geometry.vertex(id).map(|vertex| (Color3::new(vertex.color[0], vertex.color[1], vertex.color[2]), vertex.color[3]))).ok_or_else(|| missing(id))
            })?,
        ),
        (
            "SetColor",
            lua.create_function(|_, (this, id, color, alpha): (Instance, u32, Color3, Option<f32>)| {
                edit(&this, |geometry| geometry.vertex_mut(id).map(|vertex| vertex.color = [color.r, color.g, color.b, alpha.unwrap_or(1.0).clamp(0.0, 1.0)])).ok_or_else(|| missing(id))
            })?,
        ),
        (
            "GetFaceVertices",
            lua.create_function(|_, (this, id): (Instance, u32)| view(&this, |geometry| geometry.face(id).map(|corners| corners.to_vec())).ok_or_else(|| mlua::Error::runtime(format!("face {id} does not exist"))))?,
        ),
        (
            "SetFaceVertices",
            lua.create_function(|_, (this, id, corners): (Instance, u32, Vec<u32>)| {
                let corners: [u32; 3] = corners.try_into().map_err(|_| mlua::Error::runtime("a face needs exactly three vertex ids"))?;
                edit(&this, |geometry| geometry.set_face(id, corners)).map_err(mlua::Error::runtime)
            })?,
        ),
        ("GetAdjacentFaces", lua.create_function(|_, (this, id): (Instance, u32)| Ok(view(&this, |geometry| geometry.adjacent_faces(id))))?),
        ("GetAdjacentVertices", lua.create_function(|_, (this, id): (Instance, u32)| Ok(view(&this, |geometry| geometry.adjacent_vertices(id))))?),
        ("FindClosestVertex", lua.create_function(|_, (this, point): (Instance, Vector3)| Ok(view(&this, |geometry| geometry.closest_vertex(point.to_vec3()))))?),
        (
            "FindVerticesWithinSphere",
            lua.create_function(|_, (this, center, radius): (Instance, Vector3, f32)| Ok(view(&this, |geometry| geometry.within_sphere(center.to_vec3(), radius))))?,
        ),
        (
            "FindClosestPointOnSurface",
            lua.create_function(|_, (this, point): (Instance, Vector3)| {
                Ok(match view(&this, |geometry| geometry.closest_point(point.to_vec3())) {
                    Some((face, closest, weights)) => (Some(face), Some(v3(closest)), Some(v3(weights))),
                    None => (None, None, None),
                })
            })?,
        ),
        (
            "RaycastLocal",
            lua.create_function(|_, (this, origin, direction): (Instance, Vector3, Vector3)| {
                Ok(match view(&this, |geometry| geometry.raycast(origin.to_vec3(), direction.to_vec3())) {
                    Some((face, point, weights, _)) => (Some(face), Some(v3(point)), Some(v3(weights))),
                    None => (None, None, None),
                })
            })?,
        ),
        (
            "GetSize",
            lua.create_function(|_, this: Instance| Ok(view(&this, |geometry| geometry.bounds().map(|(low, high)| v3(high - low)).unwrap_or(Vector3::ZERO))))?,
        ),
        (
            "GetCenter",
            lua.create_function(|_, this: Instance| Ok(view(&this, |geometry| geometry.bounds().map(|(low, high)| v3((low + high) * 0.5)).unwrap_or(Vector3::ZERO))))?,
        ),
        (
            "ToMesh",
            super::async_function(lua, |(this,): (Instance,)| async move {
                crate::tasks::spawn_blocking(move || {
                    let copy = view(&this, Geometry::clone);
                    let state = this.with_state(|state: &BasePartState| state.clone()).unwrap_or_default();
                    let part = Instance::new_of(&MESH_PART);
                    part.set_name_raw(this.name());
                    part.update_state(|target: &mut BasePartState| *target = state);
                    crate::editable::mesh::adopt(&part, copy);
                    part
                })
                .await
                .map_err(mlua::Error::external)
            })?,
        ),
    ])
}

fn editable_from_mesh(source: &Instance, geometry: Geometry) -> Instance {
    let editable = Instance::new_of(&EDITABLE_MESH);
    editable.set_name_raw(source.name());
    if let Some(state) = source.with_state(|state: &BasePartState| state.clone()) {
        editable.update_state(|target: &mut BasePartState| {
            *target = state;
            target.set_mesh_id(String::new());
        });
    }
    crate::editable::mesh::adopt(&editable, geometry);
    editable
}

fn triangles_of(data: &crate::mesh::MeshData, placement: Option<(CFrame, Vec3)>) -> Vec<[Vec3; 4]> {
    let (cframe, scale) = placement.unwrap_or((CFrame::IDENTITY, Vec3::ONE));
    let corner = |index: u32| data.positions.get(index as usize).map(|position| Vec3::from_array(*position) * scale);
    data.indices
        .chunks_exact(3)
        .filter_map(|triangle| {
            let [a, b, c] = [corner(triangle[0])?, corner(triangle[1])?, corner(triangle[2])?];
            let place = |point: Vec3| cframe.position + cframe.rotation * point;
            Some([place(a), place(b), place(c), (cframe.rotation * (b - a).cross(c - a)).normalize_or_zero()])
        })
        .collect()
}

fn mesh_triangles(this: &Instance, pending: bool, root: Option<&crate::vfs::Vfs>, mesh_space: bool) -> Result<Vec<[Vec3; 4]>, String> {
    if this.is_a("EditableMesh") {
        crate::editable::mesh::geometry(this);
        if pending {
            crate::editable::mesh::commit(this);
        }
    }
    let mesh_id = this.with_state(|state: &BasePartState| state.mesh_id.clone()).unwrap_or_default();
    let data = crate::mesh::registered_mesh(&mesh_id)
        .or_else(|| {
            let (path, name) = crate::mesh::split_mesh_id(&mesh_id);
            crate::mesh::load_blocking(&root?.absolute(path)).ok().and_then(|model| crate::mesh::resolve_mesh(&model, name))
        })
        .ok_or_else(|| format!("could not load the mesh {mesh_id}"))?;
    let native = data.size;
    let placement = this
        .with_state(|state: &BasePartState| {
            let natural = state.mesh_size == Vector3::ZERO && state.size == BasePartState::default().size;
            let size = if natural { native } else { state.size.to_vec3() };
            (state.cframe, size / native.max(Vec3::splat(1e-4)))
        })
        .unwrap_or((CFrame::IDENTITY, Vec3::ONE));
    Ok(triangles_of(&data, (!mesh_space).then_some(placement)))
}

fn triangle_list(lua: &Lua, triangles: Vec<[Vec3; 4]>) -> mlua::Result<Table> {
    let list = lua.create_table_with_capacity(triangles.len(), 0)?;
    for [a, b, c, normal] in triangles {
        let entry = lua.create_table_with_capacity(0, 4)?;
        entry.raw_set("A", v3(a))?;
        entry.raw_set("B", v3(b))?;
        entry.raw_set("C", v3(c))?;
        entry.raw_set("Normal", v3(normal))?;
        list.raw_push(entry)?;
    }
    Ok(list)
}

pub fn mesh_part_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let get_triangles = lua.create_function(|lua, (thread, this, mesh_space): (Thread, Instance, Option<bool>)| {
        let editable = this.is_a("EditableMesh");
        let mesh_id = this.with_state(|state: &BasePartState| state.mesh_id.clone()).unwrap_or_default();
        if !editable && mesh_id.is_empty() {
            return Ok((true, Some(lua.create_table()?)));
        }
        let pending = editable && take_pending(&this);
        let root = if editable { None } else { Some(super::asset_api::asset_root(lua)?) };
        let remote = runtime_handle(lua)?.scheduler.remote();
        let mesh_space = mesh_space.unwrap_or(false);
        crate::tasks::spawn_blocking(move || {
            let args = match mesh_triangles(&this, pending, root.as_ref(), mesh_space) {
                Ok(triangles) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| Ok(MultiValue::from_vec(vec![Value::Table(triangle_list(lua, triangles)?)]))))),
                Err(message) => ResumeArgs::Failure(message),
            };
            remote.resume(thread, args);
        });
        Ok((false, None))
    })?;
    let to_editable = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        let mesh_id = this.with_state(|state: &BasePartState| state.mesh_id.clone()).unwrap_or_default();
        if this.class_name() != "EditableMesh" && mesh_id.is_empty() {
            return Ok((true, Some(editable_from_mesh(&this, Geometry::default()))));
        }
        let root = if this.class_name() == "EditableMesh" || crate::mesh::registered_mesh(&mesh_id).is_some() { None } else { Some(super::asset_api::asset_root(lua)?) };
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            if this.class_name() == "EditableMesh" {
                let copy = view(&this, Geometry::clone);
                remote.resume(thread, ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(editable_from_mesh(&this, copy)))])));
                return;
            }
            let (path, name) = crate::mesh::split_mesh_id(&mesh_id);
            let loaded = crate::mesh::registered_mesh(&mesh_id).or_else(|| {
                let root = root.as_ref()?;
                crate::mesh::load_blocking(&root.absolute(path)).ok().and_then(|model| crate::mesh::resolve_mesh(&model, name))
            });
            let args = match loaded {
                Some(data) => {
                    let geometry = Geometry::from_mesh(&data);
                    ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(editable_from_mesh(&this, geometry)))]))
                }
                None => ResumeArgs::Failure(format!("could not load the mesh {mesh_id}")),
            };
            remote.resume(thread, args);
        });
        Ok((false, None))
    })?;
    Ok(vec![("ToEditable", wrap_yielding.call(to_editable)?), ("GetTriangles", wrap_yielding.call(get_triangles)?)])
}

fn combine_of(value: Option<Value>) -> mlua::Result<Combine> {
    let item = match value {
        None | Some(Value::Nil) => return Ok(Combine::BlendSourceOver),
        Some(value) => match super::convert::lua_to_variant(&value) {
            Variant::Enum(item) => ImageCombineType::from_item(item).ok_or_else(|| mlua::Error::runtime("expected an Enum.ImageCombineType item"))?,
            _ => return Err(mlua::Error::runtime("expected an Enum.ImageCombineType item")),
        },
    };
    Ok(match item {
        ImageCombineType::BlendSourceOver => Combine::BlendSourceOver,
        ImageCombineType::Overwrite => Combine::Overwrite,
        ImageCombineType::Add => Combine::Add,
        ImageCombineType::Multiply => Combine::Multiply,
    })
}

fn rgba(color: Color3, transparency: Option<f32>) -> [f32; 4] {
    [color.r, color.g, color.b, 1.0 - transparency.unwrap_or(0.0).clamp(0.0, 1.0)]
}

fn paint<R>(this: &Instance, action: impl FnOnce(&mut Pixels) -> R) -> R {
    let pixels = image_pixels(this);
    let mut guard = pixels.write();
    let result = action(&mut guard);
    guard.revision += 1;
    result
}

fn editable_image_of(source: &Instance, pixels: Pixels) -> Instance {
    let image = Instance::new_of(&EDITABLE_IMAGE);
    image.set_name_raw(source.name());
    if let Some(mut state) = source.with_state(|state: &GuiObjectState| state.clone()) {
        state.text = String::new();
        state.image = String::new();
        image.update_state(|target: &mut GuiObjectState| *target = state);
    }
    crate::editable::image::adopt(&image, pixels);
    image_pixels(&image);
    image
}

pub fn editable_image_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "DrawRectangle",
            lua.create_function(|_, (this, position, size, color, transparency, combine): (Instance, Vector2, Vector2, Color3, Option<f32>, Option<Value>)| {
                let combine = combine_of(combine)?;
                paint(&this, |pixels| pixels.rectangle(position.x, position.y, size.x, size.y, rgba(color, transparency), combine));
                Ok(())
            })?,
        ),
        (
            "DrawCircle",
            lua.create_function(|_, (this, center, radius, color, transparency, combine): (Instance, Vector2, f32, Color3, Option<f32>, Option<Value>)| {
                let combine = combine_of(combine)?;
                paint(&this, |pixels| pixels.circle(center.x, center.y, radius, rgba(color, transparency), combine));
                Ok(())
            })?,
        ),
        (
            "DrawLine",
            lua.create_function(
                |_, (this, from, to, color, transparency, combine, thickness): (Instance, Vector2, Vector2, Color3, Option<f32>, Option<Value>, Option<f32>)| {
                    let combine = combine_of(combine)?;
                    paint(&this, |pixels| pixels.line(from.x, from.y, to.x, to.y, thickness.unwrap_or(1.0), rgba(color, transparency), combine));
                    Ok(())
                },
            )?,
        ),
        (
            "DrawImage",
            lua.create_function(|_, (this, position, source, combine): (Instance, Vector2, Instance, Option<Value>)| {
                if source.class_name() != "EditableImage" {
                    return Err(mlua::Error::runtime(format!("expected an EditableImage, got {}", source.class_name())));
                }
                let combine = combine_of(combine)?;
                let copy = image_pixels(&source).read().clone();
                paint(&this, |pixels| pixels.image(position.x.round() as i64, position.y.round() as i64, &copy, combine));
                Ok(())
            })?,
        ),
        (
            "DrawText",
            lua.create_function(
                |_, (this, text, position, size, color, transparency, bold, combine): (Instance, String, Vector2, f32, Color3, Option<f32>, Option<bool>, Option<Value>)| {
                    let combine = combine_of(combine)?;
                    let (width, height) = paint(&this, |pixels| pixels.text(&text, position.x, position.y, size, rgba(color, transparency), bold.unwrap_or(false), combine));
                    Ok(Vector2::new(width, height))
                },
            )?,
        ),
        (
            "Fill",
            lua.create_function(|_, (this, color, transparency): (Instance, Color3, Option<f32>)| {
                paint(&this, |pixels| pixels.fill(rgba(color, transparency)));
                Ok(())
            })?,
        ),
        (
            "Clear",
            lua.create_function(|_, this: Instance| {
                paint(&this, |pixels| pixels.fill([0.0; 4]));
                Ok(())
            })?,
        ),
        (
            "GetPixel",
            lua.create_function(|_, (this, position): (Instance, Vector2)| {
                let pixels = image_pixels(&this);
                let color = pixels.read().get(position.x as i64, position.y as i64).ok_or_else(|| mlua::Error::runtime("that pixel is outside the image"))?;
                Ok((Color3::new(color[0], color[1], color[2]), 1.0 - color[3]))
            })?,
        ),
        (
            "SetPixel",
            lua.create_function(|_, (this, position, color, transparency): (Instance, Vector2, Color3, Option<f32>)| {
                paint(&this, |pixels| pixels.put(position.x as i64, position.y as i64, rgba(color, transparency), 1.0, Combine::Overwrite));
                Ok(())
            })?,
        ),
        (
            "ReadPixelsBuffer",
            lua.create_function(|lua, (this, position, size): (Instance, Vector2, Vector2)| {
                let pixels = image_pixels(&this);
                let bytes = pixels.read().read(position.x.max(0.0) as u32, position.y.max(0.0) as u32, size.x.max(0.0) as u32, size.y.max(0.0) as u32).map_err(mlua::Error::runtime)?;
                lua.create_buffer(bytes)
            })?,
        ),
        (
            "WritePixelsBuffer",
            lua.create_function(|_, (this, position, size, buffer): (Instance, Vector2, Vector2, mlua::Buffer)| {
                let bytes = buffer.to_vec();
                paint(&this, |pixels| pixels.write(position.x.max(0.0) as u32, position.y.max(0.0) as u32, size.x.max(0.0) as u32, size.y.max(0.0) as u32, &bytes)).map_err(mlua::Error::runtime)
            })?,
        ),
        (
            "Resize",
            lua.create_function(|_, (this, size): (Instance, Vector2)| {
                paint(&this, |pixels| pixels.resize(size.x.max(1.0) as u32, size.y.max(1.0) as u32));
                Ok(())
            })?,
        ),
        (
            "ToImage",
            lua.create_function(|_, this: Instance| {
                let copy = image_pixels(&this).read().clone();
                let label = Instance::new_of(&IMAGE_LABEL);
                label.set_name_raw(this.name());
                if let Some(state) = this.with_state(|state: &GuiObjectState| state.clone()) {
                    label.update_state(|target: &mut GuiObjectState| *target = state);
                }
                crate::editable::image::adopt(&label, copy);
                let path = crate::editable::image::path_for(label.uuid());
                label.update_state(|state: &mut GuiObjectState| state.image = path);
                Ok(label)
            })?,
        ),
    ])
}

pub fn image_label_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let to_editable = lua.create_function(|lua, (thread, this): (Thread, Instance)| {
        let image = this.with_state(|state: &GuiObjectState| state.image.clone()).unwrap_or_default();
        if let Some(pixels) = crate::editable::image::lookup(&image) {
            let copy = pixels.read().clone();
            return Ok((true, Some(editable_image_of(&this, copy))));
        }
        if image.trim().is_empty() {
            return Ok((true, Some(editable_image_of(&this, Pixels::new(256, 256)))));
        }
        let path = super::asset_api::asset_root(lua)?.absolute(image.trim());
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            let decoded = crate::pack::read(&path).map_err(|error| error.to_string()).and_then(|bytes| image::load_from_memory(&bytes).map_err(|error| error.to_string()));
            let args = match decoded {
                Ok(decoded) => {
                    let limit = crate::editable::image::MAX_SIDE;
                    let decoded = if decoded.width() > limit || decoded.height() > limit { decoded.resize(limit, limit, image::imageops::FilterType::Triangle) } else { decoded };
                    let rgba = decoded.to_rgba8();
                    let (width, height) = rgba.dimensions();
                    let pixels = Pixels::from_rgba(width, height, rgba.into_raw());
                    ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(editable_image_of(&this, pixels)))]))
                }
                Err(error) => ResumeArgs::Failure(format!("could not load {}: {error}", path.display())),
            };
            remote.resume(thread, args);
        });
        Ok((false, None))
    })?;
    Ok(vec![("ToEditable", wrap_yielding.call(to_editable)?)])
}

pub fn text_label_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![(
        "ToEditable",
        lua.create_function(|_, this: Instance| {
            let state = this.with_state(|state: &GuiObjectState| state.clone()).unwrap_or_default();
            let width = state.computed.size.x.max(1.0).round() as u32;
            let height = state.computed.size.y.max(1.0).round() as u32;
            let mut pixels = Pixels::new(width, height);
            let background = state.background_color;
            pixels.fill([background.r, background.g, background.b, 1.0 - state.background_transparency.clamp(0.0, 1.0)]);
            let color = [state.text_color.r, state.text_color.g, state.text_color.b, 1.0 - state.text_transparency.clamp(0.0, 1.0)];
            let bold = matches!(state.font_weight as u8, weight if weight >= 6);
            let mut probe = Pixels::new(1, 1);
            let (text_width, text_height) = probe.text(&state.text, 0.0, 0.0, state.text_size, [0.0; 4], bold, Combine::BlendSourceOver);
            let x = match state.text_x_alignment {
                crate::enums::TextXAlignment::Left => 0.0,
                crate::enums::TextXAlignment::Center => (width as f32 - text_width) * 0.5,
                crate::enums::TextXAlignment::Right => width as f32 - text_width,
            };
            let y = match state.text_y_alignment {
                crate::enums::TextYAlignment::Top => 0.0,
                crate::enums::TextYAlignment::Center => (height as f32 - text_height) * 0.5,
                crate::enums::TextYAlignment::Bottom => height as f32 - text_height,
            };
            pixels.text(&state.text, x, y, state.text_size, color, bold, Combine::BlendSourceOver);
            Ok(editable_image_of(&this, pixels))
        })?,
    )])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("EditableMesh"), 0, r#"
function AddVertex(self, position: Vector3): number
function RemoveVertex(self, vertex: number): boolean
function AddTriangle(self, a: number, b: number, c: number): number
function RemoveFace(self, face: number): boolean
function RemoveUnused(self): number
function Clear(self): ()
function ResetNormals(self): ()
function GetVertices(self): { number }
function GetFaces(self): { number }
function GetPosition(self, vertex: number): Vector3
function SetPosition(self, vertex: number, position: Vector3): ()
function GetNormal(self, vertex: number): Vector3?
function SetNormal(self, vertex: number, normal: Vector3?): ()
function GetUV(self, vertex: number): Vector2
function SetUV(self, vertex: number, uv: Vector2): ()
function GetColor(self, vertex: number): (Color3, number)
function SetColor(self, vertex: number, color: Color3, alpha: number?): ()
function GetFaceVertices(self, face: number): { number }
function SetFaceVertices(self, face: number, vertices: { number }): ()
function GetAdjacentFaces(self, vertex: number): { number }
function GetAdjacentVertices(self, vertex: number): { number }
function FindClosestVertex(self, point: Vector3): number?
function FindVerticesWithinSphere(self, center: Vector3, radius: number): { number }
function FindClosestPointOnSurface(self, point: Vector3): (number?, Vector3?, Vector3?)
function RaycastLocal(self, origin: Vector3, direction: Vector3): (number?, Vector3?, Vector3?)
function GetSize(self): Vector3
function GetCenter(self): Vector3
function ToMesh(self): MeshPart
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 52, r#"
export type MeshTriangle = {
    A: Vector3,
    B: Vector3,
    C: Vector3,
    Normal: Vector3,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("MeshPart"), 0, r#"
function ToEditable(self): EditableMesh
function GetTriangles(self, meshSpace: boolean?): { MeshTriangle }
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("ImageLabel"), 0, r#"
function ToEditable(self): EditableImage
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("TextLabel"), 0, r#"
function ToEditable(self): EditableImage
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("EditableImage"), 0, r#"
function DrawRectangle(self, position: Vector2, size: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()
function DrawCircle(self, center: Vector2, radius: number, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()
function DrawLine(self, from: Vector2, to: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?, thickness: number?): ()
function DrawImage(self, position: Vector2, image: EditableImage, combineType: EnumImageCombineType?): ()
function DrawText(self, text: string, position: Vector2, textSize: number, color: Color3, transparency: number?, bold: boolean?, combineType: EnumImageCombineType?): Vector2
function Fill(self, color: Color3, transparency: number?): ()
function Clear(self): ()
function GetPixel(self, position: Vector2): (Color3, number)
function SetPixel(self, position: Vector2, color: Color3, transparency: number?): ()
function ReadPixelsBuffer(self, position: Vector2, size: Vector2): buffer
function WritePixelsBuffer(self, position: Vector2, size: Vector2, pixels: buffer): ()
function Resize(self, size: Vector2): ()
function ToImage(self): ImageLabel
"#);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_edits_queue_a_mesh_once() {
        let mesh = Instance::new("EditableMesh").unwrap();
        let other = Instance::new("EditableMesh").unwrap();
        for _ in 0..10_000 {
            touch(&mesh);
            touch(&other);
        }
        let queued = |instance: &Instance| DIRTY.lock().order.iter().filter(|weak| **weak == instance.downgrade()).count();
        assert!(queued(&mesh) <= 1 && queued(&other) <= 1, "each mesh is queued at most once");
        take_pending(&mesh);
        assert!(!take_pending(&mesh));
        assert_eq!(queued(&mesh), 0);
        touch(&mesh);
        touch(&mesh);
        assert!(queued(&mesh) <= 1);
    }
}
