//! Port of pooltool/objects/ball/datatypes.py
//!
//! Work package C07 (see `port/packages.md`).
//!
//! [`Ball`] and its constituents: [`BallOrientation`], [`BallState`] and
//! [`BallHistory`] (a time-increasing sequence of states, stored as three
//! parallel arrays).
//!
//! Where Python hands out numpy views, this port hands out copies
//! (CONTRACT.md 2.8): `ball.xyz()`, `history.get(i)` return values, and code
//! that writes through such a view in Python writes the field directly in
//! Rust (`ball.state.rvw[0] = ..`). The tests of `test_datatypes.py` that
//! write through `history.ts[0]` and `history.rvws[0, 0]` use
//! [`BallHistory::ts_mut`] and [`BallHistory::rvws_mut`].

use crate::compat::numpy;
use crate::compat::python::int_from_float;
use crate::constants::{MotionState, STATIONARY};
use crate::error::{Error, Result};
use crate::objects::ball::params::BallParams;
use crate::objects::ball::sets::BallSet;
use crate::ptmath::compat::random;
use crate::ptmath::norm3d;
use crate::serialize::{Fields, MapBuilder, NdArray, SerializeFormat, Structure, Value, f64_of};
use crate::utils::dataclasses::{AsTuple, DcField, are_dataclasses_equal};

// ---------------------------------------------------------------------------
// BallOrientation
// ---------------------------------------------------------------------------

/// A ball's rendered orientation: two quaternions `(w, x, y, z)`, the nodes
/// `pos` and `sphere` of the ball's visual rendering. Frozen in Python; `Copy`
/// here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallOrientation {
    /// A quaternion.
    pub pos: [f64; 4],
    /// Another quaternion.
    pub sphere: [f64; 4],
}

impl BallOrientation {
    /// `BallOrientation.random()`: four draws of `np.random.rand(4)` from the
    /// numpy legacy global generator, `2 * r - 1`, divided by `norm3d` of the
    /// whole 4-vector, which looks at the first three components only (quirk
    /// Q-O5: the result is not a unit quaternion). `pos` is `(1, 1, 1, 1)`.
    pub fn random() -> BallOrientation {
        let mut tmp = [0.0f64; 4];
        for value in tmp.iter_mut() {
            *value = 2.0 * random::rand() - 1.0;
        }
        let norm = norm3d(&tmp);
        BallOrientation {
            pos: [1.0, 1.0, 1.0, 1.0],
            sphere: [tmp[0] / norm, tmp[1] / norm, tmp[2] / norm, tmp[3] / norm],
        }
    }

    /// `copy()`: returns `self` in Python (frozen class).
    pub fn copy(&self) -> BallOrientation {
        *self
    }
}

/// A `tuple[float, float, float, float]` field: a list in every format (not a
/// numpy array, so not the `[f64; N]` implementation of [`Structure`]).
struct Tuple4([f64; 4]);

impl Structure for Tuple4 {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        Value::List(self.0.iter().map(|x| Value::Float(*x)).collect())
    }

    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        let floats = match v {
            Value::List(items) => items.iter().map(f64_of).collect::<Result<Vec<_>>>()?,
            Value::Array(a) if a.shape.len() == 1 => a.data.clone(),
            other => {
                return Err(Error::Type(format!(
                    "'{}' object is not iterable as a tuple",
                    other.type_name()
                )));
            }
        };
        Self::from_floats(floats)
    }
}

impl Tuple4 {
    fn from_floats(floats: Vec<f64>) -> Result<Self> {
        let n = floats.len();
        match <[f64; 4]>::try_from(floats) {
            Ok(a) => Ok(Tuple4(a)),
            Err(_) => Err(Error::Value(format!(
                "Structuring tuple[float, float, float, float] needs 4 values, got {n}"
            ))),
        }
    }
}

/// `{"pos": [4 floats], "sphere": [4 floats]}`.
impl Structure for BallOrientation {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .raw("pos", Tuple4(self.pos).unstructure(fmt))
            .raw("sphere", Tuple4(self.sphere).unstructure(fmt))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("BallOrientation", v, fmt)?;
        let pos: Tuple4 = f.req("pos")?;
        let sphere: Tuple4 = f.req("sphere")?;
        Ok(BallOrientation {
            pos: pos.0,
            sphere: sphere.0,
        })
    }
}

// ---------------------------------------------------------------------------
// BallState
// ---------------------------------------------------------------------------

/// `_null_rvw()`: `[[nan, nan, nan], [0, 0, 0], [0, 0, 0]]`, a fresh array on
/// every call.
pub fn _null_rvw() -> [[f64; 3]; 3] {
    [
        [f64::NAN, f64::NAN, f64::NAN],
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
    ]
}

/// A ball's state: kinematic state `rvw` (rows: displacement `r`, velocity `v`,
/// angular velocity `w`), motion state label `s` and simulated time `t`.
///
/// `PartialEq` is `are_dataclasses_equal`: `rvw` compares with NaN equal to
/// NaN, `t` with `==`.
#[derive(Debug, Clone)]
pub struct BallState {
    /// The kinematic state of the ball (3x3).
    pub rvw: [[f64; 3]; 3],
    /// The motion state label (`constants::STATIONARY`, ...).
    pub s: MotionState,
    /// The simulated time.
    pub t: f64,
}

impl BallState {
    /// `BallState(rvw, s, t)` (Python's converters `int` and `float` are the
    /// parameter types).
    pub fn new(rvw: [[f64; 3]; 3], s: MotionState, t: f64) -> BallState {
        BallState { rvw, s, t }
    }

    /// `copy()`.
    pub fn copy(&self) -> BallState {
        BallState {
            rvw: self.rvw,
            s: self.s,
            t: self.t,
        }
    }
}

impl Default for BallState {
    /// `BallState.default()`: a valid yet undercooked state, `rvw` all NaN in
    /// the position row, stationary, `t = 0`.
    fn default() -> Self {
        BallState {
            rvw: _null_rvw(),
            s: STATIONARY,
            t: 0.0,
        }
    }
}

impl AsTuple for BallState {
    fn astuple(&self) -> Vec<DcField> {
        vec![
            DcField::Array {
                shape: vec![3, 3],
                data: self.rvw.iter().flatten().copied().collect(),
            },
            DcField::Int(self.s),
            DcField::Float(self.t),
        ]
    }
}

impl PartialEq for BallState {
    fn eq(&self, other: &Self) -> bool {
        are_dataclasses_equal(self, other)
    }
}

/// `{"rvw": 3x3, "s": int, "t": float}`; `t` may be missing (default 0).
impl Structure for BallState {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("rvw", &self.rvw)
            .field("s", &self.s)
            .field("t", &self.t)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("BallState", v, fmt)?;
        Ok(BallState {
            rvw: f.req("rvw")?,
            s: f.req("s")?,
            t: f.opt("t", || 0.0)?,
        })
    }
}

// ---------------------------------------------------------------------------
// BallHistory
// ---------------------------------------------------------------------------

/// A time-increasing sequence of ball states, stored as arrays: the kinematic
/// states, the motion states and the times.
///
/// Python keeps the arrays in blocks and doubles them when full
/// (`capacity`); the port stores exactly the states and only counts the
/// capacity, so that [`BallHistory::capacity`] reports what Python reports.
/// The motion states are `float64` as in Python (read back through `int()`).
#[derive(Clone)]
pub struct BallHistory {
    rvws: Vec<[[f64; 3]; 3]>,
    ss: Vec<f64>,
    ts: Vec<f64>,
    capacity: usize,
}

impl Default for BallHistory {
    /// `BallHistory()`: empty, capacity 0.
    fn default() -> Self {
        BallHistory {
            rvws: Vec::new(),
            ss: Vec::new(),
            ts: Vec::new(),
            capacity: 0,
        }
    }
}

/// Python's `__repr__`: `BallHistory(len=N)`.
impl std::fmt::Debug for BallHistory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BallHistory(len={})", self.len())
    }
}

impl PartialEq for BallHistory {
    /// `__eq__`: equal lengths, `rvws` equal with NaN equal to NaN, `ss` and
    /// `ts` equal with `==`.
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .rvws
                .iter()
                .flatten()
                .flatten()
                .zip(other.rvws.iter().flatten().flatten())
                .all(|(a, b)| a == b || (a.is_nan() && b.is_nan()))
            && self.ss == other.ss
            && self.ts == other.ts
    }
}

impl BallHistory {
    /// `BallHistory()`.
    pub fn new() -> BallHistory {
        BallHistory::default()
    }

    /// `BallHistory.factory()`.
    pub fn factory() -> BallHistory {
        BallHistory::default()
    }

    /// The kinematic states, shape `(N, 3, 3)`.
    pub fn rvws(&self) -> &[[[f64; 3]; 3]] {
        &self.rvws
    }

    /// The motion states as `float64`, shape `(N,)`.
    pub fn ss(&self) -> &[f64] {
        &self.ss
    }

    /// The times, shape `(N,)`.
    pub fn ts(&self) -> &[f64] {
        &self.ts
    }

    /// Writing through `history.rvws[...]` (a numpy view in Python). Only the
    /// upstream test of `copy` does so.
    #[doc(hidden)]
    pub fn rvws_mut(&mut self) -> &mut [[[f64; 3]; 3]] {
        &mut self.rvws
    }

    /// Writing through `history.ts[...]` (a numpy view in Python). Only the
    /// upstream test of `copy` does so.
    #[doc(hidden)]
    pub fn ts_mut(&mut self) -> &mut [f64] {
        &mut self.ts
    }

    /// The number of states the storage can hold before it must grow: 0 for a
    /// new history, 16 after the first `add`, then doubling; the length of the
    /// arrays after `from_vectorization` and `copy`.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// `len(history)`.
    pub fn len(&self) -> usize {
        self.ts.len()
    }

    /// `history.empty`.
    pub fn empty(&self) -> bool {
        self.ts.is_empty()
    }

    /// `history.empty` under the name clippy expects next to `len`.
    pub fn is_empty(&self) -> bool {
        self.empty()
    }

    /// `history[i]` for `i` of either sign (`range(len)[i]`): a copy of the
    /// state (the Python `BallState.rvw` is a view of the storage, quirk
    /// Q-O6). `IndexError` outside `-len..len`.
    pub fn get(&self, i: isize) -> Result<BallState> {
        let len = self.len() as isize;
        let idx = if i < 0 { i + len } else { i };
        if idx < 0 || idx >= len {
            return Err(Error::Index("range object index out of range".to_string()));
        }
        Ok(self.state_at(idx as usize))
    }

    /// `BallState(self._rvws[i], self._ss[i], self._ts[i])`: `s` goes through
    /// `int()` (truncation); the arrays only ever hold finite, `i64`-sized
    /// motion states (see [`BallHistory::from_vectorization`]).
    fn state_at(&self, i: usize) -> BallState {
        BallState {
            rvw: self.rvws[i],
            s: self.ss[i].trunc() as MotionState,
            t: self.ts[i],
        }
    }

    /// `iter(history)`: the states in order.
    pub fn iter(&self) -> impl Iterator<Item = BallState> + '_ {
        (0..self.len()).map(|i| self.state_at(i))
    }

    /// Append a state. The state's values are copied. `AssertionError` if
    /// `state.t < history[-1].t` (also when `state.t` is NaN).
    pub fn add(&mut self, state: &BallState) -> Result<()> {
        if let Some(last) = self.ts.last() {
            // `assert state.t >= last`: false for NaN on either side.
            let nondecreasing = matches!(
                state.t.partial_cmp(last),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            );
            if !nondecreasing {
                return Err(Error::Assertion(String::new()));
            }
        }

        if self.len() == self.capacity {
            self._grow();
        }

        self.rvws.push(state.rvw);
        self.ss.push(state.s as f64);
        self.ts.push(state.t);
        Ok(())
    }

    /// `_grow()`: `capacity = max(16, 2 * capacity)`.
    fn _grow(&mut self) {
        self.capacity = std::cmp::max(16, 2 * self.capacity);
    }

    /// `copy()`: through `from_vectorization`, so the copy's capacity is its
    /// length.
    pub fn copy(&self) -> BallHistory {
        BallHistory {
            rvws: self.rvws.clone(),
            ss: self.ss.clone(),
            ts: self.ts.clone(),
            capacity: self.ts.len(),
        }
    }

    /// `vectorize()`: copies of the three arrays. `ValueError` if the history
    /// is empty.
    pub fn vectorize(&self) -> Result<(Vec<[[f64; 3]; 3]>, Vec<f64>, Vec<f64>)> {
        if self.empty() {
            return Err(Error::Value(
                "History is empty. If calling `history_cts.vectorize()`, you may have \
                 forgotten to continuize your shot (`pt.continuize(shot, inplace=True)`."
                    .to_string(),
            ));
        }

        Ok((self.rvws.clone(), self.ss.clone(), self.ts.clone()))
    }

    /// `from_vectorization(vectorization)`: the inverse of `vectorize`; `None`
    /// gives an empty history. `ValueError("History times must be
    /// nondecreasing")` if a time is smaller than the one before it.
    ///
    /// Two checks that Python makes later, when the history is read, are made
    /// here, because the arrays of a Rust history cannot be inconsistent: the
    /// three arrays must have the same length, and every motion state must be
    /// convertible to `int` (`ValueError` for NaN, `OverflowError` for
    /// infinity or a value beyond 64 bits).
    pub fn from_vectorization(
        vectorization: Option<(&[[[f64; 3]; 3]], &[f64], &[f64])>,
    ) -> Result<BallHistory> {
        let Some((rvws, ss, ts)) = vectorization else {
            return Ok(BallHistory::default());
        };

        let diffs = numpy::diff(ts);
        if diffs.iter().any(|d| *d < 0.0) {
            return Err(Error::Value(
                "History times must be nondecreasing".to_string(),
            ));
        }
        if rvws.len() != ts.len() || ss.len() != ts.len() {
            return Err(Error::Value(format!(
                "History arrays must have the same length, got {}, {} and {}",
                rvws.len(),
                ss.len(),
                ts.len()
            )));
        }
        for s in ss {
            int_from_float(*s)?;
        }

        Ok(BallHistory {
            rvws: rvws.to_vec(),
            ss: ss.to_vec(),
            ts: ts.to_vec(),
            capacity: ts.len(),
        })
    }

    /// `from_states(states)`: add each state in turn (`AssertionError` if the
    /// times decrease).
    pub fn from_states(states: &[BallState]) -> Result<BallHistory> {
        let mut history = BallHistory::default();
        for state in states {
            history.add(state)?;
        }
        Ok(history)
    }
}

/// Reshape `np.array(v)` to `(-1, 3, 3)`.
fn rvws_of(array: &NdArray) -> Result<Vec<[[f64; 3]; 3]>> {
    let (chunks, rest) = array.data.as_chunks::<9>();
    if !rest.is_empty() {
        return Err(Error::Value(format!(
            "cannot reshape array of size {} into shape (3,3)",
            array.data.len()
        )));
    }
    Ok(chunks
        .iter()
        .map(|c| [[c[0], c[1], c[2]], [c[3], c[4], c[5]], [c[6], c[7], c[8]]])
        .collect())
}

/// The history hooks of `objects/ball/datatypes.py`:
///
/// * msgpack: `None` when empty, else the list `[rvws (N,3,3), ss (N,), ts (N,)]`
///   of three arrays; reading takes the same (also nested lists), or `None`;
/// * JSON and YAML: `{"states": [{"rvw": 3x3 list, "s": int, "t": float}, ...]}`
///   with `rvw` as nested lists in both; reading builds the history state by
///   state (`KeyError` for a missing key, `AssertionError` for decreasing
///   times).
impl Structure for BallHistory {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match fmt {
            SerializeFormat::MSGPACK => {
                if self.empty() {
                    return Value::Null;
                }
                Value::List(vec![
                    Value::Array(NdArray::new(
                        vec![self.len(), 3, 3],
                        self.rvws.iter().flatten().flatten().copied().collect(),
                    )),
                    Value::Array(NdArray::from_1d(&self.ss)),
                    Value::Array(NdArray::from_1d(&self.ts)),
                ])
            }
            SerializeFormat::JSON | SerializeFormat::YAML => {
                let states = self
                    .iter()
                    .map(|state| {
                        MapBuilder::new(fmt)
                            .raw("rvw", NdArray::from_rvw(&state.rvw).tolist())
                            .field("s", &state.s)
                            .field("t", &state.t)
                            .build()
                    })
                    .collect();
                MapBuilder::new(fmt)
                    .raw("states", Value::List(states))
                    .build()
            }
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        match fmt {
            SerializeFormat::MSGPACK => {
                if v.is_null() {
                    return BallHistory::from_vectorization(None);
                }
                let items = match v {
                    Value::List(items) if items.len() == 3 => items,
                    other => {
                        return Err(Error::Value(format!(
                            "expected [rvws, ss, ts], got a {}",
                            other.type_name()
                        )));
                    }
                };
                let rvws = rvws_of(&NdArray::structure(&items[0], fmt)?)?;
                let ss = NdArray::structure(&items[1], fmt)?.data;
                let ts = NdArray::structure(&items[2], fmt)?.data;
                BallHistory::from_vectorization(Some((&rvws, &ss, &ts)))
            }
            SerializeFormat::JSON | SerializeFormat::YAML => {
                let states = match v.get("states") {
                    Some(Value::List(states)) => states,
                    Some(other) => {
                        return Err(Error::Type(format!(
                            "'{}' object is not iterable as a list of states",
                            other.type_name()
                        )));
                    }
                    None => return Err(Error::Key("'states'".to_string())),
                };
                let mut history = BallHistory::default();
                for d in states {
                    let field = |name: &str| -> Result<&Value> {
                        d.get(name).ok_or_else(|| Error::Key(format!("'{name}'")))
                    };
                    let rvw = NdArray::from_nested(field("rvw")?)?;
                    if rvw.shape != [3, 3] {
                        return Err(Error::Value(format!(
                            "could not broadcast input array from shape {:?} into shape (3, 3)",
                            rvw.shape
                        )));
                    }
                    let s = i64::structure(field("s")?, fmt)?;
                    let t = f64::structure(field("t")?, fmt)?;
                    let mut state = BallState::new([[0.0; 3]; 3], s, t);
                    for (i, row) in state.rvw.iter_mut().enumerate() {
                        row.copy_from_slice(&rvw.data[i * 3..i * 3 + 3]);
                    }
                    history.add(&state)?;
                }
                Ok(history)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Ball
// ---------------------------------------------------------------------------

/// A billiards ball: its parameters, its state, its history (the simulated
/// states) and `history_cts` (the continuized states), and what rendering
/// needs (ballset, initial orientation).
///
/// When the system is simulated, `state` is updated event by event and a copy
/// of it is appended to `history`; continuizing fills `history_cts`.
///
/// `PartialEq` is attrs' `__eq__` over the seven fields.
#[derive(Debug, Clone)]
pub struct Ball {
    /// An ID for the ball (use strings: "1" not 1).
    pub id: String,
    /// The ball's current state.
    pub state: BallState,
    /// The ball's physical parameters.
    pub params: BallParams,
    /// The ballset the ball belongs to (important when rendering).
    pub ballset: Option<BallSet>,
    /// The orientation of the rendered ball at `t = 0`.
    pub initial_orientation: BallOrientation,
    /// The ball's state history.
    pub history: BallHistory,
    /// The ball's continuous state history.
    pub history_cts: BallHistory,
}

impl PartialEq for Ball {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.state == other.state
            && self.params == other.params
            && self.ballset == other.ballset
            && self.initial_orientation == other.initial_orientation
            && self.history == other.history
            && self.history_cts == other.history_cts
    }
}

impl Ball {
    /// `Ball(id)`: every other field at its default, including a random
    /// `initial_orientation` (**four draws** from the numpy global generator).
    pub fn new(id: &str) -> Ball {
        Ball::from_fields(
            id,
            BallState::default(),
            BallParams::default(),
            None,
            BallOrientation::random(),
            BallHistory::default(),
            BallHistory::default(),
        )
    }

    /// `Ball(id, state, params, ballset, initial_orientation, history,
    /// history_cts)` with every argument given: draws nothing. (A struct
    /// literal does the same.)
    pub fn from_fields(
        id: &str,
        state: BallState,
        params: BallParams,
        ballset: Option<BallSet>,
        initial_orientation: BallOrientation,
        history: BallHistory,
        history_cts: BallHistory,
    ) -> Ball {
        Ball {
            id: id.to_string(),
            state,
            params,
            ballset,
            initial_orientation,
            history,
            history_cts,
        }
    }

    /// The displacement vector: `state.rvw[0]` (a copy; write
    /// `ball.state.rvw[0] = ..` to change it).
    pub fn xyz(&self) -> [f64; 3] {
        self.state.rvw[0]
    }

    /// The velocity vector: `state.rvw[1]` (a copy).
    pub fn vel(&self) -> [f64; 3] {
        self.state.rvw[1]
    }

    /// The angular velocity vector: `state.rvw[2]` (a copy).
    pub fn avel(&self) -> [f64; 3] {
        self.state.rvw[2]
    }

    /// `set_ballset(ballset)`: assigns the ballset. Upstream then calls
    /// `attrs.validate(self)`, which does nothing because `Ball` has no
    /// validators (quirk Q-O7): an id that the ballset has no model for is
    /// only noticed later, in `BallSet::ball_path`.
    pub fn set_ballset(&mut self, ballset: BallSet) {
        self.ballset = Some(ballset);
    }

    /// `copy(drop_history)`: `state` and both histories are copied (the
    /// histories empty if `drop_history`); `params`, `initial_orientation`
    /// and `ballset` are frozen and shared in Python, equal copies here.
    pub fn copy(&self, drop_history: bool) -> Ball {
        let (history, history_cts) = if drop_history {
            (BallHistory::default(), BallHistory::default())
        } else {
            (self.history.copy(), self.history_cts.copy())
        };
        Ball {
            id: self.id.clone(),
            state: self.state.copy(),
            params: self.params,
            ballset: self.ballset.clone(),
            initial_orientation: self.initial_orientation,
            history,
            history_cts,
        }
    }

    /// `Ball.create(id, xy=xy, ballset=ballset, **kwargs)`: the keyword
    /// arguments of `BallParams` are the `params` argument. A given `xy` sets
    /// the position to `(x, y, R)`. Draws four numbers for the orientation.
    pub fn create(
        id: &str,
        xy: Option<[f64; 2]>,
        ballset: Option<BallSet>,
        params: BallParams,
    ) -> Ball {
        let mut ball = Ball::new(id);
        ball.ballset = ballset;
        ball.params = params;

        if let Some(xy) = xy {
            ball.state.rvw[0] = [xy[0], xy[1], ball.params.R];
        }

        ball
    }

    /// `Ball.dummy(id)`: a ball with the default everything (Python's default
    /// id is `"dummy"`).
    pub fn dummy(id: &str) -> Ball {
        Ball::new(id)
    }
}

/// The attrs layout: `id`, `state`, `params`, `ballset` (`None` or its name),
/// `initial_orientation`, `history`, `history_cts`. Every key but `id` may be
/// missing; a missing `initial_orientation` is drawn randomly (four numbers
/// from the numpy generator), a missing `state`, `params` or history is the
/// default.
impl Structure for Ball {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("state", &self.state)
            .field("params", &self.params)
            .field("ballset", &self.ballset)
            .field("initial_orientation", &self.initial_orientation)
            .field("history", &self.history)
            .field("history_cts", &self.history_cts)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Ball", v, fmt)?;
        Ok(Ball {
            id: f.req("id")?,
            state: f.opt("state", BallState::default)?,
            params: f.opt("params", BallParams::default)?,
            ballset: f.opt("ballset", || None)?,
            initial_orientation: f.opt("initial_orientation", BallOrientation::random)?,
            history: f.opt("history", BallHistory::default)?,
            history_cts: f.opt("history_cts", BallHistory::default)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_starts_at_zero_and_doubles_from_sixteen() {
        let mut history = BallHistory::default();
        assert_eq!(history.capacity(), 0);
        let state = BallState::default();
        history.add(&state).unwrap();
        assert_eq!(history.capacity(), 16);
    }
}
