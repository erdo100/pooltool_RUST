# Appendix E: the GUI (`pooltool.ani` on Bevy 0.20.1)

The GUI crate `crates/pooltool_gui` ports `pooltool/ani/` and the render parts of
`pooltool/objects/*/render.py` and `system/render.py`. The goal is the same look
and feel: same models, textures, fonts, colors, layout, text, key bindings,
camera behavior, frame rate and window. This appendix is binding for every G
package. Facts about the Python side come from `port/inventory/gui_scene.md` and
`port/inventory/gui_ui.md` (copied sections at the end of this file); decisions
are stated here. Bevy API details follow what the wave-0 package `gui-spike`
established in `crates/pooltool_gui` (its handoff and code are the reference
for Bevy usage; this appendix does not restate Bevy APIs).

## 1. Architecture: a small Panda3D on Bevy

pooltool's GUI code is imperative: modes add and remove named tasks, register
key events, move NodePaths, and read globals. Porting it 1:1 is easiest and
safest when the Rust side offers the same primitives. Decision: the crate has a
module `panda` (no Python original) that re-creates the Panda3D/DirectGui
behavior pooltool uses, on top of Bevy; the ported `ani` modules call it the way
the Python code calls Panda.

* **One frame = one exclusive Bevy system** `panda::frame` (`&mut World`) that
  runs, in this order: input polling and event dispatch (`panda::messenger`:
  key and mouse events become Panda event names, handlers registered with
  `accept` run in registration order), then the task manager
  (`panda::task::TaskMgr`: named tasks with `sort` and insertion order, `task.time`
  = seconds since the task was added, `do_method_later`, `cont/done`), then the
  interval/lerp step (`panda::lerp`, sort 20 in Panda), then the collision pass
  (sort 30), then the PBR update (sort 49). After it Bevy extracts and renders.
  Task closures get a `&mut Ctx` that gives access to the Bevy `World`, the
  NodePath API and the `Global` resource (`globals.rs`).
* **Scene graph**: `panda::nodepath::NodePath` is a handle to a Bevy entity with
  a `Transform` and a parent. It offers the Panda methods pooltool uses:
  `attach_new_node`, `reparent_to` (keeps the local transform),
  `wrt_reparent_to` (keeps the world transform), `set_pos/get_pos`,
  `set_hpr/get_hpr`, `set_h/get_h`, `set_p`, `set_r/get_r`, `set_x/y/z`,
  `set_scale/get_scale`, `set_quat/get_quat`, `look_at`, `get_pos(other)`,
  `get_relative_point`, `get_tight_bounds`, `hide/show/is_hidden`,
  `set_alpha_scale/get_color_scale`, `set_color`, `set_transparency`,
  `set_bin`, `set_depth_write`, `set_depth_test`, `set_light_off`, `find(name)`,
  `get_node(name)`, `remove_node`, `set_texture`, `set_two_sided`. Transforms are
  `f32`, like Panda's; values read back with `get_pos` are f32-rounded exactly
  as in Python (inventory gui_scene 17, objects 8.1 `patch=True`).
* **Coordinates**: all game code uses Panda's frame (Z up, right-handed, Y
  forward). `panda::hpr` converts Panda HPR (H about +Z, P about +X, R about +Y,
  applied roll, then pitch, then heading; inventory gui_scene 17 has the basis
  images to test against) to quaternions and matrices. The `render` root entity
  carries the single Z-up to Bevy Y-up rotation; cameras and lights get the
  extra local rotation that maps Panda's +Y forward to Bevy's -Z forward. No other
  module deals with Bevy's axes.
* **2D**: `render2d` (x, z in [-1, 1]) and `aspect2d` (x in [-1.6, 1.6], z in
  [-1, 1] at the locked aspect 1.6) are NodePath roots drawn by an orthographic
  2D camera after the 3D pass (and after the tonemap pass, so the UI is not
  tonemapped, as in Panda where the 2D scene is outside the simplepbr buffer).
  Bins: `"fixed"`, `"gui-popup"` and the default bin keep Panda's draw order.
  `panda::gui2d` provides `OnscreenText`, `OnscreenImage`, `CardMaker` (cards
  textured from PNG/JPEG with border-color wrap), `LineSegs` (thickness in
  pixels) and `TransparencyAttrib.MAlpha` blending.
* **Text**: `panda::text::TextNode` re-creates Panda's `TextNode` layout and
  `DynamicTextFont` look: glyph metrics and kerning from the TTF via
  `ttf-parser`, glyphs rasterized with `ab_glyph` into a texture page at the
  font's pixels-per-unit (Panda default 40; the menu sets 90 for its fonts when
  their pages are empty), drawn as textured quads with linear filtering. It
  reproduces alignments (`ALeft`, `ARight`, `ACenter`), line height, wordwrap,
  `style=1`, shadow, `mayChange`, and `get_tight_bounds()` exactly enough for
  `alignTo` layouts (tolerance class `GuiF32` against oracle dumps). Bevy's own
  `bevy_text` is not used for pooltool text.
* **DirectGui**: `panda::directgui` re-creates `DirectFrame`, `DirectLabel`,
  `DirectButton` (4 states, `pressEffect`, rollover), `DirectOptionMenu` (popup,
  highlight color, marker), `DirectCheckButton` (text indicator `' '`/`'*'`,
  sunken box), `DirectEntry` (editing, focus in/out, Enter command, overflow),
  `DirectScrolledFrame` + `DirectScrollBar` (auto-hide, `pageSize`), the frame
  reliefs of `PGFrameStyle` (FLAT, RAISED, SUNKEN, RIDGE, GROOVE with bevel
  `borderWidth`) and the events `ENTER`, `EXIT`, `WITHIN`, `WITHOUT`, `B1PRESS`,
  `B1RELEASE`. The Panda sources of DirectGui (`direct/gui/*.py`) and the PGui
  behavior are the reference; read them in a Panda3D installation.
* **Rendering**: simplepbr is ported, not approximated with Bevy's
  `StandardMaterial` (section 6).
* **Intervals**: Panda's interval tree (`Sequence`, `Parallel`, `LerpPosQuatInterval`,
  ...) for shot playback is replaced by a pure function of playback time that
  samples the continuized ball histories exactly as the intervals would
  (decision; inventory gui_scene 22). `ShotPlayback` keeps its API and states.
  Short UI animations (`LerpFunc` with `easeInOut`, HUD fades, ball highlight)
  use `panda::lerp`.
* **Simulation thread**: Panda's task chain `"simulation"` (one thread) becomes
  a `std::thread` that owns a clone of the `System` and sends the simulated
  `System` back over a channel; `calculate_view_task` polls it each frame. The
  task named `run_simulation` "exists" while the thread runs.
* **Frame rate**: `panda::clock` limits the frame rate like `ClockObject.MLimited`
  (45 fps while focused, `fps_inactive` = 5 in purgatory, 10000 for offscreen
  rendering) by sleeping at the end of the frame; Bevy runs continuously.
* **Window**: 1400x875 windowed, background clear color (0.04, 0.04, 0.04),
  title `pooltool` (deviation D6: Panda's default title is "Panda"), resizes
  snapped back to aspect 1.6 with the area kept when off by 5 % or more
  (`window_task`), foreground loss goes to purgatory.

## 2. Module map of `crates/pooltool_gui/src`

Mirrors `pooltool/ani` (one Python file = one Rust file; `__init__.py` =
`mod.rs`). G01 creates the whole tree as stubs (like the contract did for the
core crate) and adds all GUI dependencies to `crates/pooltool_gui/Cargo.toml` at
once: `bevy` (workspace), `ttf-parser`, `ab_glyph`, `image` (png, jpeg, gif),
`zip`, `flate2`. No other package edits that manifest.

| Rust file | Python original | Package |
|---|---|---|
| `lib.rs` | `ani/__init__.py` (empty) + plugin | G01 |
| `action.rs` | `ani/action.py` | G01 |
| `constants.rs` | `ani/constants.py` | G01 |
| `globals.rs` | `ani/globals.py` | G01 |
| `tasks.rs` | `ani/tasks.py` | G01 |
| `mouse.rs` | `ani/mouse.py` | G01 |
| `panda/{mod, hpr, nodepath, task, messenger, clock, lerp, window}.rs` | none (Panda3D) | G01 |
| `panda/{gui2d, text, frame_rate_meter}.rs`, `fonts.rs` | none; `ani/fonts/__init__.py` | G02 |
| `panda/{loader, light}.rs`, `simplepbr/**`, `environment.rs` | none (Panda loader, lights, simplepbr); `ani/environment.py` | G03 |
| `table_box.rs`, `utils/mod.rs` | `ani/table_box.py`, numerics of `ani/utils.py` | G04 |
| `panda/directgui/**`, `utils/gui.rs` | none (DirectGui); UI part of `ani/utils.py` | G05 |
| `camera/{mod, _camera, states}.rs` | `ani/camera/*` | G06 |
| `menu/**` | `ani/menu/**` | G07 |
| `hud.rs` | `ani/hud.py` | G08 |
| `objects/{mod, datatypes}.rs`, `objects/ball/render.rs`, `objects/table/render.rs` | `objects/datatypes.py` (`Render`), `objects/ball/render.py`, `objects/table/render.py` | G09 |
| `objects/cue/render.rs`, `panda/collide.rs` | `objects/cue/render.py`; Panda collision solids | G10 |
| `scene.rs`, `playback.rs`, `off_table.rs`, `system/render.rs` | `ani/scene.py`, `playback.py`, `off_table.py`, `system/render.py` | G11 |
| `modes/{mod, datatypes, menu, purgatory, cam_load, cam_save, game_over}.rs` | `ani/modes/...` | G12 |
| `modes/{aim, view, stroke}.rs`, `collision.rs` | `ani/modes/...`, `ani/collision.py` | G13 |
| `modes/{call_shot, ball_in_hand, pick_ball}.rs` | `ani/modes/...` | G14 |
| `modes/{calculate, shot}.rs` | `ani/modes/...` | G15 |
| `animate.rs`, `interact.rs`; `crates/run_pooltool/src/main.rs` | `ani/animate.py`, `interact.py`, `main.py` | G16 |
| `image/{mod, io, utils}.rs`; `image/interface.rs` | `ani/image/__init__.py`, `io.py`, `utils.py`; `ani/image/interface.py` | G17; G20 |
| `carom.rs` | none (deviation D1) | G18 |
| `examples/look_parity.rs` (+ `parity/` helpers) | none (screenshot tool) | G19 |

## 3. Panda3D concept to Bevy

| Panda3D / pooltool | Rust port |
|---|---|
| `ShowBase`, `Global.base/render/loader/task_mgr` | Bevy `App` + `panda` runtime; `Global` is a Bevy resource with `game`, `mode_mgr`, `visual`, `cam`, `mouse`, `hud`, `cue_avoid`, `multisystem` |
| `NodePath` | `panda::nodepath::NodePath` (entity handle, f32 transforms) |
| `loader.loadModel(glb)` | `panda::loader::load_model`: Bevy glTF loader + Panda's conversions: glTF Y-up to Z-up unless the file lists `BP_zup`, sRGB color textures, `alphaMode: BLEND`, double-sided flag, node names kept for `find`; model cache (repeated loads share assets) |
| `getTightBounds()` | computed from mesh vertex positions in the node's frame |
| Lights (`AmbientLight`, `PointLight`, `Spotlight`, `DirectionalLight`) and `setLight` per subtree | `panda::light`: light list uploaded to the simplepbr material; each node stores which lights affect it (Panda's light attribute inheritance) |
| simplepbr `Pipeline` | `simplepbr` module (section 6) |
| `render.set_shader_off()` (`graphics.shader = False`) | `SimplePbrSettings::shader_off`: unlit as Panda where no light is on, the lit classic look of D18 where one is (section 6.3) |
| `taskMgr.add/remove/doMethodLater`, task chains | `panda::task` (section 1) |
| `messenger.send/accept/ignore`, key events | `panda::messenger` (3.3) |
| `ClockObject.MLimited`, `globalClock` | `panda::clock` |
| `MouseWatcher`, relative mouse mode | `mouse.rs` on Bevy cursor events: normalized coordinates x, y in [-1, 1] (y up), deltas in those units; relative mode hides and locks the cursor and accumulates raw motion converted to the same units (x by half the window width, y by half the window height) |
| `WindowProperties` (size, cursor, foreground) | `panda::window` |
| `CollisionTraverser`, `CollisionHandlerQueue`, `CollisionSegment/Plane/Capsule` | `panda::collide`: segment against infinite plane and against capsule, entries with surface point and surface normal in a given frame |
| `OnscreenText`, `OnscreenImage`, `TextNode`, `DynamicTextFont` | `panda::gui2d`, `panda::text` |
| DirectGui widgets | `panda::directgui` |
| Intervals (`Sequence`, `Parallel`, `Wait`, `Lerp*`, `ShowInterval`) | sampling playback (`playback.rs`, `objects/*/render.rs`) and `panda::lerp` for UI lerps |
| `FrameRateMeter` (`show-frame-rate-meter #t`) | `panda::frame_rate_meter` (5.6) |
| offscreen `GraphicsBuffer` + `addRenderTexture(RTMCopyRam)` | render to an image target and read back (G17) |
| `smiley.egg` (camera fixation marker) | a UV sphere of radius 1 with the smiley look reproduced from an oracle screenshot (G06) |

### 3.3 Input event names

Bevy `KeyCode` to Panda names: letters `a`..`z`, digits `0`..`9`, `escape`,
`space`, `enter`, `arrow_left`, `arrow_right`, `arrow_up`, `arrow_down`, `tab`,
`backspace`, `delete`, `shift`, `control`, `alt`. Each key sends `<name>` on
press, `<name>-repeat` on OS key repeat, `<name>-up` on release. Mouse buttons:
`mouse1` (left), `mouse2` (middle), `mouse3` (right) with `-up`; wheel:
`wheel_up`, `wheel_down`. Panda can prefix modifier state (`shift-a`); pooltool binds
no modified keys. Whether a letter pressed while Shift is held still reaches
pooltool's bindings depends on Panda's `ButtonThrower` modifier setup; G01 takes
the behavior from the oracle trace O03 and documents it here through the
coordinator. Typing into a focused `DirectEntry` still sends the
key events (Panda's behavior; quirk Q-GU15 decides `n` in a focused entry from the
oracle trace).

## 4. Mode state machine

`ModeManager` (`modes/datatypes.rs`) is ported literally: `change_mode` =
`end_mode(exit_kwargs)` then `start_mode(mode, enter_kwargs)`; `end_mode` stores
`last_mode`, removes every event registered after the baseline, calls `exit` and
`reset_action_states`. Enter and exit keyword arguments become small structs per
mode (`AimEnter { load_prev_cam: bool }`, `ShotEnter { build_animations, loop_ }`,
`ShotExit { key: ShotExitKey }`, ...). The nested `change_mode(game_over)`
inside `ShotMode::exit` is kept as is (quirk Q-GU12); its visible result is
whatever the literal port produces, checked against the oracle trace O03.

Modes, their mouse mode, tasks and transitions: `port/inventory/gui_ui.md`
sections 4 and 5; the binding table and the transition table are in
`port/keys.md`. Game flow from main menu to game and back: section 8 of this
appendix (copied).

## 5. HUD, menus, overlays (layout facts)

All positions are Panda units in `aspect2d` (x in [-1.6, 1.6], z in [-1, 1]) or
`render2d` where stated. The complete element lists with positions, sizes, fonts,
colors and texts are copied in sections 8 and 9 of this file. Additional facts:

* 5.1 Fonts: `HackNerdFontMono-Regular` (default of `CustomOnscreenText`),
  `LABTSECS` (help hint, `TextOverlay` default), `LABTSECW` (menu titles, buttons,
  entries); files in `assets/fonts/`.
* 5.2 Colors: `TEXT_COLOR (0.1, 0.1, 0.1, 1)`, `INFO_COLOR (1, 1, 0.9, 0.8)`,
  `ERROR_COLOR (0.9, 0.4, 0.4, 0.8)`; HUD texts white unless stated.
* 5.3 Menu backdrop: `menu_background.jpeg` stretched over render2d, logo
  `logo.png` at render2d (0, 0.65) with scale (0.35, 1, 0.308); scrolled area
  frame (-1, 1, -0.9, 0.3), canvas (-1, 1, -3, 1), color (1, 1, 1, 0.2).
* 5.4 `TextOverlay` (used for "Compiling simulation code...", "Calculating
  shot...", "Click to continue...", camera slots, instructions): backdrop over
  render2d in `frame_color`, title `DirectLabel` scale `text_scale * 1.5` at
  `title_pos`, font LABTSECS.
* 5.5 The "Compiling simulation code..." overlay: shown for two rendered frames
  when a game starts, then hidden (decision D3: no warm-up simulation).
* 5.6 Frame-rate meter: Panda's `FrameRateMeter` (top right of render2d, text
  `"{fps:.1f} fps"`, updated every 1.5 s by default, Panda default font and
  colors). G02 reproduces it from an oracle screenshot (O02) and its Panda
  defaults (`frame-rate-meter-*` config variables, all unset by pooltool).

## 6. Scene, lights, shading

### 6.1 Scene and lights

Scene graph, units, HPR convention, ball and shadow nodes, the light table
(ambient 0.1; six spotlights on room and floor; four point lights on the scene;
one directional light straight down on the table subtree, strength 3) and the
model files: copied in section 10 of this file. Light strengths are read once
from the settings when the GUI starts (quirk Q-GS5).

### 6.2 The simplepbr path (`graphics.shader = true`, default)

* The whole 3D scene renders into a 16-bit float RGBA target with 4x MSAA,
  cleared to (0.04, 0.04, 0.04), depth 24.
* Every model uses one material that ports `simplepbr.vert` and `simplepbr.frag`
  (simplepbr 0.13.1 as installed with pooltool's pinned dependencies; the shader
  sources are in a Panda3D venv under `site-packages/simplepbr/shaders.py`) to
  WGSL: Lambert diffuse `1/pi`, GGX specular with Smith visibility, F0 0.04,
  per-light `n.l * color * (diffuse + specular) * spot * shadow * attenuation`,
  attenuation `1 / (c + l*d + q*d^2)` with Panda's `(1, 0, 1)`, spot cone from the
  lens FOV with Panda's `spotCosCutoff` and a ±0.001 smoothstep, lights with
  `dot(color, color) < 0.001` skipped, ambient `(diffuse + specular) * ambient`,
  emission `emissiveFactor * emissive texture`, metallic-roughness texture
  (G = roughness, B = metallic), base color texture sampled as sRGB. Normal maps
  and occlusion maps are **ignored** (simplepbr defaults `use_normal_maps=False`,
  `use_occlusion_maps=False`). Shadows are off (`enable_shadows =
  graphics.shadows`, default false); with `shadows = true` the 512x512 shadow maps
  of the six spotlights are used as simplepbr does. Image-based lighting uses an
  empty environment (zero contribution), as simplepbr's default does.
* A full-screen pass applies simplepbr's `tonemap.frag`:
  `c *= exposure (2^0 = 1); c = max(0, c - 0.004); c = c*(6.2c + 0.5) / (c*(6.2c + 1.7) + 0.06)`,
  output alpha = scene alpha, no further gamma, into the window's non-sRGB
  surface (Panda's framebuffer is not sRGB: `framebuffer-srgb #f`).
* `graphics.physical_based_rendering = true` only swaps model files
  (`room_pbr.glb`, `floor_pbr.glb`, `<table>_pbr.glb` if present); the shader is
  the same.
* `graphics.lights = false`: no lights are created. With no light on at all,
  Panda binds `p3d_LightModel.ambient` as white (`make_light_ambient` in
  `display/shaderInputBinding_impls.cxx`: "we pretend there is an all-white
  ambient light"), so simplepbr draws every object unlit as
  `diffuse + specular` (flat look); the port does the same in
  `panda::light::light_model_ambient`. With lights on and `shader` false the
  directional strength is 1 instead of 3 (inventory gui_scene 11).

### 6.3 The shader-off path (`graphics.shader = false`)

Panda's `render.set_shader_off()` after simplepbr init: Panda's default shader of
the core profile draws texture x color scale, unlit, without the material
factors, and the tonemap pass still applies. The port does exactly that only
where no light is on (`graphics.lights = false`).

With lights on the port deviates on purpose (CONTRACT.md D18, user decision
2026-12-04): Panda's picture was pale and flat (no shape on the balls, the blob
shadows as white discs, whites pulled down by the filmic curve). Lit nodes get a
classic fixed-function look, per pixel: base color (factor x texture x color
scale) times `min(ambient + sum of color x n.l x spot x attenuation, 1)` plus
emission, with pooltool's lights for this mode (directional strength 1), no
specular, no shadow maps (`fragment_classic` in `simplepbr/shaders/pbr.wesl`,
flag `FLAG_LIT` from `LightRig::lit`). The tonemap pass writes the color clamped
to [0, 1] without the curve (`SimplePbrTonemap::plain`, kept in step by
`update_tonemap`). Look-parity 3D-8 is a documented deviation since then.

### 6.4 Camera

Vertical FOV 30 degrees (Panda default), horizontal from the aspect (46.41 deg at
1.6), near 0.02, far 100000. Camera under the fixation node at (2, 0, 0) looking at
it; fixation node under the table node with H -90, R -10, at
`(w/2, l/2, max R)`. `phi = (fixation.H + 180) % 360`, `theta = -fixation.R`.
Zoom scales the camera's local position by `1 - s`. Six stored camera states in
`assets/camera_states/*.json` (inventory gui_scene 10). The f32 drift of Panda's
transforms is part of the behavior (tolerance class `GuiF32`).

## 7. GUI testing

* Without a screen (CI, every OS): the `panda` runtime runs headless (no render
  plugins): tests drive key events through `panda::messenger`, step frames, and
  assert modes, keymaps, camera numbers, HUD texts and widget layout numbers
  (positions, bounds) against oracle dumps O01 and traces O03. These tests live
  in `crates/pooltool_gui/tests/<package-id>.rs`.
* With a GPU (reference machine only): G19's tool renders each screen of the
  look-parity list (CONTRACT.md 10.3) from the same camera state as the oracle
  screenshot O02 and writes a side-by-side image and the metrics of the
  `Image` tolerance class.

---

The remaining sections are copied from the inventories (paths relative to
`pooltool/ani/` unless stated).

## 8. Game flow (copied from gui_ui 6.1)

### 6.1 Game flow: main menu -> game -> back
1. `run-pooltool` -> `Game(config)`; modes initialised; mouse initialised; `change_mode(menu)`; `MenuMode.enter` -> `show_menu("main_menu")` (title, `New Game`, `Settings`, `Quit`).
2. `New Game` (or key `n`) -> `game_setup` menu: back button, title `New Game`, header `Play`, `Start Game`, header `Game Options` + 4 elements (game type, table, enforce rules, 3D physics). Each change writes `general.yaml` immediately. `Settings` -> `settings` menu with 10 elements. Back button -> `main_menu`.
3. `Start Game` button or `n` -> message `enter-game` -> `Game._enter_game()`:
   a. if `Global.game` is None **or** `multisystem` is empty: `_create_system()`: `game_type = settings.gameplay.game_type`; `Ruleset = get_ruleset(game_type, enforce_rules=settings.gameplay.enforce_rules)()`; `players = [Player("Player 1"), Player("Player 2")]`; `table = Table.from_table_specs(prebuilt_specs(settings.gameplay.table_name))`; `balls = get_rack(game_type, table, ball_params=None, ballset=None, spacing_factor=1e-3)`; `cue = Cue.from_game_type(game_type)`; `cue.cue_ball_id = game.shot_constraints.cueball(balls)`; `shot = System(table, balls, cue)`; `multisystem.reset(); append(shot)`; `Global.game = game`.
   b. `MenuRegistry.hide_all()`; `create_scene()`; `visual.cue.hide()`; `cue_avoid.init_collisions()`; `hud.init()` if `settings.graphics.hud`.
   c. JIT warm-up screen: `TextOverlay("Compiling simulation code...", frame_color=(0,0,0,0.4), title_pos=(0,0,0))` shown, `boop(2)` renders two frames, `simulate(System.example(), inplace=True)`, overlay hidden. (A native port has no JIT; keep a no-op or drop, decision for the contract.)
   d. `change_mode(Mode.aim)`.
4. Gameplay loop: aim -> (space | stroke) -> calculate (overlay "Calculating shot..." after 0.25 s) -> shot (playback) -> aim (advance; `Global.game.process_and_advance`, new `System` copy, log messages) ... undo returns to the pre-shot mode.
5. `escape` in any non-menu mode with `shared_task` -> message `close-scene` (`Interface.close_scene` as above) -> `change_mode(menu)`; because `MenuRegistry.hide_all()` had set `_current_menu=None`, the **main menu** is shown again. `Global.game` remains set; next `Start Game` finds `multisystem` empty -> creates a fresh game with the current settings.
6. From any menu `escape` or the `Quit` button -> `sys.exit()`.
7. Window focus loss during a game -> purgatory (overlay "Click to continue..."), click resumes the previous mode; focus loss in menu/purgatory is ignored. Window resizes are snapped to aspect 1.6 (area preserved) when off by 5% or more.

## 9. HUD (copied from gui_ui 2)

## 2. `hud.py` (734 lines)

Imports: `numpy`, DirectGui `OnscreenImage`, `LerpFunc`, `CardMaker, NodePath, TextNode, TransparencyAttrib`; pooltool: `ani.tasks`, `ani.utils` (`CustomOnscreenText`, `alignTo`, `CT/CL/C/LR/CR`),
`ani.constants` (`logo_paths, max_stroke_speed, menu_text_scale, min_stroke_speed, model_dir`), `ani.globals.Global`, `objects.ball.datatypes.{Ball,BallParams}`,
`objects.cue.datatypes.{Cue,CueSpecs}`, `physics.utils.tip_center_offset`, `ruleset.datatypes.BallInHandOptions`, `utils.panda_path`, `utils.strenum`.
numpy/math calls: `np.array` (update_cue), `np.pi`, `np.sin` (BallInHand glow). Randomness none. Numba none. Module singleton `hud = HUD()`.

#### 2.1 Classes
| Class | Kind | State | Methods |
|---|---|---|---|
| `HUDElement` | StrEnum | members `help_text, logo, log_win, english, jack, power, player_stats, ball_in_hand` | |
| `HUD` | plain | `elements: dict[HUDElement, BaseHUDElement]|None`, `initialized: bool` | `init(hide: list[HUDElement]|None)`: build all 8 elements, call each `.init()`, hide requested ones, `initialized=True`, `tasks.add(update_hud, "update_hud")`; `destroy()`; `toggle_help()` (no-op if uninitialized); `update_cue(cue, cue_ball=None)`; `update_hud(task)`; `update_ball_in_hand()`; `update_player_stats()`; `update_log_window()` |
| `BaseHUDElement` | ABC | `dummy_right = NodePath("right_panel_hud")` parented to aspect2d at **(1.25, 0, 0)** | abstract `init/show/hide/destroy` |
| `Help` | BaseHUDElement (does **not** call `super().__init__`) | `row_num`, `help_hint`, `help_node`, `display=False` | `init`, `destroy`, `show`, `hide`, `toggle` |
| `PlayerStats` | BaseHUDElement (no super init) | `top_spot=-0.18, spacer=0.05, scale1=0.06, scale2=0.05, on_screen=[], colors{inactive:(1,1,1,1), active:(0.5,1,0.5,1)}` | `init` (destroys+clears), `init_text_object(i,msg,color,is_active)`, `destroy/show/hide`, `update(game)` |
| `Logo` | BaseHUDElement | `img` | `init/show/hide/destroy` |
| `English` | BaseHUDElement | `dir=model_dir/hud/english, text_scale=0.2, ball_scale=0.15, text_color white; circle, tip_circle, crosshairs, text` | `set(a,b)`, `set_shaft_to_ball_diameter_ratio(r)`, `set_tip_center(a,b)`, `init/show/hide/destroy` |
| `Power` | `NodePath` + BaseHUDElement | `text_scale=0.11`, `fg`, `bg`, `text`; ctor args `min_strike=0.05, max_strike=7` **are unused** (constants used) | `set(V0)`, `init/destroy`; show/hide inherited from NodePath |
| `Jack` | BaseHUDElement | `dir=models/hud/jack, text_scale=0.4; arc, cue_cartoon, rotational_point, text` | `set(theta)`, `init/show/hide/destroy` |
| `LogWindow` | BaseHUDElement (no super init) | `top_spot=-0.95, spacer=0.05, scale1=scale2=0.04, on_screen: deque, on_screen_max=10, fades: dict[text, LerpFunc], colors{bad:(0.8,0.2,0.2,1), neutral:(0.4,0.7,0.9,1), good:(0.2,0.8,0.2,1)}` | `init`, `init_text_object(i,msg,color)`, `destroy`, `_remove_message`, `show/hide`, `broadcast_msg(msg,color)` |
| `BallInHand` | BaseHUDElement | `vertical_position=-0.09, text_scale=0.05, active_color (0.5,1,0.5,1), inactive_color (0.5,0.5,0.5,0.6), text, visible=False, animation_active=False, glow_frequency=1, glow_min=0.7, glow_max=1.0, scale_min=1.0, scale_max=1.02` | `init`, `update(option)`, `animate_glow(task)`, `show/hide/destroy` |

#### 2.2 Behaviour per element (positions in aspect2d; `dR` = `dummy_right` = aspect2d (1.25, 0, 0))
* **update_hud task** (name `update_hud`, runs every frame, always `task.cont`): if `Global.game` is not None: `update_log_window()`, `update_player_stats()`,
  `update_ball_in_hand()`. Then `if help_hint.is_hidden(): help_hint.show()` - **the hint is re-shown every frame**.
* **Help**: hint `CustomOnscreenText(text="Press 'h' to toggle help", font_name="LABTSECS", pos=(-1.55,0.93), scale=0.063 (0.07*0.9), fg white, ALeft, parent aspect2d)`.
  Help body: `help_node = aspect2d.attachNewNode("help")`; each row `CustomOnscreenText(text, style=1, fg white, parent=a2dTopLeft, ALeft, pos=(-1.45 | title -1.55, 0.85 - 0.06*row), scale = 0.07 (title) | 0.049)` then `reparentTo(help_node)`
  (**reparentTo keeps the local transform, so effective position is relative to aspect2d, not a2dTopLeft**: x -1.45/-1.55, z 0.85-0.06*row, rows 0..26). Font: Hack default. Initially hidden (hint hidden too until `update_hud` shows it).
  Text, in order (T = title row): `Exit`(T), `Leave - [escape]`, `Camera controls`(T), `Rotate - [mouse]`, `Pan - [hold v + mouse]`, `Zoom - [hold left-click + mouse]`,
  `Aim controls`(T), `Enter aim mode - [a]`, `Apply english - [hold e + mouse]`, `Elevate cue - [hold b + mouse]`, `Adjust power - [hold x + mouse]`, `Precise aiming - [hold f + mouse]`, `Raise head - [hold t + mouse]`,
  `Shot controls`(T), `Stroke - [hold s] (move mouse down then up)`, `Take next shot - [a]`, `Undo shot - [z]`, `Replay shot - [r]`, `Pause shot - [space]`, `Rewind - [hold left-arrow] (must be paused)`,
  `Fast forward - [hold right-arrow] (must be paused)`, `Slow down - [down-arrow]`, `Speed up - [up-arrow]`,
  `Situational controls (not always active)`(T), `Call shot - [hold c] (mouse, click to confirm ball, mouse, click to confirm pocket)`,
  `Move ball - [hold g] (mouse, click confirm ball, mouse, click to confirm move` (**unclosed parenthesis in upstream**), `Cue different ball - [hold q] (mouse, click to confirm)`.
  `toggle()` flips `help_node` hidden state only (does not update `display`); `show()` shows the hint and (only if `display`, always False) the node; `hide()` hides both.
* **PlayerStats**: `update(game)` is called **every frame**: destroys all text and rebuilds: for `i, player in enumerate(game.players)`: text `f"{player.name}: {game.score[player.name]}"`,
  `pos=(1.55, -0.18 - 0.05*i)`, `scale=0.06` if `i == game.active_idx` else `0.05`, color active (0.5,1,0.5,1)/inactive white, `ARight`, `mayChange=True`, parent aspect2d. Then `Global.game.update_player_stats = False`.
* **Logo**: `OnscreenImage(logo_pt_smaller.png (393x568), pos=(0.94,0,0.89), parent=**render2d**, scale=(0.0392, 1, 0.08))`, transparency MAlpha (render2d: x/z in [-1,1]; image aspect is slightly different from 0.49 - copy the numbers).
* **English**: `circle` = `OnscreenImage(english/circle.png (245x245), parent=dR, scale=0.15)`; `alignTo(circle, dR, CL, C)` then `setZ(-0.65)` => circle centre at aspect2d **(1.40, -0.65)**, radius 0.15 (card -1..1 x scale).
  `tip_circle` = `tip-outline.png (245x245)`, parent circle, `scale = CueSpecs.default().shaft_radius_at_tip / BallParams.default().R` (ball radius = 1 circle unit); `crosshairs.png (41x43)`, parent circle, scale 0.14;
  `text` = Hack, `"(0.000, 0.000)"` initially, `pos=(0,-1.25)` (circle units, i.e. 0.1875 below centre), `scale=0.2` (circle units => 0.03), white, `ACenter`, parent circle.
  `set(a,b)`: `crosshairs.setPos(-a, 0, b)`; `text.setText(f"({a:.3f},{b:.3f})")` (no space after the comma - differs from the initial text). `set_tip_center(a,b)`: `tip_circle.setPos(-a,0,b)`. `set_shaft_to_ball_diameter_ratio(r)`: `tip_circle.setScale(r)`.
* **Power**: `NodePath("powerbar")` parent dR, `setScale(0.3)`, `setPos(0,0,-0.9)` (=> aspect2d (1.25, -0.9), bar width 0.3 spanning x 1.25..1.55, height 0.08*0.3=0.024).
  `fg` = card frame (0,1,-0.04,0.04) color (1,0,0,1); `bg` = card (-1,0,-0.04,0.04), `setPos(1,0,0)`, color (0.5,0.5,0.5,1). `set(V0)`: text `f"{V0:.2f} m/s"`;
  `value = clamp((V0-0.05)/(7-0.05), 0, 1)`; `fg.setScale(value,1,1)`; `bg.setScale(1-value,1,1)` (bg shrinks toward the right end). Text: Hack, `scale=0.11` (in bar units => 0.033), white, ACenter, parent bar, `setPos(0.5,-0.15)`. Start value 2 ("2.00 m/s").
* **Jack**: `arc` = `OnscreenImage(jack/arc.png (200x192), pos=(1.4,0,-0.45), parent=aspect2d, scale=0.075)`; `cue_cartoon` = `OnscreenImage(jack/cue.png (260x16), parent=aspect2d, pos=0, scale=(0.15,1,0.01))`;
  `alignTo(cue_cartoon, dR, CL, C)`; `cue_cartoon.setZ(-0.40)` => cartoon centre (1.40,-0.40), half-extent (0.15, 0.01); `alignTo(arc, cue_cartoon, LR, CR)` => arc centre (1.475, -0.325) (lower-right of arc at the cartoon's right end (1.55,-0.40));
  `rotational_point` = `english/circle.png` image, parent arc, scale 0.15 (in arc units), `alignTo(rotational_point, arc, C, LR)` => at arc-local (1,-1) = aspect2d (1.55,-0.40); `cue_cartoon.wrtReparentTo(rotational_point)` (keeps world position; the cue pivots about its right end).
  `text` = Hack, `"0.00 deg"`, `pos=(-1,-1.4)` (arc units), `scale=0.4` (arc units => 0.03), white, ACenter, parent arc. `set(theta)`: text `f"{theta:.2f} deg"`; `rotational_point.setR(theta)` (Panda roll, degrees).
  `hide()` hides arc and cartoon; `destroy()` removes only the arc.
  (Derived numbers come from my reading of `alignTo`; they should be confirmed against a Python screenshot.)
* **LogWindow**: 10 text slots (`init` creates 10 empty texts, neutral color) at `pos=(-1.55, -0.95 + 0.05*i)`, scale 0.04, ALeft, Hack, `mayChange`. `update_log_window()`: only when `game.log.update`; for each `msg` in `game.log.msgs` skipping `broadcast` and `quiet`:
  `broadcast_msg(f"({elapsed}) {msg}", color=colors[sentiment])`, set `msg["broadcast"]=True`; finally `log.update=False`. (Quiet messages are never marked broadcast, harmless.) `broadcast_msg`: if `len(on_screen) >= 10` pop+remove the **last** (oldest/top) text;
  create the new text at slot 0 with alpha scale 0 (`setAlphaScale(0)`), `appendleft`, re-position all texts to slot i, scale 0.04; fade-in `LerpFunc(setAlphaScale, 0->1, duration 0.6)` started and stored in `fades`; `_remove_message` pauses the fade first. New messages appear at the bottom, older ones move up.
* **BallInHand**: `text="BALL IN HAND"`, Hack, `pos=(1.55,-0.09)`, scale 0.05, color inactive (0.5,0.5,0.5,0.6), ARight, hidden at init. `update(option)` every frame: `option != NONE` -> show, `visible=True`, start task `ball_in_hand_animation` once; else hide, `visible=False`, stop task and reset `setFg(active_color)` + scale 0.05.
  `animate_glow(task)`: if not visible -> `task.done`; `phase = task.time * 1 * 2*pi`; `alpha = 0.7 + 0.3*0.5*(1+sin(phase))`; `scale = 0.05 * (1 + 0.02*0.5*(1+sin(phase)))`; fg = (0.5,1,0.5,alpha). `task.time` = seconds since this task was added.
  Quirk: initial color is the inactive gray but it is never shown in that color (the glow task always sets the active color).
* `HUD.update_cue(cue, cue_ball)`: if `cue_ball` given: `tip_offset_a, tip_offset_b = tip_center_offset(np.array([cue.a, cue.b]), cue.specs.tip_radius, cue_ball.params.R)`; `english.set_tip_center(a,b)`; `english.set_shaft_to_ball_diameter_ratio(cue.specs.shaft_radius_at_tip / cue_ball.params.R)`; then always `english.set(cue.a, cue.b)`, `jack.set(cue.theta)`, `power.set(cue.V0)`.
  Returns silently if the HUD is not initialized.
* `HUD.init(hide=...)`: the `hide` loop uses the **module global** `hud.elements[element].hide()` (`hud.py:62`) rather than `self` (same object in practice). In `ShotViewer.show` the help hint is hidden through this, but `update_hud` shows `help_hint` unconditionally every frame (even with `Global.game is None`), so the hide request for `help_text` is undone one frame later (the help body stays hidden until `h`).
* Draw order/transparency: images use `TransparencyAttrib.MAlpha`.

#### 2.3 Quirk list (file:line)
`hud.py:62` global `hud`; `hud.py:110-111` hint always re-shown; `hud.py:122-124` PlayerStats rebuilt every frame and indexed by string key `"player_stats"` (works because StrEnum); `hud.py:171-173,273-286,550-563` elements not calling `super().__init__` (no `dummy_right`);
`hud.py:238-239` unclosed parenthesis in help text; `hud.py:266-270` `toggle` vs `display`; `hud.py:400` text format without space; `hud.py:429` unused ctor args; `hud.py:546-547` `Jack.destroy` leaves cartoon child to arc; `hud.py:686-688` color reset to active on hide.

---

## 9b. Menus (copied from gui_ui 1)

## 1. `menu/` package

#### 1.1 `menu/__init__.py` (13 lines)
Imports `MenuNavigator, MenuRegistry` and registers `GameSetupMenu, MainMenu, SettingsMenu` into `MenuRegistry`
(import side effect). `__all__ = [MenuNavigator, MenuRegistry]`. Deps: `_registry`, `menus.game_setup`, `menus.main_menu`, `menus.settings`.

#### 1.2 `menu/_registry.py` (62 lines)
| Item | Kind | Detail |
|---|---|---|
| `MenuRegistry` | plain class, class-level state | `_menus: ClassVar[dict[str,type[BaseMenu]]]`, `_current_menu: ClassVar[BaseMenu|None]` |
| `register(menu_class)` | classmethod | `_menus[menu_class.name] = cls` |
| `get_menu_class(name)` | classmethod | KeyError `"Menu '{name}' not registered"` |
| `create_menu(name)` | classmethod | instantiates class (constructor builds backdrop + scroll area) |
| `show_menu(name)` | classmethod | hides current (if any), **creates a fresh instance**, `.show()` |
| `hide_all()` | classmethod | hides current, sets None |
| `get_current_menu()` | classmethod | |
| `MenuNavigator` | plain class, staticmethods | `go_to_menu(name) -> Callable[[],None]` (closure calling `show_menu`); `quit_application()` = `sys.exit()`; `enter_game()` = `Global.base.messenger.send("enter-game")` |

Imports: `sys`, `pooltool.ani.globals.Global`, `menu._datatypes.BaseMenu`.
Quirk: `show_menu` creates a new `BaseMenu` (new `DirectFrame` backdrop + `DirectScrolledFrame`) on every navigation; `BaseMenu.hide()` only
hides, never `destroy()`s them -> hidden frames leak (`_registry.py:31-37`, `_datatypes.py:668-671`). Not behaviour a port must copy.

#### 1.3 `menu/menus/` (all three menus registered by `name`)
`menus/__init__.py` is empty (0 lines).

**`menus/main_menu.py` (34 lines)** - `MainMenu(BaseMenu)`, `name = "main_menu"`.
| Element | Class | Text | Command | Description (info tooltip) |
|---|---|---|---|---|
| title | `MenuTitle` | `Main Menu` | - | - |
| button | `MenuButton` | `New Game` | `go_to_menu("game_setup")` | `Play some pool. Shortcut: n` |
| button | `MenuButton` | `Settings` | `go_to_menu("settings")` | `View and edit available settings.` |
| button | `MenuButton` | `Quit` | `MenuNavigator.quit_application` (sys.exit) | `Closes pooltool. Shortcut: esc` |
Populate order: title, New Game, Settings, Quit. No back button.

**`menus/game_setup.py` (36 lines)** - `GameSetupMenu`, `name = "game_setup"`.
Populate order: back button (`go_to_menu("main_menu")`), title `New Game`, header `Play`, button `Start Game`
(`MenuNavigator.enter_game`, description `Enter the game with the currently selected settings`), header `Game Options`, then
every non-`NONE` field of `settings.gameplay` via `create_elements_from_dataclass` (table in 2).
(`docs/getting_started/interface.md` calls the button "Play now" - stale doc; code says "Start Game".)

**`menus/settings.py` (41 lines)** - `SettingsMenu`, `name = "settings"`.
Populate order: back button (-> main_menu), title `Settings`, header `Graphics`, then every non-`NONE` field of `settings.graphics`.
Function `_fps_wrap(func)`: wraps the `fps` entry's command: `if int(float(value)) < 5: value = "5"`; `func(value)`;
`Global.clock.setFrameRate(settings.graphics.fps)`. Only the `fps` field is patched (`entry["command"] = _fps_wrap(entry["command"])`).
Quirk (`settings.py:11-17`): the clamp runs `int(float(value))` before the field's own try/except, so non-numeric text raises an
uncaught `ValueError` out of the DirectEntry callback instead of showing "Error. Not an integer."; inactive fps is not editable.

#### 1.4 `menu/_factory.py` (155 lines)
Generates menu widgets from settings dataclasses. Imports: `_datatypes.{MenuCheckbox,MenuDropdown,MenuInput}`,
`pooltool.config.{DisplayType,SettingsMetadata,settings}`, `attrs`.
| Function | Purpose |
|---|---|
| `create_elements_from_dataclass(obj) -> Generator[(element, attrs.Attribute)]` | iterate `attrs.fields_dict(obj.__class__)` in declaration order; skip fields whose `SettingsMetadata(**field.metadata).display_type == NONE`; yield `(create_menu_element(obj, field), field)` |
| `create_menu_element(obj, field)` | `current_value = getattr(obj, field.name)`; dispatch through `_menu_item_fn_lookup`; `ValueError` if NONE, `NotImplementedError` if unknown type |
| `_create_checkbox` | `MenuCheckbox.create(name=display_name, initial_state=current_value, description, command=_update_bool)`; command: `with settings.write() as s: setattr(getattr(s, category), field.name, value)` |
| `_create_dropdown` | `MenuDropdown.from_enum(name, enum_class=field.type, initial_selection=current_value, description, command=_update_enum)`; command does `field.type(value)` then same write |
| `_create_integer_input` | `MenuInput.create(..., initial_value=str(current_value), command=_process_input)`; parse `int(float(value))` (so "3.7"->3); `ValueError` -> `TypeError("Error. Not an integer.")`; writes setting; returns `str(numeric_value)` |
| `_create_float_input` | same with `float(value)`, message `Error. Not a float.`; returns `str(float)` (**no current field uses FLOAT**) |
| `_create_string_input` | rejects `field.type is not str` (`"{value} must be a string."`) and `len(value) > 20` (`"Character limit is 20."`); writes; returns value (**no current field uses STRING**) |
Dispatch table keys: CHECKBOX, DROPDOWN, INTEGER, FLOAT, STRING.
Quirk: `field.type` must be the real enum class. `pooltool/config/__init__.py` has `from __future__ import annotations`, and the code never
calls `attrs.resolve_types`; it only works because cattrs (used by `Settings.load/save` when the proxy is created) resolves the types as a
side effect. Do not copy: the Rust port uses real types. Every widget change calls `settings.write()` = read YAML, mutate, **write whole YAML**, invalidate cache.

#### 1.5 `menu/_datatypes.py` (1065 lines) - widgets and `BaseMenu`
Module constants: `TEXT_COLOR (0.1,0.1,0.1,1)`, `FRAME_COLOR (0,0,0,1)`, `TEXT_SCALE 0.05`, `BUTTON_TEXT_SCALE 0.07`,
`AUX_TEXT_SCALE 0.07`, `INPUT_TEXT_SCALE 0.042`, `ERROR_TEXT_SCALE 0.042` (unused), `ERROR_COLOR`, `INFO_COLOR`, `BACKBUTTON_TEXT_SCALE 0.06`,
`HEADING_SCALE 0.12`, `SUBHEADING_SCALE 0.08`, `MOVE 0.02`, `INFO_SCALE 0.025`, `INFO_TEXT_SCALE 0.05`, `MENU_ASSETS = model_dir/"menu"`,
`TITLE_FONT = BUTTON_FONT = "LABTSECW"`.

Classes (all `@attrs.define(kw_only=True)` except Protocol/ABC/registry):

| Class | Kind | Fields (type = default) | Methods |
|---|---|---|---|
| `CleanupProtocol` | `typing.Protocol` | - | `cleanup() -> None` |
| `MenuElementRegistry` | `@attrs.define` | `elements: list[CleanupProtocol] = []` | `add(el)`, `clear()` (calls `cleanup()` on each then empties) |
| `MenuTitle` | attrs | `text: str`, `label: DirectLabel` | `create(text, font=TITLE_FONT)`, `cleanup()` |
| `MenuHeader` | attrs | `text`, `label` | same; scale `SUBHEADING_SCALE` |
| `MenuButton` | attrs | `text`, `command: Callable[[],None]`, `description: str`, `button: DirectButton`, `info_button: DirectButton|None=None` | `create(text, command, description, font=BUTTON_FONT)`, `cleanup()` |
| `MenuBackButton` | attrs | `command`, `button: DirectButton` | `create(command)`, `cleanup()` |
| `MenuText` | attrs | `text`, `wrapped_text`, `label` | `create(text)` (greedy word wrap, max 55 chars: breaks when `columns + len(word) > 55`; counts word lengths without spaces), `cleanup()` |
| `MenuDropdown` | attrs | `name, options: list[str], initial_selection: str, description, command: Callable[[str],None]|None, title: DirectLabel, dropdown: DirectOptionMenu, info_button=None` | `create(name, options, initial_selection="", description="", command=None, title_font, button_font)`, `from_enum(name, enum_class, initial_selection: StrEnum|None, ...)` (options = `[m.value for m in enum_class]`), `cleanup()` |
| `MenuCheckbox` | attrs | `name, initial_state: bool, description, command: Callable[[bool],None]|None, title, checkbox: DirectCheckButton, info_button=None` | `create(name, initial_state=False, description="", command=None, ...)`, `cleanup()` |
| `MenuInput` | attrs | `name, initial_value: str, description, title, message: DirectLabel, direct_entry: DirectEntry, info_button=None, has_focus: bool=False` | `create(*, name, initial_value="", description="", command: Callable[[str],str], title_font, button_font, width=10)`, `_show_error_message(text)`, `reset_value()`, `cleanup()`, property `_task_name = f"hide-error-message-{name}"` |
| `BaseMenu` | `ABC` | class attr `name: str = "_base"`; instance: `title_font, button_font, last_element: NodePath|None, elements: MenuElementRegistry, hovered_entry: str|None (unused), area_backdrop: DirectFrame, area: DirectScrolledFrame`, dynamic `highlighted_menu_button`, `hover_msg` | see 1.5.6 |

Free function: `_load_image_as_plane(filepath, yresolution=600) -> NodePath` (not jitted).

#### 1.5.1 Widget construction details (exact Panda options)
* **MenuTitle**: `DirectLabel(text, scale=0.12, relief=None, text_fg=TEXT_COLOR, text_align=ALeft, text_font=LABTSECW)`.
* **MenuHeader**: same, `scale=0.08`.
* **MenuButton**: `DirectButton(text, text_align=ALeft, text_font=LABTSECW, scale=0.07, geom=_load_image_as_plane(button.png), relief=None, command)`.
  `button.png` is 98x98 and **fully transparent** (alpha extrema 0,0): the geom only contributes (invisible) bounds, +-0.0114 world units.
  Info button (only if `description` non-empty): `DirectButton(text="", text_align=ALeft, scale=0.025, image=info_button.png (128x126), relief=None)`; no command.
  Button states: default DirectButton (4 state nodes, no geom per state, `pressEffect=1`). No colors change on hover; hover = scale (below).
* **MenuBackButton**: `DirectButton(scale=0.06, geom=(backbutton.png, backbutton.png, backbutton_hover.png, backbutton.png) as planes, relief=None, command)`. (States: normal, press, rollover, disabled.) PNGs 456x454 and 435x459.
* **MenuText**: `DirectLabel(text=wrapped, scale=0.05, relief=None, text_fg=TEXT_COLOR, text_align=ALeft, text_font=None)`.
* **MenuDropdown**: title label `DirectLabel(text=name+":", scale=0.07, relief=None, text_fg, ALeft, font LABTSECW)`; dropdown
  `DirectOptionMenu(scale=0.056, items=options, highlightColor=(0.65,0.65,0.65,1), textMayChange=1, text_align=ALeft, text_font=LABTSECW,
  relief=DGG.RIDGE, initialitem=index(initial_selection) or 0, popupMarker_scale=0.6, popupMarker_image=plane(dropdown_marker.png (282x139)),
  popupMarker_relief=None, item_pad=(0.2,0.2), command=command)`; then `dropdown["frameColor"] = (1,1,1,0.3)`.
  `command` receives the selected item string (DirectOptionMenu calls `command(selected_text, *extraArgs)`).
  Empty `initial_selection` -> first option.
* **MenuCheckbox**: title as above; `DirectCheckButton(scale=0.056, boxBorder=0.05, boxPlacement="left", text_align=ALeft, text_font=LABTSECW,
  relief=DGG.RIDGE, frameColor=(1,1,1,0.3), command=wrapped)`, wrapped converts the int to `bool`. Initial state set by
  `checkbox["indicatorValue"] = int(initial_state); checkbox.setIndicatorValue()`. **No `boxImage` is given**, so Panda draws the text
  indicator: `' '` (unchecked) / `'*'` (checked) with `text_pos=(0,-0.2)`, `boxRelief='sunken'`. `checked.png`/`unchecked.png`/`*.svg` in `models/menu/` are **not referenced anywhere**.
  The check button has no text of its own (label is the separate title).
* **MenuInput**: title label; `message = DirectLabel(frameColor=INFO_COLOR, text="Enter to confirm. Esc to cancel.", scale=0.05, parent=aspect2d,
  text_fg, ALeft, pad=(0.2,0.2))`, `message.setBin("gui-popup", 50)`; `DirectEntry(text="", scale=0.042, width=10 (arg), relief=DGG.SUNKEN,
  frameColor=(1,1,1,0.7), text_fg=TEXT_COLOR, text_font=LABTSECW, initialText=initial_value, numLines=1, focus=0, overflow=1)`.
  Callbacks: `command` = `_command(text)`; `focusInCommand` sets `has_focus=True`, `message.show()`; `focusOutCommand` sets `has_focus=False`,
  `entry["focus"]=False`, hides the message unless the error-hide task is pending.
  `_command`: try `cleaned = command(text)`; on **any** `Exception`: `reset_value()` (entry text back to `initial_value`) + `_show_error_message(str(e))`, return.
  Non-str return -> `TypeError(f"{command} must return a string.")` (uncaught). Success: `entry.set(cleaned)`; `initial_value = cleaned`.
  `_show_error_message`: if the task `hide-error-message-<name>` exists, hide + remove it; set `message["frameColor"]=ERROR_COLOR`,
  `message["text"]=error_text`, show; `tasks.add_later(3.0, hide_error, name)`; `hide_error` hides the message and restores INFO_COLOR + default text.
  `has_focus` exists because `entry["focus"]` cannot be read back.
  Info button as above.
* **Info tooltips** (all `info_button`s): `bind(DGG.ENTER, _display_button_info, extraArgs=[description])`, `bind(DGG.EXIT, _destroy_button_info)`.

#### 1.5.2 `_load_image_as_plane(filepath, yresolution=600)`
`tex = loader.loadTexture(panda_path(filepath))`; `tex.setBorderColor((0,0,0,0))`; `setWrapU/V(Texture.WMBorderColor)`;
`CardMaker(f"{filepath} card").setFrame(-W, W, -H, H)` with `W,H = getOrigFileXSize/YSize` (**pixels**, so the card is 2W x 2H);
`card.setTexture(tex)`; `card.setScale(card.getScale()/600)`; `card.flattenLight()`. Net: a card of half-size (W/600, H/600) local units.

#### 1.5.3 `BaseMenu.__init__`
Raises `NotImplementedError` if `name == "_base"`. Loads title/button fonts; **if `title_font.get_num_pages()==0`: `setPixelsPerUnit(90)`**
(a quality knob on the dynamic font; Panda default is 40). Then `_create_backdrop()`, `_create_scrolled_area()`.
* Backdrop: `DirectFrame(frameColor=(0,0,0,1), frameSize=(-1,1,-1,1), parent=render2d)` (full screen, render2d), `.setImage(menu_background.jpeg)` (2560x1440 JPEG, stretched to the frame, i.e. the screen),
  child `OnscreenImage(image=logo.png (1920x1080), pos=(0,0,0.65), parent=backdrop, scale=(0.35,1,0.308), transparency MAlpha)` - coordinates in **render2d** space.
* Scrolled area: `DirectScrolledFrame(frameColor=(1,1,1,0.2), canvasSize=(-1,1,-3,1), frameSize=(-1,1,-0.9,0.3), scrollBarWidth=0.04,
  horizontalScroll_frameSize=(0,0,0,0), parent=aspect2d)`, `setPos(0,0,0)`, `setTransparency(MAlpha)`, `verticalScroll["pageSize"]=0.05`.
  Visible window z in [-0.9, 0.3], canvas z in [-3, 1]. Default DirectScrolledFrame behaviour (`manageScrollBars=1`, `autoHideScrollBars=1`) applies.
* `show()`: `populate()` then show backdrop + area. `hide()`: hide both, `_clear_elements()` (registry clear -> every element `cleanup()` = `removeNode()`s; `last_element=None`).

#### 1.5.4 Layout helpers (`add_*`) - positions in canvas space
All elements are parented to `area.getCanvas()`, stacked with `autils.alignTo(obj, last_element, selfPos, otherPos, gap)` (semantics in 3.1), then x forced:
| Method | Aligns | gap (x,z) | x forced to | other | returns / last_element |
|---|---|---|---|---|---|
| `add_title` | `CT` of label to `CB` of last | (1,1) | -0.8 | if no last: pos (-0.8,0,0.8). Then under line: `LineSegs` color TEXT_COLOR, from (x, z-0.12*0.2) to (0.8, z-0.12*0.2), thickness 2; plus an **invisible** line (color (0,0,0,0)) at z-0.12*0.5 (just adds to bounds = spacing). All grouped in node `title_<menu name>` | node |
| `add_header` | `CT`/`CB` | (0.5,0.5) | -0.8 | first: (-0.8,0,0.8); line at z-0.08*0.15, thickness 1; invisible line at z-0.08*0.4; node `header_<name>` | node |
| `add_button` | `CT`/`CB` | (0,0) | -0.63, then z -= 0.02 (MOVE) | first: (-0.63,0,0.8); binds DGG.ENTER `_highlight_button`, DGG.EXIT `_unhighlight_button`; info button aligned `CR` of info to `CL` of button, then x -= 0.02; group node `button_<text with spaces->_>` | `last_element = button_np` |
| `add_back_button` | none | - | pos (-0.92, 0, 0.22) | parent = `area` itself (not canvas) => fixed in the frame, does not scroll | |
| `add_dropdown` | title `CT`/`CB` of last; dropdown `CL` -> title `CR` | (0,0) | title x -0.63, z -= 0.02; dropdown x += 0.02, z -= 0.005 | info button `CR`/`CL` of title, x -= 0.02; node names `dropdown-<menu>-<name>` / group `dropdown_<name>` | `last_element = dropdown_np` |
| `add_checkbox` | same as dropdown | | same | names `checkbox-...` | `last_element = checkbox_np` |
| `add_text` | `CT`/`CB` | (1,1) | -0.7 | first (-0.7,0,0.8) | label |
| `add_input` | title as above; entry `CL` -> title `CR` with gap (0.5, 0); message `UL` -> entry `LL` gap (0, 0.04) (above the entry; initially hidden) | | title x -0.63, z -= 0.02 | names `input-...`; group `input_<name>` | `last_element = entry_np` |
| `add_element(el)` | dispatch on `MenuCheckbox/MenuDropdown/MenuInput`, else `NotImplementedError` | | | | |
Spaces in names become `_`.
Hover behaviour: `_highlight_button(button, mouse_watcher)` stores it and multiplies its scale by 11/10; `_unhighlight_button` multiplies `highlighted_menu_button.getScale()` by 10/11 (if it still exists). `_display_button_info(msg, mouse_watcher)`: creates `DirectLabel(frameColor=INFO_COLOR, text=msg, scale=0.05, parent=aspect2d, text_fg=TEXT_COLOR, ALeft, pad=(0.2,0.2))`, `setBin("gui-popup",50)`, positioned at the mouse (render2d point -> aspect2d via `aspect2d.getRelativePoint(render2d, (mx,0,my))`) with `z += 0.05` (INFO_SCALE*2); `_destroy_button_info` removes it. The tooltip is created at ENTER time only (does not follow the mouse), and a second ENTER overwrites `hover_msg` without removing the previous one.

#### 1.6 Settings -> menu elements (what the menus show)
`SettingsMetadata(display_name, description, category, display_type)`; `DisplayType` = StrEnum {none, checkbox, dropdown, integer, float, string}.
`SettingsCategory` {graphics, gameplay, system}. Order below = attrs declaration order = menu order.

**Settings menu, header "Graphics" (`GraphicsConfig`)**
| field | type = default | element | name (label shown as `name + ":"`) | description |
|---|---|---|---|---|
| room | bool = True | checkbox | Room | Whether to render the room or not. |
| floor | bool = True | checkbox | Floor | Whether to render the floor or not. |
| table | bool = True | checkbox | Table | Whether to render the table or not. |
| shadows | bool = False | checkbox | Environment Shadows | Whether to render environmental shadows. Ball and cushion shadows are unaffected by this setting. |
| shader | bool = True | checkbox | Advanced Shader | Whether to use the advanced shader. Uncheck for a cartoony visual effect. |
| lights | bool = True | checkbox | Lighting | Whether to render scene lighting. When disabled, uses flat shading. |
| max_lights | int = 13 | NONE (hidden) | Maximum Lights | - |
| physical_based_rendering | bool = False | checkbox | Physically-Based Rendering | Use PBR materials for more realistic lighting and surface appearance. |
| debug | bool = False | checkbox | Debug Visualizations | Show collision shapes and debug wireframes for the table and cue. |
| fps | int = 45 | integer input (with `_fps_wrap`) | Frame Rate | Target frames per second when the application window is active. |
| fps_inactive | int = 5 | NONE (hidden) | Inactive Frame Rate | - |
| hud | bool = True | checkbox | HUD Elements | Show heads-up display elements like english indicator, power gauge, and stroke jack. |

**Game setup menu, header "Game Options" (`GameplayConfig`)**
| field | type = default | element | name | description |
|---|---|---|---|---|
| game_type | `GameType` = NINEBALL | dropdown | Game Type | Choose the type of pool game to play. |
| table_name | `TableName` = SEVEN_FOOT_SHOWOOD | dropdown | Table | Select the table you wish to play on. |
| enforce_rules | bool = False | checkbox | Enforce Rules | Whether to enforce game rules or allow free play. |
| three_dimensional | bool = False | checkbox | 3D Physics | Simulate balls in three dimensions: elevated strikes launch the ball, airborne balls bounce off the table, and cushion contacts respect the nose height. Uses the resolver_3d.yaml physics file. |
| cue_collision | bool = True | NONE (hidden) | Cue Collision | - |
Dropdown option strings (values, in enum order): `GameType`: `Eight Ball`, `Nine Ball`, `Three Cushion`, `Snooker`, `Sum to Three`.
`TableName`: `7 Ft Showood`, `Generic Snooker`, `Billiard (work in progress)`, `Sum to Three (work in progress)`.
`SystemConfig` (window_width, show_frame_rate, sync_video, gl_*, aspect_ratio) has no menu elements.
Settings storage: YAML `~/.config/pooltool/general.yaml` (`GENERAL_CONFIG`), `Settings{graphics, gameplay, system}`; `SettingsProxy.read()` reloads when `write()` invalidated the cache, repairs a malformed file by moving it to `.general.yaml` (dot-prefixed) and writing defaults. Applying `SystemConfig` happens once at import (`loadPrcFileData`).

---

## 9c. alignTo and DirectGui facts (copied from gui_ui 3.1 and 9)

`alignTo` semantics (needed to reproduce every layout): `wB`/`oB` = `(xmin, xmax, zmin, zmax)` of obj/other, taken from `PGItem.getFrame()` for DirectGui widgets, otherwise `getTightBounds()` (or the node position if no bounds / origin), converted into the node's own space.
Index pairs: selfPos=(ix, iz) index into `wB` for x and z; a negative index (-1) means "center" in that axis. `Xsign`/`Zsign` flip so a positive gap always pushes the object **away** (gap in obj-local units, multiplied by obj scale rel. to other).
Result: `obj.setX(other, oB[otherPos.x] - (wB[selfPos.x] + gap.x*Xsign) * obj.getSx(other))`, same for Z. Only X and Z are modified. Requires exact text bounds (Panda `TextNode` line height/advance, including the invisible `LineSegs`).
Quirks: `utils.py` `alignTo` returns None; for `other.getBounds().isEmpty()` it silently uses the node position (e.g. `dummy_right`).

#### 9. Panda3D/DirectGui behaviour the Rust port must re-create (what is not visible in the Python source)
* **Scene graph**: `render2d`/`aspect2d`/`a2dTopLeft`, NodePath transforms (`setPos/Scale/R/Hpr`, `getRelativePoint`, `getTightBounds`, `wrtReparentTo`, `reparentTo` keeps local transform), `setBin("gui-popup", n)`, `setAlphaScale`, `setTransparency(MAlpha)`, `flattenLight`, `CardMaker`, `LineSegs` (thickness in pixels), `TextNode` layout (alignments ALeft/ARight/ACenter, `style=1` plain, `shadow`), `OnscreenImage` (card -1..1 scaled by `scale`), dynamic FreeType fonts (pixels-per-unit, 90 for LABTSECW when its pages are empty).
* **DirectGui** (sources in the venv): `DirectFrame/Label/Button/OptionMenu/CheckButton/Entry/ScrolledFrame`, `PGFrameStyle` reliefs (RAISED, SUNKEN, RIDGE; bevel width `borderWidth (0.1,0.1)`; default `frameColor (0.8,0.8,0.8,1)`), 4 button states (normal, press, rollover, disabled), `pressEffect=1` (button shrinks on press), `DGG.ENTER/EXIT/WITHIN/WITHOUT/B1PRESS/B1RELEASE` events, popup menu with highlight `(0.65,0.65,0.65,1)`, `item_pad`, popup marker; DirectCheckButton text indicator `' '`/`'*'`; DirectEntry editing (cursor, focus in/out callbacks, Enter -> command, overflow=1), DirectScrolledFrame (vertical bar `scrollBarWidth 0.04`, auto-hide, `pageSize`), `DGG.getDefaultClickSound()` = None.
* **Tasks/Intervals/Messenger**: per-frame tasks with `task.time` (seconds since the task was added), `doMethodLater`, task chains (`"simulation"` thread), `LerpFunc` with `easeInOut` blend, `Parallel`, `messenger.send/accept/ignore/get_events`, key events `name`, `name-up`, `name-repeat`, `-down` for mouse, `wheel_up/down`.
* **Window**: foreground flag (`win.get_properties().foreground`), size requests, cursor hidden/absolute/relative mouse modes, frame limiter (`ClockObject.MLimited`, `setFrameRate`), frame-rate meter.

## 10. Scene, lights, camera states (copied from gui_scene 10, 11, 14, 17, 19)

### Stored camera states (`camera/states/*.json`, `camera_states` keys = stem)
All: `cam_hpr=[90,0,0]`, `cam_pos=[x,0,0]`.

| key | cam_pos x | fixation_hpr (h,p,r) | fixation_pos (x,y,z) |
|---|---|---|---|
| `7_foot_corner_pocket_zoom` | 0.8877744674682617 | 225.21421813964844, 0, -90 | -0.014271017163991928, -0.015246783383190632, 0.028574999421834946 |
| `7_foot_offcenter` | 2.3037445545196533 | 236.4763946533203, 0, -33.249542236328125 | 0.38408195972442627, 0.445207804441452, 0.028574999421834946 |
| `7_foot_overhead` | 2.7021524906158447 | 360, 0, -90 | 0.4953, 0.9906, 0.028575 |
| `7_foot_overhead_zoom` | 2.4403839111328125 | 360.08721923828125, 0, -90 | 0.4971153438091278, 0.9921055436134338, 0.028574999421834946 |
| `7_foot_side_pocket_zoom` | 0.8877744674682617 | 539.9400634765625, 0, -90 | -0.06284356117248535, 0.9896487593650818, 0.028574999421834946 |
| `rack` | 0.6356099247932434 | 449.1177062988281, 0, -8.975286483764648 | 0.49657145142555237, 1.5977919101715088, 0.028574999421834946 |

Roll = -theta, so overhead = theta 90. Quirks: stored headings are not normalised (539.94, 449.1), harmless for `phi = (H+180) % 360`. Files are in mixed formatting (one is single-line); parse generically. `image/interface.py` default is `7_foot_offcenter`; mode code also loads `last_scene`/user-saved states from `Camera.states` (not from disk).

**All lights** (the Panda light "forward" axis is +Y of the light node; HPR as in section 14):

| key / name | type | pos (before + offset) | hpr | color (RGBA) | attenuation | lens | shadow | illuminates |
|---|---|---|---|---|---|---|---|---|
| (`alight`) | AmbientLight | - | - | (0.1,0.1,0.1,1) (a_str 0.1) | - | - | - | `render` (everything) |
| `under_bar_1_1` (id 0) | Spotlight | (-4.0343, 0.83994, 0.97004) | (-90,-95,0) | 2*(0.8,0.8,0.6) = (1.6,1.6,1.2,1) | (1,0,1) | fov 60, near 0.01, far 1, focal 0.01 | caster 512x512 | room, floor |
| `under_bar_1_2` (id 1) | Spotlight | (-4.0343, -1.78035, 0.97004) | (-90,-95,0) | same | same | far 1 | same | room, floor |
| `under_bar_1_3` (id 2) | Spotlight | (-4.0343, 3.18681, 0.97004) | (-90,-95,0) | same | same | far 1 | same | room, floor |
| `under_bar_2_1` (id 3) | Spotlight | (1.6281, -4.7401, 0.96149) | (0,-95,0) | same | same | far 1 | same | room, floor |
| `under_bar_2_2` (id 4) | Spotlight | (3.0487, -4.7401, 0.96149) | (0,-95,0) | same | same | far 1 | same | room, floor |
| `cues` (id 5) | Spotlight | (0.068, -4.811+0.04, 2.2599-0.04) = (0.068, -4.771, 2.2199) | (0,-100,0) | 4*(0.8,0.8,0.6) = (3.2,3.2,2.4,1) (default strength 4) | same | fov **(30,30)**, near 0.01, far 2, focal 0.01 | caster 512x512 | room, floor |
| plight key 8 (id 2, "cocktail corner") | PointLight | (4.0877-0.08, 3.5745, 2.2042) = (4.0077, 3.5745, 2.2042) | - | 4*(0.8,0.8,0.6) = (3.2,3.2,2.4,1) | (1,0,1) | - | none | node `scene` (so room, floor, table, balls, cue) |
| plight key 5 (id 0, "above bar #1") | PointLight | (-4.1358+0.08, 1.9538, 2.2042) = (-4.0558, 1.9538, 2.2042) | - | same | same | - | - | `scene` |
| plight key 6 (id 1) | PointLight | (-4.1358+0.08, -1.281, 2.2042) | - | same | same | - | - | `scene` |
| plight key 7 (id 3, "above bar #2") | PointLight | (2.1875, -4.811+0.08, 2.1823) = (2.1875, -4.731, 2.1823) | - | same | same | - | - | `scene` |
| dlight key 0 (id 0) | DirectionalLight | - | (0,-90,0) (points straight down) | 3*(0.8,0.8,0.7) = (2.4,2.4,2.1,1) | n/a | - | `shadows=False` | node `table` only (`render.find("scene").find("table")`; balls, cue, shadows are children of it) |

Lights end up as: room/floor lit by ambient + 6 spots + 4 points; table subtree (table, balls, cue, ball shadows) lit by ambient + 4 points + 1 directional; the table's `table` node name means the null-model "table" node as well. Dict keys of `plights` (8,5,6,7) and `slights` are only for removal; `dlights` is created only in `load_lights` (no `__init__` entry; `unload_lights` reads it only after the `lights_loaded` guard, but `Global.render.clearLight()` runs before that guard, environment.py:303).

`settings.graphics.max_lights = 13` >= 11 non-ambient lights, so nothing is dropped; simplepbr is initialised with `max_lights=13`. Lens `far`/`near` only matter for the shadow-map frustum; the pbr shader uses attenuation `1/(c + l*d + q*d^2)` with `d` = view-space distance to the light, spot cone via lens FOV (`spotCosCutoff`, smoothstep +-0.001), and ignores Panda's spot `exponent` (default 50).
Quirks: (1) light parameters from settings are frozen at import (above). (2) `shadow=True` is hard-coded, so shadow casters are always created (512x512 buffers for 6 spots) even though `simplepbr` gets `enable_shadows=settings.graphics.shadows` (default False) and then no shadow lookups happen; simplepbr's update task disables PointLight casters. (3) `fov=60` int vs `(30,30)` tuple. (4) PBR model paths in `init()` are not existence-checked: `*_pbr.glb` are excluded from the PyPI wheel by `pyproject.toml` source-exclude, so `physical_based_rendering=True` crashes room/floor loading in a pip install (table models fall back, see `TableModelDescr.get_path`). All four `*_pbr.glb` exist in the Rust `assets/`. (5) `get_slight` uses the literal name `slight_{light_id}`; ids are unique per type. (6) `self.lights_height` unused.
Imports: `ani.constants` (model_dir), `ani.globals`, `config.settings`, `utils.panda_path`. IO: glTF model loading only (section 14). Randomness/numpy: none.

#### Panda3D configuration (every setting)
Set by pooltool, in `config/__init__.py:68-79` `SystemConfig.apply_settings()` via `loadPrcFileData("", ...)`, executed at import of `pooltool.config` (`config/__init__.py:399`, reads the user settings file first):
- `show-frame-rate-meter #t` (`show_frame_rate` default True)
- `win-size 1400 875` (`window_width=1400` default, `window_height = int(1400/1.6)`)
- `fullscreen #f` (hard-coded; comment: fullscreen broken)
- `sync-video #f` (`sync_video` default False)
- `gl-check-errors #f` (default False)
- `gl-version 3 2` (defaults 3, 2)
No other prc variable is set anywhere in the package (grep over `loadPrc*`, `ConfigVariable*`, `.prc`: only this). No window title, no icon, no `framebuffer-multisample`/`multisamples`, no `framebuffer-srgb`, no gamma, no `textures-power-2`, no shader generator call.
Other runtime state: background colour `(0.04, 0.04, 0.04)` (animate.py:132); clock `MLimited` at `settings.graphics.fps = 45` (inactive 5 fps in purgatory mode; offscreen 10000); `Texture.set_textures_power_2(ATS_none)` and `render.set_antialias(M_auto)` set by simplepbr; default window fb props = Panda defaults (depth 1 bit min, color 3, no explicit MSAA); offscreen: RGB 8-8-8, alpha 0, depth 24.
Panda defaults that matter (measured): lens `default-fov 30` (vertical), `near 1.0 / far 100000` (camera near set to 0.02), `textures-power-2 down`, `background-color 0.41 0.41 0.41`, `load-display pandagl`, `framebuffer-srgb #f`, `support-threads #t`. The lens aspect ratio follows the window (1.6 => hfov 46.41 deg for vfov 30).
simplepbr (`panda3d-simplepbr`, `init = Pipeline`, called with `enable_shadows=settings.graphics.shadows` (default False), `max_lights=settings.graphics.max_lights` (13)); all other parameters default, each overridable via prc `simplepbr-*` (none set): `msaa_samples=4`, `use_normal_maps=False`, `use_emission_maps=True`, `use_occlusion_maps=False`, `exposure=0.0` (shader multiplier `2**exposure`), `shadow_bias=0.005`, `enable_fog=False`, `use_330` (true because gl-version is `3 2`), `enable_hardware_skinning=use_330`, `sdr_lut=None`, `env_map=None` (an empty environment: `EnvMap.create_empty()` and a BRDF LUT `brdf_lut.txo`), `calculate_normalmap_blue=True`. Pipeline steps: FilterManager renders the whole scene into a 16-bit float RGBA buffer (`float_color`, `srgb_color=False`, depth 24, multisamples 4) then a full-screen quad applies the tonemap shader: `c *= exposure; c = max(0, c - 0.004); c = c*(6.2*c + 0.5) / (c*(6.2*c + 1.7) + 0.06)` (Hejl/Burgess-Dawson filmic curve, output alpha = scene alpha, no extra gamma); `render` gets the PBR shader (`simplepbr.vert/.frag`: GGX specular, Smith visibility, Lambert diffuse `1/pi`, F0 0.04, per-light `n.l * color * (diffuse + spec) * spotsmooth * shadow * attenuation`, lights with `dot(color,color) < 0.001` skipped; IBL from spherical-harmonics irradiance + prefiltered env map (empty => zero) ; ambient `(diffuse_color + spec_color) * ambient`; emission `material.emission * emission texture`), a fallback `Material('simplepbr-fallback')` on `render`, `render.set_antialias(M_auto)`, and a per-frame task `"simplepbr update"` (sort 49) that sets `camera_world_position`, copies the window clear colour into the filter buffer, and swaps shadow-caster shaders. Source of the shaders: `site-packages/simplepbr/shaders.py` of a Panda3D venv (simplepbr.vert/.frag, tonemap.frag, post.vert, shadow.vert/.frag).
`settings.graphics.shader == False` -> `render.set_shader_off()` after simplepbr init (fixed-function look; with `gl-version 3 2` core profile; behaviour to be confirmed by the oracle; the post-process quad has its own shader and is unaffected).

#### Non-PBR vs PBR
simplepbr is ALWAYS initialised and renders EVERY model through the same PBR shader; `settings.graphics.physical_based_rendering` (default False) only chooses different model files: `room_pbr.glb`/`floor_pbr.glb` (environment.py:41-46), `TableModelDescr.get_path(use_pbr)` -> `<name>_pbr.glb` if exists else `<name>.glb`. Measured differences between the glb pairs (glTF JSON): `room_pbr.glb` 15.0 MB vs `room.glb` 7.3 MB, 150 vs 145 nodes, 20 vs 15 images; `floor_pbr.glb` 13.2 MB vs 3.3 MB, 4 vs 2 images (adds a `normalTexture` and metallicRoughness texture); `seven_foot_showood_pbr.glb` 13.2 MB vs 5.3 MB, 14 vs 13 meshes, 4 vs 3 images (`good_wood` gains `metallicRoughnessTexture`); `null_pbr.glb` identical to `null.glb` (2316 B); `snooker_generic` has no pbr variant (it already carries normal and metal-roughness textures). With simplepbr defaults normal maps and occlusion maps are IGNORED (`use_normal_maps=False`, `use_occlusion_maps=False`), so the visible PBR gain is the metallic-roughness texture (G = roughness, B = metallic multiply the factors) and emissive maps. No shader differences between the paths, and the lights are the same.

#### 17. Scene graph, units, axes, nodes

Units: metres, f64 in the physics, f32 in Panda nodes (so the Python render path round-trips through f32: positions from `getPos()` are f32). Axes: right-handed, Z up, Panda3D conventions. Playing surface occupies `0<=x<=w`, `0<=y<=l`, cloth at z=0 (ball centre z = R). Long axis is Y (`l > w`; the stored overhead fixation pos (0.4953, 0.9906) is the centre of the 7 ft table, i.e. w=0.9906, l=1.9812). Table origin = the playing surface's (0,0) corner.
HPR convention (verified with Panda): H rotates about +Z (H=90 maps +X to +Y; basis images under H=90: x->(0,1,0), y->(-1,0,0)); P rotates about +X (P=90: y->(0,0,1), z->(0,-1,0)); R rotates about +Y (R=90: x->(0,0,-1), z->(1,0,0)); composed as roll first, then pitch, then heading (row vectors; example HPR (30,20,10): images of x,y,z are (0.8232,0.5438,-0.1632), (-0.4698,0.8138,0.3420), (0.3188,-0.2049,0.9254)). Forward/look axis of nodes, cameras and lights is +Y. `lookAt(fixation)` from (2,0,0) gives HPR (90,0,0).
Tree (node names):
```
render
|- scene                         (created by Interface.create_scene)
|  |- table                      (real model: the glb root renamed "table", reparented to scene; null model: empty node "table" with the null plane child scaled (w, l, 1))
|  |  |- ball_<id>_position      ("pos": position + quaternion animated)
|  |  |  |- ball_<id>            ("ball": empty; carries ball_csphere_<id> capsule collision node)
|  |  |  |- <ball .glb root>     ("sphere": scaled by R / model_R, model_R = (tight x-extent)/2; orientation node)
|  |  |- shadow_<id>             (pos (x,y,shadow z); 20 stacked copies of the `shadow` model, scale model_scale*linspace(0.4,0.9,20)[i], z = 0.0005*(1 - i/20), alpha scale exp(-i/20); depth write off; MAlpha)
|  |  |- cue_stick_focus         (pos = cue ball pos; H = phi+180, R = -theta)
|  |  |  |- cue_stick            (Y = -tip_offset_a*R, Z = tip_offset_b*R; X animated for the stroke)
|  |  |  |  |- cue_stick_model   (cue .glb; pos (R_ball,0,0))
|  |  |  |  |  |- cue_cseg       (CollisionSegment)
|  |  |- cushion_cplane_<id>     (4 collision planes, only with cue_collision)
|  |  |- [camera_fixation + smiley marker + camera]  (fixation is attachNewNode of the table node)
|  |- room, floor                (pos = (w/2, l/2, -table.height))
|- alight, slight_*, plight_*, dlight_*   (attached to render, positions offset by (w/2, l/2, -table.height))
```
Ball model scaling: `sphere_node.setScale(R / ((M - m)[0]/2))` with tight bounds of the loaded model; ball `pos` node `setPos(*rvw[0])`; initial orientation from `Ball.initial_orientation` (`pos` quat and `sphere` quat, `Quat(*q)` is `(r,i,j,k)`); `reset_angular_integration` folds `pos` rotation into `sphere` (`sphere.quat = sphere.quat * pos.quat`) and zeroes `pos` HPR. Ball texture: `tex.set_minfilter(FT_linear)` (no mipmaps; pole-artifact workaround). Null table: 1x1 plane model scaled `(w,l,1)`, blue base color (0.0418, 0.2404, 0.8000), cushions as white 3 px `LineSegs`, pockets as 100-point circles, all `set_shader_auto(True)`. Debug (`settings.graphics.debug`): collision nodes shown, bounding box wire in orange (1,0.5,0), 2 px, light off, depth test off, bin `fixed` 0.
Ball shadow task `update_shadow_<id>` (every frame): hide with hidden ball; `bottom = max(pos.z - R - shadow.z, 0)`; hidden if `>= 0.13`; else `f = bottom/0.13`, `alpha = exp(-5f) * pos.getColorScale()[3]`, `scale = 1 + 2f`.
Ball playback (Python, per ball): LerpPosQuatInterval/LerpPosInterval/LerpFunc intervals built from the continuized history (`dt = 0.01*speed`); energetic states = `{spinning, sliding, rolling, airborne}`; stationary stretches become a single constant interval; the off-table fade `_set_fade` uses alpha `base_alpha*(1-fraction)`, fade window `[left_table_at + 0.5, left_table_at + 1.0]` (sim time).
Cue animation: each stroke step is `LerpPosInterval(cue_stick, duration=dt_i, pos=(x_{i+1}, y, z))` over the last `MAX_STROKE_SECONDS = 1.0` s of a `StrokeRecording`.

#### 19. Models: loading and glTF options

Loading: `Global.loader.loadModel(panda_path(path))` (Panda `Loader`, model cache on by default: repeated loads of the same path return a copy of the cached model). Used for: room, floor, table (`TableModelDescr.get_path` incl. `null`), balls and ball shadows (`BallSet.ball_path(id)` -> `<set>/<model_id>.glb`, `conversion.json` maps ids to models; fallback `pooltool_pocket/cue.glb`; shadow = `<set>/shadow.glb`), cue (`models/cue/<name>/cue.glb`, `name = cue.model_name or "cue"`), HUD/menu models (out of scope), and the built-in `smiley.egg`.
glTF: the plugin `panda3d-gltf` (entry point `panda3d.loaders: glb/gltf = gltf._loader:GltfLoader`) registered by ShowBase; **no custom options are passed**. `GltfSettings` defaults apply, each overridable by prc var `gltf-<name>` (none set): `collision_shapes='builtin'`, `skip_axis_conversion=False` (glTF Y-up -> Panda Z-up conversion ON unless the file lists `BP_zup`), `no_srgb=False` (3/4-component colour textures get `F_srgb`/`F_srgb_alpha` so they are sampled as sRGB), `legacy_materials=False`, `skip_animations=False`, `flatten_nodes=False`, `animation_fps=30`. Double-sided materials set `setTwoSided`; `alphaMode: BLEND` honoured (e.g. table `shadow` material, baseColor alpha 0.5739).
Table model facts: `seven_foot_showood.glb`: 13 meshes (cushion_long, cushion_short, frame, pocket_corner_holder, pocket_side_holder, bevel_*, legs, ...) with materials cloth, good_wood, pocket, black_plastic, diamonds, shadow; the null model contains extra `Light` and `Camera` glTF nodes (ignored by the loader unless KHR lights are used). Table extent (`bounding_box`) comes from `getTightBounds()` of the loaded table model in its own frame (the null plane scaled by `w, l, 1`).
Asset list for the scene in Rust `assets/`: `models/room/{room,floor}{,_pbr}.glb`, `models/table/{null,seven_foot_showood,snooker_generic}/...`, `models/cue/{cue,cue_snooker}/cue.glb`, `models/balls/*`, fonts, logos. The unit sphere `smiley.egg` is not in the repo: it is a radius-1 sphere with a smile, so Rust needs its own sphere of radius 1 (scaled by 0.0025 initially, then `0.0012*min(dist,1.5)`).
