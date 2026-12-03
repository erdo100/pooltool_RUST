//! Tests of work package C05: detection kernels (quartic coefficients, torus).
//!
//! * The six fixture tables of `fixtures/unit/detect/` named in the package row.
//! * `tests/evolution/event_based/test_torus.py` of upstream, ported case by case.
//!   Upstream draws its trajectories from `np.random.default_rng` and compares with
//!   a scipy brute-force sampler and `np.roots` on a degree-eight polynomial. Both
//!   are replaced by `fixtures/c05/torus_upstream_cases.json` (written by
//!   `oracle/gen_c05.py` from the upstream module's own helpers with the upstream
//!   seeds): every case carries the inputs, the reference value the upstream test
//!   compares against (`expected`) and the value pooltool returned (`actual`). A
//!   test makes the upstream assertion against `expected` and checks parity of the
//!   Rust result with `actual` (`Tol::Iter`).
//! * Unit tests for the numba quirks (division by zero, NaN handling of `max` and
//!   `min`); expected values were produced by pooltool 0.6.0 itself.

#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]

use std::f64::consts::PI;

use pooltool::evolution::event_based::detect::quartic_coefficients::{
    parabola_circle_distance_2d_quartic_coefficients, parabola_sphere_distance_quartic_coefficients,
};
use pooltool::evolution::event_based::detect::torus::{
    arc_intervals, parabola_torus_contact_time, torus_contact_windows, torus_residual,
};
use pooltool::testkit::fixtures::{self, Case, Value, f64_of, f64s, vec3};
use pooltool::testkit::tol::{REFERENCE_PLATFORM, Tol, assert_f64, check_slice};

const G: f64 = 9.81;
const FULL_RING: f64 = 2.0 * PI;

fn mat(v: &Value) -> Vec<Vec<f64>> {
    v.as_array().expect("array").iter().map(f64s).collect()
}

fn input<'a>(case: &'a Case, key: &str) -> &'a Value {
    &case.input[key]
}

fn num(case: &Case, key: &str) -> f64 {
    f64_of(input(case, key))
}

fn expected_out(case: &Case) -> &Value {
    case.out.as_ref().expect("fixture has no error cases")
}

/// `(count, lo0, hi0, lo1, hi1)` against the fixture's list.
fn check_intervals(got: (i64, f64, f64, f64, f64), out: &Value, tol: Tol) -> Result<(), String> {
    let want = f64s(out);
    if got.0 as f64 != want[0] {
        return Err(format!("count {} vs {}", got.0, want[0]));
    }
    check_slice(&[got.1, got.2, got.3, got.4], &want[1..], tol, "intervals")
}

// ---------------------------------------------------------------------------
// Fixture tables
// ---------------------------------------------------------------------------

#[test]
fn parabola_sphere_distance_quartic_coefficients_table() {
    let table =
        fixtures::load_table("unit/detect/parabola_sphere_distance_quartic_coefficients.json");
    fixtures::run_table(&table, |case| {
        let rows = mat(input(case, "xyz"));
        let xyz = [
            [rows[0][0], rows[0][1], rows[0][2]],
            [rows[1][0], rows[1][1], rows[1][2]],
            [rows[2][0], rows[2][1], rows[2][2]],
        ];
        let got = parabola_sphere_distance_quartic_coefficients(&xyz, num(case, "distance"));
        check_slice(&got, &f64s(expected_out(case)), Tol::Unit, "coefficients")
    });
}

#[test]
fn parabola_circle_distance_2d_quartic_coefficients_table() {
    let table =
        fixtures::load_table("unit/detect/parabola_circle_distance_2d_quartic_coefficients.json");
    fixtures::run_table(&table, |case| {
        let rows = mat(input(case, "xy"));
        let xy = [
            [rows[0][0], rows[0][1], rows[0][2]],
            [rows[1][0], rows[1][1], rows[1][2]],
        ];
        let c = f64s(input(case, "center"));
        let got = parabola_circle_distance_2d_quartic_coefficients(
            &xy,
            &[c[0], c[1]],
            num(case, "radius"),
        );
        check_slice(&got, &f64s(expected_out(case)), Tol::Unit, "coefficients")
    });
}

#[test]
fn torus_contact_windows_table() {
    let table = fixtures::load_table("unit/detect/torus_contact_windows.json");
    fixtures::run_table(&table, |case| {
        fixtures::check_outcome(
            case,
            torus_contact_windows(
                num(case, "X0"),
                num(case, "Y0"),
                num(case, "Z0"),
                num(case, "vx"),
                num(case, "vy"),
                num(case, "vz"),
                num(case, "g"),
                num(case, "r"),
                num(case, "D"),
            ),
            |got, out| check_intervals(*got, out, Tol::Unit),
        )
    });
}

#[test]
fn torus_residual_table() {
    let table = fixtures::load_table("unit/detect/torus_residual.json");
    fixtures::run_table(&table, |case| {
        let got = torus_residual(
            num(case, "t"),
            num(case, "X0"),
            num(case, "Y0"),
            num(case, "Z0"),
            num(case, "vx"),
            num(case, "vy"),
            num(case, "vz"),
            num(case, "g"),
            num(case, "r"),
            num(case, "D"),
        );
        let want = f64_of(expected_out(case));
        if Tol::Unit.accepts(got, want) {
            Ok(())
        } else {
            Err(format!("got {got:e}, expected {want:e}"))
        }
    });
}

#[test]
fn arc_intervals_table() {
    let table = fixtures::load_table("unit/detect/arc_intervals.json");
    fixtures::run_table(&table, |case| {
        let got = arc_intervals(
            num(case, "X0"),
            num(case, "Y0"),
            num(case, "vx"),
            num(case, "vy"),
            num(case, "arc_start"),
            num(case, "arc_span"),
        );
        check_intervals(got, expected_out(case), Tol::Unit)
    });
}

#[test]
fn parabola_torus_contact_time_table() {
    let table = fixtures::load_table("unit/detect/parabola_torus_contact_time.json");
    fixtures::run_table(&table, |case| {
        fixtures::check_outcome(
            case,
            parabola_torus_contact_time(
                &vec3(input(case, "p0")),
                &vec3(input(case, "v")),
                num(case, "g"),
                num(case, "r"),
                num(case, "D"),
                num(case, "arc_start"),
                num(case, "arc_span"),
            ),
            |got, out| {
                let want = f64_of(out);
                if Tol::Iter.accepts(*got, want) {
                    Ok(())
                } else {
                    Err(format!("got {got:e}, expected {want:e}"))
                }
            },
        )
    });
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_torus.py
// ---------------------------------------------------------------------------

fn replay() -> Value {
    fixtures::load_json("c05/torus_upstream_cases.json")
}

fn residual(t: f64, p0: &[f64; 3], v: &[f64; 3], r: f64, D: f64) -> f64 {
    torus_residual(t, p0[0], p0[1], p0[2], v[0], v[1], v[2], G, r, D)
}

/// `pytest.approx(expected, abs=1e-9)`: default `rel` of 1e-6 stays in force.
fn approx_abs(actual: f64, expected: f64, abs: f64) -> bool {
    (actual - expected).abs() <= (1e-6 * expected.abs()).max(abs)
}

fn jaw(data: &Value, name: &str) -> (f64, f64) {
    let j = &data["jaws"][name];
    (f64_of(&j["r"]), f64_of(&j["D"]))
}

/// The body of `test_matches_brute_force_reference` and `test_matches_octic_reference`.
fn matches_reference(set: &str, jaw_name: &str) {
    let data = replay();
    let (r, D) = jaw(&data, jaw_name);
    let cases = data[set][jaw_name].as_array().expect("cases");
    assert_eq!(cases.len(), 600, "5 families of 120");
    let mut hits = 0;
    for (i, c) in cases.iter().enumerate() {
        let family = c["family"].as_str().unwrap();
        let p0 = vec3(&c["p0"]);
        let v = vec3(&c["v"]);
        let expected = f64_of(&c["expected"]);
        let python = f64_of(&c["actual"]);
        let actual = parabola_torus_contact_time(&p0, &v, G, r, D, 0.0, FULL_RING).unwrap();
        assert_eq!(
            actual.is_finite(),
            expected.is_finite(),
            "{jaw_name} case {i} {family}: p0 {p0:?} v {v:?}: got {actual:e}, expected {expected:e}"
        );
        if expected.is_finite() {
            assert!(
                approx_abs(actual, expected, 1e-9),
                "{jaw_name} case {i} {family}: p0 {p0:?} v {v:?}: got {actual:e}, expected {expected:e}"
            );
            hits += 1;
        }
        assert_f64(
            actual,
            python,
            Tol::Iter,
            &format!("{jaw_name} case {i} {family} parity with pooltool"),
        );
    }
    assert!(hits > 150, "hits {hits}");
}

#[test]
fn test_matches_brute_force_reference_pool_corner() {
    matches_reference("brute_force", "pool_corner");
}

#[test]
fn test_matches_brute_force_reference_pool_side() {
    matches_reference("brute_force", "pool_side");
}

#[test]
fn test_matches_brute_force_reference_snooker_corner() {
    matches_reference("brute_force", "snooker_corner");
}

#[test]
fn test_matches_octic_reference_pool_corner() {
    matches_reference("octic", "pool_corner");
}

#[test]
fn test_matches_octic_reference_pool_side() {
    matches_reference("octic", "pool_side");
}

#[test]
fn test_matches_octic_reference_snooker_corner() {
    matches_reference("octic", "snooker_corner");
}

#[test]
fn test_detected_contact_is_on_the_surface_and_approaching() {
    let data = replay();
    let (r, D) = jaw(&data, "pool_corner");
    let cases = data["on_the_surface"].as_array().expect("cases");
    assert_eq!(cases.len(), 200);
    let mut finite = 0;
    for (i, c) in cases.iter().enumerate() {
        let p0 = vec3(&c["p0"]);
        let v = vec3(&c["v"]);
        let t = parabola_torus_contact_time(&p0, &v, G, r, D, 0.0, FULL_RING).unwrap();
        assert_f64(
            t,
            f64_of(&c["actual"]),
            Tol::Iter,
            &format!("case {i} parity"),
        );
        if !t.is_finite() {
            continue;
        }
        finite += 1;
        let res = residual(t, &p0, &v, r, D);
        assert!(res.abs() <= 1e-12, "case {i}: residual at contact {res:e}");
        let before = residual(t - 1e-7, &p0, &v, r, D);
        assert!(before > 0.0, "case {i}: residual before contact {before:e}");
    }
    assert!(finite > 0, "no finite contact among the aimed cases");
}

#[test]
fn test_penetrating_graze_is_detected() {
    // A trajectory tangent to the outer face but one micron inside it still registers.
    let data = replay();
    let (r, D) = jaw(&data, "pool_corner");
    let tau = f64_of(&data["penetrating_graze"]["tau"]);
    let cases = data["penetrating_graze"]["cases"]
        .as_array()
        .expect("cases");
    let mut found = 0;
    for (i, c) in cases.iter().enumerate() {
        let p0 = vec3(&c["p0"]);
        let v = vec3(&c["v"]);
        let t = parabola_torus_contact_time(&p0, &v, G, r, D, 0.0, FULL_RING).unwrap();
        assert!(t.is_finite(), "case {i}: no contact");
        assert!(t <= tau + 1e-9, "case {i}: t {t:e} after tau {tau:e}");
        assert_f64(
            t,
            f64_of(&c["actual"]),
            Tol::Iter,
            &format!("case {i} parity"),
        );
        found += 1;
    }
    assert_eq!(found, 50);
}

const POOL_R: f64 = 0.028575;
const SNOOKER_R: f64 = 0.02625;
const NOSE: f64 = 0.001;

fn pool_corner() -> (f64, f64) {
    (0.02095, POOL_R + NOSE)
}

fn snooker_corner() -> (f64, f64) {
    (0.1016, SNOOKER_R + NOSE)
}

#[test]
fn test_receding_ball_inside_window_is_not_detected() {
    let (r, D) = pool_corner();
    let p0 = [r + D + 1e-6, 0.0, 0.0];
    let receding = [1.0, 0.0, 0.0];
    let approaching_v = [-1.0, -0.0, -0.0];
    assert_eq!(
        parabola_torus_contact_time(&p0, &receding, G, r, D, 0.0, FULL_RING).unwrap(),
        f64::INFINITY
    );
    let approaching =
        parabola_torus_contact_time(&p0, &approaching_v, G, r, D, 0.0, FULL_RING).unwrap();
    assert!(
        (approaching - 1e-6).abs() <= 1e-3 * 1e-6,
        "approaching {approaching:e}"
    );
}

#[test]
fn test_no_window_means_no_contact() {
    let (r, D) = pool_corner();
    let p0 = [0.3, 0.0, 0.0];
    let v = [0.0, 1.0, 0.0];
    let count = torus_contact_windows(p0[0], p0[1], p0[2], v[0], v[1], v[2], G, r, D)
        .unwrap()
        .0;
    assert_eq!(count, 0);
    assert_eq!(
        parabola_torus_contact_time(&p0, &v, G, r, D, 0.0, FULL_RING).unwrap(),
        f64::INFINITY
    );
}

#[test]
fn test_ball_above_the_band_gets_two_windows() {
    // Rising through the band and falling back through it are separate intervals.
    let (r, D) = pool_corner();
    let p0 = [r + 0.5 * D, 0.0, -0.5 * D];
    let v = [0.0, 0.0, 3.0];
    let (count, lo0, hi0, lo1, hi1) =
        torus_contact_windows(p0[0], p0[1], p0[2], v[0], v[1], v[2], G, r, D).unwrap();
    assert_eq!(count, 2);
    assert!(lo0 == 0.0 && hi0 < lo1 && lo1 < hi1);
}

/// `pytest.approx(expected)` with its default `rel=1e-6, abs=1e-12`.
fn approx(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= (1e-6 * expected.abs()).max(1e-12)
}

#[test]
fn test_arc_intervals_narrow_wedge_is_one_bounded_interval() {
    // Along `y = 1` the azimuth is between 45 and 90 degrees for `x` in [0, 1].
    let (count, lo, hi, _, _) = arc_intervals(-3.0, 1.0, 1.0, 0.0, PI / 4.0, PI / 4.0);
    assert_eq!(count, 1);
    assert!(approx(lo, 3.0));
    assert!(approx(hi, 4.0));
}

#[test]
fn test_arc_intervals_wide_arc_is_everything_but_the_gap() {
    let (count, lo, hi, _, _) = arc_intervals(-3.0, 1.0, 1.0, 0.0, PI / 2.0, 1.5 * PI);
    assert_eq!(count, 1);
    assert_eq!(lo, f64::NEG_INFINITY);
    assert!(approx(hi, 3.0));

    let (count, lo0, hi0, lo1, hi1) = arc_intervals(-3.0, 1.0, 1.0, 0.0, PI / 2.0, 1.75 * PI);
    assert_eq!(count, 2);
    assert_eq!(lo0, f64::NEG_INFINITY);
    assert!(approx(hi0, 3.0));
    assert!(approx(lo1, 4.0));
    assert_eq!(hi1, f64::INFINITY);
}

#[test]
fn test_arc_intervals_full_ring_is_unbounded() {
    let (count, lo, hi, _, _) = arc_intervals(0.3, -0.2, 1.0, 2.0, 1.0, FULL_RING);
    assert_eq!(count, 1);
    assert_eq!(lo, f64::NEG_INFINITY);
    assert_eq!(hi, f64::INFINITY);
}

#[test]
fn test_arc_intervals_path_missing_the_wedge_is_empty() {
    let count = arc_intervals(-3.0, -1.0, 1.0, 0.0, PI / 4.0, PI / 4.0).0;
    assert_eq!(count, 0);
}

#[test]
fn test_contact_outside_the_arc_yields_to_the_next_one() {
    // A ball crossing a ring torus meets the arc on the far side from the inside.
    let (r, D) = snooker_corner();
    let p0 = [r + D + 0.05, 0.0, 0.0];
    let v = [-10.0, 0.0, 0.0];
    let (arc_start, arc_span) = (0.75 * PI, PI / 2.0);

    let phantom = parabola_torus_contact_time(&p0, &v, G, r, D, 0.0, FULL_RING).unwrap();
    let t = parabola_torus_contact_time(&p0, &v, G, r, D, arc_start, arc_span).unwrap();

    assert!((phantom - 0.005).abs() <= 1e-6, "phantom {phantom:e}");
    assert!(phantom < t && t < f64::INFINITY);
    assert!(residual(t, &p0, &v, r, D).abs() <= 1e-12);
    let x = p0[0] + v[0] * t;
    assert!(-r < x && x < 0.0);
}

// ---------------------------------------------------------------------------
// Quirks: numba semantics (expected values from pooltool 0.6.0)
// ---------------------------------------------------------------------------

const R: f64 = 0.02095;
const DD: f64 = 0.029575;
const INF: f64 = f64::INFINITY;

#[test]
fn quirk_windows_divide_by_g_and_raise_zero_division() {
    // Inside the bounding cylinder, `/ g` runs: numba raises, it does not return inf.
    let e = torus_contact_windows(0.03, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, R, DD).unwrap_err();
    assert_eq!(e.python_name(), "ZeroDivisionError");
    let e = parabola_torus_contact_time(
        &[0.1, 0.0, 0.0],
        &[-1.0, 0.0, 0.0],
        0.0,
        R,
        DD,
        0.0,
        FULL_RING,
    )
    .unwrap_err();
    assert_eq!(e.python_name(), "ZeroDivisionError");
    // Outside the cylinder the function returns before dividing: no error.
    let got = torus_contact_windows(0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, R, DD).unwrap();
    assert_eq!(got, (0, INF, INF, INF, INF));
}

#[test]
fn quirk_nan_inputs_follow_numba_max_and_min() {
    // `max(a, nan)` keeps `a` and `min(a, nan)` keeps `a`: the later argument wins
    // only on a strict comparison, so a NaN `tc1`/`tc2` does not poison the window.
    let got = torus_contact_windows(f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0, G, R, DD).unwrap();
    assert_eq!(got, (1, 0.0, 0.07765025223245257, INF, INF));
    let got = torus_contact_windows(0.03, 0.0, 0.0, 1.0, 0.0, f64::NAN, G, R, DD).unwrap();
    assert_eq!(got, (0, INF, INF, INF, INF));
    let got = torus_contact_windows(0.03, 0.0, 0.0, 1.0, 0.0, 0.0, f64::NAN, R, DD).unwrap();
    assert_eq!(got, (0, INF, INF, INF, INF));
    assert_eq!(
        arc_intervals(0.1, 0.0, -1.0, 0.0, f64::NAN, 1.0),
        (0, INF, INF, INF, INF)
    );
    let p0 = [f64::NAN, 0.0, 0.0];
    let v = [-1.0, 0.0, 0.0];
    assert_eq!(
        parabola_torus_contact_time(&p0, &v, G, R, DD, 0.0, FULL_RING).unwrap(),
        INF
    );
}

#[test]
fn quirk_arc_intervals_degenerate_spans() {
    // A zero span is a degenerate wedge that a path along its ray still occupies.
    assert_eq!(
        arc_intervals(0.1, 0.0, -1.0, 0.0, 0.0, 0.0),
        (1, f64::NEG_INFINITY, INF, INF, INF)
    );
    // A negative span is not rejected: it is a wedge clockwise of the start ray.
    assert_eq!(
        arc_intervals(0.1, 0.0, -1.0, 0.0, 0.0, -1.0),
        (1, 0.10000000000000002, INF, INF, INF)
    );
    // A wide arc whose complement the path never enters is the whole line.
    let got = arc_intervals(0.1, 0.0, -1.0, 0.0, 0.0, 4.0);
    let want = (2, f64::NEG_INFINITY, 0.1, 0.10000000000000002, INF);
    if REFERENCE_PLATFORM {
        assert_eq!(got, want);
    } else {
        // The path touches the complement of the arc for one ulp of time
        // (`0.1` against `0.10000000000000002`): whether that sliver is
        // empty depends on the last bit of `sin`/`cos` of the end ray, so the
        // whole line is the other valid answer (CONTRACT.md 5.6).
        assert!(
            Tol::Unit.accepts(want.3, want.2),
            "the sliver is not one ulp"
        );
        assert!(
            got == want || got == (1, f64::NEG_INFINITY, INF, INF, INF),
            "{got:?}"
        );
    }
    // A motionless path is on the arc for all time or never.
    assert_eq!(
        arc_intervals(0.1, 0.1, 0.0, 0.0, 0.0, 1.5),
        (1, f64::NEG_INFINITY, INF, INF, INF)
    );
    assert_eq!(
        arc_intervals(0.1, 0.1, 0.0, 0.0, 0.0, 5.0),
        (1, f64::NEG_INFINITY, INF, INF, INF)
    );
}

#[test]
fn quirk_drop_on_the_axis_uses_the_c_floor() {
    // rho = 0 at t_k: `c` is floored at C_FLOOR instead of dividing by zero.
    let got = parabola_torus_contact_time(
        &[0.0, 0.0, 0.1],
        &[0.0, 0.0, -1.0],
        G,
        R,
        DD,
        0.0,
        FULL_RING,
    )
    .unwrap();
    assert_eq!(got, 0.06092064877863447);
}
