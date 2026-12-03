//! Tests of work package C02: `compat::numpy`, `compat::scipy`, `compat::py_random`.
//!
//! Every case of the fixture tables written by `oracle/gen_c02.py`
//! (`fixtures/c02/*.json`) and of `fixtures/rng/streams.json` (the CPython part),
//! compared with the tolerance class of CONTRACT.md 5.6. There are no upstream
//! pytest files for these replacements (they stand for library code).

use pooltool::compat::numpy::{self, Side};
use pooltool::compat::py_random::{self, Random};
use pooltool::compat::scipy::{self, Toms748Options};
use pooltool::error::{Error, Result};
use pooltool::testkit::fixtures::{
    Case, Value, check_outcome, f64_of, f64s, i64_of, load_json, load_table, run_table, str_of,
};
use pooltool::testkit::tol::{REFERENCE_PLATFORM, Tol, check_slice, count_within};

fn bool_of(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| panic!("not a bool: {v}"))
}

fn compare_f64(
    actual: f64,
    expected: f64,
    tol: Tol,
    what: &str,
) -> std::result::Result<(), String> {
    if tol.accepts(actual, expected) {
        Ok(())
    } else {
        Err(format!(
            "{what}: got {actual:e}, expected {expected:e} ({})",
            tol.describe()
        ))
    }
}

/// The result must equal the recorded value bit for bit, including the sign of
/// zero (stricter than the `Exact` class, which treats +0 and -0 as equal).
fn compare_f64_bits(actual: f64, expected: f64, what: &str) -> std::result::Result<(), String> {
    if actual.to_bits() == expected.to_bits() || (actual.is_nan() && expected.is_nan()) {
        Ok(())
    } else {
        Err(format!(
            "{what}: got {actual:e} ({:#x}), expected {expected:e} ({:#x})",
            actual.to_bits(),
            expected.to_bits()
        ))
    }
}

// ---------------------------------------------------------------------------
// numpy
// ---------------------------------------------------------------------------

#[test]
fn numpy_isclose_matches_numpy() {
    let t = load_table("c02/numpy_isclose.json");
    run_table(&t, |case| {
        let i = &case.input;
        let got = numpy::isclose(
            f64_of(&i["a"]),
            f64_of(&i["b"]),
            f64_of(&i["rtol"]),
            f64_of(&i["atol"]),
            bool_of(&i["equal_nan"]),
        );
        let want = bool_of(case.out.as_ref().expect("out"));
        if got == want {
            Ok(())
        } else {
            Err(format!("got {got}, expected {want}"))
        }
    });
}

#[test]
fn numpy_allclose_matches_numpy() {
    let t = load_table("c02/numpy_allclose.json");
    run_table(&t, |case| {
        let i = &case.input;
        let outcome = numpy::allclose(
            &f64s(&i["a"]),
            &f64s(&i["b"]),
            f64_of(&i["rtol"]),
            f64_of(&i["atol"]),
            bool_of(&i["equal_nan"]),
        );
        check_outcome(case, outcome, |got, want| {
            if *got == bool_of(want) {
                Ok(())
            } else {
                Err(format!("got {got}, expected {want}"))
            }
        })
    });
}

#[test]
fn numpy_isclose_array_broadcasts_like_allclose() {
    let r = numpy::isclose_array(&[1.0, 2.0, 3.0], &[2.0], 1e-5, 1e-8, false).unwrap();
    assert_eq!(r, vec![false, true, false]);
    assert!(numpy::isclose_array(&[1.0, 2.0], &[1.0, 2.0, 3.0], 1e-5, 1e-8, false).is_err());
}

#[test]
fn numpy_arange_matches_numpy() {
    let t = load_table("c02/numpy_arange.json");
    run_table(&t, |case| {
        let i = &case.input;
        let outcome = numpy::arange(f64_of(&i["start"]), f64_of(&i["stop"]), f64_of(&i["step"]));
        check_outcome(case, outcome, |got, want| {
            let want = f64s(want);
            if got.len() != want.len() {
                return Err(format!("length {} vs expected {}", got.len(), want.len()));
            }
            for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                compare_f64_bits(*g, *w, &format!("[{k}]"))?;
            }
            Ok(())
        })
    });
}

#[test]
fn numpy_arange_is_start_plus_i_times_delta_not_step() {
    // CONTRACT.md 5.2: the fill uses delta = (start + step) - start; the three
    // pooltool call sites (ruleset/utils.py) hit it
    let (start, step) = (0.4953, 0.00571);
    let v = numpy::arange(start, 0.9, step).unwrap();
    let delta = (start + step) - start;
    let mut differs = 0;
    for (i, x) in v.iter().enumerate().skip(2) {
        assert_eq!(*x, start + i as f64 * delta);
        if *x != start + i as f64 * step {
            differs += 1;
        }
    }
    assert!(differs > 0, "the example should show the difference");
}

#[test]
fn numpy_linspace_matches_numpy() {
    let t = load_table("c02/numpy_linspace.json");
    run_table(&t, |case| {
        let i = &case.input;
        let outcome = numpy::linspace(
            f64_of(&i["start"]),
            f64_of(&i["stop"]),
            i64_of(&i["num"]),
            bool_of(&i["endpoint"]),
        );
        check_outcome(case, outcome, |got, want| {
            let want = f64s(want);
            if got.len() != want.len() {
                return Err(format!("length {} vs expected {}", got.len(), want.len()));
            }
            for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                compare_f64_bits(*g, *w, &format!("[{k}]"))?;
            }
            Ok(())
        })
    });
}

#[test]
fn numpy_searchsorted_matches_numpy() {
    let t = load_table("c02/numpy_searchsorted.json");
    run_table(&t, |case| {
        let i = &case.input;
        let side = match str_of(&i["side"]) {
            "left" => Side::Left,
            "right" => Side::Right,
            other => panic!("side {other}"),
        };
        let got = numpy::searchsorted_many(&f64s(&i["a"]), &f64s(&i["v"]), side);
        let want: Vec<usize> = case
            .out
            .as_ref()
            .expect("out")
            .as_array()
            .expect("array")
            .iter()
            .map(|x| i64_of(x) as usize)
            .collect();
        if got == want {
            Ok(())
        } else {
            Err(format!("got {got:?}, expected {want:?}"))
        }
    });
}

#[test]
fn numpy_diff_matches_numpy() {
    let t = load_table("c02/numpy_diff.json");
    run_table(&t, |case| {
        let i = &case.input;
        let outcome = numpy::diff_n(&f64s(&i["a"]), i64_of(&i["n"]));
        check_outcome(case, outcome, |got, want| {
            let want = f64s(want);
            let got_slice: &[f64] = got;
            check_slice(got_slice, &want, Tol::Exact, "diff")
        })
    });
}

#[test]
fn numpy_diff_single_step_is_diff_n_one() {
    let a = [0.0, 1e-17, 0.1, 0.3, 0.7];
    assert_eq!(numpy::diff(&a), numpy::diff_n(&a, 1).unwrap());
}

fn is_bool_array(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|a| a.first().is_some_and(Value::is_boolean))
}

#[test]
fn numpy_argmax_matches_numpy() {
    let t = load_table("c02/numpy_argmax.json");
    run_table(&t, |case| {
        let a = &case.input["a"];
        let outcome: Result<usize> = if is_bool_array(a) {
            let bools: Vec<bool> = a.as_array().unwrap().iter().map(bool_of).collect();
            numpy::argmax_bool(&bools)
        } else {
            numpy::argmax(&f64s(a))
        };
        check_outcome(case, outcome, |got, want| {
            let want = i64_of(want) as usize;
            if *got == want {
                Ok(())
            } else {
                Err(format!("got {got}, expected {want}"))
            }
        })
    });
}

/// Flatten a nested list of floats in C order and return its shape.
fn flatten(v: &Value, shape: &mut Vec<usize>, depth: usize, out: &mut Vec<f64>) {
    match v {
        Value::Array(items) => {
            if shape.len() == depth {
                shape.push(items.len());
            }
            for item in items {
                flatten(item, shape, depth + 1, out);
            }
        }
        scalar => out.push(f64_of(scalar)),
    }
}

fn shaped(v: &Value) -> (Vec<f64>, Vec<usize>) {
    let (mut data, mut shape) = (Vec::new(), Vec::new());
    flatten(v, &mut shape, 0, &mut data);
    (data, shape)
}

#[test]
fn numpy_array_equal_matches_numpy() {
    let t = load_table("c02/numpy_array_equal.json");
    run_table(&t, |case| {
        let i = &case.input;
        let (a, sa) = shaped(&i["a"]);
        let (b, sb) = shaped(&i["b"]);
        let got = numpy::array_equal_shaped(&a, &sa, &b, &sb, bool_of(&i["equal_nan"]));
        let want = bool_of(case.out.as_ref().expect("out"));
        if got == want {
            Ok(())
        } else {
            Err(format!("got {got}, expected {want} (shapes {sa:?} {sb:?})"))
        }
    });
}

#[test]
fn numpy_all_any_match_numpy() {
    let t = load_table("c02/numpy_all_any.json");
    run_table(&t, |case| {
        let a: Vec<bool> = case.input["a"]
            .as_array()
            .unwrap()
            .iter()
            .map(bool_of)
            .collect();
        let want = case.out.as_ref().unwrap().as_array().unwrap();
        let got = [numpy::all(&a), numpy::any(&a)];
        if got == [bool_of(&want[0]), bool_of(&want[1])] {
            Ok(())
        } else {
            Err(format!("got {got:?}"))
        }
    });
}

/// `np.linalg.det` through LAPACK `getrf` plus `sign * exp(sum(log|u_ii|))`.
/// The reference platform reproduces it bit for bit (class `Unit`). Elsewhere
/// the `exp`/`log` round trip may differ in the last bits (CONTRACT.md 5.6 lists
/// the exception), so the fallback is the relative `Close` tolerance.
#[test]
fn numpy_det2_matches_numpy() {
    let t = load_table("c02/numpy_det2.json");
    let tol = if REFERENCE_PLATFORM {
        Tol::Unit
    } else {
        Tol::Close {
            rtol: 1e-12,
            atol: 0.0,
        }
    };
    run_table(&t, |case| {
        let m = &case.input["m"];
        let rows = m.as_array().unwrap();
        let (r0, r1) = (f64s(&rows[0]), f64s(&rows[1]));
        let got = numpy::det2([[r0[0], r0[1]], [r1[0], r1[1]]]);
        compare_f64(got, f64_of(case.out.as_ref().unwrap()), tol, "det")
    });
}

#[test]
fn numpy_det2_is_not_ad_minus_bc() {
    // the quirk behind the tolerance exception: numpy's det goes through
    // exp/log, so it differs from the naive formula in the last bits
    let t = load_table("c02/numpy_det2.json");
    let mut differ = 0;
    for case in &t.cases {
        let rows = case.input["m"].as_array().unwrap();
        let (r0, r1) = (f64s(&rows[0]), f64s(&rows[1]));
        let want = f64_of(case.out.as_ref().unwrap());
        if want.is_finite() && want != 0.0 && want != r0[0] * r1[1] - r0[1] * r1[0] {
            differ += 1;
        }
    }
    assert!(differ > 100, "only {differ} cases differ from a*d - b*c");
}

// ---------------------------------------------------------------------------
// scipy.optimize.toms748
// ---------------------------------------------------------------------------

fn zero_division() -> Error {
    Error::ZeroDivision("float division by zero".into())
}

/// The functions of `TOMS_FUNCTIONS` in `oracle/gen_c02.py`, same formulas in
/// the same operation order. `p` are the case's `params`.
fn toms_function(name: &str, p: &[f64]) -> Box<dyn Fn(f64) -> Result<f64>> {
    let p = p.to_vec();
    match name {
        "cubic" => Box::new(|x| Ok(x * x * x - 1.0)),
        "cubic_2x_5" => Box::new(|x| Ok(x * x * x - 2.0 * x - 5.0)),
        "cos_minus_x" => Box::new(|x| Ok(x.cos() - x)),
        "exp_minus_p" => Box::new(move |x| Ok(x.exp() - p[0])),
        // math.log(x) raises ValueError for x <= 0; the brackets here stay positive
        "log_minus_1" => Box::new(|x| {
            if x <= 0.0 {
                Err(Error::Value("math domain error".into()))
            } else {
                Ok(x.ln() - 1.0)
            }
        }),
        "sin" => Box::new(|x| Ok(x.sin())),
        // math.exp raises OverflowError beyond 709.78; the cases stay below
        "steep_exp" => Box::new(move |x| Ok((p[0] * x).exp() - p[1])),
        "ninth_power" => Box::new(|x| {
            Ok((x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0)
                * (x - 1.0))
        }),
        "gauss_x" => Box::new(|x| Ok(x * (-x * x).exp())),
        "step" => Box::new(move |x| Ok(if x < p[0] { -1.0 } else { 1.0 })),
        "recip_minus_2" => Box::new(|x| {
            if x == 0.0 {
                Err(zero_division())
            } else {
                Ok(1.0 / x - 2.0)
            }
        }),
        "linear_shift" => Box::new(move |x| Ok(x - p[0])),
        "x_times_x_minus_1" => Box::new(|x| Ok(x * (x - 1.0))),
        "quadratic_roots" => Box::new(|x| Ok((x - 1.0) * (x - 2.0))),
        "three_minus_x2" => Box::new(|x| Ok(3.0 - x * x)),
        "scaled_line" => Box::new(move |x| Ok(p[0] * (x - p[1]))),
        "fifth_minus_p" => Box::new(move |x| Ok(x * x * x * x * x - p[0])),
        "wiggle" => Box::new(move |x| Ok((10.0 * x).sin() + 0.1 * x - p[0])),
        "no_sign_change" => Box::new(|x| Ok(x * x + 1.0)),
        "nan_right" => Box::new(|x| Ok(if x > 0.5 { f64::NAN } else { x - 1.0 })),
        "inf_at_zero" => Box::new(|x| Ok((if x != 0.0 { 1.0 / x } else { f64::INFINITY }) - 1.0)),
        "zero_division" => Box::new(|x| {
            if x == 0.0 {
                Err(zero_division())
            } else {
                Ok(1.0 / x - 1.0)
            }
        }),
        "atan_like" => Box::new(move |x| Ok(x / (1.0 + x * x) - p[0])),
        "tanh_like" => {
            Box::new(move |x| Ok((x.exp() - (-x).exp()) / (x.exp() + (-x).exp()) - p[0]))
        }
        "flat_then_steep" => {
            Box::new(move |x| Ok((x - p[0]) * (x - p[0]) * (x - p[0]) + 1e-3 * (x - p[0])))
        }
        // closures of stronge_compliant.slip_time_for_initial_stick / slip_time_for_stick
        "stronge_slip_time_for_initial_stick" => {
            let (v_t_0_by_v_n_0, omega_t, omega_n, mu, e_n, eta_squared) =
                (p[0], p[1], p[2], p[3], p[4], p[5]);
            Box::new(move |t| {
                Ok((-v_t_0_by_v_n_0 * (omega_t * t).sin()).abs()
                    - (mu * eta_squared * omega_t / omega_n
                        * phase_angle_restitution(t, omega_n, e_n).sin()))
            })
        }
        "stronge_slip_time_for_stick" => {
            let (v_n_0, omega_t, omega_n, mu, e_n, eta_squared) =
                (p[1], p[2], p[3], p[4], p[5], p[6]);
            let (t_stick, u_t_stick, v_t_stick) = (p[7], p[8], p[9]);
            Box::new(move |t| {
                Ok((omega_n / (mu * v_n_0)
                    * (u_t_stick * (omega_t * (t - t_stick)).cos()
                        - v_t_stick / omega_t * (omega_t * (t - t_stick)).sin()))
                .abs()
                    - eta_squared * phase_angle_restitution(t, omega_n, e_n).sin())
            })
        }
        other => panic!("unknown function {other}"),
    }
}

/// `stronge_compliant.phase_angle_restitution` (package C06 ports the module;
/// the formula is repeated here so that this test does not depend on it).
fn phase_angle_restitution(time: f64, omega_n: f64, e_n: f64) -> f64 {
    omega_n * time / e_n + (std::f64::consts::PI / 2.0) * (1.0 - 1.0 / e_n)
}

fn toms_options(i: &Value) -> Toms748Options {
    Toms748Options {
        k: i64_of(&i["k"]),
        xtol: f64_of(&i["xtol"]),
        rtol: f64_of(&i["rtol"]),
        maxiter: i64_of(&i["maxiter"]),
        disp: bool_of(&i["disp"]),
    }
}

fn run_toms_case(case: &Case) -> std::result::Result<(), String> {
    let i = &case.input;
    let f = toms_function(str_of(&i["function"]), &f64s(&i["params"]));
    let outcome = scipy::toms748_with(&*f, f64_of(&i["a"]), f64_of(&i["b"]), &toms_options(i));
    check_outcome(case, outcome, |got, want| {
        compare_f64(got.root, f64_of(&want["root"]), Tol::Iter, "root")?;
        let calls = i64_of(&want["function_calls"]);
        let iters = i64_of(&want["iterations"]);
        let flag = i64_of(&want["flag"]);
        // The stopping test `|b - a| <= xtol + rtol |x|` of the bracket sits on a
        // threshold that one ulp of a libm result can move: off the reference
        // platform the counts may differ by one iteration (at most 3 calls),
        // the root and the flag must still agree (CONTRACT.md 5.6).
        if !count_within(got.function_calls, calls, 3) {
            return Err(format!(
                "function_calls {} vs expected {calls}",
                got.function_calls
            ));
        }
        if !count_within(got.iterations, iters, 1) {
            return Err(format!("iterations {} vs expected {iters}", got.iterations));
        }
        if i64::from(got.flag) != flag {
            return Err(format!("flag {} vs expected {flag}", got.flag));
        }
        Ok(())
    })
}

#[test]
fn scipy_toms748_matches_scipy() {
    let t = load_table("c02/scipy_toms748.json");
    // the table must exercise what it is meant to exercise
    let converged = t.cases.iter().filter(|c| c.out.is_some()).count();
    let stronge = t
        .cases
        .iter()
        .filter(|c| str_of(&c.input["function"]).starts_with("stronge_"))
        .count();
    assert!(
        converged > 100 && stronge >= 40,
        "{converged} converged, {stronge} stronge"
    );
    run_table(&t, run_toms_case);
}

#[test]
fn scipy_toms748_stronge_slip_cases_reach_the_solver() {
    // both Stronge closures: converged runs and the iteration counts are part of the table
    let t = load_table("c02/scipy_toms748.json");
    for name in [
        "stronge_slip_time_for_initial_stick",
        "stronge_slip_time_for_stick",
    ] {
        let ok = t
            .cases
            .iter()
            .filter(|c| str_of(&c.input["function"]) == name)
            .filter(|c| c.out.is_some())
            .count();
        assert!(ok >= 10, "{name}: only {ok} converged cases");
    }
}

#[test]
fn scipy_toms748_default_call_returns_the_root() {
    // sp.optimize.toms748(f, a, b) as stronge_compliant calls it
    let root = scipy::toms748(|x| x * x * x - 1.0, 0.0, 2.0).unwrap();
    assert_eq!(root, 1.0);
    let err = scipy::toms748(|x| x * x + 1.0, 0.0, 2.0).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
}

#[test]
fn scipy_toms748_unit_values() {
    // k is clamped to 1..=100 inside the solver, but the argument check rejects k < 1
    let o = Toms748Options {
        k: 0,
        ..Default::default()
    };
    assert_eq!(
        scipy::toms748_with(|x| Ok(x - 0.5), 0.0, 1.0, &o)
            .unwrap_err()
            .python_name(),
        "ValueError"
    );
    let o = Toms748Options {
        k: 1000,
        ..Default::default()
    };
    assert!(scipy::toms748_with(|x| Ok(x - 0.3), 0.0, 1.0, &o).is_ok());
}

// ---------------------------------------------------------------------------
// CPython random
// ---------------------------------------------------------------------------

/// A seed as written in the fixtures: an int, or a decimal string beyond 2**53.
fn seed_of(v: &Value) -> i128 {
    match v {
        Value::String(s) => s.parse().unwrap_or_else(|_| panic!("seed {s}")),
        other => i128::from(i64_of(other)),
    }
}

/// An int result as written in the fixtures.
fn int_text(v: u128) -> Value {
    if v < (1u128 << 53) {
        Value::from(v as u64)
    } else {
        Value::String(v.to_string())
    }
}

fn words_to_u128(words: &[u32]) -> u128 {
    words
        .iter()
        .enumerate()
        .fold(0u128, |acc, (i, &w)| acc | (u128::from(w) << (32 * i)))
}

/// Run one op list on a fresh generator and return every draw.
fn run_ops(seed: i128, ops: &[Value]) -> Result<Vec<Value>> {
    let mut r = Random::new(seed);
    let mut out = Vec::new();
    for op in ops {
        let op = op.as_array().expect("op");
        match str_of(&op[0]) {
            "random" => {
                for _ in 0..i64_of(&op[1]) {
                    out.push(Value::from(r.random()));
                }
            }
            "getrandbits" => {
                let k = i64_of(&op[1]);
                for _ in 0..i64_of(&op[2]) {
                    let words = r.getrandbits_words(k)?;
                    out.push(int_text(words_to_u128(&words)));
                }
            }
            "randrange" => {
                let n = i128::from(i64_of(&op[1]));
                for _ in 0..i64_of(&op[2]) {
                    let v = r.randrange(n as i64)?;
                    out.push(int_text(u128::from(v)));
                }
            }
            "choice" => {
                let seq: Vec<String> = op[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| str_of(s).to_owned())
                    .collect();
                for _ in 0..i64_of(&op[2]) {
                    out.push(Value::String(r.choice(&seq)?.clone()));
                }
            }
            other => panic!("op {other}"),
        }
    }
    Ok(out)
}

fn compare_draws(got: &[Value], want: &[Value]) -> std::result::Result<(), String> {
    if got.len() != want.len() {
        return Err(format!("{} draws vs expected {}", got.len(), want.len()));
    }
    for (k, (g, w)) in got.iter().zip(want).enumerate() {
        let same = match (g, w) {
            (Value::Number(a), Value::Number(b)) if a.is_f64() || b.is_f64() => {
                a.as_f64().unwrap().to_bits() == b.as_f64().unwrap().to_bits()
            }
            _ => g == w,
        };
        if !same {
            return Err(format!("draw {k}: got {g}, expected {w}"));
        }
    }
    Ok(())
}

#[test]
fn py_random_matches_cpython() {
    let t = load_table("c02/py_random.json");
    run_table(&t, |case| {
        let ops = case.input["ops"].as_array().unwrap();
        let outcome = run_ops(seed_of(&case.input["seed"]), ops);
        check_outcome(case, outcome, |got, want| {
            compare_draws(got, want.as_array().unwrap())
        })
    });
}

#[test]
fn py_random_errors_match_cpython() {
    let t = load_table("c02/py_random_errors.json");
    run_table(&t, |case| {
        let ops = case.input["ops"].as_array().unwrap();
        let outcome = run_ops(seed_of(&case.input["seed"]), ops);
        check_outcome(case, outcome, |_, _| Err("returned".into()))
    });
}

/// `fixtures/rng/streams.json` (written for the whole port): the CPython streams.
#[test]
fn py_random_matches_the_shared_streams_fixture() {
    let v = load_json("rng/streams.json");
    let cases = v["cases"].as_array().expect("cases");
    assert!(cases.len() >= 7);
    for c in cases {
        let seed = i128::from(i64_of(&c["seed"]));
        let mut r = Random::new(seed);
        for (k, want) in f64s(&c["random.random"]).iter().enumerate() {
            let got = r.random();
            assert_eq!(got.to_bits(), want.to_bits(), "seed {seed} random()[{k}]");
        }
        // random.seed(seed) once, then two passes of randrange(1) .. randrange(20) on the same stream
        let mut r = Random::new(seed);
        for row in c["random.randrange(1..20) x2"].as_array().unwrap() {
            for (k, want) in row.as_array().unwrap().iter().enumerate() {
                let n = (k + 1) as i64;
                let got = r.randrange(n).unwrap();
                assert_eq!(got as i64, i64_of(want), "seed {seed} randrange({n})");
            }
        }
        let mut r = Random::new(seed);
        for (k, want) in c["random.getrandbits(32)"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(
                r.getrandbits(32).unwrap() as i64,
                i64_of(want),
                "seed {seed} getrandbits(32)[{k}]"
            );
        }
    }
}

#[test]
fn py_random_global_functions_share_one_stream() {
    py_random::seed(2024);
    let a = (
        py_random::random(),
        py_random::randrange(10).unwrap(),
        py_random::choice(&["x", "y", "z"]).unwrap(),
    );
    py_random::seed(2024);
    let mut r = Random::new(2024);
    assert_eq!(a.0, r.random());
    assert_eq!(a.1, r.randrange(10).unwrap());
    assert_eq!(a.2, *r.choice(&["x", "y", "z"]).unwrap());
}

#[test]
fn py_random_seed_differs_from_numpy_legacy_seed() {
    // random.seed(0).random() = 0.8444...; np.random.seed(0); np.random.rand() = 0.5488...
    let mut r = Random::new(0);
    assert_eq!(r.random(), 0.8444218515250481);
    pooltool::ptmath::compat::random::seed(0);
    assert_eq!(pooltool::ptmath::compat::random::rand(), 0.5488135039273248);
}
