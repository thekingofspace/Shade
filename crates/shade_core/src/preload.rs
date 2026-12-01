use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use mlua::{Function, MultiValue, Thread, Value};
use parking_lot::Mutex;

use crate::instance::classes::RENDERED_STORAGE;
use crate::instance::parts::BasePartState;
use crate::instance::sound::SoundState;
use crate::instance::{AssetFilter, Instance, Variant, WeakInstance};
use crate::mesh::{MeshData, ModelData};
use crate::scripting::scheduler::{Pending, ResumeArgs, SchedulerRemote};
use crate::sound::Pcm;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemState {
    #[default]
    Ready,
    Pending,
    Failed,
}

impl ItemState {
    pub fn and(self, other: ItemState) -> ItemState {
        match (self, other) {
            (Self::Pending, _) | (_, Self::Pending) => Self::Pending,
            (Self::Failed, _) | (_, Self::Failed) => Self::Failed,
            _ => Self::Ready,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreloadStatus {
    pub ready: usize,
    pub pending: usize,
    pub failed: usize,
}

impl PreloadStatus {
    pub fn add(&mut self, state: ItemState) {
        match state {
            ItemState::Ready => self.ready += 1,
            ItemState::Pending => self.pending += 1,
            ItemState::Failed => self.failed += 1,
        }
    }

    pub fn state(&self) -> ItemState {
        if self.pending > 0 {
            ItemState::Pending
        } else if self.failed > 0 {
            ItemState::Failed
        } else {
            ItemState::Ready
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Image,
    Mesh,
    Font,
    Audio,
    Shader,
}

pub fn asset_kind(path: &str) -> Option<AssetKind> {
    [
        (AssetFilter::Mesh, AssetKind::Mesh),
        (AssetFilter::Image, AssetKind::Image),
        (AssetFilter::Font, AssetKind::Font),
        (AssetFilter::Audio, AssetKind::Audio),
        (AssetFilter::Shader, AssetKind::Shader),
    ]
    .into_iter()
    .find(|(filter, _)| filter.accepts(path))
    .map(|(_, kind)| kind)
}

pub fn normalize(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    path.trim_start_matches("./").trim_start_matches('/').to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TargetKey {
    Instance(usize),
    Asset(String),
}

#[derive(Clone)]
pub enum Target {
    Instance(Instance),
    Asset(String),
}

impl Target {
    pub fn key(&self) -> TargetKey {
        match self {
            Self::Instance(instance) => TargetKey::Instance(instance.ptr_id()),
            Self::Asset(path) => TargetKey::Asset(path.clone()),
        }
    }
}

struct Waiter {
    target: Option<TargetKey>,
    remote: SchedulerRemote,
    thread: Thread,
    guard: Arc<AtomicBool>,
}

impl Waiter {
    fn finish(self, ready: bool) {
        let args = ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Bool(ready)]));
        self.remote.resume_pending(Pending::resume(self.thread, args).guarded(self.guard));
    }
}

pub struct BatchItem {
    pub key: TargetKey,
    pub value: Value,
    pub label: String,
}

struct Batch {
    id: u64,
    items: Vec<(BatchItem, Option<bool>)>,
    callback: Option<Function>,
    remote: SchedulerRemote,
    thread: Thread,
    guard: Arc<AtomicBool>,
}

pub const LOADED: &str = "Loaded";
pub const FAILED: &str = "Failed";

struct Notice {
    remote: SchedulerRemote,
    pending: Pending,
}

impl Notice {
    fn send(self) {
        self.remote.resume_pending(self.pending);
    }
}

fn callback_notice(callback: &Option<Function>, remote: &SchedulerRemote, item: &BatchItem, loaded: bool, message: Option<String>) -> Option<Notice> {
    let callback = callback.clone()?;
    let mut values = vec![item.value.clone()];
    let status = if loaded { LOADED } else { FAILED };
    let message = message.or_else(|| (!loaded).then(|| format!("{} could not be loaded", item.label)));
    let args = ResumeArgs::Callback(Box::new(move |lua| {
        values.push(Value::String(lua.create_string(status)?));
        if let Some(message) = message {
            values.push(Value::String(lua.create_string(&message)?));
        }
        Ok(MultiValue::from_vec(values))
    }));
    Some(Notice { remote: remote.clone(), pending: Pending::call(callback, args) })
}

impl Batch {
    fn update(&mut self, state_of: impl Fn(&TargetKey) -> Option<ItemState>, notices: &mut Vec<Notice>) -> Option<bool> {
        for (item, done) in &mut self.items {
            if done.is_some() {
                continue;
            }
            let loaded = match state_of(&item.key) {
                Some(ItemState::Pending) => continue,
                Some(ItemState::Ready) => true,
                Some(ItemState::Failed) => false,
                None => {
                    notices.extend(callback_notice(&self.callback, &self.remote, item, false, Some(format!("{} was unpreloaded before it loaded", item.label))));
                    *done = Some(false);
                    continue;
                }
            };
            notices.extend(callback_notice(&self.callback, &self.remote, item, loaded, None));
            *done = Some(loaded);
        }
        self.items.iter().all(|(_, done)| done.is_some()).then(|| self.items.iter().all(|(_, done)| *done == Some(true)))
    }

    fn finish(self, ready: bool, notices: &mut Vec<Notice>) {
        let args = ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Bool(ready)]));
        notices.push(Notice { remote: self.remote, pending: Pending::resume(self.thread, args).guarded(self.guard) });
    }

    fn expire(self, notices: &mut Vec<Notice>) {
        for (item, done) in &self.items {
            if done.is_none() {
                notices.extend(callback_notice(&self.callback, &self.remote, item, false, Some(format!("{} did not load before the timeout", item.label))));
            }
        }
        self.finish(false, notices);
    }
}

#[derive(Default)]
struct Entry {
    storage: WeakInstance,
    targets: Vec<(Target, ItemState)>,
    status: PreloadStatus,
    fresh: bool,
    used: bool,
    waiters: Vec<Waiter>,
    batches: Vec<Batch>,
}

static ENTRIES: LazyLock<Mutex<HashMap<usize, Entry>>> = LazyLock::new(Default::default);
static NEXT_BATCH: AtomicU64 = AtomicU64::new(1);
static RENDERING: AtomicBool = AtomicBool::new(false);
static CHECK_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn mark_rendering() {
    RENDERING.store(true, Ordering::Release);
}

pub fn rendering() -> bool {
    RENDERING.load(Ordering::Acquire)
}

pub fn needs_check() -> bool {
    CHECK_REQUESTED.swap(false, Ordering::AcqRel)
        || ENTRIES.lock().values().any(|entry| !entry.waiters.is_empty() || !entry.batches.is_empty() || !entry.fresh || entry.status.pending > 0)
}

fn entry<'a>(entries: &'a mut HashMap<usize, Entry>, storage: &Instance, stale: &mut Vec<Entry>) -> &'a mut Entry {
    let slot = entries.entry(storage.ptr_id()).or_default();
    if slot.storage.upgrade().as_ref() != Some(storage) {
        stale.push(std::mem::replace(slot, Entry { storage: storage.downgrade(), ..Entry::default() }));
    }
    slot
}

fn release(stale: Vec<Entry>) {
    let mut notices = Vec::new();
    for mut entry in stale {
        for waiter in entry.waiters.drain(..) {
            waiter.finish(false);
        }
        for batch in entry.batches.drain(..) {
            batch.expire(&mut notices);
        }
    }
    for notice in notices {
        notice.send();
    }
}

pub fn add(storage: &Instance, target: Target) -> TargetKey {
    let key = target.key();
    let mut stale = Vec::new();
    let duplicate = {
        let mut entries = ENTRIES.lock();
        let entry = entry(&mut entries, storage, &mut stale);
        entry.fresh = false;
        entry.used = true;
        if entry.targets.iter().any(|(existing, _)| existing.key() == key) {
            Some(target)
        } else {
            entry.targets.push((target, ItemState::Pending));
            None
        }
    };
    drop(duplicate);
    release(stale);
    key
}

pub fn remove(storage: &Instance, key: &TargetKey) -> bool {
    let mut stale = Vec::new();
    let (removed, released) = {
        let mut entries = ENTRIES.lock();
        let entry = entry(&mut entries, storage, &mut stale);
        let (removed, kept): (Vec<(Target, ItemState)>, Vec<(Target, ItemState)>) = entry.targets.drain(..).partition(|(target, _)| target.key() == *key);
        entry.targets = kept;
        let (released, waiting): (Vec<Waiter>, Vec<Waiter>) = entry.waiters.drain(..).partition(|waiter| waiter.target.as_ref() == Some(key));
        entry.waiters = waiting;
        entry.fresh = false;
        (removed, released)
    };
    for waiter in released {
        waiter.finish(false);
    }
    CHECK_REQUESTED.store(true, Ordering::Release);
    release(stale);
    !removed.is_empty()
}

pub fn targets(storage: &Instance) -> Vec<Target> {
    let (live, destroyed) = {
        let mut entries = ENTRIES.lock();
        let Some(entry) = entries.get_mut(&storage.ptr_id()).filter(|entry| entry.storage.upgrade().as_ref() == Some(storage)) else {
            return Vec::new();
        };
        let (destroyed, kept): (Vec<(Target, ItemState)>, Vec<(Target, ItemState)>) =
            entry.targets.drain(..).partition(|(target, _)| matches!(target, Target::Instance(instance) if instance.is_destroyed()));
        entry.targets = kept;
        (entry.targets.iter().map(|(target, _)| target.clone()).collect::<Vec<_>>(), destroyed)
    };
    drop(destroyed);
    live
}

pub fn wait(storage: &Instance, target: Option<TargetKey>, remote: SchedulerRemote, thread: Thread, guard: Arc<AtomicBool>) -> Option<bool> {
    if !rendering() {
        return Some(true);
    }
    let mut stale = Vec::new();
    let known = {
        let mut entries = ENTRIES.lock();
        let entry = entry(&mut entries, storage, &mut stale);
        let known = target.as_ref().is_none_or(|key| entry.targets.iter().any(|(existing, _)| existing.key() == *key));
        if known {
            entry.used = true;
            entry.waiters.push(Waiter { target, remote, thread, guard });
        }
        known
    };
    release(stale);
    (!known).then_some(false)
}

fn settle(batch: Batch, ready: bool, notices: &mut Vec<Notice>) -> Option<bool> {
    if batch.callback.is_none() {
        return Some(ready);
    }
    batch.finish(ready, notices);
    None
}

pub fn wait_batch(storage: &Instance, items: Vec<BatchItem>, callback: Option<Function>, remote: SchedulerRemote, thread: Thread, guard: Arc<AtomicBool>) -> (u64, Option<bool>) {
    let id = NEXT_BATCH.fetch_add(1, Ordering::Relaxed);
    let mut batch = Batch { id, items: items.into_iter().map(|item| (item, None)).collect(), callback, remote, thread, guard };
    let mut notices = Vec::new();
    if !rendering() {
        let state_of = |_: &TargetKey| Some(ItemState::Ready);
        let ready = batch.update(state_of, &mut notices).unwrap_or(true);
        let finished = settle(batch, ready, &mut notices);
        for notice in notices {
            notice.send();
        }
        return (id, finished);
    }
    let mut stale = Vec::new();
    let finished = {
        let mut entries = ENTRIES.lock();
        let entry = entry(&mut entries, storage, &mut stale);
        entry.used = true;
        entry.fresh = false;
        let targets = &entry.targets;
        let state_of = |key: &TargetKey| targets.iter().find(|(target, _)| target.key() == *key).map(|(_, state)| *state);
        match batch.update(state_of, &mut notices) {
            Some(ready) => settle(batch, ready, &mut notices),
            None => {
                entry.batches.push(batch);
                None
            }
        }
    };
    CHECK_REQUESTED.store(true, Ordering::Release);
    for notice in notices {
        notice.send();
    }
    release(stale);
    (id, finished)
}

pub fn expire_batch(storage: &Instance, id: u64) {
    let expired = {
        let mut entries = ENTRIES.lock();
        entries.get_mut(&storage.ptr_id()).and_then(|entry| entry.batches.iter().position(|batch| batch.id == id).map(|index| entry.batches.remove(index)))
    };
    let mut notices = Vec::new();
    if let Some(batch) = expired {
        batch.expire(&mut notices);
    }
    for notice in notices {
        notice.send();
    }
}

pub fn storages(active: Option<&Instance>) -> Vec<(Instance, bool)> {
    let active = active.and_then(|game| crate::instance::game::get_service(game, RENDERED_STORAGE.name));
    let (live, dropped) = {
        let mut entries = ENTRIES.lock();
        let dead: Vec<usize> = entries
            .iter()
            .filter(|(_, entry)| entry.storage.upgrade().is_none_or(|storage| storage.is_destroyed()))
            .map(|(key, _)| *key)
            .collect();
        let dropped: Vec<Entry> = dead.into_iter().filter_map(|key| entries.remove(&key)).collect();
        let live: Vec<Instance> = entries.values().filter(|entry| entry.used).filter_map(|entry| entry.storage.upgrade()).collect();
        (live, dropped)
    };
    release(dropped);
    let mut storages: Vec<(Instance, bool)> = active.into_iter().map(|storage| (storage, true)).collect();
    for storage in live {
        if !storages.iter().any(|(known, _)| *known == storage) {
            storages.push((storage, false));
        }
    }
    storages
}

pub fn publish(storage: &Instance, status: PreloadStatus, states: &HashMap<TargetKey, ItemState>) {
    let mut stale = Vec::new();
    let finished = {
        let mut entries = ENTRIES.lock();
        let entry = entry(&mut entries, storage, &mut stale);
        entry.status = status;
        entry.fresh = true;
        for (target, state) in &mut entry.targets {
            if let Some(found) = states.get(&target.key()) {
                *state = *found;
            }
        }
        let mut finished = Vec::new();
        let mut kept = Vec::new();
        for waiter in entry.waiters.drain(..) {
            let outcome = match &waiter.target {
                None => (status.pending == 0).then_some(true),
                Some(key) => match entry.targets.iter().find(|(target, _)| target.key() == *key).map(|(_, state)| *state) {
                    Some(ItemState::Pending) => None,
                    Some(ItemState::Ready) => Some(true),
                    Some(ItemState::Failed) | None => Some(false),
                },
            };
            match outcome {
                Some(ready) => finished.push((waiter, ready)),
                None => kept.push(waiter),
            }
        }
        entry.waiters = kept;
        let targets = &entry.targets;
        let state_of = |key: &TargetKey| targets.iter().find(|(target, _)| target.key() == *key).map(|(_, state)| *state);
        let mut notices = Vec::new();
        let mut waiting = Vec::new();
        for mut batch in entry.batches.drain(..) {
            if batch.guard.load(Ordering::Acquire) {
                continue;
            }
            match batch.update(state_of, &mut notices) {
                Some(ready) => batch.finish(ready, &mut notices),
                None => waiting.push(batch),
            }
        }
        entry.batches = waiting;
        (finished, notices)
    };
    let (finished, notices) = finished;
    for notice in notices {
        notice.send();
    }
    for (waiter, ready) in finished {
        waiter.finish(ready);
    }
    release(stale);
}

pub fn status(storage: &Instance) -> (PreloadStatus, bool) {
    if !rendering() {
        return (PreloadStatus::default(), true);
    }
    CHECK_REQUESTED.store(true, Ordering::Release);
    let entries = ENTRIES.lock();
    match entries.get(&storage.ptr_id()).filter(|entry| entry.storage.upgrade().as_ref() == Some(storage)) {
        Some(entry) => (entry.status, entry.fresh),
        None => (PreloadStatus::default(), false),
    }
}

pub fn target_state(storage: &Instance, key: &TargetKey) -> Option<ItemState> {
    if !rendering() {
        return Some(ItemState::Ready);
    }
    CHECK_REQUESTED.store(true, Ordering::Release);
    let entries = ENTRIES.lock();
    let entry = entries.get(&storage.ptr_id()).filter(|entry| entry.storage.upgrade().as_ref() == Some(storage))?;
    entry.targets.iter().find(|(target, _)| target.key() == *key).map(|(_, state)| *state)
}

type ColliderKey = (usize, String, [u32; 3], bool, Option<u16>);

#[derive(Default)]
struct Pins {
    meshes: HashMap<String, Arc<MeshData>>,
    models: HashMap<PathBuf, Arc<ModelData>>,
    audio: HashMap<PathBuf, Arc<Pcm>>,
    colliders: HashSet<ColliderKey>,
}

static PINS: LazyLock<Mutex<Pins>> = LazyLock::new(Default::default);

pub fn pinned_meshes() -> Vec<String> {
    let mut ids: Vec<String> = PINS.lock().meshes.keys().cloned().collect();
    ids.sort();
    ids
}

pub fn pinned_audio() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = PINS.lock().audio.keys().cloned().collect();
    paths.sort();
    paths
}

pub enum ModelState {
    Ready(Arc<ModelData>),
    Pending,
    Failed,
}

pub struct PinSet {
    previous: Pins,
    next: Pins,
}

impl PinSet {
    pub fn begin() -> Self {
        Self { previous: std::mem::take(&mut *PINS.lock()), next: Pins::default() }
    }

    pub fn commit(self) {
        let PinSet { previous, next } = self;
        *PINS.lock() = next;
        drop(previous);
    }

    fn load_model(&mut self, full: &Path, pin: bool) -> ModelState {
        if let Some(model) = self.next.models.get(full) {
            return ModelState::Ready(model.clone());
        }
        let model = self.previous.models.get(full).cloned().or_else(|| crate::mesh::request(full));
        match model {
            Some(model) => {
                if pin {
                    self.next.models.insert(full.to_path_buf(), model.clone());
                }
                ModelState::Ready(model)
            }
            None if crate::mesh::failure(full).is_some() => ModelState::Failed,
            None => ModelState::Pending,
        }
    }

    pub fn model(&mut self, path: &str, assets: Option<&Path>) -> ModelState {
        let Some(assets) = assets else {
            return ModelState::Failed;
        };
        let (file, _) = crate::mesh::split_mesh_id(path);
        self.load_model(&assets.join(file), true)
    }

    pub fn mesh(&mut self, mesh_id: &str, assets: Option<&Path>) -> ItemState {
        let mesh_id = mesh_id.trim();
        if mesh_id.is_empty() || self.next.meshes.contains_key(mesh_id) {
            return ItemState::Ready;
        }
        if let Some(data) = self.previous.meshes.get(mesh_id).cloned().or_else(|| crate::mesh::registered_mesh(mesh_id)) {
            self.next.meshes.insert(mesh_id.to_string(), data);
            return ItemState::Ready;
        }
        if mesh_id.starts_with(crate::editable::mesh::PREFIX) {
            return ItemState::Failed;
        }
        let Some(assets) = assets else {
            return ItemState::Failed;
        };
        let (file, name) = crate::mesh::split_mesh_id(mesh_id);
        match self.load_model(&assets.join(file), false) {
            ModelState::Ready(model) => match crate::mesh::resolve_mesh(&model, name) {
                Some(data) => {
                    crate::mesh::register_mesh(mesh_id, &data);
                    self.next.meshes.insert(mesh_id.to_string(), data);
                    ItemState::Ready
                }
                None => ItemState::Failed,
            },
            ModelState::Pending => ItemState::Pending,
            ModelState::Failed => ItemState::Failed,
        }
    }

    pub fn audio(&mut self, path: &str, assets: Option<&Path>) -> ItemState {
        let path = path.trim();
        if path.is_empty() {
            return ItemState::Ready;
        }
        let Some(assets) = assets else {
            return ItemState::Failed;
        };
        let full = assets.join(path);
        if self.next.audio.contains_key(&full) {
            return ItemState::Ready;
        }
        match self.previous.audio.get(&full).cloned().or_else(|| crate::sound::request_pcm(&full)) {
            Some(pcm) => {
                self.next.audio.insert(full, pcm);
                ItemState::Ready
            }
            None if crate::sound::audio_failure(&full).is_some() => ItemState::Failed,
            None => ItemState::Pending,
        }
    }

    fn collider(&mut self, part: &Instance, state: &BasePartState) {
        let size = [state.size.x.to_bits(), state.size.y.to_bits(), state.size.z.to_bits()];
        let detail = crate::nanite::collision_detail(part);
        let key = (part.ptr_id(), state.mesh_id.clone(), size, state.anchored, detail);
        if self.previous.colliders.remove(&key) || self.next.colliders.contains(&key) {
            self.next.colliders.insert(key);
            return;
        }
        crate::physics::warm_mesh_collider(state, detail);
        self.next.colliders.insert(key);
    }
}

fn prepare_resident(pins: &mut PinSet, instance: &Instance, assets: Option<&Path>) -> Option<ItemState> {
    if instance.is_a("MeshPart") {
        let mesh_id = instance.with_state(|state: &BasePartState| state.mesh_id.clone())?;
        if mesh_id.trim().is_empty() {
            return None;
        }
        let state = pins.mesh(&mesh_id, assets);
        if state == ItemState::Ready
            && let Some(part) = instance.with_state(|state: &BasePartState| state.clone())
        {
            pins.collider(instance, &part);
        }
        return Some(state);
    }
    if instance.is_a("Sound") || instance.is_a("SoundEmitter") {
        let sound = instance.with_state(|state: &SoundState| state.sound_id.clone())?;
        return (!sound.trim().is_empty()).then(|| pins.audio(&sound, assets));
    }
    None
}

pub trait Preparer {
    fn instance(&mut self, instance: &Instance) -> Option<ItemState>;
    fn asset(&mut self, path: &str, kind: AssetKind, pins: &mut PinSet) -> ItemState;
}

pub struct ResidentOnly;

impl Preparer for ResidentOnly {
    fn instance(&mut self, _: &Instance) -> Option<ItemState> {
        None
    }

    fn asset(&mut self, _: &str, _: AssetKind, _: &mut PinSet) -> ItemState {
        ItemState::Ready
    }
}

pub struct Scan {
    pub status: PreloadStatus,
    pub targets: HashMap<TargetKey, ItemState>,
}

fn scan_tree(root: &Instance, assets: Option<&Path>, pins: &mut PinSet, preparer: &mut impl Preparer, visited: &mut HashSet<usize>, total: &mut PreloadStatus) -> ItemState {
    let mut own = PreloadStatus::default();
    for instance in std::iter::once(root.clone()).chain(root.descendants()) {
        let resident = prepare_resident(pins, &instance, assets);
        let drawn = preparer.instance(&instance);
        let state = match (resident, drawn) {
            (None, None) => continue,
            (resident, drawn) => resident.unwrap_or_default().and(drawn.unwrap_or_default()),
        };
        own.add(state);
        if visited.insert(instance.ptr_id()) {
            total.add(state);
        }
    }
    own.state()
}

fn scan_asset(path: &str, assets: Option<&Path>, pins: &mut PinSet, preparer: &mut impl Preparer) -> ItemState {
    let Some(kind) = asset_kind(path) else {
        return ItemState::Failed;
    };
    let resident = match kind {
        AssetKind::Mesh if crate::mesh::split_mesh_id(path).1.is_some() => pins.mesh(path, assets),
        AssetKind::Mesh => match pins.model(path, assets) {
            ModelState::Ready(model) => {
                let (file, _) = crate::mesh::split_mesh_id(path);
                model
                    .meshes
                    .iter()
                    .map(|mesh| pins.mesh(&crate::mesh::mesh_id(file, &mesh.name), assets))
                    .fold(ItemState::Ready, ItemState::and)
            }
            ModelState::Pending => ItemState::Pending,
            ModelState::Failed => ItemState::Failed,
        },
        AssetKind::Audio => pins.audio(path, assets),
        AssetKind::Image | AssetKind::Font | AssetKind::Shader => ItemState::Ready,
    };
    if resident != ItemState::Ready {
        return resident;
    }
    preparer.asset(path, kind, pins)
}

pub fn scan(storage: &Instance, contents: bool, assets: Option<&Path>, pins: &mut PinSet, preparer: &mut impl Preparer) -> Scan {
    let mut visited = HashSet::new();
    let mut status = PreloadStatus::default();
    let mut states = HashMap::new();
    if contents {
        scan_tree(storage, assets, pins, preparer, &mut visited, &mut status);
    }
    for target in targets(storage) {
        let state = match &target {
            Target::Instance(instance) => scan_tree(instance, assets, pins, preparer, &mut visited, &mut status),
            Target::Asset(path) => {
                let state = scan_asset(path, assets, pins, preparer);
                status.add(state);
                state
            }
        };
        states.insert(target.key(), state);
    }
    Scan { status, targets: states }
}

pub fn refresh(game: &Instance, assets: Option<&Path>) -> PreloadStatus {
    let Some(storage) = crate::instance::game::get_service(game, RENDERED_STORAGE.name) else {
        return PreloadStatus::default();
    };
    let mut pins = PinSet::begin();
    let scanned = scan(&storage, true, assets, &mut pins, &mut ResidentOnly);
    pins.commit();
    scanned.status
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel};
    use bevy::math::Vec3;

    fn wedge() -> Arc<MeshData> {
        Arc::new(MeshData {
            positions: vec![[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            uvs: vec![[0.0, 0.0]; 4],
            indices: vec![0, 1, 2, 0, 1, 3, 1, 2, 3, 2, 0, 3],
            size: Vec3::new(2.0, 1.0, 2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        })
    }

    static SERIAL: Mutex<()> = Mutex::new(());

    fn mesh_part(id: &str, parent: &Instance) -> Instance {
        let part = Instance::new("MeshPart").unwrap();
        part.set_property("MeshId", Variant::String(id.to_string())).unwrap();
        part.set_parent(Some(parent)).unwrap();
        part
    }

    #[test]
    fn rendered_storage_keeps_meshes_resident_until_they_leave() {
        let _serial = SERIAL.lock();
        let game = DataModel::new(None);
        let storage = game.rendered_storage().unwrap().instance().clone();
        let id = "preload-test/Crate.fbx#Crate";
        let data = wedge();
        let pointer = Arc::as_ptr(&data);
        crate::mesh::register_mesh(id, &data);
        let part = mesh_part(id, &storage);

        let status = refresh(game.instance(), None);
        assert_eq!(status, PreloadStatus { ready: 1, pending: 0, failed: 0 });
        assert!(pinned_meshes().contains(&id.to_string()));
        drop(data);
        for _ in 0..3 {
            refresh(game.instance(), None);
        }
        let resident = crate::mesh::registered_mesh(id).expect("the pinned mesh stays registered");
        assert_eq!(Arc::as_ptr(&resident), pointer, "the same data is reused instead of being loaded again");
        let copy = part.clone_instance().unwrap();
        copy.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        assert_eq!(copy.get_property("MeshId").unwrap(), Variant::String(id.to_string()));
        drop(resident);

        part.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        let status = refresh(game.instance(), None);
        assert_eq!(status, PreloadStatus::default());
        assert!(!pinned_meshes().contains(&id.to_string()), "leaving RenderedStorage releases the pin");
    }

    #[test]
    fn preloaded_instances_pin_until_unpreloaded() {
        let _serial = SERIAL.lock();
        let game = DataModel::new(None);
        let storage = game.rendered_storage().unwrap().instance().clone();
        let id = "preload-test/Boss.fbx#Boss";
        let data = wedge();
        crate::mesh::register_mesh(id, &data);
        let template = mesh_part(id, game.game_storage().unwrap().instance());
        assert_eq!(refresh(game.instance(), None), PreloadStatus::default());
        assert!(!pinned_meshes().contains(&id.to_string()), "GameStorage alone preloads nothing");

        let key = add(&storage, Target::Instance(template.clone()));
        assert_eq!(refresh(game.instance(), None).ready, 1);
        assert!(pinned_meshes().contains(&id.to_string()));
        assert!(remove(&storage, &key));
        refresh(game.instance(), None);
        assert!(!pinned_meshes().contains(&id.to_string()));
        assert!(!remove(&storage, &key));
        drop(data);
    }

    #[test]
    fn asset_targets_are_normalized_and_classified() {
        assert_eq!(normalize(" ./ui\\logo.png "), "ui/logo.png");
        assert_eq!(asset_kind("ui/logo.png"), Some(AssetKind::Image));
        assert_eq!(asset_kind("models/Door.fbx#Handle"), Some(AssetKind::Mesh));
        assert_eq!(asset_kind("fonts/Title.ttf"), Some(AssetKind::Font));
        assert_eq!(asset_kind("audio/click.ogg"), Some(AssetKind::Audio));
        assert_eq!(asset_kind("shaders/glow.shad"), Some(AssetKind::Shader));
        assert_eq!(asset_kind("data/config.json"), None);
        assert_eq!(ItemState::Ready.and(ItemState::Failed), ItemState::Failed);
        assert_eq!(ItemState::Failed.and(ItemState::Pending), ItemState::Pending);
    }
}
