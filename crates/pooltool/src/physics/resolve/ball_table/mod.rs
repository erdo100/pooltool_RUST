//! Port of pooltool/physics/resolve/ball_table/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The ball-table slot of the resolver: the registry of models and
//! [`BallTableStrategy`], the enum whose variants are the models in registry
//! order (CONTRACT.md 2.7, `port/types.md` C.10).

pub mod core;
pub mod frictional_inelastic;
pub mod frictionless_inelastic;

pub use self::core::{BallTableCollisionStrategy, CoreBallTableCollision};
pub use self::frictional_inelastic::FrictionalInelasticTable;
pub use self::frictionless_inelastic::FrictionlessInelasticTable;
pub use crate::physics::resolve::models::BallTableModel;

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::serialize::{SerializeFormat, Structure, Value};

/// The models of the registry (`_ball_table_model_registry`) in registry order:
/// the keys of Python's `ball_table_models` dict.
pub fn ball_table_models() -> &'static [BallTableModel] {
    &[
        BallTableModel::FRICTIONLESS_INELASTIC,
        BallTableModel::FRICTIONAL_INELASTIC,
    ]
}

/// A ball-table resolver: one variant per model, in registry order (the Python
/// type of the `ball_table` slot is the protocol
/// `BallTableCollisionStrategy`).
#[derive(Debug, Clone, PartialEq)]
pub enum BallTableStrategy {
    /// [`FrictionlessInelasticTable`].
    FrictionlessInelastic(FrictionlessInelasticTable),
    /// [`FrictionalInelasticTable`].
    FrictionalInelastic(FrictionalInelasticTable),
}

impl BallTableStrategy {
    /// `ball_table_models[model]()`: the model with every parameter at its
    /// default.
    pub fn default_for(model: BallTableModel) -> BallTableStrategy {
        match model {
            BallTableModel::FRICTIONLESS_INELASTIC => {
                BallTableStrategy::FrictionlessInelastic(FrictionlessInelasticTable::default())
            }
            BallTableModel::FRICTIONAL_INELASTIC => {
                BallTableStrategy::FrictionalInelastic(FrictionalInelasticTable::default())
            }
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> BallTableModel {
        match self {
            BallTableStrategy::FrictionlessInelastic(s) => s.model(),
            BallTableStrategy::FrictionalInelastic(s) => s.model(),
        }
    }

    /// Translate the ball so its height is exactly its radius.
    pub fn make_kiss(&self, ball: &mut Ball) {
        match self {
            BallTableStrategy::FrictionlessInelastic(s) => {
                CoreBallTableCollision::make_kiss(s, ball)
            }
            BallTableStrategy::FrictionalInelastic(s) => CoreBallTableCollision::make_kiss(s, ball),
        }
    }

    /// Resolves a ball-table collision (the ball must be at height `R`).
    pub fn solve(&self, ball: &mut Ball) -> Result<()> {
        match self {
            BallTableStrategy::FrictionlessInelastic(s) => CoreBallTableCollision::solve(s, ball),
            BallTableStrategy::FrictionalInelastic(s) => CoreBallTableCollision::solve(s, ball),
        }
    }

    /// `make_kiss`, then `solve`, in place (Python's `inplace=True`; clone the
    /// ball first for `inplace=False`).
    pub fn resolve(&self, ball: &mut Ball) -> Result<()> {
        match self {
            BallTableStrategy::FrictionlessInelastic(s) => CoreBallTableCollision::resolve(s, ball),
            BallTableStrategy::FrictionalInelastic(s) => CoreBallTableCollision::resolve(s, ball),
        }
    }
}

/// The map of the wrapped model (see the model's own `Structure`). Reading
/// dispatches on the `model` key like `_disambiguate_model_structuring_*`
/// (`KeyError` for a missing or unknown model).
impl Structure for BallTableStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallTableStrategy::FrictionlessInelastic(s) => s.unstructure(fmt),
            BallTableStrategy::FrictionalInelastic(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = match v.get("model") {
            Some(Value::Str(s)) => s.as_str(),
            _ => return Err(Error::Key("'model'".into())),
        };
        match BallTableModel::from_value(model) {
            Ok(BallTableModel::FRICTIONLESS_INELASTIC) => {
                Ok(BallTableStrategy::FrictionlessInelastic(
                    FrictionlessInelasticTable::structure(v, fmt)?,
                ))
            }
            Ok(BallTableModel::FRICTIONAL_INELASTIC) => Ok(BallTableStrategy::FrictionalInelastic(
                FrictionalInelasticTable::structure(v, fmt)?,
            )),
            Err(_) => Err(Error::Key(format!("'{model}'"))),
        }
    }
}
