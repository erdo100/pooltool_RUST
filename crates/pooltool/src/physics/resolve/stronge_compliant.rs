//! Port of pooltool/physics/resolve/stronge_compliant.py
//!
//! Work package C06 (see `port/packages.md`).
//!
//! The compliant-collision math of Stronge (the model behind
//! `StrongeCompliant{Linear,Circular}{2D,3D}`): closed-form phase, force,
//! impulse and velocity formulas of the normal and tangential directions, the
//! regime tests (initial stick, gross slip), the two slip-time root finds
//! (`scipy.optimize.toms748`, [`crate::compat::scipy`]) and
//! [`resolve_collinear_compliant_frictional_inelastic_collision`], which the
//! cushion model of C15 calls.
//!
//! # Mapping of the Python semantics
//!
//! * Every Python `float` division by a variable that can be zero returns
//!   `Err(Error::ZeroDivision)` (CONTRACT.md 5.1; numba scalars raise too).
//!   All arguments are Python floats, never `np.float64`: the jitted
//!   functions return Python floats and the callers hand over `float`
//!   attributes. A function whose only failures are such a division or an
//!   `assert` returns `Result<f64>`; the others return `f64`.
//! * `assert` becomes `Err(Error::Assertion)`. Every condition is written as
//!   `check(a <= b, ...)`, never as a negated opposite comparison, so that NaN
//!   fails the assert like it does in Python.
//! * Powers: in the jitted functions `x**2` is `x * x`; in the plain Python
//!   functions it is `x.powf(2.0)` (CONTRACT.md 5.1).
//! * `math.sin`/`math.cos` of an infinite value raise `ValueError` in plain
//!   Python and return NaN under numba. The plain-Python functions
//!   (`slip_time_for_*`, `resolve_collinear_...`) go through `py_sin` and
//!   `py_cos`; the jitted ones call the `f64` methods.
//! * Python default arguments (`u_t_stick_0=0.0`, `time_stick=0.0`,
//!   `t_stick=0`, ...) are `Option<f64>`; `None` is the Python default.
//! * Python function names with capitals are snake-cased
//!   (`nd_S` -> [`nd_s`], `C_restitution` -> [`c_restitution`]).
//! * The messages of the `AssertionError`s repeat the Python text, with floats
//!   written by Rust's `{:?}` (Python's `repr` for ordinary values) until
//!   `compat::python` of C01 provides the exact `repr`. Tests compare the
//!   exception class only (CONTRACT.md 5.1).

use std::f64::consts::PI;

use crate::compat::numpy::isclose_default;
use crate::compat::scipy::{Toms748Options, toms748_with};
use crate::error::{Error, Result};

// ---------------------------------------------------------------------------
// helpers (no Python counterpart)
// ---------------------------------------------------------------------------

/// A Python/numba float division: `ZeroDivisionError` when the divisor is zero
/// (`+0.0` and `-0.0`); NaN and infinity divide normally.
fn div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        Err(Error::ZeroDivision("float division by zero".into()))
    } else {
        Ok(a / b)
    }
}

/// `math.sin` of plain Python: `ValueError` for an infinite argument.
fn py_sin(x: f64) -> Result<f64> {
    if x.is_infinite() {
        Err(Error::Value("math domain error".into()))
    } else {
        Ok(x.sin())
    }
}

/// `math.cos` of plain Python: `ValueError` for an infinite argument.
fn py_cos(x: f64) -> Result<f64> {
    if x.is_infinite() {
        Err(Error::Value("math domain error".into()))
    } else {
        Ok(x.cos())
    }
}

/// Message of the `OverflowError` of `float ** 2` in plain Python. The crate's
/// `Error` has no `OverflowError` variant (CONTRACT.md 2.4 lists the classes
/// of `error.rs`), so it is a `ValueError` carrying this text; the test of
/// the fixture maps it back.
pub const OVERFLOW_MESSAGE: &str = "OverflowError: (34, 'Numerical result out of range')";

/// `assert cond, message`, with the message built only when the assert fails.
fn check(cond: bool, message: impl FnOnce() -> String) -> Result<()> {
    if cond {
        Ok(())
    } else {
        Err(Error::Assertion(message()))
    }
}

// ---------------------------------------------------------------------------
// Poisson ratio, stiffness ratio
// ---------------------------------------------------------------------------

/// `normal_tangent_stiffness_ratio(poisson_ratio)`: `eta_squared` from the
/// Poisson ratio of the cushion (jitted).
pub fn normal_tangent_stiffness_ratio(poisson_ratio: f64) -> Result<f64> {
    div(2.0 - poisson_ratio, 2.0 * (1.0 - poisson_ratio))
}

/// `poisson_ratio_from_omega_ratio(omega_ratio, beta_t=3.5, beta_n=1.0)`
/// (plain Python).
pub fn poisson_ratio_from_omega_ratio(omega_ratio: f64, beta_t: f64, beta_n: f64) -> Result<f64> {
    let beta_t_by_beta_n = div(beta_t, beta_n)?;
    // `omega_ratio**2` of plain Python raises `OverflowError` when a finite
    // base overflows; `Error` has no such variant (see the module notes).
    let omega_ratio_squared = omega_ratio.powf(2.0);
    if omega_ratio_squared.is_infinite() && omega_ratio.is_finite() {
        return Err(Error::Value(OVERFLOW_MESSAGE.into()));
    }
    let eta_squared = div(beta_t_by_beta_n, omega_ratio_squared)?;
    div(2.0 * eta_squared - 2.0, 2.0 * eta_squared - 1.0)
}

/// `omega_ratio_from_poisson_ratio(poisson_ratio, beta_t=3.5, beta_n=1.0)`
/// (plain Python; `np.sqrt` of a negative value is NaN).
pub fn omega_ratio_from_poisson_ratio(poisson_ratio: f64, beta_t: f64, beta_n: f64) -> Result<f64> {
    let eta_squared = normal_tangent_stiffness_ratio(poisson_ratio)?;
    Ok(div(div(beta_t, beta_n)?, eta_squared)?.sqrt())
}

// ---------------------------------------------------------------------------
// phase angle and the non-dimensional sine/cosine
// ---------------------------------------------------------------------------

/// `t_c_shift(e_n)`: `(pi/2) * (1 - 1/e_n)`.
pub fn t_c_shift(e_n: f64) -> Result<f64> {
    Ok((PI / 2.0) * (1.0 - div(1.0, e_n)?))
}

/// `phase_angle_compression(time, omega_n)`.
pub fn phase_angle_compression(time: f64, omega_n: f64) -> f64 {
    omega_n * time
}

/// `phase_angle_restitution(time, omega_n, e_n)`.
pub fn phase_angle_restitution(time: f64, omega_n: f64, e_n: f64) -> Result<f64> {
    Ok(div(omega_n * time, e_n)? + (PI / 2.0) * (1.0 - div(1.0, e_n)?))
}

/// `nd_S_compression(tau)`.
pub fn nd_s_compression(tau: f64) -> f64 {
    ((PI / 2.0) * tau).sin()
}

/// `nd_S_restitution(tau, e_n)`.
pub fn nd_s_restitution(tau: f64, e_n: f64) -> Result<f64> {
    Ok(((PI / 2.0) * (1.0 + div(tau - 1.0, e_n)?)).sin())
}

/// `nd_S(tau, e_n)`.
pub fn nd_s(tau: f64, e_n: f64) -> Result<f64> {
    if tau <= 1.0 {
        Ok(nd_s_compression(tau))
    } else {
        nd_s_restitution(tau, e_n)
    }
}

/// `nd_C_compression(tau)`.
pub fn nd_c_compression(tau: f64) -> f64 {
    ((PI / 2.0) * tau).cos()
}

/// `nd_C_restitution(tau, e_n)`.
pub fn nd_c_restitution(tau: f64, e_n: f64) -> Result<f64> {
    Ok(((PI / 2.0) * (1.0 + div(tau - 1.0, e_n)?)).cos())
}

/// `nd_C(tau, e_n)`.
pub fn nd_c(tau: f64, e_n: f64) -> Result<f64> {
    if tau <= 1.0 {
        Ok(nd_c_compression(tau))
    } else {
        nd_c_restitution(tau, e_n)
    }
}

/// `C_compression(time, omega_n)`.
pub fn c_compression(time: f64, omega_n: f64) -> f64 {
    (omega_n * time).cos()
}

/// `C_restitution(time, omega_n, e_n)`.
pub fn c_restitution(time: f64, omega_n: f64, e_n: f64) -> Result<f64> {
    Ok(phase_angle_restitution(time, omega_n, e_n)?.cos())
}

/// `C(time, t_c, omega_n, e_n)`.
pub fn c(time: f64, t_c: f64, omega_n: f64, e_n: f64) -> Result<f64> {
    if time <= t_c {
        Ok(c_compression(time, omega_n))
    } else {
        c_restitution(time, omega_n, e_n)
    }
}

// ---------------------------------------------------------------------------
// normal direction
// ---------------------------------------------------------------------------

/// `v_n_compression(time, v_n_0, omega_n)`.
pub fn v_n_compression(time: f64, v_n_0: f64, omega_n: f64) -> f64 {
    v_n_0 * (omega_n * time).cos()
}

/// `v_n_restitution(time, v_n_0, omega_n, e_n)`.
pub fn v_n_restitution(time: f64, v_n_0: f64, omega_n: f64, e_n: f64) -> Result<f64> {
    Ok(e_n * v_n_0 * phase_angle_restitution(time, omega_n, e_n)?.cos())
}

/// `v_n(time, compression_duration, v_n_0, omega_n, e_n)`.
pub fn v_n(
    time: f64,
    compression_duration: f64,
    v_n_0: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= compression_duration {
        Ok(v_n_compression(time, v_n_0, omega_n))
    } else {
        v_n_restitution(time, v_n_0, omega_n, e_n)
    }
}

/// `f_per_m_n_compression(time, v_n_0, beta_n, omega_n)`: four asserts first.
pub fn f_per_m_n_compression(time: f64, v_n_0: f64, beta_n: f64, omega_n: f64) -> Result<f64> {
    check(time >= 0.0, String::new)?;
    check(v_n_0 < 0.0, String::new)?;
    check(beta_n > 0.0, String::new)?;
    check(omega_n > 0.0, String::new)?;
    Ok(-omega_n * v_n_0 / beta_n * (omega_n * time).sin())
}

/// `f_per_m_n_restitution(time, v_n_0, beta_n, omega_n, e_n)`: five asserts
/// first.
pub fn f_per_m_n_restitution(
    time: f64,
    v_n_0: f64,
    beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    check(time >= 0.0, String::new)?;
    check(v_n_0 < 0.0, String::new)?;
    check(beta_n > 0.0, String::new)?;
    check(omega_n > 0.0, String::new)?;
    check(e_n > 0.0, String::new)?;
    Ok(-omega_n * v_n_0 / beta_n * phase_angle_restitution(time, omega_n, e_n)?.sin())
}

/// `f_per_m_n(time, compression_duration, v_n_0, beta_n, omega_n, e_n)`.
pub fn f_per_m_n(
    time: f64,
    compression_duration: f64,
    v_n_0: f64,
    beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= compression_duration {
        f_per_m_n_compression(time, v_n_0, beta_n, omega_n)
    } else {
        f_per_m_n_restitution(time, v_n_0, beta_n, omega_n, e_n)
    }
}

/// `p_per_m_n_compression(time, v_n_0, beta_n, omega_n)`.
pub fn p_per_m_n_compression(time: f64, v_n_0: f64, beta_n: f64, omega_n: f64) -> Result<f64> {
    Ok(div(-v_n_0, beta_n)? * (1.0 - (omega_n * time).cos()))
}

/// `p_per_m_n_restitution(time, v_n_0, beta_n, omega_n, e_n)`.
pub fn p_per_m_n_restitution(
    time: f64,
    v_n_0: f64,
    beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    Ok(div(-v_n_0, beta_n)? * (1.0 - e_n * phase_angle_restitution(time, omega_n, e_n)?.cos()))
}

/// `p_per_m_n(time, t_c, v_n_0, beta_n, omega_n, e_n)`.
pub fn p_per_m_n(
    time: f64,
    t_c: f64,
    v_n_0: f64,
    beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= t_c {
        p_per_m_n_compression(time, v_n_0, beta_n, omega_n)
    } else {
        p_per_m_n_restitution(time, v_n_0, beta_n, omega_n, e_n)
    }
}

// ---------------------------------------------------------------------------
// tangential direction, initial slip
// ---------------------------------------------------------------------------

/// `u_t_initial_slip_compression(time, v_n_0, mu, eta_squared, omega_n)`.
pub fn u_t_initial_slip_compression(
    time: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
) -> Result<f64> {
    Ok(div(-mu * v_n_0 * eta_squared, omega_n)? * (omega_n * time).sin())
}

/// `u_t_initial_slip_restitution(time, v_n_0, mu, eta_squared, omega_n, e_n)`.
pub fn u_t_initial_slip_restitution(
    time: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    Ok(div(-mu * v_n_0 * eta_squared, omega_n)?
        * phase_angle_restitution(time, omega_n, e_n)?.sin())
}

/// `u_t_initial_slip(time, t_c, v_n_0, mu, eta_squared, omega_n, e_n)`.
pub fn u_t_initial_slip(
    time: f64,
    t_c: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= t_c {
        u_t_initial_slip_compression(time, v_n_0, mu, eta_squared, omega_n)
    } else {
        u_t_initial_slip_restitution(time, v_n_0, mu, eta_squared, omega_n, e_n)
    }
}

/// `u_t_dot_initial_slip_compression(time, v_n_0, mu, eta_squared, omega_n)`.
pub fn u_t_dot_initial_slip_compression(
    time: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
) -> f64 {
    -mu * v_n_0 * eta_squared * (omega_n * time).cos()
}

/// `u_t_dot_initial_slip_restitution(time, v_n_0, mu, eta_squared, omega_n, e_n)`.
pub fn u_t_dot_initial_slip_restitution(
    time: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    Ok(div(-mu * v_n_0 * eta_squared, e_n)? * phase_angle_restitution(time, omega_n, e_n)?.cos())
}

/// `u_t_dot_initial_slip(time, t_c, v_n_0, mu, eta_squared, omega_n, e_n)`.
pub fn u_t_dot_initial_slip(
    time: f64,
    t_c: f64,
    v_n_0: f64,
    mu: f64,
    eta_squared: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= t_c {
        Ok(u_t_dot_initial_slip_compression(
            time,
            v_n_0,
            mu,
            eta_squared,
            omega_n,
        ))
    } else {
        u_t_dot_initial_slip_restitution(time, v_n_0, mu, eta_squared, omega_n, e_n)
    }
}

/// `v_t_initial_slip_compression(time, v_t_0, v_n_0, mu, beta_t_by_beta_n, omega_n)`.
pub fn v_t_initial_slip_compression(
    time: f64,
    v_t_0: f64,
    v_n_0: f64,
    mu: f64,
    beta_t_by_beta_n: f64,
    omega_n: f64,
) -> f64 {
    v_t_0 - mu * beta_t_by_beta_n * v_n_0 * (1.0 - (omega_n * time).cos())
}

/// `v_t_initial_slip_restitution(time, v_t_0, v_n_0, mu, beta_t_by_beta_n, omega_n, e_n)`.
pub fn v_t_initial_slip_restitution(
    time: f64,
    v_t_0: f64,
    v_n_0: f64,
    mu: f64,
    beta_t_by_beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    Ok(v_t_0
        - mu * beta_t_by_beta_n
            * v_n_0
            * (1.0 - e_n * phase_angle_restitution(time, omega_n, e_n)?.cos()))
}

/// `v_t_initial_slip(time, t_c, v_t_0, v_n_0, mu, beta_t_by_beta_n, omega_n, e_n)`.
pub fn v_t_initial_slip(
    time: f64,
    t_c: f64,
    v_t_0: f64,
    v_n_0: f64,
    mu: f64,
    beta_t_by_beta_n: f64,
    omega_n: f64,
    e_n: f64,
) -> Result<f64> {
    if time <= t_c {
        Ok(v_t_initial_slip_compression(
            time,
            v_t_0,
            v_n_0,
            mu,
            beta_t_by_beta_n,
            omega_n,
        ))
    } else {
        v_t_initial_slip_restitution(time, v_t_0, v_n_0, mu, beta_t_by_beta_n, omega_n, e_n)
    }
}

// ---------------------------------------------------------------------------
// tangential direction, stick
// ---------------------------------------------------------------------------

/// `u_t_stick(time, omega_t, v_t_stick_0, u_t_stick_0=0.0, time_stick=0.0)`.
pub fn u_t_stick(
    time: f64,
    omega_t: f64,
    v_t_stick_0: f64,
    u_t_stick_0: Option<f64>,
    time_stick: Option<f64>,
) -> Result<f64> {
    let u_t_stick_0 = u_t_stick_0.unwrap_or(0.0);
    let time_stick = time_stick.unwrap_or(0.0);
    Ok(u_t_stick_0 * (omega_t * (time - time_stick)).cos()
        - div(v_t_stick_0, omega_t)? * (omega_t * (time - time_stick)).sin())
}

/// `v_t_stick(time, omega_t, v_t_stick_0, u_t_stick_0=0.0, time_stick=0.0)`.
pub fn v_t_stick(
    time: f64,
    omega_t: f64,
    v_t_stick_0: f64,
    u_t_stick_0: Option<f64>,
    time_stick: Option<f64>,
) -> f64 {
    let u_t_stick_0 = u_t_stick_0.unwrap_or(0.0);
    let time_stick = time_stick.unwrap_or(0.0);
    omega_t * u_t_stick_0 * (omega_t * (time - time_stick)).sin()
        + v_t_stick_0 * (omega_t * (time - time_stick)).cos()
}

/// `f_per_m_t_stick(time, beta_t, omega_t, v_t_stick, u_t_stick, time_stick)`.
pub fn f_per_m_t_stick(
    time: f64,
    beta_t: f64,
    omega_t: f64,
    v_t_stick: f64,
    u_t_stick: f64,
    time_stick: f64,
) -> Result<f64> {
    div(
        (omega_t * omega_t) * u_t_stick * (omega_t * (time - time_stick)).cos()
            - omega_t * v_t_stick * (omega_t * (time - time_stick)).sin(),
        beta_t,
    )
}

/// `f_per_m_t_slip(time, compression_duration, v_n_0, beta_n, omega_n, mu, e_n, s)`.
pub fn f_per_m_t_slip(
    time: f64,
    compression_duration: f64,
    v_n_0: f64,
    beta_n: f64,
    omega_n: f64,
    mu: f64,
    e_n: f64,
    s: f64,
) -> Result<f64> {
    Ok(-mu * s * f_per_m_n(time, compression_duration, v_n_0, beta_n, omega_n, e_n)?)
}

/// `f_per_m_t_intermediate_angle_of_incidence(...)`: slip up to `time_stick`
/// (`s = -1`), slip again from `time_slip` (`s = 1`), stick in between.
pub fn f_per_m_t_intermediate_angle_of_incidence(
    time: f64,
    compression_duration: f64,
    v_n_0: f64,
    beta_t: f64,
    beta_n: f64,
    omega_t: f64,
    omega_n: f64,
    mu: f64,
    e_n: f64,
    v_t_stick: f64,
    u_t_stick: f64,
    time_stick: f64,
    time_slip: f64,
) -> Result<f64> {
    let s: i32 = if time <= time_stick {
        -1
    } else if time >= time_slip {
        1
    } else {
        0
    };
    if s != 0 {
        f_per_m_t_slip(
            time,
            compression_duration,
            v_n_0,
            beta_n,
            omega_n,
            mu,
            e_n,
            f64::from(s),
        )
    } else {
        f_per_m_t_stick(time, beta_t, omega_t, v_t_stick, u_t_stick, time_stick)
    }
}

// ---------------------------------------------------------------------------
// regimes and times
// ---------------------------------------------------------------------------

/// `is_initial_stick(v_t_0_by_v_n_0, mu, eta_squared)`.
pub fn is_initial_stick(v_t_0_by_v_n_0: f64, mu: f64, eta_squared: f64) -> bool {
    v_t_0_by_v_n_0 < mu * eta_squared
}

/// `is_gross_slip(v_t_0_by_v_n_0, mu, e_n, eta_squared, beta_t_by_beta_n)`.
pub fn is_gross_slip(
    v_t_0_by_v_n_0: f64,
    mu: f64,
    e_n: f64,
    eta_squared: f64,
    beta_t_by_beta_n: f64,
) -> Result<bool> {
    Ok(v_t_0_by_v_n_0 > mu * ((1.0 + e_n) * beta_t_by_beta_n - div(eta_squared, e_n)?))
}

/// `slip_time_for_initial_stick(...)` (plain Python; the root find is
/// `scipy.optimize.toms748(f, t_c, t_f)`).
///
/// Quirk (Q-Y, inventory physics 4.6): `f` is built on `abs(...)`, so it can
/// have the same sign at both ends of `[t_c, t_f]`; the solver then raises
/// `ValueError`, which nothing catches.
pub fn slip_time_for_initial_stick(
    v_t_0_by_v_n_0: f64,
    omega_t: f64,
    omega_n: f64,
    mu: f64,
    e_n: f64,
    eta_squared: f64,
    t_c: f64,
    t_f: f64,
) -> Result<f64> {
    let f = |t: f64| -> Result<f64> {
        let first = (-v_t_0_by_v_n_0 * py_sin(omega_t * t)?).abs();
        let second = div(mu * eta_squared * omega_t, omega_n)?
            * py_sin(phase_angle_restitution(t, omega_n, e_n)?)?;
        Ok(first - second)
    };

    if isclose_default(v_t_0_by_v_n_0, 0.0) {
        return Ok(t_f);
    }
    if isclose_default(v_t_0_by_v_n_0, mu * eta_squared) {
        return Ok(t_c);
    }

    let t_slip = toms748_with(f, t_c, t_f, &Toms748Options::default())?.root;
    check(t_c <= t_slip && t_slip <= t_f, || {
        format!("t_c={t_c:?} <= t_slip={t_slip:?} <= t_f={t_f:?}")
    })?;
    Ok(t_slip)
}

/// `slip_time_for_stick(...)` (plain Python; the root find is
/// `scipy.optimize.toms748(f, t_c, t_f)`). `t_stick`, `u_t_stick` and
/// `v_t_stick` default to 0.
///
/// Quirk: the bracket is `[t_c, t_f]` but the final assert only checks
/// `t_stick <= t_slip <= t_f`.
pub fn slip_time_for_stick(
    v_t_0: f64,
    v_n_0: f64,
    beta_t_by_beta_n: f64,
    omega_t: f64,
    omega_n: f64,
    mu: f64,
    e_n: f64,
    eta_squared: f64,
    t_c: f64,
    t_f: f64,
    t_stick: Option<f64>,
    u_t_stick: Option<f64>,
    v_t_stick: Option<f64>,
) -> Result<f64> {
    let t_stick = t_stick.unwrap_or(0.0);
    let u_t_stick = u_t_stick.unwrap_or(0.0);
    let v_t_stick = v_t_stick.unwrap_or(0.0);
    let v_t_0_by_v_n_0 = div(v_t_0, v_n_0)?;

    let f = |t: f64| -> Result<f64> {
        let first = (div(omega_n, mu * v_n_0)?
            * (u_t_stick * py_cos(omega_t * (t - t_stick))?
                - div(v_t_stick, omega_t)? * py_sin(omega_t * (t - t_stick))?))
        .abs();
        Ok(first - eta_squared * py_sin(phase_angle_restitution(t, omega_n, e_n)?)?)
    };

    if isclose_default(v_t_0_by_v_n_0, mu * eta_squared) {
        return Ok(t_c);
    }
    if isclose_default(
        v_t_0_by_v_n_0,
        mu * ((1.0 + e_n) * beta_t_by_beta_n - div(eta_squared, e_n)?),
    ) {
        return Ok(t_f);
    }

    let t_slip = toms748_with(f, t_c, t_f, &Toms748Options::default())?.root;
    check(t_stick <= t_slip && t_slip <= t_f, || {
        format!("t_stick={t_stick:?} <= t_slip={t_slip:?} <= t_f={t_f:?}")
    })?;
    Ok(t_slip)
}

/// `nondimensional_stick_time_for_initial_slip(...)` (jitted). The first
/// assert is a chained comparison: its upper bound (which divides by `e_n`)
/// is only evaluated when the lower bound holds.
pub fn nondimensional_stick_time_for_initial_slip(
    v_t_0_by_v_n_0: f64,
    beta_t_by_beta_n: f64,
    mu: f64,
    e_n: f64,
    eta_squared: f64,
) -> Result<f64> {
    check(mu * eta_squared <= v_t_0_by_v_n_0, String::new)?;
    check(
        v_t_0_by_v_n_0 <= mu * ((1.0 + e_n) * beta_t_by_beta_n - div(eta_squared, e_n)?),
        String::new,
    )?;
    if v_t_0_by_v_n_0 <= mu * beta_t_by_beta_n {
        let x = div(
            div(v_t_0_by_v_n_0, mu)? - beta_t_by_beta_n,
            eta_squared - beta_t_by_beta_n,
        )?;
        check((-1.0..=1.0).contains(&x), || format!("x={x:?}"))?;
        let result = (2.0 / PI) * x.acos();
        check((0.0..=1.0).contains(&result), || {
            format!("result={result:?}")
        })?;
        Ok(result)
    } else {
        let x = div(
            div(v_t_0_by_v_n_0, mu)? - beta_t_by_beta_n,
            div(eta_squared, e_n)? - e_n * beta_t_by_beta_n,
        )?;
        check((-1.0..=1.0).contains(&x), || format!("x={x:?}"))?;
        let result = (2.0 / PI) * (x.acos() - t_c_shift(e_n)?) * e_n;
        check(1.0 <= result && result <= (1.0 + e_n), || {
            format!("result={result:?}, e_n={e_n:?}")
        })?;
        Ok(result)
    }
}

/// `stick_time_for_initial_slip(...)` (jitted).
pub fn stick_time_for_initial_slip(
    v_t_0_by_v_n_0: f64,
    beta_t_by_beta_n: f64,
    mu: f64,
    e_n: f64,
    eta_squared: f64,
    t_c: f64,
) -> Result<f64> {
    Ok(t_c
        * nondimensional_stick_time_for_initial_slip(
            v_t_0_by_v_n_0,
            beta_t_by_beta_n,
            mu,
            e_n,
            eta_squared,
        )?)
}

// ---------------------------------------------------------------------------
// frequencies and durations
// ---------------------------------------------------------------------------

/// `frequency_t(omega_n, beta_t_by_beta_n, eta_squared)`; `math.sqrt` of a
/// negative ratio is NaN under numba.
pub fn frequency_t(omega_n: f64, beta_t_by_beta_n: f64, eta_squared: f64) -> Result<f64> {
    Ok(omega_n * div(beta_t_by_beta_n, eta_squared)?.sqrt())
}

/// `frequency_n(beta_n, k_n, m)`.
pub fn frequency_n(beta_n: f64, k_n: f64, m: f64) -> Result<f64> {
    Ok(div(beta_n * k_n, m)?.sqrt())
}

/// `compression_duration(omega_n)`.
pub fn compression_duration(omega_n: f64) -> Result<f64> {
    div(PI, 2.0 * omega_n)
}

/// `collision_duration(t_c, e_n)`.
pub fn collision_duration(t_c: f64, e_n: f64) -> f64 {
    (1.0 + e_n) * t_c
}

// ---------------------------------------------------------------------------
// the collision
// ---------------------------------------------------------------------------

/// `resolve_collinear_compliant_frictional_inelastic_collision(...)` (plain
/// Python): the final tangential and normal velocities `(v_t_f, v_n_f)`.
///
/// Quirk: the closing `logger.debug(f"v_t_0/(mu * v_n_0)=...")` builds its
/// f-string even with debugging off, so a zero `mu * v_n_0` (friction
/// coefficient 0) raises `ZeroDivisionError` after the whole computation.
/// Ported as written.
pub fn resolve_collinear_compliant_frictional_inelastic_collision(
    v_t_0: f64,
    v_n_0: f64,
    m: f64,
    beta_t: f64,
    beta_n: f64,
    mu: f64,
    e_n: f64,
    k_n: f64,
    eta_squared: f64,
) -> Result<(f64, f64)> {
    check(v_t_0 <= 0.0, || format!("v_t_0: {v_t_0:?}"))?;
    check(v_n_0 < 0.0, || format!("v_n_0: {v_n_0:?}"))?;

    let beta_t_by_beta_n = div(beta_t, beta_n)?;
    let v_t_0_by_v_n_0 = div(v_t_0, v_n_0)?;
    let omega_n = frequency_n(beta_n, k_n, m)?;
    let omega_t = frequency_t(omega_n, beta_t_by_beta_n, eta_squared)?;
    let ratio = div(omega_t, omega_n)?;
    check(1.0 < ratio && ratio < 2.0, || {
        "set eta_squared accordingly".into()
    })?;
    let t_c = compression_duration(omega_n)?;
    let t_f = collision_duration(t_c, e_n);

    let v_t_f = if is_gross_slip(v_t_0_by_v_n_0, mu, e_n, eta_squared, beta_t_by_beta_n)? {
        // gross slip case
        v_t_0 - mu * v_n_0 * beta_t_by_beta_n * (1.0 + e_n)
    } else if is_initial_stick(v_t_0_by_v_n_0, mu, eta_squared) {
        // stick-slip case
        let t_slip = slip_time_for_initial_stick(
            v_t_0_by_v_n_0,
            omega_t,
            omega_n,
            mu,
            e_n,
            eta_squared,
            t_c,
            t_f,
        )?;
        let v_t_stick_to_slip = v_t_stick(t_slip, omega_t, v_t_0, None, None);
        v_t_stick_to_slip
            + mu * v_n_0
                * beta_t_by_beta_n
                * e_n
                * (1.0 + py_cos(div(omega_n * t_slip, e_n)? + t_c_shift(e_n)?)?)
    } else {
        // slip-stick-slip case
        let t_stick = stick_time_for_initial_slip(
            v_t_0_by_v_n_0,
            beta_t_by_beta_n,
            mu,
            e_n,
            eta_squared,
            t_c,
        )?;
        let u_t_slip_to_stick =
            u_t_initial_slip(t_stick, t_c, v_n_0, mu, eta_squared, omega_n, e_n)?;
        let v_t_slip_to_stick = v_t_initial_slip(
            t_stick,
            t_c,
            v_t_0,
            v_n_0,
            mu,
            beta_t_by_beta_n,
            omega_n,
            e_n,
        )?;
        let t_slip = slip_time_for_stick(
            v_t_0,
            v_n_0,
            beta_t_by_beta_n,
            omega_t,
            omega_n,
            mu,
            e_n,
            eta_squared,
            t_c,
            t_f,
            Some(t_stick),
            Some(u_t_slip_to_stick),
            Some(v_t_slip_to_stick),
        )?;
        let v_t_stick_to_slip = v_t_stick(
            t_slip,
            omega_t,
            v_t_slip_to_stick,
            Some(u_t_slip_to_stick),
            Some(t_stick),
        );
        v_t_stick_to_slip
            + beta_t_by_beta_n
                * mu
                * v_n_0
                * e_n
                * (1.0 + py_cos(phase_angle_restitution(t_slip, omega_n, e_n)?)?)
    };

    let v_n_f = v_n_restitution(t_f, v_n_0, omega_n, e_n)?;

    // `logger.debug(f"v_t_0/(mu * v_n_0)={v_t_0 / (mu * v_n_0)}, ...")`: the
    // f-string is evaluated although debug logging is off. Its two divisions
    // raise `ZeroDivisionError` when `mu * v_n_0 == 0`.
    div(v_t_0, mu * v_n_0)?;
    div(v_t_f, mu * v_n_0)?;

    Ok((v_t_f, v_n_f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
        r.expect_err("expected an error").python_name()
    }

    #[test]
    fn division_by_zero_raises_like_python() {
        assert_eq!(class(t_c_shift(0.0)), "ZeroDivisionError");
        assert_eq!(class(t_c_shift(-0.0)), "ZeroDivisionError");
        assert_eq!(
            class(phase_angle_restitution(1.0, 2.0, 0.0)),
            "ZeroDivisionError"
        );
        assert_eq!(
            class(normal_tangent_stiffness_ratio(1.0)),
            "ZeroDivisionError"
        );
        assert_eq!(class(frequency_n(1.0, 1e3, 0.0)), "ZeroDivisionError");
        assert_eq!(class(compression_duration(0.0)), "ZeroDivisionError");
        // NaN and inf do not raise
        assert!(t_c_shift(f64::INFINITY).is_ok());
        assert!(t_c_shift(f64::NAN).unwrap().is_nan());
    }

    #[test]
    fn plain_python_sin_cos_reject_infinity_numba_does_not() {
        assert_eq!(class(py_sin(f64::INFINITY)), "ValueError");
        assert_eq!(class(py_cos(f64::NEG_INFINITY)), "ValueError");
        assert!(py_sin(f64::NAN).unwrap().is_nan());
        // jitted: NaN, no exception
        assert!(nd_s_compression(f64::INFINITY).is_nan());
        assert!(c_compression(f64::INFINITY, 1.0).is_nan());
    }

    #[test]
    fn f_per_m_n_asserts_are_ordered_and_nan_fails() {
        assert_eq!(
            class(f_per_m_n_compression(-1.0, -1.0, 1.0, 1.0)),
            "AssertionError"
        );
        assert_eq!(
            class(f_per_m_n_compression(1.0, 0.0, 1.0, 1.0)),
            "AssertionError"
        );
        assert_eq!(
            class(f_per_m_n_compression(f64::NAN, -1.0, 1.0, 1.0)),
            "AssertionError"
        );
        assert_eq!(
            class(f_per_m_n_restitution(1.0, -1.0, 1.0, 1.0, 0.0)),
            "AssertionError"
        );
        assert!(f_per_m_n_compression(0.0, -1.0, 1.0, 1.0).is_ok());
    }

    #[test]
    fn nondimensional_assert_chain_short_circuits_before_the_division() {
        // lower bound fails first: AssertionError, although e_n = 0 would
        // divide by zero in the upper bound
        assert_eq!(
            class(nondimensional_stick_time_for_initial_slip(
                0.0, 3.5, 0.5, 0.0, 1.5
            )),
            "AssertionError"
        );
        // lower bound holds, upper bound divides by e_n = 0
        assert_eq!(
            class(nondimensional_stick_time_for_initial_slip(
                1.0, 3.5, 0.5, 0.0, 1.5
            )),
            "ZeroDivisionError"
        );
    }

    #[test]
    fn isclose_shortcuts_of_the_slip_times() {
        // v_t_0/v_n_0 within atol 1e-8 of 0, and within rtol 1e-5 of mu*eta^2
        let t = slip_time_for_initial_stick(5e-9, 100.0, 80.0, 0.3, 0.5, 1.4, 0.02, 0.03).unwrap();
        assert_eq!(t, 0.03);
        let r = 0.3 * 1.4 * (1.0 + 5e-6);
        let t = slip_time_for_initial_stick(r, 100.0, 80.0, 0.3, 0.5, 1.4, 0.02, 0.03).unwrap();
        assert_eq!(t, 0.02);
        // slip_time_for_stick: v_t_0/v_n_0 = mu*eta^2 -> t_c
        let t = slip_time_for_stick(
            -0.42, -1.0, 3.5, 100.0, 80.0, 0.3, 0.5, 1.4, 0.02, 0.03, None, None, None,
        )
        .unwrap();
        assert_eq!(t, 0.02);
        // ... and the upper regime boundary -> t_f
        let upper = 0.3 * ((1.0 + 0.5) * 3.5 - 1.4 / 0.5);
        let t = slip_time_for_stick(
            -upper, -1.0, 3.5, 100.0, 80.0, 0.3, 0.5, 1.4, 0.02, 0.03, None, None, None,
        )
        .unwrap();
        assert_eq!(t, 0.03);
    }

    #[test]
    fn slip_time_for_initial_stick_same_sign_at_both_ends_is_a_value_error() {
        // f(t_c) and f(t_f) have the same sign: toms748 raises ValueError
        let r = slip_time_for_initial_stick(0.2, 100.0, 80.0, 0.3, 0.5, 1.4, 0.02, 0.02001);
        assert_eq!(class(r), "ValueError");
    }

    #[test]
    fn resolve_with_zero_friction_raises_in_the_debug_message() {
        // mu = 0 and a tangential velocity: gross slip regime, the result is
        // computed, then `logger.debug(f"...{v_t_0 / (mu * v_n_0)}")` raises
        let r = resolve_collinear_compliant_frictional_inelastic_collision(
            -0.3, -0.9, 0.170097, 3.5, 1.0, 0.0, 0.8, 1e3, 1.5,
        );
        assert_eq!(class(r), "ZeroDivisionError");
    }

    #[test]
    fn resolve_asserts() {
        let r = |v_t_0, v_n_0, eta_squared| {
            resolve_collinear_compliant_frictional_inelastic_collision(
                v_t_0,
                v_n_0,
                0.170097,
                3.5,
                1.0,
                0.3,
                0.8,
                1e3,
                eta_squared,
            )
        };
        assert_eq!(class(r(0.1, -1.0, 1.5)), "AssertionError");
        assert_eq!(class(r(-0.1, 0.0, 1.5)), "AssertionError");
        // omega_t/omega_n = sqrt(3.5 / 0.5) = 2.6 > 2
        assert_eq!(class(r(-0.1, -1.0, 0.5)), "AssertionError");
        // omega_t/omega_n = sqrt(3.5 / 3.5) = 1: not strictly above 1
        assert_eq!(class(r(-0.1, -1.0, 3.5)), "AssertionError");
        assert!(r(-0.1, -1.0, 1.5).is_ok());
    }

    #[test]
    fn omega_and_poisson_ratio_round_trip() {
        let nu = poisson_ratio_from_omega_ratio(1.7, 3.5, 1.0).unwrap();
        let omega = omega_ratio_from_poisson_ratio(nu, 3.5, 1.0).unwrap();
        assert!((omega - 1.7).abs() < 1e-12);
        assert_eq!(
            class(poisson_ratio_from_omega_ratio(0.0, 3.5, 1.0)),
            "ZeroDivisionError"
        );
        // np.sqrt of a negative value is NaN, not an error
        assert!(
            omega_ratio_from_poisson_ratio(1.5, 3.5, 1.0)
                .unwrap()
                .is_nan()
        );
    }

    #[test]
    fn omega_ratio_squared_overflow_is_python_overflow_error() {
        // `omega_ratio**2` of plain Python raises OverflowError for a finite
        // base; an infinite base gives inf without an error
        let e = poisson_ratio_from_omega_ratio(1e200, 3.5, 1.0).unwrap_err();
        assert_eq!(e.message(), OVERFLOW_MESSAGE);
        assert_eq!(
            poisson_ratio_from_omega_ratio(f64::INFINITY, 3.5, 1.0).unwrap(),
            2.0
        );
    }

    #[test]
    fn intermediate_angle_picks_the_branch_by_time() {
        let args = |time: f64| {
            f_per_m_t_intermediate_angle_of_incidence(
                time, 0.02, -1.0, 3.5, 1.0, 100.0, 80.0, 0.3, 0.5, -1.0, 0.001, 0.01, 0.015,
            )
        };
        let slip_before = f_per_m_t_slip(0.005, 0.02, -1.0, 1.0, 80.0, 0.3, 0.5, -1.0).unwrap();
        assert_eq!(args(0.005).unwrap(), slip_before);
        // time == time_stick is still the s = -1 branch
        let at_stick = f_per_m_t_slip(0.01, 0.02, -1.0, 1.0, 80.0, 0.3, 0.5, -1.0).unwrap();
        assert_eq!(args(0.01).unwrap(), at_stick);
        let stick = f_per_m_t_stick(0.012, 3.5, 100.0, -1.0, 0.001, 0.01).unwrap();
        assert_eq!(args(0.012).unwrap(), stick);
        let slip_after = f_per_m_t_slip(0.015, 0.02, -1.0, 1.0, 80.0, 0.3, 0.5, 1.0).unwrap();
        assert_eq!(args(0.015).unwrap(), slip_after);
    }
}
