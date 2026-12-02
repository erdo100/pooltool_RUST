//! Port of pooltool/config/paths.py
//!
//! Work package C13 (see `port/packages.md`).
//!
//! Upstream builds `~/.config/pooltool` at import time and creates the two
//! directories as a side effect. The port (deviation D2, CONTRACT.md 7.1 and
//! 2.11) keeps its own directory, `$POOLTOOL_RUST_CONFIG_DIR` or
//! `<home>/.config/pooltool_rust`, and creates it lazily: the constants
//! `CONFIG_DIR`, `PHYSICS_DIR` and `GENERAL_CONFIG` are functions that create
//! the directory they name on first use. Nothing is created when the library is
//! only linked, and nothing ever points into pooltool's own directory.

use std::path::PathBuf;

use crate::testkit::CONFIG_DIR_ENV;

/// Name of the port's directory below `<home>/.config` (pooltool uses `pooltool`).
pub const CONFIG_DIR_NAME: &str = "pooltool_rust";

/// `HOME`: `Path.home()`.
///
/// Falls back to the current directory when the operating system knows no
/// home directory (Python would raise `RuntimeError`).
pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// The config directory without creating it: `$POOLTOOL_RUST_CONFIG_DIR` if set
/// and not empty, else `<home>/.config/pooltool_rust`.
pub fn config_dir_path() -> PathBuf {
    match std::env::var_os(CONFIG_DIR_ENV) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join(".config").join(CONFIG_DIR_NAME),
    }
}

/// `CONFIG_DIR`, created (`mkdir(parents=True, exist_ok=True)`) on every call.
///
/// A failure to create the directory is not reported here; the next read or
/// write of a file in it reports it.
pub fn config_dir() -> PathBuf {
    let dir = config_dir_path();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `PHYSICS_DIR = CONFIG_DIR / "physics"`, created on every call.
pub fn physics_dir() -> PathBuf {
    let dir = config_dir().join("physics");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `GENERAL_CONFIG = CONFIG_DIR / "general.yaml"` (the directory is created).
pub fn general_config() -> PathBuf {
    config_dir().join("general.yaml")
}
