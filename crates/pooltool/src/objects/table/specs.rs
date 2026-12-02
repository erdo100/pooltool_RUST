//! Port of pooltool/objects/table/specs.py
//!
//! Work package C08 (see `port/packages.md`).
//!
//! Table model descriptor, table type enum and the three specification
//! classes. Python's `TableSpecs` `Protocol` becomes the enum [`TableSpecs`]
//! (CONTRACT.md 2.7). The specs classes are `@define(frozen=True)`: the fields
//! are public here, and a "frozen" instance is simply a value that nobody
//! holds a `&mut` to. `table_type` is an `init=False` field upstream: it is a
//! public field whose value is fixed by `Default`, and it is not written to
//! files (the specs are not part of any file anyway).

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// A table model specifier (`@define(frozen=True) class TableModelDescr`).
///
/// Attributes:
/// - `name`: the name of the table model.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableModelDescr {
    /// The name of the table model.
    pub name: String,
}

impl TableModelDescr {
    /// `TableModelDescr(name=name)`.
    pub fn new(name: impl Into<String>) -> TableModelDescr {
        TableModelDescr { name: name.into() }
    }

    /// Get the path of the model based on PBR preference.
    ///
    /// The path is searched for in `<assets>/models/table/{name}/{name}[_pbr].glb`
    /// (upstream: `pooltool/models/table/...`; the asset root is
    /// [`crate::assets::model_dir`]). If the PBR variant is requested but
    /// doesn't exist, falls back to the non-PBR variant.
    ///
    /// Upstream returns the path in Panda3D filename syntax (`panda_path`);
    /// the port returns the plain [`PathBuf`] (`panda_path` is not ported,
    /// `port/modules.md`).
    ///
    /// Errors: `ConfigError` if the model path cannot be found from the name.
    pub fn get_path(&self, use_pbr: bool) -> Result<PathBuf> {
        self.get_path_in(&crate::assets::model_dir(), use_pbr)
    }

    /// [`TableModelDescr::get_path`] with an explicit model directory (the
    /// part of `get_path` that does not read global state; used by tests).
    pub fn get_path_in(&self, model_dir: &Path, use_pbr: bool) -> Result<PathBuf> {
        let base_path = model_dir
            .join("table")
            .join(&self.name)
            .join(format!("{}.glb", self.name));
        let pbr_path = model_dir
            .join("table")
            .join(&self.name)
            .join(format!("{}_pbr.glb", self.name));

        if use_pbr && pbr_path.exists() {
            return Ok(pbr_path);
        }

        if base_path.exists() {
            return Ok(base_path);
        }

        Err(Error::Config(format!(
            "Couldn't find table model with name: {}",
            self.name
        )))
    }

    /// `TableModelDescr.null()`: the model without any geometry.
    pub fn null() -> TableModelDescr {
        TableModelDescr::new("null")
    }
}

impl Structure for TableModelDescr {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt).field("name", &self.name).build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("TableModelDescr", v, fmt)?;
        Ok(TableModelDescr {
            name: f.req("name")?,
        })
    }
}

crate::str_enum! {
    /// An Enum describing the table type.
    ///
    /// Attributes:
    /// - `POCKET`
    /// - `BILLIARD`
    /// - `SNOOKER`
    /// - `OTHER`
    pub enum TableType {
        POCKET = "pocket",
        BILLIARD = "billiard",
        SNOOKER = "snooker",
        OTHER = "other",
    }
}
crate::str_enum_structure!(TableType);

/// Parameter specifications for a pocket table (`PocketTableSpecs`).
///
/// Default parameters match `TableName::SEVEN_FOOT_SHOWOOD`.
#[derive(Debug, Clone, PartialEq)]
pub struct PocketTableSpecs {
    /// Playing surface length (7-foot table: 78x39 in^2 playing surface).
    pub l: f64,
    /// Playing surface width.
    pub w: f64,

    /// Cushion width.
    pub cushion_width: f64,
    /// Cushion height.
    pub cushion_height: f64,
    /// Cushion nose radius.
    pub cushion_nose_radius: f64,
    /// Corner pocket width.
    pub corner_pocket_width: f64,
    /// Corner pocket angle (degrees).
    pub corner_pocket_angle: f64,
    /// Corner pocket depth.
    pub corner_pocket_depth: f64,
    /// Corner pocket radius.
    pub corner_pocket_radius: f64,
    /// Corner jaw radius.
    pub corner_jaw_radius: f64,
    /// Side pocket width.
    pub side_pocket_width: f64,
    /// Side pocket angle (degrees).
    pub side_pocket_angle: f64,
    /// Side pocket depth.
    pub side_pocket_depth: f64,
    /// Side pocket radius.
    pub side_pocket_radius: f64,
    /// Side jaw radius.
    pub side_jaw_radius: f64,

    /// For visualization.
    pub height: f64,
    /// For visualization.
    pub lights_height: f64,
    /// For visualization (default `TableModelDescr.null()`).
    pub model_descr: TableModelDescr,

    /// `init=False`, always `TableType::POCKET`.
    pub table_type: TableType,
}

impl Default for PocketTableSpecs {
    fn default() -> Self {
        PocketTableSpecs {
            // 7-foot table (78x39 in^2 playing surface)
            l: 1.9812,
            w: 1.9812 / 2.0,

            cushion_width: 2.0 * 2.54 / 100.0,
            cushion_height: 0.64 * 2.0 * 0.028575,
            cushion_nose_radius: 0.001,
            corner_pocket_width: 0.118,
            corner_pocket_angle: 5.3, // degrees
            corner_pocket_depth: 0.0417,
            corner_pocket_radius: 0.062,
            corner_jaw_radius: 0.02095,
            side_pocket_width: 0.137,
            side_pocket_angle: 7.14, // degrees
            side_pocket_depth: 0.0685,
            side_pocket_radius: 0.0645,
            side_jaw_radius: 0.00795,

            // For visualization
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::null(),

            table_type: TableType::POCKET,
        }
    }
}

/// Parameter specifications for a billiards (pocketless) table
/// (`BilliardTableSpecs`).
#[derive(Debug, Clone, PartialEq)]
pub struct BilliardTableSpecs {
    /// Playing surface length.
    pub l: f64,
    /// Playing surface width.
    pub w: f64,
    /// Cushion width.
    pub cushion_width: f64,
    /// Cushion height.
    pub cushion_height: f64,
    /// Cushion nose radius.
    pub cushion_nose_radius: f64,

    /// For visualization.
    pub height: f64,
    /// For visualization.
    pub lights_height: f64,
    /// For visualization (default `TableModelDescr.null()`).
    pub model_descr: TableModelDescr,

    /// `init=False`, always `TableType::BILLIARD`.
    pub table_type: TableType,
}

impl Default for BilliardTableSpecs {
    fn default() -> Self {
        BilliardTableSpecs {
            // https://web.archive.org/web/20130801042614/http://www.umb.org/Rules/Carom_Rules.pdf
            l: 2.84,
            w: 1.42,
            cushion_width: 2.0 * 2.54 / 100.0,
            cushion_height: 0.037,
            cushion_nose_radius: 0.001,

            // For visualization
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::null(),

            table_type: TableType::BILLIARD,
        }
    }
}

/// Parameter specifications for a snooker table (`SnookerTableSpecs`).
///
/// Upstream note: currently an identical clone of [`PocketTableSpecs`], but
/// with different defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct SnookerTableSpecs {
    /// Playing surface length. Defaults: <https://wpbsa.com/rules/>; the
    /// playing area is within the cushion faces and shall measure
    /// 11 ft 8.5 in x 5 ft 10 in (3569 mm x 1778 mm) with a tolerance on both
    /// dimensions of +/- 0.5 in (13 mm).
    pub l: f64,
    /// Playing surface width.
    pub w: f64,

    /// Cushion width.
    pub cushion_width: f64,
    /// Cushion height.
    pub cushion_height: f64,
    /// Cushion nose radius.
    pub cushion_nose_radius: f64,
    /// Corner pocket width.
    pub corner_pocket_width: f64,
    /// Corner pocket angle (degrees; an `int` `0` upstream).
    pub corner_pocket_angle: f64,
    /// Corner pocket depth.
    pub corner_pocket_depth: f64,
    /// Corner pocket radius.
    pub corner_pocket_radius: f64,
    /// Corner jaw radius.
    pub corner_jaw_radius: f64,
    /// Side pocket width.
    pub side_pocket_width: f64,
    /// Side pocket angle (degrees; an `int` `0` upstream).
    pub side_pocket_angle: f64,
    /// Side pocket depth.
    pub side_pocket_depth: f64,
    /// Side pocket radius.
    pub side_pocket_radius: f64,
    /// Side jaw radius.
    pub side_jaw_radius: f64,

    /// For visualization.
    pub height: f64,
    /// For visualization.
    pub lights_height: f64,
    /// For visualization (default `TableModelDescr.null()`).
    pub model_descr: TableModelDescr,

    /// `init=False`, always `TableType::SNOOKER`.
    pub table_type: TableType,
}

impl Default for SnookerTableSpecs {
    fn default() -> Self {
        SnookerTableSpecs {
            l: 3.5445,
            w: 1.7465,

            cushion_width: 1.55 * 25.4 / 1000.0,
            cushion_height: 0.028,
            cushion_nose_radius: 0.001,
            corner_pocket_width: 0.083,
            corner_pocket_angle: 0.0,
            corner_pocket_depth: 0.036,
            corner_pocket_radius: 4.0 * 25.4 / 1000.0,
            corner_jaw_radius: 4.0 * 25.4 / 1000.0,
            side_pocket_width: 0.087,
            side_pocket_angle: 0.0,
            side_pocket_depth: 0.95 * 25.4 / 1000.0,
            side_pocket_radius: 1.68 * 25.4 / 1000.0,
            side_jaw_radius: 2.5 * 25.4 / 1000.0,

            // For visualization
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::null(),

            table_type: TableType::SNOOKER,
        }
    }
}

/// Python's `TableSpecs` protocol: anything with `table_type`, `height`,
/// `lights_height` and `model_descr`. The three implementations are the
/// variants.
#[derive(Debug, Clone, PartialEq)]
pub enum TableSpecs {
    /// [`PocketTableSpecs`].
    Pocket(PocketTableSpecs),
    /// [`BilliardTableSpecs`].
    Billiard(BilliardTableSpecs),
    /// [`SnookerTableSpecs`].
    Snooker(SnookerTableSpecs),
}

impl TableSpecs {
    /// `specs.table_type`.
    pub fn table_type(&self) -> TableType {
        match self {
            TableSpecs::Pocket(s) => s.table_type,
            TableSpecs::Billiard(s) => s.table_type,
            TableSpecs::Snooker(s) => s.table_type,
        }
    }

    /// `specs.height`.
    pub fn height(&self) -> f64 {
        match self {
            TableSpecs::Pocket(s) => s.height,
            TableSpecs::Billiard(s) => s.height,
            TableSpecs::Snooker(s) => s.height,
        }
    }

    /// `specs.lights_height`.
    pub fn lights_height(&self) -> f64 {
        match self {
            TableSpecs::Pocket(s) => s.lights_height,
            TableSpecs::Billiard(s) => s.lights_height,
            TableSpecs::Snooker(s) => s.lights_height,
        }
    }

    /// `specs.model_descr`.
    pub fn model_descr(&self) -> &TableModelDescr {
        match self {
            TableSpecs::Pocket(s) => &s.model_descr,
            TableSpecs::Billiard(s) => &s.model_descr,
            TableSpecs::Snooker(s) => &s.model_descr,
        }
    }
}

impl From<PocketTableSpecs> for TableSpecs {
    fn from(s: PocketTableSpecs) -> Self {
        TableSpecs::Pocket(s)
    }
}

impl From<BilliardTableSpecs> for TableSpecs {
    fn from(s: BilliardTableSpecs) -> Self {
        TableSpecs::Billiard(s)
    }
}

impl From<SnookerTableSpecs> for TableSpecs {
    fn from(s: SnookerTableSpecs) -> Self {
        TableSpecs::Snooker(s)
    }
}
