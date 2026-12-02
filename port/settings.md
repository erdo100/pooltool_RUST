# Appendix D: settings

Port of `pooltool/config/__init__.py` and `config/paths.py` (work package C13).
The menus generate their widgets from these tables (`menu/_factory.py`), so the
display names, descriptions, display types and the order are part of the look
and are copied verbatim.

## D.1 Files and locations

| | pooltool (Python) | pooltool_RUST |
|---|---|---|
| config directory | `Path.home()/".config/pooltool"` on every OS | `std::env::home_dir()/.config/pooltool_rust` on every OS, overridden by `$POOLTOOL_RUST_CONFIG_DIR` (decision, CONTRACT.md 7.1) |
| general settings | `<dir>/general.yaml` | same name, same layout plus the two carom keys (D.4) |
| corrupt settings dump | `<dir>/.general.yaml` | same |
| physics resolver | `<dir>/physics/resolver.yaml`, `resolver_3d.yaml` | same names, same layout (CONTRACT.md 4.4) |
| when created | at `import pooltool` (directories, `general.yaml`, `resolver.yaml`) | lazily: on the first read of the settings or of the default resolver; nothing is created when the library is only linked |

Reading rules (verified against upstream with a scratch home, which corrects
`port/inventory/objects.md` 12.2): unknown keys are **ignored**; a missing key
inside a category takes its default; a missing category, a wrong type or an
unknown enum value is a structuring error, after which the file is moved to
`.general.yaml` with a message on stderr and a default file is written. The
message text is `"{path} is malformed and can't be loaded. It is being replaced
with a default working version. Your version has been moved to {dump_path} if you
want to diagnose it. Here is the error:\n{error}"` printed through `utils::Run::info`
(the Python traceback becomes the Rust error's `Display`).

Writing: `yaml.dump(sort_keys=False)` layout, i.e. the exact text below. Each
change made through a menu widget reads the file, changes one field and writes the
whole file (`SettingsProxy.write`). `SettingsProxy` caches what it read and
re-reads only after its own `write()` (quirk Q-O22: edits by other processes are
not seen).

Default `general.yaml` of the Rust port (the Python file is the same without the
last two graphics keys):

```yaml
graphics:
  room: true
  floor: true
  table: true
  shadows: false
  shader: true
  lights: true
  max_lights: 13
  physical_based_rendering: false
  debug: false
  fps: 45
  fps_inactive: 5
  hud: true
  table_style: Tournament
  cloth: Blue
gameplay:
  game_type: Nine Ball
  table_name: 7 Ft Showood
  enforce_rules: false
  three_dimensional: false
  cue_collision: true
system:
  show_frame_rate: true
  window_width: 1400
  sync_video: false
  gl_check_errors: false
  gl_version_major: 3
  gl_version_minor: 2
```

## D.2 `SettingsMetadata` and enums

`SettingsMetadata { display_name: String, description: String = "", category: SettingsCategory = GRAPHICS, display_type: DisplayType = NONE }`.
`SettingsCategory`: `GRAPHICS = "graphics"`, `GAMEPLAY = "gameplay"`, `SYSTEM = "system"`.
`DisplayType`: `NONE = "none"`, `CHECKBOX = "checkbox"`, `DROPDOWN = "dropdown"`,
`INTEGER = "integer"`, `FLOAT = "float"`, `STRING = "string"`.
In Rust every config struct exposes `fn fields() -> &'static [FieldMeta]` (name,
metadata, a getter and a setter on a dynamic value), which replaces
`attrs.fields_dict` + `field.metadata` for the menu factory.

## D.3 Every setting

`GraphicsConfig` (category `graphics`):

| field | type | default | display type | display name | description |
|---|---|---|---|---|---|
| `room` | bool | true | CHECKBOX | Room | Whether to render the room or not. |
| `floor` | bool | true | CHECKBOX | Floor | Whether to render the floor or not. |
| `table` | bool | true | CHECKBOX | Table | Whether to render the table or not. |
| `shadows` | bool | false | CHECKBOX | Environment Shadows | Whether to render environmental shadows. Ball and cushion shadows are unaffected by this setting. |
| `shader` | bool | true | CHECKBOX | Advanced Shader | Whether to use the advanced shader. Uncheck for a cartoony visual effect. |
| `lights` | bool | true | CHECKBOX | Lighting | Whether to render scene lighting. When disabled, uses flat shading. |
| `max_lights` | int | 13 | NONE | Maximum Lights | Maximum number of dynamic lights that can be rendered simultaneously. |
| `physical_based_rendering` | bool | false | CHECKBOX | Physically-Based Rendering | Use PBR materials for more realistic lighting and surface appearance. |
| `debug` | bool | false | CHECKBOX | Debug Visualizations | Show collision shapes and debug wireframes for the table and cue. |
| `fps` | int | 45 | INTEGER | Frame Rate | Target frames per second when the application window is active. |
| `fps_inactive` | int | 5 | NONE | Inactive Frame Rate | Reduced frame rate when the application window loses focus to save resources. |
| `hud` | bool | true | CHECKBOX | HUD Elements | Show heads-up display elements like english indicator, power gauge, and stroke jack. |
| `table_style` (**new, D1**) | `TableStyle` | `TOURNAMENT` | DROPDOWN | Carom Table | Style of the carom table used for three-cushion and sum to three. |
| `cloth` (**new, D1**) | `Cloth` | `BLUE` | DROPDOWN | Carom Cloth | Cloth color of the carom table. |

`GameplayConfig` (category `gameplay`):

| field | type | default | display type | display name | description |
|---|---|---|---|---|---|
| `game_type` | `GameType` | `NINEBALL` | DROPDOWN | Game Type | Choose the type of pool game to play. |
| `table_name` | `TableName` | `SEVEN_FOOT_SHOWOOD` | DROPDOWN | Table | Select the table you wish to play on. |
| `enforce_rules` | bool | false | CHECKBOX | Enforce Rules | Whether to enforce game rules or allow free play. |
| `three_dimensional` | bool | false | CHECKBOX | 3D Physics | Simulate balls in three dimensions: elevated strikes launch the ball, airborne balls bounce off the table, and cushion contacts respect the nose height. Uses the resolver_3d.yaml physics file. |
| `cue_collision` | bool | true | NONE | Cue Collision | If selected, the cue stick respects cushion and ball geometry, which constrains the cue's possible orientations. If unselected, the cuestick ignores all geometry. |

`SystemConfig` (category `system`, no menu):

| field | type | default | effect in the port |
|---|---|---|---|
| `show_frame_rate` | bool | true | frame-rate meter in the top-right corner (port/gui.md 5.6) |
| `window_width` | int | 1400 | window width; height `window_height() = (window_width as f64 / aspect_ratio) as i64` (truncation) = 875 |
| `sync_video` | bool | false | Bevy present mode: `true` = Fifo (vsync), `false` = AutoNoVsync |
| `gl_check_errors` | bool | false | kept for file parity; no effect (wgpu validates in debug builds) |
| `gl_version_major` | int | 3 | kept for file parity; no effect |
| `gl_version_minor` | int | 2 | kept for file parity; no effect |
| `aspect_ratio` | f64 | 1.6 | `init=False`: not in the file, not editable |

`fullscreen #f` is hard-coded upstream; the port opens a windowed window too.

## D.4 The carom settings (deviation D1)

The user's decision: the billiard tables of pooltool (`BILLIARD_WIP`,
`SUMTOTHREE_WIP`; used by three-cushion and sum to three) have no 3D model
upstream (`TableModelDescr.null()`, a bare blue plane). In the Rust port they show
the procedural carom table of `crates/carom_tables`
(`assets/models/table/carom_<style>/carom_<style>.glb`). This is a deliberate
deviation from 1:1, recorded as D1 in CONTRACT.md 12.2. The core types are not
changed: `Table.model_descr` stays `null`, so system files stay identical; the GUI
(`TableRender`, via `pooltool_gui::carom`, package G18) picks the carom model when
the table type is `BILLIARD` and `graphics.table` is true.

```rust
str_enum! { pub enum TableStyle {          // config/mod.rs (C13)
    TOURNAMENT = "Tournament",             // asset carom_tournament (default)
    BLACK_ASH_FLUTED = "Black ash, fluted legs",      // carom_black_ash_fluted
    ANTHRACITE_CURVED = "Anthracite curved apron",    // carom_anthracite_curved
    BLACK_FRAME_V_LEGS = "Black frame, V legs",       // carom_black_frame_v_legs
} }
str_enum! { pub enum Cloth {
    BLUE = "Blue",                         // default
    GREEN = "Green",
    GREY = "Grey",
} }
```

`TableStyle::asset_id()` returns the lower-case id (`tournament`, ...);
`Cloth::id()` returns `blue`, `green`, `grey`, the keys of the `carom_cloth_factors`
extras that the generator writes into the `cloth` material of every carom `.glb`.
The cloth replaces the style's own default cloth (the generator's default for
`black_ash_fluted` is grey; the setting wins). Both dropdowns appear in the
Settings menu under "Graphics" after "HUD Elements", in the order above.
Python ignores the two keys when it reads the file (unknown keys are ignored) and
drops them when it rewrites it.
