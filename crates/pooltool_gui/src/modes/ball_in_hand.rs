//! Port of pooltool/ani/modes/ball_in_hand.py
//!
//! Ball in hand mode: while `g` is held, the player picks a movable ball (the
//! one closest to the camera fixation) and drags it over the table (the ball
//! follows the fixation in x/y); a click places it unless it would overlap
//! another ball.
//!
//! Like [`super::call_shot`], the logic is a pure state machine
//! ([`BallInHandLogic`]) returning [`BallInHandEffect`]s; [`BallInHandMode`] is
//! the `BaseMode` around it (events, tasks, the scene, the camera, the game).
//!
//! Note: the Python mode never restricts the placement to the head string or
//! the semicircle; only `BallInHandOptions::NONE` (do nothing) is checked. The
//! port keeps that.
//!
//! # What differs from Python
//!
//! * **A placed ball is written to three places.** Python's `BallRender` holds
//!   the ball of the system, so `set_object_state_as_render_state(patch=True)`
//!   moves the ball in the game. The port's render holds a copy
//!   (`objects/ball/render.rs`): the commit writes the position to the render's
//!   copy, to the copy of the system the scene renders, and to the active system
//!   of the multisystem.
//! * `grab_selection_highlight_sequence` is a `Parallel()` that nothing ever
//!   starts; it is not ported.
//! * The mode leaves to the previous mode with `{load_prev_cam: False}` when
//!   `g` is released. That is the default of `AimMode.enter` and of
//!   `ViewMode.enter`, so no argument is sent.

use std::any::Any;
use std::sync::{Arc, Mutex};

use pooltool::constants::is_on_table;
use pooltool::error::{Error, Result};
use pooltool::ptmath::norm3d;
use pooltool::ruleset::datatypes::{BallInHandOptions, ShotConstraints};

use super::call_shot::{
    BallInfo, BallNodes, InstructionMessage, OverlayMessage, TaskStatus, add_highlight_animation,
    add_transparent_ball, ball_nodes, change_to_last_mode, fixation_pos, game, move_fixation,
    move_fixation_via_mouse, remove_highlight, remove_transparent_ball, scale_up, snapshot_balls,
};
use super::datatypes::{BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task};
use crate::action::Action;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::nodepath::NodePath;
use crate::panda::task::{TaskOptions, TaskStatus as PandaTaskStatus};
use crate::scene::SceneController;
use crate::tasks;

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

/// `BallInHandLogic` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct BallInHandLogic {
    /// `self.picking`.
    pub picking: Option<BallInHandPicking>,
    /// `self.grabbed_ball` (the ball id).
    pub grabbed_ball: Option<String>,
    /// Whether an instruction message is showing.
    pub message_shown: bool,
}

impl BallInHandLogic {
    /// `__init__`.
    pub fn new() -> Self {
        BallInHandLogic::default()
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

// ---------------------------------------------------------------------------
// The mode
// ---------------------------------------------------------------------------

/// `BallInHandMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::quit, false),
    (Action::ball_in_hand, true),
    (Action::next, false),
];

/// The name of the highlight animation task.
pub const HIGHLIGHT_TASK: &str = "grab_selection_highlight_animation";

/// The name of the task that clears the error message.
pub const RESET_TASK: &str = "reset_instruction";

/// The arguments of `BallInHandMode.exit(success=False)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BallInHandExit {
    pub success: bool,
}

#[derive(Default)]
struct BallInHandShared {
    logic: BallInHandLogic,
    /// `self.trans_ball`.
    trans_ball: Option<NodePath>,
}

/// `BallInHandMode`.
pub struct BallInHandMode {
    base: ModeBase,
    shared: Arc<Mutex<BallInHandShared>>,
    message: InstructionMessage,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl BallInHandMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::ball_in_hand, DEFAULT_KEYMAP).expect("non-empty keymap"),
            shared: Arc::default(),
            message: InstructionMessage::default(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.picking`.
    pub fn picking(&self) -> Option<BallInHandPicking> {
        lock(&self.shared).logic.picking
    }

    /// `self.grabbed_ball` (the id).
    pub fn grabbed_ball(&self) -> Option<String> {
        lock(&self.shared).logic.grabbed_ball.clone()
    }

    /// `self.instruction_message`.
    pub fn instruction_message(&self) -> &InstructionMessage {
        &self.message
    }

    /// `self.trans_ball`.
    pub fn trans_ball(&self) -> Option<NodePath> {
        lock(&self.shared).trans_ball
    }
}

/// The nodes of the grabbed ball (`self.grab_ball_node`, `self.grab_ball_shadow_node`).
fn grabbed_nodes(ctx: &mut Ctx, grabbed: Option<&str>) -> BallNodes {
    let id = grabbed
        .unwrap_or_else(|| panic!("AttributeError: 'NoneType' object has no attribute 'get_node'"));
    ball_nodes(ctx, id)
}

/// `try_placement`'s commit: `grabbed_ball.set_object_state_as_render_state(patch=True)`,
/// and the same position in the copies of the ball the scene and the game keep.
fn commit_placement(ctx: &mut Ctx, id: &str) {
    ctx.slot_scope::<SceneController, _>(|ctx, scene| {
        scene
            .system_mut()
            .balls
            .get_mut(id)
            .unwrap_or_else(|| panic!("KeyError: '{id}'"))
            .set_object_state_as_render_state(ctx.world(), true)
            .unwrap_or_else(|e| panic!("{e}"));
        let rvw0 = scene.balls()[id].ball().state.rvw[0];
        if let Some(ball) = scene.system_mut().system.balls.get_mut(id) {
            ball.state.rvw[0] = rvw0;
        }
        if let Ok(system) = scene.multisystem.active_mut()
            && let Some(ball) = system.balls.get_mut(id)
        {
            ball.state.rvw[0] = rvw0;
        }
    })
    .expect("the scene is not registered");
}

/// Carries out the effects of the logic, in order.
///
/// `grabbed_before` is the grabbed ball of the frame's start: the logic has
/// already let go of it when the effects of a placement run, but `move_grabbed_ball`
/// ran before that in Python.
fn apply(
    ctx: &mut Ctx,
    shared: &Mutex<BallInHandShared>,
    message: &InstructionMessage,
    grabbed_before: Option<&str>,
    effects: Vec<BallInHandEffect>,
) {
    for effect in effects {
        match effect {
            BallInHandEffect::ShowMessage(m) => message.show(ctx, m),
            BallInHandEffect::HideMessage => message.hide(ctx),
            BallInHandEffect::CancelResetInstruction => {
                if tasks::has(ctx, RESET_TASK) {
                    tasks::remove(ctx, RESET_TASK);
                }
            }
            BallInHandEffect::ResetInstructionAfter(delay) => {
                let message = message.clone();
                tasks::add_with(
                    ctx,
                    RESET_TASK,
                    TaskOptions::delayed(delay),
                    move |ctx, _task| {
                        message.hide(ctx);
                        PandaTaskStatus::Done
                    },
                );
            }
            BallInHandEffect::RemoveGrabSelectionHighlight(id) => {
                remove_highlight(ctx, &id, HIGHLIGHT_TASK)
            }
            BallInHandEffect::AddGrabSelectionHighlight(id) => {
                let nodes = ball_nodes(ctx, &id);
                tasks::remove(ctx, &nodes.shadow_task);
                add_highlight_animation(ctx, HIGHLIGHT_TASK, &nodes);
                scale_up(ctx, nodes.pos);
            }
            BallInHandEffect::MoveFixation(pos) => move_fixation(ctx, pos),
            BallInHandEffect::AddTransparentBall => {
                let id = lock(shared)
                    .logic
                    .grabbed_ball
                    .clone()
                    .expect("AttributeError: grabbed ball");
                let trans = add_transparent_ball(ctx, &id);
                let old = lock(shared).trans_ball.replace(trans);
                if let Some(old) = old {
                    old.remove_node(ctx.world());
                }
            }
            BallInHandEffect::RemoveTransparentBall => {
                let mut trans = lock(shared).trans_ball.take();
                remove_transparent_ball(ctx, &mut trans);
            }
            BallInHandEffect::MoveGrabbedBall { x, y } => {
                let nodes = grabbed_nodes(ctx, grabbed_before);
                let world = ctx.world();
                nodes.pos.set_x(world, x as f32);
                nodes.pos.set_y(world, y as f32);
                nodes.shadow.set_x(world, x as f32);
                nodes.shadow.set_y(world, y as f32);
            }
            BallInHandEffect::CommitPlacement(id) => commit_placement(ctx, &id),
            BallInHandEffect::RestoreRenderState(id) => {
                ctx.slot_scope::<SceneController, _>(|ctx, scene| {
                    scene.balls()[id.as_str()]
                        .set_render_state_as_object_state(ctx.world())
                        .unwrap_or_else(|e| panic!("{e}"))
                })
                .expect("the scene is not registered");
            }
            BallInHandEffect::ChangeModeToLast { .. } => change_to_last_mode(ctx),
        }
    }
}

/// `ball_in_hand_task`.
fn ball_in_hand_task(
    ctx: &mut Ctx,
    shared: &Mutex<BallInHandShared>,
    message: &InstructionMessage,
    keymap: &KeymapHandle,
) -> PandaTaskStatus {
    let constraints = game(ctx).shot_constraints();
    let mut km = BallInHandKeymap {
        quit: keymap.get(Action::quit),
        ball_in_hand: keymap
            .index(Action::ball_in_hand)
            .unwrap_or_else(|e| panic!("{e}")),
        next: keymap.index(Action::next).unwrap_or_else(|e| panic!("{e}")),
    };

    // `cam.move_fixation_via_mouse()` comes after the two early returns.
    let active = km.ball_in_hand && constraints.ball_in_hand != BallInHandOptions::NONE;
    let (fixation, balls, grabbed_node_pos) = if active {
        move_fixation_via_mouse(ctx);
        let fixation = fixation_pos(ctx);
        let balls = snapshot_balls(ctx);
        // The node of the ball the frame works on: the one that is grabbed, or
        // the one that becomes grabbed in this frame.
        let (picking, grabbed) = {
            let s = lock(shared);
            (s.logic.picking, s.logic.grabbed_ball.clone())
        };
        let id = match picking {
            Some(BallInHandPicking::Ball) => {
                BallInHandLogic::find_closest_ball(&balls, &constraints, fixation)
                    .map(|b| b.id.clone())
            }
            Some(BallInHandPicking::Placement) => grabbed,
            None => None,
        };
        let pos = match id {
            Some(id) => {
                let nodes = ball_nodes(ctx, &id);
                let p = nodes.pos.get_pos(ctx.world());
                [f64::from(p.x), f64::from(p.y), f64::from(p.z)]
            }
            None => [0.0; 3],
        };
        (fixation, balls, pos)
    } else {
        ([0.0; 3], Vec::new(), [0.0; 3])
    };

    let grabbed_before = lock(shared).logic.grabbed_ball.clone();
    let result = lock(shared).logic.ball_in_hand_task(BallInHandFrame {
        keymap: &mut km,
        fixation,
        balls: &balls,
        grabbed_node_pos,
        constraints: &constraints,
    });
    let (status, effects) = result.unwrap_or_else(|e| panic!("{e}"));

    keymap.set(Action::next, km.next);
    apply(ctx, shared, message, grabbed_before.as_deref(), effects);
    match status {
        TaskStatus::Cont => PandaTaskStatus::Cont,
        TaskStatus::Done => PandaTaskStatus::Done,
    }
}

impl BaseMode for BallInHandMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::RELATIVE);

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.base
            .register_keymap_event(ctx, "g", Action::ball_in_hand, true);
        self.base
            .register_keymap_event(ctx, "g-up", Action::ball_in_hand, false);
        self.base
            .register_keymap_event(ctx, "mouse1-up", Action::next, true);

        let constraints = game(ctx).shot_constraints();
        let ids: Vec<String> = snapshot_balls(ctx).into_iter().map(|b| b.id).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let first = lock(&self.shared)
            .logic
            .enter(&constraints, &ids)
            .unwrap_or_else(|e| panic!("{e}"));
        apply(ctx, &self.shared, &self.message, None, vec![first]);

        let (shared, message, keymap) = (
            Arc::clone(&self.shared),
            self.message.clone(),
            self.base.keymap(),
        );
        tasks::add(ctx, "ball_in_hand_task", move |ctx, _task| {
            ball_in_hand_task(ctx, &shared, &message, &keymap)
        });
        let keymap = self.base.keymap();
        add_shared_task(ctx, keymap);
    }

    fn exit(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let success = args.take::<BallInHandExit>().is_some_and(|a| a.success);
        tasks::remove(ctx, "ball_in_hand_task");
        tasks::remove(ctx, "shared_task");

        let effects = lock(&self.shared).logic.exit(success);
        apply(ctx, &self.shared, &self.message, None, effects);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
