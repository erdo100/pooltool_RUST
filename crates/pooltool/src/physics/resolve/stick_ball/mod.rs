//! Port of pooltool/physics/resolve/stick_ball/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The stick-ball slot of the resolver: the registry of models and
//! [`StickBallStrategy`], the enum whose variants are the models in registry
//! order (CONTRACT.md 2.7, `port/types.md` C.10).

pub mod core;
pub mod instantaneous_point;
pub mod squirt;

pub use self::core::{CoreStickBallCollision, StickBallCollisionStrategy};
pub use self::instantaneous_point::{InstantaneousPoint2D, InstantaneousPoint3D};
pub use crate::physics::resolve::models::StickBallModel;

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::objects::cue::datatypes::Cue;
use crate::physics::dimensionality::Dim;
use crate::serialize::{SerializeFormat, Structure, Value};

/// The models of the registry (`_stick_ball_model_registry`) in registry order:
/// the keys of Python's `stick_ball_models` dict.
pub fn stick_ball_models() -> &'static [StickBallModel] {
    &[
        StickBallModel::INSTANTANEOUS_POINT_2D,
        StickBallModel::INSTANTANEOUS_POINT_3D,
    ]
}

/// A stick-ball resolver: one variant per model, in registry order (the Python
/// type of the `stick_ball` slot is the protocol `StickBallCollisionStrategy`).
#[derive(Debug, Clone, PartialEq)]
pub enum StickBallStrategy {
    /// [`InstantaneousPoint2D`].
    InstantaneousPoint2D(InstantaneousPoint2D),
    /// [`InstantaneousPoint3D`].
    InstantaneousPoint3D(InstantaneousPoint3D),
}

impl StickBallStrategy {
    /// `stick_ball_models[model]()`: the model with every parameter at its
    /// default.
    pub fn default_for(model: StickBallModel) -> StickBallStrategy {
        match model {
            StickBallModel::INSTANTANEOUS_POINT_2D => {
                StickBallStrategy::InstantaneousPoint2D(InstantaneousPoint2D::default())
            }
            StickBallModel::INSTANTANEOUS_POINT_3D => {
                StickBallStrategy::InstantaneousPoint3D(InstantaneousPoint3D::default())
            }
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> StickBallModel {
        match self {
            StickBallStrategy::InstantaneousPoint2D(s) => StickBallCollisionStrategy::model(s),
            StickBallStrategy::InstantaneousPoint3D(s) => StickBallCollisionStrategy::model(s),
        }
    }

    /// The `dim` field of the wrapped strategy.
    pub fn dim(&self) -> Dim {
        match self {
            StickBallStrategy::InstantaneousPoint2D(s) => StickBallCollisionStrategy::dim(s),
            StickBallStrategy::InstantaneousPoint3D(s) => StickBallCollisionStrategy::dim(s),
        }
    }

    /// Resolves a stick-ball collision.
    pub fn solve(&self, cue: &Cue, ball: &mut Ball) -> Result<()> {
        match self {
            StickBallStrategy::InstantaneousPoint2D(s) => {
                CoreStickBallCollision::solve(s, cue, ball)
            }
            StickBallStrategy::InstantaneousPoint3D(s) => {
                CoreStickBallCollision::solve(s, cue, ball)
            }
        }
    }

    /// `solve`, in place (Python's `inplace=True`; clone the ball first for
    /// `inplace=False`).
    pub fn resolve(&self, cue: &Cue, ball: &mut Ball) -> Result<()> {
        match self {
            StickBallStrategy::InstantaneousPoint2D(s) => {
                CoreStickBallCollision::resolve(s, cue, ball)
            }
            StickBallStrategy::InstantaneousPoint3D(s) => {
                CoreStickBallCollision::resolve(s, cue, ball)
            }
        }
    }
}

/// The map of the wrapped model (see the model's own `Structure`). Reading
/// dispatches on the `model` key like `_disambiguate_model_structuring_*`
/// (`KeyError` for a missing or unknown model).
impl Structure for StickBallStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            StickBallStrategy::InstantaneousPoint2D(s) => s.unstructure(fmt),
            StickBallStrategy::InstantaneousPoint3D(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = match v.get("model") {
            Some(Value::Str(s)) => s.as_str(),
            _ => return Err(Error::Key("'model'".into())),
        };
        match StickBallModel::from_value(model) {
            Ok(StickBallModel::INSTANTANEOUS_POINT_2D) => Ok(
                StickBallStrategy::InstantaneousPoint2D(InstantaneousPoint2D::structure(v, fmt)?),
            ),
            Ok(StickBallModel::INSTANTANEOUS_POINT_3D) => Ok(
                StickBallStrategy::InstantaneousPoint3D(InstantaneousPoint3D::structure(v, fmt)?),
            ),
            Err(_) => Err(Error::Key(format!("'{model}'"))),
        }
    }
}
