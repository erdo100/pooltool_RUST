//! Port of pooltool/ptmath/roots/_quartic_numba.py
//!
//! Translation of the "1010" quartic root-finding algorithm with modifications.
//!
//! The original implementation is written in C, and the Python module was written by
//! Claude Code.
//!
//! Modifications from the original algorithm:
//! - The threshold for falling back to an alternative factorization method has
//!   been loosened by a safety factor (`D2_SAFETY_FACTOR`). The original
//!   threshold was too strict for certain edge cases where the discriminant d2 is
//!   very small but nonzero, causing the algorithm to produce duplicate roots
//!   instead of four distinct roots. This is particularly relevant for Newton's
//!   cradle-like simulations where balls move with very similar velocities.
//!
//! References:
//! Orellana, A. G. and De Michele, C. (2020). Algorithm 1010: Boosting Efficiency
//! in Solving Quartic Equations with No Compromise in Accuracy. ACM Trans. Math.
//! Softw. 46(2), article 20. <https://doi.org/10.1145/3386241>
//!
//! # Numerical parity
//!
//! Every line follows the Python statement it translates, in the same operation
//! order, so the arithmetic (`+ - * /`, `sqrt`, `abs`, `copysign`) is bit-identical to
//! numba. Three kinds of operation need care and are handled as documented:
//!
//! * `math.acos`, `math.cos` and `math.pow` call the C library in both languages;
//!   see the parity table of the port for the measured differences.
//! * Complex products, quotients and square roots use numba's algorithms
//!   ([`crate::ptmath::compat::numba`]), not `num_complex`'s, and float operands of
//!   complex operations are promoted to complex first (numba's rule), which fixes the
//!   sign of zeros and the NaN pattern in degenerate cases.
//! * Python's `max(a, b, c)` returns NaN-sensitive results that differ from
//!   `f64::max`; [`crate::ptmath::compat::numba::max`] reproduces it.
//!
//! numba compiles with Python's error model, under which a scalar division by zero
//! raises `ZeroDivisionError`. Every divisor in this module is guarded by an earlier
//! test, except the complex quotient `bcx / zxmax`, which cannot be zero (a root pair
//! with `zxmax == 0` would need `acx == 0`, but `acx` has a positive imaginary part
//! in that branch or a nonzero `bcx`). 1.4 million random special-value coefficient
//! sets (zeros, infinities, NaNs, denormals, huge and tiny values) raised nothing
//! but the "not a quartic" `ValueError` in Python.

// The Python code assigns scratch errors that the next branch overwrites; the
// statements are kept one to one with it.
#![allow(unused_assignments)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::needless_late_init)]

use std::f64::consts::PI;

use num_complex::Complex64;

use crate::ptmath::compat::numba::{self as nb, real};
use crate::ptmath::error::NotAQuarticError;

const CUBIC_RESCAL_FACT: f64 = 3.488062113727083e102;
const QUART_RESCAL_FACT: f64 = 7.156344627944542e76;
/// `macheps = 2.2204460492503131e-16` upstream: the same double as `f64::EPSILON`.
const MACHEPS: f64 = f64::EPSILON;
const D2_SAFETY_FACTOR: f64 = 100.0;

fn oqs_solve_cubic_analytic_depressed_handle_inf(b: f64, c: f64) -> f64 {
    let pi2 = PI / 2.0;
    let twopi = 2.0 * PI;
    let q = -b / 3.0;
    let r = 0.5 * c;
    if r == 0.0 {
        return if b <= 0.0 { (-b).sqrt() } else { 0.0 };
    }

    let kk;
    if q.abs() < r.abs() {
        let qr = q / r;
        let qrsq = qr * qr;
        kk = 1.0 - q * qrsq;
    } else {
        let rq = r / q;
        kk = 1.0_f64.copysign(q) * (rq * rq / q - 1.0);
    }

    let sol;
    if kk < 0.0 {
        let sqrt_q = q.sqrt();
        let theta = ((r / q.abs()) / sqrt_q).acos();
        if theta < pi2 {
            sol = -2.0 * sqrt_q * (theta / 3.0).cos();
        } else {
            sol = -2.0 * sqrt_q * ((theta + twopi) / 3.0).cos();
        }
    } else {
        let a = if q.abs() < r.abs() {
            -1.0_f64.copysign(r) * (r.abs() * (1.0 + kk.sqrt())).powf(1.0 / 3.0)
        } else {
            -1.0_f64.copysign(r) * (r.abs() + q.abs().sqrt() * q.abs() * kk.sqrt()).powf(1.0 / 3.0)
        };
        let b_ = if a == 0.0 { 0.0 } else { q / a };
        sol = a + b_;
    }
    sol
}

fn oqs_solve_cubic_analytic_depressed(b: f64, c: f64) -> f64 {
    let q = -b / 3.0;
    let r = 0.5 * c;
    if q.abs() > 1e102 || r.abs() > 1e154 {
        return oqs_solve_cubic_analytic_depressed_handle_inf(b, c);
    }
    let q3 = q * q * q;
    let r2 = r * r;
    let sol;
    if r2 < q3 {
        let theta = (r / q3.sqrt()).acos();
        let sqrt_q = -2.0 * q.sqrt();
        if theta < PI / 2.0 {
            sol = sqrt_q * (theta / 3.0).cos();
        } else {
            sol = sqrt_q * ((theta + 2.0 * PI) / 3.0).cos();
        }
    } else {
        let a = -1.0_f64.copysign(r) * (r.abs() + (r2 - q3).sqrt()).powf(1.0 / 3.0);
        let b_ = if a == 0.0 { 0.0 } else { q / a };
        sol = a + b_;
    }
    sol
}

fn oqs_calc_phi0(a: f64, b: f64, c: f64, d: f64, scaled: bool) -> f64 {
    let mut diskr = 9.0 * a * a - 24.0 * b;
    let s;
    if diskr > 0.0 {
        diskr = diskr.sqrt();
        if a > 0.0 {
            s = -2.0 * b / (3.0 * a + diskr);
        } else {
            s = -2.0 * b / (3.0 * a - diskr);
        }
    } else {
        s = -a / 4.0;
    }

    let aq = a + 4.0 * s;
    let bq = b + 3.0 * s * (a + 2.0 * s);
    let cq = c + s * (2.0 * b + s * (3.0 * a + 4.0 * s));
    let dq = d + s * (c + s * (b + s * (a + s)));
    let gg = bq * bq / 9.0;
    let hh = aq * cq;

    let mut g = hh - 4.0 * dq - 3.0 * gg;
    let mut h = (8.0 * dq + hh - 2.0 * gg) * bq / 3.0 - cq * cq - dq * aq * aq;
    let mut rmax = oqs_solve_cubic_analytic_depressed(g, h);
    if rmax.is_nan() || rmax.is_infinite() {
        rmax = oqs_solve_cubic_analytic_depressed_handle_inf(g, h);
        if (rmax.is_nan() || rmax.is_infinite()) && scaled {
            let rfact = CUBIC_RESCAL_FACT;
            let rfactsq = rfact * rfact;
            // `ggss` and `hhss` start as gg/rfactsq and hh/rfactsq upstream, but
            // both are overwritten before use; only `dqss` keeps its first value.
            let dqss = dq / rfactsq;
            let aqs = aq / rfact;
            let bqs = bq / rfact;
            let cqs = cq / rfact;
            let ggss = bqs * bqs / 9.0;
            let hhss = aqs * cqs;
            g = hhss - 4.0 * dqss - 3.0 * ggss;
            h = (8.0 * dqss + hhss - 2.0 * ggss) * bqs / 3.0
                - cqs * (cqs / rfact)
                - (dq / rfact) * aqs * aqs;
            rmax = oqs_solve_cubic_analytic_depressed(g, h);
            if rmax.is_nan() || rmax.is_infinite() {
                rmax = oqs_solve_cubic_analytic_depressed_handle_inf(g, h);
            }
            rmax *= rfact;
        }
    }

    let mut x = rmax;
    let mut xsq = x * x;
    let xxx = x * xsq;
    let gx = g * x;
    let mut f = x * (xsq + g) + h;
    let mut maxtt = if xxx.abs() > gx.abs() {
        xxx.abs()
    } else {
        gx.abs()
    };
    maxtt = nb::max(maxtt, h.abs());

    if f.abs() > MACHEPS * maxtt {
        for _ in 0..8 {
            let df = 3.0 * xsq + g;
            if df == 0.0 {
                break;
            }
            let xold = x;
            x += -f / df;
            let fold = f;
            xsq = x * x;
            f = x * (xsq + g) + h;
            if f == 0.0 {
                break;
            }

            if f.abs() >= fold.abs() {
                x = xold;
                break;
            }
        }
    }
    x
}

fn oqs_calc_err_ldlt(b: f64, c: f64, d: f64, d2: f64, l1: f64, l2: f64, l3: f64) -> f64 {
    let mut sum = if b == 0.0 {
        (d2 + l1 * l1 + 2.0 * l3).abs()
    } else {
        (((d2 + l1 * l1 + 2.0 * l3) - b) / b).abs()
    };
    if c == 0.0 {
        sum += (2.0 * d2 * l2 + 2.0 * l1 * l3).abs();
    } else {
        sum += (((2.0 * d2 * l2 + 2.0 * l1 * l3) - c) / c).abs();
    }
    if d == 0.0 {
        sum += (d2 * l2 * l2 + l3 * l3).abs();
    } else {
        sum += (((d2 * l2 * l2 + l3 * l3) - d) / d).abs();
    }
    sum
}

/// Error of the factorization with complex coefficients. Upstream passes complex
/// numbers; every operation below is a complex operation of numba.
fn oqs_calc_err_abcd_cmplx(
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    aq: Complex64,
    bq: Complex64,
    cq: Complex64,
    dq: Complex64,
) -> f64 {
    let mut sum = if d == 0.0 {
        nb::abs(nb::mul(bq, dq))
    } else {
        nb::abs(nb::div(nb::mul(bq, dq) - real(d), real(d)))
    };
    if c == 0.0 {
        sum += nb::abs(nb::mul(bq, cq) + nb::mul(aq, dq));
    } else {
        sum += nb::abs(nb::div(
            (nb::mul(bq, cq) + nb::mul(aq, dq)) - real(c),
            real(c),
        ));
    }
    if b == 0.0 {
        sum += nb::abs(bq + nb::mul(aq, cq) + dq);
    } else {
        sum += nb::abs(nb::div((bq + nb::mul(aq, cq) + dq) - real(b), real(b)));
    }
    if a == 0.0 {
        sum += nb::abs(aq + cq);
    } else {
        sum += nb::abs(nb::div((aq + cq) - real(a), real(a)));
    }
    sum
}

fn oqs_calc_err_abcd(a: f64, b: f64, c: f64, d: f64, aq: f64, bq: f64, cq: f64, dq: f64) -> f64 {
    let mut sum = if d == 0.0 {
        (bq * dq).abs()
    } else {
        ((bq * dq - d) / d).abs()
    };
    if c == 0.0 {
        sum += (bq * cq + aq * dq).abs();
    } else {
        sum += (((bq * cq + aq * dq) - c) / c).abs();
    }
    if b == 0.0 {
        sum += (bq + aq * cq + dq).abs();
    } else {
        sum += (((bq + aq * cq + dq) - b) / b).abs();
    }
    if a == 0.0 {
        sum += (aq + cq).abs();
    } else {
        sum += (((aq + cq) - a) / a).abs();
    }
    sum
}

fn oqs_calc_err_abc(a: f64, b: f64, c: f64, aq: f64, bq: f64, cq: f64, dq: f64) -> f64 {
    let mut sum = if c == 0.0 {
        (bq * cq + aq * dq).abs()
    } else {
        (((bq * cq + aq * dq) - c) / c).abs()
    };
    if b == 0.0 {
        sum += (bq + aq * cq + dq).abs();
    } else {
        sum += (((bq + aq * cq + dq) - b) / b).abs();
    }
    if a == 0.0 {
        sum += (aq + cq).abs();
    } else {
        sum += (((aq + cq) - a) / a).abs();
    }
    sum
}

/// The residual error of the four coefficient equations, as used by `oqs_NRabcd`.
fn nr_errf(fvec: [f64; 4], a: f64, b: f64, c: f64, d: f64) -> f64 {
    let mut errf = if d == 0.0 {
        fvec[0].abs()
    } else {
        (fvec[0] / d).abs()
    };
    if c == 0.0 {
        errf += fvec[1].abs();
    } else {
        errf += (fvec[1] / c).abs();
    }
    if b == 0.0 {
        errf += fvec[2].abs();
    } else {
        errf += (fvec[2] / b).abs();
    }
    if a == 0.0 {
        errf += fvec[3].abs();
    } else {
        errf += (fvec[3] / a).abs();
    }
    errf
}

fn oqs_nrabcd(a: f64, b: f64, c: f64, d: f64, aq: f64, bq: f64, cq: f64, dq: f64) -> [f64; 4] {
    let (mut x0, mut x1, mut x2, mut x3) = (aq, bq, cq, dq);

    let mut fvec = [
        x1 * x3 - d,
        x1 * x2 + x0 * x3 - c,
        x1 + x0 * x2 + x3 - b,
        x0 + x2 - a,
    ];

    let mut errf = nr_errf(fvec, a, b, c, d);

    for _ in 0..8 {
        let x02 = x0 - x2;
        let det = x1 * x1 + x1 * (-x2 * x02 - 2.0 * x3) + x3 * (x0 * x02 + x3);
        if det == 0.0 {
            break;
        }

        let j00 = x02;
        let j01 = x3 - x1;
        let j02 = x1 * x2 - x0 * x3;
        let j03 = -x1 * j01 - x0 * j02;
        let j10 = x0 * j00 + j01;
        let j11 = -x1 * j00;
        let j12 = -x1 * j01;
        let j13 = -x1 * j02;
        let j20 = -j00;
        let j21 = -j01;
        let j22 = -j02;
        let j23 = j02 * x2 + j01 * x3;
        let j30 = -x2 * j00 - j01;
        let j31 = j00 * x3;
        let j32 = x3 * j01;
        let j33 = x3 * j02;

        let dx0 = j00 * fvec[0] + j01 * fvec[1] + j02 * fvec[2] + j03 * fvec[3];
        let dx1 = j10 * fvec[0] + j11 * fvec[1] + j12 * fvec[2] + j13 * fvec[3];
        let dx2 = j20 * fvec[0] + j21 * fvec[1] + j22 * fvec[2] + j23 * fvec[3];
        let dx3 = j30 * fvec[0] + j31 * fvec[1] + j32 * fvec[2] + j33 * fvec[3];

        let (xold0, xold1, xold2, xold3) = (x0, x1, x2, x3);

        x0 += -dx0 / det;
        x1 += -dx1 / det;
        x2 += -dx2 / det;
        x3 += -dx3 / det;

        fvec = [
            x1 * x3 - d,
            x1 * x2 + x0 * x3 - c,
            x1 + x0 * x2 + x3 - b,
            x0 + x2 - a,
        ];

        let errfold = errf;
        errf = nr_errf(fvec, a, b, c, d);

        if errf == 0.0 {
            break;
        }
        if errf >= errfold {
            (x0, x1, x2, x3) = (xold0, xold1, xold2, xold3);
            break;
        }
    }

    [x0, x1, x2, x3]
}

fn oqs_solve_quadratic(a: f64, b: f64) -> (Complex64, Complex64) {
    let diskr = a * a - 4.0 * b;
    if diskr >= 0.0 {
        let div = if a >= 0.0 {
            -a - diskr.sqrt()
        } else {
            -a + diskr.sqrt()
        };

        let zmax = div / 2.0;

        let zmin = if zmax == 0.0 { 0.0 } else { b / zmax };

        // `zmax + 0.0j`: the float is promoted to a complex number and added
        let root0 = real(zmax) + Complex64::new(0.0, 0.0);
        let root1 = real(zmin) + Complex64::new(0.0, 0.0);
        (root0, root1)
    } else {
        let sqrtd = (-diskr).sqrt();
        // `-a / 2 + sqrtd / 2 * 1j` and `-a / 2 - sqrtd / 2 * 1j`
        let imag_part = nb::mul(real(sqrtd / 2.0), Complex64::new(0.0, 1.0));
        let root0 = real(-a / 2.0) + imag_part;
        let root1 = real(-a / 2.0) - imag_part;
        (root0, root1)
    }
}

/// Solve many quartic equations: `ps` holds one `[a, b, c, d, e]` per equation.
///
/// Returns the four complex roots of each, or [`NotAQuarticError`] (Python's
/// `ValueError`) if any equation has `a == 0`.
pub fn solve_many(ps: &[[f64; 5]]) -> Result<Vec<[Complex64; 4]>, NotAQuarticError> {
    ps.iter()
        .map(|p| solve(p[0], p[1], p[2], p[3], p[4]))
        .collect()
}

/// Solve quartic equation `a*t^4 + b*t^3 + c*t^2 + d*t + e = 0`.
///
/// Args:
/// - a: Coefficient of `t^4`. Must be nonzero.
/// - b: Coefficient of `t^3`.
/// - c: Coefficient of `t^2`.
/// - d: Coefficient of `t`.
/// - e: Constant term.
///
/// Returns the 4 complex roots, or [`NotAQuarticError`] (Python's `ValueError`)
/// if `a == 0` (the polynomial is not a quartic).
///
/// Note:
/// TODO (upstream): Currently, this handles genuine quartics only, i.e. `a != 0`.
///
/// For all collision-detection contexts that we're aware of, `a == 0` always
/// implies `b == 0`. Thus, the cubic case (`a == 0, b != 0`) is unreachable.
/// Thus, until this function handles `a == 0`, the workaround is to detect `a ==
/// 0` upstream and dispatch to the quadratic solver instead (after also verifying
/// that `b==0`).
pub fn solve(a: f64, b: f64, c: f64, d: f64, e: f64) -> Result<[Complex64; 4], NotAQuarticError> {
    if a == 0.0 {
        return Err(NotAQuarticError);
    }

    let mut roots = [Complex64::new(0.0, 0.0); 4];

    let mut a_p = b / a;
    let mut b_p = c / a;
    let mut c_p = d / a;
    let mut d_p = e / a;
    let mut phi0 = oqs_calc_phi0(a_p, b_p, c_p, d_p, false);

    let mut rfact = 1.0;
    if phi0.is_nan() || phi0.is_infinite() {
        rfact = QUART_RESCAL_FACT;
        a_p /= rfact;
        let rfactsq = rfact * rfact;
        b_p /= rfactsq;
        c_p /= rfactsq * rfact;
        d_p /= rfactsq * rfactsq;
        phi0 = oqs_calc_phi0(a_p, b_p, c_p, d_p, true);
    }

    let l1 = a_p / 2.0;
    let l3 = b_p / 6.0 + phi0 / 2.0;
    let del2 = c_p - a_p * l3;
    let mut nsol = 0;
    let bl311 = 2.0 * b_p / 3.0 - phi0 - l1 * l1;
    let dml3l3 = d_p - l3 * l3;

    let (mut d2m_0, mut d2m_1, mut d2m_2) = (0.0, 0.0, 0.0);
    let (mut l2m_0, mut l2m_1, mut l2m_2) = (0.0, 0.0, 0.0);
    let (mut res_0, mut res_1, mut res_2) = (0.0, 0.0, 0.0);

    if bl311 != 0.0 {
        d2m_0 = bl311;
        l2m_0 = del2 / (2.0 * d2m_0);
        res_0 = oqs_calc_err_ldlt(b_p, c_p, d_p, d2m_0, l1, l2m_0, l3);
        nsol = 1;
    }
    if del2 != 0.0 {
        if nsol == 0 {
            l2m_0 = 2.0 * dml3l3 / del2;
            if l2m_0 != 0.0 {
                d2m_0 = del2 / (2.0 * l2m_0);
                res_0 = oqs_calc_err_ldlt(b_p, c_p, d_p, d2m_0, l1, l2m_0, l3);
                nsol = 1;
            }
        } else if nsol == 1 {
            l2m_1 = 2.0 * dml3l3 / del2;
            if l2m_1 != 0.0 {
                d2m_1 = del2 / (2.0 * l2m_1);
                res_1 = oqs_calc_err_ldlt(b_p, c_p, d_p, d2m_1, l1, l2m_1, l3);
                nsol = 2;
            }
        }

        if nsol == 1 {
            d2m_1 = bl311;
            l2m_1 = 2.0 * dml3l3 / del2;
            res_1 = oqs_calc_err_ldlt(b_p, c_p, d_p, d2m_1, l1, l2m_1, l3);
            nsol = 2;
        } else if nsol == 2 {
            d2m_2 = bl311;
            l2m_2 = 2.0 * dml3l3 / del2;
            res_2 = oqs_calc_err_ldlt(b_p, c_p, d_p, d2m_2, l1, l2m_2, l3);
            nsol = 3;
        }
    }

    let (d2, l2);
    if nsol == 0 {
        l2 = 0.0;
        d2 = 0.0;
    } else if nsol == 1 {
        d2 = d2m_0;
        l2 = l2m_0;
    } else if nsol == 2 {
        if res_0 <= res_1 {
            d2 = d2m_0;
            l2 = l2m_0;
        } else {
            d2 = d2m_1;
            l2 = l2m_1;
        }
    } else if res_0 <= res_1 && res_0 <= res_2 {
        d2 = d2m_0;
        l2 = l2m_0;
    } else if res_1 <= res_2 {
        d2 = d2m_1;
        l2 = l2m_1;
    } else {
        d2 = d2m_2;
        l2 = l2m_2;
    }

    let mut whichcase = 0;
    let realcase_0;
    let mut realcase_1 = -1;
    let mut aq = 0.0;
    let mut bq = 0.0;
    let mut cq = 0.0;
    let mut dq = 0.0;
    let (mut aq1, mut bq1, mut cq1, mut dq1) = (0.0, 0.0, 0.0, 0.0);
    let zero = Complex64::new(0.0, 0.0);
    let (mut acx, mut bcx, mut ccx, mut dcx) = (zero, zero, zero, zero);
    let (mut acx1, mut bcx1, mut ccx1, mut dcx1) = (zero, zero, zero, zero);
    let mut err0 = 0.0;

    if d2 < 0.0 {
        let gamma = (-d2).sqrt();
        aq = l1 + gamma;
        bq = l3 + gamma * l2;

        cq = l1 - gamma;
        dq = l3 - gamma * l2;
        if dq.abs() < bq.abs() {
            dq = d_p / bq;
        } else if dq.abs() > bq.abs() {
            bq = d_p / dq;
        }
        if aq.abs() < cq.abs() {
            let (mut aqv_0, mut aqv_1, aqv_2);
            let (mut errv_0, mut errv_1, errv_2);
            aqv_0 = 0.0;
            aqv_1 = 0.0;
            errv_0 = 0.0;
            errv_1 = 0.0;
            let mut nsol = 0;
            if dq != 0.0 {
                aqv_0 = (c_p - bq * cq) / dq;
                errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_0, bq, cq, dq);
                nsol = 1;
            }
            if cq != 0.0 {
                if nsol == 0 {
                    aqv_0 = (b_p - dq - bq) / cq;
                    errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_0, bq, cq, dq);
                    nsol = 1;
                } else {
                    aqv_1 = (b_p - dq - bq) / cq;
                    errv_1 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_1, bq, cq, dq);
                    nsol = 2;
                }
            }
            if nsol == 0 {
                aqv_0 = a_p - cq;
                errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_0, bq, cq, dq);
                aq = aqv_0;
            } else if nsol == 1 {
                aqv_1 = a_p - cq;
                errv_1 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_1, bq, cq, dq);
                if errv_0 <= errv_1 {
                    aq = aqv_0;
                } else {
                    aq = aqv_1;
                }
            } else {
                aqv_2 = a_p - cq;
                errv_2 = oqs_calc_err_abc(a_p, b_p, c_p, aqv_2, bq, cq, dq);
                if errv_0 <= errv_1 && errv_0 <= errv_2 {
                    aq = aqv_0;
                } else if errv_1 <= errv_2 {
                    aq = aqv_1;
                } else {
                    aq = aqv_2;
                }
            }
        } else {
            let (mut cqv_0, mut cqv_1, cqv_2);
            let (mut errv_0, mut errv_1, errv_2);
            cqv_0 = 0.0;
            cqv_1 = 0.0;
            errv_0 = 0.0;
            errv_1 = 0.0;
            let mut nsol = 0;
            if bq != 0.0 {
                cqv_0 = (c_p - aq * dq) / bq;
                errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_0, dq);
                nsol = 1;
            }
            if aq != 0.0 {
                if nsol == 0 {
                    cqv_0 = (b_p - bq - dq) / aq;
                    errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_0, dq);
                    nsol = 1;
                } else {
                    cqv_1 = (b_p - bq - dq) / aq;
                    errv_1 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_1, dq);
                    nsol = 2;
                }
            }
            if nsol == 0 {
                cqv_0 = a_p - aq;
                errv_0 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_0, dq);
                cq = cqv_0;
            } else if nsol == 1 {
                cqv_1 = a_p - aq;
                errv_1 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_1, dq);
                if errv_0 <= errv_1 {
                    cq = cqv_0;
                } else {
                    cq = cqv_1;
                }
            } else {
                cqv_2 = a_p - aq;
                errv_2 = oqs_calc_err_abc(a_p, b_p, c_p, aq, bq, cqv_2, dq);
                if errv_0 <= errv_1 && errv_0 <= errv_2 {
                    cq = cqv_0;
                } else if errv_1 <= errv_2 {
                    cq = cqv_1;
                } else {
                    cq = cqv_2;
                }
            }
        }
        realcase_0 = 1;
    } else if d2 > 0.0 {
        let gamma = d2.sqrt();
        acx = Complex64::new(l1, gamma);
        bcx = Complex64::new(l3, gamma * l2);
        ccx = acx.conj();
        dcx = bcx.conj();
        realcase_0 = 0;
    } else {
        realcase_0 = -1;
    }

    if realcase_0 == -1
        || (d2.abs()
            <= D2_SAFETY_FACTOR
                * MACHEPS
                * nb::max(nb::max((2.0 * b_p / 3.0).abs(), phi0.abs()), l1 * l1))
    {
        let d3 = d_p - l3 * l3;
        let err1;
        if realcase_0 == 1 {
            err0 = oqs_calc_err_abcd(a_p, b_p, c_p, d_p, aq, bq, cq, dq);
        } else if realcase_0 == 0 {
            err0 = oqs_calc_err_abcd_cmplx(a_p, b_p, c_p, d_p, acx, bcx, ccx, dcx);
        }
        if d3 <= 0.0 {
            realcase_1 = 1;
            aq1 = l1;
            bq1 = l3 + (-d3).sqrt();
            cq1 = l1;
            dq1 = l3 - (-d3).sqrt();
            if dq1.abs() < bq1.abs() {
                dq1 = d_p / bq1;
            } else if dq1.abs() > bq1.abs() {
                bq1 = d_p / dq1;
            }
            err1 = oqs_calc_err_abcd(a_p, b_p, c_p, d_p, aq1, bq1, cq1, dq1);
        } else {
            realcase_1 = 0;
            acx1 = Complex64::new(l1, 0.0);
            bcx1 = Complex64::new(l3, d3.sqrt());
            ccx1 = Complex64::new(l1, 0.0);
            dcx1 = bcx1.conj();
            err1 = oqs_calc_err_abcd_cmplx(a_p, b_p, c_p, d_p, acx1, bcx1, ccx1, dcx1);
        }
        if realcase_0 == -1 || err1 < err0 {
            whichcase = 1;
            if realcase_1 == 1 {
                aq = aq1;
                bq = bq1;
                cq = cq1;
                dq = dq1;
            } else {
                acx = acx1;
                bcx = bcx1;
                ccx = ccx1;
                dcx = dcx1;
            }
        }
    }

    if (whichcase == 0 && realcase_0 == 1) || (whichcase == 1 && realcase_1 == 1) {
        [aq, bq, cq, dq] = oqs_nrabcd(a_p, b_p, c_p, d_p, aq, bq, cq, dq);
        (roots[0], roots[1]) = oqs_solve_quadratic(aq, bq);
        (roots[2], roots[3]) = oqs_solve_quadratic(cq, dq);
    } else if whichcase == 0 {
        let cdiskr = nb::div(nb::mul(acx, acx), real(4.0)) - bcx;
        let zx1 = nb::div(-acx, real(2.0)) + nb::sqrt(cdiskr);
        let zx2 = nb::div(-acx, real(2.0)) - nb::sqrt(cdiskr);
        let zxmax = if nb::abs(zx1) > nb::abs(zx2) {
            zx1
        } else {
            zx2
        };
        let zxmin = nb::div(bcx, zxmax);
        roots[0] = zxmin;
        roots[1] = zxmin.conj();
        roots[2] = zxmax;
        roots[3] = zxmax.conj();
    } else {
        let mut cdiskr = nb::sqrt(nb::mul(acx, acx) - nb::mul(real(4.0), bcx));
        let mut zx1 = nb::mul(real(-0.5), acx + cdiskr);
        let mut zx2 = nb::mul(real(-0.5), acx - cdiskr);
        let mut zxmax = if nb::abs(zx1) > nb::abs(zx2) {
            zx1
        } else {
            zx2
        };
        let mut zxmin = nb::div(bcx, zxmax);
        roots[0] = zxmax;
        roots[1] = zxmin;
        cdiskr = nb::sqrt(nb::mul(ccx, ccx) - nb::mul(real(4.0), dcx));
        zx1 = nb::mul(real(-0.5), ccx + cdiskr);
        zx2 = nb::mul(real(-0.5), ccx - cdiskr);
        zxmax = if nb::abs(zx1) > nb::abs(zx2) {
            zx1
        } else {
            zx2
        };
        zxmin = nb::div(dcx, zxmax);
        roots[2] = zxmax;
        roots[3] = zxmin;
    }

    if rfact != 1.0 {
        for root in roots.iter_mut() {
            *root = nb::mul(*root, real(rfact));
        }
    }

    Ok(roots)
}
