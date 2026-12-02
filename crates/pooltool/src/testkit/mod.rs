//! No Python original: test support for the parity tests (CONTRACT.md 5.6
//! and 10).
//!
//! * [`fixtures`]: reads the reference data the oracle wrote to `fixtures/`.
//! * [`tol`]: the tolerance classes of CONTRACT.md section 5.6, in code. This
//!   module is the only place where a tolerance number may appear; a test
//!   names a class, never a literal.
//! * [`isolate_config`]: points the port's config directory at a temporary
//!   directory, so that no test reads or writes a user's settings.
//!
//! Written by the contract. Every test of the crate uses it; changes go
//! through a contract change.

pub mod fixtures;
pub mod tol;

use std::path::PathBuf;
use std::sync::Once;

/// Environment variable that overrides the fixture directory.
pub const FIXTURES_ENV: &str = "POOLTOOL_RUST_FIXTURES";

/// Environment variable of the port's config directory (`config::paths`).
pub const CONFIG_DIR_ENV: &str = "POOLTOOL_RUST_CONFIG_DIR";

/// The `fixtures/` directory at the repository root (or `$POOLTOOL_RUST_FIXTURES`).
pub fn fixtures_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(FIXTURES_ENV) {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
}

static ISOLATE: Once = Once::new();

/// Point `$POOLTOOL_RUST_CONFIG_DIR` at a fresh directory under the system
/// temp directory, once per test process. Call it at the start of every test
/// that may reach `config::paths` (settings, resolver YAML, default engine).
pub fn isolate_config() -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("pooltool_rust_test_config_{}", std::process::id()));
    ISOLATE.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create test config dir");
        // SAFETY: called once, before the test touches any config path; tests
        // that need isolation call this first. Other threads only read the
        // variable after this `Once` has completed.
        unsafe { std::env::set_var(CONFIG_DIR_ENV, &dir) };
    });
    dir
}
