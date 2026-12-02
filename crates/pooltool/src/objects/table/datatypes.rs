//! Port of pooltool/objects/table/datatypes.py
//!
//! Work package C08 (see `port/packages.md`).
//!
//! The `Table`. Upstream `__all__` re-exports the specs classes; the same
//! names are re-exported here.

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::objects::table::collection::{
    TableName, default_specs_from_game_type, default_specs_from_table_type, prebuilt_specs,
};
use crate::objects::table::components::{
    CircularCushionSegment, CushionSegments, LinearCushionSegment, Pocket,
};
use crate::objects::table::layout::{
    create_billiard_table_cushion_segments, create_pocket_table_cushion_segments,
    create_pocket_table_pockets,
};
pub use crate::objects::table::specs::{
    BilliardTableSpecs, PocketTableSpecs, SnookerTableSpecs, TableModelDescr, TableSpecs, TableType,
};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// A table.
///
/// While a table can be constructed by passing all of the following
/// initialization parameters, there are many easier ways: [`Table::prebuilt`],
/// [`Table::default`], [`Table::from_game_type`] and
/// [`Table::from_table_specs`].
///
/// Attributes:
/// - `cushion_segments`: The table's linear and circular cushion segments.
/// - `pockets`: The table's pockets.
/// - `table_type`: An Enum specifying the type of table.
/// - `model_descr`: The table model (default `None`).
/// - `height`: The height of the playing surface (measured from the ground).
///   This is just used for visualization.
/// - `lights_height`: The height of the table lights (measured from the
///   playing surface). This is just used for visualization.
///
/// Equality is attrs' (all fields; the dictionaries compare like Python
/// dicts, in any order).
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// The table's linear and circular cushion segments.
    pub cushion_segments: CushionSegments,
    /// The table's pockets.
    pub pockets: IndexMap<String, Pocket>,
    /// The type of table.
    pub table_type: TableType,
    /// The table model (`None` is the attrs default).
    pub model_descr: Option<TableModelDescr>,
    /// The height of the playing surface (default 0.708).
    pub height: f64,
    /// The height of the table lights (default 1.99).
    pub lights_height: f64,
}

impl Table {
    /// `Table(cushion_segments, pockets, table_type, model_descr=None,
    /// height=0.708, lights_height=1.99)`; `None` for an optional argument is
    /// its default.
    pub fn new(
        cushion_segments: CushionSegments,
        pockets: IndexMap<String, Pocket>,
        table_type: TableType,
        model_descr: Option<TableModelDescr>,
        height: Option<f64>,
        lights_height: Option<f64>,
    ) -> Table {
        Table {
            cushion_segments,
            pockets,
            table_type,
            model_descr,
            height: height.unwrap_or(0.708),
            lights_height: lights_height.unwrap_or(1.99),
        }
    }

    /// Set the height of all cushion segments.
    ///
    /// Args:
    /// - `height`: The new height to set for all cushion segments.
    ///
    /// Errors: `AssertionError` for a NaN height when the table has linear
    /// segments (`p1[2] == p2[2]` fails inside the rebuilt segments); the
    /// table is unchanged then.
    pub fn set_cushion_height(&mut self, height: f64) -> Result<()> {
        let mut linear: IndexMap<String, LinearCushionSegment> = IndexMap::new();
        let mut circular: IndexMap<String, CircularCushionSegment> = IndexMap::new();

        for (id, segment) in &self.cushion_segments.linear {
            let p1 = [segment.p1[0], segment.p1[1], height];
            let p2 = [segment.p2[0], segment.p2[1], height];

            // `evolve(segment, p1=p1, p2=p2)`
            linear.insert(
                id.clone(),
                LinearCushionSegment::new(
                    segment.id.clone(),
                    p1,
                    p2,
                    segment.nose_radius,
                    Some(segment.direction),
                )?,
            );
        }

        for (id, segment) in &self.cushion_segments.circular {
            let center = [segment.center[0], segment.center[1], height];

            // `evolve(segment, center=center)`
            circular.insert(
                id.clone(),
                CircularCushionSegment {
                    center,
                    ..segment.clone()
                },
            );
        }

        self.cushion_segments.linear = linear;
        self.cushion_segments.circular = circular;
        Ok(())
    }

    /// The width of the table.
    ///
    /// Warning: this assumes the table follows the layout similar to
    /// <https://ekiefl.github.io/images/pooltool/pooltool-alg/cushion_count.jpg>.
    /// Specifically, it must have the linear cushion segments with IDs `"3"`
    /// and `"12"` (`AssertionError` otherwise).
    pub fn w(&self) -> Result<f64> {
        let linear = &self.cushion_segments.linear;
        if !linear.contains_key("12") {
            return Err(Error::Assertion(String::new()));
        }
        if !linear.contains_key("3") {
            return Err(Error::Assertion(String::new()));
        }
        let x2 = linear["12"].p1[0];
        let x1 = linear["3"].p1[0];
        Ok(x2 - x1)
    }

    /// The length of the table.
    ///
    /// Warning: this assumes the table follows the layout similar to
    /// <https://ekiefl.github.io/images/pooltool/pooltool-alg/cushion_count.jpg>.
    /// Specifically, it must have the linear cushion segments with IDs `"9"`
    /// and `"18"` (`AssertionError` otherwise).
    pub fn l(&self) -> Result<f64> {
        let linear = &self.cushion_segments.linear;
        if !linear.contains_key("9") {
            return Err(Error::Assertion(String::new()));
        }
        if !linear.contains_key("18") {
            return Err(Error::Assertion(String::new()));
        }
        let y2 = linear["9"].p1[1];
        let y1 = linear["18"].p1[1];
        Ok(y2 - y1)
    }

    /// The 2D coordinates of the table's center (`(w / 2, l / 2)`).
    ///
    /// Warning: this assumes [`Table::l`] and [`Table::w`] are defined.
    pub fn center(&self) -> Result<(f64, f64)> {
        Ok((self.w()? / 2.0, self.l()? / 2.0))
    }

    /// Whether the table has linear cushions.
    pub fn has_linear_cushions(&self) -> bool {
        !self.cushion_segments.linear.is_empty()
    }

    /// Whether the table has circular cushions.
    pub fn has_circular_cushions(&self) -> bool {
        !self.cushion_segments.circular.is_empty()
    }

    /// Whether the table has pockets.
    pub fn has_pockets(&self) -> bool {
        !self.pockets.is_empty()
    }

    /// Create a copy.
    ///
    /// Delegates the copying of the cushion segments and the pockets to their
    /// `copy()` methods; everything else is immutable.
    pub fn copy(&self) -> Table {
        Table {
            cushion_segments: self.cushion_segments.copy(),
            pockets: self
                .pockets
                .iter()
                .map(|(k, v)| (k.clone(), v.copy()))
                .collect(),
            table_type: self.table_type,
            model_descr: self.model_descr.clone(),
            height: self.height,
            lights_height: self.lights_height,
        }
    }

    /// Build a table from a table specifications object.
    ///
    /// Accepted objects: [`PocketTableSpecs`], [`BilliardTableSpecs`],
    /// [`SnookerTableSpecs`] (the variants of [`TableSpecs`]; the
    /// `isinstance` assertions and the `NotImplementedError` for another table
    /// type of upstream cannot happen with the enum).
    ///
    /// Returns a table matching the specifications of the input. Errors are
    /// those of the layout functions (an `AssertionError` for specs whose jaw
    /// radii do not meet the rails).
    pub fn from_table_specs(specs: &TableSpecs) -> Result<Table> {
        let (segments, pockets) = match specs {
            TableSpecs::Billiard(s) => {
                (create_billiard_table_cushion_segments(s)?, IndexMap::new())
            }
            TableSpecs::Pocket(s) => (
                create_pocket_table_cushion_segments(s)?,
                create_pocket_table_pockets(s),
            ),
            TableSpecs::Snooker(s) => (
                create_pocket_table_cushion_segments(s)?,
                create_pocket_table_pockets(s),
            ),
        };

        Ok(Table {
            cushion_segments: segments,
            pockets,
            table_type: specs.table_type(),
            model_descr: Some(specs.model_descr().clone()),
            height: specs.height(),
            lights_height: specs.lights_height(),
        })
    }

    /// Create a default table based on name.
    pub fn prebuilt(name: TableName) -> Result<Table> {
        Table::from_table_specs(&prebuilt_specs(name))
    }

    /// Create a default table based on table type (`Table.default()` is
    /// `Table::default(TableType::POCKET)`).
    ///
    /// A default table is associated to each table type; `KeyError` for
    /// `TableType::OTHER`.
    #[allow(clippy::should_implement_trait)]
    pub fn default(table_type: TableType) -> Result<Table> {
        Table::from_table_specs(&default_specs_from_table_type(table_type)?)
    }

    /// Create a default table based on game type.
    ///
    /// A default table is associated with each game type.
    pub fn from_game_type(game_type: GameType) -> Result<Table> {
        Table::from_table_specs(&default_specs_from_game_type(game_type))
    }
}

impl Structure for Table {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("cushion_segments", &self.cushion_segments)
            .field("pockets", &self.pockets)
            .field("table_type", &self.table_type)
            .field("model_descr", &self.model_descr)
            .field("height", &self.height)
            .field("lights_height", &self.lights_height)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Table", v, fmt)?;
        Ok(Table {
            cushion_segments: f.req("cushion_segments")?,
            pockets: f.req("pockets")?,
            table_type: f.req("table_type")?,
            model_descr: f.opt("model_descr", || None)?,
            height: f.opt("height", || 0.708)?,
            lights_height: f.opt("lights_height", || 1.99)?,
        })
    }
}
