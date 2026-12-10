use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use bevy::math::{Mat4, Quat, Vec3};

use super::{AnimationClip, Keyframe, MeshData, ModelData, ModelMesh, ModelNode, NodeTrack, SkinData};

const SAMPLE_RATE: f64 = 30.0;
pub const METERS_PER_STUD: f64 = 0.28;
const MAX_CLIP_SECONDS: f64 = 600.0;

fn vec3(value: ufbx::Vec3) -> Vec3 {
    Vec3::new(value.x as f32, value.y as f32, value.z as f32)
}

fn quat(value: ufbx::Quat) -> Quat {
    Quat::from_xyzw(value.x as f32, value.y as f32, value.z as f32, value.w as f32).normalize()
}

fn matrix(value: &ufbx::Matrix) -> Mat4 {
    Mat4::from_cols_array(&[
        value.m00 as f32,
        value.m10 as f32,
        value.m20 as f32,
        0.0,
        value.m01 as f32,
        value.m11 as f32,
        value.m21 as f32,
        0.0,
        value.m02 as f32,
        value.m12 as f32,
        value.m22 as f32,
        0.0,
        value.m03 as f32,
        value.m13 as f32,
        value.m23 as f32,
        1.0,
    ])
}

fn options() -> ufbx::LoadOpts<'static> {
    ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: METERS_PER_STUD,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        geometry_transform_handling: ufbx::GeometryTransformHandling::ModifyGeometry,
        generate_missing_normals: true,
        ..Default::default()
    }
}

fn material_color(mesh: &ufbx::Mesh) -> ([f32; 3], Option<String>) {
    let Some(material) = mesh.materials.iter().next() else {
        return ([1.0, 1.0, 1.0], None);
    };
    let base = &material.pbr.base_color;
    let color = if base.has_value {
        [base.value_vec4.x as f32, base.value_vec4.y as f32, base.value_vec4.z as f32]
    } else {
        let diffuse = &material.fbx.diffuse_color;
        if diffuse.has_value { [diffuse.value_vec4.x as f32, diffuse.value_vec4.y as f32, diffuse.value_vec4.z as f32] } else { [1.0, 1.0, 1.0] }
    };
    let texture = base
        .texture
        .as_ref()
        .or(material.fbx.diffuse_color.texture.as_ref())
        .map(|texture| texture.relative_filename.to_string())
        .filter(|name| !name.is_empty());
    (color, texture)
}

fn unique_name(name: &str, used: &mut HashMap<String, usize>) -> String {
    let base = if name.trim().is_empty() { String::from("Mesh") } else { name.trim().to_string() };
    let count = used.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 { base } else { format!("{base}{}", *count) }
}

fn skin_for(mesh: &ufbx::Mesh, corner_vertices: &[u32], node_index: &HashMap<u32, usize>) -> Option<SkinData> {
    let deformer = mesh.skin_deformers.iter().next()?;
    let mut bones = Vec::new();
    let mut inverse_bind = Vec::new();
    for cluster in deformer.clusters.iter() {
        let node = cluster.bone_node.as_ref().and_then(|bone| node_index.get(&bone.element.element_id).copied())?;
        bones.push(node);
        inverse_bind.push(matrix(&cluster.geometry_to_bone));
    }
    let bind = deformer.clusters.iter().next().map(|cluster| matrix(&cluster.geometry_to_world)).unwrap_or(Mat4::IDENTITY);
    let mut joints = Vec::with_capacity(corner_vertices.len());
    let mut weights = Vec::with_capacity(corner_vertices.len());
    for vertex in corner_vertices {
        let mut joint = [0u16; 4];
        let mut weight = [0f32; 4];
        if let Some(skin_vertex) = deformer.vertices.get(*vertex as usize) {
            let begin = skin_vertex.weight_begin as usize;
            let count = (skin_vertex.num_weights as usize).min(4);
            let mut total = 0.0;
            for slot in 0..count {
                if let Some(entry) = deformer.weights.get(begin + slot) {
                    joint[slot] = entry.cluster_index as u16;
                    weight[slot] = entry.weight as f32;
                    total += entry.weight as f32;
                }
            }
            if total > 0.0 {
                for value in &mut weight {
                    *value /= total;
                }
            }
        }
        if weight.iter().sum::<f32>() <= 0.0 {
            joint = [0; 4];
            weight = [1.0, 0.0, 0.0, 0.0];
        }
        joints.push(joint);
        weights.push(weight);
    }
    Some(SkinData { joints, weights, bones, inverse_bind, bind })
}

fn convert_mesh(node: &ufbx::Node, mesh: &ufbx::Mesh, node_index: &HashMap<u32, usize>) -> Option<(MeshData, Mat4)> {
    let mut positions = Vec::with_capacity(mesh.num_triangles * 3);
    let mut normals = Vec::with_capacity(mesh.num_triangles * 3);
    let mut uvs = Vec::with_capacity(mesh.num_triangles * 3);
    let mut corner_vertices = Vec::with_capacity(mesh.num_triangles * 3);
    let mut scratch = vec![0u32; mesh.max_face_triangles * 3];
    let skinned = !mesh.skin_deformers.is_empty();
    let to_world = if skinned { Mat4::IDENTITY } else { matrix(&node.geometry_to_world) };
    let normal_matrix = to_world.inverse().transpose();
    for face in mesh.faces.iter() {
        let triangles = mesh.triangulate_face(&mut scratch, *face) as usize;
        for corner in scratch.iter().take(triangles * 3) {
            let index = *corner as usize;
            let position = to_world.transform_point3(vec3(mesh.vertex_position[index]));
            let normal = if mesh.vertex_normal.exists {
                normal_matrix.transform_vector3(vec3(mesh.vertex_normal[index])).normalize_or_zero()
            } else {
                Vec3::Y
            };
            let uv = if mesh.vertex_uv.exists {
                let value = mesh.vertex_uv[index];
                [value.x as f32, 1.0 - value.y as f32]
            } else {
                [0.0, 0.0]
            };
            positions.push(position.to_array());
            normals.push(normal.to_array());
            uvs.push(uv);
            corner_vertices.push(mesh.vertex_indices.get(index).copied().unwrap_or(0));
        }
    }
    if positions.is_empty() {
        return None;
    }
    let (min, max) = positions.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(min, max), position| {
        let point = Vec3::from_array(*position);
        (min.min(point), max.max(point))
    });
    let center = (min + max) * 0.5;
    for position in &mut positions {
        *position = (Vec3::from_array(*position) - center).to_array();
    }
    let indices = (0..positions.len() as u32).collect();
    let (color, texture) = material_color(mesh);
    let skin = if skinned { skin_for(mesh, &corner_vertices, node_index) } else { None };
    let data = MeshData { positions, normals, uvs, indices, size: (max - min).max(Vec3::splat(0.001)), color, texture, skin, colors: None };
    Some((data, Mat4::from_translation(center)))
}

fn sample_animations(scene: &ufbx::Scene, nodes: &[ModelNode], node_refs: &[&ufbx::Node]) -> Vec<AnimationClip> {
    let mut clips = Vec::new();
    for stack in scene.anim_stacks.iter() {
        let duration = (stack.time_end - stack.time_begin).clamp(0.0, MAX_CLIP_SECONDS);
        if duration <= 0.0 {
            continue;
        }
        let animated: Vec<usize> = (0..nodes.len())
            .filter(|index| {
                let node = node_refs[*index];
                stack.anim.layers.iter().any(|layer| layer.anim_props.iter().any(|prop| prop.element.element_id == node.element.element_id))
            })
            .collect();
        if animated.is_empty() {
            continue;
        }
        let frames = (duration * SAMPLE_RATE).ceil() as usize + 1;
        let mut tracks: Vec<NodeTrack> = animated.iter().map(|index| NodeTrack { node: nodes[*index].name.clone(), keys: Vec::with_capacity(frames) }).collect();
        for frame in 0..frames {
            let time = (frame as f64 / SAMPLE_RATE).min(duration);
            for (track, index) in tracks.iter_mut().zip(&animated) {
                let transform = ufbx::evaluate_transform(&stack.anim, node_refs[*index], stack.time_begin + time);
                track.keys.push(Keyframe {
                    time: time as f32,
                    translation: vec3(transform.translation),
                    rotation: quat(transform.rotation),
                    scale: vec3(transform.scale),
                });
            }
        }
        clips.push(AnimationClip { name: stack.element.name.to_string(), duration: duration as f32, tracks });
    }
    clips
}

pub fn load(path: &Path) -> Result<ModelData, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let scene = ufbx::load_memory(&bytes, options()).map_err(|error| format!("{}: {}", path.display(), error.description))?;
    let mut node_index: HashMap<u32, usize> = HashMap::new();
    let mut node_refs: Vec<&ufbx::Node> = Vec::new();
    let mut nodes: Vec<ModelNode> = Vec::new();
    let mut names = HashMap::new();
    for node in scene.nodes.iter() {
        if node.is_root {
            continue;
        }
        node_index.insert(node.element.element_id, nodes.len());
        node_refs.push(node);
        nodes.push(ModelNode {
            name: unique_name(&node.element.name, &mut names),
            parent: None,
            translation: vec3(node.local_transform.translation),
            rotation: quat(node.local_transform.rotation),
            scale: vec3(node.local_transform.scale),
            world: matrix(&node.node_to_world),
            is_bone: node.bone.is_some(),
        });
    }
    for (index, node) in node_refs.iter().enumerate() {
        nodes[index].parent = node.parent.as_ref().and_then(|parent| node_index.get(&parent.element.element_id).copied());
    }
    let mut meshes = Vec::new();
    let mut mesh_names = HashMap::new();
    for (index, node) in node_refs.iter().enumerate() {
        let Some(mesh) = node.mesh.as_ref() else {
            continue;
        };
        if let Some((data, transform)) = convert_mesh(node, mesh, &node_index) {
            meshes.push(ModelMesh { name: unique_name(&nodes[index].name, &mut mesh_names), node: index, data: Arc::new(data), transform });
        }
    }
    let animations = sample_animations(&scene, &nodes, &node_refs);
    Ok(ModelData { nodes, meshes, animations })
}
