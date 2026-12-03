# Settings and the carom table deviation

The full specification is [`port/settings.md`](../port/settings.md) (every field with
default, display name, description and display type) and CONTRACT.md 7. This page
explains where the files are, what you can change, and the one deliberate deviation
from pooltool that you can see in the game.

## Where the files are

pooltool keeps its files in `~/.config/pooltool`. The port does **not** touch that
directory (deviation D2): it uses its own, so that Python never rewrites the
port's file (it would drop the carom keys) and the two programs never mix.

| | Location |
|---|---|
| config directory | `$POOLTOOL_RUST_CONFIG_DIR` if set and not empty, else `<home>/.config/pooltool_rust` on every OS (`<home>` is the user's home directory; on Windows that is `%USERPROFILE%`) |
| general settings | `<config dir>/general.yaml` |
| a settings file that could not be read | moved to `<config dir>/.general.yaml`, with a message on stderr; a default file is written |
| physics resolver | `<config dir>/physics/resolver.yaml` and `resolver_3d.yaml` (the latter for the "3D Physics" setting) |

The directory and the files are created on first use, not when the library is
linked. File names and layouts are the same as pooltool's, so you can **copy**
pooltool's `general.yaml` and `physics/*.yaml` into the port's directory (and back,
see below). Reading rules: unknown keys are ignored, a missing key takes its default,
a missing section, a wrong type or an unknown enum value makes the file malformed.
The code is `pooltool::config` (`config::paths::config_dir_path()`,
`config::settings()`).

## What the settings are

Three sections, written in this order by `yaml.dump(sort_keys=False)`:

* **graphics** (editable in the Settings menu): `room`, `floor`, `table`, `shadows`,
  `shader`, `lights`, `max_lights` (13), `physical_based_rendering`, `debug`, `fps` (45),
  `fps_inactive` (5), `hud`, and, new in the port, `table_style` and `cloth`
  (below).
* **gameplay** (Game Setup menu and Settings menu): `game_type` (default `Nine Ball`),
  `table_name` (`7 Ft Showood`), `enforce_rules`, `three_dimensional`, `cue_collision`.
* **system** (no menu): `show_frame_rate`, `window_width` (1400; the height follows from the
  fixed aspect ratio 1.6, 875), `sync_video`, and three OpenGL keys that are kept so the
  file stays compatible and have no effect in the port.

The default file text is in `port/settings.md` D.1. The Rust code exposes every field
with its display name, description and display type
(`GraphicsConfig::fields()`, `GameplayConfig::fields()`, `SystemConfig::fields()`),
which is what the menus are built from, as `menu/_factory.py` does upstream.

The physics settings (which collision models are used) are not in `general.yaml` but in
the resolver YAML files; the format is CONTRACT.md 4.4 and the Rust type is
`pooltool::physics::resolve::Resolver`.

## Deviation D1: the carom table

pooltool has no 3D model for its billiard tables (`BILLIARD_WIP`, `SUMTOTHREE_WIP`,
used by three-cushion and sum to three): upstream draws a bare blue plane (the `null`
model). On the user's decision the port shows a procedural carom table instead
(CONTRACT.md 12.2, D1). What changes and what does not:

* **Changes (look only):** for a table of type `BILLIARD`, with `graphics.table` on, the
  game draws one of four styles in one of three cloths, built by `crates/carom_tables`
  and stored as `assets/models/table/carom_<style>/carom_<style>.glb`.
* **Does not change:** the core. `Table.model_descr` stays `null`, so system files are
  byte-identical to pooltool's and can be exchanged in both directions. The physics of
  the table is unchanged.
* **Two new settings**, in Settings, Graphics, after "HUD Elements":

| Key | Display name | Values (as written in `general.yaml`) | Default |
|---|---|---|---|
| `table_style` | Carom Table | `Tournament`, `Black ash, fluted legs`, `Anthracite curved apron`, `Black frame, V legs` | `Tournament` |
| `cloth` | Carom Cloth | `Blue`, `Green`, `Grey` | `Blue` |

The chosen cloth replaces the style's own default cloth (the generator's default for
`Black ash, fluted legs` is grey; the setting wins). The cloth is the `baseColorFactor` of
the `cloth` material of the `.glb`; the factors of the three cloths are stored in the
file's extras (`carom_cloth_factors`) and in `carom_tables::style::CLOTHS`.

pooltool itself ignores the two keys when it reads the file and drops them when it
rewrites it. To go back to pooltool, copy the port's `general.yaml` over; to try the port
with your pooltool settings, copy pooltool's file (the two keys then take their defaults).

### Rebuilding the carom models

```
cargo run -p carom_tables --release --bin build-carom-tables     # writes assets/models/table/carom_*/
cargo test -p carom_tables
cargo run -p carom_tables --release --example preview -- <file.glb> <out.png> --view corner
```

(`crates/carom_tables/README.md` describes the node layout, the materials and the extras.)
The models are committed, so nobody needs to run this to play.

### Looking at the result

The oracle has no counterpart for the carom table; the screens C-1 to C-12 of
CONTRACT.md 10.3 (every style and cloth from two views) are reviewed by the user, and
three-cushion and sum to three are compared with Python's `null` model with
`graphics.table = false`.

## In the game

The menu path is **Settings**, then Graphics: "Carom Table" and "Carom Cloth" come after
"HUD Elements" and write `table_style` and `cloth` into `general.yaml`. They are read when a
game is started (**New Game**, **Start Game**) and only change billiard tables
(three-cushion and sum to three). `crates/pooltool_gui/examples/g18_carom_screens.rs`
renders every style and cloth.
