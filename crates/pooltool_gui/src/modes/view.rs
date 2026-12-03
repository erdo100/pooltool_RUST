//! Port of pooltool/ani/modes/view.py
//!
//! View mode: [`ViewMode`] with `enter`, `exit` and the task `view_task`. The three
//! input steps (`view_apply_power`, `view_elevate_cue`, `view_apply_english`) repeat the
//! aim mode's code line for line (the aim version adds camera adjustments the view
//! version lacks), so the arithmetic is shared: [`power_step`], [`elevate_step`],
//! [`english_step`] and [`english_follow_up`] of [`crate::modes::aim`], and so is the
//! glue on the scene, camera and HUD.
//!
//! `enter(move_active=False, load_prev_cam=False)` takes [`AimEnter`] for
//! `load_prev_cam` (everything that returns to the view mode sends that type, see
//! `aim.rs`); `move_active=True`, which only the aim mode passes, is applied by the
//! aim mode to the keymap of the view mode right after the change.
//!
//! `magnet_theta` is an attribute of the mode that persists between visits (the
//! mode is built once); it is shared with the tasks in [`ViewState`].

use std::any::Any;
use std::sync::{Arc, Mutex};

use pooltool::objects::cue::datatypes::CueState;

use super::aim::{
    can_shoot, negated_roll, ok, set_cue_state, store_render_state, update_hud,
    with_cam, with_scene,
};
use super::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task, change_mode,
    with_mgr,
};
use crate::action::Action;
use crate::collision;
use crate::mouse::MouseMode;
use crate::objects::cue::render::StrokeRecording;
use crate::objects::datatypes::Render;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::tasks;

pub use super::aim::{
    ElevateStep, EnglishStep, MAGNET_THRESHOLD, elevate_step, english_follow_up, english_step,
    power_step,
};

/// `ViewMode.default_keymap`, in the order of the Python dict.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::aim, false),
    (Action::call_shot, false),
    (Action::fine_control, false),
    (Action::move_, false),
    (Action::stroke, false),
    (Action::quit, false),
    (Action::zoom, false),
    (Action::cam_save, false),
    (Action::cam_load, false),
    (Action::show_help, false),
    (Action::pick_ball, false),
    (Action::ball_in_hand, false),
    (Action::power, false),
    (Action::elevation, false),
    (Action::english, false),
    (Action::prev_shot, false),
    (Action::introspect, false),
    (Action::hide_cue, false),
    (Action::exec_shot, false),
];

/// The `register_keymap_event(event, action, value)` calls of `ViewMode.enter`, in
/// order.
pub const KEY_EVENTS: &[(&str, Action, bool)] = &[
    ("escape", Action::quit, true),
    ("mouse1", Action::zoom, true),
    ("mouse1-up", Action::zoom, false),
    ("a", Action::aim, true),
    ("s", Action::stroke, true),
    ("v", Action::move_, true),
    ("v-up", Action::move_, false),
    ("1", Action::cam_save, true),
    ("2", Action::cam_load, true),
    ("h", Action::show_help, true),
    ("q", Action::pick_ball, true),
    ("g", Action::ball_in_hand, true),
    ("c", Action::call_shot, true),
    ("i", Action::introspect, true),
    ("i-up", Action::introspect, false),
    ("b", Action::elevation, true),
    ("b-up", Action::hide_cue, true),
    ("e", Action::english, true),
    ("e-up", Action::hide_cue, true),
    ("x", Action::power, true),
    ("x-up", Action::hide_cue, true),
    ("p-up", Action::prev_shot, true),
    ("space", Action::exec_shot, true),
    ("space-up", Action::exec_shot, false),
];

/// What the `hide_cue` branch of `view_task` resets: the keys that are released
/// (`b-up`, `e-up`, `x-up` set `hide_cue`, which clears these three and hides the
/// cue).
pub const HIDE_CUE_CLEARS: [Action; 3] = [Action::english, Action::elevation, Action::power];


/// `ShotMode.enter(build_animations=False, loop=False)`, what `view_task` sends when it
/// goes to the previous shot.
///
/// PREWORK(G13): needs G15: the real type is `modes::shot::ShotEnter` (same fields,
/// same meaning); replace this struct by `pub use super::shot::ShotEnter;` when G15 is
/// merged, so that `ShotMode::enter` finds the arguments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotEnter {
    pub build_animations: bool,
    pub loop_: bool,
}

/// What the tasks of the view mode share with the mode: `self.magnet_theta`.
#[derive(Debug, Clone)]
pub struct ViewState(Arc<Mutex<bool>>);

impl ViewState {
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

/// `ViewMode`.
pub struct ViewMode {
    base: ModeBase,
    state: ViewState,
}

impl ViewMode {
    /// `ViewMode(scene)`: `magnet_theta = True`, `magnet_threshold = 0.2`.
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::view, DEFAULT_KEYMAP).expect("non-empty keymap"),
            state: ViewState::new(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.magnet_theta` and its setter.
    pub fn state(&self) -> &ViewState {
        &self.state
    }
}

impl BaseMode for ViewMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let AimEnter { load_prev_cam } = args.take::<AimEnter>().unwrap_or_default();
        ctx.global().mouse.mode(MouseMode::RELATIVE);

        with_scene(ctx, |ctx, scene| {
            if scene.multisystem.active().is_ok() {
                ok(scene.cue().hide(ctx.world()));
            }
        });

        if load_prev_cam {
            with_cam(ctx, |ctx, cam| {
                ok(cam.load_saved_state(ctx.world(), Mode::view.value(), false));
            });
        }

        for (event, action, value) in KEY_EVENTS {
            self.base
                .register_keymap_event(ctx, event, *action, *value);
        }

        let keymap = self.base.keymap();
        let state = self.state.clone();
        tasks::add(ctx, "view_task", move |ctx, _task| {
            view_task(ctx, &keymap, &state)
        });
        add_shared_task(ctx, self.base.keymap());
        if with_scene(ctx, |_, scene| scene.settings.gameplay.cue_collision) {
            collision::add_collision_task(ctx);
        }
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "view_task");
        tasks::remove(ctx, "shared_task");

        // `if settings.gameplay.cue_collision`: the task only exists with the setting.
        tasks::remove(ctx, collision::COLLISION_TASK);
        with_cam(ctx, |ctx, cam| {
            ok(cam.store_state(ctx.world(), Mode::view.value(), true));
        });
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `ViewMode.view_task`.
fn view_task(ctx: &mut Ctx, keymap: &KeymapHandle, state: &ViewState) -> TaskStatus {
    if keymap.get(Action::stroke) {
        change_mode(ctx, Mode::stroke, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::pick_ball) {
        change_mode(ctx, Mode::pick_ball, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::call_shot) {
        change_mode(ctx, Mode::call_shot, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::ball_in_hand) {
        change_mode(ctx, Mode::ball_in_hand, ModeArgs::none(), ModeArgs::none());
    } else if keymap.get(Action::zoom) {
        with_cam(ctx, |ctx, cam| ok(cam.zoom_via_mouse(ctx)));
    } else if keymap.get(Action::move_) {
        with_cam(ctx, |ctx, cam| ok(cam.move_fixation_via_mouse(ctx)));
    } else if keymap.get(Action::hide_cue) {
        keymap.set(Action::hide_cue, false);
        keymap.set(Action::english, false);
        keymap.set(Action::elevation, false);
        keymap.set(Action::power, false);
        with_scene(ctx, |ctx, scene| {
            if scene.multisystem.active().is_ok() {
                ok(scene.cue().hide(ctx.world()));
            }
        });
    } else if keymap.get(Action::elevation) {
        view_elevate_cue(ctx, state);
    } else if keymap.get(Action::english) {
        view_apply_english(ctx, state);
    } else if keymap.get(Action::power) {
        view_apply_power(ctx);
    } else if keymap.get(Action::aim) {
        change_mode(
            ctx,
            Mode::aim,
            ModeArgs::none(),
            ModeArgs::new(AimEnter {
                load_prev_cam: true,
            }),
        );
    } else if keymap.get(Action::exec_shot) {
        keymap.set(Action::exec_shot, false);
        if ok(can_shoot()) {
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
            change_mode(
                ctx,
                Mode::shot,
                ModeArgs::none(),
                ModeArgs::new(ShotEnter {
                    build_animations: false,
                    loop_: false,
                }),
            );
            return TaskStatus::Done;
        }
    } else {
        with_cam(ctx, |ctx, cam| ok(cam.rotate_via_mouse(ctx, false, false)));
    }

    TaskStatus::Cont
}

/// `ViewMode.view_apply_power`.
fn view_apply_power(ctx: &mut Ctx) {
    with_scene(ctx, |ctx, scene| {
        ok(scene.cue().show(ctx.world()));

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

/// `ViewMode.view_elevate_cue`.
fn view_elevate_cue(ctx: &mut Ctx, state: &ViewState) {
    let min_theta = collision::min_theta(ctx);
    with_scene(ctx, |ctx, scene| {
        ok(scene.cue().show(ctx.world()));

        let cue = ok(scene.cue().get_node("cue_stick_focus"));
        let dy = ctx
            .global()
            .mouse
            .with_touch(|mouse| f64::from(mouse.get_dy()));

        let old_elevation = negated_roll(cue.get_r(ctx.world()));
        let step = elevate_step(old_elevation, dy, min_theta);
        state.set_magnet_theta(step.magnet_theta);

        cue.set_r(ctx.world(), (-step.new_elevation) as f32);

        set_cue_state(
            scene,
            CueState {
                theta: Some(step.new_elevation),
                ..Default::default()
            },
        );
        update_hud(ctx, scene);
    });
}

/// `ViewMode.view_apply_english`.
fn view_apply_english(ctx: &mut Ctx, state: &ViewState) {
    let min_theta = collision::min_theta(ctx);
    let magnet_theta = state.magnet_theta();
    with_scene(ctx, |ctx, scene| {
        ok(scene.cue().show(ctx.world()));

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
    fn view_keymap_has_the_hide_cue_and_move_actions() {
        assert_eq!(DEFAULT_KEYMAP.len(), 19);
        assert!(DEFAULT_KEYMAP.contains(&(Action::hide_cue, false)));
        assert!(DEFAULT_KEYMAP.contains(&(Action::move_, false)));
        assert_eq!(KEY_EVENTS.len(), 24);
    }
}
