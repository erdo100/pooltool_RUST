//! Port of pooltool/serialize/serializers.py
//!
//! Work package C03 (see `port/packages.md`).
//!
//! Files are written and read as Python does, except for two platform details
//! that Python takes from the operating system: text files (JSON, YAML) always
//! end their lines with `\n` (Python's text mode writes `\r\n` on Windows), and
//! text is UTF-8 (Python uses the locale encoding; JSON and YAML written by
//! pooltool are pure ASCII, so the files are identical).

use std::path::Path;

use crate::compat::{json, msgpack, yaml};
use crate::error::{Error, Result};
use crate::serialize::Value;

/// `Pathish = str | Path`: anything that names a file.
pub type Pathish<'a> = &'a Path;

crate::str_enum! {
    /// `SerializeFormat(StrEnum)`; `auto()` gives the lower-case member name.
    pub enum SerializeFormat {
        JSON = "json",
        MSGPACK = "msgpack",
        YAML = "yaml",
    }
}

impl SerializeFormat {
    /// `SerializeFormat.ext`: the file extension, the value itself.
    pub fn ext(self) -> &'static str {
        self.value()
    }
}

/// The `OSError` Python raises when a file cannot be opened:
/// `[Errno 2] No such file or directory: 'path'`.
fn io_error(path: &Path, e: &std::io::Error) -> Error {
    let (errno, text) = match e.kind() {
        std::io::ErrorKind::NotFound => (2, "No such file or directory".to_string()),
        std::io::ErrorKind::PermissionDenied => (13, "Permission denied".to_string()),
        _ => (e.raw_os_error().unwrap_or(5), e.to_string()),
    };
    Error::Io(format!("[Errno {errno}] {text}: '{}'", path.display()))
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text.as_bytes()).map_err(|e| io_error(path, &e))
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, &e))?;
    String::from_utf8(bytes)
        .map_err(|e| Error::Value(format!("'utf-8' codec can't decode the file: {e}")))
}

/// `to_json(o, path)`: `json.dump(o, fp, indent=2)`.
pub fn to_json(o: &Value, path: impl AsRef<Path>) -> Result<()> {
    write_text(path.as_ref(), &json::dumps(o)?)
}

/// `from_json(path)`: `json.load(fp)`.
pub fn from_json(path: impl AsRef<Path>) -> Result<Value> {
    json::loads(&read_text(path.as_ref())?)
}

/// `to_yaml(o, path)`: `yaml.dump(o, fp, sort_keys=False)`.
pub fn to_yaml(o: &Value, path: impl AsRef<Path>) -> Result<()> {
    write_text(path.as_ref(), &yaml::dump(o)?)
}

/// `from_yaml(path)`: `yaml.safe_load(fp)`.
pub fn from_yaml(path: impl AsRef<Path>) -> Result<Value> {
    yaml::safe_load(&read_text(path.as_ref())?)
}

/// `to_msgpack(o, path)`: `msgpack.packb(o, default=msgpack_numpy.encode)`.
pub fn to_msgpack(o: &Value, path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let packed = msgpack::packb(o)?;
    std::fs::write(path, packed).map_err(|e| io_error(path, &e))
}

/// `from_msgpack(path)`: `msgpack.unpackb(raw, object_hook=msgpack_numpy.decode)`.
pub fn from_msgpack(path: impl AsRef<Path>) -> Result<Value> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|e| io_error(path, &e))?;
    msgpack::unpackb(&bytes)
}

/// `serializers[fmt](o, path)`.
pub fn serialize(fmt: SerializeFormat, o: &Value, path: impl AsRef<Path>) -> Result<()> {
    match fmt {
        SerializeFormat::JSON => to_json(o, path),
        SerializeFormat::MSGPACK => to_msgpack(o, path),
        SerializeFormat::YAML => to_yaml(o, path),
    }
}

/// `deserializers[fmt](path)`.
pub fn deserialize(fmt: SerializeFormat, path: impl AsRef<Path>) -> Result<Value> {
    match fmt {
        SerializeFormat::JSON => from_json(path),
        SerializeFormat::MSGPACK => from_msgpack(path),
        SerializeFormat::YAML => from_yaml(path),
    }
}
