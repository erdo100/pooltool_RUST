//! Port of pooltool/evolution/event_based/simulate.py
//!
//! Work package C22 (see `port/packages.md`).
//!
//! The event-based simulation loop.
//!
//! * [`simulate`] is Python's `simulate(shot, engine, inplace, continuous, dt,
//!   t_final, include, max_events)`: the keyword arguments are the fields of
//!   [`SimulateOptions`] (`Default` = the Python defaults) and `inplace` keeps
//!   its flag. [`simulate_in_place`] and [`simulate_copy`] are its two forms
//!   without the flag.
//! * Quirks (inventory physics, Q-Y3/Q-Y4): an event whose type is not in
//!   `include` is detected again and again (nothing changes the state), so
//!   [`simulate`] never returns; `max_events` is compared with `>` and stops
//!   one event late.
//! * D9: the default engine ([`default_engine`], Python's `DEFAULT_ENGINE`) is
//!   built on first use, not at load.

use std::sync::OnceLock;

use crate::compat::IndexSet;
use crate::compat::python::float_repr;
use crate::error::{Error, Result};
use crate::events::datatypes::{Event, EventType};
use crate::events::factory::null_event;
use crate::evolution::continuous::continuize_in_place;
use crate::evolution::engine::SimulationEngine;
use crate::evolution::event_based::cache::{CollisionCache, TransitionCache};
use crate::evolution::event_based::config::INCLUDED_EVENTS;
use crate::objects::ball::datatypes::BallState;
use crate::physics::evolve::evolve_ball_motion;
use crate::system::datatypes::System;

static DEFAULT_ENGINE: OnceLock<SimulationEngine> = OnceLock::new();

/// `DEFAULT_ENGINE = SimulationEngine()`, built on first use (D9): the 2D
/// engine with the resolver of the config directory's `physics/resolver.yaml`.
///
/// Errors: those of `SimulationEngine()` (`Resolver.default()`), on every call
/// until one succeeds.
pub fn default_engine() -> Result<&'static SimulationEngine> {
    if let Some(engine) = DEFAULT_ENGINE.get() {
        return Ok(engine);
    }
    let engine = SimulationEngine::default_engine()?;
    // a concurrent first call may have won; both built the same engine
    let _ = DEFAULT_ENGINE.set(engine);
    Ok(DEFAULT_ENGINE.get().expect("just set"))
}

/// The state of one simulation run (`_SimulationState`).
///
/// Python holds `shot` by reference, which makes `simulate(inplace=True)`
/// simulate the caller's system; `shot` is a mutable borrow here.
#[doc(hidden)]
#[derive(Debug)]
pub struct _SimulationState<'a> {
    pub shot: &'a mut System,
    pub engine: &'a SimulationEngine,

    pub t_final: Option<f64>,
    pub include: IndexSet<EventType>,
    pub max_events: i64,

    pub done: bool,
    pub num_events: i64,
    pub collision_cache: CollisionCache,
    pub transition_cache: TransitionCache,
}

impl<'a> _SimulationState<'a> {
    /// `_SimulationState(shot, engine, t_final, include, max_events)`: fresh
    /// caches (`__attrs_post_init__`).
    ///
    /// Errors: those of `TransitionCache.create`.
    pub fn new(
        shot: &'a mut System,
        engine: &'a SimulationEngine,
        t_final: Option<f64>,
        include: IndexSet<EventType>,
        max_events: i64,
    ) -> Result<_SimulationState<'a>> {
        let collision_cache = CollisionCache::create();
        let transition_cache = TransitionCache::create(shot)?;
        Ok(_SimulationState {
            shot,
            engine,
            t_final,
            include,
            max_events,
            done: false,
            num_events: 0,
            collision_cache,
            transition_cache,
        })
    }

    /// Reset the history and record the first (`none`) event at time `0`.
    ///
    /// Quirk Q-E1: the time is the Python `int` `0`.
    pub fn init(&mut self) -> Result<()> {
        self.shot.reset_history();
        self.shot._update_history(null_event(0.0, false).with_int_time())
    }

    /// Detect, evolve and resolve one event, and record it.
    ///
    /// Returns the (resolved) event; at the end of the simulation the `inf`
    /// event that was detected, with `done` set.
    ///
    /// Errors: `SimulateError` for an event scheduled before the current time;
    /// those of the detector, the evolution, the resolver and the history.
    pub fn step(&mut self) -> Result<Event> {
        let mut event = self.engine.detector.get_next_event(
            self.shot,
            Some(&self.transition_cache),
            Some(&mut self.collision_cache),
        )?;

        if event.time == f64::INFINITY {
            // the new time is `shot.t`: an `int` while no event has moved the
            // clock off the initial `0` (Q-E1)
            let mut closing = null_event(self.shot.t, false);
            closing.time_is_int = self.time_is_int();
            self.shot._update_history(closing)?;
            self.done = true;
            return Ok(event);
        }

        let dt = event.time - self.shot.t;
        if dt < 0.0 {
            return Err(Error::Simulate(format!(
                "{} is scheduled at t={}, which is before the current simulation time t={}",
                event.repr(),
                float_repr(event.time),
                float_repr(self.shot.t),
            )));
        }

        Self::evolve(self.shot, dt)?;

        if self.include.contains(&event.event_type) {
            self.engine.resolver.resolve(self.shot, &mut event)?;

            // Python's transition cache hands out its own event object, which
            // `resolve` then fills in: the cache entry shows the resolved agents
            // until `update_caches` replaces it. Introspection snapshots copy
            // the cache in between.
            if event.event_type.is_transition()
                && let Some(id) = event.agents.first().map(|a| a.id.clone())
                && let Some(cached) = self.transition_cache.transitions.get_mut(&id)
                && cached.event_type == event.event_type
                && cached.time == event.time
            {
                *cached = event.clone();
            }
        }

        self.shot._update_history(event.clone())?;

        if let Some(t_final) = self.t_final
            && self.shot.t >= t_final
        {
            let mut closing = null_event(self.shot.t, false);
            closing.time_is_int = self.time_is_int();
            self.shot._update_history(closing)?;
            self.done = true;
        }

        if self.max_events > 0 && self.num_events > self.max_events {
            self.shot.stop_balls();
            let mut closing = null_event(self.shot.t, false);
            closing.time_is_int = self.time_is_int();
            self.shot._update_history(closing)?;
            self.done = true;
        }

        self.num_events += 1;

        Ok(event)
    }

    /// Whether `shot.t` is still the Python `int` of the first event.
    fn time_is_int(&self) -> bool {
        self.shot
            .events
            .last()
            .is_some_and(|e| e.time_is_int && e.time == self.shot.t)
    }

    /// Update the caches for an event that was resolved.
    ///
    /// Errors: those of `TransitionCache.update` and `CollisionCache.invalidate`.
    pub fn update_caches(&mut self, event: &Event) -> Result<()> {
        if self.include.contains(&event.event_type) {
            self.transition_cache.update(event)?;
            self.collision_cache.invalidate(event)?;
        }
        Ok(())
    }

    /// Evolves system an amount of time dt.
    ///
    /// Every ball is evolved with its own motion state kept: a ball that
    /// passes a transition time is relabelled by the transition event, which
    /// is detected at exactly that time.
    ///
    /// FIXME (upstream) This is very inefficent. each ball should store its
    /// natural trajectory thereby avoid a call to the clunky
    /// `evolve_ball_motion`. It could even be a partial function so parameters
    /// don't continuously need to be passed.
    ///
    /// Errors: those of `evolve_ball_motion`. As upstream, balls before a
    /// failing ball have been evolved.
    pub fn evolve(shot: &mut System, dt: f64) -> Result<()> {
        let t = shot.t;
        for ball in shot.balls.values_mut() {
            let (rvw, _) = evolve_ball_motion(
                ball.state.s,
                &ball.state.rvw,
                ball.params.R,
                ball.params.m,
                ball.params.u_s,
                ball.params.u_sp(),
                ball.params.u_r,
                ball.params.g,
                dt,
            )?;
            ball.state = BallState::new(rvw, ball.state.s, t + dt);
        }
        Ok(())
    }
}

/// The keyword arguments of [`simulate`]; `Default` holds the Python defaults.
///
/// Fields:
/// - `engine`: The engine holds all of the physics. `None` is the default
///   engine ([`default_engine`], whose resolver comes from the config
///   directory's `physics/resolver.yaml`).
/// - `inplace`: By default, a copy of the passed system is simulated and
///   returned. This leaves the passed system unmodified. If `inplace` is
///   `true`, the passed system is modified in place.
/// - `continuous`: If `true`, the system will not only be simulated, but it will
///   also be "continuized". This means each ball will be populated with a ball
///   history with small fixed timesteps that make it ready for visualization.
/// - `dt`: The small fixed timestep used when `continuous` is `true`
///   (`None` is `0.01`).
/// - `t_final`: If set, the simulation will end prematurely after the calculation
///   of an event with `event.time > t_final`.
/// - `include`: Which `EventType` are you interested in resolving? By default,
///   all detected events are resolved.
/// - `max_events`: If this is greater than 0, and the shot has more than this
///   many events, the simulation is stopped and the balls are set to stationary.
#[derive(Debug, Clone)]
pub struct SimulateOptions<'a> {
    pub engine: Option<&'a SimulationEngine>,
    pub inplace: bool,
    pub continuous: bool,
    pub dt: Option<f64>,
    pub t_final: Option<f64>,
    pub include: IndexSet<EventType>,
    pub max_events: i64,
}

impl Default for SimulateOptions<'_> {
    fn default() -> Self {
        SimulateOptions {
            engine: None,
            inplace: false,
            continuous: false,
            dt: None,
            t_final: None,
            include: INCLUDED_EVENTS.clone(),
            max_events: 0,
        }
    }
}

/// Run a simulation on a system and return it.
///
/// The system should already have energy, otherwise there will be nothing to
/// simulate. See [`SimulateOptions`] for the other arguments.
///
/// With `options.inplace == false` the passed system is left unchanged and the
/// simulated copy is returned. With `inplace == true` the passed system is
/// simulated and the returned system is a clone of it (Python returns the
/// object itself; use [`simulate_in_place`] to avoid the clone).
///
/// Errors: `SimulateError` and whatever the detector, the evolution, the
/// resolver and the continuization raise. As upstream, an in-place simulation
/// that fails leaves the system half simulated.
pub fn simulate(shot: &mut System, options: &SimulateOptions) -> Result<System> {
    if options.inplace {
        simulate_in_place(shot, options)?;
        shot.copy()
    } else {
        simulate_copy(shot, options)
    }
}

/// `simulate(shot, ..., inplace=False)`: the simulated copy of a system
/// (`options.inplace` is not looked at).
pub fn simulate_copy(shot: &System, options: &SimulateOptions) -> Result<System> {
    let mut shot = shot.copy()?;
    simulate_in_place(&mut shot, options)?;
    Ok(shot)
}

/// `simulate(shot, ..., inplace=True)`: simulate the system itself
/// (`options.inplace` is not looked at).
pub fn simulate_in_place(shot: &mut System, options: &SimulateOptions) -> Result<()> {
    let engine = match options.engine {
        Some(engine) => engine,
        None => default_engine()?,
    };

    let mut sim = _SimulationState::new(
        shot,
        engine,
        options.t_final,
        options.include.clone(),
        options.max_events,
    )?;
    sim.init()?;

    while !sim.done {
        let event = sim.step()?;
        if !sim.done {
            sim.update_caches(&event)?;
        }
    }

    if options.continuous {
        continuize_in_place(sim.shot, options.dt.unwrap_or(0.01))?;
    }

    Ok(())
}
