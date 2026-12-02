//! Port of pooltool/evolution/__init__.py
//!
//! Work package C31 (see `port/packages.md`).

pub mod continuous;
pub mod engine;
pub mod event_based;

pub use self::continuous::{continuize, interpolate_ball_states};
pub use self::engine::SimulationEngine;
pub use self::event_based::simulate::simulate;
