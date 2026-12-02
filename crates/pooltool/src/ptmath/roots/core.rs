//! Port of pooltool/ptmath/roots/core.py

use num_complex::Complex64;

/// Real-component magnitude above which `ATOL` judges realness, below which `RTOL` does.
pub const ABS_OR_REL_CUTOFF: f64 = 1e-3;

/// Largest imaginary-to-real ratio for a small root to count as real.
pub const RTOL: f64 = 1e-3;

/// Largest imaginary magnitude for a large root to count as real.
pub const ATOL: f64 = 1e-9;

/// Is `number` real, judged by the rules documented on
/// [`get_real_positive_smallest_root`]?
pub fn is_real_number(number: Complex64, abs_or_rel_cutoff: f64, rtol: f64, atol: f64) -> bool {
    let imag_mag = number.im.abs();
    let real_mag = number.re.abs();
    if real_mag > abs_or_rel_cutoff {
        return imag_mag < atol;
    } else if real_mag > 0.0 {
        return (imag_mag / real_mag) < rtol;
    }
    imag_mag == 0.0
}

/// Returns the smallest positive and real root from a set of roots.
///
/// Args:
/// - roots:
///   A 1D array of n polynomial roots.
/// - abs_or_rel_cutoff:
///   The criteria for a root being real depends on the magnitude of its real
///   component. If it's large, we require the imaginary component to be less
///   than atol in absolute terms. But when the real component is small, we
///   require the imaginary component be less than a fraction, rtol, of the real
///   component. abs_or_rel_cutoff defines a threshold for the magnitude of the
///   real component, above which atol is used and below which rtol is used.
/// - atol:
///   A root r (with abs(r.real) >= abs_or_rel_cutoff) is considered real if
///   abs(r.imag) < atol.
/// - rtol:
///   A root r (with abs(r.real) < abs_or_rel_cutoff) is considered real if
///   abs(r.imag) / abs(r.real) < rtol. And in the special case when r.real == 0,
///   the root is considered real if r.imag == 0, too.
///
/// Returns the smallest root that is real and positive. If no such root exists (e.g.
/// all roots are complex or negative), then `f64::INFINITY` is returned.
pub fn get_real_positive_smallest_root(
    roots: &[Complex64],
    abs_or_rel_cutoff: f64,
    rtol: f64,
    atol: f64,
) -> f64 {
    let mut min_root = f64::INFINITY;

    for root in roots {
        let root_real = root.re;

        if root_real < 0.0 {
            continue;
        }

        if is_real_number(*root, abs_or_rel_cutoff, rtol, atol) && root_real < min_root {
            min_root = root_real;
        }
    }

    min_root
}

/// Returns the real root with smallest magnitude (closest to zero) from a set of roots.
///
/// Args:
/// - roots:
///   A 1D array of n polynomial roots.
/// - abs_or_rel_cutoff:
///   See [`get_real_positive_smallest_root`].
/// - atol:
///   See [`get_real_positive_smallest_root`].
/// - rtol:
///   See [`get_real_positive_smallest_root`].
///
/// Returns the real root with smallest absolute value. If no real root exists,
/// returns `f64::INFINITY`.
pub fn get_real_smallest_magnitude_root(
    roots: &[Complex64],
    abs_or_rel_cutoff: f64,
    rtol: f64,
    atol: f64,
) -> f64 {
    let mut min_root = f64::INFINITY;
    let mut min_mag = f64::INFINITY;

    for root in roots {
        let real_mag = root.re.abs();

        if is_real_number(*root, abs_or_rel_cutoff, rtol, atol) && real_mag < min_mag {
            min_root = root.re;
            min_mag = real_mag;
        }
    }

    min_root
}

/// Returns the smallest postive and real root for each set of roots.
///
/// Args:
/// - roots:
///   A mxn array of polynomial root solutions, where m is the number of
///   equations and n is the order of the polynomial (here a slice of m rows of
///   n roots).
/// - abs_or_rel_cutoff, atol, rtol:
///   See [`get_real_positive_smallest_root`].
///
/// Returns a vector of length m. Each value is the smallest root that is real and
/// positive. If no such root exists (e.g. all roots are complex), then
/// `f64::INFINITY` is used.
pub fn get_real_positive_smallest_roots<const N: usize>(
    roots: &[[Complex64; N]],
    abs_or_rel_cutoff: f64,
    rtol: f64,
    atol: f64,
) -> Vec<f64> {
    roots
        .iter()
        .map(|row| get_real_positive_smallest_root(row, abs_or_rel_cutoff, rtol, atol))
        .collect()
}
