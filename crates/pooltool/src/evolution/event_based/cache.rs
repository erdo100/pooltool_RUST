//! Port of pooltool/evolution/event_based/cache.py
//!
//! Work package C18 (see `port/packages.md`).
//!
//! The two caches of the event-based simulation. For practical and historical
//! reasons, events are cached differently depending on whether they are
//! collision events ([`CollisionCache`]: times, keyed by event type and the
//! ids of the objects involved) or transition events ([`TransitionCache`]:
//! the next transition event of every ball).
//!
//! Upstream registers JSON-only cattrs hooks for `CollisionCache` (the key
//! tuple becomes `"id1|id2"`); the port's [`Structure`] implementation writes
//! that layout for every format (upstream cannot write the other formats at
//! all, `SimulationSnapshotSequence` fails with a `TypeError` in msgpack).

use crate::compat::IndexMap;
use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::{AgentType, Event, EventType, Object};
use crate::events::factory::{
    null_event, rolling_spinning_transition, rolling_stationary_transition,
    sliding_rolling_transition, spinning_stationary_transition,
};
use crate::events::utils::event_type_to_ball_indices;
use crate::objects::ball::datatypes::Ball;
use crate::physics::utils::{get_roll_time, get_slide_time, get_spin_time};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, f64_of};
use crate::system::datatypes::System;

/// `_null()`: the default of `TransitionCache.transitions`,
/// `{"null": null_event(time=np.inf)}`.
pub fn _null() -> IndexMap<String, Event> {
    let mut m = IndexMap::new();
    m.insert("null".to_string(), null_event(f64::INFINITY, false));
    m
}

/// A cache for managing and retrieving the next transition events for balls.
///
/// This class maintains a dictionary of transitions, where each key is ball
/// ID, and each value is the next transition associated with that object.
///
/// Attributes:
/// - `transitions`: A dictionary mapping ball IDs to their corresponding next
///   event.
///
/// Quirk (inventory physics 1.5): [`TransitionCache::create`] has no `"null"`
/// entry but the default ([`TransitionCache::default`]) has, so the
/// `get_next` of a cache created for a system without balls raises.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionCache {
    /// Ball id to the ball's next transition event.
    pub transitions: IndexMap<String, Event>,
}

impl Default for TransitionCache {
    /// `TransitionCache()`: the `_null` factory.
    fn default() -> Self {
        TransitionCache {
            transitions: _null(),
        }
    }
}

impl TransitionCache {
    /// `TransitionCache(transitions=transitions)`.
    pub fn new(transitions: IndexMap<String, Event>) -> TransitionCache {
        TransitionCache { transitions }
    }

    /// The cached event with the smallest time (`min(..., key=time)`: the
    /// first of equal times wins; a NaN time only wins when it is first).
    ///
    /// Errors: `ValueError` ("min() iterable argument is empty") for an empty
    /// cache.
    pub fn get_next(&self) -> Result<&Event> {
        let mut it = self.transitions.values();
        let mut best = match it.next() {
            Some(event) => event,
            None => {
                return Err(Error::Value("min() iterable argument is empty".to_string()));
            }
        };
        for event in it {
            if event.time < best.time {
                best = event;
            }
        }
        Ok(best)
    }

    /// `copy()`.
    pub fn copy(&self) -> TransitionCache {
        TransitionCache {
            transitions: self
                .transitions
                .iter()
                .map(|(k, v)| (k.clone(), v.copy()))
                .collect(),
        }
    }

    /// Update the transition cache for all balls in the event: every ball
    /// agent's entry becomes the next transition of the agent's final ball.
    ///
    /// Errors: `AssertionError` when a ball agent has no final ball (the
    /// entries of earlier agents have been updated by then); the errors of
    /// [`_next_transition`].
    pub fn update(&mut self, event: &Event) -> Result<()> {
        for agent in &event.agents {
            if agent.agent_type == AgentType::BALL {
                let ball = match &agent.final_ {
                    Some(Object::Ball(ball)) => ball,
                    _ => return Err(Error::Assertion(String::new())),
                };
                let transition = _next_transition(ball)?;
                self.transitions.insert(agent.id.clone(), transition);
            }
        }
        Ok(())
    }

    /// `TransitionCache.create(shot)`: one [`_next_transition`] per ball (no
    /// `"null"` entry).
    ///
    /// Errors: those of [`_next_transition`].
    pub fn create(shot: &System) -> Result<TransitionCache> {
        let mut transitions = IndexMap::new();
        for (ball_id, ball) in &shot.balls {
            transitions.insert(ball_id.clone(), _next_transition(ball)?);
        }
        Ok(TransitionCache { transitions })
    }
}

/// The next transition event of a lone ball: the null event at infinity for a
/// ball that only a collision can change, else the transition after the
/// physics' time (`ball.state.t + dtau`).
///
/// Errors: `NotImplementedError` for a motion state that is none of the seven;
/// `ZeroDivisionError` from the time functions (zero friction).
pub fn _next_transition(ball: &Ball) -> Result<Event> {
    let s = ball.state.s;
    if s == constants::STATIONARY
        || s == constants::POCKETED
        || s == constants::AIRBORNE
        || s == constants::OFF_TABLE
    {
        // Stationary and airborne states can only be changed via collisions,
        // and pocketed and off-table states can never be changed.
        Ok(null_event(f64::INFINITY, false))
    } else if s == constants::SPINNING {
        let dtau_E = get_spin_time(
            &ball.state.rvw,
            ball.params.R,
            ball.params.u_sp(),
            ball.params.g,
        )?;
        Ok(spinning_stationary_transition(
            ball,
            ball.state.t + dtau_E,
            false,
        ))
    } else if s == constants::ROLLING {
        let dtau_E_spin = get_spin_time(
            &ball.state.rvw,
            ball.params.R,
            ball.params.u_sp(),
            ball.params.g,
        )?;
        let dtau_E_roll = get_roll_time(&ball.state.rvw, ball.params.u_r, ball.params.g)?;

        if dtau_E_spin > dtau_E_roll {
            Ok(rolling_spinning_transition(
                ball,
                ball.state.t + dtau_E_roll,
                false,
            ))
        } else {
            Ok(rolling_stationary_transition(
                ball,
                ball.state.t + dtau_E_roll,
                false,
            ))
        }
    } else if s == constants::SLIDING {
        let dtau_E = get_slide_time(
            &ball.state.rvw,
            ball.params.R,
            ball.params.u_s,
            ball.params.g,
        )?;
        Ok(sliding_rolling_transition(
            ball,
            ball.state.t + dtau_E,
            false,
        ))
    } else {
        Err(Error::NotImplemented(format!("Unknown 'ball.state.s={s}'")))
    }
}

/// A cache for storing and managing collision times between objects.
///
/// This class is used as a cache for possible future collision times. By
/// caching collision times whenever they are calculated, re-calculating them
/// during each step of the shot evolution algorithm can be avoided in many
/// instances.
///
/// It also provides functionality to invalidate cached events based on
/// realized events, ensuring that outdated data does not persist in the
/// cache. For example, if a ball-transition event for ball with ID "6" is
/// passed to [`CollisionCache::invalidate`], all cached event times involving
/// ball ID "6" are removed from the cache, since they are no longer valid.
///
/// Attributes:
/// - `times`: A dictionary where each key is an event type, and each value is
///   another dictionary mapping tuples of object IDs to their corresponding
///   collision times.
///
/// Reading a JSON file (upstream's hook) leaves the event types as plain
/// strings in Python; the port parses them into [`EventType`] and fails with
/// a `ValueError` for a name that is no event type.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CollisionCache {
    /// Event type to (object ids to time).
    pub times: IndexMap<EventType, IndexMap<Vec<String>, f64>>,
}

impl CollisionCache {
    /// `CollisionCache.create()`: an empty cache.
    pub fn create() -> CollisionCache {
        CollisionCache::default()
    }

    /// The total number of cached events.
    pub fn size(&self) -> usize {
        self.times.values().map(|cache| cache.len()).sum()
    }

    /// `copy()`.
    pub fn copy(&self) -> CollisionCache {
        CollisionCache {
            times: self.times.iter().map(|(k, v)| (*k, v.clone())).collect(),
        }
    }

    /// The ids of the balls an event involves: `event.ids[i]` for every ball
    /// index of the event type (a Python set: every id once).
    ///
    /// Errors: `KeyError` for the `none` event (no entry in
    /// `event_type_to_ball_indices`), `IndexError` when the event has fewer
    /// agents than its type has.
    pub fn _get_invalid_ball_ids(&self, event: &Event) -> Result<Vec<String>> {
        let indices = event_type_to_ball_indices(event.event_type).ok_or_else(|| {
            Error::Key(format!(
                "<EventType.{}: '{}'>",
                event.event_type.name(),
                event.event_type.value()
            ))
        })?;
        let ids = event.ids();
        let mut out: Vec<String> = Vec::new();
        for &ball_idx in indices {
            let id = ids
                .get(ball_idx)
                .ok_or_else(|| Error::Index("list index out of range".to_string()))?;
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        Ok(out)
    }

    /// Remove every cached time that involves a ball of `event`.
    ///
    /// For every cached event type whose ball indices are `{i}` or `{i, j}`,
    /// all keys whose entry at one of those positions is an invalid ball id
    /// are deleted (the order of the remaining entries is kept, and event
    /// types that become empty stay in the cache).
    ///
    /// Errors: see [`CollisionCache::_get_invalid_ball_ids`]; `IndexError`
    /// for a key shorter than the event type's ball index (a cache read from
    /// a damaged file).
    pub fn invalidate(&mut self, event: &Event) -> Result<()> {
        let invalid_ball_ids = self._get_invalid_ball_ids(event)?;

        for (event_type, event_times) in self.times.iter_mut() {
            let ball_indices = match event_type_to_ball_indices(*event_type) {
                Some(indices) if !indices.is_empty() => indices,
                _ => continue,
            };

            let mut doomed: Vec<bool> = Vec::with_capacity(event_times.len());
            for key in event_times.keys() {
                let mut hit = false;
                for &idx in ball_indices {
                    let id = key
                        .get(idx)
                        .ok_or_else(|| Error::Index("tuple index out of range".to_string()))?;
                    if invalid_ball_ids.contains(id) {
                        hit = true;
                        break;
                    }
                }
                doomed.push(hit);
            }

            let mut flags = doomed.into_iter();
            event_times.retain(|_, _| !flags.next().unwrap_or(false));
        }
        Ok(())
    }
}

/// `_unstructure_collision_cache`: `{"times": {event_type: {"id1|id2":
/// time}}}`.
impl Structure for CollisionCache {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        let times: IndexMap<String, Value> = self
            .times
            .iter()
            .map(|(event_type, event_times)| {
                let inner: IndexMap<String, Value> = event_times
                    .iter()
                    .map(|(key, value)| (key.join("|"), Value::Float(*value)))
                    .collect();
                (event_type.value().to_string(), Value::Map(inner))
            })
            .collect();
        MapBuilder::new(fmt).raw("times", Value::Map(times)).build()
    }

    /// `_structure_collision_cache`: the key strings are split at `"|"`; the
    /// values are taken as they are (numbers; Python does not even convert
    /// ints to floats).
    ///
    /// Errors: `KeyError` without `"times"`, `ValueError` for an event type
    /// that does not exist, `TypeError` for something that is no dict.
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        let data = v.as_map().ok_or_else(|| {
            Error::Type(format!("'{}' object is not subscriptable", v.type_name()))
        })?;
        let times = data
            .get("times")
            .ok_or_else(|| Error::Key("'times'".to_string()))?;
        let not_a_dict = |x: &Value| {
            Error::Attribute(format!(
                "'{}' object has no attribute 'items'",
                x.type_name()
            ))
        };
        let times = times.as_map().ok_or_else(|| not_a_dict(times))?;

        let mut out = IndexMap::new();
        for (event_type, event_times) in times {
            let event_times = event_times
                .as_map()
                .ok_or_else(|| not_a_dict(event_times))?;
            let mut inner = IndexMap::new();
            for (key, value) in event_times {
                let key: Vec<String> = key.split('|').map(str::to_string).collect();
                inner.insert(key, f64_of(value)?);
            }
            out.insert(EventType::from_value(event_type)?, inner);
        }
        Ok(CollisionCache { times: out })
    }
}

/// The default cattrs layout: `{"transitions": {ball id: Event}}`; a missing
/// `transitions` is the `_null` factory.
impl Structure for TransitionCache {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("transitions", &self.transitions)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("TransitionCache", v, fmt)?;
        Ok(TransitionCache {
            transitions: f.opt("transitions", _null)?,
        })
    }
}
