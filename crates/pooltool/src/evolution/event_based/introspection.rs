//! Port of pooltool/evolution/event_based/introspection.py
//!
//! Work package C22 (see `port/packages.md`).
//!
//! Event-based simulation introspection tools.
//!
//! This module provides utilities for capturing and analyzing simulation state at each
//! step of event-based pool simulations. It enables detailed inspection of system states,
//! events, and collision caches throughout simulation execution.
//!
//! The primary use case is debugging and understanding simulation behavior by examining:
//! - System state before evolution (pre_evolve)
//! - System state after time evolution but before collision resolution (post_evolve)
//! - System state after collision resolution (post_resolve)
//! - All prospective events considered at each step
//! - Collision and transition caches at each step
//!
//! Key components:
//! - [`SimulationSnapshot`]: Captures complete state at a single simulation step
//! - [`SimulationSnapshotSequence`]: Collection of snapshots across entire simulation
//! - [`simulate_with_snapshots`]: Runs simulation while capturing snapshots

use std::path::{Path, PathBuf};

use crate::compat::{IndexMap, IndexSet};
use crate::error::{Error, Result};
use crate::events::datatypes::{AgentType, Event, EventType};
use crate::events::factory::{
    ball_ball_collision, ball_circular_cushion_collision, ball_linear_cushion_collision,
    ball_off_table_collision, ball_pocket_collision, ball_table_collision, stick_ball_collision,
};
use crate::evolution::engine::SimulationEngine;
use crate::evolution::event_based::cache::{CollisionCache, TransitionCache};
use crate::evolution::event_based::config::INCLUDED_EVENTS;
use crate::evolution::event_based::simulate::{_SimulationState, default_engine};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, conversion};
use crate::system::datatypes::System;

/// `KeyError` of `mapping[key]`: the message is the repr of the key.
fn key_error(key: &str) -> Error {
    Error::Key(format!("'{key}'"))
}

/// `a, b = key`: `ValueError` unless the tuple has exactly `N` elements.
fn unpack<const N: usize>(key: &[String]) -> Result<&[String; N]> {
    key.try_into().map_err(|_| {
        if key.len() > N {
            Error::Value(format!("too many values to unpack (expected {N})"))
        } else {
            Error::Value(format!(
                "not enough values to unpack (expected {N}, got {})",
                key.len()
            ))
        }
    })
}

/// The events of a collision cache as they would be detected: every cached
/// time with the objects it belongs to, in the order ball-ball, linear
/// cushion, circular cushion, pocket, stick-ball, ball-table, ball-off-table.
///
/// Errors: `ValueError` for a cache key with the wrong number of ids,
/// `KeyError` for an id the system does not have.
pub fn _get_collision_events_from_cache(
    system: &System,
    cache: &CollisionCache,
) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    let ball = |id: &str| system.balls.get(id).ok_or_else(|| key_error(id));

    if let Some(times) = cache.times.get(&EventType::BALL_BALL) {
        for (key, time) in times {
            let [ball1_id, ball2_id] = unpack::<2>(key)?;
            events.push(ball_ball_collision(
                ball(ball1_id)?,
                ball(ball2_id)?,
                *time,
                false,
            ));
        }
    }

    if let Some(times) = cache.times.get(&EventType::BALL_LINEAR_CUSHION) {
        for (key, time) in times {
            let [ball_id, cushion_id] = unpack::<2>(key)?;
            let cushion = system
                .table
                .cushion_segments
                .linear
                .get(cushion_id.as_str())
                .ok_or_else(|| key_error(cushion_id))?;
            events.push(ball_linear_cushion_collision(
                ball(ball_id)?,
                cushion,
                *time,
                false,
            ));
        }
    }

    if let Some(times) = cache.times.get(&EventType::BALL_CIRCULAR_CUSHION) {
        for (key, time) in times {
            let [ball_id, cushion_id] = unpack::<2>(key)?;
            let cushion = system
                .table
                .cushion_segments
                .circular
                .get(cushion_id.as_str())
                .ok_or_else(|| key_error(cushion_id))?;
            events.push(ball_circular_cushion_collision(
                ball(ball_id)?,
                cushion,
                *time,
                false,
            ));
        }
    }

    if let Some(times) = cache.times.get(&EventType::BALL_POCKET) {
        for (key, time) in times {
            let [ball_id, pocket_id] = unpack::<2>(key)?;
            let pocket = system
                .table
                .pockets
                .get(pocket_id.as_str())
                .ok_or_else(|| key_error(pocket_id))?;
            events.push(ball_pocket_collision(ball(ball_id)?, pocket, *time, false));
        }
    }

    if let Some(times) = cache.times.get(&EventType::STICK_BALL) {
        for (key, time) in times {
            let [_cue_id, ball_id] = unpack::<2>(key)?;
            events.push(stick_ball_collision(
                &system.cue,
                ball(ball_id)?,
                *time,
                false,
            ));
        }
    }

    if let Some(times) = cache.times.get(&EventType::BALL_TABLE) {
        for (key, time) in times {
            let [ball_id] = unpack::<1>(key)?;
            events.push(ball_table_collision(ball(ball_id)?, *time, false));
        }
    }

    if let Some(times) = cache.times.get(&EventType::BALL_OFF_TABLE) {
        for (key, time) in times {
            let [ball_id] = unpack::<1>(key)?;
            events.push(ball_off_table_collision(ball(ball_id)?, *time, false));
        }
    }

    Ok(events)
}

/// A stable sort by event time with Python's `<` (a NaN time is never less
/// than anything and nothing is less than it).
fn sort_by_time(events: Vec<Event>) -> Vec<Event> {
    let mut sorted: Vec<Event> = Vec::with_capacity(events.len());
    for event in events {
        // insert after the last element that is not greater than `event`
        // `not (event.time < e.time)`: NaN must not compare as `>=`
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let pos = sorted.partition_point(|e| !(event.time < e.time));
        sorted.insert(pos, event);
    }
    sorted
}

/// The state of the simulation at one step: the system before the step, the
/// event the step selected, and the caches and engine of the step.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationSnapshot {
    pub step_number: i64,
    pub system: System,
    pub next_event: Event,
    pub collision_cache: CollisionCache,
    pub transition_cache: TransitionCache,
    pub engine: SimulationEngine,
}

impl SimulationSnapshot {
    /// Get all prospective events.
    ///
    /// Returns all cached collision and transition events that were possible at the
    /// given step, sorted by time. These events are "prospective" - they have been
    /// detected but not yet resolved, so their agents' initial and final states are
    /// None.
    ///
    /// A prospective event becomes resolved when it is selected as the next event to
    /// occur and the physics engine processes it via `resolver.resolve()`, which sets
    /// the initial and final states of the agents involved.
    ///
    /// Errors: those of [`_get_collision_events_from_cache`].
    pub fn get_prospective_events(&self) -> Result<Vec<Event>> {
        let mut events = _get_collision_events_from_cache(&self.system, &self.collision_cache)?;

        for event in self.transition_cache.transitions.values() {
            events.push(event.clone());
        }

        Ok(sort_by_time(events))
    }

    /// Returns a copy of the system state.
    pub fn pre_evolve_system(&self) -> Result<System> {
        self.system.copy()
    }

    /// The system evolved to the time of `event`, before the event is resolved.
    ///
    /// Errors: those of `System::copy` and `_SimulationState::evolve`.
    pub fn post_evolve_system(&self, event: &Event) -> Result<System> {
        let mut system = self.pre_evolve_system()?;
        let dt = event.time - system.t;
        _SimulationState::evolve(&mut system, dt)?;
        system.t += dt;
        Ok(system)
    }

    /// The system after `event` is evolved to and resolved with the engine of
    /// the snapshot, its history updated.
    ///
    /// Python resolves the passed event object itself (its agents get their
    /// `initial` and `final` states); the event is cloned here, and the system
    /// holds the resolved clone.
    ///
    /// Errors: those of [`SimulationSnapshot::post_evolve_system`], of the
    /// resolver and of the history.
    pub fn post_resolve_system(&self, event: &Event) -> Result<System> {
        let mut system = self.post_evolve_system(event)?;
        let mut event = event.clone();
        self.engine.resolver.resolve(&mut system, &mut event)?;
        system._update_history(event)?;
        Ok(system)
    }
}

/// The layout of the cattrs converter: the six fields in declaration order.
impl Structure for SimulationSnapshot {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("step_number", &self.step_number)
            .field("system", &self.system)
            .field("next_event", &self.next_event)
            .field("collision_cache", &self.collision_cache)
            .field("transition_cache", &self.transition_cache)
            .field("engine", &self.engine)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("SimulationSnapshot", v, fmt)?;
        Ok(SimulationSnapshot {
            step_number: f.req("step_number")?,
            system: f.req("system")?,
            next_event: f.req("next_event")?,
            collision_cache: f.req("collision_cache")?,
            transition_cache: f.req("transition_cache")?,
            engine: f.req("engine")?,
        })
    }
}

/// The snapshots of a whole simulation and the engine that ran it.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationSnapshotSequence {
    pub steps: Vec<SimulationSnapshot>,
    pub engine: SimulationEngine,
}

impl SimulationSnapshotSequence {
    /// `SimulationSnapshotSequence(engine=engine)`; `None` is the attrs
    /// default factory, `SimulationEngine()`.
    ///
    /// Errors: those of `SimulationEngine()`.
    pub fn new(engine: Option<SimulationEngine>) -> Result<SimulationSnapshotSequence> {
        let engine = match engine {
            Some(engine) => engine,
            None => SimulationEngine::default_engine()?,
        };
        Ok(SimulationSnapshotSequence {
            steps: Vec::new(),
            engine,
        })
    }

    /// Append a snapshot.
    pub fn add(&mut self, snapshot: SimulationSnapshot) {
        self.steps.push(snapshot);
    }

    /// `len(sequence)`.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// `len(sequence) == 0`.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// `sequence[index]` (a negative index counts from the end).
    ///
    /// Errors: `IndexError` ("list index out of range").
    pub fn get(&self, index: isize) -> Result<&SimulationSnapshot> {
        let len = self.steps.len() as isize;
        let idx = if index < 0 { index + len } else { index };
        if idx < 0 || idx >= len {
            return Err(Error::Index("list index out of range".to_string()));
        }
        Ok(&self.steps[idx as usize])
    }

    /// Write the sequence; the format is taken from the suffix (`.json` or
    /// `.msgpack`).
    ///
    /// Errors: those of `conversion.unstructure_to`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        let path = path.as_ref();
        conversion().unstructure_to(self, path, None)?;
        Ok(path.to_path_buf())
    }

    /// Read a sequence written by [`SimulationSnapshotSequence::save`].
    ///
    /// Errors: those of `conversion.structure_from`.
    pub fn load(path: impl AsRef<Path>) -> Result<SimulationSnapshotSequence> {
        conversion().structure_from(path, None)
    }
}

/// The layout of the cattrs converter: `{"steps": [..], "engine": {..}}`; a
/// missing `steps` is empty and a missing `engine` the default engine.
impl Structure for SimulationSnapshotSequence {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("steps", &self.steps)
            .field("engine", &self.engine)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("SimulationSnapshotSequence", v, fmt)?;
        let steps: Vec<SimulationSnapshot> = f.opt("steps", Vec::new)?;
        let engine: Option<SimulationEngine> = if f.has("engine") {
            Some(f.req("engine")?)
        } else {
            None
        };
        let mut sequence =
            SimulationSnapshotSequence::new(engine).map_err(|e| f.validation_error(e))?;
        sequence.steps = steps;
        Ok(sequence)
    }
}

/// The keyword arguments of [`simulate_with_snapshots`]; `Default` holds the
/// Python defaults.
#[derive(Debug, Clone)]
pub struct SimulateWithSnapshotsOptions<'a> {
    /// If set, the sequence is written there after every step.
    pub output_path: Option<PathBuf>,
    /// `None` is the default engine.
    pub engine: Option<&'a SimulationEngine>,
    pub t_final: Option<f64>,
    pub include: IndexSet<EventType>,
    pub max_events: i64,
}

impl Default for SimulateWithSnapshotsOptions<'_> {
    fn default() -> Self {
        SimulateWithSnapshotsOptions {
            output_path: None,
            engine: None,
            t_final: None,
            include: INCLUDED_EVENTS.clone(),
            max_events: 0,
        }
    }
}

/// Simulate a copy of `shot` like `simulate` does and capture a snapshot of
/// every step.
///
/// Returns the simulated system and the snapshots. The snapshot of a step holds
/// the system as it was before the step, the event the step selected (resolved),
/// the caches as they were when the event was detected and the engine.
///
/// Quirk (aliasing): Python's `TransitionCache.copy()` copies its events with
/// `Event.copy()`, which is `attrs.evolve`: the copy shares the agents of the
/// original, and `resolve` fills agents in place. A transition that is cached
/// at step `n` and resolved at step `m >= n` therefore shows its `initial` and
/// `final` states in the snapshots of every step in between (the oracle's
/// `snapshot_sequence_example.json` has them). The port keeps track of which
/// cached event is which and fills the agents into the earlier snapshots when
/// the event is resolved.
///
/// Errors: those of `simulate` and of the snapshot file.
pub fn simulate_with_snapshots(
    shot: &System,
    options: &SimulateWithSnapshotsOptions,
) -> Result<(System, SimulationSnapshotSequence)> {
    let engine = match options.engine {
        Some(engine) => engine,
        None => default_engine()?,
    };

    let mut shot = shot.copy()?;
    let mut snapshot_sequence;
    {
        let mut sim = _SimulationState::new(
            &mut shot,
            engine,
            options.t_final,
            options.include.clone(),
            options.max_events,
        )?;
        sim.init()?;

        snapshot_sequence = SimulationSnapshotSequence::new(Some(engine.clone()))?;

        // identity of the cached transition events (see the aliasing quirk above)
        let mut next_serial: u64 = 0;
        let mut serials: IndexMap<String, u64> = IndexMap::new();
        for key in sim.transition_cache.transitions.keys() {
            serials.insert(key.clone(), next_serial);
            next_serial += 1;
        }
        // per snapshot: the serial of each entry of its transition cache
        let mut snapshot_serials: Vec<Vec<(String, u64)>> = Vec::new();

        let mut step = 0;
        while !sim.done {
            let system_pre_evolve = sim.shot.copy()?;

            let event = sim.step()?;

            // Capture the cache states when they have all possible event times for the
            // pre-evolve shot.
            let collision_cache_snapshot = sim.collision_cache.copy();
            let transition_cache_snapshot = sim.transition_cache.copy();

            let entries: Vec<(String, u64)> = transition_cache_snapshot
                .transitions
                .keys()
                .filter_map(|key| serials.get(key).map(|serial| (key.clone(), *serial)))
                .collect();

            // `resolve` filled in the agents of the cached event that was selected
            let resolved_serial =
                if event.event_type.is_transition() && sim.include.contains(&event.event_type) {
                    event
                        .agents
                        .first()
                        .and_then(|a| serials.get(&a.id))
                        .copied()
                } else {
                    None
                };

            if !sim.done {
                // Update the caches to be accurate for the next iteration.
                sim.update_caches(&event)?;
                if sim.include.contains(&event.event_type) {
                    for agent in &event.agents {
                        if agent.agent_type == AgentType::BALL {
                            serials.insert(agent.id.clone(), next_serial);
                            next_serial += 1;
                        }
                    }
                }
            }

            let snapshot = SimulationSnapshot {
                step_number: step,
                system: system_pre_evolve,
                next_event: event.clone(),
                collision_cache: collision_cache_snapshot,
                transition_cache: transition_cache_snapshot,
                engine: engine.clone(),
            };

            snapshot_sequence.add(snapshot);
            snapshot_serials.push(entries);

            if let Some(serial) = resolved_serial {
                for (earlier, entries) in snapshot_sequence.steps.iter_mut().zip(&snapshot_serials)
                {
                    for (key, entry_serial) in entries {
                        if *entry_serial == serial
                            && let Some(cached) = earlier.transition_cache.transitions.get_mut(key)
                        {
                            cached.agents = event.agents.clone();
                        }
                    }
                }
            }

            if let Some(output_path) = &options.output_path {
                snapshot_sequence.save(output_path)?;
            }

            step += 1;
        }
    }

    Ok((shot, snapshot_sequence))
}
