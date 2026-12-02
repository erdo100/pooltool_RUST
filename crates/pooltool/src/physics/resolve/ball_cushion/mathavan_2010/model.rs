//! Port of pooltool/physics/resolve/ball_cushion/mathavan_2010/model.py
//!
//! Work package C16 (see `port/packages.md`).
//!
//! The ball-cushion collision model of Mathavan, Jackson and Parkin (2010):
//! the impulse at the cushion is integrated numerically in small steps, first
//! through the compression phase (the velocity into the cushion falls to
//! zero), then through the restitution phase (until the work done at the
//! cushion equals `ee**2` times the work of the compression phase).
//!
//! # Mapping of the Python semantics
//!
//! * The functions up to [`solve`] are `@jit(nopython=True)` upstream. A
//!   scalar float or int division by zero raises `ZeroDivisionError` there
//!   (`error_model='python'`, CONTRACT.md 5.1), so the functions that divide
//!   by an argument return `Result` and fail with [`Error::ZeroDivision`]
//!   where Python would: `R` in [`get_sin_and_cos_theta`] and
//!   [`update_angular_velocity`], `M` in [`update_velocity`] and
//!   [`update_angular_velocity`], `max_steps` in both phases and
//!   `abs(vy) * cos_theta` in the last step of [`restitution_phase`]. NaN and
//!   infinity never raise. `np.sqrt` and `math.sqrt` of a negative number give
//!   NaN in numba, as `f64::sqrt` does.
//! * `x**2` inside the jitted functions is `x * x` (CONTRACT.md 5.1).
//! * `max(a, b)` is numba's builtin (`ptmath::compat::numba::max`): `b` wins
//!   only if `b > a`.
//! * `max_steps` is a Python `int` (`i64`); `10 * max_steps` wraps like numba's
//!   int64 and `max_steps` is converted to a float for the division.
//! * [`solve_paper`] is plain Python: `math.cos` and `math.sin` of an infinite
//!   angle raise `ValueError` there.
//! * Python defaults of the jitted functions (`max_steps=5000`,
//!   `delta_p=0.0001`) are the constants [`DEFAULT_MAX_STEPS`] and
//!   [`DEFAULT_DELTA_P`]; the Rust functions take every argument.
//! * `solve_mathavan(ball, cushion)` returns `(ball, cushion)` upstream and
//!   mutates the ball it is given. Here it mutates the `&mut Ball` and returns
//!   `Result<()>`; the cushion is never touched.
//! * `Cushion = TypeVar(Linear, Circular)` has no Rust counterpart; the two
//!   things the model reads from a cushion (`height`, `get_normal_xy`) are the
//!   trait [`MathavanCushion`], implemented for both segment types.

use std::f64::consts::PI;

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::physics::utils::final_ball_motion_state;
use crate::ptmath;
use crate::ptmath::compat::numba;

/// The default `max_steps` of the module-level functions of `model.py`.
pub const DEFAULT_MAX_STEPS: i64 = 5000;

/// The default `delta_p` of the module-level functions of `model.py`.
pub const DEFAULT_DELTA_P: f64 = 0.0001;

/// A Python/numba float division: `ZeroDivisionError` when the divisor is zero
/// (`+0.0` and `-0.0`); NaN and infinity divide normally.
fn div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        Err(Error::ZeroDivision("float division by zero".into()))
    } else {
        Ok(a / b)
    }
}

/// `math.cos` of plain Python: `ValueError` for an infinite argument.
fn py_cos(x: f64) -> Result<f64> {
    if x.is_infinite() {
        Err(Error::Value("math domain error".into()))
    } else {
        Ok(x.cos())
    }
}

/// `math.sin` of plain Python: `ValueError` for an infinite argument.
fn py_sin(x: f64) -> Result<f64> {
    if x.is_infinite() {
        Err(Error::Value("math domain error".into()))
    } else {
        Ok(x.sin())
    }
}

/// Returns `(sin(theta), cos(theta))`.
///
/// Errors: `ZeroDivisionError` for `R == 0`.
pub fn get_sin_and_cos_theta(h: f64, R: f64) -> Result<(f64, f64)> {
    let sin_theta = div(h - R, R)?;
    let cos_theta = (1.0 - sin_theta * sin_theta).sqrt();
    Ok((sin_theta, cos_theta))
}

/// Calculate the slip speeds and angles at the cushion (I) and table (C).
///
/// Returns `(slip_speed, slip_angle, slip_speed_prime, slip_angle_prime)`; the
/// angles are in `[0, 2 pi)` (a NaN stays NaN).
pub fn calculate_slip_speeds_and_angles(
    R: f64,
    sin_theta: f64,
    cos_theta: f64,
    vx: f64,
    vy: f64,
    omega_x: f64,
    omega_y: f64,
    omega_z: f64,
) -> (f64, f64, f64, f64) {
    // Velocities at the cushion (I)
    let v_xI = vx + omega_y * R * sin_theta - omega_z * R * cos_theta;
    let v_yI = -vy * sin_theta + omega_x * R;

    // Velocities at the table (C)
    let v_xC = vx - omega_y * R;
    let v_yC = vy + omega_x * R;

    // Calculate slip speed and angle at the cushion (I)
    let slip_speed = (v_xI * v_xI + v_yI * v_yI).sqrt();
    let mut slip_angle = v_yI.atan2(v_xI);
    if slip_angle < 0.0 {
        slip_angle += 2.0 * PI;
    }

    // Calculate slip speed and angle at the table (C)
    let slip_speed_prime = (v_xC * v_xC + v_yC * v_yC).sqrt();
    let mut slip_angle_prime = v_yC.atan2(v_xC);
    if slip_angle_prime < 0.0 {
        slip_angle_prime += 2.0 * PI;
    }

    (slip_speed, slip_angle, slip_speed_prime, slip_angle_prime)
}

/// Update the centroid velocity components.
///
/// Errors: `ZeroDivisionError` for `M == 0`.
pub fn update_velocity(
    M: f64,
    mu_s: f64,
    mu_w: f64,
    sin_theta: f64,
    cos_theta: f64,
    vx: f64,
    vy: f64,
    slip_angle: f64,
    slip_angle_prime: f64,
    delta_p: f64,
) -> Result<(f64, f64)> {
    // Update vx
    let vx_new = vx
        - ((div(1.0, M)?
            * (mu_w * slip_angle.cos()
                + mu_s
                    * slip_angle_prime.cos()
                    * (sin_theta + mu_w * slip_angle.sin() * cos_theta)))
            * delta_p);

    // Update vy
    let vy_new = vy
        - ((div(1.0, M)?
            * (cos_theta - mu_w * sin_theta * slip_angle.sin()
                + mu_s
                    * slip_angle_prime.sin()
                    * (sin_theta + mu_w * slip_angle.sin() * cos_theta)))
            * delta_p);

    Ok((vx_new, vy_new))
}

/// Update the angular velocity components.
///
/// Errors: `ZeroDivisionError` for `M == 0` or `R == 0`.
pub fn update_angular_velocity(
    M: f64,
    R: f64,
    mu_s: f64,
    mu_w: f64,
    sin_theta: f64,
    cos_theta: f64,
    omega_x: f64,
    omega_y: f64,
    omega_z: f64,
    slip_angle: f64,
    slip_angle_prime: f64,
    delta_p: f64,
) -> Result<(f64, f64, f64)> {
    let factor = div(5.0, 2.0 * M * R)?;

    let omega_x_new = omega_x
        + ((-factor
            * (mu_w * slip_angle.sin()
                + mu_s
                    * slip_angle_prime.sin()
                    * (sin_theta + mu_w * slip_angle.sin() * cos_theta)))
            * delta_p);

    let omega_y_new = omega_y
        + ((-factor
            * (mu_w * slip_angle.cos() * sin_theta
                - mu_s
                    * slip_angle_prime.cos()
                    * (sin_theta + mu_w * slip_angle.sin() * cos_theta)))
            * delta_p);

    let omega_z_new = omega_z + ((factor * (mu_w * slip_angle.cos() * cos_theta)) * delta_p);

    Ok((omega_x_new, omega_y_new, omega_z_new))
}

/// Calculate the work done for a single step.
pub fn calculate_work_done(vy: f64, cos_theta: f64, delta_p: f64) -> f64 {
    delta_p * vy.abs() * cos_theta
}

/// Run the compression phase until the y-velocity is no longer positive.
///
/// Returns `(vx, vy, omega_x, omega_y, omega_z, total_work)`.
///
/// Errors: `ZeroDivisionError` (`max_steps == 0`, `M == 0`, `R == 0`);
/// `RuntimeError("Solution not found in compression phase")` after more than
/// `10 * max_steps` steps.
pub fn compression_phase(
    M: f64,
    R: f64,
    mu_s: f64,
    mu_w: f64,
    sin_theta: f64,
    cos_theta: f64,
    mut vx: f64,
    mut vy: f64,
    mut omega_x: f64,
    mut omega_y: f64,
    mut omega_z: f64,
    max_steps: i64,
    delta_p: f64,
) -> Result<(f64, f64, f64, f64, f64, f64)> {
    let mut WzI = 0.0;
    let mut step_count: i64 = 0;

    // Calculate initial step size based on initial velocity
    let delta_p = numba::max(div(M * vy, max_steps as f64)?, delta_p);

    while vy > 0.0 {
        // Calculate slip states
        let (_, slip_angle, _, slip_angle_prime) = calculate_slip_speeds_and_angles(
            R, sin_theta, cos_theta, vx, vy, omega_x, omega_y, omega_z,
        );

        // Update velocities
        let (vx_next, vy_next) = update_velocity(
            M,
            mu_s,
            mu_w,
            sin_theta,
            cos_theta,
            vx,
            vy,
            slip_angle,
            slip_angle_prime,
            delta_p,
        )?;

        if vy > 0.0 && vy_next <= 0.0 {
            // Threshold has crossed.
            let (mut vx_refine, mut vy_refine) = (vx, vy);
            let (mut omega_x_refine, mut omega_y_refine, mut omega_z_refine) =
                (omega_x, omega_y, omega_z);
            let mut WzI_refine = WzI;

            // Use binary search to find the precise crossing point
            let mut refine_delta_p = delta_p;
            for _ in 0..8 {
                refine_delta_p /= 2.0;

                let (_, slip_angle_refine, _, slip_angle_prime_refine) =
                    calculate_slip_speeds_and_angles(
                        R,
                        sin_theta,
                        cos_theta,
                        vx_refine,
                        vy_refine,
                        omega_x_refine,
                        omega_y_refine,
                        omega_z_refine,
                    );

                let (vx_test, vy_test) = update_velocity(
                    M,
                    mu_s,
                    mu_w,
                    sin_theta,
                    cos_theta,
                    vx_refine,
                    vy_refine,
                    slip_angle_refine,
                    slip_angle_prime_refine,
                    refine_delta_p,
                )?;

                if vy_test <= 0.0 {
                    // This step is too large.
                    continue;
                }

                // This step doesn't cross threshold, so we can safely update the state.
                vx_refine = vx_test;
                vy_refine = vy_test;

                (omega_x_refine, omega_y_refine, omega_z_refine) = update_angular_velocity(
                    M,
                    R,
                    mu_s,
                    mu_w,
                    sin_theta,
                    cos_theta,
                    omega_x_refine,
                    omega_y_refine,
                    omega_z_refine,
                    slip_angle_refine,
                    slip_angle_prime_refine,
                    refine_delta_p,
                )?;

                let delta_WzI = calculate_work_done(vy_refine, cos_theta, refine_delta_p);
                WzI_refine += delta_WzI;
            }

            // Return the refined state that's as close as possible to threshold
            return Ok((
                vx_refine,
                vy_refine,
                omega_x_refine,
                omega_y_refine,
                omega_z_refine,
                WzI_refine,
            ));
        }

        // Continue with normal update if no refinement needed.
        vx = vx_next;
        vy = vy_next;
        (omega_x, omega_y, omega_z) = update_angular_velocity(
            M,
            R,
            mu_s,
            mu_w,
            sin_theta,
            cos_theta,
            omega_x,
            omega_y,
            omega_z,
            slip_angle,
            slip_angle_prime,
            delta_p,
        )?;

        // Calculate work for this step
        let delta_WzI = calculate_work_done(vy, cos_theta, delta_p);
        WzI += delta_WzI;

        // Update step count
        step_count += 1;
        if step_count > 10_i64.wrapping_mul(max_steps) {
            return Err(Error::Runtime(
                "Solution not found in compression phase".into(),
            ));
        }
    }

    Ok((vx, vy, omega_x, omega_y, omega_z, WzI))
}

/// Run the restitution phase until the work at the cushion (`WzI`) reaches the
/// target rebound work.
///
/// Returns `(vx, vy, omega_x, omega_y, omega_z)`.
///
/// Errors: `ZeroDivisionError` (`max_steps == 0`, `M == 0`, `R == 0`, or
/// `abs(vy) * cos_theta == 0` in the last step);
/// `RuntimeError("Solution not found in restitution phase")` after more than
/// `10 * max_steps` steps.
pub fn restitution_phase(
    M: f64,
    R: f64,
    mu_s: f64,
    mu_w: f64,
    sin_theta: f64,
    cos_theta: f64,
    mut vx: f64,
    mut vy: f64,
    mut omega_x: f64,
    mut omega_y: f64,
    mut omega_z: f64,
    target_work_rebound: f64,
    max_steps: i64,
    delta_p: f64,
) -> Result<(f64, f64, f64, f64, f64)> {
    let mut WzI = 0.0;
    let mut step_count: i64 = 0;

    let delta_p = numba::max(div(target_work_rebound, max_steps as f64)?, delta_p);

    while WzI < target_work_rebound {
        let (_, slip_angle, _, slip_angle_prime) = calculate_slip_speeds_and_angles(
            R, sin_theta, cos_theta, vx, vy, omega_x, omega_y, omega_z,
        );

        let next_delta_WzI = calculate_work_done(vy, cos_theta, delta_p);

        if WzI + next_delta_WzI > target_work_rebound {
            // The next step would pass the threshold, so we refine the step size.
            let remaining_work = target_work_rebound - WzI;

            // Start a binary search.
            let (refine_vx, refine_vy) = (vx, vy);
            let (refine_omega_x, refine_omega_y, refine_omega_z) = (omega_x, omega_y, omega_z);

            // Calculate a smaller delta_p that should be just right.
            let refine_delta_p = div(remaining_work, vy.abs() * cos_theta)?;

            // Apply this refined step
            let (_, slip_angle_refine, _, slip_angle_prime_refine) =
                calculate_slip_speeds_and_angles(
                    R,
                    sin_theta,
                    cos_theta,
                    refine_vx,
                    refine_vy,
                    refine_omega_x,
                    refine_omega_y,
                    refine_omega_z,
                );

            let (refine_vx, refine_vy) = update_velocity(
                M,
                mu_s,
                mu_w,
                sin_theta,
                cos_theta,
                refine_vx,
                refine_vy,
                slip_angle_refine,
                slip_angle_prime_refine,
                refine_delta_p,
            )?;

            let (refine_omega_x, refine_omega_y, refine_omega_z) = update_angular_velocity(
                M,
                R,
                mu_s,
                mu_w,
                sin_theta,
                cos_theta,
                refine_omega_x,
                refine_omega_y,
                refine_omega_z,
                slip_angle_refine,
                slip_angle_prime_refine,
                refine_delta_p,
            )?;

            // Upstream also computes `actual_work = calculate_work_done(...)` and
            // adds it to `refine_WzI`; neither is returned or can raise, so they
            // are left out.

            return Ok((
                refine_vx,
                refine_vy,
                refine_omega_x,
                refine_omega_y,
                refine_omega_z,
            ));
        }

        // Continue with normal update if no refinement needed or if refinement failed
        (vx, vy) = update_velocity(
            M,
            mu_s,
            mu_w,
            sin_theta,
            cos_theta,
            vx,
            vy,
            slip_angle,
            slip_angle_prime,
            delta_p,
        )?;

        (omega_x, omega_y, omega_z) = update_angular_velocity(
            M,
            R,
            mu_s,
            mu_w,
            sin_theta,
            cos_theta,
            omega_x,
            omega_y,
            omega_z,
            slip_angle,
            slip_angle_prime,
            delta_p,
        )?;

        // Calculate work for this step
        let delta_WzI = calculate_work_done(vy, cos_theta, delta_p);
        WzI += delta_WzI;

        // Update step count
        step_count += 1;
        if step_count > 10_i64.wrapping_mul(max_steps) {
            return Err(Error::Runtime(
                "Solution not found in restitution phase".into(),
            ));
        }
    }

    Ok((vx, vy, omega_x, omega_y, omega_z))
}

/// Initialize the state and run both the compression and restitution phases.
///
/// Arguments: mass `M` and radius `R` of the ball, height `h` of the cushion,
/// coefficient of restitution `ee`, sliding friction between ball and table
/// `mu_s` and between ball and cushion `mu_w`, the initial velocity and angular
/// velocity components, the maximum number of integration steps and the
/// impulse step size.
///
/// Returns `(vx, vy, omega_x, omega_y, omega_z)` after the collision.
pub fn solve(
    M: f64,
    R: f64,
    h: f64,
    ee: f64,
    mu_s: f64,
    mu_w: f64,
    vx: f64,
    vy: f64,
    omega_x: f64,
    omega_y: f64,
    omega_z: f64,
    max_steps: i64,
    delta_p: f64,
) -> Result<(f64, f64, f64, f64, f64)> {
    let (sin_theta, cos_theta) = get_sin_and_cos_theta(h, R)?;

    // Run the compression phase
    let (vx, vy, omega_x, omega_y, omega_z, WzI) = compression_phase(
        M, R, mu_s, mu_w, sin_theta, cos_theta, vx, vy, omega_x, omega_y, omega_z, max_steps,
        delta_p,
    )?;

    // Calculate target work for rebound
    let target_work_rebound = ee * ee * WzI;

    // Run the restitution phase
    restitution_phase(
        M,
        R,
        mu_s,
        mu_w,
        sin_theta,
        cos_theta,
        vx,
        vy,
        omega_x,
        omega_y,
        omega_z,
        target_work_rebound,
        max_steps,
        delta_p,
    )
}

/// Convenience method that solves using parameters described in the paper.
///
/// `v0` is the initial speed, `alpha` the incident angle in radians, `omega0S`
/// the initial sidespin and `omega0T` the initial topspin angular velocity.
///
/// Errors: as [`solve`]; plus `ValueError` for an infinite `alpha` (plain
/// Python `math.cos`/`math.sin`).
pub fn solve_paper(
    M: f64,
    R: f64,
    h: f64,
    ee: f64,
    mu_s: f64,
    mu_w: f64,
    v0: f64,
    alpha: f64,
    omega0S: f64,
    omega0T: f64,
    max_steps: i64,
    delta_p: f64,
) -> Result<(f64, f64, f64, f64, f64)> {
    let vx = v0 * py_cos(alpha)?;
    let vy = v0 * py_sin(alpha)?;
    let omega_x = -omega0T * py_sin(alpha)?;
    let omega_y = omega0T * py_cos(alpha)?;
    solve(
        M, R, h, ee, mu_s, mu_w, vx, vy, omega_x, omega_y, omega0S, max_steps, delta_p,
    )
}

/// What [`solve_mathavan`] reads from a cushion segment (upstream's
/// `Cushion` type variable: a linear or a circular segment).
pub trait MathavanCushion {
    /// The height of the cushion.
    fn height(&self) -> f64;

    /// The normal at the ball position, pointing from the cushion toward the
    /// ball (`get_normal_xy`).
    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3];
}

impl MathavanCushion for LinearCushionSegment {
    fn height(&self) -> f64 {
        LinearCushionSegment::height(self)
    }

    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        LinearCushionSegment::get_normal_xy(self, xyz)
    }
}

impl MathavanCushion for CircularCushionSegment {
    fn height(&self) -> f64 {
        CircularCushionSegment::height(self)
    }

    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        CircularCushionSegment::get_normal_xy(self, xyz)
    }
}

/// `m.T` of a 3x3 matrix.
fn transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

/// Run the Mathavan model to simulate the ball-cushion collision.
///
/// This version rotates the ball state into the cushion frame using the same
/// coordinate transformation functions as Han2005. However, because the
/// Mathavan simulation expects the collision approach to be along the positive
/// y-axis, the state is rotated so that the cushion's normal (obtained via
/// `cushion.get_normal_xy`) maps to `(0, 1)`.
///
/// The ball's state is replaced by a new `BallState` (so `t` is `0.0`, as
/// upstream's `BallState(rvw, s)`). The cushion is not modified.
///
/// Errors: as [`solve`].
pub fn solve_mathavan<C: MathavanCushion>(
    ball: &mut Ball,
    cushion: &C,
    max_steps: i64,
    delta_p: f64,
) -> Result<()> {
    let M = ball.params.m;
    let R = ball.params.R;
    let ee = ball.params.e_c;
    let mu = ball.params.f_c;
    let u_s = ball.params.u_s;
    let h = cushion.height();

    let rvw = ball.state.rvw;

    // get_normal_xy points from the cushion toward the ball. Here the normal must point
    // from the ball into the cushion, hence the negation.
    let normal = cushion.get_normal_xy(&ball.xyz()).map(|v| -v);

    // Rotate the ball's state into the cushion frame.
    let psi = ptmath::angle(&normal, &ptmath::utils::X_AXIS);
    let angle_to_rotate = (PI / 2.0) - psi;
    let mut rvw_R = transpose(&ptmath::coordinate_rotation_matrix(
        &transpose(&rvw),
        angle_to_rotate,
    ));

    let vx_rot = rvw_R[1][0];
    let vy_rot = rvw_R[1][1];
    let omega_x_rot = rvw_R[2][0];
    let omega_y_rot = rvw_R[2][1];
    let omega_z_rot = rvw_R[2][2];

    let (vx_final, vy_final, omega_x_final, omega_y_final, omega_z_final) = solve(
        M,
        R,
        h,
        ee,
        u_s,
        mu,
        vx_rot,
        vy_rot,
        omega_x_rot,
        omega_y_rot,
        omega_z_rot,
        max_steps,
        delta_p,
    )?;

    rvw_R[1][0] = vx_final;
    rvw_R[1][1] = vy_final;
    rvw_R[2][0] = omega_x_final;
    rvw_R[2][1] = omega_y_final;
    rvw_R[2][2] = omega_z_final;

    let rvw_final = transpose(&ptmath::coordinate_rotation_matrix(
        &transpose(&rvw_R),
        -angle_to_rotate,
    ));

    ball.state = BallState::new(
        rvw_final,
        final_ball_motion_state(&rvw_final, ball.params.R),
        0.0,
    );
    Ok(())
}

/// Ball-cushion collision resolver for the Mathavan et al. (2010) collision
/// model, for linear cushion segments.
///
/// This work predicts ball bounce angles and bounce speeds for the ball's
/// collisions with a cushion, under the assumption of insignificant cushion
/// deformation. Differential equations are derived for the ball dynamics during
/// the impact and these equations are solved numerically.
///
/// References:
/// Mathavan S, Jackson MR, Parkin RM. A theoretical analysis of billiard
/// ball-cushion dynamics under cushion impacts. Proceedings of the Institution
/// of Mechanical Engineers, Part C. 2010;224(9):1863-1873.
/// doi:10.1243/09544062JMES1964
///
/// Upstream class `Mathavan2010Linear`; the `init=False` fields `model` and
/// `dim` are the methods [`Mathavan2010Linear::model`] and
/// [`Mathavan2010Linear::dim`].
#[derive(Debug, Clone, PartialEq)]
pub struct Mathavan2010Linear {
    /// Maximum number of steps for the numerical integration (default 1000).
    pub max_steps: i64,
    /// Impulse step size (default 0.001).
    pub delta_p: f64,
}

impl Default for Mathavan2010Linear {
    fn default() -> Self {
        Mathavan2010Linear {
            max_steps: 1000,
            delta_p: 0.001,
        }
    }
}

impl Mathavan2010Linear {
    /// `Mathavan2010Linear(max_steps, delta_p)`.
    pub fn new(max_steps: i64, delta_p: f64) -> Self {
        Mathavan2010Linear { max_steps, delta_p }
    }

    /// The model name: `BallLCushionModel.MATHAVAN_2010`.
    pub fn model(&self) -> BallLCushionModel {
        BallLCushionModel::MATHAVAN_2010
    }

    /// The supported dimensionality: [`Dim::TWO`].
    pub fn dim(&self) -> Dim {
        Dim::TWO
    }

    /// Resolve a ball-cushion collision via Mathavan et al. (2010).
    ///
    /// Computes the post-collision linear and angular velocities of a ball
    /// colliding with a cushion, taking into account both ball spin and
    /// frictional effects: the ball's velocity and spin are rotated into the
    /// cushion frame, the compression and restitution phases are integrated
    /// numerically (see [`solve`]) and the result is rotated back. The ball is
    /// modified in place (upstream returns `(ball, cushion)`).
    pub fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_mathavan(ball, cushion, self.max_steps, self.delta_p)
    }
}

/// Ball-cushion collision resolver for the Mathavan et al. (2010) collision
/// model, for circular cushion segments (see [`Mathavan2010Linear`]).
///
/// Upstream class `Mathavan2010Circular`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mathavan2010Circular {
    /// Maximum number of steps for the numerical integration (default 1000).
    pub max_steps: i64,
    /// Impulse step size (default 0.001).
    pub delta_p: f64,
}

impl Default for Mathavan2010Circular {
    fn default() -> Self {
        Mathavan2010Circular {
            max_steps: 1000,
            delta_p: 0.001,
        }
    }
}

impl Mathavan2010Circular {
    /// `Mathavan2010Circular(max_steps, delta_p)`.
    pub fn new(max_steps: i64, delta_p: f64) -> Self {
        Mathavan2010Circular { max_steps, delta_p }
    }

    /// The model name: `BallCCushionModel.MATHAVAN_2010`.
    pub fn model(&self) -> BallCCushionModel {
        BallCCushionModel::MATHAVAN_2010
    }

    /// The supported dimensionality: [`Dim::TWO`].
    pub fn dim(&self) -> Dim {
        Dim::TWO
    }

    /// Resolve a ball-cushion collision via Mathavan et al. (2010); see
    /// [`Mathavan2010Linear::solve`].
    pub fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_mathavan(ball, cushion, self.max_steps, self.delta_p)
    }
}
