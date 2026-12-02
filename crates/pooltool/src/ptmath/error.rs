//! Errors that the Python code of `pooltool.ptmath` raises as exceptions.
//!
//! No Python original: Python's exceptions become `Result`s here. Each type carries
//! the message of the Python exception.

use std::fmt;

/// numba's `ZeroDivisionError("division by zero")`: with numba's default error model
/// a scalar `/` by zero raises instead of returning `inf` or `nan`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZeroDivisionError;

impl fmt::Display for ZeroDivisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("division by zero")
    }
}

impl std::error::Error for ZeroDivisionError {}

/// `ValueError("Lines are parallel or coincident, no unique intersection")` from
/// `find_intersection_2D`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParallelLinesError;

impl fmt::Display for ParallelLinesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Lines are parallel or coincident, no unique intersection")
    }
}

impl std::error::Error for ParallelLinesError {}

/// `ValueError("Function must have opposite signs at the interval endpoints")` from
/// `solve_transcendental`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSignChangeError;

impl fmt::Display for NoSignChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Function must have opposite signs at the interval endpoints")
    }
}

impl std::error::Error for NoSignChangeError {}

/// The `ValueError` of the quartic solver when the leading coefficient is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAQuarticError;

impl fmt::Display for NotAQuarticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "Leading coefficient a is zero; this is not a quartic. \
             Use a cubic/quadratic/linear solver, or handle the degenerate case at \
             the call site.",
        )
    }
}

impl std::error::Error for NotAQuarticError {}
