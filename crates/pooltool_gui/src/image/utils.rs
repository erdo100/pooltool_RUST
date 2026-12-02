//! Port of pooltool/ani/image/utils.py
//!
//! Image file helpers: the [`ImageExt`] enum, [`gif`], [`rgb2gray`],
//! [`path2imgarray`] and [`img2array`], and [`ImageArray`], the Rust stand-in
//! for the `NDArray[np.uint8]` that the Python functions pass around.
//!
//! Pillow's behavior is followed where it shows in the data: a GIF delay is
//! `int(duration_ms / 10)` centiseconds, consecutive identical frames are
//! merged into one frame with the summed duration, and the loop extension says
//! "forever". The pixels of a GIF with more than 256 colors differ from
//! Pillow's (a different quantizer); the file bytes differ anyway (CONTRACT.md
//! D13), decoded frames of palettes that fit are equal.

use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Cursor};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use ::image::codecs::gif::{GifEncoder, Repeat};
use ::image::codecs::jpeg::JpegEncoder;
use ::image::codecs::png::PngEncoder;
use ::image::{DynamicImage, ExtendedColorType, Frame, ImageEncoder, RgbaImage};

use super::io::ImageIoError;

/// A C-contiguous `uint8` array of any rank (numpy's `NDArray[np.uint8]`).
///
/// An image stack is `(frames, height, width)` for gray images or
/// `(frames, height, width, channels)` with 3 or 4 channels.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ImageArray {
    pub shape: Vec<usize>,
    pub data: Vec<u8>,
}

impl ImageArray {
    /// `shape` times `data.len()` must agree (numpy would fail to reshape).
    pub fn new(shape: Vec<usize>, data: Vec<u8>) -> Result<Self, ImageIoError> {
        let n: usize = shape.iter().product();
        if n != data.len() {
            return Err(ImageIoError::Format(format!(
                "cannot reshape array of size {} into shape {:?}",
                data.len(),
                shape
            )));
        }
        Ok(Self { shape, data })
    }

    /// `np.shape(a)[0]`: the length of the first axis.
    pub fn len0(&self) -> Result<usize, ImageIoError> {
        self.shape
            .first()
            .copied()
            .ok_or_else(|| ImageIoError::Format("tuple index out of range".into()))
    }

    /// `a[i, ...]`: the i-th element along the first axis.
    pub fn frame(&self, i: usize) -> Result<ImageArray, ImageIoError> {
        let n = self.len0()?;
        if i >= n {
            return Err(ImageIoError::Format(format!(
                "index {i} is out of bounds for axis 0 with size {n}"
            )));
        }
        let rest: Vec<usize> = self.shape[1..].to_vec();
        let size: usize = rest.iter().product();
        ImageArray::new(rest, self.data[i * size..(i + 1) * size].to_vec())
    }

    /// `np.array(list_of_arrays, dtype=np.uint8)`: stack equally shaped arrays.
    /// An empty list gives shape `(0,)`; unequal shapes are an error (numpy's
    /// "inhomogeneous shape").
    pub fn stack(arrays: Vec<ImageArray>) -> Result<ImageArray, ImageIoError> {
        let Some(first) = arrays.first() else {
            return Ok(ImageArray {
                shape: vec![0],
                data: Vec::new(),
            });
        };
        let inner = first.shape.clone();
        let mut data = Vec::with_capacity(arrays.len() * first.data.len());
        for a in &arrays {
            if a.shape != inner {
                return Err(ImageIoError::Format(
                    "setting an array element with a sequence. The requested array has an inhomogeneous shape"
                        .into(),
                ));
            }
            data.extend_from_slice(&a.data);
        }
        let mut shape = vec![arrays.len()];
        shape.extend(inner);
        ImageArray::new(shape, data)
    }
}

/// `class ImageExt(StrEnum)`: `PNG = auto()`, `JPG = auto()` (values `"png"`, `"jpg"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageExt {
    Png,
    Jpg,
}

impl ImageExt {
    /// All members in definition order.
    pub const ALL: [ImageExt; 2] = [ImageExt::Png, ImageExt::Jpg];

    /// The string value (`ImageExt.PNG.value`).
    pub fn value(&self) -> &'static str {
        match self {
            ImageExt::Png => "png",
            ImageExt::Jpg => "jpg",
        }
    }

    /// `ImageExt.regex()`: `"(png|jpg)"`.
    pub fn regex() -> String {
        let parts: Vec<&str> = Self::ALL.iter().map(|e| e.value()).collect();
        format!("({})", parts.join("|"))
    }
}

impl fmt::Display for ImageExt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.value())
    }
}

/// `ImageExt("png")`: only the values are accepted (`ValueError` otherwise).
impl FromStr for ImageExt {
    type Err = ImageIoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "png" => Ok(ImageExt::Png),
            "jpg" => Ok(ImageExt::Jpg),
            other => Err(ImageIoError::Format(format!(
                "{other:?} is not a valid ImageExt"
            ))),
        }
    }
}

fn image_err(e: ::image::ImageError) -> ImageIoError {
    ImageIoError::Image(e.to_string())
}

/// Decoded frame (RGBA) of an image file, for [`gif`].
fn open_rgba(path: &Path) -> Result<RgbaImage, ImageIoError> {
    Ok(::image::open(path).map_err(image_err)?.to_rgba8())
}

/// `gif(paths, output, fps)`: create a gif from a sequence of image paths.
///
/// Frames are written with the delay `int(1000 / fps / 10)` centiseconds (Pillow
/// truncates), loop forever; consecutive identical frames are merged and their
/// durations added, as Pillow does. An empty `paths` is an error
/// (`StopIteration` in Python), and so is `fps == 0` (`ZeroDivisionError`).
/// Frames of different sizes are rejected (Pillow would write sub-rectangles).
pub fn gif<P: AsRef<Path>>(
    paths: &[P],
    output: impl AsRef<Path>,
    fps: f64,
) -> Result<PathBuf, ImageIoError> {
    let output = output.as_ref().to_path_buf();
    if paths.is_empty() {
        return Err(ImageIoError::Format("StopIteration: no images".into()));
    }
    if fps == 0.0 {
        return Err(ImageIoError::Format("float division by zero".into()));
    }
    // `duration=(1 / fps) * 1e3`, in this operation order.
    let duration_ms = (1.0 / fps) * 1e3;

    // Frames, merged where identical to the previous one: (image, summed duration).
    let mut frames: Vec<(RgbaImage, f64)> = Vec::new();
    for p in paths {
        let img = open_rgba(p.as_ref())?;
        if let Some((last, dur)) = frames.last_mut() {
            if last.dimensions() != img.dimensions() {
                return Err(ImageIoError::Format(
                    "all gif frames must have the same size".into(),
                ));
            }
            if *last == img {
                // Pillow: `if encoderinfo.get("duration")` (a zero duration is not added)
                if duration_ms != 0.0 {
                    *dur += duration_ms;
                }
                continue;
            }
        }
        frames.push((img, duration_ms));
    }

    let file = File::create(&output)?;
    let mut encoder = GifEncoder::new(BufWriter::new(file));
    encoder.set_repeat(Repeat::Infinite).map_err(image_err)?;
    for (img, dur) in frames {
        // `int(duration / 10)` centiseconds, written back as exact milliseconds.
        let cs = (dur / 10.0) as u32;
        let delay = ::image::Delay::from_numer_denom_ms(cs * 10, 1);
        encoder
            .encode_frame(Frame::from_parts(img, 0, 0, delay))
            .map_err(image_err)?;
    }
    Ok(output)
}

/// `rgb2gray(rgb)`: Pillow's `convert("L")` of one image.
///
/// `L = (R * 19595 + G * 38470 + B * 7471 + 0x8000) >> 16`; the alpha channel of
/// a 4-channel array is ignored, a 2-D (already gray) array is returned as it is.
///
/// The Python docstring says "or image stack", but a stack of shape
/// `(n, h, w, 3)` makes `Image.fromarray` raise `TypeError`; so does this
/// function (quirk, see the handoff of G17).
pub fn rgb2gray(rgb: &ImageArray) -> Result<ImageArray, ImageIoError> {
    match rgb.shape.as_slice() {
        [_, _] => Ok(rgb.clone()),
        [h, w, c @ (3 | 4)] => {
            let mut out = Vec::with_capacity(h * w);
            for px in rgb.data.chunks_exact(*c) {
                let (r, g, b) = (px[0] as u32, px[1] as u32, px[2] as u32);
                out.push(((r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16) as u8);
            }
            ImageArray::new(vec![*h, *w], out)
        }
        other => Err(ImageIoError::Type(format!(
            "Cannot handle this data type: shape {other:?}, |u1"
        ))),
    }
}

/// `path2imgarray(img_path)`: read an image from a file as an array.
pub fn path2imgarray(img_path: impl AsRef<Path>) -> Result<ImageArray, ImageIoError> {
    let img = ::image::open(img_path.as_ref()).map_err(image_err)?;
    img2array(&img)
}

/// `img2array(img)`: the alpha-snuffed array of a decoded image.
///
/// `RGB` stays `(h, w, 3)`, `RGBA` is `(h, w, 4)`, gray is `(h, w)`, gray with
/// alpha is `(h, w, 2)`. 16-bit images are narrowed the way Pillow and
/// `np.array(..., dtype=np.uint8)` do (RGB: high byte, gray: low byte).
pub fn img2array(img: &DynamicImage) -> Result<ImageArray, ImageIoError> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    match img {
        DynamicImage::ImageRgb8(i) => ImageArray::new(vec![h, w, 3], i.as_raw().clone()),
        DynamicImage::ImageRgba8(i) => ImageArray::new(vec![h, w, 4], i.as_raw().clone()),
        DynamicImage::ImageLuma8(i) => ImageArray::new(vec![h, w], i.as_raw().clone()),
        DynamicImage::ImageLumaA8(i) => ImageArray::new(vec![h, w, 2], i.as_raw().clone()),
        DynamicImage::ImageLuma16(i) => ImageArray::new(
            vec![h, w],
            i.as_raw().iter().map(|v| (*v & 0xff) as u8).collect(),
        ),
        DynamicImage::ImageLumaA16(i) => ImageArray::new(
            vec![h, w, 2],
            i.as_raw().iter().map(|v| (*v & 0xff) as u8).collect(),
        ),
        DynamicImage::ImageRgb16(i) => ImageArray::new(
            vec![h, w, 3],
            i.as_raw().iter().map(|v| (*v >> 8) as u8).collect(),
        ),
        DynamicImage::ImageRgba16(i) => ImageArray::new(
            vec![h, w, 4],
            i.as_raw().iter().map(|v| (*v >> 8) as u8).collect(),
        ),
        other => img2array(&DynamicImage::ImageRgba8(other.to_rgba8())),
    }
}

/// `Image.fromarray(a).save(path)` for a single frame of shape `(h, w)`,
/// `(h, w, 3)` or `(h, w, 4)`, in the format of `ext`.
///
/// JPEG is written with Pillow's default quality 75; an RGBA frame cannot be
/// written as JPEG (`OSError: cannot write mode RGBA as JPEG` in Pillow).
pub(crate) fn save_frame(
    frame: &ImageArray,
    path: &Path,
    ext: ImageExt,
) -> Result<(), ImageIoError> {
    let (h, w, color) = match frame.shape.as_slice() {
        [h, w] => (*h, *w, ExtendedColorType::L8),
        [h, w, 3] => (*h, *w, ExtendedColorType::Rgb8),
        [h, w, 4] => (*h, *w, ExtendedColorType::Rgba8),
        other => {
            return Err(ImageIoError::Type(format!(
                "Cannot handle this data type: shape {other:?}, |u1"
            )));
        }
    };
    let mut buf = Cursor::new(Vec::new());
    match ext {
        ImageExt::Png => PngEncoder::new(&mut buf)
            .write_image(&frame.data, w as u32, h as u32, color)
            .map_err(image_err)?,
        ImageExt::Jpg => {
            if color == ExtendedColorType::Rgba8 {
                return Err(ImageIoError::Image("cannot write mode RGBA as JPEG".into()));
            }
            JpegEncoder::new_with_quality(&mut buf, 75)
                .write_image(&frame.data, w as u32, h as u32, color)
                .map_err(image_err)?
        }
    }
    std::fs::write(path, buf.into_inner())?;
    Ok(())
}
