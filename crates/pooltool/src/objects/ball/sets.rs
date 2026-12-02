//! Port of pooltool/objects/ball/sets.py
//!
//! Work package C07 (see `port/packages.md`).
//!
//! A [`BallSet`] names a directory below `<assets>/models/balls`; every `.glb`
//! file in it is a ball model, and an optional `conversion.json` maps several
//! ball ids onto one model. Python builds the module global `ballsets` when the
//! module is imported; the port reads the directory when [`ballsets`] is
//! called (CONTRACT.md 2.11), in sorted order (D7).

use std::path::PathBuf;

use crate::assets;
use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value, conversion};

/// `_expected_conversion_name`.
const EXPECTED_CONVERSION_NAME: &str = "conversion.json";

/// A ballset: the visual texture / skin that a ball is wrapped in when it is
/// rendered. It is a name that must exist as a directory below
/// `<assets>/models/balls` (`pooltool_pocket`, `generic_snooker`, `billiard`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BallSet {
    /// The name of the ballset (validated when constructed through
    /// [`BallSet::new`]).
    pub name: String,
}

impl BallSet {
    /// `BallSet(name=name)`: `ValueError` when the ballset directory is
    /// missing. Upstream's condition is `not path.exists() and not path.is_dir()`
    /// (quirk Q-O10): a regular file of that name passes, as it does here.
    pub fn new(name: &str) -> Result<BallSet> {
        let path = assets::model_dir().join("balls").join(name);
        if !path.exists() && !path.is_dir() {
            return Err(Error::Value(format!(
                "Invalid BallSet: '{name}'. {} must exist as directory",
                path.display()
            )));
        }
        Ok(BallSet {
            name: name.to_string(),
        })
    }

    /// The path of the ballset directory, which holds the ball models.
    pub fn path(&self) -> PathBuf {
        assets::model_dir().join("balls").join(&self.name)
    }

    /// `_conversion_dict`: the content of `conversion.json` (ball id to model
    /// id) if the file exists, else `{}`. Python caches it per instance; the
    /// file does not change, so reading it again gives the same map.
    pub fn _conversion_dict(&self) -> Result<IndexMap<String, String>> {
        let conversion_path = self.path().join(EXPECTED_CONVERSION_NAME);
        if conversion_path.exists() {
            return conversion().structure_from::<IndexMap<String, String>>(&conversion_path, None);
        }
        Ok(IndexMap::new())
    }

    /// The model ids of the ballset: the stems of its `*glb` files.
    ///
    /// Python returns them in file-system order (which on Windows is the
    /// sorted order, and unspecified elsewhere); the port always sorts them
    /// (quirk Q-O10, deviation D7). `shadow` is among them.
    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = match std::fs::read_dir(self.path()) {
            Ok(entries) => entries
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|file_name| file_name.ends_with("glb"))
                .map(|file_name| path_stem(&file_name).to_string())
                .collect(),
            Err(_) => Vec::new(),
        };
        ids.sort();
        ids
    }

    /// `_ensure_valid(id)`: the model id for a ball id. `ValueError` when the
    /// ballset has no model for it.
    pub fn _ensure_valid(&self, id: &str) -> Result<String> {
        let ids = self.ids();
        if ids.iter().any(|candidate| candidate == id) {
            return Ok(id.to_string());
        }

        let conversion_dict = self._conversion_dict()?;
        if let Some(model_id) = conversion_dict.get(id) {
            return Ok(model_id.clone());
        }

        Err(Error::Value(format!(
            "Ball ID '{id}' doesn't match to BallSet: {}",
            py_repr_str_list(&ids)
        )))
    }

    /// The model path used for a ball id; `ValueError` when the id does not
    /// match to the ballset.
    pub fn ball_path(&self, id: &str) -> Result<PathBuf> {
        let model_id = self._ensure_valid(id)?;
        Ok(self.path().join(format!("{model_id}.glb")))
    }
}

/// The attrs layout: `{"name": ...}`; the name validator runs when reading and
/// reports as `ClassValidationError`.
impl Structure for BallSet {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt).field("name", &self.name).build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("BallSet", v, fmt)?;
        let name: String = f.req("name")?;
        BallSet::new(&name).map_err(|e| f.validation_error(e))
    }
}

/// `ballsets`: every directory below `<assets>/models/balls` as a ballset,
/// keyed by its name, sorted by name (D7; Python's order is the file-system's
/// glob order, `billiard`, `generic_snooker`, `pooltool_pocket` on Windows).
pub fn ballsets() -> IndexMap<String, BallSet> {
    let mut names: Vec<String> = match std::fs::read_dir(assets::model_dir().join("balls")) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .map(|dir_name| path_stem(&dir_name).to_string())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();

    let mut sets = IndexMap::new();
    for name in names {
        // Python builds the dict at import time and would fail the import for
        // a name that does not validate; a stem that no longer names a
        // directory (a dotted directory name) is skipped instead.
        if let Ok(ballset) = BallSet::new(&name) {
            sets.insert(name, ballset);
        }
    }
    sets
}

/// `get_ballset(name)`: `AssertionError` for an unknown name.
pub fn get_ballset(name: &str) -> Result<BallSet> {
    let mut sets = ballsets();
    match sets.swap_remove(name) {
        Some(ballset) => Ok(ballset),
        None => Err(Error::Assertion(format!(
            "Unknown ballset name: {name}, available: {}",
            py_repr_str_list(&get_ballset_names())
        ))),
    }
}

/// `get_ballset_names()`: the available ballset names, sorted.
pub fn get_ballset_names() -> Vec<String> {
    ballsets().into_keys().collect()
}

/// `Path(name).stem`: the name without its last suffix. A leading or trailing
/// dot does not start a suffix.
fn path_stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => &name[..i],
        _ => name,
    }
}

/// `repr(str)` of CPython (`unicode_repr`).
fn py_repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {
                let code = c as u32;
                if code < 0x100 {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code < 0x10000 {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `repr(list_of_str)`, as in `f"{names}"`.
fn py_repr_str_list(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|s| py_repr_str(s)).collect();
    format!("[{}]", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_stem_follows_pathlib() {
        assert_eq!(path_stem("red.glb"), "red");
        assert_eq!(path_stem("a.b.glb"), "a.b");
        assert_eq!(path_stem("xglb"), "xglb");
        assert_eq!(path_stem(".glb"), ".glb");
        assert_eq!(path_stem("end."), "end.");
    }

    #[test]
    fn repr_of_strings_picks_python_quotes() {
        assert_eq!(py_repr_str("cue"), "'cue'");
        assert_eq!(py_repr_str("it's"), "\"it's\"");
        assert_eq!(py_repr_str("a\"b'c"), "'a\"b\\'c'");
        assert_eq!(py_repr_str("a\\b\n"), "'a\\\\b\\n'");
        assert_eq!(
            py_repr_str_list(&["1".to_string(), "cue".to_string()]),
            "['1', 'cue']"
        );
    }
}
