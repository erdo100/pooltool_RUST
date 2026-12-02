//! Port of pooltool/physics/resolve/transition/__init__.py
//!
//! Work package C21 (see `port/packages.md`).
//!
//! Defining and handling ball state transitions.
//!
//! Note (upstream): if this module is ever extended to support multiple
//! treatments for ball transitions, it should be expanded into a subpackage to
//! match the other event types.
//!
//! The Python `Protocol` `BallTransitionStrategy` with its one implementation
//! `CanonicalTransition` used through the `transition` field of the `Resolver`
//! is the enum [`BallTransitionStrategy`] (CONTRACT.md 2.7, `port/types.md`
//! C.10); the registry `ball_transition_models` is [`ball_transition_models`]
//! plus [`BallTransitionStrategy::default_for`]. `resolve(ball, transition,
//! inplace)` mutates the ball (the `inplace=True` form the resolver uses); a
//! caller that needs the non-inplace form clones the ball first (CONTRACT.md
//! 2.8).

use crate::constants::{self, MotionState};
use crate::error::{Error, Result};
use crate::events::datatypes::EventType;
use crate::objects::ball::datatypes::Ball;
use crate::physics::dimensionality::Dim;
pub use crate::physics::resolve::models::BallTransitionModel;

/// `_TOLERANCE = 1e-12`.
pub const TOLERANCE: f64 = 1e-12;

/// `(np.abs(x) < _TOLERANCE).all()` (NaN is not below the tolerance).
fn all_below_tolerance(values: &[f64]) -> bool {
    values.iter().all(|x| x.abs() < TOLERANCE)
}

/// Sets any residual quantities to 0 when appropriate: the transition model
/// `CanonicalTransition` (attrs fields `model` and `dim`, both `init=False`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CanonicalTransition;

impl CanonicalTransition {
    /// `CanonicalTransition()`.
    pub fn new() -> Self {
        CanonicalTransition
    }

    /// The `init=False` field `model`: `BallTransitionModel.CANONICAL`.
    pub fn model(&self) -> BallTransitionModel {
        BallTransitionModel::CANONICAL
    }

    /// The `init=False` field `dim`: `Dim.BOTH`.
    pub fn dim(&self) -> Dim {
        Dim::BOTH
    }

    /// `resolve(ball, transition, inplace=True)`.
    ///
    /// Errors: `AssertionError` when `transition` is not a transition event
    /// type, when the ball is not in the start state of the transition (the
    /// message is `Start state was {s}, expected {start}`), and when a velocity
    /// or angular velocity component that must vanish is not below `1e-12` in
    /// absolute value (NaN fails too). As upstream, `ball.state.s` is already
    /// changed when one of the last asserts fails.
    pub fn resolve(&self, ball: &mut Ball, transition: EventType) -> Result<()> {
        if !transition.is_transition() {
            return Err(Error::Assertion(String::new()));
        }
        let (start, end) = _ball_transition_motion_states(transition)?;

        if ball.state.s != start {
            return Err(Error::Assertion(format!(
                "Start state was {}, expected {start}",
                ball.state.s
            )));
        }
        ball.state.s = end;

        if end == constants::SPINNING {
            // Assert that the velocity components are nearly 0, and that the x
            // and y angular velocity components are nearly 0. Then set them to
            // exactly 0.
            let v = ball.state.rvw[1];
            let w = ball.state.rvw[2];
            if !all_below_tolerance(&v) || !all_below_tolerance(&w[..2]) {
                return Err(Error::Assertion(String::new()));
            }

            ball.state.rvw[1] = [0.0, 0.0, 0.0];
            ball.state.rvw[2][0] = 0.0;
            ball.state.rvw[2][1] = 0.0;
        }

        if end == constants::STATIONARY {
            // Assert that the linear and angular velocity components are nearly
            // 0, then set them to exactly 0.
            let v = ball.state.rvw[1];
            let w = ball.state.rvw[2];
            if !all_below_tolerance(&v) || !all_below_tolerance(&w) {
                return Err(Error::Assertion(String::new()));
            }

            ball.state.rvw[1] = [0.0, 0.0, 0.0];
            ball.state.rvw[2] = [0.0, 0.0, 0.0];
        }

        Ok(())
    }
}

/// Return the ball motion states before and after a transition.
///
/// Errors: `AssertionError` for a type that is not a transition (the
/// `NotImplementedError` at the end of the Python function cannot be reached
/// after that assert).
pub fn _ball_transition_motion_states(event_type: EventType) -> Result<(MotionState, MotionState)> {
    if !event_type.is_transition() {
        return Err(Error::Assertion(String::new()));
    }

    match event_type {
        EventType::SPINNING_STATIONARY => Ok((constants::SPINNING, constants::STATIONARY)),
        EventType::ROLLING_STATIONARY => Ok((constants::ROLLING, constants::STATIONARY)),
        EventType::ROLLING_SPINNING => Ok((constants::ROLLING, constants::SPINNING)),
        EventType::SLIDING_ROLLING => Ok((constants::SLIDING, constants::ROLLING)),
        _ => Err(Error::NotImplemented(String::new())),
    }
}

/// The transition slot of a `Resolver`: one of the registered transition
/// models (Python's `BallTransitionStrategy` protocol).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BallTransitionStrategy {
    Canonical(CanonicalTransition),
}

impl Default for BallTransitionStrategy {
    /// `CanonicalTransition()`, the only registered model.
    fn default() -> Self {
        BallTransitionStrategy::Canonical(CanonicalTransition)
    }
}

impl BallTransitionStrategy {
    /// The registry lookup `ball_transition_models[model]()`: the model with its
    /// class defaults.
    pub fn default_for(model: BallTransitionModel) -> BallTransitionStrategy {
        match model {
            BallTransitionModel::CANONICAL => {
                BallTransitionStrategy::Canonical(CanonicalTransition)
            }
        }
    }

    /// The `model` field of the wrapped strategy.
    pub fn model(&self) -> BallTransitionModel {
        match self {
            BallTransitionStrategy::Canonical(s) => s.model(),
        }
    }

    /// The `dim` field of the wrapped strategy.
    pub fn dim(&self) -> Dim {
        match self {
            BallTransitionStrategy::Canonical(s) => s.dim(),
        }
    }

    /// This method resolves a ball transition (in place).
    pub fn resolve(&self, ball: &mut Ball, transition: EventType) -> Result<()> {
        match self {
            BallTransitionStrategy::Canonical(s) => s.resolve(ball, transition),
        }
    }
}

/// `ball_transition_models`: the registry keys in registry order. Build a
/// strategy with [`BallTransitionStrategy::default_for`].
pub fn ball_transition_models() -> &'static [BallTransitionModel] {
    &[BallTransitionModel::CANONICAL]
}
