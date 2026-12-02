//! Port of pooltool/physics/resolve/ball_cushion/stronge_compliant/model.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! Ball-cushion collision resolvers using Stronge's compliant collision model
//! (the math is in [`crate::physics::resolve::stronge_compliant`], C06).
//!
//! # Mapping of the Python semantics
//!
//! * `_solve` is plain Python on Python floats and numpy arrays. A Python
//!   float division by zero raises: `beta_t_by_beta_n / omega_ratio**2`
//!   (`omega_ratio == 0`) and `2.5 / ball.params.R` (`R == 0`) give
//!   `Err(Error::ZeroDivision)`. `omega_ratio**2` is `powf(2.0)`.
//! * `assert np.allclose(v_c_f, relative_contact_velocity_f)` is
//!   `Err(Error::Assertion)`.
//! * The `logger.debug(f"...")` calls only format values (they cannot fail)
//!   and are not ported.
//! * The `omega_ratio` field defaults to `1.7` (class default; the default
//!   resolver of CONTRACT.md 4.2 passes `1.8`).

use crate::compat::numpy::allclose_default;
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_cushion::core::{
    BallCCushionCollisionStrategy, BallLCushionCollisionStrategy, CoreBallCCushionCollision,
    CoreBallLCushionCollision, Cushion,
};
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::physics::resolve::stronge_compliant::resolve_collinear_compliant_frictional_inelastic_collision;
use crate::physics::utils::{final_ball_motion_state, surface_velocity};
use crate::ptmath;

/// The default `omega_ratio` of the model classes.
pub const DEFAULT_OMEGA_RATIO: f64 = 1.7;

/// `_solve(ball, cushion, omega_ratio)`: the new `rvw` (the ball is not
/// modified).
fn _solve<C: Cushion>(ball: &Ball, cushion: &C, omega_ratio: f64) -> Result<[[f64; 3]; 3]> {
    let mut rvw = ball.state.rvw;

    let normal_direction = cushion.get_normal_3d(&ball.xyz());
    let neg_normal = normal_direction.map(|x| -x);
    let relative_contact_velocity = surface_velocity(&rvw, &neg_normal, ball.params.R);

    let (v_n_0, v_t_0, tangent_direction) =
        ptmath::decompose_normal_tangent(&relative_contact_velocity, &normal_direction, true);

    // inverse inertia matrix coefficients for sphere half-space collision
    let effective_mass = ball.params.m;
    let beta_t = 3.5;
    let beta_n = 1.0;
    let beta_t_by_beta_n = beta_t / beta_n;

    // `beta_t_by_beta_n / omega_ratio**2`: Python floats
    let omega_ratio_sq = omega_ratio.powf(2.0);
    if omega_ratio_sq.is_infinite() && omega_ratio.is_finite() {
        // Python's float `**` raises on overflow
        return Err(Error::Overflow(
            "(34, 'Numerical result out of range')".into(),
        ));
    }
    if omega_ratio_sq == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }

    let (v_t_f, v_n_f) = resolve_collinear_compliant_frictional_inelastic_collision(
        v_t_0,
        v_n_0,
        effective_mass,
        beta_t,
        beta_n,
        ball.params.f_c,
        ball.params.e_c,
        // Currently k_n is arbitrary: collision outcome depends only on omega_ratio. But
        // if we want to use spring deformation to approximate cushion deformation and
        // duration, this parameter affects that duration.
        1e3,
        beta_t_by_beta_n / omega_ratio_sq,
    )?;

    let Dv_n = (v_n_f - v_n_0) / beta_n;
    for i in 0..3 {
        rvw[1][i] += Dv_n * normal_direction[i];
    }

    let Dv_t = (v_t_f - v_t_0) / beta_t;
    for i in 0..3 {
        rvw[1][i] += Dv_t * tangent_direction[i];
    }
    // `(2.5 / R) * cross(-normal_direction, Dv_t * tangent_direction)`
    if ball.params.R == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }
    let k = 2.5 / ball.params.R;
    let Dv_t_tangent = tangent_direction.map(|x| Dv_t * x);
    let torque = ptmath::cross(&neg_normal, &Dv_t_tangent);
    for i in 0..3 {
        rvw[2][i] += k * torque[i];
    }

    // Calculate final relative contact velocity from stronge output (`v_n_f` and `v_t_f`)
    // and from `rvw` which was modified based on stronge output,
    // then verify that they're equal
    let v_c_f: [f64; 3] =
        std::array::from_fn(|i| v_n_f * normal_direction[i] + v_t_f * tangent_direction[i]);
    let relative_contact_velocity_f = surface_velocity(&rvw, &neg_normal, ball.params.R);
    if !allclose_default(&v_c_f, &relative_contact_velocity_f)? {
        return Err(Error::Assertion(format!(
            "v_c_f={v_c_f:?}, relative_contact_velocity_f={relative_contact_velocity_f:?}"
        )));
    }

    Ok(rvw)
}

fn solve_3d<C: Cushion>(ball: &mut Ball, cushion: &C, omega_ratio: f64) -> Result<()> {
    let rvw = _solve(ball, cushion, omega_ratio)?;
    ball.state.rvw = rvw;
    ball.state.s = final_ball_motion_state(&ball.state.rvw, ball.params.R);
    Ok(())
}

fn solve_2d<C: Cushion>(ball: &mut Ball, cushion: &C, omega_ratio: f64) -> Result<()> {
    let mut rvw = _solve(ball, cushion, omega_ratio)?;
    rvw[1][2] = 0.0;
    ball.state.rvw = rvw;
    ball.state.s = final_ball_motion_state(&ball.state.rvw, ball.params.R);
    Ok(())
}

/// Ball-cushion collision resolver using Stronge's compliant collision model.
///
/// This model accounts for the compliant (spring-like) nature of cushion
/// deformation during collision.
///
/// Attributes:
/// - `omega_ratio`: Frequency ratio omega_t/omega_n controlling collision
///   compliance, must be in range (1, 2). Higher values = stiffer cushion,
///   lower values = softer.
///
/// Notes:
///
/// Architecturally, omega_ratio represents a cushion material property
/// (Poisson's ratio) and should ideally be a cushion attribute rather than a
/// model parameter. However, it is exposed here as a model parameter because
///
/// 1. It's intuitive to adjust, ranging between [1, 2], and representing the
///    ratio of spring coefficients between tangential and normal components.
/// 2. This is the first model requiring cushion material properties, so we
///    defer adding cushion attributes until needed by multiple models.
///
/// When cushion material properties are added to cushion segments, we should
/// add Poisson ratio as a cushion parameter, and use
/// `poisson_ratio_from_omega_ratio()` and `omega_ratio_from_poisson_ratio()`
/// to convert to/from omega_ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrongeCompliantLinear3D {
    /// Frequency ratio omega_t/omega_n (default 1.7).
    pub omega_ratio: f64,
}

impl Default for StrongeCompliantLinear3D {
    fn default() -> Self {
        StrongeCompliantLinear3D {
            omega_ratio: DEFAULT_OMEGA_RATIO,
        }
    }
}

impl CoreBallLCushionCollision for StrongeCompliantLinear3D {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_3d(ball, cushion, self.omega_ratio)
    }
}

impl BallLCushionCollisionStrategy for StrongeCompliantLinear3D {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::STRONGE_COMPLIANT_3D
    }
    fn dim(&self) -> Dim {
        Dim::THREE
    }
}

/// See [`StrongeCompliantLinear3D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrongeCompliantCircular3D {
    /// Frequency ratio omega_t/omega_n (default 1.7).
    pub omega_ratio: f64,
}

impl Default for StrongeCompliantCircular3D {
    fn default() -> Self {
        StrongeCompliantCircular3D {
            omega_ratio: DEFAULT_OMEGA_RATIO,
        }
    }
}

impl CoreBallCCushionCollision for StrongeCompliantCircular3D {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_3d(ball, cushion, self.omega_ratio)
    }
}

impl BallCCushionCollisionStrategy for StrongeCompliantCircular3D {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::STRONGE_COMPLIANT_3D
    }
    fn dim(&self) -> Dim {
        Dim::THREE
    }
}

/// 2D Ball-cushion collision resolver using Stronge's compliant collision
/// model.
///
/// See [`StrongeCompliantLinear3D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrongeCompliantLinear2D {
    /// Frequency ratio omega_t/omega_n (default 1.7).
    pub omega_ratio: f64,
}

impl Default for StrongeCompliantLinear2D {
    fn default() -> Self {
        StrongeCompliantLinear2D {
            omega_ratio: DEFAULT_OMEGA_RATIO,
        }
    }
}

impl CoreBallLCushionCollision for StrongeCompliantLinear2D {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_2d(ball, cushion, self.omega_ratio)
    }
}

impl BallLCushionCollisionStrategy for StrongeCompliantLinear2D {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::STRONGE_COMPLIANT_2D
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}

/// See [`StrongeCompliantLinear2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrongeCompliantCircular2D {
    /// Frequency ratio omega_t/omega_n (default 1.7).
    pub omega_ratio: f64,
}

impl Default for StrongeCompliantCircular2D {
    fn default() -> Self {
        StrongeCompliantCircular2D {
            omega_ratio: DEFAULT_OMEGA_RATIO,
        }
    }
}

impl CoreBallCCushionCollision for StrongeCompliantCircular2D {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_2d(ball, cushion, self.omega_ratio)
    }
}

impl BallCCushionCollisionStrategy for StrongeCompliantCircular2D {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::STRONGE_COMPLIANT_2D
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}
