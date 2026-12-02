//! Port of pooltool/__init__.py
//!
//! Core of pooltool_RUST: a 1:1 port of the Python package `pooltool`
//! (everything except `pooltool.ani`, which lives in `pooltool_gui`).
//!
//! Module names mirror the Python modules one to one; see `CONTRACT.md`
//! at the repository root for the mapping and the parity rules, and
//! `port/modules.md` for the owner of every file. Inside the crate, code
//! refers to items by their full module path; the top-level re-exports of
//! `pooltool/__init__.py` are added by work package C31.

// Python names are kept exactly (fields such as `R`, `M`, `V0`, functions with
// many positional arguments, index loops that mirror numpy code). The lints
// below would push the code away from the original; CONTRACT.md section 2.9
// lists them and nobody adds others without a contract change.
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::needless_range_loop)]
#![allow(clippy::upper_case_acronyms)]
#![allow(clippy::excessive_precision)]
#![allow(clippy::neg_multiply)]
#![allow(clippy::type_complexity)]
#![allow(clippy::module_inception)]

pub mod ai;
pub mod assets;
pub mod compat;
pub mod config;
pub mod constants;
pub mod error;
pub mod events;
pub mod evolution;
pub mod game;
pub mod layouts;
pub mod objects;
pub mod physics;
pub mod ptmath;
pub mod ruleset;
pub mod serialize;
pub mod system;
#[doc(hidden)]
pub mod testkit;
pub mod utils;

/// `pooltool.__version__` (`version("pooltool-billiards")` of the pinned
/// upstream release).
pub const VERSION: &str = "0.6.0";

pub use crate::ai::aim;
pub use crate::ai::pot;
pub use crate::events::EventType;
pub use crate::evolution::{continuize, interpolate_ball_states, simulate};
pub use crate::game::datatypes::GameType;
pub use crate::layouts::{generate_layout, get_rack};
pub use crate::objects::{Ball, BallParams, Cue, Table, TableType};
pub use crate::ruleset::{Player, get_ruleset};
pub use crate::system::{MultiSystem, System};
