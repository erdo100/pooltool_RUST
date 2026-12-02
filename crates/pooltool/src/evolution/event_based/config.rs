//! Port of pooltool/evolution/event_based/config.py
//!
//! Work package C18 (see `port/packages.md`).

use std::sync::LazyLock;

use crate::compat::IndexSet;
use crate::events::datatypes::EventType;

/// `INCLUDED_EVENTS`: the event types that `simulate` resolves by default
/// (all twelve). A Python set that is only tested for membership; the order
/// here is the declaration order of [`EventType`].
pub static INCLUDED_EVENTS: LazyLock<IndexSet<EventType>> = LazyLock::new(|| {
    IndexSet::from([
        EventType::NONE,
        EventType::BALL_BALL,
        EventType::BALL_LINEAR_CUSHION,
        EventType::BALL_CIRCULAR_CUSHION,
        EventType::BALL_POCKET,
        EventType::BALL_TABLE,
        EventType::BALL_OFF_TABLE,
        EventType::STICK_BALL,
        EventType::SPINNING_STATIONARY,
        EventType::ROLLING_STATIONARY,
        EventType::ROLLING_SPINNING,
        EventType::SLIDING_ROLLING,
    ])
});
