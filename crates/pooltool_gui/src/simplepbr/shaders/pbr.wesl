// Port of panda3d-simplepbr 0.13.1: shaders/simplepbr.frag (the per-pixel
// lighting) and the parts of simplepbr.vert that produce its varyings.
//
// pooltool runs every object through this shader (`simplepbr.init(...)` in
// `pooltool/ani/animate.py`), with these settings: no normal maps, no
// occlusion maps, emission maps on, no fog, no shadow maps, and an empty
// environment map (so the image based lighting terms are exactly zero and are
// not ported). Everything else is the same formula in the same order.
//
// The original works in view space; the maths below works in world space, which
// gives the same values because every term is a dot product, a distance or a
// reflection of vectors that all share one frame.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;

const MAX_LIGHTS: u32 = 13u;
const PI: f32 = 3.141592653589793;
const SPOTSMOOTH: f32 = 0.001;
const LIGHT_CUTOFF: f32 = 0.001;
// The F0 of dielectrics.
const F0: vec3<f32> = vec3<f32>(0.04);

// Flag bits of `SimplePbrMaterial::flags`.
const FLAG_ALPHA_MASK: u32 = 1u;
const FLAG_SHADER_OFF: u32 = 2u;

struct Light {
    // xyz: position (point and spot lights) or direction towards the light
    // (directional lights); w: 1 for positional lights, 0 for directional ones.
    position: vec4<f32>,
    // Diffuse color, already multiplied by the light's strength.
    color: vec4<f32>,
    // xyz: constant, linear and quadratic attenuation; w: cosine of the spot cutoff
    // (-1 for lights that are not spotlights).
    attenuation: vec4<f32>,
    // xyz: direction the spotlight points along.
    spot_direction: vec4<f32>,
}

struct Material {
    // `p3d_Material.baseColor`
    base_color: vec4<f32>,
    // `p3d_Material.emission`
    emission: vec4<f32>,
    // `p3d_LightModel.ambient`
    ambient: vec4<f32>,
    // `p3d_ColorScale`
    color_scale: vec4<f32>,
    // x: `p3d_Material.roughness`, y: `p3d_Material.metallic`, z: alpha cutoff
    params: vec4<f32>,
    flags: u32,
    num_lights: u32,
    lights: array<Light, 13>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: Material;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var base_color_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var base_color_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var metal_roughness_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var metal_roughness_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var emission_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var emission_sampler: sampler;

struct FunctionParameters {
    n_dot_l: f32,
    n_dot_v: f32,
    n_dot_h: f32,
    l_dot_h: f32,
    v_dot_h: f32,
    roughness: f32,
    metallic: f32,
    reflection0: vec3<f32>,
    diffuse_color: vec3<f32>,
    specular_color: vec3<f32>,
}

// Schlick's Fresnel approximation with Spherical Gaussian approximation to
// replace the power.
fn specular_reflection(p: FunctionParameters) -> vec3<f32> {
    let f0 = p.reflection0;
    let v_dot_h = p.v_dot_h;
    return f0 + (vec3<f32>(1.0) - f0) * pow(2.0, (-5.55473 * v_dot_h - 6.98316) * v_dot_h);
}

// Smith GGX (the non-approximated variant, SMITH_SQRT_APPROX is not defined by
// simplepbr's pipeline).
fn visibility_occlusion(p: FunctionParameters) -> f32 {
    let r = p.roughness;
    let n_dot_l = p.n_dot_l;
    let n_dot_v = p.n_dot_v;
    let r2 = r * r;
    let ggxv = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - r2) + r2);
    let ggxl = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - r2) + r2);
    let ggx = ggxv + ggxl;
    if ggx > 0.0 {
        return 0.5 / ggx;
    }
    return 0.0;
}

// GGX/Trowbridge-Reitz
fn microfacet_distribution(p: FunctionParameters) -> f32 {
    let roughness2 = p.roughness * p.roughness;
    let f = (p.n_dot_h * p.n_dot_h) * (roughness2 - 1.0) + 1.0;
    return roughness2 / (PI * f * f);
}

// Lambert
fn diffuse_function() -> f32 {
    return 1.0 / PI;
}

// `render.set_shader_off()` (`graphics.shader = false`): Panda3D's own default
// shader of the core profile draws every object with its base color texture
// (sRGB decoded by the hardware) times the vertex color (white: the models have
// none) times the color scale. There is no lighting and the glTF material
// factors are not used. The tonemap pass still follows.
fn fragment_shader_off(in: VertexOutput) -> vec4<f32> {
    let color = material.color_scale
        * textureSample(base_color_texture, base_color_sampler, in.uv);
    if (material.flags & FLAG_ALPHA_MASK) != 0u && color.a < material.params.z {
        discard;
    }
    return color;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (material.flags & FLAG_SHADER_OFF) != 0u {
        return fragment_shader_off(in);
    }
    let metal_rough = textureSample(metal_roughness_texture, metal_roughness_sampler, in.uv);
    let metallic = clamp(material.params.y * metal_rough.b, 0.0, 1.0);
    let perceptual_roughness = clamp(material.params.x * metal_rough.g, 0.0, 1.0);
    let alpha_roughness = perceptual_roughness * perceptual_roughness;
    let base_color = material.base_color * material.color_scale
        * textureSample(base_color_texture, base_color_sampler, in.uv);

    if (material.flags & FLAG_ALPHA_MASK) != 0u && base_color.a < material.params.z {
        discard;
    }

    let diffuse_color = (base_color.rgb * (vec3<f32>(1.0) - F0)) * (1.0 - metallic);
    let spec_color = mix(F0, base_color.rgb, metallic);

    // No normal maps: the shading normal is the interpolated vertex normal.
    let n = normalize(in.world_normal);
    let v = normalize(view.world_position - in.world_position.xyz);

    let emission = material.emission.rgb
        * textureSample(emission_texture, emission_sampler, in.uv).rgb;

    var color = vec4<f32>(vec3<f32>(0.0), base_color.a);

    let n_dot_v = clamp(abs(dot(n, v)), 0.0, 1.0);

    for (var i = 0u; i < material.num_lights; i = i + 1u) {
        let light = material.lights[i];
        let lightcol = light.color.rgb;

        if dot(lightcol, lightcol) < LIGHT_CUTOFF {
            continue;
        }

        let light_pos = light.position.xyz - in.world_position.xyz * light.position.w;
        let l = normalize(light_pos);
        let h = normalize(l + v);
        let dist = length(light_pos);
        let att_const = light.attenuation.xyz;
        let attenuation_factor = 1.0 / (att_const.x + att_const.y * dist + att_const.z * dist * dist);
        let spotcos = dot(normalize(light.spot_direction.xyz), -l);
        let spotcutoff = light.attenuation.w;
        var shadow_spot = 1.0;
        if spotcutoff > SPOTSMOOTH {
            shadow_spot = smoothstep(spotcutoff - SPOTSMOOTH, spotcutoff + SPOTSMOOTH, spotcos);
        }
        // No shadow maps (pooltool's default `shadows = False`).
        let shadow = shadow_spot * attenuation_factor;

        var func_params: FunctionParameters;
        func_params.n_dot_l = clamp(dot(n, l), 0.0, 1.0);
        func_params.n_dot_v = n_dot_v;
        func_params.n_dot_h = clamp(dot(n, h), 0.0, 1.0);
        func_params.l_dot_h = clamp(dot(l, h), 0.0, 1.0);
        func_params.v_dot_h = clamp(dot(v, h), 0.0, 1.0);
        func_params.roughness = alpha_roughness;
        func_params.metallic = metallic;
        func_params.reflection0 = spec_color;
        func_params.diffuse_color = diffuse_color;
        func_params.specular_color = spec_color;

        let f = specular_reflection(func_params);
        let vis = visibility_occlusion(func_params);
        let d = microfacet_distribution(func_params);

        let diffuse_contrib = diffuse_color * diffuse_function();
        let spec_contrib = vec3<f32>(f * vis * d);
        color = vec4<f32>(
            color.rgb + func_params.n_dot_l * lightcol * (diffuse_contrib + spec_contrib) * shadow,
            color.a,
        );
    }

    // Indirect diffuse (ambient light). The image based lighting terms of
    // simplepbr are zero for the empty environment map.
    color = vec4<f32>(color.rgb + (diffuse_color + spec_color) * material.ambient.rgb, color.a);

    // Emission
    color = vec4<f32>(color.rgb + emission, color.a);

    return color;
}
