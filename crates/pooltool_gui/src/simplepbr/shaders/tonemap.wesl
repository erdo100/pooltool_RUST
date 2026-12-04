// Port of panda3d-simplepbr 0.13.1: shaders/tonemap.frag (without the optional
// SDR lookup table, which pooltool does not use).
//
// Panda3D writes the result of this curve straight into a framebuffer that does
// not do sRGB conversion, so the curve's output (which already includes an
// approximate gamma) is what ends up in the image. Bevy's output target is an
// sRGB surface that encodes on write. To make both store the same bytes, the
// curve's output is decoded to linear here and encoded again by the hardware.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;

struct Tonemap {
    // `2 ** exposure`, with simplepbr's default exposure of 0.
    exposure: f32,
    // 1: the classic look of `graphics.shader = false` with lights on (not a port,
    // CONTRACT.md D18): no curve, the color is clamped to [0, 1] and written as it
    // is, so a fully lit texture keeps its own colors.
    plain: u32,
}
@group(0) @binding(2) var<uniform> settings: Tonemap;

// The exact inverse of the sRGB transfer function the GPU applies on write.
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    // One texel per pixel: no filtering, as in the FilterManager quad.
    let tex_color = textureLoad(screen_texture, vec2<i32>(in.position.xy), 0);
    var color = tex_color.rgb;

    color = color * settings.exposure;
    if settings.plain != 0u {
        return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), tex_color.a);
    }
    color = max(vec3<f32>(0.0), color - vec3<f32>(0.004));
    color = (color * (vec3<f32>(6.2) * color + vec3<f32>(0.5)))
        / (color * (vec3<f32>(6.2) * color + vec3<f32>(1.7)) + vec3<f32>(0.06));

    return vec4<f32>(srgb_to_linear(color), tex_color.a);
}
