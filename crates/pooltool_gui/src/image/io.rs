//! Port of pooltool/ani/image/io.py
//!
//! Storage of image stacks: a zip (or a directory) of numbered images
//! ([`ImageZip`]), a numpy `.npy` file ([`NpyImages`]), a gzip-compressed raw
//! buffer ([`GzipArrayImages`]) and an HDF5 file with one dataset `images`
//! ([`HDF5Images`], CONTRACT.md section 13, Q3).
//!
//! An image stack is an [`ImageArray`] (`NDArray[np.uint8]`). Everything the
//! Python classes write can be read back by them, and the other way round: the
//! tests read files written by Python (`fixtures/gui/g17/`), and
//! `oracle/gen_g17.py --verify` reads the files written here.
//!
//! The HDF5 code is not a general HDF5 library. The writer produces the layout
//! that h5py's default `h5py.File(path, "w")` + `create_dataset` produces
//! (superblock version 0, root group as symbol table, one version 1 object
//! header, contiguous `uint8` data); the reader follows the same structures
//! (it also accepts a compact layout) and rejects everything else (chunked or
//! compressed datasets, version 2 object headers) with an error.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::MultiGzDecoder;

use super::utils::{ImageArray, ImageExt, img2array, path2imgarray, save_frame};

/// Errors of the image file functions. The Python code raises `AssertionError`,
/// `OSError`, `ValueError`, `TypeError` and Pillow's exceptions; the variants
/// keep that distinction.
#[derive(Debug)]
pub enum ImageIoError {
    /// `OSError` and friends.
    Io(std::io::Error),
    /// An `assert` of the Python code failed.
    Assertion(String),
    /// Pillow could not read or write the image (`UnidentifiedImageError`, `OSError`).
    Image(String),
    /// numpy / h5py / gzip could not read the data (`ValueError`, `OSError`, `KeyError`).
    Format(String),
    /// `TypeError`.
    Type(String),
}

impl fmt::Display for ImageIoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageIoError::Io(e) => write!(f, "OSError: {e}"),
            ImageIoError::Assertion(m) => write!(f, "AssertionError: {m}"),
            ImageIoError::Image(m) => write!(f, "image error: {m}"),
            ImageIoError::Format(m) => write!(f, "ValueError: {m}"),
            ImageIoError::Type(m) => write!(f, "TypeError: {m}"),
        }
    }
}

impl std::error::Error for ImageIoError {}

impl From<std::io::Error> for ImageIoError {
    fn from(e: std::io::Error) -> Self {
        ImageIoError::Io(e)
    }
}

impl From<zip::result::ZipError> for ImageIoError {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::Io(e) => ImageIoError::Io(e),
            other => ImageIoError::Format(format!("BadZipFile: {other}")),
        }
    }
}

/// `class ImageStorageMethod(ABC)`.
pub trait ImageStorageMethod {
    /// The attribute `path`.
    fn path(&self) -> &Path;

    /// `save(imgs)`.
    fn save(&mut self, imgs: &ImageArray) -> Result<(), ImageIoError>;

    /// The static method `read(path)`.
    fn read(path: &Path) -> Result<ImageArray, ImageIoError>
    where
        Self: Sized;
}

/// `_img_regex_pattern().match(s)`: the pattern `.*_[0-9]{6,6}\.(png|jpg)` is
/// searched at the start of `s` only (`re.match`), not anchored at the end, so
/// `"x_000001.png.bak"` matches too. `.` does not match a newline.
pub fn img_pattern_matches(s: &str) -> bool {
    let b = s.as_bytes();
    let exts: Vec<&str> = ImageExt::ALL.iter().map(|e| e.value()).collect();
    for i in 0..b.len() {
        if b[..i].contains(&b'\n') {
            break;
        }
        if b[i] != b'_' || i + 8 > b.len() {
            continue;
        }
        if b[i + 1..i + 7].iter().all(|c| c.is_ascii_digit()) && b[i + 7] == b'.' {
            let rest = &b[i + 8..];
            if exts.iter().any(|e| rest.starts_with(e.as_bytes())) {
                return true;
            }
        }
    }
    false
}

/// `ImageZip`: exporter for creating a zipfile (or a directory) of images.
///
/// `compress=True` (the default) needs a path ending in `.zip`; the images are
/// first written to the directory `tmp` next to it, zipped (stored, not
/// deflated, as Python's `ZipFile(mode="w")` does) and the directory is removed.
#[derive(Clone, Debug)]
pub struct ImageZip {
    pub path: PathBuf,
    pub ext: ImageExt,
    pub prefix: String,
    pub compress: bool,
    pub image_count: usize,
    pub paths: Vec<PathBuf>,
}

impl ImageZip {
    /// `ImageZip(path, ext)` with `prefix="shot"` and `compress=True`.
    pub fn new(path: impl Into<PathBuf>, ext: ImageExt) -> Result<Self, ImageIoError> {
        Self::with_options(path, ext, "shot", true)
    }

    /// `ImageZip(path, ext, prefix, compress)`; `__attrs_post_init__` asserts the
    /// `.zip` suffix when `compress` is true.
    pub fn with_options(
        path: impl Into<PathBuf>,
        ext: ImageExt,
        prefix: &str,
        compress: bool,
    ) -> Result<Self, ImageIoError> {
        let path = path.into();
        if compress && path.extension().is_none_or(|e| e != "zip") {
            return Err(ImageIoError::Assertion(format!(
                "{} must end with .zip if compress is True",
                path.display()
            )));
        }
        Ok(Self {
            path,
            ext,
            prefix: prefix.to_string(),
            compress,
            image_count: 0,
            paths: Vec::new(),
        })
    }

    /// `_get_filepath(root)`: `<root>/<prefix>_<count:06d>.<ext>`.
    fn get_filepath(&self, root: &Path) -> PathBuf {
        let stem = format!("{}_{:06}", self.prefix, self.image_count);
        root.join(format!("{}.{}", stem, self.ext))
    }

    fn read_dir(path: &Path) -> Result<ImageArray, ImageIoError> {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<_, _>>()?;
        // `sorted(path.glob("*"))`: Windows paths compare case-insensitively.
        entries.sort_by_key(|p| sort_key(p));
        let mut img_arrays = Vec::new();
        for img_path in entries {
            if !img_pattern_matches(&img_path.to_string_lossy()) {
                continue;
            }
            img_arrays.push(path2imgarray(&img_path)?);
        }
        ImageArray::stack(img_arrays)
    }

    fn read_zip(path: &Path) -> Result<ImageArray, ImageIoError> {
        let mut archive = zip::ZipArchive::new(File::open(path)?)?;
        let mut content_list: Vec<String> = archive.file_names().map(str::to_string).collect();
        content_list.sort();
        let mut img_arrays = Vec::new();
        for filename in content_list {
            if !img_pattern_matches(&filename) {
                continue;
            }
            let mut bytes = Vec::new();
            archive.by_name(&filename)?.read_to_end(&mut bytes)?;
            let img = ::image::load_from_memory(&bytes)
                .map_err(|e| ImageIoError::Image(e.to_string()))?;
            img_arrays.push(img2array(&img)?);
        }
        ImageArray::stack(img_arrays)
    }
}

/// The key of `sorted(Path)`: file names, case-folded on Windows.
fn sort_key(p: &Path) -> String {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name
    }
}

/// ZIP timestamp of a file (Python stores the modification time of the file).
fn zip_time(path: &Path) -> zip::DateTime {
    let secs = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    zip::DateTime::from_date_and_time(
        y as u16,
        m as u8,
        d as u8,
        (rem / 3600) as u8,
        (rem % 3600 / 60) as u8,
        (rem % 60) as u8,
    )
    .unwrap_or_default()
}

impl ImageStorageMethod for ImageZip {
    fn path(&self) -> &Path {
        &self.path
    }

    fn save(&mut self, imgs: &ImageArray) -> Result<(), ImageIoError> {
        self.image_count = 0;

        // Write contents to a temp directory that is deleted after zipping.
        let save_dir = if self.compress {
            self.path
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join("tmp")
        } else {
            self.path.clone()
        };
        fs::create_dir_all(&save_dir)?;

        let frames = imgs.len0()?;
        for frame in 0..frames {
            let path = self.get_filepath(&save_dir);
            if path.exists() {
                return Err(ImageIoError::Assertion(format!(
                    "{} already exists!",
                    path.display()
                )));
            }
            save_frame(&imgs.frame(frame)?, &path, self.ext)?;
            self.image_count += 1;
            self.paths.push(path);
        }

        if !self.compress {
            return Ok(());
        }

        // Compress the directory as a zip file and delete the tmp dir. Everything
        // in the directory goes in, also what was there before (Python's iterdir).
        let mut names: Vec<PathBuf> = fs::read_dir(&save_dir)?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<_, _>>()?;
        names.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
        {
            let mut archive = zip::ZipWriter::new(File::create(&self.path)?);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for path in &names {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let options = options.last_modified_time(zip_time(path));
                if path.is_dir() {
                    archive.add_directory(name, options)?;
                } else {
                    archive.start_file(name, options)?;
                    archive.write_all(&fs::read(path)?)?;
                }
            }
            archive.finish()?;
        }
        fs::remove_dir_all(&save_dir)?;
        Ok(())
    }

    /// A directory is read as a directory of images, anything else must end in `.zip`.
    fn read(path: &Path) -> Result<ImageArray, ImageIoError> {
        if !path.exists() {
            return Err(ImageIoError::Assertion(format!(
                "{} doesn't exist",
                path.display()
            )));
        }
        if path.is_dir() {
            Self::read_dir(path)
        } else {
            if path.extension().is_none_or(|e| e != "zip") {
                return Err(ImageIoError::Assertion("path.suffix == \".zip\"".into()));
            }
            Self::read_zip(path)
        }
    }
}

// ---------------------------------------------------------------------------------------
// numpy .npy
// ---------------------------------------------------------------------------------------

mod npy {
    use super::{ImageArray, ImageIoError};

    const MAGIC: &[u8] = b"\x93NUMPY";
    const ARRAY_ALIGN: usize = 64;

    fn shape_repr(shape: &[usize]) -> String {
        match shape {
            [] => "()".to_string(),
            [n] => format!("({n},)"),
            _ => format!(
                "({})",
                shape
                    .iter()
                    .map(|d| d.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// numpy's `_wrap_header`: dict repr, padded with spaces and a newline so that
    /// magic, version, length field and header end on a multiple of 64 bytes.
    pub fn encode(a: &ImageArray) -> Vec<u8> {
        let dict = format!(
            "{{'descr': '|u1', 'fortran_order': False, 'shape': {}, }}",
            shape_repr(&a.shape)
        );
        let hlen = dict.len() + 1;
        // Version 1.0 has a 2 byte length field, 2.0 a 4 byte one (headers over 64 KiB).
        let (version, len_field) = if hlen + ARRAY_ALIGN > 65_535 {
            ((2u8, 0u8), 4usize)
        } else {
            ((1, 0), 2)
        };
        let padlen = ARRAY_ALIGN - ((MAGIC.len() + 2 + len_field + hlen) % ARRAY_ALIGN);
        let header = format!("{dict}{}\n", " ".repeat(padlen));
        let mut out = Vec::with_capacity(MAGIC.len() + 2 + len_field + header.len() + a.data.len());
        out.extend_from_slice(MAGIC);
        out.push(version.0);
        out.push(version.1);
        if len_field == 2 {
            out.extend_from_slice(&(header.len() as u16).to_le_bytes());
        } else {
            out.extend_from_slice(&(header.len() as u32).to_le_bytes());
        }
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&a.data);
        out
    }

    fn value_after<'a>(header: &'a str, key: &str) -> Result<&'a str, ImageIoError> {
        let pat = format!("'{key}':");
        let i = header.find(&pat).ok_or_else(|| {
            ImageIoError::Format(format!("header does not contain the key {key:?}"))
        })?;
        Ok(header[i + pat.len()..].trim_start())
    }

    /// `np.load` of a `.npy` file holding `uint8` data.
    pub fn decode(bytes: &[u8]) -> Result<ImageArray, ImageIoError> {
        if bytes.len() < 10 || &bytes[..6] != MAGIC {
            return Err(ImageIoError::Format(
                "Cannot load file containing pickled data when allow_pickle=False".into(),
            ));
        }
        let (hlen, start) = match bytes[6] {
            1 => (u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 10),
            2 | 3 if bytes.len() >= 12 => (
                u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
                12,
            ),
            v => return Err(ImageIoError::Format(format!("unsupported npy version {v}"))),
        };
        if bytes.len() < start + hlen {
            return Err(ImageIoError::Format("EOF: reading array header".into()));
        }
        let header = std::str::from_utf8(&bytes[start..start + hlen])
            .map_err(|e| ImageIoError::Format(e.to_string()))?;

        let descr = value_after(header, "descr")?;
        let descr = descr.trim_start_matches(['\'', '"']);
        let descr = descr.split(['\'', '"']).next().unwrap_or("");
        if !matches!(descr, "|u1" | "<u1" | ">u1" | "=u1") {
            return Err(ImageIoError::Format(format!(
                "dtype {descr:?} is not uint8 (only uint8 stacks are supported)"
            )));
        }
        let fortran = value_after(header, "fortran_order")?.starts_with("True");
        let shape_txt = value_after(header, "shape")?;
        let inner = shape_txt
            .strip_prefix('(')
            .and_then(|s| s.split(')').next())
            .ok_or_else(|| ImageIoError::Format("bad shape in header".into()))?;
        let shape: Vec<usize> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse::<usize>()
                    .map_err(|e| ImageIoError::Format(format!("bad shape: {e}")))
            })
            .collect::<Result<_, _>>()?;
        let n: usize = shape.iter().product();
        let data = bytes
            .get(start + hlen..start + hlen + n)
            .ok_or_else(|| ImageIoError::Format("cannot reshape array: file too short".into()))?;
        if !fortran || shape.len() < 2 {
            return ImageArray::new(shape, data.to_vec());
        }
        // Fortran order: element (i0, .., ik) sits at sum(i_j * prod(shape[..j])).
        let mut out = vec![0u8; n];
        let mut idx = vec![0usize; shape.len()];
        for slot in out.iter_mut() {
            let mut off = 0usize;
            let mut stride = 1usize;
            for (j, i) in idx.iter().enumerate() {
                off += i * stride;
                stride *= shape[j];
            }
            *slot = data[off];
            for j in (0..shape.len()).rev() {
                idx[j] += 1;
                if idx[j] < shape[j] {
                    break;
                }
                idx[j] = 0;
            }
        }
        ImageArray::new(shape, out)
    }
}

/// `NpyImages`: `np.save` / `np.load`.
#[derive(Clone, Debug)]
pub struct NpyImages {
    pub path: PathBuf,
}

impl NpyImages {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl ImageStorageMethod for NpyImages {
    fn path(&self) -> &Path {
        &self.path
    }

    /// `np.save(path, imgs)`. Quirk: numpy appends `.npy` to a name that does not
    /// end in it (`NpyImages("a.bin")` writes `a.bin.npy`).
    fn save(&mut self, imgs: &ImageArray) -> Result<(), ImageIoError> {
        let mut target = self.path.clone().into_os_string();
        if !self.path.to_string_lossy().ends_with(".npy") {
            target.push(".npy");
        }
        fs::write(PathBuf::from(target), npy::encode(imgs))?;
        Ok(())
    }

    fn read(path: &Path) -> Result<ImageArray, ImageIoError> {
        npy::decode(&fs::read(path)?)
    }
}

/// `GzipArrayImages`: the raw bytes of the array, gzip-compressed at level 1.
///
/// The file holds no shape: `read` returns a flat array of shape `(n,)`
/// (`np.frombuffer`), the caller reshapes.
#[derive(Clone, Debug)]
pub struct GzipArrayImages {
    pub path: PathBuf,
}

impl GzipArrayImages {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl ImageStorageMethod for GzipArrayImages {
    fn path(&self) -> &Path {
        &self.path
    }

    /// `gzip.compress(memoryview(imgs), compresslevel=1)`; the header carries the
    /// current time as Python's does.
    fn save(&mut self, imgs: &ImageArray) -> Result<(), ImageIoError> {
        let mtime = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0);
        let mut enc = flate2::GzBuilder::new()
            .mtime(mtime)
            .write(Vec::new(), Compression::new(1));
        enc.write_all(&imgs.data)?;
        let bytes = enc.finish()?;
        fs::write(&self.path, bytes)?;
        Ok(())
    }

    fn read(path: &Path) -> Result<ImageArray, ImageIoError> {
        let mut raw = Vec::new();
        MultiGzDecoder::new(File::open(path)?).read_to_end(&mut raw)?;
        ImageArray::new(vec![raw.len()], raw)
    }
}

// ---------------------------------------------------------------------------------------
// HDF5 subset
// ---------------------------------------------------------------------------------------

mod hdf5 {
    use super::{ImageArray, ImageIoError};

    const UNDEF: u64 = u64::MAX;
    /// Where HDF5 puts the raw data of the first dataset (the metadata block is 2 KiB).
    const DATA_ADDR: usize = 0x800;
    const ROOT_OHDR: usize = 0x60;
    const BTREE: usize = 0x88;
    const HEAP: usize = 0x2a8;
    const HEAP_DATA: usize = 0x2c8;
    const DATASET_OHDR: usize = 0x320;
    const SNOD: usize = 0x430;

    fn err(m: impl Into<String>) -> ImageIoError {
        ImageIoError::Format(m.into())
    }

    struct W(Vec<u8>);

    impl W {
        fn put(&mut self, at: usize, bytes: &[u8]) {
            self.0[at..at + bytes.len()].copy_from_slice(bytes);
        }
        fn u16(&mut self, at: usize, v: u16) {
            self.put(at, &v.to_le_bytes());
        }
        fn u32(&mut self, at: usize, v: u32) {
            self.put(at, &v.to_le_bytes());
        }
        fn u64(&mut self, at: usize, v: u64) {
            self.put(at, &v.to_le_bytes());
        }
    }

    /// A file like h5py's `create_dataset("images", shape, STD_U8BE, data=imgs)`.
    pub fn encode(a: &ImageArray) -> Vec<u8> {
        let rank = a.shape.len();
        let mut w = W(vec![0u8; DATA_ADDR]);

        // Superblock, version 0.
        w.put(0, b"\x89HDF\r\n\x1a\n");
        w.put(0x0c, &[0, 8, 8, 0]); // shared header msg version, size of offsets, of lengths, reserved
        w.u16(0x10, 4); // group leaf node K
        w.u16(0x12, 16); // group internal node K
        w.u64(0x18, 0); // base address
        w.u64(0x20, UNDEF); // free-space info
        w.u64(0x28, (DATA_ADDR + a.data.len()) as u64); // end of file
        w.u64(0x30, UNDEF); // driver information
        // Root group symbol table entry: name offset 0, object header, cached B-tree and heap.
        w.u64(0x38, 0);
        w.u64(0x40, ROOT_OHDR as u64);
        w.u32(0x48, 1);
        w.u64(0x50, BTREE as u64);
        w.u64(0x58, HEAP as u64);

        // Root group object header: one message, the symbol table.
        w.put(ROOT_OHDR, &[1, 0, 1, 0]); // version, reserved, number of messages
        w.u32(ROOT_OHDR + 4, 1); // reference count
        w.u32(ROOT_OHDR + 8, 0x18); // header size
        w.u16(ROOT_OHDR + 16, 0x0011); // message type: symbol table
        w.u16(ROOT_OHDR + 18, 0x10); // message size
        w.u64(ROOT_OHDR + 24, BTREE as u64);
        w.u64(ROOT_OHDR + 32, HEAP as u64);

        // B-tree node (group, level 0, one entry); keys are heap offsets.
        w.put(BTREE, b"TREE");
        w.put(BTREE + 4, &[0, 0]); // node type, level
        w.u16(BTREE + 6, 1); // entries used
        w.u64(BTREE + 8, UNDEF);
        w.u64(BTREE + 16, UNDEF);
        w.u64(BTREE + 24, 0); // key 0: the empty name
        w.u64(BTREE + 32, SNOD as u64); // child 0
        w.u64(BTREE + 40, 8); // key 1: "images"

        // Local heap with the name "images" at offset 8 and one free block.
        w.put(HEAP, b"HEAP");
        w.u64(HEAP + 8, 0x58); // data segment size
        w.u64(HEAP + 16, 16); // offset of the free list head
        w.u64(HEAP + 24, HEAP_DATA as u64);
        w.put(HEAP_DATA + 8, b"images");
        w.u64(HEAP_DATA + 16, 1); // free block: no next block
        w.u64(HEAP_DATA + 24, 0x48); // free block size

        // Dataset object header (version 1, five messages in 256 bytes).
        let o = DATASET_OHDR;
        w.put(o, &[1, 0, 5, 0]);
        w.u32(o + 4, 1);
        w.u32(o + 8, 256);
        let mut m = o + 16;
        // dataspace
        let ds_len = 8 + 16 * rank;
        w.u16(m, 0x0001);
        w.u16(m + 2, ds_len as u16);
        w.put(m + 8, &[1, rank as u8, 1, 0]); // version 1, rank, max dims present
        for (i, d) in a.shape.iter().enumerate() {
            w.u64(m + 16 + 8 * i, *d as u64);
            w.u64(m + 16 + 8 * rank + 8 * i, *d as u64);
        }
        m += 8 + ds_len;
        // datatype: fixed point, big endian (STD_U8BE), 1 byte, precision 8
        w.u16(m, 0x0003);
        w.u16(m + 2, 16);
        w.put(m + 4, &[1]); // flags: constant
        w.put(m + 8, &[0x10, 0x01, 0, 0]);
        w.u32(m + 12, 1);
        w.u16(m + 18, 8);
        m += 24;
        // fill value (version 2: allocation late, written if set, defined, size 0)
        w.u16(m, 0x0005);
        w.u16(m + 2, 8);
        w.put(m + 4, &[1]);
        w.put(m + 8, &[2, 2, 2, 1]);
        m += 16;
        // data layout (version 3, contiguous)
        w.u16(m, 0x0008);
        w.u16(m + 2, 24);
        w.put(m + 8, &[3, 1]);
        w.u64(m + 10, DATA_ADDR as u64);
        w.u64(m + 18, a.data.len() as u64);
        m += 32;
        // NIL message pads the header to its size
        let nil = o + 16 + 256 - m - 8;
        w.u16(m, 0x0000);
        w.u16(m + 2, nil as u16);

        // Symbol table node: one entry, "images".
        w.put(SNOD, b"SNOD");
        w.put(SNOD + 4, &[1, 0]);
        w.u16(SNOD + 6, 1);
        w.u64(SNOD + 8, 8);
        w.u64(SNOD + 16, DATASET_OHDR as u64);

        w.0.extend_from_slice(&a.data);
        w.0
    }

    struct R<'a>(&'a [u8]);

    impl R<'_> {
        fn bytes(&self, at: usize, n: usize) -> Result<&[u8], ImageIoError> {
            at.checked_add(n)
                .and_then(|end| self.0.get(at..end))
                .ok_or_else(|| err("truncated HDF5 file"))
        }
        fn u8(&self, at: usize) -> Result<u8, ImageIoError> {
            Ok(self.bytes(at, 1)?[0])
        }
        fn u16(&self, at: usize) -> Result<u16, ImageIoError> {
            Ok(u16::from_le_bytes(self.bytes(at, 2)?.try_into().unwrap()))
        }
        fn u32(&self, at: usize) -> Result<u32, ImageIoError> {
            Ok(u32::from_le_bytes(self.bytes(at, 4)?.try_into().unwrap()))
        }
        fn addr(&self, at: usize) -> Result<usize, ImageIoError> {
            let v = u64::from_le_bytes(self.bytes(at, 8)?.try_into().unwrap());
            usize::try_from(v).map_err(|_| err("address out of range"))
        }
    }

    /// The name stored at `offset` in the local heap.
    fn heap_name(r: &R, heap: usize, offset: usize) -> Result<String, ImageIoError> {
        if r.bytes(heap, 4)? != b"HEAP" {
            return Err(err("bad local heap signature"));
        }
        let data = r.addr(heap + 24)?;
        let start = data + offset;
        let tail =
            r.0.get(start..)
                .ok_or_else(|| err("heap name out of range"))?;
        let end = tail
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| err("unterminated heap name"))?;
        Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
    }

    /// Walk a group B-tree (version 1) and return the object header of `name`.
    fn find_link(
        r: &R,
        btree: usize,
        heap: usize,
        name: &str,
    ) -> Result<Option<usize>, ImageIoError> {
        if r.bytes(btree, 4)? != b"TREE" {
            return Err(err("bad B-tree signature"));
        }
        if r.u8(btree + 4)? != 0 {
            return Err(err("not a group B-tree"));
        }
        let level = r.u8(btree + 5)?;
        let used = r.u16(btree + 6)? as usize;
        for i in 0..used {
            // 24 byte header, then key0, child0, key1, child1, ...
            let child = r.addr(btree + 24 + 8 + i * 16)?;
            if level > 0 {
                if let Some(found) = find_link(r, child, heap, name)? {
                    return Ok(Some(found));
                }
                continue;
            }
            if r.bytes(child, 4)? != b"SNOD" {
                return Err(err("bad symbol table node signature"));
            }
            let n = r.u16(child + 6)? as usize;
            for e in 0..n {
                let at = child + 8 + e * 40;
                let off = r.addr(at)?;
                if heap_name(r, heap, off)? == name {
                    return Ok(Some(r.addr(at + 8)?));
                }
            }
        }
        Ok(None)
    }

    struct Message {
        kind: u16,
        at: usize,
    }

    /// All header messages of a version 1 object header (following continuations).
    fn messages(r: &R, ohdr: usize) -> Result<Vec<Message>, ImageIoError> {
        if r.u8(ohdr)? != 1 {
            return Err(err("only version 1 object headers are supported"));
        }
        let count = r.u16(ohdr + 2)? as usize;
        let size = r.u32(ohdr + 8)? as usize;
        let mut blocks = vec![(ohdr + 16, size)];
        let mut out = Vec::new();
        let mut b = 0;
        while b < blocks.len() && out.len() < count {
            let (start, len) = blocks[b];
            b += 1;
            let mut p = start;
            while p + 8 <= start + len && out.len() < count {
                let kind = r.u16(p)?;
                let mlen = r.u16(p + 2)? as usize;
                let data = p + 8;
                if kind == 0x0010 {
                    blocks.push((r.addr(data)?, r.addr(data + 8)?));
                }
                out.push(Message { kind, at: data });
                p = data + mlen;
            }
        }
        Ok(out)
    }

    /// `h5py.File(path)["/images"]` as `uint8`.
    pub fn decode(bytes: &[u8]) -> Result<ImageArray, ImageIoError> {
        let r = R(bytes);
        if r.bytes(0, 8)? != b"\x89HDF\r\n\x1a\n" {
            return Err(ImageIoError::Io(std::io::Error::other(
                "file signature not found (not an HDF5 file)",
            )));
        }
        let sb = r.u8(8)?;
        if sb > 1 {
            return Err(err(format!("unsupported HDF5 superblock version {sb}")));
        }
        if r.u8(13)? != 8 || r.u8(14)? != 8 {
            return Err(err("only 8 byte offsets and lengths are supported"));
        }
        let base = if sb == 0 { 0x18 } else { 0x1c };
        let root = base + 32; // after the base, free-space, end-of-file and driver addresses
        let root_ohdr = r.addr(root + 8)?;
        let (btree, heap) = if r.u32(root + 16)? == 1 {
            (r.addr(root + 24)?, r.addr(root + 32)?)
        } else {
            let msgs = messages(&r, root_ohdr)?;
            let st = msgs
                .iter()
                .find(|m| m.kind == 0x0011)
                .ok_or_else(|| err("root group has no symbol table"))?;
            (r.addr(st.at)?, r.addr(st.at + 8)?)
        };
        let ohdr = find_link(&r, btree, heap, "images")?.ok_or_else(|| {
            err("KeyError: \"Unable to open object (object 'images' doesn't exist)\"")
        })?;

        let mut shape: Option<Vec<usize>> = None;
        let mut layout: Option<(usize, usize)> = None; // (offset of the data in the file, size)
        for m in messages(&r, ohdr)? {
            match m.kind {
                0x0001 => {
                    let ver = r.u8(m.at)?;
                    let rank = r.u8(m.at + 1)? as usize;
                    let dims_at = match ver {
                        1 => m.at + 8,
                        2 => m.at + 4,
                        v => return Err(err(format!("unsupported dataspace version {v}"))),
                    };
                    shape = Some(
                        (0..rank)
                            .map(|i| r.addr(dims_at + 8 * i))
                            .collect::<Result<Vec<_>, _>>()?,
                    );
                }
                0x0003 => {
                    let class = r.u8(m.at)? & 0x0f;
                    let size = r.u32(m.at + 4)?;
                    if class != 0 || size != 1 {
                        return Err(err("only 1 byte integer datasets are supported"));
                    }
                }
                0x0008 => {
                    if r.u8(m.at)? != 3 {
                        return Err(err("only version 3 data layouts are supported"));
                    }
                    layout = match r.u8(m.at + 1)? {
                        // compact: size (u16), then the data inside the message
                        0 => Some((m.at + 4, r.u16(m.at + 2)? as usize)),
                        // contiguous: address, size
                        1 => Some((r.addr(m.at + 2)?, r.addr(m.at + 10)?)),
                        c => {
                            return Err(err(format!(
                                "unsupported data layout class {c} (chunked datasets)"
                            )));
                        }
                    };
                }
                0x000b => return Err(err("filtered (compressed) datasets are not supported")),
                _ => {}
            }
        }
        let shape = shape.ok_or_else(|| err("dataset has no dataspace"))?;
        let (at, size) = layout.ok_or_else(|| err("dataset has no data layout"))?;
        let n: usize = shape.iter().product();
        if size != n {
            return Err(err(format!(
                "data size {size} does not match the shape {shape:?}"
            )));
        }
        let data = if n == 0 {
            Vec::new()
        } else {
            r.bytes(at, size)?.to_vec()
        };
        ImageArray::new(shape, data)
    }
}

/// `HDF5Images`: an HDF5 file with the dataset `images` (`h5py.h5t.STD_U8BE`).
#[derive(Clone, Debug)]
pub struct HDF5Images {
    pub path: PathBuf,
}

impl HDF5Images {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl ImageStorageMethod for HDF5Images {
    fn path(&self) -> &Path {
        &self.path
    }

    fn save(&mut self, imgs: &ImageArray) -> Result<(), ImageIoError> {
        fs::write(&self.path, hdf5::encode(imgs))?;
        Ok(())
    }

    /// Python opens the file with mode `"r+"` and so fails on a read-only file;
    /// this reads it read-only.
    fn read(path: &Path) -> Result<ImageArray, ImageIoError> {
        hdf5::decode(&fs::read(path)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_is_a_prefix_match() {
        assert!(img_pattern_matches("shot_000000.png"));
        assert!(img_pattern_matches("a/b_123456.jpg"));
        assert!(img_pattern_matches("x_000001.png.bak"));
        assert!(!img_pattern_matches("shot_00001.png"));
        assert!(!img_pattern_matches("shot_0000001.png"));
        assert!(!img_pattern_matches("x_000001.PNG"));
        assert!(!img_pattern_matches("x_000001.gif"));
        assert!(!img_pattern_matches("a\nb_000001.png"));
        assert!(img_pattern_matches("b_000001.png\nrest"));
    }
}
