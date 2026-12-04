// Port of panda3d-simplepbr 0.13.1: shaders/simplepbr.frag (the per-pixel
// lighting) and the parts of simplepbr.vert that produce its varyings.
//
// pooltool runs every object through this shader (`simplepbr.init(...)` in
// `pooltool/ani/animate.py`), with these settings: no normal maps, no
// occlusion maps, emission maps on, no fog, shadow maps only with
// `graphics.shadows` (`ENABLE_SHADOWS`; off by default), and an empty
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
const FLAG_SHADOWS: u32 = 4u;
const FLAG_NO_DEPTH_WRITE: u32 = 8u;
const FLAG_LIT: u32 = 16u;

// `shadow.x` of a light.
const SHADOW_MAP: f32 = 1.0;
const SHADOW_DARK: f32 = 2.0;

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
    // x: 0 not shadowed, 1 shadow map, 2 lookup gives 0 (see `light_rig`); y: slot
    // of the shadow map; z: `global_shadow_bias`.
    shadow: vec4<f32>,
    // x, y: near and far plane of the light's lens.
    shadow_lens: vec4<f32>,
    // `p3d_LightSource[i].shadowViewMatrix`: world to (u, v, depth) * w.
    shadow_matrix: mat4x4<f32>,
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
    // x: `p3d_Material.roughness`, y: `p3d_Material.metallic`, z: alpha cutoff,
    // w: `global_shadow_bias`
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
// The shadow maps of the caster spotlights: the distance in front of the light
// as `r + g` (two half floats), see `shadow_pass`.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var shadow_map_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var shadow_map_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var shadow_map_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var shadow_map_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var shadow_map_4: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var shadow_map_5: texture_2d<f32>;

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

// The depth Panda3D's lens writes for a distance `z` in front of the light.
fn shadow_depth(z: f32, near: f32, far: f32) -> f32 {
    return far / (far - near) * (1.0 - near / z);
}

// One texel of a shadow map, as depth. Outside the map the border color is
// white: depth 1.
fn shadow_texel(slot: u32, p: vec2<i32>, near: f32, far: f32) -> f32 {
    var size: vec2<i32>;
    switch slot {
        case 0u: { size = vec2<i32>(textureDimensions(shadow_map_0)); }
        case 1u: { size = vec2<i32>(textureDimensions(shadow_map_1)); }
        case 2u: { size = vec2<i32>(textureDimensions(shadow_map_2)); }
        case 3u: { size = vec2<i32>(textureDimensions(shadow_map_3)); }
        case 4u: { size = vec2<i32>(textureDimensions(shadow_map_4)); }
        default: { size = vec2<i32>(textureDimensions(shadow_map_5)); }
    }
    if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
        return 1.0;
    }
    var texel: vec4<f32>;
    switch slot {
        case 0u: { texel = textureLoad(shadow_map_0, p, 0); }
        case 1u: { texel = textureLoad(shadow_map_1, p, 0); }
        case 2u: { texel = textureLoad(shadow_map_2, p, 0); }
        case 3u: { texel = textureLoad(shadow_map_3, p, 0); }
        case 4u: { texel = textureLoad(shadow_map_4, p, 0); }
        default: { texel = textureLoad(shadow_map_5, p, 0); }
    }
    return shadow_depth(texel.r + texel.g, near, far);
}

fn shadow_size(slot: u32) -> vec2<f32> {
    switch slot {
        case 0u: { return vec2<f32>(textureDimensions(shadow_map_0)); }
        case 1u: { return vec2<f32>(textureDimensions(shadow_map_1)); }
        case 2u: { return vec2<f32>(textureDimensions(shadow_map_2)); }
        case 3u: { return vec2<f32>(textureDimensions(shadow_map_3)); }
        case 4u: { return vec2<f32>(textureDimensions(shadow_map_4)); }
        default: { return vec2<f32>(textureDimensions(shadow_map_5)); }
    }
}

// `shadow_caster_contrib` of simplepbr.frag: the light-space coordinates of the
// fragment, `light_space_coords.z -= global_shadow_bias`, and a lookup in a
// `sampler2DShadow`, which compares the reference depth (clamped to [0, 1]) with
// the four nearest texels (`ref <= texel`) and blends the results bilinearly.
fn shadow_caster_contrib(light: Light, world_position: vec3<f32>) -> f32 {
    let kind = light.shadow.x;
    if kind == SHADOW_DARK {
        return 0.0;
    }
    if kind != SHADOW_MAP {
        return 1.0;
    }
    let slot = u32(light.shadow.y);
    let shadow_pos = light.shadow_matrix * vec4<f32>(world_position, 1.0);
    var coords = shadow_pos.xyz / shadow_pos.w;
    coords.z = clamp(coords.z - light.shadow.z, 0.0, 1.0);
    let near = light.shadow_lens.x;
    let far = light.shadow_lens.y;
    let size = shadow_size(slot);
    let t = coords.xy * size - vec2<f32>(0.5);
    let base = vec2<i32>(floor(t));
    let f = t - floor(t);
    let s00 = select(0.0, 1.0, coords.z <= shadow_texel(slot, base, near, far));
    let s10 = select(0.0, 1.0, coords.z <= shadow_texel(slot, base + vec2<i32>(1, 0), near, far));
    let s01 = select(0.0, 1.0, coords.z <= shadow_texel(slot, base + vec2<i32>(0, 1), near, far));
    let s11 = select(0.0, 1.0, coords.z <= shadow_texel(slot, base + vec2<i32>(1, 1), near, far));
    return mix(mix(s00, s10, f.x), mix(s01, s11, f.x), f.y);
}

// `render.set_shader_off()` (`graphics.shader = false`): Panda3D's own default
// shader of the core profile draws every object with its base color texture
// (sRGB decoded by the hardware) times the vertex color (white: the models have
// none) times the color scale. There is no lighting and the glTF material
// factors are not used. The tonemap pass still follows. In the port this is what
// a node with no light on gets (`graphics.lights = false`); a lit node gets
// `fragment_classic`.
fn fragment_shader_off(in: VertexOutput) -> vec4<f32> {
    let color = material.color_scale
        * textureSample(base_color_texture, base_color_sampler, in.uv);
    if (material.flags & FLAG_ALPHA_MASK) != 0u && color.a < material.params.z {
        discard;
    }
    return color;
}

// Not a port: the classic look of `graphics.shader = false` with lights on
// (CONTRACT.md D18). Panda's default shader draws these nodes unlit, as
// `fragment_shader_off` does, which made the picture pale and flat: no shape on
// the balls, the blob shadows as white discs (their base color factor is not
// used), the filmic curve on top. Here they get fixed-function style lighting,
// per pixel: the base color (glTF factor times texture times color scale) times
// the ambient term plus the diffuse (Lambert, `n.l`, without the 1/pi of the PBR
// path) light of every light, with the attenuation and the spot cone of the PBR
// path, clamped to 1 as fixed-function lighting is; no specular, no shadow maps,
// metallic and roughness ignored. The lights are the ones pooltool sets up for
// this mode (`Environment`: `dlight_str = 1 if (lights and not shader) else 3`).
// The tonemap pass writes the result without the curve (`SimplePbrTonemap::plain`).
fn fragment_classic(in: VertexOutput) -> vec4<f32> {
    let base_color = material.base_color * material.color_scale
        * textureSample(base_color_texture, base_color_sampler, in.uv);
    if (material.flags & FLAG_ALPHA_MASK) != 0u && base_color.a < material.params.z {
        discard;
    }
    let n = normalize(in.world_normal);
    var light_sum = material.ambient.rgb;
    for (var i = 0u; i < material.num_lights; i = i + 1u) {
        let light = material.lights[i];
        let lightcol = light.color.rgb;
        if dot(lightcol, lightcol) < LIGHT_CUTOFF {
            continue;
        }
        let light_pos = light.position.xyz - in.world_position.xyz * light.position.w;
        let l = normalize(light_pos);
        let dist = length(light_pos);
        let att_const = light.attenuation.xyz;
        let attenuation_factor = 1.0 / (att_const.x + att_const.y * dist + att_const.z * dist * dist);
        let spotcos = dot(normalize(light.spot_direction.xyz), -l);
        let spotcutoff = light.attenuation.w;
        var spot = 1.0;
        if spotcutoff > SPOTSMOOTH {
            spot = smoothstep(spotcutoff - SPOTSMOOTH, spotcutoff + SPOTSMOOTH, spotcos);
        }
        let n_dot_l = clamp(dot(n, l), 0.0, 1.0);
        light_sum = light_sum + lightcol * (n_dot_l * spot * attenuation_factor);
    }
    let emission = material.emission.rgb
        * textureSample(emission_texture, emission_sampler, in.uv).rgb;
    let lit = min(light_sum, vec3<f32>(1.0)) * base_color.rgb + emission;
    return vec4<f32>(lit, base_color.a);
}

// `shadow.vert`/`shadow.frag` of simplepbr, as the pass of a shadow camera (see
// `shadows.rs`). Panda writes the depth of its lens; the camera here has an
// infinite reverse-z projection, where the depth of a fragment is `near / z`, so
// the pass writes the distance `z` in front of the light (split over two half
// floats) and the lookup turns it into Panda's depth with the light's near and
// far plane. Models with depth writes off (the balls' blob shadows) do not cast,
// as in Panda, where the node's state applies to the shadow camera as well.
@if(SHADOW_PASS)
fn shadow_pass(in: VertexOutput) -> vec4<f32> {
    if (material.flags & FLAG_NO_DEPTH_WRITE) != 0u {
        discard;
    }
    let base_color = material.base_color * material.color_scale
        * textureSample(base_color_texture, base_color_sampler, in.uv);
    if (material.flags & FLAG_ALPHA_MASK) != 0u && base_color.a < material.params.z {
        discard;
    }
    let near = view.clip_from_view[3][2];
    let z = near / in.position.z;
    let hi = unpack2x16float(pack2x16float(vec2<f32>(z, 0.0))).x;
    return vec4<f32>(hi, z - hi, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
@if(SHADOW_PASS)
    {
        return shadow_pass(in);
    }
    if (material.flags & FLAG_SHADER_OFF) != 0u {
        if (material.flags & FLAG_LIT) != 0u {
            return fragment_classic(in);
        }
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
        // `ENABLE_SHADOWS` (`graphics.shadows`, off by default).
        var shadow_caster = 1.0;
        if (material.flags & FLAG_SHADOWS) != 0u {
            shadow_caster = shadow_caster_contrib(light, in.world_position.xyz);
        }
        let shadow = shadow_spot * shadow_caster * attenuation_factor;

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
