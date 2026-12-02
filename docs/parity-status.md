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

<!-- PREWORK(X03): needs G16 (and its inputs G05, G07, G08, G10 to G15): the GUI status
     table. Merged on main when this page was written: G01 (runtime and module tree),
     G02 (2D layer, text, fonts), G03 (simplepbr, environment), G04 (scene numerics),
     G06 (camera), G09 (ball and table render), G17 (image formats), G18 (carom tables).
     The final page lists, per screen of CONTRACT.md 10.3, the Image metrics of
     `crates/pooltool_gui/examples/look_parity.rs` (G19) and the mode traces of O03.
     Until then: `cargo test -p pooltool_gui` runs the headless tests of the merged packages. -->

Not yet written: the screen-by-screen look-parity table, the mode-trace status and the
list of remaining differences (the look-parity tool and the P-packages come after the
game itself).
