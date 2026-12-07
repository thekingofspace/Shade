use std::sync::{Arc, LazyLock};

use bevy::math::Vec3;
use bevy::prelude::{Res, ResMut};
use parking_lot::Mutex;

use crate::datatypes::Vector3;
use crate::enums::UserInputType;
use crate::input::{InputCapture, InputMessage, InputObjectData, InputPhase, InputQueue, viewport_ray};
use crate::instance::Instance;
use crate::instance::detector::InputSinkDetectorState;
use crate::raycast::{RayFilter, raycast};
use crate::render::ActiveGame;
use crate::signal::GameBindableInput;

const RANGE: f32 = 5000.0;

#[derive(Clone, Debug)]
pub enum DetectorEventKind {
    HoverEnter,
    HoverLeave,
    InputBegan(InputObjectData),
    InputEnded(InputObjectData),
    DragBegan(Vec3),
    Dragged(Vec3),
    DragEnded(Vec3),
}

#[derive(Clone, Debug)]
pub struct DetectorEvent {
    pub detector: Instance,
    pub kind: DetectorEventKind,
}

pub struct DetectorSignals {
    pub input_began: GameBindableInput,
    pub input_ended: GameBindableInput,
    pub hover_enter: GameBindableInput,
    pub hover_leave: GameBindableInput,
    pub drag_began: GameBindableInput,
    pub dragged: GameBindableInput,
    pub drag_ended: GameBindableInput,
}

impl Default for DetectorSignals {
    fn default() -> Self {
        Self {
            input_began: GameBindableInput::new("InputBegan"),
            input_ended: GameBindableInput::new("InputEnded"),
            hover_enter: GameBindableInput::new("MouseHoverEnter"),
            hover_leave: GameBindableInput::new("MouseHoverLeave"),
            drag_began: GameBindableInput::new("DragBegan"),
            dragged: GameBindableInput::new("Dragged"),
            drag_ended: GameBindableInput::new("DragEnded"),
        }
    }
}

impl DetectorSignals {
    pub fn by_name(&self, name: &str) -> Option<GameBindableInput> {
        Some(
            match name {
                "InputBegan" => &self.input_began,
                "InputEnded" => &self.input_ended,
                "MouseHoverEnter" => &self.hover_enter,
                "MouseHoverLeave" => &self.hover_leave,
                "DragBegan" => &self.drag_began,
                "Dragged" => &self.dragged,
                "DragEnded" => &self.drag_ended,
                _ => return None,
            }
            .clone(),
        )
    }

    fn disconnect_all(&self) {
        for signal in [&self.input_began, &self.input_ended, &self.hover_enter, &self.hover_leave, &self.drag_began, &self.dragged, &self.drag_ended] {
            signal.disconnect_all();
        }
    }
}

#[derive(Default)]
struct DetectorSlot(Arc<DetectorSignals>);

pub fn signals(instance: &Instance) -> Arc<DetectorSignals> {
    instance.with_extra(|slot: &mut DetectorSlot| slot.0.clone())
}

pub fn existing_signals(instance: &Instance) -> Option<Arc<DetectorSignals>> {
    instance.existing_extra(|slot: &mut DetectorSlot| slot.0.clone())
}

pub fn signal(instance: &Instance, name: &str) -> Option<GameBindableInput> {
    if instance.class_name() != "InputSinkDetector" {
        return None;
    }
    signals(instance).by_name(name)
}

pub fn release(instance: &Instance) {
    if let Some(slot) = instance.take_extra::<DetectorSlot>() {
        slot.0.disconnect_all();
    }
}

struct Drag {
    detector: Instance,
    grab: Vec3,
    normal: Vec3,
    started: bool,
    vector: Vec3,
}

#[derive(Default)]
struct DetectorState {
    game: Option<Instance>,
    hovered: Option<Instance>,
    pressed: [Option<(Instance, bool)>; 3],
    drag: Option<Drag>,
    scanned: Option<std::time::Instant>,
    any: bool,
}

const DETECTOR_SCAN_SECONDS: f32 = 0.5;

static STATE: LazyLock<Mutex<DetectorState>> = LazyLock::new(|| Mutex::new(DetectorState::default()));

fn detector_settings(instance: &Instance) -> Option<InputSinkDetectorState> {
    instance.with_state(|state: &InputSinkDetectorState| state.clone()).filter(|state| state.enabled)
}

fn detector_for(part: &Instance) -> Option<Instance> {
    std::iter::once(part.clone())
        .chain(part.ancestors().take_while(|ancestor| !ancestor.is_service()))
        .find_map(|owner| owner.children().into_iter().find(|child| child.class_name() == "InputSinkDetector"))
}

fn set(instance: &Instance, update: impl FnOnce(&mut InputSinkDetectorState)) {
    instance.update_state(update);
}

fn button_index(kind: UserInputType) -> Option<usize> {
    match kind {
        UserInputType::MouseButton1 => Some(0),
        UserInputType::MouseButton2 => Some(1),
        UserInputType::MouseButton3 => Some(2),
        _ => None,
    }
}

fn plane_point(origin: Vec3, direction: Vec3, point: Vec3, normal: Vec3) -> Option<Vec3> {
    let denominator = direction.dot(normal);
    if denominator.abs() < 1e-6 {
        return None;
    }
    let distance = (point - origin).dot(normal) / denominator;
    (distance > 0.0).then(|| origin + direction * distance)
}

fn reset(state: &mut DetectorState) {
    if let Some(hovered) = state.hovered.take() {
        set(&hovered, |detector| detector.hovered = false);
    }
    if let Some(drag) = state.drag.take() {
        set(&drag.detector, |detector| detector.dragging = false);
    }
    state.pressed = Default::default();
    crate::cursor::set_detector_cursor(crate::enums::CursorType::Default);
}

fn hover_cursor(state: &DetectorState) -> crate::enums::CursorType {
    state
        .drag
        .as_ref()
        .filter(|drag| drag.started)
        .map(|drag| &drag.detector)
        .or(state.hovered.as_ref())
        .and_then(detector_settings)
        .map(|settings| settings.hover_cursor)
        .unwrap_or_default()
}

pub fn process_detectors(game: Res<ActiveGame>, capture: Res<InputCapture>, mut queue: ResMut<InputQueue>) {
    let mut state = STATE.lock();
    if state.game != game.0 {
        reset(&mut state);
        state.game = game.0.clone();
        state.scanned = None;
    }
    let (Some(root), Some(camera)) = (game.0.clone(), game.current_camera()) else {
        return;
    };
    if !capture.enabled {
        if state.hovered.is_some() || state.drag.is_some() {
            reset(&mut state);
        }
        return;
    }
    if state.scanned.is_none_or(|scanned| scanned.elapsed().as_secs_f32() >= DETECTOR_SCAN_SECONDS) {
        state.scanned = Some(std::time::Instant::now());
        state.any = root.find_first_child_of_class("Workspace").is_some_and(|workspace| !workspace.cached_class_matching("detectors", &["InputSinkDetector"], |instance| instance.class_name() == "InputSinkDetector").is_empty());
    }
    if !state.any && state.hovered.is_none() && state.drag.is_none() && state.pressed.iter().all(Option::is_none) {
        return;
    }
    let (cframe, field_of_view) = camera.read(|camera| (camera.cframe, camera.field_of_view));
    let (position, viewport) = {
        let snapshot = crate::input::snapshot();
        (snapshot.mouse_position, snapshot.viewport_size)
    };
    let (origin, direction) = viewport_ray(cframe, field_of_view, viewport, position);
    let blocked = crate::gui::input::pointer_blocked();
    let mut hit_position = Vec3::ZERO;
    let hovered = if blocked {
        None
    } else {
        raycast(&root, Vector3::from_vec3(origin), Vector3::from_vec3(direction * RANGE), &RayFilter::default()).and_then(|hit| {
            let detector = detector_for(crate::instance::ClassHandle::instance(&hit.part))?;
            let settings = detector_settings(&detector)?;
            hit_position = hit.position.to_vec3();
            (hit.distance <= settings.max_activation_distance).then_some(detector)
        })
    };
    let mut events = Vec::new();
    if state.hovered != hovered {
        if let Some(previous) = state.hovered.take() {
            set(&previous, |detector| detector.hovered = false);
            events.push(DetectorEvent { detector: previous, kind: DetectorEventKind::HoverLeave });
        }
        if let Some(detector) = &hovered {
            set(detector, |state| state.hovered = true);
            events.push(DetectorEvent { detector: detector.clone(), kind: DetectorEventKind::HoverEnter });
        }
        state.hovered = hovered.clone();
    }
    let messages = std::mem::take(&mut queue.0);
    let mut kept = Vec::with_capacity(messages.len());
    for message in messages {
        let InputMessage::Input { phase, object, processed: false } = &message else {
            kept.push(message);
            continue;
        };
        let (phase, object) = (*phase, *object);
        if object.input_type == UserInputType::MouseMovement {
            if let Some(drag) = &mut state.drag
                && let Some(point) = plane_point(origin, direction, drag.grab, drag.normal)
            {
                if !drag.started {
                    drag.started = true;
                    set(&drag.detector, |detector| detector.dragging = true);
                    events.push(DetectorEvent { detector: drag.detector.clone(), kind: DetectorEventKind::DragBegan(drag.grab) });
                }
                drag.vector = point - drag.grab;
                events.push(DetectorEvent { detector: drag.detector.clone(), kind: DetectorEventKind::Dragged(drag.vector) });
            }
            kept.push(message);
            continue;
        }
        let Some(index) = button_index(object.input_type) else {
            kept.push(message);
            continue;
        };
        match phase {
            InputPhase::Began => match &hovered {
                Some(detector) => {
                    let sinks = detector_settings(detector).is_some_and(|settings| settings.sink_input);
                    events.push(DetectorEvent { detector: detector.clone(), kind: DetectorEventKind::InputBegan(object) });
                    state.pressed[index] = Some((detector.clone(), sinks));
                    if index == 0 {
                        state.drag = Some(Drag { detector: detector.clone(), grab: hit_position, normal: cframe.rotation * Vec3::Z, started: false, vector: Vec3::ZERO });
                    }
                    if !sinks {
                        kept.push(message);
                    }
                }
                None => kept.push(message),
            },
            InputPhase::Ended => {
                let pressed = state.pressed[index].take();
                if index == 0
                    && let Some(drag) = state.drag.take()
                    && drag.started
                {
                    set(&drag.detector, |detector| detector.dragging = false);
                    events.push(DetectorEvent { detector: drag.detector, kind: DetectorEventKind::DragEnded(drag.vector) });
                }
                match pressed {
                    Some((detector, sinks)) => {
                        events.push(DetectorEvent { detector, kind: DetectorEventKind::InputEnded(object) });
                        if !sinks {
                            kept.push(message);
                        }
                    }
                    None => kept.push(message),
                }
            }
            InputPhase::Changed => kept.push(message),
        }
    }
    crate::cursor::set_detector_cursor(hover_cursor(&state));
    kept.extend(events.into_iter().map(InputMessage::Detector));
    queue.0 = kept;
}

#[cfg(test)]
mod tests {
    use bevy::prelude::{App, Update};

    use super::*;
    use crate::enums::{KeyCode, UserInputState};
    use crate::instance::{ClassHandle, DataModel, Part};

    fn message(phase: InputPhase, kind: UserInputType) -> InputMessage {
        let state = match phase {
            InputPhase::Began => UserInputState::Begin,
            InputPhase::Ended => UserInputState::End,
            InputPhase::Changed => UserInputState::Change,
        };
        let object = InputObjectData { input_type: kind, key_code: KeyCode::Unknown, state, position: Vector3::ZERO, delta: Vector3::ZERO };
        InputMessage::Input { phase, object, processed: false }
    }

    #[test]
    fn detectors_receive_clicks_and_drags_and_sink_them() {
        let _serial = crate::gui::input::TEST_LOCK.lock();
        crate::gui::input::reset_for_tests();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let part = Part::new();
        part.set_size(Vector3::new(4.0, 4.0, 4.0));
        part.set_anchored(true);
        part.set_parent(Some(workspace.instance())).unwrap();
        let detector = Instance::new("InputSinkDetector").unwrap();
        detector.set_parent(Some(part.instance())).unwrap();
        crate::input::update_snapshot(|snapshot| {
            snapshot.viewport_size = Vec3::new(1280.0, 720.0, 0.0).truncate();
            snapshot.mouse_position = Vec3::new(640.0, 360.0, 0.0).truncate();
        });
        let mut app = App::new();
        app.insert_resource(ActiveGame(Some(game.instance().clone())))
            .insert_resource(InputCapture::default())
            .init_resource::<InputQueue>()
            .add_systems(Update, process_detectors);
        app.world_mut().resource_mut::<InputQueue>().0 = vec![message(InputPhase::Began, UserInputType::MouseButton1)];
        app.update();
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec3::new(700.0, 360.0, 0.0).truncate());
        let first = std::mem::take(&mut app.world_mut().resource_mut::<InputQueue>().0);
        app.world_mut().resource_mut::<InputQueue>().0 =
            vec![message(InputPhase::Changed, UserInputType::MouseMovement), message(InputPhase::Ended, UserInputType::MouseButton1)];
        app.update();
        let second = std::mem::take(&mut app.world_mut().resource_mut::<InputQueue>().0);
        let names = |messages: &[InputMessage]| -> Vec<String> {
            messages
                .iter()
                .map(|message| match message {
                    InputMessage::Detector(event) => format!("{:?}", event.kind).split('(').next().unwrap_or_default().to_string(),
                    InputMessage::Input { object, .. } => format!("input:{:?}", object.input_type),
                    _ => String::from("other"),
                })
                .collect()
        };
        assert_eq!(names(&first), vec!["HoverEnter", "InputBegan"]);
        let second = names(&second);
        for expected in ["DragBegan", "Dragged", "DragEnded", "InputEnded"] {
            assert!(second.iter().any(|name| name == expected), "{expected} missing from {second:?}");
        }
        assert!(!second.iter().any(|name| name == "input:MouseButton1"), "{second:?}");
        assert_eq!(detector.get_property("Hovered").unwrap(), crate::instance::Variant::Bool(true));
    }
}
