//! Where pooltool's runtime assets live (models, fonts, logo).
//!
//! The assets are copied unchanged from the Python package (`pooltool/models`,
//! `pooltool/ani/fonts`, `pooltool/logo`) into `assets/` at the repository root.
//! Bevy loads them through its asset server, so every path here is relative to
//! that folder and uses forward slashes.

use std::path::PathBuf;

/// The folder Bevy's asset server reads from.
///
/// The asset root of the core crate (`pooltool::assets::root`): `POOLTOOL_RUST_ASSETS`,
/// an `assets` folder next to the executable, or the repository's `assets/` folder.
pub fn asset_dir() -> PathBuf {
    pooltool::assets::root()
}

/// `pooltool.ani.constants.model_dir`, as an asset path.
pub const MODEL_DIR: &str = "models";

/// Asset path of a glTF scene inside the asset folder: `models/room/room.glb#Scene0`.
pub fn scene_path(relative: &str) -> String {
    format!("{MODEL_DIR}/{relative}#Scene0")
}
