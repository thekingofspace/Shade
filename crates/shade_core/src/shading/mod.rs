pub mod compile;
pub mod graph;
pub mod nodes;
pub mod parameters;
pub mod post;
pub mod reference;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crossbeam_channel::{Receiver, Sender, unbounded};

pub use compile::{CODE_TEMPLATE, CompiledShader, MAX_TEXTURES, MEDIUM_TEMPLATE, TEXTURE_NAME, compile, compile_code};

pub const CODE_EXTENSION: &str = "shadcode";
pub use graph::{Endpoint, GRAPH_EXTENSION, GraphComment, GraphNode, Link, NODE_EXTENSION, NodeValue, ShaderGraph};
pub use nodes::{NodeDef, NodeLibrary, PortDef, ValueType};

pub const NODE_FOLDER: &str = "shaders/nodes";

pub fn library_for(project_root: Option<&Path>) -> (NodeLibrary, Vec<String>) {
    let mut library = NodeLibrary::builtin();
    let problems = project_root.map(|root| library.load_custom(&root.join(NODE_FOLDER))).unwrap_or_default();
    (library, problems)
}

pub fn compile_file(path: &Path, project_root: Option<&Path>) -> Result<CompiledShader, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if path.extension().and_then(|extension| extension.to_str()) == Some(CODE_EXTENSION) {
        let source = String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
        return compile_code(&source).map_err(|error| format!("{}: {error}", path.display()));
    }
    let graph = ShaderGraph::parse(&bytes)?;
    let (library, _) = library_for(project_root);
    compile(&graph, &library).map_err(|error| format!("{}: {error}", path.display()))
}

enum Entry {
    Loading,
    Ready { shader: Arc<CompiledShader>, modified: Option<SystemTime> },
    Failed { message: String, modified: Option<SystemTime> },
}

pub struct ShaderLibrary {
    entries: HashMap<PathBuf, Entry>,
    sender: Sender<(PathBuf, Option<SystemTime>, Result<CompiledShader, String>)>,
    receiver: Receiver<(PathBuf, Option<SystemTime>, Result<CompiledShader, String>)>,
    errors: Vec<String>,
}

impl Default for ShaderLibrary {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self { entries: HashMap::new(), sender, receiver, errors: Vec::new() }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    crate::vfs::modified(path)
}

impl ShaderLibrary {
    pub fn get(&mut self, path: &Path, project_root: Option<&Path>) -> Option<Arc<CompiledShader>> {
        match self.entries.get(path) {
            Some(Entry::Ready { shader, .. }) => return Some(shader.clone()),
            Some(Entry::Loading | Entry::Failed { .. }) => return None,
            None => {}
        }
        self.entries.insert(path.to_path_buf(), Entry::Loading);
        let sender = self.sender.clone();
        let path = path.to_path_buf();
        let root = project_root.map(Path::to_path_buf);
        crate::tasks::spawn_blocking(move || {
            let stamp = modified(&path);
            let result = compile_file(&path, root.as_deref());
            let _ = sender.send((path, stamp, result));
        });
        None
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for (path, stamp, result) in self.receiver.try_iter().collect::<Vec<_>>() {
            changed = true;
            let entry = match result {
                Ok(shader) => Entry::Ready { shader: Arc::new(shader), modified: stamp },
                Err(message) => {
                    self.errors.push(message.clone());
                    Entry::Failed { message, modified: stamp }
                }
            };
            self.entries.insert(path, entry);
        }
        changed
    }

    pub fn refresh_changed(&mut self) {
        self.entries.retain(|path, entry| match entry {
            Entry::Loading => true,
            Entry::Ready { modified: stamp, .. } | Entry::Failed { modified: stamp, .. } => modified(path) == *stamp,
        });
    }

    pub fn invalidate(&mut self, path: &Path) {
        if !matches!(self.entries.get(path), Some(Entry::Loading)) {
            self.entries.remove(path);
        }
    }

    pub fn error_for(&self, path: &Path) -> Option<&str> {
        match self.entries.get(path) {
            Some(Entry::Failed { message, .. }) => Some(message),
            _ => None,
        }
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
}
