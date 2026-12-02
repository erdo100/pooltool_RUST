//! Port of pooltool/evolution/event_based/detect/ball_pocket.py
//!
//! Work package C20 (see `port/packages.md`).
//!
//! Detection of ball-pocket collisions. [`ball_pocket_collision_time`] and
//! [`ball_pocket_collision_time_if_airborne`] are `@jit(nopython=True)`
//! upstream: `x ** 2` is `x * x`, `max` of floats follows numba's
//! `binary_minmax` (the later argument wins only on a strict comparison).
//! [`get_next_ball_pocket_event`] is plain Python (`min(cache, key=...)` is
//! [`min_key`]).

use crate::constants::{self, MotionState};
use crate::error::Result;
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::{ball_pocket_collision, null_event};
use crate::evolution::event_based::cache::CollisionCache;
use crate::evolution::event_based::detect::ball_cushion::{ball_of, min_key};
use crate::physics::utils::{get_airborne_time, get_u_vec};
use crate::ptmath;
use crate::ptmath::compat::numba;
use crate::ptmath::roots::{
    ABS_OR_REL_CUTOFF, ATOL, RTOL, get_real_positive_smallest_root, quadratic, quartic,
};
use crate::ptmath::utils::X_AXIS;
use crate::system::datatypes::System;

/// Get the time until collision between a ball and a pocket.
///
/// Contains branching logic depending on whether the ball is airborne.
///
/// Errors: `ValueError` when the quartic's leading coefficient is zero
/// (`mu == 0`).
pub fn ball_pocket_collision_time(
    rvw: &[[f64; 3]; 3],
    s: MotionState,
    a: f64,
    b: f64,
    r: f64,
    mu: f64,
    _m: f64,
    g: f64,
    R: f64,
) -> Result<f64> {
    if s == constants::SPINNING
        || s == constants::POCKETED
        || s == constants::STATIONARY
        || s == constants::OFF_TABLE
    {
        return Ok(f64::INFINITY);
    }

    if s == constants::AIRBORNE {
        // Special treatment if ball is airborne
        return Ok(ball_pocket_collision_time_if_airborne(rvw, a, b, r, g, R));
    }

    let phi = ptmath::angle(&rvw[1], &X_AXIS);
    let v = ptmath::norm3d(&rvw[1]);

    let u = get_u_vec(rvw, R, phi, s);

    let K = -0.5 * mu * g;
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();

    let ax = K * (u[0] * cos_phi - u[1] * sin_phi);
    let ay = K * (u[0] * sin_phi + u[1] * cos_phi);
    let (bx, by) = (v * cos_phi, v * sin_phi);
    let (cx, cy) = (rvw[0][0], rvw[0][1]);

    let A = 0.5 * (ax * ax + ay * ay);
    let B = ax * bx + ay * by;
    let C = ax * (cx - a) + ay * (cy - b) + 0.5 * (bx * bx + by * by);
    let D = bx * (cx - a) + by * (cy - b);
    let E = 0.5 * (a * a + b * b + cx * cx + cy * cy - r * r) - (cx * a + cy * b);

    Ok(get_real_positive_smallest_root(
        &quartic::solve(A, B, C, D, E)?,
        ABS_OR_REL_CUTOFF,
        RTOL,
        ATOL,
    ))
}

/// Determine the ball-pocket collision time for an airborne ball.
///
/// The behavior is somewhat complicated. Here is the procedure.
///
/// Strategy 1: The xy-coordinates of where the ball lands are calculated. If that falls
/// within the pocket circle, a collision is returned. The collision time is chosen to
/// be just less than the collision time for the table collision, to guarantee temporal
/// precedence over the table collision. When the landing is immediate the time is zero
/// instead, and precedence falls to event priority, which ranks pocket events ahead of
/// table collisions.
///
/// Strategy 2: Otherwise, the influx and outflux collision times are calculated between
/// the ball center and a vertical cylinder that extends from the pocket's circle.
/// Influx collision refers to the collision with the outside of the cylinder's wall.
/// The outflux collision refers to the collision with the inside of the cylinder's wall
/// and occurs later in time. Since there is no deceleration in the xy-plane for an
/// airborne ball, an outflux collision is expected, meaning we expect 2 finite roots.
/// (This is only violated if the ball starts inside the cylinder, which results in at
/// most an outflux collision). The strategy is to see what the ball height is at the
/// time of the influx collision (`h0`) and the outflux collision (`hf`), because
/// from these we can determine whether or not the ball is considered to enter the
/// pocket. The following logic is used:
///
/// - `h0 < R`: The ball passes through the playing surface plane before
///   intersecting the pocket cylinder, guaranteeing that a ball-table collision
///   occurs. Infinity is returned.
/// - `hf <= (7/5)*R`: If the outflux height is less than `(7/5)*R`, the ball
///   is considered to be pocketed. This threshold height implicitly models the
///   fact that high velocity balls that are slightly airborne collide with table
///   geometry at the back of the pocket, ricocheting the ball into the pocket.
///   The average of the influx and outflux collision times is returned.
/// - `hf > (7/5)*R`: The ball is considered to fly over the pocket. Infinity is
///   returned.
pub fn ball_pocket_collision_time_if_airborne(
    rvw: &[[f64; 3]; 3],
    a: f64,
    b: f64,
    r: f64,
    g: f64,
    R: f64,
) -> f64 {
    let phi = ptmath::angle(&rvw[1], &X_AXIS);
    let v = ptmath::norm2d(&rvw[1]);
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    let (bx, by) = (v * cos_phi, v * sin_phi);

    // Strategy 1: does the ball land inside the pocket circle?
    let airborne_time = get_airborne_time(rvw, R, g);
    let x = rvw[0][0] + bx * airborne_time;
    let y = rvw[0][1] + by * airborne_time;

    if (x - a) * (x - a) + (y - b) * (y - b) < r * r {
        // `max(float(airborne_time - const.EPS), 0.0)`
        return numba::max(airborne_time - constants::EPS, 0.0);
    }

    // Strategy 2: does the ball's xy trajectory cross the pocket cylinder?
    let (cx, cy) = (rvw[0][0], rvw[0][1]);

    // These match the non-airborne quartic coefficients, after setting ax=ay=0.
    let C = 0.5 * (bx * bx + by * by);
    let D = bx * (cx - a) + by * (cy - b);
    let E = 0.5 * (a * a + b * b + cx * cx + cy * cy - r * r) - (cx * a + cy * b);

    let roots = quadratic::solve(C, D, E);

    let atol = 1e-9;
    if roots[0].im.abs() > atol || roots[1].im.abs() > atol {
        return f64::INFINITY;
    }

    let real_0 = roots[0].re;
    let real_1 = roots[1].re;
    let (r1, r2) = if real_0 <= real_1 {
        (real_0, real_1)
    } else {
        (real_1, real_0)
    };

    if r1 < 0.0 {
        return f64::INFINITY;
    }

    let v0z = rvw[1][2];
    let z0 = rvw[0][2];

    let h0 = -0.5 * g * r1 * r1 + v0z * r1 + z0;
    let hf = -0.5 * g * r2 * r2 + v0z * r2 + z0;

    if h0 < R {
        return f64::INFINITY;
    }

    if hf > 7.0 / 5.0 * R {
        return f64::INFINITY;
    }

    (r1 + r2) / 2.0
}

/// Detect the next ball-pocket collision.
///
/// Errors: those of [`ball_pocket_collision_time`]; `ValueError` for an empty
/// cache; `KeyError` for a cached id that is not in the system.
pub fn get_next_ball_pocket_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
) -> Result<Event> {
    if !shot.table.has_pockets() {
        return Ok(null_event(f64::INFINITY, false));
    }

    let cache = collision_cache
        .times
        .entry(EventType::BALL_POCKET)
        .or_default();

    for ball in shot.balls.values() {
        let state = &ball.state;
        let params = &ball.params;

        for pocket in shot.table.pockets.values() {
            let obj_ids = vec![ball.id.clone(), pocket.id.clone()];

            if cache.contains_key(&obj_ids) {
                continue;
            }

            if constants::is_nontranslating(state.s) {
                cache.insert(obj_ids, f64::INFINITY);
                continue;
            }

            let dtau_E = ball_pocket_collision_time(
                &state.rvw,
                state.s,
                pocket.a(),
                pocket.b(),
                pocket.radius,
                if state.s == constants::SLIDING {
                    params.u_s
                } else {
                    params.u_r
                },
                params.m,
                params.g,
                params.R,
            )?;
            cache.insert(obj_ids, shot.t + dtau_E);
        }
    }

    let (obj_ids, time) = min_key(cache)?;
    let ball = ball_of(shot, &obj_ids[0])?;
    let pocket = shot
        .table
        .pockets
        .get(&obj_ids[1])
        .ok_or_else(|| crate::error::Error::Key(format!("'{}'", obj_ids[1])))?;

    Ok(ball_pocket_collision(ball, pocket, time, false))
}
