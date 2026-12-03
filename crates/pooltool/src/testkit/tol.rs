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
    /// One kernel call whose result goes through a chain of libm calls and
    /// cancelling differences (Han 2005, cue strike, table geometry from
    /// angles, `evolve` of sliding balls). Reference: bitwise. Elsewhere:
    /// 4 ulp or 1e-11 relative to max(1, |expected|).
    Chain,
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
            Tol::Chain if REFERENCE_PLATFORM => "bitwise (reference platform)".into(),
            Tol::Chain => "4 ulp or 1e-11 rel".into(),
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
            Tol::Chain => !REFERENCE_PLATFORM && (ulps_apart(actual, expected) <= 4 || rel(1e-11)),
            Tol::Iter | Tol::Step => !REFERENCE_PLATFORM && rel(1e-9),
            Tol::Shot => !REFERENCE_PLATFORM && rel(1e-6),
            Tol::GuiF32 => rel(1e-5),
            Tol::Close { rtol, atol } => diff <= atol + rtol * expected.abs(),
        }
    }
}

/// Whether an iteration or call count of this platform agrees with the
/// oracle's: equal on the reference platform, within `slack` elsewhere (the
/// stopping test of an iteration sits on a threshold that one ulp of a libm
/// result can move, CONTRACT.md 5.6). The result values are compared with
/// [`Tol::Iter`] separately.
pub fn count_within(actual: i64, expected: i64, slack: i64) -> bool {
    actual == expected || (!REFERENCE_PLATFORM && (actual - expected).abs() <= slack)
}

/// The absolute uncertainty of a coordinate difference of table geometry
/// (positions computed from angles, so that their last bits depend on the
/// platform), for a point whose coordinates are of size `scale`.
pub fn geometry_noise(scale: f64) -> f64 {
    1e-13 * scale.max(1.0)
}

/// Compare a unit vector `actual` that is the direction of a difference of
/// length `length` (before normalisation) with `expected`, where the
/// difference is known only up to `noise` (see [`geometry_noise`]).
///
/// Reference platform: bitwise. Elsewhere the direction of the difference is
/// uncertain by `k = noise / length` (radians, to first order): while `k` is
/// below 0.01, every component must agree within `Chain` plus `16 k`; beyond
/// that the point is on the line or the axis that the normal is defined from
/// (the oracle's NaN for a zero vector, or an arbitrary direction from
/// rounding noise) and the vector only has to be NaN or of unit length.
pub fn check_direction(
    actual: &[f64],
    expected: &[f64],
    length: f64,
    noise: f64,
    what: &str,
) -> Result<(), String> {
    if REFERENCE_PLATFORM {
        return check_slice(actual, expected, Tol::Unit, what);
    }
    if actual.len() != expected.len() {
        return Err(format!(
            "{what}: length {} vs {}",
            actual.len(),
            expected.len()
        ));
    }
    let k = if length > 0.0 {
        noise / length
    } else {
        f64::INFINITY
    };
    if k < 0.01 {
        for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
            let near = Tol::Chain.accepts(*a, *e) || (a - e).abs() <= 16.0 * k;
            if !near {
                return Err(format!(
                    "{what}[{i}]: got {a:e}, expected {e:e}, direction uncertainty {k:e}"
                ));
            }
        }
        return Ok(());
    }
    let nan = |v: &[f64]| v.iter().any(|x| x.is_nan());
    if nan(actual) || nan(expected) {
        return Ok(());
    }
    let norm = actual.iter().map(|x| x * x).sum::<f64>().sqrt();
    if (norm - 1.0).abs() <= 1e-9 {
        Ok(())
    } else {
        Err(format!(
            "{what}: {actual:?} is not a unit vector (direction undetermined, uncertainty {k:e})"
        ))
    }
}

/// Compare two file trees (`serialize::Value`) node by node: structure, keys
/// (in order), integers, strings and bytes exactly, floats and float arrays
/// with `tol`. For objects built from table geometry, whose floats differ in
/// the last bits between platforms (CONTRACT.md 5.6).
pub fn check_value_trees(
    actual: &crate::serialize::Value,
    expected: &crate::serialize::Value,
    tol: Tol,
    what: &str,
) -> Result<(), String> {
    use crate::serialize::Value;
    match (actual, expected) {
        (Value::Float(a), Value::Float(e)) => {
            if tol.accepts(*a, *e) {
                Ok(())
            } else {
                Err(format!(
                    "{what}: got {a:e}, expected {e:e}, tolerance {}",
                    tol.describe()
                ))
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.shape != e.shape {
                return Err(format!("{what}: shape {:?} vs {:?}", a.shape, e.shape));
            }
            check_slice(&a.data, &e.data, tol, what)
        }
        (Value::List(a), Value::List(e)) => {
            if a.len() != e.len() {
                return Err(format!("{what}: length {} vs {}", a.len(), e.len()));
            }
            for (i, (x, y)) in a.iter().zip(e).enumerate() {
                check_value_trees(x, y, tol, &format!("{what}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Map(a), Value::Map(e)) => {
            let ka: Vec<&String> = a.keys().collect();
            let ke: Vec<&String> = e.keys().collect();
            if ka != ke {
                return Err(format!("{what}: keys {ka:?} vs {ke:?}"));
            }
            for (k, x) in a {
                check_value_trees(x, &e[k], tol, &format!("{what}.{k}"))?;
            }
            Ok(())
        }
        (a, e) if a == e => Ok(()),
        (a, e) => Err(format!("{what}: {a:?} vs {e:?}")),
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
    fn chain_is_bitwise_on_the_reference_platform_and_relative_elsewhere() {
        let x = 14.737891895551787;
        let y = 14.737891895551803; // 9 ulp apart, 1e-15 relative
        assert_eq!(Tol::Chain.accepts(y, x), !REFERENCE_PLATFORM);
        assert!(!Tol::Chain.accepts(14.7379, x));
        assert!(Tol::Chain.accepts(x, x));
    }

    #[test]
    fn counts_agree_exactly_on_the_reference_platform() {
        assert!(count_within(5, 5, 0));
        assert_eq!(count_within(9, 11, 3), !REFERENCE_PLATFORM);
        assert!(!count_within(9, 13, 3));
    }

    #[test]
    fn direction_of_a_difference_known_to_its_noise() {
        let n = geometry_noise(1.0);
        // well determined: tight agreement
        assert!(check_direction(&[1.0, 0.0], &[1.0, 0.0], 1.0, n, "n").is_ok());
        assert!(check_direction(&[1.0, 0.0], &[0.0, 1.0], 1.0, n, "n").is_err());
        // a zero difference: NaN against a unit vector is a platform matter
        let nan = [f64::NAN, f64::NAN];
        assert_eq!(
            check_direction(&[0.6, 0.8], &nan, 0.0, n, "n").is_ok(),
            !REFERENCE_PLATFORM
        );
        // A vector that is not of unit length is refused on every platform when
        // the direction is undetermined (off the reference platform: neither NaN
        // nor a unit vector; on it: not the oracle's NaN).
        assert!(check_direction(&[0.6, 0.9], &[0.6, 0.8], 0.0, n, "n").is_err());
        // Off the reference platform a well-determined direction is held to the
        // class: 1e-3 away is an error where the length is 1.
        assert!(check_direction(&[1.001, 0.0], &[1.0, 0.0], 1.0, n, "n").is_err());
    }

    #[test]
    fn value_trees_compare_floats_with_the_class() {
        use crate::serialize::Value;
        let a = Value::List(vec![
            Value::Float(1.0),
            Value::Int(2),
            Value::Str("x".into()),
        ]);
        let b = Value::List(vec![
            Value::Float(1.0 + f64::EPSILON),
            Value::Int(2),
            Value::Str("x".into()),
        ]);
        assert_eq!(
            check_value_trees(&a, &b, Tol::Chain, "t").is_ok(),
            !REFERENCE_PLATFORM
        );
        let c = Value::List(vec![
            Value::Float(1.0),
            Value::Int(3),
            Value::Str("x".into()),
        ]);
        assert!(check_value_trees(&a, &c, Tol::Chain, "t").is_err());
    }

    #[test]
    fn ulps() {
        assert_eq!(ulps_apart(1.0, 1.0 + f64::EPSILON), 1);
        assert_eq!(ulps_apart(-0.0, 0.0), 0);
    }
}
