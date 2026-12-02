//! Port of pooltool/physics/resolve/ball_table/core.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The ball-table collision interface. Python has a `Protocol`
//! (`BallTableCollisionStrategy`: `resolve`, `make_kiss`, `solve`) and an ABC
//! with the shared operations (`CoreBallTableCollision`); both are the one
//! trait [`CoreBallTableCollision`] here (also exported as
//! [`BallTableCollisionStrategy`]).
//!
//! # Mapping of the Python semantics
//!
//! * `resolve(ball, inplace)` becomes `resolve(&mut Ball)`, which always acts in
//!   place (CONTRACT.md 2.8): a caller that wants `inplace=False` clones first.
//!   Python returns the ball; here the ball the caller passed is the result.
//! * The protocol declares no `dim` attribute (see its docstring upstream), so
//!   ball-table models have no `dim()`.
//! * [`bounce_height`] takes Python floats (`vz**2` is `pow`, `/ g` raises
//!   `ZeroDivisionError` for `g == 0`). The two resolvers call it with a
//!   `np.float64` (`rvw[1, 2]`): numpy scalars divide by zero silently, which
//!   is [`bounce_height_np`].

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;

/// Return how high a ball with outgoing positive z-velocity will bounce.
///
/// Measured as distance from table to bottom of ball.
///
/// Both arguments are Python floats: `ZeroDivisionError` when `g == 0`,
/// `OverflowError` when `vz**2` overflows.
pub fn bounce_height(vz: f64, g: f64) -> Result<f64> {
    let vz2 = vz.powf(2.0);
    if vz2.is_infinite() && vz.is_finite() {
        return Err(Error::Overflow(
            "(34, 'Numerical result out of range')".into(),
        ));
    }
    let numerator = 0.5 * vz2;
    if g == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }
    Ok(numerator / g)
}

/// [`bounce_height`] with a `np.float64` as `vz`, which is what the resolvers
/// pass (`rvw[1, 2]` or a value computed from it): no exception for a huge `vz`
/// or for `g == 0` (numpy gives inf or NaN).
pub(crate) fn bounce_height_np(vz: f64, g: f64) -> f64 {
    0.5 * vz.powf(2.0) / g
}

/// Operations used by every ball-table collision resolver (Python's ABC
/// `CoreBallTableCollision`): implement `solve` and get `make_kiss` and
/// `resolve`.
pub trait CoreBallTableCollision {
    /// Resolves a ball-table collision (abstract upstream).
    fn solve(&self, ball: &mut Ball) -> Result<()>;

    /// Translate the ball so its height is exactly its radius.
    ///
    /// If the ball is not at a height R, it is moved vertically such that it is.
    fn make_kiss(&self, ball: &mut Ball) {
        ball.state.rvw[0][2] = ball.params.R;
    }

    /// `make_kiss`, then `solve` (in place; see the module docs).
    fn resolve(&self, ball: &mut Ball) -> Result<()> {
        self.make_kiss(ball);
        self.solve(ball)
    }
}

/// Ball-table collision models must satisfy this protocol (`resolve`,
/// `make_kiss`, `solve`; unlike the other resolver-strategy protocols it does
/// not declare a `dim` attribute).
///
/// Python has the protocol and the ABC [`CoreBallTableCollision`] as two types;
/// they have the same three methods, so Rust has one trait under both names
/// (two traits would make every call on a model ambiguous).
pub use self::CoreBallTableCollision as BallTableCollisionStrategy;

/// The `ValueError` both ball-table models raise for a ball that is not moving
/// towards the table.
pub(crate) fn non_negative_vz_error() -> Error {
    Error::Value("Ball with non-negative z-velocity can't collide with table surface.".into())
}
