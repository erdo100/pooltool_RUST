//! Port of pooltool/physics/resolve/ball_cushion/han_2005/model.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! Inhwan Han (2005), "Dynamics in Carom and Three Cushion Billiards".
//!
//! # Mapping of the Python semantics
//!
//! * `han2005` is plain Python on numpy values. The mass-matrix constants
//!   `II = 2 / 5 * m * R**2`, `A = 7 / 2 / m` and `B = 1 / m` are Python
//!   floats, so `m == 0` (`A`, `B`) and `II == 0` (`-R / II`, `R / II`) raise
//!   `ZeroDivisionError`; everything else is a numpy scalar (`theta_a` is an
//!   `np.float64`) and divides silently. `x**2` of a float is `powf(2.0)`.
//! * The cushion height `h` reaches `han2005` as the `np.float64` `p1[2]` of
//!   the cushion, so `h / R - 1` never raises either.
//! * Quirk (new, for CONTRACT.md 12): `_solve` builds
//!   `BallState(rvw, final_ball_motion_state(rvw, R))` and so resets the
//!   ball's `t` to the `BallState` default `0.0`. The resolver sets
//!   `state.t = event.time` afterwards for collisions, which hides it there.

use crate::compat::numpy::isclose_default;
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::ball_cushion::core::{
    BallCCushionCollisionStrategy, BallLCushionCollisionStrategy, CoreBallCCushionCollision,
    CoreBallLCushionCollision, Cushion,
};
use crate::physics::resolve::ball_cushion::han_2005::properties::{
    get_ball_cushion_friction, get_ball_cushion_restitution,
};
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::physics::utils::final_ball_motion_state;
use crate::ptmath;

/// A Python float division: `ZeroDivisionError` for a zero divisor.
fn py_div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        Err(Error::ZeroDivision("float division by zero".into()))
    } else {
        Ok(a / b)
    }
}

/// `rvw.T` (also its own inverse).
fn transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

/// Inhwan Han (2005) 'Dynamics in Carom and Three Cushion Billiards'.
///
/// `xy_normal` points from the ball into the cushion. Returns the new `rvw`.
///
/// Errors: `AssertionError` unless the velocity in the cushion frame points
/// into the cushion (`rvw_R[1, 0] > 0`) and has no vertical component;
/// `ZeroDivisionError` (see the module docs).
pub fn han2005(
    rvw: &[[f64; 3]; 3],
    xy_normal: &[f64; 3],
    R: f64,
    m: f64,
    h: f64,
    e_c: f64,
    f_c: f64,
) -> Result<[[f64; 3]; 3]> {
    // Change from the table frame to the cushion frame. The cushion frame is defined by
    // the normal vector is parallel with <1,0,0>.
    let psi = ptmath::angle(xy_normal, &ptmath::utils::X_AXIS);
    let mut rvw_R = transpose(&ptmath::coordinate_rotation_matrix(&transpose(rvw), -psi));

    // `assert rvw_R[1, 0] > 0` (a NaN fails it)
    let moving_into_the_cushion = rvw_R[1][0] > 0.0;
    if !moving_into_the_cushion {
        return Err(Error::Assertion(String::new()));
    }
    // `assert np.isclose(rvw_R[1, 2], 0)`
    if !isclose_default(rvw_R[1][2], 0.0) {
        return Err(Error::Assertion(String::new()));
    }

    // Get mu and e
    let e = get_ball_cushion_restitution(&rvw_R, e_c);
    let mu = get_ball_cushion_friction(&rvw_R, f_c);

    // Depends on height of cushion relative to ball
    let theta_a = (h / R - 1.0).asin();
    let sin_a = theta_a.sin();
    let cos_a = theta_a.cos();

    // Eqs 14
    let sx = rvw_R[1][0] * sin_a - rvw_R[1][2] * cos_a + R * rvw_R[2][1];
    let sy = -rvw_R[1][1] - R * rvw_R[2][2] * cos_a + R * rvw_R[2][0] * sin_a;
    let c = -rvw_R[1][0] * cos_a; // 2D assumption

    // Eqs 16
    let II = 2.0 / 5.0 * m * R.powf(2.0);
    let A = py_div(7.0 / 2.0, m)?;
    let B = py_div(1.0, m)?;

    // Eqs 17 & 20
    let PzE = -(1.0 + e) * c / B;
    let abs_s_0 = (sx.powf(2.0) + sy.powf(2.0)).sqrt();
    let PzS = abs_s_0 / A;

    let (PxE, PyE);
    if PzS <= mu * PzE {
        // Eqs 18 Sliding and sticking case
        PxE = sx / A;
        PyE = sy / A;
    } else {
        // Eqs 19 Forward sliding case
        PxE = mu * PzE * sx / abs_s_0;
        PyE = mu * PzE * sy / abs_s_0;
    }

    // Eqs 21 & 22 (transform P from contact normal coordinate frame to rail coordinate frame)
    let PX = -PxE * sin_a - PzE * cos_a;
    let PY = PyE;
    let PZ = PxE * cos_a - PzE * sin_a;

    // Eqs 23
    // Update velocity
    rvw_R[1][0] += PX / m;
    rvw_R[1][1] += PY / m;
    // rvw_R[1,2] += PZ/m

    // Update angular velocity
    rvw_R[2][0] += py_div(-R, II)? * PY * sin_a;
    rvw_R[2][1] += py_div(R, II)? * (PX * sin_a - PZ * cos_a);
    rvw_R[2][2] += py_div(R, II)? * PY * cos_a;

    // Change back to table reference frame
    Ok(transpose(&ptmath::coordinate_rotation_matrix(
        &transpose(&rvw_R),
        psi,
    )))
}

fn solve_impl<C: Cushion>(ball: &mut Ball, cushion: &C) -> Result<()> {
    let normal = cushion.get_normal_xy(&ball.xyz());
    let xy_normal = normal.map(|x| -x);
    let rvw = han2005(
        &ball.state.rvw,
        &xy_normal,
        ball.params.R,
        ball.params.m,
        cushion.height(),
        ball.params.e_c,
        ball.params.f_c,
    )?;

    // `BallState(rvw, s)`: `t` falls back to its default 0.0 (see the module docs)
    ball.state = BallState::new(rvw, final_ball_motion_state(&rvw, ball.params.R), 0.0);

    Ok(())
}

/// Han (2005) ball-linear cushion model (`Han2005Linear`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Han2005Linear;

impl CoreBallLCushionCollision for Han2005Linear {
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        solve_impl(ball, cushion)
    }
}

impl BallLCushionCollisionStrategy for Han2005Linear {
    fn model(&self) -> BallLCushionModel {
        BallLCushionModel::HAN_2005
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}

/// Han (2005) ball-circular cushion model (`Han2005Circular`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Han2005Circular;

impl CoreBallCCushionCollision for Han2005Circular {
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        solve_impl(ball, cushion)
    }
}

impl BallCCushionCollisionStrategy for Han2005Circular {
    fn model(&self) -> BallCCushionModel {
        BallCCushionModel::HAN_2005
    }
    fn dim(&self) -> Dim {
        Dim::TWO
    }
}
