//! Port of pooltool/ani/modes/call_shot.py
//!
//! Call shot mode: while `c` is held, the player picks a ball (the hittable
//! ball closest to the camera fixation) and then a pocket (the pocket closest
//! to the fixation); the choice lands in `ShotConstraints::ball_call` and
//! `pocket_call`.
//!
//! The selection logic is a pure state machine ([`CallShotLogic`]): each frame
//! the caller passes a [`CallShotFrame`] (keymap, fixation position, ball
//! snapshots) and gets back the [`CallShotEffect`]s Python performed as side
//! effects (text overlays, highlights, mode change). [`CallShotMode`] is the
//! `BaseMode` around it: it registers the events and tasks, reads the scene,
//! the camera and the game for the frame and carries out the effects.
//!
//! This file also holds what the three modes of package G14 share: the game
//! seam ([`GameAccess`], [`GameHandle`]), the instruction message
//! ([`InstructionMessage`]), the highlight and ghost ball helpers and the
//! snapshots of the scene.
//!
//! # What differs from Python
//!
//! * **`Global.game` is a seam.** `Global.game` is a `Box<dyn Ruleset>`, which
//!   cannot be a slot of `Global`; the modes read and write it through the
//!   trait [`GameAccess`], which G16 implements over its `with_game` and
//!   registers as a [`GameHandle`] slot. Without a handle a mode panics like
//!   `None.shot_constraints` raises.
//! * **Replaced instruction messages are destroyed.** Python hides the old
//!   `TextOverlay` and leaks it; the port destroys its nodes (nothing visible
//!   changes). A message that is replaced by an identical one (call shot builds
//!   a new "not required" overlay every frame) is left as it is.
//! * **Python crashes are panics** (`AssertionError`, `AttributeError`,
//!   `KeyError` of the tasks), as in the other modes.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard};

use bevy::math::Vec3;

use super::datatypes::{
    BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task, change_mode, last_mode,
};
use crate::action::Action;
use crate::camera::Camera;
use crate::mouse::MouseMode;
use crate::objects::ball::render::shadow_update_task;
use crate::objects::datatypes::Render;
use crate::panda::Ctx;
use crate::panda::lerp::{self, Blend, Interval, IntervalId};
use crate::panda::loader::load_model;
use crate::panda::nodepath::{NodePath, Transparency};
use crate::panda::task::TaskStatus as PandaTaskStatus;
use crate::scene::SceneController;
use crate::tasks;
use crate::utils::gui::{TextOverlay, TextOverlayOptions};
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

/// `CallShotLogic` without the scene graph.
#[derive(Debug, Clone, Default)]
pub struct CallShotLogic {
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

impl CallShotLogic {
    /// `__init__`.
    pub fn new() -> Self {
        CallShotLogic::default()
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

// ---------------------------------------------------------------------------
// The seam to `Global.game`
// ---------------------------------------------------------------------------

/// What the modes of G14 use of `Global.game`.
///
/// G16 implements it over the ruleset it keeps (`with_game`) and registers it
/// with `ctx.global().register(GameHandle(Arc::new(..)))`. The methods take
/// `&self`: the implementation locks whatever it keeps.
pub trait GameAccess: Send + Sync {
    /// `Global.game.shot_constraints` (a copy).
    fn shot_constraints(&self) -> ShotConstraints;

    /// `Global.game.shot_constraints.ball_call = ball_id`.
    fn set_ball_call(&self, ball_id: Option<String>);

    /// `Global.game.shot_constraints.pocket_call = pocket_id`.
    fn set_pocket_call(&self, pocket_id: Option<String>);

    /// `Global.game.active_player.name`.
    fn active_player_name(&self) -> String;

    /// `Global.game.active_player.can_cue`.
    fn active_player_can_cue(&self) -> Vec<String>;

    /// `Global.game.log.add_msg(msg, sentiment=sentiment)`.
    fn log_add_msg(&self, msg: &str, sentiment: &str);
}

/// The slot of `Global` that holds the game seam.
#[derive(Clone)]
pub struct GameHandle(pub Arc<dyn GameAccess>);

/// `Global.game`. Panics without a registered [`GameHandle`] (Python:
/// `AttributeError` on `None`).
pub fn game(ctx: &mut Ctx) -> Arc<dyn GameAccess> {
    ctx.global()
        .get::<GameHandle>()
        .map(|h| Arc::clone(&h.0))
        .expect("Global.game has not been registered")
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn fail(e: impl std::fmt::Display) -> ! {
    panic!("{e}")
}

// ---------------------------------------------------------------------------
// The instruction message
// ---------------------------------------------------------------------------

/// `self.instruction_message`: the `TextOverlay` at the top of the screen, or
/// none. Clones share the message (the delayed `reset_instruction` task of ball
/// in hand holds one).
#[derive(Clone, Default)]
pub struct InstructionMessage(Arc<Mutex<Option<(TextOverlay, OverlayMessage)>>>);

impl InstructionMessage {
    /// Hides the current message (if any) and shows `message`:
    /// `TextOverlay(title, frame_color, title_pos, text_fg, text_scale).show()`.
    pub fn show(&self, ctx: &mut Ctx, message: OverlayMessage) {
        let mut slot = lock(&self.0);
        if let Some((_, current)) = slot.as_ref()
            && *current == message
        {
            // Identical to what is on the screen.
            return;
        }
        if let Some((overlay, _)) = slot.take() {
            discard(ctx, overlay);
        }
        let world = ctx.world();
        let overlay = TextOverlay::new(
            world,
            TextOverlayOptions {
                title: message.title.to_string(),
                frame_color: OverlayMessage::FRAME_COLOR.map(|v| v as f32),
                title_pos: Vec3::new(
                    OverlayMessage::TITLE_POS[0] as f32,
                    OverlayMessage::TITLE_POS[1] as f32,
                    OverlayMessage::TITLE_POS[2] as f32,
                ),
                text_fg: message.text_fg.map(|v| v as f32),
                text_scale: OverlayMessage::TEXT_SCALE as f32,
                ..Default::default()
            },
        );
        overlay.show(world);
        *slot = Some((overlay, message));
    }

    /// `instruction_message.hide()` (and, for ball in hand, `title.destroy()`);
    /// the message is gone afterwards.
    pub fn hide(&self, ctx: &mut Ctx) {
        if let Some((overlay, _)) = lock(&self.0).take() {
            discard(ctx, overlay);
        }
    }

    /// The message on the screen.
    pub fn current(&self) -> Option<OverlayMessage> {
        lock(&self.0).as_ref().map(|(_, m)| *m)
    }

    /// The overlay on the screen.
    pub fn overlay(&self) -> Option<TextOverlay> {
        lock(&self.0).as_ref().map(|(o, _)| *o)
    }
}

fn discard(ctx: &mut Ctx, overlay: TextOverlay) {
    let world = ctx.world();
    overlay.hide(world);
    overlay.title_menu_backdrop.destroy(world);
    overlay.title_menu.destroy(world);
}

// ---------------------------------------------------------------------------
// Snapshots of the scene and the camera
// ---------------------------------------------------------------------------

/// The nodes and numbers of a ball the highlights work on.
#[derive(Debug, Clone)]
pub struct BallNodes {
    /// `get_node("pos")`.
    pub pos: NodePath,
    /// `get_node("shadow")`.
    pub shadow: NodePath,
    /// `get_node("sphere")`.
    pub sphere: NodePath,
    /// `ball.params.R`.
    pub radius: f64,
    /// `_shadow_task_name()`.
    pub shadow_task: String,
}

/// The nodes of the scene ball `id` (`KeyError` when there is none).
pub fn ball_nodes(ctx: &mut Ctx, id: &str) -> BallNodes {
    let g = ctx.global();
    let scene = g
        .get::<SceneController>()
        .expect("the scene is not registered");
    let ball = scene
        .balls()
        .get(id)
        .unwrap_or_else(|| fail(format!("KeyError: '{id}'")));
    let nodes = ball.nodes();
    BallNodes {
        pos: nodes["pos"],
        shadow: nodes["shadow"],
        sphere: nodes["sphere"],
        radius: ball.ball().params.R,
        shadow_task: ball.shadow_task_name(),
    }
}

/// `self.scene.balls` as the selection logic sees it (`_ball.state.rvw[0]`,
/// `_ball.state.s`, `_ball.params.R`), in dict order.
pub fn snapshot_balls(ctx: &mut Ctx) -> Vec<BallInfo> {
    let g = ctx.global();
    let scene = g
        .get::<SceneController>()
        .expect("the scene is not registered");
    scene
        .balls()
        .values()
        .map(|b| {
            let ball = b.ball();
            BallInfo {
                id: ball.id.clone(),
                pos: ball.state.rvw[0],
                state: ball.state.s,
                radius: ball.params.R,
            }
        })
        .collect()
}

/// `self.scene.multisystem.active.table.pockets.values()`.
pub fn snapshot_pockets(ctx: &mut Ctx) -> Vec<Pocket> {
    let g = ctx.global();
    let scene = g
        .get::<SceneController>()
        .expect("the scene is not registered");
    scene
        .multisystem
        .active()
        .unwrap_or_else(|e| fail(e))
        .table
        .pockets
        .values()
        .cloned()
        .collect()
}

/// `cam.fixation.getPos()`.
pub fn fixation_pos(ctx: &mut Ctx) -> [f64; 3] {
    let fixation = ctx
        .global()
        .get::<Camera>()
        .expect("the camera is not registered")
        .fixation;
    let p = fixation.get_pos(ctx.world());
    [f64::from(p.x), f64::from(p.y), f64::from(p.z)]
}

/// `cam.move_fixation_via_mouse()`.
pub fn move_fixation_via_mouse(ctx: &mut Ctx) {
    ctx.slot_scope::<Camera, _>(|ctx, cam| {
        cam.move_fixation_via_mouse(ctx).unwrap_or_else(|e| fail(e))
    })
    .expect("the camera is not registered");
}

/// `cam.move_fixation(pos)`.
pub fn move_fixation(ctx: &mut Ctx, pos: [f64; 3]) {
    ctx.slot_scope::<Camera, _>(|ctx, cam| {
        cam.move_fixation(ctx.world(), pos)
            .unwrap_or_else(|e| fail(e))
    })
    .expect("the camera is not registered");
}

/// `cam.rotate(theta=cam.theta + delta)`.
fn rotate_theta(ctx: &mut Ctx, delta: f64) {
    ctx.slot_scope::<Camera, _>(|ctx, cam| {
        let theta = cam.theta(ctx.world()) + delta;
        cam.rotate(ctx.world(), None, Some(theta))
            .unwrap_or_else(|e| fail(e))
    })
    .expect("the camera is not registered");
}

/// The mode to go back to: `Global.mode_mgr.last_mode`. `change_mode(None)` is
/// an `AssertionError` in Python.
pub fn change_to_last_mode(ctx: &mut Ctx) {
    let last = last_mode(ctx).expect("AssertionError: assert mode in Mode");
    change_mode(ctx, last, ModeArgs::none(), ModeArgs::none());
}

// ---------------------------------------------------------------------------
// Highlights and the ghost ball (shared by the three modes)
// ---------------------------------------------------------------------------

/// `node.setScale(node.getScale() * ball_highlight["ball_factor"])`.
pub fn scale_up(ctx: &mut Ctx, pos: NodePath) {
    let world = ctx.world();
    let s = pos.get_scale(world) * BALL_HIGHLIGHT.ball_factor as f32;
    pos.set_scale(world, s);
}

/// `node.setScale(node.getScale() / ball_highlight["ball_factor"])`.
pub fn scale_down(ctx: &mut Ctx, pos: NodePath) {
    let world = ctx.world();
    let s = pos.get_scale(world) / BALL_HIGHLIGHT.ball_factor as f32;
    pos.set_scale(world, s);
}

/// The highlight animation task (`*_highlight_animation`): the ball bobs and
/// the shadow follows.
pub fn add_highlight_animation(ctx: &mut Ctx, task_name: &str, nodes: &BallNodes) {
    let (pos, shadow) = (nodes.pos, nodes.shadow);
    tasks::add(ctx, task_name, move |ctx, task| {
        let (height, alpha, scale) = highlight_animation(task.time);
        let world = ctx.world();
        pos.set_z(world, height as f32);
        shadow.set_alpha_scale(world, alpha as f32);
        shadow.set_scale_all(world, scale as f32);
        PandaTaskStatus::Cont
    });
}

/// `remove_ball_highlight()` / `remove_grab_selection_highlight()`: undo the
/// scale and the shadow, put the ball back where its state is, stop the
/// animation and start the shadow task again.
pub fn remove_highlight(ctx: &mut Ctx, id: &str, task_name: &str) {
    let nodes = ball_nodes(ctx, id);
    scale_down(ctx, nodes.pos);
    let world = ctx.world();
    nodes.shadow.set_alpha_scale(world, 1.0);
    nodes.shadow.set_scale_all(world, 1.0);
    ctx.slot_scope::<SceneController, _>(|ctx, scene| {
        scene.balls()[id]
            .set_render_state_as_object_state(ctx.world())
            .unwrap_or_else(|e| fail(e))
    })
    .expect("the scene is not registered");
    tasks::remove(ctx, task_name);

    let (pos, shadow, r) = (nodes.pos, nodes.shadow, nodes.radius);
    tasks::add(ctx, &nodes.shadow_task, move |ctx, _task| {
        shadow_update_task(ctx.world(), pos, shadow, r)
    });
}

/// `add_transparent_ball()`: a copy of the ball's model at 40 % alpha under
/// the table node, where the ball is now.
pub fn add_transparent_ball(ctx: &mut Ctx, id: &str) -> NodePath {
    let path = {
        let g = ctx.global();
        let scene = g
            .get::<SceneController>()
            .expect("the scene is not registered");
        scene.balls()[id].model_path().unwrap_or_else(|e| fail(e))
    };
    let nodes = ball_nodes(ctx, id);
    let render = ctx.global().render;
    let world = ctx.world();
    let table = render.find(world, "scene").find(world, "table");
    let trans = load_model(world, &path).unwrap_or_else(|e| fail(e));
    trans.reparent_to(world, table);
    trans.set_transparency(world, Transparency::Alpha);
    trans.set_alpha_scale(world, 0.4);
    let pos = nodes.pos.get_pos(world);
    trans.set_pos(world, pos);
    let hpr = nodes.sphere.get_hpr(world);
    trans.set_hpr(world, hpr);
    trans
}

/// `remove_transparent_ball()`.
pub fn remove_transparent_ball(ctx: &mut Ctx, ball: &mut Option<NodePath>) {
    if let Some(node) = ball.take() {
        node.remove_node(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// The mode
// ---------------------------------------------------------------------------

/// `CallShotMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::quit, false),
    (Action::call_shot, true),
    (Action::next, false),
];

/// The name of the highlight animation task.
pub const HIGHLIGHT_TASK: &str = "call_shot_ball_highlight_animation";

#[derive(Default)]
struct CallShotShared {
    logic: CallShotLogic,
    /// `self.trans_ball`.
    trans_ball: Option<NodePath>,
    /// `self.ball_highlight_sequence` (`None` is the empty `Parallel()`).
    sequence: Option<IntervalId>,
}

/// `CallShotMode`.
pub struct CallShotMode {
    base: ModeBase,
    shared: Arc<Mutex<CallShotShared>>,
    message: InstructionMessage,
}

impl CallShotMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::call_shot, DEFAULT_KEYMAP).expect("non-empty keymap"),
            shared: Arc::default(),
            message: InstructionMessage::default(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.picking`.
    pub fn picking(&self) -> Option<Picking> {
        lock(&self.shared).logic.picking
    }

    /// `self.closest_ball` (the id).
    pub fn closest_ball(&self) -> Option<String> {
        lock(&self.shared).logic.closest_ball.clone()
    }

    /// `self.closest_pocket` (the id).
    pub fn closest_pocket(&self) -> Option<String> {
        lock(&self.shared).logic.closest_pocket.clone()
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

/// Carries out the effects of the logic, in order. The locks are not held
/// while a mode change runs.
fn apply(
    ctx: &mut Ctx,
    shared: &Mutex<CallShotShared>,
    message: &InstructionMessage,
    effects: Vec<CallShotEffect>,
) {
    for effect in effects {
        match effect {
            CallShotEffect::ShowMessage(m) => message.show(ctx, m),
            CallShotEffect::HideMessage => message.hide(ctx),
            CallShotEffect::RemoveBallHighlight(id) => remove_highlight(ctx, &id, HIGHLIGHT_TASK),
            CallShotEffect::AddBallHighlight(id) => {
                // add_transparent_ball(); trans_ball.hide()
                let trans = add_transparent_ball(ctx, &id);
                trans.hide(ctx.world());
                let old = lock(shared).trans_ball.replace(trans);
                if let Some(old) = old {
                    old.remove_node(ctx.world());
                }

                let nodes = ball_nodes(ctx, &id);
                tasks::remove(ctx, &nodes.shadow_task);
                add_highlight_animation(ctx, HIGHLIGHT_TASK, &nodes);
                scale_up(ctx, nodes.pos);
            }
            CallShotEffect::ShowTransBall => {
                let trans = lock(shared).trans_ball;
                // `self.trans_ball.show()`: `None` is an `AttributeError`.
                trans
                    .unwrap_or_else(|| {
                        fail("AttributeError: 'NoneType' object has no attribute 'show'")
                    })
                    .show(ctx.world());
            }
            CallShotEffect::MoveBallHighlight { to_x, to_y } => {
                let id = lock(shared)
                    .logic
                    .closest_ball
                    .clone()
                    .expect("closest ball");
                let nodes = ball_nodes(ctx, &id);
                move_ball_highlight(ctx, shared, &nodes, to_x, to_y);
            }
            CallShotEffect::LogNeutral(msg) => game(ctx).log_add_msg(&msg, "neutral"),
            CallShotEffect::ChangeModeToLast => change_to_last_mode(ctx),
        }
    }
}

/// `move_ball_highlight()`: the highlighted ball and its shadow glide to the
/// pocket in 0.07 s.
fn move_ball_highlight(
    ctx: &mut Ctx,
    shared: &Mutex<CallShotShared>,
    nodes: &BallNodes,
    to_x: f64,
    to_y: f64,
) {
    if let Some(old) = lock(shared).sequence.take() {
        lerp::pause(ctx, old);
        ctx.runtime().intervals.remove(old);
    }
    let world = ctx.world();
    let mut children = Vec::new();
    for node in [nodes.pos, nodes.shadow] {
        let from_x = f64::from(node.get_x(world));
        children.push(Interval::lerp_func(
            move |ctx, v| node.set_x(ctx.world(), v as f32),
            from_x,
            to_x,
            HIGHLIGHT_MOVE_DURATION,
            Blend::EaseInOut,
        ));
        let from_y = f64::from(node.get_y(world));
        children.push(Interval::lerp_func(
            move |ctx, v| node.set_y(ctx.world(), v as f32),
            from_y,
            to_y,
            HIGHLIGHT_MOVE_DURATION,
            Blend::EaseInOut,
        ));
    }
    let id = ctx.runtime().intervals.add(Interval::parallel(children));
    lock(shared).sequence = Some(id);
    lerp::start(ctx, id);
}

/// `call_shot_task`.
fn call_shot_task(
    ctx: &mut Ctx,
    shared: &Mutex<CallShotShared>,
    message: &InstructionMessage,
    keymap: &KeymapHandle,
) -> PandaTaskStatus {
    let game = game(ctx);
    let mut constraints = game.shot_constraints();
    let before = (
        constraints.ball_call.clone(),
        constraints.pocket_call.clone(),
    );
    let mut km = CallShotKeymap {
        quit: keymap.get(Action::quit),
        call_shot: keymap.index(Action::call_shot).unwrap_or_else(|e| fail(e)),
        next: keymap.index(Action::next).unwrap_or_else(|e| fail(e)),
    };

    // `cam.move_fixation_via_mouse()` comes after the two early returns.
    let selecting = km.call_shot && constraints.call_shot;
    let (fixation, balls, pockets) = if selecting {
        move_fixation_via_mouse(ctx);
        (
            fixation_pos(ctx),
            snapshot_balls(ctx),
            snapshot_pockets(ctx),
        )
    } else {
        ([0.0; 3], Vec::new(), Vec::new())
    };
    let player_name = if selecting {
        game.active_player_name()
    } else {
        String::new()
    };

    let result = lock(shared).logic.call_shot_task(CallShotFrame {
        keymap: &mut km,
        fixation,
        balls: &balls,
        pockets: &pockets,
        constraints: &mut constraints,
        player_name: &player_name,
    });
    let (status, effects) = result.unwrap_or_else(|e| fail(e));

    keymap.set(Action::next, km.next);
    if constraints.ball_call != before.0 {
        game.set_ball_call(constraints.ball_call.clone());
    }
    if constraints.pocket_call != before.1 {
        game.set_pocket_call(constraints.pocket_call.clone());
    }

    apply(ctx, shared, message, effects);
    match status {
        TaskStatus::Cont => PandaTaskStatus::Cont,
        TaskStatus::Done => PandaTaskStatus::Done,
    }
}

impl BaseMode for CallShotMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        lock(&self.shared).sequence = None;

        ctx.global().mouse.mode(MouseMode::RELATIVE);

        let head_raise = lock(&self.shared).logic.head_raise;
        rotate_theta(ctx, head_raise);

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.base
            .register_keymap_event(ctx, "c", Action::call_shot, true);
        self.base
            .register_keymap_event(ctx, "c-up", Action::call_shot, false);
        self.base
            .register_keymap_event(ctx, "mouse1-up", Action::next, true);

        let constraints = game(ctx).shot_constraints();
        let first = lock(&self.shared).logic.enter(&constraints);
        apply(ctx, &self.shared, &self.message, vec![first]);

        let (shared, message, keymap) = (
            Arc::clone(&self.shared),
            self.message.clone(),
            self.base.keymap(),
        );
        tasks::add(ctx, "call_shot_task", move |ctx, _task| {
            call_shot_task(ctx, &shared, &message, &keymap)
        });
        let keymap = self.base.keymap();
        add_shared_task(ctx, keymap);
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "call_shot_task");
        tasks::remove(ctx, "shared_task");

        let effects = lock(&self.shared).logic.exit();
        let (highlights, rest): (Vec<_>, Vec<_>) = effects
            .into_iter()
            .partition(|e| matches!(e, CallShotEffect::RemoveBallHighlight(_)));
        apply(ctx, &self.shared, &self.message, highlights);

        let mut trans = lock(&self.shared).trans_ball.take();
        remove_transparent_ball(ctx, &mut trans);
        if let Some(sequence) = lock(&self.shared).sequence.take() {
            lerp::pause(ctx, sequence);
            ctx.runtime().intervals.remove(sequence);
        }

        // Clean up instruction message if it exists
        apply(ctx, &self.shared, &self.message, rest);

        let head_raise = lock(&self.shared).logic.head_raise;
        rotate_theta(ctx, -head_raise);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
