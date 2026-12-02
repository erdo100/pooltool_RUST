//! Replacements for the numpy, scipy and numba behavior that `pooltool.ptmath`
//! depends on.
//!
//! No Python original: the Python code calls numpy, scipy and numba, which Rust
//! does not have. Each submodule reproduces the specific routine pooltool uses,
//! with the same floating-point operation order as the library (verified against
//! numpy 2.3.5, scipy 1.18.1 and numba 0.62.1 on random inputs; the numbers are in
//! the doc comments). Other ports (layouts, ball orientation, ...) that need the
//! same numpy behavior should use these instead of writing their own.

pub mod blas;
pub mod numba;
pub mod numpy;
pub mod random;
pub mod rotation;
