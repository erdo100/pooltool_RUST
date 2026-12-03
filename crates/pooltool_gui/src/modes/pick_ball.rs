//! Port of pooltool/ani/modes/pick_ball.py
//!
//! Pick ball mode (`q`). Upstream the mode is unusable: its task raises
//! `NotImplementedError("Woops, this is in a broken state, don't press that")`
//! before doing anything. Decision D4 (CONTRACT.md 12.2): the message is printed
//! once to stderr and the mode returns to the previous mode instead of crashing
//! the program (`port/keys.md`).
//!
//! The unreachable body of the Python task is ported as far as it does not
//! need the scene ([`PickBallLogic::find_closest_ball`]).
//!
//! The logic is [`PickBallLogic`]; [`PickBallMode`] is the `BaseMode` around it.
//! One thing differs from the tasks of the other modes: the Python body after the
//! `raise` never runs, so the mode needs neither the scene nor the game.

use std::any::Any;
use std::sync::{Arc, Mutex};

use pooltool::constants::is_on_table;
use pooltool::ptmath::norm3d;

use super::call_shot::{BallInfo, TaskStatus, change_to_last_mode};
use super::datatypes::{BaseMode, Mode, ModeArgs, ModeBase, add_shared_task};
use crate::action::Action;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus as PandaTaskStatus;
use crate::tasks;

/// The message of the upstream `NotImplementedError`.
pub const BROKEN_MESSAGE: &str = "Woops, this is in a broken state, don't press that";

/// The line printed to stderr (D4): Python's `NotImplementedError: ...`.
pub fn stderr_line() -> String {
    format!("NotImplementedError: {BROKEN_MESSAGE}")
}

/// The keymap of the mode: `{quit: False, pick_ball: True, done: False}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickBallKeymap {
    pub quit: bool,
    pub pick_ball: bool,
    pub done: bool,
}

impl Default for PickBallKeymap {
    fn default() -> Self {
        PickBallKeymap {
            quit: false,
            pick_ball: true,
            done: false,
        }
    }
}

/// A side effect of the pick ball task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickBallEffect {
    /// `eprintln!` of this line (decision D4).
    PrintStderr(String),
    /// `Global.mode_mgr.change_mode(last_mode)` (decision D4: the previous
    /// mode, which for `q` is `aim` or `view`).
    ChangeModeToLast,
}

/// `PickBallLogic` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct PickBallLogic {
    /// `self.closest_ball`.
    pub closest_ball: Option<String>,
    printed: bool,
}

impl PickBallLogic {
    /// `enter` state: `closest_ball = None`.
    pub fn new() -> Self {
        PickBallLogic::default()
    }

    /// `enter`: `self.closest_ball = None`; the mode prints its message again
    /// the next time the task runs.
    pub fn enter(&mut self) {
        self.closest_ball = None;
        self.printed = false;
    }

    /// `pick_ball_task` with decision D4: the first step prints the error once
    /// and returns to the previous mode; the task ends.
    pub fn pick_ball_task(&mut self) -> (TaskStatus, Vec<PickBallEffect>) {
        let mut out = Vec::new();
        if !self.printed {
            self.printed = true;
            out.push(PickBallEffect::PrintStderr(stderr_line()));
        }
        out.push(PickBallEffect::ChangeModeToLast);
        (TaskStatus::Done, out)
    }

    /// `find_closest_ball`: the on-table ball from `can_cue` closest to the
    /// fixation (first one on ties). Unreachable upstream.
    pub fn find_closest_ball<'a>(
        balls: &'a [BallInfo],
        can_cue: &[String],
        fixation: [f64; 3],
    ) -> Option<&'a BallInfo> {
        let mut d_min = f64::INFINITY;
        let mut closest = None;
        for ball in balls {
            if !can_cue.contains(&ball.id) {
                continue;
            }
            if !is_on_table(ball.state) {
                continue;
            }
            let d = norm3d(&[
                ball.pos[0] - fixation[0],
                ball.pos[1] - fixation[1],
                ball.pos[2] - fixation[2],
            ]);
            if d < d_min {
                d_min = d;
                closest = Some(ball);
            }
        }
        closest
    }
}

/// `PickBallMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::quit, false),
    (Action::pick_ball, true),
    (Action::done, false),
];

/// `PickBallMode`.
pub struct PickBallMode {
    base: ModeBase,
    logic: Arc<Mutex<PickBallLogic>>,
}

impl PickBallMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::pick_ball, DEFAULT_KEYMAP).expect("non-empty keymap"),
            logic: Arc::default(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.closest_ball` (the id).
    pub fn closest_ball(&self) -> Option<String> {
        self.logic
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .closest_ball
            .clone()
    }
}

/// `pick_ball_task` with decision D4.
fn pick_ball_task(ctx: &mut Ctx, logic: &Mutex<PickBallLogic>) -> PandaTaskStatus {
    let (status, effects) = logic
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .pick_ball_task();
    for effect in effects {
        match effect {
            PickBallEffect::PrintStderr(line) => eprintln!("{line}"),
            PickBallEffect::ChangeModeToLast => change_to_last_mode(ctx),
        }
    }
    match status {
        TaskStatus::Cont => PandaTaskStatus::Cont,
        TaskStatus::Done => PandaTaskStatus::Done,
    }
}

impl BaseMode for PickBallMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::RELATIVE);

        self.logic
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .enter();

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.base
            .register_keymap_event(ctx, "q", Action::pick_ball, true);
        self.base
            .register_keymap_event(ctx, "q-up", Action::pick_ball, false);
        self.base
            .register_keymap_event(ctx, "mouse1-up", Action::done, true);

        let logic = Arc::clone(&self.logic);
        tasks::add(ctx, "pick_ball_task", move |ctx, _task| {
            pick_ball_task(ctx, &logic)
        });
        let keymap = self.base.keymap();
        add_shared_task(ctx, keymap);
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        // `remove_ball_highlight()`: nothing to do, the task never picks a ball
        // (`closest_ball` stays `None`).
        tasks::remove(ctx, "shared_task");
        tasks::remove(ctx, "pick_ball_task");
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
