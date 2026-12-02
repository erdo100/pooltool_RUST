//! Port of `panda3d-simplepbr` 0.13.1, the shader pipeline that
//! `pooltool/ani/animate.py` installs with `simplepbr.init(...)`.
//!
//! It has two parts, as in the original:
//!
//! * [`SimplePbrMaterial`]: the per-pixel lighting shader every object is drawn
//!   with (`simplepbr.vert`/`simplepbr.frag`), ported to WGSL/WESL in
//!   `shaders/pbr.wesl`. Bevy's own `StandardMaterial` is not used.
//! * [`SimplePbrTonemap`]: the scene is rendered into a 16-bit float buffer with
//!   4x MSAA and then tonemapped by a filmic curve (`tonemap.frag`). Bevy's
//!   built-in tonemapping is switched off.

use bevy::asset::embedded_asset;
use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;
use bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin;

pub mod lights;
pub mod material;
pub mod tonemap;

pub use lights::{GpuLight, LightRig, MAX_LIGHTS};
pub use material::SimplePbrMaterial;
pub use tonemap::SimplePbrTonemap;

pub struct SimplePbrPlugin;

impl Plugin for SimplePbrPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/pbr.wesl");
        embedded_asset!(app, "shaders/tonemap.wesl");
        app.add_plugins((
            MaterialPlugin::<SimplePbrMaterial>::default(),
            FullscreenMaterialPlugin::<SimplePbrTonemap>::default(),
        ));
    }
}
