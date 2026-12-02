//! Tests of work package C14: ball-ball resolvers.
//!
//! * The fixture tables of the oracle: `unit/resolve/ball_ball__*.json` (every model of the
//!   registry with `make_kiss`, `solve` and `resolve` on 80 random scenes each),
//!   `unit/resolve/{frictional_inelastic_resolve_ball_ball, ..._x_normal,
//!   frictionless_elastic_resolve_ball_ball, mathavan_collide_balls}.json`, and the tables of
//!   `oracle/gen_c14.py` (`fixtures/c14/`): hand-built edge scenes for the four models and the
//!   100 + 66 random scenes of the upstream `make_kiss` stress tests. Tolerance class `Unit`,
//!   `Iter` for everything that runs the Mathavan loop (CONTRACT.md 5.6).
//! * `tests/physics/resolve/ball_ball/{test_ball_ball, test_frictional_mathavan,
//!   test_make_kiss}.py` of upstream, case by case (same names, snake_case). The two stress tests
//!   draw their scenes from `np.random.default_rng(42)`; the generator replays that stream and
//!   the Rust tests replay the recorded scenes with the same assertions.
//! * A unit test for every quirk of the package.

#![allow(non_snake_case)]
#![allow(clippy::type_complexity)]

use pooltool::compat::numpy::{allclose, isclose, linspace};
use pooltool::constants::{self, MIN_DIST, MotionState};
use pooltool::error::Error;
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_ball::core::{
    BallBallCollisionStrategy, resolve_continually_touching,
};
use pooltool::physics::resolve::ball_ball::friction::{
    AlciatoreBallBallFriction, AverageBallBallFriction, BallBallFrictionModel,
    BallBallFrictionStrategy, ball_ball_friction_models,
};
use pooltool::physics::resolve::ball_ball::frictional_inelastic::{
    _resolve_ball_ball, _resolve_ball_ball_x_normal, FrictionalInelastic2D, FrictionalInelastic3D,
};
use pooltool::physics::resolve::ball_ball::frictional_mathavan::{
    _collide_balls, _collide_balls_capped, FrictionalMathavan, collide_balls,
};
use pooltool::physics::resolve::ball_ball::frictionless_elastic::{self, FrictionlessElastic};
use pooltool::physics::resolve::ball_ball::{BallBallStrategy, ball_ball_models};
use pooltool::physics::resolve::models::BallBallModel;
use pooltool::physics::utils::{get_slide_time, rel_velocity, tangent_surface_velocity};
use pooltool::ptmath::{cross, norm2d, norm3d, unit_vector};
use pooltool::testkit::fixtures::{
    Value, f64_of, f64s, i64_of, load_json, load_table, mat3, run_table, str_of, vec3,
};
use pooltool::testkit::tol::{Tol, check_slice};

type Vec3 = [f64; 3];
type Rvw = [[f64; 3]; 3];
type Check = std::result::Result<(), String>;

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn check_vec(actual: &[f64], expected: &[f64], tol: Tol, what: &str) -> Check {
    check_slice(actual, expected, tol, what)
}

fn check_rvw(actual: &Rvw, out: &Value, tol: Tol, what: &str) -> Check {
    let expected = mat3(out);
    for row in 0..3 {
        check_slice(
            &actual[row],
            &expected[row],
            tol,
            &format!("{what} row {row}"),
        )?;
    }
    Ok(())
}

fn params_of(p: &Value) -> BallParams {
    BallParams {
        m: f64_of(&p["m"]),
        R: f64_of(&p["R"]),
        u_s: f64_of(&p["u_s"]),
        u_r: f64_of(&p["u_r"]),
        u_sp_proportionality: f64_of(&p["u_sp_proportionality"]),
        u_b: f64_of(&p["u_b"]),
        e_b: f64_of(&p["e_b"]),
        e_t: f64_of(&p["e_t"]),
        e_c: f64_of(&p["e_c"]),
        f_c: f64_of(&p["f_c"]),
        g: f64_of(&p["g"]),
    }
}

/// A ball of a fixture: `{"id", "state": {"rvw", "s", "t"}, "params": {...}}`.
fn ball_of(v: &Value) -> Ball {
    let mut ball = Ball::new(str_of(&v["id"]));
    ball.params = params_of(&v["params"]);
    ball.state = BallState::new(
        mat3(&v["state"]["rvw"]),
        i64_of(&v["state"]["s"]) as MotionState,
        f64_of(&v["state"]["t"]),
    );
    ball
}

fn check_ball_out(ball: &Ball, out: &Value, tol: Tol, what: &str) -> Check {
    if ball.id != str_of(&out["id"]) {
        return Err(format!("{what}: id {} vs {}", ball.id, str_of(&out["id"])));
    }
    check_rvw(&ball.state.rvw, &out["state"]["rvw"], tol, what)?;
    if ball.state.s != i64_of(&out["state"]["s"]) {
        return Err(format!(
            "{what}: motion state {} vs {}",
            ball.state.s,
            i64_of(&out["state"]["s"])
        ));
    }
    check_slice(
        &[ball.state.t],
        &[f64_of(&out["state"]["t"])],
        Tol::Exact,
        &format!("{what} t"),
    )
}

/// The model of a table's `meta.model`: `{"friction": {...}, "num_iterations": n, "model": ..}`.
fn strategy_of(meta_model: &Value) -> BallBallStrategy {
    let model = BallBallModel::from_value(str_of(&meta_model["model"])).unwrap();
    let mut strategy = BallBallStrategy::default_for(model);
    let friction = &meta_model["friction"];
    let friction = if friction.is_null() {
        None
    } else {
        Some(match str_of(&friction["model"]) {
            "average" => BallBallFrictionStrategy::Average(AverageBallBallFriction),
            "alciatore" => BallBallFrictionStrategy::Alciatore(AlciatoreBallBallFriction {
                a: f64_of(&friction["a"]),
                b: f64_of(&friction["b"]),
                c: f64_of(&friction["c"]),
            }),
            other => panic!("unknown friction model {other}"),
        })
    };
    match &mut strategy {
        BallBallStrategy::FrictionlessElastic(_) => {}
        BallBallStrategy::FrictionalMathavan(s) => {
            s.friction = friction.unwrap();
            s.num_iterations = i64_of(&meta_model["num_iterations"]);
        }
        BallBallStrategy::FrictionalInelastic2D(s) => s.friction = friction.unwrap(),
        BallBallStrategy::FrictionalInelastic3D(s) => s.friction = friction.unwrap(),
    }
    strategy
}

/// Compare the outcome of one step with the table's `{"out": [ball1, ball2]}`,
/// `{"error": name}` or `{"skipped": reason}`.
fn check_step(
    step: &Value,
    outcome: pooltool::error::Result<(Ball, Ball)>,
    tol: Tol,
    what: &str,
) -> Check {
    if step.get("skipped").is_some() {
        return Ok(());
    }
    match (outcome, step.get("out"), step.get("error")) {
        (Ok((b1, b2)), Some(out), None) => {
            check_ball_out(&b1, &out[0], tol, &format!("{what} ball1"))?;
            check_ball_out(&b2, &out[1], tol, &format!("{what} ball2"))
        }
        (Err(e), None, Some(name)) if e.python_name() == str_of(name) => Ok(()),
        (Err(e), None, Some(name)) => Err(format!(
            "{what}: raised {} ({e}), expected {}",
            e.python_name(),
            str_of(name)
        )),
        (Ok(_), None, Some(name)) => Err(format!("{what}: returned, expected {}", str_of(name))),
        (Err(e), Some(_), _) => Err(format!(
            "{what}: raised {} ({e}), expected a result",
            e.python_name()
        )),
        _ => Err(format!("{what}: malformed case")),
    }
}

/// `ball_ball__<model>__<variant>.json` and the edge-case tables: `make_kiss`, `solve` (on the
/// raw input) and `resolve` (kiss, solve, continually touching) of every case.
fn run_ball_ball_table(rel: &str) {
    let doc = load_json(rel);
    let strategy = strategy_of(&doc["meta"]["model"]);
    let mathavan = matches!(strategy, BallBallStrategy::FrictionalMathavan(_));
    let solve_tol = if mathavan { Tol::Iter } else { Tol::Unit };
    let cases = doc["cases"].as_array().expect("cases");
    assert!(!cases.is_empty(), "{rel} has no cases");
    let mut failures = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let name = case.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let b1 = ball_of(&case["in"]["ball1"]);
        let b2 = ball_of(&case["in"]["ball2"]);

        let (mut k1, mut k2) = (b1.clone(), b2.clone());
        strategy.make_kiss(&mut k1, &mut k2);
        let mut results = vec![check_step(
            &case["make_kiss"],
            Ok((k1, k2)),
            Tol::Unit,
            "make_kiss",
        )];

        // A step marked `skipped` is not run at all: upstream never returns from it (Q-Y10).
        if case["solve"].get("skipped").is_none() {
            let (mut s1, mut s2) = (b1.clone(), b2.clone());
            let outcome = strategy.solve(&mut s1, &mut s2).map(|()| (s1, s2));
            results.push(check_step(&case["solve"], outcome, solve_tol, "solve"));
        }

        if case["resolve"].get("skipped").is_none() {
            let (mut r1, mut r2) = (b1.clone(), b2.clone());
            let outcome = strategy.resolve(&mut r1, &mut r2).map(|()| (r1, r2));
            results.push(check_step(&case["resolve"], outcome, solve_tol, "resolve"));
        }

        for r in results {
            if let Err(msg) = r {
                failures.push(format!("  case {index} {name}: {msg}"));
            }
        }
    }
    if !failures.is_empty() {
        let n = failures.len();
        failures.truncate(10);
        panic!(
            "{rel}: {n} failed checks in {} cases\n{}",
            cases.len(),
            failures.join("\n")
        );
    }
}

// ---------------------------------------------------------------------------
// fixture tables
// ---------------------------------------------------------------------------

#[test]
fn table_ball_ball_frictionless_elastic_default() {
    run_ball_ball_table("unit/resolve/ball_ball__frictionless_elastic__default.json");
}

#[test]
fn table_ball_ball_frictional_inelastic_2d_default() {
    run_ball_ball_table("unit/resolve/ball_ball__frictional_inelastic_2d__default.json");
}

#[test]
fn table_ball_ball_frictional_inelastic_2d_average_friction() {
    run_ball_ball_table("unit/resolve/ball_ball__frictional_inelastic_2d__average_friction.json");
}

#[test]
fn table_ball_ball_frictional_inelastic_3d_default() {
    run_ball_ball_table("unit/resolve/ball_ball__frictional_inelastic_3d__default.json");
}

#[test]
fn table_ball_ball_frictional_inelastic_3d_alciatore_a0p02_b0p2_c2() {
    run_ball_ball_table(
        "unit/resolve/ball_ball__frictional_inelastic_3d__alciatore_a0p02_b0p2_c2.json",
    );
}

#[test]
fn table_ball_ball_frictional_mathavan_default() {
    run_ball_ball_table("unit/resolve/ball_ball__frictional_mathavan__default.json");
}

#[test]
fn table_ball_ball_frictional_mathavan_average_friction_200_iterations() {
    run_ball_ball_table(
        "unit/resolve/ball_ball__frictional_mathavan__average_friction_200_iterations.json",
    );
}

#[test]
fn table_edge_cases_frictionless_elastic() {
    run_ball_ball_table("c14/ball_ball_edge_cases__frictionless_elastic.json");
}

#[test]
fn table_edge_cases_frictional_mathavan() {
    run_ball_ball_table("c14/ball_ball_edge_cases__frictional_mathavan.json");
}

#[test]
fn table_edge_cases_frictional_inelastic_2d() {
    run_ball_ball_table("c14/ball_ball_edge_cases__frictional_inelastic_2d.json");
}

#[test]
fn table_edge_cases_frictional_inelastic_3d() {
    run_ball_ball_table("c14/ball_ball_edge_cases__frictional_inelastic_3d.json");
}

#[test]
fn table_frictional_inelastic_resolve_ball_ball() {
    let table = load_table("unit/resolve/frictional_inelastic_resolve_ball_ball.json");
    run_table(&table, |case| {
        let i = &case.input;
        let outcome = _resolve_ball_ball(
            mat3(&i["rvw1"]),
            mat3(&i["rvw2"]),
            f64_of(&i["R"]),
            f64_of(&i["u_b"]),
            f64_of(&i["e_b"]),
        );
        match (outcome, &case.out, &case.error) {
            (Ok((a, b)), Some(out), None) => {
                check_rvw(&a, &out[0], Tol::Unit, "rvw1")?;
                check_rvw(&b, &out[1], Tol::Unit, "rvw2")
            }
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (o, _, _) => Err(format!(
                "outcome {:?} does not match the case",
                o.map(|_| ())
            )),
        }
    });
}

#[test]
fn table_frictional_inelastic_resolve_ball_ball_x_normal() {
    let table = load_table("unit/resolve/frictional_inelastic_resolve_ball_ball_x_normal.json");
    run_table(&table, |case| {
        let i = &case.input;
        let outcome = _resolve_ball_ball_x_normal(
            vec3(&i["v1"]),
            vec3(&i["w1"]),
            vec3(&i["v2"]),
            vec3(&i["w2"]),
            f64_of(&i["R"]),
            f64_of(&i["u_b"]),
            f64_of(&i["e_b"]),
        );
        match (outcome, &case.out, &case.error) {
            (Ok((v1, w1, v2, w2)), Some(out), None) => {
                check_vec(&v1, &f64s(&out[0]), Tol::Unit, "v1")?;
                check_vec(&w1, &f64s(&out[1]), Tol::Unit, "w1")?;
                check_vec(&v2, &f64s(&out[2]), Tol::Unit, "v2")?;
                check_vec(&w2, &f64s(&out[3]), Tol::Unit, "w2")
            }
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (o, _, _) => Err(format!(
                "outcome {:?} does not match the case",
                o.map(|_| ())
            )),
        }
    });
}

#[test]
fn table_frictionless_elastic_resolve_ball_ball() {
    let table = load_table("unit/resolve/frictionless_elastic_resolve_ball_ball.json");
    run_table(&table, |case| {
        let i = &case.input;
        let (a, b) = frictionless_elastic::_resolve_ball_ball(
            mat3(&i["rvw1"]),
            mat3(&i["rvw2"]),
            f64_of(&i["R"]),
        );
        let out = case.out.as_ref().ok_or("expected an error")?;
        check_rvw(&a, &out[0], Tol::Unit, "rvw1")?;
        check_rvw(&b, &out[1], Tol::Unit, "rvw2")
    });
}

#[test]
fn table_mathavan_collide_balls() {
    let table = load_table("unit/resolve/mathavan_collide_balls.json");
    run_table(&table, |case| {
        let i = &case.input;
        let delta_p = if i["deltaP"].is_null() {
            None
        } else {
            Some(f64_of(&i["deltaP"]))
        };
        let outcome = collide_balls(
            &mat3(&i["rvw1"]),
            &mat3(&i["rvw2"]),
            f64_of(&i["R"]),
            f64_of(&i["M"]),
            f64_of(&i["u_s1"]),
            f64_of(&i["u_s2"]),
            f64_of(&i["u_b"]),
            f64_of(&i["e_b"]),
            delta_p,
            i64_of(&i["N"]),
        );
        match (outcome, &case.out, &case.error) {
            (Ok((a, b)), Some(out), None) => {
                check_rvw(&a, &out[0], Tol::Iter, "rvw1")?;
                check_rvw(&b, &out[1], Tol::Iter, "rvw2")
            }
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (o, _, _) => Err(format!(
                "outcome {:?} does not match the case",
                o.map(|_| ())
            )),
        }
    });
}

// ---------------------------------------------------------------------------
// tests/physics/resolve/ball_ball/test_ball_ball.py
// ---------------------------------------------------------------------------

fn vector_from_magnitude_and_direction(magnitude: f64, angle_radians: f64) -> Vec3 {
    // `magnitude * np.array([cos, sin, 0.0])`
    [
        magnitude * angle_radians.cos(),
        magnitude * angle_radians.sin(),
        magnitude * 0.0,
    ]
}

fn velocity_from_speed_and_xy_direction(speed: f64, angle_radians: f64) -> Vec3 {
    vector_from_magnitude_and_direction(speed, angle_radians)
}

fn gearing_z_spin_for_incoming_ball(
    incoming_ball: &Ball,
    line_of_centers_angle_radians: f64,
) -> f64 {
    let unit_direction = vector_from_magnitude_and_direction(1.0, line_of_centers_angle_radians);
    let vel = incoming_ball.vel();
    let along =
        vel[0] * unit_direction[0] + vel[1] * unit_direction[1] + vel[2] * unit_direction[2];
    let perp: Vec3 = std::array::from_fn(|i| vel[i] - along * unit_direction[i]);
    let s_tangent = norm3d(&perp);
    -s_tangent / incoming_ball.params.R
}

fn ball_collision(line_of_centers_angle_radians: f64) -> (Ball, Ball) {
    let cb = Ball::create("cue", Some([0.0, 0.0]), None, BallParams::default());
    let offset_direction =
        vector_from_magnitude_and_direction(2.0 * cb.params.R, line_of_centers_angle_radians);
    let ob = Ball::create(
        "cue",
        Some([offset_direction[0], offset_direction[1]]),
        None,
        BallParams::default(),
    );
    assert_eq!(cb.params.m, ob.params.m, "Balls expected to be equal mass");
    (cb, ob)
}

fn head_on() -> (Ball, Ball) {
    let (mut cb, ob) = ball_collision(0.0);
    // Cue ball makes head-on collision with object ball at 1 m/s in +x direction
    cb.state.rvw[1] = [1.0, 0.0, 0.0];
    (cb, ob)
}

fn translating_head_on() -> (Ball, Ball) {
    let (mut cb, mut ob) = ball_collision(0.0);
    // Cue ball makes head-on collision with object ball at 1 m/s in +x direction
    // while both balls move together at 1 m/s in +y direction
    cb.state.rvw[1] = [1.0, 1.0, 0.0];
    ob.state.rvw[1] = [0.0, 1.0, 0.0];
    (cb, ob)
}

/// `model.resolve(cb_i, ob_i, inplace=False)`
fn resolve_copy(model: &dyn BallBallCollisionStrategy, cb: &Ball, ob: &Ball) -> (Ball, Ball) {
    let mut cb_f = cb.copy(false);
    let mut ob_f = ob.copy(false);
    model.resolve(&mut cb_f, &mut ob_f).unwrap();
    (cb_f, ob_f)
}

/// `np.sign`: `np.sign(0.0) = 0.0`.
fn np_sign(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x.signum() }
}

fn isclose_atol(a: f64, b: f64, atol: f64) -> bool {
    isclose(a, b, 1e-5, atol, false)
}

#[test]
fn test_head_on_zero_spin() {
    let (cb_i, ob_i) = head_on();
    let (cb_f, _ob_f) = resolve_copy(&FrictionlessElastic, &cb_i, &ob_i);

    // Since balls are of equal mass, final cue ball +x speed should not be positive
    assert!(cb_f.state.rvw[1][0] <= 0.0);
}

#[test]
fn test_head_on_zero_spin_inelastic() {
    let models: Vec<(&str, Box<dyn BallBallCollisionStrategy>)> = vec![
        (
            "FrictionalInelastic2D",
            Box::new(FrictionalInelastic2D::default()),
        ),
        (
            "FrictionalInelastic3D",
            Box::new(FrictionalInelastic3D::default()),
        ),
        (
            "FrictionalMathavan(1e6)",
            Box::new(FrictionalMathavan {
                num_iterations: 1_000_000,
                ..Default::default()
            }),
        ),
    ];
    for (name, model) in &models {
        for e_b in [0.5, 0.6, 0.7, 0.8, 0.9, 1.0] {
            let (mut cb_i, mut ob_i) = head_on();

            // Update coefficient of restitutions
            cb_i.params.e_b = e_b;
            ob_i.params.e_b = e_b;

            let (cb_f, ob_f) = resolve_copy(model.as_ref(), &cb_i, &ob_i);

            let approach: Vec3 = std::array::from_fn(|i| cb_i.vel()[i] - ob_i.vel()[i]);
            let separation: Vec3 = std::array::from_fn(|i| cb_f.vel()[i] - ob_f.vel()[i]);
            let v_approach = norm3d(&approach);
            let v_separation = norm3d(&separation);

            // coefficient of restitution definition
            let expected_v_separation = v_approach * e_b;

            assert!(
                isclose_atol(expected_v_separation, v_separation, 1e-10),
                "{name} e_b={e_b}: {expected_v_separation} vs {v_separation}"
            );

            // Object ball should have +x velocity
            assert!(ob_f.state.rvw[1][0] > 0.0, "{name} e_b={e_b}");

            if e_b == 1.0 {
                assert!(
                    isclose_atol(cb_f.state.rvw[1][0], 0.0, 1e-10),
                    "{name} e_b={e_b}"
                );
            } else {
                // Cue ball should have +x velocity, too (because of inelasticity)
                assert!(cb_f.state.rvw[1][0] > 0.0, "{name} e_b={e_b}");
            }
        }
    }
}

fn default_models() -> Vec<(&'static str, Box<dyn BallBallCollisionStrategy>)> {
    vec![
        (
            "FrictionalInelastic2D",
            Box::new(FrictionalInelastic2D::default()),
        ),
        (
            "FrictionalInelastic3D",
            Box::new(FrictionalInelastic3D::default()),
        ),
        (
            "FrictionalMathavan",
            Box::new(FrictionalMathavan::default()),
        ),
    ]
}

#[test]
fn test_translating_head_on_zero_spin_inelastic() {
    for (name, model) in &default_models() {
        for e_b in [0.6, 0.8, 1.0] {
            let (mut cb_i, mut ob_i) = translating_head_on();

            // Update coefficient of restitutions
            cb_i.params.e_b = e_b;
            ob_i.params.e_b = e_b;

            let (cb_f, ob_f) = resolve_copy(model.as_ref(), &cb_i, &ob_i);

            // Balls should still be moving together in +y direction
            assert!(
                (cb_f.vel()[1] - ob_f.vel()[1]).abs() < 1e-10,
                "{name} e_b={e_b}"
            );
        }
    }
}

#[test]
fn test_head_on_z_spin() {
    for (name, model) in &default_models() {
        for cb_wz_i in [0.1, 1.0, 10.0, 100.0] {
            // Cue ball has positive z-spin (e.g. hitting right-hand-side of cue ball)
            let (mut cb_i, ob_i) = head_on();
            cb_i.state.rvw[2][2] = cb_wz_i;

            let (cb_f, ob_f) = resolve_copy(model.as_ref(), &cb_i, &ob_i);

            assert!(
                ob_f.state.rvw[1][1] > 0.0,
                "{name} {cb_wz_i}: Object ball should be thrown left"
            );

            let ob_wz_f = ob_f.state.rvw[2][2];
            // `np.sign(ob_wz_f) == -np.sign(cb_wz_i)`
            let opposing_zspin = np_sign(ob_wz_f) == -np_sign(cb_wz_i);
            assert!(
                opposing_zspin,
                "{name} {cb_wz_i}: Final OB z-spin should oppose initial CB z-spin"
            );

            let cb_wz_f = cb_f.state.rvw[2][2];
            assert!(
                cb_wz_f > 0.0,
                "{name} {cb_wz_i}: Spin direction shouldn't reverse"
            );
            assert!(cb_wz_f < cb_wz_i, "{name} {cb_wz_i}: Spin should decay");
        }
    }
}

/// `np.logspace(lo, hi, num)`: `10 ** linspace(lo, hi, num)`.
fn logspace(lo: f64, hi: f64, num: i64) -> Vec<f64> {
    linspace(lo, hi, num, true)
        .unwrap()
        .into_iter()
        .map(|x| 10f64.powf(x))
        .collect()
}

#[test]
fn test_gearing_z_spin() {
    let models: Vec<(&str, Box<dyn BallBallCollisionStrategy>)> = vec![
        (
            "FrictionalInelastic2D",
            Box::new(FrictionalInelastic2D::default()),
        ),
        (
            "FrictionalInelastic3D",
            Box::new(FrictionalInelastic3D::default()),
        ),
        (
            "FrictionalMathavan(1e5)",
            Box::new(FrictionalMathavan {
                num_iterations: 100_000,
                ..Default::default()
            }),
        ),
    ];
    let speeds = logspace(-1.0, 1.0, 4);
    let loc_angles = linspace(0.0, 2.0 * std::f64::consts::PI, 6, false).unwrap();
    let cut_angles = linspace(0.0, std::f64::consts::PI / 2.0, 6, false).unwrap();
    for (name, model) in &models {
        for &speed in &speeds {
            for &line_of_centers_angle_radians in &loc_angles {
                for &cut_angle_radians in &cut_angles {
                    // Ensure that a gearing collision causes no throw or induced spin.
                    let unit_normal =
                        vector_from_magnitude_and_direction(1.0, line_of_centers_angle_radians);
                    let (mut cb_i, ob_i) = ball_collision(line_of_centers_angle_radians);

                    cb_i.state.rvw[1] = velocity_from_speed_and_xy_direction(
                        speed,
                        line_of_centers_angle_radians + cut_angle_radians,
                    );
                    cb_i.state.rvw[2][2] =
                        gearing_z_spin_for_incoming_ball(&cb_i, line_of_centers_angle_radians);

                    // sanity check the initial conditions
                    let v_c =
                        tangent_surface_velocity(&cb_i.state.rvw, &unit_normal, cb_i.params.R);
                    assert!(
                        norm3d(&v_c) < 1e-10,
                        "Relative surface contact speed should be zero"
                    );

                    let (_cb_f, ob_f) = resolve_copy(model.as_ref(), &cb_i, &ob_i);

                    let c = cross(&ob_f.vel(), &unit_normal);
                    assert!(
                        allclose(&c, &[0.0; 3], 1e-5, 1e-3, false).unwrap(),
                        "{name} speed={speed} loc={line_of_centers_angle_radians} cut={cut_angle_radians}: \
                         Gearing english shouldn't cause throw"
                    );
                    assert!(
                        ob_f.avel()[2].abs() < 5e-3,
                        "{name} speed={speed} loc={line_of_centers_angle_radians} cut={cut_angle_radians}: \
                         Gearing english shouldn't cause induced side-spin"
                    );
                }
            }
        }
    }
}

#[test]
fn test_low_relative_surface_velocity() {
    let models: Vec<(&str, Box<dyn BallBallCollisionStrategy>)> = vec![
        (
            "FrictionalInelastic2D",
            Box::new(FrictionalInelastic2D::default()),
        ),
        (
            "FrictionalInelastic3D",
            Box::new(FrictionalInelastic3D::default()),
        ),
    ];
    let speeds = logspace(0.0, 1.0, 4);
    let loc_angles = linspace(0.0, 2.0 * std::f64::consts::PI, 6, false).unwrap();
    let cut_angles = linspace(0.0, std::f64::consts::PI / 2.0, 6, false).unwrap();
    let relative_surface_speeds = linspace(0.0, 0.05, 4, true).unwrap();
    for (name, model) in &models {
        for &speed in &speeds {
            for &line_of_centers_angle_radians in &loc_angles {
                for &cut_angle_radians in &cut_angles {
                    for &relative_surface_speed in &relative_surface_speeds {
                        // Collisions with a "small" relative surface velocity end with 0 relative
                        // surface velocity: the balls are gearing after the collision.
                        let unit_normal =
                            vector_from_magnitude_and_direction(1.0, line_of_centers_angle_radians);
                        let (mut cb_i, ob_i) = ball_collision(line_of_centers_angle_radians);

                        cb_i.state.rvw[1] = velocity_from_speed_and_xy_direction(
                            speed,
                            line_of_centers_angle_radians + cut_angle_radians,
                        );
                        cb_i.state.rvw[2][2] =
                            gearing_z_spin_for_incoming_ball(&cb_i, line_of_centers_angle_radians);
                        // from v = w * R -> w = v / R
                        cb_i.state.rvw[2][2] += relative_surface_speed / cb_i.params.R;

                        // sanity check the initial conditions
                        let v_c =
                            tangent_surface_velocity(&cb_i.state.rvw, &unit_normal, cb_i.params.R);
                        assert!(
                            (relative_surface_speed - norm3d(&v_c)).abs() < 1e-10,
                            "Relative surface contact speed should be {relative_surface_speed}"
                        );

                        let (cb_f, ob_f) = resolve_copy(model.as_ref(), &cb_i, &ob_i);

                        let cb_v_c_f =
                            tangent_surface_velocity(&cb_f.state.rvw, &unit_normal, cb_f.params.R);
                        let neg_normal = unit_normal.map(|x| -x);
                        let ob_v_c_f =
                            tangent_surface_velocity(&ob_f.state.rvw, &neg_normal, ob_f.params.R);
                        let diff: Vec3 = std::array::from_fn(|i| cb_v_c_f[i] - ob_v_c_f[i]);
                        assert!(
                            norm3d(&diff) < 1e-3,
                            "{name} speed={speed} loc={line_of_centers_angle_radians} \
                             cut={cut_angle_radians} rel={relative_surface_speed}: \
                             Final relative contact velocity should be zero"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn test_midair_collision_with_no_relative_velocity_stays_airborne() {
    // Two touching balls falling together are still airborne after being resolved. Their
    // relative velocity is zero, so the collision changes nothing but the spacing. The final
    // motion state must come from height as well as vertical velocity, or a ball at rest in
    // mid-air would be labeled sliding.
    assert_eq!(
        Ball::create("x", None, None, BallParams::default())
            .params
            .R,
        R
    );
    let mut bottom = Ball::create("1", Some([0.5, 0.5]), None, BallParams::default());
    bottom.state.rvw[0][2] = R + 0.3;
    bottom.state.s = constants::AIRBORNE;
    let mut top = Ball::create("cue", Some([0.51, 0.5]), None, BallParams::default());
    top.state.rvw[0][2] = bottom.state.rvw[0][2] + ((2.0 * R) * (2.0 * R) - 0.01 * 0.01).sqrt();
    top.state.s = constants::AIRBORNE;

    let (bottom_f, top_f) = resolve_copy(&FrictionalInelastic3D::default(), &bottom, &top);

    assert_eq!(bottom_f.state.s, constants::AIRBORNE);
    assert_eq!(top_f.state.s, constants::AIRBORNE);
}

// ---------------------------------------------------------------------------
// tests/physics/resolve/ball_ball/test_frictional_mathavan.py
// ---------------------------------------------------------------------------

#[test]
fn test_collide_balls() {
    // Reproduce results of Mathavan et al, 2014 - Tables 1 and 2
    let initial_conditions = [
        (1.539, 58.63, 33.83),
        (1.032, 39.31, 26.36),
        (1.364, 51.96, 40.52),
        (1.731, 65.94, 46.5),
        (0.942, 35.89, 18.05),
    ];
    let expected = [
        // Table 1       // Table 2
        (0.914, 0.831, 31.93, 32.20),
        (0.520, 0.599, 32.45, 25.07),
        (0.917, 0.676, 29.91, 38.62),
        (1.28, 0.780, 27.32, 44.38),
        (0.383, 0.579, 29.47, 17.15),
    ];
    let deg2rad = std::f64::consts::PI / 180.0;
    let rad2deg = 180.0 / std::f64::consts::PI;
    for ((cue_ball_velocity, topspin, cut_angle), (v_is_ex, v_js_ex, theta_i_ex, theta_j_ex)) in
        initial_conditions.into_iter().zip(expected)
    {
        let Rc = 0.02625;
        let M = 0.1406;
        let e_b = 0.89;
        let mu_s = 0.21;
        let mu_b = 0.05;
        let g = 9.81;
        // cue ball state:
        let r_i = [0.0; 3];
        let (c, s) = ((cut_angle * deg2rad).cos(), (cut_angle * deg2rad).sin());
        let v_i = [cue_ball_velocity * c, cue_ball_velocity * s, 0.0];
        let w_i = [-topspin * s, topspin * c, 0.0];
        // object ball state:
        let r_j: Vec3 = std::array::from_fn(|k| r_i[k] + 2.0 * Rc * [1.0, 0.0, 0.0][k]);
        let v_j = [0.0; 3];
        let w_j = [0.0; 3];
        // calc immediate post-collision state
        let (v_i1, w_i1, v_j1, w_j1) = _collide_balls(
            &r_i, &v_i, &w_i, &r_j, &v_j, &w_j, Rc, M, mu_s, mu_s, mu_b, e_b, None, 1000,
        )
        .unwrap();

        let calc_rolling_velocity = |v: &Vec3, w: &Vec3| -> Vec3 {
            let rvw: Rvw = [[0.0; 3], *v, *w];
            let u = rel_velocity(&rvw, Rc);
            let a: Vec3 = u.map(|x| -mu_s * g * x / norm3d(&u));
            let t = get_slide_time(&rvw, Rc, mu_s, g).unwrap();
            std::array::from_fn(|k| v[k] + a[k] * t)
        };

        let v_is = calc_rolling_velocity(&v_i1, &w_i1);
        let v_js = calc_rolling_velocity(&v_j1, &w_j1);
        let v_is_mag = norm2d(&v_is);
        let v_js_mag = norm2d(&v_js);
        assert!((v_is_mag - v_is_ex).abs() / v_is_ex.abs() < 1e-2);
        assert!((v_js_mag - v_js_ex).abs() / v_js_mag.abs() < 1e-2);

        let lambda_i = (v_is[1] / v_is[0]).atan() * rad2deg;
        let lambda_j = (v_js[1] / v_js[0]).atan() * rad2deg;
        let theta_i = (lambda_i - cut_angle).abs();
        let theta_j = (lambda_j - cut_angle).abs();
        assert!((theta_i - theta_i_ex).abs() / theta_i_ex.abs() < 1e-2);
        assert!((theta_j - theta_j_ex).abs() / theta_j_ex.abs() < 1e-2);
    }
}

// ---------------------------------------------------------------------------
// tests/physics/resolve/ball_ball/test_make_kiss.py
// ---------------------------------------------------------------------------

const R: f64 = 0.028575; // `BallParams.default().R`
const TARGET: f64 = 2.0 * R + MIN_DIST;
const Z_HAT: Vec3 = [0.0, 0.0, 1.0];

fn model() -> FrictionalInelastic3D {
    FrictionalInelastic3D::default()
}

fn make_ball(pos: Vec3, vel: Vec3, s: MotionState) -> Ball {
    let mut ball = Ball::new("cue");
    ball.state.rvw[0] = pos;
    ball.state.rvw[1] = vel;
    ball.state.s = s;
    ball
}

/// A stationary ball resting on the table at the origin.
fn resting_ball() -> Ball {
    make_ball([0.0, 0.0, R], [0.0; 3], constants::STATIONARY)
}

/// Place a ball at distance `2R - penetrance` from `other` along `direction`. Positive values
/// of `penetrance` overlap the balls; negative values separate them.
fn ball_offset_from(
    other: &Ball,
    direction: Vec3,
    penetrance: f64,
    vel: Vec3,
    s: MotionState,
) -> Ball {
    let norm = norm3d(&direction);
    let unit = direction.map(|x| x / norm);
    let pos: Vec3 =
        std::array::from_fn(|i| other.state.rvw[0][i] + (2.0 * R - penetrance) * unit[i]);
    make_ball(pos, vel, s)
}

fn separation(ball1: &Ball, ball2: &Ball) -> f64 {
    let d: Vec3 = std::array::from_fn(|i| ball1.state.rvw[0][i] - ball2.state.rvw[0][i]);
    norm3d(&d)
}

fn assert_kissing(ball1: &Ball, ball2: &Ball) {
    let sep = separation(ball1, ball2);
    assert!(
        (sep - TARGET).abs() <= 1e-12,
        "separation {sep:e} vs target {TARGET:e}"
    );
}

fn assert_on_table(ball: &Ball) {
    assert!(
        (ball.state.rvw[0][2] - R).abs() <= 1e-12,
        "z = {:e}, R = {R:e}",
        ball.state.rvw[0][2]
    );
}

fn assert_displaced_along_velocity(before: &Ball, after: &Ball) {
    let displacement: Vec3 =
        std::array::from_fn(|i| after.state.rvw[0][i] - before.state.rvw[0][i]);
    let c = cross(&displacement, &before.state.rvw[1]);
    assert!(
        allclose(&c, &[0.0; 3], 1e-5, 1e-10, false).unwrap(),
        "cross = {c:?}"
    );
}

/// The net displacement lies in the vertical plane containing the velocity.
fn assert_displaced_within_velocity_plane(before: &Ball, after: &Ball) {
    let v = before.state.rvw[1];
    let horizontal = [v[0], v[1], v[2] * 0.0];
    let hn = norm3d(&horizontal);
    let normal = cross(&horizontal.map(|x| x / hn), &Z_HAT);
    let displacement: Vec3 =
        std::array::from_fn(|i| after.state.rvw[0][i] - before.state.rvw[0][i]);
    let d = displacement[0] * normal[0] + displacement[1] * normal[1] + displacement[2] * normal[2];
    assert!(d.abs() <= 1e-12, "out of the velocity plane by {d:e}");
}

fn dot3(a: &Vec3, b: &Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn test_on_table_head_on() {
    // Two on-table balls: the mover is rewound along its velocity, the rester stays put.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 0.0],
        1e-7,
        [1.0, 0.0, 0.0],
        constants::SLIDING,
    );
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_eq!(ob.state.rvw[0], ob_before.state.rvw[0]);
    assert_displaced_along_velocity(&cb_before, &cb);
}

#[test]
fn test_airborne_descending_onto_resting_ball() {
    // A descending airborne ball is rewound up its own line; nothing needs lifting.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 1.0],
        1e-7,
        [2.0, 0.0, -2.0],
        constants::AIRBORNE,
    );
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert!(cb.state.rvw[0][2] > R);
    assert_eq!(ob.state.rvw[0], ob_before.state.rvw[0]);
    assert_displaced_along_velocity(&cb_before, &cb);
}

fn launching_ball_rewound_below_table_is_lifted(vel: Vec3) {
    // A just-launched ball is rewound downward, then lifted within its own velocity plane. The
    // rewind follows the velocity, and the lift slides along the sphere in the vertical plane of
    // that same velocity, so the net displacement from the original position lies in that plane.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(&ob, [-1.0, 0.0, 0.0], 1e-7, vel, constants::AIRBORNE);
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_eq!(ob.state.rvw[0], ob_before.state.rvw[0]);
    assert_displaced_within_velocity_plane(&cb_before, &cb);
}

#[test]
fn test_launching_ball_rewound_below_table_is_lifted_velocity_in_plane_of_centers() {
    launching_ball_rewound_below_table_is_lifted([1.0, 0.0, 0.5]);
}

#[test]
fn test_launching_ball_rewound_below_table_is_lifted_velocity_off_plane_of_centers() {
    launching_ball_rewound_below_table_is_lifted([0.3, 1.0, 1.0]);
}

fn fallback_restores_resting_ball_to_table(penetrance: f64) {
    // The fallback pushes along a tilted line of centers; the resting ball is put back. A
    // displacement of 2e-5 shifts the midpoint by more than 5x the spacer, which triggers the
    // fallback. That moves the resting ball off the table along the tilted line of centers, and
    // the lift must return it to exactly z == R without changing the separation.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 1.0],
        penetrance,
        [2.0, 0.0, -2.0],
        constants::AIRBORNE,
    );

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_eq!(ob.state.rvw[0][2], R);
    assert!(cb.state.rvw[0][2] >= R);
}

#[test]
fn test_fallback_restores_resting_ball_to_table_overlapping_resting_ball_pushed_into_table() {
    fallback_restores_resting_ball_to_table(2e-5);
}

#[test]
fn test_fallback_restores_resting_ball_to_table_separated_resting_ball_lifted_off_table() {
    fallback_restores_resting_ball_to_table(-2e-5);
}

#[test]
fn test_both_stationary_overlapping() {
    // Two resting balls with no velocity are split symmetrically along the line of centers.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(&ob, [-1.0, 0.0, 0.0], 1e-7, [0.0; 3], constants::STATIONARY);
    let midpoint_before: Vec3 =
        std::array::from_fn(|i| (cb.state.rvw[0][i] + ob.state.rvw[0][i]) / 2.0);

    model().make_kiss(&mut cb, &mut ob);

    let midpoint_after: Vec3 =
        std::array::from_fn(|i| (cb.state.rvw[0][i] + ob.state.rvw[0][i]) / 2.0);
    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_on_table(&ob);
    assert!(allclose(&midpoint_before, &midpoint_after, 1e-5, 1e-12, false).unwrap());
}

#[test]
fn test_grazing_separated_balls_fall_back() {
    // A ball sliding tangentially past a slightly separated ball still gets a valid position.
    // With the relative velocity nearly perpendicular to the line of centers, the quadratic has
    // no real root. make_kiss must fall back to the line of centers rather than propagate an
    // empty root set.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 0.0],
        -3e-6,
        [0.001, 1.0, 0.0],
        constants::SLIDING,
    );

    model().make_kiss(&mut cb, &mut ob);

    assert!(cb.state.rvw[0].iter().all(|x| x.is_finite()));
    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_on_table(&ob);
}

#[test]
fn test_both_launched_balls_sink_and_are_both_lifted() {
    // Two just-launched balls are both rewound below the table and both lifted in turn. Each
    // lift pivots on the other ball's current position and preserves the separation, so after
    // both lifts the balls rest at z == R at exactly the target separation, and each ball's net
    // displacement lies in the vertical plane of its own velocity.
    let mut ob = make_ball([0.0, 0.0, R + 1e-7], [-0.4, 0.5, 0.7], constants::AIRBORNE);
    let mut cb = ball_offset_from(
        &ob,
        [-0.9, 0.44, 0.0],
        1e-7,
        [0.9, 0.3, 1.2],
        constants::AIRBORNE,
    );
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_on_table(&ob);
    assert_displaced_within_velocity_plane(&cb_before, &cb);
    assert_displaced_within_velocity_plane(&ob_before, &ob);
}

#[test]
fn test_ball_directly_above_resting_ball() {
    // A resting ball pulled up toward a ball directly overhead cannot be fixed on the sphere.
    // The descending ball is separated by more than the target, and by enough that the velocity
    // correction shifts the midpoint by more than 5x the spacer, so the fallback pulls the two
    // balls together along the vertical line of centers. That lifts the resting ball off the
    // table and leaves the airborne ball more than a target distance above it, so no point at
    // resting height is within reach of the airborne ball and no slide along the sphere can
    // work. The resting ball must go straight back to the table and the airborne ball must be
    // re-spaced along the line of centers, rather than producing a non-finite position.
    let mut ob = resting_ball();
    let mut cb = make_ball(
        [0.0, 0.0, R + 2.0 * R + 2e-5],
        [0.0, 0.0, -1.0],
        constants::AIRBORNE,
    );

    model().make_kiss(&mut cb, &mut ob);

    assert!(cb.state.rvw[0].iter().all(|x| x.is_finite()));
    assert!(ob.state.rvw[0].iter().all(|x| x.is_finite()));
    assert_kissing(&cb, &ob);
    assert_eq!(ob.state.rvw[0][2], R);
    assert!(cb.state.rvw[0][2] >= R);
}

/// The recorded scenes of a stress test: `(cb, ob)` per case, and the recorded `make_kiss`.
fn stress_scenes(rel: &str) -> Vec<(Ball, Ball, Value)> {
    let doc = load_json(rel);
    assert_eq!(
        f64_of(&doc["meta"]["R"]),
        R,
        "the scenes were recorded with another R"
    );
    assert_eq!(f64_of(&doc["meta"]["min_dist"]), MIN_DIST);
    doc["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                ball_of(&c["in"]["ball1"]),
                ball_of(&c["in"]["ball2"]),
                c["make_kiss"].clone(),
            )
        })
        .collect()
}

#[test]
fn test_on_table_stress() {
    // Random on-table pairs end at the target separation with both balls on the table.
    let scenes = stress_scenes("c14/make_kiss_on_table_stress.json");
    assert_eq!(scenes.len(), 100);
    for (index, (mut cb, mut ob, recorded)) in scenes.into_iter().enumerate() {
        model().make_kiss(&mut cb, &mut ob);

        assert_kissing(&cb, &ob);
        assert_on_table(&cb);
        assert_on_table(&ob);
        check_ball_out(&cb, &recorded["out"][0], Tol::Unit, "cb")
            .unwrap_or_else(|e| panic!("scene {index}: {e}"));
        check_ball_out(&ob, &recorded["out"][1], Tol::Unit, "ob")
            .unwrap_or_else(|e| panic!("scene {index}: {e}"));
    }
}

#[test]
fn test_airborne_stress() {
    // Random airborne balls meeting resting or airborne balls satisfy both constraints.
    let scenes = stress_scenes("c14/make_kiss_airborne_stress.json");
    assert!(scenes.len() > 50);
    for (index, (mut cb, mut ob, recorded)) in scenes.into_iter().enumerate() {
        let other_airborne = ob.state.s == constants::AIRBORNE;

        model().make_kiss(&mut cb, &mut ob);

        assert_kissing(&cb, &ob);
        assert!(cb.state.rvw[0][2] >= R - 1e-12, "scene {index}");
        if other_airborne {
            assert!(ob.state.rvw[0][2] >= R - 1e-12, "scene {index}");
        } else {
            assert_on_table(&ob);
        }
        check_ball_out(&cb, &recorded["out"][0], Tol::Unit, "cb")
            .unwrap_or_else(|e| panic!("scene {index}: {e}"));
        check_ball_out(&ob, &recorded["out"][1], Tol::Unit, "ob")
            .unwrap_or_else(|e| panic!("scene {index}: {e}"));
    }
}

#[test]
fn test_thin_cut_rejects_velocity_plane_and_uses_plane_of_centers() {
    // When the velocity-plane circle cannot reach the table, the plane of centers is used.
    //
    // Both balls are rewound below the table, with the cue ball deeper. Its horizontal velocity
    // is exactly perpendicular to the horizontal line of centers, so the vertical plane of its
    // velocity is tangent-like to the sphere and cuts a circle whose radius equals the balls'
    // height difference. That circle is centered at the object ball's sunk height and cannot
    // reach z == R, so the cue ball must slide along the great circle in the plane of the
    // centers instead. That plane holds y == 0, whereas a lift in the velocity plane would have
    // moved the cue ball in y.
    //
    // The scene is built backward from the post-rewind configuration so the sunk depths are
    // known exactly.
    let penetrance = 1e-7;
    let rewind_time = 1e-6;
    let (depth_ob, depth_cb) = (6e-7, 7e-7);

    let ob_sunk = [0.0, 0.0, R - depth_ob];
    let dz = -(depth_cb - depth_ob);
    let cb_sunk: Vec3 = [
        ob_sunk[0] + (-(TARGET.powf(2.0) - dz.powf(2.0)).sqrt()),
        ob_sunk[1] + 0.0,
        ob_sunk[2] + dz,
    ];

    let v_cb = [0.0, 1.0, 1.0];
    let relative_direction = unit_vector(&std::array::from_fn(|i| cb_sunk[i] - ob_sunk[i]), false);
    let closing_speed = (penetrance + MIN_DIST) / rewind_time;
    let v_ob: Vec3 = std::array::from_fn(|i| v_cb[i] + closing_speed * relative_direction[i]);

    let cb_start: Vec3 = std::array::from_fn(|i| cb_sunk[i] + rewind_time * v_cb[i]);
    let ob_start: Vec3 = std::array::from_fn(|i| ob_sunk[i] + rewind_time * v_ob[i]);
    assert!(cb_start[2] > R && ob_start[2] > R);
    let d: Vec3 = std::array::from_fn(|i| cb_start[i] - ob_start[i]);
    // `pytest.approx(2 * R - penetrance)`: relative tolerance 1e-6
    assert!((norm3d(&d) - (2.0 * R - penetrance)).abs() <= 1e-6 * (2.0 * R - penetrance));

    let mut cb = make_ball(cb_start, v_cb, constants::AIRBORNE);
    let mut ob = make_ball(ob_start, v_ob, constants::AIRBORNE);

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_on_table(&ob);
    assert!(cb.state.rvw[0][1].abs() <= 1e-12);
}

#[test]
fn test_separated_on_table_ball_is_advanced_forward() {
    // Balls separated by more than the target are advanced along the velocity, not rewound. The
    // gap exceeds the spacer, so the smallest-magnitude root is positive and the moving ball
    // travels forward along its velocity to reach the target separation.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 0.0],
        -(MIN_DIST + 3e-7),
        [1.0, 0.0, 0.0],
        constants::SLIDING,
    );
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    let displacement: Vec3 =
        std::array::from_fn(|i| cb.state.rvw[0][i] - cb_before.state.rvw[0][i]);
    assert!(dot3(&displacement, &cb_before.state.rvw[1]) > 0.0);
    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_eq!(ob.state.rvw[0], ob_before.state.rvw[0]);
    assert_displaced_along_velocity(&cb_before, &cb);
}

#[test]
fn test_separated_landing_ball_advanced_below_table_is_lifted() {
    // A descending ball advanced forward can pass through the table and must be lifted. The
    // mirror image of the just-launched case: the ball is barely above resting height with a
    // downward velocity and separated from the resting ball by more than the target, so the
    // positive time offset carries it below z == R. It is lifted within the vertical plane of
    // its velocity.
    let mut ob = resting_ball();
    let mut cb = ball_offset_from(
        &ob,
        [-1.0, 0.0, 0.0],
        -(MIN_DIST + 3e-7),
        [1.0, 0.4, -0.8],
        constants::AIRBORNE,
    );
    cb.state.rvw[0][2] = R + 5e-8;
    let (cb_before, ob_before) = (cb.copy(false), ob.copy(false));

    model().make_kiss(&mut cb, &mut ob);

    let displacement: Vec3 =
        std::array::from_fn(|i| cb.state.rvw[0][i] - cb_before.state.rvw[0][i]);
    assert!(dot3(&displacement, &cb_before.state.rvw[1]) > 0.0);
    assert_kissing(&cb, &ob);
    assert_on_table(&cb);
    assert_eq!(ob.state.rvw[0], ob_before.state.rvw[0]);
    assert_displaced_within_velocity_plane(&cb_before, &cb);
}

#[test]
fn test_grazing_over_the_top_does_not_teleport_resting_ball() {
    // A ball clipping the top of a resting ball must not move the resting ball sideways.
    //
    // The airborne ball flies horizontally over the resting ball, passing 0.2 mm off center and
    // clipping its top by 0.1 um, and is detected with a nanometer of overlap. The relative
    // motion is nearly tangent to the sphere, so the straight-line correction distance is
    // hundreds of microns and the midpoint criterion sends the pair to the fallback. The
    // fallback pushes the resting ball half a spacer into the table along the near-vertical line
    // of centers. Recovering that height by sliding on the sphere around a ball almost directly
    // overhead would cost a horizontal move of order sqrt(2 d dz), hundreds of times larger than
    // the push. The resting ball must instead be left where it was horizontally, with the
    // airborne ball absorbing the correction. The only horizontal motion allowed is the
    // fallback's own push, which is bounded by half the correction and so by the spacer.
    let off_center = 2e-4;
    let clip_depth = 1e-7;
    let overlap = 1e-9;

    let mut ob = resting_ball();
    let closest_approach = 2.0 * R - clip_depth;
    let height_above_ob = (closest_approach.powf(2.0) - off_center * off_center).sqrt();
    let y_at_detection = -(((2.0 * R - overlap).powf(2.0)) - closest_approach.powf(2.0)).sqrt();
    let mut cb = make_ball(
        [off_center, y_at_detection, R + height_above_ob],
        [0.0, 1.0, 0.0],
        constants::AIRBORNE,
    );
    let ob_before = ob.copy(false);

    model().make_kiss(&mut cb, &mut ob);

    assert_kissing(&cb, &ob);
    assert_eq!(ob.state.rvw[0][2], R);
    let horizontal_move = norm2d(&[
        ob.state.rvw[0][0] - ob_before.state.rvw[0][0],
        ob.state.rvw[0][1] - ob_before.state.rvw[0][1],
    ]);
    assert!(
        horizontal_move <= MIN_DIST,
        "resting ball teleported {:.1} um horizontally",
        horizontal_move * 1e6
    );
}

// ---------------------------------------------------------------------------
// quirks and unit tests
// ---------------------------------------------------------------------------

fn sliding_pair(v1: Vec3, v2: Vec3) -> (Ball, Ball) {
    let b1 = make_ball([0.5, 0.5, R], v1, constants::SLIDING);
    let b2 = make_ball([0.5 + 2.0 * R, 0.5, R], v2, constants::SLIDING);
    (b1, b2)
}

#[test]
fn registry_order_models_and_dimensions() {
    // CONTRACT.md 4.1: registry order and `dim` of the ball-ball slot.
    assert_eq!(
        ball_ball_models(),
        &[
            BallBallModel::FRICTIONLESS_ELASTIC,
            BallBallModel::FRICTIONAL_MATHAVAN,
            BallBallModel::FRICTIONAL_INELASTIC_2D,
            BallBallModel::FRICTIONAL_INELASTIC_3D,
        ]
    );
    let dims: Vec<Dim> = ball_ball_models()
        .iter()
        .map(|m| BallBallStrategy::default_for(*m).dim())
        .collect();
    assert_eq!(dims, vec![Dim::TWO, Dim::TWO, Dim::TWO, Dim::THREE]);
    for m in ball_ball_models() {
        assert_eq!(BallBallStrategy::default_for(*m).model(), *m);
    }
    assert_eq!(
        ball_ball_friction_models(),
        &[
            BallBallFrictionModel::AVERAGE,
            BallBallFrictionModel::ALCIATORE
        ]
    );
    for m in ball_ball_friction_models() {
        assert_eq!(BallBallFrictionStrategy::default_for(*m).model(), *m);
    }
    assert_eq!(BallBallFrictionModel::AVERAGE.value(), "average");
    assert_eq!(BallBallFrictionModel::ALCIATORE.value(), "alciatore");
}

#[test]
fn class_defaults() {
    // `port/inventory/physics.md` 0.2: Alciatore a, b, c; Mathavan `num_iterations = 1000`.
    let a = AlciatoreBallBallFriction::default();
    assert_eq!((a.a, a.b, a.c), (9.951e-3, 0.108, 1.088));
    assert_eq!(FrictionalMathavan::default().num_iterations, 1000);
    assert_eq!(
        FrictionalInelastic2D::default().friction,
        BallBallFrictionStrategy::Alciatore(a)
    );
    assert_eq!(
        FrictionalInelastic3D::default().friction,
        BallBallFrictionStrategy::Alciatore(a)
    );
}

#[test]
fn average_and_alciatore_friction() {
    let mut b1 = Ball::new("1");
    let mut b2 = Ball::new("2");
    b1.params.u_b = 0.04;
    b2.params.u_b = 0.10;
    assert_eq!(
        AverageBallBallFriction
            .calculate_friction(&b1, &b2)
            .unwrap(),
        (0.04 + 0.10) / 2.0
    );

    // no relative surface speed: `a + b * exp(0)`
    let alciatore = AlciatoreBallBallFriction::default();
    let p1 = make_ball([0.5, 0.5, R], [0.0; 3], constants::STATIONARY);
    let p2 = make_ball([0.5 + 2.0 * R, 0.5, R], [0.0; 3], constants::STATIONARY);
    assert_eq!(
        alciatore.calculate_friction(&p1, &p2).unwrap(),
        9.951e-3 + 0.108 * 1.0
    );
}

#[test]
fn alciatore_friction_overflow_is_an_overflow_error() {
    // `math.exp` of a large finite argument raises OverflowError; a negative `c` turns the decay
    // into growth.
    let friction = AlciatoreBallBallFriction {
        a: 0.01,
        b: 0.1,
        c: -1e6,
    };
    let (b1, b2) = sliding_pair([1.0, 0.0, 0.0], [0.0; 3]);
    // surface speed of ball 1 along the tangent: pure translation along the normal gives none;
    // make the balls slip.
    let mut b1 = b1;
    b1.state.rvw[2] = [0.0, 0.0, 50.0];
    let err = friction.calculate_friction(&b1, &b2).unwrap_err();
    assert_eq!(err.python_name(), "OverflowError");
}

#[test]
fn frictionless_elastic_resets_t_and_keeps_spin() {
    // `ball.state = BallState(rvw, s)`: the simulated time falls back to 0.0, the spin rows are
    // not touched.
    let (mut b1, mut b2) = sliding_pair([1.0, 0.0, 0.0], [0.0; 3]);
    b1.state.t = 0.5;
    b2.state.t = 0.5;
    b1.state.rvw[2] = [1.0, 2.0, 3.0];
    b2.state.rvw[2] = [-4.0, 5.0, -6.0];
    FrictionlessElastic.solve(&mut b1, &mut b2).unwrap();
    assert_eq!(b1.state.t, 0.0);
    assert_eq!(b2.state.t, 0.0);
    assert_eq!(b1.state.rvw[2], [1.0, 2.0, 3.0]);
    assert_eq!(b2.state.rvw[2], [-4.0, 5.0, -6.0]);
}

#[test]
fn frictional_mathavan_resets_t_and_keeps_vertical_velocity() {
    // Same reset of `t`; `collide_balls` writes only the x and y velocity, so a vertical
    // velocity survives untouched.
    let (mut b1, mut b2) = sliding_pair([1.0, 0.0, 0.25], [0.0; 3]);
    b1.state.t = 0.5;
    b2.state.t = 0.5;
    FrictionalMathavan::default()
        .solve(&mut b1, &mut b2)
        .unwrap();
    assert_eq!(b1.state.t, 0.0);
    assert_eq!(b2.state.t, 0.0);
    assert_eq!(b1.state.rvw[1][2], 0.25);
    assert_eq!(b2.state.rvw[1][2], 0.0);
}

#[test]
fn frictional_inelastic_keeps_t_and_the_2d_model_drops_vz() {
    let (mut b1, mut b2) = sliding_pair([1.0, 0.0, 0.5], [0.0; 3]);
    b1.state.t = 0.5;
    b2.state.t = 0.5;
    let (mut c1, mut c2) = (b1.copy(false), b2.copy(false));
    FrictionalInelastic3D::default()
        .solve(&mut b1, &mut b2)
        .unwrap();
    assert_eq!(b1.state.t, 0.5);
    assert_eq!(b2.state.t, 0.5);
    assert!(b1.state.rvw[1][2] != 0.0 || b2.state.rvw[1][2] != 0.0);
    FrictionalInelastic2D::default()
        .solve(&mut c1, &mut c2)
        .unwrap();
    assert_eq!(c1.state.t, 0.5);
    assert_eq!(c1.state.rvw[1][2], 0.0);
    assert_eq!(c2.state.rvw[1][2], 0.0);
}

#[test]
fn mathavan_zero_approach_speed_never_ends() {
    // Q-Y10: with an approach speed of exactly zero `deltaP` is zero, `W` never grows and the
    // loop has no way out. `_collide_balls_capped` shows it; the uncapped functions would hang.
    let r_i = [0.5, 0.5, R];
    let r_j = [0.5 + 2.0 * R, 0.5, R];
    let zero = [0.0; 3];
    let capped = _collide_balls_capped(
        &r_i, &zero, &zero, &r_j, &zero, &zero, R, 0.17, 0.2, 0.2, 0.05, 0.9, None, 1000, 50_000,
    )
    .unwrap();
    assert!(capped.is_none());

    // The same call with an approach speed finishes well inside the cap.
    let v_i = [1.0, 0.0, 0.0];
    let done = _collide_balls_capped(
        &r_i, &v_i, &zero, &r_j, &zero, &zero, R, 0.17, 0.2, 0.2, 0.05, 0.9, None, 1000, 50_000,
    )
    .unwrap();
    let uncapped = _collide_balls(
        &r_i, &v_i, &zero, &r_j, &zero, &zero, R, 0.17, 0.2, 0.2, 0.05, 0.9, None, 1000,
    )
    .unwrap();
    assert_eq!(done.unwrap(), uncapped);
}

#[test]
fn mathavan_division_by_zero_raises() {
    // `N == 0` (with `deltaP` unset) and `2 * M * R == 0` are numba scalar divisions by zero.
    let r_i = [0.5, 0.5, R];
    let r_j = [0.5 + 2.0 * R, 0.5, R];
    let v_i = [1.0, 0.0, 0.0];
    let zero = [0.0; 3];
    let err = _collide_balls(
        &r_i, &v_i, &zero, &r_j, &zero, &zero, R, 0.17, 0.2, 0.2, 0.05, 0.9, None, 0,
    )
    .unwrap_err();
    assert!(matches!(err, Error::ZeroDivision(_)));
    // with `deltaP` given, `N` is not used
    assert!(
        _collide_balls(
            &r_i,
            &v_i,
            &zero,
            &r_j,
            &zero,
            &zero,
            R,
            0.17,
            0.2,
            0.2,
            0.05,
            0.9,
            Some(1e-3),
            0
        )
        .is_ok()
    );
    let err = _collide_balls(
        &r_i, &v_i, &zero, &r_j, &zero, &zero, R, 0.0, 0.2, 0.2, 0.05, 0.9, None, 1000,
    )
    .unwrap_err();
    assert!(matches!(err, Error::ZeroDivision(_)));
}

#[test]
fn inelastic_zero_radius_on_the_slip_path_raises() {
    // `2.5 / R` is a numba scalar division; the no-slip path has only array divisions.
    let err = _resolve_ball_ball_x_normal(
        [1.0, 1.0, 0.0],
        [0.0; 3],
        [0.0; 3],
        [0.0; 3],
        0.0,
        0.05,
        0.9,
    )
    .unwrap_err();
    assert_eq!(err.python_name(), "ZeroDivisionError");
}

#[test]
fn colocated_balls_make_kiss_gives_nan_and_inelastic_solve_raises() {
    // Quirk (inventory physics 4.7): `unit_vector` of the zero vector is NaN, so the fallback
    // positions are NaN; the rotation onto the line of centers raises in `solve`.
    let mut b1 = make_ball([0.5, 0.5, R], [1.0, 0.2, 0.0], constants::SLIDING);
    let mut b2 = make_ball([0.5, 0.5, R], [0.0; 3], constants::STATIONARY);
    model().make_kiss(&mut b1, &mut b2);
    assert!(b1.state.rvw[0].iter().all(|x| x.is_nan()));
    assert!(b2.state.rvw[0].iter().all(|x| x.is_nan()));

    let mut c1 = make_ball([0.5, 0.5, R], [1.0, 0.2, 0.0], constants::SLIDING);
    let mut c2 = make_ball([0.5, 0.5, R], [0.0; 3], constants::STATIONARY);
    let err = model().solve(&mut c1, &mut c2).unwrap_err();
    assert_eq!(err.python_name(), "ZeroDivisionError");
}

#[test]
fn make_kiss_midpoint_rule_and_both_nontranslating_fallback() {
    // Both resting: the fallback splits the correction evenly (`correction / 2` each side).
    let mut b1 = make_ball([0.5, 0.5, R], [0.0; 3], constants::STATIONARY);
    let mut b2 = make_ball(
        [0.5 + 2.0 * R - 1e-4, 0.5, R],
        [0.0; 3],
        constants::SPINNING,
    );
    let before: Vec3 = std::array::from_fn(|i| (b1.state.rvw[0][i] + b2.state.rvw[0][i]) / 2.0);
    model().make_kiss(&mut b1, &mut b2);
    let after: Vec3 = std::array::from_fn(|i| (b1.state.rvw[0][i] + b2.state.rvw[0][i]) / 2.0);
    assert!(allclose(&before, &after, 1e-5, 1e-12, false).unwrap());
    assert_kissing(&b1, &b2);
}

#[test]
fn continually_touching_balls_trade_ten_percent_of_the_line_velocity() {
    // Two balls at the same speed along the line of centers: with equal line velocities the
    // second ball counts as the chaser (`v1_loc > v2_loc` is false); it gives 10 % to ball 1.
    let (mut b1, mut b2) = sliding_pair([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    resolve_continually_touching(&mut b1, &mut b2).unwrap();
    assert!((b1.state.rvw[1][0] - 1.1).abs() < 1e-12);
    assert!((b2.state.rvw[1][0] - 0.9).abs() < 1e-12);
    // momentum is conserved (the upstream assert)
    assert!((b1.state.rvw[1][0] + b2.state.rvw[1][0] - 2.0).abs() < 1e-12);

    // ball 1 faster along the line: it is the chaser and gives 10 %
    let (mut c1, mut c2) = sliding_pair([1.004, 0.0, 0.0], [1.0, 0.0, 0.0]);
    resolve_continually_touching(&mut c1, &mut c2).unwrap();
    assert!((c1.state.rvw[1][0] - (1.004 - 0.1004)).abs() < 1e-12);
    assert!((c2.state.rvw[1][0] - (1.0 + 0.1004)).abs() < 1e-12);

    // a ball at rest, a relative speed above 1 cm/s, or velocities that point apart: no-ops
    for (v1, v2) in [
        ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.5, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
    ] {
        let (mut d1, mut d2) = sliding_pair(v1, v2);
        resolve_continually_touching(&mut d1, &mut d2).unwrap();
        assert_eq!(d1.state.rvw[1], v1);
        assert_eq!(d2.state.rvw[1], v2);
    }
}

#[test]
fn resolve_runs_kiss_solve_and_continually_touching_in_that_order() {
    // Balls 1e-7 apart and moving together: kiss moves them to the target separation, the
    // frictionless solve swaps nothing (equal velocities), the final step exchanges 10 %.
    let (mut b1, mut b2) = sliding_pair([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    b2.state.rvw[0][0] -= 1e-7;
    FrictionlessElastic.resolve(&mut b1, &mut b2).unwrap();
    assert_kissing(&b1, &b2);
    assert!((b1.state.rvw[1][0] - 1.1).abs() < 1e-12);
    assert!((b2.state.rvw[1][0] - 0.9).abs() < 1e-12);
}

#[test]
fn strategy_enum_delegates() {
    let direct = FrictionalInelastic3D::default();
    let strategy = BallBallStrategy::FrictionalInelastic3D(direct);
    let (mut a1, mut a2) = sliding_pair([1.0, 0.3, 0.0], [0.0; 3]);
    let (mut b1, mut b2) = (a1.copy(false), a2.copy(false));
    direct.resolve(&mut a1, &mut a2).unwrap();
    strategy.resolve(&mut b1, &mut b2).unwrap();
    assert_eq!(a1.state, b1.state);
    assert_eq!(a2.state, b2.state);
}
