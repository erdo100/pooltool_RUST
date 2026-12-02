//! The tonemapping pass of simplepbr (`tonemap.frag`, run through a
//! `FilterManager` quad in the original).

use bevy::core_pipeline::fullscreen_material::FullscreenMaterial;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

/// `embedded://` path of `shaders/tonemap.wesl`.
pub const TONEMAP_SHADER: &str = "embedded://pooltool_gui/simplepbr/shaders/tonemap.wesl";

/// Put this on the camera that renders the scene (together with `Hdr`,
/// `Tonemapping::None` and `Msaa::Sample4`).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Debug)]
#[extract_app(RenderApp)]
pub struct SimplePbrTonemap {
    /// `2 ** exposure`, with simplepbr's default exposure of 0.
    pub exposure: f32,
}

impl Default for SimplePbrTonemap {
    fn default() -> Self {
        Self { exposure: 1.0 }
    }
}

impl FullscreenMaterial for SimplePbrTonemap {
    fn fragment_shader() -> ShaderRef {
        TONEMAP_SHADER.into()
    }
}
