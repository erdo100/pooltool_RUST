//! Port of pooltool/objects/datatypes.py
//!
//! Work package C07 (see `port/packages.md`).
//!
//! Only `NullObject` lives in the core. `Render`, the Panda3D base class of
//! the object renderers, is in `pooltool_gui::objects::datatypes` (G09).

use crate::error::Result;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// A null object: an agent that stands for nothing (the agent of events that
/// involve no ball, cushion or pocket).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NullObject {
    /// Object ID (`"dummy"` by default).
    pub id: String,
}

impl Default for NullObject {
    /// `NullObject()`: the id is `"dummy"`.
    fn default() -> Self {
        NullObject {
            id: "dummy".to_string(),
        }
    }
}

impl NullObject {
    /// `NullObject(id=id)`.
    pub fn new(id: &str) -> NullObject {
        NullObject { id: id.to_string() }
    }

    /// `copy()` (`evolve(self)`).
    pub fn copy(&self) -> NullObject {
        self.clone()
    }
}

/// `{"id": str}`; `id` may be missing on reading (default `"dummy"`).
impl Structure for NullObject {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt).field("id", &self.id).build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("NullObject", v, fmt)?;
        Ok(NullObject {
            id: f.opt("id", || "dummy".to_string())?,
        })
    }
}
