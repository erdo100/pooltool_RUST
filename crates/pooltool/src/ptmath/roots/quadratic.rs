//! Port of pooltool/ptmath/roots/quadratic.py

use num_complex::Complex64;

use crate::ptmath::compat::numba::{abs, div, mul, real, sqrt};

/// Solve `a*t^2 + b*t + c = 0` for its two roots.
///
/// Degenerate cases follow upstream: `a == 0, b != 0` is the linear equation and
/// gives its root in the first slot and NaN in the second; `a == 0, b == 0` gives
/// NaN twice. The NaNs are `nan + 0j` (what `np.full(2, np.nan, dtype=complex128)`
/// holds).
///
/// Every complex operation follows numba's arithmetic (`compat::numba`): a float
/// operand is first promoted to a complex number with zero imaginary part, then the
/// full complex product or quotient is evaluated, which matters for signed zeros and
/// non-finite values.
pub fn solve(a: f64, b: f64, c: f64) -> [Complex64; 2] {
    let _a = real(a);
    let _b = real(b);
    let _c = real(c);

    let mut roots = [Complex64::new(f64::NAN, 0.0); 2];

    if abs(_a) != 0.0 {
        // Quadratic case
        let d = mul(_b, _b) - mul(mul(real(4.0), _a), _c);
        let sqrt_d = sqrt(d);

        // Sign trick to reduce catastrophic cancellation
        let sign_b = if _b.re >= 0.0 { 1.0 } else { -1.0 };

        let mut r1_num = -_b - mul(real(sign_b), sqrt_d);
        let r1_den = mul(real(2.0), _a);

        // Fallback if numerator is tiny
        if abs(r1_num) < 1e-14 * abs(r1_den) {
            r1_num = -_b + mul(real(sign_b), sqrt_d);
        }

        let r1 = div(r1_num, r1_den);

        // Use product identity for x2
        let r2 = if abs(r1) < 1e-14 {
            div(-_b + sqrt_d, mul(real(2.0), _a))
        } else {
            div(div(_c, _a), r1)
        };

        roots[0] = r1;
        roots[1] = r2;
        return roots;
    }

    if abs(_b) != 0.0 {
        // Linear case
        let r1 = div(-_c, _b);
        roots[0] = r1;
        return roots;
    }

    // Equation is just c=0. Either zero or infinite solutions. Returns nans
    roots
}
