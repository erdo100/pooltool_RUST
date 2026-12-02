//! Port of pooltool/physics/evolve/__init__.py
//!
//! Work package C04 (see `port/packages.md`).
//!
//! Evolve ball motion.
//!
//! FIXME (upstream) My vision for this package is to be somewhat like
//! `pooltool/physics/resolve/` but specifically for the evolution of rolling,
//! sliding, and spinning ball motion states, i.e. the equations of motion presented
//! in <https://ekiefl.github.io/2020/04/24/pooltool-theory/#3-ball-with-arbitrary-spin>
//!
//! The code should be configurable and passed to `SimulationEngine` in
//! `evolution/engine.py`, just like the `Resolver` class in
//! `physics/resolve/resolver.py`.
//!
//! Operation order and exceptions follow the numba-compiled Python (CONTRACT.md
//! 5.1, 5.3):
//!
//! * `t**2` is `t * t` (integer literal exponent inside a jitted function).
//! * A scalar division by zero (`5 / 2 / R`, `alpha` below) raises
//!   `ZeroDivisionError`, hence the `Result`s; array divisions (`v / R`) give
//!   inf/NaN silently.
//! * The numba functions mutate their `rvw` argument in places
//!   (`_evolve_perpendicular_spin_state`, and through it `_evolve_roll_state`); the
//!   arrays here are `Copy` values, so the caller's array is never touched and the
//!   returned array is the result. Upstream's `evolve_ball_motion` copies on entry
//!   for the same reason.

use std::f64::consts::PI;

use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::physics::utils::{
    get_roll_time, get_slide_time, get_spin_time, rel_velocity, scalar_div,
};
use crate::ptmath::utils::{
    X_AXIS, angle, coordinate_rotation, coordinate_rotation_matrix, cross, unit_vector,
};

type Rvw = [[f64; 3]; 3];

fn transpose(m: &Rvw) -> Rvw {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

/// Evolve a ball's kinematic state forward in time.
///
/// Contract: This function always returns a new array. The input rvw is never
/// modified, and the returned array has no aliasing with the input. The caller
/// owns the returned array.
///
/// A sliding ball that is evolved past its transition time passes through rolling
/// and spinning within the same call (`>=` against the transition times, so a ball
/// evolved to exactly the transition time gets the next state label). An unknown
/// `state` raises `ValueError`.
pub fn evolve_ball_motion(
    state: MotionState,
    rvw: &Rvw,
    R: f64,
    m: f64,
    u_s: f64,
    u_sp: f64,
    u_r: f64,
    g: f64,
    t: f64,
) -> Result<(Rvw, MotionState)> {
    let mut rvw = *rvw;
    let mut state = state;
    let mut t = t;

    if state == constants::STATIONARY
        || state == constants::POCKETED
        || state == constants::OFF_TABLE
    {
        return Ok((rvw, state));
    }

    if state == constants::AIRBORNE {
        return Ok((_evolve_airborne_state(&rvw, g, t), constants::AIRBORNE));
    }

    if state == constants::SLIDING {
        let dtau_E_slide = get_slide_time(&rvw, R, u_s, g)?;

        if t >= dtau_E_slide {
            rvw = _evolve_slide_state(&rvw, R, m, u_s, u_sp, g, dtau_E_slide)?;
            state = constants::ROLLING;
            t -= dtau_E_slide;
        } else {
            return Ok((
                _evolve_slide_state(&rvw, R, m, u_s, u_sp, g, t)?,
                constants::SLIDING,
            ));
        }
    }

    if state == constants::ROLLING {
        let dtau_E_roll = get_roll_time(&rvw, u_r, g)?;

        if t >= dtau_E_roll {
            rvw = _evolve_roll_state(&rvw, R, u_r, u_sp, g, dtau_E_roll)?;
            state = constants::SPINNING;
            t -= dtau_E_roll;
        } else {
            return Ok((
                _evolve_roll_state(&rvw, R, u_r, u_sp, g, t)?,
                constants::ROLLING,
            ));
        }
    }

    if state == constants::SPINNING {
        let dtau_E_spin = get_spin_time(&rvw, R, u_sp, g)?;

        if t >= dtau_E_spin {
            return Ok((
                _evolve_perpendicular_spin_state(&rvw, R, u_sp, g, dtau_E_spin)?,
                constants::STATIONARY,
            ));
        } else {
            return Ok((
                _evolve_perpendicular_spin_state(&rvw, R, u_sp, g, t)?,
                constants::SPINNING,
            ));
        }
    }

    // `raise ValueError` (no message)
    Err(Error::Value(String::new()))
}

/// Sliding evolution over `t` seconds. `m` is unused upstream as well.
///
/// Works in the ball frame (x along the initial velocity, rotated by `-phi`) and
/// rotates the result back. `ZeroDivisionError` for `R == 0` (`5 / 2 / R`).
pub fn _evolve_slide_state(
    rvw: &Rvw,
    R: f64,
    _m: f64,
    u_s: f64,
    u_sp: f64,
    g: f64,
    t: f64,
) -> Result<Rvw> {
    if t == 0.0 {
        return Ok(*rvw);
    }

    // Angle of initial velocity in table frame
    let phi = angle(&rvw[1], &X_AXIS);

    let rvw_B0 = transpose(&coordinate_rotation_matrix(&transpose(rvw), -phi));

    // Relative velocity unit vector in ball frame
    let u_0 = coordinate_rotation(&unit_vector(&rel_velocity(rvw, R), false), -phi);

    // Calculate quantities according to the ball frame. NOTE w_B in this code block
    // is only accurate of the x and y evolution of angular velocity. z evolution of
    // angular velocity is done in the next block

    let tt = t * t;
    let mut rvw_B: Rvw = [[0.0; 3]; 3];
    rvw_B[0][0] = rvw_B0[1][0] * t - 0.5 * u_s * g * tt * u_0[0];
    rvw_B[0][1] = -0.5 * u_s * g * tt * u_0[1];
    rvw_B[0][2] = 0.0;
    // u_s * g * t * u_0: the scalar product first, then the array
    let c_v = u_s * g * t;
    for i in 0..3 {
        rvw_B[1][i] = rvw_B0[1][i] - c_v * u_0[i];
    }
    let cross_u0_z = cross(&u_0, &[0.0, 0.0, 1.0]);
    // 5 / 2 / R * u_s * g * t * cross(...): the scalar chain first, then the array
    let c_w = scalar_div(5.0 / 2.0, R)? * u_s * g * t;
    for i in 0..3 {
        rvw_B[2][i] = rvw_B0[2][i] - c_w * cross_u0_z[i];
    }

    // This transformation governs the z evolution of angular velocity
    rvw_B[2][2] = rvw_B0[2][2];
    let rvw_B = _evolve_perpendicular_spin_state(&rvw_B, R, u_sp, g, t)?;

    // Rotate to table reference
    let mut rvw_T = transpose(&coordinate_rotation_matrix(&transpose(&rvw_B), phi));
    for i in 0..3 {
        rvw_T[0][i] += rvw[0][i]; // Add initial ball position
    }

    Ok(rvw_T)
}

/// Rolling evolution over `t` seconds: constant deceleration along the velocity,
/// angular velocity from the rolling condition, vertical spin decays independently.
pub fn _evolve_roll_state(rvw: &Rvw, R: f64, u_r: f64, u_sp: f64, g: f64, t: f64) -> Result<Rvw> {
    if t == 0.0 {
        return Ok(*rvw);
    }

    let [r_0, v_0, _w_0] = *rvw;

    let v_0_hat = unit_vector(&v_0, false);

    // r_0 + v_0 * t - 0.5 * u_r * g * t**2 * v_0_hat
    let c_r = 0.5 * u_r * g * (t * t);
    let r: [f64; 3] = std::array::from_fn(|i| r_0[i] + v_0[i] * t - c_r * v_0_hat[i]);
    // v_0 - u_r * g * t * v_0_hat
    let c_v = u_r * g * t;
    let v: [f64; 3] = std::array::from_fn(|i| v_0[i] - c_v * v_0_hat[i]);
    // array / scalar: numpy semantics, R == 0 gives inf or NaN
    let mut w = coordinate_rotation(&v.map(|x| x / R), PI / 2.0);

    // Independently evolve the z spin
    let temp = _evolve_perpendicular_spin_state(rvw, R, u_sp, g, t)?;

    w[2] = temp[2][2];

    Ok([r, v, w])
}

/// Decay of the vertical spin `wz` over `t` seconds: linear towards zero at the rate
/// `5 u_sp g / (2 R)`, never past zero.
///
/// `ZeroDivisionError` when `2 R == 0` or when the rate is zero (`u_sp == 0` or
/// `g == 0`) and the spin is above `EPS`.
pub fn _evolve_perpendicular_spin_component(
    wz: f64,
    R: f64,
    u_sp: f64,
    g: f64,
    t: f64,
) -> Result<f64> {
    if t == 0.0 {
        return Ok(wz);
    }

    if wz.abs() < constants::EPS {
        return Ok(wz);
    }

    let alpha = scalar_div(5.0 * u_sp * g, 2.0 * R)?;

    // You can't decay past 0 angular velocity: `min(t, ...)`, where the second
    // argument wins only if it is strictly smaller (numba's `binary_minmax`).
    let limit = scalar_div(wz.abs(), alpha)?;
    let t = if limit < t { limit } else { t };

    // Always decay towards 0, whether spin is +ve or -ve
    let sign = if wz > 0.0 { 1.0 } else { -1.0 };

    let wz_final = wz - sign * alpha * t;
    Ok(wz_final)
}

/// [`_evolve_perpendicular_spin_component`] applied to `rvw[2, 2]`.
///
/// Upstream mutates its argument in place and returns it; here the argument is
/// copied and the result returned.
pub fn _evolve_perpendicular_spin_state(
    rvw: &Rvw,
    R: f64,
    u_sp: f64,
    g: f64,
    t: f64,
) -> Result<Rvw> {
    let mut rvw = *rvw;
    rvw[2][2] = _evolve_perpendicular_spin_component(rvw[2][2], R, u_sp, g, t)?;
    Ok(rvw)
}

/// Parabolic evolution under gravity. Angular velocity is conserved.
pub fn _evolve_airborne_state(rvw: &Rvw, g: f64, t: f64) -> Rvw {
    if t == 0.0 {
        return *rvw;
    }

    let [r_0, v_0, w_0] = *rvw;

    let g_vec = [0.0, 0.0, g];

    // r_0 + v_0 * t - 0.5 * g_vec * t**2
    let tt = t * t;
    let r: [f64; 3] = std::array::from_fn(|i| r_0[i] + v_0[i] * t - 0.5 * g_vec[i] * tt);
    let v: [f64; 3] = std::array::from_fn(|i| v_0[i] - g_vec[i] * t);

    [r, v, w_0]
}
