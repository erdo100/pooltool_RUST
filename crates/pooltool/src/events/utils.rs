//! Port of pooltool/events/utils.py
//!
//! Work package C12 (see `port/packages.md`).

use std::sync::LazyLock;

use crate::compat::IndexMap;
use crate::events::datatypes::EventType;

/// `event_type_to_ball_indices: dict[EventType, set[int]]`: which agents of an
/// event of this type are balls. The Python sets hold small ints, whose
/// iteration order is ascending; the lists here are ascending too.
pub static EVENT_TYPE_TO_BALL_INDICES: LazyLock<IndexMap<EventType, &'static [usize]>> =
    LazyLock::new(|| {
        let mut m: IndexMap<EventType, &'static [usize]> = IndexMap::new();
        m.insert(EventType::BALL_BALL, &[0, 1]);
        m.insert(EventType::BALL_LINEAR_CUSHION, &[0]);
        m.insert(EventType::BALL_CIRCULAR_CUSHION, &[0]);
        m.insert(EventType::BALL_POCKET, &[0]);
        m.insert(EventType::STICK_BALL, &[1]);
        m.insert(EventType::BALL_TABLE, &[0]);
        m.insert(EventType::BALL_OFF_TABLE, &[0]);
        m.insert(EventType::SPINNING_STATIONARY, &[0]);
        m.insert(EventType::ROLLING_STATIONARY, &[0]);
        m.insert(EventType::ROLLING_SPINNING, &[0]);
        m.insert(EventType::SLIDING_ROLLING, &[0]);
        m
    });

/// `event_type_to_ball_indices.get(event_type)`; `None` for `EventType::NONE`
/// (where Python's `[]` lookup would raise `KeyError`).
pub fn event_type_to_ball_indices(event_type: EventType) -> Option<&'static [usize]> {
    EVENT_TYPE_TO_BALL_INDICES.get(&event_type).copied()
}
