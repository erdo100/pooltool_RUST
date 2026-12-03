//! Port of pooltool/ani/tasks.py
//!
//! The helpers every mode and widget uses to run named tasks and listen for
//! events. `@require_showbase` is implicit: a [`Ctx`] only exists while the
//! runtime does ([`crate::globals::require_showbase`] covers code that holds
//! only a `World`).
//!
//! | Python | Rust |
//! |---|---|
//! | `has(name)` | [`has`] |
//! | `add(func, name, *args, **kwargs)` (only if no task of that name exists) | [`add`], [`add_with`] (sort, priority, `delay`) |
//! | `add(..., taskChain="simulation", extraArgs=[system], appendTask=True)` | [`add_threaded`] |
//! | `add_later(delay, func, name, ...)` | [`add_later`] |
//! | `remove(name)` | [`remove`] |
//! | `register_event(sequence, func, func_args)` | [`register_event`] |
//!
//! `extraArgs` and `appendTask` do not exist: the closure captures its
//! arguments, and it always gets the `task`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use crate::panda::Ctx;
use crate::panda::messenger::EventParam;
use crate::panda::task::{SORT_SIMULATION_CHAIN, Task, TaskOptions, TaskStatus};

/// `has(name)`: `Global.task_mgr.hasTaskNamed(name)`.
pub fn has(ctx: &mut Ctx, name: &str) -> bool {
    ctx.runtime().task_mgr.has_task_named(name)
}

/// `add(func, name)`: does nothing if a task of that name exists ("If the task
/// already exists, don't add it again").
pub fn add<F>(ctx: &mut Ctx, name: &str, func: F)
where
    F: FnMut(&mut Ctx, &mut Task) -> TaskStatus + Send + Sync + 'static,
{
    add_with(ctx, name, TaskOptions::default(), func);
}

/// `add(func, name, sort=..., priority=..., delay=...)`.
pub fn add_with<F>(ctx: &mut Ctx, name: &str, options: TaskOptions, func: F)
where
    F: FnMut(&mut Ctx, &mut Task) -> TaskStatus + Send + Sync + 'static,
{
    if !has(ctx, name) {
        ctx.runtime().task_mgr.add(name, options, Box::new(func));
    }
}

/// `add_later(delay, func, name)`: `taskMgr.doMethodLater`, with no check for an
/// existing task of the name.
pub fn add_later<F>(ctx: &mut Ctx, delay: f64, name: &str, func: F)
where
    F: FnMut(&mut Ctx, &mut Task) -> TaskStatus + Send + Sync + 'static,
{
    ctx.runtime()
        .task_mgr
        .do_method_later(delay, name, TaskOptions::default(), Box::new(func));
}

/// `remove(name)`: removes every task of that name (no error if there is none).
pub fn remove(ctx: &mut Ctx, name: &str) {
    ctx.runtime().task_mgr.remove(name);
}

/// `register_event(sequence, func, func_args)`: `Global.base.accept`. The
/// sequence is a key (`a`, `escape`, `shift-a`, `a-up`, `a-repeat`), a mouse
/// button (`mouse1`, `mouse1-up`, `wheel_up`) or a message name.
pub fn register_event<F>(ctx: &mut Ctx, sequence: &str, func: F)
where
    F: FnMut(&mut Ctx, &[EventParam]) + Send + Sync + 'static,
{
    ctx.runtime().messenger.accept(sequence, Box::new(func));
}

/// The slot of `Global` that turns the task chain `"simulation"` into Panda's chain
/// without a thread (`Global.task_mgr.setupTaskChain("simulation", numThreads=0)`, what
/// the oracle of the traces does). The game never registers it; a replay of a trace does.
///
/// The work then runs in the first poll of the task, on the main thread, after every task
/// of the default chain of that frame (a chain without a thread is polled after the
/// default chain), so the frame in which `run_simulation` ends does not depend on how
/// fast the machine is. While `held` is `true` the task is polled and does nothing: the
/// traces with `sim_delay_frames` hold `run_simulation` back for that many frames.
#[derive(Debug, Clone, Default)]
pub struct InlineSimulationChain {
    /// Whether the work is held back.
    pub held: Arc<AtomicBool>,
}

/// The sort of the polls of a chain without a thread: after every task of the default
/// chain (the highest of them is `igLoop` at 50).
const SORT_INLINE_CHAIN: i32 = 1000;

/// The task chain `"simulation"`: runs `work` on a thread of its own and calls
/// `done` with its result, on the main thread, in the first frame after it
/// finished. A task named `name` exists from the call until then (what
/// `tasks.has("run_simulation")` asks), and `remove(name)` cancels the
/// completion (the thread still runs to its end and its result is dropped).
/// Like [`add`], it does nothing when a task of that name exists.
pub fn add_threaded<T, W, D>(ctx: &mut Ctx, name: &str, work: W, done: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: FnOnce(&mut Ctx, T) + Send + Sync + 'static,
{
    if has(ctx, name) {
        return;
    }
    let inline = ctx
        .global()
        .get::<InlineSimulationChain>()
        .map(|chain| Arc::clone(&chain.held));
    if let Some(held) = inline {
        let job = Mutex::new(Some((work, done)));
        ctx.runtime().task_mgr.add(
            name,
            TaskOptions::sorted(SORT_INLINE_CHAIN),
            Box::new(move |ctx, _task| {
                if held.load(Ordering::SeqCst) {
                    return TaskStatus::Cont;
                }
                let taken = job.lock().expect("simulation job").take();
                if let Some((work, done)) = taken {
                    done(ctx, work());
                }
                TaskStatus::Done
            }),
        );
        return;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // A closed receiver means the task was removed: nobody wants the result.
        let _ = tx.send(work());
    });
    let rx = Mutex::new(rx);
    let mut done = Some(done);
    ctx.runtime().task_mgr.add(
        name,
        TaskOptions::sorted(SORT_SIMULATION_CHAIN),
        Box::new(move |ctx, _task| {
            let result = rx.lock().expect("simulation channel").try_recv();
            match result {
                Ok(value) => {
                    if let Some(done) = done.take() {
                        done(ctx, value);
                    }
                    TaskStatus::Done
                }
                Err(mpsc::TryRecvError::Empty) => TaskStatus::Cont,
                // The worker panicked: end the task like a finished chain.
                Err(mpsc::TryRecvError::Disconnected) => TaskStatus::Done,
            }
        }),
    );
}
