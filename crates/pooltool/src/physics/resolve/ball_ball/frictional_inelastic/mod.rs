//! Port of pooltool/physics/resolve/ball_ball/frictional_inelastic/__init__.py
//!
//! Work package C14 (see `port/packages.md`).
//!
//! `_resolve_ball_ball_x_normal` is a `@jit(nopython=True)` function upstream:
//! `np.dot` is a BLAS `ddot` ([`ddot`]) and `x**2` is `x * x` (CONTRACT.md 5.1);
//! the unary minus on an array (`-unit_x`, `-v12_c_hat`) is applied before the
//! multiplication that follows it, so signed zeros come out as in numpy.

use crate::constants;
use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_ball::core::BallBallCollisionStrategy;
use crate::physics::resolve::ball_ball::friction::BallBallFrictionStrategy;
use crate::physics::resolve::models::BallBallModel;
use crate::physics::utils::{final_ball_motion_state, scalar_div, surface_velocity_vw};
use crate::ptmath::compat::blas::ddot;
use crate::ptmath::{
    cross, norm3d, rotate_vectors, rotation_matrix_from_vector_to_vector, unit_vector,
};

type Vec3 = [f64; 3];

fn add(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// Upstream's `_resolve_ball_ball(rvw1, rvw2, R, u_b, e_b)`: rotates the collision
/// into the frame whose +x axis is the line of centers, resolves it with
/// [`_resolve_ball_ball_x_normal`] and rotates back.
///
/// Takes the two `rvw` matrices by value (the callers pass copies) and returns them
/// with the new velocity and angular velocity rows; the position rows are untouched.
/// `ZeroDivisionError` when the two centers coincide (the rotation from the zero
/// vector, numba raises there) and when `R == 0` on the slip path.
pub fn _resolve_ball_ball(
    mut rvw1: [[f64; 3]; 3],
    mut rvw2: [[f64; 3]; 3],
    R: f64,
    u_b: f64,
    e_b: f64,
) -> Result<([[f64; 3]; 3], [[f64; 3]; 3])> {
    let unit_x = [1.0, 0.0, 0.0];
    let delta_centers = sub(&rvw2[0], &rvw1[0]);
    let frame_rotation = rotation_matrix_from_vector_to_vector(&delta_centers, &unit_x)?;
    // `rotate_vectors(frame_rotation, rvw[1:3])` returns the rotated v and w rows.
    let rotated1 = rotate_vectors(&frame_rotation, &rvw1[1..3]);
    let rotated2 = rotate_vectors(&frame_rotation, &rvw2[1..3]);
    let (v1_prime, w1_prime) = (rotated1[0], rotated1[1]);
    let (v2_prime, w2_prime) = (rotated2[0], rotated2[1]);
    let (v1_prime, w1_prime, v2_prime, w2_prime) =
        _resolve_ball_ball_x_normal(v1_prime, w1_prime, v2_prime, w2_prime, R, u_b, e_b)?;

    let frame_rotation_t: [[f64; 3]; 3] =
        std::array::from_fn(|i| std::array::from_fn(|j| frame_rotation[j][i]));
    let back1 = rotate_vectors(&frame_rotation_t, &[v1_prime, w1_prime]);
    let back2 = rotate_vectors(&frame_rotation_t, &[v2_prime, w2_prime]);
    rvw1[1] = back1[0];
    rvw1[2] = back1[1];
    rvw2[1] = back2[0];
    rvw2[2] = back2[1];

    Ok((rvw1, rvw2))
}

/// Upstream's jitted `_resolve_ball_ball_x_normal(v1, w1, v2, w2, R, u_b, e_b)`:
/// the collision with the line of centers along +x. Returns `(v1_f, w1_f, v2_f,
/// w2_f)`.
///
/// `ZeroDivisionError` when `R == 0` on the slip path (`2.5 / R` is a numba scalar
/// division); the array divisions by `R` give inf or NaN silently.
pub fn _resolve_ball_ball_x_normal(
    mut v1: Vec3,
    mut w1: Vec3,
    mut v2: Vec3,
    mut w2: Vec3,
    R: f64,
    u_b: f64,
    e_b: f64,
) -> Result<(Vec3, Vec3, Vec3, Vec3)> {
    let unit_x = [1.0, 0.0, 0.0];
    let neg_unit_x = unit_x.map(|x| -x);

    // velocity normal component, same for both slip and no-slip after collision cases
    let v1_n_f = 0.5 * ((1.0 - e_b) * v1[0] + (1.0 + e_b) * v2[0]);
    let v2_n_f = 0.5 * ((1.0 + e_b) * v1[0] + (1.0 - e_b) * v2[0]);
    let D_v_n_magnitude = (v2_n_f - v1_n_f).abs();

    // angular velocity normal component, unchanged
    let w1_n_f = w1[0];
    let w2_n_f = w2[0];

    // discard velocity normal components for now
    v1[0] = 0.0;
    v2[0] = 0.0;
    w1[0] = 0.0;
    w2[0] = 0.0;
    let mut v1_f = v1;
    let mut w1_f = w1;
    let mut v2_f = v2;
    let mut w2_f = w2;

    let v1_c = surface_velocity_vw(&v1, &w1, &unit_x, R);
    let v2_c = surface_velocity_vw(&v2, &w2, &neg_unit_x, R);
    let v12_c = sub(&v1_c, &v2_c);
    let has_relative_velocity = norm3d(&v12_c) > constants::EPS;

    // if there is no relative surface velocity to begin with,
    // don't bother calculating slip condition
    let mut v12_c_slip = [0.0; 3];
    if has_relative_velocity {
        // tangent components for slip condition
        let v12_c_hat = unit_vector(&v12_c, false);
        let u_b_d = u_b * D_v_n_magnitude;
        // `u_b * D_v_n_magnitude * -v12_c_hat`
        let D_v1_t: Vec3 = std::array::from_fn(|i| u_b_d * -v12_c_hat[i]);
        let factor = scalar_div(2.5, R)?;
        let c = cross(&unit_x, &D_v1_t);
        let D_w1: Vec3 = c.map(|x| factor * x);
        v1_f = add(&v1, &D_v1_t);
        w1_f = add(&w1, &D_w1);
        v2_f = sub(&v2, &D_v1_t);
        w2_f = add(&w2, &D_w1);

        // calculate new relative contact velocity
        let v1_c_slip = surface_velocity_vw(&v1_f, &w1_f, &unit_x, R);
        let v2_c_slip = surface_velocity_vw(&v2_f, &w2_f, &neg_unit_x, R);
        v12_c_slip = sub(&v1_c_slip, &v2_c_slip);
    }

    // if there was no relative velocity to begin with, or if slip changed directions,
    // then slip condition is invalid so we need to calculate no-slip condition
    if !has_relative_velocity || ddot(&v12_c, &v12_c_slip) <= 0.0 {
        // velocity tangent component for no-slip condition
        let w_sum = add(&w1, &w2);
        let c1 = cross(&w_sum, &unit_x);
        let v_diff = sub(&v1, &v2);
        let factor_v = -(1.0 / 7.0);
        let D_v1_t: Vec3 = std::array::from_fn(|i| factor_v * (v_diff[i] + R * c1[i]));
        let factor_w = -(5.0 / 14.0);
        let c2 = cross(&unit_x, &v_diff);
        let D_w1: Vec3 = std::array::from_fn(|i| factor_w * (c2[i] / R + w1[i] + w2[i]));
        v1_f = add(&v1, &D_v1_t);
        w1_f = add(&w1, &D_w1);
        v2_f = sub(&v2, &D_v1_t);
        w2_f = add(&w2, &D_w1);
    }

    // reintroduce the final normal components
    v1_f[0] = v1_n_f;
    v2_f[0] = v2_n_f;
    w1_f[0] = w1_n_f;
    w2_f[0] = w2_n_f;

    Ok((v1_f, w1_f, v2_f, w2_f))
}

/// A simple ball-ball collision model including ball-ball friction, and coefficient
/// of restitution for equal-mass balls
///
/// Largely inspired by Dr. David Alciatore's technical proofs
/// (<https://billiards.colostate.edu/technical_proofs>), in particular, TP_A-5,
/// TP_A-6, and TP_A-14. These ideas have been extended to include motion of both
/// balls, and a more complete analysis of velocity and angular velocity in their
/// vector forms.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrictionalInelastic3D {
    pub friction: BallBallFrictionStrategy,
}

/// Shared body of `FrictionalInelastic3D.solve`.
fn solve_3d(friction: &BallBallFrictionStrategy, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
    // The friction model is evaluated from the pre-collision state, in the order of
    // the Python arguments (the `rvw` copies first, then `u_b`, then `e_b`).
    let u_b = friction.calculate_friction(ball1, ball2)?;
    let (rvw1, rvw2) = _resolve_ball_ball(
        ball1.state.rvw,
        ball2.state.rvw,
        ball1.params.R,
        u_b,
        // Average the coefficient of restitution parameters for the two balls
        (ball1.params.e_b + ball2.params.e_b) / 2.0,
    )?;

    ball1.state.rvw = rvw1;
    ball2.state.rvw = rvw2;

    ball1.state.s = final_ball_motion_state(&rvw1, ball1.params.R);
    ball2.state.s = final_ball_motion_state(&rvw2, ball2.params.R);

    Ok(())
}

impl BallBallCollisionStrategy for FrictionalInelastic3D {
    fn model(&self) -> BallBallModel {
        BallBallModel::FRICTIONAL_INELASTIC_3D
    }

    fn dim(&self) -> Dim {
        Dim::THREE
    }

    /// Resolves the collision.
    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        solve_3d(&self.friction, ball1, ball2)
    }
}

/// A simple ball-ball collision model including ball-ball friction, and coefficient
/// of restitution for equal-mass balls
///
/// For details see [`FrictionalInelastic3D`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrictionalInelastic2D {
    pub friction: BallBallFrictionStrategy,
}

impl BallBallCollisionStrategy for FrictionalInelastic2D {
    fn model(&self) -> BallBallModel {
        BallBallModel::FRICTIONAL_INELASTIC_2D
    }

    fn dim(&self) -> Dim {
        Dim::TWO
    }

    /// Resolves the collision.
    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        solve_3d(&self.friction, ball1, ball2)?;

        // remove any z velocity components for 2D
        ball1.state.rvw[1][2] = 0.0;
        ball2.state.rvw[1][2] = 0.0;
        ball1.state.s = final_ball_motion_state(&ball1.state.rvw, ball1.params.R);
        ball2.state.s = final_ball_motion_state(&ball2.state.rvw, ball2.params.R);

        Ok(())
    }
}
