use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bevy::asset::{Handle, uuid_handle};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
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

pub(crate) fn surface_shader(id: u64) -> Option<Handle<Shader>> {
    SHADERS.read().get(&id).cloned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct ShadUniform {
    pub color: Vec4,
    pub surface: Vec4,
    pub emissive: Vec4,
    pub params: [Vec4; crate::shading::parameters::MAX_PARAMETERS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShadKey {
    pub shader: u64,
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
    pub shader: u64,
    pub alpha_mode: AlphaMode,
}

impl From<&ShadMaterial> for ShadKey {
    fn from(material: &ShadMaterial) -> Self {
        Self { shader: material.shader }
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

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let prepass = descriptor
            .vertex
            .shader_defs
            .iter()
            .any(|definition| matches!(definition, bevy::shader::ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
        if !prepass
            && let Some(handle) = SHADERS.read().get(&key.bind_group_data.shader)
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader = handle.clone();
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
        Self { shader: material.shader }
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
        }
    }
}

impl ShaderGraphs {
    pub fn get(&mut self, path: &Path, root: Option<&Path>, shaders: &mut Assets<Shader>) -> Option<Arc<CompiledShader>> {
        let compiled = self.library.get(path, root)?;
        self.watched.entry(path.to_path_buf()).or_insert_with(|| std::fs::metadata(path).and_then(|meta| meta.modified()).ok());
        if !self.registered.contains_key(&compiled.id) {
            let handle = shaders.add(Shader::from_wesl(compiled.source.clone(), format!("shade_graphs/{:016x}.wesl", compiled.id)));
            let ui = shaders.add(Shader::from_wesl(compiled.ui_source.clone(), format!("shade_graphs/{:016x}_ui.wesl", compiled.id)));
            SHADERS.write().insert(compiled.id, handle.clone());
            UI_SHADERS.write().insert(compiled.id, ui.clone());
            let mut handles = vec![handle, ui];
            if !compiled.medium_source.is_empty() {
                let medium = shaders.add(Shader::from_wesl(compiled.medium_source.clone(), format!("shade_graphs/{:016x}_medium.wesl", compiled.id)));
                MEDIUM_SHADERS.write().insert(compiled.id, medium.clone());
                handles.push(medium);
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
        MEDIUM_SHADERS.write().remove(&id);
        MEDIUM_UI_SHADERS.write().remove(&(id ^ MEDIUM_UI_KEY));
        drop(handles);
    }

    pub fn registered_count(&self) -> usize {
        self.registered.len()
    }

    pub fn compiled(&mut self, path: &Path, root: Option<&Path>) -> Option<Arc<CompiledShader>> {
        self.watched.entry(path.to_path_buf()).or_insert_with(|| std::fs::metadata(path).and_then(|meta| meta.modified()).ok());
        self.library.get(path, root)
    }

    pub fn error_for(&self, path: &Path) -> Option<String> {
        self.library.error_for(path).map(str::to_string)
    }

    pub fn invalidate(&mut self, path: &Path) {
        self.library.invalidate(path);
        self.watched.remove(path);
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
                .filter(|(path, stamp)| std::fs::metadata(path).and_then(|meta| meta.modified()).ok() != *stamp)
                .map(|(path, _)| path)
                .collect();
            let _ = sender.send(stale);
        });
    }
}

pub fn poll_shader_graphs(mut graphs: ResMut<ShaderGraphs>, time: Res<Time>, output: Option<Res<crate::output::OutputSink>>) {
    graphs.library.poll();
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
            .insert(DEFAULT_SHADER.id(), Shader::from_wesl(default.source, "shade_graphs/default.wesl"))
            .expect("default shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(DEFAULT_UI_SHADER.id(), Shader::from_wesl(default.ui_source, "shade_graphs/default_ui.wesl"))
            .expect("default UI shader handle is free");
        app.add_plugins((MaterialPlugin::<ShadMaterial>::default(), bevy::ui_render::prelude::UiMaterialPlugin::<ShadUiMaterial>::default()))
            .init_resource::<ShaderGraphs>();
    }
}
