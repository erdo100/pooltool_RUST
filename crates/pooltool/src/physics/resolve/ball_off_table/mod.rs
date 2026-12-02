//! Port of pooltool/physics/resolve/ball_off_table/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The ball-off-table slot of the resolver: the registry of models and
//! [`BallOffTableStrategy`], the enum whose variants are the models in registry
//! order (CONTRACT.md 2.7, `port/types.md` C.10).

pub mod core;
pub mod freeze;

pub use self::core::{BallOffTableCollisionStrategy, CoreBallOffTableCollision};
pub use self::freeze::FreezeOffTable;
pub use crate::physics::resolve::models::BallOffTableModel;

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::serialize::{SerializeFormat, Structure, Value};

/// The models of the registry (`_ball_off_table_model_registry`) in registry
/// order: the keys of Python's `ball_off_table_models` dict.
pub fn ball_off_table_models() -> &'static [BallOffTableModel] {
    &[BallOffTableModel::FREEZE]
}

/// A ball-off-table resolver: one variant per model, in registry order (the
/// Python type of the `ball_off_table` slot is the protocol
/// `BallOffTableCollisionStrategy`).
#[derive(Debug, Clone, PartialEq)]
pub enum BallOffTableStrategy {
    /// [`FreezeOffTable`].
    Freeze(FreezeOffTable),
}

impl BallOffTableStrategy {
    /// `ball_off_table_models[model]()`: the model with every parameter at its
    /// default.
    pub fn default_for(model: BallOffTableModel) -> BallOffTableStrategy {
        match model {
            BallOffTableModel::FREEZE => BallOffTableStrategy::Freeze(FreezeOffTable::new()),
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> BallOffTableModel {
        match self {
            BallOffTableStrategy::Freeze(s) => s.model(),
        }
    }

    /// Resolves a ball-off-table collision.
    pub fn solve(&self, ball: &mut Ball) -> Result<()> {
        match self {
            BallOffTableStrategy::Freeze(s) => CoreBallOffTableCollision::solve(s, ball),
        }
    }

    /// `solve`, in place (Python's `inplace=True`; clone the ball first for
    /// `inplace=False`).
    pub fn resolve(&self, ball: &mut Ball) -> Result<()> {
        match self {
            BallOffTableStrategy::Freeze(s) => CoreBallOffTableCollision::resolve(s, ball),
        }
    }
}

/// The map of the wrapped model (see the model's own `Structure`). Reading
/// dispatches on the `model` key like `_disambiguate_model_structuring_*`
/// (`KeyError` for a missing or unknown model).
impl Structure for BallOffTableStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallOffTableStrategy::Freeze(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = match v.get("model") {
            Some(Value::Str(s)) => s.as_str(),
            _ => return Err(Error::Key("'model'".into())),
        };
        match BallOffTableModel::from_value(model) {
            Ok(BallOffTableModel::FREEZE) => Ok(BallOffTableStrategy::Freeze(
                FreezeOffTable::structure(v, fmt)?,
            )),
            Err(_) => Err(Error::Key(format!("'{model}'"))),
        }
    }
}
