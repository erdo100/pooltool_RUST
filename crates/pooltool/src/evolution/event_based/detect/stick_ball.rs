//! Port of pooltool/evolution/event_based/detect/stick_ball.py
//!
//! Work package C19 (see `port/packages.md`).
//!
//! Stick-ball collisions: the cue strike.

use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::stick_ball_collision;
use crate::evolution::event_based::_utils::_system_has_energy;
use crate::evolution::event_based::cache::CollisionCache;
use crate::system::datatypes::System;

/// Detect the next stick-ball collision.
///
/// Stick-ball events fire only at `t = 0`, when the system is at rest, the cue
/// ball is in play, and a cue strike is queued (`V0 > 0`).
///
/// A queued strike is inferred from `V0` alone, and the default cue has
/// `V0 > 0`, so a pocketed or off-table cue ball is skipped rather than treated
/// as an error: a system whose cue ball is pocketed by an event at `t = 0` must
/// not raise.
///
/// Errors: `KeyError` when the cue ball is not among the balls (a `System`
/// validates that it is).
pub fn get_next_stick_ball_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
) -> Result<Event> {
    let cache = collision_cache
        .times
        .entry(EventType::STICK_BALL)
        .or_default();

    let obj_ids = vec![shot.cue.id.clone(), shot.cue.cue_ball_id.clone()];

    let cue_ball = shot
        .balls
        .get(&shot.cue.cue_ball_id)
        .ok_or_else(|| Error::Key(format!("'{}'", shot.cue.cue_ball_id)))?;

    if let Some(&time) = cache.get(&obj_ids) {
        return Ok(stick_ball_collision(&shot.cue, cue_ball, time, false));
    }

    let cue_ball_in_play = !constants::is_out_of_play(cue_ball.state.s);
    let time =
        if shot.t == 0.0 && cue_ball_in_play && !_system_has_energy(shot) && shot.cue.V0 > 0.0 {
            0.0
        } else {
            f64::INFINITY
        };
    cache.insert(obj_ids, time);

    Ok(stick_ball_collision(&shot.cue, cue_ball, time, false))
}
