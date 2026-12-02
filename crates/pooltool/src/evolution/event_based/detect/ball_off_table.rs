//! Port of pooltool/evolution/event_based/detect/ball_off_table.py
//!
//! Work package C20 (see `port/packages.md`).
//!
//! Detection of an airborne ball leaving the table. [`ball_off_table_time`]
//! is `@jit(nopython=True)` upstream: `max`/`min` of floats follow numba's
//! `binary_minmax` (the later argument wins only on a strict comparison) and
//! a scalar `/` by zero raises `ZeroDivisionError` (reachable only when
//! `vx * vx + vy * vy` underflows to zero while a velocity component is not
//! zero). [`get_next_ball_off_table_event`] is plain Python.

use crate::constants::{self, MotionState};
use crate::error::Result;
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::ball_off_table_collision;
use crate::evolution::event_based::cache::CollisionCache;
use crate::evolution::event_based::detect::ball_cushion::{ball_of, min_key};
use crate::objects::table::datatypes::Table;
use crate::physics::utils::{get_airborne_time, scalar_div};
use crate::ptmath::compat::numba;
use crate::system::datatypes::System;

/// numba's `min(acc, v)` for two floats: `v` wins only if `v < acc`.
#[inline]
fn min(acc: f64, v: f64) -> f64 {
    if v < acc { v } else { acc }
}

/// Time until an airborne ball collides with the off-table boundary.
///
/// The boundary is the edge of the playing surface, opened at the pockets. The ball
/// leaves the table when its center crosses an edge, unless its flight carries it
/// into a pocket, in which case it leaves the table when it flies out the far side
/// of the pocket instead. Both parts of that are cheap because an airborne ball has
/// no horizontal acceleration: seen from above, its track is a straight line
/// `p(t) = (x, y) + (vx, vy) t`.
///
/// Edges: for each edge the ball moves toward, the crossing is a linear solve, e.g.
/// `t = (x_min - x) / vx` when `vx < 0`. The soonest crossing is `t_edge`,
/// clamped at zero for a ball that is already outside and moving away.
///
/// Pockets: a pocket is a circle of center `(a, b)` and radius `r`, and a line
/// crosses a circle at the roots of a quadratic. With `d = (x - a, y - b)`,
///
/// `(v . v) t^2 + 2 (d . v) t + (d . d - r^2) = 0`
///
/// gives the entry and exit times `t_in <= t_out`. A pocket only matters if the
/// ball actually passes through it on its way off the table: the ball must still
/// be short of the pocket when it crosses the edge (`t_out > t_edge`) and must
/// reach it before landing (`t_in <= t_land`). Then the ball leaves the table at
/// `t_out` rather than `t_edge`. A pocket the track misses, one the ball has
/// already flown past, or one it would only reach after landing changes nothing.
/// A diabolical pocket in the interior of the playing surface is always one the ball
/// has already flown past by the time it reaches an edge, so it never opens the
/// boundary.
///
/// This function knows nothing about pocketing. A ball that lands or dips into the
/// pocket while inside the circle is still assigned its circle-exit time here; the
/// pocket detector reports an earlier time for it, and if the two coincide the
/// event priority in `pooltool.evolution.event_based.detect.detector` ranks
/// the pocket event first.
///
/// Returns `inf` if the ball is not airborne or has no horizontal velocity
/// toward any edge.
///
/// Errors: `ZeroDivisionError`, see the module notes.
pub fn ball_off_table_time(
    rvw: &[[f64; 3]; 3],
    s: MotionState,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    pocket_a: &[f64],
    pocket_b: &[f64],
    pocket_r: &[f64],
    R: f64,
    g: f64,
) -> Result<f64> {
    if s != constants::AIRBORNE {
        return Ok(f64::INFINITY);
    }

    let (x, y) = (rvw[0][0], rvw[0][1]);
    let (vx, vy) = (rvw[1][0], rvw[1][1]);

    let mut t_edge = f64::INFINITY;
    if vx < 0.0 {
        t_edge = min(t_edge, (x_min - x) / vx);
    } else if vx > 0.0 {
        t_edge = min(t_edge, (x_max - x) / vx);
    }
    if vy < 0.0 {
        t_edge = min(t_edge, (y_min - y) / vy);
    } else if vy > 0.0 {
        t_edge = min(t_edge, (y_max - y) / vy);
    }

    if t_edge == f64::INFINITY {
        return Ok(f64::INFINITY);
    }

    t_edge = numba::max(t_edge, 0.0);
    let t_land = get_airborne_time(rvw, R, g);

    let A = vx * vx + vy * vy;
    let mut t_off = t_edge;
    for i in 0..pocket_a.len() {
        let px = x - pocket_a[i];
        let py = y - pocket_b[i];
        let B = 2.0 * (px * vx + py * vy);
        let C = px * px + py * py - pocket_r[i] * pocket_r[i];
        let disc = B * B - 4.0 * A * C;
        if disc <= 0.0 {
            continue;
        }
        let root = disc.sqrt();
        let t_in = scalar_div(-B - root, 2.0 * A)?;
        let t_out = scalar_div(-B + root, 2.0 * A)?;
        if t_out <= t_edge || t_in > t_land {
            continue;
        }
        t_off = numba::max(t_off, t_out);
    }

    Ok(t_off)
}

/// The horizontal bounds beyond which an airborne ball is off the table.
///
/// The playing surface spans `[0, w] x [0, l]` and the cushion nose axes lie along
/// its edges, so the bounds are the vertical planes through those axes. Once the
/// ball's center is past a plane, the normal of any contact with that cushion's nose
/// points away from the table, so the ball cannot be turned back.
///
/// Returns `(x_min, x_max, y_min, y_max)`.
///
/// Errors: `AssertionError` when the table lacks the cushions that define its
/// width and length ([`Table::w`], [`Table::l`]).
pub fn off_table_bounds(table: &Table) -> Result<(f64, f64, f64, f64)> {
    Ok((0.0, table.w()?, 0.0, table.l()?))
}

/// The pocket centers and radii as arrays `(a, b, r)`, for the jitted solver.
pub fn pocket_circles(table: &Table) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let a = table.pockets.values().map(|pocket| pocket.a()).collect();
    let b = table.pockets.values().map(|pocket| pocket.b()).collect();
    let r = table.pockets.values().map(|pocket| pocket.radius).collect();
    (a, b, r)
}

/// Detect the next airborne ball leaving the table.
///
/// Only invoked when `EventDetector.is_3d` is True, since only airborne balls can
/// leave the table.
///
/// Errors: those of [`off_table_bounds`] and [`ball_off_table_time`];
/// `ValueError` for an empty cache; `KeyError` for a cached id that is not in
/// the system.
pub fn get_next_ball_off_table_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
) -> Result<Event> {
    let cache = collision_cache
        .times
        .entry(EventType::BALL_OFF_TABLE)
        .or_default();

    let stale: Vec<_> = shot
        .balls
        .values()
        .filter(|ball| !cache.contains_key(&vec![ball.id.clone()]))
        .collect();
    if !stale.is_empty() {
        let (x_min, x_max, y_min, y_max) = off_table_bounds(&shot.table)?;
        let (pocket_a, pocket_b, pocket_r) = pocket_circles(&shot.table);

        for ball in stale {
            let dtau_E = ball_off_table_time(
                &ball.state.rvw,
                ball.state.s,
                x_min,
                x_max,
                y_min,
                y_max,
                &pocket_a,
                &pocket_b,
                &pocket_r,
                ball.params.R,
                ball.params.g,
            )?;
            cache.insert(vec![ball.id.clone()], shot.t + dtau_E);
        }
    }

    let (obj_ids, time) = min_key(cache)?;
    let ball = ball_of(shot, &obj_ids[0])?;

    Ok(ball_off_table_collision(ball, time, false))
}
