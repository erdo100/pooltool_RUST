//! Port of pooltool/evolution/event_based/detect/detector.py
//!
//! Work package C22 (see `port/packages.md`).
//!
//! [`EventDetector`] asks every per-event-type detector for its next event and
//! returns the soonest; exact ties are broken by [`_get_event_priority`].

use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::null_event;
use crate::evolution::event_based::cache::{CollisionCache, TransitionCache};
use crate::evolution::event_based::detect::ball_ball::get_next_ball_ball_event;
use crate::evolution::event_based::detect::ball_cushion::{
    get_next_ball_circular_cushion_event, get_next_ball_linear_cushion_event,
};
use crate::evolution::event_based::detect::ball_off_table::get_next_ball_off_table_event;
use crate::evolution::event_based::detect::ball_pocket::get_next_ball_pocket_event;
use crate::evolution::event_based::detect::ball_table::get_next_ball_table_event;
use crate::evolution::event_based::detect::stick_ball::get_next_stick_ball_event;
use crate::objects::ball::datatypes::Ball;
use crate::physics::utils::get_ball_energy;
use crate::ptmath;
use crate::system::datatypes::System;

/// `shot.balls[ball_id]`: `KeyError` (message: the repr of the key) for an id
/// the system does not have.
fn ball_of<'a>(shot: &'a System, ball_id: &str) -> Result<&'a Ball> {
    shot.balls
        .get(ball_id)
        .ok_or_else(|| Error::Key(format!("'{ball_id}'")))
}

/// The mechanical energy of the event's first ball (`get_ball_energy` of its
/// current state). `event.ids[0]`: `IndexError` for an event without agents.
fn first_ball_energy(event: &Event, shot: &System) -> Result<f64> {
    let ids = event.ids();
    let id = ids
        .first()
        .ok_or_else(|| Error::Index("tuple index out of range".to_string()))?;
    let ball = ball_of(shot, id)?;
    Ok(get_ball_energy(
        &ball.state.rvw,
        ball.params.R,
        ball.params.m,
        ball.params.g,
    ))
}

/// Compute priority for an event to resolve ties among simultaneous events.
///
/// Returns a tuple (tier, energy) where:
/// - Lower tier = higher priority
/// - Higher energy = higher priority within the same tier
///
/// Priority tiers:
/// - Tier 1: STICK_BALL (always first)
/// - Tier 2: Transitions and BALL_POCKET (can resolve without affecting others)
/// - Tier 3: BALL_OFF_TABLE (likewise, but a ball leaving the table through a
///   pocket at the same instant is pocketed, so it ranks below BALL_POCKET)
/// - Tier 4: BALL_BALL, ball-cushion collisions, and BALL_TABLE
///
/// BALL_TABLE sits with the collisions rather than in tier 2 because a landing
/// changes the ball's velocity, and so would change the outcome of any collision
/// the ball has at the same instant. Within tier 4, two events on the same ball
/// have equal energy and their order is left to the candidate list; this is safe
/// because resolving either event invalidates the other, which is then recomputed
/// from the new state and resolved when it is next due. Simultaneous impacts have
/// no single physical order, so the simulation only promises that both are
/// resolved.
///
/// The energy of a single-ball event is that ball's mechanical energy. The energy
/// of a BALL_BALL event is the kinetic energy of the pair's relative motion,
/// `0.5 * mu * |v1 - v2|^2` with `mu` the reduced mass, which is the energy
/// available to the collision.
///
/// Errors: `KeyError` for an agent id that the system does not have;
/// `IndexError` for an event without agents; `ValueError` for a ball-ball
/// event that does not have two agents.
pub fn _get_event_priority(event: &Event, shot: &System) -> Result<(i64, f64)> {
    let event_type = event.event_type;

    if event_type == EventType::NONE {
        return Ok((99, 0.0));
    }

    if event_type == EventType::STICK_BALL {
        // plain Python `float ** 2`: the C library's `pow(V0, 2.0)`
        return Ok((1, shot.cue.V0.powf(2.0)));
    }

    if event_type == EventType::BALL_POCKET {
        return Ok((2, first_ball_energy(event, shot)?));
    }

    if event_type == EventType::BALL_OFF_TABLE {
        return Ok((3, first_ball_energy(event, shot)?));
    }

    if event_type.is_transition() {
        return Ok((2, first_ball_energy(event, shot)?));
    }

    if event_type == EventType::BALL_BALL {
        // `ball1_id, ball2_id = event.ids`
        let ids = event.ids();
        if ids.len() > 2 {
            return Err(Error::Value(
                "too many values to unpack (expected 2)".to_string(),
            ));
        }
        if ids.len() < 2 {
            return Err(Error::Value(format!(
                "not enough values to unpack (expected 2, got {})",
                ids.len()
            )));
        }
        let ball1 = ball_of(shot, &ids[0])?;
        let ball2 = ball_of(shot, &ids[1])?;
        let (m1, m2) = (ball1.params.m, ball2.params.m);
        let reduced_mass = m1 * m2 / (m1 + m2);
        let v1 = ball1.state.rvw[1];
        let v2 = ball2.state.rvw[1];
        let dv = [v1[0] - v2[0], v1[1] - v2[1], v1[2] - v2[2]];
        let energy = 0.5 * reduced_mass * ptmath::squared_norm3d(&dv);
        return Ok((4, energy));
    }

    if event_type == EventType::BALL_LINEAR_CUSHION
        || event_type == EventType::BALL_CIRCULAR_CUSHION
        || event_type == EventType::BALL_TABLE
    {
        return Ok((4, first_ball_energy(event, shot)?));
    }

    Ok((99, 0.0))
}

/// Orchestrates per-event-type detection.
///
/// The 2D-vs-3D branching for forked event types happens here, in
/// [`EventDetector::get_next_event`]. The per-event-type `get_next_*_event`
/// functions are each mode-pure.
///
/// Attributes:
/// - `is_3d`: Whether to dispatch to 3D detection variants. Set by
///   `SimulationEngine` at construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventDetector {
    pub is_3d: bool,
}

impl EventDetector {
    /// `EventDetector(is_3d=is_3d)`.
    pub fn new(is_3d: bool) -> EventDetector {
        EventDetector { is_3d }
    }

    /// `EventDetector.default()`.
    pub fn default_detector() -> EventDetector {
        EventDetector::default()
    }

    /// Return the soonest event across all event types.
    ///
    /// If multiple events occur at the same time, ties are broken by
    /// [`_get_event_priority`]. Python's keyword arguments `transition_cache`
    /// and `collision_cache` default to `None`, which builds a fresh cache.
    ///
    /// Errors: those of the transition cache and of the per-type detectors;
    /// `ValueError` ("min() iterable argument is empty") when the minimum
    /// time is NaN (no candidate has exactly that time).
    pub fn get_next_event(
        &self,
        shot: &System,
        transition_cache: Option<&TransitionCache>,
        collision_cache: Option<&mut CollisionCache>,
    ) -> Result<Event> {
        let created_transition_cache;
        let transition_cache = match transition_cache {
            Some(cache) => cache,
            None => {
                created_transition_cache = TransitionCache::create(shot)?;
                &created_transition_cache
            }
        };
        let mut created_collision_cache;
        let collision_cache = match collision_cache {
            Some(cache) => cache,
            None => {
                created_collision_cache = CollisionCache::create();
                &mut created_collision_cache
            }
        };

        let mut candidates: Vec<Event> = Vec::new();

        // Stick-ball collisions only occur at t=0 (shot initiation), so we skip
        // this check after the first timestep as an optimization. Other collision
        // types are always checked because they can occur at any time during
        // simulation. Note: even at t=0, we still call the remaining detection
        // functions to fully populate the collision cache, which is needed by
        // debug/introspection tools.
        if shot.t == 0.0 {
            candidates.push(get_next_stick_ball_event(shot, collision_cache)?);
        }

        candidates.push(transition_cache.get_next()?.clone());
        candidates.push(get_next_ball_linear_cushion_event(
            shot,
            collision_cache,
            self.is_3d,
        )?);
        candidates.push(get_next_ball_circular_cushion_event(
            shot,
            collision_cache,
        )?);
        candidates.push(get_next_ball_pocket_event(shot, collision_cache)?);
        candidates.push(get_next_ball_ball_event(
            shot,
            collision_cache,
            self.is_3d,
        )?);
        if self.is_3d {
            candidates.push(get_next_ball_table_event(shot, collision_cache)?);
            candidates.push(get_next_ball_off_table_event(shot, collision_cache)?);
        }

        // `min(event.time for event in candidates)`: the first of equal values
        // wins, a NaN only wins when it is first.
        let mut min_time = candidates[0].time;
        for event in &candidates[1..] {
            if event.time < min_time {
                min_time = event.time;
            }
        }

        if min_time == f64::INFINITY {
            return Ok(null_event(f64::INFINITY, false));
        }

        let mut simultaneous: Vec<Event> = candidates
            .into_iter()
            .filter(|e| e.time == min_time)
            .collect();

        if simultaneous.len() == 1 {
            return Ok(simultaneous.remove(0));
        }

        // `min(simultaneous, key=sort_key)` with `sort_key = (tier, -energy)`:
        // tuples compare by the first differing element; the first of equal
        // keys wins and a NaN energy never compares less.
        if simultaneous.is_empty() {
            return Err(Error::Value("min() iterable argument is empty".to_string()));
        }
        let mut keys: Vec<(i64, f64)> = Vec::with_capacity(simultaneous.len());
        for event in &simultaneous {
            let (tier, energy) = _get_event_priority(event, shot)?;
            keys.push((tier, -energy));
        }
        let mut best = 0;
        for i in 1..keys.len() {
            let (a, b) = (keys[i], keys[best]);
            let less = if a.0 != b.0 { a.0 < b.0 } else { a.1 < b.1 };
            if less {
                best = i;
            }
        }
        Ok(simultaneous.swap_remove(best))
    }
}
