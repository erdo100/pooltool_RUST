//! No Python original: `scipy.optimize.toms748` (TOMS748Solver of scipy 1.18.1).
//!
//! Work package C02 (see `port/packages.md`).
//!
//! A port of `scipy/optimize/_zeros_py.py` (pure Python in scipy 1.18.1):
//! `toms748`, `TOMS748Solver` and its helpers `_notclose`, `_secant`,
//! `_update_bracket`, `_compute_divided_differences`, `_interpolated_poly`,
//! `_inverse_poly_zero`, `_newton_quadratic`. Algorithm 748 of Alefeld, Potra
//! and Shi, with the same steps in the same operation order, so that roots and
//! the iteration and function-call counts equal scipy's bit for bit
//! (`fixtures/c02/scipy_toms748.json`, tolerance class `Iter`).
//!
//! pooltool calls `sp.optimize.toms748(f, t_c, t_f)` with the defaults in
//! `stronge_compliant.slip_time_for_initial_stick` and
//! `slip_time_for_stick`; [`toms748`] is that call. The closure of a Python
//! function that can raise (a `ZeroDivisionError` inside `f`) returns a
//! `Result`: see [`toms748_with`].
//!
//! Which Python values are `float` and which `np.float64` matters for division
//! by zero (an exception versus inf/NaN, CONTRACT.md 5.1); in this solver
//! every division that can see a zero divisor is on numpy values, so none of
//! them raises.

use crate::compat::numpy::isclose;
use crate::error::{Error, Result};
use crate::ptmath::compat::numpy::pairwise_sum;

/// `_ECONVERGED`.
pub const ECONVERGED: i32 = 0;
/// `_ECONVERR`.
pub const ECONVERR: i32 = -2;
/// `_EINPROGRESS`.
pub const EINPROGRESS: i32 = 1;

/// `_xtol` of `_zeros_py.py`.
pub const XTOL: f64 = 2e-12;
/// `_rtol` of `_zeros_py.py`: `4 * np.finfo(float).eps`.
pub const RTOL: f64 = 4.0 * f64::EPSILON;
/// `_iter` of `_zeros_py.py`.
pub const ITER: i64 = 100;

const MU: f64 = 0.5;
const K_MIN: i64 = 1;
const K_MAX: i64 = 100;

/// The keyword arguments of `scipy.optimize.toms748`; `Default` is scipy's
/// signature (`k=1`, `xtol=2e-12`, `rtol=4*eps`, `maxiter=100`, `disp=True`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toms748Options {
    /// Number of Newton-quadratic steps per iteration (`>= 1`).
    pub k: i64,
    /// Absolute tolerance on the root (`> 0`).
    pub xtol: f64,
    /// Relative tolerance on the root (`>= 4*eps/4`).
    pub rtol: f64,
    /// Maximum number of iterations (`>= 1`).
    pub maxiter: i64,
    /// Raise `RuntimeError` when not converged (otherwise the flag says so).
    pub disp: bool,
}

impl Default for Toms748Options {
    fn default() -> Self {
        Self {
            k: 1,
            xtol: XTOL,
            rtol: RTOL,
            maxiter: ITER,
            disp: true,
        }
    }
}

/// The tuple `(root, function_calls, iterations, flag)` of
/// `TOMS748Solver.get_result` (`full_output=True`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toms748Result {
    /// The root.
    pub root: f64,
    /// Number of calls of `f`.
    pub function_calls: i64,
    /// Number of iterations.
    pub iterations: i64,
    /// [`ECONVERGED`] or [`ECONVERR`] (the latter only with `disp = false`).
    pub flag: i32,
}

// ---------------------------------------------------------------------------
// Python text formats used in messages (`f"{x:f}"`, `f"{x:e}"`, `{x}`)
// ---------------------------------------------------------------------------

/// `repr(float)`.
fn py_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let sci = format!("{:e}", x.abs());
    let (mant, exp) = sci.split_once('e').expect("exponent form");
    let exp: i32 = exp.parse().expect("exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    if (-4..16).contains(&exp) {
        let body = if exp >= 0 {
            let e = exp as usize;
            if digits.len() <= e + 1 {
                format!("{}{}.0", digits, "0".repeat(e + 1 - digits.len()))
            } else {
                format!("{}.{}", &digits[..e + 1], &digits[e + 1..])
            }
        } else {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        };
        format!("{sign}{body}")
    } else {
        let m = if digits.len() > 1 {
            format!("{}.{}", &digits[..1], &digits[1..])
        } else {
            digits
        };
        format!(
            "{sign}{m}e{}{:02}",
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    }
}

/// `f"{x:f}"`.
fn py_fixed(x: f64) -> String {
    if x.is_nan() {
        "nan".into()
    } else if x.is_infinite() {
        if x > 0.0 { "inf".into() } else { "-inf".into() }
    } else {
        format!("{x:.6}")
    }
}

/// `f"{x:e}"`.
fn py_exp(x: f64) -> String {
    if !x.is_finite() {
        return py_fixed(x);
    }
    let s = format!("{x:.6e}");
    let (mant, exp) = s.split_once('e').expect("exponent form");
    let exp: i32 = exp.parse().expect("exponent");
    format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
}

// ---------------------------------------------------------------------------
// helpers of `_zeros_py.py`
// ---------------------------------------------------------------------------

/// `np.sign` of a float.
fn np_sign(x: f64) -> f64 {
    if x.is_nan() {
        x
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `sum([a, b])`: Python's `sum` starts from the int 0.
fn py_sum2(ab: &[f64; 2]) -> f64 {
    (0.0 + ab[0]) + ab[1]
}

/// The exponent of `np.frexp(x)`.
fn frexp_exp(x: f64) -> i32 {
    if x == 0.0 || !x.is_finite() {
        return 0;
    }
    let bits = x.to_bits();
    let ef = ((bits >> 52) & 0x7ff) as i32;
    if ef == 0 {
        // subnormal: scale by 2**54 and correct
        let y = x * 18014398509481984.0;
        (((y.to_bits() >> 52) & 0x7ff) as i32) - 1022 - 54
    } else {
        ef - 1022
    }
}

/// `_notclose(fs, rtol, atol)`: every value present, non-zero and finite, and no
/// two of them close to each other.
fn notclose(fs: &[Option<f64>], rtol: f64, atol: f64) -> bool {
    let mut vals = Vec::with_capacity(fs.len());
    for f in fs {
        match f {
            Some(v) if *v != 0.0 => vals.push(*v),
            _ => return false, // `all(fs)`: None and 0 are falsy
        }
    }
    if !vals.iter().all(|v| v.is_finite()) {
        return false;
    }
    for i in 0..vals.len() - 1 {
        for j in i + 1..vals.len() {
            if isclose(vals[i], vals[j], rtol, atol, false) {
                return false;
            }
        }
    }
    true
}

/// `_secant(xvals, fvals)`.
fn secant(xvals: &[f64; 2], fvals: &[f64; 2]) -> f64 {
    let (x0, x1) = (xvals[0], xvals[1]);
    let (f0, f1) = (fvals[0], fvals[1]);
    if f0 == f1 {
        return f64::NAN;
    }
    if f1.abs() > f0.abs() {
        (-f0 / f1 * x1 + x0) / (1.0 - f0 / f1)
    } else {
        (-f1 / f0 * x0 + x1) / (1.0 - f1 / f0)
    }
}

/// `_update_bracket(ab, fab, c, fc)`: returns the discarded endpoint.
fn update_bracket(ab: &mut [f64; 2], fab: &mut [f64; 2], c: f64, fc: f64) -> (f64, f64) {
    let fa = fab[0];
    let idx = if np_sign(fa) * np_sign(fc) > 0.0 {
        0
    } else {
        1
    };
    let (rx, rfx) = (ab[idx], fab[idx]);
    fab[idx] = fc;
    ab[idx] = c;
    (rx, rfx)
}

/// `_interpolated_poly(xvals, fvals, x)` for four points (Neville's algorithm).
fn interpolated_poly(xvals: &[f64; 4], fvals: &[f64; 4], x: f64) -> f64 {
    const N: usize = 4;
    let mut q = [[0.0f64; N]; N];
    let mut d = [[0.0f64; N]; N];
    for i in 0..N {
        q[i][0] = fvals[i];
        d[i][0] = fvals[i];
    }
    for k in 1..N {
        for j in 0..N - k {
            let alpha = d[k + j][k - 1] - q[k - 1 + j][k - 1];
            let diffik = xvals[j] - xvals[k + j];
            q[k + j][k] = (xvals[k + j] - x) / diffik * alpha;
            d[k + j][k] = (xvals[j] - x) / diffik * alpha;
        }
    }
    // Expect Q[-1, 1:] to be small relative to Q[-1, 0] as x approaches a root
    pairwise_sum(&q[N - 1][1..]) + q[N - 1][0]
}

/// `_inverse_poly_zero(a, b, c, d, fa, fb, fc, fd)`: inverse cubic interpolation.
#[allow(clippy::too_many_arguments)]
fn inverse_poly_zero(a: f64, b: f64, c: f64, d: f64, fa: f64, fb: f64, fc: f64, fd: f64) -> f64 {
    interpolated_poly(&[fa, fb, fc, fd], &[a, b, c, d], 0.0)
}

/// `_newton_quadratic(ab, fab, d, fd, k)`.
fn newton_quadratic(ab: &[f64; 2], fab: &[f64; 2], d: f64, fd: f64, k: i64) -> f64 {
    let (a, b) = (ab[0], ab[1]);
    let (fa, fb) = (fab[0], fab[1]);
    // _compute_divided_differences([a, b, d], [fa, fb, fd], forward=True, full=False)
    let row0 = (fb - fa) / (b - a);
    let row1 = (fd - fb) / (d - b);
    let big_b = row0;
    let big_a = (row1 - row0) / (d - a);
    // Horner evaluation of fa + B * (x - a) + A * (x - a) * (x - b)
    let p = |x: f64| (big_a * (x - b) + big_b) * (x - a) + fa;

    if big_a == 0.0 {
        a - fa / big_b
    } else {
        let mut r = if np_sign(big_a) * np_sign(fa) > 0.0 {
            a
        } else {
            b
        };
        // Apply k Newton-Raphson steps to _P(x), starting from x=r
        for _ in 0..k {
            let r1 = r - p(r) / (big_b + big_a * (2.0 * r - a - b));
            if !(ab[0] < r1 && r1 < ab[1]) {
                if ab[0] < r && r < ab[1] {
                    return r;
                }
                r = py_sum2(ab) / 2.0;
                break;
            }
            r = r1;
        }
        r
    }
}

// ---------------------------------------------------------------------------
// TOMS748Solver
// ---------------------------------------------------------------------------

struct Solver<F> {
    f: F,
    function_calls: i64,
    iterations: i64,
    k: i64,
    ab: [f64; 2],
    fab: [f64; 2],
    d: f64,
    fd: f64,
    e: Option<f64>,
    fe: Option<f64>,
    xtol: f64,
    rtol: f64,
    maxiter: i64,
}

impl<F: FnMut(f64) -> Result<f64>> Solver<F> {
    fn new(f: F) -> Self {
        Self {
            f,
            function_calls: 0,
            iterations: 0,
            k: 2,
            ab: [f64::NAN, f64::NAN],
            fab: [f64::NAN, f64::NAN],
            d: f64::NAN,
            fd: f64::NAN,
            e: None,
            fe: None,
            xtol: XTOL,
            rtol: RTOL,
            maxiter: ITER,
        }
    }

    fn configure(&mut self, xtol: f64, rtol: f64, maxiter: i64, k: i64) {
        self.xtol = xtol;
        self.rtol = rtol;
        self.maxiter = maxiter;
        // Silently replace a low value of k with 1; a high one with _K_MAX
        // (scipy warns with a RuntimeWarning, which the port does not print)
        self.k = k.max(K_MIN);
        if self.k > K_MAX {
            self.k = K_MAX;
        }
    }

    /// `_callf`, with the `f_raise` wrapper of `toms748` around the user function.
    fn callf(&mut self, x: f64) -> Result<f64> {
        let fx = (self.f)(x)?;
        // f_raise: a NaN value stops the solver
        if fx.is_nan() {
            return Err(Error::Value(format!(
                "The function value at x={} is NaN; solver cannot continue.",
                py_repr(x)
            )));
        }
        self.function_calls += 1;
        if !fx.is_finite() {
            return Err(Error::Value(format!(
                "Invalid function value: f({}) -> {} ",
                py_fixed(x),
                py_repr(fx)
            )));
        }
        Ok(fx)
    }

    fn get_result(&self, x: f64, flag: i32) -> Toms748Result {
        Toms748Result {
            root: x,
            function_calls: self.function_calls,
            iterations: self.iterations,
            flag,
        }
    }

    fn update_bracket(&mut self, c: f64, fc: f64) -> (f64, f64) {
        update_bracket(&mut self.ab, &mut self.fab, c, fc)
    }

    fn start(&mut self, a: f64, b: f64) -> Result<(i32, f64)> {
        self.function_calls = 0;
        self.iterations = 0;
        self.ab = [a, b];
        if !a.is_finite() {
            return Err(Error::Value(format!("Invalid x value: {} ", py_repr(a))));
        }
        if !b.is_finite() {
            return Err(Error::Value(format!("Invalid x value: {} ", py_repr(b))));
        }
        let fa = self.callf(a)?;
        if !fa.is_finite() {
            return Err(Error::Value(format!(
                "Invalid function value: f({}) -> {} ",
                py_fixed(a),
                py_repr(fa)
            )));
        }
        if fa == 0.0 {
            return Ok((ECONVERGED, a));
        }
        let fb = self.callf(b)?;
        if !fb.is_finite() {
            return Err(Error::Value(format!(
                "Invalid function value: f({}) -> {} ",
                py_fixed(b),
                py_repr(fb)
            )));
        }
        if fb == 0.0 {
            return Ok((ECONVERGED, b));
        }
        if np_sign(fb) * np_sign(fa) > 0.0 {
            return Err(Error::Value(format!(
                "f(a) and f(b) must have different signs, but f({})={}, f({})={} ",
                py_exp(a),
                py_exp(fa),
                py_exp(b),
                py_exp(fb)
            )));
        }
        self.fab = [fa, fb];
        Ok((EINPROGRESS, py_sum2(&self.ab) / 2.0))
    }

    fn get_status(&self) -> (i32, f64) {
        let [a, b] = self.ab;
        if isclose(a, b, self.rtol, self.xtol, false) {
            return (ECONVERGED, py_sum2(&self.ab) / 2.0);
        }
        if self.iterations >= self.maxiter {
            return (ECONVERR, py_sum2(&self.ab) / 2.0);
        }
        (EINPROGRESS, py_sum2(&self.ab) / 2.0)
    }

    /// One step of Algorithm 4.1 (k=1) or 4.2 (k=2) of [APS1995].
    fn iterate(&mut self) -> Result<(i32, f64)> {
        self.iterations += 1;
        let eps = f64::EPSILON;
        let (mut d, mut fd, mut e, mut fe) = (self.d, self.fd, self.e, self.fe);
        let ab_width = self.ab[1] - self.ab[0]; // need the start width below
        let mut c: Option<f64> = None;

        for nsteps in 2..self.k + 2 {
            // If the f-values are sufficiently separated, perform an inverse
            // polynomial interpolation step. Otherwise, nsteps repeats of an
            // approximate Newton-Raphson step.
            if notclose(
                &[Some(self.fab[0]), Some(self.fab[1]), Some(fd), fe],
                0.0,
                32.0 * eps,
            ) {
                let c0 = inverse_poly_zero(
                    self.ab[0],
                    self.ab[1],
                    d,
                    e.expect("fe is present when e is"),
                    self.fab[0],
                    self.fab[1],
                    fd,
                    fe.expect("checked by notclose"),
                );
                if self.ab[0] < c0 && c0 < self.ab[1] {
                    c = Some(c0);
                }
            }
            let cc = match c {
                Some(v) => v,
                None => newton_quadratic(&self.ab, &self.fab, d, fd, nsteps),
            };
            c = Some(cc);

            let fc = self.callf(cc)?;
            if fc == 0.0 {
                return Ok((ECONVERGED, cc));
            }

            // re-bracket
            e = Some(d);
            fe = Some(fd);
            let (nd, nfd) = self.update_bracket(cc, fc);
            d = nd;
            fd = nfd;
        }

        // u is the endpoint with the smallest f-value
        let uix = if self.fab[0].abs() < self.fab[1].abs() {
            0
        } else {
            1
        };
        let (u, fu) = (self.ab[uix], self.fab[uix]);

        // _compute_divided_differences(ab, fab, forward=(uix == 0), full=False)[1]
        let big_a = (self.fab[1] - self.fab[0]) / (self.ab[1] - self.ab[0]);
        let mut c = u - 2.0 * fu / big_a;
        if (c - u).abs() > 0.5 * (self.ab[1] - self.ab[0]) {
            c = py_sum2(&self.ab) / 2.0;
        } else if isclose(c, u, eps, 0.0, false) {
            // c didn't change (much). Either because the f-values at the
            // endpoints have vastly differing magnitudes, or because the root
            // is very close to that endpoint
            let frs = [frexp_exp(self.fab[0]), frexp_exp(self.fab[1])];
            if frs[uix] < frs[1 - uix] - 50 {
                // differ by more than 2**50
                c = (31.0 * self.ab[uix] + self.ab[1 - uix]) / 32.0;
            } else {
                // make a bigger adjustment, about the size of the requested tolerance
                let mm = if uix == 0 { 1.0 } else { -1.0 };
                let adj = mm * c.abs() * self.rtol + mm * self.xtol;
                c = u + adj;
            }
            if !(self.ab[0] < c && c < self.ab[1]) {
                c = py_sum2(&self.ab) / 2.0;
            }
        }

        let fc = self.callf(c)?;
        if fc == 0.0 {
            return Ok((ECONVERGED, c));
        }

        e = Some(d);
        fe = Some(fd);
        let (nd, nfd) = self.update_bracket(c, fc);
        d = nd;
        fd = nfd;

        // If the width of the new interval did not decrease enough, bisect
        if self.ab[1] - self.ab[0] > MU * ab_width {
            e = Some(d);
            fe = Some(fd);
            let z = py_sum2(&self.ab) / 2.0;
            let fz = self.callf(z)?;
            if fz == 0.0 {
                return Ok((ECONVERGED, z));
            }
            let (nd, nfd) = self.update_bracket(z, fz);
            d = nd;
            fd = nfd;
        }

        // Record d and e for next iteration
        self.d = d;
        self.fd = fd;
        self.e = e;
        self.fe = fe;

        Ok(self.get_status())
    }

    fn solve(&mut self, a: f64, b: f64, o: &Toms748Options) -> Result<Toms748Result> {
        self.configure(o.xtol, o.rtol, o.maxiter, o.k);
        let (status, xn) = self.start(a, b)?;
        if status == ECONVERGED {
            return Ok(self.get_result(xn, ECONVERGED));
        }

        // The first step only has two x-values.
        let mut c = secant(&self.ab, &self.fab);
        if !(self.ab[0] < c && c < self.ab[1]) {
            c = py_sum2(&self.ab) / 2.0;
        }
        let fc = self.callf(c)?;
        if fc == 0.0 {
            return Ok(self.get_result(c, ECONVERGED));
        }

        let (d, fd) = self.update_bracket(c, fc);
        self.d = d;
        self.fd = fd;
        self.e = None;
        self.fe = None;
        self.iterations += 1;

        loop {
            let (status, xn) = self.iterate()?;
            if status == ECONVERGED {
                return Ok(self.get_result(xn, ECONVERGED));
            }
            if status == ECONVERR {
                if o.disp {
                    return Err(Error::Runtime(format!(
                        "Failed to converge after {} iterations, bracket is [{}, {}]",
                        self.iterations + 1,
                        py_repr(self.ab[0]),
                        py_repr(self.ab[1])
                    )));
                }
                return Ok(self.get_result(xn, ECONVERR));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// public entry points
// ---------------------------------------------------------------------------

/// `scipy.optimize.toms748(f, a, b, k=..., xtol=..., rtol=..., maxiter=...,
/// full_output=True, disp=...)` with a function that can fail: the closure
/// returns `Err` where the Python function raises, and the error propagates
/// out of the solver unchanged.
///
/// Errors (the Python exception classes): `ValueError` for invalid arguments
/// (`xtol <= 0`, `rtol < 4*eps/4`, `maxiter < 1`, a non-finite or unordered
/// bracket, `k < 1`), for `f(a)` and `f(b)` of the same sign, and for a NaN or
/// infinite function value; `RuntimeError` when the iteration limit is hit and
/// `disp` is true.
pub fn toms748_with<F>(f: F, a: f64, b: f64, options: &Toms748Options) -> Result<Toms748Result>
where
    F: FnMut(f64) -> Result<f64>,
{
    let o = options;
    if o.xtol <= 0.0 {
        return Err(Error::Value(format!("xtol too small ({} <= 0)", o.xtol)));
    }
    if o.rtol < RTOL / 4.0 {
        return Err(Error::Value(format!(
            "rtol too small ({} < {})",
            o.rtol,
            RTOL / 4.0
        )));
    }
    if o.maxiter < 1 {
        return Err(Error::Value("maxiter must be greater than 0".into()));
    }
    if !a.is_finite() {
        return Err(Error::Value(format!("a is not finite {}", py_repr(a))));
    }
    if !b.is_finite() {
        return Err(Error::Value(format!("b is not finite {}", py_repr(b))));
    }
    if a >= b {
        return Err(Error::Value(format!(
            "a and b are not an interval [{}, {}]",
            py_repr(a),
            py_repr(b)
        )));
    }
    if o.k < 1 {
        return Err(Error::Value(format!("k too small ({} < 1)", o.k)));
    }
    let mut solver = Solver::new(f);
    solver.solve(a, b, o)
}

/// `scipy.optimize.toms748(f, a, b)` with the default arguments, as pooltool
/// calls it: returns the root.
pub fn toms748<F>(mut f: F, a: f64, b: f64) -> Result<f64>
where
    F: FnMut(f64) -> f64,
{
    toms748_with(|x| Ok(f(x)), a, b, &Toms748Options::default()).map(|r| r.root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scipy_docstring_example() {
        // toms748(lambda x: x**3 - 1, 0, 2, full_output=True): root 1.0,
        // 11 function calls, 5 iterations
        let r = toms748_with(
            |x| Ok(x * x * x - 1.0),
            0.0,
            2.0,
            &Toms748Options::default(),
        )
        .unwrap();
        assert_eq!(r.root, 1.0);
        assert_eq!(r.function_calls, 11);
        assert_eq!(r.iterations, 5);
        assert_eq!(r.flag, ECONVERGED);
    }

    #[test]
    fn invalid_arguments_are_value_errors() {
        let f = |x: f64| x * x * x - 1.0;
        assert_eq!(
            toms748(f, 2.0, 0.0).unwrap_err().python_name(),
            "ValueError"
        );
        assert_eq!(
            toms748(f, 2.0, 3.0).unwrap_err().python_name(),
            "ValueError"
        );
        let o = Toms748Options {
            xtol: 0.0,
            ..Default::default()
        };
        assert_eq!(
            toms748_with(|x| Ok(f(x)), 0.0, 2.0, &o)
                .unwrap_err()
                .python_name(),
            "ValueError"
        );
    }

    #[test]
    fn failing_function_propagates() {
        let r = toms748_with(
            |x| {
                if x == 0.0 {
                    Err(Error::ZeroDivision("float division by zero".into()))
                } else {
                    Ok(1.0 / x - 1.0)
                }
            },
            0.0,
            2.0,
            &Toms748Options::default(),
        );
        assert_eq!(r.unwrap_err().python_name(), "ZeroDivisionError");
    }

    #[test]
    fn convergence_failure_follows_disp() {
        let f = |x: f64| Ok((x - 1.0).powi(9));
        let mut o = Toms748Options {
            maxiter: 3,
            ..Default::default()
        };
        assert_eq!(
            toms748_with(f, 0.0, 3.0, &o).unwrap_err().python_name(),
            "RuntimeError"
        );
        o.disp = false;
        assert_eq!(toms748_with(f, 0.0, 3.0, &o).unwrap().flag, ECONVERR);
    }

    #[test]
    fn python_float_formats() {
        assert_eq!(py_repr(1.0), "1.0");
        assert_eq!(py_repr(0.1), "0.1");
        assert_eq!(py_repr(-2.5e-5), "-2.5e-05");
        assert_eq!(py_repr(1e16), "1e+16");
        assert_eq!(py_repr(123456789012345680.0), "1.2345678901234568e+17");
        assert_eq!(py_repr(1e15), "1000000000000000.0");
        assert_eq!(py_repr(0.0001), "0.0001");
        assert_eq!(py_repr(0.00001), "1e-05");
        assert_eq!(py_repr(f64::NAN), "nan");
        assert_eq!(py_exp(1.0), "1.000000e+00");
        assert_eq!(py_exp(-12345.678), "-1.234568e+04");
        assert_eq!(py_fixed(0.5), "0.500000");
    }

    #[test]
    fn frexp_exponents() {
        assert_eq!(frexp_exp(1.0), 1);
        assert_eq!(frexp_exp(0.5), 0);
        assert_eq!(frexp_exp(-8.0), 4);
        assert_eq!(frexp_exp(5e-324), -1073);
        assert_eq!(frexp_exp(0.0), 0);
    }
}
