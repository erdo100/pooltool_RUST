//! Work package C04: physics utils, ball evolution, position polynomial.
//!
//! * the fixture tables `fixtures/unit/physics/*.json` and
//!   `fixtures/unit/detect/ball_position_polynomial.json`, every case, class `Unit`
//!   (CONTRACT.md 5.6);
//! * `tests/physics/test_utils.py` and `tests/physics/evolve/test_airborne.py` of
//!   upstream, case by case;
//! * a unit test for every quirk of the three ported files.

#![allow(non_snake_case)]
#![allow(clippy::type_complexity)]

use pooltool::constants;
use pooltool::error::{Error, Result};
use pooltool::evolution::event_based::detect::ball_position_polynomial::ball_position_polynomial;
use pooltool::physics::evolve::{
    _evolve_airborne_state, _evolve_perpendicular_spin_component, _evolve_perpendicular_spin_state,
    _evolve_roll_state, _evolve_slide_state, evolve_ball_motion,
};
use pooltool::physics::utils::{
    final_ball_motion_state, get_airborne_time, get_ball_energy, get_roll_time, get_slide_time,
    get_spin_time, get_u_vec, on_table, rel_velocity, surface_velocity, surface_velocity_vw,
    tangent_surface_velocity, tangent_surface_velocity_vw, tip_center_offset, tip_contact_offset,
};
use pooltool::testkit::fixtures::{
    Value, check_outcome, f64_of, f64s, i64_of, load_table, mat3, run_table, vec3,
};
use pooltool::testkit::tol::{Tol, assert_f64, check_slice};

type Rvw = [[f64; 3]; 3];

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn check_vec(actual: &[f64], out: &Value, what: &str) -> std::result::Result<(), String> {
    check_slice(actual, &f64s(out), Tol::Unit, what)
}

fn check_rvw(actual: &Rvw, out: &Value) -> std::result::Result<(), String> {
    check_rvw_with(actual, out, Tol::Unit)
}

/// `evolve_*` carry a position or velocity through `sin`, `cos` and products
/// with the time: class `Chain` (CONTRACT.md 5.6).
fn check_rvw_chain(actual: &Rvw, out: &Value) -> std::result::Result<(), String> {
    check_rvw_with(actual, out, Tol::Chain)
}

fn check_rvw_with(actual: &Rvw, out: &Value, tol: Tol) -> std::result::Result<(), String> {
    let expected = mat3(out);
    for row in 0..3 {
        check_slice(&actual[row], &expected[row], tol, &format!("row {row}"))?;
    }
    Ok(())
}

fn check_scalar(actual: f64, out: &Value) -> std::result::Result<(), String> {
    let expected = f64_of(out);
    if Tol::Unit.accepts(actual, expected) {
        Ok(())
    } else {
        Err(format!(
            "got {actual:e} ({:#018x}), expected {expected:e} ({:#018x})",
            actual.to_bits(),
            expected.to_bits()
        ))
    }
}

fn vec2(v: &Value) -> [f64; 2] {
    let x = f64s(v);
    [x[0], x[1]]
}

/// `np.isclose(a, b)`: `|a - b| <= atol + rtol * |b|` with rtol 1e-5, atol 1e-8.
fn isclose(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 + 1e-5 * b.abs()
}

fn allclose3(a: &[f64; 3], b: &[f64; 3], atol: f64) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (x - y).abs() <= atol + 1e-5 * y.abs())
}

fn norm(v: &[f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn dot(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ---------------------------------------------------------------------------
// fixture tables: physics/utils.py
// ---------------------------------------------------------------------------

#[test]
fn fixture_surface_velocity_vw() {
    let t = load_table("unit/physics/surface_velocity_vw.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = surface_velocity_vw(
            &vec3(&i["v"]),
            &vec3(&i["w"]),
            &vec3(&i["d"]),
            f64_of(&i["R"]),
        );
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_surface_velocity() {
    let t = load_table("unit/physics/surface_velocity.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = surface_velocity(&mat3(&i["rvw"]), &vec3(&i["d"]), f64_of(&i["R"]));
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_tangent_surface_velocity_vw() {
    let t = load_table("unit/physics/tangent_surface_velocity_vw.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = tangent_surface_velocity_vw(
            &vec3(&i["v"]),
            &vec3(&i["w"]),
            &vec3(&i["d"]),
            f64_of(&i["R"]),
        );
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_tangent_surface_velocity() {
    let t = load_table("unit/physics/tangent_surface_velocity.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = tangent_surface_velocity(&mat3(&i["rvw"]), &vec3(&i["d"]), f64_of(&i["R"]));
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_rel_velocity() {
    let t = load_table("unit/physics/rel_velocity.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = rel_velocity(&mat3(&i["rvw"]), f64_of(&i["R"]));
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_get_u_vec() {
    let t = load_table("unit/physics/get_u_vec.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_u_vec(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["phi"]),
            i64_of(&i["s"]),
        );
        check_outcome(case, Ok(r), |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_on_table() {
    let t = load_table("unit/physics/on_table.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = on_table(&mat3(&i["rvw"]), f64_of(&i["R"]));
        check_outcome(case, Ok(r), |v, out| {
            if Some(*v) == out.as_bool() {
                Ok(())
            } else {
                Err(format!("got {v}, expected {out}"))
            }
        })
    });
}

#[test]
fn fixture_final_ball_motion_state() {
    let t = load_table("unit/physics/final_ball_motion_state.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = final_ball_motion_state(&mat3(&i["rvw"]), f64_of(&i["R"]));
        check_outcome(case, Ok(r), |v, out| {
            if *v == i64_of(out) {
                Ok(())
            } else {
                Err(format!("got {v}, expected {out}"))
            }
        })
    });
}

#[test]
fn fixture_get_airborne_time() {
    let t = load_table("unit/physics/get_airborne_time.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_airborne_time(&mat3(&i["rvw"]), f64_of(&i["R"]), f64_of(&i["g"]));
        check_outcome(case, Ok(r), |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_get_slide_time() {
    let t = load_table("unit/physics/get_slide_time.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_slide_time(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["u_s"]),
            f64_of(&i["g"]),
        );
        check_outcome(case, r, |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_get_roll_time() {
    let t = load_table("unit/physics/get_roll_time.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_roll_time(&mat3(&i["rvw"]), f64_of(&i["u_r"]), f64_of(&i["g"]));
        check_outcome(case, r, |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_get_spin_time() {
    let t = load_table("unit/physics/get_spin_time.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_spin_time(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["g"]),
        );
        check_outcome(case, r, |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_get_ball_energy() {
    let t = load_table("unit/physics/get_ball_energy.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = get_ball_energy(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["m"]),
            f64_of(&i["g"]),
        );
        check_outcome(case, Ok(r), |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_tip_contact_offset() {
    let t = load_table("unit/physics/tip_contact_offset.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = tip_contact_offset(
            &vec2(&i["cue_center_offset"]),
            f64_of(&i["tip_radius"]),
            f64_of(&i["ball_radius"]),
        );
        check_outcome(case, r, |v, out| check_vec(v, out, "out"))
    });
}

#[test]
fn fixture_tip_center_offset() {
    let t = load_table("unit/physics/tip_center_offset.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = tip_center_offset(
            &vec2(&i["tip_center_offset"]),
            f64_of(&i["tip_radius"]),
            f64_of(&i["ball_radius"]),
        );
        check_outcome(case, r, |v, out| check_vec(v, out, "out"))
    });
}

// ---------------------------------------------------------------------------
// fixture tables: physics/evolve
// ---------------------------------------------------------------------------

#[test]
fn fixture_evolve_ball_motion() {
    let t = load_table("unit/physics/evolve_ball_motion.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = evolve_ball_motion(
            i64_of(&i["state"]),
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["m"]),
            f64_of(&i["u_s"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["u_r"]),
            f64_of(&i["g"]),
            f64_of(&i["t"]),
        );
        check_outcome(case, r, |(rvw, state), out| {
            check_rvw_chain(rvw, &out[0])?;
            if *state == i64_of(&out[1]) {
                Ok(())
            } else {
                Err(format!("state {state}, expected {}", out[1]))
            }
        })
    });
}

#[test]
fn fixture_evolve_slide_state() {
    let t = load_table("unit/physics/evolve_slide_state.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = _evolve_slide_state(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["m"]),
            f64_of(&i["u_s"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["g"]),
            f64_of(&i["t"]),
        );
        check_outcome(case, r, check_rvw_chain)
    });
}

#[test]
fn fixture_evolve_roll_state() {
    let t = load_table("unit/physics/evolve_roll_state.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = _evolve_roll_state(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["u_r"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["g"]),
            f64_of(&i["t"]),
        );
        check_outcome(case, r, check_rvw_chain)
    });
}

#[test]
fn fixture_evolve_perpendicular_spin_component() {
    let t = load_table("unit/physics/evolve_perpendicular_spin_component.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = _evolve_perpendicular_spin_component(
            f64_of(&i["wz"]),
            f64_of(&i["R"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["g"]),
            f64_of(&i["t"]),
        );
        check_outcome(case, r, |v, out| check_scalar(*v, out))
    });
}

#[test]
fn fixture_evolve_perpendicular_spin_state() {
    let t = load_table("unit/physics/evolve_perpendicular_spin_state.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = _evolve_perpendicular_spin_state(
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["u_sp"]),
            f64_of(&i["g"]),
            f64_of(&i["t"]),
        );
        check_outcome(case, r, check_rvw_chain)
    });
}

#[test]
fn fixture_evolve_airborne_state() {
    let t = load_table("unit/physics/evolve_airborne_state.json");
    run_table(&t, |case| {
        let i = &case.input;
        let r = _evolve_airborne_state(&mat3(&i["rvw"]), f64_of(&i["g"]), f64_of(&i["t"]));
        check_outcome(case, Ok(r), check_rvw_chain)
    });
}

// ---------------------------------------------------------------------------
// fixture table: detect/ball_position_polynomial.py
// ---------------------------------------------------------------------------

#[test]
fn fixture_ball_position_polynomial() {
    let t = load_table("unit/detect/ball_position_polynomial.json");
    assert_eq!(t.cases.iter().filter(|c| c.error.is_some()).count(), 1);
    run_table(&t, |case| {
        let i = &case.input;
        let r = ball_position_polynomial(
            i64_of(&i["s"]),
            &mat3(&i["rvw"]),
            f64_of(&i["R"]),
            f64_of(&i["u_r"]),
            f64_of(&i["u_s"]),
            f64_of(&i["g"]),
        );
        check_outcome(case, r, check_rvw)
    });
}

// ---------------------------------------------------------------------------
// tests/physics/test_utils.py
// ---------------------------------------------------------------------------

const R_UPSTREAM: f64 = 0.05715;

fn rvw_of(r: [f64; 3], v: [f64; 3], w: [f64; 3]) -> Rvw {
    [r, v, w]
}

#[test]
fn test_surface_velocity_no_angular_velocity() {
    let v = [1.0, 2.0, 3.0];
    let rvw = rvw_of([0.0; 3], v, [0.0; 3]);
    let unit_direction = [1.0, 0.0, 0.0];

    let v_surface = surface_velocity(&rvw, &unit_direction, R_UPSTREAM);
    // with no angular velocity, v_surface should equal v
    assert!(allclose3(&v_surface, &v, 1e-6));
}

#[test]
fn test_surface_velocity_no_linear_velocity() {
    let w = [1.0, 2.0, 3.0];
    let rvw = rvw_of([0.0; 3], [0.0; 3], w);
    let unit_direction = [1.0, 0.0, 0.0];
    let wd = dot(&w, &unit_direction);
    let w_tangent: [f64; 3] = std::array::from_fn(|i| w[i] - wd * unit_direction[i]);

    let v_surface = surface_velocity(&rvw, &unit_direction, R_UPSTREAM);
    let s_surface = norm(&v_surface);
    let s_surface_expected = norm(&w_tangent) * R_UPSTREAM;
    // surface speed equals magnitude of tangential angular velocity times radius
    assert!(
        (s_surface - s_surface_expected).abs() <= 1e-6 + 1e-5 * s_surface_expected.abs(),
        "{s_surface} vs {s_surface_expected}"
    );
}

#[test]
fn test_tangent_surface_velocity_no_angular_velocity() {
    let v = [1.0, 2.0, 3.0];
    let rvw = rvw_of([0.0; 3], v, [0.0; 3]);
    let unit_direction = [1.0, 0.0, 0.0];
    let vd = dot(&v, &unit_direction);
    let v_tangent: [f64; 3] = std::array::from_fn(|i| v[i] - vd * unit_direction[i]);

    let v_surface_tangent = tangent_surface_velocity(&rvw, &unit_direction, R_UPSTREAM);
    // with no angular velocity, tangent surface velocity equals velocity tangent to unit
    assert!(allclose3(&v_surface_tangent, &v_tangent, 1e-6));
}

#[test]
fn test_tangent_surface_velocity_no_linear_velocity() {
    let w = [1.0, 2.0, 3.0];
    let rvw = rvw_of([0.0; 3], [0.0; 3], w);
    let unit_direction = [1.0, 0.0, 0.0];
    let wd = dot(&w, &unit_direction);
    let w_tangent: [f64; 3] = std::array::from_fn(|i| w[i] - wd * unit_direction[i]);

    let v_surface = tangent_surface_velocity(&rvw, &unit_direction, R_UPSTREAM);
    let s_surface = norm(&v_surface);
    let s_surface_expected = norm(&w_tangent) * R_UPSTREAM;
    assert!(
        (s_surface - s_surface_expected).abs() <= 1e-6 + 1e-5 * s_surface_expected.abs(),
        "{s_surface} vs {s_surface_expected}"
    );
}

#[test]
fn test_smoke_test() {
    // (v, w, d, expected_surface, expected_tangent)
    let cases: [([f64; 3], [f64; 3], [f64; 3], [f64; 3], [f64; 3]); 7] = [
        // v -> +y, w -> +z, d -> +z
        (
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ),
        // v -> +y, w -> +z, d -> -z
        (
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ),
        // v -> +y, w -> +z, d -> +x
        (
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ),
        // v -> +y, w -> +z, d -> -x
        (
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ),
        // v -> +y, w -> +z, d -> -y
        (
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ),
        // v -> +y & +z, w -> +z, d -> -y
        (
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
        ),
        // v -> +y & +z, w -> +z, d -> -z
        (
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ),
    ];

    for (n, (v, w, d, expected_surface, expected_tangent)) in cases.iter().enumerate() {
        let rvw = rvw_of([0.0; 3], *v, *w);
        let v_surface = surface_velocity(&rvw, d, 1.0);
        assert!(
            v_surface
                .iter()
                .zip(expected_surface)
                .all(|(a, b)| isclose(*a, *b)),
            "case {n}: surface {v_surface:?}"
        );
        let v_tangent = tangent_surface_velocity(&rvw, d, 1.0);
        assert!(
            v_tangent
                .iter()
                .zip(expected_tangent)
                .all(|(a, b)| isclose(*a, *b)),
            "case {n}: tangent {v_tangent:?}"
        );
    }
}

#[test]
fn test_get_airborne_time() {
    // (rvw, R, g, expected)
    let cases: [(Rvw, f64, f64, f64); 4] = [
        // Zero gravity: no return to table.
        (
            rvw_of([0.0, 0.0, 1.1], [0.0; 3], [0.0; 3]),
            0.1,
            0.0,
            f64::INFINITY,
        ),
        // Drop from apex (v_z = 0): t = sqrt(2 * (z - R) / g).
        (
            rvw_of([0.0, 0.0, 1.1], [0.0; 3], [0.0; 3]),
            0.1,
            10.0,
            0.4472135955,
        ),
        // xy-velocity does not affect time-to-table.
        (
            rvw_of([0.0, 0.0, 1.1], [1.0, 1.0, 0.0], [0.0; 3]),
            0.1,
            10.0,
            0.4472135955,
        ),
        // Ball at z=R with downward velocity: already touching, t = 0.
        (
            rvw_of([0.0, 0.0, 0.1], [0.0, -1.0, 0.0], [0.0; 3]),
            0.1,
            10.0,
            0.0,
        ),
    ];
    for (n, (rvw, R, g, expected)) in cases.iter().enumerate() {
        let got = get_airborne_time(rvw, *R, *g);
        let ok = if expected.is_infinite() {
            got == *expected
        } else {
            isclose(got, *expected)
        };
        assert!(ok, "case {n}: got {got}, expected {expected}");
    }
}

const R_BALL: f64 = 0.028575;

fn rvw_z(z: f64, v: [f64; 3], w: [f64; 3]) -> Rvw {
    [[0.0, 0.0, z], v, w]
}

#[test]
fn test_final_ball_motion_state() {
    let eps = constants::EPS;
    let cases: [(&str, Rvw, i64); 11] = [
        (
            "below table is pocketed",
            rvw_z(-0.1, [0.0; 3], [0.0; 3]),
            constants::POCKETED,
        ),
        (
            "upward velocity is airborne",
            rvw_z(R_BALL, [1.0, 0.0, 0.5], [0.0; 3]),
            constants::AIRBORNE,
        ),
        (
            "downward velocity is airborne",
            rvw_z(R_BALL, [0.0, 0.0, -0.5], [0.0; 3]),
            constants::AIRBORNE,
        ),
        (
            "above the table is airborne",
            rvw_z(2.0 * R_BALL, [0.0; 3], [0.0; 3]),
            constants::AIRBORNE,
        ),
        (
            "translation without rotation slides",
            rvw_z(R_BALL, [1.0, 0.0, 0.0], [0.0; 3]),
            constants::SLIDING,
        ),
        (
            "rotation without translation slides",
            rvw_z(R_BALL, [0.0; 3], [0.0, 5.0, 0.0]),
            constants::SLIDING,
        ),
        (
            "matched rotation rolls",
            rvw_z(R_BALL, [1.0, 0.0, 0.0], [0.0, 1.0 / R_BALL, 0.0]),
            constants::ROLLING,
        ),
        (
            "matched rotation with vertical spin rolls",
            rvw_z(R_BALL, [1.0, 0.0, 0.0], [0.0, 1.0 / R_BALL, 3.0]),
            constants::ROLLING,
        ),
        (
            "vertical spin alone spins",
            rvw_z(R_BALL, [0.0; 3], [0.0, 0.0, 3.0]),
            constants::SPINNING,
        ),
        (
            "no motion is stationary",
            rvw_z(R_BALL, [0.0; 3], [0.0; 3]),
            constants::STATIONARY,
        ),
        (
            "sub-EPS motion is stationary",
            rvw_z(R_BALL, [eps / 2.0, 0.0, 0.0], [0.0, 0.0, eps / 2.0]),
            constants::STATIONARY,
        ),
    ];
    for (name, rvw, expected) in cases {
        assert_eq!(final_ball_motion_state(&rvw, R_BALL), expected, "{name}");
    }
}

// ---------------------------------------------------------------------------
// tests/physics/evolve/test_airborne.py
// ---------------------------------------------------------------------------

fn airborne_rvw0() -> Rvw {
    [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [0.1, 0.2, 0.3]]
}

/// `np.testing.assert_almost_equal(actual, desired)`: `|desired - actual| < 1.5e-7`.
fn almost_equal(actual: f64, desired: f64, decimal: i32) -> bool {
    (desired - actual).abs() < 1.5 * 10f64.powi(-decimal)
}

#[test]
fn test_xy_velocity_conserved() {
    // Test that the x- and y-components of the velocity remain unchanged as time evolves.
    let rvw0 = airborne_rvw0();
    let rvw = _evolve_airborne_state(&rvw0, 9.81, 1.0);
    assert!(
        almost_equal(rvw[1][0], rvw0[1][0], 7),
        "X velocity changed unexpectedly."
    );
    assert!(
        almost_equal(rvw[1][1], rvw0[1][1], 7),
        "Y velocity changed unexpectedly."
    );
}

#[test]
fn test_angular_velocity_conserved() {
    // Test that the angular velocity (w) is conserved as time evolves.
    let rvw0 = airborne_rvw0();
    let rvw = _evolve_airborne_state(&rvw0, 9.81, 2.0);
    for k in 0..3 {
        assert!(
            almost_equal(rvw[2][k], rvw0[2][k], 6),
            "Angular velocity changed unexpectedly."
        );
    }
}

#[test]
fn test_xy_displacement_linear() {
    // r_x(t) = r_x(0) + v_x(0)*t, r_y(t) = r_y(0) + v_y(0)*t
    let rvw0: Rvw = [[0.0, 0.0, 10.0], [3.0, 4.0, 5.0], [0.1, 0.2, 0.3]];
    for t in [0.0, 1.0, 2.0, 3.0] {
        let rvw = _evolve_airborne_state(&rvw0, 9.81, t);
        let expected_x = rvw0[0][0] + rvw0[1][0] * t;
        let expected_y = rvw0[0][1] + rvw0[1][1] * t;
        assert!(
            almost_equal(rvw[0][0], expected_x, 7),
            "X displacement not linear in time."
        );
        assert!(
            almost_equal(rvw[0][1], expected_y, 7),
            "Y displacement not linear in time."
        );
    }
}

#[test]
fn test_gravity_direction() {
    // v_z(t) = v_z(0) - g*t; r_z(t) = r_z(0) + v_z(0)*t - (1/2)*g*t^2
    let rvw0: Rvw = [[0.0, 0.0, 10.0], [3.0, 4.0, 5.0], [0.1, 0.2, 0.3]];
    let g = 9.81;
    let t = 1.0;
    let rvw_t = _evolve_airborne_state(&rvw0, g, t);
    let expected_z = rvw0[0][2] + rvw0[1][2] * t - 0.5 * g * t * t;
    let expected_vz = rvw0[1][2] - g * t;
    assert!(
        almost_equal(rvw_t[0][2], expected_z, 7),
        "Z displacement does not match gravity equation."
    );
    assert!(
        almost_equal(rvw_t[1][2], expected_vz, 7),
        "Z velocity does not match gravity equation."
    );
}

/// `np.polyfit(x, y, 2)`: least squares through the normal equations, solved by
/// Gaussian elimination with partial pivoting (the test only needs five decimals).
fn polyfit2(x: &[f64], y: &[f64]) -> [f64; 3] {
    let mut a = [[0.0f64; 4]; 3];
    for (xi, yi) in x.iter().zip(y) {
        let p = [xi * xi, *xi, 1.0];
        for r in 0..3 {
            for c in 0..3 {
                a[r][c] += p[r] * p[c];
            }
            a[r][3] += p[r] * yi;
        }
    }
    for col in 0..3 {
        let piv = (col..3)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        a.swap(col, piv);
        for r in (col + 1)..3 {
            let f = a[r][col] / a[col][col];
            for c in col..4 {
                a[r][c] -= f * a[col][c];
            }
        }
    }
    let mut sol = [0.0; 3];
    for r in (0..3).rev() {
        let mut s = a[r][3];
        for c in (r + 1)..3 {
            s -= a[r][c] * sol[c];
        }
        sol[r] = s / a[r][r];
    }
    sol
}

#[test]
fn test_z_displacement_parabolic() {
    // z(t) = z(0) + v_z(0)*t - (g/2)*t^2
    let rvw0: Rvw = [[0.0, 0.0, 10.0], [3.0, 4.0, 5.0], [0.1, 0.2, 0.3]];
    let g = 9.81;
    let times = [0.0, 1.0, 2.0, 3.0];
    let z_values: Vec<f64> = times
        .iter()
        .map(|&t| _evolve_airborne_state(&rvw0, g, t)[0][2])
        .collect();
    let coeffs = polyfit2(&times, &z_values);

    assert!(
        almost_equal(coeffs[0], -g / 2.0, 5),
        "a does not match -g/2: {}",
        coeffs[0]
    );
    assert!(
        almost_equal(coeffs[1], rvw0[1][2], 5),
        "b does not match initial v_z: {}",
        coeffs[1]
    );
    assert!(
        almost_equal(coeffs[2], rvw0[0][2], 5),
        "c does not match initial z: {}",
        coeffs[2]
    );
}

// ---------------------------------------------------------------------------
// quirks
// ---------------------------------------------------------------------------

// Q-Y6: get_airborne_time returns the larger real part of complex roots.
#[test]
fn quirk_get_airborne_time_complex_roots_return_the_real_part() {
    // z = R, v_z = 0 would touch at t = 0; lift the ball below R so the apex never
    // reaches the plane: -0.5 g t^2 + v_z t + (z - R) with z < R and small v_z has
    // complex roots, real part v_z / g.
    let rvw: Rvw = [[0.0, 0.0, 0.05], [0.0, 0.0, 1.0], [0.0; 3]];
    let (R, g) = (0.1, 10.0);
    let t = get_airborne_time(&rvw, R, g);
    assert_f64(
        t,
        1.0 / 10.0,
        Tol::Close {
            rtol: 1e-12,
            atol: 1e-12,
        },
        "real part",
    );
}

// Quadratic with g == 0 never returns to the plane.
#[test]
fn get_airborne_time_zero_gravity_is_infinite() {
    let rvw: Rvw = [[0.0, 0.0, 1.1], [0.0; 3], [0.0; 3]];
    assert_eq!(get_airborne_time(&rvw, 0.1, 0.0), f64::INFINITY);
}

// numba's np.sum starts at +0.0: a sum of negative zeros is +0.0, which shows in the
// sign of a zero component of the result.
#[test]
fn quirk_tangent_surface_velocity_numba_sum_starts_at_positive_zero() {
    let v = [-0.0, -0.0, -0.0];
    let w = [-0.0, -0.0, 0.0];
    let d = [1.0, 1.0, 1.0];
    // v . d = -0.0 per component; numba's sum gives +0.0, so v_t[0] = -0.0 - 0.0 * 1
    // = -0.0; the cross product's x component is -0.0 * 1 - 0.0 * 1 = -0.0.
    let r = tangent_surface_velocity_vw(&v, &w, &d, 1.0);
    assert!(r[0] == 0.0 && r[0].is_sign_negative(), "x = {:?}", r[0]);
}

// ZeroDivisionError: a scalar division by zero raises in numba.
#[test]
fn zero_division_in_times_and_offsets() {
    let rvw: Rvw = [[0.0, 0.0, R_BALL], [1.0, 0.0, 0.0], [0.0, 0.0, 5.0]];
    let is_zd = |r: Result<f64>| matches!(r, Err(Error::ZeroDivision(_)));
    assert!(is_zd(get_slide_time(&rvw, R_BALL, 0.2, 0.0)));
    assert!(is_zd(get_roll_time(&rvw, 0.01, 0.0)));
    assert!(is_zd(get_spin_time(&rvw, R_BALL, 0.01, 0.0)));
    // the early `inf` returns come first
    assert_eq!(
        get_slide_time(&rvw, R_BALL, 0.0, 0.0).unwrap(),
        f64::INFINITY
    );
    assert_eq!(get_roll_time(&rvw, 0.0, 0.0).unwrap(), f64::INFINITY);
    assert_eq!(
        get_spin_time(&rvw, R_BALL, 0.0, 0.0).unwrap(),
        f64::INFINITY
    );
    assert!(matches!(
        tip_contact_offset(&[0.1, 0.2], 0.01, 0.0),
        Err(Error::ZeroDivision(_))
    ));
    assert!(matches!(
        tip_center_offset(&[0.1, 0.2], 0.01, 0.0),
        Err(Error::ZeroDivision(_))
    ));
    assert_eq!(
        Error::ZeroDivision(String::new()).python_name(),
        "ZeroDivisionError"
    );
}

// Spin decay: ZeroDivisionError for a zero rate (u_sp or g zero) once the spin is
// above EPS, no error for a negligible spin or t == 0.
#[test]
fn quirk_perpendicular_spin_zero_rate_raises_only_past_the_early_returns() {
    assert!(matches!(
        _evolve_perpendicular_spin_component(1.0, R_BALL, 0.0, 9.81, 0.1),
        Err(Error::ZeroDivision(_))
    ));
    assert!(matches!(
        _evolve_perpendicular_spin_component(1.0, 0.0, 0.01, 9.81, 0.1),
        Err(Error::ZeroDivision(_))
    ));
    assert_eq!(
        _evolve_perpendicular_spin_component(1.0, R_BALL, 0.0, 9.81, 0.0).unwrap(),
        1.0
    );
    assert_eq!(
        _evolve_perpendicular_spin_component(constants::EPS / 2.0, R_BALL, 0.0, 9.81, 0.1).unwrap(),
        constants::EPS / 2.0
    );
}

// The spin never decays past zero, and decays towards zero from both sides.
#[test]
fn perpendicular_spin_stops_at_zero() {
    let (u_sp, g) = (0.01, 9.81);
    let alpha = 5.0 * u_sp * g / (2.0 * R_BALL);
    let t_stop = 2.0 / alpha;
    let pos = _evolve_perpendicular_spin_component(2.0, R_BALL, u_sp, g, 10.0 * t_stop).unwrap();
    let neg = _evolve_perpendicular_spin_component(-2.0, R_BALL, u_sp, g, 10.0 * t_stop).unwrap();
    assert!(pos.abs() < 1e-12 && neg.abs() < 1e-12, "{pos} {neg}");
    let half = _evolve_perpendicular_spin_component(2.0, R_BALL, u_sp, g, t_stop / 2.0).unwrap();
    assert!(isclose(half, 1.0), "{half}");
    let half = _evolve_perpendicular_spin_component(-2.0, R_BALL, u_sp, g, t_stop / 2.0).unwrap();
    assert!(isclose(half, -1.0), "{half}");
}

// evolve.py:56/66 uses `>=`: a ball evolved exactly to the transition time gets the
// NEXT state label, and a sliding ball evolved long enough passes through rolling and
// spinning within one call.
#[test]
fn quirk_evolve_ball_motion_transition_time_gives_the_next_label() {
    let (R, m, u_s, u_sp, u_r, g) = (R_BALL, 0.170097, 0.2, 0.0127, 0.01, 9.81);
    let sliding: Rvw = [[0.5, 0.5, R], [1.0, 0.0, 0.0], [0.0; 3]];

    let t_slide = get_slide_time(&sliding, R, u_s, g).unwrap();
    let (rvw, s) = evolve_ball_motion(
        constants::SLIDING,
        &sliding,
        R,
        m,
        u_s,
        u_sp,
        u_r,
        g,
        t_slide,
    )
    .unwrap();
    // exactly at the transition: rolling label (the rolling branch evolved by 0)
    assert_eq!(s, constants::ROLLING);
    assert_eq!(final_ball_motion_state(&rvw, R), constants::ROLLING);

    let (_, s) = evolve_ball_motion(
        constants::SLIDING,
        &sliding,
        R,
        m,
        u_s,
        u_sp,
        u_r,
        g,
        t_slide * (1.0 - 1e-9),
    )
    .unwrap();
    assert_eq!(s, constants::SLIDING);

    // far past every transition: stationary in one call
    let (rvw, s) = evolve_ball_motion(
        constants::SLIDING,
        &sliding,
        R,
        m,
        u_s,
        u_sp,
        u_r,
        g,
        1000.0,
    )
    .unwrap();
    assert_eq!(s, constants::STATIONARY);
    assert_eq!(rvw[1], [0.0; 3]);
    assert_eq!(rvw[2][2], 0.0);
}

#[test]
fn evolve_ball_motion_returns_new_state_for_inactive_and_errors_for_unknown() {
    let rvw: Rvw = [[0.5, 0.5, R_BALL], [0.0; 3], [0.0; 3]];
    for s in [
        constants::STATIONARY,
        constants::POCKETED,
        constants::OFF_TABLE,
    ] {
        let (out, state) =
            evolve_ball_motion(s, &rvw, R_BALL, 0.17, 0.2, 0.01, 0.01, 9.81, 3.0).unwrap();
        assert_eq!(out, rvw);
        assert_eq!(state, s);
    }
    for s in [-1, 7, 99] {
        let err =
            evolve_ball_motion(s, &rvw, R_BALL, 0.17, 0.2, 0.01, 0.01, 9.81, 3.0).unwrap_err();
        assert_eq!(err.python_name(), "ValueError");
    }
}

// The input of the evolve helpers is never modified (upstream's helpers mutate their
// argument; `evolve_ball_motion` copies first for that reason).
#[test]
fn evolve_helpers_do_not_touch_their_input() {
    let rvw: Rvw = [[0.1, 0.2, R_BALL], [1.0, 0.5, 0.0], [0.3, -0.2, 40.0]];
    let before = rvw;
    let _ = _evolve_perpendicular_spin_state(&rvw, R_BALL, 0.01, 9.81, 0.5).unwrap();
    let _ = _evolve_roll_state(&rvw, R_BALL, 0.01, 0.01, 9.81, 0.5).unwrap();
    let _ = _evolve_slide_state(&rvw, R_BALL, 0.17, 0.2, 0.01, 9.81, 0.1).unwrap();
    let _ = _evolve_airborne_state(&rvw, 9.81, 0.1);
    assert_eq!(rvw, before);
}

// t == 0 returns the input unchanged in every helper.
#[test]
fn evolve_helpers_return_the_input_for_zero_time() {
    let rvw: Rvw = [[0.1, 0.2, R_BALL], [1.0, 0.5, 0.0], [0.3, -0.2, 40.0]];
    assert_eq!(
        _evolve_slide_state(&rvw, R_BALL, 0.17, 0.2, 0.01, 9.81, 0.0).unwrap(),
        rvw
    );
    assert_eq!(
        _evolve_roll_state(&rvw, R_BALL, 0.01, 0.01, 9.81, 0.0).unwrap(),
        rvw
    );
    assert_eq!(_evolve_airborne_state(&rvw, 9.81, 0.0), rvw);
    assert_eq!(
        _evolve_perpendicular_spin_state(&rvw, R_BALL, 0.01, 9.81, 0.0).unwrap(),
        rvw
    );
}

// A rolling ball without velocity has no direction: unit_vector of zero is NaN and
// the whole state becomes NaN (no ZeroDivisionError: the division is of an array).
#[test]
fn quirk_evolve_roll_state_of_a_resting_ball_is_nan() {
    let rvw: Rvw = [[0.1, 0.2, R_BALL], [0.0; 3], [0.0; 3]];
    let out = _evolve_roll_state(&rvw, R_BALL, 0.01, 0.01, 9.81, 0.5).unwrap();
    assert!(out[0].iter().all(|x| x.is_nan()));
    assert!(out[1].iter().all(|x| x.is_nan()));
    // w = rotation of a NaN vector, then w[2] replaced by the spin
    assert!(out[2][0].is_nan() && out[2][1].is_nan());
    assert_eq!(out[2][2], 0.0);
}

// Same for the polynomial: rolling with zero velocity, sliding without slip.
#[test]
fn quirk_ball_position_polynomial_zero_direction_is_nan() {
    let rvw: Rvw = [[0.1, 0.2, R_BALL], [0.0; 3], [0.0; 3]];
    let p = ball_position_polynomial(constants::ROLLING, &rvw, R_BALL, 0.01, 0.2, 9.81).unwrap();
    assert!(p[2].iter().all(|x| x.is_nan()));
    let p = ball_position_polynomial(constants::SLIDING, &rvw, R_BALL, 0.01, 0.2, 9.81).unwrap();
    assert!(p[2].iter().all(|x| x.is_nan()));
    assert_eq!(p[0], rvw[0]);
    assert_eq!(p[1], rvw[1]);
}

#[test]
fn quirk_ball_position_polynomial_unknown_state_message() {
    let rvw: Rvw = [[0.1, 0.2, R_BALL], [0.0; 3], [0.0; 3]];
    let err = ball_position_polynomial(7, &rvw, R_BALL, 0.01, 0.2, 9.81).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(err.message(), "'7' is an unknown motion state");
}

#[test]
fn ball_position_polynomial_airborne_is_half_gravity() {
    let rvw: Rvw = [[0.1, 0.2, 0.3], [1.0, 2.0, 3.0], [0.0; 3]];
    let p = ball_position_polynomial(constants::AIRBORNE, &rvw, R_BALL, 0.01, 0.2, 9.81).unwrap();
    assert_eq!(p[2], [0.0, 0.0, -4.905]);
}

// get_u_vec: rolling and a non-moving contact point give the x axis.
#[test]
fn get_u_vec_defaults_to_the_x_axis() {
    let rolling: Rvw = [
        [0.0, 0.0, R_BALL],
        [1.0, 0.0, 0.0],
        [0.0, 1.0 / R_BALL, 0.0],
    ];
    assert_eq!(
        get_u_vec(&rolling, R_BALL, 1.0, constants::ROLLING),
        [1.0, 0.0, 0.0]
    );
    let at_rest: Rvw = [[0.0, 0.0, R_BALL], [0.0; 3], [0.0; 3]];
    assert_eq!(
        get_u_vec(&at_rest, R_BALL, 1.0, constants::SLIDING),
        [1.0, 0.0, 0.0]
    );
}

// get_ball_energy: a ball at rest on the table has no energy, and the three terms add.
#[test]
fn get_ball_energy_terms() {
    let rest: Rvw = [[0.0, 0.0, R_BALL], [0.0; 3], [0.0; 3]];
    assert_eq!(get_ball_energy(&rest, R_BALL, 0.17, 9.81), 0.0);
    let moving: Rvw = [[0.0, 0.0, R_BALL + 0.1], [2.0, 0.0, 0.0], [0.0, 0.0, 10.0]];
    let e = get_ball_energy(&moving, R_BALL, 0.17, 9.81);
    let lke = 0.17 * 4.0 / 2.0;
    let rke = 0.4 * 0.17 * R_BALL * R_BALL * 100.0 / 2.0;
    let pe = 0.17 * 9.81 * 0.1;
    assert!((e - (lke + rke + pe)).abs() < 1e-12, "{e}");
}

// tip offsets are inverse to each other.
#[test]
fn tip_offsets_are_inverse() {
    let a = [0.3, -0.4];
    let c = tip_contact_offset(&a, 0.0125, 0.028575).unwrap();
    let back = tip_center_offset(&c, 0.0125, 0.028575).unwrap();
    assert!((back[0] - a[0]).abs() < 1e-15 && (back[1] - a[1]).abs() < 1e-15);
}

// on_table is an exact comparison.
#[test]
fn on_table_is_exact() {
    let rvw: Rvw = [[0.0, 0.0, R_BALL], [0.0; 3], [0.0; 3]];
    assert!(on_table(&rvw, R_BALL));
    assert!(!on_table(&rvw, R_BALL * (1.0 + f64::EPSILON)));
}
