//! No Python original: loading the oracle's reference data.
//!
//! Formats (written by `oracle/common.py`, described in `fixtures/README.md`):
//!
//! * case tables: `{"meta": {"function", "note", "n_cases", "n_errors"},
//!   "cases": [{"in": {...}, "out": ...} | {"in": {...}, "error": "ValueError"}]}`
//! * plain JSON documents (`write_json`)
//! * `.npy` arrays (little-endian `<f8` and `<c16`, C order)
//!
//! In JSON fixtures the non-finite floats are the strings `"NaN"`,
//! `"Infinity"` and `"-Infinity"`; complex numbers are `[re, im]`; numpy
//! arrays are nested lists. A missing fixture file fails the test: tests are
//! never skipped silently (CONTRACT.md 10).

use std::path::{Path, PathBuf};

pub use serde_json::Value;

use super::fixtures_dir;

/// Path of a fixture file, relative to `fixtures/`.
pub fn path(rel: &str) -> PathBuf {
    fixtures_dir().join(rel)
}

/// Read a JSON fixture.
#[track_caller]
pub fn load_json(rel: &str) -> Value {
    let p = path(rel);
    let text = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("fixture {} missing or unreadable: {e}", p.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("fixture {} is not JSON: {e}", p.display()))
}

/// One row of a case table.
#[derive(Debug, Clone)]
pub struct Case {
    /// Position in the table (for messages).
    pub index: usize,
    /// The inputs (`"in"`).
    pub input: Value,
    /// The result (`"out"`), if the call returned.
    pub out: Option<Value>,
    /// The Python exception class name (`"error"`), if the call raised.
    pub error: Option<String>,
}

/// A case table.
#[derive(Debug, Clone)]
pub struct Table {
    /// File it came from (relative to `fixtures/`).
    pub name: String,
    /// The `"meta"` object.
    pub meta: Value,
    /// The rows.
    pub cases: Vec<Case>,
}

/// Read a case table, e.g. `load_table("unit/physics/get_slide_time.json")`.
#[track_caller]
pub fn load_table(rel: &str) -> Table {
    let v = load_json(rel);
    let cases = v["cases"]
        .as_array()
        .unwrap_or_else(|| panic!("fixture {rel} has no \"cases\" array"))
        .iter()
        .enumerate()
        .map(|(index, c)| Case {
            index,
            input: c["in"].clone(),
            out: c.get("out").cloned(),
            error: c.get("error").and_then(|e| e.as_str()).map(str::to_owned),
        })
        .collect::<Vec<_>>();
    assert!(!cases.is_empty(), "fixture {rel} has no cases");
    Table {
        name: rel.to_owned(),
        meta: v["meta"].clone(),
        cases,
    }
}

/// Run `check` on every case and fail with a summary of the first mismatches.
/// `check` returns `Err(message)` for a mismatch.
#[track_caller]
pub fn run_table(table: &Table, check: impl FnMut(&Case) -> Result<(), String>) {
    if let Some(msg) = table_failures(table, check) {
        panic!("{msg}");
    }
}

/// Like [`run_table`], but returns the failure report instead of panicking, for
/// tests that run several tables and report them together.
pub fn table_failures(
    table: &Table,
    mut check: impl FnMut(&Case) -> Result<(), String>,
) -> Option<String> {
    let mut failures = Vec::new();
    for case in &table.cases {
        if let Err(msg) = check(case) {
            failures.push(format!("  case {}: {msg}", case.index));
        }
    }
    if failures.is_empty() {
        return None;
    }
    let n = failures.len();
    failures.truncate(10);
    Some(format!(
        "{}: {n} of {} cases failed
{}",
        table.name,
        table.cases.len(),
        failures.join(
            "
"
        )
    ))
}

/// Compare an outcome with a case: `Ok` must match `"out"` via `check_out`,
/// `Err` must carry the Python class name recorded in `"error"`.
pub fn check_outcome<T>(
    case: &Case,
    outcome: crate::error::Result<T>,
    check_out: impl FnOnce(&T, &Value) -> Result<(), String>,
) -> Result<(), String> {
    match (outcome, &case.out, &case.error) {
        (Ok(v), Some(out), None) => check_out(&v, out),
        (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
        (Err(e), None, Some(name)) => {
            Err(format!("raised {} ({e}), expected {name}", e.python_name()))
        }
        (Ok(_), None, Some(name)) => Err(format!("returned, expected {name}")),
        (Err(e), Some(_), _) => Err(format!(
            "raised {} ({e}), expected a result",
            e.python_name()
        )),
        _ => Err("malformed case".into()),
    }
}

/// A float as the oracle writes it (`"NaN"`, `"Infinity"`, `"-Infinity"` allowed).
#[track_caller]
pub fn f64_of(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().expect("number"),
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("not a float: {other:?}"),
        },
        Value::Bool(b) => f64::from(u8::from(*b)),
        other => panic!("not a float: {other}"),
    }
}

/// A flat list of floats.
#[track_caller]
pub fn f64s(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(f64_of).collect()
}

/// A 3-vector.
#[track_caller]
pub fn vec3(v: &Value) -> [f64; 3] {
    let x = f64s(v);
    assert_eq!(x.len(), 3, "expected 3 elements, got {}", x.len());
    [x[0], x[1], x[2]]
}

/// A 3x3 matrix (`rvw`), row major.
#[track_caller]
pub fn mat3(v: &Value) -> [[f64; 3]; 3] {
    let rows = v.as_array().expect("array");
    assert_eq!(rows.len(), 3, "expected 3 rows");
    [vec3(&rows[0]), vec3(&rows[1]), vec3(&rows[2])]
}

/// A complex number `[re, im]`.
#[track_caller]
pub fn complex(v: &Value) -> (f64, f64) {
    let x = f64s(v);
    assert_eq!(x.len(), 2, "complex is [re, im]");
    (x[0], x[1])
}

/// An integer.
#[track_caller]
pub fn i64_of(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

/// A string.
#[track_caller]
pub fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}

/// A numpy `.npy` array of float64 (`<f8`) or complex128 (`<c16`, returned
/// as interleaved re, im). Returns the shape and the data in C order.
#[track_caller]
pub fn load_npy(rel: &str) -> (Vec<usize>, Vec<f64>) {
    let p = path(rel);
    let bytes =
        std::fs::read(&p).unwrap_or_else(|e| panic!("fixture {} missing: {e}", p.display()));
    parse_npy(&bytes, &p)
}

fn parse_npy(bytes: &[u8], p: &Path) -> (Vec<usize>, Vec<f64>) {
    assert!(
        bytes.len() > 10 && &bytes[..6] == b"\x93NUMPY",
        "{} is not .npy",
        p.display()
    );
    let major = bytes[6];
    let (hlen, start) = if major == 1 {
        (u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 10)
    } else {
        (
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
            12,
        )
    };
    let header = std::str::from_utf8(&bytes[start..start + hlen]).expect("npy header");
    let complex = header.contains("'<c16'");
    assert!(
        complex || header.contains("'<f8'"),
        "{}: only <f8 and <c16 are supported: {header}",
        p.display()
    );
    assert!(
        header.contains("'fortran_order': False"),
        "{}: Fortran order",
        p.display()
    );
    let shape_txt = header
        .split("'shape': (")
        .nth(1)
        .and_then(|s| s.split(')').next())
        .expect("npy shape");
    let shape: Vec<usize> = shape_txt
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().expect("npy dim"))
        .collect();
    let data = &bytes[start + hlen..];
    let (chunks, _rest) = data.as_chunks::<8>();
    let values = chunks
        .iter()
        .map(|c| f64::from_le_bytes(*c))
        .collect::<Vec<_>>();
    let expected: usize = shape.iter().product::<usize>() * if complex { 2 } else { 1 };
    assert_eq!(values.len(), expected, "{}: data length", p.display());
    (shape, values)
}

// ---------------------------------------------------------------------------
// Sensitivity witness (CONTRACT.md 5.6, "chaotic cases")
// ---------------------------------------------------------------------------

/// The factor by which a platform difference may exceed the spread that the
/// case itself shows under ulp perturbations of its inputs.
pub const SENSITIVITY_FACTOR: f64 = 4.0;

/// The ulp steps applied to one float of the input at a time.
const SENSITIVITY_STEPS: [i32; 4] = [-2, -1, 1, 2];

fn count_float_leaves(v: &Value) -> usize {
    match v {
        Value::Number(n) => usize::from(n.is_f64()),
        Value::Array(a) => a.iter().map(count_float_leaves).sum(),
        Value::Object(o) => o.values().map(count_float_leaves).sum(),
        _ => 0,
    }
}

fn nudge(x: f64, steps: i32) -> f64 {
    let mut y = x;
    for _ in 0..steps.abs() {
        y = if steps > 0 {
            y.next_up()
        } else {
            y.next_down()
        };
    }
    y
}

/// A copy of `v` in which the `leaf`-th float (depth first) moved by `steps` ulp.
fn nudged_leaf(v: &Value, leaf: usize, steps: i32, seen: &mut usize) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let here = *seen;
            *seen += 1;
            if here == leaf {
                let x = nudge(n.as_f64().unwrap(), steps);
                serde_json::Number::from_f64(x)
                    .map(Value::Number)
                    .unwrap_or_else(|| v.clone())
            } else {
                v.clone()
            }
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| nudged_leaf(x, leaf, steps, seen))
                .collect(),
        ),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), nudged_leaf(x, leaf, steps, seen)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// Whether a platform difference of a *sensitive* case is expected, for a
/// case whose kernel sits on a threshold or amplifies rounding (Mathavan's
/// Euler loop with its crossing tests, CONTRACT.md 5.6).
///
/// Never true on the reference platform. Elsewhere: `run` recomputes the case
/// from its input document; every float of the input is moved by one and two
/// ulp in both directions, one at a time, and the largest change of each
/// output relative to `max(1, |output|)` is the sensitivity `r` of the case
/// (the outputs of such a case move together: one integration step more or
/// less changes every one of them). The case answers differently to a one-ulp
/// change of its input, so it may answer differently to a one-ulp change
/// inside a platform math function: every output must be within
/// [`Tol::Iter`](super::tol::Tol::Iter) of the expected value or within
/// `SENSITIVITY_FACTOR * r * max(1, |expected|)`. A case that is not sensitive has `r` of rounding size
/// and is held to `Iter`. `run` returns the flattened outputs, or `None` when
/// the call raised.
pub fn agrees_given_sensitivity(
    input: &Value,
    actual: &[f64],
    expected: &[f64],
    run: &dyn Fn(&Value) -> Option<Vec<f64>>,
) -> bool {
    use super::tol::{REFERENCE_PLATFORM, Tol};
    if REFERENCE_PLATFORM || actual.len() != expected.len() {
        return false;
    }
    let mut r = 0.0_f64;
    for leaf in 0..count_float_leaves(input) {
        for steps in SENSITIVITY_STEPS {
            let moved = nudged_leaf(input, leaf, steps, &mut 0);
            if let Some(out) = run(&moved)
                && out.len() == actual.len()
            {
                for (o, a) in out.iter().zip(actual) {
                    let d = (o - a).abs() / a.abs().max(1.0);
                    if d.is_finite() && d > r {
                        r = d;
                    }
                }
            }
        }
    }
    actual.iter().zip(expected).all(|(a, e)| {
        Tol::Iter.accepts(*a, *e) || (a - e).abs() <= SENSITIVITY_FACTOR * r * e.abs().max(1.0)
    })
}
