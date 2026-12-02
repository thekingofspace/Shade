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

pub static TEST_RADAR_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "TestRadarService",
    superclass: Some(&shade_core::instance::classes::SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").scope(shade_core::instance::ServiceScope::Both),
    properties: &[],
    new_state: shade_core::instance::classes::no_state_box,
};

struct RadarExtension;

impl ShadeExtension for RadarExtension {
    fn name(&self) -> &'static str {
        "test_radar"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&TEST_RADAR_SERVICE]
    }

    fn icons(&self) -> Vec<(&'static str, &'static str)> {
        vec![("TestRadarService", concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/logo.svg"))]
    }
}

#[test]
fn extensions_add_services_icons_and_shade_script() {
    register_extension(Arc::new(RadarExtension)).unwrap();
    let icons = shade_core::extension::class_icons();
    let (_, path) = icons.iter().find(|(class, _)| *class == "TestRadarService").expect("the icon is declared");
    assert!(std::path::Path::new(path).is_file());
    let root = std::env::temp_dir().join(format!("shade-extension-script-{}", uuid::Uuid::new_v4()));
    let classes = root.join("extensions/radar/classes");
    std::fs::create_dir_all(classes.join("Blip")).unwrap();
    std::fs::write(classes.join("Blip.class"), "class Blip\nproperty Range: number = 5\nmethod Locate(): string\n").unwrap();
    std::fs::write(classes.join("Blip/unit.luau"), "function class.Locate(self)\n\treturn `{game:GetService(\"TestRadarService\").ClassName} {self.Range}`\nend\n").unwrap();
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let blip = shade_core::custom::find("Blip").unwrap();
    assert_eq!(blip.class_path, "extensions/radar/classes/Blip.class");
    assert_eq!(blip.unit_path, "extensions/radar/classes/Blip/unit.luau");
    let game = shade_core::instance::DataModel::new(None);
    assert!(shade_core::instance::game::get_service(game.instance(), "TestRadarService").is_some());
    let output = shade_core::output::OutputSink::new();
    let runtime = shade_core::scripting::ScriptRuntime::new(
        game.instance().clone(),
        shade_core::scripting::RuntimeConfig::new(root.clone(), output.clone(), shade_core::scene::SceneDirector::default()),
    )
    .unwrap();
    runtime.execute("Test", "print(Instance.new(\"Blip\"):Locate())").unwrap();
    for _ in 0..50 {
        runtime.step();
    }
    let printed: Vec<String> = output.snapshot().into_iter().map(|entry| entry.message).collect();
    assert_eq!(printed, ["TestRadarService 5"]);
    let types = shade_core::typedefs::generate();
    assert!(types.contains("declare extern type Blip extends BaseInstance with") && types.contains("\tTestRadarService: TestRadarService,"));
    let _ = std::fs::remove_dir_all(&root);
}
