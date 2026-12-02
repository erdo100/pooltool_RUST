//! No Python original: numpy routines: `isclose`, `allclose`, `arange`, `linspace`, `searchsorted`, `diff`, `argmax`, `array_equal`, 2x2 `linalg.det`.
//!
//! Work package C02 (see `port/packages.md`).
//!
//! Every function reproduces numpy 2.3.5 operation by operation (CONTRACT.md
//! 5.1 and 5.2); the parity tests are `crates/pooltool/tests/c02.rs` against
//! `fixtures/c02/numpy_*.json`. Arrays are slices of `f64`; the call sites in
//! pooltool only use one-dimensional float arrays (and boolean ones for
//! `argmax`). Where numpy raises, the function returns the matching
//! [`Error`] variant with numpy's message.
//!
//! Not here, on purpose: `np.sum` and `np.linalg.norm` (see
//! `crate::ptmath::compat::numpy::pairwise_sum` and `ptmath::compat::blas`),
//! `np.dot`, `np.cross`, and the legacy random generator
//! (`ptmath::compat::random`).

use crate::error::{Error, Result};

/// Default `rtol` of `np.isclose` and `np.allclose`.
pub const ISCLOSE_RTOL: f64 = 1e-5;
/// Default `atol` of `np.isclose` and `np.allclose`.
pub const ISCLOSE_ATOL: f64 = 1e-8;

// ---------------------------------------------------------------------------
// isclose, allclose
// ---------------------------------------------------------------------------

/// `np.isclose(a, b, rtol, atol, equal_nan)` for two floats.
///
/// numpy 2.3.5 (`numeric.py`):
/// `less_equal(abs(x - y), atol + rtol * abs(y)) & isfinite(y) | (x == y)`,
/// then `| (isnan(x) & isnan(y))` for `equal_nan`. The comparison is not
/// symmetric: the tolerance is scaled by `b`.
pub fn isclose(a: f64, b: f64, rtol: f64, atol: f64, equal_nan: bool) -> bool {
    let (x, y) = (a, b);
    let mut result = ((x - y).abs() <= atol + rtol * y.abs() && y.is_finite()) || x == y;
    if equal_nan {
        result |= x.is_nan() && y.is_nan();
    }
    result
}

/// `np.isclose(a, b)` with the default tolerances (`rtol=1e-5, atol=1e-8`).
pub fn isclose_default(a: f64, b: f64) -> bool {
    isclose(a, b, ISCLOSE_RTOL, ISCLOSE_ATOL, false)
}

/// The length of the broadcast of two one-dimensional operands, or numpy's
/// `ValueError`.
fn broadcast_len(la: usize, lb: usize) -> Result<usize> {
    if la == lb || lb == 1 {
        Ok(la)
    } else if la == 1 {
        Ok(lb)
    } else {
        Err(Error::Value(format!(
            "operands could not be broadcast together with shapes ({la},) ({lb},) "
        )))
    }
}

/// `np.isclose(a, b, ...)` on two one-dimensional arrays. A length-1 operand
/// broadcasts; any other length mismatch is numpy's `ValueError`.
pub fn isclose_array(
    a: &[f64],
    b: &[f64],
    rtol: f64,
    atol: f64,
    equal_nan: bool,
) -> Result<Vec<bool>> {
    let n = broadcast_len(a.len(), b.len())?;
    let at = |s: &[f64], i: usize| if s.len() == 1 { s[0] } else { s[i] };
    Ok((0..n)
        .map(|i| isclose(at(a, i), at(b, i), rtol, atol, equal_nan))
        .collect())
}

/// `np.allclose(a, b, rtol, atol, equal_nan)` on two one-dimensional arrays
/// (`all(isclose(...))`; true for empty arrays).
pub fn allclose(a: &[f64], b: &[f64], rtol: f64, atol: f64, equal_nan: bool) -> Result<bool> {
    Ok(isclose_array(a, b, rtol, atol, equal_nan)?
        .into_iter()
        .all(|x| x))
}

/// `np.allclose(a, b)` with the default tolerances.
pub fn allclose_default(a: &[f64], b: &[f64]) -> Result<bool> {
    allclose(a, b, ISCLOSE_RTOL, ISCLOSE_ATOL, false)
}

// ---------------------------------------------------------------------------
// arange, linspace
// ---------------------------------------------------------------------------

/// `np.arange(start, stop, step)` with three Python floats (the float64 path
/// of `PyArray_ArangeObj`).
///
/// * length: `ceil((stop - start) / step)`, but 1 when the quotient is `+0.0`
///   although `stop - start` is not zero (a step of infinity; found by
///   comparing 4096 edge combinations with numpy 2.3.5);
/// * elements: `a[0] = start`, `a[1] = start + step`, then
///   `a[i] = start + i * delta` with `delta = (start + step) - start`
///   (numpy's `DOUBLE_fill`; `start + i * step` differs in about one of three
///   elements, CONTRACT.md 5.2);
/// * errors: step 0 is `ZeroDivisionError` (Python float division); a NaN
///   length is `ValueError("arange: cannot compute length")`; an infinite or
///   unallocatable length is `ValueError("Maximum allowed size exceeded")`
///   (numpy raises `MemoryError` for a length it cannot allocate; that case
///   is reported with the same class here).
pub fn arange(start: f64, stop: f64, step: f64) -> Result<Vec<f64>> {
    if step == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }
    let span = stop - start;
    let val = span / step;
    if val.is_nan() {
        return Err(Error::Value("arange: cannot compute length".into()));
    }
    let ceiled = val.ceil();
    let max_len = (isize::MAX / 8) as f64;
    if ceiled > max_len || ceiled < -9.223372036854775807e18 {
        return Err(Error::Value("Maximum allowed size exceeded".into()));
    }
    let mut len = ceiled as i64;
    if len == 0 && span != 0.0 && val.is_sign_positive() {
        len = 1;
    }
    if len <= 0 {
        return Ok(Vec::new());
    }
    let len = len as usize;
    let mut out: Vec<f64> = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| Error::Value("Maximum allowed size exceeded".into()))?;
    out.push(start);
    if len > 1 {
        out.push(start + step);
        let delta = out[1] - out[0];
        for i in 2..len {
            out.push(start + i as f64 * delta);
        }
    }
    Ok(out)
}

/// `np.linspace(start, stop, num, endpoint=endpoint)` for scalar `start` and
/// `stop` (float64, `retstep=False`).
///
/// numpy 2.3.5 (`function_base.py`): `div = num - 1` (or `num`),
/// `step = (stop - start) / div`; `y = arange(0, num) * step`, or
/// `y / div * delta` when `step == 0` (denormal handling); `y += start`; the
/// last element is set to `stop` when `endpoint` and `num > 1`. A negative
/// `num` is a `ValueError`.
pub fn linspace(start: f64, stop: f64, num: i64, endpoint: bool) -> Result<Vec<f64>> {
    if num < 0 {
        return Err(Error::Value(format!(
            "Number of samples, {num}, must be non-negative."
        )));
    }
    let n = num as usize;
    let div: i64 = if endpoint { num - 1 } else { num };
    let delta = stop - start;
    let mut y: Vec<f64> = (0..n).map(|i| i as f64).collect();
    if div > 0 {
        let divf = div as f64;
        let step = delta / divf;
        if step == 0.0 {
            // special handling for denormal numbers (numpy gh-5437)
            for v in y.iter_mut() {
                *v /= divf;
                *v *= delta;
            }
        } else {
            for v in y.iter_mut() {
                *v *= step;
            }
        }
    } else {
        // step is NaN; "multiply with delta to allow possible override of output class"
        for v in y.iter_mut() {
            *v *= delta;
        }
    }
    for v in y.iter_mut() {
        *v += start;
    }
    if endpoint && n > 1 {
        y[n - 1] = stop;
    }
    Ok(y)
}

// ---------------------------------------------------------------------------
// searchsorted, diff, argmax, array_equal, all, any
// ---------------------------------------------------------------------------

/// `side` of `np.searchsorted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `side="left"`: the first index `i` with `a[i] >= v`.
    Left,
    /// `side="right"`: the first index `i` with `a[i] > v`.
    Right,
}

/// numpy's float ordering (`Tag::less` of `npysort`): NaN sorts last.
fn sort_less(a: f64, b: f64) -> bool {
    a < b || (b.is_nan() && !a.is_nan())
}

/// `np.searchsorted(a, v, side)` for an array of keys.
///
/// A port of numpy's `binsearch` (`npysort/binsearch.cpp`), including its
/// shortcut that starts the search for a key from the interval of the previous
/// key: for sorted `a` it changes nothing, for unsorted `a` it decides the
/// (meaningless but deterministic) answer. NaN sorts after every number.
pub fn searchsorted_many(a: &[f64], v: &[f64], side: Side) -> Vec<usize> {
    let arr_len = a.len();
    let cmp = |x: f64, y: f64| match side {
        Side::Left => sort_less(x, y),
        // less_equal(x, y) = !less(y, x)
        Side::Right => !sort_less(y, x),
    };
    let mut out = Vec::with_capacity(v.len());
    if v.is_empty() {
        return out;
    }
    let mut min_idx = 0usize;
    let mut max_idx = arr_len;
    let mut last_key_val = v[0];
    for &key_val in v {
        // Updating only one of the indices based on the previous key gives the
        // search a big boost when keys are sorted, but slightly slows down
        // things for purely random ones.
        if cmp(last_key_val, key_val) {
            max_idx = arr_len;
        } else {
            min_idx = 0;
            max_idx = if max_idx < arr_len {
                max_idx + 1
            } else {
                arr_len
            };
        }
        last_key_val = key_val;
        while min_idx < max_idx {
            let mid_idx = min_idx + ((max_idx - min_idx) >> 1);
            if cmp(a[mid_idx], key_val) {
                min_idx = mid_idx + 1;
            } else {
                max_idx = mid_idx;
            }
        }
        out.push(min_idx);
    }
    out
}

/// `np.searchsorted(a, v, side)` for one key.
pub fn searchsorted(a: &[f64], v: f64, side: Side) -> usize {
    searchsorted_many(a, &[v], side)[0]
}

/// `np.diff(a)` (`n = 1`): `a[1:] - a[:-1]`; empty for fewer than two
/// elements.
pub fn diff(a: &[f64]) -> Vec<f64> {
    a.windows(2).map(|w| w[1] - w[0]).collect()
}

/// `np.diff(a, n)`: the difference applied `n` times. A negative `n` is
/// numpy's `ValueError`.
pub fn diff_n(a: &[f64], n: i64) -> Result<Vec<f64>> {
    if n < 0 {
        return Err(Error::Value(format!(
            "order must be non-negative but got {n}"
        )));
    }
    let mut cur = a.to_vec();
    for _ in 0..n {
        cur = diff(&cur);
    }
    Ok(cur)
}

/// `np.argmax(a)` of a float array: the first index of the maximum; the first
/// NaN wins if there is one (`DOUBLE_argmax`). An empty array is numpy's
/// `ValueError`.
pub fn argmax(a: &[f64]) -> Result<usize> {
    if a.is_empty() {
        return Err(Error::Value(
            "attempt to get argmax of an empty sequence".into(),
        ));
    }
    let mut mp = a[0];
    let mut max_ind = 0;
    if mp.is_nan() {
        return Ok(0);
    }
    for (i, &x) in a.iter().enumerate().skip(1) {
        if x > mp || x.is_nan() {
            mp = x;
            max_ind = i;
            if mp.is_nan() {
                break;
            }
        }
    }
    Ok(max_ind)
}

/// `np.argmax(a)` of a boolean array: the first `True` (0 if there is none),
/// as in `int(np.argmax(ss == const.off_table))`. An empty array is numpy's
/// `ValueError`.
pub fn argmax_bool(a: &[bool]) -> Result<usize> {
    if a.is_empty() {
        return Err(Error::Value(
            "attempt to get argmax of an empty sequence".into(),
        ));
    }
    Ok(a.iter().position(|&x| x).unwrap_or(0))
}

/// `np.array_equal(a1, a2, equal_nan)` for two arrays that are flattened in C
/// order. The element counts must be equal; use [`array_equal_shaped`] when
/// the shapes matter (`(2, 3)` is not equal to `(3, 2)` in numpy).
pub fn array_equal(a1: &[f64], a2: &[f64], equal_nan: bool) -> bool {
    if a1.len() != a2.len() {
        return false;
    }
    a1.iter()
        .zip(a2)
        .all(|(&x, &y)| x == y || (equal_nan && x.is_nan() && y.is_nan()))
}

/// `np.array_equal(a1, a2, equal_nan)` for arrays of any rank, given as C-order
/// data and shapes: different shapes are never equal.
pub fn array_equal_shaped(
    a1: &[f64],
    shape1: &[usize],
    a2: &[f64],
    shape2: &[usize],
    equal_nan: bool,
) -> bool {
    shape1 == shape2 && array_equal(a1, a2, equal_nan)
}

/// `np.all(a)` of a boolean array (true when empty).
pub fn all(a: &[bool]) -> bool {
    a.iter().all(|&x| x)
}

/// `np.any(a)` of a boolean array (false when empty).
pub fn any(a: &[bool]) -> bool {
    a.iter().any(|&x| x)
}

// ---------------------------------------------------------------------------
// linalg.det of a 2x2 matrix
// ---------------------------------------------------------------------------

/// `np.linalg.det(m)` of a 2x2 matrix `[[a, b], [c, d]]`, as in
/// `np.linalg.det([v1, v2])` of `ai/pot/core.py::angle_between_vectors`.
///
/// numpy does not multiply the pivots: `umath_linalg` factors the matrix with
/// LAPACK `getrf` (OpenBLAS `getf2`: partial pivoting on the first column, the
/// multiplier is `c * (1 / a)`, `u22 = d - l * b`), then forms
/// `sign * exp(log|u11| + log|u22|)`, where the sign collects the row swap and
/// the signs of the diagonal. A zero pivot gives `sign = 0` and `logdet = -inf`,
/// which is `0.0`. Because of the `exp`/`log` round trip the result can differ
/// from `a*d - b*c` in the last bits, which is why CONTRACT.md 5.6 lists the
/// tolerance exception for the functions built on it.
pub fn det2(m: [[f64; 2]; 2]) -> f64 {
    let (a, b, c, d) = (m[0][0], m[0][1], m[1][0], m[1][1]);
    // LAPACK sees the matrix in column-major order, i.e. as `m` itself;
    // idamax picks the first entry of maximal magnitude in column 0.
    let swapped = c.abs() > a.abs();
    // after the row exchange the rows are (p, q) and (r, s)
    let (p, q, r, s) = if swapped { (c, d, a, b) } else { (a, b, c, d) };
    if p == 0.0 {
        // info = 1: singular
        return 0.0;
    }
    let l = r * (1.0 / p);
    let u22 = s - l * q;
    if u22 == 0.0 {
        // info = 2: singular
        return 0.0;
    }
    let mut sign = if swapped { -1.0 } else { 1.0 };
    let mut logdet = 0.0;
    for u in [p, u22] {
        let mut abs_element = u;
        if abs_element < 0.0 {
            sign = -sign;
            abs_element = -abs_element;
        }
        logdet += abs_element.ln();
    }
    sign * logdet.exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isclose_is_asymmetric() {
        // |a - b| <= atol + rtol * |b|: the tolerance follows the second argument
        assert!(isclose(100000.0, 100001.000005, 1e-5, 0.0, false));
        assert!(!isclose(100001.000005, 100000.0, 1e-5, 0.0, false));
    }

    #[test]
    fn isclose_infinities_and_nan() {
        assert!(isclose_default(f64::INFINITY, f64::INFINITY));
        assert!(!isclose_default(f64::INFINITY, f64::NEG_INFINITY));
        assert!(!isclose_default(1.0, f64::INFINITY));
        assert!(!isclose_default(f64::NAN, f64::NAN));
        assert!(isclose(f64::NAN, f64::NAN, 1e-5, 1e-8, true));
        assert!(!isclose(1.0, f64::NAN, 1e-5, 1e-8, true));
    }

    #[test]
    fn allclose_broadcasts_length_one() {
        assert_eq!(allclose_default(&[1.0, 1.0], &[1.0]), Ok(true));
        assert_eq!(allclose_default(&[1.0, 2.0], &[1.0]), Ok(false));
        assert_eq!(allclose_default(&[], &[]), Ok(true));
        let err = allclose_default(&[1.0, 2.0], &[1.0, 2.0, 3.0]).unwrap_err();
        assert_eq!(err.python_name(), "ValueError");
        assert_eq!(
            err.message(),
            "operands could not be broadcast together with shapes (2,) (3,) "
        );
    }

    #[test]
    fn arange_uses_the_fill_delta() {
        let v = arange(0.0, 1.0, 0.1).unwrap();
        assert_eq!(v.len(), 10);
        let w = arange(1.0, 2.0, 0.1).unwrap();
        let delta = (1.0 + 0.1) - 1.0;
        assert_eq!(w[5], 1.0 + 5.0 * delta);
        assert_ne!(w[5], 1.0 + 5.0 * 0.1);
    }

    #[test]
    fn arange_edge_cases() {
        assert!(arange(0.0, 1.0, -1.0).unwrap().is_empty());
        assert_eq!(arange(5.0, 0.0, -2.0).unwrap(), vec![5.0, 3.0, 1.0]);
        assert_eq!(
            arange(0.0, 1.0, 0.0).unwrap_err().python_name(),
            "ZeroDivisionError"
        );
        assert_eq!(
            arange(0.0, f64::NAN, 1.0).unwrap_err().message(),
            "arange: cannot compute length"
        );
        assert_eq!(
            arange(0.0, f64::INFINITY, 1.0).unwrap_err().message(),
            "Maximum allowed size exceeded"
        );
        // a step of +inf still yields the start (numpy 2.3.5)
        assert_eq!(arange(0.0, 1.0, f64::INFINITY).unwrap(), vec![0.0]);
        assert!(arange(0.0, 0.0, f64::INFINITY).unwrap().is_empty());
        assert!(arange(0.0, -1.0, f64::INFINITY).unwrap().is_empty());
    }

    #[test]
    fn linspace_sets_the_last_element() {
        let v = linspace(0.1, 0.7, 7, true).unwrap();
        assert_eq!(v.len(), 7);
        assert_eq!(v[6], 0.7);
        assert_eq!(linspace(2.0, 3.0, 1, true).unwrap(), vec![2.0]);
        assert!(linspace(2.0, 3.0, 0, true).unwrap().is_empty());
        let w = linspace(0.0, 1.0, 4, false).unwrap();
        assert_eq!(w, vec![0.0, 0.25, 0.5, 0.75]);
        assert_eq!(
            linspace(0.0, 1.0, -1, true).unwrap_err().python_name(),
            "ValueError"
        );
    }

    #[test]
    fn searchsorted_sides_and_nan() {
        let a = [1.0, 2.0, 2.0, 2.0, 3.0];
        assert_eq!(searchsorted(&a, 2.0, Side::Left), 1);
        assert_eq!(searchsorted(&a, 2.0, Side::Right), 4);
        assert_eq!(searchsorted(&a, 0.0, Side::Right), 0);
        assert_eq!(searchsorted(&a, 9.0, Side::Left), 5);
        // NaN sorts last
        let n = [1.0, 2.0, f64::NAN];
        assert_eq!(searchsorted(&n, f64::NAN, Side::Left), 2);
        assert_eq!(searchsorted(&n, f64::NAN, Side::Right), 3);
        assert_eq!(searchsorted(&[], 1.0, Side::Left), 0);
    }

    #[test]
    fn diff_argmax_array_equal() {
        assert_eq!(diff(&[1.0, 4.0, 9.0]), vec![3.0, 5.0]);
        assert!(diff(&[1.0]).is_empty());
        assert_eq!(diff_n(&[1.0, 4.0, 9.0, 16.0], 2).unwrap(), vec![2.0, 2.0]);
        assert_eq!(argmax(&[1.0, 3.0, 3.0]), Ok(1));
        assert_eq!(argmax(&[1.0, f64::NAN, f64::NAN]), Ok(1));
        assert_eq!(argmax(&[]).unwrap_err().python_name(), "ValueError");
        assert_eq!(argmax_bool(&[false, true, true]), Ok(1));
        assert_eq!(argmax_bool(&[false, false]), Ok(0));
        assert!(array_equal(&[f64::NAN, 1.0], &[f64::NAN, 1.0], true));
        assert!(!array_equal(&[f64::NAN, 1.0], &[f64::NAN, 1.0], false));
        assert!(array_equal(&[0.0], &[-0.0], false));
        assert!(!array_equal_shaped(
            &[1.0; 6],
            &[2, 3],
            &[1.0; 6],
            &[3, 2],
            false
        ));
        assert!(all(&[]) && !any(&[]));
    }

    #[test]
    fn det2_zero_and_sign() {
        assert_eq!(det2([[0.0, 0.0], [0.0, 0.0]]).to_bits(), 0.0f64.to_bits());
        assert_eq!(det2([[1.0, 2.0], [2.0, 4.0]]), 0.0);
        assert!((det2([[1.0, 2.0], [3.0, 4.0]]) + 2.0).abs() < 1e-14);
        assert!((det2([[0.0, 1.0], [1.0, 0.0]]) + 1.0).abs() < 1e-14);
        assert!(det2([[f64::NAN, 1.0], [1.0, 2.0]]).is_nan());
    }
}
