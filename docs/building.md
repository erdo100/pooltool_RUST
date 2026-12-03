# Building, testing and packaging

## Requirements

* Rust, stable toolchain, edition 2024 (a current `rustup` stable is fine).
* Windows, Linux or macOS. Nothing in the code assumes a drive letter or a backslash.
* Linux, for the GUI crates (Bevy):
  `sudo apt-get install -y libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.
  The core crate `pooltool` needs nothing but Rust.
* Python is **not** needed to build, test or run. It is needed only to regenerate
  reference data ([oracle.md](oracle.md)).

## Build and run

```
cargo build --release                       # the whole workspace
cargo run --release --bin run-pooltool      # the program
```

The first build of the GUI compiles Bevy and takes several minutes; dependencies are
optimized even in debug builds (see the profile in the root `Cargo.toml`), and each
build directory can be large (use a shared `CARGO_TARGET_DIR` if you keep several
worktrees). For faster local GUI builds, pass `--features bevy/dynamic_linking` on the
command line; never commit it.

The program finds `assets/` by itself: `$POOLTOOL_RUST_ASSETS`, else `assets/` next to
the executable, else `../Resources/assets` (inside a macOS `.app`), else the repository's
`assets/` (CONTRACT.md 2.13).

### Options of `run-pooltool`

```
run-pooltool --help
run-pooltool --monitor
```

The command line is the one of upstream's `click` command: `--monitor` prints per-frame
information about the game ("Spit out per-frame info about game"), `--help` shows the usage
and exits. An unknown option or an extra argument is a usage error with exit code 2. There is
no other option; screenshots and image stacks are made through the library
(`pooltool_gui::image`), the viewer for a system through
`pooltool_gui::interact::show(&system)`, which opens the window once per process
(see [architecture.md](architecture.md)).

## Use the core as a library

The crate `pooltool` has the API of Python's `pooltool` package
([architecture.md](architecture.md)). Add it as a path or git dependency, then:

```rust
use pooltool::evolution::event_based::simulate::SimulateOptions;
use pooltool::{System, simulate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut system = System::example()?;
    let shot = simulate(&mut system, &SimulateOptions::default())?;
    println!("{} events", shot.events.len());
    Ok(())
}
```

The crate creates no files until you read a setting or build a default resolver
([settings.md](settings.md)).

## Test

```
cargo test -p pooltool            # the core against the fixtures (about 1 300 tests)
cargo test -p carom_tables
cargo test -p pooltool_gui        # headless GUI tests, no GPU needed
cargo test --workspace            # everything
```

* The core tests read `fixtures/`; no Python runs. `$POOLTOOL_RUST_FIXTURES` points them at
  another directory.
* Tests that may reach a setting call `pooltool::testkit::isolate_config()` first, so no
  test reads or writes your config directory.
* The tolerance depends on the platform ([parity-status.md](parity-status.md)): bit equality
  on Windows x86-64, the fallback columns of CONTRACT.md 5.6 elsewhere.

Before a commit (the working rules of [`CLAUDE.md`](../CLAUDE.md)):

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

This is exactly what CI runs on `windows-latest`, `ubuntu-latest` and `macos-latest`
(`.github/workflows/ci.yml`), followed by `cargo build --release --bin run-pooltool`.
There are no GPU tests in CI.

## Package a release

A release archive holds the release binary, `assets/`, `LICENSE`, `NOTICE`, `README.md` and
`packaging/FIRST_START.txt`. Build first, then pack with the script of your system:

Windows (PowerShell), output `dist/pooltool_RUST-<version>-windows.zip`:

```powershell
cargo build --release --locked --bin run-pooltool
.\packaging\package.ps1 -Version 0.1.0 -Binary target\release\run-pooltool.exe -OutDir dist
```

Linux, output `dist/pooltool_RUST-<version>-linux.tar.gz`:

```bash
cargo build --release --locked --bin run-pooltool
packaging/package.sh linux 0.1.0 target/release/run-pooltool dist
```

macOS (Apple Silicon), output `dist/pooltool_RUST-<version>-macos.tar.gz`, containing
`pooltool_RUST.app` with the assets in `Contents/Resources/assets` and an ad-hoc signature
(`codesign --sign -`, which is not a developer signature):

```bash
cargo build --release --locked --bin run-pooltool
packaging/package.sh macos 0.1.0 target/release/run-pooltool dist
```

`packaging/workspace_version.sh` prints the workspace version from the root `Cargo.toml`.

### Releases on GitHub

Pushing a tag `v<version>` runs `.github/workflows/release.yml`: it checks that the tag
equals the workspace version, builds and packs on the three systems and attaches the
archives to the GitHub release. A manual run (workflow_dispatch) does the same without
publishing; the archives stay as workflow artifacts. Intel Macs are not built (build from
source).

### First start on a user's machine

The binaries are not code-signed (decision Q5 of CONTRACT.md 13), so Windows SmartScreen
and macOS Gatekeeper warn on the first start. The steps are in
[`packaging/FIRST_START.txt`](../packaging/FIRST_START.txt), which is part of every archive.
Keep the `assets` folder next to the program, or set `POOLTOOL_RUST_ASSETS`.
