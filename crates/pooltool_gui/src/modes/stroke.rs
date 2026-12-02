//! Port of pooltool/ani/modes/stroke.py
//!
//! Stroke mode. This file holds the default keymap, the key registrations, the
//! overlay texts and the arithmetic of `stroke_cue_stick`; the mode itself
//! (`StrokeMode`, `enter`, `exit`, `stroke_task`) needs the mode machinery (G12) and
//! the scene with the cue render (G11, G10).
//!
//! PREWORK(G13): needs G10, G11, G12: `StrokeMode` (`enter`: `mouse.mode(RELATIVE)`,
//! `mode_stroked_from = last_mode`, `cue.track_stroke()`, `cue.show()`;
//! `exit`; `stroke_task` with the `TextOverlay` "Shot must be called" message;
//! `stroke_cue_stick` reading `mouse.get_dt()` and `mouse.get_dy()` and writing
//! `cue_stick.setX`, `cue.append_stroke_data()`; `StrokeRecording::is_shot` from G10).

use pooltool::compat::python::float_div;
use pooltool::error::Result;

use crate::action::Action;
use crate::constants::{BACKSTROKE_FRACTION, MAX_STROKE_SPEED, STROKE_SENSITIVITY};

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
        // a huge forward jump moves the cue by at most max_speed * dt
        let dt = 1.0 / 45.0;
        let s = stroke_step(dt, 1000.0, 1.0, 1.47).unwrap();
        let max_step = MAX_STROKE_SPEED * dt;
        assert!((1.0 - s.new_x - max_step).abs() < 1e-12 || s.new_x == 0.0);
    }

    #[test]
    fn zero_dt_is_a_division_by_zero() {
        assert_eq!(
            stroke_step(0.0, 0.1, 0.0, 1.47).unwrap_err().python_name(),
            "ZeroDivisionError"
        );
    }
}
