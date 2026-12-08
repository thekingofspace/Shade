use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy_egui::egui;
use crossbeam_channel::{Receiver, unbounded};
use egui_snarl::ui::{AnyPins, BackgroundPattern, NodeLayout, PinInfo, PinPlacement, SnarlPin, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use shade_core::voxel::terrain::eval::ParamValue;
use shade_core::voxel::terrain::graph::{Endpoint, GraphNode, Link, NodeValue, TERRAIN_GRAPH_FORMAT, TerrainGraph};
use shade_core::voxel::terrain::nodes::{FieldKind, FieldSpec, InputSpec, NODES, PinDefault, PinType, spec};
use shade_core::voxel::terrain::plan::{ParamKind, ParameterDef, TerrainPlan};
use shade_core::voxel::terrain::{CompileError, compile};

use crate::graph_comments::{self, Comments};
use crate::node_palette::{NodePalette, PaletteEntry, PaletteResult, WireSource};

#[derive(Clone, Debug)]
pub struct EditorNode {
    kind: String,
    values: BTreeMap<String, NodeValue>,
}

pub enum EditorRequest {
    Save(PathBuf, String),
    Generate(PathBuf),
    Clear(PathBuf),
    SetParameter(PathBuf, String, ParamKind, ParamValue),
}

struct PreviewJob {
    receiver: Receiver<(u64, shade_core::voxel::terrain::preview::Preview)>,
    serial: u64,
}

pub struct TerrainGraphEditor {
    pub path: PathBuf,
    pub title: String,
    snarl: Snarl<EditorNode>,
    pub dirty: bool,
    pub open: bool,
    status: Result<String, String>,
    warnings: Vec<String>,
    error_node: Option<(NodeId, String)>,
    ids: HashMap<u32, NodeId>,
    parameters: Vec<ParameterDef>,
    values: BTreeMap<String, ParamValue>,
    palette: Option<NodePalette>,
    framed: bool,
    origin: Option<egui::Pos2>,
    validate_due: Option<Instant>,
    compile_job: Option<(u64, Receiver<(u64, Result<TerrainPlan, CompileError>)>)>,
    serial: u64,
    plan: Option<Arc<TerrainPlan>>,
    preview_due: Option<Instant>,
    preview_job: Option<PreviewJob>,
    preview: Option<egui::TextureHandle>,
    preview_info: String,
    pub region: (i32, bevy::math::Vec3),
    pub root: Option<PathBuf>,
    published: bool,
    comments: Comments,
}

const VALIDATE_DELAY: Duration = Duration::from_millis(250);
const PREVIEW_DELAY: Duration = Duration::from_millis(200);
const INITIAL_ZOOM: f32 = 0.75;
const PIN_GAP: f32 = 6.0;
const SIDE_WIDTH: f32 = 270.0;
const NODE_CHAR_WIDTH: f32 = 7.5;
const PREVIEW_RESOLUTION: usize = 112;

fn style() -> SnarlStyle {
    SnarlStyle {
        node_layout: Some(NodeLayout::sandwich()),
        pin_placement: Some(PinPlacement::Edge),
        header_drag_space: Some(egui::vec2(6.0, 0.0)),
        min_scale: Some(0.15),
        max_scale: Some(2.0),
        ..SnarlStyle::new()
    }
}

fn kind_color(kind: PinType) -> egui::Color32 {
    match kind {
        PinType::Number => egui::Color32::from_rgb(110, 170, 250),
        PinType::Vector => egui::Color32::from_rgb(240, 200, 90),
        PinType::Color => egui::Color32::from_rgb(240, 130, 180),
        PinType::Any => egui::Color32::from_rgb(170, 180, 200),
        PinType::Material => egui::Color32::from_rgb(200, 150, 100),
        PinType::Water => egui::Color32::from_rgb(80, 190, 240),
        PinType::Waves => egui::Color32::from_rgb(120, 220, 230),
        PinType::Look => egui::Color32::from_rgb(150, 160, 250),
        PinType::Grass => egui::Color32::from_rgb(120, 210, 110),
    }
}

fn category_color(category: &str) -> Option<egui::Color32> {
    Some(match category {
        "Output" => egui::Color32::from_rgb(245, 170, 70),
        "Inputs" => egui::Color32::from_rgb(200, 200, 210),
        "Noise" => egui::Color32::from_rgb(180, 140, 240),
        "Math" | "Vector" => egui::Color32::from_rgb(110, 170, 250),
        "Shapes" | "Transform" => egui::Color32::from_rgb(240, 200, 90),
        "Landforms" | "Erosion" => egui::Color32::from_rgb(205, 160, 110),
        "Masks" => egui::Color32::from_rgb(170, 210, 120),
        "Materials" => egui::Color32::from_rgb(220, 150, 100),
        "Water" => egui::Color32::from_rgb(90, 190, 240),
        "Grass" => egui::Color32::from_rgb(120, 210, 110),
        _ => return None,
    })
}

fn number(values: &BTreeMap<String, NodeValue>, key: &str) -> Option<f32> {
    match values.get(key)? {
        NodeValue::Number(value) => Some(*value),
        NodeValue::Vector(values) => values.first().copied(),
        NodeValue::Text(text) => text.trim().parse().ok(),
    }
}

fn vector(values: &BTreeMap<String, NodeValue>, key: &str) -> Option<[f32; 3]> {
    match values.get(key)? {
        NodeValue::Vector(values) if values.len() >= 3 => Some([values[0], values[1], values[2]]),
        NodeValue::Number(value) => Some([*value; 3]),
        _ => None,
    }
}

fn curve_text(values: &[f32]) -> String {
    values.chunks_exact(2).map(|pair| format!("{}:{}", pair[0], pair[1])).collect::<Vec<_>>().join(", ")
}

fn parse_curve(text: &str) -> Vec<f32> {
    text.split(',').filter_map(|pair| pair.split_once(':')).filter_map(|(t, v)| Some([t.trim().parse::<f32>().ok()?, v.trim().parse::<f32>().ok()?])).flatten().collect()
}

impl TerrainGraphEditor {
    pub fn open(path: PathBuf, graph: TerrainGraph) -> Self {
        let mut snarl = Snarl::new();
        let mut ids: HashMap<u32, NodeId> = HashMap::new();
        for node in &graph.nodes {
            let id = snarl.insert_node(egui::pos2(node.position[0], node.position[1]), EditorNode { kind: node.kind.clone(), values: node.values.clone() });
            ids.insert(node.id, id);
        }
        for link in &graph.links {
            let (Some(from), Some(to)) = (ids.get(&link.from.node), ids.get(&link.to.node)) else {
                continue;
            };
            let output = graph.nodes.iter().find(|node| node.id == link.from.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.output_index(&link.from.port));
            let input = graph.nodes.iter().find(|node| node.id == link.to.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.input_index(&link.to.port));
            if let (Some(output), Some(input)) = (output, input) {
                snarl.connect(OutPinId { node: *from, output }, InPinId { node: *to, input });
            }
        }
        let title = path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
        let comments = Comments::new(egui::Id::new(("terrain_graph_canvas", &path)), graph.comments.clone());
        let mut editor = Self {
            comments,
            path,
            title,
            snarl,
            dirty: false,
            open: true,
            status: Ok(String::from("Compiling…")),
            warnings: Vec::new(),
            error_node: None,
            ids: HashMap::new(),
            parameters: Vec::new(),
            values: BTreeMap::new(),
            palette: None,
            framed: false,
            origin: None,
            validate_due: Some(Instant::now()),
            compile_job: None,
            serial: 0,
            plan: None,
            preview_due: None,
            preview_job: None,
            preview: None,
            preview_info: String::new(),
            region: (1, bevy::math::Vec3::new(256.0, 128.0, 256.0)),
            root: None,
            published: false,
        };
        editor.graph();
        editor
    }

    pub fn graph(&mut self) -> TerrainGraph {
        let (graph, ids) = self.build_graph();
        self.ids = ids;
        graph
    }

    fn build_graph(&self) -> (TerrainGraph, HashMap<u32, NodeId>) {
        let mut graph = TerrainGraph::empty();
        let mut forward: HashMap<NodeId, u32> = HashMap::new();
        let mut back: HashMap<u32, NodeId> = HashMap::new();
        for (index, (node_id, position, node)) in self.snarl.nodes_pos_ids().enumerate() {
            let id = index as u32 + 1;
            forward.insert(node_id, id);
            back.insert(id, node_id);
            graph.nodes.push(GraphNode { id, kind: node.kind.clone(), position: [position.x, position.y], values: node.values.clone() });
        }
        for (from, to) in self.snarl.wires() {
            let output = self.snarl.get_node(from.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(from.output)).map(|port| port.name);
            let input = self.snarl.get_node(to.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(to.input)).map(|port| port.name);
            if let (Some(output), Some(input), Some(from_id), Some(to_id)) = (output, input, forward.get(&from.node), forward.get(&to.node)) {
                graph.links.push(Link { from: Endpoint { node: *from_id, port: output.to_string() }, to: Endpoint { node: *to_id, port: input.to_string() } });
            }
        }
        graph.comments = self.comments.items().to_vec();
        (graph, back)
    }

    pub fn saved_json(&mut self) -> String {
        let mut graph = self.graph();
        graph.format = TERRAIN_GRAPH_FORMAT;
        graph.to_json()
    }

    pub fn parameter_values(&self) -> Vec<(String, ParamValue)> {
        self.values.iter().map(|(name, value)| (name.clone(), value.clone())).collect()
    }

    pub fn set_parameter_values(&mut self, values: Vec<(String, ParamValue)>) {
        let next: BTreeMap<String, ParamValue> = values.into_iter().collect();
        if next != self.values {
            self.values = next;
            self.preview_due = Some(Instant::now());
        }
    }

    fn start_compile(&mut self) {
        let graph = self.graph();
        self.serial += 1;
        let serial = self.serial;
        let (sender, receiver) = unbounded();
        shade_core::tasks::spawn_blocking(move || {
            let _ = sender.send((serial, compile(&graph)));
        });
        self.compile_job = Some((serial, receiver));
    }

    fn poll_compile(&mut self) -> bool {
        let Some((serial, receiver)) = &self.compile_job else {
            return false;
        };
        let Ok((done, result)) = receiver.try_recv() else {
            return false;
        };
        if done != *serial {
            return false;
        }
        self.compile_job = None;
        match result {
            Ok(plan) => {
                let plan = Arc::new(plan);
                self.error_node = None;
                self.parameters = plan.parameters.clone();
                self.values.retain(|name, _| plan.parameters.iter().any(|parameter| parameter.name == *name));
                self.warnings = plan.warnings.clone();
                self.status = Ok(format!("{} nodes · {} per-voxel steps · {} material{} · {} water · {} grass", plan.node_count, plan.voxel_instructions(), plan.materials.len(), if plan.materials.len() == 1 { "" } else { "s" }, plan.water_bodies.len(), plan.grass.len()));
                if self.dirty || self.published {
                    shade_core::voxel::terrain::plans::set_override(&self.path, Ok(plan.clone()));
                    self.published = true;
                }
                self.plan = Some(plan);
                self.preview_due = Some(Instant::now());
            }
            Err(error) => {
                self.error_node = error.node.and_then(|node| self.ids.get(&node).copied()).map(|node| (node, error.message.clone()));
                self.status = Err(error.message.clone());
                if self.dirty || self.published {
                    shade_core::voxel::terrain::plans::set_override(&self.path, Err(error));
                    self.published = true;
                }
            }
        }
        true
    }

    fn start_preview(&mut self) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        self.serial += 1;
        let serial = self.serial;
        let (seed, size) = self.region;
        let values = self.parameter_values();
        let root = self.root.clone();
        let (sender, receiver) = unbounded();
        shade_core::tasks::spawn_blocking(move || {
            let preview = shade_core::voxel::terrain::preview::render(plan, seed, &values, size, PREVIEW_RESOLUTION, root.as_deref());
            let _ = sender.send((serial, preview));
        });
        self.preview_job = Some(PreviewJob { receiver, serial });
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.preview_job else {
            return;
        };
        let Ok((serial, preview)) = job.receiver.try_recv() else {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        };
        if serial != job.serial {
            return;
        }
        self.preview_job = None;
        let pixels: Vec<u8> = preview.pixels.iter().flatten().copied().collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([preview.size, preview.size], &pixels);
        match &mut self.preview {
            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
            None => self.preview = Some(ctx.load_texture(format!("terrain_preview_{}", self.path.display()), image, egui::TextureOptions::LINEAR)),
        }
        self.preview_info = format!("heights {:.0} to {:.0} studs · {:.0}% water", preview.low, preview.high, preview.water * 100.0);
    }

    pub fn close(&mut self) {
        if self.published {
            shade_core::voxel::terrain::plans::clear_override(&self.path);
            self.published = false;
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, image_files: &[String], material_names: &[String]) -> Vec<EditorRequest> {
        let mut requests = Vec::new();
        let mut open = self.open;
        let now = Instant::now();
        if let Some(due) = self.validate_due {
            if now >= due {
                self.validate_due = None;
                self.start_compile();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if self.compile_job.is_some() && !self.poll_compile() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if let Some(due) = self.preview_due
            && self.preview_job.is_none()
        {
            if now >= due {
                self.preview_due = None;
                self.start_preview();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        self.poll_preview(ctx);
        let title = format!("Terrain Graph · {}{}", self.title, if self.dirty { " *" } else { "" });
        egui::Window::new(title)
            .id(egui::Id::new(("terrain_graph_editor", &self.path)))
            .open(&mut open)
            .default_size(egui::vec2(1200.0, 680.0))
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Save").on_hover_text("Write the graph to disk").clicked() {
                        requests.push(EditorRequest::Save(self.path.clone(), self.saved_json()));
                        self.dirty = false;
                    }
                    ui.separator();
                    if ui.button("⟳ Generate").on_hover_text("Regenerate every TerrainGenerator that uses this graph").clicked() {
                        requests.push(EditorRequest::Generate(self.path.clone()));
                    }
                    if ui.button("Clear").on_hover_text("Remove the terrain those generators made").clicked() {
                        requests.push(EditorRequest::Clear(self.path.clone()));
                    }
                    ui.separator();
                    match &self.status {
                        Ok(message) => ui.colored_label(crate::appearance::palette(ui.ctx()).success, message),
                        Err(message) => ui.colored_label(ui.visuals().error_fg_color, message),
                    };
                });
                ui.separator();
                egui::Panel::right(egui::Id::new(("terrain_graph_side", &self.path)))
                    .resizable(false)
                    .exact_size(SIDE_WIDTH)
                    .show(ui, |ui| self.side_panel(ui, &mut requests, material_names));
                let canvas = ui.available_rect_before_wrap();
                let hovered = ui.rect_contains_pointer(canvas);
                let shift = self.origin.map(|previous| canvas.min - previous).unwrap_or(egui::Vec2::ZERO);
                self.origin = Some(canvas.min);
                let error = self.error_node.clone();
                let canvas_id = self.comments.canvas();
                let before = self.comments.arrangement(&self.snarl);
                let mut viewer = Viewer { changed: false, palette: &mut self.palette, framed: &mut self.framed, shift, image_files, error, comments: &mut self.comments, ctx: ui.ctx().clone() };
                SnarlWidget::new().id(canvas_id).style(style()).show(&mut self.snarl, &mut viewer, ui);
                let mut changed = viewer.changed;
                changed |= self.show_palette(ui.ctx());
                let arranged = self.comments.finish(ui.ctx(), hovered, &self.snarl, before);
                crate::graph_text::sharpen(ui.ctx(), graph_comments::layer(ui, canvas_id));
                if arranged {
                    self.dirty = true;
                }
                if changed {
                    self.dirty = true;
                    self.validate_due = Some(Instant::now() + VALIDATE_DELAY);
                }
            });
        if !open {
            self.close();
        }
        self.open = open;
        requests
    }

    fn show_palette(&mut self, ctx: &egui::Context) -> bool {
        let Some(palette) = &mut self.palette else {
            return false;
        };
        let entries: Vec<PaletteEntry> = NODES.iter().map(|spec| PaletteEntry { category: spec.category.to_string(), name: spec.name.to_string(), description: spec.description.to_string() }).collect();
        match palette.show(ctx, egui::Id::new(("terrain_graph_palette", &self.path)), &entries) {
            PaletteResult::Open => false,
            PaletteResult::Closed => {
                self.palette = None;
                false
            }
            PaletteResult::Comment => {
                if let Some(palette) = self.palette.take() {
                    self.comments.add(ctx, palette.graph_pos, &self.snarl);
                }
                false
            }
            PaletteResult::Chosen(kind) => {
                let Some(palette) = self.palette.take() else {
                    return false;
                };
                let mut values = BTreeMap::new();
                if let Some(found) = spec(&kind)
                    && found.input("Seed").is_some_and(|input| !input.uniform || kind != "Grass")
                {
                    let seed = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.subsec_nanos()).unwrap_or(7) % 9973) as f32;
                    values.insert(String::from("Seed"), NodeValue::Number(seed));
                }
                let created = self.snarl.insert_node(palette.graph_pos, EditorNode { kind: kind.clone(), values });
                let found = spec(&kind);
                match palette.source {
                    Some(WireSource::Out(pins)) => {
                        if let Some(output) = pins.first() {
                            let from = self.snarl.get_node(output.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(output.output)).map(|port| port.ty);
                            let input = found.and_then(|spec| spec.inputs.iter().position(|port| from.is_some_and(|from| port.ty.accepts(from))));
                            if let Some(input) = input {
                                self.snarl.connect(*output, InPinId { node: created, input });
                            }
                        }
                    }
                    Some(WireSource::In(pins)) => {
                        if let Some(input) = pins.first() {
                            let to = self.snarl.get_node(input.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(input.input)).map(|port| port.ty);
                            let output = found.and_then(|spec| spec.outputs.iter().position(|port| to.is_some_and(|to| to.accepts(port.ty))));
                            if let Some(output) = output {
                                for remote in self.snarl.in_pin(*input).remotes {
                                    self.snarl.disconnect(remote, *input);
                                }
                                self.snarl.connect(OutPinId { node: created, output }, *input);
                            }
                        }
                    }
                    None => {}
                }
                true
            }
        }
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, requests: &mut Vec<EditorRequest>, material_names: &[String]) {
        egui::ScrollArea::vertical().id_salt(("terrain_graph_side_scroll", &self.path)).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Preview").strong());
                if ui.small_button("↻").on_hover_text("Recompute the preview").clicked() {
                    self.preview_due = Some(Instant::now());
                }
                if self.preview_job.is_some() {
                    ui.spinner();
                }
            });
            let side = ui.available_width();
            match &self.preview {
                Some(texture) => {
                    ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(side, side)));
                }
                None => {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
                }
            }
            ui.weak(format!("Top-down, {:.0} × {:.0} studs, seed {}. {}", self.region.1.x, self.region.1.z, self.region.0, self.preview_info));
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Parameters").strong());
            if self.parameters.is_empty() {
                ui.weak("Add Parameter nodes to tune the terrain from here, the Properties panel or scripts (SetParameter).");
            }
            for parameter in self.parameters.clone() {
                ui.horizontal(|ui| {
                    ui.label(&parameter.name).on_hover_text(format!("{} parameter", parameter.kind.name()));
                    if let Some(value) = parameter_editor(ui, &parameter, self.values.get(&parameter.name), material_names) {
                        self.values.insert(parameter.name.clone(), value.clone());
                        requests.push(EditorRequest::SetParameter(self.path.clone(), parameter.name.clone(), parameter.kind, value));
                        self.preview_due = Some(Instant::now() + PREVIEW_DELAY);
                    }
                    if self.values.contains_key(&parameter.name) && ui.small_button("↺").on_hover_text("Back to the default").clicked() {
                        self.values.remove(&parameter.name);
                        requests.push(EditorRequest::SetParameter(self.path.clone(), parameter.name.clone(), parameter.kind, ParamValue::Unset));
                        self.preview_due = Some(Instant::now() + PREVIEW_DELAY);
                    }
                });
            }
            if let Some((_, message)) = &self.error_node {
                ui.add_space(8.0);
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            if !self.warnings.is_empty() {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Warnings").strong());
                for warning in &self.warnings {
                    ui.colored_label(ui.visuals().warn_fg_color, warning);
                }
            }
            ui.add_space(8.0);
            ui.weak("Right-click the canvas (or drop a wire) to add nodes. Hover a node for help.");
        });
    }
}

fn parameter_editor(ui: &mut egui::Ui, parameter: &ParameterDef, current: Option<&ParamValue>, material_names: &[String]) -> Option<ParamValue> {
    let defaults = parameter.default.map(|value| if value.is_finite() { value } else { 0.0 });
    let mut values = match current {
        Some(ParamValue::Values(values)) => *values,
        _ => defaults,
    };
    match parameter.kind {
        ParamKind::Number => {
            let speed = (values[0].abs() * 0.01).max(0.01);
            ui.add(egui::DragValue::new(&mut values[0]).speed(speed).max_decimals(3)).changed().then_some(ParamValue::Values(values))
        }
        ParamKind::Bool => {
            let mut on = values[0] > 0.5;
            ui.checkbox(&mut on, "").changed().then(|| ParamValue::Values([if on { 1.0 } else { 0.0 }, 0.0, 0.0]))
        }
        ParamKind::Vector => {
            let mut changed = false;
            for component in &mut values {
                changed |= ui.add(egui::DragValue::new(component).speed(0.1).max_decimals(2)).changed();
            }
            changed.then_some(ParamValue::Values(values))
        }
        ParamKind::Color => {
            let mut rgb = values.map(|value| value.clamp(0.0, 1.0));
            ui.color_edit_button_rgb(&mut rgb).changed().then_some(ParamValue::Values(rgb))
        }
        ParamKind::Material => {
            let chosen = match current {
                Some(ParamValue::Material(name)) => name.clone(),
                _ => parameter.default_material.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| String::from("(default)")),
            };
            let mut picked = None;
            egui::ComboBox::from_id_salt(("terrain_material_parameter", &parameter.name)).selected_text(&chosen).width(140.0).show_ui(ui, |ui| {
                if material_names.is_empty() {
                    ui.weak("No Material instances in the scene");
                }
                for name in material_names {
                    if ui.selectable_label(*name == chosen, name).clicked() {
                        picked = Some(ParamValue::Material(name.clone()));
                    }
                }
            });
            picked
        }
    }
}

struct Viewer<'a> {
    changed: bool,
    palette: &'a mut Option<NodePalette>,
    framed: &'a mut bool,
    shift: egui::Vec2,
    image_files: &'a [String],
    error: Option<(NodeId, String)>,
    comments: &'a mut Comments,
    ctx: egui::Context,
}

fn input_editor(ui: &mut egui::Ui, port: &InputSpec, values: &mut BTreeMap<String, NodeValue>) -> bool {
    match port.default {
        PinDefault::Number(default) if default.is_nan() && !values.contains_key(port.name) => {
            ui.weak("auto");
            false
        }
        PinDefault::Number(default) => {
            let mut value = number(values, port.name).unwrap_or(default);
            let span = (port.max - port.min).abs();
            let speed = if span > 1000.0 { (value.abs() * 0.01).max(0.05) } else { (span * 0.002).max(0.001) };
            let changed = ui.add(egui::DragValue::new(&mut value).speed(speed).range(port.min..=port.max).max_decimals(4)).changed();
            if changed {
                values.insert(port.name.to_string(), NodeValue::Number(value));
            }
            changed
        }
        PinDefault::Color(default) => {
            let mut rgb = vector(values, port.name).unwrap_or(default).map(|value| value.clamp(0.0, 1.0));
            let changed = ui.color_edit_button_rgb(&mut rgb).changed();
            if changed {
                values.insert(port.name.to_string(), NodeValue::Vector(rgb.to_vec()));
            }
            changed
        }
        PinDefault::Vector(default) => {
            let mut vector_value = vector(values, port.name).unwrap_or(default);
            let mut changed = false;
            for component in &mut vector_value {
                changed |= ui.add(egui::DragValue::new(component).speed(0.25).max_decimals(2)).changed();
            }
            if changed {
                values.insert(port.name.to_string(), NodeValue::Vector(vector_value.to_vec()));
            }
            changed
        }
        PinDefault::Position | PinDefault::Y => {
            ui.weak("point");
            false
        }
        PinDefault::None => false,
    }
}

fn field_editor(ui: &mut egui::Ui, id: egui::Id, field: &FieldSpec, values: &mut BTreeMap<String, NodeValue>, image_files: &[String]) -> bool {
    match field.kind {
        FieldKind::Choice(options) => {
            let current = values.get(field.name).and_then(NodeValue::text).filter(|value| options.contains(value)).unwrap_or(options[0]).to_string();
            let mut selected = current.clone();
            egui::ComboBox::from_id_salt(id.with(field.name)).selected_text(&selected).width(100.0).show_ui(ui, |ui| {
                for option in options {
                    ui.selectable_value(&mut selected, option.to_string(), *option);
                }
            });
            if selected != current {
                values.insert(field.name.to_string(), NodeValue::Text(selected));
                return true;
            }
            false
        }
        FieldKind::Toggle(default) => {
            let mut on = number(values, field.name).map(|value| value > 0.5).unwrap_or(default);
            if ui.checkbox(&mut on, field.name).changed() {
                values.insert(field.name.to_string(), NodeValue::Number(if on { 1.0 } else { 0.0 }));
                return true;
            }
            false
        }
        FieldKind::Text(default) => {
            let mut text = values.get(field.name).and_then(NodeValue::text).unwrap_or(default).to_string();
            if ui.add(egui::TextEdit::singleline(&mut text).desired_width(120.0)).changed() {
                values.insert(field.name.to_string(), NodeValue::Text(text));
                return true;
            }
            false
        }
        FieldKind::Image => {
            let mut path = values.get(field.name).and_then(NodeValue::text).unwrap_or("").to_string();
            let mut changed = ui.add(egui::TextEdit::singleline(&mut path).hint_text("textures/height.png").desired_width(120.0)).changed();
            let pick = ui.small_button("…").on_hover_text("Choose an image from assets");
            egui::Popup::menu(&pick).show(|ui| {
                if image_files.is_empty() {
                    ui.weak("No images in assets");
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for file in image_files {
                        if ui.button(file).clicked() {
                            path = file.clone();
                            changed = true;
                            ui.close();
                        }
                    }
                });
            });
            if changed {
                values.insert(field.name.to_string(), NodeValue::Text(path.replace('\\', "/")));
            }
            changed
        }
        FieldKind::Curve => {
            let current = match values.get(field.name) {
                Some(NodeValue::Vector(points)) => points.clone(),
                _ => vec![0.0, 0.0, 1.0, 1.0],
            };
            let mut changed = curve_widget(ui, id.with(("curve", field.name)), &current).map(|points| {
                values.insert(field.name.to_string(), NodeValue::Vector(points));
            });
            let key = id.with(("curve_text", field.name));
            let mut text = ui.data_mut(|data| data.get_temp::<String>(key)).unwrap_or_else(|| curve_text(&current));
            let response = ui.add(egui::TextEdit::singleline(&mut text).hint_text("0:0, 0.5:0.8, 1:1").desired_width(150.0)).on_hover_text("time:value pairs, separated by commas");
            ui.data_mut(|data| data.insert_temp(key, text.clone()));
            if response.lost_focus() {
                ui.data_mut(|data| data.remove::<String>(key));
            }
            if response.changed() {
                let parsed = parse_curve(&text);
                if parsed.len() >= 2 && parsed != current {
                    values.insert(field.name.to_string(), NodeValue::Vector(parsed));
                    changed = Some(());
                }
            }
            changed.is_some()
        }
    }
}

fn curve_widget(ui: &mut egui::Ui, id: egui::Id, points: &[f32]) -> Option<Vec<f32>> {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 70.0), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
    let curve = shade_core::voxel::terrain::plan::CurveDef::parse(points);
    let (low, high) = curve.points.iter().fold((0.0f32, 1.0f32), |(low, high), (_, value)| (low.min(*value), high.max(*value)));
    let to_screen = |t: f32, value: f32| egui::pos2(rect.left() + t.clamp(0.0, 1.0) * rect.width(), rect.bottom() - (value - low) / (high - low).max(1e-3) * rect.height());
    let line: Vec<egui::Pos2> = (0..=48).map(|step| step as f32 / 48.0).map(|t| to_screen(t, curve.sample(t))).collect();
    painter.add(egui::Shape::line(line, egui::Stroke::new(1.5, egui::Color32::from_rgb(110, 170, 250))));
    for (t, value) in &curve.points {
        painter.circle_filled(to_screen(*t, *value), 3.0, ui.visuals().strong_text_color());
    }
    let pointer = response.interact_pointer_pos()?;
    let t = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let value = low + (rect.bottom() - pointer.y) / rect.height() * (high - low).max(1e-3);
    let mut edited = curve.points.clone();
    let nearest = edited.iter().enumerate().min_by(|a, b| (a.1.0 - t).abs().total_cmp(&(b.1.0 - t).abs())).map(|(index, point)| (index, (point.0 - t).abs()));
    if response.secondary_clicked() {
        if let Some((index, distance)) = nearest
            && distance < 0.06
            && edited.len() > 2
        {
            edited.remove(index);
        }
    } else if response.double_clicked() {
        edited.push((t, value));
    } else if response.dragged() || response.clicked() {
        let held = ui.data_mut(|data| data.get_temp::<usize>(id));
        let index = match (held, nearest) {
            (Some(index), _) if index < edited.len() && response.dragged() => index,
            (_, Some((index, distance))) if distance < 0.08 => index,
            _ => return None,
        };
        ui.data_mut(|data| data.insert_temp(id, index));
        edited[index] = (t, value);
    }
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<usize>(id));
    }
    edited.sort_by(|a, b| a.0.total_cmp(&b.0));
    let flat: Vec<f32> = edited.iter().flat_map(|(t, value)| [*t, *value]).collect();
    (flat != points).then_some(flat)
}

impl SnarlViewer<EditorNode> for Viewer<'_> {
    fn title(&mut self, node: &EditorNode) -> String {
        node.kind.clone()
    }

    fn show_header(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let title = snarl.get_node(node).map(|node| node.kind.clone()).unwrap_or_default();
        let found = spec(&title);
        let longest = found.map(|spec| spec.inputs.iter().map(|port| port.name.len()).chain(spec.outputs.iter().map(|port| port.name.len())).max().unwrap_or(0)).unwrap_or(0);
        ui.set_min_width(longest as f32 * NODE_CHAR_WIDTH + 70.0);
        let failed = self.error.as_ref().filter(|(error_node, _)| *error_node == node);
        let color = if failed.is_some() || found.is_none() { ui.visuals().error_fg_color } else { found.and_then(|spec| category_color(spec.category)).map(|color| crate::appearance::readable(ui.visuals(), color)).unwrap_or(ui.visuals().strong_text_color()) };
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(if failed.is_some() { format!("⚠ {title}") } else { title.clone() }).strong().color(color));
            if let Some((_, message)) = failed {
                ui.add(egui::Label::new(egui::RichText::new(message).small().color(ui.visuals().error_fg_color)).wrap_mode(egui::TextWrapMode::Wrap));
            }
        });
    }

    fn current_transform(&mut self, to_global: &mut egui::emath::TSTransform, snarl: &mut Snarl<EditorNode>) {
        to_global.translation += self.shift;
        if !std::mem::replace(self.framed, true) {
            let mut bounds = egui::Rect::NOTHING;
            for (_, position, _) in snarl.nodes_pos_ids() {
                bounds.extend_with(position);
            }
            if bounds.is_finite() {
                let zoom = (1400.0 / bounds.width().max(1.0)).clamp(0.45, INITIAL_ZOOM);
                let center = bounds.center().to_vec2();
                let screen = to_global.translation + center * to_global.scaling;
                to_global.scaling = zoom;
                to_global.translation = screen - center * zoom;
            }
        }
        self.comments.begin(&self.ctx, *to_global, snarl);
    }

    fn draw_background(&mut self, background: Option<&BackgroundPattern>, viewport: &egui::Rect, snarl_style: &SnarlStyle, style: &egui::Style, painter: &egui::Painter, snarl: &Snarl<EditorNode>) {
        if let Some(background) = background {
            background.draw(viewport, snarl_style, style, painter);
        }
        self.comments.show(painter, viewport, snarl);
    }

    fn final_node_rect(&mut self, node: NodeId, rect: egui::Rect, _ui: &mut egui::Ui, _snarl: &mut Snarl<EditorNode>) {
        self.comments.note_node(node, rect);
    }

    fn inputs(&mut self, node: &EditorNode) -> usize {
        spec(&node.kind).map(|spec| spec.inputs.len()).unwrap_or(0)
    }

    fn outputs(&mut self, node: &EditorNode) -> usize {
        spec(&node.kind).map(|spec| spec.outputs.len()).unwrap_or(0)
    }

    fn show_input(&mut self, pin: &InPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let Some(port) = snarl.get_node(pin.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(pin.id.input)).copied() else {
            return PinInfo::circle();
        };
        ui.add_space(PIN_GAP);
        let label = ui.add(egui::Label::new(port.name).wrap_mode(egui::TextWrapMode::Extend));
        label.on_hover_text(format!("{}{}", port.ty.name(), if port.uniform { " (the same everywhere: a value or Parameter)" } else { "" }));
        if pin.remotes.is_empty()
            && let Some(node) = snarl.get_node_mut(pin.id.node)
        {
            self.changed |= input_editor(ui, &port, &mut node.values);
        }
        let info = PinInfo::circle().with_fill(kind_color(port.ty));
        if port.uniform { info.with_stroke(egui::Stroke::new(1.5, ui.visuals().strong_text_color())) } else { info }
    }

    fn show_output(&mut self, pin: &OutPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let Some(port) = snarl.get_node(pin.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(pin.id.output)).copied() else {
            return PinInfo::circle();
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(PIN_GAP);
            ui.add(egui::Label::new(port.name).wrap_mode(egui::TextWrapMode::Extend)).on_hover_text(port.ty.name());
        });
        PinInfo::circle().with_fill(kind_color(port.ty))
    }

    fn has_body(&mut self, node: &EditorNode) -> bool {
        spec(&node.kind).is_some_and(|spec| !spec.fields.is_empty())
    }

    fn show_body(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let id = ui.id().with(("terrain_node", node));
        let Some(editor_node) = snarl.get_node_mut(node) else {
            return;
        };
        let Some(spec) = spec(&editor_node.kind) else {
            return;
        };
        let mut edited = false;
        ui.vertical(|ui| {
            for field in spec.fields {
                ui.horizontal(|ui| {
                    if !matches!(field.kind, FieldKind::Toggle(_)) {
                        ui.label(field.name);
                    }
                    edited |= field_editor(ui, id, field, &mut editor_node.values, self.image_files);
                });
            }
        });
        self.changed |= edited;
    }

    fn has_on_hover_popup(&mut self, node: &EditorNode) -> bool {
        spec(&node.kind).is_some()
    }

    fn show_on_hover_popup(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        if let Some(spec) = snarl.get_node(node).and_then(|node| spec(&node.kind)) {
            ui.set_max_width(320.0);
            ui.label(egui::RichText::new(spec.category).weak());
            ui.label(spec.description);
        }
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<EditorNode>) {
        let output = snarl.get_node(from.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(from.id.output)).map(|port| port.ty);
        let input = snarl.get_node(to.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(to.id.input)).map(|port| port.ty);
        if let (Some(output), Some(input)) = (output, input)
            && !input.accepts(output)
        {
            return;
        }
        for remote in &to.remotes {
            snarl.disconnect(*remote, to.id);
        }
        snarl.connect(from.id, to.id);
        self.changed = true;
    }

    fn disconnect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<EditorNode>) {
        snarl.disconnect(from.id, to.id);
        self.changed = true;
    }

    fn drop_inputs(&mut self, pin: &InPin, snarl: &mut Snarl<EditorNode>) {
        snarl.drop_inputs(pin.id);
        self.changed = true;
    }

    fn drop_outputs(&mut self, pin: &OutPin, snarl: &mut Snarl<EditorNode>) {
        snarl.drop_outputs(pin.id);
        self.changed = true;
    }

    fn has_graph_menu(&mut self, _position: egui::Pos2, _snarl: &mut Snarl<EditorNode>) -> bool {
        true
    }

    fn show_graph_menu(&mut self, position: egui::Pos2, ui: &mut egui::Ui, _snarl: &mut Snarl<EditorNode>) {
        *self.palette = Some(NodePalette::new(position, ui.max_rect().min, None));
        ui.close();
    }

    fn has_dropped_wire_menu(&mut self, _source: AnyPins, _snarl: &mut Snarl<EditorNode>) -> bool {
        true
    }

    fn show_dropped_wire_menu(&mut self, position: egui::Pos2, ui: &mut egui::Ui, source: AnyPins, _snarl: &mut Snarl<EditorNode>) {
        let source = match source {
            AnyPins::Out(pins) => WireSource::Out(pins.to_vec()),
            AnyPins::In(pins) => WireSource::In(pins.to_vec()),
        };
        *self.palette = Some(NodePalette::new(position, ui.max_rect().min, Some(source)));
        ui.close();
    }

    fn has_node_menu(&mut self, _node: &EditorNode) -> bool {
        true
    }

    fn show_node_menu(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        if ui.button("Add Comment").on_hover_text("Wrap this node, or the selection it belongs to, in a comment box (C)").clicked() {
            self.comments.wrap_node(node);
            ui.close();
        }
        if ui.button("Duplicate").clicked() {
            if let Some(info) = snarl.get_node_info(node).cloned() {
                snarl.insert_node(info.pos + egui::vec2(30.0, 30.0), info.value);
                self.changed = true;
            }
            ui.close();
        }
        if ui.button("Delete").clicked() {
            snarl.remove_node(node);
            self.changed = true;
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_round_trips_templates_and_curves() {
        for (name, _) in shade_core::voxel::terrain::templates::TEMPLATES {
            let graph = shade_core::voxel::terrain::templates::template(name);
            let mut editor = TerrainGraphEditor::open(PathBuf::from(format!("{name}.shadterrain")), graph.clone());
            let rebuilt = editor.graph();
            assert_eq!(rebuilt.nodes.len(), graph.nodes.len(), "{name}");
            assert_eq!(rebuilt.links.len(), graph.links.len(), "{name}");
            assert!(compile(&rebuilt).is_ok(), "{name} still compiles after the editor round trip");
            let parsed = TerrainGraph::parse(editor.saved_json().as_bytes()).unwrap();
            assert_eq!(parsed.nodes.len(), graph.nodes.len());
        }
        let points = parse_curve("0:0, 0.5:0.8, 1:1");
        assert_eq!(points, vec![0.0, 0.0, 0.5, 0.8, 1.0, 1.0]);
        assert_eq!(parse_curve(&curve_text(&points)), points);
    }
}
