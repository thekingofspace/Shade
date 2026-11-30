use std::sync::Arc;

use super::{ModelData, mesh_id, register_mesh};
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::instance::{BasePart, ClassHandle, Folder, Instance, MeshPart, Model};

pub const LOAD_MODEL: &str = "LoadModel";
pub const ROOT_PART: &str = "RootPart";

fn mesh_part(path: &str, model: &ModelData, index: usize) -> MeshPart {
    let mesh = &model.meshes[index];
    let part = MeshPart::new();
    part.set_name_raw(mesh.name.clone());
    let id = mesh_id(path, &mesh.name);
    register_mesh(&id, &mesh.data);
    let size = Vector3::from_vec3(mesh.data.size);
    let [r, g, b] = mesh.data.color;
    part.update(|state| {
        state.mesh_id = id;
        state.mesh_size = size;
        state.size = size;
        state.anchored = true;
        state.color = Color3::new(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    });
    part
}

pub fn build_model(path: &str, name: &str, model: &Arc<ModelData>) -> Model {
    let container = Model::new();
    container.set_name_raw(name.to_string());
    let parts: Vec<MeshPart> = (0..model.meshes.len())
        .map(|index| {
            let part = mesh_part(path, model, index);
            part.set_cframe(CFrame::new(Vector3::from_vec3(model.meshes[index].transform.w_axis.truncate())));
            part
        })
        .collect();
    let base_parts: Vec<BasePart> = parts.iter().map(|part| (**part).clone()).collect();
    let (center, size) = crate::instance::parts::bounding_box(&base_parts).unwrap_or((Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0)));
    let root = crate::instance::Part::new();
    root.set_name_raw(String::from(ROOT_PART));
    root.update(|state| {
        state.cframe = CFrame::new(Vector3::new(center.x, center.y - size.y * 0.5, center.z));
        state.size = Vector3::new(size.x.max(0.2), 0.2, size.z.max(0.2));
        state.anchored = true;
        state.can_collide = false;
        state.transparency = 1.0;
        state.cast_shadow = false;
    });
    root.attach_unchecked(container.instance());
    for part in parts {
        part.attach_unchecked(container.instance());
    }
    container.set_primary_part(Some(&root));
    container
}

pub fn build_asset(path: &str, name: &str, model: &Arc<ModelData>) -> Instance {
    let folder = Folder::new();
    folder.set_name_raw(name.to_string());
    let mut names = std::collections::HashSet::new();
    for index in 0..model.meshes.len() {
        let part = mesh_part(path, model, index);
        if names.insert(part.name()) {
            part.attach_unchecked(folder.instance());
        }
    }
    build_model(path, LOAD_MODEL, model).attach_unchecked(folder.instance());
    for clip in &model.animations {
        if let Ok(animation) = Instance::new("Animation") {
            animation.set_name_raw(clip.name.clone());
            let _ = animation.set_property("AnimationId", crate::instance::Variant::String(format!("{path}#anim:{}", clip.name)));
            animation.attach_unchecked(folder.instance());
        }
    }
    folder.into_instance()
}
