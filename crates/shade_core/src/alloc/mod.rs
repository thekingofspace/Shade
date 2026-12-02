mod kind;
mod layout;

use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub use kind::{Class, Component, KIND_COUNT, Kind, MAX_LANES, ValueFault, chunk, number_text};
pub use layout::{Field, FixedArray, Item, Layout, MAX_DEPTH, MAX_FIELDS, MAX_FIXED_COUNT, MAX_ITEM_BYTES, MAX_NAME, Record, Schema, SchemaField};

pub const MAX_BYTES: usize = 1 << 32;
pub const RECORD_SLOT: usize = KIND_COUNT;

static PROCESS_LIVE: AtomicUsize = AtomicUsize::new(0);
static PROCESS_BYTES: AtomicUsize = AtomicUsize::new(0);

pub fn process_totals() -> (usize, usize) {
    (PROCESS_LIVE.load(Ordering::Relaxed), PROCESS_BYTES.load(Ordering::Relaxed))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Dead,
    Busy,
    Bounds,
    TooLarge,
    OutOfMemory,
    Fixed,
}

impl Fault {
    pub fn message(self) -> &'static str {
        match self {
            Fault::Dead => "attempt to use a deallocated Alloc buffer",
            Fault::Busy => "this Alloc buffer is already being accessed",
            Fault::Bounds => "this Alloc view points past the end of its buffer (it was shrunk by Resize)",
            Fault::TooLarge => "an Alloc buffer can't be larger than 4 GiB",
            Fault::OutOfMemory => "not enough memory for this Alloc buffer",
            Fault::Fixed => "only arrays created by Alloc(kind, count) or Alloc(schema, count) can be resized",
        }
    }
}

#[derive(Default)]
pub struct Ledger {
    live: AtomicUsize,
    bytes: AtomicUsize,
    slots: [AtomicUsize; KIND_COUNT + 1],
    pressure: AtomicUsize,
}

#[derive(Clone, Debug, Default)]
pub struct LedgerStats {
    pub live: usize,
    pub bytes: usize,
    pub slots: [usize; KIND_COUNT + 1],
}

impl Ledger {
    pub fn stats(&self) -> LedgerStats {
        let mut slots = [0; KIND_COUNT + 1];
        for (out, slot) in slots.iter_mut().zip(self.slots.iter()) {
            *out = slot.load(Ordering::Relaxed);
        }
        LedgerStats { live: self.live.load(Ordering::Relaxed), bytes: self.bytes.load(Ordering::Relaxed), slots }
    }

    pub fn charge(&self, bytes: usize, threshold: usize) -> Option<usize> {
        let pending = self.pressure.fetch_add(bytes, Ordering::Relaxed).saturating_add(bytes);
        if pending < threshold {
            return None;
        }
        self.pressure.store(0, Ordering::Relaxed);
        Some(pending)
    }

    pub fn refund(&self, bytes: usize) {
        let pending = self.pressure.load(Ordering::Relaxed);
        self.pressure.store(pending.saturating_sub(bytes), Ordering::Relaxed);
    }

    fn open(&self, slot: usize, bytes: usize) {
        self.live.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        if let Some(slot) = self.slots.get(slot) {
            slot.fetch_add(1, Ordering::Relaxed);
        }
        PROCESS_LIVE.fetch_add(1, Ordering::Relaxed);
        PROCESS_BYTES.fetch_add(bytes, Ordering::Relaxed);
    }

    fn close(&self, slot: usize, bytes: usize) {
        self.live.fetch_sub(1, Ordering::Relaxed);
        self.bytes.fetch_sub(bytes, Ordering::Relaxed);
        if let Some(slot) = self.slots.get(slot) {
            slot.fetch_sub(1, Ordering::Relaxed);
        }
        PROCESS_LIVE.fetch_sub(1, Ordering::Relaxed);
        PROCESS_BYTES.fetch_sub(bytes, Ordering::Relaxed);
    }

    fn adjust(&self, before: usize, after: usize) {
        self.bytes.fetch_add(after, Ordering::Relaxed);
        self.bytes.fetch_sub(before, Ordering::Relaxed);
        PROCESS_BYTES.fetch_add(after, Ordering::Relaxed);
        PROCESS_BYTES.fetch_sub(before, Ordering::Relaxed);
    }
}

pub struct Store {
    pub bytes: Vec<u8>,
    pub count: usize,
    pub alive: bool,
}

pub struct Core {
    store: UnsafeCell<Store>,
    busy: AtomicBool,
    pub layout: Arc<Layout>,
    pub element: Item,
    pub element_size: usize,
    pub resizable: bool,
    template: Option<Box<[u8]>>,
    ledger: Arc<Ledger>,
    slot: usize,
}

unsafe impl Send for Core {}
unsafe impl Sync for Core {}

struct Borrow<'a>(&'a AtomicBool);

impl Drop for Borrow<'_> {
    #[inline]
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn reserve(bytes: usize) -> Result<Vec<u8>, Fault> {
    if bytes > MAX_BYTES {
        return Err(Fault::TooLarge);
    }
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).map_err(|_| Fault::OutOfMemory)?;
    Ok(buffer)
}

impl Core {
    pub fn new(layout: Arc<Layout>, element: Item, count: usize, resizable: bool, ledger: Arc<Ledger>) -> Result<Arc<Core>, Fault> {
        let element_size = layout.size(element);
        let total = element_size.checked_mul(count).ok_or(Fault::TooLarge)?;
        let mut bytes = reserve(total)?;
        let template = (!layout.zero_default(element)).then(|| layout.default_bytes(element).into_boxed_slice());
        match &template {
            Some(template) => {
                for _ in 0..count {
                    bytes.extend_from_slice(template);
                }
            }
            None => bytes.resize(total, 0),
        }
        let slot = match element {
            Item::Scalar(kind) => kind.index(),
            _ => RECORD_SLOT,
        };
        ledger.open(slot, total);
        Ok(Arc::new(Core {
            store: UnsafeCell::new(Store { bytes, count, alive: true }),
            busy: AtomicBool::new(false),
            layout,
            element,
            element_size,
            resizable,
            template,
            ledger,
            slot,
        }))
    }

    #[inline]
    fn enter(&self) -> Result<Borrow<'_>, Fault> {
        if self.busy.load(Ordering::Relaxed) {
            return Err(Fault::Busy);
        }
        self.busy.store(true, Ordering::Relaxed);
        Ok(Borrow(&self.busy))
    }

    #[inline]
    pub fn read<R>(&self, f: impl FnOnce(&Store) -> R) -> Result<R, Fault> {
        let _borrow = self.enter()?;
        let store = unsafe { &*self.store.get() };
        if !store.alive {
            return Err(Fault::Dead);
        }
        Ok(f(store))
    }

    #[inline]
    pub fn write<R>(&self, f: impl FnOnce(&mut Store) -> R) -> Result<R, Fault> {
        let _borrow = self.enter()?;
        let store = unsafe { &mut *self.store.get() };
        if !store.alive {
            return Err(Fault::Dead);
        }
        Ok(f(store))
    }

    #[inline]
    pub fn alive(&self) -> bool {
        self.read(|_| ()).is_ok()
    }

    pub fn count(&self) -> Result<usize, Fault> {
        self.read(|store| store.count)
    }

    pub fn byte_len(&self) -> Result<usize, Fault> {
        self.read(|store| store.bytes.len())
    }

    pub fn fill_default(&self, out: &mut [u8]) {
        match &self.template {
            Some(template) => {
                for chunk in out.chunks_mut(template.len().max(1)) {
                    let len = chunk.len();
                    chunk.copy_from_slice(&template[..len]);
                }
            }
            None => out.fill(0),
        }
    }

    pub fn resize(&self, count: usize) -> Result<(usize, usize), Fault> {
        if !self.resizable {
            return Err(Fault::Fixed);
        }
        let total = self.element_size.checked_mul(count).filter(|total| *total <= MAX_BYTES).ok_or(Fault::TooLarge)?;
        let (before, after) = self.write(|store| {
            let before = store.bytes.len();
            if total > before {
                store.bytes.try_reserve_exact(total - before).map_err(|_| Fault::OutOfMemory)?;
                match &self.template {
                    Some(template) => {
                        while store.bytes.len() < total {
                            store.bytes.extend_from_slice(template);
                        }
                    }
                    None => store.bytes.resize(total, 0),
                }
            } else {
                store.bytes.truncate(total);
                store.bytes.shrink_to_fit();
            }
            store.count = count;
            Ok((before, total))
        })??;
        self.ledger.adjust(before, after);
        Ok((before, after))
    }

    pub fn free(&self) -> Result<usize, Fault> {
        let released = self.write(|store| {
            store.alive = false;
            store.count = 0;
            let bytes = store.bytes.len();
            store.bytes = Vec::new();
            bytes
        })?;
        self.ledger.close(self.slot, released);
        self.ledger.refund(released);
        Ok(released)
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let store = self.store.get_mut();
        if store.alive {
            store.alive = false;
            self.ledger.close(self.slot, store.bytes.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn array(kind: Kind, count: usize, ledger: &Arc<Ledger>) -> Arc<Core> {
        Core::new(Arc::new(Layout::default()), Item::Scalar(kind), count, true, ledger.clone()).unwrap()
    }

    #[test]
    fn numbers_round_trip_and_reject_bad_values() {
        for kind in [Kind::I8, Kind::I16, Kind::I32, Kind::U8, Kind::U16, Kind::U32] {
            let (min, max) = kind.integer_range();
            for value in [min, max, 0.0] {
                let (bytes, size) = kind.encode_number(value).unwrap();
                assert_eq!(kind.decode_number(&bytes[..size], 0), Some(value), "{kind:?}");
            }
            assert_eq!(kind.encode_number(max + 1.0), Err(ValueFault::Range { min, max }));
            assert_eq!(kind.encode_number(1.5), Err(ValueFault::NotInteger));
            assert_eq!(kind.encode_number(f64::NAN), Err(ValueFault::NotInteger));
        }
        assert!(Kind::F32.encode_number(1e39).is_err());
        assert!(Kind::F32.encode_number(f64::INFINITY).is_ok());
        let (bytes, _) = Kind::Number.encode_number(0.1).unwrap();
        assert_eq!(Kind::Number.decode_number(&bytes, 0), Some(0.1));
    }

    #[test]
    fn records_sort_fields_and_cframes_default_to_identity() {
        let schema = Schema::Record(vec![
            SchemaField { name: "Zed".into(), key: 1, schema: Schema::Kind(Kind::U8) },
            SchemaField { name: "Pose".into(), key: 2, schema: Schema::Kind(Kind::CFrame) },
            SchemaField { name: "Slots".into(), key: 3, schema: Schema::Array(Box::new(Schema::Kind(Kind::U16)), 4) },
        ]);
        let (layout, item) = Layout::build(schema).unwrap();
        let Item::Record(id) = item else { panic!("expected a record") };
        let record = layout.record(id).unwrap();
        let names: Vec<&str> = record.fields.iter().map(|field| &*field.name).collect();
        assert_eq!(names, ["Pose", "Slots", "Zed"]);
        assert_eq!(record.size, 48 + 8 + 1);
        assert!(!layout.zero_default(item));
        let defaults = layout.default_bytes(item);
        assert_eq!(Kind::CFrame.decode_lanes(&defaults, 0).unwrap()[3], 1.0);
    }

    #[test]
    fn ledger_tracks_resize_free_and_drop() {
        let ledger = Arc::new(Ledger::default());
        let core = array(Kind::F32, 10, &ledger);
        assert_eq!(ledger.stats().bytes, 40);
        core.resize(25).unwrap();
        assert_eq!(ledger.stats().bytes, 100);
        assert_eq!(core.count(), Ok(25));
        core.resize(5).unwrap();
        assert_eq!(ledger.stats().bytes, 20);
        assert_eq!(core.free(), Ok(20));
        assert_eq!(ledger.stats().live, 0);
        assert_eq!(core.count(), Err(Fault::Dead));
        assert_eq!(core.free(), Err(Fault::Dead));
        let other = array(Kind::CFrame, 2, &ledger);
        assert_eq!(Kind::CFrame.decode_lanes(&other.read(|store| store.bytes.clone()).unwrap(), 48).unwrap()[7], 1.0);
        drop(other);
        assert_eq!(ledger.stats().live, 0);
        assert_eq!(ledger.stats().bytes, 0);
    }

    #[test]
    fn nested_access_is_refused() {
        let ledger = Arc::new(Ledger::default());
        let core = array(Kind::U8, 4, &ledger);
        let nested = core.read(|_| core.write(|_| ()));
        assert_eq!(nested, Ok(Err(Fault::Busy)));
        assert!(core.write(|store| store.bytes[0] = 1).is_ok());
    }
}
