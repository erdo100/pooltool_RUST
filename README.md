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

**Status:** work in progress. The plan and the rules for the port are in
[`CONTRACT.md`](CONTRACT.md). The pinned upstream version is in
[`UPSTREAM.md`](UPSTREAM.md).

## Layout

| Path | What it holds | Python original |
|---|---|---|
| `crates/pooltool` | physics, simulation, rules, AI, file formats | `pooltool/` without `ani/` |
| `crates/pooltool_gui` | the interactive 3D front end (Bevy) | `pooltool/ani/` |
| `crates/run_pooltool` | the `run-pooltool` program | `pooltool/main.py` |
| `assets/` | models, textures, fonts and logos, unchanged | `pooltool/models/`, `pooltool/ani/fonts/`, `pooltool/logo/` |
| `oracle/` | the Python reference harness that checks the port against pooltool | — |

## Build

```
cargo run --release --bin run-pooltool
cargo test --workspace
```

On Linux, Bevy needs `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.

## License

Apache-2.0, like pooltool. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
