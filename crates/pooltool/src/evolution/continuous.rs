//! Port of pooltool/evolution/continuous.py
//!
//! Work package C22 (see `port/packages.md`).
//!
//! Module for building a time-dense system trajectory and interpolating ball states
//!
//! For an explanation, see [`continuize`] and [`interpolate_ball_states`].
//!
//! Python's `inplace` flag: [`continuize`] keeps it (and returns the system),
//! [`continuize_in_place`] is the `inplace=True` form without the returned
//! clone, [`continuize_copy`] the `inplace=False` form for a shared reference.

use crate::compat::numpy::{Side, diff, searchsorted};
use crate::compat::python::{float_floordiv, float_repr, int_from_float};
use crate::constants::MotionState;
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallHistory, BallState};
use crate::physics::evolve::evolve_ball_motion;
use crate::system::datatypes::System;

/// Create a `BallHistory` for each ball with many timepoints
///
/// When pooltool simulates a shot, it evolves the system using an
/// [event-based shot evolution algorithm](https://ekiefl.github.io/2020/12/20/pooltool-alg/#continuous-event-based-evolution).
/// This means pooltool only timestamps the ball states during events--not between
/// events. This makes simulation fast, but provides insufficient trajectory information
/// if you wanted to visualize or plot ball trajectories over time.
///
/// *Continuizing* the shot means tracking the ball states with higher temporal
/// resolution, so that the ball trajectories between events can be recapitulated. It's
/// a misnomer because the states are still tracked over discrete time steps `dt`
/// seconds apart. *i.e.* not continuous.
///
/// This function calculates the "continuous" timestamps for each ball and stores them in
/// [`Ball::history_cts`] (the event-based timestamps are preserved, and are stored in
/// [`Ball::history`]).
///
/// The continuous timepoints are shared between all balls and are uniformly spaced
/// (except for the last timepoint, which occurs at the final event, which necessarily
/// occurs less than `dt` after the second last timepoint).
///
/// Args:
/// - `dt`: This is the spacing between each timepoint. 0.01 looks visually accurate at
///   60fps at a playback speed of 1. Function runtime is inversely proportional
///   to dt (Python's default is `0.01`).
/// - `inplace`: By default (`false`), a copy of the passed system is continuized and
///   returned. This leaves the passed system unmodified. If `inplace` is `true`, the
///   passed system is modified in place; the returned system is then a clone of it
///   (use [`continuize_in_place`] to avoid the clone).
///
/// Errors: `ValueError` for a ball with an empty history; the errors of
/// [`continuize_ball`].
pub fn continuize(system: &mut System, dt: f64, inplace: bool) -> Result<System> {
    if inplace {
        continuize_in_place(system, dt)?;
        system.copy()
    } else {
        continuize_copy(system, dt)
    }
}

/// `continuize(system, dt, inplace=False)`: the continuized copy of a system.
pub fn continuize_copy(system: &System, dt: f64) -> Result<System> {
    let mut system = system.copy()?;
    continuize_in_place(&mut system, dt)?;
    Ok(system)
}

/// `continuize(system, dt, inplace=True)`: fill `history_cts` of every ball of
/// the system itself. As upstream, balls before a failing ball keep their new
/// history.
pub fn continuize_in_place(system: &mut System, dt: f64) -> Result<()> {
    for ball in system.balls.values_mut() {
        ball.history_cts = continuize_ball(ball, dt)?;
    }
    Ok(())
}

/// Build a ball's time-dense history from its event-based history
///
/// This is the per-ball work of [`continuize`]. The ball is not modified.
///
/// Args:
/// - `ball`: A ball whose [`Ball::history`] spans the shot.
/// - `dt`: Simulation seconds between timestamps.
///
/// Returns a history holding the ball's initial state, a state every `dt` seconds, and
/// its final state, which is within `dt` of the last timestamp.
///
/// Errors: `ValueError` for an empty history; those of [`_continuize_states`].
pub fn continuize_ball(ball: &Ball, dt: f64) -> Result<BallHistory> {
    let params = &ball.params;
    let (rvws, ss, ts) = ball.history.vectorize()?;
    let (out_rvws, out_ss, out_ts) = _continuize_states(
        &rvws,
        &ss,
        &ts,
        params.R,
        params.m,
        params.u_s,
        params.u_sp(),
        params.u_r,
        params.g,
        dt,
    )?;
    BallHistory::from_vectorization(Some((&out_rvws, &out_ss, &out_ts)))
}

/// Evolve an event-based history onto a uniform time grid
///
/// Each timestamp is evolved from the last event state at or before it. Motion state
/// transitions are events, so a ball's motion state never changes between an event
/// state and the timestamps evolved from it. The grid starts at the first state's
/// time and steps by `dt`; the final event state is appended after it.
///
/// Errors: `ZeroDivisionError` for `dt == 0` (numba scalar `//`), `ValueError`
/// when the number of grid states is not positive or `int()` gets a NaN,
/// `OverflowError` for an infinite one; those of `evolve_ball_motion`.
pub fn _continuize_states(
    rvws: &[[[f64; 3]; 3]],
    ss: &[f64],
    ts: &[f64],
    R: f64,
    m: f64,
    u_s: f64,
    u_sp: f64,
    u_r: f64,
    g: f64,
    dt: f64,
) -> Result<(Vec<[[f64; 3]; 3]>, Vec<f64>, Vec<f64>)> {
    let num_events = ts.len();
    let num_uniform = int_from_float(float_floordiv(ts[num_events - 1] - ts[0], dt)?)? + 1;
    let num_states = num_uniform + 1;
    if num_states <= 0 {
        // `np.empty((num_states, 3, 3))`
        return Err(Error::Value("negative dimensions are not allowed".into()));
    }
    let num_states = num_states as usize;

    let mut out_rvws = vec![[[0.0_f64; 3]; 3]; num_states];
    let mut out_ss = vec![0.0_f64; num_states];
    let mut out_ts = vec![0.0_f64; num_states];

    out_rvws[0] = rvws[0];
    out_ss[0] = ss[0];
    out_ts[0] = ts[0];

    let mut r#ref = 0usize;
    for n in 1..num_uniform {
        let t = ts[0] + n as f64 * dt;
        while r#ref + 1 < num_events && ts[r#ref + 1] <= t {
            r#ref += 1;
        }
        let (rvw, s) = evolve_ball_motion(
            ss[r#ref].trunc() as MotionState,
            &rvws[r#ref],
            R,
            m,
            u_s,
            u_sp,
            u_r,
            g,
            t - ts[r#ref],
        )?;
        out_rvws[n as usize] = rvw;
        out_ss[n as usize] = s as f64;
        out_ts[n as usize] = t;
    }

    let last = num_states - 1;
    out_rvws[last] = rvws[num_events - 1];
    out_ss[last] = ss[num_events - 1];
    out_ts[last] = ts[num_events - 1];

    Ok((out_rvws, out_ss, out_ts))
}

/// Calculate exact ball states at arbitrary timestamps.
///
/// This function calculates the precise ball states at arbitrary timestamps by evolving
/// the ball from the nearest preceding event state using the same physics model as the
/// simulation. It provides physically accurate positions, velocities, and angular velocities
/// according to the ball's motion equations.
///
/// Args:
/// - `ball`: The Ball object containing the history and physical parameters.
/// - `timestamps`: The timestamps at which to calculate ball states. Should be in
///   ascending order and within the history's time range.
/// - `extrapolate`: If `true`, timestamps outside the history's time range will use the
///   nearest boundary state (initial or final). If `false` (Python's default), a
///   `ValueError` is raised for timestamps outside the range.
///
/// Returns the states corresponding to the given timestamps.
///
/// Errors: `ValueError` if the history is empty, the timestamps are not in ascending
/// order, or they are out of range and `extrapolate` is `false`; `IndexError` for an
/// empty list of timestamps when `extrapolate` is `false` (`timestamps[0]`).
pub fn interpolate_ball_states(
    ball: &Ball,
    timestamps: &[f64],
    extrapolate: bool,
) -> Result<Vec<BallState>> {
    let history = &ball.history;
    let params = &ball.params;

    if history.empty() {
        return Err(Error::Value("Cannot interpolate from empty history".into()));
    }

    if !diff(timestamps).iter().all(|d| *d >= 0.0) {
        return Err(Error::Value("Timestamps must be in ascending order".into()));
    }

    let (rvws, ss, ts) = (history.rvws(), history.ss(), history.ts());
    let min_time = ts[0];
    let max_time = ts[ts.len() - 1];

    if !extrapolate {
        if timestamps.is_empty() {
            return Err(Error::Index(
                "index 0 is out of bounds for axis 0 with size 0".into(),
            ));
        }
        if timestamps[0] < min_time || timestamps[timestamps.len() - 1] > max_time {
            return Err(Error::Value(format!(
                "Timestamps must be within history time range ({}, {})",
                float_repr(min_time),
                float_repr(max_time)
            )));
        }
    }

    let mut result_states = Vec::with_capacity(timestamps.len());

    for &t in timestamps {
        if t < min_time {
            result_states.push(history.get(0)?.copy());
            continue;
        } else if t > max_time {
            result_states.push(history.get(-1)?.copy());
            continue;
        }

        // The last state at or before t is the reference state to evolve from
        let idx = searchsorted(ts, t, Side::Right) as isize - 1;

        let i = idx as usize;
        if (ts[i] - t).abs() < 1e-10 {
            // The timestamp exactly matches a history state, use it directly
            result_states.push(history.get(idx)?.copy());
            continue;
        }

        let (rvw, s) = evolve_ball_motion(
            ss[i].trunc() as MotionState,
            &rvws[i],
            params.R,
            params.m,
            params.u_s,
            params.u_sp(),
            params.u_r,
            params.g,
            t - ts[i],
        )?;

        result_states.push(BallState { rvw, s, t });
    }

    Ok(result_states)
}
