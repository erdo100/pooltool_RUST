# Parity status

What is ported, and how it is proven. "Proven" means: the Rust tests compare against
reference data that the real pooltool produced ([oracle.md](oracle.md)), with the
tolerance class of CONTRACT.md 5.6, and the ported upstream pytest files pass. The
status below is the state of `main` when this page was written
(`cargo test -p pooltool`: all tests of the core crate pass, no failures, nothing
skipped except one documentation example that is not a test; about 1 300 tests, one test binary
per package). To see the current numbers run `cargo test -p pooltool`.

## Reference platform

The fixtures are the result of Windows 11 on x86-64 without AVX-512. There the core tests
require **bit equality** for kernels, stepwise parity and full shots. On Linux and macOS
the same tests use the fallback columns of CONTRACT.md 5.6 (4 ulp, 1e-9, 1e-6 relative),
because the C library's `sin`, `cos`, `exp`, `atan2` may differ in the last bit; shots that
the oracle marks chaotic (`fixtures/c28/chaos.json`: 2 of 194) are compared only up to the
first event where a one-ulp perturbation changes the sequence. CI runs all three systems.

## The core

| Package | What | Test file | Reference data |
|---|---|---|---|
| ptmath | quartic, quadratic and cubic solvers, vector and angle helpers | `tests/ptmath/` | `unit/ptmath`, `upstream_tests/ptmath` |
| C01 | errors, CPython semantics, utils, assets | `tests/c01.rs` | `c01` |
| C02 | numpy, scipy and `random` replacements (Mersenne Twister, TOMS748, ...) | `tests/c02.rs` | `c02`, `rng` |
| C03 | json, msgpack, yaml codecs and `serialize` | `tests/c03.rs` | `serialization` |
| C04 | physics utils, ball evolution, position polynomial | `tests/c04.rs` | `unit/physics` |
| C05 | quartic coefficients, torus | `tests/c05.rs` | `unit/detect`, `c05` |
| C06 | Stronge compliant collision math | `tests/c06.rs` | `unit/resolve`, `c06` |
| C07 | balls: params, sets, datatypes | `tests/c07.rs` | `unit/objects`, `c07` |
| C08 | tables | `tests/c08.rs` | `unit/objects`, `c08` |
| C09 | cue and `Action` | `tests/c09.rs` | `unit/objects` |
| C10 | AI: aim and pot | `tests/c10.rs` | `unit/ai` |
| C11 | layouts and racks | `tests/c11.rs` | `layouts`, `c11` |
| C12 | events | `tests/c12.rs` | `unit/events` |
| C13 | config and settings | `tests/c13.rs` | `serialization/config` |
| C14 to C17 | all resolvers: ball-ball, cushions (including Mathavan 2010), pocket, table, off table, stick | `tests/c14.rs` to `tests/c17.rs` | `unit/resolve`, `c14`, `c15`, `c16` |
| C18 | `System`, `MultiSystem`, simulation caches | `tests/c18.rs` | `serialization/systems` |
| C19, C20 | event detection | `tests/c19.rs`, `tests/c20.rs` | `unit/detect` |
| C21 | resolver registry, YAML, transitions, dispatch | `tests/c21.rs` | `c21`, `unit/registry` |
| C22 | detector, engine, `simulate`, `continuize`, introspection | `tests/c22.rs` | `simulation` (stepwise: 12 321 checks over 194 shots) |
| C23 to C26 | rulesets: base and sandbox, nine ball, three cushion, sum to three, eight ball, snooker | `tests/c23.rs` to `tests/c26.rs` | `rules`, `c26` |
| C28 | whole simulations: every shot of `simulation/**`, resolver variants, 3D shots, games; upstream `test_simulate.py` and `test_collision_cache_invalidation.py` | `tests/c28.rs` | `simulation`, `c28` |
| C31 | public API: every name of upstream's `__all__` at the same path, ruleset registry | `tests/c31.rs` | none |

There are no packages C27, C29 and C30. Test counts per file are printed by
`cargo test -p pooltool`; the upstream pytest files named in
[`port/packages.md`](../port/packages.md) are ported case by case into the test files above
with the same names in snake_case.

### What the stepwise and full-shot tests mean

* **Stepwise** (C22, C28): for every event of every recorded shot the test rebuilds the state
  before the event, lets a *fresh* detector find the next event, evolves the balls, resolves
  the event and compares with the recorded result. This checks every event independently of
  earlier divergence, and includes the cache behavior of the real simulation.
* **Full shots** (C28): the whole shot is simulated from its recorded input and compared with
  the recorded event list and every ball's history. On the reference platform the match is
  bit for bit.

### Known upstream quirks and deviations

Upstream bugs are ported on purpose and listed in CONTRACT.md 12.1 (for example Q-O1,
Q-Y3, Q-Y6 to Q-Y10, Q-E2, Q-P1), each with a unit test that shows the behavior. The deliberate
deviations are D1 to D13 in CONTRACT.md 12.2. The ones that touch the core are:

| ID | Deviation |
|---|---|
| D2 | config directory `~/.config/pooltool_rust`, created lazily ([settings.md](settings.md)) |
| D7 | sorted order where Python's order depends on string hashing |
| D9 | the default simulation engine is built on first use |
| D10 | `dummy()` objects built from integer arrays use floats |
| D12 | `pooltool::VERSION = "0.6.0"` is a constant |

### Speed

`cargo test -p pooltool --release --test c28 timing_table -- --nocapture` prints the time of
every shot in Rust next to the time Python needed (`oracle/timing/c28_python.json`).
Debug-build numbers are meaningless; compare release builds on a machine on mains power.

## Not part of the core status

* **Cross-platform runs of the core tests** on Linux and macOS happen in CI
  (`.github/workflows/ci.yml`); the reference data comes from Windows only.
* **HDF5 images** use a minimal pure-Rust subset (CONTRACT.md 13 Q3).

## The GUI

`cargo test -p pooltool_gui -p run_pooltool -p carom_tables` runs headless: no window and no
GPU. All of it passes; the numbers below are the state when this page was written
(about 550 tests; the ones marked "ignored" are listed after the table). Reference data comes
from the real pooltool driven through Panda3D 1.11 on the reference machine: layout dumps
(`fixtures/gui/layout`), mode traces (`fixtures/gui/traces`, 26 scenarios), scene dumps and
the per-package tables `fixtures/g04` to `fixtures/g13`. Node transforms are compared in the
`GuiF32` class ([CONTRACT.md](../CONTRACT.md) 5.6).

| Package | What | Test file | Passed | Reference data |
|---|---|---|---:|---|
| G01 | Panda runtime on Bevy: HPR, tasks, messenger, clock, mouse, window | `tests/g01.rs` | 30 | `gui/g01` |
| G02 | 2D layer, text, fonts, frame-rate meter | `tests/g02.rs` | 23 | `gui/g02`, `gui/layout` |
| G03 | simplepbr, loader, lights, environment | `tests/g03.rs` | 13 | `gui/layout` (scene dumps) |
| G04 | scene numerics, table box, utils | `tests/g04.rs` | 20 | `g04` |
| G05 | DirectGui widgets, `alignTo`, text overlay | `tests/g05.rs` | 20 | `g05`, `gui/layout` |
| G06 | camera and its six states | `tests/g06.rs` | 11 | `g06` |
| G07 | the three menus and the settings writes | `tests/g07.rs` | 24 | `gui/layout` (`menu_*`) |
| G08 | HUD: all eight elements, log window | `tests/g08.rs` | 17 | `gui/layout` (`hud_*`) |
| G09 | ball and table render | `tests/g09.rs` | 25 | `g09` |
| G10 | cue render, collision solids | `tests/g10.rs` | 19 | `g10` |
| G11 | scene, playback, off-table tail | `tests/g11.rs` | 57 | `g11`, `playback` |
| G12 | menu, purgatory, camera slots, game over, mode machinery | `tests/g12.rs` | 21 | `gui/traces` |
| G13 | aim, view, stroke, cue avoidance | `tests/g13.rs` | 18 | `g13`, `gui/traces` |
| G14 | call shot, ball in hand, pick ball | `tests/g14.rs` | 25 | `gui/traces` |
| G15 | calculate and shot modes | `tests/g15.rs` | 20 | `gui/traces` |
| G16 | game, viewer, entry point; `run-pooltool` | `tests/g16.rs`, `tests/g16_traces.rs`, `crates/run_pooltool/src/main.rs` | 38 + 24 + 4 | `gui/traces` (23 scenarios replayed) |
| G17 | image file formats | `tests/g17.rs` | 29 | `gui/g17` |
| G18 | carom tables in the game | `tests/g18.rs` and `crates/carom_tables/tests/carom_tables.rs` | 10 + 6 | none (deviation D1) |
| G19 | look-parity tool: the game screens rendered from the real game and viewer | `tests/g19.rs` | 4 | none |
| G20 | offscreen image export | `tests/g20.rs` | 10 | `gui/g20` |
| P02 | look-parity fix: menus (frame bevels, widget tasks, scissors on geometry and mouse regions) | `tests/p02.rs` | 3 | none |
| P05 | leftovers: Panda's non-real-time clock arithmetic, widget tasks at start-up, the chain `simulation` without a thread for the three delayed traces | `tests/p05.rs` | 5 | `g11/playback.json` (2 x 2600 frame times) |
| P09 | a window the system will not resize (maximized): no ask-and-answer loop, sizes in step, mouse and aspect2d follow (deviations D14, D15) | `tests/p09.rs` | 5 | none |
| P10 | readable menus: a check mark box, a normal dropdown (popup below or above, keys, wheel, Escape), a bolder font in fields (deviation D16; look-parity M-2 to M-5 are documented deviations) | `tests/p10.rs` | 4 | none |
| P11 | the window keeps its aspect ratio while the border is dragged: `WM_SIZING` subclass on Windows, `contentAspectRatio` on macOS, pooltool's snap after the drag elsewhere (deviation D17) | `tests/p11.rs` | 1 | none |

The unit tests inside `crates/pooltool_gui/src` add 131 tests.

Not run by `cargo test`: two tests are `ignored` with the reason "opens a window" (`g16.rs`: the
menu-to-aim-to-menu flow and `interact::show`; run them with
`cargo test -p pooltool_gui --test g16 -- --ignored` on the reference machine, which has a
display and a GPU). The example in the docs of `interact::show` is compiled (`no_run`), not run.

### Look parity

`cargo test` does not run the look-parity check. The look-parity tool (G19,
`crates/pooltool_gui/examples/look_parity.rs`) renders the screens of CONTRACT.md 10.3 on the
reference machine, next to the oracle's screenshots, and measures them with the `Image` class.
The last full run was on 2026-12-03, after P01 to P08:

* 51 screens, of which 38 are measured.
* 30 of the measured screens pass.
* 8 pass with a documented residual: one floor rug tile on the game screens.
* None fails.

The carom screens C-1 to C-12 have no Python counterpart. Since D16, the menu screens M-2 to
M-5 differ on purpose; they are documented deviations in `parity.rs`. Since D18 (2026-12-04),
3D-8 (`shader = false`) differs on purpose too: it passed in the run above (mean 0.85 of 255)
and is now a documented deviation, because the port lights that mode.

### What is not done

* **Mode flows that need a GPU** run only on the reference machine (above).
* **Deliberate differences**:
  * no warm-up compile (D3);
  * `pick ball` (`q`) prints a message instead of crashing (D4);
  * key `i` logs instead of starting a debugger (D5);
  * the window behavior and the menus, D14 to D17 (CONTRACT.md 12.2);
  * the lit, classic look with the shader off and lights on (D18);
  * `interact::show` opens its window once per process (a Bevy limit, noted in `interact.rs`).
