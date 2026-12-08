use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use bevy::input::gamepad::{Gamepad, GamepadButton};
use bevy::input::keyboard::KeyCode as BevyKey;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused};
use parking_lot::{RwLock, RwLockReadGuard};

use crate::datatypes::Vector3;
use crate::enums::{KeyCode, MouseBehavior, ShadeEnum, UserInputState, UserInputType};
use crate::render::ActiveGame;

const STICK_EPSILON: f32 = 0.01;
const MAX_GAMEPADS: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputObjectData {
    pub input_type: UserInputType,
    pub key_code: KeyCode,
    pub state: UserInputState,
    pub position: Vector3,
    pub delta: Vector3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputPhase {
    Began,
    Changed,
    Ended,
}

#[derive(Clone, Debug)]
pub enum InputMessage {
    Input { phase: InputPhase, object: InputObjectData, processed: bool },
    GamepadConnected(UserInputType),
    GamepadDisconnected(UserInputType),
    Focus(bool),
    Viewport(Vec2),
    Gui(crate::gui::input::GuiEvent),
    Detector(crate::detector::DetectorEvent),
}

#[derive(Clone, Debug, Default)]
pub struct GamepadSnapshot {
    pub buttons: HashSet<KeyCode>,
    pub thumbstick1: Vec2,
    pub thumbstick2: Vec2,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

#[derive(Clone, Debug)]
pub struct InputSnapshot {
    pub keys: HashSet<KeyCode>,
    pub mouse_buttons: HashSet<UserInputType>,
    pub mouse_position: Vec2,
    pub mouse_delta: Vec2,
    pub viewport_size: Vec2,
    pub gamepads: BTreeMap<u8, GamepadSnapshot>,
    pub last_input: UserInputType,
    pub focused: bool,
    pub keyboard: bool,
    pub mouse: bool,
}

impl Default for InputSnapshot {
    fn default() -> Self {
        Self {
            keys: HashSet::new(),
            mouse_buttons: HashSet::new(),
            mouse_position: Vec2::ZERO,
            mouse_delta: Vec2::ZERO,
            viewport_size: Vec2::new(1280.0, 720.0),
            gamepads: BTreeMap::new(),
            last_input: UserInputType::None,
            focused: true,
            keyboard: true,
            mouse: true,
        }
    }
}

static SNAPSHOT: LazyLock<RwLock<InputSnapshot>> = LazyLock::new(|| RwLock::new(InputSnapshot::default()));

pub fn viewport_ray(cframe: crate::datatypes::CFrame, field_of_view: f32, viewport: Vec2, point: Vec2) -> (Vec3, Vec3) {
    let size = viewport.max(Vec2::ONE);
    let x = point.x / size.x * 2.0 - 1.0;
    let y = 1.0 - point.y / size.y * 2.0;
    let tan_half = (field_of_view.to_radians() * 0.5).tan();
    let local = Vec3::new(x * tan_half * size.x / size.y, y * tan_half, -1.0).normalize();
    (cframe.position, (cframe.rotation * local).normalize())
}

pub fn world_to_viewport(cframe: crate::datatypes::CFrame, field_of_view: f32, viewport: Vec2, point: Vec3) -> (Vec3, bool) {
    let size = viewport.max(Vec2::ONE);
    let local = cframe.rotation.transpose() * (point - cframe.position);
    let depth = -local.z;
    let tan_half = (field_of_view.to_radians() * 0.5).tan();
    let safe = if depth.abs() < 1e-5 { 1e-5 } else { depth };
    let x = local.x / (safe * tan_half * size.x / size.y);
    let y = local.y / (safe * tan_half);
    let screen = Vec3::new((x + 1.0) * 0.5 * size.x, (1.0 - y) * 0.5 * size.y, depth);
    let visible = depth > 0.0 && (0.0..=size.x).contains(&screen.x) && (0.0..=size.y).contains(&screen.y);
    (screen, visible)
}

const SCREEN_NEAR: f32 = 0.05;

pub fn screen_bounds(cframe: crate::datatypes::CFrame, field_of_view: f32, viewport: Vec2, boxes: &[(crate::datatypes::CFrame, Vec3)]) -> Option<(Vec2, Vec2, bool)> {
    let size = viewport.max(Vec2::ONE);
    let tan_half = (field_of_view.to_radians() * 0.5).tan();
    let inverse = cframe.rotation.transpose();
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    let mut add = |local: Vec3| {
        let depth = -local.z;
        let x = local.x / (depth * tan_half * size.x / size.y);
        let y = local.y / (depth * tan_half);
        let point = Vec2::new((x + 1.0) * 0.5 * size.x, (1.0 - y) * 0.5 * size.y);
        min = min.min(point);
        max = max.max(point);
    };
    for (box_cframe, box_size) in boxes {
        let half = *box_size * 0.5;
        let corners: [Vec3; 8] = std::array::from_fn(|index| {
            let corner = Vec3::new(
                if index & 1 == 0 { -half.x } else { half.x },
                if index & 2 == 0 { -half.y } else { half.y },
                if index & 4 == 0 { -half.z } else { half.z },
            );
            inverse * (box_cframe.position + box_cframe.rotation * corner - cframe.position)
        });
        for corner in corners {
            if -corner.z >= SCREEN_NEAR {
                add(corner);
            }
        }
        for from in 0..8usize {
            for bit in [1usize, 2, 4] {
                if from & bit != 0 {
                    continue;
                }
                let (start, end) = (corners[from], corners[from | bit]);
                let (near, far) = (-start.z, -end.z);
                if (near >= SCREEN_NEAR) != (far >= SCREEN_NEAR) {
                    let t = (SCREEN_NEAR - near) / (far - near);
                    add(start + (end - start) * t);
                }
            }
        }
    }
    if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) {
        return None;
    }
    let visible = max.x >= 0.0 && min.x <= size.x && max.y >= 0.0 && min.y <= size.y;
    Some((min, max, visible))
}

pub fn snapshot() -> RwLockReadGuard<'static, InputSnapshot> {
    SNAPSHOT.read()
}

#[derive(Resource, Clone, Debug)]
pub struct InputCapture {
    pub enabled: bool,
    pub gui: bool,
    pub processed: bool,
    pub viewport: Option<Rect>,
}

impl Default for InputCapture {
    fn default() -> Self {
        Self { enabled: true, gui: false, processed: false, viewport: None }
    }
}

#[derive(Resource, Default)]
pub struct InputQueue(pub Vec<InputMessage>);

#[derive(Default)]
pub struct GamepadSlots(HashMap<Entity, u8>);

pub fn map_key(key: BevyKey) -> KeyCode {
    use BevyKey as B;
    match key {
        B::Backspace => KeyCode::Backspace,
        B::Tab => KeyCode::Tab,
        B::Enter => KeyCode::Return,
        B::Pause => KeyCode::Pause,
        B::Escape => KeyCode::Escape,
        B::Space => KeyCode::Space,
        B::Quote => KeyCode::Quote,
        B::Comma => KeyCode::Comma,
        B::Minus => KeyCode::Minus,
        B::Period => KeyCode::Period,
        B::Slash => KeyCode::Slash,
        B::Digit0 => KeyCode::Zero,
        B::Digit1 => KeyCode::One,
        B::Digit2 => KeyCode::Two,
        B::Digit3 => KeyCode::Three,
        B::Digit4 => KeyCode::Four,
        B::Digit5 => KeyCode::Five,
        B::Digit6 => KeyCode::Six,
        B::Digit7 => KeyCode::Seven,
        B::Digit8 => KeyCode::Eight,
        B::Digit9 => KeyCode::Nine,
        B::Semicolon => KeyCode::Semicolon,
        B::Equal => KeyCode::Equals,
        B::BracketLeft => KeyCode::LeftBracket,
        B::Backslash => KeyCode::BackSlash,
        B::BracketRight => KeyCode::RightBracket,
        B::Backquote => KeyCode::Backquote,
        B::KeyA => KeyCode::A,
        B::KeyB => KeyCode::B,
        B::KeyC => KeyCode::C,
        B::KeyD => KeyCode::D,
        B::KeyE => KeyCode::E,
        B::KeyF => KeyCode::F,
        B::KeyG => KeyCode::G,
        B::KeyH => KeyCode::H,
        B::KeyI => KeyCode::I,
        B::KeyJ => KeyCode::J,
        B::KeyK => KeyCode::K,
        B::KeyL => KeyCode::L,
        B::KeyM => KeyCode::M,
        B::KeyN => KeyCode::N,
        B::KeyO => KeyCode::O,
        B::KeyP => KeyCode::P,
        B::KeyQ => KeyCode::Q,
        B::KeyR => KeyCode::R,
        B::KeyS => KeyCode::S,
        B::KeyT => KeyCode::T,
        B::KeyU => KeyCode::U,
        B::KeyV => KeyCode::V,
        B::KeyW => KeyCode::W,
        B::KeyX => KeyCode::X,
        B::KeyY => KeyCode::Y,
        B::KeyZ => KeyCode::Z,
        B::Delete => KeyCode::Delete,
        B::Numpad0 => KeyCode::KeypadZero,
        B::Numpad1 => KeyCode::KeypadOne,
        B::Numpad2 => KeyCode::KeypadTwo,
        B::Numpad3 => KeyCode::KeypadThree,
        B::Numpad4 => KeyCode::KeypadFour,
        B::Numpad5 => KeyCode::KeypadFive,
        B::Numpad6 => KeyCode::KeypadSix,
        B::Numpad7 => KeyCode::KeypadSeven,
        B::Numpad8 => KeyCode::KeypadEight,
        B::Numpad9 => KeyCode::KeypadNine,
        B::NumpadDecimal => KeyCode::KeypadPeriod,
        B::NumpadDivide => KeyCode::KeypadDivide,
        B::NumpadMultiply => KeyCode::KeypadMultiply,
        B::NumpadSubtract => KeyCode::KeypadMinus,
        B::NumpadAdd => KeyCode::KeypadPlus,
        B::NumpadEnter => KeyCode::KeypadEnter,
        B::ArrowUp => KeyCode::Up,
        B::ArrowDown => KeyCode::Down,
        B::ArrowRight => KeyCode::Right,
        B::ArrowLeft => KeyCode::Left,
        B::Insert => KeyCode::Insert,
        B::Home => KeyCode::Home,
        B::End => KeyCode::End,
        B::PageUp => KeyCode::PageUp,
        B::PageDown => KeyCode::PageDown,
        B::F1 => KeyCode::F1,
        B::F2 => KeyCode::F2,
        B::F3 => KeyCode::F3,
        B::F4 => KeyCode::F4,
        B::F5 => KeyCode::F5,
        B::F6 => KeyCode::F6,
        B::F7 => KeyCode::F7,
        B::F8 => KeyCode::F8,
        B::F9 => KeyCode::F9,
        B::F10 => KeyCode::F10,
        B::F11 => KeyCode::F11,
        B::F12 => KeyCode::F12,
        B::NumLock => KeyCode::NumLock,
        B::CapsLock => KeyCode::CapsLock,
        B::ScrollLock => KeyCode::ScrollLock,
        B::ShiftRight => KeyCode::RightShift,
        B::ShiftLeft => KeyCode::LeftShift,
        B::ControlRight => KeyCode::RightControl,
        B::ControlLeft => KeyCode::LeftControl,
        B::AltRight => KeyCode::RightAlt,
        B::AltLeft => KeyCode::LeftAlt,
        B::SuperRight => KeyCode::RightMeta,
        B::SuperLeft => KeyCode::LeftMeta,
        B::PrintScreen => KeyCode::Print,
        B::ContextMenu => KeyCode::Menu,
        _ => KeyCode::Unknown,
    }
}

fn map_button(button: GamepadButton) -> Option<KeyCode> {
    Some(match button {
        GamepadButton::South => KeyCode::ButtonA,
        GamepadButton::East => KeyCode::ButtonB,
        GamepadButton::West => KeyCode::ButtonX,
        GamepadButton::North => KeyCode::ButtonY,
        GamepadButton::LeftTrigger => KeyCode::ButtonL1,
        GamepadButton::RightTrigger => KeyCode::ButtonR1,
        GamepadButton::LeftTrigger2 => KeyCode::ButtonL2,
        GamepadButton::RightTrigger2 => KeyCode::ButtonR2,
        GamepadButton::LeftThumb => KeyCode::ButtonL3,
        GamepadButton::RightThumb => KeyCode::ButtonR3,
        GamepadButton::Start => KeyCode::ButtonStart,
        GamepadButton::Select => KeyCode::ButtonSelect,
        GamepadButton::DPadUp => KeyCode::DPadUp,
        GamepadButton::DPadDown => KeyCode::DPadDown,
        GamepadButton::DPadLeft => KeyCode::DPadLeft,
        GamepadButton::DPadRight => KeyCode::DPadRight,
        _ => return None,
    })
}

const GAMEPAD_BUTTONS: [GamepadButton; 16] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftTrigger,
    GamepadButton::RightTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger2,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::Start,
    GamepadButton::Select,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

fn object(input_type: UserInputType, key_code: KeyCode, state: UserInputState, position: Vector3, delta: Vector3) -> InputObjectData {
    InputObjectData { input_type, key_code, state, position, delta }
}

fn pointer(position: Vec2) -> Vector3 {
    Vector3::new(position.x, position.y, 0.0)
}

#[allow(clippy::too_many_arguments)]
pub fn collect_input(
    keys: Res<ButtonInput<BevyKey>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    windows: Query<&Window, With<PrimaryWindow>>,
    primary: Query<Entity, With<PrimaryWindow>>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut focus: MessageReader<WindowFocused>,
    capture: Res<InputCapture>,
    mut queue: ResMut<InputQueue>,
    mut slots: Local<GamepadSlots>,
    game: Res<crate::render::ActiveGame>,
) {
    let mut snapshot = SNAPSHOT.write();
    let mut messages = Vec::new();
    let viewport_size = match (capture.viewport, windows.single()) {
        (Some(viewport), _) => Some(viewport.size()),
        (None, Ok(window)) => Some(Vec2::new(window.width(), window.height())),
        (None, Err(_)) => None,
    };
    if let Some(size) = viewport_size.map(|size| size.max(Vec2::ONE).round())
        && size != snapshot.viewport_size
    {
        snapshot.viewport_size = size;
        messages.push(InputMessage::Viewport(size));
    }
    let primary = primary.single().ok();
    for event in focus.read() {
        if primary != Some(event.window) || event.focused == snapshot.focused {
            continue;
        }
        snapshot.focused = event.focused;
        messages.push(InputMessage::Focus(event.focused));
    }
    let live: HashSet<Entity> = gamepads.iter().map(|(entity, _)| entity).collect();
    let gone: Vec<(Entity, u8)> = slots.0.iter().filter(|(entity, _)| !live.contains(entity)).map(|(entity, slot)| (*entity, *slot)).collect();
    for (entity, slot) in gone {
        slots.0.remove(&entity);
        snapshot.gamepads.remove(&slot);
        if let Some(kind) = UserInputType::gamepad(slot) {
            messages.push(InputMessage::GamepadDisconnected(kind));
        }
    }
    for (entity, _) in gamepads.iter() {
        if slots.0.contains_key(&entity) {
            continue;
        }
        let used: HashSet<u8> = slots.0.values().copied().collect();
        if let Some(slot) = (1..=MAX_GAMEPADS).find(|slot| !used.contains(slot)) {
            slots.0.insert(entity, slot);
            snapshot.gamepads.insert(slot, GamepadSnapshot::default());
            if let Some(kind) = UserInputType::gamepad(slot) {
                messages.push(InputMessage::GamepadConnected(kind));
            }
        }
    }
    if !capture.enabled && !capture.gui {
        snapshot.keys.clear();
        snapshot.mouse_buttons.clear();
        snapshot.mouse_delta = Vec2::ZERO;
        apply_injected(&mut snapshot, &mut messages);
        queue.0.extend(messages);
        return;
    }
    let processed = capture.processed;
    if let Some(cursor) = windows.single().ok().and_then(Window::cursor_position) {
        let origin = capture.viewport.map(|viewport| viewport.min).unwrap_or(Vec2::ZERO);
        snapshot.mouse_position = cursor - origin;
    }
    let position = pointer(snapshot.mouse_position);
    for key in keys.get_just_pressed() {
        let code = map_key(*key);
        snapshot.keys.insert(code);
        snapshot.last_input = UserInputType::Keyboard;
        let input = object(UserInputType::Keyboard, code, UserInputState::Begin, position, Vector3::ZERO);
        messages.push(InputMessage::Input { phase: InputPhase::Began, object: input, processed });
    }
    for key in keys.get_just_released() {
        let code = map_key(*key);
        snapshot.keys.remove(&code);
        let input = object(UserInputType::Keyboard, code, UserInputState::End, position, Vector3::ZERO);
        messages.push(InputMessage::Input { phase: InputPhase::Ended, object: input, processed });
    }
    let in_popup = crate::render::popups::pointer_in_popup();
    for (button, kind) in [(MouseButton::Left, UserInputType::MouseButton1), (MouseButton::Right, UserInputType::MouseButton2), (MouseButton::Middle, UserInputType::MouseButton3)] {
        if buttons.just_pressed(button) && !in_popup {
            snapshot.mouse_buttons.insert(kind);
            snapshot.last_input = kind;
            let input = object(kind, KeyCode::Unknown, UserInputState::Begin, position, Vector3::ZERO);
            messages.push(InputMessage::Input { phase: InputPhase::Began, object: input, processed });
        }
        if buttons.just_released(button) {
            snapshot.mouse_buttons.remove(&kind);
            let input = object(kind, KeyCode::Unknown, UserInputState::End, position, Vector3::ZERO);
            messages.push(InputMessage::Input { phase: InputPhase::Ended, object: input, processed });
        }
    }
    snapshot.mouse_delta = motion.delta;
    if motion.delta != Vec2::ZERO {
        snapshot.last_input = UserInputType::MouseMovement;
        let delta = Vector3::new(motion.delta.x, motion.delta.y, 0.0);
        let input = object(UserInputType::MouseMovement, KeyCode::Unknown, UserInputState::Change, position, delta);
        messages.push(InputMessage::Input { phase: InputPhase::Changed, object: input, processed });
    }
    if scroll.delta.y != 0.0 {
        let wheel = scroll.delta.y.signum();
        let input = object(
            UserInputType::MouseWheel,
            KeyCode::Unknown,
            UserInputState::Change,
            Vector3::new(position.x, position.y, wheel),
            Vector3::new(0.0, 0.0, scroll.delta.y),
        );
        messages.push(InputMessage::Input { phase: InputPhase::Changed, object: input, processed });
    }
    for (entity, gamepad) in gamepads.iter() {
        let Some(slot) = slots.0.get(&entity).copied() else {
            continue;
        };
        let Some(kind) = UserInputType::gamepad(slot) else {
            continue;
        };
        let state = snapshot.gamepads.entry(slot).or_default();
        for button in GAMEPAD_BUTTONS {
            let Some(code) = map_button(button) else {
                continue;
            };
            if gamepad.just_pressed(button) {
                state.buttons.insert(code);
                let input = object(kind, code, UserInputState::Begin, Vector3::ZERO, Vector3::ZERO);
                messages.push(InputMessage::Input { phase: InputPhase::Began, object: input, processed: false });
            }
            if gamepad.just_released(button) {
                state.buttons.remove(&code);
                let input = object(kind, code, UserInputState::End, Vector3::ZERO, Vector3::ZERO);
                messages.push(InputMessage::Input { phase: InputPhase::Ended, object: input, processed: false });
            }
        }
        for (code, current) in [(KeyCode::Thumbstick1, gamepad.left_stick()), (KeyCode::Thumbstick2, gamepad.right_stick())] {
            let previous = if code == KeyCode::Thumbstick1 { state.thumbstick1 } else { state.thumbstick2 };
            if (current - previous).length() > STICK_EPSILON {
                let delta = current - previous;
                let input = object(kind, code, UserInputState::Change, Vector3::new(current.x, current.y, 0.0), Vector3::new(delta.x, delta.y, 0.0));
                messages.push(InputMessage::Input { phase: InputPhase::Changed, object: input, processed: false });
                if code == KeyCode::Thumbstick1 {
                    state.thumbstick1 = current;
                } else {
                    state.thumbstick2 = current;
                }
            }
        }
        for (code, button, slot_value) in [(KeyCode::ButtonL2, GamepadButton::LeftTrigger2, 0), (KeyCode::ButtonR2, GamepadButton::RightTrigger2, 1)] {
            let value = gamepad.get(button).unwrap_or(0.0);
            let previous = if slot_value == 0 { state.left_trigger } else { state.right_trigger };
            if (value - previous).abs() > STICK_EPSILON {
                let input = object(kind, code, UserInputState::Change, Vector3::new(0.0, 0.0, value), Vector3::new(0.0, 0.0, value - previous));
                messages.push(InputMessage::Input { phase: InputPhase::Changed, object: input, processed: false });
                if slot_value == 0 {
                    state.left_trigger = value;
                } else {
                    state.right_trigger = value;
                }
            }
        }
        if messages.iter().any(|message| matches!(message, InputMessage::Input { object, .. } if object.input_type == kind)) {
            snapshot.last_input = kind;
        }
    }
    let process_unfocused = game
        .0
        .as_ref()
        .and_then(|game| crate::instance::game::get_service(game, "UserInputService"))
        .and_then(|service| service.with_state(|state: &crate::instance::classes::InputServiceState| state.process_when_unfocused))
        .unwrap_or(true);
    if !snapshot.focused && !process_unfocused {
        messages.retain(|message| !matches!(message, InputMessage::Input { .. }));
        snapshot.mouse_delta = Vec2::ZERO;
    }
    apply_injected(&mut snapshot, &mut messages);
    queue.0.extend(messages);
}

static INJECTED: parking_lot::Mutex<Vec<InputMessage>> = parking_lot::Mutex::new(Vec::new());

pub fn inject(message: InputMessage) {
    let mut injected = INJECTED.lock();
    if injected.len() < 4096 {
        injected.push(message);
    }
}

pub fn input_message(input_type: UserInputType, key_code: KeyCode, phase: InputPhase, position: Vector3, delta: Vector3) -> InputMessage {
    let state = match phase {
        InputPhase::Began => UserInputState::Begin,
        InputPhase::Changed => UserInputState::Change,
        InputPhase::Ended => UserInputState::End,
    };
    InputMessage::Input { phase, object: object(input_type, key_code, state, position, delta), processed: false }
}

pub fn inject_input(input_type: UserInputType, key_code: KeyCode, phase: InputPhase, position: Vector3, delta: Vector3) {
    let state = match phase {
        InputPhase::Began => UserInputState::Begin,
        InputPhase::Changed => UserInputState::Change,
        InputPhase::Ended => UserInputState::End,
    };
    inject(InputMessage::Input { phase, object: object(input_type, key_code, state, position, delta), processed: false });
}

pub fn inject_key(key_code: KeyCode, pressed: bool) {
    inject_input(UserInputType::Keyboard, key_code, if pressed { InputPhase::Began } else { InputPhase::Ended }, Vector3::ZERO, Vector3::ZERO);
}

fn apply_injected(snapshot: &mut InputSnapshot, messages: &mut Vec<InputMessage>) {
    let injected = std::mem::take(&mut *INJECTED.lock());
    for message in &injected {
        if let InputMessage::Input { phase, object, .. } = message {
            match (object.input_type, phase) {
                (UserInputType::Keyboard, InputPhase::Began) => {
                    snapshot.keys.insert(object.key_code);
                }
                (UserInputType::Keyboard, InputPhase::Ended) => {
                    snapshot.keys.remove(&object.key_code);
                }
                (UserInputType::MouseButton1 | UserInputType::MouseButton2 | UserInputType::MouseButton3, InputPhase::Began) => {
                    snapshot.mouse_buttons.insert(object.input_type);
                }
                (UserInputType::MouseButton1 | UserInputType::MouseButton2 | UserInputType::MouseButton3, InputPhase::Ended) => {
                    snapshot.mouse_buttons.remove(&object.input_type);
                }
                _ => {}
            }
            snapshot.last_input = object.input_type;
        }
    }
    messages.extend(injected);
}

static CENTER_MOUSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn request_center_mouse() {
    CENTER_MOUSE.store(true, std::sync::atomic::Ordering::Release);
}

pub fn apply_mouse_behavior(
    game: Res<ActiveGame>,
    capture: Res<InputCapture>,
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if CENTER_MOUSE.swap(false, std::sync::atomic::Ordering::AcqRel)
        && capture.enabled
        && let Ok(mut window) = windows.single_mut()
    {
        let area = capture.viewport.unwrap_or_else(|| Rect::new(0.0, 0.0, window.width(), window.height()));
        window.set_cursor_position(Some(area.center()));
    }
    let service = game.0.as_ref().and_then(|game| crate::instance::game::get_service(game, "UserInputService"));
    let (behavior, icon) = service
        .map(|service| {
            let behavior = service
                .get_property("MouseBehavior")
                .ok()
                .and_then(|value| value.enum_value().ok())
                .and_then(MouseBehavior::from_item)
                .unwrap_or_default();
            let icon = service.get_property("MouseIconEnabled").ok().and_then(|value| value.bool_value().ok()).unwrap_or(true);
            (behavior, icon)
        })
        .unwrap_or((MouseBehavior::Default, true));
    let (grab, visible) = if !capture.enabled {
        (CursorGrabMode::None, true)
    } else {
        match behavior {
            MouseBehavior::Default => (CursorGrabMode::None, icon && !crate::gui::input::cursor_hidden()),
            MouseBehavior::LockCenter => (CursorGrabMode::Locked, false),
            MouseBehavior::LockCurrentPosition => (CursorGrabMode::Locked, icon),
        }
    };
    for mut cursor in &mut cursors {
        if cursor.grab_mode != grab {
            cursor.grab_mode = grab;
        }
        if cursor.visible != visible {
            cursor.visible = visible;
        }
    }
}

pub fn update_snapshot(update: impl FnOnce(&mut InputSnapshot)) {
    update(&mut SNAPSHOT.write());
}

pub fn reset() {
    *SNAPSHOT.write() = InputSnapshot::default();
}

pub fn is_key_down(code: KeyCode) -> bool {
    snapshot().keys.contains(&code)
}

pub fn input_kind_from_item(item: crate::enums::EnumItem) -> Option<UserInputType> {
    UserInputType::from_item(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(boxes: &[(crate::datatypes::CFrame, Vec3)]) -> Option<(Vec2, Vec2, bool)> {
        screen_bounds(crate::datatypes::CFrame::IDENTITY, 90.0, Vec2::new(200.0, 100.0), boxes)
    }

    #[test]
    fn screen_bounds_cover_a_box_in_front() {
        let (min, max, visible) = view(&[(crate::datatypes::CFrame::new(Vector3::new(0.0, 0.0, -10.0)), Vec3::splat(2.0))]).unwrap();
        assert!(visible);
        assert!(min.x < 100.0 && max.x > 100.0 && min.y < 50.0 && max.y > 50.0, "{min} {max}");
        assert!(max.x - min.x < 20.0, "a small box far away stays small: {min} {max}");
    }

    #[test]
    fn screen_bounds_skip_boxes_behind_and_flag_boxes_off_to_the_side() {
        assert!(view(&[(crate::datatypes::CFrame::new(Vector3::new(0.0, 0.0, 10.0)), Vec3::splat(2.0))]).is_none());
        let (min, _, visible) = view(&[(crate::datatypes::CFrame::new(Vector3::new(500.0, 0.0, -10.0)), Vec3::splat(2.0))]).unwrap();
        assert!(!visible);
        assert!(min.x > 200.0);
    }

    #[test]
    fn screen_bounds_clip_a_box_that_reaches_behind_the_camera() {
        let (min, max, visible) = view(&[(crate::datatypes::CFrame::new(Vector3::new(0.0, 0.0, -2.0)), Vec3::new(2.0, 2.0, 10.0))]).unwrap();
        assert!(visible);
        assert!(min.x.is_finite() && max.x.is_finite());
        assert!(min.x < 0.0 && max.x > 200.0, "the near end fills the view: {min} {max}");
    }

    #[test]
    fn injected_input_reaches_the_queue_and_snapshot() {
        inject_key(KeyCode::W, true);
        inject_input(UserInputType::MouseButton1, KeyCode::Unknown, InputPhase::Began, Vector3::ZERO, Vector3::ZERO);
        let mut snapshot = InputSnapshot::default();
        let mut messages = Vec::new();
        apply_injected(&mut snapshot, &mut messages);
        assert_eq!(messages.len(), 2);
        assert!(snapshot.keys.contains(&KeyCode::W));
        assert!(snapshot.mouse_buttons.contains(&UserInputType::MouseButton1));
        inject_key(KeyCode::W, false);
        apply_injected(&mut snapshot, &mut messages);
        assert!(!snapshot.keys.contains(&KeyCode::W));
        assert_eq!(messages.len(), 3);
    }
}

