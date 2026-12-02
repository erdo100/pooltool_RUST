//! Port of pooltool/ruleset/utils.py
//!
//! Work package C23 (see `port/packages.md`).
//!
//! Python defaults become explicit parameters (`exclude=None` is
//! `Option<&[&str]>`; `cue="cue"` is passed by the caller). Python sets whose order can be observed are [`IndexSet`]s in
//! encounter order (quirk list D7). A Python `KeyError` on `shot.balls[id]` is
//! `Error::Key`.

use crate::compat::IndexSet;
use crate::compat::numpy;
use crate::constants::{self, STATIONARY, is_on_table, is_out_of_play};
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::filter::{by_ball, by_type, filter_events, filter_type};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::ptmath;
use crate::ruleset::datatypes::ShotConstraints;
use crate::str_enum;
use crate::system::datatypes::System;

/// `shot.balls[ball_id]` (`KeyError` for an unknown id).
fn ball_of<'a>(shot: &'a System, ball_id: &str) -> Result<&'a Ball> {
    shot.balls
        .get(ball_id)
        .ok_or_else(|| Error::Key(format!("'{ball_id}'")))
}

/// `event.agents[0].id` (`IndexError` for an event without agents).
fn first_agent_id(event: &Event) -> Result<&str> {
    event
        .agents
        .first()
        .map(|a| a.id.as_str())
        .ok_or_else(|| Error::Index("tuple index out of range".to_owned()))
}

fn is_excluded(exclude: Option<&[&str]>, id: &str) -> bool {
    exclude.is_some_and(|e| e.contains(&id))
}

/// Python `int(text)` for a ball id: surrounding whitespace, an optional sign,
/// digits with single underscores between them. `ValueError` otherwise. The
/// value is an `i128` (ids beyond that range do not occur).
fn python_int(text: &str) -> Result<i128> {
    let invalid = || Error::Value(format!("invalid literal for int() with base 10: '{text}'"));
    let t = text.trim();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || !digits.chars().all(|c| c.is_ascii_digit() || c == '_')
    {
        return Err(invalid());
    }
    let cleaned: String = digits.chars().filter(|c| *c != '_').collect();
    let value: i128 = cleaned.parse().map_err(|_| invalid())?;
    Ok(if neg { -value } else { value })
}

/// Get list of ball IDs pocketed during the shot (event order, duplicates kept).
///
/// See also [`get_pocketed_ball_ids`].
pub fn get_pocketed_ball_ids_during_shot(
    shot: &System,
    exclude: Option<&[&str]>,
) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for event in filter_type(&shot.events, EventType::BALL_POCKET) {
        let id = first_agent_id(&event)?;
        if !is_excluded(exclude, id) {
            ids.push(id.to_owned());
        }
    }
    Ok(ids)
}

/// Get list of ball IDs that are in the pocketed state (by end of shot).
///
/// See also [`get_pocketed_ball_ids_during_shot`].
pub fn get_pocketed_ball_ids(shot: &System) -> Vec<String> {
    shot.balls
        .values()
        .filter(|ball| ball.state.s == constants::POCKETED)
        .map(|ball| ball.id.clone())
        .collect()
}

/// Get list of ball IDs that left the table during the shot.
///
/// A ball leaves the table by flying over the cushions, which only happens in 3D
/// simulations.
pub fn get_off_table_ball_ids_during_shot(
    shot: &System,
    exclude: Option<&[&str]>,
) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for event in filter_type(&shot.events, EventType::BALL_OFF_TABLE) {
        let id = first_agent_id(&event)?;
        if !is_excluded(exclude, id) {
            ids.push(id.to_owned());
        }
    }
    Ok(ids)
}

/// Get list of ball IDs that are pocketed or off the table (by end of shot).
pub fn get_out_of_play_ball_ids(shot: &System) -> Vec<String> {
    shot.balls
        .values()
        .filter(|ball| is_out_of_play(ball.state.s))
        .map(|ball| ball.id.clone())
        .collect()
}

/// The id of the first ball the `cue` ball hit (`None` if it hit none).
pub fn get_id_of_first_ball_hit(shot: &System, cue: &str) -> Result<Option<String>> {
    let cue_collisions = filter_events(
        &shot.events,
        vec![by_ball(cue, false), by_type(EventType::BALL_BALL)],
    )?;

    let Some(first) = cue_collisions.first() else {
        return Ok(None);
    };

    // `id1, id2 = cue_collisions[0].ids`
    let ids = first.ids();
    let [id1, id2] = <[String; 2]>::try_from(ids).map_err(|ids| {
        Error::Value(format!(
            "too many values to unpack (expected 2, got {})",
            ids.len()
        ))
    })?;
    Ok(Some(if id1 != cue { id1 } else { id2 }))
}

/// Whether a `BALL_POCKET` event exists for the ball.
pub fn is_ball_pocketed(shot: &System, ball_id: &str) -> Result<bool> {
    for event in filter_type(&shot.events, EventType::BALL_POCKET) {
        if ball_id == first_agent_id(&event)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a `BALL_OFF_TABLE` event exists for the ball.
pub fn is_ball_off_table(shot: &System, ball_id: &str) -> Result<bool> {
    for event in filter_type(&shot.events, EventType::BALL_OFF_TABLE) {
        if ball_id == first_agent_id(&event)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the ball was pocketed in the given pocket during the shot.
pub fn is_ball_pocketed_in_pocket(shot: &System, ball_id: &str, pocket_id: &str) -> Result<bool> {
    for event in filter_type(&shot.events, EventType::BALL_POCKET) {
        // `agent1, agent2 = event.ids`
        let ids = event.ids();
        let [agent1, agent2] = <[String; 2]>::try_from(ids).map_err(|ids| {
            Error::Value(format!(
                "not enough values to unpack (expected 2, got {})",
                ids.len()
            ))
        })?;
        if ball_id == agent1 && pocket_id == agent2 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the first ball the `cue` ball hit is one of `target_balls`.
pub fn is_target_group_hit_first(
    shot: &System,
    target_balls: &[String],
    cue: &str,
) -> Result<bool> {
    Ok(match get_id_of_first_ball_hit(shot, cue)? {
        Some(id) => target_balls.contains(&id),
        None => false,
    })
}

/// Place a ball at rest at the given position.
///
/// The position is not checked against the other balls; see [`spot_ball`] for a
/// placement that avoids them. Velocity, spin and `t` stay as they were (quirk
/// Q-U1).
///
/// Args:
/// - `z`: If `None`, z is set to the ball's radius. `NotImplementedError` if
///   `z > R`.
pub fn respot(shot: &mut System, ball_id: &str, x: f64, y: f64, z: Option<f64>) -> Result<()> {
    let r = ball_of(shot, ball_id)?.params.R;
    let z = z.unwrap_or(r);

    if z > r {
        return Err(Error::NotImplemented("No airborne state exists".to_owned()));
    }

    let ball = shot
        .balls
        .get_mut(ball_id)
        .ok_or_else(|| Error::Key(format!("'{ball_id}'")))?;
    ball.state.rvw[0] = [x, y, z];
    ball.state.s = STATIONARY;
    Ok(())
}

/// The y-coordinate of the head string: a quarter of the table length from the
/// head rail. The area between them is the kitchen.
pub fn head_string(shot: &System) -> Result<f64> {
    Ok(shot.table.l()? / 4.0)
}

/// Whether the ball began the shot on or beyond the head string.
pub fn is_beyond_head_string_at_start(shot: &System, ball_id: &str) -> Result<bool> {
    let y = ball_of(shot, ball_id)?.history.get(0)?.rvw[0][1];
    Ok(y >= head_string(shot)?)
}

/// The foot spot, where the rack's apex ball sits: `(w / 2, l * 3 / 4)`.
pub fn foot_spot(shot: &System) -> Result<(f64, f64)> {
    Ok((shot.table.w()? / 2.0, shot.table.l()? * 3.0 / 4.0))
}

/// The head spot, the centre of the head string: `(w / 2, l / 4)`.
pub fn head_spot(shot: &System) -> Result<(f64, f64)> {
    Ok((shot.table.w()? / 2.0, shot.table.l()? / 4.0))
}

/// The centre spot, in the middle of the table: `(w / 2, l / 2)`.
pub fn center_spot(shot: &System) -> Result<(f64, f64)> {
    Ok((shot.table.w()? / 2.0, shot.table.l()? / 2.0))
}

/// `np.array([[x, y, R]])` as the 3x3 argument of `ptmath::is_overlapping`
/// (only row 0 is read).
fn candidate_rvw(x: f64, y: f64, r: f64) -> [[f64; 3]; 3] {
    [[x, y, r], [0.0; 3], [0.0; 3]]
}

/// The id of the ball in play that `ball_id` would overlap if placed at `(x, y)`;
/// `None` if the position is free.
pub fn is_ball_occupying(shot: &System, ball_id: &str, x: f64, y: f64) -> Result<Option<String>> {
    let r = ball_of(shot, ball_id)?.params.R;
    let candidate = candidate_rvw(x, y, r);
    for ball in shot.balls.values() {
        if ball.id == ball_id || is_out_of_play(ball.state.s) {
            continue;
        }
        if ptmath::is_overlapping(&candidate, &ball.state.rvw, r, ball.params.R, 0.0) {
            return Ok(Some(ball.id.clone()));
        }
    }

    Ok(None)
}

/// Spot a ball on `spot`, or as close to it as the other balls allow.
///
/// The search runs along the long string, from the spot toward the foot rail when
/// `toward_foot_rail` is true and otherwise toward the head rail, and turns around
/// if that whole stretch is blocked. With the foot spot and `toward_foot_rail` this
/// is the procedure of WPA Rules of Play 1.5. `ValueError` if no position is free.
pub fn spot_ball(
    shot: &mut System,
    ball_id: &str,
    spot: (f64, f64),
    toward_foot_rail: bool,
) -> Result<()> {
    let r = ball_of(shot, ball_id)?.params.R;
    let (x, y_spot) = spot;

    let step = 1e-3;
    let l = shot.table.l()?;
    let up = numpy::arange(y_spot, l - r, step)?;
    let down = numpy::arange(y_spot, r, -step)?;
    let (first, second) = if toward_foot_rail {
        (&up, &down)
    } else {
        (&down, &up)
    };

    let found = {
        let others: Vec<&Ball> = shot
            .balls
            .values()
            .filter(|ball| ball.id != ball_id && !is_out_of_play(ball.state.s))
            .collect();
        let is_free = |y: f64| {
            let candidate = candidate_rvw(x, y, r);
            !others.iter().any(|other| {
                ptmath::is_overlapping(&candidate, &other.state.rvw, r, other.params.R, 0.0)
            })
        };
        first
            .iter()
            .chain(second.iter())
            .copied()
            .find(|&y| is_free(y))
    };

    match found {
        Some(y) => respot(shot, ball_id, x, y, None),
        None => Err(Error::Value(format!(
            "No room on the long string to spot ball '{ball_id}'"
        ))),
    }
}

/// Ids of the balls on the table at the start (`history[0]`) or the end
/// (`history[-1]`) of the shot, in ball order.
pub fn get_ball_ids_on_table(
    shot: &System,
    at_start: bool,
    exclude: Option<&[&str]>,
) -> Result<IndexSet<String>> {
    let history_idx: isize = if at_start { 0 } else { -1 };
    let mut ids = IndexSet::new();
    for ball in shot.balls.values() {
        if is_on_table(ball.history.get(history_idx)?.s) && !is_excluded(exclude, &ball.id) {
            ids.insert(ball.id.clone());
        }
    }
    Ok(ids)
}

str_enum! {
    /// Which state of a ball to look at.
    pub enum StateProbe {
        CURRENT = "current",
        START = "start",
        END = "end",
    }
}

/// `_probe_ball_state`: the ball's state at the probed moment. An unsimulated
/// system always gives the current state (quirk Q-U2).
fn _probe_ball_state(ball: &Ball, when: StateProbe, simulated: bool) -> Result<BallState> {
    if !simulated {
        return Ok(ball.state.clone());
    }

    match when {
        StateProbe::CURRENT => Ok(ball.state.clone()),
        StateProbe::START => ball.history.get(0),
        _ => ball.history.get(-1),
    }
}

/// Get the lowest numbered ball on the table at the probed moment.
///
/// `AssertionError` ("No numbered balls on table") if there is none; `ValueError`
/// for a non-numeric id (quirk Q-U3: ids from 10000 are never selected).
pub fn get_lowest_ball(shot: &System, when: StateProbe) -> Result<&Ball> {
    let dummy = "10000";
    let mut lowest: Option<&Ball> = None;
    let mut lowest_value = python_int(dummy)?;

    for ball in shot.balls.values() {
        if ball.id == "cue" {
            continue;
        }
        if !is_on_table(_probe_ball_state(ball, when, shot.simulated())?.s) {
            continue;
        }
        let value = python_int(&ball.id)?;
        if value < lowest_value {
            lowest = Some(ball);
            lowest_value = value;
        }
    }

    lowest.ok_or_else(|| Error::Assertion("No numbered balls on table".to_owned()))
}

/// Get the highest numbered ball on the table at the start or end of the shot.
///
/// `AssertionError` ("No numbered balls on table") if there is none.
pub fn get_highest_ball(shot: &System, at_start: bool) -> Result<&Ball> {
    let mut highest: Option<&Ball> = None;
    let mut highest_value = python_int("0")?;

    let history_idx: isize = if at_start { 0 } else { -1 };
    for ball in shot.balls.values() {
        if ball.id == "cue" {
            continue;
        }
        if !is_on_table(ball.history.get(history_idx)?.s) {
            continue;
        }
        let value = python_int(&ball.id)?;
        if value > highest_value {
            highest = Some(ball);
            highest_value = value;
        }
    }

    highest.ok_or_else(|| Error::Assertion("No numbered balls on table".to_owned()))
}

/// Whether the first ball the cue ball hit is the lowest ball at the start.
pub fn is_lowest_hit_first(shot: &System) -> Result<bool> {
    let Some(ball_id) = get_id_of_first_ball_hit(shot, "cue")? else {
        return Ok(false);
    };

    Ok(get_lowest_ball(shot, StateProbe::START)?.id == ball_id)
}

/// Ids of the balls (not in `exclude`) that hit a cushion, in event order.
pub fn balls_that_hit_cushion(shot: &System, exclude: Option<&[&str]>) -> Result<IndexSet<String>> {
    let numbered_ball_ids: Vec<String> = shot
        .balls
        .values()
        .filter(|ball| !is_excluded(exclude, &ball.id))
        .map(|ball| ball.id.clone())
        .collect();

    let cushion_events = filter_events(
        &shot.events,
        vec![
            by_type([
                EventType::BALL_LINEAR_CUSHION,
                EventType::BALL_CIRCULAR_CUSHION,
            ]),
            by_ball(numbered_ball_ids, false),
        ],
    )?;

    let mut ids = IndexSet::new();
    for event in &cushion_events {
        ids.insert(first_agent_id(event)?.to_owned());
    }
    Ok(ids)
}

/// Whether any ball-ball collision happened (any pair, not only the cue ball).
pub fn is_ball_hit(shot: &System) -> bool {
    !filter_type(&shot.events, EventType::BALL_BALL).is_empty()
}

/// Whether any ball but the cue ball was pocketed during the shot.
pub fn is_numbered_ball_pocketed(shot: &System) -> Result<bool> {
    Ok(!get_pocketed_ball_ids_during_shot(shot, Some(&["cue"]))?.is_empty())
}

/// True if the shot need not be called, or both calls are set.
pub fn is_shot_called_if_required(shot_constraints: &ShotConstraints) -> bool {
    if !shot_constraints.call_shot {
        return true;
    }

    !(shot_constraints.ball_call.is_none() || shot_constraints.pocket_call.is_none())
}
