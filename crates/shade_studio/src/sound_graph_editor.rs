use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy_egui::egui;
use egui_snarl::ui::{AnyPins, BackgroundPattern, NodeLayout, PinInfo, PinPlacement, SnarlPin, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use shade_core::sound::graph::{Endpoint, GraphNode, Link, NodeValue, SOUND_GRAPH_FORMAT, SoundGraph, compile, input_count, output_count};
use shade_core::sound::nodes::{FieldKind, FieldSpec, InputSpec, NODES, PortKind, spec};
use shade_core::sound::wired::Preview;

use crate::graph_comments::{self, Comments};
use crate::node_palette::{NodePalette, PaletteEntry, PaletteResult, WireSource};

#[derive(Clone, Debug)]
pub struct EditorNode {
    kind: String,
    values: BTreeMap<String, NodeValue>,
}

pub struct SoundGraphEditor {
    pub path: PathBuf,
    pub title: String,
    root: PathBuf,
    snarl: Snarl<EditorNode>,
    pub dirty: bool,
    pub open: bool,
    status: Result<String, String>,
    parameters: Vec<(String, f32)>,
    inputs: Vec<String>,
    palette: Option<NodePalette>,
    framed: bool,
    origin: Option<egui::Pos2>,
    preview: Preview,
    restart_at: Option<Instant>,
    preview_error: Option<String>,
    validate_due: Option<Instant>,
    comments: Comments,
}

const VALIDATE_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

const INITIAL_ZOOM: f32 = 0.85;
const PIN_GAP: f32 = 6.0;
const SIDE_WIDTH: f32 = 240.0;
const SCOPE_HEIGHT: f32 = 90.0;
const RESTART_DELAY: Duration = Duration::from_millis(300);
const NODE_CHAR_WIDTH: f32 = 7.5;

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

fn kind_color(kind: PortKind) -> egui::Color32 {
    match kind {
        PortKind::Audio => egui::Color32::from_rgb(110, 205, 140),
        PortKind::Control => egui::Color32::from_rgb(110, 170, 250),
        PortKind::Trigger => egui::Color32::from_rgb(245, 170, 70),
    }
}

fn number(values: &BTreeMap<String, NodeValue>, key: &str) -> Option<f32> {
    match values.get(key)? {
        NodeValue::Number(value) => Some(*value),
        NodeValue::Vector(values) => values.first().copied(),
        NodeValue::Text(text) => text.trim().parse().ok(),
    }
}

fn steps_text(values: &[f32]) -> String {
    values.iter().map(|value| format!("{value}")).collect::<Vec<_>>().join(", ")
}

impl SoundGraphEditor {
    pub fn open(path: PathBuf, root: PathBuf, graph: SoundGraph) -> Self {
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
        let comments = Comments::new(egui::Id::new(("sound_graph_canvas", &path)), graph.comments.clone());
        let mut editor = Self {
            comments,
            path,
            title,
            root,
            snarl,
            dirty: false,
            open: true,
            status: Ok(String::new()),
            parameters: Vec::new(),
            inputs: Vec::new(),
            palette: None,
            framed: false,
            origin: None,
            preview: Preview::new(),
            restart_at: None,
            preview_error: None,
            validate_due: None,
        };
        editor.validate();
        editor
    }

    pub fn graph(&self) -> SoundGraph {
        let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
        let mut ids: HashMap<NodeId, u32> = HashMap::new();
        for (index, (node_id, position, node)) in self.snarl.nodes_pos_ids().enumerate() {
            let id = index as u32 + 1;
            ids.insert(node_id, id);
            graph.nodes.push(GraphNode { id, kind: node.kind.clone(), position: [position.x, position.y], values: node.values.clone() });
        }
        for (from, to) in self.snarl.wires() {
            let output = self.snarl.get_node(from.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(from.output)).map(|port| port.name);
            let input = self.snarl.get_node(to.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(to.input)).map(|port| port.name);
            if let (Some(output), Some(input), Some(from_id), Some(to_id)) = (output, input, ids.get(&from.node), ids.get(&to.node)) {
                graph.links.push(Link { from: Endpoint { node: *from_id, port: output.to_string() }, to: Endpoint { node: *to_id, port: input.to_string() } });
            }
        }
        graph.comments = self.comments.items().to_vec();
        graph
    }

    fn validate(&mut self) {
        match compile(&self.graph()) {
            Ok(compiled) => {
                self.parameters = compiled.parameters.clone();
                self.inputs = compiled.inputs.clone();
                let mut message = format!("{} active node{}", compiled.node_count(), if compiled.node_count() == 1 { "" } else { "s" });
                if let Some(warning) = compiled.warnings.first() {
                    message = format!("{message} · {warning}");
                }
                self.status = Ok(message);
            }
            Err(error) => self.status = Err(error),
        }
    }

    fn start_preview(&mut self) {
        self.restart_at = None;
        self.preview_error = match self.preview.start(&self.graph(), &self.root) {
            Ok(_) => None,
            Err(error) => Some(error),
        };
    }

    pub fn stop_preview(&mut self) {
        self.preview.stop();
        self.restart_at = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, audio_files: &[String]) -> Option<(PathBuf, String)> {
        let mut save = None;
        let mut open = self.open;
        let previewing = self.preview.poll();
        if previewing {
            ctx.request_repaint();
        }
        if let Some(due) = self.validate_due {
            let now = Instant::now();
            if now >= due {
                self.validate_due = None;
                self.validate();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if let Some(at) = self.restart_at
            && Instant::now() >= at
        {
            if self.preview.is_active() {
                self.start_preview();
            }
            self.restart_at = None;
        }
        let title = format!("Sound Graph · {}{}", self.title, if self.dirty { " *" } else { "" });
        egui::Window::new(title)
            .id(egui::Id::new(("sound_graph_editor", &self.path)))
            .open(&mut open)
            .default_size(egui::vec2(1100.0, 600.0))
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Save").on_hover_text("Write the graph; playing WiredSounds pick it up").clicked() {
                        save = Some((self.path.clone(), self.graph().to_json()));
                        self.dirty = false;
                    }
                    ui.separator();
                    let label = if self.preview.is_active() { "■ Stop" } else { "▶ Preview" };
                    if ui.button(label).on_hover_text("Play the graph through your speakers").clicked() {
                        if self.preview.is_active() {
                            self.stop_preview();
                        } else {
                            self.start_preview();
                        }
                    }
                    ui.add(egui::Slider::new(&mut self.preview.volume, 0.0..=2.0).text("Volume").show_value(false));
                    if self.preview.is_waiting() {
                        ui.weak(if shade_core::sound::audio_unavailable() { "No audio device" } else { "Loading…" });
                    } else if self.preview.is_active() {
                        ui.monospace(format!("{:.2}s", self.preview.time()));
                    }
                    ui.separator();
                    match &self.status {
                        Ok(message) => ui.colored_label(crate::appearance::palette(ui.ctx()).success, message),
                        Err(message) => ui.colored_label(ui.visuals().error_fg_color, message),
                    };
                    if let Some(error) = &self.preview_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
                ui.separator();
                egui::Panel::right(egui::Id::new(("sound_graph_side", &self.path)))
                    .resizable(false)
                    .exact_size(SIDE_WIDTH)
                    .show(ui, |ui| self.side_panel(ui));
                let canvas = ui.available_rect_before_wrap();
                let hovered = ui.rect_contains_pointer(canvas);
                let shift = self.origin.map(|previous| canvas.min - previous).unwrap_or(egui::Vec2::ZERO);
                self.origin = Some(canvas.min);
                let canvas_id = self.comments.canvas();
                let before = self.comments.arrangement(&self.snarl);
                let mut viewer = Viewer { changed: false, palette: &mut self.palette, framed: &mut self.framed, shift, audio_files, comments: &mut self.comments, ctx: ui.ctx().clone() };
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
                    if self.preview.is_active() {
                        self.restart_at = Some(Instant::now() + RESTART_DELAY);
                    }
                }
            });
        if !open {
            self.stop_preview();
        }
        self.open = open;
        save
    }

    fn show_palette(&mut self, ctx: &egui::Context) -> bool {
        let Some(palette) = &mut self.palette else {
            return false;
        };
        let entries: Vec<PaletteEntry> = NODES
            .iter()
            .map(|spec| PaletteEntry { category: spec.category.to_string(), name: spec.name.to_string(), description: spec.description.to_string() })
            .collect();
        match palette.show(ctx, egui::Id::new(("sound_graph_palette", &self.path)), &entries) {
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
                let (inputs, outputs) = spec(&kind).map(|spec| (spec.inputs.len(), spec.outputs.len())).unwrap_or((0, 0));
                match palette.source {
                    Some(WireSource::Out(pins)) if inputs > 0 => {
                        if let Some(output) = pins.first() {
                            for remote in self.snarl.out_pin(*output).remotes {
                                self.snarl.disconnect(*output, remote);
                            }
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

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt(("sound_graph_side_scroll", &self.path)).auto_shrink([false, false]).show(ui, |ui| {
            ui.label(egui::RichText::new("Scope").strong());
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), SCOPE_HEIGHT), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
            painter.hline(rect.x_range(), rect.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
            let samples = self.preview.scope();
            if samples.len() > 1 {
                let step = rect.width() / (samples.len() - 1) as f32;
                let points: Vec<egui::Pos2> = samples
                    .iter()
                    .enumerate()
                    .map(|(index, sample)| egui::pos2(rect.left() + index as f32 * step, rect.center().y - sample.clamp(-1.0, 1.0) * rect.height() * 0.45))
                    .collect();
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.2, egui::Color32::from_rgb(110, 205, 140))));
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Parameters").strong());
            if self.parameters.is_empty() {
                ui.weak("Add a Parameter node to control the graph from scripts with SetParameter.");
            }
            for (name, default) in self.parameters.clone() {
                let value = self.preview.parameters.entry(name.clone()).or_insert(default);
                ui.horizontal(|ui| {
                    ui.label(&name);
                    ui.add(egui::DragValue::new(value).speed((default.abs() * 0.01).max(0.01)).max_decimals(3));
                    if ui.small_button("↺").on_hover_text("Back to the default").clicked() {
                        *value = default;
                    }
                });
            }
            if !self.inputs.is_empty() {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Stream inputs").strong());
                ui.weak("Extensions feed these at runtime (for example voice chat). They are silent in the preview.");
                for name in &self.inputs {
                    ui.monospace(name);
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Events").strong());
                if ui.small_button("Clear").clicked() {
                    self.preview.log.clear();
                }
            });
            if self.preview.log.is_empty() {
                ui.weak("Event and Marker nodes show up here while previewing; scripts receive them through SoundEvent.");
            }
            for event in self.preview.log.iter().rev() {
                ui.monospace(format!("{:>6.2}s  {}  {:.2}", event.time, event.name, event.value));
            }
        });
    }
}

struct Viewer<'a> {
    changed: bool,
    palette: &'a mut Option<NodePalette>,
    framed: &'a mut bool,
    shift: egui::Vec2,
    audio_files: &'a [String],
    comments: &'a mut Comments,
    ctx: egui::Context,
}

fn input_editor(ui: &mut egui::Ui, port: &InputSpec, values: &mut BTreeMap<String, NodeValue>) -> bool {
    if port.kind == PortKind::Audio {
        return false;
    }
    let mut value = number(values, port.name).unwrap_or(port.default);
    let changed = if port.kind == PortKind::Trigger {
        let mut on = value > 0.5;
        let response = ui.checkbox(&mut on, "").on_hover_text("A constant 1 fires once when the sound starts");
        value = if on { 1.0 } else { 0.0 };
        response.changed()
    } else {
        let span = (port.max - port.min).abs();
        let speed = if span > 1000.0 { (value.abs() * 0.01).max(0.1) } else { (span * 0.002).max(0.001) };
        ui.add(egui::DragValue::new(&mut value).speed(speed).range(port.min..=port.max).max_decimals(4)).changed()
    };
    if changed {
        values.insert(port.name.to_string(), NodeValue::Number(value));
    }
    changed
}

fn field_editor(ui: &mut egui::Ui, id: egui::Id, field: &FieldSpec, values: &mut BTreeMap<String, NodeValue>, audio_files: &[String]) -> bool {
    match field.kind {
        FieldKind::Choice(options) => {
            let current = values.get(field.name).and_then(NodeValue::text).filter(|value| options.contains(value)).unwrap_or(options[0]).to_string();
            let mut selected = current.clone();
            egui::ComboBox::from_id_salt(id.with(field.name)).selected_text(&selected).width(110.0).show_ui(ui, |ui| {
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
            if ui.add(egui::TextEdit::singleline(&mut text).desired_width(130.0)).changed() {
                values.insert(field.name.to_string(), NodeValue::Text(text));
                return true;
            }
            false
        }
        FieldKind::Audio => {
            let mut path = values.get(field.name).and_then(NodeValue::text).unwrap_or("").to_string();
            let mut changed = ui.add(egui::TextEdit::singleline(&mut path).hint_text("sounds/name.ogg").desired_width(130.0)).changed();
            let pick = ui.small_button("…").on_hover_text("Choose an audio file");
            egui::Popup::menu(&pick).show(|ui| {
                if audio_files.is_empty() {
                    ui.weak("No audio files in assets");
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for file in audio_files {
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
        FieldKind::Steps(default) => {
            let current = match values.get(field.name) {
                Some(NodeValue::Vector(steps)) => steps.clone(),
                _ => default.to_vec(),
            };
            let key = id.with(("steps_text", field.name));
            let mut text = ui.data_mut(|data| data.get_temp::<String>(key)).unwrap_or_else(|| steps_text(&current));
            let response = ui.add(egui::TextEdit::singleline(&mut text).hint_text("0, 3, 7, 12").desired_width(130.0)).on_hover_text("Comma-separated values");
            ui.data_mut(|data| data.insert_temp(key, text.clone()));
            if response.lost_focus() {
                ui.data_mut(|data| data.remove::<String>(key));
            }
            if response.changed() {
                let parsed: Vec<f32> = text.split([',', ' ']).filter_map(|item| item.trim().parse().ok()).collect();
                if parsed != current {
                    values.insert(field.name.to_string(), NodeValue::Vector(parsed));
                    return true;
                }
            }
            false
        }
    }
}

impl SnarlViewer<EditorNode> for Viewer<'_> {
    fn title(&mut self, node: &EditorNode) -> String {
        node.kind.clone()
    }

    fn show_header(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let title = snarl.get_node(node).map(|node| node.kind.clone()).unwrap_or_default();
        let longest = spec(&title).map(|spec| spec.inputs.iter().map(|port| port.name.len()).chain(spec.outputs.iter().map(|port| port.name.len())).max().unwrap_or(0)).unwrap_or(0);
        ui.set_min_width(longest as f32 * NODE_CHAR_WIDTH + 70.0);
        let color = match spec(&title).map(|spec| spec.category) {
            Some("Output") => crate::appearance::readable(ui.visuals(), egui::Color32::from_rgb(245, 170, 70)),
            Some("Sources" | "Drums") => crate::appearance::readable(ui.visuals(), egui::Color32::from_rgb(110, 205, 140)),
            Some("Modulation" | "Values" | "Math") => crate::appearance::readable(ui.visuals(), egui::Color32::from_rgb(110, 170, 250)),
            _ => ui.visuals().strong_text_color(),
        };
        ui.label(egui::RichText::new(title).strong().color(color));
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
        input_count(&node.kind, &node.values)
    }

    fn outputs(&mut self, node: &EditorNode) -> usize {
        output_count(&node.kind, &node.values)
    }

    fn show_input(&mut self, pin: &InPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let Some(port) = snarl.get_node(pin.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.inputs.get(pin.id.input)).copied() else {
            return PinInfo::circle();
        };
        ui.add_space(PIN_GAP);
        ui.add(egui::Label::new(port.name).wrap_mode(egui::TextWrapMode::Extend));
        if pin.remotes.is_empty()
            && let Some(node) = snarl.get_node_mut(pin.id.node)
        {
            self.changed |= input_editor(ui, &port, &mut node.values);
        }
        PinInfo::circle().with_fill(kind_color(port.kind))
    }

    fn show_output(&mut self, pin: &OutPin, ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) -> impl SnarlPin + 'static {
        let Some(port) = snarl.get_node(pin.id.node).and_then(|node| spec(&node.kind)).and_then(|spec| spec.outputs.get(pin.id.output)).copied() else {
            return PinInfo::circle();
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(PIN_GAP);
            ui.add(egui::Label::new(port.name).wrap_mode(egui::TextWrapMode::Extend));
        });
        PinInfo::circle().with_fill(kind_color(port.kind))
    }

    fn has_body(&mut self, node: &EditorNode) -> bool {
        spec(&node.kind).is_some_and(|spec| !spec.fields.is_empty())
    }

    fn show_body(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        let id = ui.id().with(("sound_node", node));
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
                    edited |= field_editor(ui, id, field, &mut editor_node.values, self.audio_files);
                });
            }
        });
        if !edited {
            return;
        }
        self.changed = true;
        let inputs = input_count(&editor_node.kind, &editor_node.values);
        let outputs = output_count(&editor_node.kind, &editor_node.values);
        let hidden: Vec<(OutPinId, InPinId)> = snarl
            .wires()
            .filter(|(from, to)| (from.node == node && from.output >= outputs) || (to.node == node && to.input >= inputs))
            .collect();
        for (from, to) in hidden {
            snarl.disconnect(from, to);
        }
    }

    fn has_on_hover_popup(&mut self, node: &EditorNode) -> bool {
        spec(&node.kind).is_some()
    }

    fn show_on_hover_popup(&mut self, node: NodeId, _inputs: &[InPin], _outputs: &[OutPin], ui: &mut egui::Ui, snarl: &mut Snarl<EditorNode>) {
        if let Some(spec) = snarl.get_node(node).and_then(|node| spec(&node.kind)) {
            ui.label(spec.description);
        }
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<EditorNode>) {
        for remote in &to.remotes {
            snarl.disconnect(*remote, to.id);
        }
        for remote in &from.remotes {
            snarl.disconnect(from.id, *remote);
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
