#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortKind {
    Audio,
    Control,
    Trigger,
}

#[derive(Clone, Copy, Debug)]
pub struct InputSpec {
    pub name: &'static str,
    pub kind: PortKind,
    pub default: f32,
    pub min: f32,
    pub max: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct OutputSpec {
    pub name: &'static str,
    pub kind: PortKind,
}

#[derive(Clone, Copy, Debug)]
pub enum FieldKind {
    Text(&'static str),
    Audio,
    Choice(&'static [&'static str]),
    Toggle(bool),
    Steps(&'static [f32]),
}

#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    pub name: &'static str,
    pub kind: FieldKind,
}

#[derive(Debug)]
pub struct NodeSpec {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub inputs: &'static [InputSpec],
    pub outputs: &'static [OutputSpec],
    pub fields: &'static [FieldSpec],
    pub sink: bool,
}

impl NodeSpec {
    pub fn input_index(&self, name: &str) -> Option<usize> {
        self.inputs.iter().position(|port| port.name == name)
    }

    pub fn output_index(&self, name: &str) -> Option<usize> {
        self.outputs.iter().position(|port| port.name == name)
    }
}

const fn audio(name: &'static str) -> InputSpec {
    InputSpec { name, kind: PortKind::Audio, default: 0.0, min: -1.0, max: 1.0 }
}

const fn control(name: &'static str, default: f32, min: f32, max: f32) -> InputSpec {
    InputSpec { name, kind: PortKind::Control, default, min, max }
}

const fn trigger(name: &'static str, default: f32) -> InputSpec {
    InputSpec { name, kind: PortKind::Trigger, default, min: 0.0, max: 1.0 }
}

const fn out_audio(name: &'static str) -> OutputSpec {
    OutputSpec { name, kind: PortKind::Audio }
}

const fn out_control(name: &'static str) -> OutputSpec {
    OutputSpec { name, kind: PortKind::Control }
}

const fn out_trigger(name: &'static str) -> OutputSpec {
    OutputSpec { name, kind: PortKind::Trigger }
}

const fn choice(name: &'static str, options: &'static [&'static str]) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Choice(options) }
}

const fn toggle(name: &'static str, default: bool) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Toggle(default) }
}

const fn text(name: &'static str, default: &'static str) -> FieldSpec {
    FieldSpec { name, kind: FieldKind::Text(default) }
}

const fn node(
    name: &'static str,
    category: &'static str,
    description: &'static str,
    inputs: &'static [InputSpec],
    outputs: &'static [OutputSpec],
    fields: &'static [FieldSpec],
) -> NodeSpec {
    NodeSpec { name, category, description, inputs, outputs, fields, sink: false }
}

const fn sink(
    name: &'static str,
    category: &'static str,
    description: &'static str,
    inputs: &'static [InputSpec],
    outputs: &'static [OutputSpec],
    fields: &'static [FieldSpec],
) -> NodeSpec {
    NodeSpec { name, category, description, inputs, outputs, fields, sink: true }
}

pub const WAVEFORMS: &[&str] = &["Sine", "Square", "Saw", "Triangle"];
pub const LFO_WAVEFORMS: &[&str] = &["Sine", "Triangle", "Square", "Saw", "Random"];
pub const NOISE_COLORS: &[&str] = &["White", "Pink", "Brown"];
pub const SEQUENCE_MODES: &[&str] = &["Forward", "Backward", "PingPong", "Random"];
pub const SCALES: &[&str] = &["Chromatic", "Major", "Minor", "Pentatonic", "Blues", "Dorian", "Harmonic"];
pub const SHAPES: &[&str] = &["Soft", "Hard", "Fold", "Tube", "Fuzz"];
pub const MATH_OPERATIONS: &[&str] = &["Add", "Subtract", "Multiply", "Divide", "Min", "Max", "Power", "Modulo"];
pub const FUNCTIONS: &[&str] = &["Abs", "Negate", "Sine", "Cosine", "Tanh", "Floor", "Round", "Sqrt", "Exp", "DecibelsToGain", "GainToDecibels", "Sign"];
pub const COMPARISONS: &[&str] = &["Greater", "Less", "GreaterOrEqual", "LessOrEqual", "Equal", "NotEqual"];
pub const STREAMS: &[&str] = &["2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
pub const STREAMS_FIELD: &str = "Streams";
pub const STREAM_INPUT: &str = "StreamInput";

const FREQUENCY: f32 = 20000.0;
const WIDE: f32 = 100000.0;

pub static NODES: &[NodeSpec] = &[
    node(
        "Oscillator",
        "Sources",
        "A band-limited tone. Detune is in semitones; Sync restarts the cycle.",
        &[
            control("Frequency", 440.0, 0.0, FREQUENCY),
            control("Amplitude", 0.5, 0.0, 4.0),
            control("PulseWidth", 0.5, 0.01, 0.99),
            control("Detune", 0.0, -48.0, 48.0),
            trigger("Sync", 0.0),
        ],
        &[out_audio("Audio")],
        &[choice("Waveform", WAVEFORMS)],
    ),
    node("Noise", "Sources", "White, pink or brown noise.", &[control("Amplitude", 0.3, 0.0, 4.0)], &[out_audio("Audio")], &[choice("Color", NOISE_COLORS)]),
    node(
        "Sample",
        "Sources",
        "Plays an audio file. A Trigger of 1 starts it immediately; wire a trigger in to start it later. Delay waits that many seconds after each Trigger before starting. Stop cuts it off and cancels delayed starts; negative Speed plays in reverse. Started pulses when it begins, Ended when it finishes.",
        &[
            trigger("Trigger", 1.0),
            control("Speed", 1.0, -8.0, 8.0),
            control("Start", 0.0, 0.0, 3600.0),
            control("Volume", 1.0, 0.0, 4.0),
            trigger("Stop", 0.0),
            control("Delay", 0.0, 0.0, 600.0),
        ],
        &[out_audio("Audio"), out_trigger("Ended"), out_control("Position"), out_trigger("Started")],
        &[FieldSpec { name: "File", kind: FieldKind::Audio }, toggle("Loop", false)],
    ),
    node(
        STREAM_INPUT,
        "Sources",
        "Live audio that an extension binds to this WiredSound under Name, for example a voice chat speaker. Silent while nothing is bound or no audio is arriving; it fades in and out, so binds, unbinds and gaps never click. Active is 1 while audio arrives. Silent in the preview.",
        &[control("Volume", 1.0, 0.0, 4.0)],
        &[out_audio("Audio"), out_trigger("Active")],
        &[text("Name", "Voice")],
    ),
    node(
        "FMOscillator",
        "Sources",
        "Two-operator FM synthesis: a modulator at Frequency × Ratio bends the carrier by Index.",
        &[
            control("Frequency", 220.0, 0.0, FREQUENCY),
            control("Ratio", 2.0, 0.01, 32.0),
            control("Index", 2.0, 0.0, 50.0),
            control("Feedback", 0.0, 0.0, 1.5),
            control("Amplitude", 0.5, 0.0, 4.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Supersaw",
        "Sources",
        "Seven detuned saws spread across the stereo field.",
        &[control("Frequency", 110.0, 0.0, FREQUENCY), control("Detune", 0.35, 0.0, 1.0), control("Spread", 0.8, 0.0, 1.0), control("Amplitude", 0.3, 0.0, 4.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Pluck",
        "Sources",
        "A plucked string (Karplus-Strong). Each Trigger plucks again.",
        &[
            trigger("Trigger", 1.0),
            control("Frequency", 220.0, 20.0, 4000.0),
            control("Decay", 0.996, 0.9, 0.9999),
            control("Brightness", 0.5, 0.0, 1.0),
            control("Amplitude", 0.6, 0.0, 4.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Kick",
        "Drums",
        "A synthesized kick drum with a pitch sweep.",
        &[
            trigger("Trigger", 1.0),
            control("Pitch", 50.0, 20.0, 200.0),
            control("Punch", 4.0, 0.0, 16.0),
            control("Decay", 0.45, 0.02, 3.0),
            control("Click", 0.3, 0.0, 1.0),
            control("Amplitude", 0.9, 0.0, 4.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Snare",
        "Drums",
        "A synthesized snare: a tonal body plus noisy wires.",
        &[
            trigger("Trigger", 1.0),
            control("Tone", 180.0, 80.0, 400.0),
            control("Snappy", 0.6, 0.0, 1.0),
            control("Decay", 0.25, 0.02, 2.0),
            control("Amplitude", 0.7, 0.0, 4.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "HiHat",
        "Drums",
        "A synthesized hi-hat. Longer Decay opens it.",
        &[trigger("Trigger", 1.0), control("Decay", 0.08, 0.01, 2.0), control("Tone", 7000.0, 2000.0, 16000.0), control("Amplitude", 0.4, 0.0, 4.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node("Constant", "Values", "A fixed value.", &[control("Value", 1.0, -WIDE, WIDE)], &[out_control("Value")], &[]),
    node(
        "Parameter",
        "Values",
        "A value scripts set with WiredSound:SetParameter(Name, value). Uses Default until set; changes glide over Smoothing seconds.",
        &[control("Default", 0.0, -WIDE, WIDE), control("Smoothing", 0.05, 0.0, 10.0)],
        &[out_control("Value")],
        &[text("Name", "Intensity")],
    ),
    node("Time", "Values", "Seconds since the sound started.", &[], &[out_control("Seconds")], &[]),
    node(
        "Random",
        "Values",
        "A random value between Min and Max, picked again on every Trigger.",
        &[trigger("Trigger", 1.0), control("Min", 0.0, -WIDE, WIDE), control("Max", 1.0, -WIDE, WIDE)],
        &[out_control("Value")],
        &[],
    ),
    node(
        "LFO",
        "Modulation",
        "A slow oscillator for wobbling other inputs. Outputs Offset ± Depth.",
        &[control("Rate", 2.0, 0.0, 100.0), control("Depth", 1.0, 0.0, WIDE), control("Offset", 0.0, -WIDE, WIDE)],
        &[out_control("Value")],
        &[choice("Waveform", LFO_WAVEFORMS)],
    ),
    node(
        "ADSR",
        "Modulation",
        "Attack, decay, sustain, release envelope following the Gate.",
        &[
            trigger("Gate", 1.0),
            control("Attack", 0.01, 0.0, 10.0),
            control("Decay", 0.2, 0.0, 10.0),
            control("Sustain", 0.7, 0.0, 1.0),
            control("Release", 0.5, 0.0, 20.0),
        ],
        &[out_control("Envelope")],
        &[],
    ),
    node(
        "Envelope",
        "Modulation",
        "A one-shot attack/decay envelope started by Trigger. Curve above 1 makes the tail snappier.",
        &[trigger("Trigger", 1.0), control("Attack", 0.005, 0.0, 10.0), control("Decay", 0.5, 0.0, 20.0), control("Curve", 2.0, 0.1, 8.0)],
        &[out_control("Envelope")],
        &[],
    ),
    node(
        "Clock",
        "Modulation",
        "Ticks at Tempo (BPM). Division is beats per tick; Swing delays every other tick.",
        &[control("Tempo", 120.0, 1.0, 999.0), control("Division", 1.0, 0.0625, 16.0), control("Swing", 0.0, 0.0, 0.5)],
        &[out_trigger("Tick"), out_control("Count")],
        &[],
    ),
    node(
        "Sequencer",
        "Modulation",
        "Steps through a list of values on every Clock tick.",
        &[trigger("Clock", 0.0), trigger("Reset", 0.0)],
        &[out_control("Value"), out_trigger("Gate"), out_control("Step")],
        &[FieldSpec { name: "Steps", kind: FieldKind::Steps(&[0.0, 3.0, 7.0, 12.0]) }, choice("Mode", SEQUENCE_MODES)],
    ),
    node(
        "NoteToFrequency",
        "Modulation",
        "Converts a MIDI note number (60 = middle C) to Hz.",
        &[control("Note", 60.0, 0.0, 127.0), control("Transpose", 0.0, -48.0, 48.0)],
        &[out_control("Frequency")],
        &[],
    ),
    node("Quantize", "Modulation", "Snaps a note number to a musical scale.", &[control("Note", 60.0, 0.0, 127.0), control("Root", 0.0, 0.0, 11.0)], &[out_control("Note")], &[choice("Scale", SCALES)]),
    node(
        "Slew",
        "Modulation",
        "Glides toward its input instead of jumping (portamento).",
        &[control("Input", 0.0, -WIDE, WIDE), control("Rise", 0.1, 0.0, 10.0), control("Fall", 0.1, 0.0, 10.0)],
        &[out_control("Output")],
        &[],
    ),
    node("SampleAndHold", "Modulation", "Captures Input on every Trigger and holds it.", &[control("Input", 0.0, -WIDE, WIDE), trigger("Trigger", 0.0)], &[out_control("Output")], &[]),
    node(
        "EnvelopeFollower",
        "Modulation",
        "Tracks how loud a signal is.",
        &[audio("Audio"), control("Attack", 0.01, 0.0001, 2.0), control("Release", 0.15, 0.001, 5.0)],
        &[out_control("Level")],
        &[],
    ),
    node("Start", "Triggers", "Pulses once when the sound starts. Send it through a Splitter to kick off several nodes together.", &[], &[out_trigger("Trigger")], &[]),
    node(
        "Wait",
        "Triggers",
        "Passes each trigger on after Seconds. Chain Waits to schedule one sound after another.",
        &[trigger("Trigger", 0.0), control("Seconds", 1.0, 0.0, 600.0)],
        &[out_trigger("Trigger")],
        &[],
    ),
    node(
        "Merge",
        "Triggers",
        "Fires when any of its inputs fire, so several triggers can start one node.",
        &[trigger("A", 0.0), trigger("B", 0.0), trigger("C", 0.0), trigger("D", 0.0)],
        &[out_trigger("Trigger")],
        &[],
    ),
    node(
        "Repeat",
        "Triggers",
        "On each trigger, fires Count times, Interval seconds apart.",
        &[trigger("Trigger", 0.0), control("Count", 3.0, 1.0, 1000.0), control("Interval", 0.5, 0.0, 600.0)],
        &[out_trigger("Trigger")],
        &[],
    ),
    node(
        "Counter",
        "Triggers",
        "Counts triggers from 0 to Length − 1, pulsing Wrapped when it starts over.",
        &[trigger("Trigger", 0.0), trigger("Reset", 0.0), control("Length", 4.0, 1.0, 256.0)],
        &[out_control("Count"), out_trigger("Wrapped")],
        &[],
    ),
    node("Chance", "Triggers", "Lets each trigger through with the given probability.", &[trigger("Trigger", 0.0), control("Probability", 0.5, 0.0, 1.0)], &[out_trigger("Trigger")], &[]),
    node(
        "Filter",
        "Filters",
        "A resonant filter. Gain is used by Peak and the shelves.",
        &[audio("Audio"), control("Cutoff", 1000.0, 20.0, FREQUENCY), control("Resonance", 0.707, 0.1, 20.0), control("Gain", 0.0, -48.0, 24.0)],
        &[out_audio("Audio")],
        &[choice("Type", super::kit::FilterType::NAMES)],
    ),
    node(
        "Equalizer",
        "Filters",
        "Three-band equalizer (decibels).",
        &[
            audio("Audio"),
            control("Low", 0.0, -48.0, 12.0),
            control("Mid", 0.0, -48.0, 12.0),
            control("High", 0.0, -48.0, 12.0),
            control("LowFrequency", 250.0, 20.0, 2000.0),
            control("HighFrequency", 4000.0, 1000.0, 18000.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "VowelFilter",
        "Filters",
        "Formant filter that makes audio talk. Vowel morphs A(0) E(1) I(2) O(3) U(4).",
        &[audio("Audio"), control("Vowel", 0.0, 0.0, 4.0), control("Resonance", 8.0, 1.0, 30.0), control("Mix", 1.0, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "CombFilter",
        "Filters",
        "A tuned resonator; high Feedback rings like a pipe or string.",
        &[audio("Audio"), control("Frequency", 220.0, 20.0, 5000.0), control("Feedback", 0.8, -0.99, 0.99), control("Mix", 0.5, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Delay",
        "Effects",
        "Echoes. Tone darkens each repeat.",
        &[audio("Audio"), control("Time", 0.3, 0.001, 4.0), control("Feedback", 0.4, 0.0, 0.98), control("Tone", 0.6, 0.0, 1.0), control("Mix", 0.35, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[toggle("PingPong", false)],
    ),
    node(
        "Reverb",
        "Effects",
        "Room reverb.",
        &[
            audio("Audio"),
            control("Size", 0.7, 0.0, 1.0),
            control("Damping", 0.5, 0.0, 1.0),
            control("Width", 1.0, 0.0, 1.0),
            control("PreDelay", 0.02, 0.0, 0.5),
            control("Mix", 0.35, 0.0, 1.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Chorus",
        "Effects",
        "Thickens audio with modulated copies.",
        &[audio("Audio"), control("Rate", 0.8, 0.01, 10.0), control("Depth", 0.5, 0.0, 1.0), control("Mix", 0.5, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Flanger",
        "Effects",
        "Jet-like sweeping comb effect.",
        &[audio("Audio"), control("Rate", 0.25, 0.01, 10.0), control("Depth", 0.8, 0.0, 1.0), control("Feedback", 0.6, -0.95, 0.95), control("Mix", 0.5, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Phaser",
        "Effects",
        "Sweeping notches from a chain of all-pass stages.",
        &[audio("Audio"), control("Rate", 0.4, 0.01, 10.0), control("Depth", 0.8, 0.0, 1.0), control("Feedback", 0.5, 0.0, 0.95), control("Mix", 0.5, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "Distortion",
        "Effects",
        "Saturation and clipping.",
        &[audio("Audio"), control("Drive", 4.0, 1.0, 100.0), control("Mix", 1.0, 0.0, 1.0), control("Output", 0.8, 0.0, 4.0)],
        &[out_audio("Audio")],
        &[choice("Shape", SHAPES)],
    ),
    node(
        "Bitcrusher",
        "Effects",
        "Lo-fi: fewer bits and a lower sample rate.",
        &[audio("Audio"), control("Bits", 8.0, 1.0, 16.0), control("Downsample", 4.0, 1.0, 64.0), control("Mix", 1.0, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node("RingModulator", "Effects", "Multiplies audio by a sine for metallic, robotic tones.", &[audio("Audio"), control("Frequency", 300.0, 0.1, 5000.0), control("Mix", 1.0, 0.0, 1.0)], &[out_audio("Audio")], &[]),
    node("Tremolo", "Effects", "Pulses the volume.", &[audio("Audio"), control("Rate", 5.0, 0.01, 40.0), control("Depth", 0.5, 0.0, 1.0)], &[out_audio("Audio")], &[]),
    node("AutoPan", "Effects", "Moves audio between left and right.", &[audio("Audio"), control("Rate", 0.5, 0.01, 20.0), control("Depth", 1.0, 0.0, 1.0)], &[out_audio("Audio")], &[]),
    node(
        "Compressor",
        "Dynamics",
        "Evens out loud and quiet parts.",
        &[
            audio("Audio"),
            control("Threshold", -18.0, -60.0, 0.0),
            control("Ratio", 4.0, 1.0, 30.0),
            control("Attack", 0.01, 0.0001, 1.0),
            control("Release", 0.2, 0.01, 3.0),
            control("Makeup", 0.0, 0.0, 24.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node("Limiter", "Dynamics", "Keeps peaks under Ceiling (decibels).", &[audio("Audio"), control("Ceiling", -1.0, -30.0, 0.0), control("Release", 0.1, 0.01, 2.0)], &[out_audio("Audio")], &[]),
    node(
        "Gate",
        "Dynamics",
        "Silences audio quieter than Threshold (decibels).",
        &[audio("Audio"), control("Threshold", -40.0, -90.0, 0.0), control("Attack", 0.002, 0.0001, 1.0), control("Release", 0.1, 0.001, 3.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node(
        "PitchShift",
        "Effects",
        "Changes pitch without changing speed.",
        &[audio("Audio"), control("Semitones", 0.0, -24.0, 24.0), control("Window", 0.06, 0.01, 0.3), control("Mix", 1.0, 0.0, 1.0)],
        &[out_audio("Audio")],
        &[],
    ),
    node("StereoWidth", "Mixing", "0 is mono, 1 unchanged, above 1 wider.", &[audio("Audio"), control("Width", 1.0, 0.0, 3.0)], &[out_audio("Audio")], &[]),
    node("Pan", "Mixing", "Places audio left (−1) to right (1).", &[audio("Audio"), control("Pan", 0.0, -1.0, 1.0)], &[out_audio("Audio")], &[]),
    node(
        "Mixer",
        "Mixing",
        "Adds up to four signals with their own gains.",
        &[
            audio("In1"),
            audio("In2"),
            audio("In3"),
            audio("In4"),
            control("Gain1", 1.0, 0.0, 4.0),
            control("Gain2", 1.0, 0.0, 4.0),
            control("Gain3", 1.0, 0.0, 4.0),
            control("Gain4", 1.0, 0.0, 4.0),
        ],
        &[out_audio("Audio")],
        &[],
    ),
    node("Gain", "Mixing", "Changes volume in decibels.", &[audio("Audio"), control("Decibels", 0.0, -80.0, 24.0)], &[out_audio("Audio")], &[]),
    node("Multiply", "Mixing", "Multiplies a signal (a VCA when Gain is an envelope).", &[audio("Audio"), control("Gain", 1.0, -WIDE, WIDE)], &[out_audio("Audio")], &[]),
    node("Add", "Math", "A + B.", &[control("A", 0.0, -WIDE, WIDE), control("B", 0.0, -WIDE, WIDE)], &[out_control("Result")], &[]),
    node(
        "Math",
        "Math",
        "Combines A and B.",
        &[control("A", 0.0, -WIDE, WIDE), control("B", 1.0, -WIDE, WIDE)],
        &[out_control("Result")],
        &[choice("Operation", MATH_OPERATIONS)],
    ),
    node("Function", "Math", "Applies a function to Input.", &[control("Input", 0.0, -WIDE, WIDE)], &[out_control("Output")], &[choice("Function", FUNCTIONS)]),
    node("Crossfade", "Mixing", "Blends from A (0) to B (1) at equal loudness.", &[audio("A"), audio("B"), control("Mix", 0.5, 0.0, 1.0)], &[out_audio("Audio")], &[]),
    node(
        "MapRange",
        "Math",
        "Rescales Value from one range to another.",
        &[
            control("Value", 0.0, -WIDE, WIDE),
            control("InMin", 0.0, -WIDE, WIDE),
            control("InMax", 1.0, -WIDE, WIDE),
            control("OutMin", 0.0, -WIDE, WIDE),
            control("OutMax", 1.0, -WIDE, WIDE),
        ],
        &[out_control("Value")],
        &[toggle("Clamp", true)],
    ),
    node("Clamp", "Math", "Keeps Value between Min and Max.", &[control("Value", 0.0, -WIDE, WIDE), control("Min", -1.0, -WIDE, WIDE), control("Max", 1.0, -WIDE, WIDE)], &[out_control("Value")], &[]),
    node(
        "Compare",
        "Math",
        "1 when the comparison is true, otherwise 0. Feed it into triggers or events.",
        &[control("A", 0.0, -WIDE, WIDE), control("B", 0.5, -WIDE, WIDE)],
        &[out_trigger("Result")],
        &[choice("Operation", COMPARISONS)],
    ),
    node("Switch", "Math", "Passes A, or B while Selector is above 0.5.", &[control("Selector", 0.0, 0.0, 1.0), audio("A"), audio("B")], &[out_audio("Audio")], &[]),
    node(
        "Splitter",
        "Mixing",
        "Copies one signal into several streams. Every output takes a single wire, so split a signal to send it to more than one place.",
        &[audio("Input")],
        &[
            out_audio("Out1"),
            out_audio("Out2"),
            out_audio("Out3"),
            out_audio("Out4"),
            out_audio("Out5"),
            out_audio("Out6"),
            out_audio("Out7"),
            out_audio("Out8"),
            out_audio("Out9"),
            out_audio("Out10"),
            out_audio("Out11"),
            out_audio("Out12"),
            out_audio("Out13"),
            out_audio("Out14"),
            out_audio("Out15"),
            out_audio("Out16"),
        ],
        &[choice(STREAMS_FIELD, STREAMS)],
    ),
    node(
        "Join",
        "Mixing",
        "Layers several streams into one. Each stream only sounds once its own source is triggered, so later sounds play on top of earlier ones.",
        &[
            audio("In1"),
            audio("In2"),
            audio("In3"),
            audio("In4"),
            audio("In5"),
            audio("In6"),
            audio("In7"),
            audio("In8"),
            audio("In9"),
            audio("In10"),
            audio("In11"),
            audio("In12"),
            audio("In13"),
            audio("In14"),
            audio("In15"),
            audio("In16"),
        ],
        &[out_audio("Audio")],
        &[choice(STREAMS_FIELD, STREAMS)],
    ),
    node("StereoSplit", "Mixing", "Separates the left and right channels.", &[audio("Audio")], &[out_audio("Left"), out_audio("Right")], &[]),
    node("StereoJoin", "Mixing", "Builds stereo from two signals.", &[audio("Left"), audio("Right")], &[out_audio("Audio")], &[]),
    node("Mono", "Mixing", "Sums both channels to mono.", &[audio("Audio")], &[out_audio("Audio")], &[]),
    sink("Output", "Output", "What the WiredSound plays. Several outputs are added together.", &[audio("Audio"), control("Volume", 1.0, 0.0, 4.0)], &[], &[]),
    sink(
        "Event",
        "Output",
        "Fires SoundEvent(Name, Value) and GetEventSignal(Name) in scripts whenever Trigger rises.",
        &[trigger("Trigger", 0.0), control("Value", 0.0, -WIDE, WIDE)],
        &[],
        &[text("Name", "Hit")],
    ),
    sink(
        "Marker",
        "Output",
        "Fires an event when the sound reaches Time seconds (every Time seconds with Repeat).",
        &[control("Time", 1.0, 0.0, 36000.0)],
        &[out_trigger("Reached")],
        &[text("Name", "Marker"), toggle("Repeat", false)],
    ),
    sink("End", "Output", "Stops the WiredSound and fires Ended when Trigger rises.", &[trigger("Trigger", 0.0)], &[], &[]),
];

pub fn spec(name: &str) -> Option<&'static NodeSpec> {
    NODES.iter().find(|spec| spec.name == name)
}

pub fn categories() -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    for spec in NODES {
        if !found.contains(&spec.category) {
            found.push(spec.category);
        }
    }
    found
}
