//! Port of pooltool/ptmath/roots/quartic.py
//!
//! Upstream binds `solve` and `solve_many` to the numba implementation in
//! `_quartic_numba`; so does this.

pub use super::_quartic_numba::{solve, solve_many};
