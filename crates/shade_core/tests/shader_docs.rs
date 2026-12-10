use std::path::{Path, PathBuf};

use bevy::asset::AssetId;
use bevy::asset::uuid::Uuid;
use bevy::shader::{Shader, ShaderCache, ShaderCacheError, ShaderCacheSource, ShaderDefVal, ValidateShader};
use shade_core::shading::nodes::builtin_nodes;
use shade_core::shading::{CompiledShader, Endpoint, NodeDef, NodeLibrary, ShaderGraph, compile, compile_code};

const GLOBALS: &str = r#"
struct Globals {
    time: f32,
    delta_time: f32,
    frame_count: u32,
};
"#;

const MESH_VIEW_BINDINGS: &str = r#"
import bevy_render::globals::Globals;

struct View {
    clip_from_world: mat4x4<f32>,
    world_position: vec3<f32>,
    exposure: f32,
    viewport: vec4<f32>,
    mip_bias: f32,
};

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(11) var<uniform> globals: Globals;
@group(0) @binding(17) var screen_space_ambient_occlusion_texture: texture_2d<f32>;
"#;

const FORWARD_IO: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @if(VERTEX_UVS_B)
    @location(3) uv_b: vec2<f32>,
    @if(VERTEX_TANGENTS)
    @location(4) world_tangent: vec4<f32>,
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    @location(6) @interpolate(flat) instance_index: u32,
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
}
"#;

const PBR_TYPES: &str = r#"
struct StandardMaterial {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    attenuation_color: vec4<f32>,
    uv_transform: mat3x3<f32>,
    reflectance: vec3<f32>,
    perceptual_roughness: f32,
    metallic: f32,
    diffuse_transmission: f32,
    specular_transmission: f32,
    thickness: f32,
    ior: f32,
    attenuation_distance: f32,
    clearcoat: f32,
    clearcoat_perceptual_roughness: f32,
    anisotropy_strength: f32,
    anisotropy_rotation: vec2<f32>,
    flags: u32,
    alpha_cutoff: f32,
    parallax_depth_scale: f32,
    max_parallax_layer_count: f32,
    lightmap_exposure: f32,
    max_relief_mapping_search_steps: u32,
    deferred_lighting_pass_id: u32,
};

const STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND: u32 = 2u << 29u;

struct PbrInput {
    material: StandardMaterial,
    diffuse_occlusion: vec3<f32>,
    specular_occlusion: f32,
    frag_coord: vec4<f32>,
    world_position: vec4<f32>,
    world_normal: vec3<f32>,
    N: vec3<f32>,
    V: vec3<f32>,
    lightmap_light: vec3<f32>,
    clearcoat_N: vec3<f32>,
    anisotropy_strength: f32,
    anisotropy_T: vec3<f32>,
    anisotropy_B: vec3<f32>,
    is_orthographic: bool,
    flags: u32,
    directional_shadow_factor: f32,
};
"#;

const PBR_FRAGMENT: &str = r#"
import bevy_pbr::render::{forward_io::VertexOutput, pbr_types};

fn pbr_input_from_vertex_output(in: VertexOutput, is_front: bool, double_sided: bool) -> pbr_types::PbrInput {
    var pbr_input: pbr_types::PbrInput;
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = in.world_normal;
    pbr_input.N = normalize(in.world_normal);
    pbr_input.V = vec3<f32>(0.0, 0.0, 1.0);
    pbr_input.diffuse_occlusion = vec3<f32>(1.0);
    pbr_input.material.base_color = vec4<f32>(1.0);
    return pbr_input;
}
"#;

const PBR_FUNCTIONS: &str = r#"
import bevy_pbr::render::pbr_types;

fn apply_pbr_lighting(in: pbr_types::PbrInput) -> vec4<f32> {
    return in.material.base_color + vec4<f32>(in.material.emissive.rgb * in.diffuse_occlusion, 0.0);
}

fn main_pass_post_lighting_processing(pbr_input: pbr_types::PbrInput, input_color: vec4<f32>) -> vec4<f32> {
    return input_color;
}
"#;

const MESH_FUNCTIONS: &str = r#"
struct Mesh {
    world_from_local: mat4x4<f32>,
    tag: u32,
};

@group(2) @binding(0) var<storage> mesh: array<Mesh>;

fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
    return mesh[instance_index].world_from_local;
}

fn get_tag(instance_index: u32) -> u32 {
    return mesh[instance_index].tag;
}
"#;

const FULLSCREEN: &str = r#"
struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
"#;

const STUBS: &[(&str, &str)] = &[
    ("embedded://bevy_render/globals.wesl", GLOBALS),
    ("embedded://bevy_pbr/render/mesh_view_bindings.wesl", MESH_VIEW_BINDINGS),
    ("embedded://bevy_pbr/render/forward_io.wesl", FORWARD_IO),
    ("embedded://bevy_pbr/render/pbr_types.wesl", PBR_TYPES),
    ("embedded://bevy_pbr/render/pbr_fragment.wesl", PBR_FRAGMENT),
    ("embedded://bevy_pbr/render/pbr_functions.wesl", PBR_FUNCTIONS),
    ("embedded://bevy_pbr/render/mesh_functions.wesl", MESH_FUNCTIONS),
    ("embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl", FULLSCREEN),
];

const SURFACE_FEATURES: &[&str] = &["SHADE_INSTANCED", "VERTEX_UVS_A", "VERTEX_UVS_B", "VERTEX_TANGENTS", "VERTEX_OUTPUT_INSTANCE_INDEX"];

fn naga_module(_: &(), source: ShaderCacheSource, _: &ValidateShader) -> Result<String, ShaderCacheError> {
    let ShaderCacheSource::Wgsl(code) = source else {
        return Err(ShaderCacheError::CreateShaderModule(String::from("expected WGSL")));
    };
    let module = naga::front::wgsl::parse_str(&code)
        .map_err(|inner| ShaderCacheError::CreateShaderModule(naga::error::ShaderError { source: code.clone(), label: None, inner: Box::new(inner) }.to_string()))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
        .validate(&module)
        .map_err(|inner| ShaderCacheError::CreateShaderModule(naga::error::ShaderError { source: code.clone(), label: None, inner: Box::new(inner) }.to_string()))?;
    Ok(code)
}

fn asset(index: u128) -> AssetId<Shader> {
    AssetId::Uuid { uuid: Uuid::from_u128(index) }
}

fn compose(source: &str, features: &[&str], material_group: bool) -> Result<(), String> {
    let mut cache: ShaderCache<String, ()> = ShaderCache::new((), naga_module);
    for (index, (path, stub)) in STUBS.iter().enumerate() {
        cache.set_shader(asset(index as u128 + 1), Shader::from_wesl(*stub, *path));
    }
    let root = asset(1000);
    cache.set_shader(root, Shader::from_wesl(source.to_string(), "shade_graphs/docs.wesl"));
    let mut definitions: Vec<ShaderDefVal> = features.iter().map(|feature| ShaderDefVal::Bool(feature.to_string().into(), true)).collect();
    if material_group {
        definitions.push(ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3));
    }
    match cache.get(0, root, &definitions) {
        Ok(_) => Ok(()),
        Err(ShaderCacheError::ShaderImportNotYetAvailable) => Err(String::from("an import did not resolve; the docs test's Bevy stubs may be missing a module")),
        Err(error) => Err(error.to_string()),
    }
}

fn check(compiled: &CompiledShader) -> Result<(), String> {
    let variants: [(&str, &str, &[&str], bool); 5] = [
        ("part surface", &compiled.source, SURFACE_FEATURES, true),
        ("GUI surface", &compiled.ui_source, &[], false),
        ("EffectMedium", &compiled.medium_source, &[], true),
        ("EffectMedium2D", &compiled.medium_ui_source, &[], false),
        ("post", &compiled.post_source, &[], false),
    ];
    for (name, source, features, material_group) in variants {
        if source.is_empty() {
            continue;
        }
        compose(source, features, material_group).map_err(|error| format!("{name} variant: {error}"))?;
    }
    Ok(())
}

fn build(source: &str) -> Result<CompiledShader, String> {
    let compiled = compile_code(source)?;
    check(&compiled)?;
    Ok(compiled)
}

fn complete(source: &str) -> String {
    if ["fn surface(", "fn medium(", "fn post("].iter().any(|entry| source.contains(entry)) {
        return source.to_string();
    }
    format!("{source}\nfn surface(input: ShadeInput) -> ShadeOutput {{\n    return shade_output(input);\n}}\n")
}

fn docs_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/pages")
}

struct Block {
    page: String,
    number: usize,
    line: usize,
    expect_error: bool,
    source: String,
}

fn pages(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            pages(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
}

fn fenced(text: &str, page: &str, languages: &[&str]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut number = 0;
    let mut current: Option<Block> = None;
    for (index, line) in text.lines().enumerate() {
        let fence = line.trim_end();
        if let Some(block) = current.as_mut() {
            if fence == "```" {
                blocks.extend(current.take());
            } else {
                block.source.push_str(line);
                block.source.push('\n');
            }
        } else if let Some(language) = fence.strip_prefix("```").filter(|language| languages.contains(language)) {
            number += 1;
            current = Some(Block { page: page.to_string(), number, line: index + 1, expect_error: language.ends_with("-error"), source: String::new() });
        }
    }
    assert!(current.is_none(), "{page}: a code block is never closed");
    blocks
}

fn wgsl_blocks() -> Vec<Block> {
    let root = docs_root();
    let mut files = Vec::new();
    pages(&root, &mut files);
    files.sort();
    let mut blocks = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("docs page is readable");
        let page = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        blocks.extend(fenced(&text, &page, &["wgsl", "wgsl-error"]));
    }
    blocks
}

#[test]
fn every_wgsl_block_in_the_docs_compiles() {
    let blocks = wgsl_blocks();
    let mut failures = Vec::new();
    let (mut compiled, mut rejected) = (0, 0);
    for block in &blocks {
        let place = format!("{} wgsl block {} (line {})", block.page, block.number, block.line);
        match (build(&complete(&block.source)), block.expect_error) {
            (Ok(_), false) => compiled += 1,
            (Err(error), true) => {
                rejected += 1;
                println!("{place} fails as expected:\n{error}\n");
            }
            (Ok(_), true) => failures.push(format!("{place} is marked wgsl-error but compiles")),
            (Err(error), false) => failures.push(format!("{place} does not compile:\n{error}")),
        }
    }
    println!("{compiled} wgsl blocks compiled, {rejected} wgsl-error blocks were rejected");
    assert!(compiled >= 10, "found only {compiled} wgsl blocks; is the docs folder where the test expects it?");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn templates_compile_and_type_errors_are_caught() {
    for template in [shade_core::shading::CODE_TEMPLATE, shade_core::shading::MEDIUM_TEMPLATE, shade_core::shading::post::TEMPLATE] {
        if let Err(error) = build(template) {
            panic!("{error}");
        }
    }
    let mixed = build("fn surface(input: ShadeInput) -> ShadeOutput {\n    var out = shade_output(input);\n    let speed = 2;\n    out.alpha = input.time * speed;\n    return out;\n}\n").unwrap_err();
    assert!(mixed.contains("speed"), "{mixed}");
}

#[test]
fn built_in_post_volume_shaders_validate() {
    let volume = format!("{}{}", shade_core::shading::post::COMMON, include_str!("../src/render/post_volume.wesl"));
    for features in [&[][..], &["MULTISAMPLED"][..]] {
        if let Err(error) = compose(&volume, features, false) {
            panic!("post_volume.wesl {features:?}: {error}");
        }
    }
    if let Err(error) = compose(include_str!("../src/render/post_tiles.wesl"), &[], false) {
        panic!("post_tiles.wesl: {error}");
    }
}

#[test]
fn the_node_reference_page_is_current() {
    let page = std::fs::read_to_string(docs_root().join("shader-nodes.md")).expect("docs/pages/shader-nodes.md exists");
    assert!(
        page.replace("\r\n", "\n") == shade_core::shading::reference::node_reference(),
        "docs/pages/shader-nodes.md is out of date; run `cargo run -p shade_core --example shader_node_docs > docs/pages/shader-nodes.md`"
    );
}

fn wire_output(graph: &mut ShaderGraph, library: &NodeLibrary, kind: &str) -> Result<(), String> {
    let definition = library.get(kind).ok_or_else(|| format!("no node {kind}"))?.clone();
    let Some(first) = definition.outputs.first() else {
        return Ok(());
    };
    if definition.post {
        graph.nodes.clear();
        graph.add_node("PostOutput", [0.0, 0.0]);
    }
    let output = graph.nodes[0].id;
    let target = if definition.post { "Color" } else { "Emissive" };
    let node = graph.add_node(kind, [0.0, 0.0]);
    graph.connect(Endpoint { node, port: first.name.clone() }, Endpoint { node: output, port: target.to_string() });
    let compiled = compile(graph, library)?;
    check(&compiled)
}

#[test]
fn every_builtin_node_compiles() {
    let library = NodeLibrary::builtin();
    let mut failures = Vec::new();
    for definition in builtin_nodes().iter().filter(|definition| !definition.output) {
        let mut graph = ShaderGraph::new();
        if let Err(error) = wire_output(&mut graph, &library, &definition.name) {
            failures.push(format!("{}: {error}", definition.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn the_custom_node_example_compiles() {
    let page = std::fs::read_to_string(docs_root().join("shader-nodes.md")).expect("docs/pages/shader-nodes.md exists");
    let blocks = fenced(&page, "shader-nodes.md", &["json"]);
    assert_eq!(blocks.len(), 1, "shader-nodes.md should have one json block");
    let definition: NodeDef = serde_json::from_str(&blocks[0].source).expect("the custom node example parses");
    let mut library = NodeLibrary::builtin();
    let name = definition.name.clone();
    library.insert(definition);
    let mut graph = ShaderGraph::new();
    if let Err(error) = wire_output(&mut graph, &library, &name) {
        panic!("{error}");
    }
}
