use std::collections::VecDeque;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use bevy::math::Vec2;
use parking_lot::Mutex;

use crate::instance::Instance;
use crate::signal::GameBindableInput;

pub const MAX_POPUPS: usize = 3;
pub const MAX_LIFETIME: f32 = 60.0;
pub const DEFAULT_SIZE: Vec2 = Vec2::new(360.0, 120.0);

#[derive(Clone)]
pub struct Popup {
    pub id: u64,
    pub name: String,
    pub gui: Instance,
    pub position: Option<Vec2>,
    pub size: Vec2,
    pub lifetime: f32,
    pub opened: Option<Instant>,
    pub closed: GameBindableInput,
}

#[derive(Default)]
struct Registry {
    active: Vec<Popup>,
    queue: VecDeque<Popup>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn clamp_lifetime(seconds: f32) -> f32 {
    if seconds.is_finite() { seconds.clamp(0.05, MAX_LIFETIME) } else { MAX_LIFETIME }
}

pub fn show(name: Option<String>, gui: Instance, position: Option<Vec2>, size: Vec2, lifetime: f32) -> Popup {
    gui.reparent_detached();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("popup_{id}"));
    if let Some(existing) = find(&name) {
        close(existing.id);
    }
    let popup = Popup {
        id,
        name,
        gui,
        position: position.filter(|position| position.is_finite()),
        size: if size.is_finite() { size.clamp(Vec2::splat(16.0), Vec2::splat(4096.0)) } else { DEFAULT_SIZE },
        lifetime: clamp_lifetime(lifetime),
        opened: None,
        closed: GameBindableInput::new("Closed"),
    };
    REGISTRY.lock().queue.push_back(popup.clone());
    popup
}

fn finish(popups: Vec<Popup>) {
    for popup in popups {
        let _ = popup.gui.destroy();
        popup.closed.fire(Vec::new());
    }
}

pub fn close(id: u64) -> bool {
    let removed: Vec<Popup> = {
        let mut registry = REGISTRY.lock();
        let mut removed: Vec<Popup> = Vec::new();
        if let Some(index) = registry.active.iter().position(|popup| popup.id == id) {
            removed.push(registry.active.remove(index));
        }
        if let Some(index) = registry.queue.iter().position(|popup| popup.id == id) {
            removed.extend(registry.queue.remove(index));
        }
        removed
    };
    let found = !removed.is_empty();
    finish(removed);
    found
}

pub fn close_all() {
    let removed: Vec<Popup> = {
        let mut registry = REGISTRY.lock();
        let mut removed: Vec<Popup> = registry.active.drain(..).collect();
        removed.extend(registry.queue.drain(..));
        removed
    };
    finish(removed);
}

pub fn is_open(id: u64) -> bool {
    REGISTRY.lock().active.iter().any(|popup| popup.id == id)
}

pub fn is_pending(id: u64) -> bool {
    let registry = REGISTRY.lock();
    registry.active.iter().any(|popup| popup.id == id) || registry.queue.iter().any(|popup| popup.id == id)
}

pub fn tick() -> Vec<Popup> {
    let now = Instant::now();
    let (expired, active) = {
        let mut registry = REGISTRY.lock();
        let mut expired = Vec::new();
        registry.active.retain(|popup| {
            let alive = !popup.gui.is_destroyed() && popup.opened.is_none_or(|opened| now.duration_since(opened).as_secs_f32() < popup.lifetime);
            if !alive {
                expired.push(popup.clone());
            }
            alive
        });
        registry.queue.retain(|popup| {
            let alive = !popup.gui.is_destroyed();
            if !alive {
                expired.push(popup.clone());
            }
            alive
        });
        while registry.active.len() < MAX_POPUPS {
            let Some(mut popup) = registry.queue.pop_front() else {
                break;
            };
            popup.opened = Some(now);
            registry.active.push(popup);
        }
        (expired, registry.active.clone())
    };
    finish(expired);
    active
}

pub fn find(name: &str) -> Option<Popup> {
    let registry = REGISTRY.lock();
    registry.active.iter().chain(registry.queue.iter()).find(|popup| popup.name == name).cloned()
}

pub fn all() -> Vec<Popup> {
    let registry = REGISTRY.lock();
    registry.active.iter().chain(registry.queue.iter()).cloned().collect()
}

pub fn active() -> Vec<Popup> {
    REGISTRY.lock().active.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popups_queue_three_at_a_time_and_expire() {
        close_all();
        let make = || Instance::new("ScreenGui").unwrap();
        let popups: Vec<Popup> = (0..4).map(|index| show(None, make(), None, DEFAULT_SIZE, if index == 0 { 0.05 } else { 30.0 })).collect();
        assert_eq!(tick().len(), MAX_POPUPS);
        assert!(!is_open(popups[3].id) && is_pending(popups[3].id));
        std::thread::sleep(std::time::Duration::from_millis(80));
        let active = tick();
        assert!(!active.iter().any(|popup| popup.id == popups[0].id));
        assert!(active.iter().any(|popup| popup.id == popups[3].id));
        assert!(popups[0].gui.is_destroyed());
        assert!(close(popups[1].id));
        assert!(!close(popups[1].id));
        let named = show(Some(String::from("pvp")), make(), None, DEFAULT_SIZE, 10.0);
        assert_eq!(find("pvp").map(|popup| popup.id), Some(named.id));
        let replaced = show(Some(String::from("pvp")), make(), None, DEFAULT_SIZE, 10.0);
        assert!(named.gui.is_destroyed());
        assert_eq!(find("pvp").map(|popup| popup.id), Some(replaced.id));
        assert_eq!(clamp_lifetime(500.0), MAX_LIFETIME);
        close_all();
        assert!(active.iter().all(|popup| popup.gui.is_destroyed()));
    }
}
