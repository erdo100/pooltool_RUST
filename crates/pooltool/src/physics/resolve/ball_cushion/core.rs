//! Port of pooltool/physics/resolve/ball_cushion/core.py
//!
//! Work package C15 (see `port/packages.md`).
//!
//! The operations every ball-cushion collision model shares: `make_kiss`
//! (translate the ball so that it nearly touches the cushion) and `resolve`
//! (`make_kiss`, then the model's `solve`).
//!
//! # Mapping of the Python classes
//!
//! * `CoreBallLCushionCollision` and `CoreBallCCushionCollision` (the ABCs)
//!   are the traits [`CoreBallLCushionCollision`] and
//!   [`CoreBallCCushionCollision`]: `solve` is the abstract method,
//!   `make_kiss` and `resolve` are provided and call the free functions
//!   [`make_kiss_linear`] and [`make_kiss_circular`] (so a model, or the
//!   resolver enums of C21, can also call them directly).
//! * The two `Protocol`s (`BallLCushionCollisionStrategy`,
//!   `BallCCushionCollisionStrategy`) add the `dim` and `model` attributes:
//!   [`BallLCushionCollisionStrategy`], [`BallCCushionCollisionStrategy`].
//! * Python's `solve` returns `(ball, cushion)`; the ball is mutated in
//!   place and the cushion is never touched by any model, so Rust's `solve`
//!   takes `&mut Ball` and a shared cushion and returns `Result<()>`. The
//!   same holds for `make_kiss` and `resolve` (which is Python's
//!   `inplace=True`). Python's default `inplace=False` copies both arguments
//!   first; a caller that needs that form clones first (CONTRACT.md 2.8).
//!
//! # Numerics
//!
//! `np.dot` of two 3-vectors is [`blas::ddot`]. `target**2` is a plain
//! Python float power (`powf(2.0)`), `np.sqrt` of a negative number is NaN
//! (numpy does not raise). The divisions by `arm_len` in
//! [`constrain_to_table`] are numpy-scalar or numpy-array divisions and give
//! inf or NaN silently. The only failure is the numba `ZeroDivisionError` of
//! `point_on_line_closest_to_point` for a degenerate linear cushion
//! (`p1 == p2`).

use crate::constants::{self, MIN_DIST};
use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment};
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use crate::ptmath;
use crate::ptmath::compat::blas;
use crate::ptmath::roots::{self, quadratic};

/// Multiplier on `spacer` defining the max `make_kiss` displacement before
/// falling back (Python: the `int` `5`).
///
/// If the velocity-based correction would move the ball more than
/// `FALLBACK_DISPLACEMENT_FACTOR * spacer` (e.g. on a near-grazing
/// trajectory), `make_kiss` falls back to positioning along the cushion
/// normal instead.
pub const FALLBACK_DISPLACEMENT_FACTOR: i64 = 5;

/// Newton iterations of the circular `make_kiss`.
pub const NEWTON_MAX_ITER: usize = 10;
/// Newton convergence tolerance of the circular `make_kiss`.
pub const NEWTON_TOL: f64 = 1e-12;

/// `FALLBACK_DISPLACEMENT_FACTOR * spacer` (Python `int * float`).
fn fallback_limit(spacer: f64) -> f64 {
    FALLBACK_DISPLACEMENT_FACTOR as f64 * spacer
}

/// What the models need from a cushion segment (Python's
/// `pooltool.objects.table.components.Cushion`, the union of the linear and
/// the circular segment).
pub trait Cushion {
    /// The cushion height (`np.float64` upstream).
    fn height(&self) -> f64;
    /// `get_normal_xy`.
    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3];
    /// `get_normal_3d`.
    fn get_normal_3d(&self, xyz: &[f64; 3]) -> [f64; 3];
}

impl Cushion for LinearCushionSegment {
    fn height(&self) -> f64 {
        LinearCushionSegment::height(self)
    }
    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        LinearCushionSegment::get_normal_xy(self, xyz)
    }
    fn get_normal_3d(&self, xyz: &[f64; 3]) -> [f64; 3] {
        LinearCushionSegment::get_normal_3d(self, xyz)
    }
}

impl Cushion for CircularCushionSegment {
    fn height(&self) -> f64 {
        CircularCushionSegment::height(self)
    }
    fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        CircularCushionSegment::get_normal_xy(self, xyz)
    }
    fn get_normal_3d(&self, xyz: &[f64; 3]) -> [f64; 3] {
        CircularCushionSegment::get_normal_3d(self, xyz)
    }
}

/// `BallLCushionCollisionStrategy` (Protocol): what a ball-linear cushion
/// model offers the resolver, on top of [`CoreBallLCushionCollision`].
pub trait BallLCushionCollisionStrategy: CoreBallLCushionCollision {
    /// The model's name (the `model` attribute, an `init=False` field).
    fn model(&self) -> BallLCushionModel;
    /// The dimensionality the model supports (the `dim` attribute).
    fn dim(&self) -> Dim;
}

/// `BallCCushionCollisionStrategy` (Protocol): what a ball-circular cushion
/// model offers the resolver, on top of [`CoreBallCCushionCollision`].
pub trait BallCCushionCollisionStrategy: CoreBallCCushionCollision {
    /// The model's name (the `model` attribute, an `init=False` field).
    fn model(&self) -> BallCCushionModel;
    /// The dimensionality the model supports (the `dim` attribute).
    fn dim(&self) -> Dim;
}

/// Operations used by every ball-linear cushion collision resolver
/// (`CoreBallLCushionCollision`).
pub trait CoreBallLCushionCollision {
    /// Resolve the collision math on the ball as it is (no `make_kiss`).
    /// Python: the abstract `solve`; the cushion is returned unchanged.
    fn solve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()>;

    /// Translate the ball along its velocity so it nearly touches the
    /// cushion. See [`make_kiss_linear`].
    fn make_kiss(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        make_kiss_linear(ball, cushion)
    }

    /// `resolve(ball, cushion, inplace=True)`: `make_kiss`, then `solve`.
    fn resolve(&self, ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
        self.make_kiss(ball, cushion)?;
        self.solve(ball, cushion)
    }
}

/// Operations used by every ball-circular cushion collision resolver
/// (`CoreBallCCushionCollision`).
pub trait CoreBallCCushionCollision {
    /// Resolve the collision math on the ball as it is (no `make_kiss`).
    /// Python: `solve` (declared by the Protocol); the cushion is returned
    /// unchanged.
    fn solve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()>;

    /// Translate the ball along its velocity so it nearly touches the
    /// cushion. See [`make_kiss_circular`].
    fn make_kiss(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        make_kiss_circular(ball, cushion)
    }

    /// `resolve(ball, cushion, inplace=True)`: `make_kiss`, then `solve`.
    fn resolve(&self, ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
        self.make_kiss(ball, cushion)?;
        self.solve(ball, cushion)
    }
}

/// `CoreBallLCushionCollision.make_kiss`: translate the ball along its
/// velocity so it nearly touches the cushion.
///
/// The cushion is modeled as a thin cylinder of radius `cushion.nose_radius`
/// around the line through `p1` and `p2`. Solves a quadratic equation for the
/// time offset t such that the ball's perpendicular distance to the cushion
/// line equals `R + nose_radius + spacer`, then moves the ball to `r + t * v`.
/// The smallest-magnitude real root is chosen.
///
/// If the ball is nontranslating, if the quadratic has no real root (which
/// happens when the velocity is parallel to the cushion axis, leaving no
/// perpendicular component to travel along), or if the displacement would
/// exceed `FALLBACK_DISPLACEMENT_FACTOR * spacer` (e.g. on a near-grazing
/// trajectory), falls back to positioning along the perpendicular from the
/// cushion line.
pub fn make_kiss_linear(ball: &mut Ball, cushion: &LinearCushionSegment) -> Result<()> {
    let r = ball.state.rvw[0];
    let v = ball.state.rvw[1];
    let R = ball.params.R;
    let spacer = MIN_DIST;

    if constants::is_nontranslating(ball.state.s) {
        return apply_fallback_positioning_linear(ball, cushion, spacer);
    }

    let u = cushion.unit_axis();
    let q0: [f64; 3] = std::array::from_fn(|i| r[i] - cushion.p1[i]);
    let v_dot_u = blas::ddot(&v, &u);
    let v_perp: [f64; 3] = std::array::from_fn(|i| v[i] - v_dot_u * u[i]);
    let q0_dot_u = blas::ddot(&q0, &u);
    let q0_perp: [f64; 3] = std::array::from_fn(|i| q0[i] - q0_dot_u * u[i]);
    let target = R + cushion.nose_radius + spacer;

    let alpha = blas::ddot(&v_perp, &v_perp);
    let beta = 2.0 * blas::ddot(&q0_perp, &v_perp);
    let gamma = blas::ddot(&q0_perp, &q0_perp) - target.powf(2.0);

    let roots_complex = quadratic::solve(alpha, beta, gamma);
    let t = roots::get_real_smallest_magnitude_root(
        &roots_complex,
        roots::ABS_OR_REL_CUTOFF,
        roots::RTOL,
        roots::ATOL,
    );

    if !t.is_finite() {
        return apply_fallback_positioning_linear(ball, cushion, spacer);
    }

    let tv: [f64; 3] = v.map(|x| t * x);
    if ptmath::norm3d(&tv) > fallback_limit(spacer) {
        return apply_fallback_positioning_linear(ball, cushion, spacer);
    }

    let candidate: [f64; 3] = std::array::from_fn(|i| r[i] + tv[i]);
    ball.state.rvw[0] =
        constrain_to_table(&candidate, cushion, R, ball.state.s == constants::AIRBORNE)?;

    Ok(())
}

/// `CoreBallCCushionCollision.make_kiss`: translate the ball along its
/// velocity so it nearly touches the cushion.
///
/// The cushion nose is a tube of radius `cushion.nose_radius` around the nose
/// circle of radius `cushion.radius`. Newton's method on the time offset t
/// finds where the distance from the ball's center to the nose circle equals
/// `R + nose_radius + spacer`, then the ball moves to `r + t * v`. Starting
/// from t = 0 selects the nearest such offset. A ball on the table has no
/// vertical velocity, so for it this is the horizontal rewind to the
/// effective contact radius the detector uses.
///
/// If the ball is nontranslating, if Newton does not converge (velocity
/// nearly tangent to the surface), or if the displacement would exceed
/// `FALLBACK_DISPLACEMENT_FACTOR * spacer`, falls back to positioning along
/// the surface normal.
pub fn make_kiss_circular(ball: &mut Ball, cushion: &CircularCushionSegment) -> Result<()> {
    let r = ball.state.rvw[0];
    let v = ball.state.rvw[1];
    let R = ball.params.R;
    let spacer = MIN_DIST;
    let target = R + cushion.nose_radius + spacer;

    if constants::is_nontranslating(ball.state.s) {
        return apply_fallback_positioning_circular(ball, cushion, spacer);
    }

    let mut t = 0.0;
    let mut converged = false;
    for _ in 0..NEWTON_MAX_ITER {
        let pos: [f64; 3] = std::array::from_fn(|i| r[i] + t * v[i]);
        let nose = cushion.nearest_nose_point(&pos);
        let offset: [f64; 3] = std::array::from_fn(|i| pos[i] - nose[i]);
        let dist = ptmath::norm3d(&offset);
        if dist == 0.0 {
            break;
        }
        let residual = dist - target;
        if residual.abs() < NEWTON_TOL {
            converged = true;
            break;
        }
        // `np.dot(offset, v) / dist`: np.float64 over a nonzero float
        let slope = blas::ddot(&offset, &v) / dist;
        if slope == 0.0 {
            break;
        }
        t -= residual / slope;
    }

    if !converged {
        return apply_fallback_positioning_circular(ball, cushion, spacer);
    }

    let tv: [f64; 3] = v.map(|x| t * x);
    if ptmath::norm3d(&tv) > fallback_limit(spacer) {
        return apply_fallback_positioning_circular(ball, cushion, spacer);
    }

    let candidate: [f64; 3] = std::array::from_fn(|i| r[i] + tv[i]);
    ball.state.rvw[0] = constrain_to_table_circular(
        &candidate,
        cushion,
        R,
        target,
        ball.state.s == constants::AIRBORNE,
    );

    Ok(())
}

/// Place the ball at `R + nose_radius + spacer` from the cushion line along
/// the perpendicular.
///
/// Used when the ball is nontranslating (no velocity to trace back along) or
/// when the velocity-based correction would produce an excessive
/// displacement.
fn apply_fallback_positioning_linear(
    ball: &mut Ball,
    cushion: &LinearCushionSegment,
    spacer: f64,
) -> Result<()> {
    let R = ball.params.R;
    let c = ptmath::point_on_line_closest_to_point(&cushion.p1, &cushion.p2, &ball.state.rvw[0])?;
    let diff: [f64; 3] = std::array::from_fn(|i| ball.state.rvw[0][i] - c[i]);
    let direction = ptmath::unit_vector(&diff, false);
    let reach = R + cushion.nose_radius + spacer;
    let candidate: [f64; 3] = std::array::from_fn(|i| c[i] + reach * direction[i]);
    ball.state.rvw[0] =
        constrain_to_table(&candidate, cushion, R, ball.state.s == constants::AIRBORNE)?;

    Ok(())
}

/// Rotate `pos` around the cushion axis to enforce the ball's table
/// constraint.
///
/// For non-airborne balls, the constraint is `z == R` exactly: the ball must
/// rest on the table. The perpendicular from the cushion line can place the
/// candidate either above or below R, and both directions need correcting:
/// above is unphysical lift (artificial PE gain), below is table penetration.
///
/// For airborne balls, the constraint is `z >= R`: only lift when below R.
///
/// The rotation preserves the arm length (distance from cushion line) and
/// keeps the ball on its original side around the axis. When the ball sits
/// exactly on the vertical through the cushion axis it has no side to
/// preserve, and the positive side is chosen arbitrarily.
pub fn constrain_to_table(
    pos: &[f64; 3],
    cushion: &LinearCushionSegment,
    R: f64,
    airborne: bool,
) -> Result<[f64; 3]> {
    if airborne && pos[2] >= R {
        return Ok(*pos);
    }

    if pos[2] == R {
        return Ok(*pos);
    }

    let c = ptmath::point_on_line_closest_to_point(&cushion.p1, &cushion.p2, pos)?;
    let arm: [f64; 3] = std::array::from_fn(|i| pos[i] - c[i]);
    let arm_len = ptmath::norm3d(&arm);
    // numpy array and numpy scalar divisions: inf or NaN, never an exception
    let direction: [f64; 3] = arm.map(|x| x / arm_len);

    let u = cushion.unit_axis();
    let z_hat = [0.0, 0.0, 1.0];
    let h_hat = [u[1], -u[0], 0.0];

    let a = (R - c[2]) / arm_len;
    let side = if blas::ddot(&direction, &h_hat) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let b = side * (1.0 - a * a).sqrt();
    let new_direction: [f64; 3] = std::array::from_fn(|i| a * z_hat[i] + b * h_hat[i]);

    Ok(std::array::from_fn(|i| c[i] + arm_len * new_direction[i]))
}

/// Place the ball `R + nose_radius + spacer` from the nose circle along the
/// surface normal.
///
/// Used when the ball is nontranslating (no velocity to trace back along) or
/// when the velocity-based correction fails or would produce an excessive
/// displacement.
fn apply_fallback_positioning_circular(
    ball: &mut Ball,
    cushion: &CircularCushionSegment,
    spacer: f64,
) -> Result<()> {
    let R = ball.params.R;
    let target = R + cushion.nose_radius + spacer;
    let pos = ball.state.rvw[0];
    let nose = cushion.nearest_nose_point(&pos);
    let normal = cushion.get_normal_3d(&pos);
    let candidate: [f64; 3] = std::array::from_fn(|i| nose[i] + target * normal[i]);
    ball.state.rvw[0] = constrain_to_table_circular(
        &candidate,
        cushion,
        R,
        target,
        ball.state.s == constants::AIRBORNE,
    );

    Ok(())
}

/// Rotate `pos` about the nose circle to enforce the ball's table
/// constraint.
///
/// For non-airborne balls, the constraint is `z == R` exactly: the ball must
/// rest on the table. The surface normal tilts downward for a ball on the
/// table, so the fallback can place the candidate above or below R, and both
/// directions need correcting.
///
/// For airborne balls, the constraint is `z >= R`: only lift when below R.
///
/// The rotation is in the meridian plane, so it preserves the ball's azimuth
/// and its distance `target` to the nose circle: the ball lands at height `R`
/// at the horizontal distance from the axis where a center at that height is
/// `target` away, on whichever side of the nose circle the ball already is.
pub fn constrain_to_table_circular(
    pos: &[f64; 3],
    cushion: &CircularCushionSegment,
    R: f64,
    target: f64,
    airborne: bool,
) -> [f64; 3] {
    if airborne && pos[2] >= R {
        return *pos;
    }

    if pos[2] == R {
        return *pos;
    }

    let radial = [pos[0] - cushion.center[0], pos[1] - cushion.center[1], 0.0];
    let norm = ptmath::norm3d(&radial);
    let direction: [f64; 3] = if norm > 0.0 {
        radial.map(|x| x / norm)
    } else {
        [1.0, 0.0, 0.0]
    };
    let reach = (target.powf(2.0) - (R - cushion.height()).powf(2.0)).sqrt();
    let horizontal = if norm < cushion.radius {
        cushion.radius - reach
    } else {
        cushion.radius + reach
    };
    let mut placed: [f64; 3] =
        std::array::from_fn(|i| cushion.center[i] + horizontal * direction[i]);
    placed[2] = R;
    placed
}
