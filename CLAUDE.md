# Working rules for pooltool_RUST

pooltool_RUST is a 1:1 port of pooltool (Python) to Rust. The pinned upstream
commit is in `UPSTREAM.md`; the module map, data types, numeric rules and work
packages are in `CONTRACT.md`. Read both before changing code.

## What "1:1" means here

- **Same behavior:** every public function, class and setting of pooltool has a
  Rust counterpart with the same name in snake_case. The module paths mirror
  the Python ones (`pooltool/physics/resolve/ball_ball/...` becomes
  `crates/pooltool/src/physics/resolve/ball_ball/...`).
- **Same numbers:** the same formulas in the same operation order, in `f64`.
  The tests compare against reference data that the oracle (`oracle/`) produced
  with the real pooltool. Tolerances are set in `CONTRACT.md`, and nowhere
  else.
- **Same look and feel:** the same models, textures, fonts, colors, layout,
  text, key bindings and camera behavior. Panda3D's shading is rebuilt as our
  own shaders. Proof is a screenshot next to the Python original from the same
  camera state.
- **Same files:** a system, a shot or a settings file that pooltool writes can
  be read here, and the other way round.

When the Python original has a bug, port the bug, write it down in
`CONTRACT.md` under "Known upstream quirks", and leave the fixing to a
deliberate decision.

## Platforms

Windows, Linux and macOS. No platform-specific code outside `cfg` blocks that
CI covers on all three. Paths go through `std::path`. Nothing may assume a
drive letter or a backslash.

## Code

- Rust 2024 edition, stable toolchain. `cargo fmt`, `cargo clippy -D warnings`
  and `cargo test --workspace` must pass before every commit.
- Comments, docs, identifiers and commit messages are in English.
- No Python at runtime. Python appears only in `oracle/`, which produces the
  reference data.
- Each Rust file names its Python original in its first doc line, as in
  `//! Port of pooltool/physics/evolve/__init__.py`.

## Branches

`main` holds only reviewed and integrated work. Each work package runs on its
own branch `wave-<n>/<id>` in its own worktree, and the coordinator merges it.
Agents do not push.
