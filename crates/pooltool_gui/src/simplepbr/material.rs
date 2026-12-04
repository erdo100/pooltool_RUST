//! The material of everything pooltool draws: the WGSL port of simplepbr's
//! `simplepbr.frag` (see `shaders/pbr.wesl`) and the data it reads.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MeshPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Face, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::lights::{GpuLight, LightRig, MAX_LIGHTS};

/// `embedded://` path of `shaders/pbr.wesl`, registered by [`super::SimplePbrPlugin`].
pub const PBR_SHADER: &str = "embedded://pooltool_gui/simplepbr/shaders/pbr.wesl";

const FLAG_ALPHA_MASK: u32 = 1;
const FLAG_SHADER_OFF: u32 = 2;
const FLAG_SHADOWS: u32 = 4;
const FLAG_NO_DEPTH_WRITE: u32 = 8;
/// A light is on for the node ([`LightRig::lit`]): with [`FLAG_SHADER_OFF`] the
/// shader draws the classic lighting of CONTRACT.md D18.
const FLAG_LIT: u32 = 16;

/// What panda3d-gltf puts into Panda3D's `Material`, `TextureAttrib` and
/// `ColorScaleAttrib` for one glTF material, plus the lights of the node it
/// hangs under.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[uniform(0, SimplePbrUniform)]
#[bind_group_data(SimplePbrKey)]
pub struct SimplePbrMaterial {
    /// `p3d_Material.baseColor` (glTF `baseColorFactor`), linear.
    pub base_color: LinearRgba,
    /// `p3d_Material.emission` (glTF `emissiveFactor`), linear.
    pub emission: LinearRgba,
    /// `p3d_Material.roughness` (glTF `roughnessFactor`).
    pub roughness: f32,
    /// `p3d_Material.metallic` (glTF `metallicFactor`).
    pub metallic: f32,
    /// `p3d_ColorScale`: `setColorScale` / `setAlphaScale` of the node.
    pub color_scale: LinearRgba,
    /// OPAQUE, MASK or BLEND of the glTF material.
    pub alpha_mode: AlphaMode,
    /// Which faces are culled: `Some(Face::Back)` normally, `None` for glTF
    /// `doubleSided` materials, and `Some(Face::Front)` for meshes below a node with
    /// a negative scale (Bevy's glTF loader sets this, as Panda3D's culling does
    /// for mirrored geometry).
    pub cull_mode: Option<Face>,
    /// The lights `setLight` switched on for the node, and the ambient term.
    pub rig: LightRig,
    /// `render.set_shader_off()` (`graphics.shader = false`): Panda draws with
    /// its fixed-function replacement, which has no lighting and no material
    /// factors. The color is the base color texture times the color scale. Where
    /// a light is on ([`LightRig::lit`]), the port lights it instead (the classic
    /// look, CONTRACT.md D18).
    pub shader_off: bool,
    /// `setDepthWrite(False)` turns this off.
    pub depth_write: bool,
    /// `setDepthTest(False)` turns this off.
    pub depth_test: bool,
    #[texture(1)]
    #[sampler(2)]
    pub base_color_texture: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub metal_roughness_texture: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub emission_texture: Option<Handle<Image>>,
    /// `enable_shadows`: the shadow maps below are bound and looked up.
    pub shadows: bool,
    /// `global_shadow_bias`.
    pub shadow_bias: f32,
    /// The shadow maps of the caster spotlights, by slot (`Rgba16Float`, depth
    /// as `r + g`, see [`super::shadows`]). Read with `textureLoad`.
    #[texture(7, filterable = false)]
    pub shadow_map_0: Option<Handle<Image>>,
    #[texture(8, filterable = false)]
    pub shadow_map_1: Option<Handle<Image>>,
    #[texture(9, filterable = false)]
    pub shadow_map_2: Option<Handle<Image>>,
    #[texture(10, filterable = false)]
    pub shadow_map_3: Option<Handle<Image>>,
    #[texture(11, filterable = false)]
    pub shadow_map_4: Option<Handle<Image>>,
    #[texture(12, filterable = false)]
    pub shadow_map_5: Option<Handle<Image>>,
}

impl Default for SimplePbrMaterial {
    fn default() -> Self {
        Self {
            base_color: LinearRgba::WHITE,
            emission: LinearRgba::BLACK,
            roughness: 1.0,
            metallic: 1.0,
            color_scale: LinearRgba::WHITE,
            alpha_mode: AlphaMode::Opaque,
            cull_mode: Some(Face::Back),
            rig: LightRig::default(),
            shader_off: false,
            depth_write: true,
            depth_test: true,
            base_color_texture: None,
            metal_roughness_texture: None,
            emission_texture: None,
            shadows: false,
            shadow_bias: 0.0,
            shadow_map_0: None,
            shadow_map_1: None,
            shadow_map_2: None,
            shadow_map_3: None,
            shadow_map_4: None,
            shadow_map_5: None,
        }
    }
}

/// The uniform block of `pbr.wesl`.
#[derive(Clone, Copy, ShaderType)]
pub struct SimplePbrUniform {
    base_color: Vec4,
    emission: Vec4,
    ambient: Vec4,
    color_scale: Vec4,
    params: Vec4,
    flags: u32,
    num_lights: u32,
    lights: [GpuLight; MAX_LIGHTS],
}

impl From<&SimplePbrMaterial> for SimplePbrUniform {
    fn from(m: &SimplePbrMaterial) -> Self {
        let (mut flags, cutoff) = match m.alpha_mode {
            AlphaMode::Mask(cutoff) => (FLAG_ALPHA_MASK, cutoff),
            _ => (0, 0.0),
        };
        if m.shader_off {
            flags |= FLAG_SHADER_OFF;
        }
        if m.shadows {
            flags |= FLAG_SHADOWS;
        }
        if !m.depth_write {
            flags |= FLAG_NO_DEPTH_WRITE;
        }
        if m.rig.lit {
            flags |= FLAG_LIT;
        }
        Self {
            base_color: m.base_color.to_vec4(),
            emission: m.emission.to_vec4(),
            ambient: m.rig.ambient.extend(1.0),
            color_scale: m.color_scale.to_vec4(),
            params: Vec4::new(m.roughness, m.metallic, cutoff, m.shadow_bias),
            flags,
            num_lights: m.rig.len() as u32,
            lights: m.rig.gpu_array(),
        }
    }
}

/// What changes the pipeline (not just the data) of a [`SimplePbrMaterial`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimplePbrKey {
    cull_mode: Option<Face>,
    depth_write: bool,
    depth_test: bool,
}

impl From<&SimplePbrMaterial> for SimplePbrKey {
    fn from(m: &SimplePbrMaterial) -> Self {
        Self {
            cull_mode: m.cull_mode,
            depth_write: m.depth_write,
            depth_test: m.depth_test,
        }
    }
}

impl Material for SimplePbrMaterial {
    fn fragment_shader() -> ShaderRef {
        PBR_SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = key.bind_group_data.cull_mode;
        // The shadow cameras (see `super::shadows`) ask for the temporal shadow
        // filtering method, which nothing else here reads: their pass writes the
        // light's depth instead of a color.
        let method = key
            .mesh_key
            .intersection(MeshPipelineKey::SHADOW_FILTER_METHOD_RESERVED_BITS);
        if method == MeshPipelineKey::SHADOW_FILTER_METHOD_HARDWARE_2X2
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader_defs.push("SHADOW_PASS".into());
        }
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            // Panda3D writes depth for blended geometry too (the transparent
            // bin only changes the draw order); Bevy would not.
            depth.depth_write_enabled = Some(key.bind_group_data.depth_write);
            if !key.bind_group_data.depth_test {
                depth.depth_compare = Some(CompareFunction::Always);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lit_flag_follows_the_rig() {
        let mut m = SimplePbrMaterial {
            shader_off: true,
            ..default()
        };
        let flags = SimplePbrUniform::from(&m).flags;
        assert_eq!(flags & FLAG_LIT, 0);
        assert_ne!(flags & FLAG_SHADER_OFF, 0);
        m.rig.lit = true;
        let flags = SimplePbrUniform::from(&m).flags;
        assert_ne!(flags & FLAG_LIT, 0);
        assert_ne!(flags & FLAG_SHADER_OFF, 0);
    }
}
