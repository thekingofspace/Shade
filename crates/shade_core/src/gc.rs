use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::instance::{Instance, WeakInstance};

pub const INSTANCE_BYTES: u64 = 1536;
pub const WEIGHT_LIMIT: usize = 100_000;
const STEP_AFTER: usize = 32;
const FULL_AFTER: usize = 2000;
const FULL_SPACING: Duration = Duration::from_secs(2);
const ROUND_TIMEOUT: Duration = Duration::from_secs(5);
const WATCH_WEIGHT: usize = 256;
const RETRY_FIRST: Duration = Duration::from_secs(4);
const RETRY_LONGEST: Duration = Duration::from_secs(64);
const RELEASE_AFTER: usize = 2000;
const MAX_TRIES: u8 = 5;
const DEFAULT_BUDGET: Duration = Duration::from_micros(1000);
const MAX_BUDGET: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Created,
    Cloned,
    Detached,
    Destroyed,
    FileStorage,
    SceneEnded,
    ScriptEnded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Step { round: u64, budget: Duration },
    Full { round: u64 },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub pending: usize,
    pub debt: usize,
    pub watched: usize,
    pub collected: u64,
    pub reclaimed: u64,
    pub survived: u64,
    pub rounds: u64,
    pub since_sweep: Option<f64>,
    pub budget: f64,
    pub active: bool,
}

struct Candidate {
    instance: WeakInstance,
    weight: usize,
    joined: u64,
    tries: u8,
}

struct Active {
    round: u64,
    full: bool,
    done: usize,
    needed: usize,
    started: Instant,
}

struct Collector {
    candidates: Vec<Candidate>,
    watched: Vec<Candidate>,
    weight: usize,
    extra: usize,
    next_round: u64,
    active: Option<Active>,
    retry_at: Option<Instant>,
    retry_every: Duration,
    last_full: Option<Instant>,
    force_full: bool,
    budget: Duration,
    collected: u64,
    reclaimed: u64,
    survived: u64,
    rounds: u64,
    last_sweep: Option<Instant>,
}

static COLLECTOR: LazyLock<Mutex<Collector>> = LazyLock::new(|| {
    Mutex::new(Collector {
        candidates: Vec::new(),
        watched: Vec::new(),
        weight: 0,
        extra: 0,
        next_round: 1,
        active: None,
        retry_at: None,
        retry_every: RETRY_FIRST,
        last_full: None,
        force_full: false,
        budget: DEFAULT_BUDGET,
        collected: 0,
        reclaimed: 0,
        survived: 0,
        rounds: 0,
        last_sweep: None,
    })
});

pub fn note(instance: &Instance, weight: usize, reason: Reason) {
    let weight = weight.clamp(1, WEIGHT_LIMIT);
    let mut collector = COLLECTOR.lock();
    let joined = collector.next_round;
    collector.candidates.push(Candidate { instance: instance.downgrade(), weight, joined, tries: 0 });
    collector.weight += weight;
    if weight >= WATCH_WEIGHT && reason != Reason::Created {
        collector.retry_every = RETRY_FIRST;
    }
}

pub fn note_debt(weight: usize) {
    COLLECTOR.lock().extra += weight.min(WEIGHT_LIMIT);
}

pub fn refund_debt(weight: usize) {
    let mut collector = COLLECTOR.lock();
    collector.extra = collector.extra.saturating_sub(weight.min(WEIGHT_LIMIT));
}

pub fn request_full() {
    let mut collector = COLLECTOR.lock();
    collector.force_full = true;
    collector.extra += FULL_AFTER;
}

pub fn set_budget(budget: Duration) -> Duration {
    let budget = budget.clamp(Duration::from_micros(50), MAX_BUDGET);
    COLLECTOR.lock().budget = budget;
    budget
}

fn detached(instance: &Instance) -> bool {
    instance.parent().is_none()
}

impl Collector {
    fn drop_attached(&mut self, release: &mut Vec<Instance>) {
        let mut weight = 0;
        let mut kept = Vec::with_capacity(self.candidates.len());
        for candidate in self.candidates.drain(..) {
            match candidate.instance.upgrade() {
                Some(instance) if !detached(&instance) => release.push(instance),
                Some(instance) => {
                    release.push(instance);
                    weight += candidate.weight;
                    kept.push(candidate);
                }
                None => {
                    self.collected += candidate.weight as u64;
                    self.reclaimed += candidate.weight as u64 * INSTANCE_BYTES;
                }
            }
        }
        self.candidates = kept;
        self.weight = weight;
        crate::memory::shrink_vec(&mut self.candidates);
    }

    fn start(&mut self, now: Instant, release: &mut Vec<Instance>) -> bool {
        let retry_due = !self.watched.is_empty() && self.retry_at.is_some_and(|at| now >= at);
        if self.weight + self.extra < STEP_AFTER && !retry_due && !self.force_full {
            return false;
        }
        self.drop_attached(release);
        if retry_due {
            let round = self.next_round;
            for mut candidate in self.watched.drain(..) {
                candidate.joined = round;
                self.weight += candidate.weight;
                self.candidates.push(candidate);
            }
            self.retry_at = None;
        }
        let debt = self.weight + self.extra;
        if debt < STEP_AFTER && !self.force_full {
            return false;
        }
        let spaced = self.last_full.is_none_or(|last| now.duration_since(last) >= FULL_SPACING);
        let full = self.force_full || (debt >= FULL_AFTER && spaced);
        if full {
            self.last_full = Some(now);
        }
        self.force_full = false;
        self.extra = 0;
        let round = self.next_round;
        self.next_round += 1;
        self.active = Some(Active { round, full, done: 0, needed: crate::memory::runtimes(), started: now });
        true
    }

    fn finish(&mut self, now: Instant, release: &mut Vec<Instance>) {
        let Some(active) = self.active.take() else {
            return;
        };
        self.rounds += 1;
        self.last_sweep = Some(now);
        let before = self.collected;
        let mut weight = 0;
        let mut kept = Vec::with_capacity(self.candidates.len());
        for candidate in self.candidates.drain(..) {
            match candidate.instance.upgrade() {
                None => {
                    self.collected += candidate.weight as u64;
                    self.reclaimed += candidate.weight as u64 * INSTANCE_BYTES;
                }
                Some(instance) if !detached(&instance) => release.push(instance),
                Some(instance) if candidate.joined <= active.round => {
                    release.push(instance);
                    self.survived += 1;
                    if candidate.weight >= WATCH_WEIGHT && candidate.tries < MAX_TRIES {
                        self.watched.push(Candidate { tries: candidate.tries + 1, ..candidate });
                    }
                }
                Some(instance) => {
                    release.push(instance);
                    weight += candidate.weight;
                    kept.push(candidate);
                }
            }
        }
        self.candidates = kept;
        self.weight = weight;
        let mut freed = 0;
        self.watched.retain(|candidate| match candidate.instance.upgrade() {
            Some(instance) => {
                let keep = detached(&instance);
                release.push(instance);
                keep
            }
            None => {
                freed += candidate.weight as u64;
                false
            }
        });
        self.collected += freed;
        self.reclaimed += freed * INSTANCE_BYTES;
        crate::memory::shrink_vec(&mut self.candidates);
        crate::memory::shrink_vec(&mut self.watched);
        if self.watched.is_empty() {
            self.retry_at = None;
            self.retry_every = RETRY_FIRST;
        } else if self.retry_at.is_none() {
            self.retry_at = Some(now + self.retry_every);
            self.retry_every = (self.retry_every * 2).min(RETRY_LONGEST);
        }
        if (self.collected - before) as usize >= RELEASE_AFTER || active.full {
            crate::memory::release_soon();
        }
    }

    fn expire(&mut self, now: Instant, release: &mut Vec<Instance>) {
        if let Some(active) = &self.active
            && (active.done >= active.needed || now.duration_since(active.started) >= ROUND_TIMEOUT)
        {
            self.finish(now, release);
        }
    }
}

pub fn work(completed: u64) -> Option<Work> {
    let mut release = Vec::new();
    let work = {
        let mut collector = COLLECTOR.lock();
        let now = Instant::now();
        collector.expire(now, &mut release);
        if collector.active.is_none() && !collector.start(now, &mut release) {
            None
        } else {
            let budget = collector.budget;
            collector
                .active
                .as_ref()
                .filter(|active| completed < active.round)
                .map(|active| if active.full { Work::Full { round: active.round } } else { Work::Step { round: active.round, budget } })
        }
    };
    drop(release);
    work
}

pub fn completed(round: u64) {
    let mut release = Vec::new();
    {
        let mut collector = COLLECTOR.lock();
        if let Some(active) = &mut collector.active
            && active.round == round
        {
            active.done += 1;
        }
        collector.expire(Instant::now(), &mut release);
    }
    drop(release);
}

pub fn maintain() {
    let mut release = Vec::new();
    {
        let mut collector = COLLECTOR.lock();
        let now = Instant::now();
        if crate::memory::runtimes() == 0 {
            if collector.active.is_none() {
                collector.start(now, &mut release);
            }
            collector.finish(now, &mut release);
        } else {
            collector.expire(now, &mut release);
        }
    }
    drop(release);
}

pub fn stats() -> Stats {
    let collector = COLLECTOR.lock();
    Stats {
        pending: collector.candidates.len(),
        debt: collector.weight + collector.extra,
        watched: collector.watched.len(),
        collected: collector.collected,
        reclaimed: collector.reclaimed,
        survived: collector.survived,
        rounds: collector.rounds,
        since_sweep: collector.last_sweep.map(|at| at.elapsed().as_secs_f64()),
        budget: collector.budget.as_secs_f64() * 1000.0,
        active: collector.active.is_some(),
    }
}

#[cfg(test)]
pub(crate) fn pending_for(instance: &Instance) -> bool {
    let target = instance.downgrade();
    let collector = COLLECTOR.lock();
    collector.candidates.iter().chain(&collector.watched).any(|candidate| candidate.instance == target)
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERIAL: Mutex<()> = Mutex::new(());

    fn drive_until_idle() {
        for _ in 0..8 {
            if let Some(work) = work(0) {
                let round = match work {
                    Work::Step { round, .. } | Work::Full { round } => round,
                };
                completed(round);
            }
            maintain();
        }
    }

    #[test]
    fn rounds_count_freed_candidates_and_forget_attached_or_held_ones() {
        let _serial = SERIAL.lock();
        let before = stats().collected;
        let home = Instance::new("Folder").unwrap();
        let held = Instance::new("Folder").unwrap();
        note(&held, 600, Reason::Detached);
        let attached = Instance::new("Folder").unwrap();
        note(&attached, 10, Reason::Created);
        attached.set_parent(Some(&home)).unwrap();
        {
            let dropped = Instance::new("Folder").unwrap();
            note(&dropped, 500, Reason::FileStorage);
        }
        request_full();
        drive_until_idle();
        assert!(stats().collected >= before + 500, "the dropped candidate counts as collected");
        assert!(!pending_for(&attached), "a candidate that got a parent is dropped");
        assert!(held.parent().is_none(), "nothing reachable is touched");
        assert!(pending_for(&held), "a large survivor is watched for a later retry");
        held.set_parent(Some(&home)).unwrap();
        request_full();
        drive_until_idle();
        assert!(!pending_for(&held));
    }

    #[test]
    fn budgets_are_clamped() {
        let _serial = SERIAL.lock();
        assert_eq!(set_budget(Duration::from_secs(1)), MAX_BUDGET);
        assert_eq!(set_budget(Duration::ZERO), Duration::from_micros(50));
        set_budget(DEFAULT_BUDGET);
    }
}
