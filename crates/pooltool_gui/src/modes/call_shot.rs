//! Port of pooltool/ani/modes/call_shot.py
//!
//! Call shot mode: while `c` is held, the player picks a ball (the hittable
//! ball closest to the camera fixation) and then a pocket (the pocket closest
//! to the fixation); the choice lands in `ShotConstraints::ball_call` and
//! `pocket_call`.
//!
//! The selection logic is a pure state machine ([`CallShotMode`]): each frame
//! the caller passes a [`CallShotFrame`] (keymap, fixation position, ball
//! snapshots) and gets back the [`CallShotEffect`]s Python performed as side
//! effects (text overlays, highlights, mode change). The scene graph, task
//! manager and mode manager are G11/G12 territory and consume the effects.
//!
//! PREWORK(G14): needs G12: `BaseMode` / `Mode::call_shot`, keymap registration
//! (`escape` quit, `c`/`c-up` call_shot, `mouse1-up` -> `"next"`), `tasks`
//! hookup and `change_mode(last_mode)`; needs G11: `BallRender` nodes for the
//! highlight animation and the transparent ball.

use pooltool::constants::{MotionState, is_on_table};
use pooltool::error::{Error, Result};
use pooltool::objects::table::components::Pocket;
use pooltool::ptmath::norm3d;
use pooltool::ruleset::datatypes::ShotConstraints;

use crate::constants::BALL_HIGHLIGHT;

/// `FONT_OPACITY`.
pub const FONT_OPACITY: f64 = 0.95;

/// The keymap of the mode: `default_keymap` is `{quit: False, call_shot: True,
/// next: False}`; this holds the three flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallShotKeymap {
    pub quit: bool,
    pub call_shot: bool,
    pub next: bool,
}

impl Default for CallShotKeymap {
    fn default() -> Self {
        CallShotKeymap {
            quit: false,
            call_shot: true,
            next: false,
        }
    }
}

/// What a ball looks like to the selection logic (`BallRender._ball`).
#[derive(Debug, Clone, PartialEq)]
pub struct BallInfo {
    /// `ball.id`.
    pub id: String,
    /// `ball.state.rvw[0]`.
    pub pos: [f64; 3],
    /// `ball.state.s`.
    pub state: MotionState,
    /// `ball.params.R`.
    pub radius: f64,
}

/// The `TextOverlay` the modes put at the top of the screen
/// (`frame_color=(0,0,0,0)`, `title_pos=(0,0,0.6)`, `text_scale=0.05`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayMessage {
    pub title: &'static str,
    /// `text_fg`.
    pub text_fg: [f64; 4],
}

impl OverlayMessage {
    /// `frame_color`.
    pub const FRAME_COLOR: [f64; 4] = [0.0, 0.0, 0.0, 0.0];
    /// `title_pos`.
    pub const TITLE_POS: [f64; 3] = [0.0, 0.0, 0.6];
    /// `text_scale`.
    pub const TEXT_SCALE: f64 = 0.05;

    /// A white message of opacity [`FONT_OPACITY`].
    pub const fn white(title: &'static str) -> Self {
        OverlayMessage {
            title,
            text_fg: [1.0, 1.0, 1.0, FONT_OPACITY],
        }
    }
}

/// "Calling shot not required for this shot."
pub const MSG_NOT_REQUIRED: OverlayMessage =
    OverlayMessage::white("Calling shot not required for this shot.");
/// The ball-selection instruction.
pub const MSG_SELECT_BALL: OverlayMessage =
    OverlayMessage::white("Select a ball to call. Click to confirm while holding \"c\".");
/// The pocket-selection instruction.
pub const MSG_SELECT_POCKET: OverlayMessage =
    OverlayMessage::white("Now select a pocket. Click to confirm while holding \"c\".");

/// `self.picking`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picking {
    Ball,
    Pocket,
}

/// A side effect of the call shot task that the scene layer carries out.
#[derive(Debug, Clone, PartialEq)]
pub enum CallShotEffect {
    /// Hide the current instruction message (if any) and show this one.
    ShowMessage(OverlayMessage),
    /// Hide the current instruction message and forget it.
    HideMessage,
    /// `remove_ball_highlight()` for this ball (restore scale, shadow, render
    /// state; stop `call_shot_ball_highlight_animation`; restart its shadow task).
    RemoveBallHighlight(String),
    /// `add_ball_highlight()` for this ball: add the (hidden) transparent ball,
    /// stop the shadow task, start the highlight animation, scale the node by
    /// `ball_highlight["ball_factor"]`.
    AddBallHighlight(String),
    /// `trans_ball.show()`.
    ShowTransBall,
    /// `move_ball_highlight()`: lerp the highlight node and the ball's shadow
    /// to the pocket center `(x, y)` in 0.07 s with `easeInOut`.
    MoveBallHighlight { to_x: f64, to_y: f64 },
    /// `Global.game.log.add_msg(msg, sentiment="neutral")`.
    LogNeutral(String),
    /// `Global.mode_mgr.change_mode(Global.mode_mgr.last_mode)`.
    ChangeModeToLast,
}

/// Duration of the highlight move (`LerpFunc(..., duration=0.07)`).
pub const HIGHLIGHT_MOVE_DURATION: f64 = 0.07;

/// Result of one task step: `task.cont` or `task.done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Cont,
    Done,
}

/// The inputs of `call_shot_task` for one frame.
pub struct CallShotFrame<'a> {
    /// `self.keymap`.
    pub keymap: &'a mut CallShotKeymap,
    /// `cam.fixation.getPos()` (after `cam.move_fixation_via_mouse()`).
    pub fixation: [f64; 3],
    /// `self.scene.balls`, in dict order.
    pub balls: &'a [BallInfo],
    /// `self.scene.multisystem.active.table.pockets`, in dict order.
    pub pockets: &'a [Pocket],
    /// `Global.game.shot_constraints`.
    pub constraints: &'a mut ShotConstraints,
    /// `Global.game.active_player.name`.
    pub player_name: &'a str,
}

/// `CallShotMode` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct CallShotMode {
    /// `self.picking` (`None` before `enter`).
    pub picking: Option<Picking>,
    /// `self.closest_ball` (the ball id).
    pub closest_ball: Option<String>,
    /// `self.closest_pocket` (the pocket id).
    pub closest_pocket: Option<String>,
    /// Whether an instruction message is showing (`self.instruction_message is not None`).
    pub message_shown: bool,
    /// `self.head_raise`.
    pub head_raise: f64,
}

impl CallShotMode {
    /// `__init__`.
    pub fn new() -> Self {
        CallShotMode::default()
    }

    /// `enter`: resets the selection and returns the first message. The caller
    /// also sets the keymap to its default, rotates the camera by `head_raise`
    /// and starts the tasks.
    pub fn enter(&mut self, constraints: &ShotConstraints) -> CallShotEffect {
        self.closest_pocket = None;
        self.closest_ball = None;
        self.picking = Some(Picking::Ball);
        self.message_shown = true;
        if !constraints.call_shot {
            CallShotEffect::ShowMessage(MSG_NOT_REQUIRED)
        } else {
            CallShotEffect::ShowMessage(MSG_SELECT_BALL)
        }
    }

    /// `exit`: the highlight to remove, if any (`picking in ("ball", "pocket")`),
    /// plus hiding the message.
    pub fn exit(&mut self) -> Vec<CallShotEffect> {
        let mut out = Vec::new();
        if matches!(self.picking, Some(Picking::Ball | Picking::Pocket))
            && let Some(id) = &self.closest_ball
        {
            out.push(CallShotEffect::RemoveBallHighlight(id.clone()));
        }
        if self.message_shown {
            out.push(CallShotEffect::HideMessage);
            self.message_shown = false;
        }
        out
    }

    /// `find_closest_ball`: the hittable, on-table ball closest to the
    /// fixation (first one on ties).
    pub fn find_closest_ball<'a>(
        balls: &'a [BallInfo],
        constraints: &ShotConstraints,
        fixation: [f64; 3],
    ) -> Option<&'a BallInfo> {
        let mut d_min = f64::INFINITY;
        let mut closest = None;
        for ball in balls {
            if !constraints.hittable.contains(&ball.id) {
                continue;
            }
            if !is_on_table(ball.state) {
                continue;
            }
            let d = norm3d(&sub3(ball.pos, fixation));
            if d < d_min {
                d_min = d;
                closest = Some(ball);
            }
        }
        closest
    }

    /// `find_closest_pocket`: the pocket whose center is closest to the
    /// fixation (first one on ties).
    pub fn find_closest_pocket(pockets: &[Pocket], fixation: [f64; 3]) -> Option<&Pocket> {
        let mut d_min = f64::INFINITY;
        let mut closest = None;
        for pocket in pockets {
            let d = norm3d(&sub3(pocket.center, fixation));
            if d < d_min {
                d_min = d;
                closest = Some(pocket);
            }
        }
        closest
    }

    /// `call_shot_task` for one frame.
    ///
    /// Errors reproduce Python's crashes: `AssertionError` for a confirm with
    /// nothing selected, `AttributeError` when the closest ball vanishes
    /// (`None.get_node`).
    pub fn call_shot_task(
        &mut self,
        frame: CallShotFrame<'_>,
    ) -> Result<(TaskStatus, Vec<CallShotEffect>)> {
        let mut out = Vec::new();
        if !frame.keymap.call_shot {
            out.push(CallShotEffect::ChangeModeToLast);
            return Ok((TaskStatus::Done, out));
        }

        if !frame.constraints.call_shot {
            // Replaced every frame, exactly like Python.
            out.push(CallShotEffect::ShowMessage(MSG_NOT_REQUIRED));
            self.message_shown = true;
            return Ok((TaskStatus::Cont, out));
        }

        match self.picking {
            Some(Picking::Ball) => {
                let closest =
                    Self::find_closest_ball(frame.balls, frame.constraints, frame.fixation)
                        .map(|b| b.id.clone());
                if closest != self.closest_ball {
                    if let Some(old) = &self.closest_ball {
                        out.push(CallShotEffect::RemoveBallHighlight(old.clone()));
                    }
                    let Some(new) = closest else {
                        return Err(Error::Attribute(
                            "'NoneType' object has no attribute 'get_node'".into(),
                        ));
                    };
                    self.closest_ball = Some(new.clone());
                    out.push(CallShotEffect::AddBallHighlight(new));
                }

                if frame.keymap.next {
                    let Some(ball_id) = self.closest_ball.clone() else {
                        return Err(Error::Assertion(String::new()));
                    };
                    frame.keymap.next = false;
                    frame.constraints.ball_call = Some(ball_id);
                    self.picking = Some(Picking::Pocket);
                    out.push(CallShotEffect::ShowTransBall);
                    out.push(CallShotEffect::ShowMessage(MSG_SELECT_POCKET));
                    self.message_shown = true;
                }
            }
            Some(Picking::Pocket) => {
                let closest = Self::find_closest_pocket(frame.pockets, frame.fixation);
                let closest_id = closest.map(|p| p.id.clone());
                if closest_id != self.closest_pocket {
                    self.closest_pocket = closest_id;
                    if let Some(p) = closest {
                        out.push(CallShotEffect::MoveBallHighlight {
                            to_x: p.center[0],
                            to_y: p.center[1],
                        });
                    }
                }

                if frame.keymap.next {
                    let Some(pocket_id) = self.closest_pocket.clone() else {
                        return Err(Error::Assertion(String::new()));
                    };
                    frame.keymap.next = false;
                    let ball_id = self.closest_ball.clone().ok_or_else(|| {
                        Error::Attribute("'NoneType' object has no attribute '_ball'".into())
                    })?;
                    let msg = format!(
                        "{} called the {} in the '{}' pocket",
                        frame.player_name, ball_id, pocket_id
                    );
                    out.push(CallShotEffect::LogNeutral(msg));
                    frame.constraints.pocket_call = Some(pocket_id);
                    if self.message_shown {
                        out.push(CallShotEffect::HideMessage);
                        self.message_shown = false;
                    }
                    out.push(CallShotEffect::ChangeModeToLast);
                    return Ok((TaskStatus::Done, out));
                }
            }
            None => {}
        }

        Ok((TaskStatus::Cont, out))
    }
}

/// `call_shot_ball_highlight_animation`: `(ball height, shadow alpha scale,
/// shadow scale)` at task time `t`.
pub fn highlight_animation(t: f64) -> (f64, f64, f64) {
    let h = BALL_HIGHLIGHT;
    let phase = t * h.ball_frequency;
    (
        h.ball_offset + h.ball_amplitude * phase.sin(),
        h.shadow_alpha_offset + h.shadow_alpha_amplitude * (-phase).sin(),
        h.shadow_scale_offset + h.shadow_scale_amplitude * phase.sin(),
    )
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
