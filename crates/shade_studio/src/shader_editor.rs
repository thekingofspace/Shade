use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bevy_egui::egui;
use egui_snarl::ui::{AnyPins, BackgroundPattern, NodeLayout, PinInfo, PinPlacement, SnarlPin, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use shade_core::shading::{Endpoint, NodeDef, NodeLibrary, NodeValue, PortDef, ShaderGraph, ValueType, compile, library_for};

use crate::graph_comments::{self, Comments};
use crate::node_palette::{NodePalette, PaletteEntry, PaletteResult, WireSource};

#[derive(Clone, Debug)]
pub struct EditorNode {
    kind: String,
    values: BTreeMap<String, NodeValue>,
}

pub struct ShaderEditor {
    pub path: PathBuf,
    pub title: String,
    snarl: Snarl<EditorNode>,
    library: NodeLibrary,
    pub dirty: bool,
    status: Result<String, String>,
    pub open: bool,
    palette: Option<NodePalette>,
    framed: bool,
    origin: Option<egui::Pos2>,
    compile_due: Option<std::time::Instant>,
    comments: Comments,
}

const COMPILE_DELAY: std::time::Duration = std::time::Duration::from_millis(250);
const INITIAL_ZOOM: f32 = 0.85;
const PIN_GAP: f32 = 6.0;

fn style() -> SnarlStyle {
    SnarlStyle {
        node_layout: Some(NodeLayout::sandwich()),
        pin_placement: Some(PinPlacement::Edge),
        header_drag_space: Some(egui::vec2(6.0, 0.0)),
        min_scale: Some(0.2),
        max_scale: Some(2.0),
        ..SnarlStyle::new()
    }
}

fn type_color(value_type: ValueType) -> egui::Color32 {
    match value_type {
        ValueType::Float => egui::Color32::from_rgb(150, 160, 175),
        ValueType::Vec2 => egui::Color32::from_rgb(110, 200, 140),
        ValueType::Vec3 => egui::Color32::from_rgb(240, 200, 80),
        ValueType::Vec4 => egui::Color32::from_rgb(220, 120, 220),
        ValueType::Dynamic => egui::Color32::from_rgb(110, 170, 250),
    }
}

impl ShaderEditor {
    pub fn open(path: PathBuf, project_root: Option<&std::path::Path>, graph: ShaderGraph) -> Self {
        let (library, _) = library_for(project_root);
        let mut snarl = Snarl::new();
        let mut ids: HashMap<u32, NodeId> = HashMap::new();
        for node in &graph.nodes {
            let id = snarl.insert_node(
                egui::pos2(node.position[0], node.position[1]),
                EditorNode { kind: node.kind.clone(), values: node.values.clone() },
            );
            ids.insert(node.id, id);
        }
        for link in &graph.links {
            let (Some(from), Some(to)) = (ids.get(&link.from.node), ids.get(&link.to.node)) else {
                continue;
            };
            let from_def = graph.node(link.from.node).and_then(|node| library.get(&node.kind));
            let to_def = graph.node(link.to.node).and_then(|node| library.get(&node.kind));
            let output = from_def.and_then(|def| def.outputs.iter().position(|port| port.name == link.from.port));
            let input = to_def.and_then(|def| def.inputs.iter().position(|port| port.name == link.to.port));
            if let (Some(output), Some(input)) = (output, input) {
                snarl.connect(OutPinId { node: *from, output }, InPinId { node: *to, input });
            }
        }
        let title = path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
        let comments = Comments::new(egui::Id::new(("shader_graph_canvas", &path)), graph.comments.clone());
        let mut editor = Self { path, title, snarl, library, dirty: false, status: Ok(String::new()), open: true, palette: None, framed: false, origin: None, compile_due: None, comments };
        editor.recompile();
        editor
    }

    pub fn graph(&self) -> ShaderGraph {
        let mut graph = ShaderGraph { format: shade_core::shading::graph::GRAPH_FORMAT, ..ShaderGraph::default() };
        let mut ids: HashMap<NodeId, u32> = HashMap::new();
        for (index, (node_id, position, node)) in self.snarl.nodes_pos_ids().enumerate() {
            let id = index as u32 + 1;
            ids.insert(node_id, id);
            graph.nodes.push(shade_core::shading::GraphNode {
                id,
                kind: node.kind.clone(),
                position: [position.x, position.y],
                values: node.values.clone(),
            });
        }
        for (from, to) in self.snarl.wires() {
            let from_kind = self.snarl.get_node(from.node).map(|node| node.kind.clone()).unwrap_or_default();
            let to_kind = self.snarl.get_node(to.node).map(|node| node.kind.clone()).unwrap_or_default();
            let output = self.library.get(&from_kind).and_then(|def| def.outputs.get(from.output)).map(|port| port.name.clone());
            let input = self.library.get(&to_kind).and_then(|def| def.inputs.get(to.input)).map(|port| port.name.clone());
            if let (Some(output), Some(input), Some(from_id), Some(to_id)) = (output, input, ids.get(&from.node), ids.get(&to.node)) {
                graph.links.push(shade_core::shading::Link {
                    from: Endpoint { node: *from_id, port: output },
                    to: Endpoint { node: *to_id, port: input },
                });
            }
        }
        graph.comments = self.comments.items().to_vec();
        graph
    }

    fn recompile(&mut self) {
        self.status = compile(&self.graph(), &self.library).map(|compiled| {
            format!("Compiled ({} texture{})", compiled.textures.len(), if compiled.textures.len() == 1 { "" } else { "s" })
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<(PathBuf, String)> {
        let mut save = None;
        let mut open = self.open;
        let title = format!("Shader Graph · {}{}", self.title, if self.dirty { " *" } else { "" });
        egui::Window::new(title)
            .id(egui::Id::new(("shader_editor", &self.path)))
            .open(&mut open)
            .default_size(egui::vec2(980.0, 560.0))
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Save").on_hover_text("Write the graph to disk; parts using it update immediately").clicked() {
                        save = Some((self.path.clone(), self.graph().to_json()));
                        self.dirty = false;
                    }
                    ui.separator();
                    match &self.status {
                        Ok(message) => ui.colored_label(crate::appearance::palette(ui.ctx()).success, message),
                        Err(message) => ui.colored_label(ui.visuals().error_fg_color, message),
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak("Right-click the canvas to add nodes");
                    });
                });
                ui.separator();
                let canvas = ui.available_rect_before_wrap();
                let hovered = ui.rect_contains_pointer(canvas);
                let shift = self.origin.map(|previous| canvas.min - previous).unwrap_or(egui::Vec2::ZERO);
                self.origin = Some(canvas.min);
                let canvas_id = self.comments.canvas();
                let before = self.comments.arrangement(&self.snarl);
                let mut viewer = Viewer { library: &self.library, changed: false, palette: &mut self.palette, framed: &mut self.framed, shift, comments: &mut self.comments, ctx: ui.ctx().clone() };
                SnarlWidget::new().id(canvas_id).style(style()).show(&mut self.snarl, &mut viewer, ui);
                let mut changed = viewer.changed;
                changed |= self.show_palette(ui.ctx());
                let arranged = self.comments.finish(ui.ctx(), hovered, &self.snarl, before);
                crate::graph_text::sharpen(ui.ctx(), graph_comments::layer(ui, canvas_id));
                if changed {
                    self.compile_due = Some(std::time::Instant::now() + COMPILE_DELAY);
                }
                if changed || arranged {
                    self.dirty = true;
                }
            });
        if let Some(due) = self.compile_due {
            let now = std::time::Instant::now();
            if now >= due {
                self.compile_due = None;
                self.recompile();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        self.open = open;
        save
    }
}

impl ShaderEditor {
    fn show_palette(&mut self, ctx: &egui::Context) -> bool {
        let Some(palette) = &mut self.palette else {
            return false;
        };
        let entries: Vec<PaletteEntry> = self
            .library
            .all()
            .map(|def| PaletteEntry { category: def.category.clone(), name: def.name.clone(), description: def.description.clone() })
            .collect();
        match palette.show(ctx, egui::Id::new(("shader_palette", &self.path)), &entries) {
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
                let created = self.snarl.insert_node(palette.graph_pos, EditorNode { kind: kind.clone(), values: BTreeMap::new() });
                let (inputs, outputs) = self.library.get(&kind).map(|def| (def.inputs.len(), def.outputs.len())).unwrap_or((0, 0));
                match palette.source {
                    Some(WireSource::Out(pins)) if inputs > 0 => {
                        if let Some(output) = pins.first() {
                            self.snarl.connect(*output, InPinId { node: created, input: 0 });
                        }
                    }
                    Some(WireSource::In(pins)) if outputs > 0 => {
                        if let Some(input) = pins.first() {
                            for remote in self.snarl.in_pin(*input).remotes {
                                self.snarl.disconnect(remote, *input);
                            }
                            self.snarl.connect(OutPinId { node: created, output: 0 }, *input);
                        }
                    }
                    _ => {}
                }
                true
            }
        }
    }
}

struct Viewer<'a> {
    library: &'a NodeLibrary,
    changed: bool,
    palette: &'a mut Option<NodePalette>,
    framed: &'a mut bool,
    shift: egui::Vec2,
    comments: &'a mut Comments,
    ctx: egui::Context,
}

impl Viewer<'_> {
    fn definition(&self, node: &EditorNode) -> Option<&NodeDef> {
        self.library.get(&node.kind)
    }

    fn value_editor(&mut self, ui: &mut egui::Ui, port: &PortDef, value: &mut BTreeMap<String, NodeValue>) {
        let stored = value.get(&port.name).and_then(NodeValue::components);
        if stored.is_none() && port.default_expr.is_some() {
            if ui.small_button("auto").on_hover_text("Uses the part or Material value. Click to set a constant.").clicked() {
                let dimension = port.value_type.dimension();
                value.insert(port.name.clone(), NodeValue::Vector(vec![if port.color { 1.0 } else { 0.0 }; dimension]));
                self.changed = true;
            }
            return;
        }
        let dimension = port.value_type.dimension();
        let mut components = stored.unwrap_or_else(|| port.default.clone());
        components.resize(dimension.max(1), components.first().copied().unwrap_or(0.0));
        let mut edited = false;
        if port.color && dimension >= 3 {
            let mut rgb = [components[0], components[1], components[2]];
            edited |= ui.color_edit_button_rgb(&mut rgb).changed();
            components[..3].copy_from_slice(&rgb);
        } else {
            for component in components.iter_mut() {
                edited |= ui.add(egui::DragValue::new(component).speed(0.01).max_decimals(3)).changed();
            }
        }
        if port.default_expr.is_some() && ui.small_button("×").on_hover_text("Back to the part or Material value").clicked() {
            value.remove(&port.name);
            self.changed = true;
            return;
        }
        if edited {
            let stored = if components.len() == 1 { NodeValue::Number(components[0]) } else { NodeValue::Vector(components) };
            value.insert(port.name.clone(), stored);
            self.changed = true;
        }
    }

}

impl SnarlViewer<EditorNode> for Viewer<'_> {
    fn title(&mut self, node: &EditorNode) -> String {
        node.kind.clone()
    }

    fn show_header(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let title = snarl.get_node(node).map(|node| node.kind.clone()).unwrap_or_default();
        let longest = self
            .library
            .get(&title)
            .map(|def| def.outputs.iter().chain(&def.inputs).map(|port| port.name.len()).max().unwrap_or(0))
            .unwrap_or(0);
        ui.set_min_width(longest as f32 * 7.5 + 44.0);
        ui.label(egui::RichText::new(title).strong());
    }

    fn current_transform(&mut self, to_global: &mut egui::emath::TSTransform, snarl: &mut Snarl<EditorNode>) {
        to_global.translation += self.shift;
        if !std::mem::replace(self.framed, true) {
            let mut bounds = egui::Rect::NOTHING;
            for (_, position, _) in snarl.nodes_pos_ids() {
                bounds.extend_with(position);
            }
            if bounds.is_finite() && to_global.scaling > INITIAL_ZOOM {
                let center = bounds.center().to_vec2();
                let screen = to_global.translation + center * to_global.scaling;
                to_global.scaling = INITIAL_ZOOM;
                to_global.translation = screen - center * INITIAL_ZOOM;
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
        self.definition(node).map(|def| def.inputs.len()).unwrap_or(0)
    }

    fn outputs(&mut self, node: &EditorNode) -> usize {
        self.definition(node).map(|def| def.outputs.len()).unwrap_or(0)
    }

    fn show_input(&mut self, pin: &InPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let Some(node) = snarl.get_node(pin.id.node).cloned() else {
            return PinInfo::circle();
        };
        let Some(port) = self.definition(&node).and_then(|def| def.inputs.get(pin.id.input)).cloned() else {
            return PinInfo::circle();
        };
        ui.add_space(PIN_GAP);
        ui.add(egui::Label::new(&port.name).wrap_mode(egui::TextWrapMode::Extend));
        if pin.remotes.is_empty()
            && let Some(node) = snarl.get_node_mut(pin.id.node)
        {
            self.value_editor(ui, &port, &mut node.values);
        }
        PinInfo::circle().with_fill(type_color(port.value_type))
    }

    fn show_output(&mut self, pin: &OutPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let port = snarl
            .get_node(pin.id.node)
            .and_then(|node| self.definition(node))
            .and_then(|def| def.outputs.get(pin.id.output))
            .cloned();
        let Some(port) = port else {
            return PinInfo::circle();
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(PIN_GAP);
            ui.add(egui::Label::new(&port.name).wrap_mode(egui::TextWrapMode::Extend));
        });
        PinInfo::circle().with_fill(type_color(port.value_type))
    }

    fn has_body(&mut self, node: &EditorNode) -> bool {
        self.definition(node).is_some_and(|def| def.texture || def.parameter)
    }

    fn show_body(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let parameter = snarl.get_node(node).and_then(|node| self.definition(node)).is_some_and(|def| def.parameter);
        let Some(node) = snarl.get_node_mut(node) else {
            return;
        };
        if parameter {
            use shade_core::shading::compile::{PARAMETER_DEFAULT, PARAMETER_NAME, PARAMETER_TYPE};
            use shade_core::shading::parameters::ParameterKind;
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let mut name = node.values.get(PARAMETER_NAME).and_then(|value| value.text()).unwrap_or("Parameter").to_string();
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(110.0)).changed() {
                        node.values.insert(PARAMETER_NAME.to_string(), NodeValue::Text(name));
                        self.changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Type").on_hover_text("How the Properties panel edits this parameter");
                    let current = node.values.get(PARAMETER_TYPE).and_then(|value| value.text()).and_then(ParameterKind::parse);
                    let mut chosen = current;
                    egui::ComboBox::from_id_salt(ui.make_persistent_id("parameter_type")).selected_text(current.map(ParameterKind::name).unwrap_or("Auto")).width(90.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, None, "Auto");
                        for kind in ParameterKind::ALL {
                            ui.selectable_value(&mut chosen, Some(kind), kind.name());
                        }
                    });
                    if chosen != current {
                        match chosen {
                            Some(kind) => {
                                node.values.insert(PARAMETER_TYPE.to_string(), NodeValue::Text(kind.name().to_string()));
                            }
                            None => {
                                node.values.remove(PARAMETER_TYPE);
                            }
                        }
                        self.changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Default").on_hover_text("Used until a script calls SetParameter");
                    let mut values = node.values.get(PARAMETER_DEFAULT).and_then(NodeValue::components).unwrap_or_else(|| vec![0.0; 4]);
                    values.resize(4, 0.0);
                    let mut edited = false;
                    for value in values.iter_mut() {
                        edited |= ui.add(egui::DragValue::new(value).speed(0.01).max_decimals(3)).changed();
                    }
                    if edited {
                        node.values.insert(PARAMETER_DEFAULT.to_string(), NodeValue::Vector(values));
                        self.changed = true;
                    }
                });
            });
            return;
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label("Name").on_hover_text("Makes this an image parameter: the Properties panel lists it and scripts set it with SetTexture(Name, image)");
                let mut name = node.values.get(shade_core::shading::TEXTURE_NAME).and_then(|value| value.text()).unwrap_or("").to_string();
                let response = ui.add(egui::TextEdit::singleline(&mut name).hint_text("Pattern").desired_width(110.0));
                if response.changed() {
                    node.values.insert(shade_core::shading::TEXTURE_NAME.to_string(), NodeValue::Text(name.trim().to_string()));
                    self.changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Default").on_hover_text("Optional image under assets/, used until a script or the Properties panel sets one. Without it the node samples white and HasImage is 0");
                let mut path = node.values.get("Path").and_then(|value| value.text()).unwrap_or("").to_string();
                let response = ui.add(egui::TextEdit::singleline(&mut path).hint_text("optional").desired_width(110.0));
                if response.changed() {
                    node.values.insert(String::from("Path"), NodeValue::Text(path.replace('\\', "/")));
                    self.changed = true;
                }
            });
        });
    }

    fn has_on_hover_popup(&mut self, node: &EditorNode) -> bool {
        self.definition(node).is_some_and(|def| !def.description.is_empty())
    }

    fn show_on_hover_popup(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        if let Some(def) = snarl.get_node(node).and_then(|node| self.definition(node)) {
            ui.label(&def.description);
        }
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<EditorNode>) {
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
