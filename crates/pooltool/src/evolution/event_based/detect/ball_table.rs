//! Port of pooltool/evolution/event_based/detect/ball_table.py
//!
//! Work package C19 (see `port/packages.md`).
//!
//! Ball-table collisions: an airborne ball landing on the table plane. Only
//! detected when the engine is 3D.

use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::ball_table_collision;
use crate::evolution::event_based::cache::CollisionCache;
use crate::physics::utils::get_airborne_time;
use crate::system::datatypes::System;

/// Time until an airborne ball's bottom touches the table plane.
///
/// Returns `f64::INFINITY` if the ball is not airborne (no ball-table collision
/// can occur for any other motion state).
pub fn ball_table_collision_time(
    rvw: &[[f64; 3]; 3],
    s: constants::MotionState,
    g: f64,
    R: f64,
) -> f64 {
    if s != constants::AIRBORNE {
        return f64::INFINITY;
    }
    get_airborne_time(rvw, R, g)
}

/// Detect the next ball-table collision (airborne ball landing).
///
/// Only invoked when `EventDetector.is_3d` is true: ball-table events are a
/// 3D-only concept.
///
/// Errors: `ValueError` ("min() iterable argument is empty") when the system has
/// no balls and the cache is empty (a `System` always has its cue ball).
pub fn get_next_ball_table_event(
    shot: &System,
    collision_cache: &mut CollisionCache,
) -> Result<Event> {
    let cache = collision_cache
        .times
        .entry(EventType::BALL_TABLE)
        .or_default();

    for ball in shot.balls.values() {
        let obj_ids = vec![ball.id.clone()];
        if cache.contains_key(&obj_ids) {
            continue;
        }
        let dtau_E =
            ball_table_collision_time(&ball.state.rvw, ball.state.s, ball.params.g, ball.params.R);
        cache.insert(obj_ids, shot.t + dtau_E);
    }

    // `min(cache, key=lambda k: cache[k])`: the first of equal times wins, and a
    // NaN time only wins when it is first.
    let mut best: Option<(&Vec<String>, f64)> = None;
    for (ids, &time) in cache.iter() {
        if best.is_none_or(|(_, best_time)| time < best_time) {
            best = Some((ids, time));
        }
    }
    let Some((obj_ids, time)) = best else {
        return Err(Error::Value("min() iterable argument is empty".to_string()));
    };

    let ball = shot
        .balls
        .get(&obj_ids[0])
        .ok_or_else(|| Error::Key(format!("'{}'", obj_ids[0])))?;
    Ok(ball_table_collision(ball, time, false))
}
