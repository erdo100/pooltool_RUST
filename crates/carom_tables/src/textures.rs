//! Baked textures of the carom tables.
//!
//! pooltool's wood and fabric textures (ambientCG Wood048 and Fabric059, CC0) are the sources.
//! The sibling project pooltool_unreal mixed colors with them in material graphs at run time;
//! glTF has no such graph, so the same mixing is baked into one tileable base color texture
//! per wood look and one neutral (colorless) texture for the cloth:
//!
//! * wood: `mask = saturate((luminance - pivot) * contrast)` of the wood texture picks between
//!   the base and the grain color (a negative contrast picks the dark grain lines, which is
//!   the filled grain of a cerused finish), times a broad tone variation taken from a blurred
//!   copy of the same texture, so that whole boards differ a little in tone. The texture is
//!   sampled `texture_scale` times per metre: the writer multiplies the UVs (in metres) by it.
//! * cloth: the product of a coarse variation (the fabric at 6 repeats per metre) and a fine
//!   weave (8 repeats of the fabric inside each coarse tile, so 48 per metre). The texture is
//!   neutral grey; the cloth color is the material's base color factor, so the GUI can change
//!   the cloth by changing that factor.

use image::{ImageEncoder, RgbImage, codecs::jpeg::JpegEncoder};

use crate::style::{Rgb, SurfaceLook};

const WOOD_JPEG: &[u8] = include_bytes!("../textures/Wood048_1K_Color.jpg");
const FABRIC_JPEG: &[u8] = include_bytes!("../textures/Fabric059_1K_Color.jpg");

/// Side of a baked tile in pixels.
pub const TILE: u32 = 1024;
/// Texture repeats per metre of the baked cloth tile.
pub const CLOTH_TILE_SCALE: f32 = 6.0;
/// Factor the cloth texture is divided by, and the cloth color factor multiplied by, so
/// that the texture stays below 1.
pub const CLOTH_HEADROOM: f32 = 1.3;
/// JPEG quality of the baked textures.
pub const JPEG_QUALITY: u8 = 90;

const LUMINANCE: [f32; 3] = [0.2126, 0.7152, 0.0722];

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// A square single-channel float image that wraps around at its edges.
struct Tile {
    size: usize,
    data: Vec<f32>,
}

impl Tile {
    /// Luminance (of the linear colors) of an 8-bit sRGB image.
    fn luminance_of(img: &RgbImage) -> Tile {
        assert_eq!(img.width(), img.height());
        let size = img.width() as usize;
        let mut data = Vec::with_capacity(size * size);
        for p in img.pixels() {
            let mut l = 0.0;
            for (c, w) in p.0.iter().zip(LUMINANCE) {
                l += srgb_to_linear(*c as f32 / 255.0) * w;
            }
            data.push(l);
        }
        Tile { size, data }
    }

    fn at(&self, x: i64, y: i64) -> f32 {
        let n = self.size as i64;
        self.data[(y.rem_euclid(n) * n + x.rem_euclid(n)) as usize]
    }

    /// Bilinear sample at `(u, v)` in tile units, wrapping.
    fn sample(&self, u: f32, v: f32) -> f32 {
        let x = u * self.size as f32 - 0.5;
        let y = v * self.size as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let top = self.at(x0, y0) * (1.0 - fx) + self.at(x0 + 1, y0) * fx;
        let bottom = self.at(x0, y0 + 1) * (1.0 - fx) + self.at(x0 + 1, y0 + 1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// Box filter over `factor` x `factor` pixels (the size must be divisible).
    fn downsampled(&self, factor: usize) -> Tile {
        let size = self.size / factor;
        let mut data = vec![0.0; size * size];
        for y in 0..size {
            for x in 0..size {
                let mut sum = 0.0;
                for dy in 0..factor {
                    for dx in 0..factor {
                        sum += self.data[(y * factor + dy) * self.size + x * factor + dx];
                    }
                }
                data[y * size + x] = sum / (factor * factor) as f32;
            }
        }
        Tile { size, data }
    }

    /// Wrapping box blur of the given radius in pixels (two separable passes).
    fn blurred(&self, radius: i64) -> Tile {
        let n = self.size as i64;
        let norm = 1.0 / (2 * radius + 1) as f32;
        let mut horizontal = vec![0.0; self.data.len()];
        for y in 0..n {
            for x in 0..n {
                let mut sum = 0.0;
                for d in -radius..=radius {
                    sum += self.at(x + d, y);
                }
                horizontal[(y * n + x) as usize] = sum * norm;
            }
        }
        let tmp = Tile {
            size: self.size,
            data: horizontal,
        };
        let mut data = vec![0.0; self.data.len()];
        for y in 0..n {
            for x in 0..n {
                let mut sum = 0.0;
                for d in -radius..=radius {
                    sum += tmp.at(x, y + d);
                }
                data[(y * n + x) as usize] = sum * norm;
            }
        }
        Tile {
            size: self.size,
            data,
        }
    }
}

/// The source textures, decoded.
pub struct Sources {
    wood: RgbImage,
    fabric: RgbImage,
}

impl Sources {
    /// The textures that are compiled into the crate.
    pub fn load() -> Sources {
        let decode = |bytes: &[u8]| {
            image::load_from_memory(bytes)
                .expect("the source texture decodes")
                .to_rgb8()
        };
        Sources {
            wood: decode(WOOD_JPEG),
            fabric: decode(FABRIC_JPEG),
        }
    }
}

fn to_srgb_byte(c: f32) -> u8 {
    (linear_to_srgb(c) * 255.0 + 0.5) as u8
}

/// The base color texture of a wood look (see the module documentation).
pub fn bake_wood(look: &SurfaceLook, sources: &Sources) -> RgbImage {
    let full = Tile::luminance_of(&sources.wood);
    // A broad copy for the tone variation.
    let broad = full.blurred(96);
    // The grain mask is taken from a slightly softened copy: a run-time material thresholds
    // the *mip-mapped* texture, so the filled grain of the cerused ash shows as lines of a
    // few millimetres and not as single-pixel speckle; the baked texture is mip-mapped after
    // the threshold, so the softening is done before it.
    let lum = full.blurred(1);
    let pivot = look.grain_pivot;
    let contrast = look.grain_contrast;
    let base: Rgb = look.color;
    let grain: Rgb = look.grain_color;
    let mut img = RgbImage::new(TILE, TILE);
    for y in 0..TILE {
        for x in 0..TILE {
            let u = (x as f32 + 0.5) / TILE as f32;
            let v = (y as f32 + 0.5) / TILE as f32;
            let l = lum.sample(u, v);
            let mask = ((l - pivot) * contrast).clamp(0.0, 1.0);
            let tone = 1.0 + (broad.sample(u, v) * 2.2 - 1.0) * 0.35;
            let mut out = [0u8; 3];
            for c in 0..3 {
                let mixed = base[c] + (grain[c] - base[c]) * mask;
                out[c] = to_srgb_byte(mixed * tone);
            }
            img.put_pixel(x, y, image::Rgb(out));
        }
    }
    img
}

/// The neutral cloth texture (see the module documentation).
pub fn bake_cloth(sources: &Sources) -> RgbImage {
    let coarse_src = Tile::luminance_of(&sources.fabric);
    // The fine weave repeats 8 times in a tile: average 8 x 8 source pixels into one.
    let fine_src = coarse_src.downsampled(8);
    let mut img = RgbImage::new(TILE, TILE);
    for y in 0..TILE {
        for x in 0..TILE {
            let u = (x as f32 + 0.5) / TILE as f32;
            let v = (y as f32 + 0.5) / TILE as f32;
            let coarse = 1.0 + (coarse_src.sample(u, v) * 2.4 - 1.0) * 0.30;
            let fine =
                1.0 + (fine_src.sample((u * 8.0).fract(), (v * 8.0).fract()) * 2.4 - 1.0) * 0.22;
            let c = to_srgb_byte(coarse * fine / CLOTH_HEADROOM);
            img.put_pixel(x, y, image::Rgb([c, c, c]));
        }
    }
    img
}

/// Encode an image as JPEG.
pub fn encode_jpeg(img: &RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgb8,
        )
        .expect("JPEG encoding to memory");
    out
}
