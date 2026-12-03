// Puts the 2D layer on the 3D scene the way Panda3D does: the colors blend as the
// numbers they are (no gamma conversion), in the order they were drawn.
//
// `layer` holds the whole 2D layer, drawn on a transparent black with the numbers
// of the colors as they are: color premultiplied by the coverage `a`, and the
// coverage. `scene` is what the 3D cameras drew (an sRGB texture: it reads linear).
// The result is `layer + (1 - a) * scene` in the encoded numbers.

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var layer: texture_2d<f32>;

struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lower = c * 12.92;
    let higher = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(higher, lower, c < vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lower = c / 12.92;
    let higher = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(higher, lower, c < vec3<f32>(0.04045));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    let below = textureLoad(scene, p, 0);
    let above = textureLoad(layer, p, 0);
    if (above.a <= 0.0) {
        return below;
    }
    let encoded = above.rgb + (1.0 - above.a) * linear_to_srgb(below.rgb);
    let coverage = above.a + (1.0 - above.a) * below.a;
    return vec4<f32>(srgb_to_linear(clamp(encoded, vec3<f32>(0.0), vec3<f32>(1.0))), coverage);
}
