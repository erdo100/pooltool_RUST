//! Port of pooltool/physics/resolve/ball_cushion/impulse_frictional_inelastic/model.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! Impulse frictional inelastic cushion models.
//!
//! This group of models all resolve the collision with the function
//! [`resolve_sphere_half_space_collision`]. Since this natively handles the
//! 3D case, the 2D case simply zeros the vz velocity component.
//!
//! Python's `_solve` mutates `ball.state.rvw` in place and returns it; here
//! `ball.state.rvw` is updated in place the same way (also when the call
//! fails, nothing has been written yet).

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_cushion::core::{
    BallCCushionCollisionStrategy, BallLCushionCollisionStrategy, CoreBallCCushionCollision,
    CoreBallLCushionCollision, Cushion,
};
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::physics::resolve::sphere_half_space_collision::resolve_sphere_half_space_collision;
use crate::physics::utils::final_ball_motion_state;

fn _solve<C: Cushion>(ball: &mut Ball, cushion: &C) -> Result<()> {
    let normal = cushion.get_normal_3d(&ball.xyz());
    let (R, mu_k, e) = (ball.params.R, ball.params.f_c, ball.params.e_c);
    resolve_sphere_half_space_collision(&normal, &mut ball.state.rvw, R, mu_k, e)
}

fn solve_2d<C: Cushion>(ball: &mut Ball, cushion: &C) -> Result<()> {
    _solve(ball, cushion)?;
    ball.state.rvw[1][2] = 0.0;
    ball.state.s = final_ball_motion_state(&ball.state.rvw, ball.params.R);
    Ok(())
}

fn solve_3d<C: Cushion>(ball: &mut Ball, cushion: &C) -> Result<()> {
    _solve(ball, cushion)?;
    ball.state.s = final_ball_motion_state(&ball.state.rvw, ball.params.R);
    Ok(())
}

/// Impulse-based frictional inelastic ball-linear cushion collision (2D).
///
/// For details see [`ImpulseFrictionalInelasticLinear3D`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImpulseFrictionalInelasticLinear2D;

impl CoreBallLCushionCollision for ImpulseFrictionalInelasticLinear2D {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_2d(ball, cushion)
    }
}

impl BallLCushionCollisionStrategy for ImpulseFrictionalInelasticLinear2D {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}

/// Impulse-based frictional inelastic ball-circular cushion collision (2D).
///
/// For details see [`ImpulseFrictionalInelasticLinear3D`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImpulseFrictionalInelasticCircular2D;

impl CoreBallCCushionCollision for ImpulseFrictionalInelasticCircular2D {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_2d(ball, cushion)
    }
}

impl BallCCushionCollisionStrategy for ImpulseFrictionalInelasticCircular2D {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_2D
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}

/// Impulse-based frictional inelastic ball-linear cushion collision.
///
/// An instantaneous, impulse-based collision model that includes the effects
/// of tangential friction and normal coefficient of restitution. The
/// collision is resolved against the cushion's 3D contact normal, so the ball
/// can leave the collision with a vertical velocity component and be labeled
/// airborne.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImpulseFrictionalInelasticLinear3D;

impl CoreBallLCushionCollision for ImpulseFrictionalInelasticLinear3D {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_3d(ball, cushion)
    }
}

impl BallLCushionCollisionStrategy for ImpulseFrictionalInelasticLinear3D {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D
    }
    fn dim(&self) -> Dim {
        Dim::THREE
    }
}

/// Impulse-based frictional inelastic ball-circular cushion collision.
///
/// An instantaneous, impulse-based collision model that includes the effects
/// of tangential friction and normal coefficient of restitution. The
/// collision is resolved against the cushion's 3D contact normal, so the ball
/// can leave the collision with a vertical velocity component and be labeled
/// airborne.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImpulseFrictionalInelasticCircular3D;

impl CoreBallCCushionCollision for ImpulseFrictionalInelasticCircular3D {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_3d(ball, cushion)
    }
}

impl BallCCushionCollisionStrategy for ImpulseFrictionalInelasticCircular3D {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::IMPULSE_FRICTIONAL_INELASTIC_3D
    }
    fn dim(&self) -> Dim {
        Dim::THREE
    }
}
