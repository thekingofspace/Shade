use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Pcm;
use super::hooks::{InputReader, InputSlot};
use super::nodes::{FieldKind, NodeSpec, PortKind, STREAM_INPUT, spec};
use super::processors::{Context, InputFrame, NodeSetup, Processor, build};
pub use crate::shading::{Endpoint, GraphComment, GraphNode, Link, NodeValue};

pub const SOUND_GRAPH_FORMAT: u32 = 1;
pub const SOUND_GRAPH_EXTENSION: &str = "shadsg";
const MAX_INPUTS: usize = 16;
const OUTPUT_LIMIT: f32 = 4.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SoundGraph {
    pub format: u32,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<GraphComment>,
}

impl SoundGraph {
    pub fn new() -> Self {
        let mut graph = Self { format: SOUND_GRAPH_FORMAT, ..Self::default() };
        let oscillator = graph.add_node("Oscillator", [40.0, 80.0]);
        let envelope = graph.add_node("Envelope", [40.0, 300.0]);
        let multiply = graph.add_node("Multiply", [300.0, 140.0]);
        let output = graph.add_node("Output", [540.0, 140.0]);
        graph.connect(oscillator, "Audio", multiply, "Audio");
        graph.connect(envelope, "Envelope", multiply, "Gain");
        graph.connect(multiply, "Audio", output, "Audio");
        graph
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let graph: Self = serde_json::from_slice(bytes).map_err(|error| format!("Invalid sound graph: {error}"))?;
        if graph.format > SOUND_GRAPH_FORMAT {
            return Err(format!("Sound graph format {} is newer than this engine supports", graph.format));
        }
        Ok(graph)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn add_node(&mut self, kind: &str, position: [f32; 2]) -> u32 {
        let id = self.nodes.iter().map(|node| node.id).max().unwrap_or(0) + 1;
        self.nodes.push(GraphNode { id, kind: kind.to_string(), position, values: BTreeMap::new() });
        id
    }

    pub fn connect(&mut self, from: u32, output: &str, to: u32, input: &str) {
        let target = Endpoint { node: to, port: input.to_string() };
        self.links.retain(|link| link.to != target);
        self.links.push(Link { from: Endpoint { node: from, port: output.to_string() }, to: target });
    }

    pub fn set_value(&mut self, node: u32, key: &str, value: NodeValue) {
        if let Some(node) = self.nodes.iter_mut().find(|candidate| candidate.id == node) {
            node.values.insert(key.to_string(), value);
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Source {
    Slot(usize),
    Constant(f32),
}

#[derive(Clone, Debug)]
struct CompiledNode {
    spec: &'static NodeSpec,
    inputs: Vec<Source>,
    base: usize,
    choice: usize,
    toggle: bool,
    steps: Vec<f32>,
    sample: Option<String>,
    slot: usize,
}

#[derive(Debug)]
pub struct CompiledGraph {
    nodes: Vec<CompiledNode>,
    slots: usize,
    pub events: Vec<String>,
    pub parameters: Vec<(String, f32)>,
    pub inputs: Vec<String>,
    pub samples: Vec<String>,
    pub warnings: Vec<String>,
}

impl CompiledGraph {
    pub fn input_index(&self, name: &str) -> Option<usize> {
        self.inputs.iter().position(|input| input == name)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn parameter_index(&self, name: &str) -> Option<usize> {
        self.parameters.iter().position(|(parameter, _)| parameter == name)
    }
}

fn number(node: &GraphNode, key: &str) -> Option<f32> {
    match node.values.get(key)? {
        NodeValue::Number(value) => Some(*value),
        NodeValue::Vector(values) => values.first().copied(),
        NodeValue::Text(text) => text.trim().parse().ok(),
    }
}

fn text<'a>(node: &'a GraphNode, key: &str) -> Option<&'a str> {
    node.values.get(key).and_then(NodeValue::text)
}

fn intern(list: &mut Vec<String>, name: &str) -> usize {
    match list.iter().position(|existing| existing == name) {
        Some(index) => index,
        None => {
            list.push(name.to_string());
            list.len() - 1
        }
    }
}

pub fn compile(graph: &SoundGraph) -> Result<CompiledGraph, String> {
    let mut index: HashMap<u32, usize> = HashMap::new();
    let mut specs = Vec::with_capacity(graph.nodes.len());
    for (position, node) in graph.nodes.iter().enumerate() {
        let found = spec(&node.kind).ok_or_else(|| format!("Unknown sound node {}", node.kind))?;
        index.insert(node.id, position);
        specs.push(found);
    }
    let mut incoming: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut used: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for link in &graph.links {
        let (Some(&from), Some(&to)) = (index.get(&link.from.node), index.get(&link.to.node)) else {
            continue;
        };
        let (Some(output), Some(input)) = (specs[from].output_index(&link.from.port), specs[to].input_index(&link.to.port)) else {
            continue;
        };
        if !used.insert((from, output)) {
            return Err(format!("{}'s {} output has more than one wire; send it through a Splitter", graph.nodes[from].kind, link.from.port));
        }
        incoming.insert((to, input), (from, output));
    }
    let mut warnings = Vec::new();
    if !specs.iter().any(|spec| spec.name == "Output") {
        warnings.push(String::from("Add an Output node to hear the graph"));
    }
    let mut state = vec![0u8; graph.nodes.len()];
    let mut order = Vec::new();
    for root in (0..graph.nodes.len()).filter(|node| specs[*node].sink) {
        let mut stack = vec![(root, false)];
        while let Some((node, expanded)) = stack.pop() {
            if expanded {
                state[node] = 2;
                order.push(node);
                continue;
            }
            match state[node] {
                2 => continue,
                1 => return Err(format!("{} feeds back into itself; break the loop", graph.nodes[node].kind)),
                _ => {}
            }
            state[node] = 1;
            stack.push((node, true));
            for input in 0..specs[node].inputs.len() {
                if let Some(&(from, _)) = incoming.get(&(node, input)) {
                    match state[from] {
                        1 => return Err(format!("{} feeds back into itself; break the loop", graph.nodes[from].kind)),
                        0 => stack.push((from, false)),
                        _ => {}
                    }
                }
            }
        }
    }
    let mut bases = vec![0usize; graph.nodes.len()];
    let mut slots = 0;
    for &node in &order {
        bases[node] = slots;
        slots += specs[node].outputs.len().max(1);
    }
    let mut events = Vec::new();
    let mut parameters: Vec<(String, f32)> = Vec::new();
    let mut stream_inputs = Vec::new();
    let mut samples = Vec::new();
    let mut nodes = Vec::with_capacity(order.len());
    for &position in &order {
        let node = &graph.nodes[position];
        let spec = specs[position];
        if spec.inputs.len() > MAX_INPUTS {
            return Err(format!("{} has too many inputs", spec.name));
        }
        let inputs = spec
            .inputs
            .iter()
            .enumerate()
            .map(|(input, port)| match incoming.get(&(position, input)) {
                Some(&(from, output)) => Source::Slot(bases[from] + output),
                None => Source::Constant(number(node, port.name).unwrap_or(port.default).clamp(port.min.min(port.default), port.max.max(port.default))),
            })
            .collect();
        let mut compiled = CompiledNode { spec, inputs, base: bases[position], choice: 0, toggle: false, steps: Vec::new(), sample: None, slot: 0 };
        for field in spec.fields {
            match field.kind {
                FieldKind::Choice(options) => {
                    compiled.choice = text(node, field.name).and_then(|value| options.iter().position(|option| *option == value)).unwrap_or(0);
                }
                FieldKind::Toggle(default) => compiled.toggle = number(node, field.name).map(|value| value > 0.5).unwrap_or(default),
                FieldKind::Steps(default) => {
                    compiled.steps = match node.values.get(field.name) {
                        Some(NodeValue::Vector(values)) => values.clone(),
                        Some(NodeValue::Number(value)) => vec![*value],
                        _ => default.to_vec(),
                    };
                }
                FieldKind::Audio => {
                    let path = text(node, field.name).map(|path| path.trim().replace('\\', "/")).filter(|path| !path.is_empty());
                    if let Some(path) = &path
                        && !samples.contains(path)
                    {
                        samples.push(path.clone());
                    }
                    if path.is_none() {
                        warnings.push(String::from("A Sample node has no file"));
                    }
                    compiled.sample = path;
                }
                FieldKind::Text(default) => {
                    let name = text(node, field.name).map(str::trim).filter(|name| !name.is_empty()).unwrap_or(default);
                    compiled.slot = if spec.name == "Parameter" {
                        match parameters.iter().position(|(existing, _)| existing == name) {
                            Some(found) => found,
                            None => {
                                let default = number(node, "Default").unwrap_or(0.0);
                                parameters.push((name.to_string(), default));
                                parameters.len() - 1
                            }
                        }
                    } else if spec.name == STREAM_INPUT {
                        intern(&mut stream_inputs, name)
                    } else {
                        intern(&mut events, name)
                    };
                }
            }
        }
        nodes.push(compiled);
    }
    Ok(CompiledGraph { nodes, slots, events, parameters, inputs: stream_inputs, samples, warnings })
}

fn streams(values: &BTreeMap<String, NodeValue>, limit: usize) -> usize {
    let streams = values.get(super::nodes::STREAMS_FIELD).and_then(NodeValue::text).and_then(|value| value.parse::<usize>().ok()).unwrap_or(2);
    streams.clamp(2, limit)
}

pub fn output_count(kind: &str, values: &BTreeMap<String, NodeValue>) -> usize {
    match spec(kind) {
        Some(spec) if kind == "Splitter" => streams(values, spec.outputs.len()),
        Some(spec) => spec.outputs.len(),
        None => 0,
    }
}

pub fn input_count(kind: &str, values: &BTreeMap<String, NodeValue>) -> usize {
    match spec(kind) {
        Some(spec) if kind == "Join" => streams(values, spec.inputs.len()),
        Some(spec) => spec.inputs.len(),
        None => 0,
    }
}

pub fn port_kind_of_output(kind: &str, output: usize) -> Option<PortKind> {
    spec(kind).and_then(|spec| spec.outputs.get(output)).map(|port| port.kind)
}

pub struct GraphPlayer {
    graph: Arc<CompiledGraph>,
    processors: Vec<Processor>,
    slots: Vec<[f32; 2]>,
    scratch: Vec<[f32; 2]>,
    parameters: Vec<f32>,
    readers: Vec<InputReader>,
    inputs: Vec<InputFrame>,
    pub events: Vec<(usize, f32)>,
    pub rate: f32,
    pub time: f64,
    pub finished: bool,
}

impl GraphPlayer {
    pub fn new(graph: Arc<CompiledGraph>, rate: f32, samples: &HashMap<String, Arc<Pcm>>) -> Self {
        let processors = graph
            .nodes
            .iter()
            .map(|node| {
                let setup = NodeSetup {
                    choice: node.choice,
                    toggle: node.toggle,
                    steps: node.steps.clone(),
                    pcm: node.sample.as_ref().and_then(|path| samples.get(path).cloned()),
                    slot: node.slot,
                };
                build(node.spec.name, &setup, rate)
            })
            .collect();
        Self {
            slots: vec![[0.0; 2]; graph.slots.max(1)],
            scratch: Vec::with_capacity(MAX_INPUTS),
            parameters: vec![f32::NAN; graph.parameters.len()],
            readers: Vec::new(),
            inputs: vec![InputFrame::default(); graph.inputs.len()],
            processors,
            graph,
            events: Vec::new(),
            rate,
            time: 0.0,
            finished: false,
        }
    }

    pub fn graph(&self) -> &Arc<CompiledGraph> {
        &self.graph
    }

    pub(crate) fn connect_inputs(&mut self, slots: Vec<Arc<InputSlot>>) {
        self.readers = slots.into_iter().take(self.graph.inputs.len()).map(InputReader::new).collect();
    }

    pub fn connect_inputs_of(&mut self, wired: &crate::instance::Instance) {
        if !super::is_wired(wired) {
            return;
        }
        let slots = self.graph.inputs.iter().map(|name| super::with_runtime(wired, |runtime| runtime.wired.input_slot(name))).collect();
        self.connect_inputs(slots);
    }

    pub fn set_parameters(&mut self, values: &[f32]) {
        for (slot, value) in self.parameters.iter_mut().zip(values) {
            *slot = *value;
        }
    }

    pub fn next_frame(&mut self) -> [f32; 2] {
        let dt = 1.0 / self.rate;
        let Self { graph, processors, slots, scratch, parameters, readers, inputs, events, rate, time, finished } = self;
        for (input, reader) in inputs.iter_mut().zip(readers.iter_mut()) {
            *input = InputFrame { frame: reader.next_frame(*rate), active: reader.active() };
        }
        let mut context = Context { rate: *rate, dt, time: *time, parameters, inputs, events, output: [0.0; 2], finished: false };
        for (node, processor) in graph.nodes.iter().zip(processors.iter_mut()) {
            scratch.clear();
            for source in &node.inputs {
                scratch.push(match source {
                    Source::Slot(slot) => slots[*slot],
                    Source::Constant(value) => [*value, *value],
                });
            }
            let count = node.spec.outputs.len().max(1);
            processor.process(scratch, &mut slots[node.base..node.base + count], &mut context);
        }
        *time += dt as f64;
        if context.finished {
            *finished = true;
        }
        let clean = |sample: f32| if sample.is_finite() { sample.clamp(-OUTPUT_LIMIT, OUTPUT_LIMIT) } else { 0.0 };
        [clean(context.output[0]), clean(context.output[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::nodes::NODES;

    const RATE: f32 = 48000.0;

    fn render(graph: &SoundGraph, frames: usize) -> (Vec<[f32; 2]>, Vec<(String, f32)>, bool) {
        let compiled = Arc::new(compile(graph).expect("graph compiles"));
        let mut player = GraphPlayer::new(compiled.clone(), RATE, &HashMap::new());
        let mut output = Vec::with_capacity(frames);
        let mut events = Vec::new();
        for _ in 0..frames {
            output.push(player.next_frame());
            for (slot, value) in player.events.drain(..) {
                events.push((compiled.events[slot].clone(), value));
            }
        }
        (output, events, player.finished)
    }

    fn energy(frames: &[[f32; 2]]) -> f32 {
        frames.iter().map(|frame| frame[0] * frame[0] + frame[1] * frame[1]).sum::<f32>() / frames.len().max(1) as f32
    }

    #[test]
    fn comments_round_trip_and_never_change_the_sound() {
        let plain = SoundGraph::new();
        let json = plain.to_json();
        assert!(!json.contains("comments"), "graphs without comments save exactly as before");
        assert_eq!(SoundGraph::parse(json.as_bytes()).unwrap().to_json(), json);
        let mut graph = plain.clone();
        graph.comments.push(GraphComment { id: 4, title: String::from("Voice"), color: [0.3, 0.7, 0.4], position: [20.0, 40.0], size: [520.0, 420.0] });
        assert_eq!(SoundGraph::parse(graph.to_json().as_bytes()).unwrap(), graph);
        let (with_comments, _, _) = render(&graph, 4800);
        let (without, _, _) = render(&plain, 4800);
        assert_eq!(with_comments, without);
        assert_eq!(compile(&graph).unwrap().node_count(), compile(&plain).unwrap().node_count());
        let old = SoundGraph::parse(br#"{"format":1,"nodes":[],"links":[]}"#).unwrap();
        assert!(old.comments.is_empty());
    }

    #[test]
    fn default_graph_makes_sound() {
        let (output, _, _) = render(&SoundGraph::new(), 24000);
        assert!(energy(&output[..4800]) > 1e-3, "the starter graph is audible");
        assert!(output.iter().all(|frame| frame[0].is_finite() && frame[0].abs() <= OUTPUT_LIMIT));
    }

    #[test]
    fn every_node_runs_with_every_input_driven() {
        for spec in NODES {
            let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
            let node = graph.add_node(spec.name, [0.0, 0.0]);
            for input in spec.inputs {
                match input.kind {
                    PortKind::Audio => {
                        let tone = graph.add_node("Oscillator", [0.0, 0.0]);
                        graph.connect(tone, "Audio", node, input.name);
                    }
                    PortKind::Trigger => {
                        let clock = graph.add_node("Clock", [0.0, 0.0]);
                        graph.set_value(clock, "Tempo", NodeValue::Number(600.0));
                        graph.connect(clock, "Tick", node, input.name);
                    }
                    PortKind::Control if input.name == "Mix" || input.name == "Depth" => {
                        let lfo = graph.add_node("LFO", [0.0, 0.0]);
                        graph.connect(lfo, "Value", node, input.name);
                    }
                    PortKind::Control => graph.set_value(node, input.name, NodeValue::Number(input.default)),
                }
            }
            if !spec.sink {
                let output = graph.add_node("Output", [0.0, 0.0]);
                if let Some(first) = spec.outputs.first() {
                    graph.connect(node, first.name, output, "Audio");
                }
            }
            let (output, _, _) = render(&graph, 9600);
            assert!(
                output.iter().all(|frame| frame[0].is_finite() && frame[1].is_finite() && frame[0].abs() <= OUTPUT_LIMIT),
                "{} stays finite and bounded",
                spec.name
            );
        }
    }

    #[test]
    fn events_markers_and_end_fire() {
        let mut graph = SoundGraph::new();
        let clock = graph.add_node("Clock", [0.0, 0.0]);
        graph.set_value(clock, "Tempo", NodeValue::Number(240.0));
        let event = graph.add_node("Event", [0.0, 0.0]);
        graph.set_value(event, "Name", NodeValue::Text(String::from("Beat")));
        graph.connect(clock, "Tick", event, "Trigger");
        graph.connect(clock, "Count", event, "Value");
        let marker = graph.add_node("Marker", [0.0, 0.0]);
        graph.set_value(marker, "Name", NodeValue::Text(String::from("Halfway")));
        graph.set_value(marker, "Time", NodeValue::Number(0.5));
        let end = graph.add_node("End", [0.0, 0.0]);
        graph.connect(marker, "Reached", end, "Trigger");
        let (_, events, finished) = render(&graph, (RATE * 0.75) as usize);
        let beats: Vec<f32> = events.iter().filter(|(name, _)| name == "Beat").map(|(_, value)| *value).collect();
        assert_eq!(beats, vec![0.0, 1.0, 2.0], "a beat every quarter second until the end");
        assert_eq!(events.iter().filter(|(name, _)| name == "Halfway").count(), 1);
        assert!(finished, "the End node stops the sound at the marker");
    }

    #[test]
    fn outputs_take_one_wire_and_splitters_fan_out() {
        let mut graph = SoundGraph::new();
        let oscillator = graph.nodes.iter().find(|node| node.kind == "Oscillator").map(|node| node.id).expect("oscillator");
        let second = graph.add_node("Output", [0.0, 0.0]);
        let mut fanned = graph.clone();
        fanned.links.push(Link { from: Endpoint { node: oscillator, port: String::from("Audio") }, to: Endpoint { node: second, port: String::from("Audio") } });
        assert!(compile(&fanned).unwrap_err().contains("Splitter"));

        let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
        let start = graph.add_node("Start", [0.0, 0.0]);
        let splitter = graph.add_node("Splitter", [0.0, 0.0]);
        graph.set_value(splitter, "Streams", NodeValue::Text(String::from("3")));
        assert_eq!(output_count("Splitter", &graph.nodes[1].values), 3);
        graph.connect(start, "Trigger", splitter, "Input");
        let first = graph.add_node("Event", [0.0, 0.0]);
        graph.set_value(first, "Name", NodeValue::Text(String::from("Now")));
        graph.connect(splitter, "Out1", first, "Trigger");
        let wait = graph.add_node("Wait", [0.0, 0.0]);
        graph.set_value(wait, "Seconds", NodeValue::Number(0.25));
        graph.connect(splitter, "Out2", wait, "Trigger");
        let later = graph.add_node("Event", [0.0, 0.0]);
        graph.set_value(later, "Name", NodeValue::Text(String::from("Later")));
        graph.connect(wait, "Trigger", later, "Trigger");
        let repeat = graph.add_node("Repeat", [0.0, 0.0]);
        graph.set_value(repeat, "Count", NodeValue::Number(3.0));
        graph.set_value(repeat, "Interval", NodeValue::Number(0.1));
        graph.connect(splitter, "Out3", repeat, "Trigger");
        let repeated = graph.add_node("Event", [0.0, 0.0]);
        graph.set_value(repeated, "Name", NodeValue::Text(String::from("Again")));
        graph.connect(repeat, "Trigger", repeated, "Trigger");
        let (_, events, _) = render(&graph, (RATE * 0.5) as usize);
        let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names.iter().filter(|name| **name == "Now").count(), 1);
        assert_eq!(names.iter().filter(|name| **name == "Later").count(), 1);
        assert_eq!(names.iter().filter(|name| **name == "Again").count(), 3);
        assert!(names.iter().position(|name| *name == "Now") < names.iter().position(|name| *name == "Later"));
    }

    #[test]
    fn join_layers_streams_as_they_start() {
        let rate = 1000.0;
        let pcm = |frames: usize| Arc::new(Pcm { samples: vec![0.25; frames * 2], frames, sample_rate: rate as u32 });
        let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
        let start = graph.add_node("Start", [0.0, 0.0]);
        let first = graph.add_node("Sample", [0.0, 0.0]);
        graph.set_value(first, "File", NodeValue::Text(String::from("a.wav")));
        graph.set_value(first, "Trigger", NodeValue::Number(0.0));
        graph.connect(start, "Trigger", first, "Trigger");
        let wait = graph.add_node("Wait", [0.0, 0.0]);
        graph.set_value(wait, "Seconds", NodeValue::Number(2.0));
        graph.connect(first, "Started", wait, "Trigger");
        let second = graph.add_node("Sample", [0.0, 0.0]);
        graph.set_value(second, "File", NodeValue::Text(String::from("b.wav")));
        graph.set_value(second, "Trigger", NodeValue::Number(0.0));
        graph.connect(wait, "Trigger", second, "Trigger");
        let join = graph.add_node("Join", [0.0, 0.0]);
        graph.connect(first, "Audio", join, "In1");
        graph.connect(second, "Audio", join, "In2");
        let output = graph.add_node("Output", [0.0, 0.0]);
        graph.connect(join, "Audio", output, "Audio");
        assert_eq!(input_count("Join", &graph.nodes[4].values), 2);
        let compiled = Arc::new(compile(&graph).expect("compiles"));
        let samples = HashMap::from([(String::from("a.wav"), pcm(3000)), (String::from("b.wav"), pcm(3000))]);
        let mut player = GraphPlayer::new(compiled, rate, &samples);
        let levels: Vec<f32> = (0..6000).map(|_| player.next_frame()[0]).collect();
        assert!((levels[1000] - 0.25).abs() < 1e-4, "only A plays at first: {}", levels[1000]);
        assert!((levels[2500] - 0.5).abs() < 1e-4, "B joins on top of A two seconds after A started: {}", levels[2500]);
        assert!((levels[4000] - 0.25).abs() < 1e-4, "B keeps playing after A ends: {}", levels[4000]);
        assert!(levels[5500].abs() < 1e-4, "both finished: {}", levels[5500]);
    }

    #[test]
    fn sample_delay_starts_it_later() {
        let rate = 1000.0;
        let pcm = |frames: usize| Arc::new(Pcm { samples: vec![0.25; frames * 2], frames, sample_rate: rate as u32 });
        let mut graph = SoundGraph { format: SOUND_GRAPH_FORMAT, ..SoundGraph::default() };
        let first = graph.add_node("Sample", [0.0, 0.0]);
        graph.set_value(first, "File", NodeValue::Text(String::from("a.wav")));
        let second = graph.add_node("Sample", [0.0, 0.0]);
        graph.set_value(second, "File", NodeValue::Text(String::from("b.wav")));
        graph.set_value(second, "Delay", NodeValue::Number(2.0));
        let event = graph.add_node("Event", [0.0, 0.0]);
        graph.set_value(event, "Name", NodeValue::Text(String::from("B")));
        graph.connect(second, "Started", event, "Trigger");
        let join = graph.add_node("Join", [0.0, 0.0]);
        graph.connect(first, "Audio", join, "In1");
        graph.connect(second, "Audio", join, "In2");
        let output = graph.add_node("Output", [0.0, 0.0]);
        graph.connect(join, "Audio", output, "Audio");
        let compiled = Arc::new(compile(&graph).expect("compiles"));
        let samples = HashMap::from([(String::from("a.wav"), pcm(1000)), (String::from("b.wav"), pcm(1000))]);
        let mut player = GraphPlayer::new(compiled, rate, &samples);
        let levels: Vec<f32> = (0..3500).map(|_| player.next_frame()[0]).collect();
        assert!((levels[500] - 0.25).abs() < 1e-4, "A plays at once: {}", levels[500]);
        assert!(levels[1500].abs() < 1e-4, "silence between A and B: {}", levels[1500]);
        assert!(levels[1990].abs() < 1e-4, "B has not started yet: {}", levels[1990]);
        assert!((levels[2500] - 0.25).abs() < 1e-4, "B starts two seconds in: {}", levels[2500]);
        assert!(levels[3200].abs() < 1e-4, "B finished: {}", levels[3200]);
    }

    #[test]
    fn cycles_are_rejected_and_parameters_are_listed() {
        let mut graph = SoundGraph::new();
        let a = graph.add_node("Add", [0.0, 0.0]);
        let b = graph.add_node("Add", [0.0, 0.0]);
        let split = graph.add_node("Splitter", [0.0, 0.0]);
        graph.connect(a, "Result", b, "A");
        graph.connect(b, "Result", split, "Input");
        graph.connect(split, "Out1", a, "A");
        let output = graph.nodes.iter().find(|node| node.kind == "Output").map(|node| node.id).expect("output");
        graph.connect(split, "Out2", output, "Volume");
        assert!(compile(&graph).unwrap_err().contains("feeds back"));

        let mut graph = SoundGraph::new();
        let parameter = graph.add_node("Parameter", [0.0, 0.0]);
        graph.set_value(parameter, "Name", NodeValue::Text(String::from("Pitch")));
        graph.set_value(parameter, "Default", NodeValue::Number(330.0));
        let oscillator = graph.nodes.iter().find(|node| node.kind == "Oscillator").map(|node| node.id).expect("oscillator");
        graph.connect(parameter, "Value", oscillator, "Frequency");
        let compiled = compile(&graph).expect("compiles");
        assert_eq!(compiled.parameters, vec![(String::from("Pitch"), 330.0)]);
    }

    #[test]
    fn dampening_presets_stay_bounded() {
        use crate::enums::{SOUND_DAMPENING_MODE, ShadeEnum, SoundDampeningMode};
        for item in SOUND_DAMPENING_MODE.items {
            let mode = SoundDampeningMode::from_value(item.value).expect("mode");
            let mut environment = crate::sound::environment::Environment::new(mode, RATE);
            let mut tail = 0.0;
            for index in 0..(RATE as usize) {
                let input = if index < 4800 { ((index as f32) * 0.05).sin() * 0.8 } else { 0.0 };
                let output = environment.process([input, input]);
                assert!(output[0].is_finite() && output[0].abs() < 4.0, "{} stays bounded", item.name);
                if index > 9600 {
                    tail += output[0].abs();
                }
            }
            let reverberant = crate::sound::environment::preset(mode).reverb_mix > 0.0;
            assert_eq!(tail > 1e-3, reverberant, "{} tail matches its reverb", item.name);
        }
    }
}
