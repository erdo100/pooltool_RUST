//! Port of pooltool/physics/resolve/ball_ball/friction.py
//!
//! Work package C14 (see `port/packages.md`).
//!
//! The friction models of ball-ball collisions. Python's `Protocol`
//! `BallBallFrictionStrategy` with two implementations used through one field
//! becomes the enum [`BallBallFrictionStrategy`] (CONTRACT.md 2.7, `port/types.md`
//! C.10); the registry `ball_ball_friction_models` is [`ball_ball_friction_models`]
//! plus [`BallBallFrictionStrategy::default_for`].

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::physics::utils::tangent_surface_velocity;
use crate::ptmath::{norm3d, unit_vector};

crate::str_enum! {
    /// An Enum for different ball-ball friction models
    ///
    /// Attributes:
    /// - AVERAGE: The friction is calculated as the average of ball-ball sliding
    ///   friction of the two balls.
    /// - ALCIATORE: Friction fit curve `u_b = a + b e^{ -c v_rel }` used in David
    ///   Alciatore's TP A-14.
    pub enum BallBallFrictionModel {
        AVERAGE = "average",
        ALCIATORE = "alciatore",
    }
}

/// `math.exp(x)`: a finite argument whose result overflows raises
/// `OverflowError("math range error")` (CPython's `m_exp` wrapper); `inf`, `-inf`
/// and NaN pass through.
fn math_exp(x: f64) -> Result<f64> {
    let r = x.exp();
    if r.is_infinite() && x.is_finite() {
        return Err(Error::Overflow("math range error".into()));
    }
    Ok(r)
}

/// Friction fit curve `u_b = a + b * e^{ -c * v_rel }` used in David Alciatore's TP A-14
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlciatoreBallBallFriction {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl Default for AlciatoreBallBallFriction {
    /// `AlciatoreBallBallFriction()`: `a = 9.951e-3`, `b = 0.108`, `c = 1.088`.
    fn default() -> Self {
        AlciatoreBallBallFriction {
            a: 9.951e-3,
            b: 0.108,
            c: 1.088,
        }
    }
}

impl AlciatoreBallBallFriction {
    /// The `init=False` field `model`.
    pub fn model(&self) -> BallBallFrictionModel {
        BallBallFrictionModel::ALCIATORE
    }

    /// `calculate_friction(ball1, ball2)`: `OverflowError` when `math.exp`
    /// overflows (only for a negative `c`).
    pub fn calculate_friction(&self, ball1: &Ball, ball2: &Ball) -> Result<f64> {
        let p1 = ball1.xyz();
        let p2 = ball2.xyz();
        let delta: [f64; 3] = std::array::from_fn(|i| p2[i] - p1[i]);
        let unit_normal = unit_vector(&delta, false);
        let v1_c = tangent_surface_velocity(&ball1.state.rvw, &unit_normal, ball1.params.R);
        let neg_unit_normal = unit_normal.map(|x| -x);
        let v2_c = tangent_surface_velocity(&ball2.state.rvw, &neg_unit_normal, ball2.params.R);
        let diff: [f64; 3] = std::array::from_fn(|i| v1_c[i] - v2_c[i]);
        let relative_surface_speed = norm3d(&diff);
        Ok(self.a + self.b * math_exp(-self.c * relative_surface_speed)?)
    }
}

/// The average of the two balls' `u_b`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AverageBallBallFriction;

impl AverageBallBallFriction {
    /// The `init=False` field `model`.
    pub fn model(&self) -> BallBallFrictionModel {
        BallBallFrictionModel::AVERAGE
    }

    /// `calculate_friction(ball1, ball2)`: `(u_b1 + u_b2) / 2`.
    pub fn calculate_friction(&self, ball1: &Ball, ball2: &Ball) -> Result<f64> {
        Ok((ball1.params.u_b + ball2.params.u_b) / 2.0)
    }
}

/// The ball-ball friction slot: Python's `BallBallFrictionStrategy` protocol
/// with its two implementations, in registry order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BallBallFrictionStrategy {
    Average(AverageBallBallFriction),
    Alciatore(AlciatoreBallBallFriction),
}

impl Default for BallBallFrictionStrategy {
    /// The attrs `factory=AlciatoreBallBallFriction` of every model's `friction`.
    fn default() -> Self {
        BallBallFrictionStrategy::Alciatore(AlciatoreBallBallFriction::default())
    }
}

impl BallBallFrictionStrategy {
    /// The registry lookup `ball_ball_friction_models[model]()`: the model with
    /// its class defaults.
    pub fn default_for(model: BallBallFrictionModel) -> BallBallFrictionStrategy {
        match model {
            BallBallFrictionModel::AVERAGE => {
                BallBallFrictionStrategy::Average(AverageBallBallFriction)
            }
            BallBallFrictionModel::ALCIATORE => {
                BallBallFrictionStrategy::Alciatore(AlciatoreBallBallFriction::default())
            }
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> BallBallFrictionModel {
        match self {
            BallBallFrictionStrategy::Average(s) => s.model(),
            BallBallFrictionStrategy::Alciatore(s) => s.model(),
        }
    }

    /// This method calculates ball-ball friction.
    pub fn calculate_friction(&self, ball1: &Ball, ball2: &Ball) -> Result<f64> {
        match self {
            BallBallFrictionStrategy::Average(s) => s.calculate_friction(ball1, ball2),
            BallBallFrictionStrategy::Alciatore(s) => s.calculate_friction(ball1, ball2),
        }
    }
}

/// `ball_ball_friction_models`: the registry keys in insertion order
/// (`AVERAGE`, `ALCIATORE`). Build a strategy with
/// [`BallBallFrictionStrategy::default_for`].
pub fn ball_ball_friction_models() -> &'static [BallBallFrictionModel] {
    &[
        BallBallFrictionModel::AVERAGE,
        BallBallFrictionModel::ALCIATORE,
    ]
}
