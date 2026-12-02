//! Port of pooltool/physics/resolve/ball_ball/frictional_mathavan/__init__.py
//!
//! Work package C14 (see `port/packages.md`).
//!
//! `_collide_balls` is a `@jit(nopython=True)` function upstream. In it `np.dot` of
//! two vectors is a BLAS `ddot` ([`ddot`]), `np.dot(G, w)` of the C-contiguous
//! frame matrix a BLAS `dgemv` ([`dgemv_3x3`]), the product with the transposed
//! (F-contiguous) frame matrix at the end is [`dgemv_t_frame`], `x**2` is `x * x`,
//! and a scalar division by zero raises `ZeroDivisionError` (CONTRACT.md 5.1, 5.3).
//!
//! Quirk Q-Y10: the `while` loop has no iteration cap. With an approach speed of
//! exactly zero the step `deltaP` is zero, the work `W` never grows and the loop
//! never ends. It is ported as it is; [`_collide_balls_capped`] is the same loop
//! with an optional iteration cap that exists only so that a test can observe it.

use crate::error::Result;
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_ball::core::BallBallCollisionStrategy;
use crate::physics::resolve::ball_ball::friction::BallBallFrictionStrategy;
use crate::physics::resolve::models::BallBallModel;
use crate::physics::utils::{final_ball_motion_state, scalar_div};
use crate::ptmath::compat::blas::{ddot, dgemv_3x3};
use crate::ptmath::cross;

type Vec3 = [f64; 3];
type Rvw = [[f64; 3]; 3];

/// `INF = float("inf")`
pub const INF: f64 = f64::INFINITY;
/// `Z_LOC = array([0, 0, 1], dtype=np.float64)`
pub const Z_LOC: Vec3 = [0.0, 0.0, 1.0];

/// `np.dot(G.T, v)` for the F-contiguous view `G.T` of a C-contiguous 3x3 matrix
/// (numba hands it to `dgemv` untransposed, OpenBLAS `dgemv_n`).
///
/// The column-by-column kernel accumulates `temp += a[i][j] * x[j]` over `j` without fused
/// multiply-adds, then adds the sum to the zeroed output (`y = 0.0 + 1.0 * temp`, so a `-0.0`
/// sum comes out as `+0.0`). Unlike the `dgemv_t` kernel behind [`dgemv_3x3`] it is not
/// fused: checked bit for bit against numba 0.62.1 / NumPy 2.3.5 (the 120 cases of
/// `mathavan_collide_balls.json` and the 160 Mathavan cases of
/// `ball_ball__frictional_mathavan__*.json`; the fused form fails them).
fn dgemv_t_frame(g: &[[f64; 3]; 3], v: &Vec3) -> Vec3 {
    std::array::from_fn(|i| 0.0 + (((g[0][i] * v[0]) + g[1][i] * v[1]) + g[2][i] * v[2]))
}

/// Simulates the frictional collision between two balls.
///
/// Args:
/// - rvw1: Kinematic state of ball 1 (see `BallState`).
/// - rvw2: Kinematic state of ball 2 (see `BallState`).
/// - R: Radius of the balls.
/// - M: Mass of the balls.
/// - u_s1: Coefficient of sliding friction between ball 1 and the surface.
/// - u_s2: Coefficient of sliding friction between ball 2 and the surface.
/// - u_b: Coefficient of friction between the balls during collision.
/// - e_b: Coefficient of restitution between the balls.
/// - deltaP: Normal impulse step size. If not passed, automatically selected
///   according to Equation 14 in the reference.
/// - N: If deltaP is not specified, it is calculated such that approximately this
///   number of iterations are performed (see Equation 14 in reference). If deltaP
///   is not None, this does nothing.
///
/// Returns the updated rvw arrays for balls 1 and 2 (velocity `x` and `y`, and
/// angular velocity; positions and the z velocity are untouched).
///
/// Upstream defaults: `u_s1 = u_s2 = 0.21`, `u_b = 0.05`, `e_b = 0.89`,
/// `deltaP = None`, `N = 1000`.
pub fn collide_balls(
    rvw1: &Rvw,
    rvw2: &Rvw,
    R: f64,
    M: f64,
    u_s1: f64,
    u_s2: f64,
    u_b: f64,
    e_b: f64,
    deltaP: Option<f64>,
    N: i64,
) -> Result<(Rvw, Rvw)> {
    let [r_i, v_i, w_i] = *rvw1;
    let [r_j, v_j, w_j] = *rvw2;

    let (v_i1, w_i1, v_j1, w_j1) = _collide_balls(
        &r_i, &v_i, &w_i, &r_j, &v_j, &w_j, R, M, u_s1, u_s2, u_b, e_b, deltaP, N,
    )?;

    let mut out1 = *rvw1;
    let mut out2 = *rvw2;
    out1[1][0] = v_i1[0];
    out1[1][1] = v_i1[1];
    out2[1][0] = v_j1[0];
    out2[1][1] = v_j1[1];
    out1[2] = w_i1;
    out2[2] = w_j1;
    Ok((out1, out2))
}

/// The numba-compiled delegate for [`collide_balls`].
///
/// Returns the updated velocity vector of ball 1 after collision in global
/// coordinates, its angular velocity, and the same two for ball 2.
///
/// `ZeroDivisionError` when `N == 0` (with `deltaP` unset) or `2 * M * R == 0`.
pub fn _collide_balls(
    r_i: &Vec3,
    v_i: &Vec3,
    w_i: &Vec3,
    r_j: &Vec3,
    v_j: &Vec3,
    w_j: &Vec3,
    R: f64,
    M: f64,
    u_s1: f64,
    u_s2: f64,
    u_b: f64,
    e_b: f64,
    deltaP: Option<f64>,
    N: i64,
) -> Result<(Vec3, Vec3, Vec3, Vec3)> {
    // `None` as the cap: the upstream loop, which may never end (Q-Y10).
    Ok(collide_loop(
        r_i, v_i, w_i, r_j, v_j, w_j, R, M, u_s1, u_s2, u_b, e_b, deltaP, N, None,
    )?
    .expect("an uncapped loop only returns when it has finished"))
}

/// [`_collide_balls`] with a cap on the number of iterations of the `while` loop
/// (no Python original: the test hook for the quirk Q-Y10). Returns `Ok(None)` when
/// the loop was still running after `max_iterations` iterations.
pub fn _collide_balls_capped(
    r_i: &Vec3,
    v_i: &Vec3,
    w_i: &Vec3,
    r_j: &Vec3,
    v_j: &Vec3,
    w_j: &Vec3,
    R: f64,
    M: f64,
    u_s1: f64,
    u_s2: f64,
    u_b: f64,
    e_b: f64,
    deltaP: Option<f64>,
    N: i64,
    max_iterations: u64,
) -> Result<Option<(Vec3, Vec3, Vec3, Vec3)>> {
    collide_loop(
        r_i,
        v_i,
        w_i,
        r_j,
        v_j,
        w_j,
        R,
        M,
        u_s1,
        u_s2,
        u_b,
        e_b,
        deltaP,
        N,
        Some(max_iterations),
    )
}

fn collide_loop(
    r_i: &Vec3,
    v_i: &Vec3,
    w_i: &Vec3,
    r_j: &Vec3,
    v_j: &Vec3,
    w_j: &Vec3,
    R: f64,
    M: f64,
    u_s1: f64,
    u_s2: f64,
    u_b: f64,
    e_b: f64,
    deltaP: Option<f64>,
    N: i64,
    max_iterations: Option<u64>,
) -> Result<Option<(Vec3, Vec3, Vec3, Vec3)>> {
    let r_ij: Vec3 = std::array::from_fn(|k| r_j[k] - r_i[k]);
    let r_ij_mag_sqrd = ddot(&r_ij, &r_ij);
    let r_ij_mag = r_ij_mag_sqrd.sqrt();
    let y_loc: Vec3 = r_ij.map(|x| x / r_ij_mag);
    let x_loc = cross(&y_loc, &Z_LOC);
    let G = [x_loc, y_loc, Z_LOC];
    let (mut v_ix, mut v_iy) = (ddot(v_i, &x_loc), ddot(v_i, &y_loc));
    let (mut v_jx, mut v_jy) = (ddot(v_j, &x_loc), ddot(v_j, &y_loc));
    let [mut w_ix, mut w_iy, mut w_iz] = dgemv_3x3(&G, w_i);
    let [mut w_jx, mut w_jy, mut w_jz] = dgemv_3x3(&G, w_j);
    let (mut u_iR_x, mut u_iR_y) = (v_ix + R * w_iy, v_iy - R * w_ix);
    let (mut u_jR_x, mut u_jR_y) = (v_jx + R * w_jy, v_jy - R * w_jx);
    let mut u_iR_xy_mag = (u_iR_x * u_iR_x + u_iR_y * u_iR_y).sqrt();
    let mut u_jR_xy_mag = (u_jR_x * u_jR_x + u_jR_y * u_jR_y).sqrt();
    let mut u_ijC_x = v_ix - v_jx - R * (w_iz + w_jz);
    let mut u_ijC_z = R * (w_ix + w_jx);
    let mut u_ijC_xz_mag = (u_ijC_x * u_ijC_x + u_ijC_z * u_ijC_z).sqrt();
    let mut v_ijy = v_jy - v_iy;
    let deltaP = match deltaP {
        Some(x) => x,
        None => scalar_div(0.5 * (1.0 + e_b) * M * v_ijy.abs(), N as f64)?,
    };
    let C = scalar_div(5.0, 2.0 * M * R)?;
    let mut W_f = INF;
    let mut W_c: Option<f64> = None;
    let mut W = 0.0;
    let mut niters: u64 = 0;
    while v_ijy < 0.0 || W < W_f {
        if let Some(cap) = max_iterations
            && niters >= cap
        {
            return Ok(None);
        }
        // determine impulse deltas:
        let deltaP_1;
        let deltaP_2;
        let deltaP_ix;
        let deltaP_iy;
        let deltaP_jx;
        let deltaP_jy;
        if u_ijC_xz_mag < 1e-16 {
            deltaP_1 = 0.0;
            deltaP_2 = 0.0;
            deltaP_ix = 0.0;
            deltaP_iy = 0.0;
            deltaP_jx = 0.0;
            deltaP_jy = 0.0;
        } else {
            deltaP_1 = -u_b * deltaP * u_ijC_x / u_ijC_xz_mag;
            if u_ijC_z.abs() < 1e-16 {
                deltaP_2 = 0.0;
                deltaP_ix = 0.0;
                deltaP_iy = 0.0;
                deltaP_jx = 0.0;
                deltaP_jy = 0.0;
            } else {
                deltaP_2 = -u_b * deltaP * u_ijC_z / u_ijC_xz_mag;
                if deltaP_2 > 0.0 {
                    deltaP_ix = 0.0;
                    deltaP_iy = 0.0;
                    if u_jR_xy_mag == 0.0 {
                        deltaP_jx = 0.0;
                        deltaP_jy = 0.0;
                    } else {
                        deltaP_jx = -u_s2 * (u_jR_x / u_jR_xy_mag) * deltaP_2;
                        deltaP_jy = -u_s2 * (u_jR_y / u_jR_xy_mag) * deltaP_2;
                    }
                } else {
                    deltaP_jx = 0.0;
                    deltaP_jy = 0.0;
                    if u_iR_xy_mag == 0.0 {
                        deltaP_ix = 0.0;
                        deltaP_iy = 0.0;
                    } else {
                        deltaP_ix = u_s1 * (u_iR_x / u_iR_xy_mag) * deltaP_2;
                        deltaP_iy = u_s1 * (u_iR_y / u_iR_xy_mag) * deltaP_2;
                    }
                }
            }
        }
        // calc velocity changes:
        let deltaV_ix = (deltaP_1 + deltaP_ix) / M;
        let deltaV_iy = (-deltaP + deltaP_iy) / M;
        let deltaV_jx = (-deltaP_1 + deltaP_jx) / M;
        let deltaV_jy = (deltaP + deltaP_jy) / M;
        // calc angular velocity changes:
        let deltaOm_ix = C * (deltaP_2 + deltaP_iy);
        let deltaOm_iy = C * (-deltaP_ix);
        let deltaOm_iz = C * (-deltaP_1);
        let deltaOm_j = [
            C * (deltaP_2 + deltaP_jy),
            C * (-deltaP_jx),
            C * (-deltaP_1),
        ];
        // update velocities:
        v_ix += deltaV_ix;
        v_jx += deltaV_jx;
        v_iy += deltaV_iy;
        v_jy += deltaV_jy;
        // update angular velocities:
        w_ix += deltaOm_ix;
        w_iy += deltaOm_iy;
        w_iz += deltaOm_iz;
        w_jx += deltaOm_j[0];
        w_jy += deltaOm_j[1];
        w_jz += deltaOm_j[2];
        // update ball-table slips:
        u_iR_x = v_ix + R * w_iy;
        u_iR_y = v_iy - R * w_ix;
        u_jR_x = v_jx + R * w_jy;
        u_jR_y = v_jy - R * w_jx;
        u_iR_xy_mag = (u_iR_x * u_iR_x + u_iR_y * u_iR_y).sqrt();
        u_jR_xy_mag = (u_jR_x * u_jR_x + u_jR_y * u_jR_y).sqrt();
        // update ball-ball slip:
        u_ijC_x = v_ix - v_jx - R * (w_iz + w_jz);
        u_ijC_z = R * (w_ix + w_jx);
        u_ijC_xz_mag = (u_ijC_x * u_ijC_x + u_ijC_z * u_ijC_z).sqrt();
        // increment work:
        let v_ijy0 = v_ijy;
        v_ijy = v_jy - v_iy;
        W += 0.5 * deltaP * (v_ijy0 + v_ijy).abs();
        niters += 1;
        if W_c.is_none() && v_ijy > 0.0 {
            W_c = Some(W);
            W_f = (1.0 + e_b * e_b) * W;
        }
    }
    let v_i = [v_ix, v_iy, 0.0];
    let v_j = [v_jx, v_jy, 0.0];
    let w_i = [w_ix, w_iy, w_iz];
    let w_j = [w_jx, w_jy, w_jz];
    Ok(Some((
        dgemv_t_frame(&G, &v_i),
        dgemv_t_frame(&G, &w_i),
        dgemv_t_frame(&G, &v_j),
        dgemv_t_frame(&G, &w_j),
    )))
}

/// Ball-ball collision resolver for the Mathavan et al. (2014) collision model.
///
/// The model "uses general theories of dynamics of spheres rolling on a flat surface and
/// general frictional impact dynamics under the assumption of point contacts between the
/// balls under collision and that of the table."
///
/// The authors compare the model predictions to experimental exit velocities and angles
/// measured with a high speed camera system and illustrate marked improvement over previous
/// theories, which unlike this model, fail to account for spin.
///
/// References:
/// - Mathavan, S., Jackson, M.R. & Parkin, R.M. Numerical simulations of the frictional
///   collisions of solid balls on a rough surface. Sports Eng 17, 227-237 (2014).
///   <https://doi.org/10.1007/s12283-014-0158-y>
///
///   Available at
///   <https://billiards.colostate.edu/physics_articles/Mathavan_Sports_2014.pdf>
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrictionalMathavan {
    pub friction: BallBallFrictionStrategy,
    pub num_iterations: i64,
}

impl Default for FrictionalMathavan {
    /// `FrictionalMathavan()`: Alciatore friction, `num_iterations = 1000`.
    fn default() -> Self {
        FrictionalMathavan {
            friction: BallBallFrictionStrategy::default(),
            num_iterations: 1000,
        }
    }
}

impl BallBallCollisionStrategy for FrictionalMathavan {
    fn model(&self) -> BallBallModel {
        BallBallModel::FRICTIONAL_MATHAVAN
    }

    fn dim(&self) -> Dim {
        Dim::TWO
    }

    /// Resolve ball-ball collision via Mathavan et al. (2014).
    ///
    /// This method computes the post-collision linear and angular velocities of two balls
    /// colliding on a rough surface, taking into account both ball-to-ball friction and
    /// ball-to-surface friction. The collision model is based on the method described by
    /// Mathavan et al. (2014), which considers point contacts and frictional impact
    /// dynamics between the balls.
    ///
    /// The function transforms the velocities and angular velocities into a local
    /// coordinate frame defined by the line connecting the centers of the two balls at the
    /// point of collision. It then iteratively calculates the collision dynamics, including
    /// the effects of friction and restitution during the compression and restitution
    /// phases of the collision. Once the collision dynamics criteria are met, the updated
    /// velocities and angular velocities are transformed back into the global coordinate
    /// frame and returned.
    ///
    /// Both balls get a fresh `BallState` (`t` back at its default `0.0`).
    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        let u_b = self.friction.calculate_friction(ball1, ball2)?;
        let (rvw1, rvw2) = collide_balls(
            &ball1.state.rvw,
            &ball2.state.rvw,
            ball1.params.R,
            ball1.params.m,
            ball1.params.u_s,
            ball2.params.u_s,
            // Assume the interaction coefficients are the average of the two balls
            u_b,
            (ball1.params.e_b + ball2.params.e_b) / 2.0,
            None,
            self.num_iterations,
        )?;

        ball1.state = BallState::new(rvw1, final_ball_motion_state(&rvw1, ball1.params.R), 0.0);
        ball2.state = BallState::new(rvw2, final_ball_motion_state(&rvw2, ball2.params.R), 0.0);

        Ok(())
    }
}
