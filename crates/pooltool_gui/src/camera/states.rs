//! Port of pooltool/ani/camera/states/__init__.py
//!
//! `camera_states`: the stored camera states of `assets/camera_states/*.json`,
//! keyed by file stem. Python builds the dict at import in glob order; the port
//! sorts by name (deviation D7, CONTRACT.md).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use pooltool::error::Result;

use super::_camera::CameraState;

/// Reads every `*.json` of `dir` as a [`CameraState`], keyed by file stem.
pub fn load_camera_states(dir: impl AsRef<Path>) -> Result<BTreeMap<String, CameraState>> {
    let mut states = BTreeMap::new();
    let entries = std::fs::read_dir(dir.as_ref()).map_err(|e| {
        pooltool::error::Error::Io(format!("{}: {e}", dir.as_ref().display()))
    })?;
    for entry in entries {
        let path = entry
            .map_err(|e| pooltool::error::Error::Io(e.to_string()))?
            .path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        states.insert(stem.to_string(), CameraState::from_json(&path)?);
    }
    Ok(states)
}

/// `camera_states`, loaded once from `pooltool::assets::camera_states_dir()`
/// (Python loads at import and fails the import when a file is broken; here
/// the first call panics instead, because a missing asset folder is a broken
/// installation).
pub fn camera_states() -> &'static BTreeMap<String, CameraState> {
    static STATES: OnceLock<BTreeMap<String, CameraState>> = OnceLock::new();
    STATES.get_or_init(|| {
        load_camera_states(pooltool::assets::camera_states_dir())
            .unwrap_or_else(|e| panic!("camera states cannot be loaded: {e}"))
    })
}
