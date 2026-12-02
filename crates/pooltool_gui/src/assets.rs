//! Where pooltool's runtime assets live (models, fonts, logo).
//!
//! The assets are copied unchanged from the Python package (`pooltool/models`,
//! `pooltool/ani/fonts`, `pooltool/logo`) into `assets/` at the repository root.
//! Bevy loads them through its asset server, so every path here is relative to
//! that folder and uses forward slashes.

use std::path::PathBuf;

/// The folder Bevy's asset server reads from.
///
/// In order: `POOLTOOL_ASSETS`, an `assets` folder next to the executable, and
/// (for `cargo run` from a checkout) the repository's `assets/` folder.
pub fn asset_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("POOLTOOL_ASSETS") {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent().map(|p| p.join("assets")) {
            if dir.is_dir() {
                return dir;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

/// `pooltool.ani.constants.model_dir`, as an asset path.
pub const MODEL_DIR: &str = "models";

/// Asset path of a glTF scene inside the asset folder: `models/room/room.glb#Scene0`.
pub fn scene_path(relative: &str) -> String {
    format!("{MODEL_DIR}/{relative}#Scene0")
}
