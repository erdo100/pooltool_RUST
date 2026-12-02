//! Port of pooltool/physics/resolve/ball_cushion/han_2005/__init__.py
//!
//! Work package C15 (see `port/packages.md`).

pub mod model;
pub mod properties;

pub use model::{Han2005Circular, Han2005Linear, han2005};
