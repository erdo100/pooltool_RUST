//! No Python original: the tolerance table of CONTRACT.md section 5.6 in code.
//!
//! The reference platform is Windows on x86-64: the oracle fixtures are
//! produced there, and Rust calls the same C runtime (UCRT) for `sin`, `cos`,
//! `atan2`, ... as numpy and numba do. On it every class except [`Tol::Close`]
//! and the GUI classes demands bit equality. On Linux and macOS the platform
//! math library may round transcendental functions differently by one ulp, so
//! each class has a documented fallback.

/// True on the platform the fixtures come from.
pub const REFERENCE_PLATFORM: bool = cfg!(all(windows, target_arch = "x86_64"));

/// A tolerance class (CONTRACT.md 5.6). Tests name a class; numbers live here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tol {
    /// Bit equality on every platform (no libm call on the path).
    Exact,
    /// One kernel call (a jitted function, one resolver, one detector time).
    /// Reference: bitwise. Elsewhere: 4 ulp or 1e-14 absolute.
    Unit,
    /// Iterative numerics (quartic roots, TOMS748, Mathavan, torus iteration).
    /// Reference: bitwise. Elsewhere: 1e-9 relative to max(1, |expected|).
    Iter,
    /// Stepwise parity of a simulation (one event from an oracle state).
    /// Reference: bitwise. Elsewhere: 1e-9 relative to max(1, |expected|).
    Step,
    /// Full shots (all events from the initial state).
    /// Reference: bitwise. Elsewhere: 1e-6 relative to max(1, |expected|).
    Shot,
    /// Values computed in f32 by the GUI (Panda node transforms):
    /// 1e-5 relative to max(1, |expected|) on every platform.
    GuiF32,
    /// Documented exceptions only (CONTRACT.md 5.6 lists every use):
    /// `|a - b| <= atol + rtol * |b|` on every platform.
    Close { rtol: f64, atol: f64 },
}

fn ulps_apart(a: f64, b: f64) -> u64 {
    if a.is_sign_negative() != b.is_sign_negative() {
        // Different signs: distance through zero.
        return a.abs().to_bits().saturating_add(b.abs().to_bits());
    }
    let (x, y) = (a.abs().to_bits(), b.abs().to_bits());
    x.abs_diff(y)
}

fn bit_equal(a: f64, b: f64) -> bool {
    // NaN equals NaN (numpy `array_equal(equal_nan=True)`), +0 equals -0.
    (a.is_nan() && b.is_nan()) || a == b
}

impl Tol {
    /// The rule that applies on this platform, for the error message.
    pub fn describe(self) -> String {
        match self {
            Tol::Exact => "bitwise".into(),
            Tol::Unit if REFERENCE_PLATFORM => "bitwise (reference platform)".into(),
            Tol::Unit => "4 ulp or 1e-14 abs".into(),
            Tol::Iter | Tol::Step if REFERENCE_PLATFORM => "bitwise (reference platform)".into(),
            Tol::Iter | Tol::Step => "1e-9 rel".into(),
            Tol::Shot if REFERENCE_PLATFORM => "bitwise (reference platform)".into(),
            Tol::Shot => "1e-6 rel".into(),
            Tol::GuiF32 => "1e-5 rel".into(),
            Tol::Close { rtol, atol } => format!("rtol {rtol:e}, atol {atol:e}"),
        }
    }

    /// Whether `actual` matches `expected` under this class.
    pub fn accepts(self, actual: f64, expected: f64) -> bool {
        if bit_equal(actual, expected) {
            return true;
        }
        if actual.is_nan() || expected.is_nan() || actual.is_infinite() || expected.is_infinite() {
            return false;
        }
        let diff = (actual - expected).abs();
        let rel = |r: f64| diff <= r * expected.abs().max(1.0);
        match self {
            Tol::Exact => false,
            Tol::Unit => {
                !REFERENCE_PLATFORM && (ulps_apart(actual, expected) <= 4 || diff <= 1e-14)
            }
            Tol::Iter | Tol::Step => !REFERENCE_PLATFORM && rel(1e-9),
            Tol::Shot => !REFERENCE_PLATFORM && rel(1e-6),
            Tol::GuiF32 => rel(1e-5),
            Tol::Close { rtol, atol } => diff <= atol + rtol * expected.abs(),
        }
    }
}

/// Assert one value; `what` names it in the failure message.
#[track_caller]
pub fn assert_f64(actual: f64, expected: f64, tol: Tol, what: &str) {
    if !tol.accepts(actual, expected) {
        panic!(
            "{what}: got {actual:e} ({:#018x}), expected {expected:e} ({:#018x}), diff {:e}, tolerance {}",
            actual.to_bits(),
            expected.to_bits(),
            (actual - expected).abs(),
            tol.describe()
        );
    }
}

/// Check a slice element by element; returns the first mismatch as a message.
pub fn check_slice(actual: &[f64], expected: &[f64], tol: Tol, what: &str) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "{what}: length {} vs expected {}",
            actual.len(),
            expected.len()
        ));
    }
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        if !tol.accepts(*a, *e) {
            return Err(format!(
                "{what}[{i}]: got {a:e}, expected {e:e}, diff {:e}, tolerance {}",
                (a - e).abs(),
                tol.describe()
            ));
        }
    }
    Ok(())
}

/// Assert a slice element by element.
#[track_caller]
pub fn assert_slice(actual: &[f64], expected: &[f64], tol: Tol, what: &str) {
    if let Err(msg) = check_slice(actual, expected, tol, what) {
        panic!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_nan() {
        assert!(Tol::Exact.accepts(1.5, 1.5));
        assert!(Tol::Exact.accepts(f64::NAN, f64::NAN));
        assert!(Tol::Exact.accepts(0.0, -0.0));
        assert!(!Tol::Exact.accepts(1.0, 1.0 + f64::EPSILON));
        assert!(!Tol::Unit.accepts(f64::INFINITY, f64::NEG_INFINITY));
    }

    #[test]
    fn close_and_gui() {
        assert!(
            Tol::Close {
                rtol: 1e-5,
                atol: 1e-8
            }
            .accepts(1.000001, 1.0)
        );
        assert!(Tol::GuiF32.accepts(1.000001, 1.0));
        assert!(!Tol::GuiF32.accepts(1.001, 1.0));
    }

    #[test]
    fn ulps() {
        assert_eq!(ulps_apart(1.0, 1.0 + f64::EPSILON), 1);
        assert_eq!(ulps_apart(-0.0, 0.0), 0);
    }
}
