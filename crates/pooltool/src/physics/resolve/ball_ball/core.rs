//! Port of pooltool/physics/resolve/ball_ball/core.py
//!
//! Work package C14 (see `port/packages.md`).
//!
//! The `BallBallCollisionStrategy` protocol and the operations every ball-ball
//! resolver shares (`CoreBallBallCollision`): `make_kiss`,
//! `resolve_continually_touching` and `resolve`. Python's ABC with the abstract
//! `solve` is the trait [`BallBallCollisionStrategy`] here: the shared operations
//! are its provided methods and also free functions ([`make_kiss`],
//! [`resolve_continually_touching`]).
//!
//! Python's `resolve(ball1, ball2, inplace=False)` is `resolve` that always mutates
//! (CONTRACT.md 2.8): a caller that needs the non-inplace form clones first.
//!
//! Arithmetic: this file is plain Python (no `@jit`), so `np.dot` is a BLAS `ddot`
//! ([`ddot`]) and `x**2` of a float is `pow(x, 2.0)` (CONTRACT.md 5.1).

use crate::compat::numpy::allclose;
use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::BallBallModel;
use crate::ptmath::compat::blas::ddot;
use crate::ptmath::roots::{
    ABS_OR_REL_CUTOFF, ATOL, RTOL, get_real_smallest_magnitude_root, quadratic,
};
use crate::ptmath::{cross, norm3d, unit_vector};

type Vec3 = [f64; 3];

const Z_HAT: Vec3 = [0.0, 0.0, 1.0];
const X_HAT: Vec3 = [1.0, 0.0, 0.0];
const XY_MASK: Vec3 = [1.0, 1.0, 0.0];

/// `a + b` elementwise.
fn add(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

/// `a - b` elementwise.
fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// `s * a` elementwise.
fn scale(s: f64, a: &Vec3) -> Vec3 {
    a.map(|x| s * x)
}

/// Ball-ball collision models must satisfy this protocol, and (as the provided
/// methods) inherit the operations of `CoreBallBallCollision`.
pub trait BallBallCollisionStrategy {
    /// The `model` field (`init=False`).
    fn model(&self) -> BallBallModel;

    /// The `dim` field (`init=False`).
    fn dim(&self) -> Dim;

    /// This method resolves a ball-ball collision
    fn solve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()>;

    /// Position balls at precise target separation before collision resolution.
    ///
    /// See [`make_kiss`].
    fn make_kiss(&self, ball1: &mut Ball, ball2: &mut Ball) {
        make_kiss(ball1, ball2)
    }

    /// Prevent repeated collision detection for nearly-touching balls moving in
    /// unison.
    ///
    /// See [`resolve_continually_touching`].
    fn resolve_continually_touching(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        resolve_continually_touching(ball1, ball2)
    }

    /// `resolve(ball1, ball2, inplace=True)`: `make_kiss`, then `solve`, then
    /// `resolve_continually_touching`.
    fn resolve(&self, ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
        self.make_kiss(ball1, ball2);
        self.solve(ball1, ball2)?;
        self.resolve_continually_touching(ball1, ball2)?;
        Ok(())
    }
}

/// Position balls at precise target separation before collision resolution.
///
/// This method adjusts ball positions so their centers are separated by exactly
/// `R1 + R2 + spacer`, where `spacer` is a small epsilon to prevent ball
/// intersection that occurs due to floating-point precision if an explicit spacer
/// is not added, and then enforces each ball's table constraint without disturbing
/// that separation.
///
/// The primary method solves a quadratic equation for the time offset t at which
/// the balls, each moving along its own straight-line trajectory
/// `r + t * v`, are at the target separation. The smallest-magnitude real root
/// is chosen. Acceleration terms are assumed negligible.
///
/// If both balls are non-translating, if the quadratic has no real root (e.g. a
/// grazing trajectory), or if the midpoint (collision point) shifts by more than
/// 5x the spacer (which can occur if balls are moving with nearly the same
/// velocity), a fallback strategy is used that moves the balls uniformly along the
/// line of centers until they're separated by the target distance.
///
/// The time offset may be negative (overlapping balls are rewound) or positive
/// (separated balls are advanced); the smallest-magnitude root is taken either way.
///
/// Either strategy can leave a ball at a physically wrong height: the fallback
/// moves both balls along a tilted line of centers when one is airborne, and the
/// primary method can carry an airborne ball through the table, e.g. rewinding a
/// just-launched ball backward along its upward velocity or advancing a landing
/// ball forward along its downward one. Such balls are lifted by sliding them
/// along the sphere of radius `R1 + R2 + spacer` centered on the other ball, so
/// the separation is preserved exactly. See [`_constrain_to_table`].
///
/// Modifies `ball1` and `ball2` in place with adjusted positions.
pub fn make_kiss(ball1: &mut Ball, ball2: &mut Ball) {
    let r1 = ball1.state.rvw[0];
    let r2 = ball2.state.rvw[0];
    let v1 = ball1.state.rvw[1];
    let v2 = ball2.state.rvw[1];

    let spacer = constants::MIN_DIST;
    let target = ball1.params.R + ball2.params.R + spacer;

    let both_nontranslating =
        constants::is_nontranslating(ball1.state.s) && constants::is_nontranslating(ball2.state.s);
    let (use_velocity, mut r1_corrected, mut r2_corrected) = if both_nontranslating {
        (false, r1, r2)
    } else {
        _velocity_positions(&r1, &r2, &v1, &v2, target, spacer)
    };

    if !use_velocity {
        (r1_corrected, r2_corrected) = _fallback_positions(&r1, &r2, target);
    }

    (r1_corrected, r2_corrected) = _constrain_to_table(
        ball1,
        ball2,
        &r1_corrected,
        &r2_corrected,
        target,
        use_velocity,
    );

    ball1.state.rvw[0] = r1_corrected;
    ball2.state.rvw[0] = r2_corrected;
}

/// Prevent repeated collision detection for nearly-touching balls moving in unison.
///
/// This method is called to handle rare cases where balls are moving with very
/// similar velocities. This can happen in some edge cases when frozen balls in a
/// perfect line are given energy along their line, (e.g. Newton's cradle). Without
/// intervention, the balls repeatedly trigger events microseconds apart that stall
/// progression of the simulation, sometimes indefinitely, via an explosion of
/// events.
///
/// This is an unfortunate consequence of modeling non-instantaneous multibody
/// collisions using instantaneous pairwise collisions, and resolving it requires
/// some phenomonelogical intervention that hopefully appears to be realistic,
/// despite it not being grounded in theory.
///
/// The solution is applied in this method, and uses a momentum transfer mechanism:
/// the "chased" ball (slower in the line-of-centers direction) steals a fraction of
/// the "chaser's" radial momentum. This creates gradual separation over time,
/// preventing the balls from triggering repeated collision events while maintaining
/// physically plausible behavior.
///
/// Algorithm:
/// 1. Projects velocities onto line of centers to get radial components
/// 2. If radial relative velocity is below threshold (< 1mm/s):
///    - Identifies which ball is "chasing" (higher radial velocity)
///    - Chased ball steals 10% of chaser's radial momentum
///    - Chaser loses this momentum, chased gains it
/// 3. Tangential velocity components remain unchanged
///
/// Notes:
/// - Practically speaking, this is a no-op method for all but the most contrived
///   simulation conditions.
/// - Upstream asserts momentum conservation with `np.allclose(.., rtol=1e-10)`;
///   an `AssertionError` is possible (for example with huge velocities) and is
///   returned as [`Error::Assertion`].
pub fn resolve_continually_touching(ball1: &mut Ball, ball2: &mut Ball) -> Result<()> {
    let r1 = ball1.state.rvw[0];
    let r2 = ball2.state.rvw[0];
    let v1 = ball1.state.rvw[1];
    let v2 = ball2.state.rvw[1];

    let v1_speed = norm3d(&v1);
    let v2_speed = norm3d(&v2);
    let both_moving = v1_speed > 0.0 && v2_speed > 0.0;

    if !both_moving {
        return Ok(());
    }

    let theft_fraction = 0.10;
    let velocity_similarity_threshold = 0.9;

    let line_of_centers = unit_vector(&sub(&r2, &r1), false);

    // Velocities projected onto the line of centers (loc).
    let v1_loc = ddot(&v1, &line_of_centers);
    let v2_loc = ddot(&v2, &line_of_centers);

    let cosine_similarity = ddot(&v1, &v2) / (v1_speed * v2_speed);
    let velocities_aligned = cosine_similarity > velocity_similarity_threshold;

    if (v2_loc - v1_loc).abs() < 0.01 && velocities_aligned {
        let (chaser_loc_vel, ball1_is_chaser) = if v1_loc > v2_loc {
            (v1_loc, true)
        } else {
            (v2_loc, false)
        };

        // Chased ball steals fraction of chaser's line of centers momentum
        // FIXME: We assume equal mass, so transfer velocity directly
        let stolen_loc_velocity = chaser_loc_vel * theft_fraction;

        let (v1_loc_new, v2_loc_new) = if ball1_is_chaser {
            (v1_loc - stolen_loc_velocity, v2_loc + stolen_loc_velocity)
        } else {
            (v1_loc + stolen_loc_velocity, v2_loc - stolen_loc_velocity)
        };

        // `v1 - v1_loc * line_of_centers + v1_loc_new * line_of_centers`
        let v1_corrected: Vec3 = std::array::from_fn(|i| {
            v1[i] - v1_loc * line_of_centers[i] + v1_loc_new * line_of_centers[i]
        });
        let v2_corrected: Vec3 = std::array::from_fn(|i| {
            v2[i] - v2_loc * line_of_centers[i] + v2_loc_new * line_of_centers[i]
        });

        let momentum_before = add(&v1, &v2);
        let momentum_after = add(&v1_corrected, &v2_corrected);
        if !allclose(&momentum_before, &momentum_after, 1e-10, 1e-8, false)? {
            return Err(Error::Assertion(String::new()));
        }

        ball1.state.rvw[1] = v1_corrected;
        ball2.state.rvw[1] = v2_corrected;
    }

    Ok(())
}

/// Move both balls along their own velocities to the target separation.
///
/// Solves `|(r2 + t v2) - (r1 + t v1)| == target` for the smallest-magnitude real
/// time offset t, which is negative for overlapping balls and positive for separated
/// ones, and returns the shifted positions.
///
/// Returns whether the correction is usable, followed by the corrected positions. The
/// correction is unusable, and the original positions are returned, when the
/// quadratic has no real root (e.g. a grazing trajectory) or when the midpoint
/// shifts by more than 5x the spacer (balls moving with nearly the same
/// velocity).
pub(crate) fn _velocity_positions(
    r1: &Vec3,
    r2: &Vec3,
    v1: &Vec3,
    v2: &Vec3,
    target: f64,
    spacer: f64,
) -> (bool, Vec3, Vec3) {
    let b = sub(v2, v1);
    let c = sub(r2, r1);
    let alpha = ddot(&b, &b);
    let beta = 2.0 * ddot(&b, &c);
    // Plain Python `target**2`: `pow(target, 2.0)`.
    let gamma = ddot(&c, &c) - target.powf(2.0);
    let roots_complex = quadratic::solve(alpha, beta, gamma);
    let t = get_real_smallest_magnitude_root(&roots_complex, ABS_OR_REL_CUTOFF, RTOL, ATOL);

    if !t.is_finite() {
        return (false, *r1, *r2);
    }

    let r1_corrected: Vec3 = std::array::from_fn(|i| r1[i] + t * v1[i]);
    let r2_corrected: Vec3 = std::array::from_fn(|i| r2[i] + t * v2[i]);

    let shift: Vec3 =
        std::array::from_fn(|i| (r1_corrected[i] + r2_corrected[i] - r1[i] - r2[i]) / 2.0);
    let midpoint_shift = norm3d(&shift);
    if midpoint_shift > 5.0 * spacer {
        return (false, *r1, *r2);
    }

    (true, r1_corrected, r2_corrected)
}

/// Move both balls uniformly along the line of centers to the target separation.
///
/// Used when the balls are nontranslating (no velocity to trace back along), when the
/// velocity-based correction has no real root, or when it would shift the collision
/// point excessively.
///
/// Balls at exactly the same position give NaN (`unit_vector` of the zero vector).
pub(crate) fn _fallback_positions(r1: &Vec3, r2: &Vec3, target: f64) -> (Vec3, Vec3) {
    let delta = sub(r2, r1);
    let direction = unit_vector(&delta, false);
    let correction = target - norm3d(&delta);
    let half = correction / 2.0;
    (
        std::array::from_fn(|i| r1[i] - half * direction[i]),
        std::array::from_fn(|i| r2[i] + half * direction[i]),
    )
}

/// Whether a ball at height `z` breaks its table constraint.
///
/// Non-airborne balls must rest exactly on the table (`z == R`); both lift and
/// penetration are violations. Airborne balls must only stay above it (`z >= R`).
pub(crate) fn _violates_table(ball: &Ball, z: f64) -> bool {
    let s: MotionState = ball.state.s;
    if s == constants::AIRBORNE {
        return z < ball.params.R;
    }

    z != ball.params.R
}

/// Lift any ball that violates its table constraint, preserving the separation.
///
/// Each violating ball is slid along the sphere of radius `target` centered on the
/// other ball's current position until its center is at height `R`, so the
/// separation set by [`make_kiss`] survives intact. The deeper ball is lifted first,
/// about the other ball's uncorrected position; the second lift then pivots on the
/// first ball's corrected position. Each lift moves only one ball, so the second
/// cannot undo the first.
///
/// A resting ball displaced by the fallback is the exception. Only the fallback can
/// move a resting ball vertically, and it does so along a line of centers that is
/// nearly vertical whenever the displacement is appreciable. Sliding the resting ball
/// back along the sphere would then trade a sub-micron height error for a horizontal
/// move of order `sqrt(2 * target * dz)`, hundreds of times larger, teleporting a
/// ball that never moved. Instead the resting ball returns straight to the table and
/// the airborne ball, which is free to move, absorbs the correction; see
/// [`_lift_vertically`].
///
/// Args:
/// - use_velocity: If true, each ball is lifted within the vertical plane of its own
///   velocity (the plane its flight actually occupied), which is the right choice
///   after the velocity-based correction. If false, as after the fallback, the
///   vertical plane through both centers is used instead.
pub(crate) fn _constrain_to_table(
    ball1: &Ball,
    ball2: &Ball,
    r1: &Vec3,
    r2: &Vec3,
    target: f64,
    use_velocity: bool,
) -> (Vec3, Vec3) {
    let balls = [ball1, ball2];
    let mut positions = [*r1, *r2];

    // `sorted((0, 1), key=lambda i: positions[i][2])`: a stable sort, so the order
    // is swapped only when `z1 < z0` (a NaN key compares false either way).
    let order = if positions[1][2] < positions[0][2] {
        [1, 0]
    } else {
        [0, 1]
    };

    for i in order {
        if !_violates_table(balls[i], positions[i][2]) {
            continue;
        }

        let mover = positions[i];
        let pivot = positions[1 - i];
        let R = balls[i].params.R;

        if !use_velocity && balls[i].state.s != constants::AIRBORNE {
            let (lifted, pivot_new) = _lift_vertically(&mover, &pivot, target, R);
            positions[i] = lifted;
            positions[1 - i] = pivot_new;
            continue;
        }

        let velocity = if use_velocity {
            balls[i].state.rvw[1]
        } else {
            [0.0; 3]
        };
        positions[i] = _lift_to_height(&mover, &pivot, target, R, &velocity);
    }

    (positions[0], positions[1])
}

/// Move `mover` straight to height `R` and re-space `pivot` along the line of centers.
///
/// Used for a resting ball that the fallback pushed off the table. Its horizontal
/// position is left untouched and only its height is restored. The other ball must be
/// airborne (two resting balls share a horizontal line of centers and are never pushed
/// vertically), so it is free to move: it is placed at distance `d` from the lifted
/// mover along the original line of centers. This also covers the geometry where the
/// pivot sits more than `d` above the table, which no slide along the sphere could
/// solve.
pub(crate) fn _lift_vertically(mover: &Vec3, pivot: &Vec3, d: f64, R: f64) -> (Vec3, Vec3) {
    // `mover * XY_MASK + R * Z_HAT`
    let lifted: Vec3 = std::array::from_fn(|i| mover[i] * XY_MASK[i] + R * Z_HAT[i]);
    let direction = unit_vector(&sub(pivot, &lifted), false);
    (lifted, add(&lifted, &scale(d, &direction)))
}

/// Slide `mover` along the sphere of radius `d` around `pivot` until its height is `R`.
///
/// Every point at distance `d` from `pivot` lies on a sphere around it. Cutting
/// that sphere with a vertical plane through `mover` gives a circle along which
/// `mover` can slide without changing its distance to `pivot`. The plane is the
/// one containing `velocity`, so the correction stays inside the ball's own plane
/// of flight and introduces no sideways nudge. With no horizontal velocity, or if
/// that plane's circle never reaches height `R` (its center sits at `pivot`'s
/// height, so this happens only when `pivot` is itself sunk deeper than the circle's
/// radius, i.e. a near-grazing cut with both balls below the table), the vertical
/// plane through both centers is used instead; it passes through `pivot`, so its
/// circle is a great circle that reaches `R` whenever `pivot` is within `d` of it.
///
/// Of the two points on the circle at height `R`, the one on `mover`'s side of
/// the circle's vertical center line is chosen. That point is simultaneously the
/// nearest one, the smallest correction, and the one that never passes `mover`
/// through `pivot`. If `mover` sits exactly on that center line, the positive
/// side is chosen arbitrarily.
pub(crate) fn _lift_to_height(mover: &Vec3, pivot: &Vec3, d: f64, R: f64, velocity: &Vec3) -> Vec3 {
    let mut e1 = _centers_plane_axis(mover, pivot);

    let horizontal_velocity: Vec3 = std::array::from_fn(|i| velocity[i] * XY_MASK[i]);
    if norm3d(&horizontal_velocity) > 0.0 {
        let e1_velocity = unit_vector(&horizontal_velocity, false);
        if _circle_reaches_height(mover, pivot, d, R, &e1_velocity) {
            e1 = e1_velocity;
        }
    }

    let (center, radius) = _circle_on_sphere(mover, pivot, d, &e1);
    let a = (R - center[2]) / radius;
    let side = if ddot(&sub(mover, &center), &e1) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let b = side * (1.0 - a * a).sqrt();

    // `center + radius * (b * e1 + a * Z_HAT)`
    std::array::from_fn(|i| center[i] + radius * (b * e1[i] + a * Z_HAT[i]))
}

/// Horizontal unit vector from `pivot` toward `mover`.
///
/// When `mover` is directly above or below `pivot` there is no such direction,
/// and the x-axis is chosen arbitrarily.
pub(crate) fn _centers_plane_axis(mover: &Vec3, pivot: &Vec3) -> Vec3 {
    let diff = sub(mover, pivot);
    let horizontal: Vec3 = std::array::from_fn(|i| diff[i] * XY_MASK[i]);
    if norm3d(&horizontal) == 0.0 {
        return X_HAT;
    }

    unit_vector(&horizontal, false)
}

/// Center and radius of the circle cut from the sphere by a vertical plane.
///
/// The sphere has radius `d` around `pivot`. The plane passes through `mover`
/// and is spanned by the horizontal unit vector `e1` and the vertical.
pub(crate) fn _circle_on_sphere(mover: &Vec3, pivot: &Vec3, d: f64, e1: &Vec3) -> (Vec3, f64) {
    let normal = cross(e1, &Z_HAT);
    let offset = ddot(&sub(mover, pivot), &normal);
    let center: Vec3 = std::array::from_fn(|i| pivot[i] + offset * normal[i]);
    let radius = (d * d - offset * offset).sqrt();

    (center, radius)
}

/// Whether the circle cut by the vertical plane along `e1` reaches height `R`.
pub(crate) fn _circle_reaches_height(
    mover: &Vec3,
    pivot: &Vec3,
    d: f64,
    R: f64,
    e1: &Vec3,
) -> bool {
    let (center, radius) = _circle_on_sphere(mover, pivot, d, e1);
    (R - center[2]).abs() <= radius
}
