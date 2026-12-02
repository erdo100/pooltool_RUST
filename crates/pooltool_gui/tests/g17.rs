//! Package G17: image file formats (`pooltool/ani/image/io.py`, `utils.py`).
//!
//! Reads the files that pooltool wrote (`fixtures/gui/g17/`, made by
//! `oracle/gen_g17.py`) with the Rust readers and compares the decoded pixels,
//! compares what the Rust writers produce with the Python files (byte for byte
//! where the format is deterministic: `.npy`, HDF5), and writes every format to
//! `target/tmp/g17_out` so that
//!
//! ```text
//! .\oracle\run.ps1 oracle\gen_g17.py --verify <that directory>
//! ```
//!
//! can read the Rust files with pooltool itself. The upstream repository has no
//! pytest file for `ani/image/io.py` and `utils.py`.

use std::fs;
use std::path::{Path, PathBuf};

use ::image::AnimationDecoder;
use ::image::codecs::gif::GifDecoder;
use pooltool::testkit::fixtures::{Value, load_json, path};
use pooltool_gui::image::io::img_pattern_matches;
use pooltool_gui::image::utils::{img2array, path2imgarray};
use pooltool_gui::image::{
    GzipArrayImages, HDF5Images, ImageArray, ImageExt, ImageIoError, ImageStorageMethod, ImageZip,
    NpyImages, gif, rgb2gray,
};

const DIR: &str = "gui/g17";

fn cases() -> Vec<Value> {
    load_json(&format!("{DIR}/cases.json"))["cases"]
        .as_array()
        .expect("cases")
        .clone()
}

fn case(file: &str) -> Value {
    cases()
        .into_iter()
        .find(|c| c["file"] == file)
        .unwrap_or_else(|| panic!("no case for {file}"))
}

fn arr(v: &Value) -> ImageArray {
    let shape: Vec<usize> = v["shape"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as usize)
        .collect();
    let data: Vec<u8> = v["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    ImageArray::new(shape, data).unwrap()
}

fn fx(file: &str) -> PathBuf {
    path(&format!("{DIR}/{file}"))
}

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("g17_{name}"));
    if d.exists() {
        fs::remove_dir_all(&d).unwrap();
    }
    fs::create_dir_all(&d).unwrap();
    d
}

fn max_diff(a: &ImageArray, b: &ImageArray) -> u8 {
    assert_eq!(a.shape, b.shape);
    a.data
        .iter()
        .zip(&b.data)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

// ---- ImageZip.read ---------------------------------------------------------------------

#[test]
fn image_zip_read_png_zips() {
    for f in ["rgb.zip", "rgba.zip", "gray.zip"] {
        let c = case(f);
        let got = ImageZip::read(&fx(f)).unwrap();
        assert_eq!(got, arr(&c["read"]), "{f}");
        assert_eq!(got, arr(&c["source"]), "{f}: PNG is lossless");
    }
}

#[test]
fn image_zip_read_jpg_zip_close_to_pillow() {
    let c = case("jpg.zip");
    let got = ImageZip::read(&fx("jpg.zip")).unwrap();
    let py = arr(&c["read"]);
    assert_eq!(got.shape, py.shape);
    // two JPEG decoders (libjpeg-turbo, zune-jpeg) agree to a few levels
    assert!(max_diff(&got, &py) <= 8, "max diff {}", max_diff(&got, &py));
}

#[test]
fn image_zip_read_directory() {
    let c = case("dir_png");
    let got = ImageZip::read(&fx("dir_png")).unwrap();
    assert_eq!(got, arr(&c["read"]));
    assert_eq!(got, arr(&c["source"]));
}

#[test]
fn image_zip_read_skips_entries_the_pattern_does_not_match() {
    let c = case("decoys.zip");
    let got = ImageZip::read(&fx("decoys.zip")).unwrap();
    assert_eq!(got.shape[0], 4, "shot_000000..2 and sub/shot_000003");
    assert_eq!(got, arr(&c["read"]));
}

#[test]
fn image_zip_read_missing_and_wrong_suffix() {
    assert!(matches!(
        ImageZip::read(Path::new("does/not/exist.zip")),
        Err(ImageIoError::Assertion(_))
    ));
    assert!(matches!(
        ImageZip::read(&fx("rgb.npy")),
        Err(ImageIoError::Assertion(_))
    ));
}

#[test]
fn img_regex_pattern_follows_python() {
    assert_eq!(ImageExt::regex(), "(png|jpg)");
    assert_eq!(ImageExt::Png.to_string(), "png");
    assert_eq!("jpg".parse::<ImageExt>().unwrap(), ImageExt::Jpg);
    assert!("gif".parse::<ImageExt>().is_err());
    for (s, want) in [
        ("shot_000000.png", true),
        ("shot_000000.jpg", true),
        ("shot_000000.png.bak", true),
        ("dir_000001.png/other.txt", true),
        ("shot_00000.png", false),
        ("shot_0000000.png", false),
        ("shot_000000.gif", false),
        ("shot-000000.png", false),
        ("readme.txt", false),
    ] {
        assert_eq!(img_pattern_matches(s), want, "{s}");
    }
}

// ---- ImageZip.save ---------------------------------------------------------------------

fn zip_roundtrip(file: &str, ext: ImageExt, tol: u8) {
    let c = case(file);
    let src = arr(&c["source"]);
    let dir = scratch(&format!("zip_{file}"));
    let out = dir.join(file);
    let mut z = ImageZip::new(&out, ext).unwrap();
    z.save(&src).unwrap();
    assert!(out.is_file());
    assert!(!dir.join("tmp").exists(), "tmp directory removed");
    assert_eq!(z.image_count, src.shape[0]);
    assert_eq!(z.paths.len(), src.shape[0]);
    assert_eq!(
        z.paths[0],
        dir.join("tmp").join(format!("shot_000000.{ext}"))
    );

    let names: Vec<String> = c["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut archive = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let mut got: Vec<String> = archive.file_names().map(str::to_string).collect();
    got.sort();
    assert_eq!(got, names);
    // stored, not deflated, like Python's ZipFile(mode="w")
    assert_eq!(
        archive.by_index(0).unwrap().compression(),
        zip::CompressionMethod::Stored
    );

    let back = ImageZip::read(&out).unwrap();
    assert_eq!(back.shape, src.shape);
    assert!(max_diff(&back, &src) <= tol);
}

#[test]
fn image_zip_save_rgb() {
    zip_roundtrip("rgb.zip", ImageExt::Png, 0);
}

#[test]
fn image_zip_save_rgba() {
    zip_roundtrip("rgba.zip", ImageExt::Png, 0);
}

#[test]
fn image_zip_save_gray() {
    zip_roundtrip("gray.zip", ImageExt::Png, 0);
}

#[test]
fn image_zip_save_jpg() {
    zip_roundtrip("jpg.zip", ImageExt::Jpg, 24);
}

#[test]
fn image_zip_save_uncompressed_directory_with_prefix() {
    let c = case("dir_png");
    let src = arr(&c["source"]);
    let dir = scratch("dir").join("frames");
    let mut z = ImageZip::with_options(&dir, ImageExt::Png, "frame", false).unwrap();
    z.save(&src).unwrap();
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let want: Vec<String> = c["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, want);
    assert_eq!(ImageZip::read(&dir).unwrap(), src);

    // `assert not path.exists()`: saving again into the same directory fails
    let mut again = ImageZip::with_options(&dir, ImageExt::Png, "frame", false).unwrap();
    assert!(
        matches!(again.save(&src), Err(ImageIoError::Assertion(m)) if m.contains("already exists!"))
    );
}

#[test]
fn image_zip_requires_zip_suffix_when_compressing() {
    assert!(matches!(
        ImageZip::new("x/out.tar", ImageExt::Png),
        Err(ImageIoError::Assertion(m)) if m.contains("must end with .zip if compress is True")
    ));
    assert!(ImageZip::with_options("x/out_dir", ImageExt::Png, "shot", false).is_ok());
}

#[test]
fn image_zip_rgba_cannot_be_saved_as_jpg() {
    let src = arr(&case("rgba.zip")["source"]);
    let dir = scratch("rgba_jpg");
    let mut z = ImageZip::new(dir.join("a.zip"), ImageExt::Jpg).unwrap();
    assert!(matches!(z.save(&src), Err(ImageIoError::Image(_))));
}

#[test]
fn image_zip_zips_what_is_already_in_tmp() {
    // quirk: the temp directory is `<parent>/tmp` and everything in it goes into the zip
    let src = arr(&case("gray.zip")["source"]);
    let dir = scratch("tmp_leftover");
    fs::create_dir_all(dir.join("tmp")).unwrap();
    fs::write(dir.join("tmp").join("leftover.txt"), b"x").unwrap();
    let mut z = ImageZip::new(dir.join("a.zip"), ImageExt::Png).unwrap();
    z.save(&src).unwrap();
    let archive = zip::ZipArchive::new(fs::File::open(dir.join("a.zip")).unwrap()).unwrap();
    assert!(archive.file_names().any(|n| n == "leftover.txt"));
    assert_eq!(archive.len(), src.shape[0] + 1);
}

// ---- NpyImages -------------------------------------------------------------------------

#[test]
fn npy_read_and_bytes_equal_numpy() {
    for f in ["rgb.npy", "gray.npy"] {
        let c = case(f);
        let src = arr(&c["source"]);
        assert_eq!(NpyImages::read(&fx(f)).unwrap(), src, "{f}");

        let out = scratch(f).join(f);
        NpyImages::new(&out).save(&src).unwrap();
        assert_eq!(
            fs::read(&out).unwrap(),
            fs::read(fx(f)).unwrap(),
            "{f}: same bytes as np.save"
        );
    }
}

#[test]
fn npy_save_appends_the_extension_like_numpy() {
    let src = arr(&case("gray.npy")["source"]);
    let dir = scratch("npy_ext");
    NpyImages::new(dir.join("stack.bin")).save(&src).unwrap();
    assert!(dir.join("stack.bin.npy").is_file());
    assert!(!dir.join("stack.bin").exists());
}

#[test]
fn npy_header_alignment_and_odd_shapes() {
    for shape in [vec![5usize], vec![0usize], vec![2, 3], vec![1, 1, 1, 3]] {
        let n: usize = shape.iter().product();
        let a = ImageArray::new(shape.clone(), (0..n).map(|i| i as u8).collect()).unwrap();
        let dir = scratch("npy_shapes");
        let p = dir.join("a.npy");
        NpyImages::new(&p).save(&a).unwrap();
        let bytes = fs::read(&p).unwrap();
        let hlen = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        assert_eq!((10 + hlen) % 64, 0);
        assert_eq!(*bytes[10..10 + hlen].last().unwrap(), b'\n');
        assert_eq!(NpyImages::read(&p).unwrap(), a);
    }
}

#[test]
fn npy_read_rejects_other_dtypes_and_non_npy() {
    let dir = scratch("npy_bad");
    let p = dir.join("f.npy");
    let header = "{'descr': '<f8', 'fortran_order': False, 'shape': (1,), }";
    let mut b = b"\x93NUMPY\x01\x00".to_vec();
    let pad = 64 - ((10 + header.len() + 1) % 64);
    let h = format!("{header}{}\n", " ".repeat(pad));
    b.extend_from_slice(&(h.len() as u16).to_le_bytes());
    b.extend_from_slice(h.as_bytes());
    b.extend_from_slice(&[0u8; 8]);
    fs::write(&p, b).unwrap();
    assert!(NpyImages::read(&p).is_err());
    fs::write(&p, b"not numpy").unwrap();
    assert!(NpyImages::read(&p).is_err());
}

// ---- GzipArrayImages -------------------------------------------------------------------

#[test]
fn gzip_read_is_flat_like_frombuffer() {
    let c = case("rgb.gz");
    let src = arr(&c["source"]);
    let got = GzipArrayImages::read(&fx("rgb.gz")).unwrap();
    assert_eq!(got.shape, vec![src.data.len()], "no shape in the file");
    assert_eq!(got.data, src.data);
    assert_eq!(got, arr(&c["read"]));
}

#[test]
fn gzip_save_roundtrip_and_header() {
    let src = arr(&case("rgb.gz")["source"]);
    let out = scratch("gz").join("rgb.gz");
    GzipArrayImages::new(&out).save(&src).unwrap();
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[..3], &[0x1f, 0x8b, 8]);
    assert_eq!(bytes[8], 4, "XFL: fastest, as for compresslevel=1");
    assert_eq!(GzipArrayImages::read(&out).unwrap().data, src.data);
}

// ---- HDF5Images ------------------------------------------------------------------------

#[test]
fn hdf5_read_files_written_by_h5py() {
    for f in ["rgb.h5", "rgba.h5", "gray.h5", "big.h5"] {
        let c = case(f);
        assert_eq!(HDF5Images::read(&fx(f)).unwrap(), arr(&c["source"]), "{f}");
    }
}

#[test]
fn hdf5_write_is_byte_identical_to_h5py() {
    for f in ["rgb.h5", "rgba.h5", "gray.h5", "big.h5"] {
        let src = arr(&case(f)["source"]);
        let out = scratch(f).join(f);
        HDF5Images::new(&out).save(&src).unwrap();
        let ours = fs::read(&out).unwrap();
        let theirs = fs::read(fx(f)).unwrap();
        assert_eq!(ours.len(), theirs.len(), "{f}: length");
        if let Some(i) = ours.iter().zip(&theirs).position(|(a, b)| a != b) {
            panic!("{f}: first difference at byte {i:#x}");
        }
        assert_eq!(HDF5Images::read(&out).unwrap(), src);
    }
}

#[test]
fn hdf5_read_rejects_foreign_files() {
    let dir = scratch("h5_bad");
    let p = dir.join("x.h5");
    fs::write(&p, b"this is not an hdf5 file at all").unwrap();
    assert!(HDF5Images::read(&p).is_err());
    // a valid file whose dataset has another name
    let mut good = fs::read(fx("gray.h5")).unwrap();
    let at = good.windows(6).position(|w| w == b"images").unwrap();
    good[at..at + 6].copy_from_slice(b"imagez");
    fs::write(&p, &good).unwrap();
    assert!(HDF5Images::read(&p).is_err());
}

// ---- utils -----------------------------------------------------------------------------

#[test]
fn rgb2gray_matches_pillow_and_rejects_a_stack() {
    let c = case_by_kind("rgb2gray_single");
    let src = arr(&c["source"]);
    assert_eq!(rgb2gray(&src).unwrap(), arr(&c["read"]));

    let e = case_by_kind("rgb2gray_stack_error");
    assert_eq!(e["error"], "TypeError");
    assert!(matches!(
        rgb2gray(&arr(&e["source"])),
        Err(ImageIoError::Type(_))
    ));
}

fn case_by_kind(kind: &str) -> Value {
    cases().into_iter().find(|c| c["kind"] == kind).unwrap()
}

#[test]
fn path2imgarray_keeps_the_mode() {
    let dir = scratch("modes");
    for c in cases().into_iter().filter(|c| c["kind"] == "path2imgarray") {
        let mode = c["mode"].as_str().unwrap();
        let src = arr(&c["source"]);
        // write the single image as a PNG through the library
        let stack = ImageArray::stack(vec![src.clone()]).unwrap();
        let mut z = ImageZip::with_options(dir.join(mode), ImageExt::Png, "m", false).unwrap();
        z.save(&stack).unwrap();
        let got = path2imgarray(dir.join(mode).join("m_000000.png")).unwrap();
        assert_eq!(got, arr(&c["read"]), "{mode}");
        assert_eq!(got, src, "{mode}");
        let dynimg = ::image::open(dir.join(mode).join("m_000000.png")).unwrap();
        assert_eq!(img2array(&dynimg).unwrap(), got);
    }
}

// ---- gif -------------------------------------------------------------------------------

/// Delays (centiseconds) of the graphic control extensions and the loop count.
fn gif_raw(bytes: &[u8]) -> (Vec<u16>, Option<u16>) {
    let mut delays = Vec::new();
    let mut i = 0;
    while let Some(p) = bytes[i..].windows(3).position(|w| w == [0x21, 0xf9, 0x04]) {
        let at = i + p;
        delays.push(u16::from_le_bytes([bytes[at + 4], bytes[at + 5]]));
        i = at + 3;
    }
    let looped = bytes
        .windows(11)
        .position(|w| w == b"NETSCAPE2.0")
        .map(|p| u16::from_le_bytes([bytes[p + 14], bytes[p + 15]]));
    (delays, looped)
}

fn decode_gif(path: &Path) -> Vec<ImageArray> {
    let dec = GifDecoder::new(std::io::BufReader::new(fs::File::open(path).unwrap())).unwrap();
    dec.into_frames()
        .map(|f| {
            let rgba = f.unwrap().into_buffer();
            let (w, h) = (rgba.width() as usize, rgba.height() as usize);
            let rgb: Vec<u8> = rgba
                .pixels()
                .flat_map(|p| [p.0[0], p.0[1], p.0[2]])
                .collect();
            ImageArray::new(vec![h, w, 3], rgb).unwrap()
        })
        .collect()
}

fn write_pngs(dir: &Path, frames: &[ImageArray]) -> Vec<PathBuf> {
    let stack = ImageArray::stack(frames.to_vec()).unwrap();
    let mut z = ImageZip::with_options(dir, ImageExt::Png, "f", false).unwrap();
    z.save(&stack).unwrap();
    z.paths.clone()
}

fn check_gif(c: &Value, out: &Path) {
    let name = c["file"].as_str().unwrap();
    let fps = c["fps"].as_f64().unwrap();
    let sources: Vec<ImageArray> = c["sources"].as_array().unwrap().iter().map(arr).collect();
    let dir = scratch(&format!("gifsrc_{name}"));
    let paths = write_pngs(&dir, &sources);
    let ret = gif(&paths, out, fps).unwrap();
    assert_eq!(ret, out);

    let bytes = fs::read(out).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
    let py = &c["gif"];
    let want_delays: Vec<u16> = py["delays_cs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u16)
        .collect();
    let (delays, looped) = gif_raw(&bytes);
    assert_eq!(
        delays, want_delays,
        "{name}: delay of each frame, identical frames merged"
    );
    assert_eq!(
        looped,
        py["loop"].as_u64().map(|v| v as u16),
        "{name}: loop forever"
    );

    let frames = decode_gif(out);
    let want: Vec<ImageArray> = py["frames"].as_array().unwrap().iter().map(arr).collect();
    assert_eq!(frames.len(), want.len(), "{name}: frame count");
    for (i, (g, w)) in frames.iter().zip(&want).enumerate() {
        assert_eq!(g.shape, w.shape, "{name} frame {i}");
        if c["exact"].as_bool().unwrap() {
            assert_eq!(g, w, "{name} frame {i}");
        } else {
            // more than 256 colors: another quantizer, close in the mean
            let mae = g
                .data
                .iter()
                .zip(&w.data)
                .map(|(a, b)| a.abs_diff(*b) as f64)
                .sum::<f64>()
                / g.data.len() as f64;
            assert!(mae < 12.0, "{name} frame {i}: mean abs error {mae}");
        }
    }
}

#[test]
fn gif_matches_pillow() {
    let dir = scratch("gif");
    for c in cases().into_iter().filter(|c| c["kind"] == "gif") {
        check_gif(&c, &dir.join(c["file"].as_str().unwrap()));
    }
}

#[test]
fn gif_reads_back_python_gifs() {
    // the decoder side of the comparison: Pillow's files decode to Pillow's frames
    for c in cases().into_iter().filter(|c| c["kind"] == "gif") {
        let name = c["file"].as_str().unwrap();
        let frames = decode_gif(&fx(name));
        let want: Vec<ImageArray> = c["gif"]["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(arr)
            .collect();
        assert_eq!(frames.len(), want.len(), "{name}");
        if c["exact"].as_bool().unwrap() {
            assert_eq!(frames, want, "{name}");
        }
    }
}

#[test]
fn gif_errors() {
    let dir = scratch("gif_err");
    let none: [PathBuf; 0] = [];
    assert!(
        gif(&none, dir.join("a.gif"), 30.0).is_err(),
        "StopIteration"
    );
    let frames = write_pngs(
        &dir.join("png"),
        &[arr(&case("gray.zip")["source"].clone()).frame(0).unwrap()],
    );
    assert!(frames.len() == 1);
    assert!(
        gif(&frames, dir.join("a.gif"), 0.0).is_err(),
        "ZeroDivisionError"
    );
    assert!(gif(&[dir.join("missing.png")], dir.join("b.gif"), 30.0).is_err());
}

// ---- files for `gen_g17.py --verify` ----------------------------------------------------

/// Writes every format to `target/tmp/g17_out`, named like the fixtures.
#[test]
fn writes_files_for_python_verification() {
    let out = scratch("out");
    for f in ["rgb.zip", "rgba.zip", "gray.zip", "jpg.zip"] {
        let c = case(f);
        let ext: ImageExt = c["ext"].as_str().unwrap().parse().unwrap();
        ImageZip::new(out.join(f), ext)
            .unwrap()
            .save(&arr(&c["source"]))
            .unwrap();
    }
    let c = case("dir_png");
    ImageZip::with_options(out.join("dir_png"), ImageExt::Png, "frame", false)
        .unwrap()
        .save(&arr(&c["source"]))
        .unwrap();
    for f in ["rgb.npy", "gray.npy"] {
        NpyImages::new(out.join(f))
            .save(&arr(&case(f)["source"]))
            .unwrap();
    }
    GzipArrayImages::new(out.join("rgb.gz"))
        .save(&arr(&case("rgb.gz")["source"]))
        .unwrap();
    for f in ["rgb.h5", "rgba.h5", "gray.h5", "big.h5"] {
        HDF5Images::new(out.join(f))
            .save(&arr(&case(f)["source"]))
            .unwrap();
    }
    for c in cases().into_iter().filter(|c| c["kind"] == "gif") {
        let sources: Vec<ImageArray> = c["sources"].as_array().unwrap().iter().map(arr).collect();
        let name = c["file"].as_str().unwrap();
        let paths = write_pngs(&scratch(&format!("outpng_{name}")), &sources);
        gif(&paths, out.join(name), c["fps"].as_f64().unwrap()).unwrap();
    }
    println!("verify with: oracle/gen_g17.py --verify {}", out.display());
}
