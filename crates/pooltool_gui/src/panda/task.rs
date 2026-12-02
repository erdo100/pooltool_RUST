//! No Python original (Panda3D `AsyncTaskManager`, `direct.task.Task`).
//!
//! pooltool's modes and widgets are driven by named tasks: `taskMgr.add(func,
//! name)` (through `ani/tasks.py`), `doMethodLater(delay, func, name)`,
//! `taskMgr.remove(name)`, `hasTaskNamed(name)`, and `task.time`. The rules of
//! this port were measured on Panda3D itself with a manual clock
//! (`oracle/gen_g01.py`, `fixtures/gui/g01/tasks.json`):
//!
//! * **Order.** A frame (`step`) runs the active tasks in the order of
//!   `(sort, priority, start time, creation order)`: lower `sort` first, then
//!   lower `priority`, then the task that started earlier (the time it was
//!   added, or for a delayed task the time it woke up), then the one that was
//!   created first. So a task that wakes from a delay runs after the tasks of
//!   equal sort that started before its wake time, and before those that
//!   started later.
//! * **Added during a frame.** A new task whose `sort` is not lower than the
//!   sort that is being serviced runs in the same frame, after the ones queued
//!   before it; a task with a lower sort starts next frame. Tasks added between
//!   two frames start in the next frame.
//! * **Delays.** A task with a delay (`do_method_later`, `delay=`, or the
//!   result [`TaskStatus::Again`]) sleeps until `wake_time = frame time when it
//!   was added (or returned) + delay`. The frame ends with `clock.tick()`; then
//!   every sleeper whose wake time has been reached is queued for the next
//!   frame. `task.time` is the frame time minus the wake time, so a task with
//!   delay 0 added between frames runs in the following frame with
//!   `time = dt`.
//! * **`task.time`** is the frame time minus the start time (the time the task
//!   was added, or its wake time), `task.frame` the number of frames since.
//! * **Results.** `Cont` runs again next frame, `Done` (and a task function that
//!   returns nothing in Python) ends the task, `Again` sleeps for
//!   `task.delay_time` seconds.
//! * **Names.** Several tasks may share a name; `remove(name)` removes all of
//!   them, also sleeping ones and the one that is running (its result is then
//!   ignored); `has_task_named` sees sleeping tasks too.
//!
//! The default tasks of `ShowBase` keep their Panda sorts: `dataLoop` -50 (input
//! becomes events), `eventManager` 0 (events are dispatched, before any
//! pooltool task of sort 0 because it was added first), `ivalLoop` 20 (the
//! intervals), `collisionLoop` 30 and `simplepbr update` 49 (added by the
//! packages that own them), `igLoop` 50 (rendering, which Bevy does after the
//! frame system).

use std::collections::{BTreeSet, HashMap};

use super::{Ctx, PandaRuntime, clock::Clock};

/// Sort of Panda's `resetPrevTransform` task.
pub const SORT_RESET_PREV_TRANSFORM: i32 = -51;
/// Sort of `dataLoop`: polls the input devices.
pub const SORT_DATA_LOOP: i32 = -50;
/// Sort of the simulation chain's completion check (no Panda counterpart).
pub const SORT_SIMULATION_CHAIN: i32 = -40;
/// Sort of `eventManager` and of every task that pooltool adds without a sort.
pub const SORT_EVENT_MANAGER: i32 = 0;
/// Sort of `ivalLoop`: the interval manager.
pub const SORT_IVAL_LOOP: i32 = 20;
/// Sort of `collisionLoop` (`CollisionTraverser`, added by G10).
pub const SORT_COLLISION_LOOP: i32 = 30;
/// Sort of simplepbr's `simplepbr update` task (added by G03).
pub const SORT_SIMPLEPBR_UPDATE: i32 = 49;
/// Sort of `igLoop`: rendering.
pub const SORT_IG_LOOP: i32 = 50;

/// What a task function returns (`task.cont`, `task.done`, `task.again`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Cont,
    Done,
    Again,
}

/// The `task` argument of a task function.
#[derive(Debug, Clone)]
pub struct Task {
    pub id: TaskId,
    pub name: String,
    /// `task.time`: seconds since the task started (its add or wake time).
    pub time: f64,
    /// `task.frame`: frames since the task started.
    pub frame: u64,
    /// `task.dt`: duration of the previous frame.
    pub dt: f64,
    /// `task.delayTime`: set before returning [`TaskStatus::Again`].
    pub delay_time: Option<f64>,
}

/// A task function. Python's `extraArgs` and `appendTask` are closure captures.
pub type TaskFn = Box<dyn FnMut(&mut Ctx, &mut Task) -> TaskStatus + Send + Sync>;

/// Identity of a task (stays valid until the task ends).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub u64);

/// The keyword arguments of `taskMgr.add`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TaskOptions {
    /// `sort` (Panda default 0).
    pub sort: i32,
    /// `priority` (Panda default 0; lower runs first among equal sorts).
    pub priority: i32,
    /// `delay=` of `add` and the first argument of `doMethodLater`.
    pub delay: Option<f64>,
}

impl TaskOptions {
    pub fn sorted(sort: i32) -> Self {
        Self {
            sort,
            ..Self::default()
        }
    }

    pub fn delayed(delay: f64) -> Self {
        Self {
            delay: Some(delay),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// In `active` or `next_active`.
    Active,
    Running,
    Sleeping(f64),
}

/// Order of the queue: sort, priority, start time (bit pattern of a
/// non-negative f64 orders like the number), creation order.
type Key = (i32, i32, u64, TaskId);

struct Entry {
    name: String,
    sort: i32,
    priority: i32,
    state: State,
    start_time: f64,
    start_frame: u64,
    func: Option<TaskFn>,
    /// The task was removed while it ran.
    removed: bool,
    delay_time: Option<f64>,
}

impl Entry {
    fn key(&self, id: TaskId) -> Key {
        (
            self.sort,
            self.priority,
            self.start_time.max(0.0).to_bits(),
            id,
        )
    }
}

/// A task taken out of the manager for a call; give it back with
/// [`TaskMgr::finish`].
pub struct Running {
    id: TaskId,
    func: TaskFn,
    pub task: Task,
}

impl Running {
    /// Runs the task function.
    pub fn run(&mut self, ctx: &mut Ctx) -> TaskStatus {
        (self.func)(ctx, &mut self.task)
    }
}

/// The task manager of the `taskMgr` global: one task chain, owned by the
/// runtime together with the frame clock.
pub struct TaskMgr {
    clock: Clock,
    entries: HashMap<TaskId, Entry>,
    /// The tasks of the frame in progress, ordered by [`Entry::key`].
    active: BTreeSet<Key>,
    /// Tasks for the next frame, in queueing order.
    next_active: Vec<TaskId>,
    sleeping: Vec<TaskId>,
    next_id: u64,
    /// Sort of the task that ran last in this frame (`i32::MIN` between frames).
    current_sort: i32,
}

impl Default for TaskMgr {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskMgr {
    pub fn new() -> Self {
        Self {
            clock: Clock::new(),
            entries: HashMap::new(),
            active: BTreeSet::new(),
            next_active: Vec::new(),
            sleeping: Vec::new(),
            next_id: 0,
            current_sort: i32::MIN,
        }
    }

    /// `Global.clock` (`globalClock`).
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    pub fn clock_mut(&mut self) -> &mut Clock {
        &mut self.clock
    }

    /// `taskMgr.add(func, name, sort=, priority=, delay=)`.
    pub fn add(&mut self, name: &str, options: TaskOptions, func: TaskFn) -> TaskId {
        self.next_id += 1;
        let id = TaskId(self.next_id);
        let now = self.clock.frame_time();
        let mut entry = Entry {
            name: name.to_string(),
            sort: options.sort,
            priority: options.priority,
            state: State::Active,
            start_time: now,
            start_frame: self.clock.frame_count(),
            func: Some(func),
            removed: false,
            delay_time: None,
        };
        match options.delay {
            Some(delay) => {
                let wake = now + delay;
                entry.state = State::Sleeping(wake);
                entry.start_time = wake;
                self.entries.insert(id, entry);
                self.sleeping.push(id);
            }
            None => {
                let key = entry.key(id);
                let joins_this_frame = entry.sort >= self.current_sort;
                self.entries.insert(id, entry);
                if joins_this_frame {
                    self.active.insert(key);
                } else {
                    self.next_active.push(id);
                }
            }
        }
        id
    }

    /// `taskMgr.doMethodLater(delay, func, name)`.
    pub fn do_method_later(
        &mut self,
        delay: f64,
        name: &str,
        mut options: TaskOptions,
        func: TaskFn,
    ) -> TaskId {
        options.delay = Some(delay);
        self.add(name, options, func)
    }

    /// `taskMgr.hasTaskNamed(name)`.
    pub fn has_task_named(&self, name: &str) -> bool {
        self.entries.values().any(|e| e.name == name && !e.removed)
    }

    /// `taskMgr.getTasksNamed(name)`, oldest first.
    pub fn get_tasks_named(&self, name: &str) -> Vec<TaskId> {
        let mut ids: Vec<TaskId> = self
            .entries
            .iter()
            .filter(|(_, e)| e.name == name && !e.removed)
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        ids
    }

    /// `[t.name for t in taskMgr.getAllTasks()]`, oldest first.
    pub fn all_task_names(&self) -> Vec<String> {
        let mut ids: Vec<&TaskId> = self.entries.keys().collect();
        ids.sort();
        ids.into_iter()
            .filter(|id| !self.entries[*id].removed)
            .map(|id| self.entries[id].name.clone())
            .collect()
    }

    /// `taskMgr.remove(name)`: removes every task of that name; returns how many.
    pub fn remove(&mut self, name: &str) -> usize {
        let ids = self.get_tasks_named(name);
        let n = ids.len();
        for id in ids {
            self.remove_id(id);
        }
        n
    }

    /// `task.remove()`.
    pub fn remove_id(&mut self, id: TaskId) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.state == State::Running {
            // The function is out of the manager; `finish` drops the task.
            entry.removed = true;
            return;
        }
        let key = entry.key(id);
        self.entries.remove(&id);
        self.active.remove(&key);
        self.next_active.retain(|t| *t != id);
        self.sleeping.retain(|t| *t != id);
    }

    /// The next task of this frame, taken out for a call.
    pub fn pop_next(&mut self) -> Option<Running> {
        let (sort, _, _, id) = self.active.pop_first()?;
        self.current_sort = sort;
        let now = self.clock.frame_time();
        let frame = self.clock.frame_count();
        let dt = self.clock.dt();
        let entry = self
            .entries
            .get_mut(&id)
            .expect("an active task has an entry");
        entry.state = State::Running;
        entry.delay_time = None;
        let func = entry.func.take().expect("an active task has its function");
        Some(Running {
            id,
            func,
            task: Task {
                id,
                name: entry.name.clone(),
                time: now - entry.start_time,
                frame: frame.saturating_sub(entry.start_frame),
                dt,
                delay_time: None,
            },
        })
    }

    /// Takes a task back after its call.
    pub fn finish(&mut self, running: Running, status: TaskStatus) {
        let Running { id, func, task } = running;
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.removed {
            self.entries.remove(&id);
            return;
        }
        match status {
            TaskStatus::Done => {
                self.entries.remove(&id);
            }
            TaskStatus::Cont => {
                entry.func = Some(func);
                entry.state = State::Active;
                self.next_active.push(id);
            }
            TaskStatus::Again => {
                let now = self.clock.frame_time();
                let wake = now + task.delay_time.unwrap_or(0.0);
                entry.func = Some(func);
                entry.state = State::Sleeping(wake);
                entry.start_time = wake;
                self.sleeping.push(id);
            }
        }
    }

    /// Ends the frame: tick the clock, wake the sleepers whose time has come,
    /// and queue everything for the next frame.
    pub fn end_frame(&mut self) {
        self.current_sort = i32::MIN;
        self.clock.tick();
        let now = self.clock.frame_time();
        let frame = self.clock.frame_count();

        // Sleepers whose wake time has been reached, earliest first.
        let mut waking: Vec<(f64, TaskId)> = self
            .sleeping
            .iter()
            .filter_map(|id| match self.entries[id].state {
                State::Sleeping(wake) if wake <= now => Some((wake, *id)),
                _ => None,
            })
            .collect();
        waking.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, id) in &waking {
            self.sleeping.retain(|t| t != id);
            let entry = self.entries.get_mut(id).expect("sleeper has an entry");
            entry.state = State::Active;
            entry.start_frame = frame;
            self.next_active.push(*id);
        }

        for id in std::mem::take(&mut self.next_active) {
            if let Some(entry) = self.entries.get(&id) {
                self.active.insert(entry.key(id));
            }
        }
    }
}

/// `taskMgr.step()`: runs one frame of the task manager and ticks the clock.
pub fn step(ctx: &mut Ctx) {
    loop {
        let next = ctx
            .world()
            .resource_mut::<PandaRuntime>()
            .task_mgr
            .pop_next();
        let Some(mut running) = next else {
            break;
        };
        let status = running.run(ctx);
        ctx.world()
            .resource_mut::<PandaRuntime>()
            .task_mgr
            .finish(running, status);
    }
    ctx.world()
        .resource_mut::<PandaRuntime>()
        .task_mgr
        .end_frame();
}
