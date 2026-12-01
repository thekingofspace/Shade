use std::path::PathBuf;

use bevy::prelude::*;

use super::ActiveGame;
use super::gui::GuiFonts;
use super::parts::{PartRenderer, has_maps, prepare_shader, prepare_surface};
use super::shad::ShaderGraphs;
use super::textures::{TextureCache, TextureKey};
use crate::enums::ResamplerMode;
use crate::instance::gui::GuiObjectState;
use crate::instance::parts::MaterialState;
use crate::instance::{BasePart, Instance};
use crate::preload::{AssetKind, ItemState, ModelState, PinSet, Preparer};
use crate::scene::ActiveProject;

struct Drawn<'a> {
    root: Option<PathBuf>,
    renderer: &'a mut PartRenderer,
    textures: &'a mut TextureCache,
    fonts: &'a mut GuiFonts,
    meshes: &'a mut Assets<Mesh>,
    graphs: &'a mut ShaderGraphs,
    shaders: &'a mut Assets<bevy::shader::Shader>,
}

fn merge(current: Option<ItemState>, next: ItemState) -> Option<ItemState> {
    Some(current.unwrap_or_default().and(next))
}

impl Drawn<'_> {
    fn image(&mut self, image: &str, pixelated: bool) -> ItemState {
        let image = image.trim();
        if image.is_empty() || image.starts_with(crate::editable::image::PREFIX) {
            return ItemState::Ready;
        }
        let Some(root) = &self.root else {
            return ItemState::Failed;
        };
        self.textures.prepare(TextureKey::Ui { path: root.join(image), pixelated })
    }

    fn shader(&mut self, shader: &str, overrides: Option<&crate::shading::parameters::ShaderTextures>) -> ItemState {
        prepare_shader(self.graphs, self.shaders, self.textures, self.root.as_deref(), shader, overrides)
    }

    fn mesh(&mut self, mesh_id: &str) -> ItemState {
        self.renderer.prepare_mesh(mesh_id, self.root.as_deref(), self.meshes)
    }
}

impl Preparer for Drawn<'_> {
    fn instance(&mut self, instance: &Instance) -> Option<ItemState> {
        if let Some(part) = instance.cast::<BasePart>() {
            if instance.class_name() == "Union" {
                return None;
            }
            return Some(self.renderer.prepare_part(&part, self.root.as_deref(), self.textures, self.meshes, self.graphs, self.shaders));
        }
        let mut state = None;
        if instance.class_name() == "Material"
            && let Some(surface) = instance.with_state(|surface: &MaterialState| surface.clone())
            && has_maps(&surface)
        {
            state = merge(state, prepare_surface(self.textures, self.root.as_deref(), &surface));
        }
        if let Some(shader) = crate::shading::parameters::shader_path(instance) {
            let overrides = crate::shading::parameters::read_shader_data(instance, |_, textures| textures.clone());
            state = merge(state, self.shader(&shader, overrides.as_ref()));
        }
        if instance.is_a("GuiObject")
            && let Some((image, resample, font)) = instance.with_state(|gui: &GuiObjectState| (gui.image.clone(), gui.resample_mode, gui.font_face.clone()))
        {
            if !image.trim().is_empty() {
                state = merge(state, self.image(&image, resample == ResamplerMode::Pixelated));
            }
            if !font.trim().is_empty() {
                state = merge(state, self.fonts.prepare(self.root.as_deref(), &font));
            }
        }
        state
    }

    fn asset(&mut self, path: &str, kind: AssetKind, pins: &mut PinSet) -> ItemState {
        match kind {
            AssetKind::Image => self.image(path, false),
            AssetKind::Font => self.fonts.prepare(self.root.as_deref(), path),
            AssetKind::Shader => self.shader(path, None),
            AssetKind::Audio => ItemState::Ready,
            AssetKind::Mesh if crate::mesh::split_mesh_id(path).1.is_some() => self.mesh(path),
            AssetKind::Mesh => match pins.model(path, self.root.as_deref()) {
                ModelState::Ready(model) => {
                    let (file, _) = crate::mesh::split_mesh_id(path);
                    model.meshes.iter().map(|mesh| self.mesh(&crate::mesh::mesh_id(file, &mesh.name))).fold(ItemState::Ready, ItemState::and)
                }
                ModelState::Pending => ItemState::Pending,
                ModelState::Failed => ItemState::Failed,
            },
        }
    }
}

const IDLE_CHECK_FRAMES: u64 = 10;

#[allow(clippy::too_many_arguments)]
pub fn prepare_preloads(
    mut frame: Local<u64>,
    mut last_active: Local<Option<usize>>,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    mut renderer: ResMut<PartRenderer>,
    mut textures: ResMut<TextureCache>,
    mut fonts: ResMut<GuiFonts>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut graphs: ResMut<ShaderGraphs>,
    mut shaders: ResMut<Assets<bevy::shader::Shader>>,
) {
    crate::preload::mark_rendering();
    *frame += 1;
    let active = game.0.as_ref().and_then(|game| crate::instance::game::get_service(game, "RenderedStorage")).map(|storage| storage.ptr_id());
    let due = *frame % IDLE_CHECK_FRAMES == 0 || *last_active != active || crate::preload::needs_check();
    *last_active = active;
    if !due {
        return;
    }
    let storages = crate::preload::storages(game.0.as_ref());
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let mut pins = PinSet::begin();
    let mut drawn = Drawn {
        root: root.clone(),
        renderer: &mut renderer,
        textures: &mut textures,
        fonts: &mut fonts,
        meshes: &mut meshes,
        graphs: &mut graphs,
        shaders: &mut shaders,
    };
    for (storage, active) in storages {
        let scanned = crate::preload::scan(&storage, active, root.as_deref(), &mut pins, &mut drawn);
        crate::preload::publish(&storage, scanned.status, &scanned.targets);
    }
    pins.commit();
}
