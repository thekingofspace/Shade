use std::collections::HashMap;

use uuid::Uuid;

use super::class::ClassMeta;
use super::classes::{BASE_INSTANCE, read, write};
use super::props::{asset_property, bool_property, enum_property, number_property, state_handle};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant, WeakInstance};
use crate::enums::{SOUND_DAMPENING_MODE, SoundDampeningMode};

#[derive(Clone, Debug, PartialEq)]
pub struct SoundState {
    pub sound_id: String,
    pub volume: f32,
    pub playback_speed: f32,
    pub looped: bool,
    pub playing: bool,
    pub time_position: f32,
    pub time_length: f32,
    pub roll_off_min: f32,
    pub roll_off_max: f32,
}

impl Default for SoundState {
    fn default() -> Self {
        Self {
            sound_id: String::new(),
            volume: 0.5,
            playback_speed: 1.0,
            looped: false,
            playing: false,
            time_position: 0.0,
            time_length: 0.0,
            roll_off_min: 10.0,
            roll_off_max: 100.0,
        }
    }
}

impl crate::instance::TrackedState for SoundState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let checks = [
            ("SoundId", before.sound_id != after.sound_id),
            ("Volume", before.volume != after.volume),
            ("PlaybackSpeed", before.playback_speed != after.playback_speed),
            ("Looped", before.looped != after.looped),
            ("Playing", before.playing != after.playing),
            ("TimeLength", before.time_length != after.time_length),
            ("RollOffMinDistance", before.roll_off_min != after.roll_off_min),
            ("RollOffMaxDistance", before.roll_off_max != after.roll_off_max),
        ];
        checks.into_iter().filter(|(_, differs)| *differs).map(|(name, _)| name).collect()
    }
}

static SOURCE_PROPERTIES: [PropertyDescriptor; 9] = [
    asset_property!(SoundState, "SoundId", "Sound", sound_id, Audio),
    number_property!(SoundState, "Volume", "Sound", volume, 0.0, 10.0),
    number_property!(SoundState, "PlaybackSpeed", "Sound", playback_speed, 0.01, 20.0),
    bool_property!(SoundState, "Looped", "Sound", looped),
    bool_property!(SoundState, "Playing", "Sound", playing),
    PropertyDescriptor {
        name: "TimePosition",
        kind: PropertyKind::Number,
        category: "Sound",
        read_only: false,
        serialized: false,
        get: |instance| Variant::Number(read(instance, |state: &SoundState| state.time_position) as f64),
        set: Some(|instance, value| {
            let time = (value.number_value()? as f32).max(0.0);
            crate::sound::seek(instance, time);
            write(instance, |state: &mut SoundState| state.time_position = time)
        }),
    },
    PropertyDescriptor {
        name: "TimeLength",
        kind: PropertyKind::Number,
        category: "Sound",
        read_only: true,
        serialized: false,
        get: |instance| Variant::Number(read(instance, |state: &SoundState| state.time_length) as f64),
        set: None,
    },
    number_property!(SoundState, "RollOffMinDistance", "Emitter", roll_off_min, 0.0, 100000.0),
    number_property!(SoundState, "RollOffMaxDistance", "Emitter", roll_off_max, 0.0, 100000.0),
];

pub static SOUND: ClassDescriptor = ClassDescriptor {
    name: "Sound",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🔊").creatable("Sound"),
    properties: &SOURCE_PROPERTIES,
    new_state: || Box::new(SoundState::default()),
};

pub static SOUND_EMITTER: ClassDescriptor = ClassDescriptor {
    name: "SoundEmitter",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("📡").creatable("Sound"),
    properties: &SOURCE_PROPERTIES,
    new_state: || Box::new(SoundState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct WiredSoundState {
    pub graph: String,
    pub volume: f32,
    pub playing: bool,
    pub time_position: f32,
    pub roll_off_min: f32,
    pub roll_off_max: f32,
}

impl Default for WiredSoundState {
    fn default() -> Self {
        Self { graph: String::new(), volume: 0.5, playing: false, time_position: 0.0, roll_off_min: 10.0, roll_off_max: 100.0 }
    }
}

super::props::tracked_fields!(WiredSoundState {
    graph => "Graph",
    volume => "Volume",
    playing => "Playing",
    roll_off_min => "RollOffMinDistance",
    roll_off_max => "RollOffMaxDistance",
});

pub static WIRED_SOUND: ClassDescriptor = ClassDescriptor {
    name: "WiredSound",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎛").creatable("Sound"),
    properties: &[
        asset_property!(WiredSoundState, "Graph", "Sound", graph, SoundGraph),
        number_property!(WiredSoundState, "Volume", "Sound", volume, 0.0, 10.0),
        bool_property!(WiredSoundState, "Playing", "Sound", playing),
        PropertyDescriptor {
            name: "TimePosition",
            kind: PropertyKind::Number,
            category: "Sound",
            read_only: true,
            serialized: false,
            get: |instance| Variant::Number(read(instance, |state: &WiredSoundState| state.time_position) as f64),
            set: None,
        },
        number_property!(WiredSoundState, "RollOffMinDistance", "Emitter", roll_off_min, 0.0, 100000.0),
        number_property!(WiredSoundState, "RollOffMaxDistance", "Emitter", roll_off_max, 0.0, 100000.0),
    ],
    new_state: || Box::new(WiredSoundState::default()),
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DampeningOverrides(HashMap<Uuid, (WeakInstance, f32)>);

impl DampeningOverrides {
    pub fn get(&self, instance: &Instance) -> Option<f32> {
        self.0.get(&instance.uuid()).filter(|(owner, _)| owner.upgrade().as_ref() == Some(instance)).map(|(_, amount)| *amount)
    }

    pub fn set(&mut self, instance: &Instance, amount: f32) {
        self.0.retain(|_, (owner, _)| owner.upgrade().is_some());
        self.0.insert(instance.uuid(), (instance.downgrade(), amount.clamp(0.0, 1.0)));
    }

    pub fn clear(&mut self, instance: &Instance) -> bool {
        self.get(instance).is_some() && self.0.remove(&instance.uuid()).is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundServiceState {
    pub dampening: SoundDampeningMode,
    pub play_when_unfocused: bool,
    pub occlusion: bool,
    pub occlusion_volume_reduction: f32,
    pub occlusion_muffling: f32,
    pub occlusion_cutoff: f32,
    pub occlusion_default_dampening: f32,
    pub occlusion_smoothing: f32,
    pub overrides: DampeningOverrides,
}

impl Default for SoundServiceState {
    fn default() -> Self {
        Self {
            dampening: SoundDampeningMode::default(),
            play_when_unfocused: true,
            occlusion: false,
            occlusion_volume_reduction: 0.7,
            occlusion_muffling: 1.0,
            occlusion_cutoff: 400.0,
            occlusion_default_dampening: 0.5,
            occlusion_smoothing: 0.25,
            overrides: DampeningOverrides::default(),
        }
    }
}

impl SoundServiceState {
    pub fn occlusion_settings(&self) -> Option<crate::sound::occlusion::OcclusionSettings> {
        self.occlusion.then_some(crate::sound::occlusion::OcclusionSettings {
            volume_reduction: self.occlusion_volume_reduction,
            muffling: self.occlusion_muffling,
            cutoff: self.occlusion_cutoff,
            default_dampening: self.occlusion_default_dampening,
            smoothing: self.occlusion_smoothing,
        })
    }
}

super::props::tracked_fields!(SoundServiceState {
    dampening => "SoundDampeningMode",
    play_when_unfocused => "PlayWhenUnfocused",
    occlusion => "SoundOcclusion",
    occlusion_volume_reduction => "OcclusionVolumeReduction",
    occlusion_muffling => "OcclusionMuffling",
    occlusion_cutoff => "OcclusionCutoff",
    occlusion_default_dampening => "OcclusionDefaultDampening",
    occlusion_smoothing => "OcclusionSmoothing",
});

pub const OCCLUSION_TUNING: [&str; 5] = ["OcclusionVolumeReduction", "OcclusionMuffling", "OcclusionCutoff", "OcclusionDefaultDampening", "OcclusionSmoothing"];

pub static SOUND_SERVICE_PROPERTIES: [PropertyDescriptor; 8] = [
    enum_property!(SoundServiceState, "SoundDampeningMode", "Sound", dampening, SoundDampeningMode, SOUND_DAMPENING_MODE),
    super::props::bool_property!(SoundServiceState, "PlayWhenUnfocused", "Sound", play_when_unfocused),
    bool_property!(SoundServiceState, "SoundOcclusion", "Occlusion", occlusion),
    number_property!(SoundServiceState, "OcclusionVolumeReduction", "Occlusion", occlusion_volume_reduction, 0.0, 1.0),
    number_property!(SoundServiceState, "OcclusionMuffling", "Occlusion", occlusion_muffling, 0.0, 1.0),
    number_property!(SoundServiceState, "OcclusionCutoff", "Occlusion", occlusion_cutoff, 50.0, 20000.0),
    number_property!(SoundServiceState, "OcclusionDefaultDampening", "Occlusion", occlusion_default_dampening, 0.0, 1.0),
    number_property!(SoundServiceState, "OcclusionSmoothing", "Occlusion", occlusion_smoothing, 0.0, 5.0),
];

#[derive(Clone, Debug, PartialEq)]
pub struct SoundBehaviourState {
    pub enabled: bool,
    pub dampening: f32,
    pub muffle: f32,
}

impl Default for SoundBehaviourState {
    fn default() -> Self {
        Self { enabled: true, dampening: 0.8, muffle: 0.8 }
    }
}

super::props::tracked_fields!(SoundBehaviourState { enabled => "Enabled", dampening => "Dampening", muffle => "Muffle" });

pub static SOUND_BEHAVIOUR: ClassDescriptor = ClassDescriptor {
    name: "SoundBehaviour",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧱").creatable("Sound").strict_parents(&["BasePart", "Material"]),
    properties: &[
        bool_property!(SoundBehaviourState, "Enabled", "Occlusion", enabled),
        number_property!(SoundBehaviourState, "Dampening", "Occlusion", dampening, 0.0, 1.0),
        number_property!(SoundBehaviourState, "Muffle", "Occlusion", muffle, 0.0, 1.0),
    ],
    new_state: || Box::new(SoundBehaviourState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct SoundOutputState {
    pub volume: f32,
    pub roll_off_min: f32,
    pub roll_off_max: f32,
}

impl Default for SoundOutputState {
    fn default() -> Self {
        Self { volume: 1.0, roll_off_min: 10.0, roll_off_max: 100.0 }
    }
}

super::props::tracked_fields!(SoundOutputState { volume => "Volume", roll_off_min => "RollOffMinDistance", roll_off_max => "RollOffMaxDistance" });

pub static SOUND_OUTPUT: ClassDescriptor = ClassDescriptor {
    name: "SoundOutput",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🔈").creatable("Sound"),
    properties: &[
        number_property!(SoundOutputState, "Volume", "Output", volume, 0.0, 10.0),
        number_property!(SoundOutputState, "RollOffMinDistance", "Output", roll_off_min, 0.0, 100000.0),
        number_property!(SoundOutputState, "RollOffMaxDistance", "Output", roll_off_max, 0.0, 100000.0),
    ],
    new_state: || Box::new(SoundOutputState::default()),
};

#[derive(Clone, Default)]
pub struct WireState {
    pub source: WeakInstance,
    pub target: WeakInstance,
}

impl PartialEq for WireState {
    fn eq(&self, other: &Self) -> bool {
        self.source.upgrade() == other.source.upgrade() && self.target.upgrade() == other.target.upgrade()
    }
}

impl crate::instance::TrackedState for WireState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.source.upgrade() != after.source.upgrade() {
            changed.push("SourceInstance");
        }
        if before.target.upgrade() != after.target.upgrade() {
            changed.push("TargetInstance");
        }
        changed
    }
}

impl WireState {
    pub fn ends(&self) -> Option<(Instance, Instance)> {
        let source = self.source.upgrade().filter(|instance| !instance.is_destroyed())?;
        let target = self.target.upgrade().filter(|instance| !instance.is_destroyed())?;
        Some((source, target))
    }
}

pub static WIRE: ClassDescriptor = ClassDescriptor {
    name: "Wire",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("〰").creatable("Sound"),
    properties: &[
        PropertyDescriptor {
            name: "SourceInstance",
            kind: PropertyKind::Instance("BaseInstance"),
            category: "Wire",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &WireState| state.source.upgrade())),
            set: Some(|instance, value| {
                let source = value.instance_value()?;
                write(instance, |state: &mut WireState| state.source = source.as_ref().map(Instance::downgrade).unwrap_or_default())
            }),
        },
        PropertyDescriptor {
            name: "TargetInstance",
            kind: PropertyKind::Instance("BaseInstance"),
            category: "Wire",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &WireState| state.target.upgrade())),
            set: Some(|instance, value| {
                let target = value.instance_value()?;
                write(instance, |state: &mut WireState| state.target = target.as_ref().map(Instance::downgrade).unwrap_or_default())
            }),
        },
    ],
    new_state: || Box::new(WireState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct ModifierState {
    pub enabled: bool,
    pub cutoff: f32,
    pub resonance: f32,
    pub low_gain: f32,
    pub mid_gain: f32,
    pub high_gain: f32,
    pub delay_time: f32,
    pub feedback: f32,
    pub mix: f32,
    pub room_size: f32,
    pub damping: f32,
    pub drive: f32,
    pub volume: f32,
    pub pitch: f32,
    pub rate: f32,
    pub depth: f32,
    pub pan: f32,
    pub threshold: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
}

impl Default for ModifierState {
    fn default() -> Self {
        Self {
            enabled: true,
            cutoff: 1000.0,
            resonance: 0.707,
            low_gain: 0.0,
            mid_gain: 0.0,
            high_gain: 0.0,
            delay_time: 0.3,
            feedback: 0.4,
            mix: 0.5,
            room_size: 0.6,
            damping: 0.5,
            drive: 4.0,
            volume: 1.0,
            pitch: 1.0,
            rate: 5.0,
            depth: 0.5,
            pan: 0.0,
            threshold: -18.0,
            ratio: 4.0,
            attack: 0.01,
            release: 0.2,
        }
    }
}

impl crate::instance::TrackedState for ModifierState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before == after { Vec::new() } else { vec!["Settings"] }
    }
}

pub static SOUND_MODIFIER: ClassDescriptor = ClassDescriptor {
    name: "SoundModifier",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("🎚"),
    properties: &[bool_property!(ModifierState, "Enabled", "Modifier", enabled)],
    new_state: || Box::new(ModifierState::default()),
};

macro_rules! modifier {
    ($static:ident, $name:literal, $icon:literal, [$($property:expr),* $(,)?], $state:expr) => {
        pub static $static: ClassDescriptor = ClassDescriptor {
            name: $name,
            superclass: Some(&SOUND_MODIFIER),
            is_abstract: false,
            meta: ClassMeta::new($icon).creatable("Sound"),
            properties: &[$($property),*],
            new_state: || Box::new($state),
        };
    };
}

modifier!(SOUND_EQUALIZER, "SoundEqualizer", "🎛", [
    number_property!(ModifierState, "LowGain", "Equalizer", low_gain, -80.0, 12.0),
    number_property!(ModifierState, "MidGain", "Equalizer", mid_gain, -80.0, 12.0),
    number_property!(ModifierState, "HighGain", "Equalizer", high_gain, -80.0, 12.0),
], ModifierState::default());

modifier!(SOUND_LOW_PASS, "SoundLowPass", "🔉", [
    number_property!(ModifierState, "Cutoff", "Filter", cutoff, 20.0, 20000.0),
    number_property!(ModifierState, "Resonance", "Filter", resonance, 0.1, 10.0),
], ModifierState { cutoff: 800.0, ..ModifierState::default() });

modifier!(SOUND_HIGH_PASS, "SoundHighPass", "🔈", [
    number_property!(ModifierState, "Cutoff", "Filter", cutoff, 20.0, 20000.0),
    number_property!(ModifierState, "Resonance", "Filter", resonance, 0.1, 10.0),
], ModifierState { cutoff: 400.0, ..ModifierState::default() });

modifier!(SOUND_ECHO, "SoundEcho", "🔁", [
    number_property!(ModifierState, "DelayTime", "Echo", delay_time, 0.01, 2.0),
    number_property!(ModifierState, "Feedback", "Echo", feedback, 0.0, 0.95),
    number_property!(ModifierState, "Mix", "Echo", mix, 0.0, 1.0),
], ModifierState::default());

modifier!(SOUND_REVERB, "SoundReverb", "🏛", [
    number_property!(ModifierState, "RoomSize", "Reverb", room_size, 0.0, 1.0),
    number_property!(ModifierState, "Damping", "Reverb", damping, 0.0, 1.0),
    number_property!(ModifierState, "Mix", "Reverb", mix, 0.0, 1.0),
], ModifierState { mix: 0.35, ..ModifierState::default() });

modifier!(SOUND_DISTORTION, "SoundDistortion", "⚡", [
    number_property!(ModifierState, "Drive", "Distortion", drive, 1.0, 50.0),
    number_property!(ModifierState, "Mix", "Distortion", mix, 0.0, 1.0),
], ModifierState { mix: 1.0, ..ModifierState::default() });

modifier!(SOUND_GAIN, "SoundGain", "📶", [
    number_property!(ModifierState, "Volume", "Gain", volume, 0.0, 10.0),
], ModifierState::default());

modifier!(SOUND_PITCH, "SoundPitch", "🎵", [
    number_property!(ModifierState, "Pitch", "Pitch", pitch, 0.25, 4.0),
], ModifierState::default());

modifier!(SOUND_TREMOLO, "SoundTremolo", "〽", [
    number_property!(ModifierState, "Rate", "Tremolo", rate, 0.1, 30.0),
    number_property!(ModifierState, "Depth", "Tremolo", depth, 0.0, 1.0),
], ModifierState::default());

modifier!(SOUND_CHORUS, "SoundChorus", "🎶", [
    number_property!(ModifierState, "Rate", "Chorus", rate, 0.05, 10.0),
    number_property!(ModifierState, "Depth", "Chorus", depth, 0.0, 1.0),
    number_property!(ModifierState, "Mix", "Chorus", mix, 0.0, 1.0),
], ModifierState { rate: 0.8, ..ModifierState::default() });

modifier!(SOUND_PAN, "SoundPan", "↔", [
    number_property!(ModifierState, "Pan", "Pan", pan, -1.0, 1.0),
], ModifierState::default());

modifier!(SOUND_COMPRESSOR, "SoundCompressor", "🗜", [
    number_property!(ModifierState, "Threshold", "Compressor", threshold, -60.0, 0.0),
    number_property!(ModifierState, "Ratio", "Compressor", ratio, 1.0, 20.0),
    number_property!(ModifierState, "Attack", "Compressor", attack, 0.001, 1.0),
    number_property!(ModifierState, "Release", "Compressor", release, 0.01, 2.0),
], ModifierState::default());

state_handle!(Sound: Instance => SOUND, SoundState, creatable);
state_handle!(SoundEmitter: Instance => SOUND_EMITTER, SoundState, creatable);
state_handle!(SoundOutput: Instance => SOUND_OUTPUT, SoundOutputState, creatable);
state_handle!(WiredSound: Instance => WIRED_SOUND, WiredSoundState, creatable);
state_handle!(Wire: Instance => WIRE, WireState, creatable);
state_handle!(SoundBehaviour: Instance => SOUND_BEHAVIOUR, SoundBehaviourState, creatable);

pub static SOUND_CLASSES: [&ClassDescriptor; 19] = [
    &SOUND,
    &SOUND_EMITTER,
    &WIRED_SOUND,
    &SOUND_OUTPUT,
    &WIRE,
    &SOUND_BEHAVIOUR,
    &SOUND_MODIFIER,
    &SOUND_EQUALIZER,
    &SOUND_LOW_PASS,
    &SOUND_HIGH_PASS,
    &SOUND_ECHO,
    &SOUND_REVERB,
    &SOUND_DISTORTION,
    &SOUND_GAIN,
    &SOUND_PITCH,
    &SOUND_TREMOLO,
    &SOUND_CHORUS,
    &SOUND_PAN,
    &SOUND_COMPRESSOR,
];
