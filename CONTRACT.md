# The porting contract

This document is binding for every work package of pooltool_RUST. Together with
`CLAUDE.md`, `UPSTREAM.md` and the Python source at the pinned commit it is all a
package needs. Long tables are in appendices:

| Appendix | Content |
|---|---|
| [`port/modules.md`](port/modules.md) | A. every upstream file: lines, Rust file, owning package |
| [`port/keys.md`](port/keys.md) | B. key and mouse bindings, mode transitions |
| [`port/types.md`](port/types.md) | C. core data types, every field |
| [`port/settings.md`](port/settings.md) | D. settings, files, the carom settings |
| [`port/gui.md`](port/gui.md) | E. GUI architecture, module map, Panda3D to Bevy, HUD, menus, scene |
| [`port/packages.md`](port/packages.md) | F. work packages and waves |
| [`port/inventory/`](port/inventory) | the wave-0 inventories of the upstream source (a map; section 0.3 corrects them) |

## 0. Ground rules

### 0.1 Sources of truth, in order

1. The Python source of pooltool at commit `05297116` (pooltool-billiards 0.6.0).
   Extract it with `git archive 05297116` from a pooltool clone; nothing here
   replaces reading the file you port.
2. This contract (decisions, conventions, tolerances).
3. The oracle's reference data in `fixtures/` (produced by `oracle/`, see
   `fixtures/README.md`), generated on the reference platform (5.7).
4. The inventories in `port/inventory/` (helpful, not authoritative).

### 0.2 What "1:1" requires

Same behavior, same numbers (5), same files (6), same look and feel (8), for
everything listed in section 1. Upstream bugs are ported (12). Deviations are
only those in section 12.2, each a decision of the user or of this contract.

### 0.3 Corrections to the inventories

| Inventory statement | Correct | How verified |
|---|---|---|
| objects 12.2: unknown or missing keys in `general.yaml` are errors | Unknown keys are ignored; a missing key inside a category takes its default; only a missing category, a wrong type or an unknown enum value is an error | ran upstream with a scratch home (cattrs `forbid_extra_keys=False`) |
| physics 4.3: exact YAML text "not contractually important" | The text is fixed (section 4.4); the port writes it byte for byte | dumped `default_resolver()` with upstream |
| objects 10, rules Q-E1: rack randomness cannot be reproduced at all | The numpy stream (positions, orientations) can and must be reproduced; only the choice of an id among several allowed ids differs (5.5) | `random.choice` uses Python's generator, which is separate from numpy's |
| gui_ui 11.1, gui_scene 22 open questions | decided in section 12.2 (D3 to D6) and `port/gui.md` 1 | |
| physics 2.x root solvers "out of scope" | ported by the wave-0 package `ptmath` (`ptmath::roots`) | |

## 1. Scope

The port covers all 174 Python files (29114 lines) of `pooltool/` at the pin.
Every file, its line count, its Rust file and its package are in
`port/modules.md`. Summary:

| Area | Upstream files | Lines | Rust crate | Packages |
|---|---|---:|---|---|
| ptmath (vectors, roots) | `ptmath/**` (7 files) | 1452 | `pooltool::ptmath` | ptmath (wave 0) |
| base: `__init__.py`, constants, error, utils, serialize, config, game | 13 files | 1142 | `pooltool` | contract, C01, C03, C13, C31 |
| objects (balls, cue, table), without render modules | `objects/**` | 2748 | `pooltool::objects` | C07, C08, C09, C31 |
| events | `events/**` | 938 | `pooltool::events` | C12, C31 |
| system, without `render.py` | `system/**` | 760 | `pooltool::system` | C18, C31 |
| physics (evolve, resolve) | `physics/**` | 5914 | `pooltool::physics` | contract, C04, C06, C14-C17, C21, C31 |
| evolution (detect, simulate, continuize) | `evolution/**` | 3033 | `pooltool::evolution` | C04, C05, C18-C20, C22, C31 |
| layouts | `layouts.py` | 563 | `pooltool::layouts` | C11 |
| rulesets | `ruleset/**` | 2739 | `pooltool::ruleset` | C23-C26, C31 |
| AI | `ai/**` | 704 | `pooltool::ai` | C09, C10 |
| GUI: `ani/**`, the four `render.py`, `interact.py`, `main.py` | 52 files | 9121 | `pooltool_gui`, `run_pooltool` | G01-G20 |
| total | 174 files | 29114 | | |

(`physics/**` includes the 253 lines of `_plots.py`, which are not ported.)

Deliberately not ported (with the reason):

| Item | Reason |
|---|---|
| `physics/resolve/ball_cushion/mathavan_2010/_plots.py` | matplotlib development script, not on the library path |
| `utils.panda_path`, `utils.classproperty`, `ani.globals.require_showbase` | Panda3D path syntax and Python metaprogramming; Rust uses `std::path`, associated functions and the Bevy app |
| numba itself (`@jit`, `use_numba_cache`, the JIT warm-up simulation) | Rust is compiled; the numba semantics that matter are ported (5.1); D3 |
| `pdb.set_trace()` on key `i` | no debugger hook in a release program; D5 |
| `rich` panels of `utils.Run.table` | replaced by a plain-text table with the same rows; D11 |
| `__version__` from installed package metadata | `pooltool::VERSION = "0.6.0"` (the ported upstream version) |
| `tests/`, `docs/`, `sandbox/` of upstream | not part of the package; upstream tests are ported as Rust tests by the owning packages |
| asset authoring files (`.blend`, `.svg`, `.pptx`, `logo_hdri.exr`, `fabric_1k/README`) | not read at runtime |

Not in upstream and added by the port: the carom table models and their two
settings (D1), the release packaging for Windows, Linux and macOS, the
look-parity tool.

## 2. Conventions

### 2.1 Paths

`pooltool/a/b.py` becomes `crates/pooltool/src/a/b.rs`; `pooltool/a/__init__.py`
becomes `a/mod.rs`; `pooltool/ani/x.py` becomes `crates/pooltool_gui/src/x.rs`;
`pooltool/objects/*/render.py` and `system/render.py` go to the same relative
path in `pooltool_gui`. Leading underscores stay (`_utils.rs`, `_camera.rs`,
`_datatypes.rs`). One Python file maps to one Rust file, except the two splits
listed in `port/modules.md` (`objects/datatypes.py`, `ani/utils.py`). Files with
no Python original say so in their first doc line.

### 2.2 Names

* Modules, functions, methods, fields, parameters and locals keep the Python
  name; only CamelCase-to-snake_case of functions differs where Python uses
  capitals in a function name (`convert_2D_to_3D` → `convert_2d_to_3d`,
  `find_intersection_2D` → `find_intersection_2d`, `alignTo` → `align_to`).
  Upper-case field and variable names stay (`R`, `M`, `V0`, `I_m`, `A`, `B`).
* Classes keep their name (`FrictionalInelastic2D`, `StrongeCompliantLinear3D`).
* Module-level constants become `SCREAMING_SNAKE_CASE`
  (`constants.stationary` → `constants::STATIONARY`, `MAX_SOLVES`).
* Private Python names (`_resolve_ball_ball`) stay `pub(crate)` unless an
  upstream test or another module uses them; then `pub` with `#[doc(hidden)]`.
* `final` (a Rust keyword) is `final_` in Rust and `"final"` in files.

### 2.3 Enums

Every Python `StrEnum` is declared with `crate::str_enum!` (written by the
contract in `utils/strenum.rs`): explicit values exactly as they appear in
files, `value()`, `name()`, `from_value()` (Python's `ValueError` text), `ALL` in
declaration order, `Display` = value, `Ord` = string order (Python compares
`StrEnum`s as strings). Plain `int` enums (`CushionDirection`) are `i64`
constants.

### 2.4 Errors

`crate::error::{Error, Result}` (contract). Rule: a Rust function returns
`Result<T>` if its Python original can raise for some input: an explicit
`raise`, an `assert` whose condition depends on the input, a Python-float or
numba division or modulo by zero (5.1), a dict lookup that can fail
(`KeyError`), or a call to a function that returns `Result`. Otherwise it returns
`T`. The variant is the Python exception class and carries the Python message
text (format it like the f-string). `assert`s that only check what Rust's types
already guarantee are dropped. Tests compare `Error::python_name()` with the
oracle's `"error"` field. Panics are allowed only for states the Python code
cannot reach.

### 2.5 Dicts, sets and order

Every Python `dict` is a `crate::compat::IndexMap` (insertion order decides
tie-breaks: cushion order, collision cache order, `min()` over candidates, file
layout). Python `min()`/`max()` return the first extreme element: iterate in the
same order and replace only on strict `<`/`>`. A Python `set` that is only
tested for membership can be any set type; a Python `set` whose iteration order
is observable is an `IndexSet` and the place is listed in 12.2 D7 (Python's
order there depends on string hashing).

### 2.6 Optional and keyword arguments

Positional optional parameters become `Option<T>` (or explicit parameters with
the default documented). Groups of keyword-only optional parameters become an
options struct with `Default` equal to the Python defaults, named after the
function (`SimulateOptions`, `CueState`). A Python function whose argument can be
two different types (`at_pos(system_or_ball, pos)`) becomes two functions
(`at_pos_system`, `at_pos_ball`) plus the original name on the more common one.

### 2.7 Polymorphism and registries

* Resolver models (one Python class per model, registries keyed by the model
  enum): one struct per model and one enum per resolver slot whose variants are
  the models in registry order (`port/types.md` C.10). The enum delegates
  `model()`, `dim()`, `resolve(..)` and (de)serialization by `match`. The
  registries `ball_ball_models`, ... become `fn ball_ball_models() -> &'static [BallBallModel]`
  plus `BallBallStrategy::default_for(model)`.
* Python `Protocol`s and ABCs with several implementations used through one
  slot (`TableSpecs`, `Object`) become enums. Protocols that users implement
  (`AIPlayer`) and the rulesets become traits; rulesets are used as
  `Box<dyn Ruleset>` (`port/types.md` C.11). `super().method()` calls become calls of
  free functions holding the base behavior (`process_shot_base`).
* `get_ruleset(game, enforce_rules) -> fn() -> Box<dyn Ruleset>` (C31).
* `PottingConfig` callables are function pointers.

### 2.8 Copies, mutation, `inplace`

* `copy()` methods are ported with their exact semantics (`Ball::copy(drop_history)`,
  `Table::copy`, `System::copy`); everything also derives `Clone`. Where Python
  shares an immutable object between copies (ball params, ballset, event
  agents), a deep clone is equivalent.
* Python's `resolve(..., inplace=False)` copies, `inplace=True` mutates. Rust
  resolvers take `&mut` and mutate; a caller that needs the non-inplace form
  clones first. `simulate(shot, inplace)` keeps its flag (returns the system).
* Python views (`ball.xyz` is a view of `state.rvw[0]`; `BallHistory[i].rvw` a
  view of the history) become copies; code that writes through a view in Python
  writes the field directly in Rust (`ball.state.rvw[0] = ..`). A search of the
  upstream source finds no write through `history[i].rvw`, `xyz`, `vel` or `avel`;
  report any path that writes through a view.

### 2.9 Lints

`crates/pooltool/src/lib.rs` allows, crate-wide: `non_snake_case`,
`clippy::too_many_arguments`, `clippy::needless_range_loop`,
`clippy::upper_case_acronyms`, `clippy::excessive_precision` (never shorten a
numeric literal), `clippy::neg_multiply`, `clippy::type_complexity`,
`clippy::module_inception`. G01 puts the same block into `pooltool_gui`. Do not
rewrite arithmetic to please any other lint: if a lint wants to change the
operation order (`suboptimal_flops`, `manual_*` rewrites of float math), allow it
locally with a comment `// operation order of the Python original`.

### 2.10 Dependencies

The core crate's dependencies are declared once (`indexmap`, `serde_json` for
the testkit, `num-complex` by ptmath; `memory-stats` added by C01). JSON,
msgpack, YAML and textwrap are implemented in `compat` (6) because their Python
behavior (bare NaN, Python float repr, msgpack_numpy, PyYAML layout) is part of
the file format. The GUI's dependencies are added once by G01 (`port/gui.md` 2).
Nothing else edits a `Cargo.toml` unless its package row says so.

### 2.11 Global state and side effects

Python module globals become: constants (`const`), lazily built read-only data
(`std::sync::LazyLock`), or fields of the GUI's `Global` resource (`multisystem`,
`visual`, `cam`, `mouse`, `hud`, `cue_avoid`, `settings`). Upstream's import-time
side effects (creating `~/.config/pooltool`, writing `general.yaml` and the
resolver YAMLs, `DEFAULT_ENGINE`, applying Panda settings) happen lazily on first
use (D2, D9). The config directory is `config::paths::config_dir()`
(`$POOLTOOL_RUST_CONFIG_DIR` or `~/.config/pooltool_rust`); tests call
`testkit::isolate_config()` first. No code and no test ever writes into a
`pooltool` config directory of the user.

### 2.12 Threads

`System`, `Ball`, `Table`, `Cue`, `Event`, `Resolver`, `SimulationEngine` are
`Send + Sync` (no `Rc`, no `RefCell`): the GUI simulates on a worker thread.
The numpy and Python random generators are process-global behind a `Mutex`, as
in Python.

### 2.13 Assets

`crate::assets` (C01) finds the asset root: `$POOLTOOL_RUST_ASSETS`, else
`<exe dir>/assets`, else `<exe dir>/../Resources/assets` (macOS `.app`), else
`<repo>/assets` (compile-time `CARGO_MANIFEST_DIR/../../assets`). `model_dir()` =
`<root>/models`, `logo_dir()` = `<root>/logo`, `font_dir()` = `<root>/fonts`,
`camera_states_dir()` = `<root>/camera_states`. It replaces `ani.constants.model_dir`
in the core (ball sets, table models).

## 3. Core data types

Every field of every core type, with defaults and Rust types, is in
`port/types.md`. The contract has written the leaf types that every package
needs at once: `constants.rs` (motion states, `EPS`, `MIN_DIST`, sets),
`error.rs` (`Error`, `Result`), `utils/strenum.rs` (`str_enum!`),
`game/datatypes.rs` (`GameType`), `physics/dimensionality.rs` (`Dim`,
`SKIP_DIMENSION`) and `physics/resolve/models.rs` (the eight model enums).
Vectors are `[f64; 3]`, `rvw` is `[[f64; 3]; 3]`, motion states are
`constants::MotionState` (`i64`).

## 4. Physics

### 4.1 Slots, models and dimensionality

| Slot (`Resolver` field) | Models in registry order (enum values) | `dim` |
|---|---|---|
| `ball_ball` | `frictionless_elastic`, `frictional_mathavan`, `frictional_inelastic_2d`, `frictional_inelastic_3d` | two, two, two, three |
| (ball-ball friction, nested) | `average`, `alciatore` | none |
| `ball_linear_cushion` | `mathavan_2010`, `han_2005`, `impulse_frictional_inelastic_2d`, `impulse_frictional_inelastic_3d`, `stronge_compliant_2d`, `stronge_compliant_3d`, `unrealistic` | two, two, two, three, two, three, two |
| `ball_circular_cushion` | same seven | same |
| `ball_pocket` | `canonical` | both |
| `stick_ball` | `instantaneous_point_2d`, `instantaneous_point_3d` | both, three |
| `ball_table` | `frictionless_inelastic`, `frictional_inelastic` | none (skipped) |
| `ball_off_table` | `freeze` | none (skipped) |
| `transition` | `canonical` | both |

Note the registry order of `ball_ball` differs from the enum order in
`models.rs`; the slot enum follows the registry. Parameters and class defaults:
`port/inventory/physics.md` 0.2 (Mathavan cushion class defaults `max_steps =
1000`, `delta_p = 0.001`; Stronge class default `omega_ratio = 1.7`; Alciatore
`a = 9.951e-3, b = 0.108, c = 1.088`; Mathavan ball-ball `num_iterations = 1000`;
table models `min_bounce_height = 0.005`; Unrealistic `restitution = false`;
instantaneous point `english_throttle = squirt_throttle = 1.0`).

`SimulationEngine::new(is_3d, resolver)` validates every slot except
`SKIP_DIMENSION` (`ValueError` when `dim` is not the required one or `both`);
the nested friction strategy is not checked. Quirk Q-Y1:
`SimulationEngine { is_3d: true, ..Default }` takes the 2D default resolver and
fails validation, as upstream.

### 4.2 Defaults

`Resolver::default_resolver()` (2D) and `default_resolver_3d()`, `VERSION = 14`:

| Slot | 2D | 3D |
|---|---|---|
| ball_ball | `FrictionalInelastic2D { friction: Alciatore { a: 0.009951, b: 0.108, c: 1.088 } }` | `FrictionalInelastic3D` (same friction) |
| ball_linear_cushion | `StrongeCompliantLinear2D { omega_ratio: 1.8 }` | `StrongeCompliantLinear3D { omega_ratio: 1.8 }` |
| ball_circular_cushion | `StrongeCompliantCircular2D { omega_ratio: 1.8 }` | `StrongeCompliantCircular3D { omega_ratio: 1.8 }` |
| ball_pocket | `CanonicalBallPocket` | same |
| stick_ball | `InstantaneousPoint2D { 1.0, 1.0 }` | `InstantaneousPoint3D { 1.0, 1.0 }` |
| ball_table | `FrictionalInelasticTable { min_bounce_height: 0.005 }` | same |
| ball_off_table | `FreezeOffTable` | same |
| transition | `CanonicalTransition` | same |
| version | 14 | 14 |

### 4.3 How users select models

As in pooltool: by editing `<config dir>/physics/resolver.yaml` (2D engine) or
`resolver_3d.yaml` (3D engine, used when the gameplay setting "3D Physics" is
on). `Resolver::default(is_3d)` = `_load_or_reset(path, factory)`: a missing file
is written from the factory; a file that fails to structure is moved to
`.<name>` (same directory), a red message is printed through `utils::Run`, and
the default is written; a file whose `version` is not 14 (or missing) is moved to
`.<name>` with a yellow message and replaced by the default. A file without a
`model` key in a slot fails with `KeyError` outside that handler (quirk Q-Y15,
ported). Library users can also pass a `Resolver` to `SimulationEngine::new`.
`display_models()` prints every registry (not the friction models, quirk Q-Y20)
in the format of `physics/resolve/__init__.py` with `file=` showing the Rust
source path of the model.

### 4.4 Resolver YAML (exact text)

Written by C21 through `compat::yaml` with `sort_keys=False` semantics; keys in
field order, each strategy's parameters, then `model`, then `dim` (where the
class has one; `_cattrs_include_init_false=True`). The 2D default, byte for byte
(as written by upstream):

```yaml
ball_ball:
  friction:
    a: 0.009951
    b: 0.108
    c: 1.088
    model: alciatore
  model: frictional_inelastic_2d
  dim: two
ball_linear_cushion:
  omega_ratio: 1.8
  model: stronge_compliant_2d
  dim: two
ball_circular_cushion:
  omega_ratio: 1.8
  model: stronge_compliant_2d
  dim: two
ball_pocket:
  model: canonical
  dim: both
stick_ball:
  english_throttle: 1.0
  squirt_throttle: 1.0
  model: instantaneous_point_2d
  dim: both
ball_table:
  min_bounce_height: 0.005
  model: frictional_inelastic
ball_off_table:
  model: freeze
transition:
  model: canonical
  dim: both
version: 14
```

Reading dispatches on `model` and ignores `dim`.

### 4.5 Evolve, detect, simulate

The structure is upstream's, function for function (inventory physics 1-3):

* `physics::evolve::evolve_ball_motion(state, rvw, R, m, u_s, u_sp, u_r, g, t) -> (Rvw, MotionState)`
  copies first, falls through sliding → rolling → spinning → stationary within
  one call, uses `>=` against the transition times.
* `EventDetector::get_next_event(shot, transition_cache, collision_cache)`
  evaluates candidates in the order stick-ball (only at `shot.t == 0.0`),
  transitions, linear cushions, circular cushions, pockets, ball-ball, and for
  3D ball-table and ball-off-table; takes the minimum time; breaks exact ties by
  `(tier, -energy)` (`_get_event_priority`), first candidate wins full ties.
* `CollisionCache` stores times keyed by event type and id tuple and is
  invalidated per event; `TransitionCache` holds the next transition per ball.
* `simulate(shot, SimulateOptions { engine, inplace, continuous, dt, t_final, include, max_events })`
  is the `_SimulationState` loop: detect, evolve every ball by `dt` keeping the
  old motion state, resolve if the type is in `include`, record history, stop on
  `inf`, `t_final` or `max_events` (strict `>`: quirk Q-Y4), update caches.
  `engine = None` uses the lazily built default engine (D9).
* `Resolver::resolve(shot, event)`: snapshot initial agents, dispatch by event
  type, set `state.t = event.time` for collisions (not for transitions),
  `_verify_ball_height` (`SimulateError` for underground or floating balls),
  snapshot final agents (balls and pockets only).

### 4.6 Continuize, interpolate, vectorize

`continuize(system, dt = 0.01, inplace)` fills `history_cts` per ball with
`_continuize_states`: `num_uniform = int((ts[-1] - ts[0]) // dt) + 1` using
Python float floor division (5.3), grid times `ts[0] + n*dt` (multiplied, not
accumulated), the last state appended exactly. `interpolate_ball_states(ball,
timestamps, extrapolate)` uses `searchsorted(side="right") - 1` and the exact-match
tolerance `|ts[idx] - t| < 1e-10`. `BallHistory::vectorize` / `from_vectorization`
are the msgpack form of a history (6.2).

## 5. Numeric rules

### 5.1 Arithmetic

* All floating point is `f64`, in the same operation order as the Python
  expression or the numba-compiled function, left to right as Python evaluates.
  Do not factor, reorder, hoist, simplify or fuse. `a / b / c` is
  `(a / b) / c`; `2/5*m*R**2` is `((2.0/5.0)*m)*R²` with `R²` computed by the
  power rule below; a constant expression such as `2/5` is evaluated at run time
  in the same place, not folded into a different literal.
* Powers: inside numba functions and for numpy arrays, `x**2` is `x*x`,
  `x**3` is `x*(x*x)`, `x**4` is `(x*x)*(x*x)` (numba's exponentiation by
  squaring for integer literal exponents; numpy's `square` fast path). In plain
  Python code a float `x**2` calls the C library's `pow(x, 2.0)`: use
  `x.powf(2.0)`. `x**0.5` is `x.powf(0.5)`, not `sqrt`. Never use `powi`.
* Division and modulo by zero: Python floats and numba scalars raise
  `ZeroDivisionError` (`Error::ZeroDivision` with the Python message; tests
  compare the class only); numpy arrays and numpy scalars (`np.float64`)
  give inf/NaN silently. Know which one the Python operand is.
* Python `%` on floats, `//`, `round()` (banker's rounding), `int()` (truncation),
  `math.floor/ceil`, and `float.__repr__` are in `compat::python` (C01); never
  use Rust's `%` or `round()` for them.
* No fast-math anywhere upstream (no `fastmath=True`, no `parallel=True`): Rust
  never uses `mul_add` or reassociation, except in `ptmath::compat::blas`, which
  reproduces OpenBLAS's fused kernels behind `np.dot`.
* `np.dot`, `@` and `np.linalg.norm` go through OpenBLAS: use
  `ptmath::compat::blas` (`ddot`, `dgemv_3x3`, `dgemm_3x3`) exactly where Python
  calls them; explicit Python sums (`a[0]*b[0] + a[1]*b[1] + ...`) are plain
  arithmetic.
* `math.sin/cos/tan/asin/acos/atan/atan2/exp/log/hypot` and the numpy
  equivalents on scalars are the platform C library in Python; use the `f64`
  methods of Rust's `std`, which call the same library (5.7).
* numba complex arithmetic (`*`, `/`, `sqrt`, `abs`) is in
  `ptmath::compat::numba`; `num_complex`'s own operators are not used for these.

### 5.2 Replacement table (numpy, scipy, stdlib)

| Python | Rust | Owner |
|---|---|---|
| `np.array`, slicing, `.copy()`, `.T` | arrays and loops | everyone |
| `np.dot`, `@`, `np.linalg.norm` | `ptmath::compat::blas` | ptmath |
| `np.cross` (3-vectors) | `ptmath::utils::cross` (same formula as numpy: `a1*b2 - a2*b1`, ...) | ptmath |
| `np.sum` of a 1-D float array | fewer than 8 elements: `((a0 + a1) + a2) + ...`; 8 to 128 elements: numpy's pairwise kernel (8 running sums `r[j] += a[i+j]` over blocks of 8, combined as `((r0+r1)+(r2+r3))+((r4+r5)+(r6+r7))`, then the remaining elements added one by one); both verified on numpy 2.3.5 | everyone |
| `np.abs`, `np.sqrt`, `np.sign`, `np.square`, `np.minimum`, `np.isnan`, `np.isfinite` | `f64` methods (`np.sign(0.0) = 0.0`, `np.sign(NaN) = NaN`) | everyone |
| `np.isclose(a, b)`, `np.allclose` (rtol 1e-5, atol 1e-8, `|a-b| <= atol + rtol*|b|`, inf handling) | `compat::numpy::{isclose, allclose}` | C02 |
| `np.arange(start, stop, step)` (float) | `compat::numpy::arange`: length `ceil((stop-start)/step)`, element `i` = `start + i*delta` with `delta = (start + step) - start` (numpy's fill; verified on numpy 2.3.5: `start + i*step` differs in about 1 of 3 elements) | C02 |
| `np.linspace` | `compat::numpy::linspace` (numpy's `step = (stop-start)/div`, `y = arange(0, num)*step + start`, last element set to `stop`) | C02 |
| `np.searchsorted`, `np.diff`, `np.argmax`, `np.array_equal(equal_nan)`, `np.all/any` | `compat::numpy` | C02 |
| `np.linalg.det` (2x2) | `compat::numpy::det2`: LAPACK `getrf` (partial pivoting, multiplier `c * (1/a)`, `u22 = d - l*b`, sign by swap); tolerance exception in 5.6 | C02 |
| `scipy.optimize.toms748` (xtol 2e-12, rtol 4*eps, maxiter 100, k 1) | `compat::scipy::toms748`: port of scipy 1.18.1 `TOMS748Solver` (pure Python in `scipy/optimize/_zeros_py.py`), same iterations, `ValueError` when `f(a)*f(b) > 0`, `RuntimeError` on non-convergence | C02 |
| `scipy.spatial.transform.Rotation` | `ptmath::compat::rotation` | ptmath |
| `math.degrees(x)` | `x * (180.0 / PI)` (CPython's definition); `np.degrees`/`rad2deg` = `x * (180.0/PI)` too; `x * 180 / np.pi` stays as written | everyone |
| `float(x) % y`, `//`, `round`, `int`, `repr`, `f"{x:.2f}"` | `compat::python` (`format!("{:.2}")` matches Python's `.2f`) | C01 |
| `textwrap.fill` | `compat::python::textwrap_fill` (break_long_words, break_on_hyphens, whitespace handling of CPython 3.13) | C01 |
| `collections.Counter` | `compat::python::Counter` (port/types.md C.11) | C01 |
| `random.seed(int)`, `random.random()`, `random.choice` | `compat::py_random` (MT19937, CPython `init_by_array` seeding, `_randbelow` via `getrandbits`) | C02 |
| `np.random.seed`, `np.random.rand`, `np.random.uniform(lo, hi)` | `ptmath::compat::random` (legacy `RandomState`); `uniform` = `lo + (hi - lo) * rand()` | ptmath |
| `bisect.bisect_right` | `slice::partition_point(|x| *x <= t)` | everyone |
| `datetime.now(utc).astimezone()`, `time.time()` | `std::time` (only in logs; never compared in tests) | C01 |

### 5.3 Numba-specific semantics

`@jit(nopython=True)` functions keep Python semantics: integer division and
modulo of scalars raise on zero, `int(x)` truncates, `max/min` of floats follow
`ptmath::compat::numba::max`, `assert` raises `AssertionError`. `np.empty`
arrays are fully overwritten before use in every upstream function (verify per
function; if a path reads an unwritten element, report it).

### 5.4 Root solving

Only these solvers exist (all ported by ptmath, `ptmath::roots`):
`quartic::solve` (Algorithm 1010, Orellana and De Michele, returns 4 complex
roots, highest power first) and `quadratic::solve` (closed form; the linear case
returns `[-c/b, NaN]`, all-zero returns `[NaN, NaN]`). Realness:
`is_real_number(root, ABS_OR_REL_CUTOFF = 1e-3, RTOL = 1e-3, ATOL = 1e-9)`.
Callers switch to the quadratic when the leading quartic coefficient is exactly
`0.0`. Which detector uses which solver and which root it selects: inventory
physics 0.3. The only other iterative solvers are `toms748` (Stronge slip times),
the Mathavan step loops, the torus enclosing-quadric iteration
(`MAX_SOLVES = 80`), `solve_transcendental` (bisection, `ai.aim`) and the Newton
iteration of the circular cushion `make_kiss` (`NEWTON_MAX_ITER = 10`).

### 5.5 Randomness

Decision: the port reproduces numpy's legacy global stream and Python's global
`random` stream exactly, call for call, and draws at the same places in the same
order as upstream; it does not reproduce Python's hash-dependent set order.

* Draws: `BallOrientation::random()` (4 numbers, every time a `Ball` is built
  without an orientation), `layouts::_wiggle` (2), `System::randomize_positions`
  (`uniform` x, then y, per ball and try), `CameraState::random`,
  `BallRender::randomize_orientation` (GUI) through `ptmath::compat::random`;
  `random.choice` in `generate_layout` through `compat::py_random`.
* `generate_layout(seed = Some(n))` seeds both generators like upstream
  (`random.seed(n); np.random.seed(n)`). Without a seed, the generators seed
  themselves from entropy (unseeded upstream calls such as `get_rack` stay
  unseeded).
* `random.choice(list(remaining))`: Python's list order is the iteration order
  of a `set` of strings, which depends on string hashing (`PYTHONHASHSEED`). The
  port uses `remaining` sorted by string order (D7). Consequence for tests of
  seeded racks: every blueprint entry's position and every ball's orientation
  match the oracle exactly; the ball id at a position matches whenever only one
  id was allowed there, otherwise only the set of ids per group is compared.
* Python's `random.choice` draws through `_randbelow(n)` (`getrandbits(k)` with
  rejection); `compat::py_random` reproduces this so that the Python stream stays
  aligned for later draws.

### 5.6 Tolerances and parity tests (the only table of numbers)

The reference platform is Windows on x86-64 (5.7). `pooltool::testkit::tol`
implements this table; tests name a class, never a number.

| Class | Reference platform | Linux, macOS | Used for |
|---|---|---|---|
| `Exact` | bit equality (NaN = NaN, +0 = -0) | same | integers, strings, enums, event types, agent ids, motion states, counts, booleans; floats computed with `+ - * / sqrt` only (geometry of tables, params, layouts positions, file round trips) |
| `Unit` | bit equality | 4 ulp, or 1e-14 absolute | one call of a ported kernel with at most a few libm calls on the path (ptmath, physics utils, quartic coefficients, one simple resolver call, one Stronge function, aim/pot, `as_quaternion`, off-table tail) |
| `Chain` | bit equality | 4 ulp, or 1e-11 relative to max(1, |expected|) | one call whose result goes through a chain of libm calls and cancelling sums, so that the last bits of every link add up: `evolve_*` of a moving ball, the Han 2005 and cue-strike resolvers, the stick-ball models, table geometry built from angles (cushion lines, jaw arcs, `lx`/`l0` slopes) |
| `Iter` | bit equality | 1e-9 relative to max(1, |expected|) | iterative numerics and root finding: quartic/quadratic roots and every detector time computed from them (ball-ball, ball-cushion, ball-pocket), TOMS748, Mathavan loops, torus iteration, Newton `make_kiss`, `solve_transcendental` |
| `Step` | bit equality | 1e-9 relative to max(1, |expected|) | stepwise parity (below) |
| `Shot` | bit equality | 1e-6 relative to max(1, |expected|) | full shots (below) |
| `GuiF32` | 1e-5 relative to max(1, |expected|) | same | GUI numbers that pass through f32 node transforms: camera, NodePath positions, widget and text bounds, HUD positions |
| `Close { rtol: 0, atol: 1e-12 }` | same on all | same | `ai::pot::core::angle_between_vectors` (degrees) and functions built on it, because of LAPACK `getrf` in `np.linalg.det` (the only exception; widen nothing else without a contract change) |
| `Image` | mean absolute difference <= 2.0 (of 255, all channels), 99th percentile of per-pixel max channel difference <= 32, no 64x64 tile with mean > 8 | not run | look-parity screenshots (10.3) |

Parity tests:

* **Unit**: every case of the fixture table, inputs as recorded, outputs or the
  Python exception class compared with the class of the row above.
* **Stepwise parity** (C22, C28): for each simulation fixture and each event
  index k, build the system from the shot's input with every ball set to
  `states[k]` and `t = events[k].time`, with fresh caches, and follow the
  procedure of `fixtures/README.md` ("simulation"): the detected next event equals
  `fresh_next[k]` (type and ids `Exact`, time `Step`); evolving every ball to its
  time gives the agents' `initial` states; resolving it gives the agents' `final`
  states and `states[k+1]` (`Step`). The oracle reproduces all 12 321 checks bit
  for bit with pooltool itself. This tests every event independently of earlier
  divergence.
* **Full shots** (C28): run the whole shot from the initial state. On the
  reference platform: identical event list (types, agents, times bitwise) and
  identical final states. On other platforms: identical event types and agents
  up to the first event whose time differs by more than `Shot`; the test reports
  the index; shots that the oracle marks `"chaotic"` in `simulation/index.json`
  (event sequence changes under a 1-ulp input perturbation) are only checked up
  to that index on any platform. C28 asks the oracle owner for the flag if it is
  missing.

Platform exceptions. Everything below applies only where
`REFERENCE_PLATFORM` is false; on Windows x86-64 each of these tests is as
strict as before (bit equality). The numbers live in `testkit::tol` and
`testkit::fixtures`; a test calls the helper named in the second column.

| Test, table | Helper | Why | What is still checked |
|---|---|---|---|
| `c04` `fixture_evolve_*` | `Chain` | positions and velocities pass through `sin`, `cos` and products with the time; 8 ulp seen on values near 15 | every output within 4 ulp or 1e-11 relative |
| `c08` `check_table` (`tables_from_specs`, `table_set_cushion_height`, `table_ops`, `tables.json`) | `Chain` | cushion lines and jaw arcs are built from angles; `lx = -dy/dx` of two points that differ by one ulp changes by 1.6e-14 on values near 1.4 | key order, ids, directions and `Exact` fields unchanged; floats within `Chain` |
| `c08` `table_files_round_trip_and_match_the_prebuilt_tables` | `check_value_trees` | the prebuilt table is compared with the file by `==`, which is bitwise | the two tables as file trees: structure, keys, integers and strings exact, floats within `Chain` |
| `c08` normals of a segment at a probe point (`cushion_get_normal_xy`, `cushion_get_normal_3d`, `circular_cushion_nearest_nose_point`, `geometry_methods`) | `check_direction` and a sign rule | a normal is the direction of a difference (`xyz - p1` minus its component along the axis, `xyz - center`, `side >= 0`). The fixtures probe points that lie on the cushion line or on the axis of a jaw arc on purpose; there the difference is zero (the oracle's NaN) or rounding noise, and a last-bit change of the geometry turns it into any direction or the other sign. 480 linear 3D, 352 circular and 712 linear 2D cases of the 2186 of `geometry_methods` are of this kind (counted on the reference platform with `geometry_noise`; the cases that failed on Linux and macOS are all among them) | the length of the difference and the noise of the geometry (`geometry_noise`, 1e-13 relative to the coordinate size) give the direction uncertainty `k`; with `k < 0.01` every component is within `Chain` plus `16 k`; beyond that the vector must be NaN or of unit length (3D, circular 2D) or equal to the oracle's normal or its negative (linear 2D, `|side|` within the noise) |
| `c15`, `c21` `fixture_ball_*_cushion_models`, `*_slot_enum_matches_the_unit_tables`, `han2005` | `Chain` for `han_2005`; sensitivity witness for Mathavan and Stronge | the Han resolver is one chain of trigonometric calls (up to 8.5e-14 seen on values of 12); the other models iterate (below). The loops now run all tables and report them together instead of stopping at the first table with a failure | as in the rows above and below |
| `c16` Mathavan loops (`compression_phase`, `restitution_phase`, `solve`, `solve_paper`, the four cushion tables, `edge_cases`) and the same models in `c15`/`c21` | sensitivity witness | the Euler loop stops on a crossing test (`vy_next <= 0`, then 8 halvings), and its slip angle flips when the slip speed passes zero. One ulp in one input moves the result by up to a step of the integration (measured on `compression_phase` case 87: 0 to 1.2e-3 for 1-2 ulp moves of any one input; the CI deviation was 1.7e-5). Linux and macOS agree with each other and differ from the oracle by 2e-6 to 1e-3 on 6 table cases (macOS on 10) | see "sensitivity witness" below |
| `c17` `cue_strike`, `stick_ball_*` | `Chain` | `sin`, `cos`, `atan2` and cancelling sums; 1.8e-14 on a value of 22, 5e-14 against an expected 0 | `v`, `w`, `rvw` within `Chain`; ids, motion state and `t` exact |
| `c18` `system_example_matches_the_oracle_files` | `check_value_trees` | `System.example()` builds a table whose geometry is off in the last bit (`-0.00483107932176755` against `-0.0048310793217675495`); the files then differ in length | JSON and msgpack parsed and compared node by node, floats within `Chain`; the load of the oracle file against the built system the same way |
| `c19`, `c20` detector times (`ball_ball_collision_time*`, `ball_linear_cushion_segment_collision_time`, `get_next_*_event`) | `Iter` (was `Unit`) | a detector time is a root of a quartic or quadratic; near a double root the root moves by far more than an ulp when a coefficient moves by one (1.4e-12 and 5e-13 relative seen, 3.6e-11 absolute at t = 72). Event types and ids stay `Exact` | time within 1e-9 relative |
| `c02` `scipy_toms748_matches_scipy` | `count_within` | the stopping test of the bracket sits on a threshold that one ulp of a libm result in the test function moves: function calls 9 against 11 and 11 against 10 seen | root within `Iter`, flag exact, iterations within 1, function calls within 3 |
| `c05` `quirk_arc_intervals_degenerate_spans` (path along the start ray, span 4) | tie rule | the path touches the complement wedge for one ulp of time (`0.1` against `0.10000000000000002`); whether that sliver is empty depends on the last bit of `sin`/`cos` of the end ray | the oracle's two intervals, or the whole line when the two ends are within 4 ulp (checked by the test) |
| `pooltool_gui` `panda::clock::tests::limiter_holds_the_frame_rate`, `g01` `frame_limiter_holds_45_and_5_fps_through_the_frame_system` | simulated clock | these tests slept in real time and failed on a slow macOS runner (23 and 18 fps against 45) | on a `Clock::manual()` (whose `sleep_until` advances its time) the frame rate is exact to 1e-9 on every platform; the real-time twins (`limiter_sleeps_in_real_time`, `frame_limiter_sleeps_in_real_time_through_the_frame_system`) keep the 10 % band on the reference platform and elsewhere demand only that the limiter is not faster than 1.1 times the rate |

Sensitivity witness (`testkit::fixtures::agrees_given_sensitivity`). For a
case whose kernel sits on a threshold, a mismatch under `Iter` is accepted off
the reference platform when the case shows the same spread itself. The test
moves every float of the case's input, one at a time, by 1 and 2 ulp in both
directions and reruns the kernel. The largest change of any output, relative
to max(1, |output|), is the sensitivity `r` of the case. An output is accepted
if it is within `Iter` of the oracle's value or within `4 * r * max(1,
|expected|)`. A case whose kernel is not sensitive has `r` at rounding size
and is held to `Iter`. The witness runs only after a plain mismatch, never on
the reference platform, and replaces nothing there. Reason: the platform
difference of such a case is a one-ulp change inside a libm function, and a
one-ulp change of an input is the same kind of perturbation of the same
discontinuous map. It is the unit-level counterpart of the `"chaotic"` flag of
full shots (5.6, "Full shots").

### 5.7 Platforms and libm

Python's numpy and numba and Rust's `std` call the platform C library for
transcendental functions (UCRT on Windows, glibc on Linux, Apple's libm on
macOS). The fixtures come from Windows 11 x86-64 without AVX-512 (numpy uses
its SIMD SVML kernels only on AVX-512 machines; on others it calls the C
library), so Rust on Windows x86-64 reproduces them bit for bit. Fixtures must
only be regenerated on such a machine (`fixtures/meta.json` records the CPU).
On Linux and macOS, results may differ in the last bit of a transcendental
function and, through iteration, slightly more; the fallback columns of 5.6 cover
this. The port does not use a portable libm crate, because that would lose
bit-equality on the reference platform.

## 6. File formats

The port reads every file pooltool writes and writes files pooltool reads; for
the formats marked "bytes" it writes the same bytes.

| File | Written by | Format | Must match | Owner |
|---|---|---|---|---|
| System, MultiSystem `.json` | `System.save`, `MultiSystem.save` | JSON, cattrs layout | bytes | C03, C18 |
| System, MultiSystem `.msgpack` | same | msgpack + msgpack_numpy | bytes | C03, C18 |
| `general.yaml` | settings | YAML (PyYAML dump) | bytes | C03, C13 |
| `physics/resolver.yaml`, `resolver_3d.yaml` | resolver | YAML | bytes (4.4) | C03, C21 |
| camera states `.json` | `CameraState.to_json` | JSON | bytes | G06 |
| `conversion.json` of a ball set | (asset) | JSON `{str: str}` | read | C07 |
| snapshot sequences (`simulate_with_snapshots`) | introspection | JSON or msgpack by suffix; `CollisionCache` JSON hook `{"times": {type: {"id1|id2": t}}}` | read and write | C22 |
| image stacks | `ani.image.io` | zip of `shot_000000.png`..., `.npy`, gzip raw, HDF5 dataset `images` | decoded pixels equal (13 Q3 for HDF5) | G17 |
| GIF | `ani.image.utils.gif` | GIF (Pillow) | decoded frames close; bytes not required (D13) | G17 |

### 6.1 JSON (`compat::json`, C03)

`json.dump(obj, fp, indent=2)` with defaults: `ensure_ascii=True` (non-ASCII as
`\uXXXX`), separators `","` + newline and `": "`, `allow_nan=True` (bare `NaN`,
`Infinity`, `-Infinity`), floats as Python `repr` (`compat::python::float_repr`:
`1.0`, `1e-05`, `1e+16`, `0.1`), ints without `.0`, no trailing newline. Empty
lists `[]`, empty dicts `{}`. The reader accepts standard JSON plus bare
`NaN`/`Infinity`/`-Infinity` and keeps key order. Python `int` vs `float` is
part of the format: every field writes the type Python writes (`s`, `direction`
are ints; `t`, positions and params are floats).

### 6.2 msgpack (`compat::msgpack`, C03)

`msgpack.packb(obj, default=msgpack_numpy.encode)` with msgpack 1.x defaults
(`use_bin_type=True`): `str` as str (fixstr/str8/16/32), `bytes` as bin, Python
floats always float64, ints in the smallest form, lists and tuples as arrays,
dicts as maps in insertion order, `None` nil. A numpy array becomes the map
`{b"nd": True, b"type": "<f8", b"kind": b"", b"shape": [..], b"data": <raw little-endian bytes>}`
(keys are **bin**, the `type` value is a **str**, `kind` is bin, `shape` an
array). A numpy scalar would become `{b"nd": False, b"type": "<f8", b"data": ..}`
(none occurs in pooltool's files). `BallHistory` is `[rvws (N,3,3), ss (N,), ts (N,)]`
as three arrays, or nil when empty; positions, `p1`, `p2`, `center` and `rvw` are
arrays; `Pocket.contains` a list. Decoding: `unpackb(raw=False)`, msgpack_numpy
maps become arrays.

### 6.3 Layout of a System (both formats)

Keys and order: `cue, table, balls, t, events`; full field lists in
`port/types.md` and observed files in `fixtures/serialization/`. Agent
`initial`/`final` carry full objects (balls without history); on reading, `final`
is kept only for ball and pocket agents (quirk Q-O2). `MultiSystem` is
`{"multisystem": [System, ...]}`; `active_index` is not written and is `None`
after loading (Q-O20).

### 6.4 YAML (`compat::yaml`, C03)

Writer: PyYAML `yaml.dump(data, sort_keys=False)` defaults: block style,
two-space indentation, `key: value`, booleans `true`/`false`, `null`, ints
plain, floats as `repr(x).lower()` with `.0` inserted before an exponent when
there is no dot (`1e-05` → `1.0e-05`), `.inf`, `-.inf`, `.nan`; strings plain
unless PyYAML's `analyze_scalar` requires quotes (then single quotes). Port
`analyze_scalar`/`choose_scalar_style` for the scalars that occur. Reader:
`yaml.safe_load` semantics (YAML 1.1 resolvers: `true/false/yes/no/on/off`,
`null/~`, ints, floats incl. `.inf/.nan`) for block and flow mappings and
sequences, plain and quoted scalars, comments.

## 7. Settings

### 7.1 Decision: where the port keeps its files

`~/.config/pooltool_rust/` (the home directory on every OS, as pooltool uses
`~/.config/pooltool`), overridable with `$POOLTOOL_RUST_CONFIG_DIR`. Same file
names and layouts as pooltool (`general.yaml`, `physics/resolver.yaml`,
`physics/resolver_3d.yaml`), so a user can copy pooltool's files over. The port
never writes into pooltool's directory: Python would drop the carom keys when it
rewrites `general.yaml`, and other pooltool installations share that directory
(D2, open question 13 Q1).

### 7.2 Every setting

`port/settings.md`: all graphics, gameplay and system settings with default,
display name, description, display type and effect; the default file text; the
reading rules; the two new carom settings (`graphics.table_style`, default
`Tournament`; `graphics.cloth`, default `Blue`), shown in Settings → Graphics,
used for the billiard (three-cushion) and sum-to-three tables, which show the
carom table instead of pooltool's empty `null` model (D1).

## 8. GUI

`port/gui.md`: the Panda-on-Bevy runtime (one exclusive frame system, NodePath
handles with f32 transforms, Panda coordinates, render2d/aspect2d, Panda text
metrics, DirectGui widgets), the module map of every `ani` module, the Panda3D to
Bevy concept table, the input event names, the mode state machine, HUD and menu
layout facts with positions, sizes and fonts, the scene, lights, camera,
window, frame rate, both shading paths (simplepbr port; shader off) and GUI
testing. Key and mouse bindings per mode and the transition table:
`port/keys.md`. It builds on gui-spike's Bevy setup (feature set in the root
`Cargo.toml`, `pooltool_gui::simplepbr`).

## 9. Reference data

The oracle (`oracle/`, wave 0) runs real pooltool at the pin in an isolated home
and writes `fixtures/`. Layout (details and file lists in `fixtures/README.md`):

| Fixture set | Content | Used by |
|---|---|---|
| `unit/ptmath/` | case tables of every ptmath function, quartic data | ptmath |
| `unit/physics/` | physics utils and evolve tables | C04 |
| `unit/detect/` | detection kernels, per-system detection, `next_transition`, `event_detector_get_next_event` | C04, C05, C18, C19, C20, C22 |
| `unit/resolve/` | resolver kernels (Stronge, Mathavan, Han, ball-ball, table, stick, squirt, half space) | C06, C14-C17 |
| `unit/registry/` | constants, model registries, default resolvers | C01, C21 |
| `unit/objects/` | tables, cushion normals, params and specs, ball sets, system methods | C07, C08, C09, C18 |
| `unit/ai/` | aim and pot functions on random scenes | C10 |
| `rng/` | CPython `random` and numpy legacy streams after seeding | C02, ptmath |
| `unit/events/` | filters | C12 |
| `serialization/` | golden files in pooltool's formats: systems, single objects, snapshot sequences, settings and resolver files with the load/reset behavior, settings metadata, a support matrix | C03, C07-C09, C12, C13, C18, C21, C22 |
| `layouts/` | seeded racks of every game | C11 |
| `simulation/` | full shots with per-event states (default, 3D, model variants), `index.json` | C22, C28 |
| `rules/` | shots and expected `ShotInfo`, constraints, log messages per game | C23-C26 |
| `playback/` | continuized histories and sampled poses | G11 |
| `upstream_tests/` | data files of upstream tests (quartic `.npy`, `*.msgpack` test shots) | ptmath, C24, C28 |
| `gui/layout/`, `gui/traces/`, `gui/screens/index.json` | O01, O03, O02 | G-packages |
| `<package-id>/` | sets a package generated with its own `oracle/gen_<id>.py` | that package |

Per package: the "Acceptance" column of `port/packages.md`.

## 10. Testing and CI

### 10.1 Per package

`port/packages.md` F.0 rule 4: fixture tables, ported upstream tests, quirk
tests; files `crates/<crate>/tests/<id>.rs` plus `#[cfg(test)]` modules inside
owned files. GUI behavior tests run headless (`port/gui.md` 7).

### 10.2 CI on all three OS (`.github/workflows/ci.yml`)

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` (core fixture tests with the fallback tolerances,
headless GUI tests), and a release build of `run-pooltool`. No GPU tests in CI.
Releases: `.github/workflows/release.yml` (X02) builds and packages the program
for Windows, Linux and macOS on tags.

### 10.3 Look parity

On the reference machine, G19 renders each screen below with the same settings
and camera state as the oracle's screenshot (O02) at 1400x875 and checks the
`Image` class; failures become P-packages. Screens:

| ID | Screen |
|---|---|
| 3D-1 .. 3D-6 | nine-ball rack on the 7 ft table from each stored camera state (`7_foot_corner_pocket_zoom`, `7_foot_offcenter`, `7_foot_overhead`, `7_foot_overhead_zoom`, `7_foot_side_pocket_zoom`, `rack`), default settings, HUD off |
| 3D-7 | as 3D-2 with `physical_based_rendering = true` |
| 3D-8 | as 3D-2 with `shader = false` (a documented deviation since D18: the port lights this mode) |
| 3D-9a .. e | the rack of each game type on its default table from `7_foot_overhead` (scaled view for snooker and the billiard tables: camera state recorded by O02); three-cushion and sum to three are compared with Python's `null` model with `graphics.table = false` (the carom table has no Python counterpart) |
| M-1 .. M-3 | main menu, game setup menu, settings menu |
| M-4, M-5 | settings menu with an info tooltip shown; game setup with the game type dropdown open |
| H-1 .. H-4 | aim mode after "Start Game" (HUD visible); help shown (`h`); log window after two shots; ball-in-hand text |
| O-1 .. O-9 | overlays: calculating, purgatory, camera save slots, camera load slots, game over, call shot instruction, ball in hand instruction, "Shot must be called", compiling (D3) |
| V-1 | `show()` viewer with its title |
| S-1 | shot playback paused at t = 0.5 s of the example shot |
| C-1 .. C-12 | (no Python counterpart; reviewed by the user) every carom style x cloth from `7_foot_overhead`-like and an angled view |

## 11. Work packages

`port/packages.md`: rules for every package, the wave table, and per package the
upstream files, the Rust files it owns, its inputs, acceptance tests, size and
model. Summary:

| Wave | Packages | Count |
|---|---|---:|
| W1 | C01 base, C02 numpy/scipy/random, C03 codecs+serialize, C04 physics utils+evolve, C05 detection kernels, G01 Panda runtime, X01 assets, X02 release builds, O01 GUI dumps, O02 screenshots, O03 mode traces | 11 |
| W2 | C06 Stronge, C07 balls, C08 tables, C09 cue+action, G02 text/2D, G03 simplepbr/environment, G04 scene numerics, G17 image formats | 8 |
| W3 | C11 layouts, C12 events, C13 config, C14 ball-ball, C15 cushions, C16 Mathavan, C17 small resolvers, G05 DirectGui, G06 camera | 9 |
| W4 | C18 system+caches, G07 menus, G18 carom tables | 3 |
| W5 | C10 AI, C19 detect A, C20 detect B, C21 resolver, C23 ruleset base, G09 ball/table render, G12 modes A | 7 |
| W6 | C22 evolution, C24 9-ball/3-cushion/sum-to-three, C25 8-ball, C26 snooker, G08 HUD, G10 cue render | 6 |
| W7 | C28 simulation integration, C31 public API, G11 scene/playback | 3 |
| W8 | G13 aim/view/stroke, G14 call shot/ball in hand/pick ball, G15 calculate/shot | 3 |
| W9 | G16 game/viewer/main, X03 docs | 2 |
| W10 | G19 look-parity tool, G20 image export, X04 CI | 3 |
| W11 | P-packages from the look-parity report | n |

## 12. Known upstream quirks and deviations

### 12.1 Upstream quirks (ported as they are)

The quirk lists of the inventories are part of this section, with these IDs:

| ID | List |
|---|---|
| `Q-O<n>` | `port/inventory/objects.md` section 16, item n |
| `Q-Y<n>` | `port/inventory/physics.md` section 9, item n |
| `Q-D*`, `Q-U*`, `Q-S1`, `Q-E*`, `Q-N*`, `Q-T*`, `Q-3*`, `Q-K*`, `Q-A*`, `Q-P*` | `port/inventory/rules.md` (ruleset datatypes, utils, sandbox, eight-ball, nine-ball, three-cushion, sum to three, snooker, aim, pot) |
| `Q-GS<n>` | `port/inventory/gui_scene.md` section 21, item n |
| `Q-GU<n>` | `port/inventory/gui_ui.md` section 10, item n |

Every one of them is ported exactly, with a unit test that shows the behavior,
except: items that only concern Python or Panda internals with no observable
effect (Q-O26 import side effects, Q-GS1 double window, Q-GU1 leaking menu
frames, Q-GU3 cattrs annotations, Q-GS4 and Q-GU10/11 covered by D3-D5), and
items decided in 12.2. Selected quirks, because they are easy to "fix" by
accident:

* Q-O1 `Event.get_stick` looks for a pocket agent (`ValueError` for every
  stick-ball event).
* Q-O5 `BallOrientation.random` normalizes a 4-vector by its 3D norm.
* Q-O11 `Pocket.depth` stays 0.08 whatever the specs say.
* Q-Y3/Q-Y4 events outside `include` loop forever; `max_events` stops one
  event late.
* Q-Y6 `get_airborne_time` returns the larger real part of complex roots.
* Q-Y7 the 2D cushion time uses `mu` for both `u_s` and `u_r`.
* Q-Y8 the torus iteration returns its last iterate after `MAX_SOLVES`.
* Q-Y10 `FrictionalMathavan` loops forever when the approach speed is 0.
* Q-E2 eight-ball scoring reads the previous shot's legality.
* Q-N1 `Counter + Counter` drops non-positive entries.
* Q-K1 snooker `BallGroup.get` dead branch; Q-K4 respot uses the previous
  phase.
* Q-P1 the pot occlusion test checks the wrong ball's state; Q-P3
  `pick_easiest_pot` sorts by the smallest window.
* Q-GU12 game over is entered inside `ShotMode.exit` (nested mode change).
* Q-GU4 the help hint is re-shown every frame.

### 12.2 Deliberate deviations

| ID | Deviation | Why |
|---|---|---|
| D1 | Billiard tables (`BILLIARD_WIP`, `SUMTOTHREE_WIP`) show the carom table model of `crates/carom_tables` in the chosen style and cloth instead of the empty `null` model; two new graphics settings `table_style`, `cloth` (`port/settings.md` D.4). Files (`Table.model_descr = null`) unchanged | the user's decision |
| D2 | Config directory `~/.config/pooltool_rust` (overridable), created lazily | keep pooltool's files untouched (7.1) |
| D3 | No numba warm-up simulation; the "Compiling simulation code..." overlay is shown for two frames | nothing to compile |
| D4 | Pick-ball mode (`q`) prints the `NotImplementedError` message once and returns to the previous mode instead of crashing the program | a crash is not a behavior worth copying; the mode is unusable upstream either way |
| D5 | Key `i` (introspect) logs `introspect requested` instead of starting `pdb` | no debugger |
| D6 | Window title `pooltool` (Panda's default is `Panda`) | the title names the program |
| D7 | Where Python's order depends on string hashing or file-system order, the port uses sorted order: `random.choice` candidates in `generate_layout`, `BallSet.ids`, `ballsets`, font registry, camera state registry; `Pocket.contains` is written in insertion order | not reproducible across processes even in Python |
| D8 | `logo_paths["smaller"]` (missing file upstream) is left out | never used |
| D9 | The default simulation engine is built on first use, not at import | no side effects on load |
| D10 | `dummy()` objects built from integer arrays upstream use floats; their files write `0.0` where Python writes `0` | only dummies are affected |
| D11 | `utils.Run` prints plain text (`* message`, ANSI color on a terminal) and plain tables instead of `rich` panels | console only, used by `--monitor` |
| D12 | `pooltool::VERSION = "0.6.0"` instead of installed metadata | no package metadata in Rust |
| D13 | Image files are pixel-equal to Python's, not byte-equal (PNG/GIF encoders differ) | encoders |
| D14 | When the operating system keeps a window size other than the one `window_task` asked for (a maximized window), the port remembers the refusal and asks no more at that size, until the size changes; Panda's `getXSize()` is the real size, here the state holds the asked size only until the system answers | without it the window task asked in every frame, the system answered with the maximized size every time (a `WindowResized`), the swapchain was recreated every frame and the input froze (P09) |
| D15 | `window_task` holds the aspect ratio only when the window size has been left alone for 0.25 s (frame clock), not at every `WindowResized` | Panda3D's main loop stands still in Windows' modal sizing loop, so pooltool snaps once when a drag ends; winit delivers a resize every frame during the drag, and answering each one fought the drag (flicker, stuttering ratio, a swapchain recreation per frame) (P09) |
| D16 | **Readable menus** (user decision 2026-12-03, after playing the port): in the menus, the checkbox is a white box with a check mark picture (`assets/models/menu/checked.png`) instead of Panda's `*` text; the dropdown is a normal one (white box with the value and a dark down arrow; a popup list directly below the box, above it when there is no room, at least as wide as the box, hover highlight, the current value tinted with an accent bar, click to choose, click outside or Escape to close, Up/Down/Enter, the mouse wheel scrolls a list that does not fit) instead of `DirectOptionMenu`'s popup laid over the button; the values in dropdowns and input fields use `LABTSECS` (wider than `LABTSECW`) in black with a 1 pixel text shadow (faux bold) on an opaque near-white fill; the row labels are black with the same shadow | the pixel-exact menus were grey on grey and hard to read, the `*` was not a checkbox, and the popup covered the box. Only the three element widgets of `menu/_datatypes.rs` are changed (opt-in options `check_mark`, `readable`, the entry text shadow); the generic `DirectCheckButton`, `DirectOptionMenu` and `DirectEntry` stay 1:1 and their tests unchanged. The settings written are byte-identical (the command and the written value are the same). Look-parity screens M-2 to M-5 are reported as documented deviations; M-1 is unchanged |
| D17 | While the user drags the window border the client area keeps the aspect ratio (`aspect_ratio`, 1.6) and the content scales: on Windows a window subclass corrects the rectangle of `WM_SIZING`, on macOS `NSWindow.contentAspectRatio` is set; on Linux (X11, Wayland) there is no lock and `window_task` snaps after the drag (D14, D15). pooltool has no lock on any platform and snaps once when the drag ends | requested by the user: the port renders during the drag, so without the lock every intermediate shape and then the snap were visible (P11). Maximize and snap layouts are not `WM_SIZING`; they stay with D14 |
| D18 | **Classic look with the shader off** (user decision 2026-12-04, after a tester's screenshot): with `graphics.shader = false` and lights on, every node with a light on is lit the classic fixed-function way, per pixel: base color (glTF factor x texture x color scale) times `min(ambient + sum of color x n.l x spot x attenuation, 1)` plus emission, with pooltool's own lights for this mode (`dlight_str = 1`) and the attenuation and spot cone of the simplepbr path; no specular, no shadow maps, metallic and roughness ignored (`fragment_classic` in `simplepbr/shaders/pbr.wesl`). The tonemap pass then leaves simplepbr's filmic curve out and writes the color clamped to [0, 1] (`SimplePbrTonemap::plain`, set by `update_tonemap`). pooltool draws this mode with Panda's default shader of the core profile: unlit, texture x color scale, material factors not used, then the filmic curve | that picture was pale and flat: no shape on the balls, the balls' blob shadows (base color (0, 0, 0, 0.09), not used) as white discs, whites pulled down to 0.84 by the curve. `dlight_str = 1 if (lights and not shader) else 3` shows that pooltool meant this mode to be lit by fixed-function lighting, which the core profile no longer does. Unchanged: the shader on (default and `physical_based_rendering`), and `graphics.lights = false` with the shader on or off (Panda's white ambient, unlit, with the curve). Look-parity 3D-8 is reported as a documented deviation; it matched before (mean 0.85 of 255) |

## 13. Open decisions for the user

**Status 2026-12-02:** Q1 to Q5 are decided as recommended (by the
coordinator, since none of them changes what the user sees in the game; the
user may still overrule any of them). Packages follow the recommendations.

| # | Question | Recommendation |
|---|---|---|
| Q1 | Should the port share pooltool's settings directory `~/.config/pooltool` instead of its own `~/.config/pooltool_rust`? | Own directory (D2). Sharing would let Python erase the carom settings on every save and would mix two programs' files; copying pooltool's files over is a documented one-line step. |
| Q2 | Is the sorted order for hash-dependent choices (D7) acceptable, so that seeded racks match Python in positions but may assign a different numbered ball to a position within the same group? | Yes. Python itself is not reproducible there without fixing `PYTHONHASHSEED`. |
| Q3 | HDF5 image export (`HDF5Images`) needs the HDF5 format. Port it with a small pure-Rust reader/writer for the one dataset layout h5py writes (contiguous `uint8` dataset `images`), or leave HDF5 out? | Port the minimal subset (G17): pure Rust, no C library, files readable by h5py. |
| Q4 | macOS release builds: Apple Silicon only, or also Intel? | Apple Silicon only (GitHub's Intel macOS runners are being retired); Intel Macs can build from source. |
| Q5 | Release binaries unsigned (Windows SmartScreen and macOS Gatekeeper warn on first start), or set up code signing (needs certificates and an Apple developer account)? | Unsigned for now; document the first-start steps. |
