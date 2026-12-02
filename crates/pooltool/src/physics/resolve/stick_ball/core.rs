//! Port of pooltool/physics/resolve/stick_ball/core.py
//!
//! Work package C17 (see `port/packages.md`).
//!
//! The stick-ball collision interface: a protocol trait
//! ([`StickBallCollisionStrategy`]: `model`, `dim`, `solve`, `resolve`) and the
//! ABC with the shared `resolve` ([`CoreStickBallCollision`]). `resolve` acts in
//! place on the ball (CONTRACT.md 2.8); the cue is only read by the models that
//! exist, so it is passed as `&Cue` (a `&mut Cue` coerces).

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::cue::datatypes::Cue;
use crate::physics::dimensionality::Dim;
use crate::physics::resolve::models::StickBallModel;

/// Operations used by every stick-ball collision resolver (Python's ABC
/// `CoreStickBallCollision`): implement `solve` and get `resolve`.
pub trait CoreStickBallCollision {
    /// Resolves a stick-ball collision (abstract upstream).
    fn solve(&self, cue: &Cue, ball: &mut Ball) -> Result<()>;

    /// `solve`, in place (Python copies cue and ball unless `inplace`).
    fn resolve(&self, cue: &Cue, ball: &mut Ball) -> Result<()> {
        self.solve(cue, ball)
    }
}

/// Stick-ball collision models must satisfy this protocol.
pub trait StickBallCollisionStrategy: CoreStickBallCollision {
    /// The `model` field.
    fn model(&self) -> StickBallModel;

    /// The `dim` field.
    fn dim(&self) -> Dim;
}
