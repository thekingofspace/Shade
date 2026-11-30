use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, VecDeque};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use mlua::thread::ThreadStatus;
use mlua::{Error, FromLua, Function, Lua, MultiValue, Table, Thread, Value, VmState};
use parking_lot::Mutex;

use super::convert::variants_to_multi;
use crate::instance::Variant;
use crate::output::OutputSink;

const MAX_DEFER_ROUNDS: usize = 64;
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
            Self::Elapsed(start) => Ok(MultiValue::from_vec(vec![Value::Number(start.elapsed().as_secs_f64())])),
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

pub struct Pending {
    target: Target,
    args: ResumeArgs,
    guard: Option<Arc<AtomicBool>>,
    epoch: Option<u64>,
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
        matches!(&self.target, Target::Thread(thread) if thread.to_pointer() == pointer)
    }
}

pub enum Completion {
    Resume(Pending),
    Run(TimerCallback),
}

#[derive(Clone)]
pub struct SchedulerRemote {
    sender: Sender<Completion>,
}

impl SchedulerRemote {
    pub fn resume(&self, thread: Thread, args: ResumeArgs) {
        let _ = self.sender.send(Completion::Resume(Pending::resume(thread, args)));
    }

    pub fn resume_pending(&self, pending: Pending) {
        let _ = self.sender.send(Completion::Resume(pending));
    }

    pub fn run(&self, job: impl FnOnce(&Lua) + Send + 'static) {
        let _ = self.sender.send(Completion::Run(Box::new(job)));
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
    resume_depth: AtomicUsize,
    flushing: AtomicBool,
    resume_started_nanos: AtomicU64,
    execution_budget_nanos: AtomicU64,
    owners: Mutex<std::collections::HashMap<usize, crate::instance::WeakInstance>>,
    epochs: Mutex<std::collections::HashMap<usize, u64>>,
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
            resume_depth: AtomicUsize::new(0),
            flushing: AtomicBool::new(false),
            resume_started_nanos: AtomicU64::new(0),
            execution_budget_nanos: AtomicU64::new(DEFAULT_EXECUTION_BUDGET.as_nanos() as u64),
            owners: Mutex::new(std::collections::HashMap::new()),
            epochs: Mutex::new(std::collections::HashMap::new()),
        }))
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
        let budget = self.0.execution_budget_nanos.load(Ordering::Relaxed);
        if started != 0 && self.now_nanos().saturating_sub(started) > budget {
            return Err(Error::runtime("Script timeout: exhausted allowed execution time"));
        }
        Ok(VmState::Continue)
    }

    pub fn elapsed(&self) -> f64 {
        self.0.started.elapsed().as_secs_f64()
    }

    pub fn output(&self) -> &OutputSink {
        &self.0.output
    }

    fn thread_for(&self, lua: &Lua, target: Target) -> mlua::Result<Thread> {
        match target {
            Target::Function(function) => {
                let owner = function.environment().and_then(|environment| environment.raw_get::<Option<crate::instance::Instance>>("script").ok().flatten());
                let thread = lua.create_thread(function)?;
                if let Some(owner) = owner {
                    let mut owners = self.0.owners.lock();
                    if owners.len() > 4096 {
                        owners.retain(|_, owner| owner.upgrade().is_some_and(|owner| !owner.is_destroyed()));
                    }
                    owners.insert(thread.to_pointer() as usize, owner.downgrade());
                }
                Ok(thread)
            }
            Target::Thread(thread) => Ok(thread),
        }
    }

    pub(crate) fn thread_owner(&self, thread: &Thread) -> Option<crate::instance::Instance> {
        self.0.owners.lock().get(&(thread.to_pointer() as usize)).and_then(|owner| owner.upgrade())
    }

    fn owner_destroyed(&self, thread: &Thread) -> bool {
        let key = thread.to_pointer() as usize;
        let mut owners = self.0.owners.lock();
        let destroyed = owners.get(&key).is_some_and(|owner| owner.upgrade().is_none_or(|owner| owner.is_destroyed()));
        if destroyed {
            owners.remove(&key);
        }
        destroyed
    }

    fn forget_thread(&self, thread: &Thread) {
        self.0.owners.lock().remove(&(thread.to_pointer() as usize));
        if matches!(thread.status(), ThreadStatus::Finished | ThreadStatus::Error) {
            self.0.epochs.lock().remove(&(thread.to_pointer() as usize));
        }
    }

    fn stamp(&self, pending: &mut Pending) {
        if pending.epoch.is_none()
            && let Target::Thread(thread) = &pending.target
        {
            pending.epoch = Some(self.0.epochs.lock().get(&(thread.to_pointer() as usize)).copied().unwrap_or_default());
        }
    }

    fn advance_epoch(&self, thread: &Thread, expected: Option<u64>) -> bool {
        let mut epochs = self.0.epochs.lock();
        let current = epochs.entry(thread.to_pointer() as usize).or_default();
        if expected.is_some_and(|expected| expected != *current) {
            return false;
        }
        *current += 1;
        true
    }

    pub fn spawn(&self, lua: &Lua, target: Target, args: ResumeArgs) -> mlua::Result<Thread> {
        let thread = self.thread_for(lua, target)?;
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
        self.schedule(after(seconds), Pending::resume(thread, ResumeArgs::success(ResumeArgs::Elapsed(Instant::now()))));
    }

    pub fn queue(&self, mut pending: Pending) {
        self.stamp(&mut pending);
        self.0.queues.lock().deferred.push_back(pending);
    }

    pub fn queue_thread(&self, thread: Thread, args: ResumeArgs) {
        self.queue(Pending::resume(thread, args));
    }

    pub fn queue_function(&self, function: Function, args: ResumeArgs) {
        self.queue(Pending::call(function, args));
    }

    pub fn schedule(&self, wake: Instant, mut pending: Pending) {
        self.stamp(&mut pending);
        self.push_timer(wake, TimerAction::Resume(pending));
    }

    pub fn schedule_callback(&self, wake: Instant, callback: impl FnOnce(&Lua) + Send + 'static) {
        self.push_timer(wake, TimerAction::Callback(Box::new(callback)));
    }

    fn push_timer(&self, wake: Instant, action: TimerAction) {
        let mut queues = self.0.queues.lock();
        let sequence = queues.sequence;
        queues.sequence += 1;
        queues.timers.push(Timer { wake, sequence, action });
    }

    pub fn remote(&self) -> SchedulerRemote {
        SchedulerRemote { sender: self.0.completion_tx.clone() }
    }

    pub fn pending_work(&self) -> usize {
        let queues = self.0.queues.lock();
        queues.deferred.len() + queues.timers.len() + self.0.completion_rx.len()
    }

    pub fn clear(&self) {
        let mut queues = self.0.queues.lock();
        queues.deferred.clear();
        queues.timers.clear();
        drop(queues);
        while self.0.completion_rx.try_recv().is_ok() {}
    }

    pub fn cancel(&self, lua: &Lua, thread: &Thread) -> mlua::Result<()> {
        let pointer = thread.to_pointer();
        {
            let mut queues = self.0.queues.lock();
            queues.deferred.retain(|pending| !pending.targets(pointer));
            queues
                .timers
                .retain(|timer| !matches!(&timer.action, TimerAction::Resume(pending) if pending.targets(pointer)));
        }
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
        while let Ok(completion) = self.0.completion_rx.try_recv() {
            match completion {
                Completion::Resume(pending) => self.run(lua, pending),
                Completion::Run(job) => job(lua),
            }
        }
        let now = Instant::now();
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
            let batch: Vec<Pending> = self.0.queues.lock().deferred.drain(..).collect();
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
        let existing = matches!(pending.target, Target::Thread(_));
        let epoch = pending.epoch;
        let thread = match self.thread_for(lua, pending.target) {
            Ok(thread) => thread,
            Err(error) => return self.0.output.error(error_message(&error)),
        };
        if thread.status() != ThreadStatus::Resumable {
            self.forget_thread(&thread);
            return;
        }
        if existing && self.owner_destroyed(&thread) {
            return;
        }
        if existing && !self.advance_epoch(&thread, epoch) {
            return;
        }
        let args = match pending.args.into_multi(lua) {
            Ok(args) => args,
            Err(error) => return self.report(lua, &thread, &error),
        };
        self.begin_resume();
        let result = thread.resume::<MultiValue>(args);
        let outermost = self.end_resume();
        if thread.status() != ThreadStatus::Resumable {
            self.forget_thread(&thread);
        }
        if let Err(error) = result {
            self.report(lua, &thread, &error);
        }
        if outermost {
            self.flush_deferred(lua);
        }
    }

    pub fn report(&self, lua: &Lua, thread: &Thread, error: &Error) {
        let message = error_message(error);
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

pub fn after(seconds: f64) -> Instant {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    Instant::now() + Duration::from_secs_f64(seconds)
}

pub fn error_message(error: &Error) -> String {
    match error {
        Error::CallbackError { cause, .. } => error_message(cause),
        Error::WithContext { cause, .. } => error_message(cause),
        Error::RuntimeError(message) => message.clone(),
        other => other.to_string(),
    }
}
