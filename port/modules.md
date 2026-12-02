# Appendix A: module map

Generated from the contract's mapping script; every Python file of `pooltool/` at the
pinned commit is listed (174 files, 29114 lines, counted like `wc -l`).
"Package" is the work package that owns the Rust file (`port/packages.md`); "contract"
means the contract branch wrote it and nobody changes it without a contract change.

| Python file | Lines | Rust file | Package | Note |
|---|---:|---|---|---|
| `pooltool/__init__.py` | 92 | `crates/pooltool/src/lib.rs` | C31 | top-level API: `pub use` re-exports, `VERSION` |
| `pooltool/ai/__init__.py` | 0 | `crates/pooltool/src/ai/mod.rs` | contract | empty package |
| `pooltool/ai/action.py` | 31 | `crates/pooltool/src/ai/action.rs` | C09 |  |
| `pooltool/ai/aim/__init__.py` | 6 | `crates/pooltool/src/ai/aim/mod.rs` | C10 |  |
| `pooltool/ai/aim/core.py` | 152 | `crates/pooltool/src/ai/aim/core.rs` | C10 |  |
| `pooltool/ai/pot/__init__.py` | 22 | `crates/pooltool/src/ai/pot/mod.rs` | C10 | PottingConfig |
| `pooltool/ai/pot/core.py` | 493 | `crates/pooltool/src/ai/pot/core.rs` | C10 |  |
| `pooltool/ani/__init__.py` | 0 | `crates/pooltool_gui/src/lib.rs` | G01 | GUI crate root, plugin, module tree |
| `pooltool/ani/action.py` | 45 | `crates/pooltool_gui/src/action.rs` | G01 |  |
| `pooltool/ani/animate.py` | 539 | `crates/pooltool_gui/src/animate.rs` | G16 |  |
| `pooltool/ani/camera/__init__.py` | 11 | `crates/pooltool_gui/src/camera/mod.rs` | G06 |  |
| `pooltool/ani/camera/_camera.py` | 263 | `crates/pooltool_gui/src/camera/_camera.rs` | G06 |  |
| `pooltool/ani/camera/states/__init__.py` | 8 | `crates/pooltool_gui/src/camera/states.rs` | G06 | reads assets/camera_states/*.json |
| `pooltool/ani/collision.py` | 212 | `crates/pooltool_gui/src/collision.rs` | G13 | cue avoidance |
| `pooltool/ani/constants.py` | 51 | `crates/pooltool_gui/src/constants.rs` | G01 | `model_dir` comes from `pooltool::assets` |
| `pooltool/ani/environment.py` | 326 | `crates/pooltool_gui/src/environment.rs` | G03 | room, floor, lights |
| `pooltool/ani/fonts/__init__.py` | 21 | `crates/pooltool_gui/src/fonts.rs` | G02 |  |
| `pooltool/ani/globals.py` | 93 | `crates/pooltool_gui/src/globals.rs` | G01 | Bevy resources instead of ShowBase globals |
| `pooltool/ani/hud.py` | 734 | `crates/pooltool_gui/src/hud.rs` | G08 |  |
| `pooltool/ani/image/__init__.py` | 29 | `crates/pooltool_gui/src/image/mod.rs` | G17 |  |
| `pooltool/ani/image/interface.py` | 113 | `crates/pooltool_gui/src/image/interface.rs` | G20 | offscreen rendering |
| `pooltool/ani/image/io.py` | 166 | `crates/pooltool_gui/src/image/io.rs` | G17 |  |
| `pooltool/ani/image/utils.py` | 51 | `crates/pooltool_gui/src/image/utils.rs` | G17 |  |
| `pooltool/ani/menu/__init__.py` | 13 | `crates/pooltool_gui/src/menu/mod.rs` | G07 |  |
| `pooltool/ani/menu/_datatypes.py` | 1065 | `crates/pooltool_gui/src/menu/_datatypes.rs` | G07 |  |
| `pooltool/ani/menu/_factory.py` | 155 | `crates/pooltool_gui/src/menu/_factory.rs` | G07 |  |
| `pooltool/ani/menu/_registry.py` | 62 | `crates/pooltool_gui/src/menu/_registry.rs` | G07 |  |
| `pooltool/ani/menu/menus/__init__.py` | 0 | `crates/pooltool_gui/src/menu/menus/mod.rs` | G07 |  |
| `pooltool/ani/menu/menus/game_setup.py` | 36 | `crates/pooltool_gui/src/menu/menus/game_setup.rs` | G07 |  |
| `pooltool/ani/menu/menus/main_menu.py` | 34 | `crates/pooltool_gui/src/menu/menus/main_menu.rs` | G07 |  |
| `pooltool/ani/menu/menus/settings.py` | 41 | `crates/pooltool_gui/src/menu/menus/settings.rs` | G07 |  |
| `pooltool/ani/modes/__init__.py` | 35 | `crates/pooltool_gui/src/modes/mod.rs` | G12 | `all_modes` |
| `pooltool/ani/modes/aim.py` | 297 | `crates/pooltool_gui/src/modes/aim.rs` | G13 |  |
| `pooltool/ani/modes/ball_in_hand.py` | 354 | `crates/pooltool_gui/src/modes/ball_in_hand.rs` | G14 |  |
| `pooltool/ani/modes/calculate.py` | 95 | `crates/pooltool_gui/src/modes/calculate.rs` | G15 |  |
| `pooltool/ani/modes/call_shot.py` | 301 | `crates/pooltool_gui/src/modes/call_shot.rs` | G14 |  |
| `pooltool/ani/modes/cam_load.py` | 84 | `crates/pooltool_gui/src/modes/cam_load.rs` | G12 |  |
| `pooltool/ani/modes/cam_save.py` | 86 | `crates/pooltool_gui/src/modes/cam_save.rs` | G12 |  |
| `pooltool/ani/modes/datatypes.py` | 159 | `crates/pooltool_gui/src/modes/datatypes.rs` | G12 | Mode, BaseMode, ModeManager |
| `pooltool/ani/modes/game_over.py` | 67 | `crates/pooltool_gui/src/modes/game_over.rs` | G12 |  |
| `pooltool/ani/modes/menu.py` | 79 | `crates/pooltool_gui/src/modes/menu.rs` | G12 |  |
| `pooltool/ani/modes/pick_ball.py` | 124 | `crates/pooltool_gui/src/modes/pick_ball.rs` | G14 |  |
| `pooltool/ani/modes/purgatory.py` | 84 | `crates/pooltool_gui/src/modes/purgatory.rs` | G12 |  |
| `pooltool/ani/modes/shot.py` | 334 | `crates/pooltool_gui/src/modes/shot.rs` | G15 |  |
| `pooltool/ani/modes/stroke.py` | 121 | `crates/pooltool_gui/src/modes/stroke.rs` | G13 |  |
| `pooltool/ani/modes/view.py` | 255 | `crates/pooltool_gui/src/modes/view.rs` | G13 |  |
| `pooltool/ani/mouse.py` | 119 | `crates/pooltool_gui/src/mouse.rs` | G01 |  |
| `pooltool/ani/off_table.py` | 217 | `crates/pooltool_gui/src/off_table.rs` | G11 |  |
| `pooltool/ani/playback.py` | 257 | `crates/pooltool_gui/src/playback.rs` | G11 |  |
| `pooltool/ani/scene.py` | 385 | `crates/pooltool_gui/src/scene.rs` | G11 |  |
| `pooltool/ani/table_box.py` | 67 | `crates/pooltool_gui/src/table_box.rs` | G04 |  |
| `pooltool/ani/tasks.py` | 55 | `crates/pooltool_gui/src/tasks.rs` | G01 |  |
| `pooltool/ani/utils.py` | 274 | `crates/pooltool_gui/src/utils/mod.rs` + utils/gui.rs | G04 + G05 | split: numerics (`as_quaternion`, `get_quat_from_vector`, `normalize`, `multiply_cw`, `get_list_of_Vec3s_from_array`) in `utils/mod.rs` (G04); `CustomOnscreenText`, `TextOverlay`, `alignTo`, anchors in `utils/gui.rs` (G05) |
| `pooltool/config/__init__.py` | 399 | `crates/pooltool/src/config/mod.rs` | C13 | plus the carom settings (deviation D1) |
| `pooltool/config/paths.py` | 11 | `crates/pooltool/src/config/paths.rs` | C13 | own directory, see CONTRACT.md 7 |
| `pooltool/constants.py` | 79 | `crates/pooltool/src/constants.rs` | contract | written by the contract; C01 adds the fixture test |
| `pooltool/error.py` | 48 | `crates/pooltool/src/error.rs` | C01 | the contract wrote the `Error` enum; C01 adds the boxed formatting |
| `pooltool/events/__init__.py` | 56 | `crates/pooltool/src/events/mod.rs` | C31 | re-exports only |
| `pooltool/events/datatypes.py` | 443 | `crates/pooltool/src/events/datatypes.rs` | C12 |  |
| `pooltool/events/factory.py` | 176 | `crates/pooltool/src/events/factory.rs` | C12 |  |
| `pooltool/events/filter.py` | 248 | `crates/pooltool/src/events/filter.rs` | C12 |  |
| `pooltool/events/utils.py` | 15 | `crates/pooltool/src/events/utils.rs` | C12 |  |
| `pooltool/evolution/__init__.py` | 12 | `crates/pooltool/src/evolution/mod.rs` | C31 | re-exports only |
| `pooltool/evolution/continuous.py` | 294 | `crates/pooltool/src/evolution/continuous.rs` | C22 |  |
| `pooltool/evolution/engine.py` | 71 | `crates/pooltool/src/evolution/engine.rs` | C22 |  |
| `pooltool/evolution/event_based/__init__.py` | 0 | `crates/pooltool/src/evolution/event_based/mod.rs` | contract | empty package |
| `pooltool/evolution/event_based/_utils.py` | 27 | `crates/pooltool/src/evolution/event_based/_utils.rs` | C18 |  |
| `pooltool/evolution/event_based/cache.py` | 219 | `crates/pooltool/src/evolution/event_based/cache.rs` | C18 |  |
| `pooltool/evolution/event_based/config.py` | 16 | `crates/pooltool/src/evolution/event_based/config.rs` | C18 |  |
| `pooltool/evolution/event_based/detect/__init__.py` | 31 | `crates/pooltool/src/evolution/event_based/detect/mod.rs` | C31 | re-exports only |
| `pooltool/evolution/event_based/detect/ball_ball.py` | 285 | `crates/pooltool/src/evolution/event_based/detect/ball_ball.rs` | C19 |  |
| `pooltool/evolution/event_based/detect/ball_cushion.py` | 425 | `crates/pooltool/src/evolution/event_based/detect/ball_cushion.rs` | C20 |  |
| `pooltool/evolution/event_based/detect/ball_off_table.py` | 171 | `crates/pooltool/src/evolution/event_based/detect/ball_off_table.rs` | C20 |  |
| `pooltool/evolution/event_based/detect/ball_pocket.py` | 216 | `crates/pooltool/src/evolution/event_based/detect/ball_pocket.rs` | C20 |  |
| `pooltool/evolution/event_based/detect/ball_position_polynomial.py` | 49 | `crates/pooltool/src/evolution/event_based/detect/ball_position_polynomial.rs` | C04 |  |
| `pooltool/evolution/event_based/detect/ball_table.py` | 56 | `crates/pooltool/src/evolution/event_based/detect/ball_table.rs` | C19 |  |
| `pooltool/evolution/event_based/detect/detector.py` | 199 | `crates/pooltool/src/evolution/event_based/detect/detector.rs` | C22 |  |
| `pooltool/evolution/event_based/detect/quartic_coefficients.py` | 98 | `crates/pooltool/src/evolution/event_based/detect/quartic_coefficients.rs` | C05 |  |
| `pooltool/evolution/event_based/detect/stick_ball.py` | 48 | `crates/pooltool/src/evolution/event_based/detect/stick_ball.rs` | C19 |  |
| `pooltool/evolution/event_based/detect/torus.py` | 343 | `crates/pooltool/src/evolution/event_based/detect/torus.rs` | C05 |  |
| `pooltool/evolution/event_based/introspection.py` | 261 | `crates/pooltool/src/evolution/event_based/introspection.rs` | C22 |  |
| `pooltool/evolution/event_based/simulate.py` | 212 | `crates/pooltool/src/evolution/event_based/simulate.rs` | C22 |  |
| `pooltool/game/__init__.py` | 7 | `crates/pooltool/src/game/mod.rs` | contract | re-exports `GameType` |
| `pooltool/game/datatypes.py` | 19 | `crates/pooltool/src/game/datatypes.rs` | contract | written by the contract |
| `pooltool/interact.py` | 64 | `crates/pooltool_gui/src/interact.rs` | G16 | `show()` |
| `pooltool/layouts.py` | 563 | `crates/pooltool/src/layouts.rs` | C11 |  |
| `pooltool/main.py` | 17 | `crates/run_pooltool/src/main.rs` | G16 | `run-pooltool` |
| `pooltool/objects/__init__.py` | 61 | `crates/pooltool/src/objects/mod.rs` | C31 | re-exports only |
| `pooltool/objects/ball/__init__.py` | 0 | `crates/pooltool/src/objects/ball/mod.rs` | contract | empty package |
| `pooltool/objects/ball/datatypes.py` | 586 | `crates/pooltool/src/objects/ball/datatypes.rs` | C07 |  |
| `pooltool/objects/ball/params.py` | 210 | `crates/pooltool/src/objects/ball/params.rs` | C07 |  |
| `pooltool/objects/ball/render.py` | 495 | `crates/pooltool_gui/src/objects/ball/render.rs` | G09 |  |
| `pooltool/objects/ball/sets.py` | 169 | `crates/pooltool/src/objects/ball/sets.rs` | C07 |  |
| `pooltool/objects/cue/__init__.py` | 0 | `crates/pooltool/src/objects/cue/mod.rs` | contract | empty package |
| `pooltool/objects/cue/datatypes.py` | 288 | `crates/pooltool/src/objects/cue/datatypes.rs` | C09 |  |
| `pooltool/objects/cue/render.py` | 272 | `crates/pooltool_gui/src/objects/cue/render.rs` | G10 | includes `StrokeRecording` |
| `pooltool/objects/datatypes.py` | 75 | `crates/pooltool/src/objects/datatypes.rs` + `crates/pooltool_gui/src/objects/datatypes.rs` | C07 + G09 | split: `NullObject` in core (C07), `Render` in the GUI (G09) |
| `pooltool/objects/table/__init__.py` | 0 | `crates/pooltool/src/objects/table/mod.rs` | contract | empty package |
| `pooltool/objects/table/collection.py` | 114 | `crates/pooltool/src/objects/table/collection.rs` | C08 |  |
| `pooltool/objects/table/components.py` | 448 | `crates/pooltool/src/objects/table/components.rs` | C08 |  |
| `pooltool/objects/table/datatypes.py` | 259 | `crates/pooltool/src/objects/table/datatypes.rs` | C08 |  |
| `pooltool/objects/table/layout.py` | 342 | `crates/pooltool/src/objects/table/layout.rs` | C08 |  |
| `pooltool/objects/table/render.py` | 283 | `crates/pooltool_gui/src/objects/table/render.rs` | G09 | carom model via `crate::carom` (G18) |
| `pooltool/objects/table/specs.py` | 196 | `crates/pooltool/src/objects/table/specs.rs` | C08 |  |
| `pooltool/physics/__init__.py` | 91 | `crates/pooltool/src/physics/mod.rs` | C31 | re-exports only |
| `pooltool/physics/dimensionality.py` | 35 | `crates/pooltool/src/physics/dimensionality.rs` | contract | written by the contract |
| `pooltool/physics/evolve/__init__.py` | 210 | `crates/pooltool/src/physics/evolve/mod.rs` | C04 |  |
| `pooltool/physics/resolve/__init__.py` | 96 | `crates/pooltool/src/physics/resolve/mod.rs` | C21 | `display_models` |
| `pooltool/physics/resolve/ball_ball/__init__.py` | 26 | `crates/pooltool/src/physics/resolve/ball_ball/mod.rs` | C14 | registry + slot enum |
| `pooltool/physics/resolve/ball_ball/core.py` | 452 | `crates/pooltool/src/physics/resolve/ball_ball/core.rs` | C14 |  |
| `pooltool/physics/resolve/ball_ball/friction.py` | 71 | `crates/pooltool/src/physics/resolve/ball_ball/friction.rs` | C14 |  |
| `pooltool/physics/resolve/ball_ball/frictional_inelastic/__init__.py` | 156 | `crates/pooltool/src/physics/resolve/ball_ball/frictional_inelastic/mod.rs` | C14 |  |
| `pooltool/physics/resolve/ball_ball/frictional_mathavan/__init__.py` | 280 | `crates/pooltool/src/physics/resolve/ball_ball/frictional_mathavan/mod.rs` | C14 |  |
| `pooltool/physics/resolve/ball_ball/frictionless_elastic/__init__.py` | 57 | `crates/pooltool/src/physics/resolve/ball_ball/frictionless_elastic/mod.rs` | C14 |  |
| `pooltool/physics/resolve/ball_cushion/__init__.py` | 65 | `crates/pooltool/src/physics/resolve/ball_cushion/mod.rs` | C21 | registries + slot enums (needs C15 and C16) |
| `pooltool/physics/resolve/ball_cushion/core.py` | 327 | `crates/pooltool/src/physics/resolve/ball_cushion/core.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/han_2005/__init__.py` | 11 | `crates/pooltool/src/physics/resolve/ball_cushion/han_2005/mod.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/han_2005/model.py` | 132 | `crates/pooltool/src/physics/resolve/ball_cushion/han_2005/model.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/han_2005/properties.py` | 39 | `crates/pooltool/src/physics/resolve/ball_cushion/han_2005/properties.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/impulse_frictional_inelastic/__init__.py` | 13 | `crates/pooltool/src/physics/resolve/ball_cushion/impulse_frictional_inelastic/mod.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/impulse_frictional_inelastic/model.py` | 134 | `crates/pooltool/src/physics/resolve/ball_cushion/impulse_frictional_inelastic/model.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/mathavan_2010/__init__.py` | 9 | `crates/pooltool/src/physics/resolve/ball_cushion/mathavan_2010/mod.rs` | C16 |  |
| `pooltool/physics/resolve/ball_cushion/mathavan_2010/_plots.py` | 253 | (not ported) | - | matplotlib development script, not on the library path |
| `pooltool/physics/resolve/ball_cushion/mathavan_2010/model.py` | 783 | `crates/pooltool/src/physics/resolve/ball_cushion/mathavan_2010/model.rs` | C16 |  |
| `pooltool/physics/resolve/ball_cushion/stronge_compliant/__init__.py` | 13 | `crates/pooltool/src/physics/resolve/ball_cushion/stronge_compliant/mod.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/stronge_compliant/model.py` | 195 | `crates/pooltool/src/physics/resolve/ball_cushion/stronge_compliant/model.rs` | C15 |  |
| `pooltool/physics/resolve/ball_cushion/unrealistic/__init__.py` | 83 | `crates/pooltool/src/physics/resolve/ball_cushion/unrealistic/mod.rs` | C15 |  |
| `pooltool/physics/resolve/ball_off_table/__init__.py` | 25 | `crates/pooltool/src/physics/resolve/ball_off_table/mod.rs` | C17 |  |
| `pooltool/physics/resolve/ball_off_table/core.py` | 35 | `crates/pooltool/src/physics/resolve/ball_off_table/core.rs` | C17 |  |
| `pooltool/physics/resolve/ball_off_table/freeze/__init__.py` | 26 | `crates/pooltool/src/physics/resolve/ball_off_table/freeze/mod.rs` | C17 |  |
| `pooltool/physics/resolve/ball_pocket/__init__.py` | 69 | `crates/pooltool/src/physics/resolve/ball_pocket/mod.rs` | C17 |  |
| `pooltool/physics/resolve/ball_table/__init__.py` | 30 | `crates/pooltool/src/physics/resolve/ball_table/mod.rs` | C17 |  |
| `pooltool/physics/resolve/ball_table/core.py` | 53 | `crates/pooltool/src/physics/resolve/ball_table/core.rs` | C17 |  |
| `pooltool/physics/resolve/ball_table/frictional_inelastic/__init__.py` | 94 | `crates/pooltool/src/physics/resolve/ball_table/frictional_inelastic/mod.rs` | C17 |  |
| `pooltool/physics/resolve/ball_table/frictionless_inelastic/__init__.py` | 52 | `crates/pooltool/src/physics/resolve/ball_table/frictionless_inelastic/mod.rs` | C17 |  |
| `pooltool/physics/resolve/models.py` | 234 | `crates/pooltool/src/physics/resolve/models.rs` | contract | written by the contract |
| `pooltool/physics/resolve/resolver.py` | 340 | `crates/pooltool/src/physics/resolve/resolver.rs` | C21 |  |
| `pooltool/physics/resolve/serialize.py` | 99 | `crates/pooltool/src/physics/resolve/serialize.rs` | C21 |  |
| `pooltool/physics/resolve/sphere_half_space_collision.py` | 62 | `crates/pooltool/src/physics/resolve/sphere_half_space_collision.rs` | C15 |  |
| `pooltool/physics/resolve/stick_ball/__init__.py` | 20 | `crates/pooltool/src/physics/resolve/stick_ball/mod.rs` | C17 |  |
| `pooltool/physics/resolve/stick_ball/core.py` | 37 | `crates/pooltool/src/physics/resolve/stick_ball/core.rs` | C17 |  |
| `pooltool/physics/resolve/stick_ball/instantaneous_point/__init__.py` | 187 | `crates/pooltool/src/physics/resolve/stick_ball/instantaneous_point/mod.rs` | C17 |  |
| `pooltool/physics/resolve/stick_ball/squirt.py` | 33 | `crates/pooltool/src/physics/resolve/stick_ball/squirt.rs` | C17 |  |
| `pooltool/physics/resolve/stronge_compliant.py` | 579 | `crates/pooltool/src/physics/resolve/stronge_compliant.rs` | C06 |  |
| `pooltool/physics/resolve/transition/__init__.py` | 99 | `crates/pooltool/src/physics/resolve/transition/mod.rs` | C21 |  |
| `pooltool/physics/utils.py` | 309 | `crates/pooltool/src/physics/utils.rs` | C04 |  |
| `pooltool/ptmath/__init__.py` | 53 | `crates/pooltool/src/ptmath/mod.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/roots/__init__.py` | 23 | `crates/pooltool/src/ptmath/roots/mod.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/roots/_quartic_numba.py` | 742 | `crates/pooltool/src/ptmath/roots/_quartic_numba.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/roots/core.py` | 157 | `crates/pooltool/src/ptmath/roots/core.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/roots/quadratic.py` | 52 | `crates/pooltool/src/ptmath/roots/quadratic.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/roots/quartic.py` | 10 | `crates/pooltool/src/ptmath/roots/quartic.rs` | ptmath | wave 0, done |
| `pooltool/ptmath/utils.py` | 415 | `crates/pooltool/src/ptmath/utils.rs` | ptmath | wave 0, done |
| `pooltool/ruleset/__init__.py` | 102 | `crates/pooltool/src/ruleset/mod.rs` | C31 | `get_ruleset` registry + re-exports |
| `pooltool/ruleset/datatypes.py` | 325 | `crates/pooltool/src/ruleset/datatypes.rs` | C23 |  |
| `pooltool/ruleset/eight_ball.py` | 582 | `crates/pooltool/src/ruleset/eight_ball.rs` | C25 |  |
| `pooltool/ruleset/nine_ball.py` | 289 | `crates/pooltool/src/ruleset/nine_ball.rs` | C24 |  |
| `pooltool/ruleset/sandbox.py` | 62 | `crates/pooltool/src/ruleset/sandbox.rs` | C23 |  |
| `pooltool/ruleset/snooker/__init__.py` | 5 | `crates/pooltool/src/ruleset/snooker/mod.rs` | C26 |  |
| `pooltool/ruleset/snooker/balls.py` | 85 | `crates/pooltool/src/ruleset/snooker/balls.rs` | C26 |  |
| `pooltool/ruleset/snooker/core.py` | 310 | `crates/pooltool/src/ruleset/snooker/core.rs` | C26 |  |
| `pooltool/ruleset/snooker/utils.py` | 234 | `crates/pooltool/src/ruleset/snooker/utils.rs` | C26 |  |
| `pooltool/ruleset/sum_to_three.py` | 160 | `crates/pooltool/src/ruleset/sum_to_three.rs` | C24 |  |
| `pooltool/ruleset/three_cushion.py` | 247 | `crates/pooltool/src/ruleset/three_cushion.rs` | C24 |  |
| `pooltool/ruleset/utils.py` | 338 | `crates/pooltool/src/ruleset/utils.rs` | C23 |  |
| `pooltool/serialize/__init__.py` | 67 | `crates/pooltool/src/serialize/mod.rs` | C03 | `Value`, `Structure`, hooks |
| `pooltool/serialize/convert.py` | 95 | `crates/pooltool/src/serialize/convert.rs` | C03 |  |
| `pooltool/serialize/serializers.py` | 67 | `crates/pooltool/src/serialize/serializers.rs` | C03 |  |
| `pooltool/system/__init__.py` | 11 | `crates/pooltool/src/system/mod.rs` | C31 | re-exports only |
| `pooltool/system/datatypes.py` | 749 | `crates/pooltool/src/system/datatypes.rs` | C18 |  |
| `pooltool/system/render.py` | 73 | `crates/pooltool_gui/src/system/render.rs` | G11 |  |
| `pooltool/utils/__init__.py` | 183 | `crates/pooltool/src/utils/mod.rs` | C01 | `panda_path` and `classproperty` not ported |
| `pooltool/utils/dataclasses.py` | 29 | `crates/pooltool/src/utils/dataclasses.rs` | C01 |  |
| `pooltool/utils/strenum.py` | 46 | `crates/pooltool/src/utils/strenum.rs` | contract | the `str_enum!` macro, written by the contract |

## Rust files with no Python original (core crate)

| Rust file | Package | What it replaces |
|---|---|---|
| `crates/pooltool/src/assets.rs` | C01 | locates the `assets/` directory (replaces `ani.constants.model_dir`) |
| `crates/pooltool/src/compat/json.rs` | C03 | `json.dump(indent=2)` / `json.load` with bare NaN/Infinity |
| `crates/pooltool/src/compat/mod.rs` | contract | replacements for the Python standard library, numpy, scipy, json, msgpack and PyYAML |
| `crates/pooltool/src/compat/msgpack.rs` | C03 | `msgpack.packb/unpackb` (use_bin_type=True) with msgpack_numpy arrays |
| `crates/pooltool/src/compat/numpy.rs` | C02 | numpy routines: `isclose`, `allclose`, `arange`, `linspace`, `searchsorted`, `diff`, `argmax`, `array_equal`, 2x2 `linalg.det` |
| `crates/pooltool/src/compat/py_random.rs` | C02 | the `random` module: `seed(int)`, `random()`, `choice`, `_randbelow`, `getrandbits` |
| `crates/pooltool/src/compat/python.rs` | C01 | CPython semantics: float repr, `%`, `//`, `round`, `int()`, `textwrap.fill`, `collections.Counter` |
| `crates/pooltool/src/compat/scipy.rs` | C02 | `scipy.optimize.toms748` (TOMS748Solver of scipy 1.18.1) |
| `crates/pooltool/src/compat/yaml.rs` | C03 | `yaml.dump(sort_keys=False)` / `yaml.safe_load` for the settings and resolver files |
| `crates/pooltool/src/testkit/fixtures.rs` | contract | fixture loading |
| `crates/pooltool/src/testkit/mod.rs` | contract | test support: fixtures and tolerances (CONTRACT.md 5.6) |
| `crates/pooltool/src/testkit/tol.rs` | contract | the tolerance table in code |

The GUI crate's files without a Python original are listed in `port/gui.md` section 2.
