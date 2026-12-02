# Appendix F: work packages

Every package is small, owns its files exclusively and names its inputs. A
package starts as soon as every package in its "Needs" column is merged into
`main`; the waves are only the grouping that results (W1 needs nothing but wave
0). "Early" marks packages whose inputs are merged long before the rest of the
previous wave.

Wave 0 (done or running): `contract` (this), `ptmath` (`crates/pooltool/src/ptmath/`),
`oracle` (`oracle/`, `fixtures/`), `gui-spike` (Bevy setup in
`crates/pooltool_gui`, `crates/run_pooltool`), `carom-tables`
(`crates/carom_tables`, `assets/models/table/carom_*`). Every package below
needs wave 0 merged.

## F.0 Rules for every package

1. Work in the worktree the coordinator names, on branch `wave-<n>/<ID>`
   from the current `main`. Change **only** the files your package owns (the
   tables below and `port/modules.md`) plus your test files
   `crates/<crate>/tests/<id>.rs` (lower-case id, e.g. `tests/c07.rs`) and, if
   needed, `oracle/gen_<id>.py` with its output under `fixtures/<id>/`. Never edit
   `CONTRACT.md`, `port/*.md`, `Cargo.toml` files (except where your row says so),
   `Cargo.lock` beyond what cargo itself changes, or another package's file.
2. Read, in this order: `CLAUDE.md`, `CONTRACT.md` sections 2, 5, 6, 12, the
   rows of your files in `port/modules.md`, the inventory section named in your
   row (`port/inventory/*.md`), then the Python files themselves at the pinned
   commit. The Python source is the specification; the inventories are a map.
3. Port function by function in the Python order, keeping names, argument order,
   defaults and operation order (CONTRACT.md 5). Every Rust file starts with
   `//! Port of pooltool/<path>`; keep the stub's `pub mod` lines.
4. Tests: (a) the fixture tables named in your row, all cases, with the
   tolerance class given in CONTRACT.md 5.6 (through `pooltool::testkit`);
   (b) the upstream pytest files named in your row, ported case by case into your
   test file (same test names in snake_case; a test that needs a part of the port
   that does not exist yet goes to the package that owns that part, noted in your
   handoff); (c) unit tests for every quirk you port. A missing fixture is a
   failing test, never a skipped one. If a fixture set you need does not exist,
   write `oracle/gen_<id>.py` (see `fixtures/README.md` for the conventions; run
   it with `oracle/run.ps1`), commit its output and say so in the handoff.
5. Upstream bugs are ported. A new quirk you find goes into your handoff
   (file:line, behavior, how you ported it); the coordinator adds it to
   CONTRACT.md 12.
6. Before the final commit: `cargo fmt --all`, `cargo clippy -p <crate> --all-targets -- -D warnings`,
   `cargo test -p <crate>`; all pass. Commit at least every 30 minutes; English
   commit messages that say what and why; last line
   `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (or the model that did the work). No push, no merge.
7. Handoff: what is ported, what is not (and why), test counts, fixture sets
   used and added, quirks found, open questions with a recommendation.

Model column: `haiku` for mechanical or table-driven work, `sonnet` by default,
`opus` only where the reason is given.

## F.1 Wave table

| Wave | Packages |
|---|---|
| W1 | C01, C02, C03, C04, C05, G01, X01, X02, O01, O02, O03 |
| W2 | C06 (early: needs C02 only), C07, C08, C09, G02, G03, G04, G17 |
| W3 | C11, C12, C13, C14, C15, C16, C17, G05, G06 |
| W4 | C18, G07 (early: G05 + C13), G18 |
| W5 | C10, C19, C20, C21, C23, G09, G12 |
| W6 | C22, C24, C25, C26, G08, G10 |
| W7 | C28, C31, G11 |
| W8 | G13, G14, G15 |
| W9 | G16, X03 |
| W10 | G19, G20, X04 |
| W11 | P01..Pn: look-parity fixes cut from the G19 report |

Critical path: C03 → C07 → C12 → C18 → C21 → C22 → C28 for the core (7 waves);
G01 → G02 → G05 → G07 → G12 and C22 → G11 → G13 → G16 → G19 for the GUI.

## F.2 Core packages (`crates/pooltool`)

| ID | Title | Upstream files (lines) | Rust files owned | Needs | Acceptance (fixtures; upstream tests) | Model |
|---|---|---|---|---|---|---|
| C01 | Base: errors, CPython semantics, utils, assets | `error.py` (48), `utils/__init__.py` (183), `utils/dataclasses.py` (29); `constants.py` test | `error.rs` (finish), `compat/python.rs`, `utils/mod.rs`, `utils/dataclasses.rs`, `assets.rs`; adds `memory-stats = "1"` to `crates/pooltool/Cargo.toml` | wave 0 | `unit/registry/constants.json`; `gen_c01.py`: float `repr` (incl. 1e16, 1e-5, -0.0, NaN, inf), `textwrap.fill(width=80)`, `//`, `%`, `round`, `int()`, `Counter` add, `str(ConfigError(...))`, `human_readable_file_size`; inventory objects 2, 4 | sonnet |
| C02 | numpy, scipy and `random` replacements | (library code: numpy 2.3.5, scipy 1.18.1 `_zeros_py.TOMS748Solver`, CPython 3.13 `random`) | `compat/numpy.rs`, `compat/scipy.rs`, `compat/py_random.rs` | wave 0 | `rng/streams.json` (CPython `random` and numpy legacy streams); `gen_c02.py`: `np.arange` (start + i*delta, CONTRACT 5.3), `linspace`, `isclose`/`allclose`, `searchsorted`, `diff`, `argmax`, `array_equal(equal_nan)`, 2x2 `linalg.det`, `toms748` on 20 functions incl. the Stronge slip functions (results and iteration counts), `random.choice` on lists of 2 to 15 strings after `random.seed(n)`; Exact | sonnet |
| C03 | Codecs and `serialize` | `serialize/__init__.py` (67), `convert.py` (95), `serializers.py` (67) + json/msgpack/msgpack_numpy/PyYAML behavior | `compat/json.rs`, `compat/msgpack.rs`, `compat/yaml.rs`, `serialize/mod.rs`, `serialize/convert.rs`, `serialize/serializers.rs` | wave 0 | `serialization/*` (parse every file, write it back, bytes identical); YAML: `general.yaml` and `resolver.yaml` text of CONTRACT 6 and settings.md byte-identical; JSON with bare NaN/Infinity read and written; CONTRACT 6 | sonnet |
| C04 | Physics utils, ball evolution, position polynomial | `physics/utils.py` (309), `physics/evolve/__init__.py` (210), `detect/ball_position_polynomial.py` (49) | `physics/utils.rs`, `physics/evolve/mod.rs`, `evolution/event_based/detect/ball_position_polynomial.rs` | wave 0 | `unit/physics/*` (all tables), `unit/detect/ball_position_polynomial.json`; `tests/physics/test_utils.py` (257), `tests/physics/evolve/test_airborne.py` (145); inventory physics 2.4, 3.3, 3.4 | sonnet |
| C05 | Detection kernels: quartic coefficients, torus | `detect/quartic_coefficients.py` (98), `detect/torus.py` (343) | `evolution/event_based/detect/quartic_coefficients.rs`, `.../torus.rs` | wave 0 | `unit/detect/{parabola_sphere_distance_quartic_coefficients, parabola_circle_distance_2d_quartic_coefficients, torus_contact_windows, torus_residual, arc_intervals, parabola_torus_contact_time}.json`; `tests/evolution/event_based/test_torus.py` (409); inventory physics 2.5, 2.7 | sonnet |
| C06 | Stronge compliant collision math | `physics/resolve/stronge_compliant.py` (579) | `physics/resolve/stronge_compliant.rs` | C02 | `unit/resolve/stronge__*.json` (Iter for the TOMS748 paths, Unit otherwise); inventory physics 4.6 | sonnet |
| C07 | Balls: params, sets, datatypes; `NullObject` | `objects/ball/params.py` (210), `sets.py` (169), `datatypes.py` (586), `objects/datatypes.py` (`NullObject`, 15 of 75) | `objects/ball/{params, sets, datatypes}.rs`, `objects/datatypes.rs` | C01, C03, X01 | `unit/objects/{params_and_specs, ballsets}.json`, `serialization/objects/*` (Ball, BallParams); `tests/objects/ball/test_datatypes.py` (289); inventory objects 7.1-7.4; types.md C.1-C.3, C.6 | sonnet |
| C08 | Tables | `objects/table/specs.py` (196), `collection.py` (114), `components.py` (448), `layout.py` (342), `datatypes.py` (259) | `objects/table/{specs, collection, components, layout, datatypes}.rs` | C01, C03 | `unit/objects/{tables, cushion_get_normal_xy, cushion_get_normal_3d, circular_cushion_nearest_nose_point, table_set_cushion_height}.json` (geometry Exact where no trigonometry is involved, Unit otherwise), `serialization/objects/*` (tables, pockets, cushions); `tests/objects/table/test_components.py` (264), `test_datatypes.py` (79), `tests/evolution/event_based/test_jaw_arc.py` (144); inventory objects 7.6-7.10 | sonnet |
| C09 | Cue, `Action` | `objects/cue/datatypes.py` (288), `ai/action.py` (31) | `objects/cue/datatypes.rs`, `ai/action.rs` | C01, C03 | cue entries of `unit/objects/params_and_specs.json`; `tests/objects/cue/test_datatypes.py` (50); `Display` of `Cue` equals Python `repr` without the object address line content (`gen_c09.py` if needed) | haiku |
| C10 | AI: aim and pot | `ai/aim/__init__.py` (6), `ai/aim/core.py` (152), `ai/pot/__init__.py` (22), `ai/pot/core.py` (493) | `ai/aim/{mod, core}.rs`, `ai/pot/{mod, core}.rs` | C18 | `unit/ai/*.json` (Unit; `angle_between_vectors` with `Close{rtol: 0, atol: 1e-12}` deg, CONTRACT 5.6); inventory rules 15-18 | sonnet |
| C11 | Layouts and racks | `layouts.py` (563) | `layouts.rs` | C02, C07, C08 | `layouts/*` (seeded racks: positions per blueprint entry Exact, id sets, orientations Exact; see CONTRACT 5.5); `tests/test_layouts.py` (238); inventory objects 10 | sonnet |
| C12 | Events | `events/datatypes.py` (443), `factory.py` (176), `filter.py` (248), `utils.py` (15) | `events/{datatypes, factory, filter, utils}.rs` | C07, C08, C09 | `unit/events/filters.json`, event parts of `serialization/*`; `tests/events/test_datatypes.py` (127), `test_filter.py` (216); inventory objects 6 | sonnet |
| C13 | Config and settings | `config/__init__.py` (399), `config/paths.py` (11) | `config/{mod, paths}.rs` | C01, C03, C08 | `serialization/config/{general_default, general_modified}.*` (bytes on write), `settings_metadata.json` (every field's metadata), `behaviour.json` (missing, malformed, valid files); default `general.yaml` of the port byte-identical to settings.md D.1; never touches a real home (uses `testkit::isolate_config`) | sonnet |
| C14 | Ball-ball resolvers | `physics/resolve/ball_ball/__init__.py` (26), `core.py` (452), `friction.py` (71), `frictional_inelastic/__init__.py` (156), `frictional_mathavan/__init__.py` (280), `frictionless_elastic/__init__.py` (57) | `physics/resolve/ball_ball/{mod, core, friction}.rs`, `.../frictional_inelastic/mod.rs`, `.../frictional_mathavan/mod.rs`, `.../frictionless_elastic/mod.rs` | C04, C07 | `unit/resolve/{frictional_inelastic_*, frictionless_elastic_*, mathavan_collide_balls, ...ball_ball...}.json`; `tests/physics/resolve/ball_ball/test_ball_ball.py` (293), `test_frictional_mathavan.py` (78), `test_make_kiss.py` (437); inventory physics 4.7 | sonnet |
| C15 | Cushion resolvers (without Mathavan) | `ball_cushion/core.py` (327), `han_2005/*` (182), `impulse_frictional_inelastic/*` (147), `stronge_compliant/*` (208), `unrealistic/__init__.py` (83), `resolve/sphere_half_space_collision.py` (62) | `physics/resolve/ball_cushion/core.rs`, `.../han_2005/{mod, model, properties}.rs`, `.../impulse_frictional_inelastic/{mod, model}.rs`, `.../stronge_compliant/{mod, model}.rs`, `.../unrealistic/mod.rs`, `physics/resolve/sphere_half_space_collision.rs` | C04, C06, C07, C08 | `unit/resolve/{han*, resolve_sphere_half_space_collision*, ...cushion...}.json`; `tests/physics/resolve/ball_cushion/{conftest.py (54), test_ball_cushion.py (108), test_make_kiss.py (342), test_make_kiss_circular.py (216)}`; inventory physics 4.5, 4.8 | sonnet |
| C16 | Mathavan 2010 cushion model | `ball_cushion/mathavan_2010/__init__.py` (9), `model.py` (783) | `physics/resolve/ball_cushion/mathavan_2010/{mod, model}.rs` | C04, C07, C08 | `unit/resolve/mathavan2010__*.json` (Iter); inventory physics 4.8 (Mathavan) | sonnet |
| C17 | Pocket, table, off-table and stick resolvers | `ball_pocket/__init__.py` (69), `ball_table/*` (229), `ball_off_table/*` (86), `stick_ball/*` (277) | `physics/resolve/ball_pocket/mod.rs`, `ball_table/{mod, core}.rs`, `ball_table/frictional_inelastic/mod.rs`, `ball_table/frictionless_inelastic/mod.rs`, `ball_off_table/{mod, core}.rs`, `ball_off_table/freeze/mod.rs`, `stick_ball/{mod, core, squirt}.rs`, `stick_ball/instantaneous_point/mod.rs` | C04, C07, C08, C09 | `unit/resolve/{cue_strike, get_squirt_angle, frictional_inelastic_table_resolve_ball_table, frictionless_inelastic_table_resolve_ball_table}.json`; `tests/physics/resolve/ball_off_table/test_freeze.py` (43), `ball_stick/test_squirt.py` (26), `ball_table/test_ball_table.py` (100), `test_frictional_inelastic.py` (60), `test_frictionless_inelastic.py` (26); inventory physics 4.9-4.12 | sonnet |
| C18 | System, MultiSystem, simulation caches | `system/datatypes.py` (749), `evolution/event_based/_utils.py` (27), `cache.py` (219), `config.py` (16) | `system/datatypes.rs`, `evolution/event_based/{_utils, cache, config}.rs` | C04, C12 | `serialization/systems/*` (System and MultiSystem JSON and msgpack, bytes identical on write), `unit/objects/system_methods.json`, `unit/detect/next_transition.json`; `tests/system/test_datatypes.py` (42), `tests/serialize/test_serialize.py` (280); inventory objects 9, physics 1.4, 1.5 | sonnet |
| C19 | Detection A: ball-ball, ball-table, stick-ball | `detect/ball_ball.py` (285), `ball_table.py` (56), `stick_ball.py` (48) | `evolution/event_based/detect/{ball_ball, ball_table, stick_ball}.rs` | C05, C18 | `unit/detect/{get_smallest_approaching_root*, ball_ball_collision_time*, ball_table_collision_time}.json` and the matching `system_*` tables; `tests/evolution/event_based/test_ball_ball.py` (459), `test_ball_table.py` (90), `test_stick_ball.py` (35); inventory physics 2.3, 2.10, 2.11 | sonnet |
| C20 | Detection B: cushions, pockets, off table | `detect/ball_cushion.py` (425), `ball_pocket.py` (216), `ball_off_table.py` (171) | `evolution/event_based/detect/{ball_cushion, ball_pocket, ball_off_table}.rs` | C05, C18 | `unit/detect/{ball_vertical_plane_collision_time, ball_linear_cushion_segment_collision_time, select_ball_linear_cushion_segment_collision_root, ball_vertical_cylinder_collision_time, ball_pocket_collision_time*, ball_off_table_time, off_table_bounds}.json` and `system_*`; `tests/evolution/event_based/test_ball_cushion.py` (193), `test_ball_pocket.py` (132), `test_ball_off_table.py` (365); inventory physics 2.6, 2.8, 2.9 | sonnet |
| C21 | Resolver: registry, YAML, transitions, dispatch | `physics/resolve/__init__.py` (96), `resolver.py` (340), `serialize.py` (99), `transition/__init__.py` (99), `ball_cushion/__init__.py` (65) | `physics/resolve/{mod, resolver, serialize}.rs`, `physics/resolve/transition/mod.rs`, `physics/resolve/ball_cushion/mod.rs` | C13, C14, C15, C16, C17, C18 | `unit/registry/{models, default_resolvers}.json`; `resolver.yaml`/`resolver_3d.yaml` text byte-identical (CONTRACT 4.4); `serialization/config/{resolver_2d_default, resolver_3d_default, resolver_variants/*}` (bytes on write), `behaviour.json` (load/reset rules incl. version mismatch); `display_models` output; `tests/physics/resolve/test_resolver.py` (107); inventory physics 4.1-4.4, 4.13 | sonnet |
| C22 | Evolution: detector, engine, simulate, continuize, introspection | `detect/detector.py` (199), `evolution/engine.py` (71), `continuous.py` (294), `event_based/simulate.py` (212), `introspection.py` (261) | `evolution/event_based/detect/detector.rs`, `evolution/{engine, continuous}.rs`, `evolution/event_based/{simulate, introspection}.rs` | C19, C20, C21 | `unit/detect/event_detector_get_next_event.json` (Step); stepwise parity over `simulation/**` exactly as `fixtures/README.md` "simulation" describes (Step, CONTRACT 5.6); `serialization/introspection/*`; `tests/evolution/test_continuous.py` (140), `test_engine.py` (80), `tests/evolution/event_based/test_detector.py` (82), `test_introspection.py` (101); inventory physics 1.2-1.7, 2.2 | sonnet |
| C23 | Ruleset base, utils, sandbox | `ruleset/datatypes.py` (325), `ruleset/utils.py` (338), `ruleset/sandbox.py` (62) | `ruleset/{datatypes, utils, sandbox}.rs` | C09, C18 | `rules/*` (utils and sandbox cases); `tests/ruleset/_helpers.py` (71) ported as shared helpers inside `tests/c23.rs` (the other rules packages copy what they need into their own test files), `tests/ruleset/test_utils.py` (65); inventory rules 2-4 | sonnet |
| C24 | Nine-ball, three-cushion, sum to three | `ruleset/nine_ball.py` (289), `three_cushion.py` (247), `sum_to_three.py` (160) | `ruleset/{nine_ball, three_cushion, sum_to_three}.rs` | C23 | `rules/*` of these games; `tests/ruleset/test_nine_ball.py` (261), `test_three_cushion.py` (203, with `tests/ruleset/test_shots/*.msgpack` copied to `fixtures/upstream_tests/`), `test_sum_to_three.py` (142); inventory rules 6-8 | sonnet |
| C25 | Eight-ball | `ruleset/eight_ball.py` (582) | `ruleset/eight_ball.rs` | C11, C23 | `rules/*` of eight-ball; `tests/ruleset/test_eight_ball.py` (373); rerack tested on invariants (CONTRACT 5.5); inventory rules 5 | sonnet |
| C26 | Snooker | `ruleset/snooker/__init__.py` (5), `balls.py` (85), `utils.py` (234), `core.py` (310) | `ruleset/snooker/{mod, balls, utils, core}.rs` | C11, C23 | `rules/*` of snooker; `tests/ruleset/test_snooker.py` (223); inventory rules 9-12 | sonnet |
| C28 | Simulation integration tests | (tests only) `tests/evolution/event_based/test_simulate.py` (735), `test_collision_cache_invalidation.py` (189), `tests/events/example_system.msgpack`, `test_data/case*.msgpack` | `crates/pooltool/tests/c28.rs`, `crates/pooltool/benches/` (none required) | C10, C22 | full shots over `simulation/**` (Shot), resolver model variants, 3D shots; the two upstream test files; a timing table (Rust vs the oracle's recorded Python time) in the handoff | sonnet |
| C31 | Public API and ruleset registry | `pooltool/__init__.py` (92), `ruleset/__init__.py` (102), `objects/__init__.py` (61), `events/__init__.py` (56), `evolution/__init__.py` (12), `detect/__init__.py` (31), `physics/__init__.py` (91), `system/__init__.py` (11) | `lib.rs` (re-exports and `VERSION = "0.6.0"`, keep the lint block), `ruleset/mod.rs`, `objects/mod.rs`, `events/mod.rs`, `evolution/mod.rs`, `evolution/event_based/detect/mod.rs`, `physics/mod.rs`, `system/mod.rs` | C10, C22, C24, C25, C26 | every name of the Python `__all__` lists reachable at the same path (a compile test listing them); `get_ruleset` for all games with and without `enforce_rules` | haiku |

## F.3 GUI packages (`crates/pooltool_gui`, `crates/run_pooltool`)

GUI tests follow port/gui.md 7. "Screens" refers to the look-parity list of
CONTRACT.md 10.3, compared on the reference machine with the G19 tool once it
exists (before that, with the oracle PNGs by eye and the gui-spike reference
renders).

| ID | Title | Upstream files (lines) | Rust files owned | Needs | Acceptance | Model |
|---|---|---|---|---|---|---|
| G01 | Panda runtime on Bevy, GUI module tree | `ani/action.py` (45), `constants.py` (51), `globals.py` (93), `tasks.py` (55), `mouse.py` (119) | `lib.rs`, `action.rs`, `constants.rs`, `globals.rs`, `tasks.rs`, `mouse.rs`, `panda/{mod, hpr, nodepath, task, messenger, clock, lerp, window}.rs`; stubs of every other GUI file of port/gui.md 2; `crates/pooltool_gui/Cargo.toml` (all GUI dependencies) | wave 0 | headless tests: HPR conversion against the basis images of gui.md 10; task order, `task.time`, `do_method_later`, add-if-absent; messenger accept/ignore/baseline; key names of gui.md 3.3; mouse delta units; frame limiter at 45 and 5 fps (±10 %); a window of 1400x875 opens on the reference machine | opus: designs the runtime every G package builds on |
| G02 | 2D layer, text, fonts, frame-rate meter | `ani/fonts/__init__.py` (21) + Panda `TextNode`, `DynamicTextFont`, `OnscreenText/Image`, `CardMaker`, `LineSegs` | `fonts.rs`, `panda/{gui2d, text, frame_rate_meter}.rs` | G01, O01 | `fixtures/gui/layout/text_*.json` (O01): tight bounds of sample strings per font, scale, alignment (GuiF32); screen "HUD text sample" | opus: Panda text metrics decide every menu layout |
| G03 | simplepbr, model loader, lights, environment | `ani/environment.py` (326) + simplepbr 0.13.1 shaders + Panda loader conventions | `environment.rs`, `panda/{loader, light}.rs`, `simplepbr/**` (builds on gui-spike's files there) | G01 | screens 3D-1 to 3D-6 (six camera states, PBR off), 3D-7 (PBR on), 3D-8 (shader off); light table of gui.md 10 in a headless test | opus: shader port and render graph in Bevy 0.20 |
| G04 | Scene numerics | `ani/table_box.py` (67), numerics of `ani/utils.py` (~70) | `table_box.rs`, `utils/mod.rs` | G01 | `tests/ani/test_table_box.py` (56), `tests/ani/test_utils.py` (83); `gen_g04.py`: `as_quaternion` on 50 continuized histories (Unit) | haiku |
| G05 | DirectGui widgets, `alignTo`, `TextOverlay` | UI part of `ani/utils.py` (~200) + DirectGui (`DirectFrame`, `Label`, `Button`, `OptionMenu`, `CheckButton`, `Entry`, `ScrolledFrame`, `ScrollBar`) | `panda/directgui/**`, `utils/gui.rs` | G02 | `fixtures/gui/layout/widgets_*.json` (O01): frame bounds, state geometry, popup layout (GuiF32); screens "widget sampler" | opus: re-creates DirectGui behavior from Panda sources |
| G06 | Camera | `ani/camera/__init__.py` (11), `_camera.py` (263), `states/__init__.py` (8) | `camera/{mod, _camera, states}.rs` | G04, C03, C08, X01 | load/store of the six states, `phi`/`theta`, zoom, rotate/move via mouse against traces O03 (GuiF32); `CameraState` JSON round trip | sonnet |
| G07 | Menus | `ani/menu/__init__.py` (13), `_datatypes.py` (1065), `_factory.py` (155), `_registry.py` (62), `menus/*` (111) | `menu/**` | G05, C13 | element positions of the three menus against `fixtures/gui/layout/menu_*.json` (GuiF32); settings writes through the menu change the YAML exactly as Python (C13 tests); screens M-1 to M-3 | sonnet |
| G08 | HUD | `ani/hud.py` (734) | `hud.rs` | G05, C07, C09, C23 | positions, texts and formats of all 8 elements against `fixtures/gui/layout/hud_*.json`; log window fade and order; screen H-1 | sonnet |
| G09 | Ball and table render | `objects/datatypes.py` (`Render`, ~60), `objects/ball/render.py` (495), `objects/table/render.py` (283) | `objects/{mod, datatypes}.rs`, `objects/ball/{mod, render}.rs`, `objects/table/{mod, render}.rs` | G03, G04, G18, C07, C08, C09 | node tree and transforms of a racked table per game against O01 scene dumps; shadow layers; `TableBox`; screens 3D-9 (each game's rack) | sonnet |
| G10 | Cue render and collision solids | `objects/cue/render.py` (272) + Panda collision solids | `objects/cue/{mod, render}.rs`, `panda/collide.rs` | G09 | `tests/objects/cue/test_render.py` (54); `StrokeRecording` against `gen_g10.py`; segment/plane/capsule intersections against Panda (`gen_g10.py`, GuiF32) | sonnet |
| G11 | Scene, playback, off-table tail, system render | `ani/scene.py` (385), `playback.py` (257), `off_table.py` (217), `system/render.py` (73) | `scene.rs`, `playback.rs`, `off_table.rs`, `system/{mod, render}.rs` | G08, G10, C22 | `tests/ani/test_playback.py` (328), `test_off_table.py` (182), `test_off_table_render.py` (135), `test_system_render.py` (54); `playback/*` (continuized histories and sampled poses; Unit for the core numbers, GuiF32 for node transforms) | opus: replaces Panda's interval tree by sampling with identical timing semantics |
| G12 | Modes A and the mode machinery | `ani/modes/__init__.py` (35), `datatypes.py` (159), `menu.py` (79), `purgatory.py` (84), `cam_load.py` (84), `cam_save.py` (86), `game_over.py` (67) | `modes/{mod, datatypes, menu, purgatory, cam_load, cam_save, game_over}.rs` | G06, G07 | traces O03 for menu navigation, purgatory, camera slots; keys.md rows of these modes | sonnet |
| G13 | Aim, view, stroke, cue avoidance | `ani/modes/aim.py` (297), `view.py` (255), `stroke.py` (121), `ani/collision.py` (212) | `modes/{aim, view, stroke}.rs`, `collision.rs` | G11, G12 | traces O03 (aim, english, elevation, power, stroke, view) incl. `min_theta` from cushion and ball contacts (GuiF32) | sonnet |
| G14 | Call shot, ball in hand, pick ball | `ani/modes/call_shot.py` (301), `ball_in_hand.py` (354), `pick_ball.py` (124) | `modes/{call_shot, ball_in_hand, pick_ball}.rs` | G11, G12 | traces O03; decision D4 for pick ball | sonnet |
| G15 | Calculate and shot modes | `ani/modes/calculate.py` (95), `shot.py` (334) | `modes/{calculate, shot}.rs` | G11, G12 | traces O03 (shot playback controls, undo, next/previous shot, game over, quirk Q-GU12) | sonnet |
| G16 | Game, viewer, entry point | `ani/animate.py` (539), `interact.py` (64), `main.py` (17) | `animate.rs`, `interact.rs`, `crates/run_pooltool/src/main.rs`, `crates/run_pooltool/Cargo.toml` | G13, G14, G15 | `tests/ani/test_modes.py` (230) with `conftest.py` (80); full game flow trace O03 (menu → game → escape → menu); `run-pooltool --monitor`; `pooltool_gui::interact::show(&System)` opens the viewer | sonnet |
| G17 | Image file formats | `ani/image/io.py` (166), `ani/image/utils.py` (51) | `image/{mod, io, utils}.rs` | G01 | zip of PNGs, `.npy`, gzip raw, GIF, HDF5 subset (CONTRACT 13 Q3) against `gen_g17.py` files written by Python (read them; files written by Rust read back by Python in the same script) | sonnet |
| G18 | Carom tables in the game | none (deviation D1) | `carom.rs` | G03, C13, carom-tables | for `BILLIARD` tables the carom model of the chosen style loads, its playing surface matches `w`, `l` of the table (tight bounds, GuiF32), the cloth color equals the chosen cloth's factors, every style x cloth renders (screens C-1 to C-12) | sonnet |
| G19 | Look-parity tool | none | `crates/pooltool_gui/examples/look_parity.rs`, `crates/pooltool_gui/src/parity.rs` | G16, O02 | renders every screen of CONTRACT 10.3 at 1400x875 from the oracle's camera state, writes side-by-side PNGs and the metrics of the `Image` class to `target/look-parity/`, and a Markdown report | sonnet |
| G20 | Offscreen image export | `ani/image/interface.py` (113), `FrameStepper` part of `animate.py` (in G16's file: G20 adds `image/interface.rs` only and uses G16's public API) | `image/interface.rs` | G16, G17 | `image_stack` of the example shot at (230, 144) and 30 fps: frame count equals Python's, frames compared with the `Image` class against `gen_g20.py` output | sonnet |

## F.4 Oracle, assets, packaging, documentation

| ID | Title | Files owned | Needs | Acceptance | Model |
|---|---|---|---|---|---|
| O01 | GUI layout dumps | `oracle/gen_gui_layout.py`, `fixtures/gui/layout/**` | oracle | offscreen Panda (no window), isolated home: for every menu (3), the HUD, every `TextOverlay` of the modes, the widget sampler and sample strings in the 3 fonts at the scales used: NodePath name, parent, pos, hpr, scale, tight bounds in aspect2d, text, font, fg color; the racked table node tree per game (scene graph of gui.md 10) | sonnet |
| O02 | Screenshot list and generator | `oracle/gen_screenshots.py`, `fixtures/gui/screens/index.json` (the list of CONTRACT 10.3 with camera states and settings); PNGs go to `target/oracle-screens/` (not versioned) | oracle | renders every screen of CONTRACT 10.3 at 1400x875 with Panda's onscreen pipeline in an offscreen buffer of the same properties | sonnet |
| O03 | Mode traces | `oracle/gen_mode_traces.py`, `fixtures/gui/traces/**` | oracle | scripted input (event names per frame, mouse positions) through the real `Game`/`ShotViewer` with a fixed clock: per frame mode, keymap, camera state, cue state, HUD texts, visible overlays. Must cover every row of `port/keys.md` and settle quirks Q-GU12 (game over) and Q-GU15 (`n` in an entry) | sonnet |
| X01 | Missing runtime assets | `assets/camera_states/*.json` (6 files from `pooltool/ani/camera/states/`), `assets/models/balls/generic_snooker/conversion.json`, `NOTICE` (asset list) | none | files byte-identical to upstream; NOTICE lists them | haiku |
| X02 | Release builds | `.github/workflows/release.yml`, `packaging/**` (scripts, macOS `Info.plist` for an `.app`) | none | on a tag `v*`: builds `run-pooltool` in release mode on windows-latest, ubuntu-latest, macos-latest (arm64), packs it with `assets/` (`pooltool_RUST-<version>-<os>.zip`/`.tar.gz`, a `.app` inside the macOS archive) and attaches the archives to the GitHub release; `workflow_dispatch` dry run passes | sonnet |
| X03 | Documentation | `README.md`, `docs/**` (new: architecture, running the oracle, parity status, settings and the carom deviation, building and packaging) | C31, G16 | every command in the docs runs; links resolve | sonnet |
| X04 | CI extension | `.github/workflows/ci.yml` | C28, G16 | CI runs core and GUI headless tests on all three OS; a job checks that `fixtures/` is in sync with `oracle/` (checksums from `fixtures/README.md`); total CI time stated in the handoff | haiku |
| P01..Pn | Look-parity fixes | files named by the coordinator per fix | G19 report | the screen's metrics pass the `Image` class | sonnet (opus for shading fixes) |
