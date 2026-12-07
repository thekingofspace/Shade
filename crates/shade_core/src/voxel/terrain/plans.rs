use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

use super::compile::{CompileError, compile};
use super::graph::TerrainGraph;
use super::plan::TerrainPlan;

#[derive(Clone)]
pub enum PlanState {
    Loading,
    Ready(Arc<TerrainPlan>, u64),
    Failed(CompileError, u64),
}

#[derive(Clone)]
enum Slot {
    Loading,
    Ready(Arc<TerrainPlan>, u64),
    Failed(CompileError, u64),
}

static SLOTS: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static OVERRIDES: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    REVISION.fetch_add(1, Ordering::Relaxed)
}

pub fn load_graph(path: &Path) -> Result<TerrainGraph, CompileError> {
    let bytes = crate::pack::read(path).map_err(|error| CompileError { node: None, message: format!("{}: {error}", path.display()) })?;
    TerrainGraph::parse(&bytes).map_err(|message| CompileError { node: None, message })
}

pub fn compile_file(path: &Path) -> Result<Arc<TerrainPlan>, CompileError> {
    let graph = load_graph(path)?;
    compile(&graph).map(Arc::new)
}

fn state_of(slot: &Slot) -> PlanState {
    match slot {
        Slot::Loading => PlanState::Loading,
        Slot::Ready(plan, revision) => PlanState::Ready(plan.clone(), *revision),
        Slot::Failed(error, revision) => PlanState::Failed(error.clone(), *revision),
    }
}

pub fn request(path: &Path) -> PlanState {
    if let Some(slot) = OVERRIDES.lock().get(path) {
        return state_of(slot);
    }
    let mut slots = SLOTS.lock();
    if let Some(slot) = slots.get(path) {
        return state_of(slot);
    }
    slots.insert(path.to_path_buf(), Slot::Loading);
    drop(slots);
    let path = path.to_path_buf();
    crate::tasks::spawn_blocking(move || {
        let slot = match compile_file(&path) {
            Ok(plan) => Slot::Ready(plan, next_revision()),
            Err(error) => Slot::Failed(error, next_revision()),
        };
        SLOTS.lock().insert(path, slot);
    });
    PlanState::Loading
}

pub fn load_blocking(path: &Path) -> Result<(Arc<TerrainPlan>, u64), CompileError> {
    if let Some(slot) = OVERRIDES.lock().get(path).cloned() {
        return match slot {
            Slot::Ready(plan, revision) => Ok((plan, revision)),
            Slot::Failed(error, _) => Err(error),
            Slot::Loading => Err(CompileError { node: None, message: String::from("still compiling") }),
        };
    }
    if let Some(Slot::Ready(plan, revision)) = SLOTS.lock().get(path).cloned() {
        return Ok((plan, revision));
    }
    let result = compile_file(path);
    let revision = next_revision();
    let mut slots = SLOTS.lock();
    match result {
        Ok(plan) => {
            slots.insert(path.to_path_buf(), Slot::Ready(plan.clone(), revision));
            Ok((plan, revision))
        }
        Err(error) => {
            slots.insert(path.to_path_buf(), Slot::Failed(error.clone(), revision));
            Err(error)
        }
    }
}

pub fn set_override(path: &Path, result: Result<Arc<TerrainPlan>, CompileError>) {
    let revision = next_revision();
    let slot = match result {
        Ok(plan) => Slot::Ready(plan, revision),
        Err(error) => Slot::Failed(error, revision),
    };
    OVERRIDES.lock().insert(path.to_path_buf(), slot);
}

pub fn clear_override(path: &Path) {
    if OVERRIDES.lock().remove(path).is_some() {
        SLOTS.lock().remove(path);
    }
}

pub fn reload(path: &Path) {
    SLOTS.lock().remove(path);
}

pub fn reload_all() {
    SLOTS.lock().retain(|_, slot| matches!(slot, Slot::Loading));
}
