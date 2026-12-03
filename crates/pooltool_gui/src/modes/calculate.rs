//! Port of pooltool/ani/modes/calculate.py
//!
//! Calculate mode. Package G15: the pure decision logic ([`calculate_view_step`]) and
//! [`CalculateMode`], which runs the simulation of the active system on a thread of the
//! task chain `"simulation"` ([`tasks::add_threaded`]) and changes to shot mode when it
//! is done.
//!
//! # What differs from Python
//!
//! * **The simulation runs on a copy.** Python simulates the active system in place on
//!   the thread; here the thread simulates a clone and the finished system replaces the
//!   multisystem's system at the same index in the first frame after (a scene that was
//!   closed meanwhile drops the result). The simulation engine is built on the thread
//!   from `settings.gameplay.three_dimensional`, as `run_simulation` does.
//! * **`run_simulation` ends in the frame after the thread finished**, not on the thread,
//!   so `tasks.has("run_simulation")` flips one frame later than in Python, where the
//!   thread removes the task at once. The real duration depends on the machine anyway
//!   (`sim_delay_frames` in the traces: a replay closes a [`SimulationHold`] and opens it
//!   in the frame where the trace's simulation ends).
//! * **The simulation panics** (`expect`) where Python raises out of the task.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use pooltool::evolution::engine::SimulationEngine;
use pooltool::evolution::event_based::simulate::{SimulateOptions, simulate_in_place};
use pooltool::physics::resolve::resolver::Resolver;
use pooltool::system::datatypes::System;

use super::datatypes::{
    BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, Overlay, add_shared_task, change_mode,
};
use super::shot::{
    ShotEnter, cam_move_fixation_via_mouse, cam_rotate_via_mouse, cam_zoom_via_mouse, mouse_touch,
    with_scene,
};
use crate::action::Action;
use crate::constants::ROTATE_DOWNTIME;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::task::{Task, TaskStatus};
use crate::scene::SceneController;
use crate::tasks;

/// `CalculateMode.default_keymap`.
pub const DEFAULT_KEYMAP: [(Action, bool); 4] = [
    (Action::move_, false),
    (Action::quit, false),
    (Action::zoom, false),
    (Action::show_help, false),
];

/// Title of the overlay shown after a quarter second.
pub const OVERLAY_TITLE: &str = "Calculating shot...";

/// Seconds after which the overlay appears (`task.time > 0.25`).
pub const OVERLAY_DELAY: f64 = 0.25;

/// Keymap events `CalculateMode.enter` registers, in order.
pub const KEYMAP_EVENTS: [(&str, Action, bool); 7] = [
    ("escape", Action::quit, true),
    ("mouse1", Action::zoom, true),
    ("mouse1-up", Action::zoom, false),
    ("a", Action::aim, true),
    ("v", Action::move_, true),
    ("v-up", Action::move_, false),
    ("h", Action::show_help, true),
];

/// The branch `calculate_view_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalculateStep {
    pub kind: CalculateStepKind,
    /// The overlay is shown this frame (only in the rotate branch, after 0.25 s).
    pub show_overlay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalculateStepKind {
    /// The `run_simulation` task is gone: change to shot mode with `build_animations`.
    ChangeToShot,
    ZoomViaMouse,
    MoveFixationViaMouse,
    /// Within the downtime: `mouse.touch()` instead of rotating.
    TouchMouse,
    RotateViaMouse,
}

/// `CalculateMode.calculate_view_task`.
pub fn calculate_view_step(
    simulation_running: bool,
    zoom: bool,
    move_: bool,
    task_time: f64,
) -> CalculateStep {
    let (kind, show_overlay) = if !simulation_running {
        (CalculateStepKind::ChangeToShot, false)
    } else if zoom {
        (CalculateStepKind::ZoomViaMouse, false)
    } else if move_ {
        (CalculateStepKind::MoveFixationViaMouse, false)
    } else {
        let kind = if task_time < ROTATE_DOWNTIME {
            CalculateStepKind::TouchMouse
        } else {
            CalculateStepKind::RotateViaMouse
        };
        (kind, task_time > OVERLAY_DELAY)
    };
    CalculateStep { kind, show_overlay }
}

/// Name of the task that stands for the thread of the simulation.
pub const SIMULATION_TASK: &str = "run_simulation";

/// The slot of `Global` that holds the simulation thread back while it is `true`. The game
/// never registers it; a replay of a trace with `sim_delay_frames` does, because the
/// duration of a real simulation depends on the machine and the trace's does not (Python
/// holds `run_simulation` back for that many frames).
#[derive(Debug, Clone, Default)]
pub struct SimulationHold(pub Arc<AtomicBool>);

/// `CalculateMode.run_simulation(system)`: the simulation of one system, with the engine
/// the gameplay settings ask for.
pub fn run_simulation(mut system: System) -> pooltool::error::Result<System> {
    let is_3d = pooltool::config::settings().gameplay()?.three_dimensional;
    let engine = SimulationEngine::new(is_3d, Some(Resolver::default(is_3d)?))?;
    let options = SimulateOptions {
        engine: Some(&engine),
        inplace: true,
        ..SimulateOptions::default()
    };
    simulate_in_place(&mut system, &options)?;
    Ok(system)
}

/// `CalculateMode`.
pub struct CalculateMode {
    base: ModeBase,
    /// `self.shot_sim_overlay`: built on every `enter`, shared with the view task.
    overlay: Arc<Mutex<Option<Overlay>>>,
}

impl CalculateMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::calculate, &DEFAULT_KEYMAP).expect("non-empty keymap"),
            overlay: Arc::new(Mutex::new(None)),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// Whether the "Calculating shot..." overlay is shown.
    pub fn overlay_visible(&self) -> bool {
        lock(&self.overlay)
            .as_ref()
            .is_some_and(Overlay::is_visible)
    }
}

fn lock(overlay: &Mutex<Option<Overlay>>) -> std::sync::MutexGuard<'_, Option<Overlay>> {
    overlay.lock().unwrap_or_else(|p| p.into_inner())
}

/// `CalculateMode.calculate_view_task`.
fn calculate_view_task(
    ctx: &mut Ctx,
    task: &mut Task,
    keymap: &KeymapHandle,
    overlay: &Mutex<Option<Overlay>>,
) -> TaskStatus {
    let step = calculate_view_step(
        tasks::has(ctx, SIMULATION_TASK),
        keymap.get(Action::zoom),
        keymap.get(Action::move_),
        task.time,
    );
    match step.kind {
        CalculateStepKind::ChangeToShot => {
            // simulation calculation is finished
            change_mode(
                ctx,
                Mode::shot,
                ModeArgs::none(),
                ModeArgs::new(ShotEnter {
                    build_animations: true,
                    loop_: false,
                }),
            );
        }
        CalculateStepKind::ZoomViaMouse => cam_zoom_via_mouse(ctx),
        CalculateStepKind::MoveFixationViaMouse => cam_move_fixation_via_mouse(ctx),
        // This catch helps prevent the shot follow through from moving the camera, which
        // is annoying and no one would want. So instead of rotating the camera, we just
        // touch the mouse so there is not a big jump the next time the camera is truly
        // rotated
        CalculateStepKind::TouchMouse => mouse_touch(ctx),
        CalculateStepKind::RotateViaMouse => cam_rotate_via_mouse(ctx),
    }
    if step.show_overlay {
        let mut guard = lock(overlay);
        if let Some(overlay) = guard.as_mut() {
            overlay.show(ctx);
        }
    }
    TaskStatus::Cont
}

impl BaseMode for CalculateMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::RELATIVE);

        *lock(&self.overlay) = Some(Overlay::new(
            ctx,
            OVERLAY_TITLE,
            [0.0, 0.0, 0.0, 0.4],
            [0.0, 0.0, -0.2],
        ));

        // `tasks.add(self.run_simulation, ..., extraArgs=[self.scene.multisystem.active],
        // taskChain="simulation")`
        let (index, system) = with_scene(ctx, |_, scene: &mut SceneController| {
            let index = scene.multisystem.active_index.expect("AssertionError");
            (
                index,
                scene.multisystem.active().expect("active system").clone(),
            )
        });
        let hold = ctx
            .global()
            .get::<SimulationHold>()
            .map(|hold| Arc::clone(&hold.0));
        tasks::add_threaded(
            ctx,
            SIMULATION_TASK,
            move || {
                if let Some(hold) = hold {
                    while hold.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                run_simulation(system).expect("run_simulation")
            },
            move |ctx, simulated| {
                // A scene that was closed meanwhile has nobody to give the result to.
                let _ = ctx.slot_scope::<SceneController, _>(|_, scene| {
                    if let Ok(slot) = scene.multisystem.get_mut(index) {
                        *slot = simulated;
                    }
                });
            },
        );

        for (event, action, value) in KEYMAP_EVENTS {
            self.base.register_keymap_event(ctx, event, action, value);
        }

        let keymap = self.base.keymap();
        let overlay = Arc::clone(&self.overlay);
        tasks::add(ctx, "calculate_view_task", move |ctx, task| {
            calculate_view_task(ctx, task, &keymap, &overlay)
        });
        add_shared_task(ctx, self.base.keymap());
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "calculate_view_task");
        tasks::remove(ctx, "shared_task");

        if let Some(overlay) = lock(&self.overlay).as_mut() {
            overlay.hide(ctx);
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CalculateStepKind::*;

    #[test]
    fn finished_simulation_wins() {
        assert_eq!(
            calculate_view_step(false, true, true, 0.0).kind,
            ChangeToShot
        );
    }

    #[test]
    fn zoom_before_move_and_no_overlay_there() {
        let s = calculate_view_step(true, true, true, 1.0);
        assert_eq!((s.kind, s.show_overlay), (ZoomViaMouse, false));
        let s = calculate_view_step(true, false, true, 1.0);
        assert_eq!((s.kind, s.show_overlay), (MoveFixationViaMouse, false));
    }

    #[test]
    fn downtime_touches_and_overlay_after_a_quarter_second() {
        let s = calculate_view_step(true, false, false, 0.1);
        assert_eq!((s.kind, s.show_overlay), (TouchMouse, false));
        // 0.25 < t < 0.3 touches the mouse but already shows the overlay.
        let s = calculate_view_step(true, false, false, 0.28);
        assert_eq!((s.kind, s.show_overlay), (TouchMouse, true));
        let s = calculate_view_step(true, false, false, 0.3);
        assert_eq!((s.kind, s.show_overlay), (RotateViaMouse, true));
    }

    #[test]
    fn keymap_registration() {
        assert_eq!(KEYMAP_EVENTS[0], ("escape", Action::quit, true));
        assert_eq!(DEFAULT_KEYMAP.len(), 4);
    }
}
