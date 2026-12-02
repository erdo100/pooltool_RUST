<!-- Copied from the wave-0 inventory; corrections are in CONTRACT.md section 0.3 and win over this text. -->

# Inventory: pooltool/ani (scene side) at 05297116 (pooltool 0.6.0)

Scope: `pooltool/ani/` without `menu/`, `hud.py`, `modes/`. Upstream root: `<upstream>/pooltool`.
Paths below are relative to `pooltool/ani/` unless stated. Line counts are `wc -l`.
Facts about Panda3D defaults were measured with a Panda3D venv (panda3d 1.11.0 dev, panda3d-gltf 1.3.0, panda3d-simplepbr 0.13.1; upstream requires `simplepbr>=0.12.0`, `panda3d-gltf>=1.2.0`, panda3d 1.11.0.dev4085+shaderpipeline.388 off macOS, `>=1.10.13,<1.11` on macOS). Read-only use, nothing changed.

## 0. Module table

| module | lines | contents |
|---|---|---|
| `action.py` | 45 | `Action` StrEnum (40 members) |
| `animate.py` | 539 | `ShowBaseConfig`, `Interface`, `FrameStepper`, `ShotViewer`, `Game`, window task |
| `camera/__init__.py` | 11 | exports, global `cam = Camera()` |
| `camera/_camera.py` | 263 | `Camera`, `CameraState` |
| `camera/states/__init__.py` | 8 | `camera_states` dict loaded from 6 JSON files |
| `collision.py` | 212 | `CueAvoid`, global `cue_avoid` |
| `constants.py` | 51 | sensitivities, `ball_highlight`, `model_dir`, `logo_paths` |
| `environment.py` | 326 | `Environment` (room, floor, lights) |
| `fonts/__init__.py` | 21 | font registry/loader; 3 TTF files |
| `globals.py` | 93 | `Global` namespace, `require_showbase` |
| `image/__init__.py` | 29 | re-exports |
| `image/interface.py` | 113 | offscreen rendering to numpy |
| `image/io.py` | 166 | image stack storage (zip/hdf5/npy/gzip) |
| `image/utils.py` | 51 | `ImageExt`, `gif`, `rgb2gray`, PIL helpers |
| `mouse.py` | 119 | `MouseMode`, `Mouse`, global `mouse` |
| `off_table.py` | 217 | render-only tail of a ball that left the table |
| `playback.py` | 257 | `PlaybackState`, `ShotPlayback` |
| `scene.py` | 385 | `SceneComponents`, `SceneController`, global `visual` |
| `table_box.py` | 67 | `TableBox` |
| `tasks.py` | 55 | task manager / event wrappers |
| `utils.py` | 274 | text/GUI helpers, `as_quaternion`, vector helpers, `alignTo` |
| (not in scope) `hud.py` 734, `menu/`, `modes/` | | consumers, see section 18 |

Outside `ani/` but needed to port the scene (not inventoried in depth; read them for their own task): `objects/ball/render.py` (495), `objects/cue/render.py` (272), `objects/table/render.py` (283), `objects/datatypes.py` `Render` base, `system/render.py` (73), `objects/table/specs.py` `TableModelDescr.get_path`, `objects/ball/sets.py`. Their facts that matter for the scene are in sections 10 and 11.

---

## 1. `action.py` (45)

`class Action(StrEnum)`, every member `= auto()` (value = lowercase member name, e.g. `rotate_cue_left`).
Members in order: aim, rotate_cue_left, rotate_cue_right, exit, power, elevation, english, fine_control, exec_shot, call_shot, ball_in_hand, adjust_head, move, prev_shot, next_shot, show_help, click, new_game, toggle_pause, restart_ani, undo_shot, cam_save, cam_load, slow_down, speed_up, rewind, regain_control, fast_forward, stroke, pick_ball, quit, close_scene, view, zoom, introspect, hide_cue, parallel, scroll_up, scroll_down, done, next.
Imports: `pooltool.utils.strenum.{StrEnum, auto}` (StrEnum is a custom `str, Enum`; `auto()` gives the lowercased member name).
numpy/numba/randomness/IO: none. Quirks: none.

## 2. `constants.py` (51)

Plain module constants (no classes, no functions). Imports `pooltool` (for `__file__`), `pooltool.utils.panda_path`.

| name | value |
|---|---|
| `menu_text_scale` | 0.07 |
| `menu_text_scale_small` | 0.04 |
| `zoom_sensitivity` | 0.3 |
| `min_camera` | 2 |
| `max_english` | 6/10 |
| `power_sensitivity` | 2 |
| `elevate_sensitivity` | 13 |
| `english_sensitivity` | 0.1 |
| `rotate_sensitivity_x` | 19 |
| `rotate_sensitivity_y` | 5 |
| `rotate_fine_sensitivity_x` | 2 |
| `rotate_fine_sensitivity_y` | 0 |
| `move_sensitivity` | 0.6 |
| `stroke_sensitivity` | 0.4 |
| `min_stroke_speed` | 0.05 (m/s) |
| `max_stroke_speed` | 7 (m/s) |
| `backstroke_fraction` | 0.5 (max backstroke length, fraction of cue length) |
| `max_elevate` | 89.9 (deg, max masse angle) |
| `rotate_downtime` | 0.3 (s camera rotation is disabled while a shot is calculated) |
| `ball_highlight` | dict: ball_offset 0.12, ball_amplitude 0.03, ball_frequency 4, ball_factor 1.3, shadow_alpha_offset 0.27, shadow_alpha_amplitude 0.07, shadow_scale_offset 2.2, shadow_scale_amplitude 0.4 |
| `model_dir: Path` | `<pooltool package>/models` (Rust: `assets/models`) |
| `logo_dir` | `<pooltool package>/logo` (Rust: `assets/logo`) |
| `logo_paths` | dict default->logo.png, small->logo_small.png, smaller->logo_smaller.png, pt->logo_pt.png, pt_smaller->logo_pt_smaller.png (via `panda_path`) |

Quirks: `logo_smaller.png` is referenced but is not in the upstream `logo/` listing (only logo.png, logo_small.png, logo_pt.png, logo_pt_smaller.png, logo_pt_square.png, logo_v0p*.png, 0.png, v.png exist) -> `logo_paths["smaller"]` points to a missing file (constants.py:48). `panda_path` = `Filename.fromOsSpecific(str(path)).makeTrueCase()` -> Panda path syntax (`/c/...`), irrelevant in Rust.

## 3. `globals.py` (93)

- `is_showbase_initialized() -> bool`: `hasattr(ShowBaseGlobal, "base")`.
- `require_showbase(func)`: decorator, raises `ConfigError` if no ShowBase; skipped when `"sphinx" in sys.modules`.
- `class Global` (plain namespace, class attributes): `clock = ShowBaseGlobal.globalClock`, `aspect2d`, `render2d`, `game: Any = None`, `mode_mgr: Any = None`; classproperties (need ShowBase): `base`, `render`, `task_mgr`, `loader`; classmethods `register_game(game)`, `register_mode_mgr(mode_mgr)`.
Imports: `direct.showbase.ShowBaseGlobal`, `pooltool.error.ConfigError`, `pooltool.utils.classproperty`.
Port note: pure Panda3D plumbing; in Bevy the equivalent is resources (`Game`/`ModeManager`) and the app itself. No numeric code, no IO, no randomness.
Quirk: `Global.clock/aspect2d/render2d` are read at import (globals.py:60-62), i.e. importing `pooltool.ani` instantiates the ShowBaseGlobal singletons.

## 4. `tasks.py` (55)

Thin wrappers on `Global.task_mgr` / `Global.base`, all `@require_showbase`:
- `has(name) -> bool`: `taskMgr.hasTaskNamed`.
- `add(func, name, *args, **kwargs)`: adds only if no task of that name exists (silent no-op otherwise). Default sort/priority 0 (so custom tasks run before `ivalLoop`, sort 20, in the same frame).
- `add_later(*args, **kwargs)`: `doMethodLater`.
- `remove(name)`: `taskMgr.remove`.
- `register_event(sequence, func, func_args=None)`: `base.accept(sequence, func, func_args or [])`. `sequence`: key spec (`[0-9a-z]` or named keys, modifier prefixes `shift-control-alt-`, suffixes `-down/-up/-repeat`), mouse spec (`mouse1/2/3`, `wheel_up`, `wheel_down`, `-down/-up`), or any custom message string.
Imports: `ani.globals`. Numeric/IO/random: none.
Port note: needs an own task scheduler with names + per-frame sort order + delayed tasks, and a message/event bus (names used: `window-event`, `close-scene`, `toggle-help`, `stop`, `enter-game`, plus key events from modes).

## 5. `mouse.py` (119)

- `class MouseMode(StrEnum)`: ABSOLUTE, RELATIVE.
- `class Mouse(ClockObject)` (plain class over Panda's clock; the clock supplies `getRealTime()`/`getDt()`):
  - fields: `relative_requested: bool = False`, `initialized: bool = False`, set later `mouse` (= `base.mouseWatcherNode`), `last_x`, `last_y`, `last_t`.
  - `__enter__` returns self; `__exit__` calls `touch()` (so `with mouse:` = "read deltas, then reset baseline").
  - `mode(mouse_mode)`: no-op unless `initialized`; ABSOLUTE -> `show(); absolute()`; RELATIVE -> `hide(); relative()` (via the global, see quirk); then `track()`.
  - `init()` (@require_showbase): `base.disableMouse()`, store watcher node, `touch()`, `initialized = True`.
  - `hide()/show()`: `WindowProperties.setCursorHidden(True/False)` via `win.requestProperties`.
  - `absolute()`: `setMouseMode(M_absolute)`; clears `relative_requested`.
  - `relative()`: if the watcher `hasMouse()` -> `setMouseMode(M_relative)`, `relative_requested=False`; else `relative_requested=True` (deferred to next `touch`).
  - `touch()`: applies pending relative request; `last_x,last_y = get_xy()`; `last_t = getRealTime() - getDt()`.
  - `track()`: `touch()` if `hasMouse()`.
  - `get_x/get_y`: watcher `getMouseX/Y()` (normalized window coordinates, x,y in [-1,1], y up) or 0 when the pointer is outside the window; `get_xy`, `get_dx/get_dy` (current - last), `get_vel_x/get_vel_y` (= d/dt, `np.inf` if dt is falsy), `get_dt() = getRealTime() - last_t`.
- global `mouse = Mouse()`.
numpy: `np.inf`. Imports: `ani.globals`, `utils.strenum`. IO/random: none.
Quirks: `Mouse.mode` uses the module global `mouse` instead of `self` for `hide/relative/track` (mouse.py:34-37). `last_x/last_y/last_t` do not exist before `init()/touch()`. `get_dx` is in normalized screen units (aspect-ratio dependent: x range is +-1 over window width, y +-1 over window height), all camera sensitivities in `constants.py` are in those units.

## 6. `table_box.py` (67)

`@attrs.define(frozen=True) class TableBox` fields (all required, `float`): `w, l, x_min, x_max, y_min, y_max, top, floor`.
- `contains(x, y) -> bool`: `x_min<=x<=x_max and y_min<=y<=y_max`.
- `surface_heights(xyz: (N,3) f64, R: float) -> (N,) f64`: per row: `bottom = z-R`; `cloth = min(0, bottom)`; `over_playing_surface = 0<=x<=w & 0<=y<=l`; `inside_outline` = box test; `on_rail = inside_outline & ~over_playing_surface & bottom >= top`; `follows_ball = over_playing_surface | (inside_outline & bottom < top)`; result starts as `floor`, then `top` where `on_rail`, then `cloth` where `follows_ball` (later assignment wins).
numpy: `minimum`, `full`, boolean mask ops. No numba, no IO, no randomness.
Imports: none from pooltool. Built by `TableRender.bounding_box()` from the model's tight bounds (`x_min,y_min,x_max,y_max,top = low[0],low[1],high[0],high[1],high[2]` of the table model in the table frame, `floor = -table.height`). Quirk: none (the playing surface test is inclusive on all edges).

## 7. `fonts/__init__.py` (21)

- `font_paths: dict[str, Path] = {stem: path for *.ttf in the fonts dir}` (glob order, unsorted).
- `DEFAULT = "HackNerdFontMono-Regular"` (asserted present).
- `load_font(name=None)`: asserts name known; `Global.loader.loadFont(panda_path(...))` -> Panda `DynamicTextFont` (FreeType, default pixels-per-unit etc.).
- `print_font_names()`.
Files: `HackNerdFontMono-Regular.ttf` (2,129,064 B), `LABTSECS.ttf` (54,184 B), `LABTSECW.ttf` (54,360 B). Rust assets: `assets/fonts/*.ttf`. `TextOverlay` default font is `LABTSECS`; `CustomOnscreenText` default is Hack.
Imports: `ani.globals`, `utils.panda_path`. Quirk: fonts dir has `__init__.py`, so the package data includes it; the glob keys are file stems.

## 8. `utils.py` (274)

Classes:
- `CustomOnscreenText(OnscreenText)`: kwargs-only; forbids `font`, accepts `font_name` (-> `load_font(font_name)`, default font Hack) and forwards the rest to `OnscreenText`.
- `TextOverlay` (plain): `__init__(title="", frame_color=(1,1,1,1), title_pos=(0,0,0.8), text_fg=(0,0,0,1), text_scale=0.07, font_name="LABTSECS")`. Builds `titleMenuBackdrop = DirectFrame(frameColor, frameSize=(-1,1,-1,1), parent=render2d)`, `titleMenu = DirectFrame(frameColor=(1,1,1,0))`, `title = DirectLabel(text, text_font, scale=text_scale*1.5, pos=title_pos, parent=titleMenu, relief=None, text_fg)`. Layout state `_text_scale`, `_move = 0.12`, `_next_x,_next_y = -0.5, 0.6`, `_num_elements = 0`. Methods: `add_button(text, command=None, **kwargs)` (DirectButton, `text_align=ACenter`, placed at `(_next_x, 0, _next_y)`), `_get_next_pos()` (`_next_y -= 0.12`; if `<= -1` then `_next_y = 0.6`, `_next_x += 0.5`; count++), `hide()`, `show()`. Used for the "Compiling simulation code..." overlay (animate.py:488).

Functions:
- `get_list_of_Vec3s_from_array(array (N,3)) -> list[Vec3]` (loop). Used by `BallRender.get_playback_sequence`.
- `as_quaternion(w (N,3), t (N,)) -> (N,4)` **numba** `@jit(nopython=True, cache=const.use_numba_cache)` (no fastmath). Integrates angular velocity into orientation quaternions `(r,i,j,k)`: row 0 = identity; for i>=1 with `norm=|w[i]|`: if `norm==0` copy previous (no renormalize); else `half = 0.5*norm*(t[i]-t[i-1])`, `scale = sin(half)/norm`, `dq = (cos half, wx*scale, wy*scale, wz*scale)`, new = `dq * q_prev` (Hamilton product with dq on the left, as written in lines 156-159), then normalize by `sqrt(sum(q^2))`. Note: it uses `w[i]` (the angular velocity at the END of the step) over the step `[t[i-1], t[i]]`. numpy calls: `empty`, `sqrt`, `sin`, `cos`, `.sum()`.
- `get_quat_from_vector(v, normalize=True) -> Quat`: `Quat(Vec4(*v))` (Panda Quat order is `(r,i,j,k)`), then `.normalize()`.
- `normalize(*args) -> LVector3` (normalized).
- `multiply_cw(v, c) -> LVector3`: component-wise scale by scalar (used by `Camera.zoom`).
- `alignTo(obj, other, selfPos, otherPos=None, gap=(0,0))`: DirectGui placement helper (anchors LL/UL/LR/UR/C/CL/CR/CB/CT/O with bounds math); monkey-patched onto `DirectGuiWidget.alignTo` (utils.py:264). Used by menu/hud only; port with the UI.
- Module constants set on `DGG` and module: `LL=(0,2)`, `UL=(0,3)`, `LR=(1,2)`, `UR=(1,3)`, `C=(-1,-1)`, `CL=(0,-1)`, `CR=(1,-1)`, `CB=(-1,2)`, `CT=(-1,3)`, `OO=DGG.O=0`.
Imports: `pooltool.constants as const` (use_numba_cache), `ani.fonts`, `ani.globals`. IO/random: none.
Quirks: importing the module has the side effect of patching DirectGui (utils.py:264-274). `as_quaternion` is the only numeric kernel and is a rendering-only one (not in the physics contract), but it defines what the ball's rolling looks like: port op-for-op.

## 9. `off_table.py` (217)

Constants (module level, f64/int): `TAIL_DURATION = 1.0`, `FADE_START = 0.5`, `RESTITUTION = 0.5`, `RAIL_BOUNCE_SPEED_RETENTION = 0.95`, `FLOOR_BOUNCE_SPEED_RETENTION = 0.7`, `RAIL_FRICTION = 0.05`, `FLOOR_FRICTION = 0.1`, `MIN_BOUNCE_HEIGHT = 0.005`.
Functions:
- `crossing_event(system, ball_id) -> Event | None`: first event with `event_type == EventType.BALL_OFF_TABLE and agents[0].id == ball_id`.
- `exit_state(crossing) -> BallState`: `crossing.agents[0].initial` (a `Ball`), returns `.state` (state before resolution, carries the exit velocity).
- `with_tail(history, exit, params, box, dt) -> BallHistory`: `ss = history.ss`; `k = int(np.argmax(ss == const.off_table))` (first off-table index; asserted); `r = exit.rvw[0].copy()`; if `box.contains(r[0], r[1]) and r[2]-R < box.top` -> `r[2] = box.top + R`; `n = round(TAIL_DURATION/dt)` (Python `round`: banker's rounding on .5); `_tail(r, v, w, R, g, x_min, x_max, y_min, y_max, top, floor, dt, n)`; builds `exit_rvw = [r, exit.rvw[1], exit.rvw[2]]`; new `rvws = concat(history.rvws[:k], exit_rvw[None], tail_rvws)`, `ss = concat(ss[:k], [const.airborne], tail_ss)`, `ts = concat(history.ts[:k], [exit.t], exit.t + dt*arange(1, n+1))`; returns `BallHistory.from_vectorization((rvws, ss, ts))`. (`exit.rvw[1]` is not clamped to the snapped r; velocity unchanged.)
- `_over_rail(x, y, x_min, x_max, y_min, y_max) -> bool` **numba** `@jit(nopython=True, cache=const.use_numba_cache)`.
- `_tail(r0, v0, w0, R, g, x_min, x_max, y_min, y_max, top, floor, dt, n) -> (rvws (n,3,3), ss (n,) float)` **numba** same options. Semi-implicit Euler: per step, if `settled`: friction `RAIL_FRICTION` if over rail else `FLOOR_FRICTION`; `speed=sqrt(vx^2+vy^2)`, `decel=friction*g*dt`; if `speed<=decel` v_xy=0 else `v_xy -= decel*v_xy/speed`; `r += v*dt`; if was on rail and now off rail -> `settled=False`. Else: `v_z -= g*dt`; `r += v*dt`; surface = `top` if over rail (xy test) else `floor`; if `r_z-R < surface`: `r_z = surface+R`, `vz = -RESTITUTION*v_z`, retention (0.95 rail / 0.7 floor) multiplies v_xy; if `vz^2/(2g) < MIN_BOUNCE_HEIGHT` -> `v_z=0, settled=True` else `v_z=vz`. If settled after the step: `w = (-vy/R, vx/R, 0)`, state = `const.stationary` if both `vx==0 and vy==0` else `const.rolling`; else `const.airborne`. Stores r, v, w, state each step. Final step is forced: `v=0, w=0, state=stationary` (rvws[n-1,1]=rvws[n-1,2]=0; ss[n-1]=stationary). Angular velocity `w` is NOT changed while airborne (stays the exit spin).
numpy: `argmax`, `array`, `concatenate`, `arange`, `empty`, `copy`; `math.sqrt`. Randomness/IO: none.
Imports: `pooltool.constants` (off_table=6, airborne=5, stationary=0, rolling=3, `use_numba_cache=True`), `ani.table_box`, `events.datatypes` (Event, EventType), `objects.ball.datatypes` (Ball, BallHistory, BallParams, BallState), `system.datatypes.System`.
Quirks: `exit_state` assumes `.initial` is a `Ball`; `settled` ball that rolls off the rail edge takes off again with `v_z = 0` and `settled=False`; in `_tail` the `ss` array is float and `rvws[i, 0] = r` copies. `r` snapping does not touch `z` of velocity. The `rvws` of a settled ball is overwritten with rolling `w`, ignoring any residual spin. Motion state labels from `constants.py`: stationary 0, spinning 1, sliding 2, rolling 3, pocketed 4, airborne 5, off_table 6.

## 10. `camera/_camera.py` (263) and `camera/__init__.py` (11), `camera/states/__init__.py` (8)

`camera/__init__.py`: exports `Camera, CameraState, cam, camera_states`; `cam = Camera()` (global singleton, import-time).
`camera/states/__init__.py`: `camera_states = {path.stem: CameraState.from_json(path) for *.json in the dir}` (loaded at import, glob order, unsorted dict).

### `class Camera` (plain; no `__init__`, set up by `init()`)
Attributes after `init`: `node` (= `base.camera`), `lens` (= `base.camLens`), `states: dict[str, CameraState] = {}`, `last_state = None`, `fixated = False`; after `fixate`: `fixation` (NodePath), `fixation_object` (NodePath).
- `init()` (@require_showbase): `lens.setNear(0.02)` (far stays Panda default 100000; fov stays the Panda default 30 = vertical, horizontal derived from the window aspect, 1.6 -> 46.41 deg; verified).
- property `phi = (fixation.getH() + 180) % 360` (Python modulo, result in [0,360)); `theta = -fixation.getR()`; `state -> CameraState.from_camera(self)`.
- `zoom(s)`: `node.setPos(multiply_cw(node.getPos(), 1 - s))` then `_scale_fixation_object()`. (Camera pos is local to fixation, scaling the vector moves it along the view axis.)
- `zoom_via_mouse()`: `with mouse: zoom(-mouse.get_dy() * zoom_sensitivity)`.
- `rotate(phi=None, theta=None)`: `fixation.setH(phi + 180)`, `fixation.setR(-theta)` (only given args).
- `rotate_via_mouse(fine_control=False, theta_only=False)`: sensitivities (19,5) or fine (2,0); `with mouse:` `dphi = -fx*dx`, `dtheta = -fy*dy`; `theta = clamp(self.theta + dtheta, 0, 90)`; `phi = self.phi + dphi`; rotates (phi unchanged if `theta_only`).
- `move_fixation(pos)`: `fixation.setPos(pos)`.
- `move_fixation_via_mouse()`: `dx,dy` mouse deltas in a `with mouse`; `h = fixation.getH()*pi/180 + pi/2`; `ddx = dx*cos h - dy*sin h`, `ddy = dx*sin h + dy*cos h`; `fixation.X += ddx*move_sensitivity` (0.6), same Y. (Z is untouched.)
- `fixate(pos, node)`: `fixation = node.attachNewNode("camera_fixation")`; `fixation.setH(-90)`; loads Panda built-in `smiley.egg` as `fixation_object` (unit sphere, tight bounds +-1) with `setScale(0.0025)`, `MAlpha` transparency, `setAlphaScale(0.4)`, `setH(-90)`, `setColor(1,0,0,1)`; `fixation.setR(-10)` ("move head up"); object reparented to fixation; `fixation.setPos(*pos)`; `self.node.reparentTo(fixation)`, `self.node.setPos(2,0,0)`, `self.node.lookAt(fixation)` (-> cam HPR (90,0,0)); `fixated = True`. Called by `Interface.create_scene` with `pos=(w/2, l/2, R_max)` and `node = visual.table.get_node("table")`, so the fixation lives in the TABLE frame.
- `store_state(name, overwrite=False)`: raises `PoolToolError` if exists and not overwrite; stores `self.state`, sets `last_state`.
- `load_saved_state(name, ok_if_not_exists=False)`; `load_state(camera_state)`: `node.setPos(cam_pos)`, `node.setHpr(cam_hpr)`, and if `fixated`: `fixation.setPos(fixation_pos)`, `fixation.setHpr(fixation_hpr)` (if the state has `None` fixation fields while `fixated`, this raises; quirk).
- `_scale_fixation_object()`: `dist = node.getX()`; `fixation_object.setScale(0.0012 * min(dist, 1.5))` -> marker radius in metres.
Limits: theta clamped to [0, 90] only in `rotate_via_mouse` (not in `rotate`); no zoom limits here (`modes/aim.py:196` uses `min_camera = 2` as a minimum theta margin above the cue elevation); near 0.02.

### `class CameraState` (`@define(frozen=True)`, attrs; (de)serialised with cattrs through `pooltool.serialize.conversion` as JSON)
Fields: `cam_hpr: tuple[float,float,float]`, `cam_pos: tuple[float,float,float]`, `fixation_hpr: tuple|None`, `fixation_pos: tuple|None` (all required). `Vec3D = tuple[float,float,float]`.
- `to_json(path)` -> `conversion.unstructure_to(self, path, fmt="json")` (writes `json.dump(..., indent=2)`; keys exactly the four field names; tuples as arrays; `None` as null).
- `from_json(path)` classmethod; `from_camera(camera)` (reads node/fixation HPR and pos; fixation fields `None` if not `fixated`; floats are f32 from Panda).
- `random(table) -> CameraState`: **randomness: `np.random.rand()` global unseeded** (`rand(m,M) = (M-m)*rand()+m`) and `ptmath.wiggle` (`x + val*(2*np.random.rand()-1)`, global unseeded). `fix_rad = table.w/4`; `r = rand(0, fix_rad)`; `ang = rand(0, 2pi)`; `fix_x = r*cos(ang) + w/2`, `fix_y = r*sin(ang) + l/2`; `deg = wiggle(rad2deg(arctan2(l/2 - fix_y, w/2 - fix_x)) + 180, 20)`; returns `cam_hpr=(90,0,rand(-10,10))`, `cam_pos=(rand(1.5,3.0),0,0)`, `fixation_hpr=(deg,0,rand(-45,-10))`, `fixation_pos=(fix_x,fix_y,0)`. Call order of `rand`: r, ang, then wiggle, then roll, cam x, fix pitch... (order in the constructor call: `rand(-10,10)`, `rand(1.5,3.0)`, `rand(-45,-10)`).
numpy: `pi`, `cos`, `sin`, `arctan2`, `rad2deg`, `random.rand`. Imports: `ani.utils` (multiply_cw), `ani.constants`, `ani.globals`, `ani.mouse`, `error.PoolToolError`, `objects.table.datatypes.Table`, `ptmath.wiggle`, `serialize.conversion`.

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

## 11. `environment.py` (326): room, floor, lights

`class Environment` (plain). `__init__`: `room=None, floor=None, room_loaded=False, floor_loaded=False, lights_loaded=False, shadow=True, slights={}, plights={}`; reads `settings.graphics.{shader, lights}` ONCE at construction (= import of `ani.scene`, since `visual = SceneController(multisystem)` is module level): `slight_str=4`, `slight_color=(0.8,0.8,0.6,1)`, `plight_str=4`, `plight_color=(0.8,0.8,0.6,1)`, `dlight_str = 1 if (lights and not shader) else 3` (so 3 with defaults), `dlight_color=(0.8,0.8,0.7,1)`.
Methods:
- `init(table)`: model paths `model_dir/room/room_pbr.glb` + `floor_pbr.glb` if `settings.graphics.physical_based_rendering` else `room.glb` + `floor.glb`; `set_table_offset(table)`; `load_room` if `graphics.room`; `load_floor` if `graphics.floor`; `load_lights` if `graphics.lights`.
- `set_table_offset(table)`: `offset = (table.w/2, table.l/2, -table.height)`, `table_w`, `table_l`, `lights_height = table.lights_height + table.height` (stored but never used anywhere).
- `load_room(path)` / `load_floor(path)`: `loadModel`, `reparentTo(render/scene)`, `setPos(offset)`, rename `room`/`floor`, flag set.
- `get_slight(light_id, pos, hpr, illuminates, strength=None, color=None, fov=60, shadows=False, near=0.01, far=10, frustum=False)`: `Spotlight(f"slight_{id}")`, color `(strength*c0, strength*c1, strength*c2, 1)`, `attenuation=(1,0,1)` (constant, linear, quadratic), `PerspectiveLens` with `setFov(fov)` (scalar or `(h,v)` tuple), `setNear`, `setFar`, `setFocalLength(0.01)`; if `shadows`: `setShadowCaster(True, 512, 512)` (+`showFrustum` if `frustum`); node attached to `render`, pos = `offset + pos` (component-wise), `setHpr(hpr)`; `illuminated.setLight(slnp)` for each non-None in `illuminates`.
- `get_plight(light_id, pos, illuminates, strength=None, color=None)`: `PointLight(f"plight_{id}")`, color scaled, `attenuation=(1,0,1)`, pos = `offset + pos`, lights its `illuminates`.
- `get_dlight(light_id, hpr, illuminates, strength=None, color=None, shadows=False)`: `DirectionalLight(f"dlight_{id}")`, color scaled, optional shadow caster 512x512, attached to render with HPR only (no position); lights its `illuminates`.
- `load_lights()`, `unload_room()`, `unload_floor()`, `unload_lights()`, `teardown()`.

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

## 12. `playback.py` (257)

Pure Python wrapper over Panda `direct.interval` trees; needs an interval engine in Rust.
- `class PlaybackState(StrEnum)`: STOPPED, PLAYING, PAUSED, FINISHED.
- Type aliases: `EventFilter = Callable[[Event], bool]`, `EventHook = Callable[[Event, int], None]` (event, system index).
- `class ShotPlayback` (plain). `__init__(tree: Sequence, stroke_seconds, speed, loop, events: Mapping[int, list[Event]])`: fields `_tree`, `_stroke_seconds`, `_speed`, `_loop`, `_state=STOPPED`, `_events` = list of `(event.time, event, system_index)` sorted by time (stable, key time only), `_times`, `_hooks: list[(filter, hook)]`, `_cursor=0`, `_last_t=0.0`; ends with `_mark()`.
- `from_parts(stroke, balls, trailing_buffer, loop, speed, events)` classmethod: `tree = Sequence(Parallel(stroke, balls), Wait(trailing_buffer))`, `stroke_seconds = stroke.get_duration()`.
- properties: `state` (PLAYING but tree not playing -> FINISHED), `loop` (+setter: when changed while PLAYING restarts the tree at its current `get_t()` in the new mode), `speed`, `t = (tree.get_t() - stroke_seconds) * speed` (sim seconds since strike, negative in the stroke), `start = -stroke_seconds*speed`, `duration = (tree.get_duration() - stroke_seconds)*speed`, `finished`.
- `add_hook(when, hook)`; `tick()` (fire hooks for events whose time <= t since last tick: returns if `t == _last_t`; if `t < _last_t` resets `_cursor = 0`; advances cursor; sets `_last_t`); `play()` (PLAYING: no-op; FINISHED: `clearToInitial()` + start at 0; else start at current t), `pause()`, `resume()` (PAUSED -> play), `stop()` (pause tree, state STOPPED, no motion), `restart()` (FINISHED -> clear+start at 0 else `_seek_root(0)`), `seek(t)` (clamp to `[start, duration]`; FINISHED -> `clearToInitial()` and state PAUSED; then `_seek_root(_to_root(t))`), `step(dt)` (no-op while PLAYING, else `seek(t+dt)`), `destroy()` (pause, `clearToInitial()`, STOPPED).
- private: `_to_sim(root_t) = (root_t - stroke_seconds)*speed`, `_to_root(t) = t/speed + stroke_seconds`, `_mark()` (`_last_t = t`; `_cursor = bisect_right(_times, _last_t)`), `_seek_root(root_t)` (if PLAYING: pause, `set_t`, resume; else `set_t`; then `_mark()`), `_start_tree(root_t)` (`loop()` or `start()`, state PLAYING, `_seek_root`).
Stdlib: `bisect.bisect_right`. No numpy, numba, IO, randomness.
Imports: `events.datatypes.Event`, `utils.strenum`. Panda interval semantics that must be reproduced: `Sequence`/`Parallel` duration = sum/max of children; `Wait`; `start()/loop()/pause()/resume()/set_t()/get_t()/get_duration()/isPlaying()/clearToInitial()`; the interval manager steps playing intervals once per frame from the global clock; "Panda3D discards a seek on a playing interval that has not been stepped since it was started or resumed" (hence pause-seek-resume). Lerp intervals without `startPos` take the node's current state when first initialised, and `clearToInitial` restores the state that was initial before the first step.
Quirks: `tick()` re-fires events from index 0 when time goes backwards (loop wrap or seek back while playing) - it re-fires every event up to `t` (playback.py:160-161); `finished` depends on the tree's own `isPlaying()` (state can flip PLAYING->FINISHED without any call). The `loop` setter restart uses `self._tree.get_t()` BEFORE the loop flag is applied.

## 13. `scene.py` (385)

- `class SceneComponents(StrEnum)`: TABLE, CUE, BALLS, ENVIRONMENT.
- Constants: `PARALLEL_TRAILING_BUFFER = 0.5`, `PARALLEL_INACTIVE_ALPHA = 0.3`, `TICK_TASK = "shot_playback_tick"`, `RESUME_TASK = "shot_playback_resume"`, `RENDER_DT = 0.01` (simulation seconds between render samples at speed 1).
- `class SceneController` (plain). `__init__(multisystem)`: `multisystem`, `systems: dict[int, SystemRender] = {}`, `strokes: dict[int, StrokeRecording] = {}`, `active: int = 0`, `environment = Environment()`, `playback: ShotPlayback | None = None`, `playback_speed: float = 1`.
  - properties: `system`, `table`, `balls`, `cue` (of the active system), `is_parallel_mode = len(systems) > 1`.
  - `attach_system(index)`: `systems = {index: SystemRender.from_system(multisystem[index])}`; `active = index`.
  - `record_stroke(stroke)`: `strokes[multisystem.active_index] = stroke`.
  - `reset_animation()`: `playback.destroy()`; `playback = None`.
  - `render_table/render_balls/render_cue` (balls also `reset_angular_integration()`), `unrender_*`.
  - `buildup(components=None)`: speed reset to 1; renders requested components in order TABLE, BALLS, CUE, ENVIRONMENT (`environment.init(system.table._table)`); `tasks.add(_tick_task, "shot_playback_tick")`.
  - `_tick_task(task)`: `playback.tick()`; returns `task.cont`.
  - `teardown(components=None)`: `reset_animation()`, remove tick and resume tasks, `_unrender_inactive_systems()`, then unrender requested components (ENVIRONMENT -> `environment.teardown()`).
  - `switch_rendered_system(idx)`: teardown/attach/buildup of `[CUE, BALLS]` only.
  - `change_speed(factor)`: `playback_speed *= factor`; `rebuild_animation()`; `playback.loop = True`.
  - `enter_parallel_mode()`: no-op if already; for every other system that is `simulated` or is the newest (`multisystem.max_index`): `SystemRender.from_system`, render balls and cue, store; `_update_opacities()`, `rebuild_animation()`, `loop = True`.
  - `exit_parallel_mode()`: unrender inactive, `_update_opacities()`, rebuild.
  - `set_parallel_active(index)`: `active = index`; `_update_opacities()`.
  - `_unrender_inactive_systems()`, `_update_opacities()`: active -> balls alpha 1.0 and `cue_stick_model` shown; others -> ball alpha 0.3 and `cue_stick_model` hidden.
  - `switch_to_shot(i)`: `multisystem.set_active(i)`; parallel -> `set_parallel_active`; else remember playback state, `reset_animation`, `switch_rendered_system`, `hud.update_cue(cue, cue_ball)`, `build_shot_animation()`, `loop = True`, `play()`, `pause()` if the previous state was not PLAYING.
  - `rebuild_animation()`: if no playback -> build; else save `(t, state, loop)`, reset, build, restore loop; if PLAYING/PAUSED -> `play(); pause()`; `seek(t)`; if PLAYING -> `tasks.add_later(0, _resume_rebuilt, "shot_playback_resume", extraArgs=[playback], appendTask=True)`.
  - `_resume_rebuilt(playback, task)`: resumes if still the current playback; `task.done`.
  - `build_shot_animation(animate_stroke=True, trailing_buffer=0.0)`: parallel -> trailing buffer 0.5; for each system: `resample(RENDER_DT * playback_speed)`, render missing balls, `place_balls_initially()`; per system: render cue if needed, `pose_cue()`, `cue.hide()`; strokes: empty `Sequence()` if not `animate_stroke` else `Sequence(ShowInterval(cue_stick), cue.get_stroke_sequence(strokes.get(idx, StrokeRecording())), HideInterval(cue_stick))`; `hold = max(stroke.get_duration())`; `stroke_animation = Parallel(Sequence(Wait(hold - dur), stroke) ...)` (all strikes align at t=0); `ball_animations = Parallel(ball.get_playback_sequence(playback_speed, hold) for non-empty ones)`; `playback = ShotPlayback.from_parts(stroke_animation, ball_animations, trailing_buffer, loop=False, speed=playback_speed, events={idx: multisystem[idx].events for idx in systems})`.
- global `visual = SceneController(multisystem)`.
Imports: `ani.tasks`, `ani.environment`, `ani.hud` (`hud.update_cue`, out of scope), `ani.playback`, `objects.ball.render.BallRender`, `objects.cue.render.{CueRender, StrokeRecording}`, `objects.table.render.TableRender`, `system.datatypes.{MultiSystem, multisystem}`, `system.render.SystemRender`, `utils.strenum`; Panda: `direct.interval.IntervalGlobal.{Parallel, Sequence, Wait}`, `panda3d.direct.{ShowInterval, HideInterval}`.
numpy/numba/IO/randomness: none.
Quirks: `buildup` is also what first adds the tick task (guarded by name). `environment.init(self.system.table._table)` reaches into a private attribute. `change_speed` accumulates multiplicatively and `buildup` resets to 1. The playback hook of `hud.update_cue` makes scene depend on hud (out of scope). Note `RENDER_DT = 0.01` is the sampling `dt` handed to `continuize_ball(ball, dt)`; the ball render sequence runs LERPs between samples (linear position, quaternion slerp).

## 14. `animate.py` (539): window, ShowBase configuration, main classes

Imports: `simplepbr`, `direct.showbase.ShowBase`, Panda core, `ani.{tasks, utils, camera, collision(cue_avoid), constants(menu_text_scale), globals, hud, menu(MenuRegistry), modes, mouse, scene(visual)}`, `config.settings`, `evolution.simulate`, `layouts.get_rack`, `objects.cue.datatypes.Cue`, `objects.table.collection.prebuilt_specs`, `objects.table.datatypes.Table`, `ruleset.{get_ruleset, datatypes.{Player, Ruleset}}`, `system.datatypes.{MultiSystem, System, multisystem}`, `utils.{Run, get_total_memory_usage, human_readable_file_size}`. Module `run = Run()` (console table printer). No numpy, numba, file IO, or randomness.

Classes/functions:
- `@define class ShowBaseConfig`: `window_type: str | None = None`, `window_size: tuple[int,int] | None = None`, `fb_prop: FrameBufferProperties | None = None`, `monitor: bool = False`; `default()` -> `window_type="onscreen", window_size=None, fb_prop=None, monitor=False`.
- `boop(frames=1)`: `graphicsEngine.renderFrame()` N times.
- `window_task(win=None)` (event `window-event`): if the window is not in the foreground and mode not in `{purgatory, menu}` -> `change_mode(Mode.purgatory)`; takes `win.getXSize/YSize`; if `|w/h - aspect| / aspect < 0.05` return; else `h = sqrt(area / aspect)`, `w = h*aspect`, `requestProperties(setSize(int(w), int(h)))`. `aspect = settings.system.aspect_ratio = 1.6` (hard-coded, `init=False`).
- `_resize_offscreen_window(size)`; `_init_simplepbr()` -> `simplepbr.init(enable_shadows=settings.graphics.shadows, max_lights=settings.graphics.max_lights)`.
- `class Interface(ShowBase)`: `__init__(config)`: `super().__init__(self, windowType=config.window_type)` (passes `self` as `fStartDirect`, quirk) then **`openMainWindow(fbprops=config.fb_prop, size=config.window_size)` again** (ShowBase already opened a window; the first is replaced); `setBackgroundColor(0.04,0.04,0.04)` BEFORE simplepbr init (it would not apply afterwards); `simplepbr_pipeline = _init_simplepbr()`; if the window is a `GraphicsWindow` -> `mouse.init()`; `cam.init()`; if `not settings.graphics.shader` -> `render.set_shader_off()`; `clock.setMode(MLimited)`, `clock.setFrameRate(settings.graphics.fps)` (45); `Global.register_mode_mgr(ModeManager(all_modes, visual))`, `init_modes()`; `frame = 0`; tasks `increment_frame`, optional `monitor`; `_listen_constant_events()` (events `window-event` -> `window_task`, `close-scene` -> `close_scene`, `toggle-help` -> `hud.toggle_help`).
  - `close_scene()`: exit parallel mode if active, `visual.teardown()`, `visual.strokes.clear()`, remove node `scene`, `hud.destroy()`, `multisystem.reset()`, `cam.fixation = None`, `cam.fixation_object = None`, `cam.fixated = False`, `gc.collect()`.
  - `create_scene()`: `render.attachNewNode("scene")`; `visual.attach_system(multisystem.active_index)`; `visual.buildup()`; `R = max(ball.params.R)`; `cam.fixate(pos=(table.w/2, table.l/2, R), node=visual.table.get_node("table"))`.
  - `monitor(task)`: debug printout per frame (Mode, Last, Tasks, Memory, Actions) unless mode is purgatory/None.
  - `increment_frame(task)`; `finalizeExit()` -> `stop()`; `stop()` -> `sys.exit()`.
- Module `FBF_FBP = FrameBufferProperties()` with `setRgbColor(True)`, `setRgbaBits(8,8,8,0)`, `setDepthBits(24)`; `DEFAULT_FBF_CONFIG = ShowBaseConfig(window_type="offscreen", monitor=False, fb_prop=FBF_FBP)`.
- `class FrameStepper(Interface)`: `__init__(config=DEFAULT_FBF_CONFIG)`; `clock` MLimited at 10000 fps ("so the clock doesn't sleep"). `_iterator(system, size=(int(1.6*720), 720) = (1152,720), fps=30.0)`: `multisystem.reset(); append(system)`; resize offscreen window; `create_scene()`; remove the fixation object node; `visual.build_shot_animation(animate_stroke=False)`; `frames = int(playback.duration * fps) + 1`; yields `frames`, then for each frame `playback.seek(frame / fps); Global.task_mgr.step(); yield frame`. `iterator(*a, **kw) -> (generator, frames)`.
- `class ShotViewer(Interface)`: one instance per process; `__init__` -> Interface init, `_create_title("")`, `mode_mgr.modes[Mode.shot].view_only = True`, `_stop()` (closes the window straight away). `show(shot_or_shots, title="Press <esc> to continue program execution", camera_state=None)`: `_start()` (reopen window `keepCamera=True`, new simplepbr pipeline, `mouse.init()`); multisystem filled; `create_scene()`; camera: `cam.load_saved_state("last_scene", ok_if_not_exists=True)` or `cam.load_state(camera_state)`; title node at pos `(-1.55,-0.93)`, scale `0.07*0.7`, fg white, left aligned (`CustomOnscreenText`); `hud.init(hide=[HUDElement.help_text])` if `settings.graphics.hud`; `mode_mgr.change_mode(Mode.shot, enter_kwargs={"build_animations": True, "loop": True})`; `task_mgr.run()`. `_stop()` cleans the simplepbr filter manager (`_filtermgr.cleanup()`, removes task `"simplepbr update"`), destroys title, closes the window, stops the task manager. Event `stop` -> `_stop`.
- `class Game(Interface)`: `__init__`: Interface init; `task_mgr.setupTaskChain("simulation", numThreads=1)` (background chain for simulations); event `enter-game` -> `_enter_game`; `mode_mgr.update_event_baseline()`; `change_mode(Mode.menu)`. `_enter_game()`: create system/game if none; `MenuRegistry.hide_all()`; `create_scene()`; `visual.cue.hide()`; `cue_avoid.init_collisions()`; `hud.init()` if enabled; shows overlay "Compiling simulation code..." (`TextOverlay(frame_color=(0,0,0,0.4), title_pos=(0,0,0))`), `boop(2)`, `simulate(System.example(), inplace=True)` (numba warm-up, not needed in Rust), hides overlay; `change_mode(Mode.aim)`. `_create_system()`: `game_type = settings.gameplay.game_type`; `game = get_ruleset(game_type, enforce_rules=...)()`; players "Player 1", "Player 2"; `table = Table.from_table_specs(prebuilt_specs(settings.gameplay.table_name))`; `balls = get_rack(game_type, table, ball_params=None, ballset=None, spacing_factor=1e-3)`; `cue = Cue.from_game_type(game_type)`; `cue.cue_ball_id = game.shot_constraints.cueball(balls)`; `System(table, balls, cue)`; `attach_system`, `attach_ruleset` (-> `Global.game`). `start()` -> `task_mgr.run()`.
- `__all__ = [FrameStepper, Game, ShotViewer]`. Entry: `main.py` (click `--monitor`; `Game(attrs.evolve(ShowBaseConfig.default(), monitor=monitor)).start()`), `interact.py` (`show(...)` lazily creates one `ShotViewer`).

### Panda3D configuration (every setting)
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

### Non-PBR vs PBR
simplepbr is ALWAYS initialised and renders EVERY model through the same PBR shader; `settings.graphics.physical_based_rendering` (default False) only chooses different model files: `room_pbr.glb`/`floor_pbr.glb` (environment.py:41-46), `TableModelDescr.get_path(use_pbr)` -> `<name>_pbr.glb` if exists else `<name>.glb`. Measured differences between the glb pairs (glTF JSON): `room_pbr.glb` 15.0 MB vs `room.glb` 7.3 MB, 150 vs 145 nodes, 20 vs 15 images; `floor_pbr.glb` 13.2 MB vs 3.3 MB, 4 vs 2 images (adds a `normalTexture` and metallicRoughness texture); `seven_foot_showood_pbr.glb` 13.2 MB vs 5.3 MB, 14 vs 13 meshes, 4 vs 3 images (`good_wood` gains `metallicRoughnessTexture`); `null_pbr.glb` identical to `null.glb` (2316 B); `snooker_generic` has no pbr variant (it already carries normal and metal-roughness textures). With simplepbr defaults normal maps and occlusion maps are IGNORED (`use_normal_maps=False`, `use_occlusion_maps=False`), so the visible PBR gain is the metallic-roughness texture (G = roughness, B = metallic multiply the factors) and emissive maps. No shader differences between the paths, and the lights are the same.

## 15. `collision.py` (212)

`class CueAvoid` (plain): `min_theta = 0` (degrees; the aim mode reads it every frame: if cue elevation < `min_theta` it is forced up, see `modes/aim.py:115-186`). Global `cue_avoid = CueAvoid()`.
- `init_collisions()`: if not `settings.gameplay.cue_collision` return; `base.cTrav = CollisionTraverser()`; `collision_handler = CollisionHandlerQueue()`; `visual.cue.init_collision_handling(handler)` (cue segment); every `visual.balls[...]`: `ball.init_collision(active.cue)`; if cue has no focus: `visual.cue.init_focus(visual.balls[cue_ball_id])`; caches `avoid_nodes = {scene, cue_collision_node (cue_cseg), cue_stick_model, cue_stick, cue_stick_focus}`.
- `collision_task(task)` (registered by aim mode as task `"collision_task"`): `cue_collision_node.setR(-cue_stick_focus.getR())` ("lay the collision segment flat" - cancels the elevation roll); loops `collision_handler.entries`, `min_theta = max(process_collision(e))`; stores; `task.cont`. Traversal itself is ShowBase's `collisionLoop` task (sort 30).
- `process_collision(entry) -> float` degrees: no surface point -> 0; into-node name starts with `cushion` -> `process_cushion_collision`; starts with `ball` -> `process_ball_collision`; otherwise `NotImplementedError`.
- `process_cushion_collision(entry)`: `cushion = get_cushion(entry)`; `cushion_height = cushion.p1[2]`; P = entry surface point in `scene`; E = `cue_stick_model.getPos(scene)` (tip); D = (Px, Py, cushion_height); `v = E - P`, `u = unit(v) * cue_stick_model.getX()`; F = E + u; `min_theta = arctan2(Dz - Fz, sqrt((Dx-Fx)^2 + (Dy-Fy)^2))`; `ll = |D - E|`; `cue_radius = get_cue_radius(ll)`; `min_theta += arctan2(cue_radius, ll)`; return `max(0, min_theta)*180/pi`.
- `process_ball_collision(entry)`: skip the cue ball (returns 0); `n = surface normal (scene)`; `phi = ((cue_stick_focus.getH() + 180) % 360) * pi/180`; `c = (cos phi, sin phi, 0)`; `gamma = arccos(n.c)`; `AB = (R_ball + shaft_radius_at_tip) * cos(gamma)`; A = surface point xy shifted by `-(AB + shaft_radius_at_tip) * (cos phi, sin phi)`, `Az = R_ball`; C = `cue_stick_focus.getPos(scene)` shifted laterally by `axR = -cue_stick.getY()`: `Cx += -axR*sin(phi)`, `Cy += axR*cos(phi)`; `AC = |A - C|`, `BC = sqrt(AC^2 - AB^2)`, `min_theta_no_english = arcsin(AB/AC)`; `m = cue_stick_model.getX()`; `u = unit((-cos phi, -sin phi, sin(min_theta_no_english)))`; E = C + m*u; B = C + BC*u; `BE = |B - E|`; `bxR = cue_stick.getZ()`; `beta = -arctan2(bxR, BE)`; if `beta < 0`: `beta += 10*pi/180*(exp(bxR/BE)**2 - 1)`; return `max(0, min_theta_no_english + beta)*180/pi`.
- `get_cue_radius(length)`: `bounds = cue_stick.get_tight_bounds()`, `L = bounds[1][0] - bounds[0][0]`; linear taper `r + (R - r)/L * length` with `r = shaft_radius_at_tip`, `R = shaft_radius_at_butt`.
- `get_cushion(entry)` (node name `cushion_cplane_<id>` -> `table.cushion_segments.linear[id]`), `get_ball_id(entry)` (`ball_csphere_<id>`), both assert the prefix.
Solids registered elsewhere: table: 4 `CollisionPlane`s named `cushion_cplane_{3,9,12,18}` (hard-coded ids; normal from `cushion.get_normal_xy(table_center)` pointing into the table; point `cushion.p1`); balls: `CollisionCapsule(0,0,-R, 0,0,R, radius = shaft_radius_at_tip + R)` in node `ball_csphere_<id>` under the ball's `ball` node; cue: `CollisionSegment((0,0,0) -> (X,0,0))` in node `cue_cseg` (child of `cue_stick_model`, `into_collide_mask = 0`, X = tight-bounds x extent of `cue_stick`), added as collider with the queue handler. Port needs: segment vs infinite plane, segment vs capsule intersections giving surface point and surface normal for each solid, matching Panda (surface point = first intersection from the segment start; entries unsorted; only order-independent max is used).
numpy: `array`, `sqrt`, `arctan2`, `arcsin`, `arccos`, `dot`, `cos`, `sin`, `exp`, `ptmath.unit_vector`. numba/IO/randomness: none.
Imports: `ptmath`, `ani.globals`, `ani.scene.visual`, `config.settings`, `system.datatypes.multisystem`.
Quirks: `collision_task` assumes `init_collisions` ran (with `cue_collision=False` the task is never added, `modes/aim.py:115`, so OK); if the cue's tight bounds cannot be evaluated for degenerate models `get_cue_radius` divides by L; `process_cushion_collision` hits an `arctan2` of mixed units (degrees at the end); `exp(bxR/BE)**2 - 1` is evaluated only for `beta < 0`; `process_collision` raises for any other node name (e.g. a pocket plane if one is added). The table's returned collision node is the last plane only (`TableRender.init_collisions` returns `collision_node` of the final loop iteration; table/render.py:170); collision nodes are stored under keys `cushion_ccapsule_<id>` (naming drift). Float32: all Panda node positions/quats are f32, so `getPos` values are f32-rounded.

## 16. `image/` (utils 51, io 166, interface 113, __init__ 29)

### `image/utils.py`
- `class ImageExt(StrEnum)`: PNG, JPG (values `png`, `jpg`); `regex()` -> `"(png|jpg)"`.
- `gif(paths, output, fps) -> Path`: PIL, `format="GIF"`, `save_all=True`, `append_images=imgs` (generator of opened images), `duration=(1/fps)*1e3` ms, `loop=0`.
- `rgb2gray(rgb u8) -> u8`: `np.array(Image.fromarray(rgb).convert(mode="L"))` (Pillow's L = ITU-R 601: `L = R*299/1000 + G*587/1000 + B*114/1000`, rounded by Pillow's fixed-point implementation).
- `path2imgarray(img_path)`; `img2array(img)`: `np.asarray(img)[:, :, :3] if img.mode == "RGB" else np.asarray(img)`.
Quirk: the RGB branch strips nothing (an RGB array already has 3 channels); RGBA images keep 4 channels (image/utils.py:51), presumably the reverse was intended. `rgb2gray` on a stack (N,H,W,3) does not work with PIL (docstring says it does), it is only called per frame.

### `image/io.py`
- `class ImageStorageMethod(ABC)`: abstract `save(imgs u8) -> Any`, static abstract `read(path) -> u8`, attribute `path`.
- `_img_regex_pattern()`: `re.compile(r".*_[0-9]{6,6}\.(png|jpg)")`.
- `@attrs.define ImageZip`: fields `path: Path` (converter `Path`), `ext: ImageExt` (converter `ImageExt`), `prefix: str = "shot"`, `compress: bool = True`, `image_count: int = 0` (init=False), `paths: list[Path] = []` (init=False); post-init asserts the `.zip` suffix when `compress`; `save(imgs (N,H,W[,C]))`: writes `f"{prefix}_{image_count:06d}.{ext}"` per frame (PIL `Image.fromarray(frame).save`) into `path.parent/"tmp"` (compress) or `path` (directory mode), asserts no file exists, then zips every file of the tmp dir flat (`ZipFile(mode="w")`, default STORED = uncompressed, `arcname = name`) and `shutil.rmtree(tmp)`. `read(path)`: dir -> files sorted by name matching the regex; `.zip` -> sorted `namelist()` matching; returns `np.array(list, uint8)`.
- `@attrs.define HDF5Images`: `path`; `save`: h5py file with one dataset `"images"` of shape `imgs.shape`, dtype `h5py.h5t.STD_U8BE`, data=imgs; `read`: opens `"r+"`, `np.array(fp["/images"]).astype("uint8")`.
- `@attrs.define NpyImages`: `np.save(path, imgs)` / `np.load(path)` (NumPy `.npy` format).
- `@attrs.define GzipArrayImages`: `save`: `gzip.compress(memoryview(imgs), compresslevel=1)` raw bytes (no header, no shape, C order); `read`: `np.frombuffer(gzip.decompress(...), dtype=np.uint8)` (flat, 1-D).
Quirks: `GzipArrayImages.read` returns a flat array; shape is not stored (io.py:166). `HDF5Images.read` opens in `r+` (needs write permission). `ImageZip.paths` accumulates across `save` calls (not reset, unlike `image_count`). `tmp` dir is shared (`path.parent/"tmp"`), concurrent saves collide. File formats to keep compatible: zip of `shot_000000.png`..., HDF5 dataset `images` (uint8), `.npy`, gzip raw.

### `image/interface.py`
- `DEFAULT_CAMERA = camera_states["7_foot_offcenter"]`.
- `Protocol Exporter`: `save(data: u8 array) -> Any`.
- `get_graphics_texture() -> Texture`: `win.clearRenderTextures()`; `addRenderTexture(tex, RTMCopyRam, RTPColor)` (framebuffer copied to RAM each frame).
- `image_stack(system, interface: FrameStepper, size=(230,144), fps=30.0, camera_state=DEFAULT_CAMERA, gray=False, show_hud=False) -> (N,H,W,3|…) u8`: `interface.iterator(system, size, fps)`; texture; `hud.init()` + hide help hint + `hud.update_cue(...)` if `show_hud` else `hud.destroy()`; `cam.load_state(camera_state)`; for each frame `next(iterator)` then `image_array_from_texture(tex, gray)`; `np.array(imgs, dtype=uint8)`. Each frame = one `task_mgr.step()` after `playback.seek(frame/fps)`.
- `save_images(exporter, system, interface, size, fps, camera_state, gray, show_hud)`: `exporter.save(image_stack(...))`.
- `image_array_from_texture(tex, gray=False)`: asserts RAM image; `np.copy(np.frombuffer(tex.getRamImage(), uint8))` reshaped `(ysize, xsize, ncomponents)`; `array[::-1, :, ::-1]` (flip vertically, BGR->RGB); gray -> `rgb2gray`.
Quirks: the docstring claims `(N, x, y)`, the real shape is `(N, H, W, 3)` (or `(N, H, W)` gray). With 3 components the channel flip is BGR->RGB; with 4 components it would put alpha first (offscreen buffer has 0 alpha bits so it is 3). Size defaults: `(230,144)` (aspect 1.597), but `FrameStepper._iterator` default is `(1152,720)`; the offscreen window is resized with `win.setSize`. The rendering path includes the simplepbr filter manager buffers (the texture holds the tonemapped final image), MSAA 4 on the scene buffer. The shot starts at the strike (no stroke) and the fixation marker is removed.
numpy: `frombuffer`, `copy`, `array`, slicing. numba/randomness: none. Imports: `ani.animate.FrameStepper`, `ani.camera`, `ani.globals`, `ani.hud`, `ani.image.utils`, `system.datatypes.System`.

## 17. Scene graph, units, axes, nodes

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

## 18. Randomness, IO, numpy functions (summary per module)

| module | numpy/scipy/math functions | numba | randomness | file IO |
|---|---|---|---|---|
| `camera/_camera.py` | `pi, cos, sin, arctan2, rad2deg` | - | `np.random.rand` (global, unseeded) via `rand` and `wiggle` in `CameraState.random` | JSON read/write of `CameraState` (cattrs, indent 2) |
| `collision.py` | `array, sqrt, arctan2, arcsin, arccos, dot, cos, sin, exp, pi` + `ptmath.unit_vector` | - | - | - |
| `off_table.py` | `argmax, array, concatenate, arange, empty, copy`, `math.sqrt` | `_over_rail`, `_tail` (`nopython=True, cache=const.use_numba_cache`; no fastmath) | - | - |
| `table_box.py` | `minimum, full`, boolean masks | - | - | - |
| `utils.py` | `empty, sqrt, sin, cos, sum` | `as_quaternion` (`nopython=True, cache=...`) | - | - |
| `mouse.py` | `inf` | - | - | - |
| `image/*` | `frombuffer, copy, array, asarray, save, load` | - | - | PNG/JPG (PIL), GIF, zip, HDF5 (`images`), `.npy`, gzip raw |
| `playback.py` | - (`bisect.bisect_right`) | - | - | - |
| `scene.py`, `animate.py`, `environment.py`, `tasks.py`, `globals.py`, `fonts`, `constants.py`, `action.py` | - | - | - | models (glb), fonts (ttf), logos (png) |

Runtime randomness elsewhere in the render path (outside scope but present): `BallRender.randomize_orientation` (`np.random.uniform(-180,180,size=3)` for HPR, unseeded).

## 19. Models: loading and glTF options

Loading: `Global.loader.loadModel(panda_path(path))` (Panda `Loader`, model cache on by default: repeated loads of the same path return a copy of the cached model). Used for: room, floor, table (`TableModelDescr.get_path` incl. `null`), balls and ball shadows (`BallSet.ball_path(id)` -> `<set>/<model_id>.glb`, `conversion.json` maps ids to models; fallback `pooltool_pocket/cue.glb`; shadow = `<set>/shadow.glb`), cue (`models/cue/<name>/cue.glb`, `name = cue.model_name or "cue"`), HUD/menu models (out of scope), and the built-in `smiley.egg`.
glTF: the plugin `panda3d-gltf` (entry point `panda3d.loaders: glb/gltf = gltf._loader:GltfLoader`) registered by ShowBase; **no custom options are passed**. `GltfSettings` defaults apply, each overridable by prc var `gltf-<name>` (none set): `collision_shapes='builtin'`, `skip_axis_conversion=False` (glTF Y-up -> Panda Z-up conversion ON unless the file lists `BP_zup`), `no_srgb=False` (3/4-component colour textures get `F_srgb`/`F_srgb_alpha` so they are sampled as sRGB), `legacy_materials=False`, `skip_animations=False`, `flatten_nodes=False`, `animation_fps=30`. Double-sided materials set `setTwoSided`; `alphaMode: BLEND` honoured (e.g. table `shadow` material, baseColor alpha 0.5739).
Table model facts: `seven_foot_showood.glb`: 13 meshes (cushion_long, cushion_short, frame, pocket_corner_holder, pocket_side_holder, bevel_*, legs, ...) with materials cloth, good_wood, pocket, black_plastic, diamonds, shadow; the null model contains extra `Light` and `Camera` glTF nodes (ignored by the loader unless KHR lights are used). Table extent (`bounding_box`) comes from `getTightBounds()` of the loaded table model in its own frame (the null plane scaled by `w, l, 1`).
Asset list for the scene in Rust `assets/`: `models/room/{room,floor}{,_pbr}.glb`, `models/table/{null,seven_foot_showood,snooker_generic}/...`, `models/cue/{cue,cue_snooker}/cue.glb`, `models/balls/*`, fonts, logos. The unit sphere `smiley.egg` is not in the repo: it is a radius-1 sphere with a smile, so Rust needs its own sphere of radius 1 (scaled by 0.0025 initially, then `0.0012*min(dist,1.5)`).

## 20. Consumers of this scope (outside it)

Importers of scope modules outside `ani/` (from grep): `main.py`, `interact.py` (`animate.{Game,ShotViewer,ShowBaseConfig}`), `objects/ball/render.py` (`tasks`, `utils`, `globals`, `off_table.{FADE_START,TAIL_DURATION}`, `table_box`), `objects/ball/sets.py`, `objects/cue/render.py`, `objects/table/specs.py` (`constants.model_dir`), `objects/cue/render.py` (`globals`), `objects/table/render.py` (`globals`, `table_box`), `system/render.py` (`off_table`), `pooltool/__init__.py` (`ani.image`). Within `ani/{modes,menu,hud}`: `globals` x17, `tasks` x15, `action` x14, `mouse` x13+, `modes.datatypes` x13, `utils` x10, `camera.cam` x10, `scene.SceneController` x7, `constants` x9, `hud` x3, `collision.cue_avoid` x3, `playback` x1, `scene.RENDER_DT` x1. `modes/aim.py:115` registers `cue_avoid.collision_task`. Mode machinery (`ModeManager`, keymaps) is NOT in this scope.

## 21. Quirks list (file:line)

1. `animate.py:124-128` ShowBase opens a window in its constructor, then `openMainWindow` opens another and closes the first; `self` is passed as `fStartDirect`.
2. `animate.py:132` background colour must be set BEFORE `simplepbr.init` (documented in comment).
3. `animate.py:93-94` aspect-ratio lock tolerance 5 percent; resize keeps area, not size.
4. `animate.py:495` the "Compiling simulation code" step is numba warm-up (`simulate(System.example())`), obsolete in Rust.
5. `environment.py:28-38` + `scene.py:385`: light strengths read from settings at import time.
6. `environment.py:23` hard-coded `shadow=True` vs simplepbr `enable_shadows=False` default; `environment.py:41-46` unguarded `_pbr.glb` paths; `environment.py:262` unused `lights_height`; `environment.py:303` `clearLight()` before the loaded guard.
7. `environment.py:211` `fov=(30,30)` vs scalar 60.
8. `mouse.py:34-37` uses global `mouse` instead of `self`.
9. `camera/_camera.py:176-181` `load_state` fails when the state has `None` fixation and the camera is fixated; `rotate()` has no clamp, only `rotate_via_mouse` clamps theta to [0,90]; `CameraState.random` unseeded.
10. `camera/states/*.json` unnormalised headings (539.94, 449.12).
11. `constants.py:48` `logo_smaller.png` missing.
12. `collision.py:70-83` task assumes `init_collisions` ran; `table/render.py:165-170` returns only the last plane and stores nodes under `cushion_ccapsule_*` keys; hard-coded cushion ids `3, 9, 12, 18`.
13. `utils.py:156-159` quaternion update multiplies `dq` on the left and uses the angular velocity at the end of each step; zero-norm step copies the previous quaternion without renormalising.
14. `off_table.py:103` `round(TAIL_DURATION/dt)` banker's rounding; `off_table.py:214-216` last tail state is forced stationary with zero velocity and spin.
15. `playback.py:160-161` backwards time re-fires events from the start; `playback.py:112` FINISHED is derived, not stored.
16. `image/io.py:139` HDF5 read in `r+`; `io.py:166` gzip read returns flat array; `io.py:58` shared `tmp` directory; `io.py:44` `paths` accumulates; `image/utils.py:51` RGB branch is a no-op.
17. `image/interface.py:39-53` docstring shape wrong; defaults `(230,144)` vs FrameStepper `(1152,720)`.
18. Python render path computes with Panda f32 transforms: `getPos` of nodes (f32) feeds `set_object_state_as_render_state`; BallRender patches z to R (`objects/ball/render.py:90-120`) because of f32 drift.

## 22. Open points for the architect (with recommendations)

- Shading parity: port simplepbr's `simplepbr.frag/.vert/tonemap.frag` literally as WGSL (they are small, quoted in a Panda3D venv). Bevy's StandardMaterial PBR will not match; custom materials are needed. Verify: Panda `spotCosCutoff` for a lens fov (assumed `cos(fov_h/2)`), Panda ambient light handling (ambient goes to `p3d_LightModel.ambient`, not the light array), whether `diffuse` of a light multiplies after the attenuation exactly as in the shader, and fixed-function look for `shader=False`. Recommendation: oracle screenshots at the six stored camera states, with `physical_based_rendering` off and on.
- sRGB: textures are sRGB-flagged (gltf `no_srgb=False`), framebuffer is a float buffer without sRGB, the tonemap curve includes the display gamma. Recommendation: render into an HDR target and apply the same curve as the final pass, no extra gamma.
- Interval engine: implement a small interval tree (Sequence, Parallel, Wait, Lerp pos+quat, Lerp func, show/hide) with the Panda pause/seek semantics, or replace it with a function `state(t)` evaluated from the sampled history (equivalent result, simpler). Recommendation: pure sampling function of playback time (position lerp, quaternion slerp between samples), keep `ShotPlayback` as is.
- Collision: implement segment-plane and segment-capsule intersections returning the first surface point and normal (Panda `CollisionHandlerQueue` semantics); only the max over entries is used.
- Unseeded randomness (`CameraState.random`, `randomize_orientation`): keep unseeded in the GUI; the contract tests should not depend on them.
- Fonts: Panda `DynamicTextFont` glyph rendering (FreeType, default pixel size 40 per unit? unverified) differs from Bevy text; needs an oracle screenshot of text.
- The upstream also renders in `ani/modes` the actual input handling (mouse sensitivities act on normalised `getMouseX/Y` in [-1,1]); check that the Bevy port converts cursor deltas the same way (x scaled by half-width, y by half-height).

## 23. Dependency order

Leaf, no `ani` imports (port first, all independent of each other = parallel group A):
- `action.py`, `constants.py` (needs asset dir resolution only), `table_box.py`, `camera/states/*.json` + `CameraState` data type and JSON IO, `fonts` (asset registry), `image/utils.py`, `tasks.py` (replace by a Bevy scheduler/event bus; defines what other modules call), `globals.py` (replace by Bevy resources).

Group B (need group A + core crate types, independent of each other):
- `off_table.py` (needs `table_box`, core ball history, events, constants),
- `utils.py` numeric part (`as_quaternion`, `get_quat_from_vector`, `normalize`, `multiply_cw`); GUI part (`CustomOnscreenText`, `TextOverlay`, `alignTo`, anchors) belongs with the HUD/menu UI port,
- `image/io.py` (needs `image/utils`),
- `mouse.py` (needs the window/input layer),
- `playback.py` (needs `events` and the interval or sampling engine),
- `environment.py` (needs `constants`, settings, model loading, light rig).

Group C:
- `camera/_camera.py` (`Camera`) needs `mouse`, `utils`, `constants`, `CameraState`,
- `scene.py` needs `environment`, `playback`, `tasks`, ball/cue/table renders, `system.render` (which needs `off_table`, `table_box`) and `hud.update_cue` (out of scope; stub it).

Group D:
- `collision.py` (needs `scene.visual`, cue/ball/table collision solids from the render modules),
- `animate.py` (needs everything: window setup, simplepbr-equivalent pipeline, modes, menu, hud),
- `image/interface.py` (needs `animate.FrameStepper`, `camera`, `hud`, `image/utils`).

Parallel summary: A = {action, constants, table_box, camera state data, fonts, image/utils, tasks, globals}; B = {off_table, utils numerics, image/io, mouse, playback, environment}; C = {camera, scene}; D = {collision, animate (window and render pipeline can start earlier, in parallel with B), image/interface}. `image/io.py` and `image/utils.py` have no dependence on the GUI and can be ported in the core crate at any time.
