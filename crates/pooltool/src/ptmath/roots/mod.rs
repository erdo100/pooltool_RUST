//! Port of pooltool/ptmath/roots/__init__.py

pub mod _quartic_numba;
pub mod core;
pub mod quadratic;
pub mod quartic;

pub use self::core::{
    ABS_OR_REL_CUTOFF, ATOL, RTOL, get_real_positive_smallest_root,
    get_real_positive_smallest_roots, get_real_smallest_magnitude_root, is_real_number,
};
