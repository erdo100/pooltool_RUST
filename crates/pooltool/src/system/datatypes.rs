//! Port of pooltool/system/datatypes.py
//!
//! Work package C18 (see `port/packages.md`).
//!
//! [`System`] holds the balls, the cue and the table of a billiards system,
//! together with the events of its simulation; [`MultiSystem`] is a list of
//! systems (the shots of a game). Both are written to and read from files by
//! `save` and `load` (`.json`, `.msgpack`), with the layout of
//! `port/types.md` C.8 (CONTRACT.md 6.3).
//!
//! The Python module global `multisystem = MultiSystem()` is not ported: the
//! GUI owns its `MultiSystem` (`port/gui.md` 4).
//!
//! Notes on the attrs behavior that Rust's types cannot carry along:
//!
//! * `@define` classes validate on assignment (`on_setattr`), so
//!   `system.balls = {...}` runs the converter and the validator of `balls`.
//!   The fields of [`System`] are public and plain; [`System::set_balls`] is
//!   the checked assignment for code that replaces the balls.
//! * `__attrs_post_init__` (the cue ball must be among the balls) only runs
//!   in the constructor ([`System::new`], [`System::with_fields`]); assigning
//!   `cue.cue_ball_id` afterwards is unchecked, as upstream
//!   (`tests/system/test_datatypes.py::test_cue_ball_id_mismatch`).
//! * Quirk Q-E1 (an event time can be the Python `int` `0`) reaches the file
//!   of the system: see [`System`]'s [`Structure`] implementation.
//! * `System.copy()` builds a new `System`, which validates again, so it can
//!   raise for a system whose public fields were changed into an invalid
//!   state; [`System::copy`] returns a `Result`.

use std::path::Path;

use crate::compat::IndexMap;
use crate::constants;
use crate::error::{Error, Result};
use crate::events::datatypes::Event;
use crate::objects::ball::datatypes::{Ball, BallHistory};
use crate::objects::ball::params::BallParams;
use crate::objects::ball::sets::BallSet;
use crate::objects::cue::datatypes::{Cue, CueState};
use crate::objects::table::datatypes::{Table, TableType};
use crate::ptmath;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, conversion};

/// `repr(str)` of CPython (`unicode_repr`), for the error messages that print
/// ball ids.
fn py_repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {
                let code = c as u32;
                if code < 0x100 {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code < 0x10000 {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `np.random.uniform(low, high)` of the legacy global stream (CONTRACT.md
/// 5.2): `low + (high - low) * rand()`.
fn np_uniform(low: f64, high: f64) -> f64 {
    low + (high - low) * ptmath::compat::random::rand()
}

/// Python's list indexing: `i` may be negative; `IndexError` outside
/// `-len..len`.
fn py_index(len: usize, i: isize) -> Result<usize> {
    let len = len as isize;
    let idx = if i < 0 { i + len } else { i };
    if idx < 0 || idx >= len {
        return Err(Error::Index("list index out of range".to_string()));
    }
    Ok(idx as usize)
}

/// `_convert_balls(balls)`: a sequence of balls becomes the dict `{ball.id:
/// ball}` (a repeated id keeps the first position and the last ball, as a
/// dict comprehension does). A dict is passed as it is (it already is an
/// [`IndexMap`]).
pub fn _convert_balls(balls: Vec<Ball>) -> IndexMap<String, Ball> {
    let mut out = IndexMap::new();
    for ball in balls {
        out.insert(ball.id.clone(), ball);
    }
    out
}

/// A class representing the billiards system.
///
/// This class holds:
///
/// 1. a collection of balls ([`Ball`]),
/// 2. a cue stick ([`Cue`]),
/// 3. a table ([`Table`]).
///
/// Together, these objects, referred to as the `system`, fully describe the
/// billiards system.
///
/// This object is a mutable object that can be evolved over the course of the
/// system's evolution. When a billiards system is simulated, a list of
/// [`Event`]s is stored in this class.
///
/// This class also stores the duration of simulated time elapsed as `t`,
/// measured in seconds.
///
/// Attributes:
/// - `cue`: A cue stick.
/// - `table`: A table.
/// - `balls`: A dictionary of balls. Each key must match each value's `id`
///   (`{"2": Ball(id="1")}` is invalid; [`System::new`] fails with an
///   `AssertionError`).
/// - `t`: The elapsed simulation time. If the system is in the process of being
///   simulated, `t` is updated to be the number of seconds the system has
///   evolved. After being simulated, `t` remains at the final simulation time.
/// - `events`: The sequence of events in the simulation. Like `t`, this is
///   updated incrementally as the system is evolved (default empty).
///
/// `PartialEq` is attrs' `__eq__` over the five fields.
#[derive(Debug, Clone, PartialEq)]
pub struct System {
    /// A cue stick.
    pub cue: Cue,
    /// A table.
    pub table: Table,
    /// The balls, keyed by ball id.
    pub balls: IndexMap<String, Ball>,
    /// The elapsed simulation time.
    pub t: f64,
    /// The events of the simulation.
    pub events: Vec<Event>,
}

impl System {
    /// `System(cue=cue, table=table, balls=balls)`: `t = 0.0`, no events.
    ///
    /// Errors: see [`System::with_fields`].
    pub fn new(cue: Cue, table: Table, balls: IndexMap<String, Ball>) -> Result<System> {
        System::with_fields(cue, table, balls, 0.0, Vec::new())
    }

    /// `System(cue, table, balls, t, events)` with every argument: the
    /// validator of `balls`, then `__attrs_post_init__`.
    ///
    /// Errors: `AssertionError` when a key differs from the ball's id, or a
    /// ball's mass or radius differs from the first ball's (`balls must have
    /// equal masses and radii`); `ValueError` when `cue.cue_ball_id` is not
    /// among the balls.
    pub fn with_fields(
        cue: Cue,
        table: Table,
        balls: IndexMap<String, Ball>,
        t: f64,
        events: Vec<Event>,
    ) -> Result<System> {
        System::_validate_balls(&balls)?;
        let system = System {
            cue,
            table,
            balls,
            t,
            events,
        };
        system.__attrs_post_init__()?;
        Ok(system)
    }

    /// `System(cue=..., table=..., balls=[...])`: a sequence of balls goes
    /// through [`_convert_balls`] first.
    pub fn from_ball_list(cue: Cue, table: Table, balls: Vec<Ball>) -> Result<System> {
        System::new(cue, table, _convert_balls(balls))
    }

    /// The validator of `balls`.
    ///
    /// This safeguards against a current limitation in pooltool, namely, that
    /// balls must have equal masses and radii. Equal mass is due to the
    /// current ball-ball resolver, and equal radius is due to the current
    /// ball-ball resolver as well as the quartic solver used for ball-ball
    /// collision detection.
    pub fn _validate_balls(value: &IndexMap<String, Ball>) -> Result<()> {
        let mut first: Option<(f64, f64)> = None;

        for (key, ball) in value {
            if *key != ball.id {
                return Err(Error::Assertion(format!(
                    "Key {key} does not match ball's id {}",
                    ball.id
                )));
            }

            match first {
                None => first = Some((ball.params.m, ball.params.R)),
                Some((first_ball_m, first_ball_R)) => {
                    if ball.params.m != first_ball_m {
                        return Err(Error::Assertion(format!(
                            "Ball with id {} has a different mass",
                            ball.id
                        )));
                    }
                    if ball.params.R != first_ball_R {
                        return Err(Error::Assertion(format!(
                            "Ball with id {} has a different radius",
                            ball.id
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// `__attrs_post_init__`: the cue ball must be one of the balls.
    ///
    /// Errors: `ValueError`.
    pub fn __attrs_post_init__(&self) -> Result<()> {
        if !self.balls.contains_key(&self.cue.cue_ball_id) {
            let keys: Vec<String> = self.balls.keys().map(|k| py_repr_str(k)).collect();
            return Err(Error::Value(format!(
                "Mismatch in cue ball ID: {} not found in the set of balls: [{}]. \
                 Perhaps you should set `cue.cue_ball_id` before instancing a system?",
                py_repr_str(&self.cue.cue_ball_id),
                keys.join(", ")
            )));
        }
        Ok(())
    }

    /// `system.balls = balls`: attrs runs the converter and the validator on
    /// assignment (not `__attrs_post_init__`). The balls are left unchanged
    /// when the validator fails.
    pub fn set_balls(&mut self, balls: IndexMap<String, Ball>) -> Result<()> {
        System::_validate_balls(&balls)?;
        self.balls = balls;
        Ok(())
    }

    /// Checks if all balls have a non-empty continuous history.
    ///
    /// See also [`Ball::history_cts`].
    pub fn continuized(&self) -> bool {
        self.balls.values().all(|ball| !ball.history_cts.empty())
    }

    /// Checks if the simulation has any events. If there are events, it is
    /// assumed that the system has been simulated.
    pub fn simulated(&self) -> bool {
        !self.events.is_empty()
    }

    /// Sets the ballset for each ball in the system.
    ///
    /// Important only if rendering the system in a scene and you are manually
    /// creating balls (rather than relying on built-in utilities in
    /// [`crate::layouts`]). Upstream's `ValueError` for ids the ballset has no
    /// model for is never raised (quirk Q-O7), so this cannot fail.
    pub fn set_ballset(&mut self, ballset: &BallSet) {
        for ball in self.balls.values_mut() {
            ball.set_ballset(ballset.clone());
        }
    }

    /// Updates the history for all balls based on the given event.
    ///
    /// Errors: `AssertionError` from [`BallHistory::add`] when a ball's time
    /// would run backwards (the system and earlier balls have been updated
    /// by then, as in Python).
    pub fn _update_history(&mut self, event: Event) -> Result<()> {
        self.t = event.time;

        for ball in self.balls.values_mut() {
            ball.state.t = event.time;
            ball.history.add(&ball.state)?;
        }

        self.events.push(event);
        Ok(())
    }

    /// Resets the history for all balls, clearing events and resetting time.
    ///
    /// Operations that this method performs: `t` is set to 0.0 and `events`
    /// to `[]`; for each ball, `history` and `history_cts` become empty
    /// histories and `state.t` is set to 0.0.
    pub fn reset_history(&mut self) {
        self.t = 0.0;

        for ball in self.balls.values_mut() {
            ball.history = BallHistory::default();
            ball.history_cts = BallHistory::default();
            ball.state.t = 0.0;
        }

        self.events = Vec::new();
    }

    /// Resets balls to their initial states based on their history.
    ///
    /// This sets the state of each ball to the ball's initial historical state
    /// (before evolving the system), `s` and `t` included. It doesn't erase
    /// the history.
    pub fn reset_balls(&mut self) {
        for ball in self.balls.values_mut() {
            if !ball.history.empty() {
                // `history[0]` of a non-empty history cannot raise.
                ball.state = ball.history.get(0).expect("history is not empty").copy();
            }
        }
    }

    /// Change ball states to stationary and remove all momentum.
    ///
    /// This method removes all kinetic energy from the system by setting the
    /// velocity and angular velocity vectors of each ball to `<0, 0, 0>` and
    /// the balls' motion states to stationary. Pocketed and off-table balls
    /// are left untouched, since they already carry no momentum and their
    /// motion states are terminal.
    pub fn stop_balls(&mut self) {
        for ball in self.balls.values_mut() {
            if constants::is_out_of_play(ball.state.s) {
                continue;
            }
            ball.state.s = constants::STATIONARY;
            ball.state.rvw[1] = [0.0, 0.0, 0.0];
            ball.state.rvw[2] = [0.0, 0.0, 0.0];
        }
    }

    /// Set cue stick parameters (an alias for [`Cue::set_state`]).
    ///
    /// Quirk Q-O21: the cue ball id is asserted after the state is set, so a
    /// failing call has changed the cue.
    ///
    /// Errors: `AssertionError` if the cue ball is not among the balls.
    pub fn strike(&mut self, state: CueState) -> Result<()> {
        self.cue.set_state(state);
        if !self.balls.contains_key(&self.cue.cue_ball_id) {
            return Err(Error::Assertion(String::new()));
        }
        Ok(())
    }

    /// Randomize ball positions on the table, ensuring no overlap.
    ///
    /// This initializes a random state, and checks that all the balls are
    /// non-overlapping. If any are, a new state is initialized and the process
    /// is repeated. This is a very inefficient algorithm.
    ///
    /// Args:
    /// - `ball_ids`: Only these balls will be randomized (`None`: all).
    /// - `niter`: The number of iterations tried until the algorithm gives up
    ///   (Python's default is 100).
    ///
    /// Returns `true` if all balls are non-overlapping, `false` otherwise (the
    /// last attempt is left in place). Draws two numbers per ball and try from
    /// the numpy stream, `x` first (CONTRACT.md 5.5).
    ///
    /// Errors: `KeyError` for an unknown id in `ball_ids`; `AssertionError`
    /// when the table lacks the segments `w` and `l` need, or from
    /// [`System::is_balls_overlapping`].
    pub fn randomize_positions(&mut self, ball_ids: Option<&[String]>, niter: i64) -> Result<bool> {
        let ball_ids: Vec<String> = match ball_ids {
            Some(ids) => ids.to_vec(),
            None => self.balls.keys().cloned().collect(),
        };

        for _ in 0..niter.max(0) {
            for ball_id in &ball_ids {
                let R = match self.balls.get(ball_id) {
                    Some(ball) => ball.params.R,
                    None => return Err(Error::Key(py_repr_str(ball_id))),
                };
                // `[uniform(R, w - R), uniform(R, l - R), R]`: left to right.
                let w = self.table.w()?;
                let x = np_uniform(R, w - R);
                let l = self.table.l()?;
                let y = np_uniform(R, l - R);
                self.balls
                    .get_mut(ball_id)
                    .expect("looked up above")
                    .state
                    .rvw[0] = [x, y, R];
            }

            if !self.is_balls_overlapping()? {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// Determines if any balls are overlapping.
    ///
    /// Errors: `AssertionError` ("Balls are assumed to be equal radii") when
    /// two balls on the way to the first overlap have different radii.
    pub fn is_balls_overlapping(&self) -> Result<bool> {
        for (i, ball1) in self.balls.values().enumerate() {
            for (j, ball2) in self.balls.values().enumerate() {
                if i == j {
                    continue;
                }

                if ball1.params.R != ball2.params.R {
                    return Err(Error::Assertion(
                        "Balls are assumed to be equal radii".to_string(),
                    ));
                }

                if ptmath::is_overlapping(
                    &ball1.state.rvw,
                    &ball2.state.rvw,
                    ball1.params.R,
                    ball2.params.R,
                    0.0,
                ) {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }

    /// Creates a deep-`ish` copy of the system.
    ///
    /// Mutating the system copy will not impact the original system, and vice
    /// versa. (Python shares frozen objects and read-only arrays between the
    /// copies; the Rust copy clones them, which is equivalent.)
    ///
    /// Errors: the constructor's (see [`System::with_fields`]): copying a
    /// system whose cue ball id or balls were changed into an invalid state
    /// raises like Python.
    pub fn copy(&self) -> Result<System> {
        System::with_fields(
            self.cue.copy(),
            self.table.copy(),
            self.balls
                .iter()
                .map(|(k, v)| (k.clone(), v.copy(false)))
                .collect(),
            self.t,
            self.events.iter().map(|event| event.copy()).collect(),
        )
    }

    /// Save a System to file in a serialized format (`.json` or `.msgpack`).
    ///
    /// Args:
    /// - `path`: the extension decides the format.
    /// - `drop_continuized_history`: if `true`, [`Ball::history_cts`] is wiped
    ///   (in a copy; `self` keeps it) before the save operation, which can
    ///   save a lot of disk space and increase save/load speed. When loading
    ///   such a file the `history_cts` has to be repopulated via `continuize`.
    ///
    /// Errors: `ValueError` for another extension; `OSError` when the file
    /// cannot be written.
    pub fn save(&self, path: impl AsRef<Path>, drop_continuized_history: bool) -> Result<()> {
        if drop_continuized_history {
            // We're dropping the continuized histories. To avoid losing them
            // in `self`, we make a copy.
            let mut copy = self.copy()?;

            for ball in copy.balls.values_mut() {
                ball.history_cts = BallHistory::default();
            }

            return conversion().unstructure_to(&copy, path, None);
        }

        conversion().unstructure_to(self, path, None)
    }

    /// Load a System from a file in a serialized format (`.json` or
    /// `.msgpack`).
    ///
    /// Errors: `AssertionError` if the file does not exist; `ValueError` if
    /// the extension is not supported; the structuring errors of the layout.
    pub fn load(path: impl AsRef<Path>) -> Result<System> {
        conversion().structure_from(path, None)
    }

    /// A simple example system.
    ///
    /// This system features 2 balls (IDs "1" and "cue") on a pocket table. The
    /// cue stick parameters are set to pocket the "1" ball in the top-left
    /// pocket. The cue has `V0 = 1.5`, `phi = 94.0`, `a = b = -0.3` (the
    /// upstream docstring, which says `phi = 95.07`, is stale: quirk Q-O20).
    /// Draws eight numbers from the numpy stream (the orientations of the two
    /// balls).
    pub fn example() -> Result<System> {
        let table = Table::default(TableType::POCKET)?;
        let cue_ball = Ball::create(
            "cue",
            Some([table.w()? / 2.0, table.l()? / 2.0]),
            None,
            BallParams::default(),
        );
        let one_ball = Ball::create(
            "1",
            Some([table.w()? / 2.0, 3.0 / 4.0 * table.l()?]),
            None,
            BallParams::default(),
        );
        let mut balls = IndexMap::new();
        balls.insert("cue".to_string(), cue_ball);
        balls.insert("1".to_string(), one_ball);

        let mut system = System::new(Cue::default(), table, balls)?;
        system.set_ballset(&BallSet::new("pooltool_pocket")?);
        system.cue.set_state(CueState {
            V0: Some(1.5),
            b: Some(-0.3),
            a: Some(-0.3),
            phi: Some(94.0),
            ..CueState::default()
        });
        Ok(system)
    }
}

/// The layout of `System.save`: `cue, table, balls, t, events`.
impl Structure for System {
    /// Quirk Q-E1 reaches `t`: `_update_history` sets `t = event.time`, and
    /// when the last event's time is the Python `int` `0` (a simulation that
    /// ends at once: nothing moves, both `none` events are at `0`), `t` is the
    /// int `0` too and the file says `"t": 0`. The port writes the int
    /// exactly when the last event carries [`Event::time_is_int`] and `t`
    /// still is that time.
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        let t_is_int = self.events.last().is_some_and(|event| {
            event.time_is_int && event.time == self.t && self.t.is_finite() && self.t.fract() == 0.0
        });
        let t = if t_is_int {
            Value::Int(self.t as i64)
        } else {
            Value::Float(self.t)
        };
        MapBuilder::new(fmt)
            .field("cue", &self.cue)
            .field("table", &self.table)
            .field("balls", &self.balls)
            .raw("t", t)
            .field("events", &self.events)
            .build()
    }

    /// `cue`, `table` and `balls` are required; `t` and `events` default. The
    /// validators and `__attrs_post_init__` run when the class is built, and
    /// cattrs reports their failures as `ClassValidationError`.
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("System", v, fmt)?;
        let cue: Cue = f.req("cue")?;
        let table: Table = f.req("table")?;
        let balls: IndexMap<String, Ball> = f.req("balls")?;
        let t: f64 = f.opt("t", || 0.0)?;
        let events: Vec<Event> = f.opt("events", Vec::new)?;
        System::with_fields(cue, table, balls, t, events).map_err(|e| f.validation_error(e))
    }
}

/// A storage for [`System`] objects.
///
/// Houses a collection of systems, for example, shots taken sequentially in a
/// game.
///
/// Attributes:
/// - `multisystem`: A list of System objects (default empty).
/// - `active_index`: The index of the active system (`init=False`, not
///   written to files, `None` after loading: quirk Q-O20). It is an
///   `isize` here (`port/types.md` says `usize`) because Python's
///   [`MultiSystem::set_active`] can store `-1`.
///
/// `PartialEq` is attrs' `__eq__` over both fields, so a loaded multisystem
/// is unequal to the saved one when the latter had an active system.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MultiSystem {
    /// The systems.
    pub multisystem: Vec<System>,
    /// The index of the active system.
    pub active_index: Option<isize>,
}

impl MultiSystem {
    /// `MultiSystem()`.
    pub fn new() -> MultiSystem {
        MultiSystem::default()
    }

    /// `MultiSystem(multisystem=systems)`: `active_index` stays `None`.
    pub fn from_systems(systems: Vec<System>) -> MultiSystem {
        MultiSystem {
            multisystem: systems,
            active_index: None,
        }
    }

    /// `len(multisystem)`.
    pub fn len(&self) -> usize {
        self.multisystem.len()
    }

    /// `len() == 0` (the name clippy expects next to `len`).
    pub fn is_empty(&self) -> bool {
        self.multisystem.is_empty()
    }

    /// `multisystem[idx]`: Python indexing (negative indices count from the
    /// end).
    ///
    /// Errors: `IndexError`.
    pub fn get(&self, idx: isize) -> Result<&System> {
        let i = py_index(self.len(), idx)?;
        Ok(&self.multisystem[i])
    }

    /// `multisystem[idx]` for changing the system.
    ///
    /// Errors: `IndexError`.
    pub fn get_mut(&mut self, idx: isize) -> Result<&mut System> {
        let i = py_index(self.len(), idx)?;
        Ok(&mut self.multisystem[i])
    }

    /// `iter(multisystem)`.
    pub fn iter(&self) -> std::slice::Iter<'_, System> {
        self.multisystem.iter()
    }

    /// The active system.
    ///
    /// Errors: `AssertionError` when there is no active index, `IndexError`
    /// when it points outside the list.
    pub fn active(&self) -> Result<&System> {
        match self.active_index {
            None => Err(Error::Assertion(String::new())),
            Some(i) => self.get(i),
        }
    }

    /// The active system, mutable (`multisystem.active.x = ...`).
    ///
    /// Errors: as for [`MultiSystem::active`].
    pub fn active_mut(&mut self) -> Result<&mut System> {
        match self.active_index {
            None => Err(Error::Assertion(String::new())),
            Some(i) => self.get_mut(i),
        }
    }

    /// `not bool(len(self))`.
    pub fn empty(&self) -> bool {
        self.multisystem.is_empty()
    }

    /// `len(self) - 1`: `-1` for an empty multisystem.
    pub fn max_index(&self) -> isize {
        self.len() as isize - 1
    }

    /// Forget every system and the active index.
    pub fn reset(&mut self) {
        self.active_index = None;
        self.multisystem = Vec::new();
    }

    /// Append a system to the multisystem. The first system makes index 0
    /// active.
    pub fn append(&mut self, system: System) {
        if self.empty() {
            self.active_index = Some(0);
        }

        self.multisystem.push(system);
    }

    /// Append several systems. Like [`MultiSystem::append`], index 0 becomes
    /// active when the multisystem was empty (also when `systems` is empty).
    pub fn extend(&mut self, systems: Vec<System>) {
        if self.empty() {
            self.active_index = Some(0);
        }

        self.multisystem.extend(systems);
    }

    /// Make system `i` active.
    ///
    /// Quirk Q-O20: when a system is active already, **its table object
    /// travels to the newly active system** (`self.active.table = table`):
    /// both systems end up with the same table. (Python shares the object;
    /// the port clones it.) A negative `i` is turned into `len - 1` only
    /// after that.
    ///
    /// Errors: `IndexError` when the current active index or `i` is outside
    /// the list while a system is active; `active_index` has been set to `i`
    /// by then, as in Python.
    pub fn set_active(&mut self, i: isize) -> Result<()> {
        if self.active_index.is_some() {
            let table = self.active()?.table.clone();
            self.active_index = Some(i);
            self.active_mut()?.table = table;
        } else {
            self.active_index = Some(i);
        }

        let i = if i < 0 { self.len() as isize - 1 } else { i };

        self.active_index = Some(i);
        Ok(())
    }

    /// Save the multisystem to file in a serialized format (`.json` or
    /// `.msgpack`).
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        conversion().unstructure_to(self, path, None)
    }

    /// Load a multisystem from a file in a serialized format.
    pub fn load(path: impl AsRef<Path>) -> Result<MultiSystem> {
        conversion().structure_from(path, None)
    }
}

impl<'a> IntoIterator for &'a MultiSystem {
    type Item = &'a System;
    type IntoIter = std::slice::Iter<'a, System>;

    fn into_iter(self) -> Self::IntoIter {
        self.multisystem.iter()
    }
}

/// The layout of `MultiSystem.save`: `{"multisystem": [System, ...]}`;
/// `active_index` (`init=False`) is not written and is `None` after reading.
impl Structure for MultiSystem {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("multisystem", &self.multisystem)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("MultiSystem", v, fmt)?;
        Ok(MultiSystem {
            multisystem: f.opt("multisystem", Vec::new)?,
            active_index: None,
        })
    }
}
