use std::sync::Arc;

use shade_core::datatypes::Vector3;
use shade_core::extension::{HostInfo, HostKind, ShadeExtension, register_extension};
use shade_core::instance::classes::BASE_INSTANCE;
use shade_core::instance::{ClassDescriptor, ClassHandle, ClassMeta, Instance, Variant, class_registry};

#[derive(Clone, Debug, PartialEq)]
pub struct BeaconState {
    pub range: f32,
    pub enabled: bool,
    pub label: String,
    pub offset: Vector3,
}

impl Default for BeaconState {
    fn default() -> Self {
        Self { range: 20.0, enabled: true, label: String::from("Beacon"), offset: Vector3::new(0.0, 2.0, 0.0) }
    }
}

shade_core::tracked_fields!(BeaconState {
    range => "Range",
    enabled => "Enabled",
    label => "Label",
    offset => "Offset",
});

pub static BEACON: ClassDescriptor = ClassDescriptor {
    name: "TestBeacon",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").creatable("Extensions"),
    properties: &[
        shade_core::number_property!(BeaconState, "Range", "Beacon", range, 0.0, 100.0),
        shade_core::bool_property!(BeaconState, "Enabled", "Beacon", enabled),
        shade_core::text_property!(BeaconState, "Label", "Beacon", label),
        shade_core::vector3_property!(BeaconState, "Offset", "Beacon", offset),
    ],
    new_state: || Box::new(BeaconState::default()),
};

shade_core::state_handle!(TestBeacon: Instance => BEACON, BeaconState, creatable);

struct BeaconExtension;

impl ShadeExtension for BeaconExtension {
    fn name(&self) -> &'static str {
        "test_beacon"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&BEACON]
    }
}

pub static TEST_MICROPHONE: ClassDescriptor = ClassDescriptor {
    name: "TestMicrophone",
    superclass: Some(&shade_core::instance::sound::SOUND),
    is_abstract: false,
    meta: ClassMeta::new("*").creatable("Extensions"),
    properties: &[],
    new_state: || Box::new(shade_core::instance::sound::SoundState::default()),
};

struct MicrophoneExtension;

impl ShadeExtension for MicrophoneExtension {
    fn name(&self) -> &'static str {
        "test_microphone"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&TEST_MICROPHONE]
    }
}

#[test]
fn extension_sound_classes_are_sound_sources_fed_by_streams() {
    register_extension(Arc::new(MicrophoneExtension)).unwrap();
    let microphone = Instance::new_of(&TEST_MICROPHONE);
    assert!(microphone.is_a("Sound"));
    assert!(shade_core::sound::is_source(&microphone));
    assert_eq!(microphone.get_property("Volume").unwrap(), Variant::Number(0.5));
    let stream = shade_core::sound::AudioStream::new(16_000);
    stream.bind(&microphone);
    assert!(shade_core::sound::bound_stream(&microphone).is_some());
    shade_core::sound::bind_stream(&microphone, None);
    assert!(shade_core::sound::bound_stream(&microphone).is_none());
}

#[test]
fn extension_crates_can_define_stateful_classes() {
    assert_eq!(register_extension(Arc::new(BeaconExtension)), Ok(true));
    assert_eq!(register_extension(Arc::new(BeaconExtension)), Ok(false));
    assert!(class_registry().get("TestBeacon").is_some());
    let beacon = TestBeacon::new();
    assert_eq!(beacon.instance().get_property("Range").unwrap(), Variant::Number(20.0));
    beacon.instance().set_property("Range", Variant::Number(250.0)).unwrap();
    assert_eq!(beacon.read(|state| state.range), 100.0);
    beacon.update(|state| state.label = String::from("North"));
    assert_eq!(beacon.instance().get_property("Label").unwrap(), Variant::String(String::from("North")));
    let host = HostInfo::new(HostKind::Server);
    assert!(host.runs_server() && !host.runs_client());
}
