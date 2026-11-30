use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{bool_property, number_property, readonly_property, state_handle, tracked_fields};
use super::{ClassDescriptor, Instance, Variant};

#[derive(Clone, Debug, PartialEq)]
pub struct InputSinkDetectorState {
    pub enabled: bool,
    pub max_activation_distance: f32,
    pub sink_input: bool,
    pub hovered: bool,
    pub dragging: bool,
}

impl Default for InputSinkDetectorState {
    fn default() -> Self {
        Self { enabled: true, max_activation_distance: 32.0, sink_input: true, hovered: false, dragging: false }
    }
}

tracked_fields!(InputSinkDetectorState {
    enabled => "Enabled",
    max_activation_distance => "MaxActivationDistance",
    sink_input => "SinkInput",
    hovered => "Hovered",
    dragging => "Dragging",
});

pub static INPUT_SINK_DETECTOR: ClassDescriptor = ClassDescriptor {
    name: "InputSinkDetector",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🖱").creatable("Interaction").parents(&["BasePart", "Model"]),
    properties: &[
        bool_property!(InputSinkDetectorState, "Enabled", "Behavior", enabled),
        number_property!(InputSinkDetectorState, "MaxActivationDistance", "Behavior", max_activation_distance, 0.0, 1.0e6),
        bool_property!(InputSinkDetectorState, "SinkInput", "Behavior", sink_input),
        readonly_property!(InputSinkDetectorState, "Hovered", "State", Bool, |state| Variant::Bool(state.hovered)),
        readonly_property!(InputSinkDetectorState, "Dragging", "State", Bool, |state| Variant::Bool(state.dragging)),
    ],
    new_state: || Box::new(InputSinkDetectorState::default()),
};

state_handle!(InputSinkDetector: Instance => INPUT_SINK_DETECTOR, InputSinkDetectorState, creatable);

pub static DETECTOR_CLASSES: [&ClassDescriptor; 1] = [&INPUT_SINK_DETECTOR];
