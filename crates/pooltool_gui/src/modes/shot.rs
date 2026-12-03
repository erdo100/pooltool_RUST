//! Port of pooltool/ani/modes/shot.py
//!
//! Shot mode. Package G15. The first part is the pure decision logic: the default
//! keymap, the enter/exit arguments, the previous/next valid shot search, the scrub
//! step, the pause toggle, the decision made when the mode is exited with `advance`,
//! and the one-frame action priority of `shot_view_task` and `shot_animation_task`.
//! The second part, [`ShotMode`], is the plumbing around it on the scene, the camera,
//! the HUD and the mode manager.
//!
//! # What differs from Python
//!
//! * **The scene is a slot** ([`SceneController`], `Global.visual`): every access goes
//!   through `ctx.slot_scope`, at the leaf of a call and never nested in itself. The
//!   multisystem is the scene's ([`SceneController::multisystem`]), and the renders hold
//!   copies of its systems, so `exit` writes into the multisystem and brings the render
//!   copy up to date ([`sync_render_system`]) where Python shares the objects.
//! * **`view_only` is read when the mode is entered** (Python reads the attribute every
//!   frame; the viewer sets it before the mode starts and nothing changes it later).
//! * **`Global.game` is a shim**: [`ShotGame`] in the slot [`GameSlot`]. A `Ruleset` is
//!   not `Send + Sync`, so the game package (G16) registers an adapter.
//!   PREWORK(G16): needs G16: register the adapter around `Global.game`.
//! * **`cue_avoid.init_collisions()` is [`init_cue_avoid_collisions`]**, a no-op until
//!   the cue avoidance (G13) is merged. PREWORK(G13): needs G13: call
//!   `CueAvoid::init_collisions` there.
//! * **Errors of the scene and the camera panic** (`expect`) where Python raises out of
//!   the task; the test harness turns a panic in a task into a failed test.

use std::any::Any;

use pooltool::error::Result as CoreResult;
use pooltool::system::datatypes::System;

use super::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task, change_mode,
    end_mode, with_mgr,
};
use crate::action::Action;
use crate::camera::Camera;
use crate::constants::ROTATE_DOWNTIME;
use crate::hud::Hud;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::messenger;
use crate::panda::task::{Task, TaskStatus};
use crate::playback::PlaybackState;
use crate::scene::{RENDER_DT, SceneController};
use crate::tasks;

/// `ShotMode.default_keymap`: every action starts released.
pub const DEFAULT_KEYMAP: [Action; 18] = [
    Action::aim,
    Action::move_,
    Action::toggle_pause,
    Action::undo_shot,
    Action::restart_ani,
    Action::quit,
    Action::zoom,
    Action::rewind,
    Action::fast_forward,
    Action::fine_control,
    Action::cam_save,
    Action::cam_load,
    Action::show_help,
    Action::close_scene,
    Action::introspect,
    Action::next_shot,
    Action::prev_shot,
    Action::parallel,
];

/// Arguments of `ShotMode.enter(build_animations, loop)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotEnter {
    pub build_animations: bool,
    pub loop_: bool,
}

/// The `key` argument of `ShotMode.exit`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShotExitKey {
    Advance,
    Reset,
    #[default]
    Soft,
}

impl ShotExitKey {
    /// The Python string (`assert key in {"advance", "reset", "soft"}`).
    pub fn value(self) -> &'static str {
        match self {
            ShotExitKey::Advance => "advance",
            ShotExitKey::Reset => "reset",
            ShotExitKey::Soft => "soft",
        }
    }
}

/// Arguments of `ShotMode.exit`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotExit {
    pub key: ShotExitKey,
}

/// `PlaybackState` as far as `toggle_pause` looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStateKind {
    Playing,
    Other,
}

/// What `toggle_pause` does to the playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Pause,
    Play,
}

/// `ShotMode.toggle_pause`: pause when playing, otherwise play.
pub fn toggle_pause(state: PlaybackStateKind) -> PauseAction {
    if state == PlaybackStateKind::Playing {
        PauseAction::Pause
    } else {
        PauseAction::Play
    }
}

/// `ShotMode._scrub_seconds`: simulation seconds one frame of rewind or fast forward
/// moves (0.008 playback seconds with fine control, else 0.03, times the speed).
pub fn scrub_seconds(fine_control: bool, speed: f64) -> f64 {
    let playback_seconds = if fine_control { 0.008 } else { 0.03 };
    playback_seconds * speed
}

/// `ShotMode._is_valid_shot`: the last system of the multisystem is only a shot to
/// navigate to when it has been simulated (otherwise it is the unplayed next shot).
/// `simulated[i]` is `multisystem[i].simulated`.
pub fn is_valid_shot(simulated: &[bool], shot_index: usize) -> bool {
    simulated[shot_index] || shot_index != simulated.len() - 1
}

/// `ShotMode._find_previous_valid_shot`: search backwards from the shot before the
/// active one, wrapping to the end; the active index when nothing is valid.
pub fn find_previous_valid_shot(simulated: &[bool], active_index: usize) -> usize {
    let len = simulated.len() as isize;
    let mut shot_index = active_index as isize - 1;
    for _ in 0..len {
        if shot_index < 0 {
            shot_index = len - 1;
        }
        if is_valid_shot(simulated, shot_index as usize) {
            return shot_index as usize;
        }
        shot_index -= 1;
    }
    active_index
}

/// `ShotMode._find_next_valid_shot`: search forwards from the shot after the active
/// one, wrapping to the start; the active index when nothing is valid.
pub fn find_next_valid_shot(simulated: &[bool], active_index: usize) -> usize {
    let len = simulated.len();
    let mut shot_index = active_index + 1;
    for _ in 0..len {
        if shot_index >= len {
            shot_index = 0;
        }
        if is_valid_shot(simulated, shot_index) {
            return shot_index;
        }
        shot_index += 1;
    }
    active_index
}

/// What `ShotMode.exit("advance")` does, decided from the state when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancePlan {
    /// `new_system_exists = multisystem[-1].simulated`: the shot is processed and a new
    /// system is appended. Otherwise the last system already is the new one.
    pub process_and_append: bool,
    /// Q-GU12: `Global.game.shot_info.game_over` after `process_and_advance` makes the
    /// exit call `change_mode(Mode.game_over)` while the caller is already inside a
    /// `change_mode(aim)`. Only decidable once the game processed the shot.
    pub rendered_is_not_latest: bool,
}

/// The branch structure of `ShotMode.exit("advance")` before the game is asked.
pub fn plan_advance(
    last_system_simulated: bool,
    active_index: usize,
    max_index: usize,
) -> AdvancePlan {
    AdvancePlan {
        process_and_append: last_system_simulated,
        rendered_is_not_latest: last_system_simulated && active_index != max_index,
    }
}

/// Q-GU12: after `process_and_advance`, the mode to change into (nested inside the
/// exit) when the game is over. `None` when the game goes on.
pub fn game_over_mode_change(game_over: bool) -> bool {
    game_over
}

/// What `ShotMode.exit("reset")` does with the rendered system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetPlan {
    /// Replaying a shot that is not the most recent: switch to the last system.
    SwitchToLatest,
    /// The most recent shot: `scene.reset_animation()`.
    ResetAnimation,
}

pub fn plan_reset(active_index: usize, len: usize) -> ResetPlan {
    if active_index != len - 1 {
        ResetPlan::SwitchToLatest
    } else {
        ResetPlan::ResetAnimation
    }
}

/// The branch `shot_view_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTaskStep {
    /// `close_scene` held: store `last_scene`, send `close-scene`, end mode, send `stop`.
    CloseScene,
    /// `aim` held or the playback finished: change to aim with exit key `advance`.
    Advance,
    ZoomViaMouse,
    MoveFixationViaMouse,
    RotateViaMouse,
    /// Nothing this frame: `mouse.touch()`.
    TouchMouse,
}

/// `ShotMode.shot_view_task` priority; `task_time` is seconds since the task was added.
pub fn view_task_step(
    close_scene: bool,
    aim: bool,
    playback_finished: bool,
    zoom: bool,
    move_: bool,
    task_time: f64,
) -> ViewTaskStep {
    if close_scene {
        ViewTaskStep::CloseScene
    } else if aim || playback_finished {
        ViewTaskStep::Advance
    } else if zoom {
        ViewTaskStep::ZoomViaMouse
    } else if move_ {
        ViewTaskStep::MoveFixationViaMouse
    } else if task_time > ROTATE_DOWNTIME {
        ViewTaskStep::RotateViaMouse
    } else {
        ViewTaskStep::TouchMouse
    }
}

/// The branch `shot_animation_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationTaskStep {
    /// `loop = True`, `restart()`.
    Restart,
    Rewind,
    FastForward,
    /// Change to `mode_stroked_from` with exit `reset` and enter `load_prev_cam`.
    UndoShot,
    /// Clears the `parallel` flag, then toggles parallel mode.
    ToggleParallel,
    /// Clears the `prev_shot` flag, then switches shot.
    PrevShot,
    /// Clears the `next_shot` flag, then switches shot.
    NextShot,
    Nothing,
}

/// `ShotMode.shot_animation_task` priority (an `elif` chain, one branch per frame).
pub fn animation_task_step(
    restart_ani: bool,
    rewind: bool,
    fast_forward: bool,
    undo_shot: bool,
    parallel: bool,
    view_only: bool,
    prev_shot: bool,
    next_shot: bool,
) -> AnimationTaskStep {
    if restart_ani {
        AnimationTaskStep::Restart
    } else if rewind {
        AnimationTaskStep::Rewind
    } else if fast_forward {
        AnimationTaskStep::FastForward
    } else if undo_shot {
        AnimationTaskStep::UndoShot
    } else if parallel && view_only {
        AnimationTaskStep::ToggleParallel
    } else if prev_shot {
        AnimationTaskStep::PrevShot
    } else if next_shot {
        AnimationTaskStep::NextShot
    } else {
        AnimationTaskStep::Nothing
    }
}

/// Keymap events `ShotMode.enter` registers, `(event, action, value)` in order.
pub fn keymap_events(view_only: bool) -> Vec<(&'static str, Action, bool)> {
    let mut events = Vec::new();
    if view_only {
        events.push(("escape", Action::close_scene, true));
        events.push(("escape-up", Action::close_scene, false));
    } else {
        events.push(("escape", Action::quit, true));
        events.push(("a", Action::aim, true));
        events.push(("z", Action::undo_shot, true));
        events.push(("z-up", Action::undo_shot, false));
    }
    events.extend([
        ("mouse1", Action::zoom, true),
        ("mouse1-up", Action::zoom, false),
        ("v", Action::move_, true),
        ("v-up", Action::move_, false),
        ("r", Action::restart_ani, true),
        ("r-up", Action::restart_ani, false),
        ("arrow_left", Action::rewind, true),
        ("arrow_left-up", Action::rewind, false),
        ("arrow_right", Action::fast_forward, true),
        ("arrow_right-up", Action::fast_forward, false),
        ("f", Action::fine_control, true),
        ("f-up", Action::fine_control, false),
        ("1", Action::cam_save, true),
        ("2", Action::cam_load, true),
        ("h", Action::show_help, true),
        ("i", Action::introspect, true),
        ("i-up", Action::introspect, false),
        ("n-up", Action::next_shot, true),
        ("p-up", Action::prev_shot, true),
    ]);
    if view_only {
        events.push(("enter-up", Action::parallel, true));
    }
    events
}

// ---------------------------------------------------------------------------
// Shims for the packages that are not merged
// ---------------------------------------------------------------------------

/// What the shot mode asks of `Global.game`: `process_and_advance(shot)` and
/// `shot_info.game_over`. PREWORK(G16): needs G16: the adapter around the ruleset.
pub trait ShotGame: Send + Sync {
    /// `Global.game.process_and_advance(shot)`.
    fn process_and_advance(&mut self, shot: &mut System) -> CoreResult<()>;
    /// `Global.game.shot_info.game_over`.
    fn game_over(&self) -> bool;
}

/// The slot of `Global.game` as far as the shot mode reads it.
pub struct GameSlot(pub Box<dyn ShotGame>);

/// `cue_avoid.init_collisions()`. PREWORK(G13): needs G13: calls
/// `CueAvoid::init_collisions` once `ani/collision.py` is ported. Until then it does
/// only the part the shot mode depends on: without `settings.gameplay.cue_collision`
/// nothing happens, otherwise the stick gets its focus ball when it has none
/// (`visual.cue.init_focus(visual.balls[cue_ball_id])`), which
/// `cue.set_render_state_as_object_state()` needs. The collision nodes are not built.
pub fn init_cue_avoid_collisions(ctx: &mut Ctx, scene: &mut SceneController) {
    let cue_collision = pooltool::config::settings()
        .gameplay()
        .map_or(true, |g| g.cue_collision);
    if !cue_collision || scene.cue().has_focus {
        return;
    }
    let system = scene.system_mut();
    let ball_id = system.system.cue.cue_ball_id.clone();
    let ball = system
        .balls
        .get(&ball_id)
        .unwrap_or_else(|| panic!("KeyError: '{ball_id}'"));
    system
        .cue
        .init_focus(ctx.world(), ball)
        .expect("init_focus");
}

// ---------------------------------------------------------------------------
// Helpers on the slots
// ---------------------------------------------------------------------------

/// Runs `f` with the scene taken out of its slot (`Global.visual`).
pub(crate) fn with_scene<R>(
    ctx: &mut Ctx,
    f: impl FnOnce(&mut Ctx, &mut SceneController) -> R,
) -> R {
    ctx.slot_scope::<SceneController, _>(f)
        .expect("Global.visual has not been registered")
}

/// Runs `f` with the camera taken out of its slot (`cam`).
fn with_cam<R>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx, &mut Camera) -> R) -> R {
    ctx.slot_scope::<Camera, _>(f)
        .expect("the camera has not been registered")
}

/// `cam.zoom_via_mouse()`.
pub(crate) fn cam_zoom_via_mouse(ctx: &mut Ctx) {
    with_cam(ctx, |ctx, cam| cam.zoom_via_mouse(ctx)).expect("zoom_via_mouse");
}

/// `cam.move_fixation_via_mouse()`.
pub(crate) fn cam_move_fixation_via_mouse(ctx: &mut Ctx) {
    with_cam(ctx, |ctx, cam| cam.move_fixation_via_mouse(ctx)).expect("move_fixation_via_mouse");
}

/// `cam.rotate_via_mouse()`.
pub(crate) fn cam_rotate_via_mouse(ctx: &mut Ctx) {
    with_cam(ctx, |ctx, cam| cam.rotate_via_mouse(ctx, false, false)).expect("rotate_via_mouse");
}

/// `mouse.touch()`.
pub(crate) fn mouse_touch(ctx: &mut Ctx) {
    ctx.global().mouse.touch();
}

/// The playback of the shot being shown (`ShotMode.playback`), asserting like Python.
fn playback_of(scene: &SceneController) -> &crate::playback::ShotPlayback {
    scene
        .playback
        .as_ref()
        .expect("AssertionError: Shot mode needs a built shot animation")
}

/// Brings the render copy of the active system up to date with the multisystem (Python's
/// renders share the objects; see the module docs).
fn sync_render_system(scene: &mut SceneController) {
    let active = scene.multisystem.active().expect("active system").clone();
    scene.system_mut().set_system(&active);
}

/// `ShotMode._update_hud`: the HUD shows the cue and the cue ball of the active system.
fn update_hud(ctx: &mut Ctx, scene: &SceneController) {
    let active = scene.multisystem.active().expect("active system");
    let cue_ball = active.balls.get(&active.cue.cue_ball_id);
    // The HUD is a slot like Python's module singleton; without one there is nothing to
    // update.
    let _ = ctx.slot_scope::<Hud, _>(|ctx, hud| {
        hud.update_cue(ctx, &active.cue, cue_ball)
            .expect("update_cue")
    });
}

/// `[system.simulated for system in multisystem]`.
fn simulated_flags(scene: &SceneController) -> Vec<bool> {
    scene.multisystem.iter().map(System::simulated).collect()
}

/// `multisystem.active_index`.
fn active_index(scene: &SceneController) -> usize {
    scene
        .multisystem
        .active_index
        .expect("AssertionError: no active system") as usize
}

// ---------------------------------------------------------------------------
// The mode
// ---------------------------------------------------------------------------

/// `ShotMode`.
pub struct ShotMode {
    base: ModeBase,
    /// `view_only`: whether the user is only viewing a shot (no aim, no undo, parallel
    /// mode available). Set from outside with `with_mode` before the mode is entered.
    pub view_only: bool,
}

impl ShotMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        let keymap: Vec<(Action, bool)> = DEFAULT_KEYMAP.iter().map(|a| (*a, false)).collect();
        Self {
            base: ModeBase::new(Mode::shot, &keymap).expect("non-empty keymap"),
            view_only: false,
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }
}

/// `ShotMode.toggle_pause`.
fn toggle_pause_event(ctx: &mut Ctx) {
    with_scene(ctx, |ctx, scene| {
        let state = if playback_of(scene).state() == PlaybackState::Playing {
            PlaybackStateKind::Playing
        } else {
            PlaybackStateKind::Other
        };
        match toggle_pause(state) {
            PauseAction::Pause => scene.pause(ctx),
            PauseAction::Play => scene.play(ctx),
        }
        .expect("toggle_pause");
    });
}

/// `ShotMode.shot_view_task`.
fn shot_view_task(ctx: &mut Ctx, task: &mut Task, keymap: &KeymapHandle) -> TaskStatus {
    let close_scene = keymap.get(Action::close_scene);
    let aim = keymap.get(Action::aim);
    // `self.playback.finished` is only looked at when nothing before it decided.
    let playback_finished =
        !close_scene && !aim && with_scene(ctx, |_, scene| playback_of(scene).finished());
    let step = view_task_step(
        close_scene,
        aim,
        playback_finished,
        keymap.get(Action::zoom),
        keymap.get(Action::move_),
        task.time,
    );
    match step {
        ViewTaskStep::CloseScene => {
            with_cam(ctx, |ctx, cam| {
                cam.store_state(ctx.world(), "last_scene", true)
            })
            .expect("store_state");
            messenger::send(ctx, "close-scene", &[]);
            end_mode(ctx, ModeArgs::none());
            messenger::send(ctx, "stop", &[]);
        }
        ViewTaskStep::Advance => {
            // Either the user has requested to start the next shot, or the animation has
            // finished
            change_mode(
                ctx,
                Mode::aim,
                ModeArgs::new(ShotExit {
                    key: ShotExitKey::Advance,
                }),
                ModeArgs::none(),
            );
        }
        ViewTaskStep::ZoomViaMouse => cam_zoom_via_mouse(ctx),
        ViewTaskStep::MoveFixationViaMouse => cam_move_fixation_via_mouse(ctx),
        // Only rotate the camera if some time has passed since the mode was entered,
        // otherwise the shot followthrough jarringly rotates the camera
        ViewTaskStep::RotateViaMouse => cam_rotate_via_mouse(ctx),
        // We didn't do anything this frame, but touch the mouse so any future mouse
        // movements don't experience a big jump
        ViewTaskStep::TouchMouse => mouse_touch(ctx),
    }
    TaskStatus::Cont
}

/// `ShotMode.shot_animation_task`.
fn shot_animation_task(ctx: &mut Ctx, keymap: &KeymapHandle, view_only: bool) -> TaskStatus {
    let step = animation_task_step(
        keymap.get(Action::restart_ani),
        keymap.get(Action::rewind),
        keymap.get(Action::fast_forward),
        keymap.get(Action::undo_shot),
        keymap.get(Action::parallel),
        view_only,
        keymap.get(Action::prev_shot),
        keymap.get(Action::next_shot),
    );
    match step {
        AnimationTaskStep::Restart => with_scene(ctx, |ctx, scene| {
            scene.set_loop(ctx, true).expect("loop");
            scene.restart(ctx).expect("restart");
        }),
        AnimationTaskStep::Rewind => {
            let fine = keymap.get(Action::fine_control);
            with_scene(ctx, |ctx, scene| {
                let dt = scrub_seconds(fine, playback_of(scene).speed());
                scene.step(ctx, -dt).expect("step");
            });
        }
        AnimationTaskStep::FastForward => {
            let fine = keymap.get(Action::fine_control);
            with_scene(ctx, |ctx, scene| {
                let dt = scrub_seconds(fine, playback_of(scene).speed());
                scene.step(ctx, dt).expect("step");
            });
        }
        AnimationTaskStep::UndoShot => {
            let stroked_from = with_mgr(ctx, |m| m.mode_stroked_from)
                .expect("AssertionError: assert mode in Mode");
            change_mode(
                ctx,
                stroked_from,
                ModeArgs::new(ShotExit {
                    key: ShotExitKey::Reset,
                }),
                ModeArgs::new(AimEnter {
                    load_prev_cam: true,
                }),
            );
        }
        AnimationTaskStep::ToggleParallel => {
            keymap.set(Action::parallel, false);
            with_scene(ctx, |ctx, scene| {
                if scene.is_parallel_mode() {
                    scene.exit_parallel_mode(ctx).expect("exit_parallel_mode");
                } else {
                    scene.enter_parallel_mode(ctx).expect("enter_parallel_mode");
                }
            });
        }
        AnimationTaskStep::PrevShot => {
            keymap.set(Action::prev_shot, false);
            switch_shot(ctx, find_previous_valid_shot);
        }
        AnimationTaskStep::NextShot => {
            keymap.set(Action::next_shot, false);
            switch_shot(ctx, find_next_valid_shot);
        }
        AnimationTaskStep::Nothing => {}
    }
    TaskStatus::Cont
}

/// The body shared by the previous and the next shot branches.
fn switch_shot(ctx: &mut Ctx, find: fn(&[bool], usize) -> usize) {
    with_scene(ctx, |ctx, scene| {
        let shot_index = find(&simulated_flags(scene), active_index(scene));
        scene
            .switch_to_shot(ctx, shot_index as isize)
            .expect("switch_to_shot");
        update_hud(ctx, scene);
        init_cue_avoid_collisions(ctx, scene);
    });
}

impl BaseMode for ShotMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        // `enter(build_animations=False, loop=False)`
        let ShotEnter {
            build_animations,
            loop_,
        } = args.take::<ShotEnter>().unwrap_or_default();

        ctx.global().mouse.mode(MouseMode::RELATIVE);

        with_scene(ctx, |ctx, scene| {
            if build_animations {
                scene
                    .build_shot_animation(ctx, true, 0.0)
                    .expect("build_shot_animation");
                scene.set_loop(ctx, loop_).expect("loop");
                scene.play(ctx).expect("play");
                if !loop_ {
                    scene.seek(ctx, 0.0).expect("seek");
                }
            }
            update_hud(ctx, scene);
        });

        tasks::register_event(ctx, "space", |ctx, _| toggle_pause_event(ctx));
        tasks::register_event(ctx, "arrow_up", |ctx, _| {
            with_scene(ctx, |ctx, scene| {
                scene.change_speed(ctx, 2.0).expect("change_speed")
            });
        });
        tasks::register_event(ctx, "arrow_down", |ctx, _| {
            with_scene(ctx, |ctx, scene| {
                scene.change_speed(ctx, 0.5).expect("change_speed")
            });
        });

        let view_only = self.view_only;
        for (event, action, value) in keymap_events(view_only) {
            self.base.register_keymap_event(ctx, event, action, value);
        }

        let keymap = self.base.keymap();
        tasks::add(ctx, "shot_view_task", move |ctx, task| {
            shot_view_task(ctx, task, &keymap)
        });
        let keymap = self.base.keymap();
        tasks::add(ctx, "shot_animation_task", move |ctx, _task| {
            shot_animation_task(ctx, &keymap, view_only)
        });
        add_shared_task(ctx, self.base.keymap());
    }

    fn exit(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        // `exit(key="soft")`
        let ShotExit { key } = args.take::<ShotExit>().unwrap_or_default();

        with_scene(ctx, |ctx, scene| {
            // Always ensure parallel mode is exited, regardless of view_only status
            // This ensures clean exit even if view_only state changed
            if scene.is_parallel_mode() {
                scene.exit_parallel_mode(ctx).expect("exit_parallel_mode");
            }

            match key {
                ShotExitKey::Advance => exit_advance(ctx, scene),
                ShotExitKey::Reset => exit_reset(ctx, scene),
                ShotExitKey::Soft => {}
            }
        });

        tasks::remove(ctx, "shot_view_task");
        tasks::remove(ctx, "shot_animation_task");
        tasks::remove(ctx, "shared_task");
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `ShotMode.exit("advance")`.
fn exit_advance(ctx: &mut Ctx, scene: &mut SceneController) {
    // New shot means new system. Depending how ShotMode was entered, it may already
    // exist in the multisystem. If the most recently added system is unsimulated, it is
    // considered the new system. Otherwise, it needs to be created, using most recent
    // system as template.
    let new_system_exists = scene.multisystem.get(-1).expect("IndexError").simulated();

    if new_system_exists {
        // The shot is processed and advanced now, because (1) the shot animation has
        // ended or the user has requested to take the next shot and (2) it hasn't been
        // processed yet, since if it had, the latest system would be unsimulated.
        let game_over = {
            let last = scene.multisystem.get_mut(-1).expect("IndexError");
            ctx.slot_scope::<GameSlot, _>(|_, game| {
                game.0
                    .process_and_advance(last)
                    .expect("process_and_advance");
                game.0.game_over()
            })
            .expect("AttributeError: 'NoneType' object has no attribute 'process_and_advance'")
        };
        if game_over_mode_change(game_over) {
            // Q-GU12: nested inside the `change_mode(aim)` that called this exit.
            change_mode(ctx, Mode::game_over, ModeArgs::none(), ModeArgs::none());
        }

        let plan = plan_advance(
            true,
            active_index(scene),
            scene.multisystem.max_index() as usize,
        );
        if plan.rendered_is_not_latest {
            // The currently rendered shot isn't the most recent shot, and it's the most
            // recent shot we want to advance from. So we render it as an intermediate
            // step.
            scene
                .switch_rendered_system(ctx, -1)
                .expect("switch_rendered_system");
            let settings = scene.settings.clone();
            scene
                .system_mut()
                .resample(ctx.world(), &settings, RENDER_DT)
                .expect("resample");
        }

        let mut new_system = scene
            .multisystem
            .active()
            .expect("active system")
            .copy()
            .expect("System.copy");

        for (ball, old_render) in new_system.balls.values_mut().zip(scene.balls().values()) {
            // Set the initial ball orientations of the new shot to match the final ball
            // orientations of the old shot
            ball.initial_orientation = old_render
                .get_final_orientation(ctx.world())
                .expect("get_final_orientation");
        }

        new_system.reset_history();
        scene.multisystem.append(new_system);
    }

    // Switch shots
    scene
        .switch_rendered_system(ctx, -1)
        .expect("switch_rendered_system");
    update_hud(ctx, scene);

    init_cue_avoid_collisions(ctx, scene);
    scene
        .multisystem
        .active_mut()
        .expect("active system")
        .cue
        .reset_state();
    let cue = scene
        .multisystem
        .active()
        .expect("active system")
        .cue
        .clone();
    scene.system_mut().cue.set_cue(&cue);
    scene
        .cue()
        .set_render_state_as_object_state(ctx.world())
        .expect("set_render_state_as_object_state");
}

/// `ShotMode.exit("reset")`.
fn exit_reset(ctx: &mut Ctx, scene: &mut SceneController) {
    let len = scene.multisystem.len();
    match plan_reset(active_index(scene), len) {
        ResetPlan::SwitchToLatest => {
            // Replaying shot that is not most recent. Teardown and then buildup most
            // recent
            scene
                .switch_rendered_system(ctx, -1)
                .expect("switch_rendered_system");
            update_hud(ctx, scene);
            init_cue_avoid_collisions(ctx, scene);
        }
        ResetPlan::ResetAnimation => scene.reset_animation(),
    }

    let stroked_from = with_mgr(ctx, |m| m.mode_stroked_from);
    let name = stroked_from.map_or("None", Mode::value);
    with_cam(ctx, |ctx, cam| {
        cam.load_saved_state(ctx.world(), name, false)
    })
    .expect("load_saved_state");

    let system = scene.multisystem.active_mut().expect("active system");
    if system.simulated() {
        system.reset_balls();
    }
    sync_render_system(scene);
    for ball_render in scene.system_mut().balls.values() {
        if !ball_render.quats.is_empty() {
            ball_render
                .set_render_state_from_history(ctx.world(), 0)
                .expect("set_render_state_from_history");
        }
        ball_render
            .set_render_state_as_object_state(ctx.world())
            .expect("set_render_state_as_object_state");
    }
    scene
        .multisystem
        .active_mut()
        .expect("active system")
        .reset_history();
    sync_render_system(scene);
    let settings = scene.settings.clone();
    scene
        .system_mut()
        .resample(ctx.world(), &settings, RENDER_DT)
        .expect("resample");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_and_previous_skip_the_unplayed_last_system() {
        // Three played shots and the fresh, unsimulated one.
        let s = [true, true, true, false];
        assert_eq!(find_next_valid_shot(&s, 2), 0);
        assert_eq!(find_next_valid_shot(&s, 0), 1);
        assert_eq!(find_previous_valid_shot(&s, 0), 2);
        assert_eq!(find_previous_valid_shot(&s, 2), 1);
        // The last system counts when it has been simulated.
        let s = [true, true];
        assert_eq!(find_next_valid_shot(&s, 1), 0);
        assert_eq!(find_previous_valid_shot(&s, 0), 1);
    }

    #[test]
    fn single_unsimulated_system_stays_on_itself() {
        let s = [false];
        assert_eq!(find_next_valid_shot(&s, 0), 0);
        assert_eq!(find_previous_valid_shot(&s, 0), 0);
        // One simulated system: wraps onto itself.
        assert_eq!(find_next_valid_shot(&[true], 0), 0);
    }

    #[test]
    fn scrub_scales_with_speed() {
        assert_eq!(scrub_seconds(false, 1.0), 0.03);
        assert_eq!(scrub_seconds(true, 2.0), 0.016);
    }

    #[test]
    fn view_task_priority() {
        use ViewTaskStep::*;
        assert_eq!(
            view_task_step(true, true, true, true, true, 9.0),
            CloseScene
        );
        assert_eq!(view_task_step(false, true, false, true, true, 9.0), Advance);
        assert_eq!(view_task_step(false, false, true, true, true, 9.0), Advance);
        assert_eq!(
            view_task_step(false, false, false, true, true, 9.0),
            ZoomViaMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, true, 9.0),
            MoveFixationViaMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, false, 0.3),
            TouchMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, false, 0.31),
            RotateViaMouse
        );
    }

    #[test]
    fn animation_task_priority_and_parallel_needs_view_only() {
        use AnimationTaskStep::*;
        assert_eq!(
            animation_task_step(true, true, true, true, true, true, true, true),
            Restart
        );
        assert_eq!(
            animation_task_step(false, false, false, false, true, false, true, false),
            PrevShot
        );
        assert_eq!(
            animation_task_step(false, false, false, false, true, true, true, true),
            ToggleParallel
        );
        assert_eq!(
            animation_task_step(false, false, false, false, false, false, false, true),
            NextShot
        );
        assert_eq!(
            animation_task_step(false, false, false, false, false, false, false, false),
            Nothing
        );
    }

    #[test]
    fn advance_and_reset_plans() {
        let p = plan_advance(true, 0, 2);
        assert!(p.process_and_append && p.rendered_is_not_latest);
        let p = plan_advance(false, 0, 2);
        assert!(!p.process_and_append && !p.rendered_is_not_latest);
        assert_eq!(plan_reset(0, 3), ResetPlan::SwitchToLatest);
        assert_eq!(plan_reset(2, 3), ResetPlan::ResetAnimation);
        assert!(game_over_mode_change(true) && !game_over_mode_change(false));
    }

    #[test]
    fn pause_toggle_and_keymap_events() {
        assert_eq!(toggle_pause(PlaybackStateKind::Playing), PauseAction::Pause);
        assert_eq!(toggle_pause(PlaybackStateKind::Other), PauseAction::Play);
        let normal = keymap_events(false);
        let viewer = keymap_events(true);
        assert_eq!(normal[0], ("escape", Action::quit, true));
        assert_eq!(viewer[0], ("escape", Action::close_scene, true));
        assert!(normal.iter().all(|e| e.0 != "enter-up"));
        assert_eq!(viewer.last().unwrap().0, "enter-up");
        assert_eq!(ShotExitKey::default().value(), "soft");
    }
}
