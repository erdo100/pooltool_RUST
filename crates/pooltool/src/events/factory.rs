//! Port of pooltool/events/factory.py
//!
//! Work package C12 (see `port/packages.md`).
//!
//! Abstracted functions for easy event creation
//!
//! This submodule provides a collection of factory functions for creating Event
//! objects.
//!
//! Each function is designed to encapsulate the creation of specific types of
//! events, such as collisions between balls, collisions between balls and
//! cushions, and various transitions in the ball's state (e.g., from rolling to
//! stationary, spinning to rolling). Python's `set_initial=False` default is an
//! explicit `set_initial` parameter here.

use crate::events::datatypes::{Agent, Event, EventType};
use crate::objects::ball::datatypes::Ball;
use crate::objects::cue::datatypes::Cue;
use crate::objects::datatypes::NullObject;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment, Pocket};

/// Create a null event.
pub fn null_event(time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::NONE,
        agents: vec![Agent::from_object(&NullObject::default(), set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a ball-ball collision.
pub fn ball_ball_collision(ball1: &Ball, ball2: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::BALL_BALL,
        agents: vec![
            Agent::from_object(ball1, set_initial),
            Agent::from_object(ball2, set_initial),
        ],
        time,
        time_is_int: false,
    }
}

/// Create a ball-linear-cushion collision.
pub fn ball_linear_cushion_collision(
    ball: &Ball,
    cushion: &LinearCushionSegment,
    time: f64,
    set_initial: bool,
) -> Event {
    Event {
        event_type: EventType::BALL_LINEAR_CUSHION,
        agents: vec![
            Agent::from_object(ball, set_initial),
            Agent::from_object(cushion, set_initial),
        ],
        time,
        time_is_int: false,
    }
}

/// Create a ball-circular-cushion collision.
pub fn ball_circular_cushion_collision(
    ball: &Ball,
    cushion: &CircularCushionSegment,
    time: f64,
    set_initial: bool,
) -> Event {
    Event {
        event_type: EventType::BALL_CIRCULAR_CUSHION,
        agents: vec![
            Agent::from_object(ball, set_initial),
            Agent::from_object(cushion, set_initial),
        ],
        time,
        time_is_int: false,
    }
}

/// Create a ball-pocket collision.
pub fn ball_pocket_collision(ball: &Ball, pocket: &Pocket, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::BALL_POCKET,
        agents: vec![
            Agent::from_object(ball, set_initial),
            Agent::from_object(pocket, set_initial),
        ],
        time,
        time_is_int: false,
    }
}

/// Create a cue stick-ball collision.
pub fn stick_ball_collision(stick: &Cue, ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::STICK_BALL,
        agents: vec![
            Agent::from_object(stick, set_initial),
            Agent::from_object(ball, set_initial),
        ],
        time,
        time_is_int: false,
    }
}

/// Create a ball-off-table collision.
///
/// Note:
/// - As with [`ball_table_collision`], the table is not stored as an agent: the
///   collision changes only the ball.
pub fn ball_off_table_collision(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::BALL_OFF_TABLE,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a ball-table collision.
///
/// Note:
/// - Since information about the ball-table interaction is stored exclusively in
///   the ball (not the table), and since the table is a large composite of
///   individual objects which is costly to serialize, the table is not stored as
///   an agent of the returned event and is therefore not accepted as an argument
///   of this function.
pub fn ball_table_collision(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::BALL_TABLE,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a spinning-stationary transition.
pub fn spinning_stationary_transition(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::SPINNING_STATIONARY,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a rolling-stationary transition.
pub fn rolling_stationary_transition(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::ROLLING_STATIONARY,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a rolling-spinning transition.
pub fn rolling_spinning_transition(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::ROLLING_SPINNING,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}

/// Create a sliding-rolling transition.
pub fn sliding_rolling_transition(ball: &Ball, time: f64, set_initial: bool) -> Event {
    Event {
        event_type: EventType::SLIDING_ROLLING,
        agents: vec![Agent::from_object(ball, set_initial)],
        time,
        time_is_int: false,
    }
}
