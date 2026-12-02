<!-- Copied from the wave-0 inventory; corrections are in CONTRACT.md section 0.3 and win over this text. -->

# Inventory: pooltool GUI UI layer (menus, HUD, modes, game flow)

ID `inv-gui-ui`. Upstream pin `05297116` (pooltool 0.6.0), tree at
`<upstream>/pooltool/`. All paths below are relative to
`pooltool/ani/` unless they start with `pooltool/`. Line counts are `wc -l`.
Panda3D/DirectGui sources (read-only reference, not modified) are in
`<panda3d site-packages>/direct\gui\*.py`.

Everything in scope is plain Python, **no numba, no randomness, no h5py/msgpack/images written**. The only
file I/O reachable from the scope is the settings YAML `~/.config/pooltool/general.yaml` (read lazily, rewritten
on every settings change). Panda3D is the dominant dependency: almost every "numeric" behaviour is a Panda
scene-graph / DirectGui behaviour the Rust port must re-create (see section 9).

## 0. Facts needed everywhere

* **Coordinate spaces.** `aspect2d`: x in [-1.6, 1.6] (aspect hard-coded 1.6, `SystemConfig.aspect_ratio`), z in [-1, 1],
  Panda is Z-up; "pos=(x, z)" in OnscreenText, "pos=(x, 0, z)" in nodes. `render2d`: x,z both in [-1, 1] (no aspect
  correction). `a2dTopLeft` = (-1.6, 0, 1) in aspect2d.
* Window default 1400 x 875 (`window_width=1400`, `window_height=int(1400/1.6)`), `fullscreen #f`, `sync-video #f`,
  `show-frame-rate-meter #t`, `gl-version 3 2`, background (0.04, 0.04, 0.04). Frame limiter `MLimited`, `fps=45`
  (menu-editable), 5 fps when inactive (not menu-editable).
* Fonts (assets/fonts, `fonts/__init__.py`): `HackNerdFontMono-Regular` (DEFAULT, used by every `CustomOnscreenText` without
  `font_name`), `LABTSECS` (HUD hint, `TextOverlay` default), `LABTSECW` (all menu title/button fonts). `MenuText` uses Panda's
  built-in default font (`text_font=None`) - unused by current menus.
* Sounds: **none**. `DGG.getDefaultClickSound()/RolloverSound` are None; no audio anywhere in scope.
* Colors: `TEXT_COLOR=(0.1,0.1,0.1,1)`, `FRAME_COLOR=(0,0,0,1)`, `INFO_COLOR=(1,1,0.9,0.8)`, `ERROR_COLOR=(0.9,0.4,0.4,0.8)`.
* Mode names are `StrEnum` (lower-cased member name); `Action` likewise. A keymap is `dict[Action,bool]`; string keys such as
  `"click"`, `"next"`, `"done"` are equal to the same-valued `Action` members (StrEnum hash/eq).
* "held" below = key-down sets True and key-up sets False. "pressed" = key-down sets True, nothing ever resets it except the
  consumer or `reset_action_states()` on mode exit. "release" = only the `-up` event sets True.

---

## 1. `menu/` package

### 1.1 `menu/__init__.py` (13 lines)
Imports `MenuNavigator, MenuRegistry` and registers `GameSetupMenu, MainMenu, SettingsMenu` into `MenuRegistry`
(import side effect). `__all__ = [MenuNavigator, MenuRegistry]`. Deps: `_registry`, `menus.game_setup`, `menus.main_menu`, `menus.settings`.

### 1.2 `menu/_registry.py` (62 lines)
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

### 1.3 `menu/menus/` (all three menus registered by `name`)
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

### 1.4 `menu/_factory.py` (155 lines)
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

### 1.5 `menu/_datatypes.py` (1065 lines) - widgets and `BaseMenu`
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

### 1.6 Settings -> menu elements (what the menus show)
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

## 2. `hud.py` (734 lines)

Imports: `numpy`, DirectGui `OnscreenImage`, `LerpFunc`, `CardMaker, NodePath, TextNode, TransparencyAttrib`; pooltool: `ani.tasks`, `ani.utils` (`CustomOnscreenText`, `alignTo`, `CT/CL/C/LR/CR`),
`ani.constants` (`logo_paths, max_stroke_speed, menu_text_scale, min_stroke_speed, model_dir`), `ani.globals.Global`, `objects.ball.datatypes.{Ball,BallParams}`,
`objects.cue.datatypes.{Cue,CueSpecs}`, `physics.utils.tip_center_offset`, `ruleset.datatypes.BallInHandOptions`, `utils.panda_path`, `utils.strenum`.
numpy/math calls: `np.array` (update_cue), `np.pi`, `np.sin` (BallInHand glow). Randomness none. Numba none. Module singleton `hud = HUD()`.

### 2.1 Classes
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

### 2.2 Behaviour per element (positions in aspect2d; `dR` = `dummy_right` = aspect2d (1.25, 0, 0))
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

### 2.3 Quirk list (file:line)
`hud.py:62` global `hud`; `hud.py:110-111` hint always re-shown; `hud.py:122-124` PlayerStats rebuilt every frame and indexed by string key `"player_stats"` (works because StrEnum); `hud.py:171-173,273-286,550-563` elements not calling `super().__init__` (no `dummy_right`);
`hud.py:238-239` unclosed parenthesis in help text; `hud.py:266-270` `toggle` vs `display`; `hud.py:400` text format without space; `hud.py:429` unused ctor args; `hud.py:546-547` `Jack.destroy` leaves cartoon child to arc; `hud.py:686-688` color reset to active on hide.

---

## 3. Shared UI support modules (needed by menus/HUD/modes)

### 3.1 `utils.py` (274 lines) - UI-relevant parts
Imports `numpy`, `numba.jit`, DirectGui (`DGG, DirectButton, DirectFrame, DirectLabel`), `DirectGuiWidget`, `OnscreenText`, Panda `LVector3, NodePath, PGItem, Quat, TextNode, Vec3, Vec4`, `pooltool.constants as const`, `ani.fonts.load_font`, `ani.globals.Global`.
| Item | Kind | Detail |
|---|---|---|
| `CustomOnscreenText(OnscreenText)` | class | `__init__(**kwargs)`: asserts no `font` kwarg; optional `font_name` -> `load_font(font_name)` else `load_font()` (Hack); passes `font=`. |
| `TextOverlay` | class | `__init__(title="", frame_color=(1,1,1,1), title_pos=(0,0,0.8), text_fg=(0,0,0,1), text_scale=0.07, font_name="LABTSECS")`: `titleMenuBackdrop = DirectFrame(frameColor, frameSize=(-1,1,-1,1), parent=render2d)`; `titleMenu = DirectFrame(frameColor=(1,1,1,0))` (parent aspect2d by default); `title = DirectLabel(text, text_font, scale=text_scale*1.5, pos=title_pos, parent=titleMenu, relief=None, text_fg)`; `_next_x,_next_y=-0.5,0.6`, `_move=0.12`; starts hidden. `add_button(text, command=None, **kwargs)`: `DirectButton(text, command, text_align=ACenter, **kwargs)` reparented to `titleMenu`, `setPos(_next_x,0,_next_y)`, then `_get_next_pos` (y -= 0.12; if y <= -1: y=0.6, x += 0.5); `hide()`, `show()` hide/show both frames. |
| `get_list_of_Vec3s_from_array(array)` | function | list of `Vec3` rows (unused in scope). |
| `as_quaternion(w, t)` | function | **`@jit(nopython=True, cache=const.use_numba_cache)`**: integrates angular velocities to unit quaternions; uses `np.empty`, `np.sqrt`, `np.sin`, `np.cos`. Not used by menus/HUD/modes (render side). |
| `get_quat_from_vector(v, normalize=True)` | function | `Quat(Vec4(*v))`, optional normalize. |
| `normalize(*args)`, `multiply_cw(v,c)` | functions | `LVector3` helpers. |
| `alignTo(obj, other, selfPos, otherPos=None, gap=(0,0))` | function (also monkey-patched as `DirectGuiWidget.alignTo`) | See below. |
| `LL=(0,2) UL=(0,3) LR=(1,2) UR=(1,3) C=(-1,-1) CL=(0,-1) CR=(1,-1) CB=(-1,2) CT=(-1,3) OO=0` | constants | Also set on `DGG`. |

`alignTo` semantics (needed to reproduce every layout): `wB`/`oB` = `(xmin, xmax, zmin, zmax)` of obj/other, taken from `PGItem.getFrame()` for DirectGui widgets, otherwise `getTightBounds()` (or the node position if no bounds / origin), converted into the node's own space.
Index pairs: selfPos=(ix, iz) index into `wB` for x and z; a negative index (-1) means "center" in that axis. `Xsign`/`Zsign` flip so a positive gap always pushes the object **away** (gap in obj-local units, multiplied by obj scale rel. to other).
Result: `obj.setX(other, oB[otherPos.x] - (wB[selfPos.x] + gap.x*Xsign) * obj.getSx(other))`, same for Z. Only X and Z are modified. Requires exact text bounds (Panda `TextNode` line height/advance, including the invisible `LineSegs`).
Quirks: `utils.py` `alignTo` returns None; for `other.getBounds().isEmpty()` it silently uses the node position (e.g. `dummy_right`).

### 3.2 `fonts/__init__.py` (21 lines)
`font_paths = {stem: path for *.ttf in fonts/}`, `DEFAULT = "HackNerdFontMono-Regular"` (assert present); `load_font(name=None)` -> `Global.loader.loadFont(panda_path(...))` (asserts known name); `print_font_names()`. Files: `HackNerdFontMono-Regular.ttf`, `LABTSECS.ttf`, `LABTSECW.ttf`.

### 3.3 `constants.py` (51 lines)
`menu_text_scale=0.07`, `menu_text_scale_small=0.04`, `zoom_sensitivity=0.3`, `min_camera=2`, `max_english=0.6`, `power_sensitivity=2`, `elevate_sensitivity=13`, `english_sensitivity=0.1`, `rotate_sensitivity_x=19`,
`rotate_sensitivity_y=5`, `rotate_fine_sensitivity_x=2`, `rotate_fine_sensitivity_y=0`, `move_sensitivity=0.6`, `stroke_sensitivity=0.4`, `min_stroke_speed=0.05` m/s, `max_stroke_speed=7` m/s, `backstroke_fraction=0.5`, `max_elevate=89.9`,
`rotate_downtime=0.3` s, `ball_highlight = {ball_offset 0.12, ball_amplitude 0.03, ball_frequency 4, ball_factor 1.3, shadow_alpha_offset 0.27, shadow_alpha_amplitude 0.07, shadow_scale_offset 2.2, shadow_scale_amplitude 0.4}`,
`model_dir = pooltool/models`, `logo_dir = pooltool/logo`, `logo_paths = {default: logo.png, small: logo_small.png, smaller: logo_smaller.png (missing in repo!), pt: logo_pt.png, pt_smaller: logo_pt_smaller.png}` (all `panda_path`'d).
Quirk: `logo_paths["smaller"]` points to `logo_smaller.png`, which does not exist in `pooltool/logo/` (never used).

### 3.4 `globals.py` (93 lines)
`is_showbase_initialized()`, decorator `require_showbase` (raises `ConfigError` unless ShowBase exists; bypassed under Sphinx), class `Global` with `clock, aspect2d, render2d` (from ShowBaseGlobal), `game: Any`, `mode_mgr: Any`, classproperties `base, render, task_mgr, loader`, classmethods `register_game`, `register_mode_mgr`. `Global.game` is the active `Ruleset` (None until a game starts, and never reset to None).

### 3.5 `tasks.py` (55 lines)
`has(name)`, `add(func, name, *args, **kwargs)` (no-op if a task with that name exists), `add_later(*args)` = `doMethodLater`, `remove(name)`, `register_event(sequence, func, func_args=None)` = `base.accept(sequence, func, func_args)` (**one handler per event name per `base`**: registering the same event again replaces the previous handler). Sequence grammar: key or mouse names with `-up/-down/-repeat`, modifiers `shift-`/`control-`/`alt-` prefixes, or any custom message string. Task semantics: returning `task.cont` repeats, `task.done` ends, returning None also ends the task.

### 3.6 `action.py` (45 lines) - `Action(StrEnum)`
`aim, rotate_cue_left, rotate_cue_right, exit, power, elevation, english, fine_control, exec_shot, call_shot, ball_in_hand, adjust_head, move, prev_shot, next_shot, show_help, click, new_game, toggle_pause, restart_ani, undo_shot, cam_save, cam_load, slow_down, speed_up, rewind, regain_control, fast_forward, stroke, pick_ball, quit, close_scene, view, zoom, introspect, hide_cue, parallel, scroll_up, scroll_down, done, next` (41 members; `slow_down`, `speed_up` unused).

### 3.7 `mouse.py` (119 lines)
`MouseMode(StrEnum)`: `ABSOLUTE, RELATIVE`. `Mouse(ClockObject)`; module singleton `mouse = Mouse()`.
Fields: `relative_requested=False`, `initialized=False`, `mouse` (MouseWatcherNode), `last_x,last_y,last_t`. Methods: `__enter__/__exit__` (exit calls `touch()`), `mode(mouse_mode)` (silent if uninitialized; ABSOLUTE: `show(); absolute()`; RELATIVE: `hide(); relative()`; then `track()`),
`init()` (`base.disableMouse()` = Panda's default trackball camera control off; `self.mouse = base.mouseWatcherNode`; `touch()`; `initialized=True`), `hide/show` (cursor hidden via WindowProperties), `absolute()`, `relative()` (M_relative if the watcher `hasMouse()` else defer via `relative_requested`),
`touch()` (finish deferred relative; store `last_x,last_y = get_xy()`, `last_t = getRealTime() - getDt()`), `track()` (touch if mouse present), `get_x/get_y` (watcher normalised coordinates in [-1,1] or 0), `get_xy`, `get_dx/get_dy` (current - last), `get_vel_x/y` (`np.inf` if dt==0), `get_dt()` (`getRealTime() - last_t`).
Usage pattern: `with mouse: dx = mouse.get_dx()` => deltas since the previous touch, then `touch()` on exit. All sensitivities in 3.3 are in normalised-mouse units. numpy: `np.inf`. Quirks: `Mouse` is a `ClockObject` that never ticks (`getDt()` is 0, only `getRealTime()` matters); `mode()` calls the module global `mouse` for hide/relative (same object); relative-mode semantics (cursor confinement, unbounded deltas) are Panda/OS specific (verify with oracle).

---

## 4. `modes/` package

### 4.1 `modes/datatypes.py` (159 lines)
| Item | Kind | Detail |
|---|---|---|
| `Mode` | StrEnum | `aim, ball_in_hand, calculate, call_shot, cam_load, cam_save, game_over, menu, pick_ball, purgatory, shot, stroke, view, none` |
| `BaseMode` | ABC | class attrs `default_keymap: ClassVar[dict[Action,bool]] = {}` (must be non-empty), `name: Mode = Mode.none` (must be set); `__init__(scene: SceneController)`: stores `scene`, `keymap = deepcopy(default_keymap)`; `shared_task(task)`; `update_keymap(action_name, action_state)`; `register_keymap_event(keystroke, action_name, action_state)` = `tasks.register_event(keystroke, update_keymap, [action, state])`; `reset_action_states()`; abstract `enter()`, `exit()` |
| `ModeManager` | plain | `__init__(mode_classes, scene)`; fields `baseline_events, modes, last_mode, mode_stroked_from, mode`; `init_modes()` (instantiate all), `update_event_baseline()` (`baseline_events = messenger.get_events()`), `change_mode(mode, exit_kwargs=None, enter_kwargs=None)` (asserts `mode in Mode`; `end_mode(**exit)`; `start_mode(mode, **enter)`), `end_mode(**kw)` (`last_mode = mode`; `remove_mode_events()`; if mode: `modes[mode].exit(**kw)` then `.reset_action_states()`; `mode=None`), `start_mode(mode, **kw)` (`mode = mode`; `modes[mode].enter(**kw)`), `get_keymap()`, `remove_mode_events()` (`base.ignore(e)` for every event not in `baseline_events`) |

`BaseMode.shared_task(task)` (added by every mode that is not menu-like; name `shared_task`, returns `task.cont`), evaluated in this order each frame:
1. `keymap[quit]` -> reset it to False; send message `close-scene`; `change_mode(Mode.menu)`.
2. elif `keymap[introspect]` -> reset; `pdb.set_trace()` (**debugger break; port: no-op/log**).
3. elif `keymap[show_help]` -> reset; send message `toggle-help`.
4. elif `keymap[cam_load]` and current mode != cam_load -> `change_mode(Mode.cam_load)`.
5. (separate `if`) `keymap[cam_save]` and mode != cam_save -> `change_mode(Mode.cam_save)`.
Imports: `copy`, `pdb`, `abc`, `tasks`, `Action`, `Global`, `scene.SceneController`, `utils.strenum`.
Mode classes are collected by `modes/__init__.py` (35 lines): `all_modes = {cls.name: cls for cls in BaseMode.__subclasses__()}` (import order: aim, ball_in_hand, calculate, call_shot, cam_load, cam_save, game_over, menu, pick_ball, purgatory, shot, stroke, view).
Event baseline = events registered before `update_event_baseline()` (in `Game.__init__`: `window-event`, `close-scene`, `toggle-help`, `enter-game`; ShotViewer additionally `stop`). Everything else (all key/mouse events registered by a mode) is ignored on every mode change.
Order of tasks within a frame: tasks with equal sort run in insertion order, the mode task first, `shared_task` second (modes `tasks.add` them in that order; Aim/View add `collision_task` before/after - see below).

### 4.2 Common structure & mouse mode per mode
| Mode | mouse mode | tasks added | cue_avoid `collision_task` |
|---|---|---|---|
| menu | ABSOLUTE | menu_task, shared_task | - |
| aim | RELATIVE | (collision_task first if `gameplay.cue_collision`), aim_task, shared_task | yes |
| view | RELATIVE | view_task, shared_task, then collision_task | yes |
| stroke | RELATIVE | stroke_task, shared_task | - |
| calculate | RELATIVE | run_simulation (taskChain "simulation", own thread), calculate_view_task, shared_task | - |
| shot | RELATIVE | shot_view_task, shot_animation_task, shared_task | - |
| pick_ball | RELATIVE | pick_ball_task, shared_task | - |
| call_shot | RELATIVE | call_shot_task, shared_task | - |
| ball_in_hand | RELATIVE | ball_in_hand_task, shared_task | - |
| cam_save / cam_load | ABSOLUTE | cam_save_task / cam_load_task, shared_task | - |
| purgatory | ABSOLUTE | purgatory_task, shared_task | - |
| game_over | ABSOLUTE | **none** (no shared_task, no task) | - |

### 4.3 `modes/menu.py` (79 lines) - `MenuMode`
Default keymap: `exit, new_game, scroll_up, scroll_down, click` all False. `enter()`: ABSOLUTE; `MenuRegistry.show_menu(current.name)` if a current menu else `show_menu("main_menu")`;
events: `escape` -> exit True, `escape-up` -> exit False, `n` -> new_game True, `n-up` -> False, `wheel_up` -> scroll_up True, `wheel_down` -> scroll_down True, `mouse1-up` -> `"click"` True (never read).
`exit()`: `MenuRegistry.hide_all()`, remove `shared_task`, `menu_task`.
`menu_task`: asserts a current menu. `exit` held: if any element of the current menu is a `MenuInput` with `has_focus`: set `entry["focus"]=False`, `reset_value()`, clear exit flag, break; else `sys.exit()` (**escape quits the program from any menu**).
`new_game` held: send message `enter-game`; return `task.done` (**'n' enters the game from any menu, including the settings menu; whether 'n' typed into a focused entry also fires is a Panda `PGEntry` event-suppression question: unverified**).
scroll: `wheel_up` -> `verticalScroll.setValue(value - pageSize)` (pageSize 0.05) then flag False; `wheel_down` -> `+ pageSize`.
Imports: `sys`, `tasks`, `Action`, `Global`, `menu.MenuRegistry`, `menu._datatypes.MenuInput`, `modes.datatypes`, `mouse`.

### 4.4 `modes/purgatory.py` (84 lines) - `PurgatoryMode`
Keymap `regain_control: False`. State `is_window_active=None`, `dim_overlay = TextOverlay(title="Click to continue...", frame_color=(0,0,0,0.4), title_pos=(0,0,-0.2))` (hidden).
`enter()`: ABSOLUTE; show overlay; `mouse1-up` -> regain True; `mouse1-down` -> regain False; tasks purgatory_task, shared_task.
`exit()`: remove tasks; `clock.setFrameRate(settings.graphics.fps)`; hide overlay.
`purgatory_task`: if regain: `change_mode(Global.mode_mgr.last_mode)` (re-enters the previous mode with **no** enter kwargs); `foreground = base.win.get_properties().foreground`; if it differs from the stored flag: `setFrameRate(fps)` when foreground else `setFrameRate(fps_inactive)`.
Entered only from `animate.window_task` (see 6). No escape binding.

### 4.5 `modes/game_over.py` (67 lines) - `GameOverMode`
Class constants `col_spacing=0.25, row_spacing=0.04, stat_font_size=0.04, left_most=-0.33, top_most=0.4`; keymap `quit: False`.
`enter()`: ABSOLUTE; `escape` -> quit True; `render_game_over_screen()`: title `"Game over! {winner.name} wins!"` if `Global.game.shot_info.winner is not None` else `"Game over! Tie game!"`; `TextOverlay(title, frame_color=(0,0,0,0.5), title_pos=(0,0,0.55))`; stat texts (`CustomOnscreenText`, `style=1`, white, `shadow=(0,0,0,0.5)`, scale 0.04, Hack):
`"Points\n"` at `(-0.33, 0.4 - 0.04)`; for player i: `f"{player.name}\n{points}"` at `(-0.33 + 0.25*(i+1), 0.4)` where `points = Global.game.score[player.name]`.
`exit()`: hide overlay + all texts; delete attributes. (No tasks, so escape's `quit` flag is never consumed here - see quirk in 4.14.)

### 4.6 `modes/cam_load.py` (84 lines) / `modes/cam_save.py` (86 lines)
Keymaps: cam_load `{quit: False, cam_load: True}`; cam_save `{quit: False, cam_save: True}`. Both: ABSOLUTE; `escape` -> quit; the slot key (`2` / `1`) True on press and False on `-up`; build overlay `TextOverlay(title="Release key with moused hovered over desired save slot", frame_color=(0,0,0,0.2), title_pos=(0,0,0.45))`
and 9 buttons (slot 1..9): `add_button(text=(f"{slot}", f"{slot}", <label>, f"{slot}"), command=lambda: None, scale=0.1, text_scale=0.6, frameSize=(-1.2,1.2,-1.2,1.2), frameColor=(0.3,0.6,0.6,1) if exists else (0.8,0.8,0.8,1))`,
`setPos((-1.2 + 0.3*(slot-1), 0, 0.25))`; the 4 text states are (normal, pressed, **rollover**, disabled): rollover label = `"load"`/`"empty"` (load) or `"replace"`/`"write"` (save); `bind(DGG.WITHIN, select, extraArgs=[slot])`, `bind(DGG.WITHOUT, select, extraArgs=[None])` (selection set when the cursor is over the button, cleared when it leaves). `exists = f"save_{slot}" in cam.states`. Buttons use the default DirectButton relief (RAISED, bevel, borderWidth (0.1,0.1)).
Task (`cam_load_task`/`cam_save_task`): when the slot key is released -> `change_mode(last_mode, enter_kwargs={"load_prev_cam": True} if last_mode == Mode.aim else {})`.
`exit()`: if `selection`: load: `cam.load_saved_state("save_<n>", ok_if_not_exists=True)`; save: `cam.store_state("save_<n>", overwrite=True)`; remove tasks; `mouse.touch()`; hide overlay.
Quirk (`cam_load.py:22-24`, FIXME in source): on enter, if `last_mode == aim` it is rewritten to `view`, so loading a camera from aim mode returns to **view** mode (no `load_prev_cam`); saving returns to aim with `load_prev_cam=True`. Slot states live only in `cam.states` (memory, lost on exit).

### 4.7 `modes/calculate.py` (95 lines) - `CalculateMode`
Keymap `{move, quit, zoom, show_help}` all False. `enter()`: RELATIVE; create `TextOverlay("Calculating shot...", frame_color=(0,0,0,0.4), title_pos=(0,0,-0.2))` (shown after 0.25 s); `tasks.add(run_simulation, "run_simulation", extraArgs=[active system], taskChain="simulation", appendTask=True)`;
events: `escape` quit, `mouse1`/`mouse1-up` zoom held, `a` -> `aim` True (never consumed), `v`/`v-up` move held, `h` show_help; tasks `calculate_view_task`, `shared_task`.
`exit()`: remove tasks, hide overlay. `run_simulation(system, task)`: `is_3d = settings.gameplay.three_dimensional`; `SimulationEngine(is_3d, resolver=Resolver.default(is_3d))`; `simulate(system, engine=engine, inplace=True)`; remove task; `task.done`.
`calculate_view_task`: if `run_simulation` no longer exists -> `change_mode(Mode.shot, enter_kwargs={"build_animations": True})`; elif zoom -> `cam.zoom_via_mouse()`; elif move -> `cam.move_fixation_via_mouse()`; else: if `task.time < 0.3` (`rotate_downtime`) `mouse.touch()` else `cam.rotate_via_mouse()`; and `if task.time > 0.25: overlay.show()`.
Imports: `evolution.simulate`, `evolution.engine.SimulationEngine`, `physics.resolve.Resolver`, `system.System`, `config.settings`.
Quirk: escape during calculation runs `shared_task` -> menu, but the simulation task keeps running on its own thread and the mode change leaves it orphaned (it removes itself when done).

### 4.8 `modes/aim.py` (297 lines) - `AimMode`
Keymap (all False): `rotate_cue_left, rotate_cue_right, fine_control, adjust_head, quit, stroke, view, zoom, exec_shot, power, elevation, english, cam_save, cam_load, show_help, pick_ball, call_shot, ball_in_hand, prev_shot, introspect`.
State: `magnet_theta=True`, `magnet_threshold=0.2` (deg).
`enter(load_prev_cam=False)`: RELATIVE; if scene cue has no focus: `cue.init_focus(balls[cue_ball_id])` else `cue.match_ball_position()`; `cue.show()`; `cue_stick.setX(0)`; `cam.move_fixation(cue-ball pos)`; if `load_prev_cam`: `cam.load_saved_state(Mode.aim)`; key events (see 5); tasks.
`exit()`: remove tasks (+collision_task if enabled); `cam.store_state(Mode.aim, overwrite=True)`.
`aim_task` priority chain (first match wins, each `elif`): `view` -> `change_mode(view, enter_kwargs={"move_active": True})`, `task.done`; `stroke` -> `change_mode(stroke)`; `pick_ball`; `call_shot`; `ball_in_hand`; `zoom` -> `cam.zoom_via_mouse()`; `adjust_head` -> `cam.rotate_via_mouse(theta_only=True)` + `cue_avoidance()`;
`elevation` -> `aim_elevate_cue()`; `english` -> `apply_english()`; `power` -> `aim_apply_power()`; `exec_shot` -> clear flag; if `Global.game.shot_constraints.can_shoot()`: `mode_stroked_from = Mode.aim`; `cue.set_object_state_as_render_state(skip_V0=True)`; `scene.record_stroke(StrokeRecording())`; `active.strike()`; `change_mode(calculate)`;
`prev_shot` -> clear flag; if `len(multisystem) > 1`: `scene.switch_to_shot(active_index - 1)`; `_update_hud()`; `change_mode(Mode.shot)` (no kwargs); `task.done`; else -> `rotate()`.
`rotate()`: `keyboard_rotation = 0.1 if fine_control else 2` (deg per frame); `rotate_cue_left` -> `cam.rotate(phi=cam.phi + k)`; right -> `phi - k`; else `cam.rotate_via_mouse(fine_control=...)`; then `fix_cue_stick_to_camera()` (`phi = (fixation.getH()+180) % 360`; `cue.set_state(phi=phi)`; render state sync) and `cue_avoidance()`.
`cue_avoidance()`: `theta` from `scene.cue.get_render_state()` (3rd element); if `theta < cue_avoid.min_theta or magnet_theta`: `theta = min_theta`; `system_cue.set_state(theta=theta)`; sync render state; `hud.update_cue(...)`; then `if cam.theta < theta + 2: cam.rotate(theta=theta + 2)` (`min_camera=2`).
`aim_apply_power()`: `dy = mouse.get_dy()` (in `with mouse`); `V0 = clamp(cue.V0 + dy*2, 0.05, 7)`; `cue.set_state(V0=V0)`; `_update_hud()`.
`aim_elevate_cue()`: `delta = dy*13`; `old = -cue_stick_focus.getR()`; `new = clamp(old+delta, 0, 89.9)`; if `cue_avoid.min_theta >= new - 0.2`: `magnet_theta=True; new = min_theta` else `magnet_theta=False`; `cue_focus.setR(-new)`; camera: `if cam.theta < new + 2: cam.rotate(theta=new+2)`; `cue.set_state(theta=new)`; `_update_hud()`.
`apply_english()`: `dx,dy`; `R = scene.cue.follow._ball.params.R`; `delta_y = dx*0.1`, `delta_z = dy*0.1`; `new_y = cue_stick.getY() + delta_y`, `new_z = cue_stick.getZ() + delta_z`; `cue_axis_offset = np.array([-new_y, new_z]) / R`; `contact = tip_contact_offset(cue_axis_offset, cue.specs.tip_radius, R)`;
`norm = norm2d(contact)`; if `norm > 0.6` (`max_english`): scale new_y/new_z/offsets by `0.6/norm`; `cue_stick.setY/Z`; `if magnet_theta or cue_avoid.min_theta >= -cue_focus.getR() - 0.2: cue_focus.setR(-min_theta)`; camera raise as above; `cue.set_state(a=contact[0], b=contact[1], theta=-cue_focus.getR())`; `_update_hud()`.
numpy: `np.array`. Deps: `camera.cam`, `collision.cue_avoid`, `constants`, `hud`, `mouse`, `scene.SceneController`, `config.settings`, `objects.cue.render.StrokeRecording`, `physics.utils.tip_contact_offset`, `ptmath.utils.norm2d`.
Quirks: `pick_ball` (`q`) leads to a mode that raises (4.13); `p-up` in aim goes to `Mode.shot` without building animations; `view` flag is never cleared in aim (mode exit resets).

### 4.9 `modes/view.py` (255 lines) - `ViewMode`
Keymap (all False): `aim, call_shot, fine_control, move, stroke, quit, zoom, cam_save, cam_load, show_help, pick_ball, ball_in_hand, power, elevation, english, prev_shot, introspect, hide_cue, exec_shot`. Same `magnet_theta/threshold` state.
`enter(move_active=False, load_prev_cam=False)`: RELATIVE; if active system: `cue.hide()`; if `load_prev_cam`: `cam.load_saved_state(Mode.view)`; if `move_active`: `keymap[move] = True`; events (see 5); tasks `view_task`, `shared_task`, then `collision_task` (if enabled).
`exit()`: remove tasks; `cam.store_state(Mode.view, overwrite=True)`.
`view_task` chain: `stroke` -> `change_mode(stroke)`; `pick_ball`; `call_shot`; `ball_in_hand`; `zoom` -> `cam.zoom_via_mouse()`; `move` -> `cam.move_fixation_via_mouse()`; `hide_cue` -> clear hide_cue/english/elevation/power flags and hide the cue;
`elevation` -> `view_elevate_cue()` (like aim's but with `cue.show()`, no camera raise); `english` -> `view_apply_english()` (like aim's, without camera raise, `cue.show()`); `power` -> `view_apply_power()` (`cue.show()`, same formula);
`aim` -> `change_mode(aim, enter_kwargs={"load_prev_cam": True})`; `exec_shot` -> same as aim (sets `mode_stroked_from = Mode.aim`); `prev_shot` -> if `len(multisystem) > 1`: `switch_to_shot(active_index - 1)`; `change_mode(shot, enter_kwargs={"build_animations": False})`; `task.done`; else `cam.rotate_via_mouse()`.
In view mode there is no automatic cue_avoidance, `fix_cue_stick_to_camera`, rotate keys (`j`/`k`), `f` fine-control event or `t` adjust-head event (fine_control is in the keymap but no event sets it).
numpy `np.array`. Deps same as aim.

### 4.10 `modes/stroke.py` (121 lines) - `StrokeMode`
Keymap `{fine_control: False, stroke: True}`. State `call_shot_message=None`.
`enter()`: RELATIVE; `mode_stroked_from = last_mode`; `cue.track_stroke()`; `cue.show()`; events `f`/`f-up` fine_control, `s`/`s-up` stroke (held); tasks.
`exit()`: remove tasks; hide pending message; `cam.store_state(Mode.stroke, overwrite=True)`.
`stroke_task`: if `keymap[stroke]` (s held): if `not Global.game.shot_constraints.can_shoot()`: show message once, `TextOverlay('Shot must be called. Hold "c" to call your shot.', frame_color=(0,0,0,0.3), title_pos=(0,0,0.6), text_fg=(1,1,1,0.8), text_scale=0.05)`, `task.cont` (no stroking); else hide message; `if stroke_cue_stick()` (collision): `cue.set_object_state_as_render_state()`; `scene.record_stroke(cue.stroke)`; `active.strike()`; `change_mode(calculate)`; return (None = done).
else (s released): hide message; `cue_stick.setX(0)`; `cue.hide()`; `change_mode(last_mode)`; return.
`stroke_cue_stick()`: `max_speed_mouse = 7/0.4 = 17.5` (px/s units of normalised mouse); `max_backstroke = cue.specs.length * 0.5`; `with mouse: dt = mouse.get_dt(); dx = mouse.get_dy()` (vertical mouse); `speed = dx/dt`; if `speed > max_speed_mouse`: `dx *= max_speed_mouse/speed`; `newX = min(max_backstroke, cue_stick.getX() - dx*0.4)`; if `newX < 0`: `newX = 0; collision = scene.cue.stroke.is_shot()` else False; `cue_stick.setX(newX)`; `scene.cue.append_stroke_data()`; return `collision`. (`dt` can be 0 -> ZeroDivisionError risk in Python: `dx/dt` with float dt, `ZeroDivisionError` only if exactly 0.)
No escape binding in stroke (escape does nothing).

### 4.11 `modes/shot.py` (334 lines) - `ShotMode`
Keymap (all False): `aim, move, toggle_pause, undo_shot, restart_ani, quit, zoom, rewind, fast_forward, fine_control, cam_save, cam_load, show_help, close_scene, introspect, next_shot, prev_shot, parallel`.
Class attr `view_only = False` (ShotViewer sets `modes[shot].view_only = True`). Property `playback` (asserts built). 
`enter(build_animations=False, loop=False)`: RELATIVE; if build: `scene.build_shot_animation()`; `playback.loop = loop`; `playback.play()`; if not loop: `playback.seek(0.0)`; `_update_hud()`; events: `space` -> `self.toggle_pause` (direct handler, not keymap), `arrow_up` -> `scene.change_speed(2.0)`, `arrow_down` -> `scene.change_speed(0.5)`; plus keymap events (section 5); tasks `shot_view_task`, `shot_animation_task`, `shared_task`.
`exit(key="soft")`: key in `{advance, reset, soft}`; always leaves parallel mode; `advance`: if `multisystem[-1].simulated`: `Global.game.process_and_advance(multisystem[-1])`; if `shot_info.game_over`: `change_mode(Mode.game_over)` (**nested, see quirk**); if the rendered shot is not the latest: `scene.switch_rendered_system(-1)` + `system.resample(RENDER_DT)`; new system = `multisystem.active.copy()` with `ball.initial_orientation = old_render.get_final_orientation()` per ball; `reset_history()`; `multisystem.append(new_system)`; then `switch_rendered_system(-1)`, `_update_hud()`, `cue_avoid.init_collisions()`, `cue.reset_state()`, `scene.cue.set_render_state_as_object_state()`.
`reset`: if the active shot is not the last: `switch_rendered_system(-1)`, `_update_hud()`, `cue_avoid.init_collisions()`; else `scene.reset_animation()`; `cam.load_saved_state(mode_stroked_from)`; `system.reset_balls()` if simulated; per ball render: `set_render_state_from_history(0)` if it has quats, `set_render_state_as_object_state()`; `system.reset_history()`; `scene.system.resample(RENDER_DT)`.
All keys: remove tasks `shot_view_task, shot_animation_task, shared_task`.
`toggle_pause()`: `PLAYING` -> `pause()` else `play()`.
`shot_view_task` chain: `close_scene` -> `cam.store_state("last_scene", overwrite=True)`; send `close-scene`; `mode_mgr.end_mode()`; send `stop`; elif `aim` or `playback.finished` -> `change_mode(aim, exit_kwargs={"key": "advance"})`; elif zoom -> `cam.zoom_via_mouse()`; elif move -> `cam.move_fixation_via_mouse()`; elif `task.time > 0.3` -> `cam.rotate_via_mouse()`; else `mouse.touch()`.
`shot_animation_task` chain: `restart_ani` -> `playback.loop = True; playback.restart()`; `rewind` -> `playback.step(-scrub)`; `fast_forward` -> `playback.step(+scrub)`; `undo_shot` -> `change_mode(mode_stroked_from, exit_kwargs={"key":"reset"}, enter_kwargs={"load_prev_cam": True})`;
`parallel and view_only` -> clear; toggle `scene.enter/exit_parallel_mode()`; `prev_shot` -> clear, `scene.switch_to_shot(_find_previous_valid_shot())`, `_update_hud()`, `cue_avoid.init_collisions()`; `next_shot` -> same with `_find_next_valid_shot()`.
`_scrub_seconds() = (0.008 if fine_control else 0.03) * playback.speed` per frame.
`_find_previous/next_valid_shot()`: wrap-around search from `active_index -/+ 1` over `len(multisystem)` candidates, `_is_valid_shot(i) = multisystem[i].simulated or i != len(multisystem) - 1`; fallback current index.
Imports: `playback.{PlaybackState, ShotPlayback}`, `scene.RENDER_DT` (0.01), `collision.cue_avoid`, `hud`, `camera.cam`, `mouse`, `constants.rotate_downtime`.
Quirk (`shot.py:147`): `change_mode(Mode.game_over)` is called **from inside `ShotMode.exit`**, itself called by the outer `change_mode(aim, exit_kwargs advance)`. The inner call re-enters `exit` (soft), starts game_over; control returns to the outer `end_mode`, which then runs `start_mode(aim)`: game_over's `enter` ran, its `exit` is never called, aim's `enter` re-registers `escape` over game_over's handler. Expected visible result: game-over overlay appears **and** the aim mode starts on top of it. Unverified at runtime; the oracle/screenshot should settle it.

### 4.12 `modes/call_shot.py` (301 lines) - `CallShotMode`
Keymap `{quit: False, call_shot: True, next: False}`. State: `head_raise=0` (never changed), `trans_ball, ball_highlight, picking, instruction_message`, `ball_highlight_sequence` (Parallel interval), `closest_pocket, closest_ball`. Constant `FONT_OPACITY=0.95`.
`enter()`: RELATIVE; `cam.rotate(theta=cam.theta + head_raise)`; events `escape` quit, `c`/`c-up` call_shot held, `mouse1-up` -> `"next"` True; `picking = "ball"`; instruction `TextOverlay(title, frame_color=(0,0,0,0), title_pos=(0,0,0.6), text_fg=(1,1,1,0.95), text_scale=0.05)` with title `"Calling shot not required for this shot."` if `not shot_constraints.call_shot` else `'Select a ball to call. Click to confirm while holding "c".'`; tasks.
`exit()`: remove tasks; if picking in (ball, pocket): `remove_ball_highlight()`; `remove_transparent_ball()`; pause the highlight sequence; hide message; `cam.rotate(theta=cam.theta - head_raise)`.
`call_shot_task`: if `c` released -> `change_mode(last_mode)` (no kwargs), `task.done`. If shot does not need calling: replace the message with "Calling shot not required..." **every frame** (a new overlay each frame, previous hidden) and `task.cont`. Else `cam.move_fixation_via_mouse()` and:
* `picking == "ball"`: `closest = find_closest_ball()`; if changed: `remove_ball_highlight()`, `ball_highlight = closest.get_node("pos")`, `add_ball_highlight()`; if `keymap["next"]` (click): clear; `shot_constraints.ball_call = closest ball id`; `picking = "pocket"`; show `trans_ball`; message `'Now select a pocket. Click to confirm while holding "c".'`.
* `picking == "pocket"`: `closest = find_closest_pocket()`; if changed: `move_ball_highlight()`; on click: `msg = f"{player} called the {ball_id} in the '{pock_id}' pocket"` -> `Global.game.log.add_msg(msg, sentiment="neutral")`; `shot_constraints.pocket_call = pocket.id`; hide message; `change_mode(last_mode)`; `task.done`.
Highlight animation task `call_shot_ball_highlight_animation`: `phase = task.time * 4`; ball node `setZ(0.12 + 0.03*sin(phase))`; shadow `setAlphaScale(0.27 + 0.07*sin(-phase))`, `setScale(2.2 + 0.4*sin(phase))`. `add_ball_highlight`: `add_transparent_ball()` (hidden), remove the ball's shadow-update task, add the animation task, scale ball node by `1.3`. `remove_ball_highlight`: node scale / 1.3, shadow alpha 1, scale 1, `set_render_state_as_object_state()`, remove animation, re-add the ball's `_shadow_update_task`.
`add_transparent_ball`: loads the ball model (`closest_ball.model_path`) under `scene/table`, `MAlpha`, `setAlphaScale(0.4)`, pos = ball pos, hpr = sphere hpr. `move_ball_highlight`: `Parallel` of four `LerpFunc`s (ball node x,y; shadow x,y -> pocket centre x,y) duration 0.07 `easeInOut`.
`find_closest_ball()`: over `scene.balls`, ids in `shot_constraints.hittable`, `state.s in c.on_table`, minimising `norm3d(rvw[0] - cam.fixation.getPos())`; `find_closest_pocket()`: minimising `norm3d(pocket.center - fixation_pos)` over `table.pockets`.
numpy: `np.inf`, `np.sin`; `ptmath.norm3d`; `constants.on_table`.
Quirk: `find_closest_ball` returns None if no hittable ball is on the table -> AttributeError (`closest.get_node`) in the task.

### 4.13 `modes/pick_ball.py` (124 lines) - `PickBallMode`
Keymap `{quit: False, pick_ball: True, done: False}`. Events: `escape` quit, `q`/`q-up` pick_ball held, `mouse1-up` -> `"done"`. **`pick_ball_task` starts with `raise NotImplementedError("Woops, this is in a broken state, don't press that")`** (`pick_ball.py:45`): pressing `q` in aim/view mode crashes the task (everything after is dead code: cycle through `can_cue` balls with the same highlight animation, `"Now cueing the {id} ball"` log message, return to aim). The port must decide (port the crash vs show a message); contract question.
Highlight code same pattern as call_shot with animation task name `pick_ball_highlight_animation`.

### 4.14 `modes/ball_in_hand.py` (354 lines) - `BallInHandMode`
Keymap `{quit: False, ball_in_hand: True, next: False}`. Constant `FONT_OPACITY=0.95`. State `trans_ball, grab_ball_node, grab_ball_shadow_node, picking, instruction_message, grabbed_ball, grab_selection_highlight_sequence (Parallel)`.
`enter()`: RELATIVE; events `escape`, `g`/`g-up` held, `mouse1-up` -> `"next"`; by `shot_constraints.movable`:
* `None` (any ball): `picking="ball"`, message `'Select a ball to move. Click to confirm while holding "g".'`.
* `[]`: message `"No balls are available to move."` (picking stays None).
* 1 element: `grabbed_ball = scene.balls[movable[0]]`, nodes pos/shadow, `picking="placement"`, message `'Move the ball to a valid position. Click to place while holding "g".'`.
* else: `picking="ball"`, same select message.
All messages: `TextOverlay(frame_color=(0,0,0,0), title_pos=(0,0,0.6), text_fg=(1,1,1,0.95), text_scale=0.05)`.
`exit(success=False)` (never called with success): remove tasks (+`reset_instruction`); remove transparent ball; if picking == ball remove highlight; if placement and not success and a ball: `set_render_state_as_object_state()`; hide message and `title.destroy()`; pause sequence.
`ball_in_hand_task`: if `g` released: `change_mode(last_mode, enter_kwargs={"load_prev_cam": False})`, `task.done`; if `shot_constraints.ball_in_hand == NONE`: `task.cont`; `cam.move_fixation_via_mouse()`; then
* `picking == "ball"`: `closest = find_closest_ball()` (on-table balls in `movable` if set, nearest to fixation); on change: `remove_grab_selection_highlight()`, set `grabbed_ball` + nodes, `add_grab_selection_highlight()`; on click: clear; if `grabbed_ball`: `picking="placement"`; `cam.move_fixation(ball pos)`; remove highlight; `add_transparent_ball()`; message `'Move the ball to a valid position. Click to place while holding "g".'`.
* `picking == "placement"`: `move_grabbed_ball()` (ball + shadow x,y := `cam.fixation` x,y); on click: clear; `try_placement()` (rejects if any other ball has `norm3d(rvw[0] - pos) <= r + R_other`; accepts via `grabbed_ball.set_object_state_as_render_state(patch=True)`): success: `movable_count` = number of on-table balls (movable None) or `len(movable)`; if `> 1`: remove ghost ball, `picking="ball"`, clear grabbed nodes, message `'Select a ball to move...'`; else `change_mode(last_mode)`; `task.done`. Failure: message `"Invalid position! Balls cannot overlap."` with `text_fg=(1,0.5,0.5,0.9)`, and a one-shot task `reset_instruction` with `delay=1.5` s that hides the message.
Highlight animation `grab_selection_highlight_animation` identical constants to call_shot (ball z `0.12+0.03 sin`, shadow alpha `0.27+0.07 sin(-phase)`, shadow scale `2.2+0.4 sin`, ball node scale x1.3).
numpy `np.array`, `np.inf`, `np.sin`; `ptmath.norm3d`; `BallInHandOptions`; `panda_path`.
Quirk: with `movable == []`, `picking` is None and the task continues each frame doing nothing; `find_closest_ball` can return None -> AttributeError when no on-table movable ball.

### 4.15 Quirk summary for modes
`datatypes.py:57` pdb breakpoint; `shot.py:147` nested mode change; `cam_load.py:22-24` mode-lying; `pick_ball.py:45` raise; `call_shot.py` per-frame overlay creation when no call required (`call_shot.py` task, lines ~100-115); `calculate.py` orphaned simulation on escape; `purgatory.py` re-entry without enter kwargs (re-entering `calculate` would start a second simulation if the first finished; re-entering `shot` with no `build_animations` keeps state);
`game_over.py` has no `shared_task`, so its `quit` flag is never consumed; `aim.py`/`view.py` register `p-up`, `view.py` has no `s-up`; stroke has no escape.

---

## 5. Complete key and mouse binding table

Legend: **held** = down sets True, up sets False; **pressed** = down sets True only; **release** = only `-up` sets True; **event** = direct handler (not keymap). "consumed" = the task resets the flag. Priorities in 4.x. `shared_task` actions (quit, introspect, show_help, cam_load, cam_save) apply to every mode that adds it (all except `menu`, `game_over`).

| Mode | Input | Action / effect | Type |
|---|---|---|---|
| menu | `escape` / `escape-up` | `exit` (unfocus + reset focused input, else `sys.exit()`) | held |
| menu | `n` / `n-up` | `new_game` -> send `enter-game` | held |
| menu | `wheel_up` | `scroll_up` (scroll value -0.05, consumed) | pressed |
| menu | `wheel_down` | `scroll_down` (scroll value +0.05, consumed) | pressed |
| menu | `mouse1-up` | `"click"` (never read; clicks are handled by DirectGui) | release |
| menu | mouse hover/click | DirectGui: button enter/exit highlight, info buttons, dropdowns, checkboxes, entries, scroll bar | - |
| aim | `escape` | `quit` -> `close-scene` + menu | pressed |
| aim | `f` | `fine_control` | held |
| aim | `t` | `adjust_head` (mouse y changes camera theta only) | held |
| aim | `mouse1` | `zoom` (mouse dy zooms) | held |
| aim | `j` | `rotate_cue_left` (phi += 2 per frame, 0.1 fine) | held |
| aim | `k` | `rotate_cue_right` | held |
| aim | `s` | `stroke` -> mode stroke | pressed |
| aim | `v` | `view` -> mode view with `move_active=True` | pressed |
| aim | `1` | `cam_save` -> mode cam_save | pressed |
| aim | `2` | `cam_load` -> mode cam_load | pressed |
| aim | `h` | `show_help` -> `toggle-help` | pressed |
| aim | `q` | `pick_ball` -> mode pick_ball (broken) | pressed |
| aim | `c` | `call_shot` -> mode call_shot | pressed |
| aim | `g` | `ball_in_hand` -> mode ball_in_hand | pressed |
| aim | `b` | `elevation` (mouse dy changes cue elevation) | held |
| aim | `e` | `english` (mouse dx,dy changes tip offset) | held |
| aim | `x` | `power` (mouse dy changes V0) | held |
| aim | `space` | `exec_shot` -> take shot with current power, consumed | held |
| aim | `p-up` | `prev_shot` -> previous shot (needs >1 systems), consumed | release |
| aim | `i` / `i-up` | `introspect` (pdb) | held |
| aim | mouse move (default) | camera rotation about the cue ball + cue follows camera | - |
| view | `escape`, `mouse1`/up, `h`, `1`, `2`, `q`, `g`, `c`, `i`/`i-up`, `p-up`, `space`/up | as in aim (`space` held; `p-up` release; `mouse1` held; others pressed) | |
| view | `a` | `aim` -> mode aim with `load_prev_cam=True` | pressed |
| view | `s` | `stroke` -> mode stroke | pressed |
| view | `v` / `v-up` | `move` (mouse moves the fixation point) | held |
| view | `b` / `b-up` | `elevation` True on down; `hide_cue` True on up | pressed + release |
| view | `e` / `e-up` | `english` True on down; `hide_cue` on up | pressed + release |
| view | `x` / `x-up` | `power` True on down; `hide_cue` on up | pressed + release |
| view | mouse move (default) | `cam.rotate_via_mouse()` | - |
| stroke | `f` / `f-up` | `fine_control` | held |
| stroke | `s` / `s-up` | `stroke`; release returns to previous mode | held |
| stroke | mouse dy | cue stick backstroke/forward (see 4.10) | - |
| calculate | `escape` | `quit` | pressed |
| calculate | `mouse1` / up | `zoom` | held |
| calculate | `a` | `aim` (flag set, never used) | pressed |
| calculate | `v` / `v-up` | `move` | held |
| calculate | `h` | `show_help` | pressed |
| shot | `space` | pause/resume playback (direct handler `toggle_pause`) | event |
| shot | `arrow_up` | `scene.change_speed(2.0)` | event |
| shot | `arrow_down` | `scene.change_speed(0.5)` | event |
| shot (normal) | `escape` | `quit` | pressed |
| shot (view_only) | `escape` / `escape-up` | `close_scene` -> store `last_scene` camera, `close-scene`, end mode, `stop` | held |
| shot (normal) | `a` | `aim` -> next shot (exit key `advance`) | pressed |
| shot (normal) | `z` / `z-up` | `undo_shot` -> back to `mode_stroked_from` (exit `reset`, `load_prev_cam`) | held |
| shot | `mouse1` / up | `zoom` | held |
| shot | `v` / `v-up` | `move` | held |
| shot | `r` / `r-up` | `restart_ani` (loop on, restart) | held |
| shot | `arrow_left` / up | `rewind` (-0.03 s*speed per frame; 0.008 fine) | held |
| shot | `arrow_right` / up | `fast_forward` | held |
| shot | `f` / `f-up` | `fine_control` | held |
| shot | `1`, `2`, `h`, `i`/`i-up` | cam_save, cam_load, show_help, introspect | pressed |
| shot | `n-up` | `next_shot` | release |
| shot | `p-up` | `prev_shot` | release |
| shot (view_only) | `enter-up` | `parallel` toggle | release |
| shot | mouse move | `cam.rotate_via_mouse()` after 0.3 s since entry | - |
| pick_ball | `escape` quit; `q` / `q-up` pick_ball; `mouse1-up` -> `"done"` | (task raises) | |
| call_shot | `escape` quit; `c` / `c-up` call_shot; `mouse1-up` -> `"next"` | | pressed; held; release |
| ball_in_hand | `escape` quit; `g` / `g-up` ball_in_hand; `mouse1-up` -> `"next"` | | pressed; held; release |
| cam_save | `escape` quit; `1` / `1-up` cam_save | + DirectGui hover on the 9 slot buttons | pressed; held |
| cam_load | `escape` quit; `2` / `2-up` cam_load | | pressed; held |
| purgatory | `mouse1-up` regain True; `mouse1-down` regain False | click to resume the previous mode | release/down |
| game_over | `escape` | `quit` (flag set but no task consumes it) | pressed |
| every mode with `shared_task` | `quit` flag | send `close-scene`, `change_mode(menu)` | |
Mouse buttons 2 and 3 are not bound. `wheel_*` only in menus. Global (all modes, baseline) events: `window-event`, `close-scene`, `toggle-help`, `enter-game`, `stop` (ShotViewer).
Default keymap contents per mode are the `default_keymap` dicts listed in 4.x (all False unless stated: cam_load `cam_load=True`, cam_save `cam_save=True`, call_shot `call_shot=True`, ball_in_hand `ball_in_hand=True`, pick_ball `pick_ball=True`, stroke `stroke=True`).

### 5.1 Mode transition table
| From | Trigger | To (kwargs) |
|---|---|---|
| (start) | `Game.__init__` | menu |
| menu | `enter-game` message (Start Game button or `n`) | aim (via `Game._enter_game`) |
| menu | Quit button / escape | process exit |
| aim | `v` | view `{move_active: True}` |
| aim | `s` | stroke |
| aim | `q` / `c` / `g` | pick_ball / call_shot / ball_in_hand |
| aim | `space` (if `can_shoot`) | calculate (sets `mode_stroked_from = aim`) |
| aim | `p-up` (>1 systems) | shot |
| aim, view, shot, stroke(no esc), calculate, pick/call/hip, cam_*, purgatory-no | `1` / `2` | cam_save / cam_load |
| view | `a` | aim `{load_prev_cam: True}` |
| view | `s` / `q` / `c` / `g` | stroke / pick_ball / call_shot / ball_in_hand |
| view | `space` (if `can_shoot`) | calculate |
| view | `p-up` | shot `{build_animations: False}` |
| stroke | `s` released | last_mode |
| stroke | cue hits ball | calculate |
| calculate | simulation finished | shot `{build_animations: True}` |
| shot | `a` pressed or playback finished (exit `{key: advance}`) | aim |
| shot | `z` | `mode_stroked_from` (exit `{key: reset}`, enter `{load_prev_cam: True}`) |
| shot (view_only) | escape | scene closed, mode ended, `stop` message |
| shot | game over detected inside exit | game_over (nested, see 4.11) |
| pick_ball / call_shot / ball_in_hand | key released / selection done | aim / last_mode / last_mode `{load_prev_cam: False}` |
| cam_save | slot key released | last_mode (`load_prev_cam=True` if it was aim) |
| cam_load | slot key released | last_mode (aim is rewritten to view on entry) |
| any mode with shared_task | escape (quit) | menu after `close-scene` |
| any non-menu, non-purgatory mode | window loses focus (`window_task`) | purgatory |
| purgatory | click | last_mode |

---

## 6. `animate.py` (539 lines) - the parts that concern modes, menus and game flow
Imports: `gc, sys`, `simplepbr`, `attrs.define`, `ShowBase`, Panda core (`ClockObject, FrameBufferProperties, GraphicsWindow, TextNode, WindowProperties`), pooltool: `tasks, utils, camera.{CameraState,cam}, collision.cue_avoid, constants.menu_text_scale, globals, hud.{HUDElement,hud}, menu.MenuRegistry, modes.{Mode,ModeManager,all_modes}, mouse, scene.visual, config.settings, evolution.simulate, layouts.get_rack, objects.cue.datatypes.Cue, objects.table.collection.prebuilt_specs, objects.table.datatypes.Table, ruleset.{get_ruleset,Player,Ruleset}, system.datatypes.{MultiSystem,System,multisystem}, utils.{Run,get_total_memory_usage,human_readable_file_size}`. Randomness none; numba none; numpy none.

| Item | Kind | Detail |
|---|---|---|
| `ShowBaseConfig` | `@define` | `window_type: str|None=None`, `window_size: tuple[int,int]|None=None`, `fb_prop: FrameBufferProperties|None=None`, `monitor: bool=False`; classmethod `default()` = `(window_type="onscreen", window_size=None, fb_prop=None, monitor=False)` |
| `boop(frames=1)` | function | `graphicsEngine.renderFrame()` x frames |
| `window_task(win=None)` | function (event handler for `window-event`) | `no_purgatory_modes = {purgatory, menu}`; if not `win.get_properties().foreground` and current mode not in that set -> `change_mode(purgatory)`. Aspect fix: `diff = abs(w/h - 1.6)`; if `diff/1.6 < 0.05` return; else `area = w*h`, `height = sqrt(area/1.6)`, `width = height*1.6`; request `WindowProperties.setSize(int(width), int(height))`. |
| `_resize_offscreen_window(size)` | function | `win.setSize` |
| `_init_simplepbr()` | function | `simplepbr.init(enable_shadows=settings.graphics.shadows, max_lights=settings.graphics.max_lights)` |
| `Interface(ShowBase)` | class | `__init__(config)`: ShowBase init, `openMainWindow(fbprops, size)`, `setBackgroundColor(0.04,0.04,0.04)` (before pbr), `simplepbr_pipeline`, `mouse.init()` if a `GraphicsWindow`, `cam.init()`, `render.set_shader_off()` if `not settings.graphics.shader`, clock `MLimited` + `setFrameRate(settings.graphics.fps)`, `Global.register_mode_mgr(ModeManager(all_modes, visual))`, `init_modes()`, frame counter task `increment_frame`, optional `monitor` task, `_listen_constant_events()`. Methods: `close_scene`, `create_scene`, `monitor(task)`, `increment_frame(task)`, `finalizeExit()` -> `stop()`, `stop()` = `sys.exit()` |
| `Interface._listen_constant_events` | method | `window-event` -> `window_task`; `close-scene` -> `close_scene`; `toggle-help` -> `hud.toggle_help` |
| `Interface.close_scene` | method | exit parallel mode; `visual.teardown()`; `visual.strokes.clear()`; remove node `scene`; `hud.destroy()`; `multisystem.reset()`; `cam.fixation = None; cam.fixation_object = None; cam.fixated = False`; `gc.collect()` |
| `Interface.create_scene` | method | attach `scene` node under render; `visual.attach_system(multisystem.active_index)`; `visual.buildup()`; `R = max ball R`; `cam.fixate(pos=(table.w/2, table.l/2, R), node=visual.table.get_node("table"))` |
| `FrameStepper(Interface)` | class | offscreen renderer: `DEFAULT_FBF_CONFIG` (offscreen, RGB 8/8/8/0, depth 24), frame rate 10000, `_iterator(system, size=(int(1.6*720),720), fps=30)`, `iterator(...)` -> `(generator, frames)`; renders `int(playback.duration*fps)+1` frames via `playback.seek(frame/fps)` + `task_mgr.step()` (out of GUI scope, listed for completeness) |
| `ShotViewer(Interface)` | class | `__init__`: sets `modes[shot].view_only = True`, creates the (hidden) title text, `_stop()`. `show(shot_or_shots, title="Press <esc> to continue program execution", camera_state=None)`: `_start()` (reopen window, new pbr pipeline, `mouse.init()`), fill `multisystem`, `create_scene()`, camera state (`last_scene` if saved else given), title text `CustomOnscreenText(pos=(-1.55,-0.93), scale=0.049, white, ALeft)`, `hud.init(hide=[help_text])` if `settings.graphics.hud`, `update_event_baseline()`, `change_mode(shot, enter_kwargs={"build_animations": True, "loop": True})`, `task_mgr.run()`. Extra constant event `stop` -> `_stop` (closes window + `task_mgr.stop()`). |
| `Game(Interface)` | class | `__init__`: creates task chain `"simulation"` (1 thread), registers `enter-game` -> `_enter_game`, `update_event_baseline()`, `change_mode(menu)`. `_enter_game()`, `_create_system()`, `attach_system`, `attach_ruleset`, `start()` = `task_mgr.run()` |
| `FBF_FBP`, `DEFAULT_FBF_CONFIG` | module constants | |
| `run = Run()` | module global | table printer for `monitor` |
`__all__ = ["FrameStepper", "Game", "ShotViewer"]`.
`pooltool/main.py` (click command `run-pooltool`, option `--monitor`): `play = Game(attrs.evolve(ShowBaseConfig.default(), monitor=monitor)); play.start()`.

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

---

## 7. Other dependency edges from the scope (imports from other pooltool modules, outside this inventory)
`scene` (`SceneController`, `RENDER_DT`, `visual`: `multisystem`, `cue` (`has_focus, init_focus, match_ball_position, show/hide, get_node("cue_stick"|"cue_stick_focus"), set_render_state_as_object_state, set_object_state_as_render_state(skip_V0|patch), get_render_state, track_stroke, stroke, append_stroke_data, follow._ball, reset_state`), `balls`, `record_stroke`, `switch_to_shot`, `switch_rendered_system`, `build_shot_animation`, `playback`, `change_speed`, `reset_animation`, `system.resample`, parallel mode, `attach_system/buildup/teardown/strokes`), `playback` (`PlaybackState`, `ShotPlayback`: `play/pause/seek/step/restart/loop/finished/speed/state`),
`camera` (`cam`: `rotate`, `rotate_via_mouse`, `zoom_via_mouse`, `move_fixation(_via_mouse)`, `fixate`, `store_state`, `load_saved_state`, `load_state`, `phi`, `theta`, `fixation`, `states`), `collision.cue_avoid` (`min_theta`, `init_collisions`, `collision_task`), `ruleset` (`Ruleset.shot_constraints{ball_in_hand, movable, hittable, call_shot, ball_call, pocket_call, can_shoot(), cueball()}`, `log.add_msg/msgs/update`, `players`, `score`, `active_idx`, `active_player.can_cue/name`, `shot_info{winner, game_over}`, `process_and_advance`, `update_player_stats`), `system.System` (`strike`, `cue`, `balls`, `simulated`, `copy`, `reset_history`, `reset_balls`), `evolution.simulate/SimulationEngine`, `physics.resolve.Resolver`, `physics.utils.{tip_center_offset, tip_contact_offset}`, `ptmath.{norm3d, utils.norm2d}`, `constants.on_table`, `objects.{ball.render.BallRender, ball.datatypes.{Ball,BallParams}, cue.datatypes.{Cue,CueSpecs}, cue.render.StrokeRecording, table.components.Pocket, table.collection.prebuilt_specs, table.datatypes.Table}`, `layouts.get_rack`, `config.settings`, `utils.{panda_path, Run, strenum}`.
Assets used (all in `pooltool/models` -> `assets/models`, `pooltool/logo` -> `assets/logo`, `pooltool/ani/fonts` -> `assets/fonts`):
| Asset | Size | Used by |
|---|---|---|
| `models/menu/menu_background.jpeg` | 2560x1440 RGB | menu backdrop |
| `models/menu/button.png` | 98x98 RGBA, fully transparent | MenuButton geom (invisible hit/bounds helper) |
| `models/menu/backbutton.png`, `backbutton_hover.png` | 456x454, 435x459 | MenuBackButton states |
| `models/menu/info_button.png` | 128x126 | info buttons |
| `models/menu/dropdown_marker.png` | 282x139 | DirectOptionMenu popup marker |
| `models/menu/checked.png`, `unchecked.png`, `*.svg` | 413x400 | **unused** |
| `logo/logo.png` | 1920x1080 | menu logo (0.35 x 0.308 render2d half-size at z 0.65) |
| `logo/logo_pt_smaller.png` | 393x568 | HUD Logo |
| `models/hud/english/{circle,tip-outline}.png` | 245x245 | English, Jack pivot |
| `models/hud/english/crosshairs.png` | 41x43 | English |
| `models/hud/jack/{arc,cue}.png` | 200x192, 260x16 | Jack |
| `fonts/{HackNerdFontMono-Regular,LABTSECS,LABTSECW}.ttf` | | text |

---

## 8. Randomness, I/O, numba (scope-wide)
* Randomness: none in any module of this scope.
* Numba: none in scope (`utils.as_quaternion` in the shared `utils.py` is the only jit: `@jit(nopython=True, cache=const.use_numba_cache)`, render-side).
* numpy/math used: `np.array`, `np.inf`, `np.sin`, `np.pi` (hud, aim, view, call_shot, pick_ball, ball_in_hand, mouse); `ptmath.norm2d`, `norm3d`; plain `**(1/2)` (window aspect), `%` (phi), `min/max` clamps. No scipy.
* File I/O: `~/.config/pooltool/general.yaml` (settings; cattrs `unstructure_to`/`structure_from`, repair-on-corrupt), nothing else; image/font/model assets are read-only. `cam.states` and cue/camera slots are in-memory only; `last_scene` camera state is in-memory (per process).

---

## 9. Panda3D/DirectGui behaviour the Rust port must re-create (what is not visible in the Python source)
* **Scene graph**: `render2d`/`aspect2d`/`a2dTopLeft`, NodePath transforms (`setPos/Scale/R/Hpr`, `getRelativePoint`, `getTightBounds`, `wrtReparentTo`, `reparentTo` keeps local transform), `setBin("gui-popup", n)`, `setAlphaScale`, `setTransparency(MAlpha)`, `flattenLight`, `CardMaker`, `LineSegs` (thickness in pixels), `TextNode` layout (alignments ALeft/ARight/ACenter, `style=1` plain, `shadow`), `OnscreenImage` (card -1..1 scaled by `scale`), dynamic FreeType fonts (pixels-per-unit, 90 for LABTSECW when its pages are empty).
* **DirectGui** (sources in the venv): `DirectFrame/Label/Button/OptionMenu/CheckButton/Entry/ScrolledFrame`, `PGFrameStyle` reliefs (RAISED, SUNKEN, RIDGE; bevel width `borderWidth (0.1,0.1)`; default `frameColor (0.8,0.8,0.8,1)`), 4 button states (normal, press, rollover, disabled), `pressEffect=1` (button shrinks on press), `DGG.ENTER/EXIT/WITHIN/WITHOUT/B1PRESS/B1RELEASE` events, popup menu with highlight `(0.65,0.65,0.65,1)`, `item_pad`, popup marker; DirectCheckButton text indicator `' '`/`'*'`; DirectEntry editing (cursor, focus in/out callbacks, Enter -> command, overflow=1), DirectScrolledFrame (vertical bar `scrollBarWidth 0.04`, auto-hide, `pageSize`), `DGG.getDefaultClickSound()` = None.
* **Tasks/Intervals/Messenger**: per-frame tasks with `task.time` (seconds since the task was added), `doMethodLater`, task chains (`"simulation"` thread), `LerpFunc` with `easeInOut` blend, `Parallel`, `messenger.send/accept/ignore/get_events`, key events `name`, `name-up`, `name-repeat`, `-down` for mouse, `wheel_up/down`.
* **Window**: foreground flag (`win.get_properties().foreground`), size requests, cursor hidden/absolute/relative mouse modes, frame limiter (`ClockObject.MLimited`, `setFrameRate`), frame-rate meter.

## 10. Quirks (consolidated, with location)
1. `menu/_registry.py:31-37`, `_datatypes.py:668-671`: menu frames leak on every navigation (hide only).
2. `menus/settings.py:11-17`: FPS clamp raises for non-numeric input; clamp applies before field validation.
3. `menu/_factory.py` / `config/__init__.py`: widget generation depends on cattrs having resolved string annotations.
4. `hud.py:62`, `110-111`: hide of `help_text` is undone by the next `update_hud` frame; hint always visible.
5. `hud.py:122-124`: player stats rebuilt every frame.
6. `hud.py:238-239`: help string missing `)`; `hud.py:266-270` `toggle()` ignores `display`; `hud.py:400` number format differs from initial text.
7. `hud.py:197` parent `a2dTopLeft` is overridden by `reparentTo(help_node)` (effective aspect2d coordinates).
8. `hud.py:429` unused `Power` constructor args; `hud.py:686-688` hide resets to the active colour.
9. `constants.py` `logo_paths["smaller"]` file missing.
10. `modes/datatypes.py:57` `pdb.set_trace()` on `i`.
11. `modes/pick_ball.py:45` raises `NotImplementedError` (mode unusable).
12. `modes/shot.py:147` nested `change_mode(game_over)` inside `exit` (result: game over screen + aim mode; unverified).
13. `modes/cam_load.py:22-24` rewrites `last_mode` aim->view.
14. `modes/call_shot.py` creates a new `TextOverlay` every frame when no call is needed; `find_closest_*` None dereferences.
15. `modes/menu.py`: `n` starts a game from any menu and escape quits from any menu (focused-input behaviour for `n` unverified).
16. `modes/purgatory.py`: re-enters last mode without kwargs (e.g. `calculate` restarts a simulation task if none is running).
17. `modes/game_over.py`: no task consumes `quit`, no `shared_task`; escape in game over relies on whichever mode registered `escape` last.
18. `modes/stroke.py`: no escape binding; `dx/dt` division by zero if `dt == 0`.
19. `docs/getting_started/interface.md` mentions "Play now"; the button is "Start Game".

## 11. Open questions for the architect (with recommendation)
1. Pick-ball mode: port the crash literally? Recommend: keep the `q` binding and the mode, make the task a no-op that logs the same message once and returns to the previous mode (document under "Known upstream quirks"), because a panic is not a UI behaviour worth copying.
2. `pdb` introspection key `i`: recommend a no-op that logs `introspect requested`.
3. JIT warm-up screen ("Compiling simulation code..."): recommend keep the overlay for one frame-pair for visual parity but skip the warm-up simulation.
4. DirectGui look (bevelled RIDGE/SUNKEN/RAISED frames, popup menu, DirectEntry) is not a simple image: recommend writing a small immediate-mode-free widget layer in `pooltool_gui` that mirrors `PGFrameStyle` bevel geometry, and verify by screenshot pairs; the sources are in the venv path above.
5. Text metrics drive all menu layout (`getTightBounds` of labels, invisible `LineSegs`): recommend FreeType layout in Rust reproducing Panda's `TextNode` (line height, advance, pixels-per-unit 40/90), then compare positions of the first 10 menu elements against a Python dump of `NodePath.getPos()`; ask the oracle owner for that dump.
6. Game-over transition (4.11 quirk) needs an oracle trace: recommend capturing `Global.mode_mgr.mode` and visible overlays after the final shot of a 9-ball game before deciding.
7. Mouse relative mode semantics (unbounded deltas, normalised units): recommend implementing with winit raw `DeviceEvent::MouseMotion` scaled to Panda's normalised units (delta / (window_height/2) for both axes? to be confirmed with a recorded mouse trace) - needs a calibration against Python.

---

## 12. Dependency order (port order within this scope)
Level 0 (no deps inside the scope; can be ported in parallel):
`constants.py`, `action.py`, `fonts/__init__.py` (+ asset loading), `globals.py` (as the Rust application/context object), `tasks.py` (task scheduler/event bus), `modes/datatypes.py::Mode` enum.
Level 1: `mouse.py` (needs globals), `utils.py` UI part (`alignTo`, `CustomOnscreenText`, `TextOverlay`; needs fonts, globals, DirectGui-like widget layer), the **widget/text/layout layer** itself (Section 9).
Level 2 (independent of each other, parallel): 
* `menu/_datatypes.py` + `menu/_factory.py` + `menu/_registry.py` -> then `menu/menus/{main_menu, game_setup, settings}.py`, `menu/__init__.py` (needs `config` settings metadata + persistence from another inventory).
* `hud.py` (needs constants, utils, tasks, `objects.cue/ball` defaults, `physics.utils.tip_center_offset`, `ruleset.BallInHandOptions`).
Level 3: `modes/datatypes.py` (`BaseMode`, `ModeManager`; needs tasks, action, globals, scene interface) then the modes, which only need the camera/scene/ruleset/cue_avoid interfaces from other inventories:
 * parallel group A (no gameplay deps): `menu.py`, `purgatory.py`, `cam_load.py`, `cam_save.py`, `game_over.py`;
 * parallel group B (need camera + scene + hud + cue_avoid): `aim.py`, `view.py`, `stroke.py`;
 * parallel group C (need ruleset/shot constraints + ball render highlight): `call_shot.py`, `ball_in_hand.py`, `pick_ball.py`;
 * group D (need playback, simulation engine, game loop): `calculate.py`, `shot.py`.
Level 4: `animate.py` (`Interface`, `Game`, `ShotViewer`, `FrameStepper`, window task) and `main.py` (`run-pooltool`), then `modes/__init__.py` registration. `FrameStepper`/`ShotViewer` can be postponed behind `Game`.
Groups that are mutually independent: {menu stack} || {hud} || {modes A} || {modes B}, once Level 0/1 exist.
