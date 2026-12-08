use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const GRAPH_FORMAT: u32 = 1;
pub const GRAPH_EXTENSION: &str = "shad";
pub const NODE_EXTENSION: &str = "shadnode";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum NodeValue {
    Number(f32),
    Vector(Vec<f32>),
    Text(String),
}

impl NodeValue {
    pub fn components(&self) -> Option<Vec<f32>> {
        match self {
            NodeValue::Number(value) => Some(vec![*value]),
            NodeValue::Vector(values) => Some(values.clone()),
            NodeValue::Text(_) => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            NodeValue::Text(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GraphNode {
    pub id: u32,
    pub kind: String,
    #[serde(default)]
    pub position: [f32; 2],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, NodeValue>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Endpoint {
    pub node: u32,
    pub port: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Link {
    pub from: Endpoint,
    pub to: Endpoint,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GraphComment {
    pub id: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default = "GraphComment::default_color")]
    pub color: [f32; 3],
    #[serde(default)]
    pub position: [f32; 2],
    #[serde(default = "GraphComment::default_size")]
    pub size: [f32; 2],
}

impl GraphComment {
    pub const DEFAULT_COLOR: [f32; 3] = [0.42, 0.52, 0.66];
    pub const DEFAULT_SIZE: [f32; 2] = [320.0, 200.0];

    fn default_color() -> [f32; 3] {
        Self::DEFAULT_COLOR
    }

    fn default_size() -> [f32; 2] {
        Self::DEFAULT_SIZE
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum ShaderTarget {
    #[default]
    Surface,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ShaderGraph {
    pub format: u32,
    #[serde(default)]
    pub target: ShaderTarget,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<GraphComment>,
}

impl ShaderGraph {
    pub fn new() -> Self {
        let mut graph = Self { format: GRAPH_FORMAT, ..Self::default() };
        graph.add_node("SurfaceOutput", [420.0, 120.0]);
        graph
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let graph: Self = serde_json::from_slice(bytes).map_err(|error| format!("Invalid shader graph: {error}"))?;
        if graph.format > GRAPH_FORMAT {
            return Err(format!("Shader graph format {} is newer than this engine supports", graph.format));
        }
        Ok(graph)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn next_id(&self) -> u32 {
        self.nodes.iter().map(|node| node.id).max().unwrap_or(0) + 1
    }

    pub fn add_node(&mut self, kind: &str, position: [f32; 2]) -> u32 {
        let id = self.next_id();
        self.nodes.push(GraphNode { id, kind: kind.to_string(), position, values: BTreeMap::new() });
        id
    }

    pub fn remove_node(&mut self, id: u32) {
        self.nodes.retain(|node| node.id != id);
        self.links.retain(|link| link.from.node != id && link.to.node != id);
    }

    pub fn node(&self, id: u32) -> Option<&GraphNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn node_mut(&mut self, id: u32) -> Option<&mut GraphNode> {
        self.nodes.iter_mut().find(|node| node.id == id)
    }

    pub fn incoming(&self, node: u32, port: &str) -> Option<&Endpoint> {
        self.links.iter().find(|link| link.to.node == node && link.to.port == port).map(|link| &link.from)
    }

    pub fn connect(&mut self, from: Endpoint, to: Endpoint) {
        self.links.retain(|link| link.to != to);
        self.links.push(Link { from, to });
    }

    pub fn set_value(&mut self, node: u32, port: &str, value: NodeValue) {
        if let Some(node) = self.node_mut(node) {
            node.values.insert(port.to_string(), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shading::{NodeLibrary, compile};

    fn commented(mut graph: ShaderGraph) -> ShaderGraph {
        graph.comments.push(GraphComment { id: 1, title: String::from("Surface"), color: [0.9, 0.5, 0.2], position: [380.0, 60.0], size: [300.0, 240.0] });
        graph.comments.push(GraphComment { id: 2, title: String::new(), color: GraphComment::DEFAULT_COLOR, position: [-40.0, -20.0], size: GraphComment::DEFAULT_SIZE });
        graph
    }

    #[test]
    fn comments_round_trip_and_never_reach_the_compiler() {
        let plain = ShaderGraph::new();
        let json = plain.to_json();
        assert!(!json.contains("comments"), "graphs without comments save exactly as before");
        assert_eq!(ShaderGraph::parse(json.as_bytes()).unwrap().to_json(), json);
        let graph = commented(plain.clone());
        let saved = graph.to_json();
        assert!(saved.contains("\"comments\""));
        assert_eq!(ShaderGraph::parse(saved.as_bytes()).unwrap(), graph);
        let library = NodeLibrary::builtin();
        assert_eq!(compile(&graph, &library).unwrap(), compile(&plain, &library).unwrap());
    }

    #[test]
    fn comment_fields_have_defaults() {
        let graph = ShaderGraph::parse(br#"{"format":1,"nodes":[],"links":[],"comments":[{"id":3}]}"#).unwrap();
        let expected = GraphComment { id: 3, title: String::new(), color: GraphComment::DEFAULT_COLOR, position: [0.0, 0.0], size: GraphComment::DEFAULT_SIZE };
        assert_eq!(graph.comments, vec![expected]);
        let old = ShaderGraph::parse(br#"{"format":1,"nodes":[{"id":1,"kind":"SurfaceOutput","position":[0.0,0.0]}],"links":[]}"#).unwrap();
        assert!(old.comments.is_empty());
    }
}
