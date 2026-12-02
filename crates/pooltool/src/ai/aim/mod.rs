//! Port of pooltool/ai/aim/__init__.py
//!
//! Work package C10 (see `port/packages.md`).

pub mod core;

pub use self::core::{at_ball, at_ball_balls, at_ball_system, at_pos, at_pos_ball, at_pos_system};
