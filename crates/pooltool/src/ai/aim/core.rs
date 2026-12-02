//! Port of pooltool/ai/aim/core.py
//!
//! Work package C10 (see `port/packages.md`).
//!
//! Aiming: the cueing angle `phi` (degrees, `[0, 360)`) that points the cue ball
//! at a position or at an object ball with a given cut.
//!
//! Upstream's overloads become separate functions (CONTRACT 2.6):
//! `at_pos(system, pos)` is [`at_pos_system`] (the original name [`at_pos`] is
//! the system form), `at_pos(cue_ball, pos)` is [`at_pos_ball`]; `at_ball(system,
//! ball_id, cut=..)` is [`at_ball_system`] (original name [`at_ball`]) and
//! `at_ball(cue_ball, object_ball, cut=..)` is [`at_ball_balls`]. The keyword
//! resolver of upstream's `at_ball(*args, **kwargs)` (which classifies arguments
//! by their Python type) has no counterpart: the types decide at compile time.
//! Only its run-time validation that Rust cannot express survives, see
//! [`at_ball_system`].

use std::f64::consts::PI;

use crate::compat::python::{float_div, float_mod};
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::ptmath;
use crate::ptmath::utils::{
    SOLVE_TRANSCENDENTAL_MAX_ITER, SOLVE_TRANSCENDENTAL_TOL, X_AXIS, solve_transcendental,
};
use crate::system::datatypes::System;

/// `KeyError` of `system.balls[key]`.
fn ball_of<'a>(system: &'a System, key: &str) -> Result<&'a Ball> {
    system
        .balls
        .get(key)
        .ok_or_else(|| Error::Key(format!("'{key}'")))
}

/// Return phi required to aim at specific 3D position
///
/// The `System` form of upstream's `at_pos` (aims the cue ball,
/// `system.balls[system.cue.cue_ball_id]`). `KeyError` when the cue ball id is
/// not a ball of the system.
pub fn at_pos(system: &System, pos: &[f64; 3]) -> Result<f64> {
    at_pos_system(system, pos)
}

/// `at_pos(system, pos)`: see [`at_pos`].
pub fn at_pos_system(system: &System, pos: &[f64; 3]) -> Result<f64> {
    Ok(_at_pos(ball_of(system, &system.cue.cue_ball_id)?, pos))
}

/// `at_pos(cue_ball, pos)`: phi in degrees to aim `cue_ball` at `pos`.
pub fn at_pos_ball(cue_ball: &Ball, pos: &[f64; 3]) -> f64 {
    _at_pos(cue_ball, pos)
}

/// Quirk Q-A3: a position identical to the cue ball's gives NaN (division by the
/// zero norm, no error); Q-A4: only the xy direction matters.
pub(crate) fn _at_pos(cue_ball: &Ball, pos: &[f64; 3]) -> f64 {
    let rvw0 = cue_ball.state.rvw[0];
    let diff: [f64; 3] = std::array::from_fn(|i| pos[i] - rvw0[i]);
    let vector = ptmath::unit_vector(&diff, false);
    let direction = ptmath::angle(&vector, &X_AXIS);

    // `direction * 180 / np.pi`: multiply, then divide
    direction * 180.0 / PI
}

/// Returns phi to hit ball with specified cut angle (assumes straight line shot)
///
/// The `System` form of upstream's `at_ball` (the original name), i.e.
/// [`at_ball_system`]; `cut` defaults to `0.0` upstream.
pub fn at_ball(system: &System, ball_id: &str, cut: f64) -> Result<f64> {
    at_ball_system(system, ball_id, cut)
}

/// `at_ball(system, ball_id, cut=cut)`: phi to hit `system.balls[ball_id]` with
/// the cue ball `system.balls[system.cue.cue_ball_id]`.
///
/// Quirk Q-A2: upstream tests `if system and ball_id`, so an empty `ball_id` is
/// not "given" and the call ends in the generic `TypeError`. `KeyError` for an
/// unknown id (the cue ball is looked up first).
pub fn at_ball_system(system: &System, ball_id: &str, cut: f64) -> Result<f64> {
    if ball_id.is_empty() {
        return Err(Error::Type(
            "Invalid arguments: must provide 'cue_ball' and 'object_ball', or 'system' and 'ball_id'"
                .to_owned(),
        ));
    }
    let cue_ball = ball_of(system, &system.cue.cue_ball_id)?;
    let object_ball = ball_of(system, ball_id)?;
    _at_ball(cue_ball, object_ball, cut)
}

/// `at_ball(cue_ball, object_ball, cut=cut)`.
pub fn at_ball_balls(cue_ball: &Ball, object_ball: &Ball, cut: f64) -> Result<f64> {
    _at_ball(cue_ball, object_ball, cut)
}

/// Errors: `AssertionError` ("Cut must be less than 89 and more than -89") for
/// `|cut| > 89` (a NaN cut fails the chained comparison too); `ValueError` from
/// the bisection when the bracket has no sign change; `ZeroDivisionError` for a
/// zero radius with coincident balls.
pub(crate) fn _at_ball(cue_ball: &Ball, object_ball: &Ball, cut: f64) -> Result<f64> {
    let phi = at_pos_ball(cue_ball, &object_ball.state.rvw[0]);

    if cut == 0.0 {
        return Ok(phi);
    }

    // `assert -89.0 <= cut <= 89.0, msg`
    if !(-89.0..=89.0).contains(&cut) {
        return Err(Error::Assertion(
            "Cut must be less than 89 and more than -89".to_owned(),
        ));
    }

    let left = cut < 0.0;
    // `np.abs(cut) * np.pi / 180`
    let cut = cut.abs() * PI / 180.0;
    let R = object_ball.params.R;
    let diff: [f64; 3] =
        std::array::from_fn(|i| object_ball.state.rvw[0][i] - cue_ball.state.rvw[0][i]);
    let mut d = ptmath::norm3d(&diff);

    // If for some reason d < 2R, set d = 2R (Python `max(d, 2 * R)`: the first
    // maximal argument, so a NaN `d` stays)
    if 2.0 * R > d {
        d = 2.0 * R;
    }

    let lower_bound = 0.0;
    let upper_bound = PI / 2.0 - float_div(2.0 * R, d)?.acos();

    let dphi = solve_transcendental(
        |dphi| _transcendental(dphi, cut, R, d),
        lower_bound,
        upper_bound,
        SOLVE_TRANSCENDENTAL_TOL,
        SOLVE_TRANSCENDENTAL_MAX_ITER,
    )?;

    // Q-A5: a negative cut ("left") adds dphi, a positive one subtracts it
    // `(phi + 180 / np.pi * (dphi if left else -dphi)) % 360`
    float_mod(phi + 180.0 / PI * (if left { dphi } else { -dphi }), 360.0)
}

/// `_transcendental(dphi, cut, R, d)`: `arctan(a / b) - dphi` (a numpy division,
/// so a zero `b` gives inf or NaN, not an error).
pub(crate) fn _transcendental(dphi: f64, cut: f64, R: f64, d: f64) -> f64 {
    let a = 2.0 * R * (cut - dphi).sin();
    let b = d - 2.0 * R * (cut - dphi).cos();
    (a / b).atan() - dphi
}
