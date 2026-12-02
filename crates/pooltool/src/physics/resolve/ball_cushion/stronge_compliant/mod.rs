//! Port of pooltool/physics/resolve/ball_cushion/stronge_compliant/__init__.py
//!
//! Work package C15 (see `port/packages.md`).

pub mod model;

pub use model::{
    StrongeCompliantCircular2D, StrongeCompliantCircular3D, StrongeCompliantLinear2D,
    StrongeCompliantLinear3D,
};
