//! Port of tests/ptmath (upstream pytest suite for `pooltool.ptmath`).
//!
//! Layout mirrors the Python tree: `test_ptmath.rs` is `tests/ptmath/test_ptmath.py`
//! and `roots/` is `tests/ptmath/roots/`. The data files are copied unchanged to
//! `fixtures/upstream_tests/ptmath/` at the repository root.
//!
//! Upstream's `tests/ptmath/roots/data/_1010_source_code/*.c` is not a test: it is
//! the reference C implementation of Algorithm 1010 that produced
//! `1010_reference_coeffs.roots.npy`. No test reads it, so it is not ported.

mod helpers;
mod npy;
mod roots;
mod test_ptmath;
