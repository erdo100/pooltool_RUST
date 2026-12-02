//! Port of pooltool/objects/table/collection.py
//!
//! Work package C08 (see `port/packages.md`).
//!
//! The named, prebuilt table specifications and the default table of each
//! table type and game type.

use std::sync::LazyLock;

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::objects::table::specs::{
    BilliardTableSpecs, PocketTableSpecs, SnookerTableSpecs, TableModelDescr, TableSpecs,
    TableType,
};

crate::str_enum! {
    /// An Enum specifying table names.
    ///
    /// Attributes:
    /// - `SEVEN_FOOT_SHOWOOD`
    /// - `SNOOKER_GENERIC`
    /// - `BILLIARD_WIP`
    /// - `SUMTOTHREE_WIP`
    pub enum TableName {
        SEVEN_FOOT_SHOWOOD = "7 Ft Showood",
        SNOOKER_GENERIC = "Generic Snooker",
        BILLIARD_WIP = "Billiard (work in progress)",
        SUMTOTHREE_WIP = "Sum to Three (work in progress)",
    }
}
crate::str_enum_structure!(TableName);

/// `TABLE_SPECS: dict[TableName, TableSpecs]`, in upstream's insertion order.
///
/// Upstream quirk (Q-O12): the snooker entry differs from
/// `SnookerTableSpecs()` (it uses the 3569 mm x 1778 mm dimensions);
/// `BILLIARD_WIP` and `SUMTOTHREE_WIP` are identical.
pub static TABLE_SPECS: LazyLock<IndexMap<TableName, TableSpecs>> = LazyLock::new(|| {
    let mut specs = IndexMap::new();
    specs.insert(
        TableName::SEVEN_FOOT_SHOWOOD,
        TableSpecs::Pocket(PocketTableSpecs {
            l: 1.9812,
            w: 1.9812 / 2.0,
            cushion_width: 2.0 * 2.54 / 100.0,
            cushion_height: 0.64 * 2.0 * 0.028575,
            corner_pocket_width: 0.118,
            corner_pocket_angle: 5.3,
            corner_pocket_depth: 0.0417,
            corner_pocket_radius: 0.062,
            corner_jaw_radius: 0.02095,
            side_pocket_width: 0.137,
            side_pocket_angle: 7.14,
            side_pocket_depth: 0.0685,
            side_pocket_radius: 0.0645,
            side_jaw_radius: 0.00795,
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::new("seven_foot_showood"),
            ..PocketTableSpecs::default()
        }),
    );
    specs.insert(
        TableName::SNOOKER_GENERIC,
        TableSpecs::Snooker(SnookerTableSpecs {
            l: 3.569,
            w: 1.778,
            cushion_width: 47.63 / 1000.0,
            cushion_height: 0.039,
            corner_pocket_width: 80.14 / 1000.0,
            corner_pocket_angle: 0.0,
            corner_pocket_depth: 67.35 / 1000.0,
            corner_pocket_radius: 88.9 / 1000.0,
            corner_jaw_radius: 88.90 / 1000.0,
            side_pocket_width: 84.57 / 1000.0,
            side_pocket_angle: 0.0,
            side_pocket_depth: 51.59 / 1000.0,
            side_pocket_radius: 53.19 / 1000.0,
            side_jaw_radius: 66.90 / 1000.0,
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::new("snooker_generic"),
            ..SnookerTableSpecs::default()
        }),
    );
    // https://web.archive.org/web/20130801042614/http://www.umb.org/Rules/Carom_Rules.pdf
    specs.insert(
        TableName::BILLIARD_WIP,
        TableSpecs::Billiard(BilliardTableSpecs {
            l: 2.84,
            w: 2.84 / 2.0,
            cushion_width: 2.0 * 2.54 / 100.0,
            cushion_height: 0.037,
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::null(),
            ..BilliardTableSpecs::default()
        }),
    );
    specs.insert(
        TableName::SUMTOTHREE_WIP,
        TableSpecs::Billiard(BilliardTableSpecs {
            l: 2.84,
            w: 2.84 / 2.0,
            cushion_width: 2.0 * 2.54 / 100.0,
            cushion_height: 0.037,
            height: 0.708,
            lights_height: 1.99,
            model_descr: TableModelDescr::null(),
            ..BilliardTableSpecs::default()
        }),
    );
    specs
});

/// `_default_table_type_map` as a lookup: the table name that is the default
/// of a table type. `TableType::OTHER` is missing upstream: `KeyError`.
#[doc(hidden)]
pub fn _default_table_type_map(table_type: TableType) -> Result<TableName> {
    match table_type {
        TableType::POCKET => Ok(TableName::SEVEN_FOOT_SHOWOOD),
        TableType::SNOOKER => Ok(TableName::SNOOKER_GENERIC),
        TableType::BILLIARD => Ok(TableName::BILLIARD_WIP),
        // `str(KeyError(member))` is `repr(member)`.
        TableType::OTHER => Err(Error::Key("<TableType.OTHER: 'other'>".to_string())),
    }
}

/// `_default_game_type_map` as a lookup: the table name that is the default
/// of a game type (every game type has one).
#[doc(hidden)]
pub fn _default_game_type_map(game_type: GameType) -> TableName {
    match game_type {
        GameType::EIGHTBALL => TableName::SEVEN_FOOT_SHOWOOD,
        GameType::NINEBALL => TableName::SEVEN_FOOT_SHOWOOD,
        GameType::SNOOKER => TableName::SNOOKER_GENERIC,
        GameType::THREECUSHION => TableName::BILLIARD_WIP,
        GameType::SUMTOTHREE => TableName::SUMTOTHREE_WIP,
    }
}

/// `default_specs_from_table_type(table_type)`: `KeyError` for
/// `TableType::OTHER`.
pub fn default_specs_from_table_type(table_type: TableType) -> Result<TableSpecs> {
    Ok(prebuilt_specs(_default_table_type_map(table_type)?))
}

/// `default_specs_from_game_type(game_type)`.
pub fn default_specs_from_game_type(game_type: GameType) -> TableSpecs {
    prebuilt_specs(_default_game_type_map(game_type))
}

/// `prebuilt_specs(name)`: `TABLE_SPECS[name]` (a clone of the shared,
/// immutable upstream object).
pub fn prebuilt_specs(name: TableName) -> TableSpecs {
    TABLE_SPECS[&name].clone()
}
