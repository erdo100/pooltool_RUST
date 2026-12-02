//! Port of pooltool/evolution/event_based/detect/torus.py
//!
//! Work package C05 (see `port/packages.md`).
//!
//! Contact time between a parabolic trajectory and a torus.
//!
//! The nose of a circular cushion segment is a torus: a horizontal nose circle of
//! radius `r` wrapped in a tube of radius `nose_radius`. A ball of radius `R`
//! touches it when its center is a distance `D = R + nose_radius` from the nose
//! circle. For an airborne ball the center follows a parabola, and the exact
//! contact condition is a degree-eight polynomial in time, which is too expensive
//! to solve per ball-cushion pair. This module instead solves a short sequence of
//! quartics.
//!
//! Write the squared distance from the center to the nose circle, minus `D**2`, as
//!
//! ```text
//! g(t) = [rho**2 + z**2 + r**2 - D**2] - 2 r rho
//! ```
//!
//! where `rho` is the horizontal distance from the torus axis and `z` the height
//! above the nose circle. The bracket is a quartic in `t` because `rho**2` and
//! `z**2` are; only the lone `rho` is not polynomial. For any `c > 0` the bound
//! `rho <= (rho**2 + c**2) / (2 c)` is exact where `rho = c`, and substituting it
//! gives the quartic
//!
//! ```text
//! g_c(t) = (1 - r / c) rho**2 + z**2 + r**2 - D**2 - r c  <=  g(t)
//! ```
//!
//! whose zero set is a spheroid (`c > r`) or hyperboloid (`c < r`) of revolution
//! enclosing the torus and tangent to it along the parallel `rho = c`. Because
//! `g_c` never exceeds `g`, the first root of `g_c` after `t_k` is never later
//! than the first root of `g`. Setting `c` to the ball's `rho` at `t_k`, solving,
//! moving to the root and repeating therefore walks up to the true contact
//! monotonically and stops there, since a fixed point has `g_c = g`. No root is a
//! certificate of no contact. A prefilter on the bounding cylinder `rho <= r + D`
//! and height band `|z| <= D` bounds the search and rejects most pairs with two
//! quadratics.
//!
//! Only an arc of the nose circle is cushion; the rest of a pocket jaw's ring lies
//! inside the rail. The nearest nose point shares the ball center's azimuth, so the
//! contact is physical exactly when the center's azimuth is on the arc. The
//! horizontal path is a straight line, so the times at which it lies in the arc's
//! wedge are one or two intervals, and the search windows are clipped to them
//! before iterating.
//!
//! Port notes (CONTRACT.md 5.1, 5.3): every function is `@jit(nopython=True)`
//! upstream, so `x ** 2` is `x * x`, `max`/`min` of floats follow numba's
//! `binary_minmax` (the later argument wins only on a strict comparison), and a
//! scalar `/` by zero raises `ZeroDivisionError`. The only divisions by a value
//! that can be zero are `/ g` in [`torus_contact_windows`]; the quartic solver
//! raises `ValueError` when its leading coefficient is zero, which happens in
//! [`_first_entry_root`] when `0.25 * g * g` is zero.

use std::f64::consts::PI;

use crate::error::{Error, Result};
use crate::ptmath::compat::numba;
use crate::ptmath::roots::{ABS_OR_REL_CUTOFF, ATOL, RTOL, is_real_number, quartic};

/// Most quartics solved per window before the iteration gives up.
pub const MAX_SOLVES: usize = 80;
/// The iteration stops when the residual is at most this.
pub const RESIDUAL_TOL: f64 = 1e-14;
/// Lower bound of `c` (the ball's horizontal distance from the torus axis).
pub const C_FLOOR: f64 = 1e-9;

/// numba's `min(acc, v)` for two floats: `v` wins only if `v < acc`.
#[inline]
fn min(acc: f64, v: f64) -> f64 {
    if v < acc { v } else { acc }
}

/// `(count, lo0, hi0, lo1, hi1)` as returned by [`torus_contact_windows`] and
/// [`arc_intervals`].
pub type Intervals = (i64, f64, f64, f64, f64);

const NONE: Intervals = (
    0,
    f64::INFINITY,
    f64::INFINITY,
    f64::INFINITY,
    f64::INFINITY,
);

/// Time intervals in which the trajectory can be within `D` of the nose circle.
///
/// The intervals are the intersection of the bounding vertical cylinder of radius
/// `r + D`, the height band `|z| <= D` and `t >= 0`. Positions are relative to
/// the torus center. Returns `(count, lo0, hi0, lo1, hi1)` with at most two
/// intervals; unused entries are `inf`.
///
/// Errors: `ZeroDivisionError` when `g == 0.0` and the function gets as far as
/// dividing by it (numba's scalar division).
pub fn torus_contact_windows(
    X0: f64,
    Y0: f64,
    Z0: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    g: f64,
    r: f64,
    D: f64,
) -> Result<Intervals> {
    let alpha = vx * vx + vy * vy;
    let beta = 2.0 * (X0 * vx + Y0 * vy);
    // `(r + D) ** 2` inside numba is `x * x`.
    let gamma = X0 * X0 + Y0 * Y0 - (r + D) * (r + D);

    let (tc1, tc2);
    if alpha < 1e-14 {
        if gamma > 0.0 {
            return Ok(NONE);
        }
        tc1 = 0.0;
        tc2 = f64::INFINITY;
    } else {
        let disc = beta * beta - 4.0 * alpha * gamma;
        if disc < 0.0 {
            return Ok(NONE);
        }
        let sd = disc.sqrt();
        tc1 = (-beta - sd) / (2.0 * alpha);
        tc2 = (-beta + sd) / (2.0 * alpha);
    }

    let disc_lo = vz * vz + 2.0 * g * (Z0 + D);
    if disc_lo < 0.0 {
        return Ok(NONE);
    }
    let sd_lo = disc_lo.sqrt();
    let tb1 = div(vz - sd_lo, g)?;
    let tb2 = div(vz + sd_lo, g)?;

    let disc_hi = vz * vz + 2.0 * g * (Z0 - D);
    if disc_hi < 0.0 {
        let lo = numba::max(numba::max(tb1, tc1), 0.0);
        let hi = min(tb2, tc2);
        if lo < hi {
            return Ok((1, lo, hi, f64::INFINITY, f64::INFINITY));
        }
        return Ok(NONE);
    }

    let sd_hi = disc_hi.sqrt();
    let ta1 = div(vz - sd_hi, g)?;
    let ta2 = div(vz + sd_hi, g)?;

    let mut n = 0;
    let (mut lo0, mut hi0, mut lo1, mut hi1) =
        (f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let lo = numba::max(numba::max(tb1, tc1), 0.0);
    let hi = min(ta1, tc2);
    if lo < hi {
        lo0 = lo;
        hi0 = hi;
        n = 1;
    }
    let lo = numba::max(numba::max(ta2, tc1), 0.0);
    let hi = min(tb2, tc2);
    if lo < hi {
        if n == 0 {
            lo0 = lo;
            hi0 = hi;
        } else {
            lo1 = lo;
            hi1 = hi;
        }
        n += 1;
    }
    Ok((n, lo0, hi0, lo1, hi1))
}

/// numba's scalar `a / b`: `ZeroDivisionError` when `b == 0.0`.
#[inline]
fn div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        return Err(Error::ZeroDivision("division by zero".to_owned()));
    }
    Ok(a / b)
}

/// `(distance from the center to the nose circle)**2 - D**2` at time `t`.
///
/// Positive means clear of the cushion, zero means touching.
pub fn torus_residual(
    t: f64,
    X0: f64,
    Y0: f64,
    Z0: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    g: f64,
    r: f64,
    D: f64,
) -> f64 {
    let X = X0 + vx * t;
    let Y = Y0 + vy * t;
    let Z = Z0 + vz * t - 0.5 * g * t * t;
    let rho = (X * X + Y * Y).sqrt();
    // `(rho - r) ** 2` inside numba is `x * x`.
    (rho - r) * (rho - r) + Z * Z - D * D
}

/// Smallest real root at or after `t_min` where the quartic is non-increasing.
///
/// Errors: `ValueError` from the quartic solver when `a4 == 0.0`.
pub(crate) fn _first_entry_root(
    a0: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    a4: f64,
    t_min: f64,
) -> Result<f64> {
    let roots = quartic::solve(a4, a3, a2, a1, a0).map_err(|e| Error::Value(e.to_string()))?;
    let mut best = f64::INFINITY;
    for i in 0..4 {
        let root = roots[i];
        if !is_real_number(root, ABS_OR_REL_CUTOFF, RTOL, ATOL) {
            continue;
        }
        let t = root.re;
        if t < t_min - 1e-12 || t >= best {
            continue;
        }
        let slope = a1 + 2.0 * a2 * t + 3.0 * a3 * t * t + 4.0 * a4 * t * t * t;
        if slope > 0.0 {
            continue;
        }
        best = t;
    }
    Ok(best)
}

/// Enclosing-quadric iteration inside one window, see the module docstring.
///
/// Quirk (inventory physics 2.7): after [`MAX_SOLVES`] iterations without
/// convergence the last iterate `t_k` is returned, not `inf`.
pub(crate) fn _contact_time_in_window(
    lo: f64,
    hi: f64,
    X0: f64,
    Y0: f64,
    Z0: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    g: f64,
    r: f64,
    D: f64,
) -> Result<f64> {
    let alpha = vx * vx + vy * vy;
    let beta = 2.0 * (X0 * vx + Y0 * vy);
    let gamma = X0 * X0 + Y0 * Y0;
    let z0 = Z0 * Z0;
    let z1 = 2.0 * Z0 * vz;
    let z2 = vz * vz - g * Z0;
    let z3 = -g * vz;
    let z4 = 0.25 * g * g;
    let offset = r * r - D * D;

    let mut t_k = lo;
    for _ in 0..MAX_SOLVES {
        let X = X0 + vx * t_k;
        let Y = Y0 + vy * t_k;
        let mut c = (X * X + Y * Y).sqrt();
        c = numba::max(c, C_FLOOR);
        let k = 1.0 - r / c;
        let t_next = _first_entry_root(
            z0 + k * gamma + offset - r * c,
            z1 + k * beta,
            z2 + k * alpha,
            z3,
            z4,
            t_k,
        )?;
        if t_next == f64::INFINITY || t_next > hi + 1e-9 {
            return Ok(f64::INFINITY);
        }
        if torus_residual(t_next, X0, Y0, Z0, vx, vy, vz, g, r, D) <= RESIDUAL_TOL {
            return Ok(t_next);
        }
        t_k = t_next;
    }
    Ok(t_k)
}

/// The interval of `t` on which `f0 + f1 t >= 0`; empty is `(inf, -inf)`.
pub(crate) fn _half_line(f0: f64, f1: f64) -> (f64, f64) {
    if f1 > 0.0 {
        return (-f0 / f1, f64::INFINITY);
    }
    if f1 < 0.0 {
        return (f64::NEG_INFINITY, -f0 / f1);
    }
    if f0 >= 0.0 {
        return (f64::NEG_INFINITY, f64::INFINITY);
    }
    (f64::INFINITY, f64::NEG_INFINITY)
}

/// Times at which the horizontal path lies in a wedge of at most a half turn.
///
/// The wedge opens counterclockwise from azimuth `start` through `span`. It is
/// the intersection of two half-planes, counterclockwise of the start ray and
/// clockwise of the end ray, and a straight path crosses each boundary at most once.
pub(crate) fn _wedge_interval(
    X0: f64,
    Y0: f64,
    vx: f64,
    vy: f64,
    start: f64,
    span: f64,
) -> (f64, f64) {
    let (cs, ss) = (start.cos(), start.sin());
    let (ce, se) = ((start + span).cos(), (start + span).sin());
    let (lo_s, hi_s) = _half_line(cs * Y0 - ss * X0, cs * vy - ss * vx);
    let (lo_e, hi_e) = _half_line(se * X0 - ce * Y0, se * vx - ce * vy);
    (numba::max(lo_s, lo_e), min(hi_s, hi_e))
}

/// Time intervals in which the horizontal path has an azimuth on the arc.
///
/// An arc of at most a half turn is a convex wedge, which a straight path occupies
/// for one interval. A wider arc has a convex complement, so the path is on the arc
/// except for one interval, giving up to two. The whole ring gives one unbounded
/// interval. Returns `(count, lo0, hi0, lo1, hi1)`; unused entries are `inf`.
pub fn arc_intervals(
    X0: f64,
    Y0: f64,
    vx: f64,
    vy: f64,
    arc_start: f64,
    arc_span: f64,
) -> Intervals {
    if arc_span >= 2.0 * PI {
        return (
            1,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
    }
    if arc_span <= PI {
        let (lo, hi) = _wedge_interval(X0, Y0, vx, vy, arc_start, arc_span);
        if lo < hi {
            return (1, lo, hi, f64::INFINITY, f64::INFINITY);
        }
        return NONE;
    }
    let (lo, hi) = _wedge_interval(X0, Y0, vx, vy, arc_start + arc_span, 2.0 * PI - arc_span);
    if lo >= hi {
        return (
            1,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
    }
    if lo == f64::NEG_INFINITY {
        return (1, hi, f64::INFINITY, f64::INFINITY, f64::INFINITY);
    }
    if hi == f64::INFINITY {
        return (1, f64::NEG_INFINITY, lo, f64::INFINITY, f64::INFINITY);
    }
    (2, f64::NEG_INFINITY, lo, hi, f64::INFINITY)
}

/// The iteration on one window clipped to each arc interval in turn.
pub(crate) fn _contact_time_in_arc_window(
    lo: f64,
    hi: f64,
    m: i64,
    a0: f64,
    b0: f64,
    a1: f64,
    b1: f64,
    X0: f64,
    Y0: f64,
    Z0: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    g: f64,
    r: f64,
    D: f64,
) -> Result<f64> {
    let (l0, h0) = (numba::max(lo, a0), min(hi, b0));
    if l0 < h0 {
        let t = _contact_time_in_window(l0, h0, X0, Y0, Z0, vx, vy, vz, g, r, D)?;
        if t < f64::INFINITY {
            return Ok(t);
        }
    }
    if m == 1 {
        return Ok(f64::INFINITY);
    }
    let (l1, h1) = (numba::max(lo, a1), min(hi, b1));
    if l1 < h1 {
        return _contact_time_in_window(l1, h1, X0, Y0, Z0, vx, vy, vz, g, r, D);
    }
    Ok(f64::INFINITY)
}

/// Time until a parabolic trajectory first comes within `D` of the nose arc.
///
/// The trajectory is `p0 + v t - (g / 2) t**2 z_hat` with `p0` relative to the
/// torus center, whose nose circle of radius `r` lies in the plane `z = 0`. Only
/// the arc of `arc_span` radians counterclockwise from azimuth `arc_start` is
/// cushion, and only approaching contacts count, so a center already within `D`
/// and moving away is not reported. Returns `inf` when there is no contact.
pub fn parabola_torus_contact_time(
    p0: &[f64; 3],
    v: &[f64; 3],
    g: f64,
    r: f64,
    D: f64,
    arc_start: f64,
    arc_span: f64,
) -> Result<f64> {
    let (X0, Y0, Z0) = (p0[0], p0[1], p0[2]);
    let (vx, vy, vz) = (v[0], v[1], v[2]);
    let (n, lo0, hi0, lo1, hi1) = torus_contact_windows(X0, Y0, Z0, vx, vy, vz, g, r, D)?;
    if n == 0 {
        return Ok(f64::INFINITY);
    }
    let (m, a0, b0, a1, b1) = arc_intervals(X0, Y0, vx, vy, arc_start, arc_span);
    if m == 0 {
        return Ok(f64::INFINITY);
    }
    let t =
        _contact_time_in_arc_window(lo0, hi0, m, a0, b0, a1, b1, X0, Y0, Z0, vx, vy, vz, g, r, D)?;
    if t < f64::INFINITY || n == 1 {
        return Ok(t);
    }
    _contact_time_in_arc_window(lo1, hi1, m, a0, b0, a1, b1, X0, Y0, Z0, vx, vy, vz, g, r, D)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_entry_root_with_zero_leading_coefficient_is_a_value_error() {
        // `quartic.solve` raises ValueError when `a4 == 0` (pooltool 0.6.0 raises it
        // from the jitted call as well); `0.25 * g * g` is zero for g = 0.
        let e = _first_entry_root(1.0, 1.0, 1.0, 1.0, 0.0, 0.0).unwrap_err();
        assert_eq!(e.python_name(), "ValueError");
    }

    #[test]
    fn first_entry_root_takes_only_non_increasing_roots() {
        // -t^4 + t^2 + 1: the positive real root sqrt((1 + sqrt(5)) / 2) lies on the
        // decreasing branch, so it is the first entry.
        let t = _first_entry_root(1.0, 0.0, 1.0, 0.0, -1.0, 0.0).unwrap();
        assert!(
            (t - ((1.0 + 5.0_f64.sqrt()) / 2.0).sqrt()).abs() < 1e-12,
            "{t}"
        );
        // t^4 + t^2 - 1: its positive root lies on an increasing branch (slope > 0),
        // so nothing qualifies. pooltool 0.6.0 returns inf for these arguments.
        assert_eq!(
            _first_entry_root(-1.0, 0.0, 1.0, 0.0, 1.0, 0.0).unwrap(),
            f64::INFINITY
        );
    }

    #[test]
    fn half_line_cases() {
        assert_eq!(_half_line(1.0, 2.0), (-0.5, f64::INFINITY));
        assert_eq!(_half_line(1.0, -2.0), (f64::NEG_INFINITY, 0.5));
        assert_eq!(_half_line(0.0, 0.0), (f64::NEG_INFINITY, f64::INFINITY));
        assert_eq!(_half_line(-1.0, 0.0), (f64::INFINITY, f64::NEG_INFINITY));
        // NaN slope falls through to the `f0 >= 0` test, as in Python.
        assert_eq!(
            _half_line(1.0, f64::NAN),
            (f64::NEG_INFINITY, f64::INFINITY)
        );
    }
}
