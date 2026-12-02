//! Port of pooltool/physics/resolve/ball_cushion/impulse_frictional_inelastic/__init__.py
//!
//! Work package C15 (see `port/packages.md`).

pub mod model;

pub use model::{
    ImpulseFrictionalInelasticCircular2D, ImpulseFrictionalInelasticCircular3D,
    ImpulseFrictionalInelasticLinear2D, ImpulseFrictionalInelasticLinear3D,
};
