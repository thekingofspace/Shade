use std::collections::HashMap;
use std::hash::Hash;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const SETTLE: Duration = Duration::from_millis(1500);
const MAINTAIN_EVERY: Duration = Duration::from_secs(1);
pub const DETACH_COUNT_LIMIT: usize = 2000;

static LAST_MAINTENANCE: AtomicU64 = AtomicU64::new(0);
static RUNTIMES: AtomicUsize = AtomicUsize::new(0);
static GAMES: parking_lot::Mutex<Vec<crate::instance::WeakInstance>> = parking_lot::Mutex::new(Vec::new());

pub fn track_game(game: &crate::instance::Instance) {
    let mut games = GAMES.lock();
    games.retain(|weak| weak.upgrade().is_some());
    if !games.iter().any(|weak| weak.upgrade().as_ref() == Some(game)) {
        games.push(game.downgrade());
    }
}

pub fn tracked_games() -> Vec<crate::instance::Instance> {
    let mut games = GAMES.lock();
    games.retain(|weak| weak.upgrade().is_some());
    games.iter().filter_map(crate::instance::WeakInstance::upgrade).collect()
}

pub fn meshes_in_use(games: &[crate::instance::Instance]) -> std::collections::HashSet<String> {
    let mut found = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for game in games {
        if !seen.insert(game.ptr_id()) {
            continue;
        }
        let Some(workspace) = crate::instance::game::get_service(game, "Workspace") else {
            continue;
        };
        let parts = workspace.cached_class_matching("mesh_parts", &[crate::instance::parts::MESH_PART.name], |instance| instance.is_a(crate::instance::parts::MESH_PART.name));
        for instance in parts.iter() {
            if let Some(mesh_id) = instance.with_state(|state: &crate::instance::parts::BasePartState| (!state.mesh_id.is_empty()).then(|| state.mesh_id.clone())).flatten() {
                found.insert(mesh_id);
            }
        }
    }
    found
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn runtime_started() {
    RUNTIMES.fetch_add(1, Ordering::Relaxed);
}

pub fn runtime_ended() {
    RUNTIMES.fetch_sub(1, Ordering::Relaxed);
}

pub fn runtimes() -> usize {
    RUNTIMES.load(Ordering::Relaxed)
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn release() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(windows)]
pub fn release() {
    use std::ffi::c_void;
    unsafe extern "system" {
        fn GetProcessHeap() -> *mut c_void;
        fn HeapCompact(heap: *mut c_void, flags: u32) -> usize;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessWorkingSetSize(process: *mut c_void, minimum: usize, maximum: usize) -> i32;
    }
    unsafe {
        HeapCompact(GetProcessHeap(), 0);
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), windows)))]
pub fn release() {}

pub fn release_soon() {
    crate::tasks::spawn(async {
        tokio::time::sleep(SETTLE).await;
        let _ = crate::tasks::spawn_blocking(release).await;
    });
}

#[cfg(target_os = "linux")]
pub fn process_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kilobytes: u64 = line.trim_start_matches("VmRSS:").trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(windows)]
pub fn process_memory() -> Option<u64> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut ProcessMemoryCounters, size: u32) -> i32;
    }
    let mut counters = ProcessMemoryCounters { cb: std::mem::size_of::<ProcessMemoryCounters>() as u32, ..Default::default() };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    (ok != 0).then_some(counters.working_set_size as u64)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn process_memory() -> Option<u64> {
    None
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn allocator() -> Option<(u64, u64)> {
    #[repr(C)]
    struct MallInfo {
        arena: i32,
        ordblks: i32,
        smblks: i32,
        hblks: i32,
        hblkhd: i32,
        usmblks: i32,
        fsmblks: i32,
        uordblks: i32,
        fordblks: i32,
        keepcost: i32,
    }
    unsafe extern "C" {
        fn mallinfo() -> MallInfo;
    }
    let info = unsafe { mallinfo() };
    let used = info.uordblks as u32 as u64 + info.hblkhd as u32 as u64;
    Some((used, info.fordblks as u32 as u64))
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn allocator() -> Option<(u64, u64)> {
    None
}

pub fn shrink_map<K: Eq + Hash, V>(map: &mut HashMap<K, V>) {
    if map.capacity() > 64 && map.len() * 4 < map.capacity() {
        map.shrink_to(map.len() * 2);
    }
}

pub fn shrink_vec<T>(vec: &mut Vec<T>) {
    if vec.capacity() > 64 && vec.len() * 4 < vec.capacity() {
        vec.shrink_to(vec.len() * 2);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gauge {
    PartVisuals,
    PartMaterials,
    Textures,
    GpuMeshes,
    GpuImages,
    GuiElements,
    PhysicsBodies,
    Entities,
}

const GAUGES: usize = 8;
static GAUGE_VALUES: [AtomicUsize; GAUGES] = [const { AtomicUsize::new(0) }; GAUGES];

pub fn set_gauge(gauge: Gauge, value: usize) {
    GAUGE_VALUES[gauge as usize].store(value, Ordering::Relaxed);
}

pub fn gauge(gauge: Gauge) -> usize {
    GAUGE_VALUES[gauge as usize].load(Ordering::Relaxed)
}

pub fn maintain() {
    let now = clock();
    let last = LAST_MAINTENANCE.load(Ordering::Relaxed);
    if now.saturating_sub(last) < MAINTAIN_EVERY.as_millis() as u64 {
        return;
    }
    if LAST_MAINTENANCE.compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    crate::mesh::expire_models();
    crate::sound::expire_pcm();
    crate::animation::prune_cache();
    crate::physics::prune_colliders();
    crate::editable::mesh::sweep_store();
    crate::instance::walks::maintain();
    crate::gc::maintain();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_keeps_small_maps_and_trims_emptied_ones() {
        let mut map: HashMap<usize, usize> = (0..10_000).map(|index| (index, index)).collect();
        map.retain(|key, _| *key < 10);
        shrink_map(&mut map);
        assert!(map.capacity() < 100, "capacity {} after keeping 10 of 10000", map.capacity());
        let mut small: HashMap<usize, usize> = (0..40).map(|index| (index, index)).collect();
        small.retain(|key, _| *key < 2);
        let before = small.capacity();
        shrink_map(&mut small);
        assert_eq!(small.capacity(), before, "small maps are left alone");
    }

    #[test]
    fn process_memory_is_reported() {
        if cfg!(any(target_os = "linux", windows)) {
            assert!(process_memory().is_some_and(|bytes| bytes > 1024 * 1024));
        }
    }
}
