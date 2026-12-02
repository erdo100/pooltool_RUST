//! Port of pooltool/ani/modes/ball_in_hand.py
//!
//! Ball in hand mode: while `g` is held, the player picks a movable ball (the
//! one closest to the camera fixation) and drags it over the table (the ball
//! follows the fixation in x/y); a click places it unless it would overlap
//! another ball.
//!
//! Like [`super::call_shot`], the logic is a pure state machine
//! ([`BallInHandMode`]) returning [`BallInHandEffect`]s for the scene layer.
//!
//! PREWORK(G14): needs G12: `BaseMode` / `Mode::ball_in_hand`, keymap
//! registration (`escape` quit, `g`/`g-up` ball_in_hand, `mouse1-up` ->
//! `"next"`), the task hookup and `change_mode(last_mode, {load_prev_cam:
//! false})`; needs G11: `BallRender` nodes (`pos`, `shadow`, `sphere`),
//! `set_render_state_as_object_state()` and
//! `set_object_state_as_render_state(patch=True)`.
//!
//! Note: the Python mode never restricts the placement to the head string or
//! the semicircle; only `BallInHandOptions::NONE` (do nothing) is checked. The
//! port keeps that.

use pooltool::constants::is_on_table;
use pooltool::error::{Error, Result};
use pooltool::ptmath::norm3d;
use pooltool::ruleset::datatypes::{BallInHandOptions, ShotConstraints};

use super::call_shot::{BallInfo, OverlayMessage, TaskStatus};

/// The keymap of the mode: `default_keymap` is `{quit: False, ball_in_hand:
/// True, next: False}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BallInHandKeymap {
    pub quit: bool,
    pub ball_in_hand: bool,
    pub next: bool,
}

impl Default for BallInHandKeymap {
    fn default() -> Self {
        BallInHandKeymap {
            quit: false,
            ball_in_hand: true,
            next: false,
        }
    }
}

/// "Select a ball to move. ..."
pub const MSG_SELECT_BALL: OverlayMessage =
    OverlayMessage::white("Select a ball to move. Click to confirm while holding \"g\".");
/// "No balls are available to move."
pub const MSG_NO_BALLS: OverlayMessage = OverlayMessage::white("No balls are available to move.");
/// The placement instruction.
pub const MSG_PLACE_BALL: OverlayMessage =
    OverlayMessage::white("Move the ball to a valid position. Click to place while holding \"g\".");
/// The error shown for an overlapping placement (reddish).
pub const MSG_INVALID: OverlayMessage = OverlayMessage {
    title: "Invalid position! Balls cannot overlap.",
    text_fg: [1.0, 0.5, 0.5, 0.9],
};
/// The error message disappears after this many seconds.
pub const INVALID_MESSAGE_DELAY: f64 = 1.5;

/// `self.picking`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BallInHandPicking {
    Ball,
    Placement,
}

/// A side effect of the ball in hand task for the scene layer.
#[derive(Debug, Clone, PartialEq)]
pub enum BallInHandEffect {
    /// Hide the current instruction message (if any) and show this one.
    ShowMessage(OverlayMessage),
    /// Hide the message and forget it.
    HideMessage,
    /// Remove the clear-the-error task `reset_instruction` if it is pending.
    CancelResetInstruction,
    /// `tasks.add(reset_instruction, "reset_instruction", delay=1.5)`: hides
    /// the current message after the delay.
    ResetInstructionAfter(f64),
    /// `remove_grab_selection_highlight()` for this ball.
    RemoveGrabSelectionHighlight(String),
    /// `add_grab_selection_highlight()` for this ball.
    AddGrabSelectionHighlight(String),
    /// `cam.move_fixation(ball node position)`.
    MoveFixation([f64; 3]),
    /// `add_transparent_ball()` for the grabbed ball.
    AddTransparentBall,
    /// `remove_transparent_ball()`.
    RemoveTransparentBall,
    /// `move_grabbed_ball()`: node and shadow x/y = fixation x/y.
    MoveGrabbedBall { x: f64, y: f64 },
    /// `grabbed_ball.set_object_state_as_render_state(patch=True)`.
    CommitPlacement(String),
    /// `grabbed_ball.set_render_state_as_object_state()`.
    RestoreRenderState(String),
    /// `Global.mode_mgr.change_mode(last_mode)`; with `load_prev_cam: false`
    /// when `load_prev_cam` is false (the `g` key was released).
    ChangeModeToLast { load_prev_cam: bool },
}

/// The inputs of `ball_in_hand_task` for one frame.
pub struct BallInHandFrame<'a> {
    pub keymap: &'a mut BallInHandKeymap,
    /// `cam.fixation.getPos()` (after `cam.move_fixation_via_mouse()`).
    pub fixation: [f64; 3],
    /// `self.scene.balls`, in dict order, with `pos` = `state.rvw[0]`.
    pub balls: &'a [BallInfo],
    /// `self.grab_ball_node.getPos()` of the grabbed ball (the render node,
    /// which `move_grabbed_ball` has moved to the fixation).
    pub grabbed_node_pos: [f64; 3],
    pub constraints: &'a ShotConstraints,
}

/// `BallInHandMode` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct BallInHandMode {
    /// `self.picking`.
    pub picking: Option<BallInHandPicking>,
    /// `self.grabbed_ball` (the ball id).
    pub grabbed_ball: Option<String>,
    /// Whether an instruction message is showing.
    pub message_shown: bool,
}

impl BallInHandMode {
    /// `__init__`.
    pub fn new() -> Self {
        BallInHandMode::default()
    }

    /// `enter`: picks the first phase from `movable` and returns the message
    /// to show. `KeyError` if the single movable ball is not in the scene.
    pub fn enter(
        &mut self,
        constraints: &ShotConstraints,
        scene_ball_ids: &[&str],
    ) -> Result<BallInHandEffect> {
        self.grabbed_ball = None;
        self.picking = None;
        let msg = match &constraints.movable {
            None => {
                self.picking = Some(BallInHandPicking::Ball);
                MSG_SELECT_BALL
            }
            Some(m) if m.is_empty() => MSG_NO_BALLS,
            Some(m) if m.len() == 1 => {
                let id = &m[0];
                if !scene_ball_ids.contains(&id.as_str()) {
                    return Err(Error::Key(format!("'{id}'")));
                }
                self.grabbed_ball = Some(id.clone());
                self.picking = Some(BallInHandPicking::Placement);
                MSG_PLACE_BALL
            }
            Some(_) => {
                self.picking = Some(BallInHandPicking::Ball);
                MSG_SELECT_BALL
            }
        };
        self.message_shown = true;
        Ok(BallInHandEffect::ShowMessage(msg))
    }

    /// `exit(success=False)`.
    pub fn exit(&mut self, success: bool) -> Vec<BallInHandEffect> {
        let mut out = vec![
            BallInHandEffect::CancelResetInstruction,
            BallInHandEffect::RemoveTransparentBall,
        ];
        if self.picking == Some(BallInHandPicking::Ball)
            && let Some(id) = &self.grabbed_ball
        {
            out.push(BallInHandEffect::RemoveGrabSelectionHighlight(id.clone()));
        }
        if self.picking == Some(BallInHandPicking::Placement)
            && !success
            && let Some(id) = &self.grabbed_ball
        {
            out.push(BallInHandEffect::RestoreRenderState(id.clone()));
        }
        if self.message_shown {
            out.push(BallInHandEffect::HideMessage);
            self.message_shown = false;
        }
        out
    }

    /// `find_closest_ball`: the on-table, movable ball closest to the
    /// fixation (first one on ties).
    pub fn find_closest_ball<'a>(
        balls: &'a [BallInfo],
        constraints: &ShotConstraints,
        fixation: [f64; 3],
    ) -> Option<&'a BallInfo> {
        let mut d_min = f64::INFINITY;
        let mut closest = None;
        for ball in balls {
            if !is_on_table(ball.state) {
                continue;
            }
            if let Some(movable) = &constraints.movable
                && !movable.contains(&ball.id)
            {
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

    /// `try_placement`'s test: does the grabbed ball at `pos` overlap another
    /// ball (`|ball.rvw[0] - pos| <= R + ball.R`)? Returns `true` if the
    /// placement is valid. The caller commits the placement on `true`.
    pub fn placement_valid(grabbed: &BallInfo, pos: [f64; 3], balls: &[BallInfo]) -> bool {
        let r = grabbed.radius;
        for ball in balls {
            if ball.id == grabbed.id {
                continue;
            }
            let d = norm3d(&[
                ball.pos[0] - pos[0],
                ball.pos[1] - pos[1],
                ball.pos[2] - pos[2],
            ]);
            if d <= r + ball.radius {
                return false;
            }
        }
        true
    }

    /// The number of balls the player could place in turn
    /// (`movable_count` of the placement branch).
    pub fn movable_count(constraints: &ShotConstraints, balls: &[BallInfo]) -> usize {
        match &constraints.movable {
            None => balls.iter().filter(|b| is_on_table(b.state)).count(),
            Some(m) => m.len(),
        }
    }

    /// `ball_in_hand_task` for one frame.
    ///
    /// Errors reproduce Python's crashes: `AttributeError` when no ball can be
    /// grabbed in the ball phase (`None.get_node`).
    pub fn ball_in_hand_task(
        &mut self,
        frame: BallInHandFrame<'_>,
    ) -> Result<(TaskStatus, Vec<BallInHandEffect>)> {
        let mut out = Vec::new();
        if !frame.keymap.ball_in_hand {
            out.push(BallInHandEffect::ChangeModeToLast {
                load_prev_cam: false,
            });
            return Ok((TaskStatus::Done, out));
        }

        if frame.constraints.ball_in_hand == BallInHandOptions::NONE {
            return Ok((TaskStatus::Cont, out));
        }

        match self.picking {
            Some(BallInHandPicking::Ball) => {
                let closest =
                    Self::find_closest_ball(frame.balls, frame.constraints, frame.fixation)
                        .map(|b| b.id.clone());
                if closest != self.grabbed_ball {
                    if let Some(old) = &self.grabbed_ball {
                        out.push(BallInHandEffect::RemoveGrabSelectionHighlight(old.clone()));
                    }
                    let Some(new) = closest else {
                        return Err(Error::Attribute(
                            "'NoneType' object has no attribute 'get_node'".into(),
                        ));
                    };
                    self.grabbed_ball = Some(new.clone());
                    out.push(BallInHandEffect::AddGrabSelectionHighlight(new));
                }

                if frame.keymap.next {
                    frame.keymap.next = false;
                    if let Some(id) = self.grabbed_ball.clone() {
                        self.picking = Some(BallInHandPicking::Placement);
                        out.push(BallInHandEffect::MoveFixation(frame.grabbed_node_pos));
                        out.push(BallInHandEffect::RemoveGrabSelectionHighlight(id));
                        out.push(BallInHandEffect::AddTransparentBall);
                        out.push(BallInHandEffect::ShowMessage(MSG_PLACE_BALL));
                        self.message_shown = true;
                    }
                }
            }
            Some(BallInHandPicking::Placement) => {
                out.push(BallInHandEffect::MoveGrabbedBall {
                    x: frame.fixation[0],
                    y: frame.fixation[1],
                });

                if frame.keymap.next {
                    frame.keymap.next = false;
                    let grabbed_id = self.grabbed_ball.clone().ok_or_else(|| {
                        Error::Attribute("'NoneType' object has no attribute '_ball'".into())
                    })?;
                    let grabbed = frame
                        .balls
                        .iter()
                        .find(|b| b.id == grabbed_id)
                        .ok_or_else(|| Error::Key(format!("'{grabbed_id}'")))?;
                    // The node follows the fixation in x/y (move_grabbed_ball
                    // ran first); z is the node's.
                    let pos = [
                        frame.fixation[0],
                        frame.fixation[1],
                        frame.grabbed_node_pos[2],
                    ];
                    if Self::placement_valid(grabbed, pos, frame.balls) {
                        out.push(BallInHandEffect::CommitPlacement(grabbed_id));
                        if Self::movable_count(frame.constraints, frame.balls) > 1 {
                            out.push(BallInHandEffect::RemoveTransparentBall);
                            self.picking = Some(BallInHandPicking::Ball);
                            self.grabbed_ball = None;
                            out.push(BallInHandEffect::ShowMessage(MSG_SELECT_BALL));
                            self.message_shown = true;
                        } else {
                            out.push(BallInHandEffect::ChangeModeToLast {
                                load_prev_cam: true,
                            });
                            return Ok((TaskStatus::Done, out));
                        }
                    } else {
                        out.push(BallInHandEffect::ShowMessage(MSG_INVALID));
                        self.message_shown = true;
                        out.push(BallInHandEffect::ResetInstructionAfter(
                            INVALID_MESSAGE_DELAY,
                        ));
                    }
                }
            }
            None => {}
        }

        Ok((TaskStatus::Cont, out))
    }
}
