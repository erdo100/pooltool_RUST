//! The light data that simplepbr's shader reads (`p3d_LightSource[]` and
//! `p3d_LightModel.ambient`), in the layout the WGSL port expects.

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;

/// Most lights one material can see: `settings.graphics.max_lights`.
pub const MAX_LIGHTS: usize = 13;

/// One entry of `p3d_LightSource[]`, in world space.
#[derive(Debug, Clone, Copy, Default, PartialEq, ShaderType)]
pub struct GpuLight {
    /// xyz: position, or the direction towards the light for directional
    /// lights; w: 1 for positional lights, 0 for directional ones.
    pub position: Vec4,
    /// Diffuse color times strength.
    pub color: Vec4,
    /// xyz: constant, linear, quadratic attenuation; w: cosine of the spot
    /// cutoff, -1 for lights that are not spotlights.
    pub attenuation: Vec4,
    /// xyz: direction the spotlight points along.
    pub spot_direction: Vec4,
}

impl GpuLight {
    /// A `PointLight` of Panda3D: `position` in world space.
    pub fn point(position: Vec3, color: Vec3, attenuation: Vec3) -> Self {
        Self {
            position: position.extend(1.0),
            color: color.extend(1.0),
            attenuation: attenuation.extend(-1.0),
            spot_direction: Vec4::new(0.0, 0.0, -1.0, 0.0),
        }
    }

    /// A `Spotlight` of Panda3D. `cos_cutoff` is the cosine of half the lens'
    /// field of view.
    pub fn spot(
        position: Vec3,
        direction: Vec3,
        color: Vec3,
        attenuation: Vec3,
        cos_cutoff: f32,
    ) -> Self {
        Self {
            position: position.extend(1.0),
            color: color.extend(1.0),
            attenuation: attenuation.extend(cos_cutoff),
            spot_direction: direction.extend(0.0),
        }
    }

    /// A `DirectionalLight` of Panda3D: `direction` is where the light travels.
    pub fn directional(direction: Vec3, color: Vec3) -> Self {
        Self {
            position: (-direction).extend(0.0),
            color: color.extend(1.0),
            attenuation: Vec4::new(1.0, 0.0, 0.0, -1.0),
            spot_direction: Vec4::new(0.0, 0.0, -1.0, 0.0),
        }
    }
}

/// Everything that lights one node of the scene graph: the lights that were
/// switched on for it with `setLight` (here or on an ancestor) and the ambient
/// term.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LightRig {
    /// `p3d_LightModel.ambient`: the sum of the ambient lights' colors.
    pub ambient: Vec3,
    pub lights: Vec<GpuLight>,
}

impl LightRig {
    /// The lights as the fixed-size array the shader declares.
    pub fn gpu_array(&self) -> [GpuLight; MAX_LIGHTS] {
        let mut out = [GpuLight::default(); MAX_LIGHTS];
        for (slot, light) in out.iter_mut().zip(&self.lights) {
            *slot = *light;
        }
        out
    }

    pub fn len(&self) -> usize {
        self.lights.len().min(MAX_LIGHTS)
    }

    pub fn is_empty(&self) -> bool {
        self.lights.is_empty()
    }
}
