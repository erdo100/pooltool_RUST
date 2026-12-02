# Reference data (fixtures)

Everything in this directory is written by the oracle (`oracle/`), which runs the real Python pooltool
and records inputs and outputs. The Rust tests compare against it on Windows, Linux and macOS. Never edit
a file here by hand: change the generator and regenerate (`oracle/README.md`).

`INVENTORY.md` lists every file with its size, case count and input keys. It is generated together with
the data. `meta.json` records the versions below.

| | |
|---|---|
| pooltool | 0.6.0 at upstream commit `05297116b4972486ee3faa72eecb47891231554f` |
| Python | 3.13.7 |
| numpy / numba / llvmlite / scipy | 2.3.5 / 0.62.1 / 0.45.1 / 1.18.1 |
| attrs / cattrs / msgpack / msgpack-numpy / PyYAML | 26.1.0 / 26.2.1 / 1.2.4 / 0.4.8 / 6.0.4 |
| produced on | Windows 11, AMD64 (the full pin list is `oracle/requirements.lock.txt`) |
| environment | `PYTHONHASHSEED=0`, all BLAS/OpenMP/numba thread counts 1, home redirected to `oracle/.home` |
| command | `.\oracle\run.ps1 oracle\gen_all.py` (Windows) or `oracle/run.sh oracle/gen_all.py` (Linux/macOS) |
| size | 38.5 MB in 880 files (including this README and `INVENTORY.md`); the largest file is 0.86 MB |

## Conventions

* **Units.** SI: metres, seconds, kilograms, rad/s. The cue angles `phi` and `theta` are in **degrees**
  (as in `Cue`); every angle inside ptmath, physics and detection is in **radians**.
* **Coordinates.** `x` runs along the table width `w`, `y` along the length `l`, `z` up. The playing
  surface is `[0, w] x [0, l]`; a ball resting on it has `z = R`. A pocket centre has `z = 0`.
* **Ball state `rvw`.** A 3x3 matrix: row 0 position `r`, row 1 velocity `v`, row 2 angular velocity `w`.
  Stored as nested lists `[[rx,ry,rz],[vx,vy,vz],[wx,wy,wz]]`.
* **Motion state `s`** (int): 0 stationary, 1 spinning, 2 sliding, 3 rolling, 4 pocketed, 5 airborne,
  6 off_table (`unit/registry/constants.json`). In history arrays pooltool stores `s` as float64; the
  fixtures keep whatever pooltool produced (`ss` arrays are floats, `s` fields are ints).
* **Enums** are written as pooltool's string values: `EventType` (`ball_ball`, `ball_linear_cushion`,
  `ball_circular_cushion`, `ball_pocket`, `stick_ball`, `ball_table`, `ball_off_table`,
  `spinning_stationary`, `rolling_stationary`, `rolling_spinning`, `sliding_rolling`, `none`),
  `AgentType` (`null`, `cue`, `ball`, `pocket`, `linear_cushion_segment`, `circular_cushion_segment`),
  `GameType` (`"Eight Ball"`, `"Nine Ball"`, `"Three Cushion"`, `"Snooker"`, `"Sum to Three"`),
  `TableName` (`"7 Ft Showood"`, `"Generic Snooker"`, `"Billiard (work in progress)"`,
  `"Sum to Three (work in progress)"`), `TableType` (`pocket`, `billiard`, `snooker`, `other`),
  model enums (`frictional_inelastic_2d`, ...), `Dim` (`two`, `three`, `both`).
* **Floats are exact.** JSON uses Python's shortest round-trip repr, so parsing gives the identical f64.
  `-0.0` is written as `-0.0`. **Non-finite floats in JSON** are the strings `"NaN"`, `"Infinity"`,
  `"-Infinity"` in a position that holds a float (a Rust deserializer needs a small custom `f64` helper).
  msgpack files carry NaN/inf as native float64. Integers are JSON/msgpack integers; a float that happens to
  be integral is written `1.0`.
* **numpy arrays** are nested lists (`ndarray.tolist()`); a complex number is `[re, im]` and a complex
  array is nested lists of `[re, im]`.
* **Sets** (e.g. `Pocket.contains`) are sorted lists. **Dicts** keep pooltool's insertion order.
* **Errors.** If the Python function raised, the case has `"error": "<ExceptionClassName>"` instead of
  `"out"` (e.g. `AssertionError`, `ValueError`, `ZeroDivisionError`, `RuntimeError`). The Rust port should
  fail in the same cases (any `Err` for the same input counts as a match).
* **Inputs are recorded before the call.** Several numba functions mutate their arguments in place
  (`_evolve_perpendicular_spin_state`, `_resolve_ball_table`, ...); the tables hold the pre-call values.
* **Line endings.** pooltool writes json/yaml in text mode, which gives CRLF on Windows. The oracle
  converts every json/yaml file to LF so the files are identical on all platforms.
* **Table layout of the unit files.** One JSON document per file, written one case per line:
  `{"meta": {...}, "cases": [ {...}, ... ]}`. `meta` has `function` (the Python function that was called),
  `note`, `n_cases`, `n_errors`. A case is `{"in": {<parameter name>: value, ...}, "out": value}` or
  `{"in": {...}, "error": "..."}`. Parameter names are the Python parameter names.

## `unit/` : function tables

### `unit/ptmath/` (32 files, 1.4 MB)

One file per function of `pooltool.ptmath` (`norm3d`, `norm2d`, `squared_norm2d/3d`, `unit_vector`,
`unit_vector_slow`, `cross`, `angle`, `angle_between_vectors`, `rotation_from_vector_to_vector`,
`rotation_matrix_from_vector_to_vector`, `rotate_vector`, `rotate_vectors`, `coordinate_rotation`,
`decompose_normal_tangent`, `point_on_line_closest_to_point`, `convert_2D_to_3D`,
`are_points_on_same_side`, `find_intersection_2D`, `is_overlapping`, `wiggle`, `solve_transcendental`) and
of `pooltool.ptmath.roots` (`is_real_number`, `get_real_positive_smallest_root`,
`get_real_smallest_magnitude_root`, `get_real_positive_smallest_roots`, `quadratic_solve`,
`quartic_solve`, `quartic_solve_many`). 150 to 410 cases each, with zero vectors, axes, `-0.0`, denormals,
huge values, parallel / antiparallel / nearly parallel pairs, degenerate polynomials.

Notes: `rotation_from_vector_to_vector` returns `{"matrix": 3x3, "quat_xyzw": [x,y,z,w]}` (scipy Rotation).
`wiggle` seeds `np.random.seed(in.seed)` and draws one `rand()`. `solve_transcendental` takes a named
function (`in.f`, the list is in the table's `note`). Root lists and polynomial roots use `[re, im]`;
quadratic output is two roots, NaN-padded for the linear/degenerate cases; quartic output is four roots in
the order the numba code returns them (so a port must reproduce the root ordering to match exactly).
`quartic_solve_many_<set>.roots.npy` (complex128, shape (1000, 4)) are pooltool's `solve_many` results on
the upstream coefficient sets `quartic_coeffs`, `hard_quartic_coeffs`, `1010_reference_coeffs` (their inputs
are in `upstream_tests/ptmath/roots/data/*.npy`; note these are pooltool outputs, not the mpmath ground
truth that also lives there).

### `unit/physics/` (21 files, 1.8 MB)

`physics.utils` (`surface_velocity(_vw)`, `tangent_surface_velocity(_vw)`, `rel_velocity`, `get_u_vec`,
`on_table`, `final_ball_motion_state`, `get_airborne_time`, `get_slide_time`, `get_roll_time`,
`get_spin_time`, `get_ball_energy`, `tip_contact_offset`, `tip_center_offset`) and `physics.evolve`:
`evolve_ball_motion` (745 cases: every regime x 5 parameter sets x times at 0, tiny, around every
transition time +- 1 ulp, and long) plus the private helpers `evolve_slide_state`, `evolve_roll_state`,
`evolve_perpendicular_spin_state`, `evolve_perpendicular_spin_component`, `evolve_airborne_state`. The
inputs of the private helpers may be outside their own regime; they are still recorded.
`evolve_ball_motion` out is `[rvw, state]`.

### `unit/detect/` (34 files, 5.5 MB)

Low-level jitted functions with explicit arrays: `ball_position_polynomial`,
`parabola_sphere_distance_quartic_coefficients`, `parabola_circle_distance_2d_quartic_coefficients`,
`get_smallest_approaching_root` (random and `_realistic` inputs from real ball pairs), `ball_ball_collision_time`
and `_2d`, `ball_vertical_plane_collision_time`, `ball_linear_cushion_segment_collision_time`,
`select_ball_linear_cushion_segment_collision_root`, `ball_vertical_cylinder_collision_time`,
`parabola_torus_contact_time`, `torus_contact_windows`, `torus_residual`, `arc_intervals`,
`ball_pocket_collision_time` (+ `_if_airborne` and the airborne dispatch), `ball_table_collision_time`,
`ball_off_table_time`, `off_table_bounds`. Cases are aimed at the target (cushion, pocket, ball, jaw), so a
good share of the results are finite times; `Infinity` means "never".
Where an input refers to a table object (`ball_vertical_plane_collision_time`, ...), the case carries
`table` (a `TableName` value) and `cushion`/`pocket` (the segment id); the numeric attributes that pooltool
passed (`lx, ly, l0, p1, p2, direction, nose_radius, height`) come from `unit/objects/tables.json`.
Ball arguments are `{"id", "state": {"rvw", "s", "t"}, "params": {m, R, u_s, u_r, u_sp_proportionality, u_b,
e_b, e_t, e_c, f_c, g, u_sp}}`.

`system_get_next_<kind>_event*.json` (90 cases each) call the per-type detectors on a whole system with a
fresh collision cache. `in.system` = `{"cue": {...}, "table": {"name": TableName, "table_type"}, "balls":
[{id, state, params}], "t": t}`; `out` = `{"event_type", "time", "ids"}` where `time = system.t + dt`.
`event_detector_get_next_event.json` does the same for `EventDetector(is_3d)` (`in.is_3d`), including the
tie-break priority. `next_transition.json` is `cache._next_transition(ball)` (the transition a lone ball
would produce). `collision_cache_invalidate.json` is `CollisionCache.invalidate(event)`: `in.times` = cache
contents (event type -> `[id, ..., time]` rows in insertion order) and `in.event` = `{event_type, ids}`; `out.times`
the rows that remain (the `none` event raises `KeyError`). `transition_cache.json`: `TransitionCache.create`,
`get_next`, `update` on states from simulated shots (`in.balls` after event k, `in.event` = event k+1 with final
states; `out.before/after` map ball id -> brief event, `next_before/next_after` = `get_next()`).

### `unit/resolve/` (114 files, 7.0 MB)

* `ball_ball__<model>__<variant>.json`, `ball_linear_cushion__...`, `ball_circular_cushion__...`: every model
  of the registry (defaults plus parameter variants such as `omega_1p2`, `average_friction`,
  `300_steps_delta_p_0p005`, `restitution`; the exact parameters are in `meta.model`). One case holds
  `in` (`ball1`/`ball2`, or `table` + `cushion` + `ball`) and three results: `make_kiss`, `solve` and
  `resolve`, each `{"out": ...}` or `{"error": ...}`. `make_kiss` is the positioning step, `solve` is the
  collision math called directly on the **raw input** (without kiss), and `resolve` is the full pipeline
  (kiss, solve, and for ball-ball the "continually touching" fix). Outputs are `{"id", "state"}` balls:
  ball-ball `[ball1, ball2]`; cushion `make_kiss` a ball and `solve`/`resolve` `[ball, {"id": cushion id}]`.
  Balls sit in near contact (gap 0, 1e-6, overlapping, or 1e-3 away), in sliding/rolling/stationary/
  airborne states, with random spin; parameters vary per case (`u_b`, `e_b`, `e_c`, `f_c`, ...).
* `stick_ball__<model>__<variant>.json`: `in` = `{"cue": <all Cue fields, specs included>, "ball"}`; `solve`
  and `resolve` give `[cue, ball]`.
* `ball_table__*.json` (`in.ball`, results `make_kiss`/`solve`/`resolve`), `ball_pocket__canonical.json`
  (`in` has the table, pocket id, `pocket_contains` before the call; out `[ball, {"id","contains"}]`),
  `ball_off_table__freeze.json`, `transition__canonical.json` (`in.event_type`; half of the cases hit the
  asserts on purpose).
* Pure functions: `cue_strike`, `get_squirt_angle`, `han2005`, `han_get_ball_cushion_*`,
  `mathavan2010__*` (every function of `ball_cushion/mathavan_2010/model.py` except the wrappers),
  `mathavan_collide_balls`, `frictional_inelastic_resolve_ball_ball(_x_normal)`,
  `frictionless_elastic_resolve_ball_ball`, `*_resolve_ball_table`, `resolve_sphere_half_space_collision*`
  and **every public function of `stronge_compliant.py`** (`stronge__*.json`, 160 cases each with physically
  consistent arguments in the initial-stick, slip-stick-slip and gross-slip regimes; functions that only exist
  in one regime raise `AssertionError`/`ValueError` in the others).

### `unit/objects/`, `unit/events/`, `unit/ai/`, `unit/registry/`

* `objects/tables.json`: for each of the four prebuilt `TableName`s: `specs` (the full `TableSpecs`),
  `table` (`table_type, height, lights_height, w, l, model_descr`, and `linear`, `circular`, `pockets`:
  dicts id -> all attributes **plus the derived values** `height, lx, ly, l0, unit_axis` for linear
  cushions, `height, a, b` for circular, `a, b` for pockets), and which table type / game type use it as default.
  This is the reference for table construction (`create_*_table_cushion_segments`, pockets).
* `objects/cushion_get_normal_xy.json`, `cushion_get_normal_3d.json`,
  `circular_cushion_nearest_nose_point.json`, `table_set_cushion_height.json`.
* `objects/system_methods.json`: `System.stop_balls`, `is_balls_overlapping`, `randomize_positions` (after
  `np.random.seed`), `strike`, `Cue.reset_state`, `System(...)` validation errors, `simulated`/`continuized`
  flags, `reset_balls`, `reset_history`, `Ball.set_ballset` for every ballset and ball id (`error: ValueError`).
* `objects/params_and_specs.json`: prebuilt `BallParams`, defaults per game type, prebuilt `CueSpecs`,
  `Cue.from_game_type` for each game, and which values `BallParams` rejects (`valid`).
* `objects/ballsets.json`: every ballset with its model ids, `conversion.json` map and model file names.
* `events/filters.json`: the 21 events of a small simulated shot (full event dump with agents) and 32
  filter queries (`filter_type`, `filter_ball`, `filter_time`, chained `filter_events`) with the resulting
  event indices.
* `ai/*.json`: `aim.at_ball` (degrees), `aim.at_pos`, `pot.calc_potting_angle`, `calc_shadow_ball_center`,
  `get_potting_point`, `viable_pockets`, `pick_easiest_pot`, `open_pockets` on random stationary scenes.
* `registry/constants.json` (state labels, EPS, MIN_DIST, all enum members, EventType flags),
  `registry/models.json` (every resolver slot: its enum, and per model the class name and fields with
  defaults; `init: false` fields are class constants), `registry/default_resolvers.json` (the 2D and 3D
  default resolvers as pooltool serializes them, `version` 14).

## `simulation/` : full shots with stepwise parity (194 shots, 5.6 MB, msgpack)

One msgpack file per shot (plain msgpack, no numpy extension; floats are float64):

```
simulation/<game>/default_00..09.msgpack   default 2D physics; _00 is the break from the rack, the other
                                           nine start from randomised positions (every third is a pot
                                           attempt)
simulation/<game>/3d_00..02.msgpack        3D engine (cue elevation 15-60 deg, jumps, off-table balls)
simulation/<game>/pot_00..07.msgpack       pot attempts on pocket tables (eightball, nineball, snooker;
                                           _05.._07 on the 3D engine)
simulation/models/<slot>__<model>__<2d|3d>__0..4.msgpack   one non-default strategy each, 5 shots
simulation/index.json                      id, file, bytes, n_events, is_3d, event_counts per shot
```
`<game>` is `eightball`, `nineball`, `threecushion`, `snooker`, `sumtothree`, on the game's default table
and with the game's default ball parameters and cue. Rack positions come from `get_rack` after
`random.seed(seed)`/`np.random.seed(seed)`; `meta.seed` is that seed.

Top level: `{"meta", "input", "events", "states", "fresh_next"}`.

* `meta`: `id`, `description`, `seed`, `n_events`, `final_t`, `ball_order` (ball ids in dict order, the order
  of every per-ball list below), and `engine = {"is_3d": bool, "resolver": <Resolver as pooltool's JSON
  serializer writes it>}` (strategy models with their parameters; this is what to build the Rust engine from).
* `input`: the system before the simulation: `cue` (all `Cue` fields incl. `specs`), `table`
  `{"name": TableName, "table_type"}` (build the table from the name), `balls` = `[{"id", "state":
  {"rvw","s","t"}, "params": {...}}]`, `t`.
* `events`: `pt.simulate(...)`'s `system.events`, in order, `n_events` long. `events[0]` is the `none`
  event at t=0 (agent `{"id": "dummy", "agent_type": "null"}`), `events[1]` is the `stick_ball` event at
  t=0, the last is a `none` event at the final time. Each event: `{"event_type", "time", "agents": [{"id",
  "agent_type", "initial", "final"}]}`. `initial`/`final` are the agent state **before and after
  resolution** (`initial` is already evolved to the event time): a ball agent gives `{"rvw","s","t"}`; the
  cue gives all `Cue` fields (`final` is null); a pocket gives `{"contains": [ids]}`; cushions and null agents
  give null. A ball agent's `initial` is therefore the expected result of evolving the stored state.
* `states[k]` (k = 0 .. n_events-1): the state of **every ball after event k** (as pooltool's `ball.history[k]`),
  a list in `ball_order` of `{"rvw","s","t"}`. `states[0]` is the input, `states[n-1]` the final state. Pocket
  contents are not stored: they are the ids of the earlier `ball_pocket` events at that pocket.
* `fresh_next[k]`: the event that `engine.detector.get_next_event` returns for a *fresh* collision and
  transition cache from `states[k]` with `system.t = events[k].time`: `{"event_type", "time", "ids"}`.

**How to use it (stepwise parity).** For `k = 0 .. n-3`: build the system from `input` with the balls set to
`states[k]` and `t = events[k].time`, then
1. detect: the next event must equal `fresh_next[k]` and, as it happens, also `events[k+1]` (type, ids,
   time);
2. evolve every ball to `events[k+1].time`: a ball agent's `initial` of `events[k+1]` must match;
3. resolve `events[k+1]` with the engine from `meta.engine`: the agents' `final` states must match, and
   the evolved/resolved balls must be the entries of `states[k+1]`.

`oracle/verify_stepwise.py` does exactly this with pooltool (it needs the pocket-contents rule above): all
12 321 checks (detect, evolve, resolve for every step) over all 194 shots reproduce **bit for bit**, including
the fresh detection. Event counts over all shots: 1414 sliding_rolling, 1063 ball_linear_cushion, 449 ball_ball,
412 rolling_stationary, 304 ball_table, 82 ball_circular_cushion, 65 ball_pocket, 48 rolling_spinning,
48 spinning_stationary, 28 ball_off_table, 194 stick_ball, 388 none. The Rust test
should use the tolerance from `CONTRACT.md`, but first-event-equals-expected is exact in Python, so any
deviation is a port difference.

## `rules/` : ruleset sequences (36 sequences + index, 4.4 MB, JSON)

`rules/<game>/sim_00..02.json` (simulated shots: breaks, aimed shots, pot attempts, random shots;
12 shots each at most), `rules/<game>/syn_00..03.json` (up to 24 hand-built shots each: events and end states
assembled the way `tests/ruleset/_helpers.py` does, no physics; covers fouls, pockets, scratches, rails,
carom hits), `rules/sandbox/syn_00.json` (`get_ruleset(game, enforce_rules=False)`), `rules/index.json`.
A sequence is one game with players "Player 1", "Player 2" played from `ruleset = get_ruleset(game)()`
(8-ball/9-ball: three-foul rule on) until `game_over` or the shot limit.
`{"meta": {id, game, table, kind, seed, players, n_shots}, "steps": [...]}` and each step:

* `constraints_before.constraints`: `ShotConstraints` as the ruleset held it **before** the shot, after the
  harness set `ball_call`/`pocket_call` where the shot must be called (`ball_in_hand` is
  `none|anywhere|behind_line|semicircle`); `constraints_before.cue`: the cue state.
* `shot`: what the ruleset received: `table`, `cue` (`cue_ball_id`, V0, phi, theta, a, b), `balls` = `[{"id",
  "R", "history_len", "first": {"xyz","s"}, "last": {"xyz","s"}}]` (`first` = `ball.history[0]`, `last` =
  `ball.history[-1]`; the rulesets read only these two states, the final ball state, and the events),
  `events` = `[{"event_type","time","ids"}]`, `simulated`.
  The final ball state equals `last`.
* `shot_info`: `ShotInfo` after `process_shot`: `player` (name), `legal`, `reason`, `turn_over`, `game_over`,
  `winner` (name or null), `score` (name -> int), `rerack`.
* `game_after`: every instance attribute of the ruleset after `process_and_advance` (player names,
  `active_idx`, `score`, `shot_number`, `turn_number`, the next `shot_constraints`, and game specific state such
  as `breaking`, `consecutive_fouls`, `three_foul_rule`, snooker `phase`).
* `cue_ball_id_after`, `balls_after` (id -> `{"xyz","s"}`: positions and states after respotting/reracking),
  `log` (the ruleset's log messages: `msg`, `sentiment`, `quiet`; timestamps are dropped).

Replay: create the ruleset, set the players, and for every step feed a `System` built from `shot` (balls with
`history = [first, last]`, final state `last`, the events with those ids/types/times) through
`process_and_advance`; compare `shot_info`, `game_after`, `cue_ball_id_after`, `balls_after`, `log`.
The next step's `constraints_before` is the previous `game_after.shot_constraints` plus the call that the harness
set (a consistency check on the replay).

## `playback/` (4 shots + index, 1.5 MB, msgpack)

`eightball_small`, `threecushion_small`, `snooker_small`, `eightball_3d`: 4-ball shots.
`{"meta", "params": {id: BallParams}, "history": {id: {"rvws": [n][3][3], "ss": [n], "ts": [n]}} (the
event-based `ball.history.vectorize()`), "continuize": {"<dt>": {"dt", "balls": {id: {rvws, ss, ts}}}}`
(`continuize(shot, dt)`, `history_cts`; dt 0.01, 0.0333.., 0.1, 0.02, 0.01666.., 0.05),
`"interpolate": [{"ball", "timestamps", "extrapolate", "states": [{rvw,s,t}] | "error"}]`
(`interpolate_ball_states`, including out-of-range, unsorted and `extrapolate=true` cases),
`"history_ops": {len, empty, round_trip_equal, getitem, from_states_equal, decreasing_times_error,
empty_vectorize_error}`}`.

## `layouts/` and `rng/`

* `layouts/racks.json`: `get_rack(game, table, spacing_factor)` for every game on its default table, seeds
  0..7 and `spacing_factor` in {1e-3, 0, 0.05}, after `random.seed(seed); np.random.seed(seed)`: the balls in
  dict order with `id`, `xyz`, `ballset` (name), `params`. `layouts/racks_other_tables.json`: the same racks on
  the other tables (seeds 0..2). `layouts/blueprint_<game>.json`: the `BallPos` blueprint (loc, relative_to,
  admissible ids). `layouts/generate_layout.json`: `generate_layout` with an explicit `seed` and `ball_params`.
  `layouts/jump.json`: `Dir.translation_map` and `Jump.eval` for every jump constructor.
* `rng/streams.json`: first outputs of `random.seed(s)` (`random()`, `randrange(1..20)`, `getrandbits(32)`) and
  `np.random.seed(s)` (`rand()`, `rand(4)`, `uniform`, `randint`) for several seeds, and `BallOrientation.random()`
  after `np.random.seed`. Use it to validate an MT19937 implementation that reproduces numpy's legacy
  generator and CPython's `random`.
* **Reproducibility caveat.** The slot *positions* of a rack depend only on `np.random` (two `rand()` draws
  per ball, in blueprint order). The *assignment of ball ids to slots* uses `random.choice(list(set_of_str))`,
  whose order depends on the string hash seed; the oracle runs with `PYTHONHASHSEED=0`. A faithful port
  can match positions exactly and ids only by reproducing CPython's set order for these strings, which is not
  required (the real program has hash randomization on and gives a different assignment each run).

## `serialization/` : golden files in pooltool's own formats

* `systems/<shot id>.input.msgpack` for every simulation shot (`.input.json` for `*/default_00`, `*/default_01`,
  `*/3d_00`, `*/pot_00` of each game), `systems/<shot id>.simulated.{json,msgpack}` for `*/default_01`,
  `*/3d_00`, `*/pot_00` (full ball histories), written by `System.save`. `systems/example_*.{json,msgpack}`:
  `System.example()` unsimulated, simulated, continuized (dt 0.05), `...dropped` (`drop_continuized_history`),
  and a 3D jump shot. `systems/multisystem3.{json,msgpack}`: a `MultiSystem` of 3 shots.
  The ball `initial_orientation` is random in pooltool; it is seeded with `np.random.seed` so the files are
  reproducible (the seed is set by the generator, the values are in the files).
* `objects/*.{json,msgpack}`: single objects through `conversion.unstructure_to`: `Ball` with history,
  `BallParams`, `Cue`, `CueSpecs`, the four tables, events (stick-ball, ball-ball, ball-pocket), `Pocket`, linear and
  circular cushion segments.
* `introspection/snapshot_sequence_example.json`: `SimulationSnapshotSequence` (`simulate_with_snapshots`,
  `max_events=3`).
* `config/`: `resolver_2d_default`, `resolver_3d_default` (yaml, json), `resolver_variants/<slot>__<model>__<dim>.yaml`
  (every non-default strategy), `general_default.{yaml,json,msgpack}` (Settings defaults),
  `general_modified.{yaml,json}` (changed fps, shadows, hud, game type, table, rules, 3D, window width),
  `settings_metadata.json` (type, default and `SettingsMetadata` of every setting: category, display name,
  description, display type; this drives the settings menu), `behaviour.json` (what `Resolver._load_or_reset` and
  `SettingsProxy` do with a missing, malformed, out-of-date or valid file: result, file after, and the
  `.resolver.yaml`/`.general.yaml` dump that keeps the old file).
* `support_matrix.json`: for each (object, format): did `save` work and did `structure_from` give an equal
  object. Facts worth knowing: **yaml cannot be loaded for objects containing numpy arrays** (systems, balls, tables,
  events, pockets, cushions: pooltool writes `!!python/object` tags that `yaml.safe_load` rejects, so those yaml
  files are not kept as fixtures); `MultiSystem` loads but compares unequal (its `active_index` field);
  `SimulationSnapshotSequence` cannot be written as msgpack (`TypeError`); Settings load from yaml, json and msgpack;
  Resolver loads from yaml and json (there is no msgpack hook for strategy models).

## `gui/layout/` : GUI scene-graph dumps (package O01, 66 JSON files, 2.8 MB)

`oracle/gen_gui_layout.py` boots pooltool's real `Game` on an **offscreen Panda3D 1.11** window of 1400 x 875 (aspect 1.6,
`aspect2d` scale 0.625), builds each screen the way the application builds it and dumps the scene graph. Numbers are what
Panda computed; the port compares them with the tolerance class `GuiF32`. Run it with
`.\oracle\run.ps1 oracle\gen_all.py --only gui_layout` (needs an OpenGL context; on a machine without a display set
`ORACLE_PANDA_DISPLAY`, e.g. `p3headlessgl`). Where a screen needs no window input the generator calls the same methods the
application calls (`MenuRegistry.show_menu`, `hud.init`, `hud.update_cue`, `TextOverlay`, `Interface.create_scene`, ...).

* **Format of the `nodes` files** (`menu_*`, `hud_*`, `overlay_*`, `widgets_*`, `scene_*`):
  `{"meta": {...}, "nodes": [ one node per line ]}`. `meta` has the Panda version, window size, `aspect2d_scale`, the screen
  name, the arguments of the call and `bounds_in` (the frame of every `bounds`: `aspect2d`, or `render` for scenes).
  A node is a dict:

  | key | meaning |
  |---|---|
  | `name`, `type` | NodePath name (pooltool's `-pgN` counters and install paths removed) and Panda node class |
  | `parent` | index of the parent in `nodes`, or `-1` for a root; a root also has `attach`, the path of the node it hangs under in the full graph (`render2d/aspect2d`, ...) |
  | `pos`, `hpr`, `scale` | local transform; **omitted when default** (0,0,0 / 0,0,0 / 1,1,1); `quat` (w,x,y,z) only in 3D files and only when not the identity |
  | `hidden`, `visible` | `hidden: true` if the node's own hidden flag is set; `visible: false` if it or an ancestor is hidden. Both are omitted when they are the default |
  | `bounds` | `[min, max]` tight bounds in the frame `meta.bounds_in`; `null` if the subtree holds no geometry (a PGItem's state definitions are not part of its tight bounds: Panda keeps them outside the graph); `"degenerate": true` marks a zero-scale node (bounds not computed) |
  | `text` | for a `TextNode`: `text`, `font` (`HackNerdFontMono-Regular`, `LABTSECS`, `LABTSECW` or `default_font`, found by metrics), `align` (0 left, 1 right, 2 center), `text_color`, `left`, `right`, `bottom`, `top`, `num_rows`, `wordwrap`, `transform`, `shadow`, `card_as_set`, `frame_as_set` when set. An **empty** text has no extents (Panda leaves them uninitialised: they differ between runs) |
  | `pg` | for PGItem and subclasses: `getFrame` (l, r, b, t in the item's frame), `getActive`, `getState`; entries add `getText`, `getCursorPosition`, `getMaxChars`, `getMaxWidth`, `getNumLines`, `getOverflowMode`; slider bars `getMinValue`, `getMaxValue`, `getValue`, `getRatio`, `getScrollSize`, `getPageSize`, `getAxis`; scroll frames `getManagePieces`, `getAutoHide`, `getClipFrame`, `getCanvasFrame`; `to_a2d` is the item's 4x4 matrix to aspect2d |
  | `kind: "state"`, `state` | the state definitions of a PGItem (0 ready, 1 depressed, 2 rollover, 3 inactive) follow the item as nodes with `kind: "state"`; their descendants have bounds in the item's own frame, `bounds_a2d` is the same box through the item's matrix |
  | `geom` | for a `GeomNode`: `num_vertices` and per `Geom`: `vertices`, `faces`, `texture` (file basename, size, wrap modes, border colour), and for up to 128 vertices the data (`vertex`, `texcoord`, `color` or `color_all` when equal) in vertex order. `{"same_as": i}` means the same geom block as node `i` |
  | `light`, `lights` | for light nodes: colour, attenuation, lens (fov, near, far), shadow caster; for any node with a `LightAttrib`: the lights it turns on and off (sorted names) |
  | `state_attribs` | `color_scale`, `color`, `transparency` (0 none, 1 alpha), `bin` (name, order), `depth_write`, `depth_test`, `cull_face` when set on the node |

* **Numbers are f32.** Panda stores transforms and bounds in f32. Every float that is exactly representable in f32 is written
  with its shortest f32 decimal form (`0.8`, not `0.800000011920929`), so a reader that parses it as f32 gets Panda's number
  exactly and one that parses it as f64 is off by less than 6e-8 relative (`GuiF32` allows 1e-5). Python-side inputs
  (`in` blocks, table sizes) stay f64.
* **Menus** (`menu_main_menu`, `menu_game_setup`, `menu_settings`): the backdrop (render2d) and the scrolled area (aspect2d)
  with every element, as `MenuRegistry.show_menu` builds them. `menu_settings_scrolled_{0_5,1_0}` (depth 3 only) show the canvas
  and scroll-bar thumb at those scroll values, `menu_main_menu_hover_new_game` the highlighted button (scale x 1.1) and the info
  tooltip at mouse (-0.2, 0.1), `menu_game_setup_popup_open` the Game Type dropdown with its popup shown.
* **HUD** (`hud_*`): the nodes `hud.init()` creates, at several states: `hud_initial`, `hud_hint_shown` (the hint is shown by
  the first `update_hud`), `hud_help_open`, `hud_cue_*` (`update_cue` with four cue settings; `meta.cue`), `hud_log_*` (log window
  with 3 and with 10 messages, fades finished), `hud_ball_in_hand`, `hud_player_stats_active_2`.
* **Overlays** (`overlay_*`): one file per `TextOverlay` the modes build (arguments in `meta.args`, source in `meta.source`),
  the camera slot screens with slots 2 and 5 written (`overlay_cam_load_slots_2_5`, `overlay_cam_save_slots_2_5`), the game over
  screens (winner, tie) and the ShotViewer title.
* **Widgets** (`widgets_*`): DirectGui widgets as pooltool configures them (`MenuDropdown`, `MenuCheckbox`, `MenuInput`) and with
  Panda defaults, several per file side by side: frames (every relief x border width 0.1 and 0.02), labels and buttons (their four
  state definitions), option menu closed and with popups open (second item highlighted), check buttons, entries, scrolled frames
  (value 0 in full, values 0.25 / 0.5 / 1 at depth 3, a canvas that fits, Panda defaults).
* **Text** (`text_<font>.json`, four fonts: the three fonts of `ani/fonts` and Panda's built-in `default_font`, which pooltool
  leaves in the dropdown items, the check-box indicator, tooltips, slot buttons and the entry): case tables
  `{"in": {"text", "scale", "align"}, "out": {"left", "right", "bottom", "top", "bounds", "calc_width", "num_rows"}}` for every
  string the GUI shows (menus, settings, HUD, overlays, help rows) at scales 0.05, 0.07 and 1, left aligned, and for twelve probe
  strings at every scale used by the GUI and every alignment. `bounds` is the tight bounds of an `OnscreenText` at the origin of
  `aspect2d`. `meta.font_block` has the font metrics (line height, space advance, pixels per unit: LABTSECW is 90 because the menu
  sets it), `meta.advances` the extent of every Latin-1 character alone (columns in `meta.advances_columns`).
  `text_<font>_wrap_shadow.json`: word wrap at 4, 10, 20, 55 units in three alignments, and the shadowed `style=1` text of the game
  over screen.
* **Scenes** (`scene_<game>.json`): the whole `render` graph after `create_scene`, the hidden cue and `cue_avoid.init_collisions`
  (what `Game._enter_game` leaves before aim mode), for the default table of each game, seed 0 (`np.random.seed(0)` after
  `PYTHONHASHSEED=0`): `scene` with `table`, ball position/shadow nodes, camera fixation, cue nodes, collision planes; `room`
  and `floor` without their glTF interiors (those are in `scene_environment.json`, once); the lights; `meta.camera` has the camera
  and fixation numbers. `scene_<game>_aim.json` has only the cue stick and camera fixation subtrees after `change_mode(aim)`.
* `frame_rate_meter.json`: the properties of Panda's `FrameRateMeter` (it draws in its own display region, so it has no nodes).
* **Quirks seen while dumping**: pooltool's `BaseMenu` leaks hidden frames on every navigation (not dumped); `getTightBounds` of
  a PGItem is `None` (alignTo uses the item's frame); `HackNerdFontMono-Regular`, `LABTSECS` and `LABTSECW` report the empty
  font name; light order inside a `LightAttrib` differs between runs (sorted here); the extents of an empty `TextNode` are
  uninitialised memory.

## `upstream_tests/`

Every non-Python file under upstream `tests/` copied unchanged to the same relative path
(`ptmath/roots/data/*.npy` and C sources, `events/example_system.msgpack`, `evolution/event_based/test_data/*.msgpack`,
`ruleset/test_shots/*.msgpack`, the README of the root data). 28 files, 0.75 MB. The ptmath files are
byte-identical to the copies made by the ptmath work package.

## Known quirks and non-determinism

* **Run-to-run determinism: none found.** `oracle/check.py` runs the whole generator twice in separate
  processes and compares byte for byte (the two runs and the committed `fixtures/` were identical: 814 files,
three separate generator processes). The inputs
  of everything random are seeded: `random.seed`, `np.random.seed` (also controls `Ball.initial_orientation`)
  or `numpy.random.default_rng(crc32(name))` for the oracle's own case generation.
* **Cross-platform.** The numba code calls libm (`sin`, `cos`, `exp`, `arctan2`, `sqrt` ...). Linux and macOS may differ from
  Windows in the last bit or two. `oracle/check.py --approx` compares numbers with a relative tolerance instead of bytes
  (also meant for another numpy/numba build). The committed data is the Windows result.
* `scipy.optimize.toms748` is used by `stronge_compliant.slip_time_for_initial_stick` and
  `slip_time_for_stick`; a faithful port needs its own TOMS748.
* `quartic.solve` root order and the `ptmath.angle`/`arctan2` branch behaviour are visible in the tables: they
  must be reproduced as is.
* `fresh_next` equals the event of the real run in every one of the 12 321 checks, which includes the cache
  behaviour of the real simulation (cached times of untouched pairs are bit-equal to fresh ones).
* `Pocket.contains` is part of pocket state (see simulation); ball states never contain it.
* The first and last events of a simulation are `none` events; `system.t` and every `ball.state.t` are set
  to the event time at each event.
* In the `unit/detect/system_*` tables, balls may overlap cushions or be inside pockets (random scenes); the
  Python functions simply return what they compute.
