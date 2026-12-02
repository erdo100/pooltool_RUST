//! Mipmap generation for glTF textures.
//!
//! panda3d-gltf gives most textures a mipmapped minification filter and Panda3D
//! generates the mip chain when it uploads them. Bevy's glTF loader keeps the
//! sampler settings but does not generate mip levels, so the chain is built
//! here with a 2x2 box filter. Textures stored as sRGB are averaged in linear
//! light.

use bevy::image::{Image, TextureFormatPixelInfo};
use bevy::render::render_resource::TextureFormat;

fn srgb_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(l: f32) -> u8 {
    let c = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Appends the mip levels to `image` (2D, 8 bits per channel, 4 channels).
/// Returns false and leaves the image alone for anything else.
pub fn generate_mipmaps(image: &mut Image) -> bool {
    let format = image.texture_descriptor.format;
    let srgb = match format {
        TextureFormat::Rgba8UnormSrgb => true,
        TextureFormat::Rgba8Unorm => false,
        _ => return false,
    };
    if image.texture_descriptor.mip_level_count > 1
        || image.texture_descriptor.size.depth_or_array_layers != 1
    {
        return false;
    }
    let Some(data) = image.data.as_mut() else {
        return false;
    };
    let (mut w, mut h) = (
        image.texture_descriptor.size.width as usize,
        image.texture_descriptor.size.height as usize,
    );
    if data.len() != w * h * format.pixel_size().unwrap_or(4) {
        return false;
    }
    let lut: Vec<f32> = (0..=255u8).map(srgb_to_linear).collect();
    let mut levels = 1;
    let mut start = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let (x0, x1) = ((2 * x).min(w - 1), (2 * x + 1).min(w - 1));
                let (y0, y1) = ((2 * y).min(h - 1), (2 * y + 1).min(h - 1));
                for c in 0..4 {
                    let at = |xx: usize, yy: usize| data[start + (yy * w + xx) * 4 + c];
                    let px = [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)];
                    next[(y * nw + x) * 4 + c] = if srgb && c < 3 {
                        let l = px.iter().map(|&v| lut[v as usize]).sum::<f32>() / 4.0;
                        linear_to_srgb(l)
                    } else {
                        ((px.iter().map(|&v| v as u32).sum::<u32>() + 2) / 4) as u8
                    };
                }
            }
        }
        start += w * h * 4;
        data.extend_from_slice(&next);
        w = nw;
        h = nh;
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    true
}
