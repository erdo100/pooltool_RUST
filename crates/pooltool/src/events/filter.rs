//! Port of pooltool/events/filter.py
//!
//! Work package C12 (see `port/packages.md`).
//!
//! A [`FilterFunc`] is a function from a list of events to a filtered list.
//! `by_type`, `by_ball` and `by_time` build one; `filter_events` chains them.
//! Python accepts a single value or a list for `types` and `ball_ids`; the
//! traits [`IntoEventTypes`] and [`IntoBallIds`] accept both here.

use crate::error::{Error, Result};
use crate::events::datatypes::{AgentType, Event, EventType};

/// `FilterFunc = Callable[[list[Event]], list[Event]]`. Only `by_time` can fail
/// (`ValueError` for a list that is not chronological).
pub type FilterFunc = Box<dyn Fn(&[Event]) -> Result<Vec<Event>> + Send + Sync>;

/// One event type or a list of them (`EventType | list[EventType]`).
pub trait IntoEventTypes {
    /// The list form.
    fn into_event_types(self) -> Vec<EventType>;
}

impl IntoEventTypes for EventType {
    fn into_event_types(self) -> Vec<EventType> {
        vec![self]
    }
}
impl IntoEventTypes for Vec<EventType> {
    fn into_event_types(self) -> Vec<EventType> {
        self
    }
}
impl IntoEventTypes for &[EventType] {
    fn into_event_types(self) -> Vec<EventType> {
        self.to_vec()
    }
}
impl<const N: usize> IntoEventTypes for [EventType; N] {
    fn into_event_types(self) -> Vec<EventType> {
        self.to_vec()
    }
}

/// One ball ID or a list of them (`str | list[str]`).
pub trait IntoBallIds {
    /// The list form.
    fn into_ball_ids(self) -> Vec<String>;
}

impl IntoBallIds for &str {
    fn into_ball_ids(self) -> Vec<String> {
        vec![self.to_string()]
    }
}
impl IntoBallIds for String {
    fn into_ball_ids(self) -> Vec<String> {
        vec![self]
    }
}
impl IntoBallIds for &String {
    fn into_ball_ids(self) -> Vec<String> {
        vec![self.clone()]
    }
}
impl IntoBallIds for Vec<String> {
    fn into_ball_ids(self) -> Vec<String> {
        self
    }
}
impl IntoBallIds for Vec<&str> {
    fn into_ball_ids(self) -> Vec<String> {
        self.into_iter().map(str::to_string).collect()
    }
}
impl IntoBallIds for &[String] {
    fn into_ball_ids(self) -> Vec<String> {
        self.to_vec()
    }
}
impl IntoBallIds for &[&str] {
    fn into_ball_ids(self) -> Vec<String> {
        self.iter().map(|s| s.to_string()).collect()
    }
}
impl<const N: usize> IntoBallIds for [&str; N] {
    fn into_ball_ids(self) -> Vec<String> {
        self.iter().map(|s| s.to_string()).collect()
    }
}

/// Returns a function that filters events based on event type.
///
/// Args:
/// - `types`: Event type(s) you want to include in your result. All others will
///   be filtered.
///
/// Returns a function that when passed a list of events, returns a filtered list
/// containing only events matching the passed event type(s).
pub fn by_type(types: impl IntoEventTypes) -> FilterFunc {
    let types = types.into_event_types();
    Box::new(move |events: &[Event]| Ok(select_type(events, &types)))
}

fn select_type(events: &[Event], types: &[EventType]) -> Vec<Event> {
    let mut new: Vec<Event> = Vec::new();
    for event in events {
        if types.contains(&event.event_type) {
            new.push(event.clone());
        }
    }

    new
}

/// Returns a function that filters events based on ball IDs.
///
/// Args:
/// - `ball_ids`: A collection of ball IDs.
/// - `keep_nonevent`: Retain non-events (`EventType::NONE`).
///
/// Returns a function that when passed a list of events, returns a filtered list
/// containing only events that involve balls matching the passed ball ID(s).
pub fn by_ball(ball_ids: impl IntoBallIds, keep_nonevent: bool) -> FilterFunc {
    let ball_ids = ball_ids.into_ball_ids();
    Box::new(move |events: &[Event]| Ok(select_ball(events, &ball_ids, keep_nonevent)))
}

fn select_ball(events: &[Event], ball_ids: &[String], keep_nonevent: bool) -> Vec<Event> {
    let mut new: Vec<Event> = Vec::new();
    for event in events {
        if keep_nonevent && event.event_type == EventType::NONE {
            new.push(event.clone());
        } else {
            for agent in &event.agents {
                if ball_ids.contains(&agent.id) && agent.agent_type == AgentType::BALL {
                    new.push(event.clone());
                    break;
                }
            }
        }
    }

    new
}

/// Returns a function that filter events with respect to a time cutoff.
///
/// Args:
/// - `t`: The cutoff time for filtering events.
/// - `after`: If true, return events after time `t` (non-inclusive). If false,
///   return events before time `t` (non-inclusive).
///
/// Returns a function that when passed a list of events, returns a filtered list
/// containing only events before or after the cutoff time, non-inclusive. The
/// function fails with `ValueError("Event lists must be chronological")` if
/// the list is not sorted by time.
///
/// Upstream checks `events == sorted(events, key=time)`; for times that are
/// not NaN that is "no event is earlier than its predecessor", which is what
/// the port tests (it does not reproduce Python's `sorted` on NaN times).
pub fn by_time(t: f64, after: bool) -> FilterFunc {
    Box::new(move |events: &[Event]| {
        if events.windows(2).any(|w| w[1].time < w[0].time) {
            return Err(Error::Value("Event lists must be chronological".into()));
        }

        let mut new: Vec<Event> = Vec::new();
        for event in events {
            if (after && event.time > t) || (!after && event.time < t) {
                new.push(event.clone());
            }
        }

        Ok(new)
    })
}

/// `_chain(*funcs)`: apply the functions one after the other.
pub(crate) fn _chain(funcs: Vec<FilterFunc>) -> FilterFunc {
    Box::new(move |events: &[Event]| {
        let mut result: Vec<Event> = events.to_vec();
        for f in &funcs {
            result = f(&result)?;
        }
        Ok(result)
    })
}

/// Filter events using multiple criteria.
///
/// A convenient way to filter based multiple filtering criteria.
///
/// Args:
/// - `events`: A list of chronological events.
/// - `funcs`: Functions that take a list of events as input and give a subset of
///   that list as output (`by_type`, `by_ball`, `by_time`).
///
/// Returns a filtered event list containing only events passing the supplied
/// criteria.
pub fn filter_events(events: &[Event], funcs: Vec<FilterFunc>) -> Result<Vec<Event>> {
    _chain(funcs)(events)
}

/// Filter events based on event type.
///
/// Args:
/// - `events`: A list of chronological events.
/// - `types`: Event type(s) you want to include in your result. All others will
///   be filtered.
pub fn filter_type(events: &[Event], types: impl IntoEventTypes) -> Vec<Event> {
    select_type(events, &types.into_event_types())
}

/// Filter events based on ball IDs.
///
/// Args:
/// - `events`: A list of chronological events.
/// - `ball_ids`: A collection of ball IDs.
/// - `keep_nonevent`: Retain non-events (`EventType::NONE`).
pub fn filter_ball(
    events: &[Event],
    ball_ids: impl IntoBallIds,
    keep_nonevent: bool,
) -> Vec<Event> {
    select_ball(events, &ball_ids.into_ball_ids(), keep_nonevent)
}

/// Filter events with respect to a time cutoff.
///
/// Args:
/// - `events`: A list of chronological events.
/// - `t`: The cutoff time for filtering events.
/// - `after`: If true, return events after time `t` (non-inclusive). If false,
///   return events before time `t` (non-inclusive).
pub fn filter_time(events: &[Event], t: f64, after: bool) -> Result<Vec<Event>> {
    by_time(t, after)(events)
}
