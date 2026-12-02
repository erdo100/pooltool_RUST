# Appendix C: core data types

Every field of the Python classes, in Python's declaration order (which is also
the order of the keys in files), with its Rust type. "attrs" means
`@attrs.define`; `init=False` fields are not constructor arguments and, unless
stated, are **not** written to files (cattrs skips them). Default values are the
Python defaults and must be the Rust `Default`/constructor defaults.

Conventions used below (CONTRACT.md section 2):

* `Vec3 = [f64; 3]`, `Rvw = [[f64; 3]; 3]` (rows r, v, w). Both are plain arrays;
  ptmath uses the same types.
* `IndexMap`/`IndexSet` = `crate::compat::{IndexMap, IndexSet}`.
* `MotionState = i64` (`crate::constants`).
* Field names are the Python names, also when they are upper case (`R`, `M`, `V0`).
* "cached property" = a method computing the value on every call (results are
  bit-identical; nothing is cached).
* Every type here implements `Clone`, `Debug` and `crate::serialize::Structure`
  (CONTRACT.md 6). `PartialEq` follows the Python `__eq__` (NaN-equal arrays where
  Python uses `utils.dataclasses.are_dataclasses_equal`).

## C.1 `objects/ball/params.rs` (C07)

`BallParams` (attrs frozen; `#[derive(Clone, Copy, PartialEq)]`)

| field | Rust | default |
|---|---|---|
| `m` | `f64` | 0.170097 |
| `R` | `f64` | 0.028575 |
| `u_s` | `f64` | 0.2 |
| `u_r` | `f64` | 0.01 |
| `u_sp_proportionality` | `f64` | `10.0 * 2.0 / 5.0 / 9.0` (evaluate in this order) |
| `u_b` | `f64` | 0.05 |
| `e_b` | `f64` | 0.95 |
| `e_t` | `f64` | 0.5 |
| `e_c` | `f64` | 0.85 |
| `f_c` | `f64` | 0.2 |
| `g` | `f64` | 9.81 |

`BallParams::new(..) -> Result<Self>` validates `u_s, u_r, u_sp_proportionality,
u_b, f_c > 0` (`ValueError("{name} must be positive, got {value}")`, value via
`compat::python::float_repr`). Cached property `u_sp() = u_sp_proportionality * R`.
`PrebuiltBallParams` (`str_enum!`: `POOL_GENERIC = "pool_generic"`,
`SNOOKER_GENERIC = "snooker_generic"`, `BILLIARD_GENERIC = "billiard_generic"`),
`BallParams::default_for(game_type)`, `BallParams::prebuilt(name)`; presets in
`port/inventory/objects.md` 7.2.

## C.2 `objects/ball/sets.rs` (C07)

`BallSet { name: String }` (frozen). `BallSet::new(name) -> Result<BallSet>`
validates the directory `assets::model_dir()/balls/<name>` with the upstream
condition `not exists and not is_dir` (quirk Q-O10). `ids()` returns the stems of
`*glb` files **sorted** (Python returns file-system order; see quirk Q-O10),
`ball_path(id)`, `conversion.json` mapping. `ballsets()` and `get_ballset_names()`
return names sorted (`billiard`, `generic_snooker`, `pooltool_pocket`, which is
also what upstream returns on Windows).

## C.3 `objects/ball/datatypes.rs` (C07)

`BallOrientation` (frozen): `pos: [f64; 4]`, `sphere: [f64; 4]` (quaternions
`(w, x, y, z)`). `BallOrientation::random()` draws `np.random.rand(4)` from the
numpy legacy global generator (`ptmath::compat::random`) and divides by
`norm3d` of the first three components (quirk Q-O5); `pos = [1.0; 4]`.

`BallState` (`eq=False`, custom eq)

| field | Rust | default |
|---|---|---|
| `rvw` | `Rvw` | (no default; `BallState::default()` = `[[NaN,NaN,NaN],[0,0,0],[0,0,0]]`) |
| `s` | `MotionState` | `STATIONARY` in `default()` |
| `t` | `f64` | 0.0 |

`BallHistory` (all fields private, `init=False`): store `rvws: Vec<Rvw>`,
`ss: Vec<f64>` (motion states as float64, as Python stores them), `ts: Vec<f64>`.
Methods: `rvws()`, `ss()`, `ts()` (slices), `len`, `is_empty` (`empty`),
`get(i: isize) -> Result<BallState>` (negative indices like Python, `IndexError`
otherwise; returns a copy, see quirk Q-O6), `add(state) -> Result<()>`
(`AssertionError` when `state.t` < last t), `vectorize() -> Result<(Vec<Rvw>, Vec<f64>, Vec<f64>)>`
(`ValueError` if empty), `from_vectorization(Option<..>) -> Result<Self>`
(`ValueError("History times must be nondecreasing")`), `from_states`, `copy`,
`iter`. Python's capacity doubling is an implementation detail and is not
reproduced (`capacity()` returns `max(16, next power of two)` only if a test needs it).

`Ball`

| field | Rust | default |
|---|---|---|
| `id` | `String` | required |
| `state` | `BallState` | `BallState::default()` |
| `params` | `BallParams` | `BallParams::default()` (eight-ball/pool values) |
| `ballset` | `Option<BallSet>` | `None` |
| `initial_orientation` | `BallOrientation` | `BallOrientation::random()` (**draws 4 numbers** from the numpy global stream on every construction without an explicit orientation) |
| `history` | `BallHistory` | empty |
| `history_cts` | `BallHistory` | empty |

Properties `xyz()`, `vel()`, `avel()` return copies of the rows of `state.rvw`;
callers that mutate write `ball.state.rvw[0] = ...`. `Ball::create(id, xy: Option<[f64;2]>, ballset, params: BallParams)`,
`Ball::dummy(id)`, `copy(drop_history: bool)`, `set_ballset` (no validation, quirk Q-O7).

## C.4 `objects/cue/datatypes.rs` (C09)

`CueSpecs` (frozen): `brand: String`, `M: f64`, `length: f64`, `tip_radius: f64`,
`shaft_radius_at_tip: f64`, `shaft_radius_at_butt: f64`, `end_mass: f64` (no
defaults). `PrebuiltCueSpecs` (`POOL_GENERIC`, `SNOOKER_GENERIC`, `BILLIARD_GENERIC`).

`Cue`

| field | Rust | default |
|---|---|---|
| `id` | `String` | `"cue_stick"` |
| `V0` | `f64` | 2.0 |
| `phi` | `f64` | 0.0 (degrees) |
| `theta` | `f64` | 0.0 (degrees, elevation) |
| `a` | `f64` | 0.0 |
| `b` | `f64` | 0.25 |
| `cue_ball_id` | `String` | `"cue"` |
| `specs` | `CueSpecs` | `CueSpecs::default()` (pool) |
| `model_name` | `Option<String>` | `None` |

`set_state` takes `CueState { V0: Option<f64>, phi, theta, a, b: Option<f64>, cue_ball_id: Option<String> }`
(all `None` = leave unchanged). `__repr__` (box drawing) is ported as `Display`.

## C.5 `objects/table/*` (C08)

`TableModelDescr { name: String }`; `TableType` (`POCKET = "pocket"`,
`BILLIARD = "billiard"`, `SNOOKER = "snooker"`, `OTHER = "other"`);
`TableName` (`SEVEN_FOOT_SHOWOOD = "7 Ft Showood"`, `SNOOKER_GENERIC = "Generic Snooker"`,
`BILLIARD_WIP = "Billiard (work in progress)"`, `SUMTOTHREE_WIP = "Sum to Three (work in progress)"`).
`PocketTableSpecs`, `BilliardTableSpecs`, `SnookerTableSpecs`: fields and defaults
in `port/inventory/objects.md` 7.6; Rust: `enum TableSpecs { Pocket(..), Billiard(..), Snooker(..) }`
replaces the Python `Protocol`.

`LinearCushionSegment` (frozen, custom eq): `id: String`, `p1: Vec3`, `p2: Vec3`,
`nose_radius: f64`, `direction: i64` (`CushionDirection::SIDE1 = 0`, `SIDE2 = 1`,
`BOTH = 2`; plain ints, default `BOTH`). Cached properties `height()`, `lx()`,
`ly()`, `l0()`, `unit_axis()`. Constructor returns `Result` (`AssertionError`
unless `p1[2] == p2[2]`).

`CircularCushionSegment` (frozen, custom eq): `id`, `center: Vec3`, `radius: f64`,
`nose_radius: f64`, `arc_start: f64`, `arc_span: f64`; cached `height()`, `a()`, `b()`.

`CushionSegments`: `linear: IndexMap<String, LinearCushionSegment>`,
`circular: IndexMap<String, CircularCushionSegment>` (insertion order matters,
see CONTRACT.md 2.5).

`Pocket` (frozen except `contains`; custom eq): `id`, `center: Vec3`, `radius: f64`,
`depth: f64 = 0.08`, `contains: IndexSet<String>` (written as a list in insertion
order; Python writes set order, quirk Q-O13). `add`, `remove` (`KeyError`).

`Table`

| field | Rust | default |
|---|---|---|
| `cushion_segments` | `CushionSegments` | required |
| `pockets` | `IndexMap<String, Pocket>` | required |
| `table_type` | `TableType` | required |
| `model_descr` | `Option<TableModelDescr>` | `None` |
| `height` | `f64` | 0.708 |
| `lights_height` | `f64` | 1.99 |

Properties `w()`, `l()`, `center()`, `has_linear_cushions()`, ...; constructors
`from_table_specs`, `prebuilt(TableName)`, `default(TableType)`, `from_game_type`.

## C.6 `objects/datatypes.rs` (C07)

`NullObject { id: String = "dummy" }`.

## C.7 `events/datatypes.rs` (C12)

`EventType` (`str_enum!`, values = lower-case names): `NONE, BALL_BALL,
BALL_LINEAR_CUSHION, BALL_CIRCULAR_CUSHION, BALL_POCKET, STICK_BALL, BALL_TABLE,
BALL_OFF_TABLE, SPINNING_STATIONARY, ROLLING_STATIONARY, ROLLING_SPINNING,
SLIDING_ROLLING` with `is_collision`, `is_transition`, `has_ball`,
`has_cushion`, `has_pocket`, `has_stick`.

`AgentType`: `NULL, CUE, BALL, POCKET, LINEAR_CUSHION_SEGMENT, CIRCULAR_CUSHION_SEGMENT`.

`Object` (Rust enum replacing the Python union): `Null(NullObject)`, `Cue(Cue)`,
`Ball(Ball)`, `Pocket(Pocket)`, `LinearCushionSegment(..)`, `CircularCushionSegment(..)`.

`Agent`: `id: String`, `agent_type: AgentType`, `initial: Option<Object>`,
`final_: Option<Object>` (file key `"final"`; `final` is a Rust keyword).

`Event`: `event_type: EventType`, `agents: Vec<Agent>`, `time: f64`; `ids()`,
`get_ball(id, initial) -> Result<&Ball>`, `get_pocket`, `get_cushion`,
`get_stick` (quirk Q-O1: ported with the upstream bug). Python's `Event.copy` is
shallow; the Rust `Clone` is deep, which is observably the same because agent
objects are never mutated after creation.

## C.8 `system/datatypes.rs` (C18)

`System`

| field | Rust | default |
|---|---|---|
| `cue` | `Cue` | required |
| `table` | `Table` | required |
| `balls` | `IndexMap<String, Ball>` | required (a `Vec<Ball>` converts by id, like `_convert_balls`) |
| `t` | `f64` | 0.0 |
| `events` | `Vec<Event>` | empty |

`System::new(cue, table, balls) -> Result<System>` runs the validator (keys equal
ids, equal `m` and `R`) and `__attrs_post_init__` (`ValueError` if the cue ball is
missing). `MultiSystem { multisystem: Vec<System>, active_index: Option<usize> }`
(`active_index` not written to files). The Python module global `multisystem` is
not a Rust global: the GUI owns its `MultiSystem` (port/gui.md 4).

## C.9 `evolution/event_based/cache.rs` (C18)

`TransitionCache { transitions: IndexMap<String, Event> }`,
`CollisionCache { times: IndexMap<EventType, IndexMap<Vec<String>, f64>> }`.

## C.10 `physics/resolve/*` (C14 to C17, C21)

Each model class is a struct with its parameters as fields, plus the
`init=False` fields `model` and `dim` as methods `model()` and `dim()` (constants).
Each slot is a Rust enum whose variants are the models in **registry order**
(the order of the Python registry lists), for example

```rust
pub enum BallBallStrategy {            // physics/resolve/ball_ball/mod.rs (C14)
    FrictionlessElastic(FrictionlessElastic),
    FrictionalMathavan(FrictionalMathavan),
    FrictionalInelastic2D(FrictionalInelastic2D),
    FrictionalInelastic3D(FrictionalInelastic3D),
}
```

Slot enums: `BallBallStrategy`, `BallBallFrictionStrategy` (`Average`, `Alciatore`),
`BallLCushionStrategy`, `BallCCushionStrategy` (both in `ball_cushion/mod.rs`, written by
C21 because they combine the models of C15 and C16), `BallPocketStrategy`, `StickBallStrategy`, `BallTableStrategy`,
`BallOffTableStrategy`, `BallTransitionStrategy`.

`Resolver` (C21): `ball_ball`, `ball_linear_cushion`, `ball_circular_cushion`,
`ball_pocket`, `stick_ball`, `ball_table`, `ball_off_table`, `transition` (the slot
enums) and `version: Option<i64>`.

`SimulationEngine` (C22): `is_3d: bool = false`, `resolver: Resolver`,
`detector: EventDetector` (`init=False`, built from `is_3d`).

## C.11 `ruleset/datatypes.rs` (C23)

| Python | Rust |
|---|---|
| `AIPlayer` Protocol | `trait AIPlayer: Send + Sync { fn decide(&self, system: &System, game: &dyn Ruleset, callback: Option<&mut dyn FnMut(&Action)>) -> Action; fn apply(&self, system: &mut System, action: &Action); }` |
| `Player` | `struct Player { name: String, ai: Option<Arc<dyn AIPlayer>> }`, `is_ai()` |
| `Log` | `struct Log { msgs: Vec<LogMsg>, timer: Timer, update: bool }`; `LogMsg { time, elapsed: String, msg: String, quiet: bool, sentiment: String, broadcast: bool }` |
| `BallInHandOptions` | `str_enum!` `NONE="none"`, `ANYWHERE="anywhere"`, `BEHIND_LINE="behind_line"`, `SEMICIRCLE="semicircle"` |
| `ShotConstraints` | `ball_in_hand`, `movable: Option<Vec<String>>`, `cueable: Option<Vec<String>>`, `hittable: Vec<String>` (Python tuple), `call_shot: bool`, `ball_call: Option<String> = None`, `pocket_call: Option<String> = None`; `cueball(&IndexMap<String, Ball>)`, `can_shoot()` |
| `ShotInfo` | `player: Player`, `legal: bool`, `reason: String`, `turn_over: bool`, `game_over: bool`, `winner: Option<Player>`, `score: Counter`, `rerack: bool = false` |
| `Ruleset` ABC | `struct RulesetBase { players: Vec<Player>, active_idx: usize, score: Counter, shot_number: i64, turn_number: i64, shot_constraints: ShotConstraints, shot_info: Option<ShotInfo>, log: Log }` plus `trait Ruleset` (below) |

```rust
pub trait Ruleset {
    fn base(&self) -> &RulesetBase;
    fn base_mut(&mut self) -> &mut RulesetBase;
    // abstract methods of the ABC
    fn build_shot_info(&mut self, shot: &System) -> Result<ShotInfo>;
    fn initial_shot_constraints(&self) -> ShotConstraints;
    fn next_shot_constraints(&mut self, shot: &System) -> Result<ShotConstraints>;
    fn respot_balls(&mut self, shot: &mut System) -> Result<()>;
    fn copy(&self) -> Result<Box<dyn Ruleset>>;          // NotImplementedError for most games
    // overridable, with the base behavior in free functions that overrides call
    // where Python calls super(): process_shot_base, advance_base
    fn process_shot(&mut self, shot: &mut System) -> Result<()> { process_shot_base(self, shot) }
    fn advance(&mut self, shot: &mut System) -> Result<()> { advance_base(self, shot) }
    fn process_and_advance(&mut self, shot: &mut System) -> Result<()> { /* process_shot then advance */ }
    // provided: active_player, last_player, set_next_player, player_order
}
```

`Counter` (`compat::python::Counter`, C01): insertion-ordered `IndexMap<String, i64>`
with Python semantics: missing key reads 0, `c[k] += n` keeps the key even at 0,
`add(&other)` (Python `+`) drops non-positive entries (quirk Q-N1).

Python `score` aliasing between `ShotInfo.score` and `Ruleset.score` (quirk
Q-D2): every place where Python assigns the same `Counter` object to both and later
mutates one is listed in `port/inventory/rules.md`; the Rust code copies the
counter at exactly the point where the aliasing would become observable and the
rules packages test the observable result (score shown in the HUD and returned
by `ShotInfo`).

## C.12 `ai/*` (C09, C10)

`Action { V0, phi, theta, a, b: f64 }` (`apply(&mut Cue)`, `from_cue`).
`PottingConfig { calculate_angle: fn(&Ball, &Ball, &Table, &Pocket) -> Result<f64>, choose_pocket: fn(&System, &Ball) -> Result<Option<Pocket>> }`.

## C.13 `config/mod.rs` (C13)

See `port/settings.md`.
