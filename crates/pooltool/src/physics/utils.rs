//! Port of pooltool/physics/utils.py
//!
//! Work package C04 (see `port/packages.md`).
//!
//! Vectors are `[f64; 3]` and the ball state `rvw` is `[[f64; 3]; 3]` (rows `r`,
//! `v`, `w`). Operation order follows the numba-compiled Python (CONTRACT.md 5.1):
//!
//! * `x**2` inside a jitted function is `x * x`; in the plain Python function
//!   [`get_ball_energy`] it is `pow(x, 2.0)` (`powf`).
//! * a scalar `/` by zero raises `ZeroDivisionError` in numba (and in Python), so
//!   the functions with such a division return a `Result`; an array divided by a
//!   scalar follows numpy and gives inf or NaN silently.
//! * `np.sum` inside a jitted function starts its accumulator at `+0.0` (numba's
//!   `array_sum`), unlike numpy's pairwise sum; see [`tangent_surface_velocity_vw`].

use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::ptmath::compat::numba;
use crate::ptmath::roots::quadratic;
use crate::ptmath::utils::{coordinate_rotation, cross, norm2d, norm3d, unit_vector};

/// The `ZeroDivisionError` numba raises for a scalar division by zero.
pub(crate) fn zero_division() -> Error {
    Error::ZeroDivision("division by zero".into())
}

/// Scalar `a / b` with numba's (and Python's) semantics: `b == 0` raises.
pub(crate) fn scalar_div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        return Err(zero_division());
    }
    Ok(a / b)
}

/// Velocity of a point on the ball's surface.
///
/// `d` is a unit direction from the ball's center, and the point in question is
/// where that direction meets the surface. Its velocity is the ball's translational
/// velocity plus the rigid-body rotation term:
///
/// ```text
/// v + w x (R d)
/// ```
///
/// This includes any component along `d`, i.e. motion of the point into or away
/// from whatever it is touching. For the sliding component alone, see
/// [`tangent_surface_velocity_vw`].
///
/// Args:
/// - `v`: Translational velocity of the ball's center.
/// - `w`: Angular velocity of the ball.
/// - `d`: Unit vector from the ball's center to the surface point.
/// - `R`: Ball radius.
pub fn surface_velocity_vw(v: &[f64; 3], w: &[f64; 3], d: &[f64; 3], R: f64) -> [f64; 3] {
    let rd = d.map(|x| R * x);
    let c = cross(w, &rd);
    std::array::from_fn(|i| v[i] + c[i])
}

/// Velocity of a point on the ball's surface, from the ball's kinematic state.
///
/// Unpacks `v` and `w` from `rvw` and delegates to [`surface_velocity_vw`].
pub fn surface_velocity(rvw: &[[f64; 3]; 3], d: &[f64; 3], R: f64) -> [f64; 3] {
    let [_, v, w] = rvw;
    surface_velocity_vw(v, w, d, R)
}

/// Velocity of a point on the ball's surface, projected onto the tangent plane.
///
/// Same as [`surface_velocity_vw`] but with the component of `v` along `d`
/// removed first:
///
/// ```text
/// (v - (v . d) d) + w x (R d)
/// ```
///
/// The rotation term is already perpendicular to `d`, so the result lies entirely
/// in the plane tangent to the surface at the point. This is the velocity with
/// which the surface point slides across a contacting body, with the approach or
/// separation speed along `d` discarded. It is the quantity that contact friction
/// acts on.
pub fn tangent_surface_velocity_vw(v: &[f64; 3], w: &[f64; 3], d: &[f64; 3], R: f64) -> [f64; 3] {
    // `np.sum(v * d)` in numba: the accumulator starts at +0.0 (`array_sum` in
    // numba/np/arraymath.py), so a sum of negative zeros is +0.0.
    let products: [f64; 3] = std::array::from_fn(|i| v[i] * d[i]);
    let mut s = 0.0;
    for p in products {
        s += p;
    }
    let v_t: [f64; 3] = std::array::from_fn(|i| v[i] - s * d[i]);
    let rd = d.map(|x| R * x);
    let c = cross(w, &rd);
    std::array::from_fn(|i| v_t[i] + c[i])
}

/// Tangential velocity of a surface point, from the ball's kinematic state.
///
/// Unpacks `v` and `w` from `rvw` and delegates to [`tangent_surface_velocity_vw`].
pub fn tangent_surface_velocity(rvw: &[[f64; 3]; 3], d: &[f64; 3], R: f64) -> [f64; 3] {
    let [_, v, w] = rvw;
    tangent_surface_velocity_vw(v, w, d, R)
}

/// Compute velocity of ball's point of contact with the cloth relative to the cloth
///
/// This vector is non-zero whenever the ball is sliding.
///
/// Note:
/// - This is just the [`surface_velocity`] called with `d=[0,0,-1]`.
pub fn rel_velocity(rvw: &[[f64; 3]; 3], R: f64) -> [f64; 3] {
    surface_velocity(rvw, &[0.0, 0.0, -1.0], R)
}

/// Unit vector of the relative velocity, rotated by `-phi` into the ball frame.
///
/// `[1, 0, 0]` for a rolling ball and for a ball whose contact point does not
/// move.
pub fn get_u_vec(rvw: &[[f64; 3]; 3], R: f64, phi: f64, s: MotionState) -> [f64; 3] {
    if s == constants::ROLLING {
        return [1.0, 0.0, 0.0];
    }

    let rel_vel = rel_velocity(rvw, R);
    if rel_vel.iter().all(|&x| x == 0.0) {
        return [1.0, 0.0, 0.0];
    }

    coordinate_rotation(&unit_vector(&rel_vel, false), -phi)
}

/// True when the ball's center is at the table-plane height (z == R).
pub fn on_table(rvw: &[[f64; 3]; 3], R: f64) -> bool {
    rvw[0][2] == R
}

/// Classify a ball's motion state from its kinematics after a collision.
///
/// Collision resolvers produce a new kinematic state and need a motion state label to
/// accompany it. This assigns one from the kinematics alone: a ball below the table
/// plane is pocketed; a ball above it, or with any vertical velocity, is airborne; a
/// ball on the plane is sliding if its contact point moves relative to the cloth,
/// rolling if it translates without slipping, spinning if it only rotates about the
/// vertical, and stationary otherwise. Speeds at or below `EPS` count as zero.
///
/// For a ball on the table the answer is nearly always sliding, since an impulse
/// changes its velocity without matching its rotation. The other labels arise only
/// when the collision leaves the ball with no motion at all, e.g. an ideal stop shot.
///
/// This is not the transition machinery. Collision-less changes of motion state as a
/// ball decelerates are detected and resolved by `physics::resolve::transition`.
pub fn final_ball_motion_state(rvw: &[[f64; 3]; 3], R: f64) -> MotionState {
    if rvw[0][2] < 0.0 {
        return constants::POCKETED;
    }

    if rvw[1][2] != 0.0 || !on_table(rvw, R) {
        return constants::AIRBORNE;
    }

    if norm3d(&rel_velocity(rvw, R)) > constants::EPS {
        return constants::SLIDING;
    }

    if norm2d(&rvw[1]) > constants::EPS {
        return constants::ROLLING;
    }

    if rvw[2][2].abs() > constants::EPS {
        return constants::SPINNING;
    }

    constants::STATIONARY
}

/// Time until an airborne ball's bottom touches the table plane (z = R).
///
/// Solves `-0.5 * g * t**2 + v_z * t + (z - R) = 0` and returns the later root
/// (the descending-leg intersection). Returns `inf` when gravity is zero.
///
/// Quirk Q-Y6: with complex roots (the ball never reaches the plane) the larger
/// *real part* is returned, not an error.
pub fn get_airborne_time(rvw: &[[f64; 3]; 3], R: f64, g: f64) -> f64 {
    if g == 0.0 {
        return f64::INFINITY;
    }

    let [t1, t2] = quadratic::solve(-0.5 * g, rvw[1][2], rvw[0][2] - R);
    numba::max(t1.re, t2.re)
}

/// Time until a sliding ball starts rolling: `2 |u| / (7 u_s g)`, `u` being the
/// contact point's velocity relative to the cloth.
///
/// `inf` when `u_s == 0`; `ZeroDivisionError` when `7 * u_s * g` is zero (`g == 0`).
pub fn get_slide_time(rvw: &[[f64; 3]; 3], R: f64, u_s: f64, g: f64) -> Result<f64> {
    if u_s == 0.0 {
        return Ok(f64::INFINITY);
    }

    scalar_div(2.0 * norm3d(&rel_velocity(rvw, R)), 7.0 * u_s * g)
}

/// Time until a rolling ball stops: `|v| / (u_r g)`.
///
/// `inf` when `u_r == 0`; `ZeroDivisionError` when `g == 0`.
pub fn get_roll_time(rvw: &[[f64; 3]; 3], u_r: f64, g: f64) -> Result<f64> {
    if u_r == 0.0 {
        return Ok(f64::INFINITY);
    }

    let [_, v, _] = rvw;
    scalar_div(norm3d(v), u_r * g)
}

/// Time until a spinning ball's vertical spin has decayed: `|w_z| 2/5 R / u_sp / g`.
///
/// `inf` when `u_sp == 0`; `ZeroDivisionError` when `g == 0`.
pub fn get_spin_time(rvw: &[[f64; 3]; 3], R: f64, u_sp: f64, g: f64) -> Result<f64> {
    if u_sp == 0.0 {
        return Ok(f64::INFINITY);
    }

    let [_, _, w] = rvw;
    // np.abs(w[2]) * 2 / 5 * R / u_sp / g, evaluated left to right
    let x = w[2].abs() * 2.0 / 5.0 * R;
    scalar_div(scalar_div(x, u_sp)?, g)
}

/// Get the energy of a ball.
///
/// Sum of linear kinetic, rotational kinetic, and gravitational potential energy.
/// Potential energy is defined relative to a ball at rest on the table (`z = R`),
/// so a ball sitting on the table contributes zero energy.
///
/// Not jitted upstream: the squares are Python's `float ** 2`, i.e. `pow(x, 2.0)`.
pub fn get_ball_energy(rvw: &[[f64; 3]; 3], R: f64, m: f64, g: f64) -> f64 {
    let LKE = m * norm3d(&rvw[1]).powf(2.0) / 2.0;
    let RKE = (2.0 / 5.0 * m * R.powf(2.0)) * norm3d(&rvw[2]).powf(2.0) / 2.0;
    let PE = m * g * (rvw[0][2] - R);

    LKE + RKE + PE
}

/// Calculate the ball contact point offset from the cue tip center offset.
///
/// This function converts the offset of the cue tip's center (relative to the ball's
/// center, and normalized by the ball's radius) into the offset of the contact point
/// on the ball's surface.
///
/// The conversion is based on the geometry of two circles in contact. Since the
/// distance from the ball's center to the cue tip's center is
/// `(ball_radius + tip_radius)` while the ball's surface is at a distance
/// `ball_radius`, the contact point lies along the same line scaled by the factor
///
/// ```text
/// 1 / (1 + tip_radius/ball_radius).
/// ```
///
/// In other words, if `(a, b)` represent the cue tip center offset, then the ball is
/// struck at `(a, b) / (1 + tip_radius/ball_radius)`.
///
/// Returns `ZeroDivisionError` when `ball_radius == 0` (a scalar division).
pub fn tip_contact_offset(
    cue_center_offset: &[f64; 2],
    tip_radius: f64,
    ball_radius: f64,
) -> Result<[f64; 2]> {
    let divisor = 1.0 + scalar_div(tip_radius, ball_radius)?;
    // array / scalar: numpy semantics, no error for a zero divisor
    Ok(cue_center_offset.map(|x| x / divisor))
}

/// Calculate the cue tip center offset from a given contact point offset on the ball.
///
/// This function performs the inverse transformation of [`tip_contact_offset`]. Given
/// a 2D contact point offset on the ball's surface (normalized by the ball's radius),
/// it computes the corresponding cue tip center offset. Since the cue tip's center is
/// located an extra `tip_radius` beyond the ball's surface, the transformation scales
/// the contact offset by `1 + tip_radius/ball_radius`.
///
/// Returns `ZeroDivisionError` when `ball_radius == 0` (a scalar division).
pub fn tip_center_offset(
    tip_center_offset: &[f64; 2],
    tip_radius: f64,
    ball_radius: f64,
) -> Result<[f64; 2]> {
    let factor = 1.0 + scalar_div(tip_radius, ball_radius)?;
    Ok(tip_center_offset.map(|x| x * factor))
}
