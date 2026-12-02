//! No Python original: replacements for the Python standard library, numpy,
//! scipy, json, msgpack and PyYAML behavior that pooltool relies on.
//!
//! Every function here names the routine it replaces and reproduces its
//! floating-point operation order (CONTRACT.md section 5). The numpy legacy
//! random generator, numba's complex arithmetic, the OpenBLAS kernels behind
//! `np.dot` and scipy's `Rotation` live in `crate::ptmath::compat` (package
//! ptmath); everything else lives here. Never reimplement one of these in a
//! module of your own: add it here through the owning package.

pub mod json;
pub mod msgpack;
pub mod numpy;
pub mod py_random;
pub mod python;
pub mod scipy;
pub mod yaml;

/// Ordered map and set used for every Python `dict` and every Python `set`
/// whose order is observable (CONTRACT.md section 2.5). Import them from here.
pub use indexmap::{IndexMap, IndexSet};
