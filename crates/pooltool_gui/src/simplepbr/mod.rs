//! Port of `panda3d-simplepbr` 0.13.1, the shader pipeline that
//! `pooltool/ani/animate.py` installs with `simplepbr.init(...)`.
//!
//! It has four parts (the first and the last are those of the original):
//!
//! * [`SimplePbrMaterial`]: the per-pixel lighting shader every object is drawn
//!   with (`simplepbr.vert`/`simplepbr.frag`), ported to WGSL/WESL in
//!   `shaders/pbr.wesl`. Bevy's own `StandardMaterial` is not used.
//! * [`update_materials`]: chooses the material of every mesh from its glTF
//!   material and the render attributes of its node and ancestors (the
//!   composition Panda does for the shader), see [`update`].
//! * [`shadows`]: the shadow maps of the six spotlights (`enable_shadows`), off
//!   by default as in pooltool.
//! * [`SimplePbrTonemap`]: the scene is rendered into a 16-bit float buffer with
//!   4x MSAA and then tonemapped by a filmic curve (`tonemap.frag`). Bevy's
//!   built-in tonemapping is switched off. With the shader off and lights on the
//!   port draws its own classic look and leaves the curve out ([`update_tonemap`],
//!   CONTRACT.md D18).

use bevy::asset::embedded_asset;
use bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin;
use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;

use crate::panda::loader::LoaderPlugin;

pub mod lights;
pub mod material;
pub mod shadows;
pub mod tonemap;
pub mod update;

pub use lights::{GpuLight, LightRig, MAX_LIGHTS};
pub use material::SimplePbrMaterial;
pub use shadows::{
    MAX_SHADOW_MAPS, ShadowCamera, ShadowDrawOrder, ShadowMap, ShadowMaps, ShadowSettings,
    track_draw_order, update_shadow_cameras,
};
pub use tonemap::{SimplePbrTonemap, update_tonemap};
pub use update::{MaterialCache, NodeState, SimplePbrSettings, node_state, update_materials};

pub struct SimplePbrPlugin;

impl Plugin for SimplePbrPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/pbr.wesl");
        embedded_asset!(app, "shaders/tonemap.wesl");
        if !app.is_plugin_added::<LoaderPlugin>() {
            app.add_plugins(LoaderPlugin);
        }
        app.add_plugins((
            MaterialPlugin::<SimplePbrMaterial>::default(),
            FullscreenMaterialPlugin::<SimplePbrTonemap>::default(),
        ))
        .init_resource::<SimplePbrSettings>()
        .init_resource::<MaterialCache>()
        .init_resource::<ShadowSettings>()
        .init_resource::<ShadowMaps>()
        .init_resource::<ShadowDrawOrder>()
        .add_systems(
            PostUpdate,
            (
                (update_shadow_cameras, track_draw_order, update_materials).chain(),
                update_tonemap,
            ),
        );
    }
}
