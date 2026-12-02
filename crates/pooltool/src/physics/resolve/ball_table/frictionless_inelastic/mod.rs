//! Port of pooltool/physics/resolve/ball_table/frictionless_inelastic/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! A frictionless, inelastic ball-table collision. Only the z-component of the
//! velocity changes; the model has the `min_bounce_height` cut-off against the
//! dichotomy paradox. `solve` runs on `np.float64` values (`rvw[1, 2]`), so a
//! zero `g` gives an infinite bounce height instead of an exception.

use crate::constants::MotionState;
use crate::error::Result;
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::physics::resolve::ball_table::core::{
    CoreBallTableCollision, bounce_height_np, non_negative_vz_error,
};
use crate::physics::resolve::models::BallTableModel;
use crate::physics::utils::final_ball_motion_state;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// The outgoing z-velocity of a bounce: `-vz0 * e_t`.
///
/// Errors: `ValueError` unless `vz0 < 0` (NaN passes: `nan >= 0` is false).
pub fn _resolve_ball_table(vz0: f64, e_t: f64) -> Result<f64> {
    if vz0 >= 0.0 {
        return Err(non_negative_vz_error());
    }

    Ok(-vz0 * e_t)
}

/// A frictionless, inelastic collision.
///
/// The ball bounces on the table with a coefficient of restitution. There is no
/// influence of friction, so only the z-component of the velocity is affected.
///
/// To avoid infinite bouncing (the dichotomy paradox), the projected bounce height
/// is calculated; if it is less than `min_bounce_height`, the z-component of the
/// velocity is zeroed and the outgoing ball state is set accordingly.
#[derive(Debug, Clone, PartialEq)]
pub struct FrictionlessInelasticTable {
    /// Bounces lower than this (metres) are cut to zero velocity.
    pub min_bounce_height: f64,
}

impl Default for FrictionlessInelasticTable {
    /// `FrictionlessInelasticTable()`: `min_bounce_height=0.005`.
    fn default() -> Self {
        FrictionlessInelasticTable {
            min_bounce_height: 0.005,
        }
    }
}

impl FrictionlessInelasticTable {
    /// `FrictionlessInelasticTable(min_bounce_height)`.
    pub fn new(min_bounce_height: f64) -> Self {
        FrictionlessInelasticTable { min_bounce_height }
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> BallTableModel {
        BallTableModel::FRICTIONLESS_INELASTIC
    }
}

impl CoreBallTableCollision for FrictionlessInelasticTable {
    /// Resolves the collision. The new state has `t = 0` (`BallState(rvw, s)`).
    fn solve(&self, ball: &mut Ball) -> Result<()> {
        let mut vz = _resolve_ball_table(ball.state.rvw[1][2], ball.params.e_t)?;

        if bounce_height_np(vz, ball.params.g) < self.min_bounce_height {
            vz = 0.0;
        }

        ball.state.rvw[1][2] = vz;

        let state: MotionState = final_ball_motion_state(&ball.state.rvw, ball.params.R);

        ball.state = BallState::new(ball.state.rvw, state, 0.0);

        Ok(())
    }
}

/// `{"min_bounce_height": .., "model": ..}` (`model` is `init=False`, written
/// by the resolver YAML hooks, ignored when reading).
impl Structure for FrictionlessInelasticTable {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("min_bounce_height", &self.min_bounce_height)
            .raw("model", Value::Str(self.model().value().to_string()))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("FrictionlessInelasticTable", v, fmt)?;
        Ok(FrictionlessInelasticTable {
            min_bounce_height: f.opt("min_bounce_height", || 0.005)?,
        })
    }
}
