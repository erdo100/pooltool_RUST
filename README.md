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

**Status:** work in progress. The core (physics, simulation, rules, AI, layouts, file
formats, settings) is ported and verified against the oracle; the interactive game is
being built. Details: [`docs/parity-status.md`](docs/parity-status.md). The plan and the
rules for the port are in [`CONTRACT.md`](CONTRACT.md); the pinned upstream version is in
[`UPSTREAM.md`](UPSTREAM.md).

<!-- PREWORK(X03): needs G16: "Playing" section (starting the game, keys, menus, one
     screenshot) and the final status sentence once the game is merged. -->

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
