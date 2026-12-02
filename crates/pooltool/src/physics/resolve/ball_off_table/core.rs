//! Port of pooltool/physics/resolve/ball_off_table/core.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The ball-off-table collision interface: the protocol and the ABC with the
//! shared `resolve` are the one trait [`CoreBallOffTableCollision`] (also
//! exported as [`BallOffTableCollisionStrategy`]). As for ball-table models, there is no `dim`:
//! only airborne balls leave the table, so the event has no meaning in 2D.
//! `resolve` always acts in place (CONTRACT.md 2.8).

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;

/// Operations used by every ball-off-table collision resolver (Python's ABC
/// `CoreBallOffTableCollision`): implement `solve` and get `resolve`.
pub trait CoreBallOffTableCollision {
    /// Resolves a ball-off-table collision (abstract upstream).
    fn solve(&self, ball: &mut Ball) -> Result<()>;

    /// `solve`, in place.
    fn resolve(&self, ball: &mut Ball) -> Result<()> {
        self.solve(ball)
    }
}

/// Ball-off-table collision models must satisfy this protocol (`resolve`,
/// `solve`).
///
/// Like `BallTableCollisionStrategy`, this protocol does not declare a `dim`
/// attribute: only airborne balls leave the table, so the event has no meaning in
/// 2D. Python has the protocol and the ABC [`CoreBallOffTableCollision`] as two
/// types; they have the same methods, so Rust has one trait under both names
/// (two traits would make every call on a model ambiguous).
pub use self::CoreBallOffTableCollision as BallOffTableCollisionStrategy;
