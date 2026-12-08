use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use crate::shading::{Endpoint, GraphComment, GraphNode, Link, NodeValue};

pub const TERRAIN_GRAPH_FORMAT: u32 = 1;
pub const TERRAIN_GRAPH_EXTENSION: &str = "shadterrain";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TerrainGraph {
    pub format: u32,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<GraphComment>,
}

impl TerrainGraph {
    pub fn empty() -> Self {
        Self { format: TERRAIN_GRAPH_FORMAT, ..Self::default() }
    }

    pub fn new() -> Self {
        let mut graph = Self::empty();
        let noise = graph.add_node("FBM", [40.0, 60.0]);
        graph.set_value(noise, "Scale", NodeValue::Number(160.0));
        let amplitude = graph.add_node("Multiply", [300.0, 60.0]);
        graph.set_value(amplitude, "B", NodeValue::Number(24.0));
        let ground = graph.add_node("Heightfield", [520.0, 60.0]);
        let grass = graph.add_node("Material", [520.0, 260.0]);
        graph.set_value(grass, "Color", NodeValue::Vector(vec![0.3, 0.5, 0.2]));
        let output = graph.add_node("Terrain Output", [800.0, 120.0]);
        graph.connect(noise, "Value", amplitude, "A");
        graph.connect(amplitude, "Result", ground, "Height");
        graph.connect(ground, "Shape", output, "Density");
        graph.connect(grass, "Material", output, "Material");
        graph
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let graph: Self = serde_json::from_slice(bytes).map_err(|error| format!("Invalid terrain graph: {error}"))?;
        if graph.format > TERRAIN_GRAPH_FORMAT {
            return Err(format!("Terrain graph format {} is newer than this engine supports", graph.format));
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

    pub fn set_number(&mut self, node: u32, key: &str, value: f32) {
        self.set_value(node, key, NodeValue::Number(value));
    }

    pub fn set_vector(&mut self, node: u32, key: &str, value: [f32; 3]) {
        self.set_value(node, key, NodeValue::Vector(value.to_vec()));
    }

    pub fn set_text(&mut self, node: u32, key: &str, value: &str) {
        self.set_value(node, key, NodeValue::Text(value.to_string()));
    }

    pub fn node_label(&self, id: u32) -> String {
        match self.nodes.iter().find(|node| node.id == id) {
            Some(node) => format!("{} (#{id})", node.kind),
            None => format!("node #{id}"),
        }
    }
}
