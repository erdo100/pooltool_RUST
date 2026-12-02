//! Package G04: scene numerics (`ani/table_box.py` and the numerics of `ani/utils.py`).
//!
//! Ports `tests/ani/test_table_box.py` and `tests/ani/test_utils.py` case by case,
//! except `test_bounding_box_is_measured_without_a_window`, which needs
//! `TableRender.bounding_box()` (G09) and moves there. The kernels are checked
//! against the oracle's fixtures in `fixtures/g04/` (written by
//! `oracle/gen_g04.py`) with the tolerance classes of CONTRACT.md 5.6.

use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::table_box::TableBox;
use pooltool_gui::utils::{
    as_quaternion, get_list_of_vec3s_from_array, get_quat_from_vector, multiply_cw, normalize,
};

const R: f64 = 0.028575;

fn box_under_test() -> TableBox {
    TableBox::new(1.0, 2.0, -0.15, 1.15, -0.15, 2.15, 0.05, -0.7)
}

fn heights(positions: &[(f64, f64, f64)]) -> Vec<f64> {
    let xyz: Vec<[f64; 3]> = positions.iter().map(|&(x, y, z)| [x, y, z]).collect();
    box_under_test().surface_heights(&xyz, R)
}

/// `pytest.approx` with its default absolute tolerance of 1e-12 widened to 1e-9,
/// since the inputs are sums such as `R + 0.02` and not exact.
fn assert_approx(actual: &[f64], expected: &[f64]) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "length: {actual:?} vs {expected:?}"
    );
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= 1e-9, "{a} != {e} (all: {actual:?})");
    }
}

// ---------------------------------------------------------------- table_box

#[test]
fn contains_is_the_rail_outline() {
    let b = box_under_test();
    assert!(b.contains(0.5, 1.0));
    assert!(b.contains(-0.1, 2.1));
    assert!(!b.contains(-0.2, 1.0));
    assert!(!b.contains(0.5, 2.2));
}

#[test]
fn shadow_over_the_playing_surface_is_on_the_cloth_at_any_height() {
    let h = heights(&[(0.5, 1.0, R), (0.5, 1.0, R + 0.02), (0.5, 1.0, R + 0.5)]);
    assert_approx(&h, &[0.0, 0.0, 0.0]);
}

#[test]
fn shadow_follows_a_ball_dropping_into_a_pocket() {
    let h = heights(&[(0.5, 1.0, R - 0.03), (-0.03, -0.03, R - 0.03)]);
    assert_approx(&h, &[-0.03, -0.03]);
}

#[test]
fn shadow_over_the_rails_is_on_the_rail_top_when_the_ball_clears_it() {
    let b = box_under_test();
    let h = heights(&[(-0.1, 1.0, R + 0.05), (-0.1, 1.0, R + 0.3)]);
    assert_approx(&h, &[b.top, b.top]);
}

#[test]
fn shadow_beyond_the_rails_is_on_the_floor() {
    let b = box_under_test();
    let h = heights(&[(-0.2, 1.0, R + 0.3), (-0.2, 1.0, R - 0.7)]);
    assert_approx(&h, &[b.floor, b.floor]);
}

#[test]
fn surface_heights_of_no_balls_is_empty() {
    assert!(box_under_test().surface_heights(&[], R).is_empty());
}

#[test]
fn contains_is_inclusive_on_every_edge() {
    let b = box_under_test();
    assert!(b.contains(b.x_min, b.y_min));
    assert!(b.contains(b.x_max, b.y_max));
    assert!(!b.contains(f64::NAN, 1.0));
}

// ---------------------------------------------------------------- as_quaternion

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn rows3(v: &Value) -> Vec<[f64; 3]> {
    v.as_array()
        .expect("rows")
        .iter()
        .map(|r| {
            let a = r.as_array().expect("row");
            [f(&a[0]), f(&a[1]), f(&a[2])]
        })
        .collect()
}

fn vec_f64(v: &Value) -> Vec<f64> {
    v.as_array().expect("vector").iter().map(f).collect()
}

fn quats4(v: &Value) -> Vec<[f64; 4]> {
    v.as_array()
        .expect("quaternions")
        .iter()
        .map(|r| {
            let a = r.as_array().expect("quaternion");
            [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
        })
        .collect()
}

/// Every component of every quaternion under `tol`, with the case named on failure.
fn assert_quats(actual: &[[f64; 4]], expected: &[[f64; 4]], tol: Tol, what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: length");
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        for k in 0..4 {
            assert!(
                tol.accepts(a[k], e[k]),
                "{what}: row {i} component {k}: {} != {} ({})",
                a[k],
                e[k],
                tol.describe()
            );
        }
    }
}

#[test]
fn as_quaternion_starts_at_the_identity_and_stays_there_without_spin() {
    let w = vec![[0.0, 0.0, 0.0]; 5];
    let t: Vec<f64> = (0..5).map(|i| f64::from(i) * 0.1).collect();

    let quats = as_quaternion(&w, &t);

    assert_eq!(quats.len(), 5);
    assert!(quats.iter().all(|q| *q == [1.0, 0.0, 0.0, 0.0]));
}

#[test]
fn as_quaternion_accumulates_a_constant_spin_about_z() {
    let rate = std::f64::consts::PI;
    let w = vec![[0.0, 0.0, rate]; 11];
    let t: Vec<f64> = (0..11).map(|i| f64::from(i) * 0.1).collect();

    let quats = as_quaternion(&w, &t);

    for (q, ti) in quats.iter().zip(&t) {
        let half = 0.5 * rate * ti;
        let expected = [half.cos(), 0.0, 0.0, half.sin()];
        for k in 0..4 {
            assert!((q[k] - expected[k]).abs() <= 1e-9, "{q:?} vs {expected:?}");
        }
        let norm = q.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!((norm - 1.0).abs() <= 1e-12);
    }
}

#[test]
fn as_quaternion_of_no_states_is_empty() {
    assert!(as_quaternion(&[], &[]).is_empty());
}

#[test]
fn as_quaternion_copies_the_previous_orientation_on_zero_spin() {
    // A zero spin copies the previous row; the spin before it is not renormalized.
    // w[1] moves the orientation, w[2] is zero: row 2 copies row 1 exactly.
    let w = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 0.0, 0.0]];
    let t = [0.0, 0.2, 0.9];
    let quats = as_quaternion(&w, &t);
    assert_ne!(quats[1], [1.0, 0.0, 0.0, 0.0], "the spin in row 1 moves");
    assert_eq!(quats[2], quats[1]);
}

#[test]
fn as_quaternion_uses_the_spin_at_the_end_of_the_step() {
    // The step [t[0], t[1]] is driven by w[1], not w[0] (upstream order kept).
    let w = vec![[5.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let t = [0.0, 0.5];
    let quats = as_quaternion(&w, &t);
    let half: f64 = 0.5 * 1.0 * 0.5;
    assert!((quats[1][0] - half.cos()).abs() <= 1e-12);
    assert!((quats[1][3] - half.sin()).abs() <= 1e-12);
    assert!(quats[1][1].abs() <= 1e-12 && quats[1][2].abs() <= 1e-12);
}

#[test]
fn as_quaternion_matches_the_upstream_reference_implementation() {
    // tests/ani/test_utils.py::test_as_quaternion_matches_the_original_implementation:
    // the Panda3D Quat reference, single precision, checked at abs 1e-5 as upstream does.
    let fx = load_json("g04/as_quaternion_upstream_reference.json");
    let case = &fx["cases"][0];
    let w = rows3(&case["in"]["w"]);
    let t = vec_f64(&case["in"]["t"]);
    let reference = quats4(&case["out"]);
    let kernel_python = quats4(&case["kernel"]);

    let quats = as_quaternion(&w, &t);

    for (i, (q, r)) in quats.iter().zip(&reference).enumerate() {
        for k in 0..4 {
            assert!(
                (q[k] - r[k]).abs() <= 1e-5,
                "row {i} component {k}: {} vs reference {}",
                q[k],
                r[k]
            );
        }
    }
    // And the Python kernel itself, bit for bit (Unit).
    assert_quats(&quats, &kernel_python, Tol::Unit, "upstream trajectory");
}

#[test]
fn as_quaternion_histories_match_the_oracle_kernel() {
    // 50 continuized histories of short shots (fixtures/g04/as_quaternion_histories.json).
    let fx = load_json("g04/as_quaternion_histories.json");
    let cases = fx["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 50, "the oracle writes 50 histories");
    for (n, case) in cases.iter().enumerate() {
        let w = rows3(&case["in"]["w"]);
        let t = vec_f64(&case["in"]["t"]);
        let expected = quats4(&case["out"]);
        let quats = as_quaternion(&w, &t);
        assert_quats(&quats, &expected, Tol::Unit, &format!("history {n}"));
    }
}

#[test]
fn as_quaternion_histories_are_not_all_trivial() {
    // Guards the fixture itself: a history with no spin would test nothing.
    let fx = load_json("g04/as_quaternion_histories.json");
    let moving = fx["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .filter(|c| {
            rows3(&c["in"]["w"])
                .iter()
                .any(|r| r.iter().any(|x| *x != 0.0))
        })
        .count();
    assert!(moving >= 25, "only {moving} histories carry spin");
}

// ---------------------------------------------------------------- helpers

#[test]
fn get_list_of_vec3s_rounds_each_component_to_single_precision() {
    let array = [[0.1, -2.5, 1e-40]];
    let v = get_list_of_vec3s_from_array(&array);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].x, 0.1_f32);
    assert_eq!(v[0].y, -2.5_f32);
    assert_eq!(v[0].z, 1e-40_f64 as f32);
}

// ---------------------------------------------------------------- vector helpers

fn vec4_f64(v: &Value) -> [f64; 4] {
    let a = v.as_array().expect("vec4");
    [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
}

fn vec3_f64(v: &Value) -> [f64; 3] {
    let a = v.as_array().expect("vec3");
    [f(&a[0]), f(&a[1]), f(&a[2])]
}

/// The oracle's Panda3D results (single precision) against the port, GuiF32 class.
fn assert_f32_close(actual: &[f32], expected: &[Value], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: length");
    for (k, (a, e)) in actual.iter().zip(expected).enumerate() {
        let e = f(e);
        assert!(
            Tol::GuiF32.accepts(f64::from(*a), e),
            "{what}: component {k}: {a} != {e}"
        );
    }
}

#[test]
fn vector_helpers_match_panda3d() {
    let fx = load_json("g04/vector_helpers.json");
    let cases = fx["cases"].as_array().expect("cases");
    let mut checked = 0;
    for case in cases {
        let i = &case["in"];
        let out = case["out"].as_array().expect("out");
        match i["fn"].as_str().expect("fn") {
            "get_quat_from_vector" => {
                let got = get_quat_from_vector(
                    vec4_f64(&i["v"]),
                    i["normalize"].as_bool().expect("normalize"),
                );
                assert_f32_close(&got, out, &format!("get_quat_from_vector {i}"));
            }
            "normalize" => {
                let got = normalize(vec3_f64(&i["v"])).to_array();
                assert_f32_close(&got, out, &format!("normalize {i}"));
            }
            "multiply_cw" => {
                let got = multiply_cw(vec3_f64(&i["v"]), f(&i["c"])).to_array();
                assert_f32_close(&got, out, &format!("multiply_cw {i}"));
            }
            other => panic!("unknown helper {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, cases.len());
}

#[test]
fn normalize_of_a_vector_shorter_than_the_f32_range_is_zero() {
    // The squared length underflows to zero in f32: Panda zeroes the vector.
    assert_eq!(normalize([1e-23, 0.0, 0.0]).to_array(), [0.0, 0.0, 0.0]);
}

#[test]
fn normalize_of_a_small_vector_is_a_unit_vector() {
    let v = normalize([1e-5, 0.0, 0.0]).to_array();
    assert!((v[0] - 1.0).abs() <= 1e-6);
}

#[test]
fn get_quat_from_vector_without_normalize_keeps_the_components() {
    assert_eq!(
        get_quat_from_vector([3.0, 4.0, 0.0, 0.0], false),
        [3.0, 4.0, 0.0, 0.0]
    );
}
