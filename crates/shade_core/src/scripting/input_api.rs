use bevy::math::{Vec2, Vec3};
use mlua::{Function, IntoLua, Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::ray_api::Ray;
use super::runtime_handle;
use super::signal_api::LuaSignal;
use crate::datatypes::{CFrame, Vector2, Vector3};
use crate::enums::{KeyCode, NormalId, ShadeEnum, UserInputState, UserInputType};
use crate::input::{InputMessage, InputObjectData, InputPhase, screen_bounds, snapshot, viewport_ray, world_to_viewport};
use crate::instance::{BasePart, Camera, ClassHandle, DataModel, Instance, WeakInstance};
use crate::raycast::{RayFilter, raycast};
use crate::signal::{GameBindableInput, SignalArgs};

const MOUSE_RANGE: f32 = 10_000.0;

pub struct InputSignals {
    pub began: GameBindableInput,
    pub changed: GameBindableInput,
    pub ended: GameBindableInput,
    pub gamepad_connected: GameBindableInput,
    pub gamepad_disconnected: GameBindableInput,
    pub focused: GameBindableInput,
    pub focus_released: GameBindableInput,
    pub button1_down: GameBindableInput,
    pub button1_up: GameBindableInput,
    pub button2_down: GameBindableInput,
    pub button2_up: GameBindableInput,
    pub mouse_move: GameBindableInput,
    pub wheel_forward: GameBindableInput,
    pub wheel_backward: GameBindableInput,
    pub viewport_changed: GameBindableInput,
    pub mouse_filter: Mutex<WeakInstance>,
}

impl Default for InputSignals {
    fn default() -> Self {
        Self {
            began: GameBindableInput::new("InputBegan"),
            changed: GameBindableInput::new("InputChanged"),
            ended: GameBindableInput::new("InputEnded"),
            gamepad_connected: GameBindableInput::new("GamepadConnected"),
            gamepad_disconnected: GameBindableInput::new("GamepadDisconnected"),
            focused: GameBindableInput::new("WindowFocused"),
            focus_released: GameBindableInput::new("WindowFocusReleased"),
            button1_down: GameBindableInput::new("Button1Down"),
            button1_up: GameBindableInput::new("Button1Up"),
            button2_down: GameBindableInput::new("Button2Down"),
            button2_up: GameBindableInput::new("Button2Up"),
            mouse_move: GameBindableInput::new("Move"),
            wheel_forward: GameBindableInput::new("WheelForward"),
            wheel_backward: GameBindableInput::new("WheelBackward"),
            viewport_changed: GameBindableInput::new("ViewportSizeChanged"),
            mouse_filter: Mutex::new(WeakInstance::new()),
        }
    }
}

impl InputSignals {
    fn by_name(&self, name: &str) -> Option<&GameBindableInput> {
        Some(match name {
            "InputBegan" => &self.began,
            "InputChanged" => &self.changed,
            "InputEnded" => &self.ended,
            "GamepadConnected" => &self.gamepad_connected,
            "GamepadDisconnected" => &self.gamepad_disconnected,
            _ => return None,
        })
    }

    fn mouse_signal(&self, name: &str) -> Option<&GameBindableInput> {
        Some(match name {
            "Button1Down" => &self.button1_down,
            "Button1Up" => &self.button1_up,
            "Button2Down" => &self.button2_down,
            "Button2Up" => &self.button2_up,
            "Move" => &self.mouse_move,
            "WheelForward" => &self.wheel_forward,
            "WheelBackward" => &self.wheel_backward,
            _ => return None,
        })
    }

    fn mouse_event(&self, phase: InputPhase, object: &InputObjectData) -> Option<&GameBindableInput> {
        Some(match (object.input_type, phase) {
            (UserInputType::MouseButton1, InputPhase::Began) => &self.button1_down,
            (UserInputType::MouseButton1, InputPhase::Ended) => &self.button1_up,
            (UserInputType::MouseButton2, InputPhase::Began) => &self.button2_down,
            (UserInputType::MouseButton2, InputPhase::Ended) => &self.button2_up,
            (UserInputType::MouseMovement, InputPhase::Changed) => &self.mouse_move,
            (UserInputType::MouseWheel, InputPhase::Changed) if object.position.z > 0.0 => &self.wheel_forward,
            (UserInputType::MouseWheel, InputPhase::Changed) => &self.wheel_backward,
            _ => return None,
        })
    }

    pub fn has_listeners(&self) -> bool {
        [
            &self.began,
            &self.changed,
            &self.ended,
            &self.gamepad_connected,
            &self.gamepad_disconnected,
            &self.focused,
            &self.focus_released,
            &self.button1_down,
            &self.button1_up,
            &self.button2_down,
            &self.button2_up,
            &self.mouse_move,
            &self.wheel_forward,
            &self.wheel_backward,
            &self.viewport_changed,
        ]
        .iter()
        .any(|signal| signal.has_bindings())
    }
}

pub struct MouseHit {
    pub origin: Vec3,
    pub direction: Vec3,
    pub position: Vec3,
    pub target: Option<BasePart>,
    pub normal: Vec3,
}

fn current_camera(lua: &Lua) -> mlua::Result<Option<Camera>> {
    Ok(runtime_handle(lua)?.game.cast::<DataModel>().and_then(|game| game.current_camera()))
}

fn camera_view(camera: Option<&Camera>) -> (CFrame, f32) {
    camera.map(|camera| camera.read(|state| (state.cframe, state.field_of_view))).unwrap_or((CFrame::IDENTITY, 70.0))
}

pub fn mouse_hit(lua: &Lua) -> mlua::Result<MouseHit> {
    let runtime = runtime_handle(lua)?;
    let camera = current_camera(lua)?;
    let (cframe, field_of_view) = camera_view(camera.as_ref());
    let (point, viewport) = {
        let snapshot = snapshot();
        (snapshot.mouse_position, snapshot.viewport_size)
    };
    let (origin, direction) = viewport_ray(cframe, field_of_view, viewport, point);
    let filter = RayFilter { instances: runtime.input.mouse_filter.lock().upgrade().into_iter().collect(), ..RayFilter::default() };
    let hit = raycast(&runtime.game, Vector3::from_vec3(origin), Vector3::from_vec3(direction * MOUSE_RANGE), &filter);
    Ok(match hit {
        Some(hit) => MouseHit { origin, direction, position: hit.position.to_vec3(), normal: hit.normal.to_vec3(), target: Some(hit.part) },
        None => MouseHit { origin, direction, position: origin + direction * MOUSE_RANGE, normal: Vec3::ZERO, target: None },
    })
}

fn facing(position: Vec3, direction: Vec3) -> CFrame {
    let up = if direction.y.abs() > 0.999 { Vector3::new(0.0, 0.0, -1.0) } else { Vector3::Y_AXIS };
    CFrame::look_at(Vector3::from_vec3(position), Vector3::from_vec3(position + direction), up)
}

fn surface(hit: &MouseHit) -> NormalId {
    let Some(part) = &hit.target else {
        return NormalId::Top;
    };
    let local = part.cframe().rotation.transpose() * hit.normal;
    [NormalId::Right, NormalId::Top, NormalId::Back, NormalId::Left, NormalId::Bottom, NormalId::Front]
        .into_iter()
        .max_by(|a, b| local.dot(a.local_direction().to_vec3()).total_cmp(&local.dot(b.local_direction().to_vec3())))
        .unwrap_or(NormalId::Top)
}

fn input_service(lua: &Lua) -> mlua::Result<Option<Instance>> {
    Ok(crate::instance::game::get_service(&runtime_handle(lua)?.game, "UserInputService"))
}

#[derive(Clone, Copy)]
pub struct LuaMouse;

impl UserData for LuaMouse {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Mouse");
        fields.add_field_function_get("Hit", |lua, _| {
            let hit = mouse_hit(lua)?;
            Ok(facing(hit.position, hit.direction))
        });
        fields.add_field_function_get("Target", |lua, _| Ok(mouse_hit(lua)?.target.map(ClassHandle::into_instance)));
        fields.add_field_function_get("TargetSurface", |lua, _| Ok(surface(&mouse_hit(lua)?).to_item()));
        fields.add_field_function_get("Origin", |lua, _| {
            let (cframe, field_of_view) = camera_view(current_camera(lua)?.as_ref());
            let (point, viewport) = {
                let snapshot = snapshot();
                (snapshot.mouse_position, snapshot.viewport_size)
            };
            let (origin, direction) = viewport_ray(cframe, field_of_view, viewport, point);
            Ok(facing(origin, direction))
        });
        fields.add_field_function_get("UnitRay", |lua, _| {
            let (cframe, field_of_view) = camera_view(current_camera(lua)?.as_ref());
            let (point, viewport) = {
                let snapshot = snapshot();
                (snapshot.mouse_position, snapshot.viewport_size)
            };
            let (origin, direction) = viewport_ray(cframe, field_of_view, viewport, point);
            Ok(Ray::new(Vector3::from_vec3(origin), Vector3::from_vec3(direction)))
        });
        fields.add_field_function_get("X", |_, _| Ok(snapshot().mouse_position.x));
        fields.add_field_function_get("Y", |_, _| Ok(snapshot().mouse_position.y));
        fields.add_field_function_get("ViewSizeX", |_, _| Ok(snapshot().viewport_size.x));
        fields.add_field_function_get("ViewSizeY", |_, _| Ok(snapshot().viewport_size.y));
        fields.add_field_function_get("TargetFilter", |lua, _| Ok(runtime_handle(lua)?.input.mouse_filter.lock().upgrade()));
        fields.add_field_function_set("TargetFilter", |lua, _, filter: Option<Instance>| {
            *runtime_handle(lua)?.input.mouse_filter.lock() = filter.map(|instance| instance.downgrade()).unwrap_or_default();
            Ok(())
        });
        fields.add_field_function_get("Icon", |lua, _| {
            let icon = input_service(lua)?.and_then(|service| service.with_state(|state: &crate::instance::classes::InputServiceState| state.mouse_icon.clone())).unwrap_or_default();
            if icon.is_empty() {
                return Ok(Value::Nil);
            }
            lua.create_userdata(super::asset_api::LuaAssetRef(icon)).map(Value::UserData)
        });
        fields.add_field_function_set("Icon", |lua, _, value: Value| {
            let reference = super::asset_api::asset_reference(&value)?;
            if let Some(path) = &reference
                && !crate::instance::AssetFilter::Image.accepts(path)
            {
                return Err(mlua::Error::runtime(format!("Mouse.Icon needs an image asset, but {path} is not one")));
            }
            let service = input_service(lua)?.ok_or_else(|| mlua::Error::runtime("Mouse.Icon needs UserInputService, which this game doesn't have"))?;
            service
                .set_property("MouseIcon", reference.map(crate::instance::Variant::String).unwrap_or(crate::instance::Variant::Nil))
                .map_err(|error| mlua::Error::runtime(error.to_string()))
        });
        for name in ["Button1Down", "Button1Up", "Button2Down", "Button2Up", "Move", "WheelForward", "WheelBackward"] {
            fields.add_field_function_get(name, move |lua, _| {
                let runtime = runtime_handle(lua)?;
                let signal = runtime.input.mouse_signal(name).cloned().ok_or_else(|| mlua::Error::runtime(format!("{name} is not a Mouse event")))?;
                Ok(LuaSignal(signal))
            });
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("Mouse"));
    }
}

fn camera_of(this: &Instance) -> mlua::Result<Camera> {
    Camera::cast(this).ok_or_else(|| mlua::Error::runtime(format!("{} is not a Camera", this.class_name())))
}

fn ray_through(this: &Instance, x: f32, y: f32, depth: Option<f32>) -> mlua::Result<Ray> {
    let camera = camera_of(this)?;
    let (cframe, field_of_view) = camera_view(Some(&camera));
    let viewport = snapshot().viewport_size;
    let (origin, direction) = viewport_ray(cframe, field_of_view, viewport, Vec2::new(x, y));
    Ok(Ray::new(Vector3::from_vec3(origin + direction * depth.unwrap_or(0.0)), Vector3::from_vec3(direction)))
}

fn project(this: &Instance, point: Vector3) -> mlua::Result<(Vector3, bool)> {
    let camera = camera_of(this)?;
    let (cframe, field_of_view) = camera_view(Some(&camera));
    let (screen, visible) = world_to_viewport(cframe, field_of_view, snapshot().viewport_size, point.to_vec3());
    Ok((Vector3::from_vec3(screen), visible))
}

fn target_bounds(this: &Instance, target: &Instance) -> mlua::Result<Option<(Vec2, Vec2, bool)>> {
    let camera = camera_of(this)?;
    let (cframe, field_of_view) = camera_view(Some(&camera));
    let boxes: Vec<(CFrame, Vec3)> = target
        .cast::<BasePart>()
        .into_iter()
        .chain(target.descendants().iter().filter_map(|instance| instance.cast::<BasePart>()))
        .map(|part| part.read(|state| (state.cframe, state.size.to_vec3())))
        .collect();
    Ok(screen_bounds(cframe, field_of_view, snapshot().viewport_size, &boxes))
}

pub fn camera_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let to_ray = |lua: &Lua| lua.create_function(|_, (this, x, y, depth): (Instance, f32, f32, Option<f32>)| ray_through(&this, x, y, depth));
    let to_screen = |lua: &Lua| lua.create_function(|_, (this, point): (Instance, Vector3)| project(&this, point));
    Ok(vec![
        ("ViewportPointToRay", to_ray(lua)?),
        ("ScreenPointToRay", to_ray(lua)?),
        ("WorldToViewportPoint", to_screen(lua)?),
        ("WorldToScreenPoint", to_screen(lua)?),
        (
            "GetScreenBounds",
            lua.create_function(|_, (this, target): (Instance, Instance)| {
                Ok(match target_bounds(&this, &target)? {
                    Some((min, max, visible)) => (Some(crate::datatypes::Rect::from_components(min.x, min.y, max.x, max.y)), visible),
                    None => (None, false),
                })
            })?,
        ),
        (
            "IsOnScreen",
            lua.create_function(|_, (this, target): (Instance, Instance)| Ok(target_bounds(&this, &target)?.is_some_and(|(_, _, visible)| visible)))?,
        ),
    ])
}

pub fn view_member(lua: &Lua, class: &str, key: &str) -> mlua::Result<Option<Value>> {
    match (class, key) {
        ("Camera", "ViewportSize") => Ok(Some(Value::UserData(lua.create_userdata(Vector2::from_vec2(snapshot().viewport_size))?))),
        ("GameUI", "ViewportSizeChanged" | "WindowFocused" | "WindowFocusReleased") => {
            let input = &runtime_handle(lua)?.input;
            let signal = match key {
                "WindowFocused" => input.focused.clone(),
                "WindowFocusReleased" => input.focus_released.clone(),
                _ => input.viewport_changed.clone(),
            };
            Ok(Some(Value::UserData(lua.create_userdata(LuaSignal(signal))?)))
        }
        _ => Ok(None),
    }
}

#[derive(Clone)]
pub struct LuaInputObject(pub InputObjectData);

impl UserData for LuaInputObject {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "InputObject");
        fields.add_field_method_get("UserInputType", |_, this| Ok(this.0.input_type.to_item()));
        fields.add_field_method_get("KeyCode", |_, this| Ok(this.0.key_code.to_item()));
        fields.add_field_method_get("UserInputState", |_, this| Ok(this.0.state.to_item()));
        fields.add_field_method_get("Position", |_, this| Ok(this.0.position));
        fields.add_field_method_get("Delta", |_, this| Ok(this.0.delta));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("IsModifierKeyDown", |_, _, modifier: Value| {
            let name = enum_name(&modifier)?;
            let keys = &snapshot().keys;
            Ok(match name.as_str() {
                "Shift" => keys.contains(&KeyCode::LeftShift) || keys.contains(&KeyCode::RightShift),
                "Ctrl" => keys.contains(&KeyCode::LeftControl) || keys.contains(&KeyCode::RightControl),
                "Alt" => keys.contains(&KeyCode::LeftAlt) || keys.contains(&KeyCode::RightAlt),
                "Meta" => keys.contains(&KeyCode::LeftMeta) || keys.contains(&KeyCode::RightMeta),
                _ => false,
            })
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("InputObject({})", this.0.input_type.to_item().name())));
    }
}

fn enum_name(value: &Value) -> mlua::Result<String> {
    match value {
        Value::String(text) => Ok(text.to_str()?.to_string()),
        Value::UserData(data) => Ok(data.borrow::<super::enum_api::LuaEnumItem>()?.0.name().to_string()),
        other => Err(mlua::Error::runtime(format!("expected an Enum item or its name, got {}", other.type_name()))),
    }
}

fn parse<T: ShadeEnum>(value: &Value) -> mlua::Result<T> {
    let name = enum_name(value)?;
    T::descriptor()
        .item_by_name(&name)
        .and_then(T::from_item)
        .ok_or_else(|| mlua::Error::runtime(format!("{name} is not a valid {}", T::descriptor().name)))
}

pub fn index_member(lua: &Lua, key: &str) -> mlua::Result<Option<Value>> {
    let runtime = runtime_handle(lua)?;
    match runtime.input.by_name(key) {
        Some(signal) => lua.create_userdata(LuaSignal(signal.clone())).map(|userdata| Some(Value::UserData(userdata))),
        None => Ok(None),
    }
}

pub fn dispatch(lua: &Lua, signals: &InputSignals, messages: Vec<InputMessage>) -> mlua::Result<()> {
    for message in messages {
        match message {
            InputMessage::Viewport(size) => {
                if signals.viewport_changed.has_bindings() {
                    let size = lua.create_userdata(Vector2::from_vec2(size))?;
                    signals.viewport_changed.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![Value::UserData(size)])));
                }
            }
            InputMessage::Input { phase, object, processed } => {
                if !processed
                    && let Some(mouse) = signals.mouse_event(phase, &object)
                    && mouse.has_bindings()
                {
                    mouse.fire_args(SignalArgs::Lua(MultiValue::new()));
                }
                let signal = match phase {
                    InputPhase::Began => &signals.began,
                    InputPhase::Changed => &signals.changed,
                    InputPhase::Ended => &signals.ended,
                };
                if !signal.has_bindings() {
                    continue;
                }
                let input = lua.create_userdata(LuaInputObject(object))?;
                signal.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![Value::UserData(input), Value::Boolean(processed)])));
            }
            InputMessage::GamepadConnected(kind) | InputMessage::GamepadDisconnected(kind) => {
                let signal = if matches!(message, InputMessage::GamepadConnected(_)) { &signals.gamepad_connected } else { &signals.gamepad_disconnected };
                signal.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![kind.to_item().into_lua(lua)?])));
            }
            InputMessage::Focus(focused) => {
                let signal = if focused { &signals.focused } else { &signals.focus_released };
                signal.fire_args(SignalArgs::Lua(MultiValue::new()));
            }
            InputMessage::Gui(event) => fire_gui(event),
            InputMessage::Detector(event) => fire_detector(event),
        }
    }
    Ok(())
}

fn builder(make: impl Fn(&Lua) -> mlua::Result<Vec<Value>> + Send + Sync + 'static) -> SignalArgs {
    SignalArgs::Builder(std::sync::Arc::new(move |lua| make(lua).map(MultiValue::from_vec)))
}

fn input_args(object: InputObjectData) -> SignalArgs {
    builder(move |lua| Ok(vec![Value::UserData(lua.create_userdata(LuaInputObject(object))?)]))
}

fn vector3_args(value: Vec3) -> SignalArgs {
    builder(move |lua| Ok(vec![Value::UserData(lua.create_userdata(Vector3::from_vec3(value))?)]))
}

pub fn fire_detector(event: crate::detector::DetectorEvent) {
    use crate::detector::DetectorEventKind;
    let Some(signals) = crate::detector::existing_signals(&event.detector) else {
        return;
    };
    let (signal, args) = match &event.kind {
        DetectorEventKind::HoverEnter => (&signals.hover_enter, SignalArgs::Variants(Vec::new())),
        DetectorEventKind::HoverLeave => (&signals.hover_leave, SignalArgs::Variants(Vec::new())),
        DetectorEventKind::InputBegan(object) => (&signals.input_began, input_args(*object)),
        DetectorEventKind::InputEnded(object) => (&signals.input_ended, input_args(*object)),
        DetectorEventKind::DragBegan(point) => (&signals.drag_began, vector3_args(*point)),
        DetectorEventKind::Dragged(drag) => (&signals.dragged, vector3_args(*drag)),
        DetectorEventKind::DragEnded(drag) => (&signals.drag_ended, vector3_args(*drag)),
    };
    if signal.has_bindings() {
        signal.fire_args(args);
    }
}

pub fn fire_gui(event: crate::gui::input::GuiEvent) {
    use crate::gui::input::GuiEventKind;
    let Some(signals) = crate::gui::input::existing_sink_signals(&event.sink) else {
        return;
    };
    let position = event.position;
    let point = SignalArgs::Variants(vec![crate::instance::Variant::Number(position.x as f64), crate::instance::Variant::Number(position.y as f64)]);
    let with_delta = |delta: Vec2| {
        SignalArgs::Variants(vec![
            crate::instance::Variant::Vector2(Vector2::from_vec2(delta)),
            crate::instance::Variant::Number(position.x as f64),
            crate::instance::Variant::Number(position.y as f64),
        ])
    };
    let none = SignalArgs::Variants(Vec::new());
    let (signal, args) = match &event.kind {
        GuiEventKind::Enter => (&signals.mouse_enter, point),
        GuiEventKind::Leave => (&signals.mouse_leave, point),
        GuiEventKind::Moved => (&signals.mouse_moved, point),
        GuiEventKind::Down(1) => (&signals.button1_down, point),
        GuiEventKind::Down(2) => (&signals.button2_down, point),
        GuiEventKind::Down(_) => (&signals.button3_down, point),
        GuiEventKind::Up(1) => (&signals.button1_up, point),
        GuiEventKind::Up(2) => (&signals.button2_up, point),
        GuiEventKind::Up(_) => (&signals.button3_up, point),
        GuiEventKind::Click(1) => (&signals.button1_click, none),
        GuiEventKind::Click(2) => (&signals.button2_click, none),
        GuiEventKind::Click(_) => return,
        GuiEventKind::Activated => (&signals.activated, none),
        GuiEventKind::Wheel(amount) if *amount >= 0.0 => (&signals.wheel_forward, point),
        GuiEventKind::Wheel(_) => (&signals.wheel_backward, point),
        GuiEventKind::Focused => (&signals.focused, none),
        GuiEventKind::FocusLost(escape) => (&signals.focus_lost, SignalArgs::Variants(vec![crate::instance::Variant::Bool(*escape)])),
        GuiEventKind::Key(object) => (&signals.key_input, input_args(*object)),
        GuiEventKind::Text(text) => (&signals.text_input, SignalArgs::Variants(vec![crate::instance::Variant::String(text.clone())])),
        GuiEventKind::DragBegan => (&signals.drag_began, point),
        GuiEventKind::Dragged(delta) => (&signals.dragged, with_delta(*delta)),
        GuiEventKind::DragEnded(delta) => (&signals.drag_ended, with_delta(*delta)),
    };
    if signal.has_bindings() {
        signal.fire_args(args);
    }
}

fn pressed_objects(input_type: UserInputType, codes: impl IntoIterator<Item = KeyCode>) -> Vec<LuaInputObject> {
    codes
        .into_iter()
        .map(|code| {
            LuaInputObject(InputObjectData {
                input_type,
                key_code: code,
                state: UserInputState::Begin,
                position: Vector3::ZERO,
                delta: Vector3::ZERO,
            })
        })
        .collect()
}

fn gamepad_slot(value: &Value) -> mlua::Result<u8> {
    parse::<UserInputType>(value)?
        .gamepad_index()
        .ok_or_else(|| mlua::Error::runtime("expected a Gamepad UserInputType such as Enum.UserInputType.Gamepad1"))
}

pub fn input_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("IsKeyDown", lua.create_function(|_, (_, key): (Instance, Value)| Ok(snapshot().keys.contains(&parse::<KeyCode>(&key)?)))?),
        (
            "IsMouseButtonPressed",
            lua.create_function(|_, (_, button): (Instance, Value)| Ok(snapshot().mouse_buttons.contains(&parse::<UserInputType>(&button)?)))?,
        ),
        ("GetMouseLocation", lua.create_function(|_, _: Instance| Ok(Vector2::from_vec2(snapshot().mouse_position)))?),
        (
            "ShowMouse",
            lua.create_function(|_, this: Instance| {
                this.set_property("MouseIconEnabled", crate::instance::Variant::Bool(true)).map_err(|error| mlua::Error::runtime(error.to_string()))
            })?,
        ),
        (
            "HideMouse",
            lua.create_function(|_, this: Instance| {
                this.set_property("MouseIconEnabled", crate::instance::Variant::Bool(false)).map_err(|error| mlua::Error::runtime(error.to_string()))
            })?,
        ),
        (
            "CenterMouse",
            lua.create_function(|_, _: Instance| {
                crate::input::request_center_mouse();
                Ok(())
            })?,
        ),
        ("GetMouseDelta", lua.create_function(|_, _: Instance| Ok(Vector2::from_vec2(snapshot().mouse_delta)))?),
        ("GetKeysPressed", lua.create_function(|_, _: Instance| Ok(pressed_objects(UserInputType::Keyboard, snapshot().keys.iter().copied())))?),
        (
            "GetMouseButtonsPressed",
            lua.create_function(|_, _: Instance| {
                Ok(snapshot()
                    .mouse_buttons
                    .iter()
                    .map(|kind| {
                        LuaInputObject(InputObjectData {
                            input_type: *kind,
                            key_code: KeyCode::Unknown,
                            state: UserInputState::Begin,
                            position: Vector3::ZERO,
                            delta: Vector3::ZERO,
                        })
                    })
                    .collect::<Vec<_>>())
            })?,
        ),
        (
            "GetConnectedGamepads",
            lua.create_function(|_, _: Instance| {
                Ok(snapshot().gamepads.keys().filter_map(|slot| UserInputType::gamepad(*slot)).map(ShadeEnum::to_item).collect::<Vec<_>>())
            })?,
        ),
        (
            "GetGamepadConnected",
            lua.create_function(|_, (_, gamepad): (Instance, Value)| Ok(snapshot().gamepads.contains_key(&gamepad_slot(&gamepad)?)))?,
        ),
        (
            "IsGamepadButtonDown",
            lua.create_function(|_, (_, gamepad, button): (Instance, Value, Value)| {
                let slot = gamepad_slot(&gamepad)?;
                let code = parse::<KeyCode>(&button)?;
                Ok(snapshot().gamepads.get(&slot).is_some_and(|state| state.buttons.contains(&code)))
            })?,
        ),
        (
            "GetGamepadState",
            lua.create_function(|_, (_, gamepad): (Instance, Value)| {
                let kind = parse::<UserInputType>(&gamepad)?;
                let slot = gamepad_slot(&gamepad)?;
                let snapshot = snapshot();
                let Some(state) = snapshot.gamepads.get(&slot) else {
                    return Ok(Vec::new());
                };
                let mut objects = pressed_objects(kind, state.buttons.iter().copied());
                for (code, stick) in [(KeyCode::Thumbstick1, state.thumbstick1), (KeyCode::Thumbstick2, state.thumbstick2)] {
                    objects.push(LuaInputObject(InputObjectData {
                        input_type: kind,
                        key_code: code,
                        state: UserInputState::Change,
                        position: Vector3::new(stick.x, stick.y, 0.0),
                        delta: Vector3::ZERO,
                    }));
                }
                for (code, value) in [(KeyCode::ButtonL2, state.left_trigger), (KeyCode::ButtonR2, state.right_trigger)] {
                    objects.push(LuaInputObject(InputObjectData {
                        input_type: kind,
                        key_code: code,
                        state: UserInputState::Change,
                        position: Vector3::new(0.0, 0.0, value),
                        delta: Vector3::ZERO,
                    }));
                }
                Ok(objects)
            })?,
        ),
        ("GetLastInputType", lua.create_function(|_, _: Instance| Ok(snapshot().last_input.to_item()))?),
        ("GetMouse", lua.create_function(|_, _: Instance| Ok(LuaMouse))?),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 60, r#"
declare extern type InputObject with
	UserInputType: EnumUserInputType
	KeyCode: EnumKeyCode
	UserInputState: EnumUserInputState
	Position: Vector3
	Delta: Vector3
	function IsModifierKeyDown(self, modifier: "Shift" | "Ctrl" | "Alt" | "Meta"): boolean
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 61, r#"
declare extern type Mouse with
	Hit: CFrame
	Origin: CFrame
	Target: BasePart?
	TargetSurface: EnumNormalId
	TargetFilter: Instance?
	Icon: AssetRef?
	UnitRay: Ray
	X: number
	Y: number
	ViewSizeX: number
	ViewSizeY: number
	Button1Down: GameBindableInput<()>
	Button1Up: GameBindableInput<()>
	Button2Down: GameBindableInput<()>
	Button2Up: GameBindableInput<()>
	Move: GameBindableInput<()>
	WheelForward: GameBindableInput<()>
	WheelBackward: GameBindableInput<()>
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Camera"), 0, r#"
ViewportSize: Vector2
function ViewportPointToRay(self, x: number, y: number, depth: number?): Ray
function ScreenPointToRay(self, x: number, y: number, depth: number?): Ray
function WorldToViewportPoint(self, point: Vector3): (Vector3, boolean)
function WorldToScreenPoint(self, point: Vector3): (Vector3, boolean)
function GetScreenBounds(self, target: Instance): (Rect?, boolean)
function IsOnScreen(self, target: Instance): boolean
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("UserInputService"), 0, r#"
function GetMouse(self): Mouse
function ShowMouse(self): ()
function HideMouse(self): ()
function CenterMouse(self): ()
InputBegan: GameBindableInput<InputObject, boolean>
InputChanged: GameBindableInput<InputObject, boolean>
InputEnded: GameBindableInput<InputObject, boolean>
GamepadConnected: GameBindableInput<EnumUserInputType>
GamepadDisconnected: GameBindableInput<EnumUserInputType>
function IsKeyDown(self, keyCode: EnumKeyCode): boolean
function IsMouseButtonPressed(self, button: EnumUserInputType): boolean
function GetMouseLocation(self): Vector2
function GetMouseDelta(self): Vector2
function GetKeysPressed(self): { InputObject }
function GetMouseButtonsPressed(self): { InputObject }
function GetConnectedGamepads(self): { EnumUserInputType }
function GetGamepadConnected(self, gamepad: EnumUserInputType): boolean
function IsGamepadButtonDown(self, gamepad: EnumUserInputType, button: EnumKeyCode): boolean
function GetGamepadState(self, gamepad: EnumUserInputType): { InputObject }
function GetLastInputType(self): EnumUserInputType
"#);
