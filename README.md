# pooltool_RUST

A 1:1 port of [pooltool](https://github.com/ekiefl/pooltool), the billiards
sandbox by Evan Kiefl, from Python to Rust. It runs on Windows, Linux and macOS.

The port covers everything pooltool does:

- The physics and the event-based simulation, with every resolver model.
- The five game types: eight-ball, nine-ball, three-cushion, snooker and
  sum to three.
- The AI and the ball layouts.
- The interactive 3D game: the same tables, balls, cues and room, and the same
  menus, HUD, game modes, camera, playback and image export.

"1:1" means the same behavior, the same numbers (checked bit for bit against the real
pooltool on the reference platform), the same look and the same files. One deliberate
difference you can see: the billiard tables of three-cushion and sum to three show a
procedural carom table in four styles and three cloths instead of upstream's empty
model ([docs/settings.md](docs/settings.md)).

**Status:** ported completely. The core (physics, simulation, rules, AI, layouts, file
formats, settings) is verified against the oracle, and the interactive game with all its
modes, menus and HUD is ported. In the look-parity check against the original screenshots,
38 screens are measured: 30 pass, 8 pass with a documented residual, and none fails.
Visible deliberate differences, such as more readable menus and a window that keeps its
aspect ratio, are listed in [`CONTRACT.md`](CONTRACT.md) 12.2. Details:
[`docs/parity-status.md`](docs/parity-status.md). The plan and the
rules for the port are in [`CONTRACT.md`](CONTRACT.md); the pinned upstream version is in
[`UPSTREAM.md`](UPSTREAM.md).

## Playing

```
cargo run --release --bin run-pooltool
```

The window opens on the main menu with the buttons **New Game**, **Settings** and **Quit**.
**New Game** (shortcut `n`) opens the game options; **Start Game** racks the table and
puts you in aim mode. The keys are the ones of pooltool; the ones you need first:

| Key | Does |
|---|---|
| mouse move | turn the camera around the cue ball (aim mode) |
| `e`, `b`, `x` (held) | mouse changes english, cue elevation, shot power |
| `s` | stroke mode: move the mouse to draw back and push the cue |
| `space` | take the shot with the current power |
| `v` | view mode: move the fixation point |
| `h` | show or hide the help |
| `1` / `2` | save / load a camera state |
| `escape` | back to the menu |

Every key of every mode is in [`port/keys.md`](port/keys.md). Options of the program:
[docs/building.md](docs/building.md). Where the settings live and how the carom tables are
chosen: [docs/settings.md](docs/settings.md).

## Documentation

| Page | Topic |
|---|---|
| [docs/architecture.md](docs/architecture.md) | workspace, module mapping, how the pieces fit |
| [docs/oracle.md](docs/oracle.md) | the Python reference harness and the fixtures |
| [docs/parity-status.md](docs/parity-status.md) | what is ported and how it is proven |
| [docs/settings.md](docs/settings.md) | config files, every setting, the carom table deviation |
| [docs/building.md](docs/building.md) | build, test, run, package, release |

## Layout

| Path | What it holds | Python original |
|---|---|---|
| `crates/pooltool` | physics, simulation, rules, AI, file formats | `pooltool/` without `ani/` |
| `crates/pooltool_gui` | the interactive 3D front end (Bevy) | `pooltool/ani/` |
| `crates/run_pooltool` | the `run-pooltool` program | `pooltool/main.py` |
| `crates/carom_tables` | generator of the carom table models | — |
| `assets/` | models, textures, fonts and logos, unchanged | `pooltool/models/`, `pooltool/ani/fonts/`, `pooltool/logo/` |
| `oracle/` | the Python reference harness that checks the port against pooltool | — |
| `fixtures/` | the reference data the oracle wrote | — |

## Build

```
cargo run --release --bin run-pooltool
cargo test --workspace
```

On Linux, Bevy needs `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.
Packaging and releases: [docs/building.md](docs/building.md).

## License

Apache-2.0, like pooltool. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
