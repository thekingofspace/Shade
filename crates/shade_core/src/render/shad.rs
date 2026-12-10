use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bevy::asset::{Handle, uuid_handle};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::{Shader, ShaderRef};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::RwLock;

use crate::shading::{CompiledShader, NodeLibrary, ShaderGraph, ShaderLibrary, compile};

pub(crate) const DEFAULT_SHADER: Handle<Shader> = uuid_handle!("6f0e2a51-9c43-4d8b-a1f7-3b2c8e4d5a60");
const DEFAULT_UI_SHADER: Handle<Shader> = uuid_handle!("2c9d7e14-58a3-4f06-b1e2-7a4c3d9f0b81");
const STALE_CHECK_INTERVAL: Duration = Duration::from_millis(750);

static SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static UI_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static MEDIUM_UI_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
pub const MEDIUM_UI_KEY: u64 = 0x6d65_6469_756d_3244;
pub(super) static MEDIUM_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static OVERLAP_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
pub(super) static MEDIUM_OVERLAP_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static POST_SHADERS: LazyLock<RwLock<HashMap<u64, Handle<Shader>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
const DEFAULT_OVERLAP_SHADER: Handle<Shader> = uuid_handle!("b52e9c71-3d48-4f16-a0c7-8e5d2b1f6a39");

pub(crate) fn surface_shader(id: u64) -> Option<Handle<Shader>> {
    SHADERS.read().get(&id).cloned()
}

pub(crate) fn post_shader(id: u64) -> Option<Handle<Shader>> {
    POST_SHADERS.read().get(&id).cloned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct ShadUniform {
    pub color: Vec4,
    pub surface: Vec4,
    pub emissive: Vec4,
    pub extra: Vec4,
    pub params: [Vec4; crate::shading::parameters::MAX_PARAMETERS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShadKey {
    pub shader: u64,
    pub overlap: bool,
    pub instanced: bool,
    pub triplanar: bool,
    pub organic: bool,
}

pub const SHAD_PARTS: Handle<ShaderBuffer> = uuid_handle!("3c71e94a-58b2-4f0d-a6e3-9d24b8c1f507");
const SHAD_PARTS_INITIAL: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadPart {
    pub color: Vec4,
    pub data: Vec4,
}

impl ShadPart {
    pub const DEFAULT: Self = Self { color: Vec4::ONE, data: Vec4::ZERO };

    fn packed(&self) -> [f32; 8] {
        let [r, g, b, a] = self.color.to_array();
        let [x, y, z, w] = self.data.to_array();
        [r, g, b, a, x, y, z, w]
    }
}

pub struct ShadParts {
    entries: Vec<ShadPart>,
    free: Vec<u32>,
    next: u32,
    dirty: bool,
    buffer: Handle<ShaderBuffer>,
}

impl Default for ShadParts {
    fn default() -> Self {
        Self::for_buffer(SHAD_PARTS)
    }
}

impl ShadParts {
    pub fn for_buffer(buffer: Handle<ShaderBuffer>) -> Self {
        Self { entries: vec![ShadPart::DEFAULT; SHAD_PARTS_INITIAL], free: Vec::new(), next: 1, dirty: true, buffer }
    }

    pub fn initial_data() -> ShaderBuffer {
        ShaderBuffer::new(vec![ShadPart::DEFAULT.packed(); SHAD_PARTS_INITIAL], bevy::asset::RenderAssetUsages::RENDER_WORLD)
    }

    pub fn allocate(&mut self, part: ShadPart) -> u32 {
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                let slot = self.next;
                self.next += 1;
                if self.next as usize > self.entries.len() {
                    let grown = self.entries.len() * 2;
                    self.entries.resize(grown, ShadPart::DEFAULT);
                }
                slot
            }
        };
        self.entries[slot as usize] = part;
        self.dirty = true;
        slot
    }

    pub fn set(&mut self, slot: u32, part: ShadPart) {
        if let Some(entry) = self.entries.get_mut(slot as usize)
            && slot != 0
            && *entry != part
        {
            *entry = part;
            self.dirty = true;
        }
    }

    pub fn release(&mut self, slot: u32) {
        if slot == 0 || slot >= self.next || self.free.contains(&slot) {
            return;
        }
        self.entries[slot as usize] = ShadPart::DEFAULT;
        self.free.push(slot);
        self.dirty = true;
    }

    pub fn get(&self, slot: u32) -> Option<ShadPart> {
        self.entries.get(slot as usize).copied()
    }

    pub fn live(&self) -> usize {
        self.next as usize - 1 - self.free.len()
    }

    pub fn capacity(&self) -> usize {
        self.entries.len()
    }

    pub fn upload(&mut self, buffers: &mut Assets<ShaderBuffer>) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let data: Vec<[f32; 8]> = self.entries.iter().map(ShadPart::packed).collect();
        if let Some(mut buffer) = buffers.get_mut(self.buffer.id()) {
            *buffer = ShaderBuffer::new(data, bevy::asset::RenderAssetUsages::RENDER_WORLD);
        }
    }
}

fn is_prepass(descriptor: &RenderPipelineDescriptor) -> bool {
    descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|definition| matches!(definition, bevy::shader::ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"))
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ShadKey)]
pub struct ShadMaterial {
    #[uniform(0)]
    pub uniform: ShadUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture_0: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub texture_1: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub texture_2: Option<Handle<Image>>,
    #[texture(7)]
    #[sampler(8)]
    pub texture_3: Option<Handle<Image>>,
    #[texture(9)]
    #[sampler(10)]
    pub foam: Option<Handle<Image>>,
    #[storage(11, read_only)]
    pub overlap_data: Handle<ShaderBuffer>,
    #[storage(12, read_only)]
    pub parts: Handle<ShaderBuffer>,
    pub shader: u64,
    pub alpha_mode: AlphaMode,
    pub triplanar: bool,
    pub organic: bool,
}

impl From<&ShadMaterial> for ShadKey {
    fn from(material: &ShadMaterial) -> Self {
        Self { shader: material.shader, overlap: material.uniform.extra.w > 0.0, instanced: true, triplanar: material.triplanar, organic: material.organic }
    }
}

impl ShadMaterial {
    pub fn set_textures(&mut self, textures: [Option<Handle<Image>>; 4]) {
        let [texture_0, texture_1, texture_2, texture_3] = textures;
        self.texture_0 = texture_0;
        self.texture_1 = texture_1;
        self.texture_2 = texture_2;
        self.texture_3 = texture_3;
    }
}

impl Material for ShadMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(DEFAULT_SHADER)
    }

    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Handle(super::overlap_box::SHAD_PREPASS_SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let prepass = is_prepass(descriptor);
        let overlap = key.bind_group_data.overlap;
        let Some(fragment) = descriptor.fragment.as_mut() else {
            return Ok(());
        };
        if overlap {
            fragment.shader_defs.push("SHADE_OVERLAP".into());
        }
        for (enabled, name) in [(key.bind_group_data.instanced, "SHADE_INSTANCED"), (key.bind_group_data.triplanar, "SHADE_TRIPLANAR"), (key.bind_group_data.organic, "SHADE_ORGANIC")] {
            if enabled {
                fragment.shader_defs.push(name.into());
            }
        }
        if prepass {
            if overlap {
                fragment.shader = super::overlap_box::SHAD_OVERLAP_PREPASS_SHADER;
            }
            return Ok(());
        }
        let table = if overlap { OVERLAP_SHADERS.read() } else { SHADERS.read() };
        match table.get(&key.bind_group_data.shader) {
            Some(handle) => fragment.shader = handle.clone(),
            None if overlap => fragment.shader = DEFAULT_OVERLAP_SHADER,
            None => {}
        }
        Ok(())
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ShadKey)]
pub struct ShadUiMaterial {
    #[uniform(0)]
    pub uniform: ShadUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture_0: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub texture_1: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub texture_2: Option<Handle<Image>>,
    #[texture(7)]
    #[sampler(8)]
    pub texture_3: Option<Handle<Image>>,
    pub shader: u64,
}

impl From<&ShadUiMaterial> for ShadKey {
    fn from(material: &ShadUiMaterial) -> Self {
        Self { shader: material.shader, ..ShadKey::default() }
    }
}

impl ShadUiMaterial {
    pub fn new(shader: u64, uniform: ShadUniform, textures: [Option<Handle<Image>>; 4]) -> Self {
        let [texture_0, texture_1, texture_2, texture_3] = textures;
        Self { uniform, texture_0, texture_1, texture_2, texture_3, shader }
    }
}

impl bevy::ui_render::prelude::UiMaterial for ShadUiMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(DEFAULT_UI_SHADER)
    }

    fn specialize(descriptor: &mut RenderPipelineDescriptor, key: bevy::ui_render::prelude::UiMaterialKey<Self>) {
        let Some(fragment) = descriptor.fragment.as_mut() else {
            return;
        };
        if let Some(handle) = UI_SHADERS.read().get(&key.bind_group_data.shader) {
            fragment.shader = handle.clone();
        } else if let Some(handle) = MEDIUM_UI_SHADERS.read().get(&key.bind_group_data.shader) {
            fragment.shader = handle.clone();
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(bevy::render::render_resource::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            }
        }
    }
}

type StaleReport = Vec<PathBuf>;

#[derive(Resource)]
pub struct ShaderGraphs {
    pub library: ShaderLibrary,
    registered: HashMap<u64, Vec<Handle<Shader>>>,
    sources: HashMap<PathBuf, u64>,
    stale_tx: Sender<StaleReport>,
    stale_rx: Receiver<StaleReport>,
    checking: bool,
    since_check: Duration,
    watched: HashMap<PathBuf, Option<std::time::SystemTime>>,
    revision: u64,
}

impl Default for ShaderGraphs {
    fn default() -> Self {
        let (stale_tx, stale_rx) = unbounded();
        Self {
            library: ShaderLibrary::default(),
            registered: HashMap::new(),
            sources: HashMap::new(),
            stale_tx,
            stale_rx,
            checking: false,
            since_check: Duration::ZERO,
            watched: HashMap::new(),
            revision: 0,
        }
    }
}

impl ShaderGraphs {
    pub fn get(&mut self, path: &Path, root: Option<&Path>, shaders: &mut Assets<Shader>) -> Option<Arc<CompiledShader>> {
        let compiled = self.library.get(path, root)?;
        if !self.watched.contains_key(path) {
            self.watched.insert(path.to_path_buf(), crate::vfs::modified(path));
        }
        if self.sources.get(path) == Some(&compiled.id) {
            return Some(compiled);
        }
        if !self.registered.contains_key(&compiled.id) {
            let mut handles = Vec::new();
            if !compiled.source.is_empty() {
                let handle = shaders.add(Shader::from_wesl(compiled.source.clone(), format!("shade_graphs/{:016x}.wesl", compiled.id)));
                let ui = shaders.add(Shader::from_wesl(compiled.ui_source.clone(), format!("shade_graphs/{:016x}_ui.wesl", compiled.id)));
                let overlap = shaders.add(Shader::from_wesl(format!("{}{}", compiled.source, super::overlap_box::shad_module()), format!("shade_graphs/{:016x}_overlap.wesl", compiled.id)));
                SHADERS.write().insert(compiled.id, handle.clone());
                UI_SHADERS.write().insert(compiled.id, ui.clone());
                OVERLAP_SHADERS.write().insert(compiled.id, overlap.clone());
                handles.extend([handle, ui, overlap]);
            }
            if !compiled.post_source.is_empty() {
                let post = shaders.add(Shader::from_wesl(compiled.post_source.clone(), format!("shade_graphs/{:016x}_post.wesl", compiled.id)));
                POST_SHADERS.write().insert(compiled.id, post.clone());
                handles.push(post);
            }
            if !compiled.medium_source.is_empty() {
                let medium = shaders.add(Shader::from_wesl(compiled.medium_source.clone(), format!("shade_graphs/{:016x}_medium.wesl", compiled.id)));
                let medium_overlap = shaders.add(Shader::from_wesl(
                    format!("{}{}", compiled.medium_source, super::overlap_box::basic_module(super::overlap_box::MEDIUM_DATA_BINDING)),
                    format!("shade_graphs/{:016x}_medium_overlap.wesl", compiled.id),
                ));
                MEDIUM_SHADERS.write().insert(compiled.id, medium.clone());
                MEDIUM_OVERLAP_SHADERS.write().insert(compiled.id, medium_overlap.clone());
                handles.push(medium);
                handles.push(medium_overlap);
                let medium_ui = shaders.add(Shader::from_wesl(compiled.medium_ui_source.clone(), format!("shade_graphs/{:016x}_medium_ui.wesl", compiled.id)));
                MEDIUM_UI_SHADERS.write().insert(compiled.id ^ MEDIUM_UI_KEY, medium_ui.clone());
                handles.push(medium_ui);
            }
            self.registered.insert(compiled.id, handles);
        }
        if let Some(previous) = self.sources.insert(path.to_path_buf(), compiled.id)
            && previous != compiled.id
        {
            self.release(previous);
        }
        Some(compiled)
    }

    fn release(&mut self, id: u64) {
        if self.sources.values().any(|used| *used == id) {
            return;
        }
        let Some(handles) = self.registered.remove(&id) else {
            return;
        };
        SHADERS.write().remove(&id);
        UI_SHADERS.write().remove(&id);
        OVERLAP_SHADERS.write().remove(&id);
        MEDIUM_SHADERS.write().remove(&id);
        MEDIUM_OVERLAP_SHADERS.write().remove(&id);
        MEDIUM_UI_SHADERS.write().remove(&(id ^ MEDIUM_UI_KEY));
        POST_SHADERS.write().remove(&id);
        drop(handles);
    }

    pub fn registered_count(&self) -> usize {
        self.registered.len()
    }

    pub fn compiled(&mut self, path: &Path, root: Option<&Path>) -> Option<Arc<CompiledShader>> {
        self.watched.entry(path.to_path_buf()).or_insert_with(|| crate::vfs::modified(path));
        self.library.get(path, root)
    }

    pub fn error_for(&self, path: &Path) -> Option<String> {
        self.library.error_for(path).map(str::to_string)
    }

    pub fn invalidate(&mut self, path: &Path) {
        self.library.invalidate(path);
        self.watched.remove(path);
        self.revision += 1;
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn tick(&mut self, delta: Duration) {
        for stale in self.stale_rx.try_iter().collect::<Vec<_>>() {
            self.checking = false;
            for path in stale {
                self.invalidate(&path);
            }
        }
        self.since_check += delta;
        if self.checking || self.since_check < STALE_CHECK_INTERVAL || self.watched.is_empty() {
            return;
        }
        self.since_check = Duration::ZERO;
        self.checking = true;
        let watched = self.watched.clone();
        let sender = self.stale_tx.clone();
        crate::tasks::spawn_blocking(move || {
            let stale: Vec<PathBuf> = watched
                .into_iter()
                .filter(|(path, stamp)| crate::vfs::modified(path) != *stamp)
                .map(|(path, _)| path)
                .collect();
            let _ = sender.send(stale);
        });
    }
}

pub fn poll_shader_graphs(mut graphs: ResMut<ShaderGraphs>, time: Res<Time>, output: Option<Res<crate::output::OutputSink>>) {
    if graphs.library.poll() {
        graphs.revision += 1;
    }
    graphs.tick(time.delta());
    for error in graphs.library.take_errors() {
        match &output {
            Some(output) => output.warn(format!("Shader graph error: {error}")),
            None => bevy::log::warn!("Shader graph error: {error}"),
        }
    }
}

pub struct ShadPlugin;

impl Plugin for ShadPlugin {
    fn build(&self, app: &mut App) {
        let default = compile(&ShaderGraph::new(), &NodeLibrary::builtin()).expect("the default shader graph compiles");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(DEFAULT_SHADER.id(), Shader::from_wesl(default.source.clone(), "shade_graphs/default.wesl"))
            .expect("default shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(DEFAULT_OVERLAP_SHADER.id(), Shader::from_wesl(format!("{}{}", default.source, super::overlap_box::shad_module()), "shade_graphs/default_overlap.wesl"))
            .expect("default overlap shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(DEFAULT_UI_SHADER.id(), Shader::from_wesl(default.ui_source, "shade_graphs/default_ui.wesl"))
            .expect("default UI shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(SHAD_PARTS.id(), ShadParts::initial_data())
            .expect("shader part data handle is free");
        app.add_plugins((MaterialPlugin::<ShadMaterial>::default(), bevy::ui_render::prelude::UiMaterialPlugin::<ShadUiMaterial>::default()))
            .init_resource::<ShaderGraphs>();
    }
}
