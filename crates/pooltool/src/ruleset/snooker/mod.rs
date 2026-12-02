//! Port of pooltool/ruleset/snooker/__init__.py
//!
//! Work package C26 (see `port/packages.md`).

pub mod balls;
pub mod core;
pub mod utils;

pub use self::core::{_Snooker, Snooker};
