use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use mlua::thread::ThreadStatus;
use mlua::{Error, FromLua, Function, Lua, MultiValue, Table, Thread, Value, VmState};
use parking_lot::Mutex;

use super::convert::variants_to_multi;
use crate::instance::Variant;
use crate::output::OutputSink;

const INTERRUPT_SAMPLE: u32 = 256;
const MAX_DEFER_ROUNDS: usize = 64;
const OWNERS_KEY: &str = "shade.threadOwners";
pub const HALTED: &str = "the thread was stopped";
pub const DEFAULT_EXECUTION_BUDGET: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub enum Target {
    Function(Function),
    Thread(Thread),
}

impl FromLua for Target {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match value {
            Value::Function(function) => Ok(Self::Function(function)),
            Value::Thread(thread) => Ok(Self::Thread(thread)),
            other => Err(Error::runtime(format!(
                "invalid argument #1 (function or thread expected, got {})",
                other.type_name()
            ))),
        }
    }
}

pub type ResumeCallback = Box<dyn FnOnce(&Lua) -> mlua::Result<MultiValue> + Send>;
pub type TimerCallback = Box<dyn FnOnce(&Lua) + Send>;

pub enum ResumeArgs {
    None,
    Values(MultiValue),
    Variants(Vec<Variant>),
    Elapsed(Instant),
    Callback(ResumeCallback),
    Success(Box<ResumeArgs>),
    Failure(String),
}

impl ResumeArgs {
    pub fn success(inner: ResumeArgs) -> Self {
        Self::Success(Box::new(inner))
    }

    fn into_multi(self, lua: &Lua) -> mlua::Result<MultiValue> {
        match self {
            Self::None => Ok(MultiValue::new()),
            Self::Values(values) => Ok(values),
            Self::Variants(values) => variants_to_multi(lua, values),
            Self::Elapsed(start) => Ok(MultiValue::from_vec(vec![Value::Number(crate::clock::since(start).as_secs_f64())])),
            Self::Callback(callback) => callback(lua),
            Self::Success(inner) => {
                let mut values = inner.into_multi(lua)?;
                values.push_front(Value::Table(super::runtime_handle(lua)?.resume_ok.clone()));
                Ok(values)
            }
            Self::Failure(message) => Ok(MultiValue::from_vec(vec![
                Value::Table(super::runtime_handle(lua)?.resume_fail.clone()),
                Value::String(lua.create_string(&message)?),
            ])),
        }
    }
}

#[derive(Default)]
struct EpochEntry {
    epoch: u64,
    stamps: usize,
}

type Epochs = Arc<Mutex<HashMap<usize, EpochEntry>>>;

struct Stamp {
    epochs: Epochs,
    key: usize,
    epoch: u64,
}

impl Drop for Stamp {
    fn drop(&mut self) {
        let mut epochs = self.epochs.lock();
        if let Some(entry) = epochs.get_mut(&self.key) {
            entry.stamps -= 1;
            if entry.stamps == 0 {
                epochs.remove(&self.key);
                crate::memory::shrink_map(&mut epochs);
            }
        }
    }
}

pub struct Pending {
    target: Target,
    args: ResumeArgs,
    guard: Option<Arc<AtomicBool>>,
    epoch: Option<Stamp>,
}

impl Pending {
    pub fn resume(thread: Thread, args: ResumeArgs) -> Self {
        Self { target: Target::Thread(thread), args, guard: None, epoch: None }
    }

    pub fn call(function: Function, args: ResumeArgs) -> Self {
        Self { target: Target::Function(function), args, guard: None, epoch: None }
    }

    pub fn guarded(mut self, guard: Arc<AtomicBool>) -> Self {
        self.guard = Some(guard);
        self
    }

    fn targets(&self, pointer: *const c_void) -> bool {
        matches!(&self.target, Target::Thread(thread) if thread_key(thread) == pointer as usize)
    }
}

pub fn thread_key(thread: &Thread) -> usize {
    thread.state() as usize
}

pub enum Completion {
    Resume(Pending),
    Run(TimerCallback),
    Wake,
}

pub struct Owned<T: Send + 'static> {
    value: Option<T>,
    scheduler: Scheduler,
}

impl<T: Send + 'static> Owned<T> {
    pub fn new(value: T, scheduler: Scheduler) -> Self {
        Self { value: Some(value), scheduler }
    }

    pub fn get(&self) -> &T {
        self.value.as_ref().expect("owned values are present until dropped")
    }

    pub fn scheduler(&self) -> &Scheduler {
        &self.scheduler
    }
}

impl<T: Send + 'static> Drop for Owned<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            self.scheduler.dispose(value);
        }
    }
}

#[derive(Clone)]
pub struct SchedulerRemote {
    sender: Sender<Completion>,
    closed: Arc<AtomicBool>,
}

impl SchedulerRemote {
    fn send(&self, completion: Completion) {
        if !self.closed.load(Ordering::Acquire) {
            let _ = self.sender.send(completion);
        }
    }

    pub fn resume(&self, thread: Thread, args: ResumeArgs) {
        self.send(Completion::Resume(Pending::resume(thread, args)));
    }

    pub fn resume_pending(&self, pending: Pending) {
        self.send(Completion::Resume(pending));
    }

    pub fn run(&self, job: impl FnOnce(&Lua) + Send + 'static) {
        self.send(Completion::Run(Box::new(job)));
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

enum TimerAction {
    Resume(Pending),
    Callback(TimerCallback),
}

struct Timer {
    wake: Instant,
    sequence: u64,
    action: TimerAction,
}

impl PartialEq for Timer {
    fn eq(&self, other: &Self) -> bool {
        self.wake == other.wake && self.sequence == other.sequence
    }
}

impl Eq for Timer {}

impl PartialOrd for Timer {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timer {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        other.wake.cmp(&self.wake).then_with(|| other.sequence.cmp(&self.sequence))
    }
}

#[derive(Default)]
struct Queues {
    deferred: VecDeque<Pending>,
    timers: BinaryHeap<Timer>,
    sequence: u64,
}

struct SchedulerInner {
    queues: Mutex<Queues>,
    completion_tx: Sender<Completion>,
    completion_rx: Receiver<Completion>,
    output: OutputSink,
    started: Instant,
    clock_started: Instant,
    resume_depth: AtomicUsize,
    flushing: AtomicBool,
    resume_started_nanos: AtomicU64,
    interrupt_ticks: std::sync::atomic::AtomicU32,
    execution_budget_nanos: AtomicU64,
    owners: OnceLock<Table>,
    epochs: Epochs,
    closed: Arc<AtomicBool>,
    parked: AtomicBool,
    halted: AtomicBool,
    graveyard: Mutex<Vec<Box<dyn std::any::Any + Send>>>,
    running: Mutex<Vec<(usize, Option<crate::instance::Instance>)>>,
}

#[derive(Clone)]
pub struct Scheduler(Arc<SchedulerInner>);

impl Scheduler {
    pub fn new(output: OutputSink) -> Self {
        let (completion_tx, completion_rx) = unbounded();
        Self(Arc::new(SchedulerInner {
            queues: Mutex::new(Queues::default()),
            completion_tx,
            completion_rx,
            output,
            started: Instant::now(),
            clock_started: crate::clock::now(),
            resume_depth: AtomicUsize::new(0),
            flushing: AtomicBool::new(false),
            resume_started_nanos: AtomicU64::new(0),
            interrupt_ticks: std::sync::atomic::AtomicU32::new(0),
            execution_budget_nanos: AtomicU64::new(DEFAULT_EXECUTION_BUDGET.as_nanos() as u64),
            owners: OnceLock::new(),
            epochs: Epochs::default(),
            closed: Arc::new(AtomicBool::new(false)),
            parked: AtomicBool::new(false),
            halted: AtomicBool::new(false),
            graveyard: Mutex::new(Vec::new()),
            running: Mutex::new(Vec::new()),
        }))
    }

    pub fn close(&self) {
        self.0.closed.store(true, Ordering::Release);
        self.clear();
        self.bury();
    }

    pub fn same_as(&self, other: &Scheduler) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn dispose(&self, item: impl Send + 'static) {
        if self.is_closed() {
            drop(item);
            return;
        }
        self.0.graveyard.lock().push(Box::new(item));
    }

    fn bury(&self) {
        let buried = std::mem::take(&mut *self.0.graveyard.lock());
        drop(buried);
    }

    pub fn halt(&self) {
        self.0.halted.store(true, Ordering::Release);
        self.wake();
    }

    pub fn is_halted(&self) -> bool {
        self.0.halted.load(Ordering::Acquire)
    }

    pub fn wake(&self) {
        if self.0.parked.swap(false, Ordering::AcqRel) {
            let _ = self.0.completion_tx.send(Completion::Wake);
        }
    }

    pub fn park(&self, lua: &Lua, deadline: Instant) {
        let wake = {
            let queues = self.0.queues.lock();
            if !queues.deferred.is_empty() {
                return;
            }
            queues.timers.peek().map_or(deadline, |timer| timer.wake.min(deadline))
        };
        let now = crate::clock::now();
        if wake <= now || self.is_halted() {
            return;
        }
        self.0.parked.store(true, Ordering::Release);
        if !self.0.queues.lock().deferred.is_empty() {
            self.0.parked.store(false, Ordering::Release);
            return;
        }
        let received = self.0.completion_rx.recv_timeout(wake - now);
        self.0.parked.store(false, Ordering::Release);
        match received {
            Ok(Completion::Resume(pending)) => self.run(lua, pending),
            Ok(Completion::Run(job)) => job(lua),
            Ok(Completion::Wake) | Err(_) => {}
        }
    }

    pub fn is_closed(&self) -> bool {
        self.0.closed.load(Ordering::Acquire)
    }

    fn owners(&self, lua: &Lua) -> mlua::Result<&Table> {
        if let Some(owners) = self.0.owners.get() {
            return Ok(owners);
        }
        let owners = match lua.named_registry_value::<Option<Table>>(OWNERS_KEY)? {
            Some(owners) => owners,
            None => {
                let owners = lua.create_table()?;
                let weak_keys = lua.create_table()?;
                weak_keys.raw_set("__mode", "k")?;
                owners.set_metatable(Some(weak_keys))?;
                lua.set_named_registry_value(OWNERS_KEY, &owners)?;
                owners
            }
        };
        Ok(self.0.owners.get_or_init(|| owners))
    }

    pub fn tracked_threads(&self, lua: &Lua) -> usize {
        let running = self.0.running.lock().iter().filter(|(_, owner)| owner.is_some()).count();
        self.owners(lua).map(|owners| owners.pairs::<Value, Value>().count()).unwrap_or(0) + running + self.0.epochs.lock().len()
    }

    pub fn set_execution_budget(&self, budget: Duration) {
        self.0.execution_budget_nanos.store(budget.as_nanos() as u64, Ordering::Relaxed);
    }

    fn now_nanos(&self) -> u64 {
        self.0.started.elapsed().as_nanos() as u64 + 1
    }

    fn begin_resume(&self) {
        if self.0.resume_depth.fetch_add(1, Ordering::SeqCst) == 0 {
            self.0.resume_started_nanos.store(self.now_nanos(), Ordering::SeqCst);
        }
    }

    fn end_resume(&self) -> bool {
        let outermost = self.0.resume_depth.fetch_sub(1, Ordering::SeqCst) == 1;
        if outermost {
            self.0.resume_started_nanos.store(0, Ordering::SeqCst);
        }
        outermost
    }

    pub fn interrupt(&self) -> mlua::Result<VmState> {
        let started = self.0.resume_started_nanos.load(Ordering::Relaxed);
        if started == 0 {
            return Ok(VmState::Continue);
        }
        let ticks = self.0.interrupt_ticks.load(Ordering::Relaxed);
        self.0.interrupt_ticks.store(ticks.wrapping_add(1), Ordering::Relaxed);
        if ticks % INTERRUPT_SAMPLE != 0 {
            return Ok(VmState::Continue);
        }
        if self.0.halted.load(Ordering::Relaxed) {
            return Err(Error::runtime(HALTED));
        }
        let budget = self.0.execution_budget_nanos.load(Ordering::Relaxed);
        if self.now_nanos().saturating_sub(started) > budget {
            return Err(Error::runtime("Script timeout: exhausted allowed execution time"));
        }
        Ok(VmState::Continue)
    }

    pub fn elapsed(&self) -> f64 {
        crate::clock::since(self.0.clock_started).as_secs_f64()
    }

    pub fn output(&self) -> &OutputSink {
        &self.0.output
    }

    fn thread_for(&self, lua: &Lua, target: Target) -> mlua::Result<Thread> {
        match target {
            Target::Function(function) => {
                let owner = function_owner(&function);
                let thread = lua.create_thread(function)?;
                if let Some(owner) = owner {
                    self.owners(lua)?.raw_set(&thread, owner)?;
                }
                Ok(thread)
            }
            Target::Thread(thread) => Ok(thread),
        }
    }

    pub(crate) fn thread_owner(&self, lua: &Lua, thread: &Thread) -> Option<crate::instance::Instance> {
        let key = thread_key(thread);
        let running = self.0.running.lock().iter().rev().find(|(running, _)| *running == key).map(|(_, owner)| owner.clone());
        if let Some(owner) = running {
            return owner;
        }
        self.owners(lua).ok()?.raw_get::<Option<crate::instance::Instance>>(thread).ok().flatten()
    }

    fn take_running(&self, key: usize) -> Option<crate::instance::Instance> {
        let mut running = self.0.running.lock();
        let index = running.iter().rposition(|(running, _)| *running == key)?;
        running.remove(index).1
    }

    fn owner_destroyed(&self, lua: &Lua, thread: &Thread) -> bool {
        let destroyed = self.thread_owner(lua, thread).is_some_and(|owner| owner.is_destroyed());
        if destroyed {
            self.forget_thread(lua, thread);
        }
        destroyed
    }

    fn forget_thread(&self, lua: &Lua, thread: &Thread) {
        let key = thread_key(thread);
        let forgotten: Vec<crate::instance::Instance> = self.0.running.lock().iter_mut().filter(|(running, _)| *running == key).filter_map(|(_, owner)| owner.take()).collect();
        drop(forgotten);
        if let Ok(owners) = self.owners(lua) {
            let _ = owners.raw_set(thread, Value::Nil);
        }
    }

    fn stamp(&self, pending: &mut Pending) {
        if pending.epoch.is_none()
            && let Target::Thread(thread) = &pending.target
        {
            let key = thread_key(thread);
            let mut epochs = self.0.epochs.lock();
            let entry = epochs.entry(key).or_default();
            entry.stamps += 1;
            let epoch = entry.epoch;
            drop(epochs);
            pending.epoch = Some(Stamp { epochs: self.0.epochs.clone(), key, epoch });
        }
    }

    fn advance_epoch(&self, thread: &Thread, expected: Option<&Stamp>) -> bool {
        let mut epochs = self.0.epochs.lock();
        let Some(current) = epochs.get_mut(&thread_key(thread)) else {
            return true;
        };
        if expected.is_some_and(|expected| expected.epoch != current.epoch) {
            return false;
        }
        current.epoch += 1;
        true
    }

    pub fn spawn(&self, lua: &Lua, target: Target, args: ResumeArgs) -> mlua::Result<Thread> {
        let thread = match target {
            Target::Function(function) => {
                let owner = function_owner(&function);
                let thread = lua.create_thread(function)?;
                if !owner.as_ref().is_some_and(crate::instance::Instance::is_destroyed) {
                    self.resume_fresh(lua, &thread, owner, args);
                }
                return Ok(thread);
            }
            Target::Thread(thread) => thread,
        };
        if thread.status() != ThreadStatus::Resumable {
            return Err(Error::runtime("cannot spawn a coroutine that is running or dead"));
        }
        self.run(lua, Pending::resume(thread.clone(), args));
        Ok(thread)
    }

    pub fn defer(&self, lua: &Lua, target: Target, args: ResumeArgs) -> mlua::Result<Thread> {
        let thread = self.thread_for(lua, target)?;
        self.queue(Pending::resume(thread.clone(), args));
        Ok(thread)
    }

    pub fn delay(&self, lua: &Lua, seconds: f64, target: Target, args: ResumeArgs) -> mlua::Result<Thread> {
        let thread = self.thread_for(lua, target)?;
        self.schedule(after(seconds), Pending::resume(thread.clone(), args));
        Ok(thread)
    }

    pub fn wait(&self, thread: Thread, seconds: f64) {
        self.schedule(after(seconds), Pending::resume(thread, ResumeArgs::success(ResumeArgs::Elapsed(crate::clock::now()))));
    }

    pub fn queue(&self, mut pending: Pending) {
        if self.is_closed() {
            return;
        }
        self.stamp(&mut pending);
        self.0.queues.lock().deferred.push_back(pending);
        self.wake();
    }

    pub fn queue_thread(&self, thread: Thread, args: ResumeArgs) {
        self.queue(Pending::resume(thread, args));
    }

    pub fn queue_function(&self, function: Function, args: ResumeArgs) {
        self.queue(Pending::call(function, args));
    }

    pub fn schedule(&self, wake: Instant, mut pending: Pending) {
        if self.is_closed() {
            return;
        }
        self.stamp(&mut pending);
        self.push_timer(wake, TimerAction::Resume(pending));
    }

    pub fn schedule_callback(&self, wake: Instant, callback: impl FnOnce(&Lua) + Send + 'static) {
        self.push_timer(wake, TimerAction::Callback(Box::new(callback)));
    }

    fn push_timer(&self, wake: Instant, action: TimerAction) {
        if self.is_closed() {
            return;
        }
        {
            let mut queues = self.0.queues.lock();
            let sequence = queues.sequence;
            queues.sequence += 1;
            queues.timers.push(Timer { wake, sequence, action });
        }
        self.wake();
    }

    pub fn remote(&self) -> SchedulerRemote {
        SchedulerRemote { sender: self.0.completion_tx.clone(), closed: self.0.closed.clone() }
    }

    pub fn pending_work(&self) -> usize {
        let queues = self.0.queues.lock();
        queues.deferred.len() + queues.timers.len() + self.0.completion_rx.len()
    }

    pub fn clear(&self) {
        let (deferred, timers) = {
            let mut queues = self.0.queues.lock();
            (std::mem::take(&mut queues.deferred), std::mem::take(&mut queues.timers))
        };
        drop(deferred);
        drop(timers);
        while self.0.completion_rx.try_recv().is_ok() {}
    }

    pub fn cancel(&self, lua: &Lua, thread: &Thread) -> mlua::Result<()> {
        let pointer = thread_key(thread) as *const c_void;
        let removed: Vec<Pending> = {
            let mut queues = self.0.queues.lock();
            let (cancelled, kept): (VecDeque<Pending>, VecDeque<Pending>) = std::mem::take(&mut queues.deferred).into_iter().partition(|pending| pending.targets(pointer));
            queues.deferred = kept;
            let mut removed: Vec<Pending> = cancelled.into_iter().collect();
            let (cancelled, kept): (Vec<Timer>, Vec<Timer>) = std::mem::take(&mut queues.timers).into_iter().partition(|timer| matches!(&timer.action, TimerAction::Resume(pending) if pending.targets(pointer)));
            queues.timers = kept.into_iter().collect();
            removed.extend(cancelled.into_iter().filter_map(|timer| match timer.action {
                TimerAction::Resume(pending) => Some(pending),
                TimerAction::Callback(_) => None,
            }));
            removed
        };
        drop(removed);
        self.forget_thread(lua, thread);
        match thread.status() {
            ThreadStatus::Resumable => {
                let close: Function = lua.globals().get::<Table>("coroutine")?.get("close")?;
                close.call::<()>(thread)
            }
            ThreadStatus::Running | ThreadStatus::Normal => Err(Error::runtime("cannot cancel a running thread")),
            ThreadStatus::Finished | ThreadStatus::Error => Ok(()),
        }
    }

    pub fn step(&self, lua: &Lua) {
        self.bury();
        while let Ok(completion) = self.0.completion_rx.try_recv() {
            match completion {
                Completion::Resume(pending) => self.run(lua, pending),
                Completion::Run(job) => job(lua),
                Completion::Wake => {}
            }
        }
        let now = crate::clock::now();
        let due: Vec<TimerAction> = {
            let mut queues = self.0.queues.lock();
            let mut due = Vec::new();
            while queues.timers.peek().is_some_and(|timer| timer.wake <= now) {
                if let Some(timer) = queues.timers.pop() {
                    due.push(timer.action);
                }
            }
            due
        };
        for action in due {
            match action {
                TimerAction::Resume(pending) => self.run(lua, pending),
                TimerAction::Callback(callback) => callback(lua),
            }
        }
        self.flush_deferred(lua);
    }

    pub fn flush_deferred(&self, lua: &Lua) {
        if self.0.flushing.swap(true, Ordering::SeqCst) {
            return;
        }
        for _ in 0..MAX_DEFER_ROUNDS {
            let batch: VecDeque<Pending> = {
                let mut queues = self.0.queues.lock();
                if queues.deferred.capacity() > 1024 { std::mem::take(&mut queues.deferred) } else { queues.deferred.drain(..).collect() }
            };
            if batch.is_empty() {
                break;
            }
            for pending in batch {
                self.run(lua, pending);
            }
        }
        self.0.flushing.store(false, Ordering::SeqCst);
    }

    pub fn run(&self, lua: &Lua, pending: Pending) {
        if let Some(guard) = &pending.guard
            && guard.swap(true, Ordering::SeqCst)
        {
            return;
        }
        let epoch = pending.epoch;
        let thread = match pending.target {
            Target::Function(function) => {
                let owner = function_owner(&function);
                match lua.create_thread(function) {
                    Ok(thread) => return self.resume_fresh(lua, &thread, owner, pending.args),
                    Err(error) => return self.0.output.error(error_message(&error)),
                }
            }
            Target::Thread(thread) => thread,
        };
        if thread.status() != ThreadStatus::Resumable {
            self.forget_thread(lua, &thread);
            return;
        }
        if self.owner_destroyed(lua, &thread) {
            return;
        }
        if !self.advance_epoch(&thread, epoch.as_ref()) {
            return;
        }
        drop(epoch);
        let args = match pending.args.into_multi(lua) {
            Ok(args) => args,
            Err(error) => return self.report(lua, &thread, &error),
        };
        self.begin_resume();
        let result = thread.resume::<MultiValue>(args);
        let outermost = self.end_resume();
        if thread.status() != ThreadStatus::Resumable {
            self.forget_thread(lua, &thread);
        }
        if let Err(error) = result {
            self.report(lua, &thread, &error);
        }
        if outermost {
            self.flush_deferred(lua);
        }
    }

    fn resume_fresh(&self, lua: &Lua, thread: &Thread, owner: Option<crate::instance::Instance>, args: ResumeArgs) {
        let args = match args.into_multi(lua) {
            Ok(args) => args,
            Err(error) => return self.report(lua, thread, &error),
        };
        let key = thread_key(thread);
        let tracked = owner.is_some();
        if tracked {
            self.0.running.lock().push((key, owner));
        }
        self.begin_resume();
        let result = thread.resume::<MultiValue>(args);
        let outermost = self.end_resume();
        let owner = if tracked { self.take_running(key) } else { None };
        if let Some(owner) = owner
            && thread.status() == ThreadStatus::Resumable
            && let Ok(owners) = self.owners(lua)
        {
            let _ = owners.raw_set(thread, owner);
        }
        if let Err(error) = result {
            self.report(lua, thread, &error);
        }
        if outermost {
            self.flush_deferred(lua);
        }
    }

    pub fn report(&self, lua: &Lua, thread: &Thread, error: &Error) {
        let message = error_message(error);
        if self.is_halted() && message.contains(HALTED) {
            return;
        }
        let traceback = lua
            .globals()
            .get::<Table>("debug")
            .and_then(|debug| debug.get::<Function>("traceback"))
            .and_then(|traceback| traceback.call::<String>((thread, message.as_str())));
        let location = crate::output::parse_location(&message)
            .and_then(|(chunk, line)| super::runtime_handle(lua).ok().map(|runtime| runtime.locate(chunk, line)));
        self.0.output.write(crate::output::OutputLevel::Error, traceback.unwrap_or(message), false, location);
    }
}

fn function_owner(function: &Function) -> Option<crate::instance::Instance> {
    function.environment().and_then(|environment| environment.raw_get::<Option<crate::instance::Instance>>("script").ok().flatten())
}

pub fn after(seconds: f64) -> Instant {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    crate::clock::now() + Duration::from_secs_f64(seconds)
}

pub fn error_message(error: &Error) -> String {
    match error {
        Error::CallbackError { cause, .. } => error_message(cause),
        Error::WithContext { cause, .. } => error_message(cause),
        Error::RuntimeError(message) => message.clone(),
        other => other.to_string(),
    }
}
