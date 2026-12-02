//! Port of pooltool/ai/pot/__init__.py
//!
//! Work package C10 (see `port/packages.md`).

pub mod core;

pub use self::core::{calc_potting_angle, pick_easiest_pot};

use crate::error::Result;
use crate::objects::ball::datatypes::Ball;
use crate::objects::table::components::Pocket;
use crate::objects::table::datatypes::Table;
use crate::system::datatypes::System;

/// How the AI picks a pocket and computes the cueing angle for it
/// (`@define class PottingConfig`; mutable fields, both required).
///
/// The two callables are function pointers (CONTRACT 2.7).
#[derive(Clone, Copy)]
pub struct PottingConfig {
    /// `Callable[[Ball, Ball, Table, Pocket], float]`: cue ball, object ball,
    /// table and pocket to the cueing angle phi (degrees).
    pub calculate_angle: fn(&Ball, &Ball, &Table, &Pocket) -> Result<f64>,
    /// `Callable[[System, Ball], Pocket | None]`: the pocket to pot the ball into.
    pub choose_pocket: fn(&System, &Ball) -> Result<Option<Pocket>>,
}

impl Default for PottingConfig {
    /// `PottingConfig.default()`: `calc_potting_angle` and `pick_easiest_pot`.
    fn default() -> PottingConfig {
        PottingConfig {
            calculate_angle: calc_potting_angle,
            choose_pocket: pick_easiest_pot,
        }
    }
}

impl std::fmt::Debug for PottingConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PottingConfig").finish_non_exhaustive()
    }
}
