//! Port of pooltool/physics/resolve/ball_cushion/unrealistic/__init__.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! An unrealistic ball-cushion model: reflect the ball's momentum along the
//! cushion normal, nothing else.
//!
//! `UnrealisticLinear` and `UnrealisticCircular` have the field
//! `restitution: bool = False`. (Note that the helper `_solve` itself
//! defaults `restitution` to `True`, but both classes always pass their own
//! field.)

use crate::constants;
use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_cushion::core::{
    BallCCushionCollisionStrategy, BallLCushionCollisionStrategy, CoreBallCCushionCollision,
    CoreBallLCushionCollision, Cushion,
};
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::ptmath;

/// `rvw.T` (also its own inverse).
fn transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

/// Given ball and cushion, unrealistically reflect the ball's momentum.
///
/// Args:
/// - `restitution`: By default, the ball's momentum is reflected without
///   loss. Set this to true if the ball's restitution coefficient should
///   dampen the outgoing velocity.
fn _solve<C: Cushion>(ball: &mut Ball, cushion: &C, restitution: bool) -> Result<()> {
    let rvw = ball.state.rvw;

    // get_normal_xy points from the cushion toward the ball. Here the convention is
    // for the normal to point away from the playing surface, hence the negation.
    let normal = cushion.get_normal_xy(&ball.xyz()).map(|x| -x);

    // Rotate frame of reference to the cushion frame. The cushion frame is defined
    // by the cushion's normal vector (convention: points away from table) being
    // parallel with <1,0,0>.
    let psi = ptmath::angle(&normal, &ptmath::utils::X_AXIS);
    let mut rvw_R = transpose(&ptmath::coordinate_rotation_matrix(&transpose(&rvw), -psi));

    // Reverse velocity component lying in normal direction
    // (`*= -1 * (1 if not restitution else e_c)`)
    let factor = if restitution {
        -1.0 * ball.params.e_c
    } else {
        -1.0
    };
    rvw_R[1][0] *= factor;

    // Rotate frame of reference back to the table frame
    let rvw = transpose(&ptmath::coordinate_rotation_matrix(&transpose(&rvw_R), psi));

    // Set the ball's rvw
    ball.state.rvw = rvw;

    // You'll also want to set the motion state of the ball to sliding
    ball.state.s = constants::SLIDING;

    Ok(())
}

/// Unrealistic ball-linear cushion model (`UnrealisticLinear`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UnrealisticLinear {
    /// Dampen the reflected velocity with the ball's `e_c` (default `false`).
    pub restitution: bool,
}

impl CoreBallLCushionCollision for UnrealisticLinear {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        _solve(ball, cushion, self.restitution)
    }
}

impl BallLCushionCollisionStrategy for UnrealisticLinear {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::UNREALISTIC
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}

/// Unrealistic ball-circular cushion model (`UnrealisticCircular`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UnrealisticCircular {
    /// Dampen the reflected velocity with the ball's `e_c` (default `false`).
    pub restitution: bool,
}

impl CoreBallCCushionCollision for UnrealisticCircular {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        _solve(ball, cushion, self.restitution)
    }
}

impl BallCCushionCollisionStrategy for UnrealisticCircular {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::UNREALISTIC
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}
