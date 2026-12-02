//! Port of pooltool/physics/resolve/ball_ball/__init__.py
//!
//! Work package C14 (see `port/packages.md`).
//!
//! Models for ball-ball collisions. The Python registry
//! `ball_ball_models: dict[BallBallModel, type[BallBallCollisionStrategy]]` is the
//! enum [`BallBallStrategy`] (one variant per model, in registry order:
//! `FrictionlessElastic`, `FrictionalMathavan`, `FrictionalInelastic2D`,
//! `FrictionalInelastic3D`; CONTRACT.md 2.7, 4.1) plus [`ball_ball_models`] and
//! [`BallBallStrategy::default_for`].

pub mod core;
pub mod friction;
pub mod frictional_inelastic;
pub mod frictional_mathavan;
pub mod frictionless_elastic;

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::BallBallModel;

pub use self::core::BallBallCollisionStrategy;
pub use self::frictional_inelastic::{FrictionalInelastic2D, FrictionalInelastic3D};
pub use self::frictional_mathavan::FrictionalMathavan;
pub use self::frictionless_elastic::FrictionlessElastic;

/// The ball-ball slot of a `Resolver`: one of the registered collision models.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BallBallStrategy {
    FrictionlessElastic(FrictionlessElastic),
    FrictionalMathavan(FrictionalMathavan),
    FrictionalInelastic2D(FrictionalInelastic2D),
    FrictionalInelastic3D(FrictionalInelastic3D),
}

impl BallBallStrategy {
    /// The registry lookup `ball_ball_models[model]()`: the model with its class
    /// defaults. Only the registered models have an entry (`FrictionalMathavan`
    /// with 1000 iterations, Alciatore friction in the frictional models).
    pub fn default_for(model: BallBallModel) -> BallBallStrategy {
        match model {
            BallBallModel::FRICTIONLESS_ELASTIC => {
                BallBallStrategy::FrictionlessElastic(FrictionlessElastic)
            }
            BallBallModel::FRICTIONAL_MATHAVAN => {
                BallBallStrategy::FrictionalMathavan(FrictionalMathavan::default())
            }
            BallBallModel::FRICTIONAL_INELASTIC_2D => {
                BallBallStrategy::FrictionalInelastic2D(FrictionalInelastic2D::default())
            }
            BallBallModel::FRICTIONAL_INELASTIC_3D => {
                BallBallStrategy::FrictionalInelastic3D(FrictionalInelastic3D::default())
            }
        }
    }

    /// Run `f` on the wrapped model.
    fn with<T>(&self, f: impl FnOnce(&dyn BallBallCollisionStrategy) -> T) -> T {
        match self {
            BallBallStrategy::FrictionlessElastic(s) => f(s),
            BallBallStrategy::FrictionalMathavan(s) => f(s),
            BallBallStrategy::FrictionalInelastic2D(s) => f(s),
            BallBallStrategy::FrictionalInelastic3D(s) => f(s),
        }
    }
}

impl BallBallCollisionStrategy for BallBallStrategy {
    fn model(&self) -> BallBallModel {
        self.with(|s| s.model())
    }

    fn dim(&self) -> Dim {
        self.with(|s| s.dim())
    }

    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        self.with(|s| s.solve(ball1, ball2))
    }
}

/// `ball_ball_models`: the registry keys in registry order. Build a strategy with
/// [`BallBallStrategy::default_for`].
pub fn ball_ball_models() -> &'static [BallBallModel] {
    &[
        BallBallModel::FRICTIONLESS_ELASTIC,
        BallBallModel::FRICTIONAL_MATHAVAN,
        BallBallModel::FRICTIONAL_INELASTIC_2D,
        BallBallModel::FRICTIONAL_INELASTIC_3D,
    ]
}
