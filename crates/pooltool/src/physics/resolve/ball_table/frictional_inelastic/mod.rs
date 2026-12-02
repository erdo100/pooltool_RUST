//! Port of pooltool/physics/resolve/ball_table/frictional_inelastic/__init__.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! A frictional, inelastic ball-table collision (landing). `_resolve_ball_table`
//! is numba-compiled upstream, so:
//!
//! * a scalar division by zero raises (`2.5 / R` in the slip branch returns
//!   `Err(ZeroDivision)` for `R == 0`); array divisions (`cross(..)[:2] / R`)
//!   give inf or NaN silently (CONTRACT.md 5.1);
//! * every array expression is evaluated element by element, left to right.
//!
//! Reference: <https://billiards.colostate.edu/technical_proofs/new/TP_A-14.pdf>

use crate::constants::{self, MotionState};
use crate::error::Result;
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::physics::resolve::ball_table::core::{
    CoreBallTableCollision, bounce_height_np, non_negative_vz_error,
};
use crate::physics::resolve::models::BallTableModel;
use crate::physics::utils::{final_ball_motion_state, scalar_div, surface_velocity};
use crate::ptmath::utils::{cross, norm3d, squared_norm3d, unit_vector};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// The kinematic state after a landing with friction coefficient `u` and
/// restitution `e`.
///
/// `rvw` is the state before the collision (a copy is returned; Python mutates
/// the array it is given, which every caller has copied already).
///
/// Errors: `ValueError` unless the z-velocity is negative; `ZeroDivisionError`
/// for `R == 0` in the slip branch.
pub fn _resolve_ball_table(rvw: [[f64; 3]; 3], R: f64, u: f64, e: f64) -> Result<[[f64; 3]; 3]> {
    let mut rvw = rvw;
    // `rvw_i = rvw.copy()`, with `v_i` and `w_i` as views of its rows 1 and 2
    let mut rvw_i = rvw;
    if rvw_i[1][2] >= 0.0 {
        return Err(non_negative_vz_error());
    }

    let unit_z: [f64; 3] = [0.0, 0.0, 1.0];

    let d_v_perpendicular_magnitude = (1.0 + e) * -rvw_i[1][2];
    let d_v_perpendicular = unit_z.map(|z| d_v_perpendicular_magnitude * z);

    rvw_i[1][2] = 0.0;

    let neg_unit_z = unit_z.map(|z| -z);
    let v_c_i = surface_velocity(&rvw_i, &neg_unit_z, R);
    // `const.EPS**2` in numba: x * x
    let has_relative_velocity = squared_norm3d(&v_c_i) > constants::EPS * constants::EPS;

    let v_i = rvw_i[1];
    let w_i = rvw_i[2];

    let (v_hat_c_i, d_v_parallel_slip) = if has_relative_velocity {
        let v_hat_c_i = unit_vector(&v_c_i, false);
        let slip: [f64; 3] =
            std::array::from_fn(|i| u * d_v_perpendicular_magnitude * -v_hat_c_i[i]);
        (v_hat_c_i, slip)
    } else {
        ([0.0; 3], [0.0; 3])
    };

    let rc = cross(&w_i, &unit_z);
    let d_v_parallel_no_slip: [f64; 3] =
        std::array::from_fn(|i| (2.0 / 7.0) * (R * rc[i] - v_i[i]));

    if !has_relative_velocity
        || squared_norm3d(&d_v_parallel_no_slip) <= squared_norm3d(&d_v_parallel_slip)
    {
        rvw[1] =
            std::array::from_fn(|i| (rvw[1][i] + d_v_perpendicular[i]) + d_v_parallel_no_slip[i]);
        // The contact impulse acts at -R*z and has no moment about z: only the
        // horizontal spin is brought to rolling, w_z is unchanged.
        let c = cross(&unit_z, &v_i);
        for i in 0..2 {
            rvw[2][i] += (5.0 / 7.0) * (-w_i[i] + c[i] / R);
        }
    } else {
        rvw[1] = std::array::from_fn(|i| (rvw[1][i] + d_v_perpendicular[i]) + d_v_parallel_slip[i]);
        let k = scalar_div(2.5, R)?;
        let kn = k * norm3d(&d_v_parallel_slip);
        let c = cross(&unit_z, &v_hat_c_i);
        rvw[2] = std::array::from_fn(|i| rvw[2][i] + kn * c[i]);
    }

    Ok(rvw)
}

/// A frictional, inelastic ball-table collision.
///
/// Reference: <https://billiards.colostate.edu/technical_proofs/new/TP_A-14.pdf>
#[derive(Debug, Clone, PartialEq)]
pub struct FrictionalInelasticTable {
    /// Bounces lower than this (metres) are cut to zero velocity.
    pub min_bounce_height: f64,
}

impl Default for FrictionalInelasticTable {
    /// `FrictionalInelasticTable()`: `min_bounce_height=0.005`.
    fn default() -> Self {
        FrictionalInelasticTable {
            min_bounce_height: 0.005,
        }
    }
}

impl FrictionalInelasticTable {
    /// `FrictionalInelasticTable(min_bounce_height)`.
    pub fn new(min_bounce_height: f64) -> Self {
        FrictionalInelasticTable { min_bounce_height }
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> BallTableModel {
        BallTableModel::FRICTIONAL_INELASTIC
    }
}

impl CoreBallTableCollision for FrictionalInelasticTable {
    /// Resolves the collision. The new state has `t = 0` (`BallState(rvw, s)`).
    fn solve(&self, ball: &mut Ball) -> Result<()> {
        let mut rvw = _resolve_ball_table(
            ball.state.rvw,
            ball.params.R,
            ball.params.u_s,
            ball.params.e_t,
        )?;

        if bounce_height_np(rvw[1][2], ball.params.g) < self.min_bounce_height {
            rvw[1][2] = 0.0;
        }

        let state: MotionState = final_ball_motion_state(&rvw, ball.params.R);

        ball.state = BallState::new(rvw, state, 0.0);

        Ok(())
    }
}

/// `{"min_bounce_height": .., "model": ..}` (`model` is `init=False`, written
/// by the resolver YAML hooks, ignored when reading).
impl Structure for FrictionalInelasticTable {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("min_bounce_height", &self.min_bounce_height)
            .raw("model", Value::Str(self.model().value().to_string()))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("FrictionalInelasticTable", v, fmt)?;
        Ok(FrictionalInelasticTable {
            min_bounce_height: f.opt("min_bounce_height", || 0.005)?,
        })
    }
}
