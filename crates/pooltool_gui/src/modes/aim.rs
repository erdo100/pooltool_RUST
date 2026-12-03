//! Port of pooltool/ani/modes/aim.py
//!
//! Aim mode: [`AimMode`] with `enter`, `exit` and the task `aim_task`, and the pieces
//! it shares with the view mode: the arithmetic of `rotate`, `cue_avoidance`,
//! `fix_cue_stick_to_camera`, `aim_apply_power`, `aim_elevate_cue` and `apply_english`
//! as pure functions over plain numbers (what the unit tests and `view.rs` use), and
//! the glue the three modes of this package use on the scene, the camera, the HUD
//! and the game ([`with_scene`], [`with_cam`], [`update_hud`], [`can_shoot`]).
//!
//! # What differs from Python
//!
//! * **`magnet_theta`** is an attribute of the mode that its tasks change. The tasks are
//!   closures that outlive the call that made them, so the attribute lives in a shared
//!   [`AimState`] ([`AimMode::state`]); `magnet_threshold` is the constant
//!   [`MAGNET_THRESHOLD`].
//! * **The cue object is shared in Python** (`scene.cue` and the system's `Cue` are the
//!   same object); here the cue render holds a copy ([`sync_cue_render`] puts the
//!   multisystem's cue into it before the render's state is written to the nodes,
//!   [`store_render_state`] reads the render's state back into the multisystem's cue).
//! * **`Global.game.shot_constraints.can_shoot()`**: the game cannot sit in a slot of
//!   `Global` (`Box<dyn Ruleset>` is not `Send + Sync`); its owner (G16, `animate.rs`)
//!   installs a function with [`set_can_shoot_access`], like `hud::set_game_access`.
//! * **The scene is a slot** (`visual`): everything that changes a mode happens after
//!   the scene slot is given back, because the mode that is entered needs it
//!   ([`TaskAction`]).
//! * **`change_mode(Mode.view, enter_kwargs={"move_active": True})`**: `ViewMode.enter`
//!   takes [`AimEnter`] (its `load_prev_cam`: everybody who returns to the view mode
//!   sends that type), so `move_active` is applied to the keymap of the view mode
//!   after the change (`enter` does nothing else with it, and the task that reads it
//!   runs after this one).

use std::any::Any;
use std::cell::Cell;
use std::fmt::Display;
use std::sync::{Arc, Mutex};

use pooltool::compat::python::{float_div, float_mod};
use pooltool::error::{Error, Result};
use pooltool::objects::cue::datatypes::CueState;
use pooltool::physics::utils::tip_contact_offset;
use pooltool::ptmath::utils::norm2d;

use super::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task, change_mode,
    get_keymap, with_mgr,
};
use crate::action::Action;
use crate::camera::Camera;
use crate::collision;
use crate::constants::{
    ELEVATE_SENSITIVITY, ENGLISH_SENSITIVITY, MAX_ELEVATE, MAX_ENGLISH, MAX_STROKE_SPEED,
    MIN_CAMERA, MIN_STROKE_SPEED, POWER_SENSITIVITY,
};
use crate::hud::Hud;
use crate::mouse::MouseMode;
use crate::objects::cue::render::StrokeRecording;
use crate::objects::datatypes::Render;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::scene::SceneController;
use crate::system::render::SystemRender;
use crate::tasks;

/// `AimMode.magnet_threshold` (and `ViewMode.magnet_threshold`): if the cue angle
/// is within this many degrees of `cue_avoid.min_theta`, it sticks to `min_theta`.
pub const MAGNET_THRESHOLD: f64 = 0.2;

/// `AimMode.default_keymap`, in the order of the Python dict.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::rotate_cue_left, false),
    (Action::rotate_cue_right, false),
    (Action::fine_control, false),
    (Action::adjust_head, false),
    (Action::quit, false),
    (Action::stroke, false),
    (Action::view, false),
    (Action::zoom, false),
    (Action::exec_shot, false),
    (Action::power, false),
    (Action::elevation, false),
    (Action::english, false),
    (Action::cam_save, false),
    (Action::cam_load, false),
    (Action::show_help, false),
    (Action::pick_ball, false),
    (Action::call_shot, false),
    (Action::ball_in_hand, false),
    (Action::prev_shot, false),
    (Action::introspect, false),
];

/// The `register_keymap_event(event, action, value)` calls of `AimMode.enter`, in
/// order.
pub const KEY_EVENTS: &[(&str, Action, bool)] = &[
    ("escape", Action::quit, true),
    ("f", Action::fine_control, true),
    ("f-up", Action::fine_control, false),
    ("t", Action::adjust_head, true),
    ("t-up", Action::adjust_head, false),
    ("mouse1", Action::zoom, true),
    ("mouse1-up", Action::zoom, false),
    ("j", Action::rotate_cue_left, true),
    ("j-up", Action::rotate_cue_left, false),
    ("k", Action::rotate_cue_right, true),
    ("k-up", Action::rotate_cue_right, false),
    ("s", Action::stroke, true),
    ("v", Action::view, true),
    ("1", Action::cam_save, true),
    ("2", Action::cam_load, true),
    ("h", Action::show_help, true),
    ("q", Action::pick_ball, true),
    ("c", Action::call_shot, true),
    ("g", Action::ball_in_hand, true),
    ("b", Action::elevation, true),
    ("b-up", Action::elevation, false),
    ("e", Action::english, true),
    ("e-up", Action::english, false),
    ("x", Action::power, true),
    ("x-up", Action::power, false),
    ("space", Action::exec_shot, true),
    ("space-up", Action::exec_shot, false),
    ("p-up", Action::prev_shot, true),
    ("i", Action::introspect, true),
    ("i-up", Action::introspect, false),
];

/// `rotate`: the phi step of one frame of keyboard rotation (`j`, `k`).
pub fn keyboard_rotation(fine_control: bool) -> f64 {
    if fine_control { 0.1 } else { 2.0 }
}

/// `fix_cue_stick_to_camera`: the cue's `phi` from the heading of the camera
/// fixation, `(cam.fixation.getH() + 180) % 360` (Python float modulo).
pub fn phi_from_fixation(fixation_h: f64) -> Result<f64> {
    float_mod(fixation_h + 180.0, 360.0)
}

/// What `cue_avoidance` does to the cue and the camera in one step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueAvoidanceStep {
    /// `Some(theta)`: `system_cue.set_state(theta=theta)`, then
    /// `scene.cue.set_render_state_as_object_state()` and `hud.update_cue(...)`.
    pub set_cue_theta: Option<f64>,
    /// The elevation after the step (the `theta` that the camera check uses).
    pub theta: f64,
    /// `Some(theta)`: `cam.rotate(theta=theta)` (`theta + min_camera`).
    pub rotate_camera_theta: Option<f64>,
}

/// `cue_avoidance`: `render_theta` is the third element of
/// `scene.cue.get_render_state()`, `cam_theta` is `cam.theta`.
pub fn cue_avoidance_step(
    render_theta: f64,
    min_theta: f64,
    magnet_theta: bool,
    cam_theta: f64,
) -> CueAvoidanceStep {
    let mut theta = render_theta;
    let mut set_cue_theta = None;
    if (theta < min_theta) || magnet_theta {
        theta = min_theta;
        set_cue_theta = Some(theta);
    }

    let rotate_camera_theta = if cam_theta < theta + MIN_CAMERA {
        Some(theta + MIN_CAMERA)
    } else {
        None
    };
    CueAvoidanceStep {
        set_cue_theta,
        theta,
        rotate_camera_theta,
    }
}

/// `max(a, b)` of Python.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `min(a, b)` of Python.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `aim_apply_power` and `view_apply_power`: the new `V0` from the vertical mouse
/// delta, clamped to `[min_stroke_speed, max_stroke_speed]`.
pub fn power_step(v0: f64, dy: f64) -> f64 {
    let v0 = v0 + dy * POWER_SENSITIVITY;
    let v0 = py_max(v0, MIN_STROKE_SPEED);
    py_min(v0, MAX_STROKE_SPEED)
}

/// The result of [`elevate_step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElevateStep {
    /// The new elevation, degrees: `cue.setR(-new_elevation)` and
    /// `set_state(theta=new_elevation)`.
    pub new_elevation: f64,
    /// `self.magnet_theta` afterwards.
    pub magnet_theta: bool,
}

/// `aim_elevate_cue` and `view_elevate_cue`: `old_elevation` is `-cue.getR()` of
/// `cue_stick_focus`, `dy` the vertical mouse delta.
pub fn elevate_step(old_elevation: f64, dy: f64, min_theta: f64) -> ElevateStep {
    let delta_elevation = dy * ELEVATE_SENSITIVITY;
    let mut new_elevation = py_max(0.0, py_min(MAX_ELEVATE, old_elevation + delta_elevation));

    let magnet_theta;
    if min_theta >= new_elevation - MAGNET_THRESHOLD {
        // user set theta to minimum value, resume cushion tracking
        magnet_theta = true;
        new_elevation = min_theta;
    } else {
        // theta has been modified by the user, so no longer tracks the cushion
        magnet_theta = false;
    }
    ElevateStep {
        new_elevation,
        magnet_theta,
    }
}

/// The result of [`english_step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnglishStep {
    /// `cue.setY(new_y)` (side spin offset of `cue_stick`).
    pub new_y: f64,
    /// `cue.setZ(new_z)` (top/bottom offset of `cue_stick`).
    pub new_z: f64,
    /// `contact_point_offset`: `(a, b)` for `set_state`.
    pub contact_point_offset: [f64; 2],
}

/// `apply_english` and `view_apply_english`: the new tip offsets from the mouse
/// deltas. `stick_y` and `stick_z` are `cue_stick.getY()` and `.getZ()`, `ball_radius`
/// is `scene.cue.follow._ball.params.R`, `tip_radius` is `cue.specs.tip_radius`.
///
/// Errors: `ZeroDivisionError` for a ball radius of `0` (Python divides by it).
pub fn english_step(
    stick_y: f64,
    stick_z: f64,
    dx: f64,
    dy: f64,
    ball_radius: f64,
    tip_radius: f64,
) -> Result<EnglishStep> {
    let delta_y = dx * ENGLISH_SENSITIVITY;
    let delta_z = dy * ENGLISH_SENSITIVITY;

    // y corresponds to side spin, z to top/bottom spin
    let mut new_y = stick_y + delta_y;
    let mut new_z = stick_z + delta_z;

    // components normalized to ball radius
    let cue_axis_offset = [
        float_div(-new_y, ball_radius)?,
        float_div(new_z, ball_radius)?,
    ];
    let mut contact_point_offset = tip_contact_offset(&cue_axis_offset, tip_radius, ball_radius)?;

    let norm = norm2d(&contact_point_offset);
    if norm > MAX_ENGLISH {
        let limit_scaling_factor = MAX_ENGLISH / norm;
        new_y *= limit_scaling_factor;
        new_z *= limit_scaling_factor;
        contact_point_offset = contact_point_offset.map(|x| x * limit_scaling_factor);
    }

    Ok(EnglishStep {
        new_y,
        new_z,
        contact_point_offset,
    })
}

/// The cue elevation follow-up of `apply_english`/`view_apply_english`: when the
/// tip offset raised `min_theta` beyond the current elevation (or the cue tracks
/// the cushion), `cue_stick_focus.setR(-min_theta)`. Returns the new `R` of the
/// focus node, or `None` when it stays. `focus_r` is `cue_focus.getR()`.
pub fn english_follow_up(magnet_theta: bool, min_theta: f64, focus_r: f64) -> Option<f64> {
    if magnet_theta || min_theta >= -focus_r - MAGNET_THRESHOLD {
        Some(-min_theta)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------
// Glue shared by the aim, view and stroke modes
// ---------------------------------------------------------------------------------

/// Python lets an exception end the task; so does a panic here (the harness of the
/// tests turns it into the failure of the test).
pub(crate) fn ok<T, E: Display>(result: std::result::Result<T, E>) -> T {
    result.unwrap_or_else(|e| panic!("{e}"))
}

/// The scene (`visual`) with the slot given out for the call.
///
/// Anything that changes the mode (`change_mode`) must happen after this returns:
/// the mode that is entered works on the scene slot too.
pub(crate) fn with_scene<R>(
    ctx: &mut Ctx,
    f: impl FnOnce(&mut Ctx, &mut SceneController) -> R,
) -> R {
    ctx.slot_scope::<SceneController, _>(f)
        .expect("the scene (`visual`) has not been registered")
}

/// The camera (`cam`) with the slot given out for the call.
pub(crate) fn with_cam<R>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx, &mut Camera) -> R) -> R {
    ctx.slot_scope::<Camera, _>(f)
        .expect("the camera (`cam`) has not been registered")
}

/// `-node.getR()`. Panda's `getR()` of an unrotated node is `+0.0`, so the angle that
/// follows is `-0.0` (the HUD prints it as "-0.00 deg"); the decomposition of the
/// rotation here can give `-0.0`, and `x + 0.0` is `+0.0` for both zeros.
pub(crate) fn negated_roll(r: f32) -> f64 {
    -(f64::from(r) + 0.0)
}

/// `self.scene.multisystem.active.cue.set_state(...)`.
pub(crate) fn set_cue_state(scene: &mut SceneController, state: CueState) {
    ok(scene.multisystem.active_mut()).cue.set_state(state);
}

/// Puts the cue of the active system into the cue render. Python's render shares the
/// `Cue` object with the system, so everything that was `set_state` on the system is
/// there when the render writes its nodes.
pub(crate) fn sync_cue_render(scene: &mut SceneController) {
    let cue = ok(scene.multisystem.active()).cue.clone();
    scene.system_mut().cue.set_cue(&cue);
}

/// `self.scene.cue.set_render_state_as_object_state()` after the cue of the system
/// was changed: the nodes follow the cue's `phi`, `theta`, `a` and `b`.
pub(crate) fn render_state_as_object_state(ctx: &mut Ctx, scene: &mut SceneController) {
    sync_cue_render(scene);
    ok(scene
        .system()
        .cue
        .set_render_state_as_object_state(ctx.world()));
}

/// `self.scene.cue.set_object_state_as_render_state(skip_V0)`: the nodes' state is
/// written into the cue of the active system.
pub(crate) fn store_render_state(ctx: &mut Ctx, scene: &mut SceneController, skip_v0: bool) {
    sync_cue_render(scene);
    ok(scene
        .system_mut()
        .cue
        .set_object_state_as_render_state(ctx.world(), skip_v0));
    let cue = scene.system().cue.cue().clone();
    ok(scene.multisystem.active_mut()).cue = cue;
}

/// `_update_hud()`: `hud.update_cue(system_cue, cue_ball)` for the active system.
pub(crate) fn update_hud(ctx: &mut Ctx, scene: &SceneController) {
    let system = ok(scene.multisystem.active());
    let id = &system.cue.cue_ball_id;
    let ball = system
        .balls
        .get(id)
        .unwrap_or_else(|| panic!("KeyError: '{id}'"));
    if let Some(result) =
        ctx.slot_scope::<Hud, _>(|ctx, hud| hud.update_cue(ctx, &system.cue, Some(ball)))
    {
        ok(result);
    }
}

/// How the modes ask `Global.game.shot_constraints.can_shoot()`: `None` while no
/// game is attached.
pub type CanShootAccess = fn() -> Option<bool>;

thread_local! {
    static CAN_SHOOT: Cell<Option<CanShootAccess>> = const { Cell::new(None) };
}

/// Installs the accessor of `Global.game.shot_constraints.can_shoot()` for this thread
/// (the one that runs the GUI). The game (`Box<dyn Ruleset>`) cannot sit in a slot,
/// so its owner, `animate.rs`, installs this next to `hud::set_game_access`.
pub fn set_can_shoot_access(access: CanShootAccess) {
    CAN_SHOOT.with(|a| a.set(Some(access)));
}

/// `Global.game.shot_constraints.can_shoot()`. Python raises `AttributeError` for
/// `None.shot_constraints` when there is no game.
pub fn can_shoot() -> Result<bool> {
    CAN_SHOOT
        .with(|a| a.get())
        .and_then(|access| access())
        .ok_or_else(|| {
            Error::Attribute("'NoneType' object has no attribute 'shot_constraints'".to_string())
        })
}

fn can_shoot_or_panic() -> bool {
    ok(can_shoot())
}

// ---------------------------------------------------------------------------------
// AimMode
// ---------------------------------------------------------------------------------

/// What the tasks of the aim mode share with the mode: `self.magnet_theta` (the cue
/// sticks to `cue_avoid.min_theta`; true at the start).
#[derive(Debug, Clone)]
pub struct AimState(Arc<Mutex<bool>>);

impl AimState {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(true)))
    }

    /// `self.magnet_theta`.
    pub fn magnet_theta(&self) -> bool {
        *self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `self.magnet_theta = value`.
    pub fn set_magnet_theta(&self, value: bool) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = value;
    }
}

/// `AimMode`.
pub struct AimMode {
    base: ModeBase,
    state: AimState,
}

impl AimMode {
    /// `AimMode(scene)`: `magnet_theta = True`, `magnet_threshold = 0.2`.
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::aim, DEFAULT_KEYMAP).expect("non-empty keymap"),
            state: AimState::new(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.magnet_theta` and its setter.
    pub fn state(&self) -> &AimState {
        &self.state
    }
}

impl BaseMode for AimMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let AimEnter { load_prev_cam } = args.take::<AimEnter>().unwrap_or_default();
        ctx.global().mouse.mode(MouseMode::RELATIVE);

        let cue_collision = with_scene(ctx, |ctx, scene| {
            let cue_ball_id = ok(scene.multisystem.active()).cue.cue_ball_id.clone();
            if !scene.cue().has_focus {
                let SystemRender { balls, cue, .. } = scene.system_mut();
                let ball = balls
                    .get(&cue_ball_id)
                    .unwrap_or_else(|| panic!("KeyError: '{cue_ball_id}'"));
                ok(cue.init_focus(ctx.world(), ball));
            } else {
                ok(scene.cue().match_ball_position(ctx.world()));
            }

            ok(scene.cue().show(ctx.world()));
            ok(scene.cue().get_node("cue_stick")).set_x(ctx.world(), 0.0);

            // Fixate the camera onto the cueing ball
            let ball = scene
                .balls()
                .get(&cue_ball_id)
                .unwrap_or_else(|| panic!("KeyError: '{cue_ball_id}'"));
            let pos = ok(ball.get_node("pos")).get_pos(ctx.world());
            with_cam(ctx, |ctx, cam| {
                ok(cam.move_fixation(
                    ctx.world(),
                    [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)],
                ));
                if load_prev_cam {
                    ok(cam.load_saved_state(ctx.world(), Mode::aim.value(), false));
                }
            });
            scene.settings.gameplay.cue_collision
        });

        for (event, action, value) in KEY_EVENTS {
            self.base.register_keymap_event(ctx, event, *action, *value);
        }

        if cue_collision {
            collision::add_collision_task(ctx);
        }

        let keymap = self.base.keymap();
        let state = self.state.clone();
        tasks::add(ctx, "aim_task", move |ctx, _task| {
            aim_task(ctx, &keymap, &state)
        });
        add_shared_task(ctx, self.base.keymap());
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "aim_task");
        tasks::remove(ctx, "shared_task");

        // `if settings.gameplay.cue_collision`: the task only exists with the setting.
        tasks::remove(ctx, collision::COLLISION_TASK);

        with_cam(ctx, |ctx, cam| {
            ok(cam.store_state(ctx.world(), Mode::aim.value(), true));
        });
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `AimMode.aim_task`.
fn aim_task(ctx: &mut Ctx, keymap: &KeymapHandle, state: &AimState) -> TaskStatus {
    if keymap.get(Action::view) {
        change_mode(ctx, Mode::view, ModeArgs::none(), ModeArgs::none());
        // `enter_kwargs={"move_active": True}`: see the module docs.
        get_keymap(ctx).set(Action::move_, true);
        return TaskStatus::Done;
    } else if keymap.get(Action::stroke) {
        change_mode(ctx, Mode::stroke, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::pick_ball) {
        change_mode(ctx, Mode::pick_ball, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::call_shot) {
        change_mode(ctx, Mode::call_shot, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::ball_in_hand) {
        change_mode(ctx, Mode::ball_in_hand, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::zoom) {
        with_cam(ctx, |ctx, cam| ok(cam.zoom_via_mouse(ctx)));
    } else if keymap.get(Action::adjust_head) {
        with_cam(ctx, |ctx, cam| ok(cam.rotate_via_mouse(ctx, false, true)));
        cue_avoidance(ctx, state);
    } else if keymap.get(Action::elevation) {
        aim_elevate_cue(ctx, state);
    } else if keymap.get(Action::english) {
        apply_english(ctx, state);
    } else if keymap.get(Action::power) {
        aim_apply_power(ctx);
    } else if keymap.get(Action::exec_shot) {
        keymap.set(Action::exec_shot, false);
        if can_shoot_or_panic() {
            with_mgr(ctx, |m| m.mode_stroked_from = Some(Mode::aim));
            with_scene(ctx, |ctx, scene| {
                store_render_state(ctx, scene, true);
                scene.record_stroke(StrokeRecording::default());
                ok(ok(scene.multisystem.active_mut()).strike(CueState::default()));
            });
            change_mode(ctx, Mode::calculate, ModeArgs::none(), ModeArgs::none());
        }
    } else if keymap.get(Action::prev_shot) {
        keymap.set(Action::prev_shot, false);
        let switched = with_scene(ctx, |ctx, scene| {
            if scene.multisystem.len() > 1 {
                let index = scene
                    .multisystem
                    .active_index
                    .expect("TypeError: unsupported operand type(s) for -: 'NoneType' and 'int'");
                ok(scene.switch_to_shot(ctx, index - 1));
                update_hud(ctx, scene);
                true
            } else {
                false
            }
        });
        if switched {
            change_mode(ctx, Mode::shot, ModeArgs::none(), ModeArgs::none());
            return TaskStatus::Done;
        }
    } else {
        rotate(ctx, keymap, state);
    }

    TaskStatus::Cont
}

/// `AimMode.rotate`.
fn rotate(ctx: &mut Ctx, keymap: &KeymapHandle, state: &AimState) {
    let fine_control = keymap.get(Action::fine_control);
    let step = keyboard_rotation(fine_control);
    with_cam(ctx, |ctx, cam| {
        if keymap.get(Action::rotate_cue_left) {
            let phi = cam.phi(ctx.world()) + step;
            ok(cam.rotate(ctx.world(), Some(phi), None));
        } else if keymap.get(Action::rotate_cue_right) {
            let phi = cam.phi(ctx.world()) - step;
            ok(cam.rotate(ctx.world(), Some(phi), None));
        } else {
            ok(cam.rotate_via_mouse(ctx, fine_control, false));
        }
    });
    fix_cue_stick_to_camera(ctx);
    cue_avoidance(ctx, state);
}

/// `AimMode.cue_avoidance`.
fn cue_avoidance(ctx: &mut Ctx, state: &AimState) {
    let min_theta = collision::min_theta(ctx);
    let magnet_theta = state.magnet_theta();
    with_scene(ctx, |ctx, scene| {
        with_cam(ctx, |ctx, cam| {
            let render_theta = ok(scene.system().cue.get_render_state(ctx.world())).theta;
            let step = cue_avoidance_step(
                render_theta,
                min_theta,
                magnet_theta,
                cam.theta(ctx.world()),
            );

            if let Some(theta) = step.set_cue_theta {
                set_cue_state(
                    scene,
                    CueState {
                        theta: Some(theta),
                        ..Default::default()
                    },
                );
                render_state_as_object_state(ctx, scene);
                update_hud(ctx, scene);
            }

            if let Some(theta) = step.rotate_camera_theta {
                ok(cam.rotate(ctx.world(), None, Some(theta)));
            }
        });
    });
}

/// `AimMode.fix_cue_stick_to_camera`.
fn fix_cue_stick_to_camera(ctx: &mut Ctx) {
    let fixation_h = with_cam(ctx, |ctx, cam| f64::from(cam.fixation.get_h(ctx.world())));
    let phi = ok(phi_from_fixation(fixation_h));
    with_scene(ctx, |ctx, scene| {
        set_cue_state(
            scene,
            CueState {
                phi: Some(phi),
                ..Default::default()
            },
        );
        render_state_as_object_state(ctx, scene);
    });
}

/// `AimMode.aim_apply_power`.
fn aim_apply_power(ctx: &mut Ctx) {
    with_scene(ctx, |ctx, scene| {
        let dy = ctx
            .global()
            .mouse
            .with_touch(|mouse| f64::from(mouse.get_dy()));
        let v0 = power_step(ok(scene.multisystem.active()).cue.V0, dy);
        set_cue_state(
            scene,
            CueState {
                V0: Some(v0),
                ..Default::default()
            },
        );
        update_hud(ctx, scene);
    });
}

/// `AimMode.aim_elevate_cue`.
fn aim_elevate_cue(ctx: &mut Ctx, state: &AimState) {
    let min_theta = collision::min_theta(ctx);
    with_scene(ctx, |ctx, scene| {
        let cue = ok(scene.cue().get_node("cue_stick_focus"));
        let dy = ctx
            .global()
            .mouse
            .with_touch(|mouse| f64::from(mouse.get_dy()));

        let old_elevation = negated_roll(cue.get_r(ctx.world()));
        let step = elevate_step(old_elevation, dy, min_theta);
        // user set theta to minimum value, resume cushion tracking, or the user
        // modified theta, so it no longer tracks the cushion
        state.set_magnet_theta(step.magnet_theta);
        let new_elevation = step.new_elevation;

        cue.set_r(ctx.world(), (-new_elevation) as f32);

        with_cam(ctx, |ctx, cam| {
            if cam.theta(ctx.world()) < (new_elevation + MIN_CAMERA) {
                ok(cam.rotate(ctx.world(), None, Some(new_elevation + MIN_CAMERA)));
            }
        });

        set_cue_state(
            scene,
            CueState {
                theta: Some(new_elevation),
                ..Default::default()
            },
        );
        update_hud(ctx, scene);
    });
}

/// `AimMode.apply_english`.
fn apply_english(ctx: &mut Ctx, state: &AimState) {
    let min_theta = collision::min_theta(ctx);
    let magnet_theta = state.magnet_theta();
    with_scene(ctx, |ctx, scene| {
        let (dx, dy) = ctx
            .global()
            .mouse
            .with_touch(|mouse| (f64::from(mouse.get_dx()), f64::from(mouse.get_dy())));

        let cue = ok(scene.cue().get_node("cue_stick"));
        let cue_focus = ok(scene.cue().get_node("cue_stick_focus"));

        let system_cue = &ok(scene.multisystem.active()).cue;
        let tip_radius = system_cue.specs.tip_radius;
        let ball_radius = scene
            .balls()
            .get(&system_cue.cue_ball_id)
            .unwrap_or_else(|| panic!("KeyError: '{}'", system_cue.cue_ball_id))
            .ball()
            .params
            .R;

        let world = ctx.world();
        let step = ok(english_step(
            f64::from(cue.get_y(world)),
            f64::from(cue.get_z(world)),
            dx,
            dy,
            ball_radius,
            tip_radius,
        ));
        cue.set_y(world, step.new_y as f32);
        cue.set_z(world, step.new_z as f32);

        // if application of english increases min_theta beyond current elevation,
        // increase elevation
        if let Some(r) = english_follow_up(
            magnet_theta,
            min_theta,
            f64::from(cue_focus.get_r(ctx.world())),
        ) {
            cue_focus.set_r(ctx.world(), r as f32);
        }

        let new_theta = negated_roll(cue_focus.get_r(ctx.world())) + MIN_CAMERA;
        with_cam(ctx, |ctx, cam| {
            if cam.theta(ctx.world()) < new_theta {
                ok(cam.rotate(ctx.world(), None, Some(new_theta)));
            }
        });

        let theta = negated_roll(cue_focus.get_r(ctx.world()));
        set_cue_state(
            scene,
            CueState {
                a: Some(step.contact_point_offset[0]),
                b: Some(step.contact_point_offset[1]),
                theta: Some(theta),
                ..Default::default()
            },
        );
        update_hud(ctx, scene);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registrations_are_in_python_order() {
        assert_eq!(KEY_EVENTS.len(), 30);
        assert_eq!(KEY_EVENTS[0], ("escape", Action::quit, true));
        assert_eq!(KEY_EVENTS[29], ("i-up", Action::introspect, false));
    }

    #[test]
    fn power_is_clamped() {
        assert_eq!(power_step(2.0, 0.5), 3.0);
        assert_eq!(power_step(2.0, -10.0), MIN_STROKE_SPEED);
        assert_eq!(power_step(2.0, 10.0), MAX_STROKE_SPEED);
    }

    #[test]
    fn elevation_sticks_to_min_theta_within_the_threshold() {
        // user lowers the cue below min_theta: it tracks the cushion again
        let s = elevate_step(5.0, -1.0, 3.0);
        assert!(s.magnet_theta);
        assert_eq!(s.new_elevation, 3.0);
        // user raises it clear of min_theta: free
        let s = elevate_step(5.0, 0.1, 3.0);
        assert!(!s.magnet_theta);
        assert_eq!(s.new_elevation, 5.0 + 0.1 * ELEVATE_SENSITIVITY);
        // clamped to the masse limit
        assert_eq!(elevate_step(89.0, 1.0, 0.0).new_elevation, MAX_ELEVATE);
    }

    #[test]
    fn english_is_limited_to_max_english() {
        let s = english_step(0.0, 0.0, 100.0, 100.0, 0.028575, 0.0105).unwrap();
        let norm = norm2d(&s.contact_point_offset);
        assert!((norm - MAX_ENGLISH).abs() < 1e-12);
        // the limit scales the cue offsets by the same factor as the contact offset
        // (`a` is `-y` of the stick, `b` is `z`: equal mouse deltas give y == z)
        assert!((s.new_y / s.new_z - 1.0).abs() < 1e-12);
        assert!(s.new_y > 0.0 && s.contact_point_offset[0] < 0.0);
    }

    #[test]
    fn cue_avoidance_raises_the_cue_and_the_camera() {
        let s = cue_avoidance_step(1.0, 3.0, false, 0.0);
        assert_eq!(s.set_cue_theta, Some(3.0));
        assert_eq!(s.rotate_camera_theta, Some(3.0 + MIN_CAMERA));
        // above min_theta and not magnetic: untouched
        let s = cue_avoidance_step(10.0, 3.0, false, 30.0);
        assert_eq!(s.set_cue_theta, None);
        assert_eq!(s.rotate_camera_theta, None);
        // magnetic: follows min_theta down
        let s = cue_avoidance_step(10.0, 3.0, true, 30.0);
        assert_eq!(s.set_cue_theta, Some(3.0));
    }

    #[test]
    fn phi_wraps_like_python() {
        assert_eq!(phi_from_fixation(-90.0).unwrap(), 90.0);
        assert_eq!(phi_from_fixation(200.0).unwrap(), 20.0);
    }
}
