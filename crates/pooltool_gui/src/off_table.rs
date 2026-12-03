//! Port of pooltool/ani/off_table.py
//!
//! Render-only continuation of a ball that has left the table.
//!
//! The simulation freezes an off-table ball where it crossed the table boundary. For
//! display, the ball instead keeps flying, lands on the rail top or the floor, bounces,
//! skids to a halt, and fades out. This module builds that tail as ball history states
//! with ordinary motion-state labels, so the animation machinery treats it like any other
//! motion. Nothing here feeds back into the simulation.
//!
//! The tail is a fixed-step integration on the render grid rather than a piecewise
//! analytic solution. The table is treated as a box ([`TableBox`]). A ball that has
//! left the table only ever moves away from it, so the box's sides are never struck;
//! only its top and the floor around it are.
//!
//! # Numbers
//!
//! Everything is `f64` and follows the numba function `_tail` operation by operation
//! (`r += v * dt` is `r[k] += v[k] * dt` per component, `decel * v[0] / speed` is
//! `(decel * v[0]) / speed`). `fixtures/g11/off_table.json` holds the tails of the
//! oracle (`tests/g11.rs` compares them bit for bit).

use pooltool::compat::numpy;
use pooltool::compat::python;
use pooltool::constants as c;
use pooltool::error::{Error, Result};
use pooltool::events::datatypes::{Event, EventType, Object};
use pooltool::objects::ball::datatypes::{BallHistory, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::system::datatypes::System;

use crate::table_box::TableBox;

/// Seconds the ball is animated for after crossing the table boundary.
///
/// The ball is halted at the end of the tail.
pub const TAIL_DURATION: f64 = 1.0;

/// Seconds after crossing the table boundary that the ball begins to fade out.
///
/// The fade lasts until [`TAIL_DURATION`], when the ball is invisible.
pub const FADE_START: f64 = 0.5;

/// Ratio of outgoing to incoming vertical speed at a bounce.
pub const RESTITUTION: f64 = 0.5;

/// Fraction of horizontal speed kept through a bounce on the rail top.
pub const RAIL_BOUNCE_SPEED_RETENTION: f64 = 0.95;

/// Fraction of horizontal speed kept through a bounce on the floor.
pub const FLOOR_BOUNCE_SPEED_RETENTION: f64 = 0.7;

/// Friction coefficient decelerating a ball that has settled onto the rail top.
pub const RAIL_FRICTION: f64 = 0.05;

/// Friction coefficient decelerating a ball that has settled onto the floor.
pub const FLOOR_FRICTION: f64 = 0.1;

/// Bounces lower than this settle the ball onto the surface it struck.
pub const MIN_BOUNCE_HEIGHT: f64 = 0.005;

/// The event in which the ball left the table, if it did during this shot.
pub fn crossing_event<'a>(system: &'a System, ball_id: &str) -> Option<&'a Event> {
    system.events.iter().find(|event| {
        event.event_type == EventType::BALL_OFF_TABLE
            && event
                .agents
                .first()
                .is_some_and(|agent| agent.id == ball_id)
    })
}

/// The ball's state at the instant it crossed the table boundary, before freezing.
///
/// The event records the ball as it was before resolution, so the state carries the
/// exit velocity that the frozen state in the ball's history has discarded.
///
/// Errors: `AssertionError` when the first agent of the event has no initial ball
/// (`assert isinstance(ball, Ball)`).
pub fn exit_state(crossing: &Event) -> Result<BallState> {
    match crossing
        .agents
        .first()
        .and_then(|agent| agent.initial.as_ref())
    {
        Some(Object::Ball(ball)) => Ok(ball.state.copy()),
        _ => Err(Error::Assertion(String::new())),
    }
}

/// Replace the frozen off-table states of a render history with the animated tail.
///
/// `history` is the ball's continuized history. Its states from the crossing onward
/// are frozen where the ball left the table. They are replaced by the exit state and
/// [`TAIL_DURATION`] seconds of tail sampled every `dt` after it.
///
/// Errors: `AssertionError` when the history has no off-table state (the
/// `assert ss[k] == const.off_table`), `ValueError` for an empty history or a tail of
/// no states (`round(TAIL_DURATION / dt) < 1`, where numba would write outside its
/// array).
pub fn with_tail(
    history: &BallHistory,
    exit: &BallState,
    params: &BallParams,
    box_: &TableBox,
    dt: f64,
) -> Result<BallHistory> {
    let R = params.R;
    let ss = history.ss();
    let off_table = c::OFF_TABLE as f64;
    let flags: Vec<bool> = ss.iter().map(|s| *s == off_table).collect();
    let k = numpy::argmax_bool(&flags)?;
    if ss[k] != off_table {
        return Err(Error::Assertion(String::new()));
    }

    let mut r = exit.rvw[0];
    if box_.contains(r[0], r[1]) && r[2] - R < box_.top {
        r[2] = box_.top + R;
    }

    let n = python::round(TAIL_DURATION / dt)?;
    if n < 1 {
        return Err(Error::Value("the tail has no states".into()));
    }
    let n = n as usize;
    let (tail_rvws, tail_ss) = _tail(
        r,
        exit.rvw[1],
        exit.rvw[2],
        R,
        params.g,
        box_.x_min,
        box_.x_max,
        box_.y_min,
        box_.y_max,
        box_.top,
        box_.floor,
        dt,
        n,
    );

    let exit_rvw = [r, exit.rvw[1], exit.rvw[2]];
    let mut rvws: Vec<[[f64; 3]; 3]> = history.rvws()[..k].to_vec();
    rvws.push(exit_rvw);
    rvws.extend_from_slice(&tail_rvws);
    let mut out_ss: Vec<f64> = ss[..k].to_vec();
    out_ss.push(c::AIRBORNE as f64);
    out_ss.extend_from_slice(&tail_ss);
    let mut ts: Vec<f64> = history.ts()[..k].to_vec();
    ts.push(exit.t);
    // `exit.t + dt * np.arange(1, n + 1)`: an integer array times a float
    ts.extend((1..=n).map(|i| exit.t + dt * (i as f64)));
    BallHistory::from_vectorization(Some((&rvws, &out_ss, &ts)))
}

/// `_over_rail`: whether `(x, y)` is over the rail outline (inclusive on every edge).
fn _over_rail(x: f64, y: f64, x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> bool {
    x_min <= x && x <= x_max && y_min <= y && y <= y_max
}

/// Step the off-table trajectory `n` times by `dt`, returning each state.
///
/// The ball falls under gravity until its bottom dips below the surface beneath it,
/// where it is snapped to the surface and bounced. A bounce too low to matter settles
/// the ball, which then decelerates under the friction of the surface it is on,
/// taking off again if it runs off the rail edge. The last state is halted.
///
/// `n` must be at least 1.
pub fn _tail(
    r0: [f64; 3],
    v0: [f64; 3],
    w0: [f64; 3],
    R: f64,
    g: f64,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    top: f64,
    floor: f64,
    dt: f64,
    n: usize,
) -> (Vec<[[f64; 3]; 3]>, Vec<f64>) {
    let mut rvws = Vec::with_capacity(n);
    let mut ss = Vec::with_capacity(n);

    let mut r = r0;
    let mut v = v0;
    let mut w = w0;
    let mut settled = false;

    for _ in 0..n {
        if settled {
            let on_rail = _over_rail(r[0], r[1], x_min, x_max, y_min, y_max);
            let friction = if on_rail {
                RAIL_FRICTION
            } else {
                FLOOR_FRICTION
            };
            let speed = (v[0] * v[0] + v[1] * v[1]).sqrt();
            let decel = friction * g * dt;
            if speed <= decel {
                v[0] = 0.0;
                v[1] = 0.0;
            } else {
                v[0] -= decel * v[0] / speed;
                v[1] -= decel * v[1] / speed;
            }
            for k in 0..3 {
                r[k] += v[k] * dt;
            }
            if on_rail && !_over_rail(r[0], r[1], x_min, x_max, y_min, y_max) {
                settled = false;
            }
        } else {
            v[2] -= g * dt;
            for k in 0..3 {
                r[k] += v[k] * dt;
            }
            let on_rail = _over_rail(r[0], r[1], x_min, x_max, y_min, y_max);
            let surface = if on_rail { top } else { floor };
            if r[2] - R < surface {
                r[2] = surface + R;
                let vz = -RESTITUTION * v[2];
                let retention = if on_rail {
                    RAIL_BOUNCE_SPEED_RETENTION
                } else {
                    FLOOR_BOUNCE_SPEED_RETENTION
                };
                v[0] *= retention;
                v[1] *= retention;
                if vz * vz / (2.0 * g) < MIN_BOUNCE_HEIGHT {
                    v[2] = 0.0;
                    settled = true;
                } else {
                    v[2] = vz;
                }
            }
        }

        let s = if settled {
            w[0] = -v[1] / R;
            w[1] = v[0] / R;
            w[2] = 0.0;
            if v[0] == 0.0 && v[1] == 0.0 {
                c::STATIONARY
            } else {
                c::ROLLING
            }
        } else {
            c::AIRBORNE
        };

        rvws.push([r, v, w]);
        ss.push(s as f64);
    }

    let last = n - 1;
    rvws[last][1] = [0.0; 3];
    rvws[last][2] = [0.0; 3];
    ss[last] = c::STATIONARY as f64;
    (rvws, ss)
}
