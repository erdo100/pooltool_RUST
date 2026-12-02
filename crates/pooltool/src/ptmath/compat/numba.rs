//! Numba (0.62) semantics that pooltool's `@jit(nopython=True)` code relies on and
//! that Rust does not provide natively.
//!
//! No Python original: this file replaces what numba generates for complex
//! numbers and for the builtin `max`. Each function names the numba source it
//! follows (`numba/cpython/numbers.py`, `cmathimpl.py`, `builtins.py`).
//!
//! `num_complex::Complex64` is used as the data type only. Its own `*`, `/` and
//! `sqrt` use other algorithms (and `Complex * f64` multiplies component-wise),
//! which differ from numba in the last bits and in the sign of zero, infinity and
//! NaN handling. Addition, subtraction, negation and conjugation agree with numba
//! and are used directly.

use num_complex::Complex64;

/// `float -> complex` promotion: numba turns a float operand of a complex
/// operation into `complex(x, 0.0)` and then runs the full complex operation.
#[inline]
pub fn real(x: f64) -> Complex64 {
    Complex64::new(x, 0.0)
}

/// `a * b` for complex numbers: `(ac - bd) + (ad + bc)i`
/// (`complex_mul_impl` in `numba/cpython/numbers.py`).
#[inline]
pub fn mul(x: Complex64, y: Complex64) -> Complex64 {
    let (a, b) = (x.re, x.im);
    let (c, d) = (y.re, y.im);
    let ac = a * c;
    let bd = b * d;
    let ad = a * d;
    let bc = b * c;
    Complex64::new(ac - bd, ad + bc)
}

/// `a / b` for complex numbers, CPython's `_Py_c_quot` as copied into numba
/// (`complex_div_impl` in `numba/cpython/numbers.py`).
///
/// # Panics
///
/// Numba raises `ZeroDivisionError("complex division by zero")` when both parts of
/// the divisor are zero; this panics with the same message. The root solvers cannot
/// reach it (see `roots::quartic::_quartic_numba::solve`).
#[inline]
pub fn div(a: Complex64, b: Complex64) -> Complex64 {
    let (areal, aimag) = (a.re, a.im);
    let (breal, bimag) = (b.re, b.im);
    // Python truthiness: a float is falsy only when it equals zero (NaN is truthy).
    if breal == 0.0 && bimag == 0.0 {
        panic!("complex division by zero");
    }
    if breal.abs() >= bimag.abs() {
        // Divide tops and bottom by b.real
        if breal == 0.0 {
            return Complex64::new(f64::NAN, f64::NAN);
        }
        let ratio = bimag / breal;
        let denom = breal + bimag * ratio;
        Complex64::new(
            (areal + aimag * ratio) / denom,
            (aimag - areal * ratio) / denom,
        )
    } else {
        // Divide tops and bottom by b.imag
        if bimag == 0.0 {
            return Complex64::new(f64::NAN, f64::NAN);
        }
        let ratio = breal / bimag;
        let denom = breal * ratio + bimag;
        Complex64::new(
            (areal * ratio + aimag) / denom,
            (aimag * ratio - areal) / denom,
        )
    }
}

/// `abs(z)` for a complex number: `math.hypot(z.real, z.imag)`
/// (`complex_abs_impl`). `f64::hypot` calls the C library's `hypot`, which is what
/// numba links (`_hypot` on Windows).
#[inline]
pub fn abs(z: Complex64) -> f64 {
    z.re.hypot(z.im)
}

/// `cmath.sqrt(z)` and `np.sqrt(z)` for a complex scalar (`sqrt_impl` in
/// `numba/cpython/cmathimpl.py`; NumPy's `npy_csqrt`, Algorithm 312 of CACM).
#[allow(clippy::eq_op)] // `b - b` is NaN for infinite b, deliberately
pub fn sqrt(z: Complex64) -> Complex64 {
    const ONE_PLUS_SQRT2: f64 = 1.0 + std::f64::consts::SQRT_2;
    // numba's `mathimpl.DBL_MAX / ONE_PLUS_SQRT2`
    const THRES: f64 = f64::MAX / ONE_PLUS_SQRT2;

    let mut a = z.re;
    let mut b = z.im;
    if a == 0.0 && b == 0.0 {
        return Complex64::new(b.abs(), b);
    }
    if b.is_infinite() {
        return Complex64::new(b.abs(), b);
    }
    if a.is_nan() {
        return Complex64::new(a, a);
    }
    if a.is_infinite() {
        return if a < 0.0 {
            Complex64::new((b - b).abs(), a.copysign(b))
        } else {
            Complex64::new(a, (b - b).copysign(b))
        };
    }

    // The remaining special case (b is NaN) is handled by the normal code path.

    // Scale to avoid overflow
    let scale = if a.abs() >= THRES || b.abs() >= THRES {
        a *= 0.25;
        b *= 0.25;
        true
    } else {
        false
    };
    // Algorithm 312, CACM vol 10, Oct 1967
    let (real, imag);
    if a >= 0.0 {
        let t = ((a + a.hypot(b)) * 0.5).sqrt();
        real = t;
        imag = b / (2.0 * t);
    } else {
        let t = ((-a + a.hypot(b)) * 0.5).sqrt();
        real = b.abs() / (2.0 * t);
        imag = t.copysign(b);
    }
    // Rescale
    if scale {
        Complex64::new(real * 2.0, imag)
    } else {
        Complex64::new(real, imag)
    }
}

/// Python's builtin `max(acc, v)` for two floats: `v` wins only if `v > acc`, so a
/// NaN in either position never replaces `acc` unless `acc` is the NaN
/// (`binary_minmax` in `numba/cpython/builtins.py`).
#[inline]
pub fn max(acc: f64, v: f64) -> f64 {
    if v > acc { v } else { acc }
}

// The expected values below were produced by numba 0.62.1 (`a / b`, `a * b`,
// `np.sqrt(a)` on complex128 scalars in `@jit(nopython=True)` functions).
#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: f64, b: f64) -> bool {
        (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
    }

    fn same_c(a: Complex64, b: Complex64) -> bool {
        same(a.re, b.re) && same(a.im, b.im)
    }

    #[test]
    fn division_matches_numba() {
        let cases = [
            (
                Complex64::new(1.0, 2.0),
                Complex64::new(3.0, -4.0),
                Complex64::new(-0.2, 0.4),
            ),
            (
                Complex64::new(1.0, 2.0),
                Complex64::new(0.001, 5.0),
                Complex64::new(0.4000399839984007, -0.19991999200320035),
            ),
            (
                Complex64::new(-0.0, 3.0),
                Complex64::new(2.0, 0.0),
                Complex64::new(0.0, 1.5),
            ),
            (
                Complex64::new(f64::INFINITY, 1.0),
                Complex64::new(2.0, 0.0),
                Complex64::new(f64::INFINITY, f64::NAN),
            ),
            (
                Complex64::new(1.0, 1.0),
                Complex64::new(0.0, 3.0),
                Complex64::new(0.3333333333333333, -0.3333333333333333),
            ),
            (
                Complex64::new(1.0, 1.0),
                Complex64::new(f64::NAN, 1.0),
                Complex64::new(f64::NAN, f64::NAN),
            ),
            (
                Complex64::new(1e300, 1e300),
                Complex64::new(1e-300, 1e-300),
                Complex64::new(f64::INFINITY, 0.0),
            ),
        ];
        for (a, b, want) in cases {
            assert!(
                same_c(div(a, b), want),
                "{a} / {b} = {} (numba: {want})",
                div(a, b)
            );
        }
    }

    #[test]
    #[should_panic(expected = "complex division by zero")]
    fn division_by_zero_panics_like_numba_raises() {
        div(Complex64::new(5.0, 6.0), Complex64::new(0.0, -0.0));
    }

    #[test]
    fn multiplication_promotes_floats_to_complex() {
        let cases = [
            (
                Complex64::new(2.0, 0.0),
                Complex64::new(f64::INFINITY, 1.0),
                Complex64::new(f64::INFINITY, f64::NAN),
            ),
            (
                Complex64::new(-0.0, 0.0),
                Complex64::new(1.0, 1.0),
                Complex64::new(-0.0, 0.0),
            ),
            (
                Complex64::new(1.0, 2.0),
                Complex64::new(3.0, -4.0),
                Complex64::new(11.0, 2.0),
            ),
            (
                Complex64::new(0.1, 0.2),
                Complex64::new(-0.3, 0.7),
                Complex64::new(-0.16999999999999998, 0.009999999999999995),
            ),
        ];
        for (a, b, want) in cases {
            assert!(
                same_c(mul(a, b), want),
                "{a} * {b} = {} (numba: {want})",
                mul(a, b)
            );
        }
    }

    /// Equal, or neighbors in the floating-point order: `hypot` comes from the C
    /// library, whose last bit may differ between platforms.
    fn within_one_ulp(a: f64, b: f64) -> bool {
        same(a, b)
            || (a.is_finite()
                && b.is_finite()
                && (a.to_bits() as i64 - b.to_bits() as i64).abs() <= 1)
    }

    #[test]
    fn square_root_matches_numba() {
        let cases = [
            (Complex64::new(-4.0, 0.0), Complex64::new(0.0, 2.0)),
            (Complex64::new(-4.0, -0.0), Complex64::new(0.0, -2.0)),
            (Complex64::new(3.0, 4.0), Complex64::new(2.0, 1.0)),
            (Complex64::new(0.0, 0.0), Complex64::new(0.0, 0.0)),
            (Complex64::new(-0.0, -0.0), Complex64::new(0.0, -0.0)),
            (
                Complex64::new(1e308, 1e308),
                Complex64::new(1.09868411346781e+154, 2.2754493028111367e+153),
            ),
            (
                Complex64::new(-1e-320, 5.0),
                Complex64::new(1.5811388300841895, 1.5811388300841898),
            ),
            (
                Complex64::new(f64::NAN, 1.0),
                Complex64::new(f64::NAN, f64::NAN),
            ),
            (
                Complex64::new(f64::INFINITY, 2.0),
                Complex64::new(f64::INFINITY, 0.0),
            ),
            (
                Complex64::new(f64::NEG_INFINITY, 2.0),
                Complex64::new(0.0, f64::INFINITY),
            ),
            (
                Complex64::new(1.0, f64::INFINITY),
                Complex64::new(f64::INFINITY, f64::INFINITY),
            ),
            (
                Complex64::new(2.0, f64::NAN),
                Complex64::new(f64::NAN, f64::NAN),
            ),
            (
                Complex64::new(0.3, -0.7),
                Complex64::new(0.7285524382590421, -0.4804046786753803),
            ),
        ];
        for (z, want) in cases {
            let got = sqrt(z);
            assert!(
                within_one_ulp(got.re, want.re) && within_one_ulp(got.im, want.im),
                "sqrt({z}) = {got} (numba: {want})"
            );
        }
    }

    #[test]
    fn python_max_keeps_the_accumulator_unless_strictly_greater() {
        assert_eq!(max(1.5, 2.5), 2.5);
        assert_eq!(max(2.5, 1.5), 2.5);
        // max(1.5, nan, 2.5) is 2.5 in Python: nan > 1.5 is false, then 2.5 > 1.5
        assert_eq!(max(max(1.5, f64::NAN), 2.5), 2.5);
        // a NaN accumulator is never replaced
        assert!(max(f64::NAN, 3.0).is_nan());
    }
}
