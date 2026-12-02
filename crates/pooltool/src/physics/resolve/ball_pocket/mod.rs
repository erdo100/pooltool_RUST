//! Port of pooltool/physics/resolve/ball_pocket/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! Defining and handling ball pocket collisions.
//!
//! Note: if this module is ever extended to support multiple treatments for ball
//! pocket collisions, expand this file into a file structure modelled after
//! `../ball_ball` or `../ball_cushion`.
//!
//! The Python `Protocol` `BallPocketStrategy` is the slot enum
//! [`BallPocketStrategy`] here (CONTRACT.md 2.7, `port/types.md` C.10).
//! `resolve` changes the ball and the pocket in place (CONTRACT.md 2.8): clone
//! both first for `inplace=False`.

use crate::constants;
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::objects::table::components::Pocket;
use crate::physics::dimensionality::Dim;
pub use crate::physics::resolve::models::BallPocketModel;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// The canonical ball-pocket "collision": the ball is placed at the pocket
/// center (`z = -pocket.depth`), stripped of all motion, marked pocketed, and
/// its id added to the pocket.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanonicalBallPocket {}

impl CanonicalBallPocket {
    /// `CanonicalBallPocket()`.
    pub fn new() -> Self {
        CanonicalBallPocket {}
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> BallPocketModel {
        BallPocketModel::CANONICAL
    }

    /// The `dim` field (`init=False`).
    pub fn dim(&self) -> Dim {
        Dim::BOTH
    }

    /// Resolve a ball-pocket collision. The new state has `t = 0`
    /// (`BallState(rvw, const.pocketed)`).
    pub fn resolve(&self, ball: &mut Ball, pocket: &mut Pocket) {
        // Ball is placed at the pocket center
        let rvw = [
            [pocket.a(), pocket.b(), -pocket.depth],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ];

        ball.state = BallState::new(rvw, constants::POCKETED, 0.0);
        pocket.add(&ball.id);
    }
}

/// `{"model": "canonical", "dim": "both"}` (`model` and `dim` are `init=False`,
/// written by the resolver YAML hooks, ignored when reading).
impl Structure for CanonicalBallPocket {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .raw("model", Value::Str(self.model().value().to_string()))
            .raw("dim", Value::Str(self.dim().value().to_string()))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        Fields::new("CanonicalBallPocket", v, fmt)?;
        Ok(CanonicalBallPocket {})
    }
}

/// The models of the registry (`_ball_pocket_model_registry`) in registry
/// order: the keys of Python's `ball_pocket_models` dict.
pub fn ball_pocket_models() -> &'static [BallPocketModel] {
    &[BallPocketModel::CANONICAL]
}

/// A ball-pocket resolver: one variant per model, in registry order (Python's
/// protocol `BallPocketStrategy`).
#[derive(Debug, Clone, PartialEq)]
pub enum BallPocketStrategy {
    /// [`CanonicalBallPocket`].
    Canonical(CanonicalBallPocket),
}

impl BallPocketStrategy {
    /// `ball_pocket_models[model]()`: the model with every parameter at its
    /// default.
    pub fn default_for(model: BallPocketModel) -> BallPocketStrategy {
        match model {
            BallPocketModel::CANONICAL => BallPocketStrategy::Canonical(CanonicalBallPocket::new()),
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> BallPocketModel {
        match self {
            BallPocketStrategy::Canonical(s) => s.model(),
        }
    }

    /// The `dim` field of the wrapped strategy.
    pub fn dim(&self) -> Dim {
        match self {
            BallPocketStrategy::Canonical(s) => s.dim(),
        }
    }

    /// Resolve a ball-pocket collision, in place.
    pub fn resolve(&self, ball: &mut Ball, pocket: &mut Pocket) {
        match self {
            BallPocketStrategy::Canonical(s) => s.resolve(ball, pocket),
        }
    }
}

/// The map of the wrapped model (see the model's own `Structure`). Reading
/// dispatches on the `model` key like `_disambiguate_model_structuring_*`
/// (`KeyError` for a missing or unknown model).
impl Structure for BallPocketStrategy {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            BallPocketStrategy::Canonical(s) => s.unstructure(fmt),
        }
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let model = match v.get("model") {
            Some(Value::Str(s)) => s.as_str(),
            _ => return Err(Error::Key("'model'".into())),
        };
        match BallPocketModel::from_value(model) {
            Ok(BallPocketModel::CANONICAL) => Ok(BallPocketStrategy::Canonical(
                CanonicalBallPocket::structure(v, fmt)?,
            )),
            Err(_) => Err(Error::Key(format!("'{model}'"))),
        }
    }
}
