use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

static MANUAL: AtomicBool = AtomicBool::new(false);
static ORIGIN: OnceLock<Instant> = OnceLock::new();
static ELAPSED_NANOS: AtomicU64 = AtomicU64::new(0);

pub fn set_manual() {
    ORIGIN.get_or_init(Instant::now);
    MANUAL.store(true, Ordering::Release);
}

pub fn is_manual() -> bool {
    MANUAL.load(Ordering::Acquire)
}

pub fn advance(step: Duration) {
    ELAPSED_NANOS.fetch_add(step.as_nanos() as u64, Ordering::AcqRel);
}

pub fn now() -> Instant {
    match ORIGIN.get() {
        Some(origin) if is_manual() => *origin + Duration::from_nanos(ELAPSED_NANOS.load(Ordering::Acquire)),
        _ => Instant::now(),
    }
}

pub fn since(earlier: Instant) -> Duration {
    now().saturating_duration_since(earlier)
}
