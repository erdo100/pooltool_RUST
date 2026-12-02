//! Port of pooltool/evolution/event_based/detect/ball_cushion.py
//!
//! Work package C20 (see `port/packages.md`).
//!
//! Detection of ball-cushion collisions: the 3D detector for linear cushion
//! segments (a parabola against the nose cylinder, in the frame where the
//! cushion axis is `+z`), the 2D detector for linear cushions (a quadratic
//! against the vertical plane at the nose contact distance), the quartic for
//! circular cushions, and the `get_next_*` functions that fill the collision
//! cache and pick the soonest event.
//!
//! Port notes (CONTRACT.md 5.1, 5.3):
//!
//! * [`select_ball_linear_cushion_segment_collision_root`],
//!   [`ball_vertical_plane_collision_time`] and
//!   [`ball_vertical_cylinder_collision_time`] are `@jit(nopython=True)`
//!   upstream: `x ** 2` is `x * x`, a scalar `/` by zero raises
//!   `ZeroDivisionError`, `min` of two floats follows numba's `binary_minmax`
//!   (the later argument wins only on a strict comparison) and `np.dot` of two
//!   1-D arrays is OpenBLAS's `ddot`.
//! * [`ball_linear_cushion_segment_collision_time`] and the two `get_next_*`
//!   functions are plain Python: `min(cache, key=...)` returns the first
//!   minimal entry in insertion order ([`min_key`]).

use num_complex::Complex64;

use crate::compat::IndexMap;
use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::{
    ball_circular_cushion_collision, ball_linear_cushion_collision, null_event,
};
use crate::evolution::event_based::cache::CollisionCache;
use crate::evolution::event_based::detect::ball_position_polynomial::ball_position_polynomial;
use crate::evolution::event_based::detect::quartic_coefficients::parabola_circle_distance_2d_quartic_coefficients;
use crate::evolution::event_based::detect::torus::parabola_torus_contact_time;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::evolve::evolve_ball_motion;
use crate::physics::utils::{get_u_vec, scalar_div};
use crate::ptmath;
use crate::ptmath::compat::blas::ddot;
use crate::ptmath::roots::{
    ABS_OR_REL_CUTOFF, ATOL, RTOL, get_real_positive_smallest_root, is_real_number, quadratic,
    quartic,
};
use crate::ptmath::utils::X_AXIS;
use crate::system::datatypes::System;

/// numba's `min(acc, v)` for two floats: `v` wins only if `v < acc`.
#[inline]
fn min(acc: f64, v: f64) -> f64 {
    if v < acc { v } else { acc }
}

/// `np.sign` of a float: `1`, `-1`, `0`, or the NaN itself.
#[inline]
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else if x == 0.0 {
        0.0
    } else {
        x
    }
}

/// `min(cache, key=lambda k: cache[k])`: the first key whose time is minimal
/// (a later key replaces it only when strictly smaller), with its time.
///
/// Errors: `ValueError` for an empty cache (`min()` of an empty sequence).
#[doc(hidden)]
pub fn min_key(cache: &IndexMap<Vec<String>, f64>) -> Result<(&Vec<String>, f64)> {
    let mut iter = cache.iter();
    let Some((first, &first_time)) = iter.next() else {
        return Err(Error::Value("min() iterable argument is empty".to_string()));
    };
    let mut best = (first, first_time);
    for (key, &time) in iter {
        if time < best.1 {
            best = (key, time);
        }
    }
    Ok(best)
}

/// The ball with the given id (`shot.balls[id]`), `KeyError` when missing.
#[doc(hidden)]
pub fn ball_of<'a>(shot: &'a System, id: &str) -> Result<&'a Ball> {
    shot.balls
        .get(id)
        .ok_or_else(|| Error::Key(format!("'{id}'")))
}

/// Smallest root that is a genuine collision with the cushion.
///
/// Works in the frame rotated so the cushion axis lies along +z. A root is kept only if
/// it is real and positive, the contact point falls within the segment's z-extent, and
/// the ball is moving toward the cushion. Returns `inf` if no root qualifies.
///
/// Args:
/// - `roots`: Candidate collision times, as returned by the polynomial solver.
/// - `p`: Ball position polynomial `p[0] + p[1] * t + p[2] * t**2` in the rotated
///   frame, as a `(3, 3)` array of `(constant, linear, quadratic)` rows.
/// - `c`: Cushion origin (`p1`) in the rotated frame; `c[2]` is the segment
///   start and `c[0:2]` the nose circle center.
/// - `cushion_length`: Segment length along the axis.
pub fn select_ball_linear_cushion_segment_collision_root(
    roots: &[Complex64],
    p: &[[f64; 3]; 3],
    c: &[f64; 3],
    cushion_length: f64,
) -> f64 {
    let start_z = c[2];
    let end_z = start_z + cushion_length;
    let v0 = p[1];
    // `2 * p[2]`
    let v1: [f64; 3] = std::array::from_fn(|i| 2.0 * p[2][i]);

    let mut min_time = f64::INFINITY;
    for root in roots {
        let t = root.re;
        if t <= 0.0 || t >= min_time {
            continue;
        }
        if !is_real_number(*root, ABS_OR_REL_CUTOFF, RTOL, ATOL) {
            continue;
        }

        // `p[0] + p[1] * t + p[2] * t * t`
        let p_collision: [f64; 3] =
            std::array::from_fn(|i| p[0][i] + p[1][i] * t + p[2][i] * t * t);
        if !(start_z < p_collision[2] && p_collision[2] < end_z) {
            continue;
        }

        let xy_normal = [p_collision[0] - c[0], p_collision[1] - c[1]];
        let v_collision: [f64; 3] = std::array::from_fn(|i| v0[i] + v1[i] * t);
        if ddot(&xy_normal, &v_collision[0..2]) > 0.0 {
            continue;
        }

        min_time = t;
    }

    min_time
}

/// Time until collision between ball and linear cushion segment
///
/// Finds the collision time between the ball's 3D position polynomial and the cushion nose cylinder.
///
/// This works by ignoring the component of ball's 3D position polynomial parallel to the cushion axis,
/// reducing the problem to a 2D parabola intersecting with a circle.
///
/// Errors: `ValueError` for a motion state that is none of the seven (position
/// polynomial); `ZeroDivisionError` for a zero-length cushion axis.
pub fn ball_linear_cushion_segment_collision_time(
    ball: &Ball,
    cushion: &LinearCushionSegment,
) -> Result<f64> {
    let p = ball_position_polynomial(
        ball.state.s,
        &ball.state.rvw,
        ball.params.R,
        ball.params.u_r,
        ball.params.u_s,
        ball.params.g,
    )?;

    let unit_z = [0.0, 0.0, 1.0];
    let frame_rotation =
        ptmath::rotation_matrix_from_vector_to_vector(&cushion.unit_axis(), &unit_z)?;
    let rotated = ptmath::rotate_vectors(&frame_rotation, &p);
    let p_rotated: [[f64; 3]; 3] = [rotated[0], rotated[1], rotated[2]];
    let cushion_origin_rotated = ptmath::rotate_vector(&frame_rotation, &cushion.p1);

    // `p_rotated.T[0:2]`
    let xy: [[f64; 3]; 2] = [
        [p_rotated[0][0], p_rotated[1][0], p_rotated[2][0]],
        [p_rotated[0][1], p_rotated[1][1], p_rotated[2][1]],
    ];
    let C = parabola_circle_distance_2d_quartic_coefficients(
        &xy,
        &[cushion_origin_rotated[0], cushion_origin_rotated[1]],
        cushion.nose_radius + ball.params.R,
    );

    // FIXME (upstream): quartic solver can't handle cubics or quadratics, so checking for
    // quadratic here
    let roots: Vec<Complex64> = if C[4] == 0.0 {
        // C[3] must also be 0.0, and this is a quadratic
        if C[3] != 0.0 {
            return Err(Error::Assertion(String::new()));
        }
        quadratic::solve(C[2], C[1], C[0]).to_vec()
    } else {
        quartic::solve(C[4], C[3], C[2], C[1], C[0])?.to_vec()
    };

    let axis: [f64; 3] = std::array::from_fn(|i| cushion.p2[i] - cushion.p1[i]);
    Ok(select_ball_linear_cushion_segment_collision_root(
        &roots,
        &p_rotated,
        &cushion_origin_rotated,
        ptmath::norm3d(&axis),
    ))
}

/// Get time until collision between a ball and a vertical plane.
///
/// For ball trajectories limited to the playing surface, this suffices for
/// detecting ball collisions with linear cushion segments. The cushion nose is a
/// cylinder of radius `nose_radius` whose axis lies at `height`, so a ball resting
/// on the table touches it when the horizontal distance from its center to the
/// cushion line is `sqrt((R + nose_radius)**2 - (height - R)**2)`, the same
/// geometry the cushion make_kiss enforces. Roots where the ball is moving away
/// from the cushion are discarded.
///
/// Note:
/// - This is broken for airborne balls.
///
/// Errors: `ZeroDivisionError` when `p1 == p2` (numba's scalar division) or the
/// line coefficients vanish; `ValueError` from the evolve call for a motion
/// state outside the seven.
pub fn ball_vertical_plane_collision_time(
    rvw: &[[f64; 3]; 3],
    s: MotionState,
    lx: f64,
    ly: f64,
    l0: f64,
    p1: &[f64; 3],
    p2: &[f64; 3],
    direction: i64,
    mu: f64,
    m: f64,
    g: f64,
    R: f64,
    nose_radius: f64,
    height: f64,
) -> Result<f64> {
    if s == constants::SPINNING
        || s == constants::POCKETED
        || s == constants::STATIONARY
        || s == constants::OFF_TABLE
    {
        return Ok(f64::INFINITY);
    }

    // `(R + nose_radius) ** 2 - (height - R) ** 2` inside numba
    let contact_squared = (R + nose_radius) * (R + nose_radius) - (height - R) * (height - R);
    if contact_squared <= 0.0 {
        return Ok(f64::INFINITY);
    }
    let contact = contact_squared.sqrt();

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

    let A = lx * ax + ly * ay;
    let B = lx * bx + ly * by;

    let norm_l = (lx * lx + ly * ly).sqrt();
    let roots: Vec<Complex64> = if direction == 0 {
        let C = l0 + lx * cx + ly * cy + contact * norm_l;
        quadratic::solve(A, B, C).to_vec()
    } else if direction == 1 {
        let C = l0 + lx * cx + ly * cy - contact * norm_l;
        quadratic::solve(A, B, C).to_vec()
    } else {
        let C1 = l0 + lx * cx + ly * cy + contact * norm_l;
        let C2 = l0 + lx * cx + ly * cy - contact * norm_l;
        let mut roots = quadratic::solve(A, B, C1).to_vec();
        roots.extend(quadratic::solve(A, B, C2));
        roots
    };

    let mut min_time = f64::INFINITY;
    for root in roots {
        // `np.isnan` of a complex number: either part
        if root.re.is_nan() || root.im.is_nan() {
            continue;
        }

        if root.im.abs() > constants::EPS {
            continue;
        }

        if root.re <= constants::EPS {
            continue;
        }

        let (rvw_dtau, _) = evolve_ball_motion(s, rvw, R, m, mu, 1.0, mu, g, root.re)?;
        let p1_rel: [f64; 3] = std::array::from_fn(|i| p1[i] - rvw_dtau[0][i]);
        let axis: [f64; 3] = std::array::from_fn(|i| p2[i] - p1[i]);
        let s_score = scalar_div(-ddot(&p1_rel, &axis), ddot(&axis, &axis))?;

        if !(0.0..=1.0).contains(&s_score) {
            continue;
        }

        let signed_distance = l0 + lx * rvw_dtau[0][0] + ly * rvw_dtau[0][1];
        let normal_speed = scalar_div(lx * rvw_dtau[1][0] + ly * rvw_dtau[1][1], norm_l)?;
        let approach_speed = -sign(signed_distance) * normal_speed;
        if approach_speed <= constants::EPS {
            continue;
        }

        min_time = min(min_time, root.re);
    }

    Ok(min_time)
}

/// Get the time until collision between a ball on the table and a circular cushion.
///
/// The cushion nose is a tube of radius `nose_radius` around the nose circle of
/// radius `r` at `height`. A ball rolling or sliding on the table
/// touches it when the horizontal distance from its center to the axis is
/// `r + sqrt((R + nose_radius)**2 - (height - R)**2)`, the same geometry the
/// circular make_kiss enforces. That reduces the tube to a vertical cylinder of
/// this effective radius, whose contact time is a single quartic.
///
/// Note:
/// - This is broken for airborne balls, which use [`parabola_torus_contact_time`].
///
/// Errors: `ValueError` when the quartic's leading coefficient is zero
/// (`mu == 0`).
pub fn ball_vertical_cylinder_collision_time(
    rvw: &[[f64; 3]; 3],
    s: MotionState,
    a: f64,
    b: f64,
    r: f64,
    mu: f64,
    _m: f64,
    g: f64,
    R: f64,
    nose_radius: f64,
    height: f64,
) -> Result<f64> {
    if s == constants::SPINNING
        || s == constants::POCKETED
        || s == constants::STATIONARY
        || s == constants::OFF_TABLE
    {
        return Ok(f64::INFINITY);
    }

    let contact_squared = (R + nose_radius) * (R + nose_radius) - (height - R) * (height - R);
    if contact_squared <= 0.0 {
        return Ok(f64::INFINITY);
    }
    let r_eff = r + contact_squared.sqrt();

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
    let E = 0.5 * (a * a + b * b + cx * cx + cy * cy - r_eff * r_eff) - (cx * a + cy * b);

    Ok(get_real_positive_smallest_root(
        &quartic::solve(A, B, C, D, E)?,
        ABS_OR_REL_CUTOFF,
        RTOL,
        ATOL,
    ))
}

/// Detect the next ball-vs-linear-cushion collision.
///
/// `is_3d` selects [`ball_linear_cushion_segment_collision_time`] instead of
/// the vertical-plane quadratic (the Python keyword-only `is_3d`).
///
/// Errors: those of the time functions; `ValueError` for an empty cache;
/// `KeyError` for a cached ball or cushion id that is not in the system.
pub fn get_next_ball_linear_cushion_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
    is_3d: bool,
) -> Result<Event> {
    if !shot.table.has_linear_cushions() {
        return Ok(null_event(f64::INFINITY, false));
    }

    let cache = collision_cache
        .times
        .entry(EventType::BALL_LINEAR_CUSHION)
        .or_default();

    for ball in shot.balls.values() {
        let state = &ball.state;
        let params = &ball.params;

        for cushion in shot.table.cushion_segments.linear.values() {
            let obj_ids = vec![ball.id.clone(), cushion.id.clone()];

            if cache.contains_key(&obj_ids) {
                continue;
            }

            if constants::is_nontranslating(ball.state.s) {
                cache.insert(obj_ids, f64::INFINITY);
                continue;
            }

            let dtau_E = if is_3d {
                ball_linear_cushion_segment_collision_time(ball, cushion)?
            } else {
                ball_vertical_plane_collision_time(
                    &state.rvw,
                    state.s,
                    cushion.lx(),
                    cushion.ly(),
                    cushion.l0(),
                    &cushion.p1,
                    &cushion.p2,
                    cushion.direction,
                    if state.s == constants::SLIDING {
                        params.u_s
                    } else {
                        params.u_r
                    },
                    params.m,
                    params.g,
                    params.R,
                    cushion.nose_radius,
                    cushion.height(),
                )?
            };

            cache.insert(obj_ids, shot.t + dtau_E);
        }
    }

    let (obj_ids, time) = min_key(cache)?;
    let ball = ball_of(shot, &obj_ids[0])?;
    let cushion = shot
        .table
        .cushion_segments
        .linear
        .get(&obj_ids[1])
        .ok_or_else(|| Error::Key(format!("'{}'", obj_ids[1])))?;

    Ok(ball_linear_cushion_collision(ball, cushion, time, false))
}

/// Detect the next ball-vs-circular-cushion collision.
///
/// Balls on the table use the vertical-cylinder quartic at the nose tube's effective
/// contact radius against the whole nose circle, since the table and the neighboring
/// linear segments keep them off its unphysical part. Airborne balls can reach any
/// of the ring, so they use the enclosing-quadric iteration against the torus
/// restricted to the physical arc.
///
/// Errors: see [`get_next_ball_linear_cushion_event`].
pub fn get_next_ball_circular_cushion_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
) -> Result<Event> {
    if !shot.table.has_circular_cushions() {
        return Ok(null_event(f64::INFINITY, false));
    }

    let cache = collision_cache
        .times
        .entry(EventType::BALL_CIRCULAR_CUSHION)
        .or_default();

    for ball in shot.balls.values() {
        let state = &ball.state;
        let params = &ball.params;

        for cushion in shot.table.cushion_segments.circular.values() {
            let obj_ids = vec![ball.id.clone(), cushion.id.clone()];

            if cache.contains_key(&obj_ids) {
                continue;
            }

            if constants::is_nontranslating(ball.state.s) {
                cache.insert(obj_ids, f64::INFINITY);
                continue;
            }

            let dtau_E = if ball.state.s == constants::AIRBORNE {
                let p0: [f64; 3] = std::array::from_fn(|i| state.rvw[0][i] - cushion.center[i]);
                parabola_torus_contact_time(
                    &p0,
                    &state.rvw[1],
                    params.g,
                    cushion.radius,
                    params.R + cushion.nose_radius,
                    cushion.arc_start,
                    cushion.arc_span,
                )?
            } else {
                ball_vertical_cylinder_collision_time(
                    &state.rvw,
                    state.s,
                    cushion.a(),
                    cushion.b(),
                    cushion.radius,
                    if state.s == constants::SLIDING {
                        params.u_s
                    } else {
                        params.u_r
                    },
                    params.m,
                    params.g,
                    params.R,
                    cushion.nose_radius,
                    cushion.height(),
                )?
            };

            cache.insert(obj_ids, shot.t + dtau_E);
        }
    }

    let (obj_ids, time) = min_key(cache)?;
    let ball = ball_of(shot, &obj_ids[0])?;
    let cushion: &CircularCushionSegment = shot
        .table
        .cushion_segments
        .circular
        .get(&obj_ids[1])
        .ok_or_else(|| Error::Key(format!("'{}'", obj_ids[1])))?;

    Ok(ball_circular_cushion_collision(ball, cushion, time, false))
}
