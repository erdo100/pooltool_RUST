//! Port of pooltool/physics/resolve/stick_ball/squirt.py
//!
//! Work package C17 (see `port/packages.md`).

use crate::error::{Error, Result};

/// Calculate the squirt angle
///
/// Derivation here: <https://billiards.colostate.edu/technical_proofs/new/TP_A-31.pdf>
///
/// Notational discrepancy: in pooltool, `a` (normalized by `R`) controls sidespin
/// (negative is right-spin, positive is left spin), whereas `b` controls top spin
/// (positive) and back spin (negative). In the derivation above, `b` (unnormalized) is
/// used to describe the amount of sidespin applied. In this function, the pooltool
/// notation is used.
///
/// Args:
/// - `m_b`, `m_e`, `a`: See <https://billiards.colostate.edu/technical_proofs/new/TP_A-31.pdf>.
/// - `throttle`: Scale the calculated squirt by this factor. Set to 0.0 to turn off squirt.
///
/// Returns the amount of squirt deflection in radians. Negative deflection is to the
/// right and positive deflection is to the left.
///
/// All four arguments are Python floats upstream, so `m_b / m_e` raises
/// `ZeroDivisionError` for `m_e == 0` and `a**2` raises `OverflowError` for a
/// huge `a`. The rest is numpy-scalar arithmetic: a negative `1 - a**2` gives NaN.
pub fn get_squirt_angle(m_b: f64, m_e: f64, a: f64, throttle: f64) -> Result<f64> {
    if m_e == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".into()));
    }
    let m_r = m_b / m_e;

    let a2 = a.powf(2.0);
    if a2.is_infinite() && a.is_finite() {
        return Err(Error::Overflow(
            "(34, 'Numerical result out of range')".into(),
        ));
    }
    let A = 1.0 - a2;

    let numerator = 5.0 / 2.0 * a * A.sqrt();
    let denominator = 1.0 + m_r + 5.0 / 2.0 * A;

    Ok(-throttle * numerator.atan2(denominator))
}
