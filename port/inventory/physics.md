<!-- Copied from the wave-0 inventory; corrections are in CONTRACT.md section 0.3 and win over this text. -->

# Inventory: pooltool/physics/ and pooltool/evolution/ (upstream 05297116, 0.6.0)

Source root: `<upstream>/pooltool`. Paths below are relative to it. Line counts via `wc -l`. "jit" = `@jit(nopython=True, cache=const.use_numba_cache)` unless stated (`const.use_numba_cache = True`, constants.py:10; all jit uses in scope are exactly this form, no fastmath, no parallel, no njit alias).

Global conventions used everywhere in scope
- State arrays: `rvw` is `(3,3) float64`, rows r, v, w. Motion states are ints from `pooltool/constants.py`: stationary=0, spinning=1, sliding=2, rolling=3, pocketed=4, airborne=5, off_table=6. `nontranslating={0,1,4,6}`, `out_of_play={4,6}`. `EPS = np.finfo(float).eps*100` (~2.22e-14), `MIN_DIST = 1e-6`.
- `StrEnum` = `pooltool/utils/strenum.py` (str+Enum, `auto()` gives the lower-cased member name; `str()` is the plain value; serialized as its value).
- Ball is mutated in place (`ball.state.rvw[...] = ...`, `ball.state.s = ...`) by resolvers; many resolvers replace `ball.state` with a fresh `BallState(rvw, s)` which resets `t` to its default (the Resolver then sets `ball.state.t = event.time`, resolver.py:187-216).
- No randomness anywhere in scope (grep for random/rng/seed: none).
- All "cattrs/attrs" model classes are `@attrs.define` (slots classes, mutable). Every model class has `model: <Enum> = attrs.field(default=<member>, init=False, repr=False)`; most also `dim: Dim = attrs.field(default=..., init=False, repr=False)`. Registries are built as `{attrs.fields_dict(cls)["model"].default: cls}`.

## 0. Summary tables

### 0.1 Resolver defaults (VERSION = 14; physics/resolve/resolver.py:72, 78-149)

| Slot (Resolver field) | 2D default (`default_resolver`) | 3D default (`default_resolver_3d`) |
|---|---|---|
| ball_ball | `FrictionalInelastic2D(friction=AlciatoreBallBallFriction(a=0.009951, b=0.108, c=1.088))` | `FrictionalInelastic3D(friction=AlciatoreBallBallFriction(a=0.009951, b=0.108, c=1.088))` |
| ball_linear_cushion | `StrongeCompliantLinear2D(omega_ratio=1.8)` | `StrongeCompliantLinear3D(omega_ratio=1.8)` |
| ball_circular_cushion | `StrongeCompliantCircular2D(omega_ratio=1.8)` | `StrongeCompliantCircular3D(omega_ratio=1.8)` |
| ball_pocket | `CanonicalBallPocket()` | same |
| stick_ball | `InstantaneousPoint2D(english_throttle=1.0, squirt_throttle=1.0)` | `InstantaneousPoint3D(english_throttle=1.0, squirt_throttle=1.0)` |
| ball_table | `FrictionalInelasticTable(min_bounce_height=0.005)` | same |
| ball_off_table | `FreezeOffTable()` | same |
| transition | `CanonicalTransition()` | same |
| version | 14 | 14 |

Note: the class-level dataclass default for omega_ratio is 1.7, the Resolver defaults override it to 1.8. Note `a=0.009951` in the resolver vs class default `a=9.951e-3` (identical value).

### 0.2 Model catalogue: every model, parameters, defaults, dim

Enum values are the lower-cased member names (e.g. `frictional_inelastic_2d`). Fields marked (init=False) are not constructor args but ARE serialized (`_cattrs_include_init_false=True`).

**ball_ball** (`BallBallModel`: FRICTIONLESS_ELASTIC, FRICTIONAL_INELASTIC_2D, FRICTIONAL_INELASTIC_3D, FRICTIONAL_MATHAVAN)
| Class | model | dim | params (default) |
|---|---|---|---|
| FrictionlessElastic | frictionless_elastic | TWO | none |
| FrictionalInelastic3D | frictional_inelastic_3d | THREE | `friction: BallBallFrictionStrategy = AlciatoreBallBallFriction()` |
| FrictionalInelastic2D (subclass of 3D) | frictional_inelastic_2d | TWO | `friction` as 3D |
| FrictionalMathavan | frictional_mathavan | TWO | `friction = AlciatoreBallBallFriction()`, `num_iterations: int = 1000` |
ball_ball friction submodels (`BallBallFrictionModel`: AVERAGE, ALCIATORE): `AlciatoreBallBallFriction(a=9.951e-3, b=0.108, c=1.088)` model=alciatore; `AverageBallBallFriction()` (no params) model=average. Registry `ball_ball_friction_models`. Friction models carry no `dim`.

**ball_linear_cushion** (`BallLCushionModel`: MATHAVAN_2010, HAN_2005, IMPULSE_FRICTIONAL_INELASTIC_2D, IMPULSE_FRICTIONAL_INELASTIC_3D, STRONGE_COMPLIANT_2D, STRONGE_COMPLIANT_3D, UNREALISTIC) and **ball_circular_cushion** (`BallCCushionModel`, same seven members)
| Class suffix Linear/Circular | model | dim | params (default) |
|---|---|---|---|
| Mathavan2010 | mathavan_2010 | TWO | `max_steps: int = 1000`, `delta_p: float = 0.001` |
| Han2005 | han_2005 | TWO | none |
| ImpulseFrictionalInelastic2D | impulse_frictional_inelastic_2d | TWO | none |
| ImpulseFrictionalInelastic3D | impulse_frictional_inelastic_3d | THREE | none |
| StrongeCompliant2D | stronge_compliant_2d | TWO | `omega_ratio: float = 1.7` |
| StrongeCompliant3D | stronge_compliant_3d | THREE | `omega_ratio: float = 1.7` |
| Unrealistic | unrealistic | TWO | `restitution: bool = False` |
Class names: `Mathavan2010Linear/Circular`, `Han2005Linear/Circular`, `ImpulseFrictionalInelasticLinear2D/3D`, `ImpulseFrictionalInelasticCircular2D/3D`, `StrongeCompliantLinear2D/3D`, `StrongeCompliantCircular2D/3D`, `UnrealisticLinear/Circular`. Note the Mathavan solver function defaults (max_steps=5000, delta_p=1e-4) differ from the model class defaults (1000, 1e-3).

**stick_ball** (`StickBallModel`: INSTANTANEOUS_POINT_2D, INSTANTANEOUS_POINT_3D)
| InstantaneousPoint3D | instantaneous_point_3d | THREE | `english_throttle=1.0`, `squirt_throttle=1.0` |
| InstantaneousPoint2D (subclass) | instantaneous_point_2d | **BOTH** | same |

**ball_pocket** (`BallPocketModel`: CANONICAL): `CanonicalBallPocket()` dim BOTH, no params.
**ball_table** (`BallTableModel`: FRICTIONLESS_INELASTIC, FRICTIONAL_INELASTIC): `FrictionlessInelasticTable(min_bounce_height=0.005)`, `FrictionalInelasticTable(min_bounce_height=0.005)`; no `dim` (slot in SKIP_DIMENSION).
**ball_off_table** (`BallOffTableModel`: FREEZE): `FreezeOffTable()`; no `dim`.
**transition** (`BallTransitionModel`: CANONICAL): `CanonicalTransition()` dim BOTH.

Default model per collision type: ball_ball 2D=FRICTIONAL_INELASTIC_2D, 3D=FRICTIONAL_INELASTIC_3D; linear/circular cushion 2D=STRONGE_COMPLIANT_2D, 3D=STRONGE_COMPLIANT_3D (omega_ratio 1.8); stick_ball 2D=INSTANTANEOUS_POINT_2D, 3D=INSTANTANEOUS_POINT_3D; pocket=CANONICAL; ball_table=FRICTIONAL_INELASTIC (min_bounce_height 0.005); ball_off_table=FREEZE; transition=CANONICAL.

### 0.3 Polynomial root solvers used in detection (all from `ptmath/roots`, out of scope but the contract needs them)
- `ptmath.roots.quartic.solve(a,b,c,d,e)` = `_quartic_numba.solve` (Algorithm 1010 Orellana-De Michele, 742 lines, jit, returns `complex128[4]`, highest power first). `solve_many` exists, unused in scope.
- `ptmath.roots.quadratic.solve(a,b,c)` (52 lines, jit): returns `complex128[2]`, closed form with sign trick; linear case returns `[-c/b, nan]`; all-zero returns `[nan, nan]`.
- Realness test `is_real_number(root, ABS_OR_REL_CUTOFF=1e-3, RTOL=1e-3, ATOL=1e-9)` (roots/core.py:17-30): `|re|>1e-3` -> `|im|<1e-9`; elif `|re|>0` -> `|im|/|re|<1e-3`; else `im==0`.
- Caller picks the quadratic when the leading quartic coefficient is exactly 0.0 (explicit FIXME "quartic solver can't handle cubics or quadratics").

| Detector | Equation solved | Solver | Root selection |
|---|---|---|---|
| ball_ball 3D (`ball_ball_collision_time`) | quartic from relative parabola, `parabola_sphere_distance_quartic_coefficients(p12.T, R1+R2)`; if `C[4]==0.0` (asserts `C[3]==0.0`) quadratic.solve(C[2],C[1],C[0]) else quartic.solve(C[4..C[0]]) | quartic / quadratic | `get_smallest_approaching_root`: real (is_real_number), `0.0<=t<min`, `dot(r,v)<0` |
| ball_ball 2D (`ball_ball_collision_time_2d`) | quartic in (a..e) from 2D relative acceleration/velocity/position; `a==0.0` -> assert `b==0.0`, quadratic.solve(c,d,e) else quartic.solve(a,b,c,d,e) | quartic / quadratic | same `get_smallest_approaching_root` with p12 as (3,2) |
| linear cushion 3D (`ball_linear_cushion_segment_collision_time`) | quartic in rotated frame (`parabola_circle_distance_2d_quartic_coefficients`), same quadratic fallback | quartic / quadratic | `select_ball_linear_cushion_segment_collision_root`: real, `t>0`, contact z strictly inside `(start_z, end_z)`, `dot(xy_normal, v_xy) <= 0` |
| linear cushion 2D (`ball_vertical_plane_collision_time`) | quadratic(s) `A t^2+B t+C` (1 or 2 offsets by `direction` 0/1/else) | quadratic only | filters in code: `isnan` skip, `|im|<=EPS`, `re>EPS`, evolve to the root, `0<=s_score<=1` along p1-p2, approach speed `> EPS` |
| circular cushion 2D/on-table (`ball_vertical_cylinder_collision_time`) | quartic (A..E) at effective radius `r + sqrt((R+nose)^2-(h-R)^2)` | quartic.solve | `get_real_positive_smallest_root(roots, ABS_OR_REL_CUTOFF, RTOL, ATOL)` (real, `re>=0`, smallest) |
| circular cushion airborne (`parabola_torus_contact_time`) | iterated quartic (enclosing quadric) via `_first_entry_root` -> `quartic.solve` up to MAX_SOLVES=80 times | quartic | real (is_real_number), `t >= t_min-1e-12`, `slope<=0` (non-increasing) |
| pocket on-table (`ball_pocket_collision_time`) | quartic (A..E) | quartic.solve | `get_real_positive_smallest_root` |
| pocket airborne (`ball_pocket_collision_time_if_airborne`) | quadratic (C,D,E) for the xy-line vs pocket circle | quadratic.solve | both roots required real with `|im|<=1e-9` (own atol, not `is_real_number`); sorted r1<=r2; height tests |
| off_table (`ball_off_table_time`) | closed-form linear + `sqrt` of discriminant (no solver call) | none | see module section |
| `get_airborne_time` (physics/utils) | `-0.5 g t^2 + vz t + (z-R)=0` | quadratic.solve | `max(t1.real, t2.real)` (takes real parts, even if roots are complex) |
| make_kiss ball-ball, linear cushion (resolve side) | `|r+tv|=target` | quadratic.solve then `get_real_smallest_magnitude_root` | real root with smallest `|t|`; `inf` if none |
| stronge slip times | `scipy.optimize.toms748` (Python-side, not jit) | scipy | see stronge section |

## 1. pooltool/evolution/

### 1.1 `evolution/__init__.py` (12 lines)
Re-exports `SimulationEngine`, `continuize`, `interpolate_ball_states`, `simulate`. Imports: evolution.continuous, evolution.engine, evolution.event_based.simulate.

### 1.2 `evolution/engine.py` (71 lines)
Class `SimulationEngine` (`@attrs.define`):
| field | type | default |
|---|---|---|
| is_3d | bool | False |
| resolver | Resolver | `factory=Resolver.default` (called with NO args => always the 2D resolver, reading `~/.config/pooltool/physics/resolver.yaml`) |
| detector | EventDetector | `init=False`, `@detector.default` -> `EventDetector(is_3d=self.is_3d)` |
Methods: `__attrs_post_init__()` -> `_validate_dimensionality()`; `_validate_dimensionality()`: `required = Dim.THREE if is_3d else Dim.TWO`; for every `attrs.fields(type(resolver))` skipping names in `SKIP_DIMENSION` ({"ball_table","ball_off_table"}): `strategy = getattr(resolver, name)`; skip if not an attrs class (so `version` int is skipped); `AttributeError` if no `dim`; `ValueError` if `strategy.dim not in (required, Dim.BOTH)`. Friction sub-strategies are NOT checked (only top-level fields).
Numeric calls: none. File I/O: none directly (resolver YAML via Resolver.default).
Imports: evolution.event_based.detect (EventDetector), physics.dimensionality (SKIP_DIMENSION, Dim), physics.resolve (Resolver).
Quirks:
- engine.py:46-47: `SimulationEngine(is_3d=True)` with default resolver raises ValueError (2D resolver vs required THREE). 3D use needs `SimulationEngine(is_3d=True, resolver=Resolver.default(is_3d=True))`.
- Equality of "both" semantics: `InstantaneousPoint2D.dim == BOTH` but zeroes vz (allowed in 3D engine), `FrictionalMathavan` and Han/Mathavan/Unrealistic cushion are TWO only.

### 1.3 `evolution/continuous.py` (294 lines)
Functions:
| name | signature | purpose | jit |
|---|---|---|---|
| `continuize` | `(system: System, dt: float = 0.01, inplace: bool = False) -> System` | copy (unless inplace); for each ball `ball.history_cts = continuize_ball(ball, dt)` | no |
| `continuize_ball` | `(ball: Ball, dt: float) -> BallHistory` | `ball.history.vectorize()` then `_continuize_states(...)` then `BallHistory.from_vectorization` | no |
| `_continuize_states` | `(rvws, ss, ts, R, m, u_s, u_sp, u_r, g, dt) -> (rvws, ss, ts)` | evolve onto uniform grid | jit |
| `interpolate_ball_states` | `(ball: Ball, timestamps: NDArray|Sequence[float], *, extrapolate: bool=False) -> list[BallState]` | exact states at arbitrary times | no |
`_continuize_states` logic: `num_uniform = int((ts[-1]-ts[0]) // dt) + 1`; `num_states = num_uniform+1`; out[0]=state0; for `n in 1..num_uniform-1`: `t = ts[0] + n*dt`, advance `ref` while `ts[ref+1] <= t`, `evolve_ball_motion(int(ss[ref]), rvws[ref], R,m,u_s,u_sp,u_r,g, t-ts[ref])`; `out[-1]` = last state exactly. Note `ss` is a float64 array and cast with `int()`.
`interpolate_ball_states`: ValueError on empty history, non-ascending timestamps (`np.diff >= 0`), out of range without `extrapolate`; clamps outside range to `history[0]/[-1]` copies; `idx = searchsorted(ts, t, side="right")-1`; exact-match tolerance `abs(ts[idx]-t) < 1e-10` returns `history[idx].copy()`; else evolve and return `BallState(rvw, s, t)`.
numpy calls: `np.empty`, floor-division `//`, `np.asarray(dtype=float64)`, `np.all`, `np.diff`, `np.searchsorted`, `abs`.
Randomness none; I/O none.
Imports: constants, physics.evolve, objects.ball.datatypes (Ball, BallHistory, BallState), system.datatypes.System.
Quirks: `num_uniform` can be 1 when `ts[-1]-ts[0] < dt`, then out has 2 states (first and last); when `span` is an exact multiple of dt the last grid state (n = num_uniform-1, t = ts[0] + n*dt, equal to ts[-1] up to rounding) and the appended final state have the same time. Grid time is `ts[0] + n*dt` (multiplication, not accumulation).

### 1.4 `evolution/event_based/__init__.py` (0 lines), `_utils.py` (27 lines), `config.py` (16 lines)
- `config.INCLUDED_EVENTS: set[EventType]` = {NONE, BALL_BALL, BALL_LINEAR_CUSHION, BALL_CIRCULAR_CUSHION, BALL_POCKET, BALL_TABLE, BALL_OFF_TABLE, STICK_BALL, SPINNING_STATIONARY, ROLLING_STATIONARY, ROLLING_SPINNING, SLIDING_ROLLING} (all 12 event types). Imports events.datatypes.EventType.
- `_utils._system_has_energy(system: System) -> bool`: any ball with `s not in out_of_play` and `get_ball_energy(rvw,R,m,g) > 0.0`. Cue V0 not counted. Imports constants, physics.utils.get_ball_energy, system.datatypes.

### 1.5 `evolution/event_based/cache.py` (219 lines)
Plain functions: `_null() -> dict[str, Event]` -> `{"null": null_event(time=inf)}`; `_next_transition(ball: Ball) -> Event`; `_unstructure_collision_cache(cache) -> dict`; `_structure_collision_cache(data, _) -> CollisionCache`.
Classes (both `@attrs.define`):
`TransitionCache`: field `transitions: dict[str, Event] = factory(_null)`; methods `get_next() -> Event` (min by `event.time`, first-wins on ties via Python min), `copy()`, `update(event)` (for each BALL agent: `transitions[agent.id] = _next_transition(agent.final)`; asserts `agent.final` is Ball), classmethod `create(shot)` (one `_next_transition` per ball, NO "null" entry).
`CollisionCache`: field `times: dict[EventType, dict[tuple[str,...], float]] = factory(dict)`; property `size`; `copy()`; `_get_invalid_ball_ids(event)` (`event.ids[idx]` for idx in `event_type_to_ball_indices[event_type]`); `invalidate(event)`; classmethod `create()`.
`invalidate` removes, for every cached event type with ball-index set `{i}` or `{i,j}` (from events/utils `event_type_to_ball_indices`: BALL_BALL {0,1}, LINEAR/CIRCULAR_CUSHION {0}, BALL_POCKET {0}, STICK_BALL {1}, BALL_TABLE {0}, BALL_OFF_TABLE {0}, four transitions {0}), all keys whose ball position is in the invalid set. NONE has no entry (KeyError if invalidated with a NONE event, but update_caches is only called for non-done steps; with `include` containing NONE and a NONE event this could KeyError).
`_next_transition(ball)`: states stationary/pocketed/airborne/off_table -> `null_event(inf)`; spinning -> `spinning_stationary_transition(ball, t + get_spin_time)`; rolling -> `dtau_spin > dtau_roll` ? `rolling_spinning_transition(ball, t+dtau_roll)` : `rolling_stationary_transition(ball, t+dtau_roll)` (spin time strictly greater); sliding -> `sliding_rolling_transition(ball, t + get_slide_time)`; else `NotImplementedError`.
File I/O / formats: registers JSON-only cattrs hooks: `CollisionCache` unstructured to `{"times": {event_type_str: {"id1|id2": float}}}` (key tuple joined with `"|"`), structured back by splitting on `"|"`. (Ball IDs containing "|" would break; non-finite floats via python json: `Infinity` allowed.)
numpy: `np.inf` only. No jit.
Imports: constants, events (AgentType, Event, EventType, null_event, four transition constructors), events.utils.event_type_to_ball_indices, objects.ball.datatypes.Ball, physics.utils (get_roll_time, get_slide_time, get_spin_time), serialize (SerializeFormat, conversion), system.datatypes.System.
Quirks: cache.py `TransitionCache.create` has no null entry but `_null` default does (so `get_next()` of an empty-ball `create` raises ValueError on empty min); `CollisionCache.invalidate` mutates dicts while iterating `self.times.items()` only over inner key lists (safe).

### 1.6 `evolution/event_based/simulate.py` (212 lines)
Module constant `DEFAULT_ENGINE = SimulationEngine()` created at import time (so importing pooltool creates/reads `~/.config/pooltool/physics/resolver.yaml`).
Class `_SimulationState` (`@attrs.define`):
| field | type | default |
|---|---|---|
| shot | System | required |
| engine | SimulationEngine | required |
| t_final | float or None | None |
| include | set[EventType] | INCLUDED_EVENTS (shared mutable default object) |
| max_events | int | 0 |
| done | bool | init=False, False |
| num_events | int | init=False, 0 |
| collision_cache | CollisionCache | init=False, set in post-init `CollisionCache.create()` |
| transition_cache | TransitionCache | init=False, `TransitionCache.create(shot)` |
Methods: `init()` -> `shot.reset_history()`, `shot._update_history(null_event(time=0))`; `step() -> Event`; `update_caches(event)`; staticmethod `evolve(shot, dt)`.
`step()` algorithm: `event = engine.detector.get_next_event(shot, transition_cache=..., collision_cache=...)`; if `event.time == inf`: add null event at `shot.t` to history, `done=True`, return; `dt = event.time - shot.t`, `dt<0` -> `SimulateError`; `evolve(shot, dt)` (all balls, `BallState(rvw, s_old, shot.t+dt)`; the evolved state keeps the OLD `s`, i.e. `evolve_ball_motion`'s returned state is discarded); if `event.event_type in include`: `engine.resolver.resolve(shot, event)`; `shot._update_history(event)`; if `t_final is not None and shot.t >= t_final` -> null event, done; if `max_events > 0 and num_events > max_events` -> `shot.stop_balls()`, null event, done; `num_events += 1`.
`update_caches(event)`: only if `event.event_type in include`: `transition_cache.update(event)`; `collision_cache.invalidate(event)`.
`evolve`: per ball `evolve_ball_motion(state=ball.state.s, rvw, R, m, u_s, u_sp, u_r, g, t=dt)`, discards returned state.
Function `simulate(shot, engine=None, inplace=False, continuous=False, dt=None, t_final=None, include=INCLUDED_EVENTS, max_events=0) -> System`: copy unless inplace; default engine `DEFAULT_ENGINE`; loop `step(); if not done: update_caches(event)`; if `continuous`: `continuize(shot, dt=0.01 if dt is None else dt, inplace=True)`.
Imports: physics.evolve, error.SimulateError, events (Event, EventType, null_event), evolution.continuous.continuize, evolution.engine, cache, config, objects.ball.datatypes.BallState, system.datatypes.System.
Quirks:
- simulate.py:62,80: events whose type is not in `include` are still evolved to and recorded in history, but caches are not updated, so the same event is detected again at the same time forever (infinite loop unless `t_final`/`max_events` stops it).
- simulate.py:71: `num_events > max_events` (strict) so the loop resolves `max_events + 2` steps (num_events is incremented after the check).
- docstring of `t_final` says "event.time > t_final" but code is `shot.t >= t_final` after resolving that event.
- `include` default is the shared module-level set object (mutation would leak).
- `_SimulationState.step` evolve step discards the new motion state returned by `evolve_ball_motion`; motion-state changes only happen through transition events. Evolving a ball past its natural transition (should not happen because transitions are events) would silently keep the old state label but evolved rvw.

### 1.7 `evolution/event_based/introspection.py` (261 lines)
Debug/introspection tooling. Not used by simulate() or the GUI at this pin (only referenced by tests; grep finds only a comment elsewhere).
Functions: `_get_collision_events_from_cache(system, cache) -> list[Event]` (rebuilds Event objects from all cached times for the seven collision types); `simulate_with_snapshots(shot, output_path: Path|None=None, engine=None, t_final=None, include=INCLUDED_EVENTS, max_events=0) -> tuple[System, SimulationSnapshotSequence]`.
Classes:
- `SimulationSnapshot` (attrs.define): `step_number: int`, `system: System`, `next_event: Event`, `collision_cache: CollisionCache`, `transition_cache: TransitionCache`, `engine: SimulationEngine`. Methods: `get_prospective_events() -> list[Event]` (cached collision events + all transition events, sorted by time), `pre_evolve_system() -> System` (copy), `post_evolve_system(event) -> System` (copy, `_SimulationState.evolve(system, dt)`, `system.t += dt`), `post_resolve_system(event) -> System` (resolve + `_update_history`).
- `SimulationSnapshotSequence` (attrs.define): `steps: list[SimulationSnapshot] = []`, `engine: SimulationEngine = factory(SimulationEngine)` (reads resolver.yaml). Methods `add`, `__len__`, `__getitem__`, `save(path) -> Path` (`conversion.unstructure_to(self, path)`), classmethod `load(path)` (`conversion.structure_from`). Format chosen by the converter from the file suffix (json, msgpack, yaml; the cache has a JSON-only hook, so YAML/msgpack would use the default cattrs form for it).
`simulate_with_snapshots`: copies shot, runs `_SimulationState` steps; per step: copy of system pre-step, `event = step()`, snapshots of both caches AFTER step but BEFORE `update_caches`, then `update_caches` (if not done), records snapshot, saves the whole sequence after EVERY step if `output_path` (O(n^2) I/O).
Imports: events (many constructors), evolution.engine, cache, config, simulate (DEFAULT_ENGINE, _SimulationState), serialize (conversion, Pathish), system.datatypes.
Quirks: the "collision_cache" snapshot of step k holds the times as they were when step k detected (because detection populated them); `engine` in the snapshot is a shared reference. `SimulationSnapshotSequence.engine` default constructs a fresh default engine, ignoring `is_3d`.

## 2. pooltool/evolution/event_based/detect/

### 2.1 `detect/__init__.py` (31 lines)
Exports `EventDetector` and `get_next_{ball_ball,ball_circular_cushion,ball_linear_cushion,ball_off_table,ball_pocket,ball_table,stick_ball}_event`.

### 2.2 `detect/detector.py` (199 lines)
Function `_get_event_priority(event, shot) -> tuple[int, float]`: NONE -> (99, 0.0); STICK_BALL -> (1, `shot.cue.V0**2`); BALL_POCKET -> (2, ball energy); BALL_OFF_TABLE -> (3, ball energy); `event_type.is_transition()` -> (2, ball energy); BALL_BALL -> (4, `0.5 * m1*m2/(m1+m2) * squared_norm3d(v1 - v2)`); BALL_LINEAR_CUSHION/BALL_CIRCULAR_CUSHION/BALL_TABLE -> (4, ball energy); else (99, 0.0). Ball energy = `get_ball_energy(rvw,R,m,g)` of the ball's CURRENT (pre-resolve) state.
Class `EventDetector` (`@attrs.define`): `is_3d: bool = False`; classmethod `default()`; method `get_next_event(shot, *, transition_cache=None, collision_cache=None) -> Event`.
`get_next_event`: fresh caches if None; candidates in this order: (only if `shot.t == 0`) stick_ball; `transition_cache.get_next()`; linear cushion (`is_3d` passed); circular cushion; pocket; ball_ball (`is_3d` passed); if `is_3d`: ball_table, ball_off_table. `min_time = min(e.time)`; `inf` -> `null_event(inf)`; simultaneous = all candidates with `time == min_time` (exact float equality); one -> it; else `min(simultaneous, key=(tier, -energy))` (first in candidate order wins full ties).
numpy: `np.inf`. No jit. Imports: ptmath (squared_norm3d), events, cache, all detect modules, physics.utils.get_ball_energy, system.datatypes.System.
Quirks: stick_ball detection only at `shot.t == 0` exactly (comment states other detectors still run at t=0 to populate caches); `shot.cue.V0**2` (not energy) as priority.

### 2.3 `detect/ball_ball.py` (285 lines)
| function | signature | purpose | jit |
|---|---|---|---|
| `get_smallest_approaching_root` | `(roots: complex128[], p12: (3,n)) -> float` | smallest real root `0<=t<min` where `sum(r*v) < 0` (loop over n columns, r = p0+p1 t+p2 t^2, v = p1+2 p2 t); skip if closing `>= 0.0` | jit |
| `ball_ball_collision_time` | `(ball1, ball2) -> float` | 3D: two `ball_position_polynomial`s, `p12 = p1-p2`, quartic coefficients with `R1+R2`, quadratic fallback if `C[4]==0.0` | no |
| `ball_ball_collision_time_2d` | `(rvw1, rvw2, s1, s2, mu1, mu2, m1, m2, g1, g2, R) -> float` | legacy 2D version, uses `get_u_vec`, `cos/sin(phi)`, builds `p12 (3,2)`; `m1,m2` unused; uses `4*R*R` (assumes equal radii) | jit |
| `get_next_ball_ball_event` | `(shot, collision_cache, *, is_3d) -> Event` | fills cache for each unordered pair `itertools.combinations(balls.values(), 2)` not yet cached: out_of_play, or both nontranslating -> `inf`; `ptmath.is_overlapping(rvw1, rvw2, R1, R2)` -> `shot.t` (immediate); else `shot.t + dtau`; returns the `min` pair by time (`null_event(inf)` if no pairs) | no |
numpy/math: `np.empty`, `np.cos`, `np.sin`, `np.inf`; ptmath: angle, norm3d, is_overlapping, unit_vector; physics.utils.get_u_vec.
Imports: constants, ptmath, events (Event, EventType, ball_ball_collision, null_event), cache.CollisionCache, detect.ball_position_polynomial, detect.quartic_coefficients, physics.utils.get_u_vec, ptmath.roots (ABS_OR_REL_CUTOFF, ATOL, RTOL, is_real_number, quadratic, quartic), system.datatypes (Ball, System).
Quirks: ball_ball.py:106-108 and 199-202 `assert C[3]==0.0` / `assert b == 0.0` (AssertionError possible on tiny non-zero numerics); in 2D version the leading-zero test is exact `a == 0.0`; cache key is ordered `(ball1.id, ball2.id)` by dict order; overlapping pair returns time `shot.t` even if separating (relies on make_kiss + collision resolver); `ball_ball_collision_time_2d` for `s1` sliding vs rolling uses mu1 = u_s or u_r.

### 2.4 `detect/ball_position_polynomial.py` (49 lines)
`ball_position_polynomial(s: int, rvw, R, u_r, u_s, g) -> (3,3) float64` (jit): `p[0]=r`, `p[1]=v`, `p[2]` = half acceleration: stationary/spinning/pocketed/off_table -> 0; rolling -> `0.5*u_r*g*-(v/norm3d(v))`; sliding -> `0.5*u_s*g*-unit_vector(tangent_surface_velocity(rvw, -z_hat, R))`; airborne -> `[0,0,-0.5*g]`; else `ValueError`. numpy: `np.empty`, `np.zeros`, `np.array`. Imports: constants, ptmath (norm3d, unit_vector), physics.utils.tangent_surface_velocity.
Quirks: rolling with `|v|=0` divides by zero (NaN); sign convention `g>0` with acceleration `-g` in z.

### 2.5 `detect/quartic_coefficients.py` (98 lines)
Two jit functions returning `np.array` of 5 coefficients (increasing power, i.e. `[c0..c4]`, reversed when passed to quartic.solve): `parabola_sphere_distance_quartic_coefficients(xyz (3,3 rows=(const,lin,quad) per axis after .T), distance)`; `parabola_circle_distance_2d_quartic_coefficients(xy (2,3), center (2,), radius)`. numpy: `np.square`, `np.array`. Imports: constants. Note: ball_ball passes `p12.T` so `xyz[i]` is per-axis `(c0,c1,c2)`.

### 2.6 `detect/ball_cushion.py` (425 lines)
| function | signature | purpose | jit |
|---|---|---|---|
| `select_ball_linear_cushion_segment_collision_root` | `(roots, p (3,3), c (3,), cushion_length) -> float` | see root-selection table; uses `np.dot` | jit |
| `ball_linear_cushion_segment_collision_time` | `(ball, cushion: LinearCushionSegment)` | 3D. rotates by `rotation_matrix_from_vector_to_vector(cushion.unit_axis, +z)`, `rotate_vectors`, `rotate_vector(cushion.p1)`, circle coefficients with `nose_radius + R`, `norm3d(p2-p1)` length | no |
| `ball_vertical_plane_collision_time` | `(rvw, s, lx, ly, l0, p1, p2, direction, mu, m, g, R, nose_radius, height) -> float` | 2D plane model; `contact = sqrt((R+nose)^2 - (height-R)^2)` offset (inf if `<=0`); quadratic roots; evolves ball with `evolve_ball_motion(s, rvw, R, m, mu, 1, mu, g, t)` (u_s=mu, u_sp=1, u_r=mu) | jit |
| `ball_vertical_cylinder_collision_time` | `(rvw, s, a, b, r, mu, m, g, R, nose_radius, height) -> float` | on-table circular cushion quartic | jit |
| `get_next_ball_linear_cushion_event` | `(shot, collision_cache, *, is_3d) -> Event` | `null_event(inf)` if `not table.has_linear_cushions`; loop balls x linear segments uncached; nontranslating -> `inf`; 3D uses the segment function else plane function; returns min | no |
| `get_next_ball_circular_cushion_event` | `(shot, collision_cache) -> Event` | `null_event(inf)` if no circular cushions; airborne -> `parabola_torus_contact_time(rvw[0]-cushion.center, rvw[1], g, cushion.radius, R+nose_radius, arc_start, arc_span)` else cylinder function (note: no 3D flag; chosen by ball state) | no |
numpy/math: `np.dot`, `np.sqrt`, `np.cos`, `np.sin`, `np.isnan`, `np.abs`, `np.sign`, `np.array`, `min`.
Imports: constants, physics.evolve, ptmath (angle, norm3d, rotation_matrix_from_vector_to_vector, rotate_vectors, rotate_vector, roots.quadratic via `ptmath.roots.quadratic.solve`), events (ball_circular_cushion_collision, ball_linear_cushion_collision, null_event), cache, detect.ball_position_polynomial, detect.quartic_coefficients, detect.torus, objects.ball.datatypes.Ball, objects.table.components.LinearCushionSegment, physics.utils.get_u_vec, ptmath.roots, system.datatypes.
Quirks: ball_cushion.py:233 `approach_speed = -np.sign(signed_distance)*normal_speed` with `signed_distance==0` gives 0 -> skipped; the 2D plane function passes `mu` as both u_s and u_r to `evolve_ball_motion`, so a sliding ball that becomes rolling before the root decays with `u_s` instead of `u_r` afterwards (ball_cushion.py:223); the 2D plane model ignores `p` of `ball_position_polynomial`; linear 3D path `assert C[3]==0.0`; docstring of the linear event function says "2D mode" but it serves both; `ball.state.s in nontranslating` is checked on the ball while `state` local var is used elsewhere (equivalent); in the circular function a stale `unit` of `cushion.center` is relative 3D vector (center is a 3-array).

### 2.7 `detect/torus.py` (343 lines)
Constants `MAX_SOLVES = 80`, `RESIDUAL_TOL = 1e-14`, `C_FLOOR = 1e-9`.
All jit: `torus_contact_windows(X0,Y0,Z0,vx,vy,vz,g,r,D) -> (n,lo0,hi0,lo1,hi1)` (bounding cylinder `r+D` and height band `|z|<=D`, `t>=0`, at most two windows, `alpha < 1e-14` treated as no horizontal motion); `torus_residual(t, ...) -> float` (`(rho-r)^2+Z^2-D^2`); `_first_entry_root(a0..a4, t_min) -> float` (quartic.solve(a4..a0), real by `is_real_number`, `t >= t_min-1e-12`, slope `<= 0`); `_contact_time_in_window(lo,hi,...) -> float` (iteration of enclosing quadric with `c = max(rho(t_k), C_FLOOR)`, `k = 1 - r/c`; stop when `torus_residual <= 1e-14`; give up with inf if `t_next == inf` or `t_next > hi + 1e-9`); `_half_line(f0,f1) -> (lo,hi)`; `_wedge_interval(X0,Y0,vx,vy,start,span)` (uses cos/sin of arc angles); `arc_intervals(X0,Y0,vx,vy,arc_start,arc_span) -> (m, lo0,hi0,lo1,hi1)`; `_contact_time_in_arc_window(lo,hi,m,a0,b0,a1,b1,...)`; `parabola_torus_contact_time(p0, v, g, r, D, arc_start, arc_span) -> float`.
numpy: `np.sqrt`, `np.cos`, `np.sin`, `np.pi`, `np.inf`, `max`, `min`.
Imports: constants, ptmath.roots (ABS_OR_REL_CUTOFF, ATOL, RTOL, is_real_number, quartic).
Quirks: torus.py:215 after `MAX_SOLVES` iterations without convergence the function returns `t_k` (a non-converged time, not inf); the result is not checked to be the first physical contact in the second window; modules `arc_intervals` for `arc_span >= 2pi` returns unbounded interval; `m==0` check but `arc_intervals` already returns count 0 as `0, inf...`.

### 2.8 `detect/ball_pocket.py` (216 lines)
jit: `ball_pocket_collision_time(rvw, s, a, b, r, mu, m, g, R) -> float` (inf for spinning/pocketed/stationary/off_table; airborne -> airborne function; else quartic A..E with `get_real_positive_smallest_root`); `ball_pocket_collision_time_if_airborne(rvw, a, b, r, g, R) -> float` (Strategy 1: land inside circle -> `max(float(airborne_time - EPS), 0.0)`; Strategy 2: `quadratic.solve(C,D,E)` of xy-line vs circle, both roots need `|imag| <= 1e-9`, sorted, `r1 < 0 -> inf`, heights `h0 = -0.5 g r1^2 + vz r1 + z0 < R -> inf`, `hf > 7/5 R -> inf`, else `(r1+r2)/2`). Non-jit: `get_next_ball_pocket_event(shot, collision_cache) -> Event` (null if `not table.has_pockets`; per ball x pocket uncached: nontranslating -> inf; `mu = u_s if sliding else u_r`; min).
numpy: `np.cos`, `np.sin`, `abs`.
Imports: constants, ptmath (angle, norm3d, norm2d), events, cache, physics.utils (get_airborne_time, get_u_vec), ptmath.roots, system.datatypes.
Quirks: ball_pocket.py:132 time `airborne_time - EPS` ("just less than" the table collision); airborne `m` and `mu` args unused there; airborne ball uses `norm2d` and `phi` of velocity (not exact: `bx = v cos(phi)` recomputed); quartic with `A == 0` (e.g. rolling ball with `u_r`... A is `0.5(ax^2+ay^2)`, nonzero while moving) fine, but there is NO quadratic fallback in ball_pocket/ball_cushion cylinder for leading coefficient zero (rolling `u` unit vector gives `ax,ay != 0` unless `mu=0`).

### 2.9 `detect/ball_off_table.py` (171 lines)
jit `ball_off_table_time(rvw, s, x_min, x_max, y_min, y_max, pocket_a, pocket_b, pocket_r, R, g) -> float` (only airborne; straight line xy; `t_edge` = min over edge crossings (clamped to 0), `t_land = get_airborne_time`; for each pocket circle `disc = B^2 - 4AC`, `disc <= 0` skip, `t_in,t_out`, skip if `t_out <= t_edge or t_in > t_land`, `t_off = max(t_off, t_out)`; `A = vx^2+vy^2` can be 0 only when `t_edge==inf` returned earlier). Non-jit: `off_table_bounds(table) -> (0.0, table.w, 0.0, table.l)`; `pocket_circles(table) -> (a[], b[], r[])` (float64 arrays in `table.pockets.values()` order); `get_next_ball_off_table_event(shot, collision_cache) -> Event` (only 3D; stale balls only; min over cache; ValueError if no balls).
numpy/math: `np.array`, `math.sqrt`, `min`, `max`.
Imports: constants, events (Event, EventType, ball_off_table_collision), cache, objects.table.datatypes.Table, physics.utils.get_airborne_time, system.datatypes.System.
Quirks: result is a duration (not absolute); bounds assume the playing surface spans `[0,w]x[0,l]`; no check that the airborne ball is actually still above the table at the edge crossing (`t_land` only used for pockets).

### 2.10 `detect/ball_table.py` (56 lines)
jit `ball_table_collision_time(rvw, s, g, R) -> float` (inf unless airborne, else `get_airborne_time`); `get_next_ball_table_event(shot, collision_cache) -> Event` (3D only; one cache key `(ball.id,)`; `min` raises ValueError if there are no balls). Imports: constants, events, cache, physics.utils.get_airborne_time, system.datatypes.

### 2.11 `detect/stick_ball.py` (48 lines)
`get_next_stick_ball_event(shot, collision_cache) -> Event`: cache key `(cue.id, cue.cue_ball_id)`; if cached return event with cached time; else `0.0` if `shot.t==0 and cue ball not in out_of_play and not _system_has_energy(shot) and cue.V0 > 0`, else inf. Imports: constants, events, `_utils._system_has_energy`, cache, system.datatypes. No numpy except `np.inf`.

## 3. pooltool/physics/ (top level)

### 3.1 `physics/__init__.py` (91 lines)
Re-exports (public API): `evolve_ball_motion`, `display_models`, all `*Model` enums and `*_models` registries, `RESOLVER_PATH`, `RESOLVER_3D_PATH`, `Resolver`, and from utils `get_airborne_time, get_ball_energy, get_roll_time, get_slide_time, get_spin_time, get_u_vec, rel_velocity, surface_velocity, surface_velocity_vw`. Circular-import note: `ball_table/frictional_inelastic` does `import pooltool.physics as physics` and calls `physics.surface_velocity`.

### 3.2 `physics/dimensionality.py` (35 lines)
`Dim(StrEnum)`: TWO, THREE, BOTH (values "two","three","both"). `SKIP_DIMENSION: frozenset[str] = frozenset({"ball_table", "ball_off_table"})`. Imports: utils.strenum.

### 3.3 `physics/utils.py` (309 lines)
All jit except `get_ball_energy`:
| function | signature | purpose |
|---|---|---|
| `surface_velocity_vw` | `(v, w, d, R) -> (3,)` | `v + cross(w, R*d)` |
| `surface_velocity` | `(rvw, d, R)` | unpack then above |
| `tangent_surface_velocity_vw` | `(v, w, d, R)` | `(v - sum(v*d) d) + cross(w, R d)` |
| `tangent_surface_velocity` | `(rvw, d, R)` | unpack then above |
| `rel_velocity` | `(rvw, R)` | `surface_velocity(rvw, [0,0,-1], R)` |
| `get_u_vec` | `(rvw, R, phi, s)` | rolling -> `[1,0,0]`; sliding: `rel_velocity`, all-zero -> `[1,0,0]`, else `coordinate_rotation(unit_vector(rel_vel), -phi)` |
| `on_table` | `(rvw, R) -> bool` | exact `rvw[0,2] == R` |
| `final_ball_motion_state` | `(rvw, R) -> int` | `z<0` pocketed; `vz != 0.0 or not on_table` airborne; `norm3d(rel_velocity) > EPS` sliding; `norm2d(v) > EPS` rolling; `|wz| > EPS` spinning; else stationary |
| `get_airborne_time` | `(rvw, R, g) -> float` | inf if `g == 0.0`; else `max(t1.real, t2.real)` of `quadratic.solve(-0.5 g, vz, z - R)` |
| `get_slide_time` | `(rvw, R, u_s, g)` | inf if `u_s==0`; `2*norm3d(rel_velocity)/(7 u_s g)` |
| `get_roll_time` | `(rvw, u_r, g)` | inf if `u_r==0`; `norm3d(v)/(u_r g)` |
| `get_spin_time` | `(rvw, R, u_sp, g)` | inf if `u_sp==0`; `abs(wz)*2/5*R/u_sp/g` (operation order matters) |
| `get_ball_energy` (NOT jit) | `(rvw, R, m, g) -> float` | `m|v|^2/2 + (2/5 m R^2)|w|^2/2 + m g (z - R)` |
| `tip_contact_offset` | `(cue_center_offset, tip_radius, ball_radius)` | `offset / (1 + tip_r/R)` |
| `tip_center_offset` | `(tip_center_offset, tip_radius, ball_radius)` | `offset * (1 + tip_r/R)` |
numpy: `np.sum`, `np.array`, `np.abs`, `.all()`. Imports: constants, ptmath.roots.quadratic, ptmath.utils (coordinate_rotation, cross, norm2d, norm3d, unit_vector).
Quirks: `get_airborne_time` returns apex time (real parts) when the ball never reaches z=R (complex roots), not inf; `get_u_vec` default for rolling is `[1,0,0]` even though `phi` rotation not applied; `rel_vel == 0` exact equality; docstring of `tip_center_offset` mismatched param names.

### 3.4 `physics/evolve/__init__.py` (210 lines)
jit: `evolve_ball_motion(state: int, rvw, R, m, u_s, u_sp, u_r, g, t) -> (rvw, int)`; private `_evolve_slide_state(rvw,R,m,u_s,u_sp,g,t)`, `_evolve_roll_state(rvw,R,u_r,u_sp,g,t)`, `_evolve_perpendicular_spin_component(wz,R,u_sp,g,t)`, `_evolve_perpendicular_spin_state(rvw,R,u_sp,g,t)` (mutates `rvw` in place), `_evolve_airborne_state(rvw,g,t)`.
Algorithm: `rvw = rvw.copy()` first (contract: returns new array). stationary/pocketed/off_table -> returned unchanged with same state. airborne -> parabolic (`g_vec=[0,0,g]`, `r = r0 + v t - 0.5 g_vec t^2`, `v = v0 - g_vec t`, w conserved). sliding: `dtau = get_slide_time`; if `t >= dtau` evolve slide for dtau, state=rolling, `t -= dtau`; else return slide-evolved with state sliding. rolling: `dtau = get_roll_time`; analogous, -> spinning. spinning: `dtau = get_spin_time`; `t >= dtau` -> stationary else spinning. Final `raise ValueError` for unknown state. Chain falls through: a sliding ball evolved long enough passes through rolling and spinning within one call.
Slide math (frame rotation by `-phi`, `phi = ptmath.angle(v)`): `rvw_B0 = coordinate_rotation(rvw.T, -phi).T`; `u_0 = coordinate_rotation(unit_vector(rel_velocity(rvw,R)), -phi)`; `r_x = v_x t - 0.5 u_s g t^2 u0x`; `r_y = -0.5 u_s g t^2 u0y`; `v = v0 - u_s g t u0`; `w = w0 - 5/2/R u_s g t cross(u0, z)`; then z-spin decay; rotate back, add `rvw[0]`.
Roll math: `r = r0 + v0 t - 0.5 u_r g t^2 v0_hat`, `v = v0 - u_r g t v0_hat`, `w = coordinate_rotation(v/R, pi/2)` (then `w[2] = decayed wz`).
Spin: `alpha = 5 u_sp g/(2R)`; if `t==0` or `|wz| < EPS` return wz; `t = min(t, |wz|/alpha)`; `wz - sign*alpha*t` where sign is `1 if wz>0 else -1`.
numpy: `.copy()`, `np.empty`, `np.array`, `np.abs`, `np.pi`, `min`. Imports: constants, ptmath (angle, coordinate_rotation, unit_vector, cross), physics.utils (get_roll_time, get_slide_time, get_spin_time, rel_velocity).
Quirks: evolve.py:56/66 uses `>=` so a ball evolved exactly to the transition time gets the NEXT state label; `m` unused in all slide functions; `_evolve_roll_state` aliases rvw (z spin decay in place) but copy at entry protects the caller; `rvw_T[0] += rvw[0]` after rotation; `t==0` early returns return the (copied) input; `rolling` w from v only (z from spin). The 2D-slide in 3D (z velocity nonzero) not handled: only airborne has z dynamics.

## 4. pooltool/physics/resolve/

### 4.1 `resolve/models.py` (234 lines)
Eight `StrEnum`s (members listed in section 0.2): `BallBallModel`, `BallLCushionModel`, `BallCCushionModel`, `BallPocketModel` (CANONICAL), `StickBallModel`, `BallTableModel`, `BallOffTableModel` (FREEZE), `BallTransitionModel` (CANONICAL). Quirks: models.py docstring of BallBallModel lists FRICTIONAL_INELASTIC_3D twice (lines 17 and 26; the second should be `_2D`) and omits FRICTIONAL_INELASTIC_2D name; `BallCCushionModel` docstring lists a nonexistent `STRONGE_COMPLIANT`.

### 4.2 `resolve/__init__.py` (96 lines)
`_display_model(cls, model)` (prints model value, file path via `inspect.getfile`, and for each attrs field except `model`: name, type, default; `attrs.NOTHING` shown as None) and `display_models()` (prints every registry grouped by type: ball_ball, ball_linear_cushion, ball_circular_cushion, stick_ball, ball_pocket, ball_table, ball_off_table, ball_transition; NOTE the ball_ball friction models are not listed). Raises `TypeError` for non-attrs. `__all__ = ["RESOLVER_3D_PATH","RESOLVER_PATH","Resolver"]`. Uses `inspect`, `attrs`. The printed `type=` text is the attrs field annotation (string under `from __future__`/class type repr) - Rust port must define a stable equivalent output.

### 4.3 `resolve/resolver.py` (340 lines)
Constants: `RESOLVER_PATH = PHYSICS_DIR/"resolver.yaml"`, `RESOLVER_3D_PATH = PHYSICS_DIR/"resolver_3d.yaml"` where `PHYSICS_DIR = ~/.config/pooltool/physics` (config/paths.py creates the dirs at import), `VERSION: int = 14`, module-level `run = Run()` (console logger from `pooltool.utils`).
Functions: `default_resolver() -> Resolver`, `default_resolver_3d() -> Resolver`, `_verify_ball_height(ball, event)`, `_snapshot_initial(shot, event)`, `_snapshot_final(shot, event)`, `register_serialize_hooks()` called at import.
Class `Resolver` (`@attrs.define`): fields in order: `ball_ball`, `ball_linear_cushion`, `ball_circular_cushion`, `ball_pocket`, `stick_ball`, `ball_table`, `ball_off_table`, `transition` (each the Protocol type of its slot, all required), `version: int | None = None`. Methods:
- `resolve(shot, event) -> None`: `_snapshot_initial`; dispatch by `event.event_type`: NONE returns immediately (skips verify/snapshot_final); transition -> `transition.resolve(ball, event_type, inplace=True)` (does NOT set `ball.state.t`); BALL_BALL -> `ball_ball.resolve(b1, b2, inplace=True)` then both `state.t = event.time`; LINEAR -> `shot.table.cushion_segments.linear[ids[1]]`; CIRCULAR -> `...circular[ids[1]]`; POCKET -> `shot.table.pockets[ids[1]]`; STICK_BALL -> `stick_ball.resolve(shot.cue, shot.balls[ids[1]], inplace=True)`; BALL_TABLE; BALL_OFF_TABLE; then for each BALL agent `_verify_ball_height`; `_snapshot_final`.
- `save(path) -> Path` (`conversion.unstructure_to(self, path)`; YAML by suffix), `load(path)` (classmethod, `conversion.structure_from(path, cls)`), `default(is_3d: bool = False)` (classmethod: 3D -> `_load_or_reset(RESOLVER_3D_PATH, default_resolver_3d)`), `_load_or_reset(path, factory)`.
`_load_or_reset`: missing file -> write factory default, return; `ClassValidationError` while loading -> prints red `run.info` with traceback, moves file to `.<name>` (hidden dump, same dir, e.g. `.resolver.yaml`; `shutil.move` overwrites), writes default, then continues to the version check; `resolver.version == VERSION` -> return; else (mismatched or None) prints yellow message, moves file to `.<name>`, writes default, returns it. Note: after a corrupt-file reset the loaded `resolver` variable is the fresh default so the version check passes.
`_verify_ball_height(ball, event)`: skip if `ball.state.s in out_of_play`; `z < R` -> `SimulateError("Ball '<id>' is underground (z=..., R=...) after resolving <event>")`; `s != airborne and z > R` -> `SimulateError("... is floating ...")`. Exact float comparisons.
`_snapshot_initial`: per agent type: CUE -> `shot.cue`, BALL, POCKET, LINEAR_CUSHION_SEGMENT, CIRCULAR_CUSHION_SEGMENT: `agent.set_initial(obj)`. `_snapshot_final`: BALL and POCKET only: `agent.set_final(obj)`.
File format of the resolver YAML (written with `yaml.dump(obj, sort_keys=False)`, read with `yaml.safe_load`; cattrs unstructure with `_cattrs_include_init_false=True` so `model` and `dim` appear; enums as their string value; nested `friction` has its own `model`): top-level keys in field order `ball_ball, ball_linear_cushion, ball_circular_cushion, ball_pocket, stick_ball, ball_table, ball_off_table, transition, version`; each strategy dict contains its params + `model: <str>` + `dim: <str>` (where it has one; attrs field order: own params, then `model`, then `dim`). Example 2D file:
```
ball_ball:
  friction: {a: 0.009951, b: 0.108, c: 1.088, model: alciatore}
  model: frictional_inelastic_2d
  dim: two
ball_linear_cushion: {omega_ratio: 1.8, model: stronge_compliant_2d, dim: two}
...
version: 14
```
(PyYAML would emit block style; exact text not contractually important but keys and key order are.) Structuring uses `model` as the discriminator: `_model_map[type][v["model"]]` then structures the dict into that class (so a missing/invalid `model` raises KeyError, not ClassValidationError — an unhandled crash; `dim` key in the YAML is ignored for structuring since `init=False`).
Imports: shutil, traceback, attrs, cattrs.errors.ClassValidationError, config.paths, constants, error.SimulateError, events.datatypes (AgentType, Event, EventType), objects.ball.datatypes.Ball, every resolve subpackage, resolve.serialize, serialize (Pathish, conversion), system.datatypes.System, utils.Run.
Quirks: resolver.py:224-231 `save`/`load` are generic; resolver.py:187-216: BALL_BALL/cushion/etc set `state.t = event.time` AFTER resolve but transitions do not (transition resolver mutates `ball.state.s` in place, keeping `state.t` from the evolve step); `_verify_ball_height` runs for POCKETED etc. through `out_of_play` skip; `CanonicalBallPocket` places ball at `z = -pocket.depth` (not below `R` check because pocketed is out_of_play).

### 4.4 `resolve/serialize.py` (99 lines)
`_model_map: Mapping[type, Mapping[enum, type]]` mapping protocol type -> model registry for: BallBallCollisionStrategy, BallLCushionCollisionStrategy, BallCCushionCollisionStrategy, BallPocketStrategy, StickBallCollisionStrategy, BallTransitionStrategy, BallBallFrictionStrategy, BallTableCollisionStrategy, BallOffTableCollisionStrategy. `register_serialize_hooks()`: registers structure hook funcs (YAML and JSON converters) for any `t in _model_map` that dispatch on `v["model"]` using the same-format converter; registers for every model class a dict unstructure hook via `cattrs.gen.make_dict_unstructure_fn(model_cls, conversion[fmt], _cattrs_include_init_false=True)` for YAML and JSON (not msgpack). Imports as listed.

### 4.5 `resolve/sphere_half_space_collision.py` (62 lines)
`resolve_sphere_half_space_collision(normal, rvw, R, mu_k, e) -> rvw` (non-jit): `frame_rotation = rotation_matrix_from_vector_to_vector(normal, +z)`, `rotate_vectors(frame_rotation, rvw[1:3])` -> `(v', w')`, call z-normal solver, `rvw[1:3] = rotate_vectors(frame_rotation.T, [v', w'])` (mutates the input rvw in place and returns it). `resolve_sphere_half_space_collision_z_normal(v_i, w_i, R, mu_k, e)` (jit): `assert v_i[2] < 0`; `Dvn = (1+e) * -v_i[2]`; zero `v_i[2]` AND `w_i[2]` (inputs mutated); `v_c = tangent_surface_velocity_vw(v_i, w_i, -z, R)`; `has_rel = |v_c| > EPS`; slip impulse `mu_k * Dvn * -v_hat`; no-slip `(2/7)(R cross(w_i, z) - v_i)`; no-slip chosen if `not has_rel or |no_slip|^2 <= |slip|^2`: `v_f += Dvn z + no_slip`, `w_f += 5/7 (-w_i + cross(z, v_i)/R)`; else `v_f += Dvn z + slip`, `w_f += 2.5/R |slip| cross(z, v_hat)`. numpy: `np.array`, `np.zeros`, `np.dot` via ptmath. Imports: constants, ptmath, physics.utils.tangent_surface_velocity_vw.
Quirks: `w_i[2] = 0.0` (the z-component of w is dropped from `w_i` but `w_f` keeps the original `w_f.z`; with `-w_i` in the no-slip branch the z spin is therefore NOT damped and not changed — consistent only because w_i[2] was zeroed); `numba` import unused-ish. `assert v_i[2] < 0` raises AssertionError (numba assertion) if the ball moves away from the contact plane in the rotated frame.

### 4.6 `resolve/stronge_compliant.py` (579 lines)
Compliant-collision math (Stronge). jit unless marked. Functions (signature -> purpose):
- `normal_tangent_stiffness_ratio(poisson_ratio)`: `(2-nu)/(2(1-nu))`.
- `poisson_ratio_from_omega_ratio(omega_ratio, beta_t=3.5, beta_n=1.0)` (no jit), `omega_ratio_from_poisson_ratio(poisson_ratio, beta_t=3.5, beta_n=1.0)` (no jit, uses `np.sqrt`).
- `t_c_shift(e_n)`, `phase_angle_compression`, `phase_angle_restitution(time, omega_n, e_n)`, `nd_S_*`, `nd_S`, `nd_C_*`, `nd_C`, `C_compression`, `C_restitution`, `C`, `v_n_compression`, `v_n_restitution`, `v_n`, `f_per_m_n_*`, `f_per_m_n`, `p_per_m_n_*`, `p_per_m_n`, `u_t_initial_slip_*`, `u_t_initial_slip`, `u_t_dot_initial_slip_*`, `u_t_dot_initial_slip`, `v_t_initial_slip_*`, `v_t_initial_slip`, `u_t_stick`, `v_t_stick`, `f_per_m_t_stick`, `f_per_m_t_slip`, `f_per_m_t_intermediate_angle_of_incidence`, `is_initial_stick`, `is_gross_slip`, `nondimensional_stick_time_for_initial_slip` (asserts), `stick_time_for_initial_slip`, `frequency_t`, `frequency_n`, `compression_duration`, `collision_duration` — all closed-form `math.sin/cos/acos/sqrt/pi` formulas. Many (nd_S*, nd_C*, C*, v_n, f_per_m_*, p_per_m_n*, u_t_dot*, u_t_stick, f_per_m_t_*) are not on the resolve path (only used by tests/plots); the resolve path uses: `frequency_n`, `frequency_t`, `compression_duration`, `collision_duration`, `is_gross_slip`, `is_initial_stick`, `slip_time_for_initial_stick`, `v_t_stick`, `t_c_shift`, `stick_time_for_initial_slip` (-> `nondimensional_stick_time_for_initial_slip`), `u_t_initial_slip`, `v_t_initial_slip`, `slip_time_for_stick`, `phase_angle_restitution`, `v_n_restitution`.
- NOT jit, scipy: `slip_time_for_initial_stick(v_t_0_by_v_n_0, omega_t, omega_n, mu, e_n, eta_squared, t_c, t_f) -> float` and `slip_time_for_stick(v_t_0, v_n_0, beta_t_by_beta_n, omega_t, omega_n, mu, e_n, eta_squared, t_c, t_f, t_stick=0, u_t_stick=0, v_t_stick=0) -> float`: root find via `sp.optimize.toms748(f, t_c, t_f)` (scipy defaults: xtol=2e-12, rtol=4*eps=8.88e-16, maxiter=100, k=1; raises RuntimeError on non-convergence and ValueError if `f(a)*f(b) > 0`), with `np.isclose` shortcuts (default np.isclose rtol 1e-5, atol 1e-8): initial stick returns `t_f` if `v_t_0_by_v_n_0 ~ 0`, `t_c` if `~ mu*eta_squared`; stick case returns `t_c` if `~ mu eta^2` and `t_f` if `~ mu((1+e)beta - eta^2/e)`; post-asserts `t_c <= t_slip <= t_f` (initial stick) / `t_stick <= t_slip <= t_f` (note: bracket is `[t_c, t_f]`, but the assert lower bound is `t_stick`).
- `resolve_collinear_compliant_frictional_inelastic_collision(v_t_0, v_n_0, m, beta_t, beta_n, mu, e_n, k_n, eta_squared) -> (v_t_f, v_n_f)` (no jit): asserts `v_t_0 <= 0`, `v_n_0 < 0`, `1 < omega_t/omega_n < 2`; `omega_n = sqrt(beta_n k_n / m)`, `omega_t = omega_n sqrt(beta_t_by_beta_n/eta_squared)`, `t_c = pi/(2 omega_n)`, `t_f = (1+e_n) t_c`; three regimes: gross slip (`v_t_0_by_v_n_0 > mu((1+e)beta_t/beta_n - eta^2/e)`): `v_t_f = v_t_0 - mu v_n_0 beta_t_by_beta_n (1+e_n)`; initial stick (`< mu eta^2`): toms748 for slip time, `v_t_f = v_t_stick(t_slip, omega_t, v_t_0) + mu v_n_0 b e_n (1 + cos(omega_n t_slip/e_n + t_c_shift))`; else slip-stick-slip: `t_stick` closed form, `u_t_initial_slip`/`v_t_initial_slip` at `t_stick`, toms748 for `t_slip`, `v_t_stick(...)`, final formula; `v_n_f = v_n_restitution(t_f, v_n_0, omega_n, e_n)`. Logger debug calls only.
numpy/scipy/math: `math.sin/cos/acos/sqrt/pi`, `np.isclose`, `np.sqrt`, `scipy.optimize.toms748`. Imports: constants. Logging: `logging.getLogger(__name__)` debug only (no output at default level).
Quirks: stronge_compliant.py:348-369 the `f` in `slip_time_for_initial_stick` uses `abs(-v_t_0_by_v_n_0 sin(omega_t t))` (absolute value) - function may have the same sign at both bracket ends -> scipy ValueError "f(a) and f(b) must have different signs" is not caught anywhere; `nondimensional_stick_time_for_initial_slip` asserts `1 <= result <= 1+e_n` (AssertionError possible at numerical limits); the stick branch `slip_time_for_stick` checks `np.isclose` with defaults (rtol=1e-5) so values within 1e-5 relative take the shortcut and change results slightly - port must replicate `np.isclose(a,b) = |a-b| <= atol + rtol*|b|` with atol=1e-8, rtol=1e-5 (b is the second argument: 0, `mu*eta^2`, ...). `e_n` very small causes divisions by `e_n` (no guard); `t_c_shift(e_n)` with `e_n=0` divides by zero (Python ZeroDivisionError inside jit raises too).

### 4.7 `resolve/ball_ball/` 

#### `ball_ball/__init__.py` (26 lines)
Registry `_ball_ball_model_registry` order: FrictionlessElastic, FrictionalMathavan, FrictionalInelastic2D, FrictionalInelastic3D -> dict `ball_ball_models`. Exports `BallBallCollisionStrategy`.

#### `ball_ball/core.py` (452 lines)
Protocols: `_BaseStrategy` (`make_kiss`, `resolve`), `BallBallCollisionStrategy` (adds `dim: Dim`, `solve`). ABC `CoreBallBallCollision` methods: `make_kiss(ball1, ball2) -> (ball1, ball2)`, `resolve_continually_touching(ball1, ball2)`, `resolve(ball1, ball2, inplace=False)` (copies if not inplace; order `make_kiss -> solve -> resolve_continually_touching`), abstract `solve`.
Module constants `Z_HAT=[0,0,1]`, `X_HAT=[1,0,0]`, `XY_MASK=[1,1,0]`. Private functions: `_velocity_positions(r1,r2,v1,v2,target,spacer) -> (bool, r1c, r2c)`, `_fallback_positions(r1,r2,target)`, `_violates_table(ball, z) -> bool`, `_constrain_to_table(ball1, ball2, r1, r2, target, use_velocity)`, `_lift_vertically(mover,pivot,d,R)`, `_lift_to_height(mover,pivot,d,R,velocity)`, `_centers_plane_axis(mover,pivot)`, `_circle_on_sphere(mover,pivot,d,e1) -> (center,radius)`, `_circle_reaches_height(mover,pivot,d,R,e1) -> bool`.
make_kiss: `spacer = MIN_DIST (1e-6)`, `target = R1+R2+spacer`; if both nontranslating skip velocity path; velocity path: quadratic in t of `|(r2+t v2)-(r1+t v1)| = target` (`alpha=B.B, beta=2B.C, gamma=C.C - target^2`), `get_real_smallest_magnitude_root`; unusable if `t` not finite or `norm3d((r1c+r2c-r1-r2)/2) > 5*spacer`; fallback: move both along line of centers by `correction/2` each, `correction = target - norm3d(r2-r1)`; then `_constrain_to_table` fixes balls that violate table constraints (non-airborne: `z != R` exactly; airborne: `z < R`), processing the deeper ball first; non-velocity + non-airborne violator -> `_lift_vertically`; otherwise `_lift_to_height` (circle on the sphere cut by the vertical plane along velocity if reaching height R, else the plane through both centers; `side = 1.0 if dot(mover-center, e1) >= 0 else -1.0`; `b = side*sqrt(1-a^2)`).
resolve_continually_touching: both speeds >0 required; `theft_fraction = 0.10`, `velocity_similarity_threshold = 0.9`; condition `abs(v2_loc - v1_loc) < 0.01 and cos_sim > 0.9`; chaser (higher loc velocity) gives 10% of its line-of-centers velocity to the other; asserts `np.allclose(v1+v2 before, after, rtol=1e-10)` (default atol 1e-8).
numpy: `np.dot`, `np.array`, `np.zeros`, `np.sqrt`, `np.isfinite`, `np.allclose`, `abs`, `sorted`. ptmath: norm3d, unit_vector, cross, roots.quadratic.solve, roots.get_real_smallest_magnitude_root. Imports: constants, ptmath, objects.ball.datatypes.Ball, physics.dimensionality.Dim.
Quirks: core.py:190 assertion is cosmetic; core.py:270-279 `_fallback_positions` yields NaN if the balls are exactly co-located (`ptmath.unit_vector(v, handle_zero=False)` divides by `norm3d`, ptmath/utils.py:161-174, so a zero vector gives NaN; every `unit_vector` call in scope uses the default `handle_zero=False`); make_kiss mutates `ball.state.rvw[0]` in place; `FALLBACK` 5x spacer rule is local to ball-ball (separate constant in cushion core).

#### `ball_ball/friction.py` (71 lines)
`BallBallFrictionModel(StrEnum)`: AVERAGE, ALCIATORE. `BallBallFrictionStrategy(Protocol)`: `calculate_friction(ball1, ball2) -> float`. `AlciatoreBallBallFriction` fields `a=9.951e-3`, `b=0.108`, `c=1.088`, `model` (init=False, default ALCIATORE): `unit_normal = unit_vector(ball2.xyz - ball1.xyz)`, `v1_c = tangent_surface_velocity(ball1.rvw, unit_normal, R1)`, `v2_c = tangent_surface_velocity(ball2.rvw, -unit_normal, R2)`, `speed = norm3d(v1_c - v2_c)`, `a + b*math.exp(-c*speed)`. `AverageBallBallFriction`: `(ball1.params.u_b + ball2.params.u_b)/2`. Registry `ball_ball_friction_models`. `math.exp`. Imports: ptmath, objects.ball.datatypes.Ball, physics.utils.tangent_surface_velocity, utils.strenum.

#### `ball_ball/frictionless_elastic/__init__.py` (57 lines)
`_resolve_ball_ball(rvw1, rvw2, R)`: `n = unit_vector(r2-r1)`, `t = coordinate_rotation(n, pi/2)`, `v_rel = v1 - v2`, `beta = ptmath.angle(v_rel, n)`, `rvw1[1] = t |v_rel| sin(beta) + v2`, `rvw2[1] = n |v_rel| cos(beta) + v2`. `FrictionlessElastic.solve`: copies, then `ball.state = BallState(rvw, final_ball_motion_state(rvw, R))` (spin untouched, t reset). numpy: `np.sin`, `np.cos`, `np.pi`. Imports: ptmath, objects.ball.datatypes (Ball, BallState), Dim, core, models, physics.utils.final_ball_motion_state. Quirk: `R` param unused. `ptmath.angle(v2, v1=[1,0])` = `arctan2(v2y,v2x) - arctan2(v1y,v1x)` wrapped into [0, 2pi) (ptmath/utils.py:183-194; default `v1` is a 2-element int array); `sin(beta)` therefore carries the sign; `unit_vector` of `r2-r1` is NaN for co-located balls.

#### `ball_ball/frictional_inelastic/__init__.py` (156 lines)
`_resolve_ball_ball(rvw1, rvw2, R, u_b, e_b)` (non-jit): rotate to frame where line of centers is +x: `rotation_matrix_from_vector_to_vector(delta_centers, unit_x)`, `rotate_vectors(frame_rotation, rvw[1:3])` (v and w), call `_resolve_ball_ball_x_normal` (jit), rotate back with `frame_rotation.T`, store `rvw[1:3]`. `_resolve_ball_ball_x_normal(v1, w1, v2, w2, R, u_b, e_b)` (jit): normal velocities `v1n_f = 0.5((1-e)v1x + (1+e)v2x)`, `v2n_f = 0.5((1+e)v1x + (1-e)v2x)`, `D_v_n = |v2n_f - v1n_f|`; normal w kept; zero normal components; contact-point slip `v12_c = surface_velocity_vw(v1,w1,+x) - surface_velocity_vw(v2,w2,-x)`; if `|v12_c| > EPS`: slip impulse `D_v1_t = u_b D_v_n (-v12_c_hat)`, `D_w1 = 2.5/R cross(x, D_v1_t)`, `v1_f = v1 + D_v1_t`, `w1_f = w1 + D_w1`, `v2_f = v2 - D_v1_t`, `w2_f = w2 + D_w1`; if slip reverses (`dot(v12_c, v12_c_slip) <= 0`) or no relative velocity use no-slip: `D_v1_t = -(1/7)(v1 - v2 + R cross(w1+w2, x))`, `D_w1 = -(5/14)(cross(x, v1-v2)/R + w1 + w2)`; same update form; reinstall normal components. Classes: `FrictionalInelastic3D` (`solve`: `u_b = friction.calculate_friction(b1,b2)`, `e_b = (e_b1+e_b2)/2`; sets `ball.state.rvw` and `.s` in place (t preserved)); `FrictionalInelastic2D` (`solve`: super().solve then `rvw[1,2] = 0.0` and `s = final_ball_motion_state(...)`). numpy: `np.array`, `np.dot`, `.copy()`. Imports: constants, ptmath (norm3d, unit_vector, cross, rotation_matrix_from_vector_to_vector, rotate_vectors), objects.ball.datatypes.Ball, Dim, core, friction (AlciatoreBallBallFriction, BallBallFrictionStrategy), models, physics.utils (final_ball_motion_state, surface_velocity_vw).
Quirks: the friction model is evaluated BEFORE the collision from the pre-collision, unrotated state; in the "no relative velocity" path the numba variable `v12_c_slip` is undefined but guarded by short-circuit; momentum/energy not asserted. `D_w1` is added to BOTH balls' w (`w2_f = w2 + D_w1`) by design (symmetric cross product with -x and -D_v).

#### `ball_ball/frictional_mathavan/__init__.py` (280 lines)
`collide_balls(rvw1, rvw2, R, M, u_s1=0.21, u_s2=0.21, u_b=0.05, e_b=0.89, deltaP=None, N=1000) -> (rvw1, rvw2)` (non-jit): splits `r,v,w` of copies, calls `_collide_balls` (jit), writes `rvw1[1,:2] = v_i1[:2]`, `rvw2[1,:2]`, `rvw1[2] = w_i1`, `rvw2[2] = w_j1` (z velocity untouched). `_collide_balls(r_i, v_i, w_i, r_j, v_j, w_j, R, M, u_s1, u_s2, u_b, e_b, deltaP, N)` (jit, `deltaP: float|None` optional arg typed `None` handled by numba): local frame `y_loc` = line of centers, `x_loc = cross(y_loc, Z)`, `G = vstack(x,y,Z)`; incremental impulse integration with `deltaP = 0.5(1+e_b) M |v_ijy| / N` and while loop `v_ijy < 0 or W < W_f` (compression ends when `v_ijy > 0`: `W_c = W`, `W_f = (1+e_b^2) W_c`); per iteration: ball-ball slip `u_ijC_x, u_ijC_z`, table slips `u_iR`, `u_jR`; `deltaP_1 = -u_b deltaP u_ijC_x/|u_ijC_xz|`, `deltaP_2 = -u_b deltaP u_ijC_z/|u_ijC_xz|` and the table-friction impulses selected by sign of `deltaP_2` (`u_s2`/`u_s1`), etc.; threshold literals 1e-16. Returns `(G^T v_i, G^T w_i, G^T v_j, G^T w_j)` with `v_z=0` forced. `FrictionalMathavan.solve`: `u_s1 = ball1.u_s`, `u_s2 = ball2.u_s`, `u_b = friction.calculate_friction`, `e_b = average`, `N = num_iterations`; result `BallState(rvw, final_ball_motion_state)` (t reset). Module constants `INF = inf`, `Z_LOC = [0,0,1]`.
numpy: `np.cross`, `np.vstack`, `np.array`, `dot`, `sqrt`, `abs`. Imports: constants, objects.ball.datatypes (Ball, BallState), Dim, core, friction, models, physics.utils.final_ball_motion_state.
Quirks: frictional_mathavan:134 loop has no iteration cap (can run forever if `v_ijy` never positive / W never reaches W_f, e.g. `e_b` weird or N huge); `niters` unused; `deltaP = 0` if `v_ijy == 0` (approach speed zero) -> `W` never grows -> infinite loop; `INF = float("inf")` typed; `np.cross` of 3-vectors inside numba; M used as ball mass but moment of inertia via `C = 5/(2MR)`; `dim=TWO`.

### 4.8 `resolve/ball_cushion/`

#### `ball_cushion/__init__.py` (65 lines)
Registries `ball_lcushion_models`, `ball_ccushion_models`: order Mathavan2010, Han2005, ImpulseFrictionalInelastic2D, 3D, StrongeCompliant2D, 3D, Unrealistic (linear and circular lists). Exports `BallLCushionCollisionStrategy`, `BallCCushionCollisionStrategy`.

#### `ball_cushion/core.py` (327 lines)
Constants `FALLBACK_DISPLACEMENT_FACTOR = 5`, `NEWTON_MAX_ITER = 10`, `NEWTON_TOL = 1e-12`. Protocols `_BaseLinearStrategy`, `_BaseCircularStrategy`, `BallLCushionCollisionStrategy` (`dim`, `solve`), `BallCCushionCollisionStrategy`. ABCs: `CoreBallLCushionCollision` (`make_kiss`, `resolve`, abstract `solve`), `CoreBallCCushionCollision` (`make_kiss`, `resolve`; NO abstract solve, `# type: ignore`). `resolve(ball, cushion, inplace=False)` = `make_kiss` then `solve`.
Linear make_kiss: nontranslating -> fallback; else quadratic `|q0_perp + t v_perp| = R + nose_radius + spacer` (perpendicular to `cushion.unit_axis`), smallest-magnitude real root (`get_real_smallest_magnitude_root`), fallback if not finite or `norm3d(t v) > 5*spacer`; result passed through `_constrain_to_table(pos, cushion, R, airborne)`.
Circular make_kiss: nontranslating -> fallback; Newton on `t` (start 0, up to 10 iterations): `pos = r + t v`, `offset = pos - cushion.nearest_nose_point(pos)`, `dist = |offset|`; `dist == 0` -> break (unconverged), `residual = dist - target`, converged if `|residual| < 1e-12`, `slope = dot(offset, v)/dist`, `slope == 0` break, `t -= residual/slope`; not converged -> fallback; displacement `> 5 spacer` -> fallback; `_constrain_to_table_circular`.
Helpers: `_apply_fallback_positioning_linear(ball, cushion, spacer)` (uses `point_on_line_closest_to_point(p1,p2,r)`, `unit_vector(r - c)`), `_constrain_to_table(pos, cushion, R, airborne)` (return pos if `airborne and z >= R` or `z == R` exactly; else rotate about the axis: `h_hat = [u1, -u0, 0]`, `a = (R - c_z)/arm_len`, `side = 1 if dot(direction, h_hat) >= 0 else -1`, `b = side sqrt(1-a^2)`, `c + arm_len (a z_hat + b h_hat)`), `_apply_fallback_positioning_circular(ball, cushion, spacer)` (`nearest_nose_point(pos) + target * cushion.get_normal_3d(pos)`), `_constrain_to_table_circular(pos, cushion, R, target, airborne)` (`reach = sqrt(target^2 - (R - cushion.height)^2)`; `horizontal = radius - reach` if `norm < cushion.radius` else `radius + reach`; `placed = center + horizontal*direction`; `placed[2] = R`).
numpy: `np.dot`, `np.array`, `np.isfinite`, `np.sqrt`, `abs`. Imports: constants, ptmath (norm3d, unit_vector, point_on_line_closest_to_point, roots...), objects.ball.datatypes.Ball, objects.table.components (CircularCushionSegment, LinearCushionSegment; uses cushion methods/attributes `unit_axis, p1, p2, nose_radius, height, center, radius, nearest_nose_point, get_normal_3d, get_normal_xy`), Dim.
Quirks: core.py:249-253/315 exact float `pos[2] == R`; `arm_len` zero division when pos lies on the axis; sqrt of negative if `a > 1` (NaN); in `_constrain_to_table_circular`, `placed[2]=R` is applied to a fresh array so safe.

#### `ball_cushion/han_2005/` (`__init__.py` 11, `model.py` 132, `properties.py` 39)
`han2005(rvw, xy_normal, R, m, h, e_c, f_c) -> rvw`: rotate into cushion frame `psi = angle(xy_normal)`, `rvw_R = coordinate_rotation(rvw.T, -psi).T`; `assert rvw_R[1,0] > 0`; `assert np.isclose(rvw_R[1,2], 0)`; `e = e_c`, `mu = f_c` (properties return the constants; unreachable second return in `get_ball_cushion_restitution`); `theta_a = np.arcsin(h/R - 1)`; Eq. 14 `sx, sy, c`; `II = 2/5 m R^2`, `A = 7/2/m`, `B = 1/m`; `PzE = -(1+e) c/B`, `abs_s_0 = sqrt(sx^2+sy^2)`, `PzS = abs_s_0/A`; stick if `PzS <= mu PzE` -> `PxE = sx/A`, `PyE = sy/A` else sliding `mu PzE sx/abs_s_0`; transform to rail frame; update `v[0], v[1]` (not `v[2]`) and w; rotate back. `_solve(ball, cushion)`: `xy_normal = -cushion.get_normal_xy(ball.xyz)`, new `BallState(rvw, final_ball_motion_state)`. `Han2005Linear/Circular` (dim TWO). `properties.get_ball_cushion_friction` computes `ang` and discards it (returns `f_c`). numpy: `np.arcsin`, `np.sqrt`, `np.isclose`, `np.pi`, `max` (dead code). Imports: ptmath, objects.ball.datatypes, objects.table.components, Dim, core, models, physics.utils.final_ball_motion_state.
Quirks: han_2005 `abs_s_0 == 0` division by zero when `sx=sy=0` in the sliding branch only reachable if `PzE <= 0`; dead code in properties (`return e_c` followed by unreachable max()).

#### `ball_cushion/impulse_frictional_inelastic/` (`__init__.py` 13, `model.py` 134)
`_solve(ball, cushion)`: `resolve_sphere_half_space_collision(normal=cushion.get_normal_3d(ball.xyz), rvw=ball.state.rvw, R, mu_k=f_c, e=e_c)`; classes Linear/Circular 2D (sets `rvw[1,2]=0.0` then recomputes `s`) and 3D (only recomputes `s`); `dim` TWO / THREE.

#### `ball_cushion/stronge_compliant/` (`__init__.py` 13, `model.py` 195)
`_solve(ball, cushion, omega_ratio) -> rvw` (copy): `normal_direction = cushion.get_normal_3d(ball.xyz)`, `relative_contact_velocity = surface_velocity(rvw, -normal, R)`, `(v_n_0, v_t_0, tangent_direction) = ptmath.decompose_normal_tangent(v_c, normal, True)`, constants `effective_mass = m`, `beta_t = 3.5`, `beta_n = 1.0`; call `resolve_collinear_compliant_frictional_inelastic_collision(v_t_0, v_n_0, m, beta_t, beta_n, mu=f_c, e_n=e_c, k_n=1e3, eta_squared=beta_t_by_beta_n/omega_ratio**2)`; `Dv_n = (v_n_f - v_n_0)/beta_n`, `rvw[1] += Dv_n n`, `Dv_t = (v_t_f - v_t_0)/beta_t`, `rvw[1] += Dv_t t`, `rvw[2] += (2.5/R) cross(-n, Dv_t t)`; then `assert np.allclose(v_c_f, relative_contact_velocity_f)` (default tolerances rtol=1e-5, atol=1e-8). Classes `StrongeCompliant{Linear,Circular}{2D,3D}`; 2D variants zero `rvw[1,2]` AFTER the solve. All recompute `s = final_ball_motion_state`. Logging: `logger.debug` of vectors (f-strings evaluated even when debug is off). Imports: ptmath, objects.ball.datatypes.Ball, objects.table.components, Dim, core, models, resolve.stronge_compliant, physics.utils (final_ball_motion_state, surface_velocity).
Quirks: the `assert np.allclose` can fail and abort a simulation; the Stronge `assert v_n_0 < 0`/`v_t_0 <= 0` conditions rely on `decompose_normal_tangent(v, n, flip_tangent_direction=True)` (ptmath/utils.py:334-353: `v_t = -|n x v|`, `t = (n x v) x n / v_t`, zero vector if `v_t == 0`; so `v_t_0 <= 0` always holds by construction); in 2D variants the vz clamp happens after the assert so energy accounting differs from 3D by design.

#### `ball_cushion/unrealistic/__init__.py` (83 lines)
`_solve(ball, cushion, restitution=True)` (note: default True in the helper, but the classes pass `self.restitution` whose default is False): `normal = -cushion.get_normal_xy(ball.xyz)`, `psi = angle(normal)`, rotate, `rvw_R[1,0] *= -1 * (1 if not restitution else e_c)`, rotate back, set `ball.state.rvw`, `ball.state.s = const.sliding` (always sliding, even if stationary...). `UnrealisticLinear/Circular` fields `restitution: bool = False`.

#### `ball_cushion/mathavan_2010/` (`__init__.py` 9, `model.py` 783, `_plots.py` 253)
`model.py` jit functions: `get_sin_and_cos_theta(h, R)` (`sin = (h-R)/R`, `cos = sqrt(1-sin^2)`); `calculate_slip_speeds_and_angles(R, sin_theta, cos_theta, vx, vy, omega_x, omega_y, omega_z) -> (slip_speed, slip_angle, slip_speed_prime, slip_angle_prime)` (angles via `math.atan2`, wrapped to [0, 2pi)); `update_velocity(M, mu_s, mu_w, sin_theta, cos_theta, vx, vy, slip_angle, slip_angle_prime, delta_p) -> (vx, vy)`; `update_angular_velocity(M, R, mu_s, mu_w, sin_theta, cos_theta, ox, oy, oz, slip_angle, slip_angle_prime, delta_p) -> (ox, oy, oz)`; `calculate_work_done(vy, cos_theta, delta_p) = delta_p |vy| cos_theta`; `compression_phase(M,R,mu_s,mu_w,sin_theta,cos_theta,vx,vy,ox,oy,oz,max_steps=5000,delta_p=0.0001) -> (vx,vy,ox,oy,oz,WzI)` (step `delta_p = max(M vy/max_steps, delta_p)`, loop `while vy > 0`, on sign change an 8-step bisection refinement `refine_delta_p /= 2` with accept-if `vy_test > 0`; `RuntimeError("Solution not found in compression phase")` after `10*max_steps` steps); `restitution_phase(..., target_work_rebound, max_steps, delta_p) -> (vx,vy,ox,oy,oz)` (`delta_p = max(target/max_steps, delta_p)`, loop while `WzI < target`, final partial step with `refine_delta_p = remaining_work/(|vy| cos_theta)`; `RuntimeError("... restitution phase")` after `10*max_steps`); `solve(M,R,h,ee,mu_s,mu_w,vx,vy,ox,oy,oz,max_steps=5000,delta_p=0.0001)` (`target_work_rebound = ee**2 * WzI`). Non-jit: `solve_paper(M,R,h,ee,mu_s,mu_w,v0,alpha,omega0S,omega0T,max_steps,delta_p)` (convenience, used by `_plots.py` and tests), `solve_mathavan(ball, cushion, max_steps=5000, delta_p=0.0001) -> (ball, cushion)` (uses `M=m`, `R`, `ee=e_c`, `mu_w=f_c`, `mu_s=u_s`, `h = cushion.height`; `normal = -cushion.get_normal_xy(ball.xyz)`; `psi = angle(normal)`, `angle_to_rotate = pi/2 - psi`; solves; rotates back; new `BallState`; `vz` and `w` z handled as given; ball stays on table). Classes `Mathavan2010Linear/Circular` (`max_steps=1000`, `delta_p=0.001`, dim TWO). numpy/math: `math.sqrt/cos/sin/atan2/pi`, `np.sqrt`, `max`, `abs`.
`_plots.py` (253 lines): matplotlib-only visual check, module run as `__main__` (`plt.show()`); NOT part of the library path (no port needed beyond optional dev tooling): dataclasses `_BallParameters` (mass 0.1406, radius 0.02625, h 0.03675, restitution 0.98, table_friction 0.212, cushion_friction 0.14), `_SpinConfig`, `_SubplotConfig`; functions `_calculate_rebound_values`, `_run_simulations`, `_setup_subplot`, `_generate_model_behavior_plots`; numpy `linspace, radians, degrees, arctan2, sqrt, zeros`. Imports matplotlib.
Quirks: model.py:239-241 refinement loop in compression keeps halving without re-checking the accumulated sum; model.py:429-430 `actual_work`/`refine_WzI` unused after refinement in restitution; the `delta_p` max-with logic means large `M vy / max_steps` can exceed the user's step; solver defaults (5000, 1e-4) differ from model class defaults (1000, 1e-3), so the model uses the class defaults; the frame rotation `pi/2 - psi` rotates the cushion normal onto +y while `mu_w` is the cushion friction; no jit-time caps on `while`s except step_count.

### 4.9 `resolve/ball_table/`
- `ball_table/__init__.py` (30 lines): registry order FrictionlessInelasticTable, FrictionalInelasticTable; exports.
- `ball_table/core.py` (53 lines): `bounce_height(vz, g) = 0.5 vz^2 / g` (no jit); Protocols `_BaseStrategy` (`resolve`, `make_kiss`), `BallTableCollisionStrategy` (no `dim`; `solve`); ABC `CoreBallTableCollision`: `make_kiss(ball)` sets `ball.state.rvw[0,2] = R`, `resolve(ball, inplace=False)` = copy?, make_kiss, solve; abstract `solve`.
- `ball_table/frictional_inelastic/__init__.py` (94 lines): jit `_resolve_ball_table(rvw, R, u, e) -> rvw`: `raise ValueError("Ball with non-negative z-velocity can't collide with table surface.")` if `vz >= 0`; `Dv_perp = (1+e)(-vz) z`; `v_i[2] = 0` (on the copy `rvw_i` only); `v_c_i = physics.surface_velocity(rvw_i, -z, R)`; `has_rel = squared_norm3d(v_c_i) > EPS**2`; slip `u |Dv_perp| (-v_hat)`; no-slip `(2/7)(R cross(w_i, z) - v_i)`; no-slip if `not has_rel or |no_slip|^2 <= |slip|^2`: `rvw[1] += Dv_perp + no_slip`; `rvw[2,:2] += 5/7(-w_i[:2] + cross(z,v_i)[:2]/R)` (z spin unchanged); else `rvw[1] += Dv_perp + slip`; `rvw[2] += 2.5/R |slip| cross(z, v_hat)`. `FrictionalInelasticTable.solve`: `u = ball.params.u_s`, `e = e_t`; `if bounce_height(rvw[1,2], g) < min_bounce_height: rvw[1,2] = 0`; `final_ball_motion_state`; new `BallState`. Fields `min_bounce_height = 0.005`. Quirk: uses `u_s` (sliding friction) not a separate ball-table friction; after `rvw[1,2] = 0`, `final_ball_motion_state` can be sliding/rolling/spinning/stationary (airborne only when `z != R` which make_kiss prevented). Imports include `import pooltool.physics as physics` (circular).
- `ball_table/frictionless_inelastic/__init__.py` (52 lines): `_resolve_ball_table(vz0, e_t) -> float` (same ValueError; returns `-vz0 * e_t`), `FrictionlessInelasticTable.solve` as above but only vz changes.

### 4.10 `resolve/ball_off_table/` (`__init__.py` 25, `core.py` 35, `freeze/__init__.py` 26)
Protocol `BallOffTableCollisionStrategy` (`resolve`, `solve`, no dim), ABC `CoreBallOffTableCollision.resolve(ball, inplace=False)` (copy, `solve`). `FreezeOffTable.solve`: `rvw[1,:] = 0`, `rvw[2,:] = 0`, `s = const.off_table`; position kept. Registry from `FreezeOffTable`.

### 4.11 `resolve/ball_pocket/__init__.py` (69 lines)
Protocol `BallPocketStrategy` (`dim`, `resolve(ball, pocket, inplace=False) -> (ball, pocket)`); `CanonicalBallPocket` (dim BOTH): `rvw = [[pocket.a, pocket.b, -pocket.depth],[0,0,0],[0,0,0]]` (int zeros mixed with floats -> float array), `ball.state = BallState(rvw, const.pocketed)`, `pocket.add(ball.id)` (pocket holds ball ids). Registry.

### 4.12 `resolve/stick_ball/` (`__init__.py` 20, `core.py` 37, `squirt.py` 33, `instantaneous_point/__init__.py` 187)
`core`: `StickBallCollisionStrategy` Protocol (`dim`, `resolve(cue, ball, inplace)`, `solve`), `CoreStickBallCollision.resolve` copies both if not inplace then `solve`. `squirt.get_squirt_angle(m_b, m_e, a, throttle) = -throttle * np.arctan2(5/2 a sqrt(1-a^2), 1 + m_b/m_e + 5/2 (1-a^2))` (no jit). `instantaneous_point.cue_strike(m, M, R, V0, phi, theta, Q)` (no jit; NOTE mutates `phi *= pi/180`, `theta *= pi/180` rebinding locals only): `a, c, b = Q[:]`; `I_m = 2/5 R^2`; `denominator = 1 + m/M + temp/I_m`; `v = 2 V0/denominator`; `v_B = -v [0, cos(theta), sin(theta)]`; `w_B = v/I_m [-c sin + b cos, a sin, -a cos]`; rotate both by `phi + pi/2` via `coordinate_rotation`. `InstantaneousPoint3D.solve`: `theta_rad = theta*pi/180`, `cue_c = sqrt(1 - a^2 - b^2)`, `ball_a = a`, `ball_c = cos(th) cue_c - sin(th) b`, `ball_b = sin(th) cue_c + cos(th) b`; `Q = R * [ball_a, ball_c, ball_b]`; `v, w = cue_strike(m, cue.specs.M, R, V0, phi, theta, Q)`; `alpha = get_squirt_angle(m, cue.specs.end_mass, ball_a, squirt_throttle)`; `v = coordinate_rotation(v, alpha)`; `rvw = [r, v, w*english_throttle]`; `BallState(rvw, final_ball_motion_state(rvw, R))`. `InstantaneousPoint2D.solve`: super then `rvw[1,2]=0` and recompute `s`. numpy: `np.sqrt`, `np.cos`, `np.sin`, `np.pi`, `np.array`, `np.arctan2`. Imports: ptmath, ptmath.utils.coordinate_rotation, objects.ball.datatypes (Ball, BallState), objects.cue.datatypes.Cue, Dim, models, core, squirt, physics.utils.final_ball_motion_state.
Quirks: Q passed to `cue_strike` is multiplied by `R` (so `a, b, c` are in meters, `temp/I_m` dimensionless); `cue_c = sqrt(1 - a^2 - b^2)` is NaN if `a^2+b^2 > 1`; `cue_strike` does not use the tip-radius conversion helpers (done upstream in Cue params), docstring mentions `tip_contact_offset`; `squirt` uses the ball-frame `a` (lateral offset) so `ball_a == cue.a`.

### 4.13 `resolve/transition/__init__.py` (99 lines)
`_TOLERANCE = 1e-12`; Protocol `BallTransitionStrategy` (`dim`, `resolve(ball, transition, inplace=False) -> Ball`); `CanonicalTransition.resolve`: copy unless inplace, `assert transition.is_transition()`, `(start, end) = _ball_transition_motion_states(transition)`, `assert ball.state.s == start`, `ball.state.s = end`; if `end == spinning`: assert `|v| < 1e-12` all, `|w[:2]| < 1e-12`, then zero `v` and `w[:2]`; if `end == stationary`: assert `|v|` and `|w|` all `< 1e-12`, zero them. `_ball_transition_motion_states(event_type)`: SPINNING_STATIONARY (spinning->stationary), ROLLING_STATIONARY (rolling->stationary), ROLLING_SPINNING (rolling->spinning), SLIDING_ROLLING (sliding->rolling); else `NotImplementedError`. numpy: `np.abs`. Imports: constants, events.datatypes.EventType, objects.ball.datatypes.Ball, Dim, models.
Quirks: transition.py:56-57,67-68 hard assertions with 1e-12 tolerance can fire after evolving numerically (e.g. rolling->stationary velocity residual from `evolve` of the previous step) — port asserts as `panic`/error equivalently; SLIDING_ROLLING does NOT zero the slip residue or recompute w.

## 5. File I/O summary (scope)

| What | Where | Format | Structure |
|---|---|---|---|
| 2D resolver | `~/.config/pooltool/physics/resolver.yaml` (also created on import via `DEFAULT_ENGINE`) | YAML (PyYAML dump `sort_keys=False`, `safe_load`) | see 4.3 |
| 3D resolver | `~/.config/pooltool/physics/resolver_3d.yaml` | YAML | same shape, 3D strategies |
| Dumped bad/outdated resolver | `<same dir>/.resolver.yaml` / `.resolver_3d.yaml` | YAML | moved original file |
| Collision cache | within JSON of SimulationSnapshotSequence | JSON hook | `{"times": {event_type: {"id|id": float}}}` |
| Snapshot sequence | user path from `simulate_with_snapshots(output_path)` | format by converter/suffix (json/msgpack/yaml) | attrs structure: steps[{step_number, system, next_event, collision_cache, transition_cache, engine}], engine |
| Config dir creation | `config/paths.py`: `~/.config/pooltool` and `physics/` mkdir at import | n/a | |
No images/h5py in scope (matplotlib only in `_plots.py`).

## 6. Distinct numeric library calls per area (for the Rust numeric layer)
- numpy: `np.empty/zeros/array/full/vstack/cross/dot/sum/abs/sqrt/square/cos/sin/arcsin/arctan2/isnan/isfinite/isclose/allclose/sign/searchsorted/diff/all/asarray/inf/pi`, `.copy()`, `.T`, slicing `rvw[1:3]`, `np.linalg`-free (norms via ptmath). `np.isclose` and `np.allclose` semantics must be replicated (`|a-b| <= atol + rtol |b|`, defaults atol=1e-8, rtol=1e-5).
- math: `sin cos acos sqrt exp atan2 pi`.
- cmath: only inside `ptmath.roots.quadratic`.
- scipy: `scipy.optimize.toms748` (stronge_compliant.py:367,406) only.
- numba-specific: jit with Python-object-free code; `np.empty` row-wise fills; complex128 arrays for roots; tuple returns.

## 7. Dependencies on modules outside the scope (needed by the contract)
- `pooltool.constants` (state ints, `EPS`, `MIN_DIST`, `use_numba_cache`, `nontranslating`, `out_of_play`, `state_dict`).
- `pooltool.ptmath` (`ptmath/__init__.py` 53 lines re-exporting; `utils.py` 415 lines: `angle`, `norm2d`, `norm3d`, `squared_norm3d`, `unit_vector`, `cross`, `coordinate_rotation`, `rotation_matrix_from_vector_to_vector`, `rotate_vector(s)`, `decompose_normal_tangent`, `point_on_line_closest_to_point`, `is_overlapping`; `roots/*` as in 0.3).
- `pooltool.objects` (`Ball`, `BallState` (rvw, s, t), `BallHistory` (`vectorize`, `from_vectorization`, `rvws/ss/ts`, `empty`, `add`, `copy`), `BallParams` (m=0.170097, R=0.028575, u_s=0.2, u_r=0.01, u_sp_proportionality=10*2/5/9, u_b=0.05, e_b=0.95, e_t=0.5, e_c=0.85, f_c=0.2, g=9.81; `u_sp = u_sp_proportionality*R`), `Cue` (`V0, phi, theta, a, b, specs.M, specs.end_mass, id, cue_ball_id`), `Table` (`w, l, pockets, cushion_segments.linear/circular, has_*`), `LinearCushionSegment` (`p1,p2,lx,ly,l0,direction,unit_axis,nose_radius,height,get_normal_xy/3d`), `CircularCushionSegment` (`center,a,b,radius,arc_start,arc_span,nose_radius,height,nearest_nose_point,get_normal_xy/3d`), `Pocket` (`a,b,radius,depth,add`).
- `pooltool.events` (`Event`, `EventType` with `is_transition()`, `Agent`, `AgentType`, constructors `ball_ball_collision`, etc., `null_event`, `event_type_to_ball_indices`), `pooltool.system.datatypes.System` (`balls`, `cue`, `table`, `t`, `copy`, `reset_history`, `_update_history`, `stop_balls`, `simulated`, `continuized`), `pooltool.error.SimulateError`, `pooltool.serialize` (cattrs converters JSON/MSGPACK/YAML, `Pathish`), `pooltool.utils.Run` (console printing), `pooltool.config.paths`.

## 8. Dependency order and parallel groups (porting plan input)

Level 0 (no in-scope dependencies; need only constants/ptmath):
- `physics/dimensionality`, `physics/resolve/models` (enums), `evolution/event_based/config`.
- `physics/utils` (needs ptmath quadratic root).
- `physics/resolve/stronge_compliant` (needs a TOMS748 implementation; independent of everything else; port `toms748` as its own utility first).
- `physics/resolve/ball_cushion/mathavan_2010` solver functions (everything except `solve_mathavan`), `physics/resolve/stick_ball/squirt`.
- `detect/quartic_coefficients`, `detect/torus` (needs ptmath roots only).

Level 1 (needs level 0):
- `physics/evolve` (needs physics/utils).
- `detect/ball_position_polynomial` (utils), `physics/resolve/sphere_half_space_collision` (utils).
- `physics/resolve/ball_ball/friction`, `ball_ball/core`, `ball_cushion/core`, `ball_table/core`, `ball_off_table/core`, `stick_ball/core` (protocol/base only; need Ball/cushion object model).
- `evolution/event_based/_utils` (physics.utils).

Level 2:
- Ball-ball models: `frictionless_elastic`, `frictional_inelastic` (3D then 2D), `frictional_mathavan` (all depend on core/friction/utils).
- Cushion models: `han_2005`, `impulse_frictional_inelastic` (needs sphere_half_space), `stronge_compliant/model` (needs stronge_compliant math), `mathavan_2010/model.solve_mathavan`, `unrealistic`.
- Table models, `ball_off_table/freeze`, `ball_pocket`, `transition`, `stick_ball/instantaneous_point`.
- Detection: `ball_ball`, `ball_cushion` (needs torus, quartic_coefficients, evolve, ball_position_polynomial), `ball_pocket`, `ball_off_table`, `ball_table`, `stick_ball`, plus `evolution/event_based/cache` (needs events, utils).

Level 3: `physics/resolve/serialize` + registries (`ball_ball/__init__`, `ball_cushion/__init__`, ..., `models` map), then `resolve/resolver` (YAML IO, defaults, `Resolver`), `resolve/__init__` (`display_models`), `physics/__init__`.
Level 4: `detect/detector`, `evolution/engine`, then `evolution/continuous`, `evolution/event_based/simulate`, `evolution/event_based/introspection`, `evolution/__init__`.

Groups that are independent of each other (can be ported in parallel):
- G1 solvers/pure math: `toms748` + `stronge_compliant`, `mathavan_2010` solver, `squirt`, `torus`, `quartic_coefficients`, `evolve`, `physics/utils`.
- G2 ball-ball resolvers (friction, core, three models + continually-touching logic).
- G3 cushion resolvers (cushion core, han, impulse+sphere_half_space, stronge model, mathavan model wrapper, unrealistic).
- G4 stick_ball + ball_table + ball_off_table + ball_pocket + transition resolvers (small).
- G5 detectors (ball_ball, ball_cushion+torus, pocket, off_table, table, stick_ball) after `ball_position_polynomial`.
- G6 resolver registry/YAML (`Resolver`, serialize hooks, defaults, `display_models`) after G2-G4 (needs the class definitions).
- G7 caches + simulate + continuize/interpolate + introspection + engine/detector after G5/G6.

## 9. Additional quirks to carry into "Known upstream quirks" (consolidated)
1. engine.py:46-47 `SimulationEngine(is_3d=True)` default resolver is the 2D one -> ValueError.
2. simulate.py:16 `DEFAULT_ENGINE` built at import (reads/creates YAML in the user's config dir). Rust: lazy or explicit.
3. simulate.py:62,80 events outside `include` loop forever without a stop condition.
4. simulate.py:71 off-by-one `num_events > max_events`.
5. simulate.py:61-78 / evolve: evolved motion state label discarded; transitions happen only via events.
6. physics/utils.py:197-208 `get_airborne_time` returns max of real parts (apex time when roots complex).
7. ball_cushion.py:223 `mu` passed as both `u_s` and `u_r` in 2D plane time evolution.
8. torus.py:215 non-converged returns last iterate rather than inf.
9. detector `ball_ball_collision_time_2d` assumes equal radii and ignores masses; `ball_ball.py:106-108` asserts exact-zero `C[3]`.
10. resolve/ball_ball/frictional_mathavan:134 unbounded while loop when `deltaP == 0`.
11. stronge model asserts (`np.allclose`, `1<omega_t/omega_n<2`, `v_t_0 <= 0`, `v_n_0 < 0`) abort the whole simulation on failure; toms748 `ValueError` when bracket has no sign change is not caught.
12. han_2005 `assert rvw_R[1,0] > 0`; sphere_half_space `assert v_i[2] < 0`; table resolvers raise `ValueError` for `vz >= 0`.
13. models.py docstring errors (duplicate FRICTIONAL_INELASTIC_3D, nonexistent STRONGE_COMPLIANT).
14. `Mathavan2010*` class defaults (1000, 1e-3) differ from solver defaults (5000, 1e-4).
15. resolver.py YAML structuring uses `v["model"]` directly: a malformed file lacking `model` raises `KeyError` (not caught by the `ClassValidationError` handler); only `ClassValidationError` triggers the dump-and-reset path.
16. `CoreBallCCushionCollision` has no abstract `solve`.
17. `unrealistic._solve` always sets `s = sliding`.
18. `CollisionCache` JSON key join with `"|"`.
19. `ball_position_polynomial` rolling with zero velocity -> NaN acceleration.
20. `display_models` omits ball-ball friction models.
