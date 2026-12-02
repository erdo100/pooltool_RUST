//! Port of pooltool/ani/modes/aim.py
//!
//! Aim mode. This file holds the part of `AimMode` that needs neither the mode
//! machinery (G12: `BaseMode`, `ModeManager`) nor the scene (G11: `SceneController`,
//! the cue render): the default keymap, the key registrations, and the arithmetic
//! of `rotate`, `cue_avoidance`, `fix_cue_stick_to_camera`, `aim_apply_power`,
//! `aim_elevate_cue` and `apply_english` as pure functions over plain numbers.
//! The mode itself (`AimMode`, `enter`, `exit`, `aim_task`) wires them to the
//! nodes once G11 and G12 are merged.
//!
//! PREWORK(G13): needs G11, G12: `AimMode` (struct with `magnet_theta` and
//! `magnet_threshold`, `enter`, `exit`, `aim_task`, `rotate`, `cue_avoidance`,
//! `fix_cue_stick_to_camera`, `aim_apply_power`, `aim_elevate_cue`,
//! `apply_english`, `_update_hud`) against `BaseMode`/`ModeManager` and
//! `SceneController`. The pure functions below are what each of those methods
//! computes; `view.rs` shares the three input steps (Python repeats the code line
//! for line).

use pooltool::compat::python::{float_div, float_mod};
use pooltool::error::Result;
use pooltool::physics::utils::tip_contact_offset;
use pooltool::ptmath::utils::norm2d;

use crate::action::Action;
use crate::constants::{
    ELEVATE_SENSITIVITY, ENGLISH_SENSITIVITY, MAX_ELEVATE, MAX_ENGLISH, MAX_STROKE_SPEED,
    MIN_CAMERA, MIN_STROKE_SPEED, POWER_SENSITIVITY,
};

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
        assert!((s.new_y / s.new_z + 1.0).abs() < 1e-12);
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
