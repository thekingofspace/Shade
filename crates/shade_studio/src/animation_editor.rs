use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bevy::math::{EulerRot, Quat, Vec3};
use bevy_egui::egui;
use shade_core::animation::rig::Anchor;
use shade_core::animation::{
    AnimationData, AnimationEvent, AnimationPriority, Easing, EasingDirection, EasingStyle, EventValue, Key, Pose, Rest, Rig, pose_cframe, rig_parts,
};
use shade_core::datatypes::{CFrame, Vector3};
use shade_core::instance::{BasePart, Bone, ClassHandle, Instance, Model};

const ROW_HEIGHT: f32 = 22.0;
const NAME_WIDTH: f32 = 150.0;
const RULER_HEIGHT: f32 = 22.0;
const FRAME: f32 = 1.0 / 30.0;
const WINDOW_WIDTH: f32 = 1000.0;
const WINDOW_HEIGHT: f32 = 340.0;
const WINDOW_MIN_SIZE: egui::Vec2 = egui::vec2(560.0, 220.0);
const INSPECTOR_WIDTH: f32 = 280.0;
const INSPECTOR_MIN_WIDTH: f32 = 200.0;
const TIMELINE_MIN_WIDTH: f32 = 280.0;
const DIVIDER_WIDTH: f32 = 6.0;
const UNDO_LIMIT: usize = 200;
const CURVE_GUTTER: f32 = 44.0;
const CURVE_SAMPLES: usize = 200;
const CURVE_PICK: f32 = 8.0;
const CHANNEL_COLORS: [egui::Color32; 6] = [
    egui::Color32::from_rgb(232, 90, 90),
    egui::Color32::from_rgb(110, 210, 110),
    egui::Color32::from_rgb(100, 150, 250),
    egui::Color32::from_rgb(240, 160, 90),
    egui::Color32::from_rgb(170, 230, 120),
    egui::Color32::from_rgb(150, 120, 250),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CurveDrag {
    Scrub,
    Key { key: usize, axis: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimelineDrag {
    Scrub,
    Item,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    None,
    Key(usize, usize),
    Event(usize),
}

pub struct AnimationEditor {
    pub open: bool,
    rig: Option<(Model, BasePart)>,
    bones: Rig,
    rest: HashMap<String, Rest>,
    data: AnimationData,
    name: String,
    time: f32,
    playing: bool,
    selection: Selection,
    dragging: Option<TimelineDrag>,
    curves: bool,
    zoom: f32,
    apply: bool,
    status: String,
    pending_save: Option<(PathBuf, String)>,
    pending_select: Option<Instance>,
    inspector_width: f32,
    undo: Vec<(u64, AnimationData)>,
    redo: Vec<(u64, AnimationData)>,
    pending: Option<AnimationData>,
    applied: Vec<CFrame>,
    applied_loose: HashMap<String, (CFrame, Vector3)>,
    curve_rotation: bool,
    curve_axes: [bool; 3],
    curve_drag: Option<CurveDrag>,
    curve_range: Option<(f32, f32)>,
}

impl Default for AnimationEditor {
    fn default() -> Self {
        Self {
            open: false,
            rig: None,
            bones: Rig::default(),
            rest: HashMap::new(),
            data: AnimationData { name: String::from("NewAnimation"), length: 2.0, ..AnimationData::default() },
            name: String::from("NewAnimation"),
            time: 0.0,
            playing: false,
            selection: Selection::None,
            dragging: None,
            curves: false,
            zoom: 160.0,
            apply: true,
            status: String::new(),
            pending_save: None,
            pending_select: None,
            inspector_width: INSPECTOR_WIDTH,
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            applied: Vec::new(),
            applied_loose: HashMap::new(),
            curve_rotation: true,
            curve_axes: [true; 3],
            curve_drag: None,
            curve_range: None,
        }
    }
}

struct Row {
    name: String,
    depth: usize,
    instance: Instance,
    bone: bool,
}

impl AnimationEditor {
    pub fn set_rig(&mut self, model: Option<Model>) {
        self.restore();
        self.rest.clear();
        self.bones = Rig::default();
        self.rig = None;
        let Some(model) = model else {
            return;
        };
        let Some(root) = model.primary_part() else {
            self.status = String::from("Set the model's PrimaryPart to an anchored root part first");
            return;
        };
        if !root.anchored() {
            self.status = format!("{} must be Anchored to animate", root.name());
            return;
        }
        self.capture_rig(&model, &root);
        self.status = if self.bones.is_empty() {
            format!("Animating {} (add Bones under its parts to rig joints)", model.name())
        } else {
            format!("Animating {} with {} bones", model.name(), self.bones.bones.len())
        };
        self.rig = Some((model, root));
        self.apply = true;
    }

    fn capture_rig(&mut self, model: &Model, root: &BasePart) {
        self.bones = Rig::capture(model, root);
        self.rest.clear();
        let root_cframe = root.cframe();
        let followers = weld_followers(model);
        for (name, part) in rig_parts(model, root) {
            if !self.bones.contains_part(&part) && self.bones.index(&name).is_none() && !followers.contains(part.instance()) {
                self.rest.insert(name, Rest::capture(&root_cframe, &part));
            }
        }
    }

    pub fn rig_name(&self) -> Option<String> {
        self.rig.as_ref().map(|(model, _)| model.name())
    }

    pub fn rig_model(&self) -> Option<Model> {
        self.rig.as_ref().map(|(model, _)| model.clone())
    }

    pub fn is_posing(&self, bone: &Bone) -> bool {
        self.open && self.bones.bone_index(bone).is_some()
    }

    pub fn bone_for_part(&self, part: &BasePart) -> Option<Bone> {
        if !self.open {
            return None;
        }
        self.bones.bone_of_part(part).map(|index| self.bones.bones[index].bone.clone())
    }

    pub fn pose_current(&self) {
        self.bones.pose(&self.bones.current_transforms());
    }

    pub fn take_select(&mut self) -> Option<Instance> {
        self.pending_select.take()
    }

    pub fn load(&mut self, name: String, data: AnimationData) {
        self.checkpoint();
        self.name = name;
        self.data = data;
        self.time = 0.0;
        self.selection = Selection::None;
        self.apply = true;
    }

    pub fn close(&mut self) {
        self.playing = false;
        self.restore();
        self.open = false;
    }

    pub fn reapply(&mut self) {
        self.apply = true;
    }

    pub fn take_save(&mut self) -> Option<(PathBuf, String)> {
        self.pending_save.take()
    }

    pub fn restore(&mut self) {
        let Some((model, root)) = &self.rig else {
            return;
        };
        self.bones.restore();
        let parts = rig_parts(model, root);
        let root_cframe = root.cframe();
        for (name, rest) in &self.rest {
            if let Some(part) = parts.get(name) {
                part.set_cframe(root_cframe * rest.offset);
                part.set_size(rest.size);
            }
        }
    }

    fn sync_offsets(&mut self) {
        let Some((model, root)) = self.rig.clone() else {
            return;
        };
        if model.is_destroyed() || root.is_destroyed() {
            self.rig = None;
            self.bones = Rig::default();
            self.rest.clear();
            return;
        }
        let structure = model.instance().descendants().iter().filter(|instance| instance.class_name() == "Bone").count() != self.bones.bones.len();
        if !self.bones.offsets_changed() && !structure {
            return;
        }
        let transforms = self.bones.current_transforms();
        self.bones.pose_captured(&vec![shade_core::datatypes::CFrame::IDENTITY; self.bones.bones.len()]);
        self.capture_rig(&model, &root);
        if transforms.len() == self.bones.bones.len() {
            self.bones.pose(&transforms);
        }
        self.apply = true;
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let mut depths: Vec<usize> = Vec::with_capacity(self.bones.bones.len());
        for rest in &self.bones.bones {
            let depth = match &rest.anchor {
                Anchor::Bone(parent) => depths.get(*parent).map_or(0, |depth| depth + 1),
                Anchor::Part(part) => self.bones.parts.get(*part).and_then(|part| depths.get(part.bone)).map_or(0, |depth| depth + 1),
                Anchor::Static(_) => 0,
            };
            depths.push(depth);
            rows.push(Row { name: rest.name.clone(), depth, instance: rest.bone.instance().clone(), bone: true });
        }
        if let Some((model, root)) = &self.rig {
            let parts = rig_parts(model, root);
            let mut names: Vec<&String> = self.rest.keys().collect();
            names.sort();
            for name in names {
                if let Some(part) = parts.get(name) {
                    rows.push(Row { name: name.clone(), depth: 0, instance: part.instance().clone(), bone: false });
                }
            }
        }
        rows
    }

    fn target_of(&self, instance: &Instance) -> Option<String> {
        if let Some(bone) = Bone::cast(instance) {
            return self.bones.bone_index(&bone).map(|index| self.bones.bones[index].name.clone());
        }
        let part = BasePart::cast(instance)?;
        if let Some(index) = self.bones.bone_of_part(&part) {
            return Some(self.bones.bones[index].name.clone());
        }
        let name = part.name();
        self.rest.contains_key(&name).then_some(name)
    }

    fn checkpoint(&mut self) {
        if self.pending.is_none() {
            self.pending = Some(self.data.clone());
        }
    }

    fn commit(&mut self) {
        let Some(before) = self.pending.take() else {
            return;
        };
        if before == self.data {
            return;
        }
        self.undo.push((crate::state::next_edit_serial(), before));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn last_edit_serial(&self) -> Option<u64> {
        if !self.open {
            return None;
        }
        self.undo.last().map(|(serial, _)| *serial)
    }

    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some((serial, previous)) = self.undo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.data, previous);
        self.redo.push((serial, current));
        self.after_history("Undid animation change");
        true
    }

    pub fn redo(&mut self) -> bool {
        self.commit();
        let Some((serial, next)) = self.redo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.data, next);
        self.undo.push((serial, current));
        self.after_history("Redid animation change");
        true
    }

    fn after_history(&mut self, message: &str) {
        self.selection = Selection::None;
        self.dragging = None;
        self.time = self.time.min(self.data.length);
        self.apply = true;
        self.status = message.to_string();
    }

    fn observe(&self) -> (Vec<CFrame>, HashMap<String, (CFrame, Vector3)>) {
        let mut loose = HashMap::new();
        if let Some((model, root)) = &self.rig {
            let parts = rig_parts(model, root);
            let inverse = root.cframe().inverse();
            for name in self.rest.keys() {
                if let Some(part) = parts.get(name) {
                    let (cframe, size) = part.read(|state| (state.cframe, state.size));
                    loose.insert(name.clone(), (inverse * cframe, size));
                }
            }
        }
        (self.bones.current_transforms(), loose)
    }

    fn remember(&mut self) {
        let (bones, loose) = self.observe();
        self.applied = bones;
        self.applied_loose = loose;
    }

    fn auto_key(&mut self) {
        if self.rig.is_none() || self.playing {
            return;
        }
        let (bones, loose) = self.observe();
        let mut moved: Vec<String> = Vec::new();
        if bones.len() == self.applied.len() {
            for (index, (now, before)) in bones.iter().zip(&self.applied).enumerate() {
                if now != before {
                    moved.push(self.bones.bones[index].name.clone());
                }
            }
        }
        for (name, now) in &loose {
            if self.applied_loose.get(name).is_some_and(|before| before != now) {
                moved.push(name.clone());
            }
        }
        self.applied = bones;
        self.applied_loose = loose;
        if moved.is_empty() {
            return;
        }
        for name in &moved {
            self.add_key(name);
        }
        if moved.len() > 1 {
            self.status = format!("Keyed {} rows at {:.2}s", moved.len(), self.time);
        }
    }

    fn apply_pose(&self) {
        let Some((model, root)) = &self.rig else {
            return;
        };
        let transforms: Vec<shade_core::datatypes::CFrame> = self
            .bones
            .bones
            .iter()
            .map(|rest| pose_cframe(&self.data.track(&rest.name).and_then(|track| track.sample(self.time)).unwrap_or_default()))
            .collect();
        self.bones.pose(&transforms);
        let parts = rig_parts(model, root);
        let root_cframe = root.cframe();
        let mut names: Vec<&String> = self.rest.keys().collect();
        names.sort_by_key(|name| parts.get(*name).map(|part| part.ancestors().count()).unwrap_or(0));
        for name in names {
            let (Some(part), Some(rest)) = (parts.get(name), self.rest.get(name)) else {
                continue;
            };
            let track = self.data.track(name);
            let pose = track.and_then(|track| track.sample(self.time)).unwrap_or_default();
            let space = track.map(|track| track.space).unwrap_or_default();
            part.set_cframe(rest.posed(root_cframe, space, pose_cframe(&pose)));
            part.set_size(Vector3::new(rest.size.x * pose.scale.x, rest.size.y * pose.scale.y, rest.size.z * pose.scale.z));
        }
    }

    fn capture(&self, target: &str) -> Option<Pose> {
        if let Some(index) = self.bones.index(target) {
            let transform = self.bones.bones[index].bone.read(|state| state.transform);
            return Some(Pose { position: transform.position, rotation: Quat::from_mat3(&transform.rotation).normalize(), scale: Vec3::ONE });
        }
        let (model, root) = self.rig.as_ref()?;
        let part = rig_parts(model, root).remove(target)?;
        let rest = self.rest.get(target)?;
        let space = self.data.track(target).map(|track| track.space).unwrap_or_default();
        let relative = rest.transform_of(root.cframe(), space, part.cframe());
        let size = part.size().to_vec3();
        Some(Pose {
            position: relative.position,
            rotation: Quat::from_mat3(&relative.rotation).normalize(),
            scale: size / rest.size.to_vec3().max(Vec3::splat(1e-4)),
        })
    }

    fn add_key(&mut self, target: &str) {
        let Some(pose) = self.capture(target) else {
            return;
        };
        self.checkpoint();
        let time = self.snapped(self.time);
        self.time = time;
        let track = self.data.track_mut(target);
        let index = match track.keys.iter().position(|key| (key.time - time).abs() < FRAME * 0.5) {
            Some(index) => {
                let easing = track.keys[index].easing;
                track.keys[index] = Key { easing, ..Key::new(time, &pose) };
                index
            }
            None => {
                track.keys.push(Key::new(time, &pose));
                track.sort();
                track.keys.iter().position(|key| (key.time - time).abs() < 1e-6).unwrap_or(0)
            }
        };
        let track_index = self.data.tracks.iter().position(|track| track.target == target).unwrap_or(0);
        self.data.length = self.data.length.max(time);
        self.selection = Selection::Key(track_index, index);
        self.status = format!("Keyed {target} at {time:.2}s");
    }

    fn key_all(&mut self) {
        let targets: Vec<String> = self.rows().into_iter().map(|row| row.name).collect();
        for target in &targets {
            self.add_key(target);
        }
        self.status = format!("Keyed {} rows at {:.2}s", targets.len(), self.time);
    }

    fn delete_selection(&mut self) {
        self.checkpoint();
        match self.selection {
            Selection::Key(track, key) => {
                if let Some(track) = self.data.tracks.get_mut(track)
                    && key < track.keys.len()
                {
                    track.keys.remove(key);
                }
                self.data.tracks.retain(|track| !track.keys.is_empty());
            }
            Selection::Event(index) => {
                if index < self.data.events.len() {
                    self.data.events.remove(index);
                }
            }
            Selection::None => {}
        }
        self.selection = Selection::None;
        self.apply = true;
    }

    fn snapped(&self, time: f32) -> f32 {
        ((time / FRAME).round() * FRAME).clamp(0.0, self.data.length)
    }

    fn x_of(&self, left: f32, time: f32) -> f32 {
        left + time * self.zoom
    }

    fn time_of(&self, left: f32, x: f32) -> f32 {
        ((x - left) / self.zoom).clamp(0.0, self.data.length)
    }

    pub fn show(&mut self, ctx: &egui::Context, selected: Option<Instance>, assets: &[String], project_assets: &std::path::Path) -> Option<(String, PathBuf)> {
        let mut open_request = None;
        if !self.open {
            return None;
        }
        if !ctx.text_edit_focused() && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.toggle_playback();
        }
        let (pressed, held, typed) = ctx.input(|input| {
            (
                input.pointer.any_pressed(),
                input.pointer.any_down(),
                input.events.iter().any(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_))),
            )
        });
        if pressed || typed {
            self.checkpoint();
        }
        self.sync_offsets();
        self.auto_key();
        if self.playing {
            let delta = ctx.input(|input| input.stable_dt).min(0.1);
            self.time += delta;
            if self.time > self.data.length {
                self.time = if self.data.looped { self.time % self.data.length.max(FRAME) } else { self.data.length };
                if !self.data.looped {
                    self.playing = false;
                }
            }
            self.apply = true;
            ctx.request_repaint();
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let window = egui::Window::new("Animation Editor")
            .id(egui::Id::new("animation_editor_window"))
            .open(&mut open)
            .default_size(egui::vec2((screen.width() - 80.0).clamp(WINDOW_MIN_SIZE.x, WINDOW_WIDTH), WINDOW_HEIGHT))
            .min_size(WINDOW_MIN_SIZE)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .default_pos(egui::pos2(screen.center().x, screen.bottom() - 24.0))
            .constrain(true)
            .collapsible(true)
            .resizable(true)
            .show(ctx, |ui| {
                self.toolbar(ui, &selected, assets, project_assets, &mut open_request);
                ui.separator();
                let area = ui.available_rect_before_wrap();
                if self.rig.is_none() {
                    ui.weak("Select a Model with an anchored PrimaryPart, then press Use Selected Rig.");
                    ui.allocate_rect(area, egui::Sense::hover());
                    return;
                }
                let widest = (area.width() - TIMELINE_MIN_WIDTH).max(INSPECTOR_MIN_WIDTH);
                self.inspector_width = self.inspector_width.clamp(INSPECTOR_MIN_WIDTH, widest);
                let split = area.right() - self.inspector_width;
                let timeline_rect = egui::Rect::from_min_max(area.min, egui::pos2(split - DIVIDER_WIDTH, area.bottom()));
                let divider_rect = egui::Rect::from_min_max(egui::pos2(split - DIVIDER_WIDTH, area.top()), egui::pos2(split, area.bottom()));
                let inspector_rect = egui::Rect::from_min_max(egui::pos2(split + 4.0, area.top()), area.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(timeline_rect), |ui| {
                    if self.curves {
                        self.curve_view(ui, &selected);
                    } else {
                        self.timeline(ui, &selected);
                    }
                });
                let divider = ui.interact(divider_rect, ui.id().with("animation_divider"), egui::Sense::drag());
                if divider.dragged() {
                    self.inspector_width = (self.inspector_width - divider.drag_delta().x).clamp(INSPECTOR_MIN_WIDTH, widest);
                }
                if divider.hovered() || divider.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                let stroke = if divider.hovered() || divider.dragged() { ui.visuals().widgets.active.bg_stroke } else { ui.visuals().widgets.noninteractive.bg_stroke };
                ui.painter().vline(divider_rect.center().x, area.y_range(), stroke);
                ui.scope_builder(egui::UiBuilder::new().max_rect(inspector_rect), |ui| {
                    egui::ScrollArea::vertical().id_salt("animation_inspector_scroll").auto_shrink([false, false]).show(ui, |ui| self.inspector(ui));
                });
                ui.allocate_rect(area, egui::Sense::hover());
            });
        let hovered = window.as_ref().is_some_and(|window| window.response.contains_pointer());
        if hovered
            && self.selection != Selection::None
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace))
        {
            self.checkpoint();
            self.delete_selection();
        }
        if self.apply {
            self.apply_pose();
            self.remember();
            self.apply = false;
        }
        if !held {
            self.commit();
        }
        if !open {
            self.close();
        }
        open_request
    }

    fn toggle_playback(&mut self) {
        self.playing = !self.playing;
        if !self.playing {
            self.time = self.snapped(self.time);
            self.apply = true;
        }
        if self.playing && self.time >= self.data.length {
            self.time = 0.0;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, selected: &Option<Instance>, assets: &[String], project_assets: &std::path::Path, open_request: &mut Option<(String, PathBuf)>) {
        ui.horizontal_wrapped(|ui| {
            let selected_model = selected.as_ref().and_then(|instance| {
                instance.cast::<Model>().or_else(|| instance.ancestors().find_map(|ancestor| ancestor.cast::<Model>()))
            });
            if ui.add_enabled(selected_model.is_some(), egui::Button::new("Use Selected Rig")).clicked() {
                self.set_rig(selected_model);
            }
            ui.label(self.rig_name().map(|name| format!("Rig: {name}")).unwrap_or_else(|| String::from("No rig")));
            ui.separator();
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(120.0));
            if ui.button("New").clicked() {
                self.load(String::from("NewAnimation"), AnimationData { length: 2.0, ..AnimationData::default() });
            }
            let open_button = ui.button("Open…");
            egui::Popup::menu(&open_button).show(|ui| {
                if assets.is_empty() {
                    ui.weak("No .shadanim assets yet");
                }
                for asset in assets {
                    if ui.button(asset).clicked() {
                        *open_request = Some((asset.clone(), project_assets.join(asset)));
                        ui.close();
                    }
                }
            });
            if ui.button("Save").on_hover_text("Saves to assets/animations/<Name>.shadanim").clicked() {
                let name = shade_core::layout::sanitize(self.name.trim());
                let name = if name.is_empty() { String::from("Animation") } else { name };
                self.data.name = name.clone();
                let data = std::mem::take(&mut self.data).normalized();
                let json = data.to_json();
                self.data = data;
                self.pending_save = Some((project_assets.join("animations").join(format!("{name}.{}", shade_core::animation::ANIMATION_EXTENSION)), json));
            }
            ui.separator();
            if ui.button(if self.playing { "⏸ Pause" } else { "▶ Play" }).on_hover_text("Play or pause (Space)").clicked() {
                self.toggle_playback();
            }
            if ui.button("⏮").on_hover_text("Go to start").clicked() {
                self.time = 0.0;
                self.apply = true;
            }
            ui.label(format!("{:.2}s", self.time));
            ui.separator();
            ui.label("Length");
            if ui.add(egui::DragValue::new(&mut self.data.length).speed(0.05).range(0.1..=600.0).suffix("s")).changed() {
                self.time = self.time.min(self.data.length);
            }
            ui.checkbox(&mut self.data.looped, "Looped");
            egui::ComboBox::from_id_salt("animation_priority").selected_text(format!("{:?}", self.data.priority)).show_ui(ui, |ui| {
                for priority in [
                    AnimationPriority::Idle,
                    AnimationPriority::Movement,
                    AnimationPriority::Action,
                    AnimationPriority::Action2,
                    AnimationPriority::Action3,
                    AnimationPriority::Action4,
                ] {
                    ui.selectable_value(&mut self.data.priority, priority, format!("{priority:?}"));
                }
            });
            ui.separator();
            let target = selected.as_ref().and_then(|instance| self.target_of(instance));
            let hint = match &target {
                Some(target) => format!("Records {target}'s current pose at the playhead"),
                None => String::from("Select a Bone (or a part under one) to key it"),
            };
            if ui.add_enabled(target.is_some(), egui::Button::new("Add Key")).on_hover_text(hint).clicked()
                && let Some(target) = target
            {
                self.add_key(&target);
            }
            if ui.button("Key All").on_hover_text("Records every bone's current pose at the playhead").clicked() {
                self.key_all();
            }
            if ui.button("⚑ Add Event").clicked() {
                self.checkpoint();
                self.data.events.push(AnimationEvent { time: self.time, name: String::from("Event"), values: BTreeMap::new() });
                self.data.events.sort_by(|a, b| a.time.total_cmp(&b.time));
                self.selection = self.data.events.iter().position(|event| (event.time - self.time).abs() < 1e-6).map(Selection::Event).unwrap_or(Selection::None);
            }
            if ui.add_enabled(self.selection != Selection::None, egui::Button::new("Delete")).clicked() {
                self.delete_selection();
            }
            ui.toggle_value(&mut self.curves, "📈 Curves");
            if !self.status.is_empty() {
                ui.weak(&self.status);
            }
        });
    }

    fn timeline(&mut self, ui: &mut egui::Ui, selected: &Option<Instance>) {
        let rows = self.rows();
        let visible = (ui.available_height() - 4.0).max(0.0);
        let height = (RULER_HEIGHT + (rows.len() + 1) as f32 * ROW_HEIGHT + 8.0).max(visible);
        egui::ScrollArea::vertical().id_salt("animation_timeline").auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width();
            let (area, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
            let painter = ui.painter_at(area);
            let visuals = ui.visuals().clone();
            painter.rect_filled(area, 4.0, visuals.extreme_bg_color);
            let left = area.left() + NAME_WIDTH;
            self.zoom = ((area.right() - left - 16.0) / self.data.length.max(0.1)).max(20.0);
            let ruler = egui::Rect::from_min_max(egui::pos2(left, area.top()), egui::pos2(area.right(), area.top() + RULER_HEIGHT));
            let step = if self.zoom > 240.0 { 0.1 } else if self.zoom > 120.0 { 0.25 } else if self.zoom > 50.0 { 0.5 } else { 1.0 };
            let mut tick = 0.0;
            while tick <= self.data.length + 1e-4 {
                let x = self.x_of(left, tick);
                painter.line_segment([egui::pos2(x, ruler.top() + 12.0), egui::pos2(x, area.bottom())], egui::Stroke::new(1.0, visuals.faint_bg_color));
                painter.text(egui::pos2(x + 2.0, ruler.top() + 2.0), egui::Align2::LEFT_TOP, format!("{tick:.2}"), egui::FontId::proportional(10.0), visuals.weak_text_color());
                tick += step;
            }
            let mut targets: Vec<(Selection, egui::Rect)> = Vec::new();
            let mut labels: Vec<(egui::Rect, Instance)> = Vec::new();
            let selected_target = selected.as_ref().and_then(|instance| self.target_of(instance));
            let events_top = area.top() + RULER_HEIGHT;
            painter.text(egui::pos2(area.left() + 6.0, events_top + 4.0), egui::Align2::LEFT_TOP, "Events", egui::FontId::proportional(12.0), visuals.weak_text_color());
            for (index, event) in self.data.events.iter().enumerate() {
                let x = self.x_of(left, event.time);
                let flag = egui::Rect::from_min_size(egui::pos2(x - 4.0, events_top + 4.0), egui::vec2(9.0, 14.0));
                let active = self.selection == Selection::Event(index);
                painter.rect_filled(flag, 2.0, if active { egui::Color32::from_rgb(255, 214, 64) } else { egui::Color32::from_rgb(220, 150, 60) });
                painter.text(egui::pos2(x + 7.0, events_top + 5.0), egui::Align2::LEFT_TOP, &event.name, egui::FontId::proportional(10.0), visuals.text_color());
                targets.push((Selection::Event(index), flag.expand(3.0)));
            }
            for (row, entry) in rows.iter().enumerate() {
                let name = &entry.name;
                let top = events_top + (row + 1) as f32 * ROW_HEIGHT;
                let row_rect = egui::Rect::from_min_size(egui::pos2(area.left(), top), egui::vec2(area.width(), ROW_HEIGHT));
                let highlighted = selected_target.as_deref() == Some(name.as_str());
                if highlighted {
                    painter.rect_filled(row_rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.35));
                } else if row % 2 == 0 {
                    painter.rect_filled(row_rect, 0.0, visuals.faint_bg_color.gamma_multiply(0.5));
                }
                let indent = 8.0 + entry.depth.min(8) as f32 * 10.0;
                let marker = egui::pos2(area.left() + indent, top + ROW_HEIGHT * 0.5);
                if entry.bone {
                    painter.circle(marker, 3.5, egui::Color32::from_rgb(235, 235, 245), egui::Stroke::new(1.0, egui::Color32::from_rgb(40, 40, 60)));
                } else {
                    painter.rect_filled(egui::Rect::from_center_size(marker, egui::vec2(6.0, 6.0)), 1.0, visuals.weak_text_color());
                }
                painter.text(
                    egui::pos2(area.left() + indent + 8.0, top + 4.0),
                    egui::Align2::LEFT_TOP,
                    name,
                    egui::FontId::proportional(12.0),
                    if highlighted { visuals.strong_text_color() } else { visuals.text_color() },
                );
                labels.push((egui::Rect::from_min_max(egui::pos2(area.left(), top), egui::pos2(left, top + ROW_HEIGHT)), entry.instance.clone()));
                let Some(track_index) = self.data.tracks.iter().position(|track| &track.target == name) else {
                    continue;
                };
                for (key_index, key) in self.data.tracks[track_index].keys.iter().enumerate() {
                    let center = egui::pos2(self.x_of(left, key.time), top + ROW_HEIGHT * 0.5);
                    let active = self.selection == Selection::Key(track_index, key_index);
                    let size = if active { 7.0 } else { 5.5 };
                    let points = vec![center + egui::vec2(0.0, -size), center + egui::vec2(size, 0.0), center + egui::vec2(0.0, size), center + egui::vec2(-size, 0.0)];
                    let fill = if active { egui::Color32::from_rgb(255, 214, 64) } else { egui::Color32::from_rgb(120, 180, 250) };
                    painter.add(egui::Shape::convex_polygon(points, fill, egui::Stroke::new(1.0, egui::Color32::BLACK)));
                    targets.push((Selection::Key(track_index, key_index), egui::Rect::from_center_size(center, egui::vec2(16.0, 16.0))));
                }
            }
            let hit = |point: egui::Pos2| targets.iter().rev().find(|(_, rect)| rect.contains(point)).map(|(selection, _)| *selection);
            if response.drag_started()
                && let Some(press) = ui.input(|input| input.pointer.press_origin())
            {
                self.dragging = Some(match hit(press) {
                    Some(target) => {
                        self.selection = target;
                        TimelineDrag::Item
                    }
                    None => TimelineDrag::Scrub,
                });
            }
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let time = self.time_of(left, pointer.x);
                match self.dragging {
                    Some(TimelineDrag::Scrub) => self.time = self.snapped(time),
                    Some(TimelineDrag::Item) => {
                        let snapped = self.snapped(time);
                        match self.selection {
                            Selection::Key(track, key) => {
                                if let Some(entry) = self.data.tracks.get_mut(track).and_then(|track| track.keys.get_mut(key)) {
                                    entry.time = snapped;
                                }
                            }
                            Selection::Event(index) => {
                                if let Some(event) = self.data.events.get_mut(index) {
                                    event.time = snapped;
                                }
                            }
                            Selection::None => {}
                        }
                        self.time = snapped;
                    }
                    None => {}
                }
                self.apply = true;
            }
            if response.drag_stopped() {
                self.dragging = None;
                self.resort();
            }
            if response.clicked()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                match hit(pointer) {
                    Some(target) => {
                        self.selection = target;
                        self.time = match target {
                            Selection::Key(track, key) => self.data.tracks[track].keys[key].time,
                            Selection::Event(index) => self.data.events[index].time,
                            Selection::None => self.time,
                        };
                    }
                    None => {
                        if let Some((_, instance)) = labels.iter().find(|(rect, _)| rect.contains(pointer)) {
                            self.pending_select = Some(instance.clone());
                        } else {
                            self.selection = Selection::None;
                            if pointer.x >= left {
                                self.time = self.snapped(self.time_of(left, pointer.x));
                            }
                        }
                    }
                }
                self.apply = true;
            }
            let playhead = self.x_of(left, self.time);
            painter.line_segment([egui::pos2(playhead, area.top()), egui::pos2(playhead, area.bottom())], egui::Stroke::new(2.0, egui::Color32::from_rgb(250, 80, 80)));
        });
    }

    fn resort(&mut self) {
        match self.selection {
            Selection::Key(track, key) => {
                let Some(time) = self.data.tracks.get(track).and_then(|entry| entry.keys.get(key)).map(|entry| entry.time) else {
                    return;
                };
                self.data.tracks[track].sort();
                let keys = &mut self.data.tracks[track].keys;
                let mut index = 0;
                while index + 1 < keys.len() {
                    if (keys[index].time - keys[index + 1].time).abs() < FRAME * 0.5 {
                        let duplicate = if (keys[index].time - time).abs() < 1e-6 { index + 1 } else { index };
                        keys.remove(duplicate);
                    } else {
                        index += 1;
                    }
                }
                let position = keys.iter().position(|entry| (entry.time - time).abs() < 1e-6).unwrap_or(key.min(keys.len().saturating_sub(1)));
                self.selection = Selection::Key(track, position);
            }
            Selection::Event(index) => {
                let Some(event) = self.data.events.get(index).cloned() else {
                    return;
                };
                self.data.events.sort_by(|a, b| a.time.total_cmp(&b.time));
                self.selection = self.data.events.iter().position(|other| *other == event).map(Selection::Event).unwrap_or(Selection::None);
            }
            Selection::None => {}
        }
    }

    fn curve_target(&self, selected: &Option<Instance>) -> Option<String> {
        if let Selection::Key(track, _) = self.selection
            && let Some(track) = self.data.tracks.get(track)
        {
            return Some(track.target.clone());
        }
        selected.as_ref().and_then(|instance| self.target_of(instance)).or_else(|| self.data.tracks.first().map(|track| track.target.clone()))
    }

    fn curve_view(&mut self, ui: &mut egui::Ui, selected: &Option<Instance>) {
        let target = self.curve_target(selected);
        let rotation = self.curve_rotation;
        let channel_offset = if rotation { 3 } else { 0 };
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.curve_rotation, true, "Rotation");
            ui.selectable_value(&mut self.curve_rotation, false, "Position");
            ui.separator();
            for (axis, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                let color = if self.curve_axes[axis] { CHANNEL_COLORS[axis + channel_offset] } else { ui.visuals().weak_text_color() };
                if ui.selectable_label(self.curve_axes[axis], egui::RichText::new(label).strong().color(color)).clicked() {
                    self.curve_axes[axis] = !self.curve_axes[axis];
                }
            }
            ui.separator();
            ui.label(target.as_deref().map(|target| format!("Track: {target}")).unwrap_or_else(|| String::from("Select a bone")));
            ui.weak("Drag keys to edit, double-click to add, hold Ctrl to snap");
        });
        let (area, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), (ui.available_height() - 4.0).max(40.0)), egui::Sense::click_and_drag());
        let painter = ui.painter_at(area);
        let visuals = ui.visuals().clone();
        painter.rect_filled(area, 4.0, visuals.extreme_bg_color);
        let plot = egui::Rect::from_min_max(area.min + egui::vec2(CURVE_GUTTER, 20.0), area.max - egui::vec2(12.0, 10.0));
        let axes = self.curve_axes;
        let track_index = target.as_ref().and_then(|target| self.data.tracks.iter().position(|track| &track.target == target));
        let range = match (self.curve_drag, self.curve_range) {
            (Some(CurveDrag::Key { .. }), Some(range)) => range,
            _ => {
                let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
                if let Some(index) = track_index {
                    let track = &self.data.tracks[index];
                    let mut include = |value: f32| {
                        low = low.min(value);
                        high = high.max(value);
                    };
                    for key in &track.keys {
                        for axis in (0..3).filter(|axis| axes[*axis]) {
                            include(key_value(key, rotation, axis));
                        }
                    }
                    for step in 0..=60 {
                        if let Some(pose) = track.sample(step as f32 / 60.0 * self.data.length) {
                            for axis in (0..3).filter(|axis| axes[*axis]) {
                                include(pose_value(&pose, rotation, axis));
                            }
                        }
                    }
                }
                if !low.is_finite() {
                    (low, high) = if rotation { (-90.0, 90.0) } else { (-2.0, 2.0) };
                }
                let span = (high - low).max(if rotation { 30.0 } else { 1.0 });
                let middle = (high + low) * 0.5;
                (middle - span * 0.6, middle + span * 0.6)
            }
        };
        self.curve_range = Some(range);
        let (low, high) = range;
        let length = self.data.length.max(0.1);
        let to_x = |time: f32| plot.left() + time / length * plot.width();
        let to_y = |value: f32| plot.bottom() - (value - low) / (high - low) * plot.height();
        let from_x = |x: f32| ((x - plot.left()) / plot.width() * length).clamp(0.0, length);
        let from_y = |y: f32| low + (plot.bottom() - y) / plot.height() * (high - low);
        let font = egui::FontId::proportional(10.0);
        let value_step = nice_step(high - low, (plot.height() / 40.0).max(2.0));
        let mut value = (low / value_step).ceil() * value_step;
        while value <= high {
            let y = to_y(value);
            let zero = value.abs() < value_step * 0.01;
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                egui::Stroke::new(1.0, if zero { visuals.weak_text_color().gamma_multiply(0.5) } else { visuals.faint_bg_color }),
            );
            let shown = if zero { 0.0 } else { value };
            let label = if rotation { format!("{shown:.0}°") } else { format!("{shown:.2}") };
            painter.text(egui::pos2(area.left() + 6.0, y), egui::Align2::LEFT_CENTER, label, font.clone(), visuals.weak_text_color());
            value += value_step;
        }
        let time_step = nice_step(length, (plot.width() / 70.0).max(2.0));
        let mut tick = 0.0;
        while tick <= length + 1e-4 {
            let x = to_x(tick);
            painter.line_segment([egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())], egui::Stroke::new(1.0, visuals.faint_bg_color));
            painter.text(egui::pos2(x + 2.0, area.top() + 4.0), egui::Align2::LEFT_TOP, format!("{tick:.2}"), font.clone(), visuals.weak_text_color());
            tick += time_step;
        }
        let mut hits: Vec<(usize, usize, egui::Pos2)> = Vec::new();
        if let Some(index) = track_index {
            let track = &self.data.tracks[index];
            for axis in (0..3).filter(|axis| axes[*axis]) {
                let color = CHANNEL_COLORS[axis + channel_offset];
                let points: Vec<egui::Pos2> = (0..=CURVE_SAMPLES)
                    .map(|step| {
                        let time = step as f32 / CURVE_SAMPLES as f32 * length;
                        let pose = track.sample(time).unwrap_or_default();
                        egui::pos2(to_x(time), to_y(pose_value(&pose, rotation, axis)))
                    })
                    .collect();
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.6, color)));
            }
            for (key_index, key) in track.keys.iter().enumerate() {
                let active = self.selection == Selection::Key(index, key_index);
                for axis in (0..3).filter(|axis| axes[*axis]) {
                    let point = egui::pos2(to_x(key.time), to_y(key_value(key, rotation, axis)));
                    let outline = if active { egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 214, 64)) } else { egui::Stroke::new(1.0, egui::Color32::BLACK) };
                    painter.circle(point, if active { 5.5 } else { 4.0 }, CHANNEL_COLORS[axis + channel_offset], outline);
                    hits.push((key_index, axis, point));
                }
            }
        } else if let Some(target) = &target {
            painter.text(plot.center(), egui::Align2::CENTER_CENTER, format!("{target} has no keys yet, double-click to add one"), egui::FontId::proportional(12.0), visuals.weak_text_color());
        }
        let playhead = to_x(self.time);
        painter.line_segment([egui::pos2(playhead, area.top()), egui::pos2(playhead, area.bottom())], egui::Stroke::new(2.0, egui::Color32::from_rgb(250, 80, 80)));
        let hit = |pointer: egui::Pos2| {
            hits.iter()
                .map(|(key, axis, point)| (*key, *axis, point.distance(pointer)))
                .filter(|(_, _, distance)| *distance < CURVE_PICK)
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(key, axis, _)| (key, axis))
        };
        if response.drag_started()
            && let Some(press) = ui.input(|input| input.pointer.press_origin())
        {
            self.curve_drag = Some(match (track_index, hit(press)) {
                (Some(track), Some((key, axis))) => {
                    self.selection = Selection::Key(track, key);
                    CurveDrag::Key { key, axis }
                }
                _ => CurveDrag::Scrub,
            });
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            match self.curve_drag {
                Some(CurveDrag::Scrub) => {
                    self.time = self.snapped(from_x(pointer.x));
                    self.apply = true;
                }
                Some(CurveDrag::Key { key, axis }) => {
                    if let Some(track) = track_index
                        && key < self.data.tracks[track].keys.len()
                    {
                        let snap = ui.input(|input| input.modifiers.command);
                        let keys = &mut self.data.tracks[track].keys;
                        let earliest = if key > 0 { keys[key - 1].time + FRAME } else { 0.0 };
                        let latest = if key + 1 < keys.len() { keys[key + 1].time - FRAME } else { length };
                        let time = ((from_x(pointer.x) / FRAME).round() * FRAME).clamp(earliest, latest.max(earliest));
                        let mut value = from_y(pointer.y);
                        if snap {
                            let step = if rotation { 5.0 } else { 0.25 };
                            value = (value / step).round() * step;
                        }
                        let entry = &mut keys[key];
                        entry.time = time;
                        if rotation {
                            entry.rotation[axis] = value;
                        } else {
                            entry.position[axis] = value;
                        }
                        self.time = time;
                        self.apply = true;
                    }
                }
                None => {}
            }
        }
        if response.drag_stopped() {
            self.curve_drag = None;
        }
        if response.double_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && hit(pointer).is_none()
            && let Some(target) = &target
        {
            self.time = self.snapped(from_x(pointer.x));
            self.apply_pose();
            self.remember();
            self.add_key(target);
        } else if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            match (track_index, hit(pointer)) {
                (Some(track), Some((key, _))) => {
                    self.selection = Selection::Key(track, key);
                    self.time = self.data.tracks[track].keys[key].time;
                }
                _ => self.time = self.snapped(from_x(pointer.x)),
            }
            self.apply = true;
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        match self.selection {
            Selection::Key(track, key) => {
                let Some(entry) = self.data.tracks.get_mut(track).and_then(|track| track.keys.get_mut(key)) else {
                    ui.weak("Select a key or event");
                    return;
                };
                ui.strong(format!("Key at {:.2}s", entry.time));
                let mut changed = false;
                egui::Grid::new("key_fields").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                    for (label, values, speed) in [("Position", &mut entry.position, 0.05), ("Rotation", &mut entry.rotation, 1.0), ("Scale", &mut entry.scale, 0.01)] {
                        ui.label(label);
                        ui.horizontal(|ui| {
                            for value in values.iter_mut() {
                                changed |= ui.add(egui::DragValue::new(value).speed(speed).max_decimals(2)).changed();
                            }
                        });
                        ui.end_row();
                    }
                    ui.label("Easing").on_hover_text("How this key eases into the next key");
                    egui::ComboBox::from_id_salt("easing_style").selected_text(entry.easing.style.name()).show_ui(ui, |ui| {
                        for style in EasingStyle::ALL {
                            changed |= ui.selectable_value(&mut entry.easing.style, style, style.name()).changed();
                        }
                    });
                    ui.end_row();
                    ui.label("Direction");
                    ui.horizontal(|ui| {
                        for (direction, label) in [(EasingDirection::In, "In"), (EasingDirection::Out, "Out"), (EasingDirection::InOut, "InOut")] {
                            changed |= ui.selectable_value(&mut entry.easing.direction, direction, label).changed();
                        }
                    });
                    ui.end_row();
                    if matches!(entry.easing.style, EasingStyle::Back | EasingStyle::Elastic) {
                        ui.label("Overshoot");
                        changed |= ui.add(egui::Slider::new(&mut entry.easing.overshoot, 0.0..=6.0)).changed();
                        ui.end_row();
                    }
                });
                ui.label(egui::RichText::new("Line view").small().weak());
                changed |= easing_editor(ui, &mut entry.easing);
                if changed {
                    self.apply = true;
                }
            }
            Selection::Event(index) => {
                let Some(event) = self.data.events.get_mut(index) else {
                    return;
                };
                ui.strong(format!("Event at {:.2}s", event.time));
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut event.name);
                });
                ui.label("Variables");
                let mut remove = None;
                let entries: Vec<(String, EventValue)> = event.values.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
                for (key, value) in entries {
                    ui.horizontal(|ui| {
                        ui.label(&key);
                        let mut text = match &value {
                            EventValue::Number(number) => number.to_string(),
                            EventValue::Flag(flag) => flag.to_string(),
                            EventValue::Text(text) => text.clone(),
                        };
                        if ui.add(egui::TextEdit::singleline(&mut text).desired_width(110.0)).changed() {
                            let parsed = text
                                .parse::<f64>()
                                .map(EventValue::Number)
                                .or_else(|_| text.parse::<bool>().map(EventValue::Flag))
                                .unwrap_or(EventValue::Text(text));
                            event.values.insert(key.clone(), parsed);
                        }
                        if ui.small_button("×").clicked() {
                            remove = Some(key.clone());
                        }
                    });
                }
                if let Some(key) = remove {
                    event.values.remove(&key);
                }
                if ui.small_button("+ Variable").clicked() {
                    let name = (1..).map(|index| format!("value{index}")).find(|name| !event.values.contains_key(name)).unwrap_or_default();
                    event.values.insert(name, EventValue::Number(0.0));
                }
                ui.weak("Fires KeyframeReached(name, ...) and GetMarkerReachedSignal(name)(...)");
            }
            Selection::None => {
                ui.weak("Select a key or an event to edit it.");
                ui.weak("Click a bone row (or select a Bone), turn it with the Rotate or Move tool, then press Add Key.");
                ui.weak("Bones are placed under the rig's parts; parts inside a Bone follow it.");
            }
        }
    }
}

fn weld_followers(model: &Model) -> std::collections::HashSet<Instance> {
    let workspace = model.instance().ancestors().find(|ancestor| ancestor.class_name() == "Workspace").unwrap_or_else(|| model.instance().clone());
    workspace
        .descendants()
        .iter()
        .filter_map(|instance| instance.cast::<shade_core::instance::Weld>())
        .filter_map(|weld| weld.read(|state| if state.enabled { state.parts() } else { None }))
        .filter(|(_, part1)| part1.is_descendant_of(model.instance()))
        .map(|(_, part1)| part1)
        .collect()
}

fn key_value(key: &Key, rotation: bool, axis: usize) -> f32 {
    if rotation { key.rotation[axis] } else { key.position[axis] }
}

fn pose_value(pose: &Pose, rotation: bool, axis: usize) -> f32 {
    if rotation {
        let (x, y, z) = pose.rotation.to_euler(EulerRot::XYZ);
        [x, y, z][axis].to_degrees()
    } else {
        pose.position[axis]
    }
}

fn nice_step(range: f32, lines: f32) -> f32 {
    let raw = (range / lines).max(1e-4);
    let magnitude = 10f32.powf(raw.log10().floor());
    let normalized = raw / magnitude;
    let nice = if normalized < 1.5 {
        1.0
    } else if normalized < 3.5 {
        2.0
    } else if normalized < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * magnitude
}

fn easing_editor(ui: &mut egui::Ui, easing: &mut Easing) -> bool {
    let size = egui::vec2(ui.available_width().min(260.0), 150.0);
    let (area, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, ui.visuals().extreme_bg_color);
    let inner = area.shrink(14.0);
    let to_screen = |x: f32, y: f32| egui::pos2(inner.left() + x * inner.width(), inner.bottom() - (y * 0.7 + 0.15) * inner.height());
    let from_screen = |point: egui::Pos2| ((point.x - inner.left()) / inner.width(), ((inner.bottom() - point.y) / inner.height() - 0.15) / 0.7);
    painter.line_segment([to_screen(0.0, 0.0), to_screen(1.0, 0.0)], egui::Stroke::new(1.0, ui.visuals().faint_bg_color));
    painter.line_segment([to_screen(0.0, 1.0), to_screen(1.0, 1.0)], egui::Stroke::new(1.0, ui.visuals().faint_bg_color));
    let curve: Vec<egui::Pos2> = (0..=80).map(|step| {
        let t = step as f32 / 80.0;
        to_screen(t, easing.apply(t))
    }).collect();
    painter.add(egui::Shape::line(curve, egui::Stroke::new(2.0, egui::Color32::from_rgb(120, 180, 250))));
    let mut changed = false;
    let drag_id = ui.id().with("easing_handle");
    if easing.style == EasingStyle::Bezier {
        let handles = [easing.handle_out, easing.handle_in];
        let anchors = [to_screen(0.0, 0.0), to_screen(1.0, 1.0)];
        for (index, handle) in handles.iter().enumerate() {
            let point = to_screen(handle[0], handle[1]);
            painter.line_segment([anchors[index], point], egui::Stroke::new(1.0, egui::Color32::GRAY));
            painter.circle(point, 5.0, egui::Color32::from_rgb(255, 214, 64), egui::Stroke::new(1.0, egui::Color32::BLACK));
            if response.drag_started()
                && let Some(pointer) = response.interact_pointer_pos()
                && pointer.distance(point) < 9.0
            {
                ui.data_mut(|data| data.insert_temp(drag_id, index));
            }
        }
        if response.dragged()
            && let (Some(index), Some(pointer)) = (ui.data(|data| data.get_temp::<usize>(drag_id)), response.interact_pointer_pos())
        {
            let (x, y) = from_screen(pointer);
            let value = [x.clamp(0.0, 1.0), y.clamp(-1.0, 2.0)];
            if index == 0 {
                easing.handle_out = value;
            } else {
                easing.handle_in = value;
            }
            changed = true;
        }
    } else if matches!(easing.style, EasingStyle::Back | EasingStyle::Elastic) && response.dragged() {
        easing.overshoot = (easing.overshoot - response.drag_delta().y * 0.03).clamp(0.0, 6.0);
        changed = true;
    }
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<usize>(drag_id));
    }
    if matches!(easing.style, EasingStyle::Back | EasingStyle::Elastic) {
        painter.text(area.left_top() + egui::vec2(6.0, 4.0), egui::Align2::LEFT_TOP, "Drag up/down for overshoot", egui::FontId::proportional(10.0), ui.visuals().weak_text_color());
    } else if easing.style == EasingStyle::Bezier {
        painter.text(area.left_top() + egui::vec2(6.0, 4.0), egui::Align2::LEFT_TOP, "Drag handles for strength", egui::FontId::proportional(10.0), ui.visuals().weak_text_color());
    }
    changed
}
