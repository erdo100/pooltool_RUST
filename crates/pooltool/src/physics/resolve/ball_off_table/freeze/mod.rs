//! Port of pooltool/physics/resolve/ball_off_table/freeze/__init__.py
//!
//! Work package C17 (see `port/packages.md`).

use crate::constants;
use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::physics::resolve::ball_off_table::core::CoreBallOffTableCollision;
use crate::physics::resolve::models::BallOffTableModel;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

/// Freeze the ball where it left the table.
///
/// The position is kept, so the ball marks where it crossed the boundary. All
/// momentum is discarded so the ball carries no energy into later shots, and the
/// motion state becomes off-table, which takes part in no further physics.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FreezeOffTable {}

impl FreezeOffTable {
    /// `FreezeOffTable()`.
    pub fn new() -> Self {
        FreezeOffTable {}
    }

    /// The `model` field (`init=False`).
    pub fn model(&self) -> BallOffTableModel {
        BallOffTableModel::FREEZE
    }
}

impl CoreBallOffTableCollision for FreezeOffTable {
    /// Zero the velocity and angular velocity, set the motion state to
    /// off-table; `t` and the position are untouched.
    fn solve(&self, ball: &mut Ball) -> Result<()> {
        ball.state.rvw[1] = [0.0, 0.0, 0.0];
        ball.state.rvw[2] = [0.0, 0.0, 0.0];
        ball.state.s = constants::OFF_TABLE;
        Ok(())
    }
}

/// `{"model": "freeze"}` (`model` is `init=False`, written by the resolver YAML
/// hooks, ignored when reading).
impl Structure for FreezeOffTable {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .raw("model", Value::Str(self.model().value().to_string()))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        Fields::new("FreezeOffTable", v, fmt)?;
        Ok(FreezeOffTable {})
    }
}
