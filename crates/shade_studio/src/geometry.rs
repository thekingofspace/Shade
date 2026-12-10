use std::sync::Mutex;

use shade_core::datatypes::{CFrame, Vector3};
use shade_core::instance::{ClassHandle, Model, WeakInstance};

const CAPACITY: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    own: u64,
    subtree: u64,
    descendants: u64,
    primary: u64,
}

impl Key {
    fn of(model: &Model) -> Self {
        let descendants = model.cached_descendants().iter().fold(0u64, |total, instance| total.wrapping_add(instance.revision()));
        Self {
            own: model.revision(),
            subtree: model.subtree_revision(),
            descendants,
            primary: model.primary_part().map(|part| part.revision()).unwrap_or(0),
        }
    }
}

struct Entry {
    model: WeakInstance,
    key: Key,
    pivot: Option<CFrame>,
    bounds: Option<Option<(Vector3, Vector3)>>,
    oriented: Option<Option<(CFrame, Vector3)>>,
}

#[derive(Default)]
pub struct ModelGeometry {
    entries: Mutex<Vec<Entry>>,
}

impl ModelGeometry {
    fn cached<T: Copy>(&self, model: &Model, key: Key, field: impl Fn(&Entry) -> Option<T>) -> Option<T> {
        let entries = self.entries.lock().ok()?;
        entries.iter().find(|entry| entry.key == key && entry.model.upgrade().as_ref() == Some(model.instance())).and_then(field)
    }

    fn store(&self, model: &Model, key: Key, fill: impl FnOnce(&mut Entry)) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        entries.retain(|entry| entry.model.upgrade().is_some());
        let index = match entries.iter().position(|entry| entry.model.upgrade().as_ref() == Some(model.instance())) {
            Some(index) => index,
            None => {
                if entries.len() >= CAPACITY {
                    entries.remove(0);
                }
                entries.push(Entry { model: model.instance().downgrade(), key, pivot: None, bounds: None, oriented: None });
                entries.len() - 1
            }
        };
        let entry = &mut entries[index];
        if entry.key != key {
            *entry = Entry { model: model.instance().downgrade(), key, pivot: None, bounds: None, oriented: None };
        }
        fill(entry);
    }

    pub fn pivot(&self, model: &Model) -> CFrame {
        let key = Key::of(model);
        if let Some(pivot) = self.cached(model, key, |entry| entry.pivot) {
            return pivot;
        }
        let pivot = model.pivot();
        self.store(model, key, |entry| entry.pivot = Some(pivot));
        pivot
    }

    pub fn bounding_box(&self, model: &Model) -> Option<(Vector3, Vector3)> {
        let key = Key::of(model);
        if let Some(bounds) = self.cached(model, key, |entry| entry.bounds) {
            return bounds;
        }
        let bounds = model.bounding_box();
        self.store(model, key, |entry| entry.bounds = Some(bounds));
        bounds
    }

    pub fn oriented_bounding_box(&self, model: &Model) -> Option<(CFrame, Vector3)> {
        let key = Key::of(model);
        if let Some(oriented) = self.cached(model, key, |entry| entry.oriented) {
            return oriented;
        }
        let oriented = model.oriented_bounding_box();
        self.store(model, key, |entry| entry.oriented = Some(oriented));
        oriented
    }
}
