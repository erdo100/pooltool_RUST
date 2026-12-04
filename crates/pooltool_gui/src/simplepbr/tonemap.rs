//! The tonemapping pass of simplepbr (`tonemap.frag`, run through a
//! `FilterManager` quad in the original).

use bevy::core_pipeline::fullscreen_material::FullscreenMaterial;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

use super::update::SimplePbrSettings;
use crate::panda::light::PandaLight;

/// `embedded://` path of `shaders/tonemap.wesl`.
pub const TONEMAP_SHADER: &str = "embedded://pooltool_gui/simplepbr/shaders/tonemap.wesl";

/// Put this on the camera that renders the scene (together with `Hdr`,
/// `Tonemapping::None` and `Msaa::Sample4`).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Debug)]
#[extract_app(RenderApp)]
pub struct SimplePbrTonemap {
    /// `2 ** exposure`, with simplepbr's default exposure of 0.
    pub exposure: f32,
    /// 1: the classic look of `graphics.shader = false` with lights on
    /// (CONTRACT.md D18): the color is clamped to [0, 1] and written without the
    /// filmic curve, so a fully lit texture keeps its own colors. 0: simplepbr's
    /// curve. Kept in step by [`update_tonemap`].
    pub plain: u32,
}

impl Default for SimplePbrTonemap {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            plain: 0,
        }
    }
}

impl FullscreenMaterial for SimplePbrTonemap {
    fn fragment_shader() -> ShaderRef {
        TONEMAP_SHADER.into()
    }
}

/// Sets [`SimplePbrTonemap::plain`] of every camera: on while the shader is off
/// (`graphics.shader = false`) and lights exist (`graphics.lights`), the mode in
/// which the materials draw the classic look of CONTRACT.md D18. Without lights
/// the shader-off picture is Panda's unlit one and keeps the curve.
pub fn update_tonemap(world: &mut World) {
    let shader_off = world
        .get_resource::<SimplePbrSettings>()
        .is_some_and(|s| s.shader_off);
    let lights = world.query::<&PandaLight>().iter(world).next().is_some();
    let plain = u32::from(shader_off && lights);
    let mut tonemaps = world.query::<&mut SimplePbrTonemap>();
    for mut tonemap in tonemaps.iter_mut(world) {
        if tonemap.plain != plain {
            tonemap.plain = plain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(world: &mut World) -> u32 {
        update_tonemap(world);
        let mut q = world.query::<&SimplePbrTonemap>();
        q.single(world).unwrap().plain
    }

    #[test]
    fn the_curve_is_left_out_only_with_the_shader_off_and_lights() {
        let mut world = World::new();
        world.insert_resource(SimplePbrSettings {
            shader_off: true,
            ..default()
        });
        world.spawn(SimplePbrTonemap::default());
        // `graphics.lights = false`: Panda's unlit picture, with the curve.
        assert_eq!(plain(&mut world), 0);
        // Lights on: the classic look.
        let light = world.spawn(PandaLight::point()).id();
        assert_eq!(plain(&mut world), 1);
        // The shader on: simplepbr as it is.
        world.resource_mut::<SimplePbrSettings>().shader_off = false;
        assert_eq!(plain(&mut world), 0);
        world.resource_mut::<SimplePbrSettings>().shader_off = true;
        assert_eq!(plain(&mut world), 1);
        assert!(world.despawn(light));
        assert_eq!(plain(&mut world), 0);
    }
}
