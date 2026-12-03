# Architecture

pooltool_RUST is a 1:1 port of [pooltool](https://github.com/ekiefl/pooltool) at
one pinned commit ([`UPSTREAM.md`](../UPSTREAM.md): `05297116`, pooltool-billiards
0.6.0). "1:1" means the same behavior, the same numbers, the same look and the same
files; the exact rules are in [`CONTRACT.md`](../CONTRACT.md) section 0 and 2, and
the working rules in [`CLAUDE.md`](../CLAUDE.md).

## Workspace

| Crate / directory | Role | Python original |
|---|---|---|
| `crates/pooltool` | the core: physics, event-based simulation, rules, AI, layouts, file formats, settings. No GUI, no Bevy | `pooltool/` without `ani/` |
| `crates/pooltool_gui` | the interactive 3D front end on Bevy: scene, menus, HUD, modes, camera, playback, image export | `pooltool/ani/` |
| `crates/run_pooltool` | the `run-pooltool` program (entry point) | `pooltool/main.py` |
| `crates/carom_tables` | generator of the procedural carom table models (deviation D1, see [settings.md](settings.md)) | none |
| `assets/` | models, textures, fonts, logos, camera states, unchanged from upstream (plus the carom tables) | `pooltool/models/`, `ani/fonts/`, `logo/`, `ani/camera/states/` |
| `oracle/` | the Python harness that runs the real pooltool and writes reference data ([oracle.md](oracle.md)) | none |
| `fixtures/` | the reference data the oracle wrote; the Rust tests read it | none |
| `packaging/` | scripts that pack a release build ([building.md](building.md)) | none |
| `port/` | the appendices of the contract: module map, work packages, types, settings, GUI | none |

## From Python module to Rust module

The path is mechanical (CONTRACT.md 2.1): `pooltool/physics/utils.py` becomes
`crates/pooltool/src/physics/utils.rs`, `pooltool/physics/evolve/__init__.py` becomes `physics/evolve/mod.rs`,
`pooltool/ani/camera/_camera.py` becomes `crates/pooltool_gui/src/camera/_camera.rs`. Leading underscores stay.
Every Rust file starts with `//! Port of pooltool/<path>` (files with no Python
original say so). The complete list, with the line count of each original and the
work package that owns each file, is [`port/modules.md`](../port/modules.md).

Names keep the Python name in snake_case; functions keep argument order, defaults and
operation order. Python's enums, dataclasses (attrs), registries and polymorphism have
fixed Rust counterparts, listed in CONTRACT.md 2.3 to 2.8 and `port/types.md`. Upstream
bugs are ported on purpose and written down as "known upstream quirks"
(CONTRACT.md 12.1); deliberate deviations are D1 to D13 (CONTRACT.md 12.2).

## The core, layer by layer

```
ptmath            quartic and quadratic solvers, root finding, vector helpers
compat            Python/numpy/scipy replacements: json, msgpack, yaml, random, numpy ops
utils, assets     small helpers, the asset root lookup
objects           Ball, BallParams, BallSet, Table (specs, components, layout), Cue
events            Event, EventType, agents, filters
physics           utils, evolve (ball motion), resolve (all collision models)
evolution         event_based: detect (A and B), cache, engine, simulate; continuous
system            System, MultiSystem
ruleset           eight ball, nine ball, three cushion, snooker, sum to three, sandbox
ai                aim and pot
layouts           ball racks
config            settings (general.yaml), paths
serialize         msgpack and JSON conversion of every object
```

* **Simulation.** `pooltool::simulate(&mut system, &SimulateOptions)` runs the
  event-based engine (`evolution::event_based::simulate`): the detector finds the next
  event of every ball and pair, `physics::evolve` moves the balls to the event time, a
  resolver from `physics::resolve` changes their states, and the caches
  (`evolution::event_based::cache`) keep the still valid times. The resolvers are chosen
  by a `Resolver` read from `physics/resolver.yaml` (CONTRACT.md 4.3 and 4.4).
* **Numbers.** All arithmetic is `f64` in the same order as the Python code
  (CONTRACT.md 5). numba and numpy semantics that matter (root order, `arctan2`
  branches, TOMS748, the random streams) are reproduced in `compat` and `ptmath`.
* **Rules.** `ruleset::get_ruleset(GameType)` returns the ruleset of a game type;
  the five rulesets decide legality, scoring and the next player from a shot's events.
* **Public API.** `crates/pooltool/src/lib.rs` re-exports what
  `pooltool/__init__.py` exports (`System`, `Table`, `Ball`, `Cue`, `simulate`,
  `get_rack`, `get_ruleset`, ...) at the same names.

A small example, which the test `crates/pooltool/tests/x03.rs` runs:

```rust
use pooltool::evolution::event_based::simulate::SimulateOptions;
use pooltool::{System, simulate};

let mut system = System::example()?;            // two balls on a pocket table, cue set
let shot = simulate(&mut system, &SimulateOptions::default())?;
assert!(shot.simulated());                      // the passed system is left unchanged
println!("{} events", shot.events.len());
```

## Global state and threads

Upstream's import-time side effects (creating `~/.config/pooltool`, writing the
settings files, building the default engine) happen lazily in the port (D2, D9;
CONTRACT.md 2.11). `System`, `Ball`, `Table`, `Cue`, `Event`, `Resolver` and the
engine are `Send + Sync` so the GUI can simulate on a worker thread. The numpy and
Python random generators are process-global behind a `Mutex`, as in Python.

## The GUI

`pooltool_gui` replaces Panda3D with Bevy and rebuilds what pooltool takes from
Panda3D and simplepbr (DirectGui widgets, the 2D layer, the shaders, the camera, node
transforms) as its own modules; the plan is [`port/gui.md`](../port/gui.md). Numbers that
pass through `f32` node transforms are compared with the `GuiF32` tolerance class;
screens are compared with the oracle's screenshots in the `Image` class
(CONTRACT.md 5.6 and 10.3).

### The game

`pooltool_gui::animate` is `ani/animate.py`. Python's `ShowBase` is the Bevy `App`; the
`Interface` is built when the window exists and registers the singletons that Python has from
its imports (`visual`, `hud`, `cue_avoid`, `cam`) as slots of `Global`. Three users sit on it:

* `Game`: `run-pooltool`; starts in the menu mode (`run_game` runs the Bevy app);
* `ShotViewer`: `pooltool_gui::interact::show(&System)` for one or more simulated shots, closed
  with escape;
* `FrameStepper`: renders a shot frame by frame offscreen (the image export of G20).

Behavior lives in **modes** (`crates/pooltool_gui/src/modes/`): menu, aim, view, stroke,
calculate, shot, call shot, ball in hand, pick ball, camera save and load, purgatory (the
window lost focus) and game over. The mode machine changes between them on keys and on
events; the transitions and the keys of every mode are in
[`port/keys.md`](../port/keys.md) (appendix B). The menus are in `menu/`, the heads-up display
in `hud.rs`, the camera in `camera/`, the scene and its playback in `scene.rs` and
`playback.rs`, balls, table and cue in `objects/`. Modes are tested through traces: O03 drove
the real Python game and recorded the state after every step, and `g16_traces.rs` replays the
21 scenarios.

Differences you may notice: the game is a Bevy window loop (`show` can open the viewer once
per process), a handler that fails ends the program with an error where Python's exception
ends Panda's task manager, the simulation is not warmed up by a compile step (D3), and
the cue-ball pick mode `q` prints a message and returns instead of crashing (D4).
