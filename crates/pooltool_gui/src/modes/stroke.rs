//! Port of pooltool/ani/modes/stroke.py
//!
//! Stroke mode: [`StrokeMode`] with `enter`, `exit` and the task `stroke_task`, the
//! default keymap, the key registrations, the "Shot must be called" overlay and the
//! arithmetic of `stroke_cue_stick` ([`stroke_step`]).
//!
//! `stroke_task` ends in a `return` without a value after a change of mode (Panda
//! takes `None` for `task.done`), which is [`TaskStatus::Done`] here.

use std::any::Any;
use std::sync::{Arc, Mutex};

use bevy::prelude::Vec3;
use pooltool::compat::python::float_div;
use pooltool::error::Result;
use pooltool::objects::cue::datatypes::CueState;

use super::aim::{ok, with_cam, with_scene};
use super::datatypes::{
    BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task, change_mode, with_mgr,
};
use crate::action::Action;
use crate::constants::{BACKSTROKE_FRACTION, MAX_STROKE_SPEED, STROKE_SENSITIVITY};
use crate::mouse::MouseMode;
use crate::objects::datatypes::Render;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::tasks;
use crate::utils::gui::{TextOverlay, TextOverlayOptions};

/// `StrokeMode.default_keymap`, in the order of the Python dict.
pub const DEFAULT_KEYMAP: &[(Action, bool)] =
    &[(Action::fine_control, false), (Action::stroke, true)];

/// The `register_keymap_event(event, action, value)` calls of `StrokeMode.enter`.
pub const KEY_EVENTS: &[(&str, Action, bool)] = &[
    ("f", Action::fine_control, true),
    ("f-up", Action::fine_control, false),
    ("s", Action::stroke, true),
    ("s-up", Action::stroke, false),
];

/// Title of the `TextOverlay` that `stroke_task` shows while the shot constraints
/// forbid the shot (`call_shot_message`).
pub const CALL_SHOT_MESSAGE_TITLE: &str = "Shot must be called. Hold \"c\" to call your shot.";
/// `frame_color` of that overlay.
pub const CALL_SHOT_MESSAGE_FRAME_COLOR: [f64; 4] = [0.0, 0.0, 0.0, 0.3];
/// `title_pos` of that overlay.
pub const CALL_SHOT_MESSAGE_TITLE_POS: [f64; 3] = [0.0, 0.0, 0.6];
/// `text_fg` of that overlay.
pub const CALL_SHOT_MESSAGE_TEXT_FG: [f64; 4] = [1.0, 1.0, 1.0, 0.8];
/// `text_scale` of that overlay.
pub const CALL_SHOT_MESSAGE_TEXT_SCALE: f64 = 0.05;

/// The result of [`stroke_step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeStep {
    /// `cue_stick_node.setX(new_x)`.
    pub new_x: f64,
    /// `newX < 0`: the cue stick reached the ball; `stroke_cue_stick` then returns
    /// `self.scene.cue.stroke.is_shot()` (the caller asks the recording, G10), else
    /// `False`.
    pub reached_ball: bool,
}

/// `stroke_cue_stick`: the new cue position from the mouse.
///
/// * `dt`: `mouse.get_dt()`, `dy`: `mouse.get_dy()` (Python's `dx`),
/// * `stick_x`: `cue_stick.getX()`,
/// * `cue_length`: `multisystem.active.cue.specs.length`.
///
/// Errors: `ZeroDivisionError` for `dt == 0` (Python divides floats).
pub fn stroke_step(dt: f64, dy: f64, stick_x: f64, cue_length: f64) -> Result<StrokeStep> {
    let max_speed_mouse = MAX_STROKE_SPEED / STROKE_SENSITIVITY; // [px/s]
    let max_backstroke = cue_length * BACKSTROKE_FRACTION; // [m]

    let mut dx = dy;
    let speed_mouse = float_div(dx, dt)?;
    if speed_mouse > max_speed_mouse {
        dx *= max_speed_mouse / speed_mouse;
    }

    // `min(max_backstroke, x - dx * stroke_sensitivity)`
    let candidate = stick_x - dx * STROKE_SENSITIVITY;
    let mut new_x = if candidate < max_backstroke {
        candidate
    } else {
        max_backstroke
    };

    let reached_ball = new_x < 0.0;
    if reached_ball {
        new_x = 0.0;
    }
    Ok(StrokeStep {
        new_x,
        reached_ball,
    })
}

/// `StrokeMode`.
pub struct StrokeMode {
    base: ModeBase,
    /// `self.call_shot_message`: the overlay while the shot must be called (shared
    /// with the task).
    call_shot_message: Arc<Mutex<Option<TextOverlay>>>,
}

impl StrokeMode {
    /// `StrokeMode(scene)`: `call_shot_message = None`.
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::stroke, DEFAULT_KEYMAP).expect("non-empty keymap"),
            call_shot_message: Arc::new(Mutex::new(None)),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// Whether the "Shot must be called" overlay exists.
    pub fn has_call_shot_message(&self) -> bool {
        self.call_shot_message
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }
}

/// `self.call_shot_message.hide(); self.call_shot_message = None`.
fn clear_call_shot_message(ctx: &mut Ctx, message: &Mutex<Option<TextOverlay>>) {
    let taken = message.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(overlay) = taken {
        overlay.hide(ctx.world());
    }
}

impl BaseMode for StrokeMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::RELATIVE);
        with_mgr(ctx, |m| m.mode_stroked_from = m.last_mode);

        with_scene(ctx, |ctx, scene| {
            scene.system_mut().cue.track_stroke();
            ok(scene.cue().show(ctx.world()));
        });

        for (event, action, value) in KEY_EVENTS {
            self.base.register_keymap_event(ctx, event, *action, *value);
        }

        let keymap = self.base.keymap();
        let message = Arc::clone(&self.call_shot_message);
        tasks::add(ctx, "stroke_task", move |ctx, _task| {
            stroke_task(ctx, &keymap, &message)
        });
        add_shared_task(ctx, self.base.keymap());
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "stroke_task");
        tasks::remove(ctx, "shared_task");

        // Clean up shot call message if it exists
        clear_call_shot_message(ctx, &self.call_shot_message);

        with_cam(ctx, |ctx, cam| {
            ok(cam.store_state(ctx.world(), Mode::stroke.value(), true));
        });
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `StrokeMode.stroke_task`.
fn stroke_task(
    ctx: &mut Ctx,
    keymap: &KeymapHandle,
    message: &Mutex<Option<TextOverlay>>,
) -> TaskStatus {
    if keymap.get(Action::stroke) {
        if !ok(super::aim::can_shoot()) {
            // Shot constraints not satisfied - show message
            let exists = message.lock().unwrap_or_else(|p| p.into_inner()).is_some();
            if !exists {
                // Create message that appears when shot calling is required
                let overlay = TextOverlay::new(
                    ctx.world(),
                    TextOverlayOptions {
                        title: CALL_SHOT_MESSAGE_TITLE.to_string(),
                        frame_color: CALL_SHOT_MESSAGE_FRAME_COLOR.map(|x| x as f32),
                        title_pos: Vec3::new(
                            CALL_SHOT_MESSAGE_TITLE_POS[0] as f32,
                            CALL_SHOT_MESSAGE_TITLE_POS[1] as f32,
                            CALL_SHOT_MESSAGE_TITLE_POS[2] as f32,
                        ),
                        text_fg: CALL_SHOT_MESSAGE_TEXT_FG.map(|x| x as f32),
                        text_scale: CALL_SHOT_MESSAGE_TEXT_SCALE as f32,
                        ..Default::default()
                    },
                );
                overlay.show(ctx.world());
                *message.lock().unwrap_or_else(|p| p.into_inner()) = Some(overlay);
            }
            return TaskStatus::Cont;
        }
        // Hide message if constraints are now satisfied
        clear_call_shot_message(ctx, message);

        if stroke_cue_stick(ctx) {
            // The cue stick has contacted the cue ball
            with_scene(ctx, |ctx, scene| {
                super::aim::store_render_state(ctx, scene, false);
                let stroke = scene.cue().stroke.clone();
                scene.record_stroke(stroke);
                ok(ok(scene.multisystem.active_mut()).strike(CueState::default()));
            });
            change_mode(ctx, Mode::calculate, ModeArgs::none(), ModeArgs::none());
            return TaskStatus::Done;
        }
    } else {
        // Clean up when exiting stroke mode
        clear_call_shot_message(ctx, message);

        with_scene(ctx, |ctx, scene| {
            ok(scene.cue().get_node("cue_stick")).set_x(ctx.world(), 0.0);
            ok(scene.cue().hide(ctx.world()));
        });
        let last_mode = with_mgr(ctx, |m| m.last_mode).expect("KeyError: None");
        change_mode(ctx, last_mode, ModeArgs::none(), ModeArgs::none());
        return TaskStatus::Done;
    }

    TaskStatus::Cont
}

/// `StrokeMode.stroke_cue_stick`: moves the cue stick by the mouse and records the
/// stroke; true when the stick has struck the ball with a stroke that counts.
fn stroke_cue_stick(ctx: &mut Ctx) -> bool {
    with_scene(ctx, |ctx, scene| {
        let cue_length = ok(scene.multisystem.active()).cue.specs.length;

        let (dt, dy) = ctx
            .global()
            .mouse
            .with_touch(|mouse| (mouse.get_dt(), f64::from(mouse.get_dy())));

        let cue_stick_node = ok(scene.cue().get_node("cue_stick"));
        let stick_x = f64::from(cue_stick_node.get_x(ctx.world()));
        let step = ok(stroke_step(dt, dy, stick_x, cue_length));

        let collision = if step.reached_ball {
            scene.cue().stroke.is_shot()
        } else {
            false
        };

        cue_stick_node.set_x(ctx.world(), step.new_x as f32);
        ok(scene.system_mut().cue.append_stroke_data(ctx.world()));

        collision
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backstroke_is_limited_to_half_the_cue() {
        // pulling back a long way (negative dy moves the cue back, x grows)
        let s = stroke_step(1.0 / 45.0, -10.0, 0.0, 1.47).unwrap();
        assert!(s.new_x > 0.0);
        let mut x = 0.0;
        for _ in 0..500 {
            x = stroke_step(1.0 / 45.0, -0.05, x, 1.47).unwrap().new_x;
        }
        assert_eq!(x, 1.47 * BACKSTROKE_FRACTION);
    }

    #[test]
    fn the_forward_stroke_stops_at_the_ball() {
        let s = stroke_step(1.0 / 45.0, 0.001, 0.0, 1.47).unwrap();
        assert_eq!(s.new_x, 0.0);
        assert!(s.reached_ball);
        let s = stroke_step(1.0 / 45.0, 0.001, 0.5, 1.47).unwrap();
        assert!(!s.reached_ball);
        assert!(s.new_x < 0.5);
    }

    #[test]
    fn the_mouse_speed_is_capped_at_the_maximum_stroke_speed() {
        // a huge forward jump moves the cue by at most max_speed * dt (the stick starts
        // inside the backstroke limit of half the cue, so that limit does not interfere)
        let dt = 1.0 / 450.0;
        let s = stroke_step(dt, 1000.0, 0.7, 1.47).unwrap();
        let max_step = MAX_STROKE_SPEED * dt;
        assert!(!s.reached_ball);
        assert!((0.7 - s.new_x - max_step).abs() < 1e-12, "{}", s.new_x);
        // a backward jump of the pointer is not capped, only limited by the backstroke
        let s = stroke_step(dt, -1000.0, 0.7, 1.47).unwrap();
        assert_eq!(s.new_x, 1.47 * BACKSTROKE_FRACTION);
    }

    #[test]
    fn zero_dt_is_a_division_by_zero() {
        assert_eq!(
            stroke_step(0.0, 0.1, 0.0, 1.47).unwrap_err().python_name(),
            "ZeroDivisionError"
        );
    }
}
