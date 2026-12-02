//! Port of pooltool/physics/resolve/ball_ball/frictionless_elastic/__init__.py
//!
//! Work package C14 (see `port/packages.md`).

use crate::error::Result;
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_ball::core::BallBallCollisionStrategy;
use crate::physics::resolve::models::BallBallModel;
use crate::physics::utils::final_ball_motion_state;
use crate::ptmath::{angle, coordinate_rotation, norm3d, unit_vector};

/// Upstream's `_resolve_ball_ball(rvw1, rvw2, R)`; `R` is unused there as well.
///
/// Takes the two `rvw` matrices by value (Python mutates the arrays it is given;
/// the callers pass copies) and returns them with the new velocities. The spin
/// rows stay as they were.
pub fn _resolve_ball_ball(
    mut rvw1: [[f64; 3]; 3],
    mut rvw2: [[f64; 3]; 3],
    _R: f64,
) -> ([[f64; 3]; 3], [[f64; 3]; 3]) {
    let r1 = rvw1[0];
    let r2 = rvw2[0];
    let v1 = rvw1[1];
    let v2 = rvw2[1];

    let delta: [f64; 3] = std::array::from_fn(|i| r2[i] - r1[i]);
    let n = unit_vector(&delta, false);
    let t = coordinate_rotation(&n, std::f64::consts::PI / 2.0);

    let v_rel: [f64; 3] = std::array::from_fn(|i| v1[i] - v2[i]);
    let v_mag = norm3d(&v_rel);

    let beta = angle(&v_rel, &n);

    let sin_beta = beta.sin();
    let cos_beta = beta.cos();
    // `t * v_mag * np.sin(beta) + v2` and `n * v_mag * np.cos(beta) + v2`.
    rvw1[1] = std::array::from_fn(|i| t[i] * v_mag * sin_beta + v2[i]);
    rvw2[1] = std::array::from_fn(|i| n[i] * v_mag * cos_beta + v2[i]);

    (rvw1, rvw2)
}

/// A frictionless, instantaneous, elastic, equal mass collision resolver.
///
/// This is as simple as it gets.
///
/// See Also:
/// - This physics of this model is blogged about at
///   <https://ekiefl.github.io/2020/04/24/pooltool-theory/#1-elastic-instantaneous-frictionless>
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrictionlessElastic;

impl BallBallCollisionStrategy for FrictionlessElastic {
    fn model(&self) -> BallBallModel {
        BallBallModel::FRICTIONLESS_ELASTIC
    }

    fn dim(&self) -> Dim {
        Dim::TWO
    }

    /// Resolves the collision.
    ///
    /// Both balls get a fresh `BallState` (`t` back at its default `0.0`: quirk,
    /// the ball's simulated time is lost; the resolver of C21 sets `t` afterwards).
    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        let (rvw1, rvw2) = _resolve_ball_ball(ball1.state.rvw, ball2.state.rvw, ball1.params.R);

        ball1.state = BallState::new(rvw1, final_ball_motion_state(&rvw1, ball1.params.R), 0.0);
        ball2.state = BallState::new(rvw2, final_ball_motion_state(&rvw2, ball2.params.R), 0.0);

        Ok(())
    }
}
