use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::input::keyboard::KeyboardInput;
use bevy::math::{Affine2, Vec2};
use bevy::prelude::{MessageReader, Res, ResMut};
use parking_lot::{Mutex, RwLock};

use super::layout::{LayoutNode, LayoutTree, draw_order};
use crate::enums::{KeyCode, ScrollingDirection, UserInputType};
use crate::input::{InputCapture, InputMessage, InputObjectData, InputPhase, InputQueue};
use crate::instance::Instance;
use crate::instance::gui::{GuiObjectState, UISinkState};
use crate::render::ActiveGame;
use crate::signal::GameBindableInput;

const WHEEL_STEP: f32 = 40.0;
const WHEEL_LIMIT: f32 = 600.0;

#[derive(Clone)]
pub struct HitEntry {
    pub instance: Instance,
    pub inverse: Affine2,
    pub size: Vec2,
    pub clips: Vec<(Affine2, Vec2)>,
    pub sink: Option<Instance>,
    pub scroll: Option<ScrollingDirection>,
}

impl HitEntry {
    pub fn contains(&self, point: Vec2) -> bool {
        let inside = |inverse: &Affine2, size: Vec2| {
            let local = inverse.transform_point2(point);
            local.x >= 0.0 && local.y >= 0.0 && local.x <= size.x && local.y <= size.y
        };
        inside(&self.inverse, self.size) && self.clips.iter().all(|(inverse, size)| inside(inverse, *size))
    }
}

static HITS: LazyLock<RwLock<Vec<HitEntry>>> = LazyLock::new(|| RwLock::new(Vec::new()));
static WIDGET_HITS: LazyLock<RwLock<HashMap<usize, Vec<HitEntry>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static POINTER_OVER_GUI: AtomicBool = AtomicBool::new(false);
static POINTER_CAPTURED: AtomicBool = AtomicBool::new(false);
static WHEEL_SUNK: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

pub fn pointer_over_gui() -> bool {
    POINTER_OVER_GUI.load(Ordering::Acquire)
}

pub fn pointer_captured() -> bool {
    POINTER_CAPTURED.load(Ordering::Acquire)
}

pub fn wheel_sunk() -> bool {
    WHEEL_SUNK.load(Ordering::Acquire)
}

pub fn pointer_blocked() -> bool {
    pointer_over_gui() || pointer_captured()
}

fn walk(node: &LayoutNode, clips: &mut HashMap<usize, (Affine2, Vec2)>) {
    if node.clips {
        clips.insert(node.clip_id, (node.transform.inverse(), node.size));
    }
    for child in &node.children {
        walk(child, clips);
    }
}

fn entries_for(tree: &LayoutTree) -> Vec<HitEntry> {
    let mut entries = Vec::new();
    let mut clips = HashMap::new();
    for node in &tree.children {
        walk(node, &mut clips);
    }
    for node in draw_order(tree) {
        let sink = node.modifiers.sink.as_ref().filter(|(_, state)| state.interactable).map(|(instance, _)| instance.clone());
        let scroll = (node.kind == super::layout::ElementKind::Scrolling && node.state.scrolling_enabled).then_some(node.state.scrolling_direction);
        entries.push(HitEntry {
            instance: node.instance.clone(),
            inverse: node.transform.inverse(),
            size: node.size,
            clips: node.clipped_by.iter().filter_map(|id| clips.get(id).copied()).collect(),
            sink,
            scroll,
        });
    }
    entries
}

pub fn publish_widgets(trees: &[LayoutTree]) {
    *WIDGET_HITS.write() = trees.iter().map(|tree| (tree.layer.ptr_id(), entries_for(tree))).collect();
}

pub fn widget_hits_at(widget: &Instance, point: Vec2) -> Vec<HitEntry> {
    WIDGET_HITS.read().get(&widget.ptr_id()).map(|entries| entries.iter().rev().filter(|entry| entry.contains(point)).cloned().collect()).unwrap_or_default()
}

pub fn publish<'a>(trees: impl IntoIterator<Item = &'a LayoutTree>) {
    let mut entries = Vec::new();
    for tree in trees {
        let mut clips = HashMap::new();
        for node in &tree.children {
            walk(node, &mut clips);
        }
        for node in draw_order(tree) {
            let sink = node.modifiers.sink.as_ref().filter(|(_, state)| state.interactable).map(|(instance, _)| instance.clone());
            let scroll = (node.kind == super::layout::ElementKind::Scrolling && node.state.scrolling_enabled).then_some(node.state.scrolling_direction);
            entries.push(HitEntry {
                instance: node.instance.clone(),
                inverse: node.transform.inverse(),
                size: node.size,
                clips: node.clipped_by.iter().filter_map(|id| clips.get(id).copied()).collect(),
                sink,
                scroll,
            });
        }
    }
    *HITS.write() = entries;
}

pub fn hit_entries() -> Vec<HitEntry> {
    HITS.read().clone()
}

pub fn hits_at(point: Vec2) -> Vec<HitEntry> {
    HITS.read().iter().rev().filter(|entry| entry.contains(point)).cloned().collect()
}

pub fn objects_in_area(center: Vec2, size: Vec2, rotation: f32) -> Vec<Instance> {
    let area = Affine2::from_translation(center) * Affine2::from_angle(rotation.to_radians()) * Affine2::from_translation(-size.abs() / 2.0);
    let corners = |transform: &Affine2, size: Vec2| [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|corner| transform.transform_point2(corner));
    let query = corners(&area, size.abs());
    HITS.read()
        .iter()
        .rev()
        .filter(|entry| {
            crate::overlap::rectangles_overlap(corners(&entry.inverse.inverse(), entry.size), query)
                && entry.clips.iter().all(|(inverse, size)| crate::overlap::rectangles_overlap(corners(&inverse.inverse(), *size), query))
        })
        .map(|entry| entry.instance.clone())
        .collect()
}

pub fn entry_for(instance: &Instance) -> Option<HitEntry> {
    HITS.read().iter().find(|entry| &entry.instance == instance).cloned()
}

pub fn objects_at(point: Vec2) -> Vec<Instance> {
    hits_at(point).into_iter().map(|entry| entry.instance).collect()
}

pub fn cursor_hidden() -> bool {
    CURSOR_HIDDEN.load(Ordering::Acquire)
}

#[derive(Clone, Debug)]
pub enum GuiEventKind {
    Enter,
    Leave,
    Moved,
    Down(u8),
    Up(u8),
    Click(u8),
    Activated,
    Wheel(f32),
    Focused,
    FocusLost(bool),
    Key(InputObjectData),
    Text(String),
    DragBegan,
    Dragged(Vec2),
    DragEnded(Vec2),
}

#[derive(Clone, Debug)]
pub struct GuiEvent {
    pub sink: Instance,
    pub kind: GuiEventKind,
    pub position: Vec2,
}

pub struct SinkSignals {
    pub mouse_enter: GameBindableInput,
    pub mouse_leave: GameBindableInput,
    pub mouse_moved: GameBindableInput,
    pub button1_down: GameBindableInput,
    pub button1_up: GameBindableInput,
    pub button1_click: GameBindableInput,
    pub button2_down: GameBindableInput,
    pub button2_up: GameBindableInput,
    pub button2_click: GameBindableInput,
    pub button3_down: GameBindableInput,
    pub button3_up: GameBindableInput,
    pub activated: GameBindableInput,
    pub wheel_forward: GameBindableInput,
    pub wheel_backward: GameBindableInput,
    pub focused: GameBindableInput,
    pub focus_lost: GameBindableInput,
    pub key_input: GameBindableInput,
    pub text_input: GameBindableInput,
    pub drag_began: GameBindableInput,
    pub dragged: GameBindableInput,
    pub drag_ended: GameBindableInput,
}

impl Default for SinkSignals {
    fn default() -> Self {
        Self {
            mouse_enter: GameBindableInput::new("MouseEnter"),
            mouse_leave: GameBindableInput::new("MouseLeave"),
            mouse_moved: GameBindableInput::new("MouseMoved"),
            button1_down: GameBindableInput::new("MouseButton1Down"),
            button1_up: GameBindableInput::new("MouseButton1Up"),
            button1_click: GameBindableInput::new("MouseButton1Click"),
            button2_down: GameBindableInput::new("MouseButton2Down"),
            button2_up: GameBindableInput::new("MouseButton2Up"),
            button2_click: GameBindableInput::new("MouseButton2Click"),
            button3_down: GameBindableInput::new("MouseButton3Down"),
            button3_up: GameBindableInput::new("MouseButton3Up"),
            activated: GameBindableInput::new("Activated"),
            wheel_forward: GameBindableInput::new("MouseWheelForward"),
            wheel_backward: GameBindableInput::new("MouseWheelBackward"),
            focused: GameBindableInput::new("Focused"),
            focus_lost: GameBindableInput::new("FocusLost"),
            key_input: GameBindableInput::new("KeyInput"),
            text_input: GameBindableInput::new("TextInput"),
            drag_began: GameBindableInput::new("DragBegan"),
            dragged: GameBindableInput::new("Dragged"),
            drag_ended: GameBindableInput::new("DragEnded"),
        }
    }
}

impl SinkSignals {
    pub const NAMES: [&'static str; 21] = [
        "MouseEnter",
        "MouseLeave",
        "MouseMoved",
        "MouseButton1Down",
        "MouseButton1Up",
        "MouseButton1Click",
        "MouseButton2Down",
        "MouseButton2Up",
        "MouseButton2Click",
        "MouseButton3Down",
        "MouseButton3Up",
        "Activated",
        "MouseWheelForward",
        "MouseWheelBackward",
        "Focused",
        "FocusLost",
        "KeyInput",
        "TextInput",
        "DragBegan",
        "Dragged",
        "DragEnded",
    ];

    pub fn by_name(&self, name: &str) -> Option<GameBindableInput> {
        Some(
            match name {
                "MouseEnter" => &self.mouse_enter,
                "MouseLeave" => &self.mouse_leave,
                "MouseMoved" => &self.mouse_moved,
                "MouseButton1Down" => &self.button1_down,
                "MouseButton1Up" => &self.button1_up,
                "MouseButton1Click" => &self.button1_click,
                "MouseButton2Down" => &self.button2_down,
                "MouseButton2Up" => &self.button2_up,
                "MouseButton2Click" => &self.button2_click,
                "MouseButton3Down" => &self.button3_down,
                "MouseButton3Up" => &self.button3_up,
                "Activated" => &self.activated,
                "MouseWheelForward" => &self.wheel_forward,
                "MouseWheelBackward" => &self.wheel_backward,
                "Focused" => &self.focused,
                "FocusLost" => &self.focus_lost,
                "KeyInput" => &self.key_input,
                "TextInput" => &self.text_input,
                "DragBegan" => &self.drag_began,
                "Dragged" => &self.dragged,
                "DragEnded" => &self.drag_ended,
                _ => return None,
            }
            .clone(),
        )
    }

    fn disconnect_all(&self) {
        for name in Self::NAMES {
            if let Some(signal) = self.by_name(name) {
                signal.disconnect_all();
            }
        }
    }
}

#[derive(Default)]
struct SinkSlot(std::sync::Arc<SinkSignals>);

pub fn sink_signals(instance: &Instance) -> std::sync::Arc<SinkSignals> {
    instance.with_extra(|slot: &mut SinkSlot| slot.0.clone())
}

pub fn existing_sink_signals(instance: &Instance) -> Option<std::sync::Arc<SinkSignals>> {
    instance.existing_extra(|slot: &mut SinkSlot| slot.0.clone())
}

pub fn sink_signal(instance: &Instance, name: &str) -> Option<GameBindableInput> {
    if instance.class_name() != "UISink" {
        return None;
    }
    sink_signals(instance).by_name(name)
}

pub fn release(instance: &Instance) {
    if let Some(slot) = instance.take_extra::<SinkSlot>() {
        slot.0.disconnect_all();
    }
    let mut state = STATE.lock();
    if state.focused.as_ref() == Some(instance) {
        state.focused = None;
        CURSOR_HIDDEN.store(false, Ordering::Release);
    }
}

#[derive(Default)]
struct InputState {
    game: Option<Instance>,
    hovered: Option<Instance>,
    focused: Option<Instance>,
    pressed: [Option<Instance>; 3],
    sunk: [bool; 3],
    focus_request: Option<Option<Instance>>,
    drag: Option<(Instance, Vec2, bool)>,
}

static STATE: LazyLock<Mutex<InputState>> = LazyLock::new(|| Mutex::new(InputState::default()));

pub fn request_focus(sink: &Instance, focus: bool) {
    let mut state = STATE.lock();
    if focus {
        state.focus_request = Some(Some(sink.clone()));
    } else if state.focused.as_ref() == Some(sink) || matches!(&state.focus_request, Some(Some(pending)) if pending == sink) {
        state.focus_request = Some(None);
    }
}

pub fn focused_sink() -> Option<Instance> {
    STATE.lock().focused.clone()
}

fn set_sink(instance: &Instance, update: impl FnOnce(&mut UISinkState)) {
    instance.update_state(update);
}

fn usable(instance: &Instance) -> bool {
    !instance.is_destroyed() && instance.with_state(|state: &UISinkState| state.interactable).unwrap_or(false)
}

fn button_index(kind: UserInputType) -> Option<usize> {
    match kind {
        UserInputType::MouseButton1 => Some(0),
        UserInputType::MouseButton2 => Some(1),
        UserInputType::MouseButton3 => Some(2),
        _ => None,
    }
}

fn change_focus(state: &mut InputState, next: Option<Instance>, events: &mut Vec<GuiEvent>, position: Vec2, by_escape: bool) {
    if state.focused == next {
        return;
    }
    if let Some(previous) = state.focused.take() {
        set_sink(&previous, |sink| sink.focused = false);
        events.push(GuiEvent { sink: previous, kind: GuiEventKind::FocusLost(by_escape), position });
    }
    if let Some(sink) = next {
        set_sink(&sink, |state| state.focused = true);
        events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Focused, position });
        state.focused = Some(sink);
    }
}

fn scroll_by(frame: &Instance, direction: ScrollingDirection, amount: f32, horizontal: bool) -> bool {
    frame
        .update_state(|state: &mut GuiObjectState| {
            let can_y = matches!(direction, ScrollingDirection::Y | ScrollingDirection::XY) && state.absolute_canvas_size.y > state.absolute_window_size.y;
            let can_x = matches!(direction, ScrollingDirection::X | ScrollingDirection::XY) && state.absolute_canvas_size.x > state.absolute_window_size.x;
            let use_x = (horizontal && can_x) || (!can_y && can_x);
            if !use_x && !can_y {
                return false;
            }
            let delta = amount.clamp(-WHEEL_LIMIT, WHEEL_LIMIT);
            if use_x {
                let max = (state.absolute_canvas_size.x - state.absolute_window_size.x).max(0.0);
                state.canvas_position.x = (state.canvas_position.x - delta).clamp(0.0, max);
            } else {
                let max = (state.absolute_canvas_size.y - state.absolute_window_size.y).max(0.0);
                state.canvas_position.y = (state.canvas_position.y - delta).clamp(0.0, max);
            }
            true
        })
        .unwrap_or(false)
}

fn reset(state: &mut InputState) {
    for sink in [state.hovered.take(), state.focused.take()].into_iter().flatten() {
        set_sink(&sink, |sink| {
            sink.hovered = false;
            sink.focused = false;
            sink.pressed = false;
        });
    }
    for pressed in &mut state.pressed {
        if let Some(sink) = pressed.take() {
            set_sink(&sink, |sink| sink.pressed = false);
        }
    }
    state.sunk = [false; 3];
    state.focus_request = None;
    state.drag = None;
    CURSOR_HIDDEN.store(false, Ordering::Release);
    POINTER_OVER_GUI.store(false, Ordering::Release);
    POINTER_CAPTURED.store(false, Ordering::Release);
    WHEEL_SUNK.store(false, Ordering::Release);
    crate::cursor::set_sink_cursor(crate::enums::CursorType::Default);
}

fn hover_cursor(state: &InputState) -> crate::enums::CursorType {
    state
        .drag
        .as_ref()
        .filter(|(_, _, started)| *started)
        .map(|(sink, _, _)| sink)
        .or(state.hovered.as_ref())
        .filter(|sink| usable(sink))
        .and_then(|sink| sink.with_state(|state: &UISinkState| state.hover_cursor))
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    reset(&mut STATE.lock());
    HITS.write().clear();
}

pub fn process_gui_input(game: Res<ActiveGame>, capture: Res<InputCapture>, mut queue: ResMut<InputQueue>, mut typed: MessageReader<KeyboardInput>) {
    let mut state = STATE.lock();
    if state.game != game.0 {
        reset(&mut state);
        state.game = game.0.clone();
    }
    let active = capture.enabled || capture.gui;
    if !active || game.0.is_none() {
        if state.hovered.is_some() || state.focused.is_some() || state.drag.is_some() || pointer_blocked() {
            reset(&mut state);
        }
        typed.clear();
        return;
    }
    let playing = capture.enabled;
    let position = crate::input::snapshot().mouse_position;
    let text: String = typed
        .read()
        .filter(|event| event.state.is_pressed())
        .filter_map(|event| event.text.as_ref().map(|text| text.to_string()))
        .filter(|text| text.chars().all(|character| !character.is_control()))
        .collect();
    let messages = std::mem::take(&mut queue.0);
    let (mut kept, events, flags) = run_input(&mut state, hits_at(position), position, messages, text, playing);
    CURSOR_HIDDEN.store(flags.hide, Ordering::Release);
    POINTER_OVER_GUI.store(flags.over, Ordering::Release);
    POINTER_CAPTURED.store(flags.captured, Ordering::Release);
    WHEEL_SUNK.store(flags.wheel, Ordering::Release);
    crate::cursor::set_sink_cursor(if playing { hover_cursor(&state) } else { crate::enums::CursorType::Default });
    if !playing {
        kept.retain(|message| !matches!(message, InputMessage::Input { .. }));
    }
    kept.extend(events.into_iter().map(InputMessage::Gui));
    queue.0 = kept;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Flags {
    pub hide: bool,
    pub over: bool,
    pub captured: bool,
    pub wheel: bool,
}

#[derive(Default)]
struct WidgetInput(InputState);

pub fn process_widget_input(widget: &Instance, point: Option<Vec2>, messages: Vec<InputMessage>, typed: String) -> (Vec<GuiEvent>, Flags) {
    let position = point.unwrap_or(Vec2::splat(-1.0e6));
    let hits = point.map(|point| widget_hits_at(widget, point)).unwrap_or_default();
    let mut state = widget.take_extra::<WidgetInput>().unwrap_or_default();
    let (_, events, flags) = run_input(&mut state.0, hits, position, messages, typed, false);
    widget.with_extra(|slot: &mut WidgetInput| *slot = state);
    (events, flags)
}

pub fn widget_focused(widget: &Instance) -> bool {
    widget.existing_extra(|state: &mut WidgetInput| state.0.focused.is_some()).unwrap_or(false)
}

pub fn forget_widget(widget: &Instance) {
    if let Some(mut state) = widget.take_extra::<WidgetInput>() {
        reset(&mut state.0);
    }
}

fn run_input(mut state: &mut InputState, hits: Vec<HitEntry>, position: Vec2, messages: Vec<InputMessage>, typed: String, playing: bool) -> (Vec<InputMessage>, Vec<GuiEvent>, Flags) {
    let hovered = hits.iter().find(|entry| entry.sink.as_ref().is_some_and(usable)).and_then(|entry| entry.sink.clone());
    let scroller = hits.iter().find(|entry| entry.scroll.is_some()).map(|entry| (entry.instance.clone(), entry.scroll.unwrap_or_default()));
    let sinks_input = hovered.as_ref().is_some_and(|sink| sink.with_state(|state: &UISinkState| state.sink_input).unwrap_or(false));
    let mut events = Vec::new();
    if let Some(focused) = state.focused.clone()
        && !usable(&focused)
    {
        change_focus(&mut state, None, &mut events, position, false);
    }
    if let Some(request) = state.focus_request.take() {
        let target = request.filter(|sink| usable(sink) && sink.with_state(|state: &UISinkState| state.allow_focus).unwrap_or(false));
        change_focus(&mut state, target, &mut events, position, false);
    }
    if state.hovered != hovered {
        if let Some(previous) = state.hovered.take() {
            set_sink(&previous, |sink| sink.hovered = false);
            events.push(GuiEvent { sink: previous, kind: GuiEventKind::Leave, position });
        }
        if let Some(sink) = &hovered {
            set_sink(sink, |state| state.hovered = true);
            events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Enter, position });
        }
        state.hovered = hovered.clone();
    }
    let mut wheel_sunk = false;
    let mut kept = Vec::with_capacity(messages.len());
    let focused_keys = state.focused.clone();
    for message in messages {
        let InputMessage::Input { phase, object, processed } = &message else {
            kept.push(message);
            continue;
        };
        let (phase, object, processed) = (*phase, *object, *processed);
        if processed {
            kept.push(message);
            continue;
        }
        match object.input_type {
            UserInputType::Keyboard => {
                let Some(sink) = &focused_keys else {
                    kept.push(message);
                    continue;
                };
                crate::input::update_snapshot(|snapshot| {
                    snapshot.keys.remove(&object.key_code);
                });
                let escape = object.key_code == KeyCode::Escape
                    && phase == InputPhase::Began
                    && sink.with_state(|state: &UISinkState| state.release_on_escape).unwrap_or(true);
                events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Key(object), position });
                if escape {
                    change_focus(&mut state, None, &mut events, position, true);
                }
            }
            UserInputType::MouseMovement => {
                if let Some(sink) = &hovered {
                    events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Moved, position });
                }
                if let Some((sink, start, started)) = state.drag.clone() {
                    if !started {
                        events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::DragBegan, position: start });
                        state.drag = Some((sink.clone(), start, true));
                    }
                    events.push(GuiEvent { sink, kind: GuiEventKind::Dragged(position - start), position });
                }
                kept.push(message);
            }
            UserInputType::MouseWheel => {
                let amount = object.delta.z;
                let mut consumed = false;
                if let Some((frame, direction)) = &scroller {
                    let horizontal = crate::input::is_key_down(KeyCode::LeftShift) || crate::input::is_key_down(KeyCode::RightShift);
                    scroll_by(frame, *direction, amount * WHEEL_STEP, horizontal);
                    consumed = true;
                }
                if let Some(sink) = &hovered {
                    events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Wheel(amount), position });
                    consumed |= sinks_input;
                }
                wheel_sunk |= consumed;
                if !consumed {
                    kept.push(message);
                }
            }
            kind => {
                let Some(index) = button_index(kind) else {
                    kept.push(message);
                    continue;
                };
                let button = index as u8 + 1;
                match phase {
                    InputPhase::Began => {
                        if index == 0 && state.focused.is_some() && state.focused != hovered {
                            change_focus(&mut state, None, &mut events, position, false);
                        }
                        if let Some(sink) = &hovered {
                            set_sink(sink, |state| state.pressed = true);
                            events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Down(button), position });
                            state.pressed[index] = Some(sink.clone());
                            state.sunk[index] = sinks_input;
                            if index == 0 {
                                state.drag = Some((sink.clone(), position, false));
                                if sink.with_state(|state: &UISinkState| state.allow_focus).unwrap_or(false) {
                                    change_focus(&mut state, Some(sink.clone()), &mut events, position, false);
                                }
                            }
                            if !sinks_input {
                                kept.push(message);
                            }
                        } else {
                            state.pressed[index] = None;
                            state.sunk[index] = scroller.is_some();
                            if scroller.is_none() {
                                kept.push(message);
                            }
                        }
                    }
                    InputPhase::Ended => {
                        let pressed = state.pressed[index].take();
                        let sunk = std::mem::take(&mut state.sunk[index]);
                        if let Some(sink) = &pressed {
                            set_sink(sink, |state| state.pressed = false);
                        }
                        if index == 0
                            && let Some((sink, start, started)) = state.drag.take()
                            && started
                        {
                            events.push(GuiEvent { sink, kind: GuiEventKind::DragEnded(position - start), position });
                        }
                        if let Some(sink) = &hovered {
                            events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Up(button), position });
                            if pressed.as_ref() == Some(sink) {
                                events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Click(button), position });
                                if index == 0 {
                                    events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Activated, position });
                                }
                            }
                        }
                        if !sunk && !(pressed.is_none() && sinks_input) {
                            kept.push(message);
                        }
                    }
                    InputPhase::Changed => kept.push(message),
                }
            }
        }
    }
    if let Some(sink) = &state.focused
        && !typed.is_empty()
    {
        events.push(GuiEvent { sink: sink.clone(), kind: GuiEventKind::Text(typed), position });
    }
    let flags = Flags {
        hide: playing && state.focused.as_ref().is_some_and(|sink| sink.with_state(|state: &UISinkState| state.hide_mouse_on_focus).unwrap_or(false)),
        over: (hovered.is_some() && sinks_input) || scroller.is_some(),
        captured: state.sunk.iter().any(|sunk| *sunk),
        wheel: wheel_sunk || scroller.is_some() || (hovered.is_some() && sinks_input),
    };
    (kept, events, flags)
}


#[cfg(test)]
mod tests {
    use bevy::prelude::{App, Update};

    use super::*;
    use crate::datatypes::UDim2;
    use crate::enums::{UserInputState, UserInputType};
    use crate::instance::{ClassHandle, DataModel, Variant};

    fn button(phase: InputPhase, kind: UserInputType, key: KeyCode) -> InputMessage {
        let state = match phase {
            InputPhase::Began => UserInputState::Begin,
            InputPhase::Ended => UserInputState::End,
            InputPhase::Changed => UserInputState::Change,
        };
        let object = InputObjectData { input_type: kind, key_code: key, state, position: crate::datatypes::Vector3::ZERO, delta: crate::datatypes::Vector3::ZERO };
        InputMessage::Input { phase, object, processed: false }
    }

    fn run(app: &mut App, messages: Vec<InputMessage>) -> Vec<InputMessage> {
        app.world_mut().resource_mut::<InputQueue>().0 = messages;
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<InputQueue>().0)
    }

    fn kinds(messages: &[InputMessage]) -> Vec<String> {
        messages
            .iter()
            .map(|message| match message {
                InputMessage::Gui(event) => format!("{:?}", event.kind).split('(').next().unwrap_or_default().to_string(),
                InputMessage::Input { object, .. } => format!("input:{:?}", object.input_type),
                _ => String::from("other"),
            })
            .collect()
    }

    #[test]
    fn sinks_receive_clicks_focus_and_keys() {
        let _serial = super::TEST_LOCK.lock();
        reset_for_tests();
        let game = DataModel::new(None);
        let gui = Instance::new("ScreenGui").unwrap();
        let frame = Instance::new("Frame").unwrap();
        frame.set_property("Size", Variant::UDim2(UDim2::from_offset(100.0, 50.0))).unwrap();
        frame.set_property("Position", Variant::UDim2(UDim2::from_offset(10.0, 10.0))).unwrap();
        frame.set_parent(Some(&gui)).unwrap();
        let sink = Instance::new("UISink").unwrap();
        sink.set_property("AllowFocus", Variant::Bool(true)).unwrap();
        sink.set_parent(Some(&frame)).unwrap();
        let tree = crate::gui::layout::layout_layer(&gui, Vec2::new(800.0, 600.0), Affine2::IDENTITY).unwrap();
        publish([&tree]);
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec2::new(40.0, 30.0));
        let mut app = App::new();
        app.insert_resource(crate::render::ActiveGame(Some(game.instance().clone())))
            .insert_resource(InputCapture::default())
            .init_resource::<InputQueue>()
            .add_message::<KeyboardInput>()
            .add_systems(Update, process_gui_input);
        let first = run(
            &mut app,
            vec![button(InputPhase::Began, UserInputType::MouseButton1, KeyCode::Unknown), button(InputPhase::Ended, UserInputType::MouseButton1, KeyCode::Unknown)],
        );
        let names = kinds(&first);
        assert!(!names.iter().any(|name| name == "input:MouseButton1"), "{names:?}");
        for expected in ["Enter", "Down", "Focused", "Up", "Click", "Activated"] {
            assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
        }
        assert_eq!(sink.get_property("Hovered").unwrap(), Variant::Bool(true));
        assert_eq!(sink.get_property("HasFocus").unwrap(), Variant::Bool(true));
        assert!(cursor_hidden());
        let keys = run(&mut app, vec![button(InputPhase::Began, UserInputType::Keyboard, KeyCode::A)]);
        assert_eq!(kinds(&keys), vec!["Key"]);
        let escape = run(&mut app, vec![button(InputPhase::Began, UserInputType::Keyboard, KeyCode::Escape)]);
        assert!(kinds(&escape).contains(&String::from("FocusLost")));
        assert!(!cursor_hidden());
        let free = run(&mut app, vec![button(InputPhase::Began, UserInputType::Keyboard, KeyCode::A)]);
        assert_eq!(kinds(&free), vec!["input:Keyboard"]);
        let drag = run(
            &mut app,
            vec![
                button(InputPhase::Began, UserInputType::MouseButton1, KeyCode::Unknown),
                button(InputPhase::Changed, UserInputType::MouseMovement, KeyCode::Unknown),
                button(InputPhase::Ended, UserInputType::MouseButton1, KeyCode::Unknown),
            ],
        );
        let names = kinds(&drag);
        for expected in ["DragBegan", "Dragged", "DragEnded"] {
            assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
        }
        assert!(pointer_over_gui());
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec2::new(400.0, 300.0));
        let outside = run(&mut app, vec![button(InputPhase::Began, UserInputType::MouseButton1, KeyCode::Unknown)]);
        let names = kinds(&outside);
        assert!(names.contains(&String::from("Leave")) && names.contains(&String::from("input:MouseButton1")), "{names:?}");
        assert!(!pointer_over_gui());
        app.world_mut().resource_mut::<InputCapture>().enabled = false;
        app.world_mut().resource_mut::<InputCapture>().gui = true;
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec2::new(40.0, 30.0));
        let editing = run(&mut app, vec![button(InputPhase::Began, UserInputType::MouseButton1, KeyCode::Unknown)]);
        let names = kinds(&editing);
        assert!(names.contains(&String::from("Down")) && !names.iter().any(|name| name.starts_with("input:")), "{names:?}");
        assert!(pointer_blocked());
    }
}
