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
    /// x: how the light is shadowed ([`SHADOW_NONE`], [`SHADOW_MAP`] or [`SHADOW_DARK`]); y: the slot of its shadow map; z: the bias subtracted
    /// from the reference depth (`global_shadow_bias`).
    pub shadow: Vec4,
    /// x, y: near and far plane of the light's lens (`shadow_depth`).
    pub shadow_lens: Vec4,
    /// `p3d_LightSource[i].shadowViewMatrix`: Bevy world to the light's shadow
    /// texture: `xyz / w` is `(u, v, depth)` of the shadow map (`v` down, as
    /// Bevy's images are), see [`shadow_matrix`].
    pub shadow_matrix: Mat4,
}

/// `shadow.x`: the light is not shadowed: the `shadow` term is 1.
pub const SHADOW_NONE: f32 = 0.0;
/// `shadow.x`: the light is a shadow caster; its map is looked up.
pub const SHADOW_MAP: f32 = 1.0;
/// `shadow.x`: the light is not a caster and what Panda3D does for its missing
/// shadow map gives 0, see [`crate::panda::light::light_rig`].
pub const SHADOW_DARK: f32 = 2.0;

/// The depth Panda3D's lens writes into a shadow map for a point at distance
/// `z` in front of the light: `f / (f - n) * (1 - n / z)` (`z_ndc * 0.5 + 0.5`
/// of the OpenGL projection).
pub fn shadow_depth(z: f32, near: f32, far: f32) -> f32 {
    far / (far - near) * (1.0 - near / z)
}

/// `shadowViewMatrix` of a spotlight in Bevy's world frame: `position` and the
/// `right`, `up`, `forward` axes of the light node (Panda: `x`, `z`, `y`), the
/// tangents of half the lens' field of view (horizontal, vertical) and its near
/// and far plane. For a point with `w > 0` in front of the light, `xyz / w` is
/// `(u, v, depth)` with `u, v` in `[0, 1]` inside the frustum and `depth` as
/// [`shadow_depth`]; behind the light the same formulas give what the GPU makes
/// of Panda's matrix (nothing is special-cased).
pub fn shadow_matrix(
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    tan_half_fov: Vec2,
    near: f32,
    far: f32,
) -> Mat4 {
    let a = far / (far - near);
    let b = -far * near / (far - near);
    // Rows of the matrix: clip.x = 0.5 x_l / tan_h + 0.5 z_l, clip.y = -0.5 y_l / tan_v
    // + 0.5 z_l, clip.z = a z_l + b, clip.w = z_l, with x_l, y_l, z_l the
    // coordinates in the light's frame.
    let row_x = right * (0.5 / tan_half_fov.x) + forward * 0.5;
    let row_y = up * (-0.5 / tan_half_fov.y) + forward * 0.5;
    let row_z = forward * a;
    let row_w = forward;
    let row = |r: Vec3, c: f32| Vec4::new(r.x, r.y, r.z, c - r.dot(position));
    let rows = [
        row(row_x, 0.0),
        row(row_y, 0.0),
        row(row_z, b),
        row(row_w, 0.0),
    ];
    Mat4::from_cols(
        Vec4::new(rows[0].x, rows[1].x, rows[2].x, rows[3].x),
        Vec4::new(rows[0].y, rows[1].y, rows[2].y, rows[3].y),
        Vec4::new(rows[0].z, rows[1].z, rows[2].z, rows[3].z),
        Vec4::new(rows[0].w, rows[1].w, rows[2].w, rows[3].w),
    )
}

impl GpuLight {
    /// A `PointLight` of Panda3D: `position` in world space.
    pub fn point(position: Vec3, color: Vec3, attenuation: Vec3) -> Self {
        Self {
            position: position.extend(1.0),
            color: color.extend(1.0),
            attenuation: attenuation.extend(-1.0),
            spot_direction: Vec4::new(0.0, 0.0, -1.0, 0.0),
            shadow: Vec4::ZERO,
            shadow_lens: Vec4::ZERO,
            shadow_matrix: Mat4::IDENTITY,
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
            shadow: Vec4::ZERO,
            shadow_lens: Vec4::ZERO,
            shadow_matrix: Mat4::IDENTITY,
        }
    }

    /// A `DirectionalLight` of Panda3D: `direction` is where the light travels.
    pub fn directional(direction: Vec3, color: Vec3) -> Self {
        Self {
            position: (-direction).extend(0.0),
            color: color.extend(1.0),
            attenuation: Vec4::new(1.0, 0.0, 0.0, -1.0),
            spot_direction: Vec4::new(0.0, 0.0, -1.0, 0.0),
            shadow: Vec4::ZERO,
            shadow_lens: Vec4::ZERO,
            shadow_matrix: Mat4::IDENTITY,
        }
    }
}

/// Everything that lights one node of the scene graph: the lights that were
/// switched on for it with `setLight` (here or on an ancestor) and the ambient
/// term.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LightRig {
    /// `p3d_LightModel.ambient`: the sum of the ambient lights' colors, or white
    /// when no light at all is on (`crate::panda::light::light_model_ambient`).
    pub ambient: Vec3,
    pub lights: Vec<GpuLight>,
    /// At least one light (ambient lights included) is on for the node. With
    /// `graphics.shader = false` such a node is drawn with the classic lighting
    /// of CONTRACT.md D18 instead of unlit.
    pub lit: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn project(m: Mat4, p: Vec3) -> Vec3 {
        let c = m * p.extend(1.0);
        c.truncate() / c.w
    }

    #[test]
    fn shadow_matrix_maps_the_lens_axis_to_the_middle_and_the_depth_of_panda() {
        // A light at the origin looking along -z (right +x, up +y), 60 degree lens
        // (tan 30), near 0.01, far 1.
        let tan = Vec2::splat(30f32.to_radians().tan());
        let m = shadow_matrix(Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::NEG_Z, tan, 0.01, 1.0);
        for z in [0.02, 0.5, 0.9, 1.0, 1.5] {
            let p = project(m, Vec3::new(0.0, 0.0, -z));
            assert!((p.x - 0.5).abs() < 1e-6 && (p.y - 0.5).abs() < 1e-6);
            assert!((p.z - shadow_depth(z, 0.01, 1.0)).abs() < 1e-5, "{z}: {p}");
        }
        // The frustum edge: z = 1 at tan 30 to the right is u = 1; up is v = 0
        // (Bevy's images have v down).
        let right = project(m, Vec3::new(tan.x, 0.0, -1.0));
        assert!((right.x - 1.0).abs() < 1e-6);
        let up = project(m, Vec3::new(0.0, tan.y, -1.0));
        assert!(up.y.abs() < 1e-6);
        // Near and far plane are depth 0 and 1.
        assert!(shadow_depth(0.01, 0.01, 1.0).abs() < 1e-7);
        assert!((shadow_depth(1.0, 0.01, 1.0) - 1.0).abs() < 1e-7);
    }

    #[test]
    fn shadow_matrix_follows_the_position_and_the_axes() {
        let tan = Vec2::new(0.5, 0.25);
        let pos = Vec3::new(1.0, 2.0, 3.0);
        let m = shadow_matrix(pos, Vec3::Z, Vec3::Y, Vec3::X, tan, 0.1, 10.0);
        // 4 in front of the light along +x, 1 to the right (+z), 0.5 up (+y).
        let p = project(m, pos + Vec3::new(4.0, 0.5, 1.0));
        assert!((p.x - (0.5 + 0.5 * 1.0 / (4.0 * 0.5))).abs() < 1e-6);
        assert!((p.y - (0.5 - 0.5 * 0.5 / (4.0 * 0.25))).abs() < 1e-6);
        assert!((p.z - shadow_depth(4.0, 0.1, 10.0)).abs() < 1e-5);
    }
}
