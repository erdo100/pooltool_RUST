//! Port of pooltool/serialize/convert.py
//!
//! Work package C03 (see `port/packages.md`).
//!
//! Python's `Convert` holds one cattrs converter per format and lets modules
//! register hooks on all of them. In the port the converters are the
//! [`Structure`] implementations of the types themselves (CONTRACT.md 6), so
//! `Convert` is a unit struct: [`crate::serialize::conversion()`] returns the
//! one global instance, and the `register_*_hook*` methods have no counterpart
//! (every hook of upstream is part of the `Structure` impl of its type).

use std::path::Path;

use crate::error::{Error, Result};
use crate::serialize::serializers::{SerializeFormat, deserialize, serialize};
use crate::serialize::{Structure, Value};

/// `pooltool.serialize.convert.Convert`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Convert;

impl Convert {
    /// `converters[fmt].unstructure(obj)`.
    pub fn unstructure<T: Structure>(&self, obj: &T, fmt: SerializeFormat) -> Value {
        obj.unstructure(fmt)
    }

    /// `converters[fmt].structure(v, cl)`.
    pub fn structure<T: Structure>(&self, v: &Value, fmt: SerializeFormat) -> Result<T> {
        T::structure(v, fmt)
    }

    /// `unstructure_to(obj, path, fmt=None)`: the format is `fmt` or taken
    /// from the file extension.
    pub fn unstructure_to<T: Structure>(
        &self,
        obj: &T,
        path: impl AsRef<Path>,
        fmt: Option<&str>,
    ) -> Result<()> {
        let path = path.as_ref();
        let fmt = match fmt {
            Some(f) => SerializeFormat::from_value(f)?,
            None => self._infer_ext(path)?,
        };
        serialize(fmt, &obj.unstructure(fmt), path)
    }

    /// `structure_from(path, cl, fmt=None)`. A missing file is an
    /// `AssertionError` (`assert Path(path).exists()`).
    pub fn structure_from<T: Structure>(
        &self,
        path: impl AsRef<Path>,
        fmt: Option<&str>,
    ) -> Result<T> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(Error::Assertion(String::new()));
        }
        let fmt = match fmt {
            Some(f) => SerializeFormat::from_value(f)?,
            None => self._infer_ext(path)?,
        };
        T::structure(&deserialize(fmt, path)?, fmt)
    }

    /// `_infer_ext(path)`: `Path(path).suffix.lstrip(".")` against the
    /// extensions of the formats; `ValueError` for anything else.
    pub fn _infer_ext(&self, path: impl AsRef<Path>) -> Result<SerializeFormat> {
        // `Path.suffix`: the part after the last dot of the file name, unless
        // the name starts with the dot or ends with it.
        let name = path
            .as_ref()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let suffix = match name.rfind('.') {
            Some(i) if i > 0 && i < name.len() - 1 => &name[i..],
            _ => "",
        };
        let inferred = suffix.trim_start_matches('.');
        for fmt in SerializeFormat::ALL {
            if inferred == fmt.ext() {
                return Ok(*fmt);
            }
        }
        Err(Error::Value(format!(
            "Converter object doesn't support extension: '{inferred}'"
        )))
    }
}
