//! Port of pooltool/evolution/event_based/detect/ball_ball.py
//!
//! Work package C19 (see `port/packages.md`).
//!
//! Ball-ball collision detection: the time at which two balls come into contact
//! is the smallest root of a quartic in time at which the balls are also moving
//! toward each other. Two detectors exist, the general one
//! ([`ball_ball_collision_time`], any motion state, used when the engine is 3D)
//! and the legacy on-table one ([`ball_ball_collision_time_2d`]).

use num_complex::Complex64;

use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::{ball_ball_collision, null_event};
use crate::evolution::event_based::cache::CollisionCache;
use crate::evolution::event_based::detect::ball_position_polynomial::ball_position_polynomial;
use crate::evolution::event_based::detect::quartic_coefficients::parabola_sphere_distance_quartic_coefficients;
use crate::objects::ball::datatypes::Ball;
use crate::physics::utils::get_u_vec;
use crate::ptmath::roots::{ABS_OR_REL_CUTOFF, ATOL, RTOL, is_real_number, quadratic, quartic};
use crate::ptmath::utils::{X_AXIS, angle, is_overlapping, norm3d};
use crate::system::datatypes::System;

/// Smallest root at which the two balls are moving toward each other.
///
/// Each root is a time when the ball centers are exactly in contact, which
/// happens both when the balls come together and when they come apart. Only the
/// former is a collision, so a root is kept only if it is real, non-negative,
/// and the relative position and velocity point opposite ways (`dot(r, v) < 0`).
///
/// Args:
/// - roots: Candidate collision times, as returned by the polynomial solver.
/// - p12: Relative position polynomial of the two ball centers, as a `(3, n)`
///   array whose rows are the `(constant, linear, quadratic)` coefficients,
///   each an `n`-dimensional vector (`n` is 2 or 3 upstream). See
///   [`ball_position_polynomial`].
///
/// Returns the collision time, or `f64::INFINITY` if no root qualifies.
pub fn get_smallest_approaching_root<const N: usize>(
    roots: &[Complex64],
    p12: &[[f64; N]; 3],
) -> f64 {
    let mut min_time = f64::INFINITY;
    for root in roots {
        let t = root.re;
        // `not (0.0 <= t < min_time)`: a NaN time is skipped, too.
        if !(0.0 <= t && t < min_time) {
            continue;
        }
        if !is_real_number(*root, ABS_OR_REL_CUTOFF, RTOL, ATOL) {
            continue;
        }

        let mut closing = 0.0;
        for k in 0..N {
            let r = p12[0][k] + p12[1][k] * t + p12[2][k] * t * t;
            let v = p12[1][k] + 2.0 * p12[2][k] * t;
            closing += r * v;
        }
        if closing >= 0.0 {
            continue;
        }

        min_time = t;
    }

    min_time
}

/// Get the time until collision between two balls.
///
/// Roots at which the balls are moving apart are discarded. See
/// [`get_smallest_approaching_root`].
///
/// Errors: `ValueError` from [`ball_position_polynomial`] for a motion state
/// that is none of the seven; `AssertionError` when the quartic coefficient is
/// zero but the cubic one is not (`assert C[3] == 0.0`).
pub fn ball_ball_collision_time(ball1: &Ball, ball2: &Ball) -> Result<f64> {
    let p1 = ball_position_polynomial(
        ball1.state.s,
        &ball1.state.rvw,
        ball1.params.R,
        ball1.params.u_r,
        ball1.params.u_s,
        ball1.params.g,
    )?;
    let p2 = ball_position_polynomial(
        ball2.state.s,
        &ball2.state.rvw,
        ball2.params.R,
        ball2.params.u_r,
        ball2.params.u_s,
        ball2.params.g,
    )?;

    let p12: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| p1[i][j] - p2[i][j]));

    // `p12.T`: row `i` holds the coefficients of axis `i`.
    let p12_t: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| p12[j][i]));
    let C = parabola_sphere_distance_quartic_coefficients(&p12_t, ball1.params.R + ball2.params.R);

    // FIXME (upstream): quartic solver can't handle cubics or quadratics, so
    // checking for quadratic here.
    let roots: Vec<Complex64> = if C[4] == 0.0 {
        // C[3] must also be 0.0, and this is a quadratic
        if C[3] != 0.0 {
            return Err(Error::Assertion(String::new()));
        }
        quadratic::solve(C[2], C[1], C[0]).to_vec()
    } else {
        // `C[4] != 0.0` here, so the quartic solver cannot refuse.
        quartic::solve(C[4], C[3], C[2], C[1], C[0])
            .map_err(|e| Error::Value(e.to_string()))?
            .to_vec()
    };

    Ok(get_smallest_approaching_root(&roots, &p12))
}

/// Get the time until collision between two balls.
///
/// Roots at which the balls are moving apart are discarded. See
/// [`get_smallest_approaching_root`].
///
/// Note (upstream): this is a legacy function used for detecting ball-ball
/// collisions under the assumption of 2D (on-table) trajectories. Its behavior
/// is in theory superseded by [`ball_ball_collision_time`], however it remains
/// in production until it can be proven that the latter treats 2D trajectories
/// identically. `m1` and `m2` are accepted and unused, as upstream.
///
/// Errors: `AssertionError` when the relative acceleration is zero but the cubic
/// term is not (`assert b == 0.0`).
#[allow(clippy::too_many_arguments)]
pub fn ball_ball_collision_time_2d(
    rvw1: &[[f64; 3]; 3],
    rvw2: &[[f64; 3]; 3],
    s1: constants::MotionState,
    s2: constants::MotionState,
    mu1: f64,
    mu2: f64,
    _m1: f64,
    _m2: f64,
    g1: f64,
    g2: f64,
    R: f64,
) -> Result<f64> {
    let c1x = rvw1[0][0];
    let c1y = rvw1[0][1];
    let c2x = rvw2[0][0];
    let c2y = rvw2[0][1];

    let (a1x, a1y, b1x, b1y);
    if s1 == constants::SPINNING
        || s1 == constants::POCKETED
        || s1 == constants::STATIONARY
        || s1 == constants::OFF_TABLE
    {
        (a1x, a1y, b1x, b1y) = (0.0, 0.0, 0.0, 0.0);
    } else {
        let phi1 = angle(&rvw1[1], &X_AXIS);
        let v1 = norm3d(&rvw1[1]);

        let u1 = get_u_vec(rvw1, R, phi1, s1);

        let K1 = -0.5 * mu1 * g1;
        let cos_phi1 = phi1.cos();
        let sin_phi1 = phi1.sin();

        a1x = K1 * (u1[0] * cos_phi1 - u1[1] * sin_phi1);
        a1y = K1 * (u1[0] * sin_phi1 + u1[1] * cos_phi1);
        b1x = v1 * cos_phi1;
        b1y = v1 * sin_phi1;
    }

    let (a2x, a2y, b2x, b2y);
    if s2 == constants::SPINNING
        || s2 == constants::POCKETED
        || s2 == constants::STATIONARY
        || s2 == constants::OFF_TABLE
    {
        (a2x, a2y, b2x, b2y) = (0.0, 0.0, 0.0, 0.0);
    } else {
        let phi2 = angle(&rvw2[1], &X_AXIS);
        let v2 = norm3d(&rvw2[1]);

        let u2 = get_u_vec(rvw2, R, phi2, s2);

        let K2 = -0.5 * mu2 * g2;
        let cos_phi2 = phi2.cos();
        let sin_phi2 = phi2.sin();

        a2x = K2 * (u2[0] * cos_phi2 - u2[1] * sin_phi2);
        a2y = K2 * (u2[0] * sin_phi2 + u2[1] * cos_phi2);
        b2x = v2 * cos_phi2;
        b2y = v2 * sin_phi2;
    }

    let (Ax, Ay) = (a2x - a1x, a2y - a1y);
    let (Bx, By) = (b2x - b1x, b2y - b1y);
    let (Cx, Cy) = (c2x - c1x, c2y - c1y);

    let a = Ax * Ax + Ay * Ay;
    let b = 2.0 * Ax * Bx + 2.0 * Ay * By;
    let c = Bx * Bx + 2.0 * Ax * Cx + 2.0 * Ay * Cy + By * By;
    let d = 2.0 * Bx * Cx + 2.0 * By * Cy;
    let e = Cx * Cx + Cy * Cy - 4.0 * R * R;

    let roots: Vec<Complex64> = if a == 0.0 {
        // If relative acceleration is zero, the cubic term must also be zero and
        // the distance equation reduces to a quadratic.
        if b != 0.0 {
            return Err(Error::Assertion(String::new()));
        }
        quadratic::solve(c, d, e).to_vec()
    } else {
        quartic::solve(a, b, c, d, e)
            .map_err(|e| Error::Value(e.to_string()))?
            .to_vec()
    };

    // Relative position C + B*t + A*t**2 in the row layout of
    // `ball_position_polynomial`.
    let p12 = [[Cx, Cy], [Bx, By], [Ax, Ay]];
    Ok(get_smallest_approaching_root(&roots, &p12))
}

/// Detect the next ball-ball collision.
///
/// The cache holds, for every pair of balls (in `combinations` order), the time
/// of their next collision; pairs already cached are not recomputed. A pair with
/// a ball out of play, or with both balls non-translating, never collides; an
/// overlapping pair collides now (`shot.t`). `is_3d` selects the detector
/// ([`ball_ball_collision_time`] or [`ball_ball_collision_time_2d`]).
///
/// Errors: those of the two detectors. The cache keeps the pairs computed before
/// the error, as upstream.
pub fn get_next_ball_ball_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
    is_3d: bool,
) -> Result<Event> {
    let cache = collision_cache
        .times
        .entry(EventType::BALL_BALL)
        .or_default();

    // `combinations(shot.balls.values(), 2)`
    let balls: Vec<&Ball> = shot.balls.values().collect();
    let pairs = (0..balls.len())
        .flat_map(|i| ((i + 1)..balls.len()).map(move |j| (i, j)))
        .map(|(i, j)| (balls[i], balls[j]));

    for (ball1, ball2) in pairs {
        let ball_pair = vec![ball1.id.clone(), ball2.id.clone()];
        if cache.contains_key(&ball_pair) {
            continue;
        }

        let ball1_state = &ball1.state;
        let ball1_params = &ball1.params;

        let ball2_state = &ball2.state;
        let ball2_params = &ball2.params;

        if constants::is_out_of_play(ball1_state.s)
            || constants::is_out_of_play(ball2_state.s)
            || (constants::is_nontranslating(ball1_state.s)
                && constants::is_nontranslating(ball2_state.s))
        {
            cache.insert(ball_pair, f64::INFINITY);
        } else if is_overlapping(
            &ball1_state.rvw,
            &ball2_state.rvw,
            ball1_params.R,
            ball2_params.R,
            0.0,
        ) {
            cache.insert(ball_pair, shot.t);
        } else {
            let dtau_E = if is_3d {
                ball_ball_collision_time(ball1, ball2)?
            } else {
                ball_ball_collision_time_2d(
                    &ball1_state.rvw,
                    &ball2_state.rvw,
                    ball1_state.s,
                    ball2_state.s,
                    if ball1_state.s == constants::SLIDING {
                        ball1_params.u_s
                    } else {
                        ball1_params.u_r
                    },
                    if ball2_state.s == constants::SLIDING {
                        ball2_params.u_s
                    } else {
                        ball2_params.u_r
                    },
                    ball1_params.m,
                    ball2_params.m,
                    ball1_params.g,
                    ball2_params.g,
                    ball1_params.R,
                )?
            };
            cache.insert(ball_pair, shot.t + dtau_E);
        }
    }

    // `min(cache, key=lambda k: cache[k])`: the first of equal times wins, and a
    // NaN time only wins when it is first.
    let mut best: Option<(&Vec<String>, f64)> = None;
    for (pair, &time) in cache.iter() {
        if best.is_none_or(|(_, best_time)| time < best_time) {
            best = Some((pair, time));
        }
    }

    let Some((ball_pair, time)) = best else {
        return Ok(null_event(f64::INFINITY, false));
    };

    let id_error = |id: &String| Error::Key(format!("'{id}'"));
    let b1 = shot
        .balls
        .get(&ball_pair[0])
        .ok_or_else(|| id_error(&ball_pair[0]))?;
    let b2 = shot
        .balls
        .get(&ball_pair[1])
        .ok_or_else(|| id_error(&ball_pair[1]))?;
    Ok(ball_ball_collision(b1, b2, time, false))
}
