//! Port of pooltool/ani/modes/pick_ball.py
//!
//! Pick ball mode (`q`). Upstream the mode is unusable: its task raises
//! `NotImplementedError("Woops, this is in a broken state, don't press that")`
//! before doing anything. Decision D4 (CONTRACT.md 12.2): the message is printed
//! once to stderr and the mode returns to the previous mode instead of crashing
//! the program (`port/keys.md`).
//!
//! The unreachable body of the Python task is ported as far as it does not
//! need the scene ([`PickBallMode::find_closest_ball`]).
//!
//! PREWORK(G14): needs G12: `BaseMode` / `Mode::pick_ball`, keymap
//! registration (`escape` quit, `q`/`q-up` pick_ball, `mouse1-up` -> `"done"`),
//! task hookup, and the mode manager's `last_mode`.

use pooltool::constants::is_on_table;
use pooltool::ptmath::norm3d;

use super::call_shot::{BallInfo, TaskStatus};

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

/// `PickBallMode` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct PickBallMode {
    /// `self.closest_ball`.
    pub closest_ball: Option<String>,
    printed: bool,
}

impl PickBallMode {
    /// `enter` state: `closest_ball = None`.
    pub fn new() -> Self {
        PickBallMode::default()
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
