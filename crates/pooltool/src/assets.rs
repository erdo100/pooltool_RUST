//! No Python original: locates the `assets/` directory (replaces `ani.constants.model_dir`).
//!
//! Work package C01 (see `port/packages.md`, CONTRACT.md section 2.13).
//!
//! The asset root is, in this order:
//!
//! 1. `$POOLTOOL_RUST_ASSETS` (used as given, if set and not empty);
//! 2. `<directory of the executable>/assets`, if that is a directory;
//! 3. `<directory of the executable>/../Resources/assets` (the macOS `.app`
//!    layout), if that is a directory;
//! 4. `<repository>/assets`, compiled in as `CARGO_MANIFEST_DIR/../../assets`.
//!
//! Python's `model_dir` was `<package>/models`; the folders below the root
//! keep the upstream names: `models`, `logo`, `fonts` (upstream
//! `ani/fonts`) and `camera_states` (upstream `ani/camera/states`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Environment variable that overrides the asset root.
pub const ASSETS_ENV: &str = "POOLTOOL_RUST_ASSETS";

/// The asset root of a given environment: `env` is the value of
/// [`ASSETS_ENV`], `exe_dir` the directory of the running executable. The
/// pure form of [`root`], for tests.
pub fn root_from(env: Option<&OsStr>, exe_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = env.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(exe_dir) = exe_dir {
        let beside = exe_dir.join("assets");
        if beside.is_dir() {
            return beside;
        }
        let bundle = exe_dir.join("..").join("Resources").join("assets");
        if bundle.is_dir() {
            return bundle;
        }
    }
    repository_root()
}

/// `<repository>/assets`, found at compile time.
pub fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
}

/// The asset root (evaluated on every call, so tests can change the environment).
pub fn root() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    root_from(std::env::var_os(ASSETS_ENV).as_deref(), exe_dir.as_deref())
}

/// `<root>/models`: ball sets, tables, cue, room, HUD and menu models.
pub fn model_dir() -> PathBuf {
    root().join("models")
}

/// `<root>/logo`.
pub fn logo_dir() -> PathBuf {
    root().join("logo")
}

/// `<root>/fonts`.
pub fn font_dir() -> PathBuf {
    root().join("fonts")
}

/// `<root>/camera_states`: the six stored camera states.
pub fn camera_states_dir() -> PathBuf {
    root().join("camera_states")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_wins_and_empty_is_ignored() {
        let got = root_from(Some(OsStr::new("/somewhere/assets")), None);
        assert_eq!(got, PathBuf::from("/somewhere/assets"));
        let got = root_from(Some(OsStr::new("")), None);
        assert_eq!(got, repository_root());
    }

    #[test]
    fn beside_the_executable_then_bundle_then_repository() {
        let tmp = std::env::temp_dir().join(format!("pooltool_rust_assets_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let exe = tmp.join("Contents").join("MacOS");
        std::fs::create_dir_all(&exe).unwrap();
        assert_eq!(root_from(None, Some(&exe)), repository_root());
        let bundle = tmp.join("Contents").join("Resources").join("assets");
        std::fs::create_dir_all(&bundle).unwrap();
        assert_eq!(
            root_from(None, Some(&exe)),
            exe.join("..").join("Resources").join("assets")
        );
        std::fs::create_dir_all(exe.join("assets")).unwrap();
        assert_eq!(root_from(None, Some(&exe)), exe.join("assets"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn repository_assets_exist() {
        let root = repository_root();
        for sub in ["models", "logo", "fonts", "camera_states"] {
            assert!(
                root.join(sub).is_dir(),
                "{sub} missing in {}",
                root.display()
            );
        }
    }
}
