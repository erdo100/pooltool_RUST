//! Work package C16: Mathavan 2010 cushion model.
//!
//! * the fixture tables `fixtures/unit/resolve/mathavan2010__*.json` (every
//!   function of `mathavan_2010/model.py` except the wrappers, 120 cases each):
//!   class `Unit` for the single-formula functions, class `Iter` for the
//!   integration loops (`compression_phase`, `restitution_phase`, `solve`,
//!   `solve_paper`), CONTRACT.md 5.6;
//! * the `solve` step of `fixtures/unit/resolve/ball_{linear,circular}_cushion__
//!   mathavan_2010__*.json` (4 files, 75 cases each, the model classes with
//!   their parameters; `make_kiss` and `resolve` belong to C15 and C21);
//! * `fixtures/c16/edge_cases.json`: failure paths and boundary cases recorded
//!   from the real Python (`oracle/gen_c16.py`);
//! * upstream has no pytest file for this module: `tests/physics/resolve/
//!   ball_cushion/` reaches it only through the model registries (C15, C21).

#![allow(non_snake_case)]

use std::collections::HashMap;

use pooltool::constants;
use pooltool::error::{Error, Result};
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::Table;
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_cushion::mathavan_2010::model::*;
use pooltool::physics::resolve::ball_cushion::mathavan_2010::{
    Mathavan2010Circular, Mathavan2010Linear,
};
use pooltool::physics::resolve::models::{BallCCushionModel, BallLCushionModel};
use pooltool::testkit::fixtures::{
    Case, Value, agrees_given_sensitivity, check_outcome, f64_of, f64s, i64_of, load_table, mat3,
    run_table, str_of,
};
use pooltool::testkit::tol::Tol;

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn g(i: &Value, key: &str) -> f64 {
    f64_of(&i[key])
}

fn max_steps_of(i: &Value) -> i64 {
    i.get("max_steps")
        .filter(|v| !v.is_null())
        .map(i64_of)
        .unwrap_or(DEFAULT_MAX_STEPS)
}

fn delta_p_of(i: &Value) -> f64 {
    i.get("delta_p")
        .filter(|v| !v.is_null())
        .map(f64_of)
        .unwrap_or(DEFAULT_DELTA_P)
}

fn check_f64(actual: f64, expected: f64, tol: Tol) -> std::result::Result<(), String> {
    if tol.accepts(actual, expected) {
        Ok(())
    } else {
        Err(format!(
            "got {actual:e} ({:#018x}), expected {expected:e} ({:#018x})",
            actual.to_bits(),
            expected.to_bits()
        ))
    }
}

fn check_list(actual: &[f64], out: &Value, tol: Tol) -> std::result::Result<(), String> {
    // `calculate_work_done` returns a bare float, the others a tuple.
    let expected = if out.is_array() {
        f64s(out)
    } else {
        vec![f64_of(out)]
    };
    if actual.len() != expected.len() {
        return Err(format!(
            "got {} values, expected {}",
            actual.len(),
            expected.len()
        ));
    }
    for (k, (a, e)) in actual.iter().zip(&expected).enumerate() {
        check_f64(*a, *e, tol).map_err(|m| format!("element {k}: {m}"))?;
    }
    Ok(())
}

fn tuple5(t: &(f64, f64, f64, f64, f64)) -> [f64; 5] {
    [t.0, t.1, t.2, t.3, t.4]
}

fn tuple6(t: &(f64, f64, f64, f64, f64, f64)) -> [f64; 6] {
    [t.0, t.1, t.2, t.3, t.4, t.5]
}

/// The flattened expected outputs of a list-valued case.
fn expected_list(out: &Value) -> Vec<f64> {
    if out.is_array() {
        f64s(out)
    } else {
        vec![f64_of(out)]
    }
}

/// Mathavan's loops sit on thresholds (the crossing test of the compression
/// phase and its binary refinement), and the slip angle flips discontinuously
/// when the slip speed passes zero: a one-ulp change of an input moves the
/// result by up to a step of the integration. Off the reference platform a
/// mismatch is therefore accepted when the case shows that spread itself
/// (`agrees_given_sensitivity`, CONTRACT.md 5.6); on it nothing is accepted.
fn list_table<const N: usize>(rel: &str, tol: Tol, call: impl Fn(&Value) -> Result<[f64; N]>) {
    let t = load_table(rel);
    run_table(&t, |case: &Case| {
        check_outcome(case, call(&case.input), |v, out| {
            let plain = check_list(v, out, tol);
            if plain.is_ok() || tol != Tol::Iter {
                return plain;
            }
            let run = |i: &Value| call(i).ok().map(|a| a.to_vec());
            if agrees_given_sensitivity(&case.input, v, &expected_list(out), &run) {
                Ok(())
            } else {
                plain
            }
        })
    });
}

fn params_of(d: &Value) -> BallParams {
    BallParams {
        m: g(d, "m"),
        R: g(d, "R"),
        u_s: g(d, "u_s"),
        u_r: g(d, "u_r"),
        u_sp_proportionality: g(d, "u_sp_proportionality"),
        u_b: g(d, "u_b"),
        e_b: g(d, "e_b"),
        e_t: g(d, "e_t"),
        e_c: g(d, "e_c"),
        f_c: g(d, "f_c"),
        g: g(d, "g"),
    }
}

/// A ball of the fixtures (`{id, state: {rvw, s, t}, params}`); no random
/// orientation is drawn.
fn ball_of(d: &Value) -> Ball {
    let state = BallState::new(
        mat3(&d["state"]["rvw"]),
        i64_of(&d["state"]["s"]),
        g(&d["state"], "t"),
    );
    Ball::from_fields(
        str_of(&d["id"]),
        state,
        params_of(&d["params"]),
        None,
        BallOrientation {
            pos: [1.0, 0.0, 0.0, 0.0],
            sphere: [1.0, 0.0, 0.0, 0.0],
        },
        BallHistory::default(),
        BallHistory::default(),
    )
}

fn check_ball_state(ball: &Ball, state: &Value, tol: Tol) -> std::result::Result<(), String> {
    let rvw = mat3(&state["rvw"]);
    for r in 0..3 {
        for c in 0..3 {
            check_f64(ball.state.rvw[r][c], rvw[r][c], tol)
                .map_err(|m| format!("rvw[{r}][{c}]: {m}"))?;
        }
    }
    if ball.state.s != i64_of(&state["s"]) {
        return Err(format!("s: got {}, expected {}", ball.state.s, state["s"]));
    }
    check_f64(ball.state.t, g(state, "t"), Tol::Exact).map_err(|m| format!("t: {m}"))
}

/// Prebuilt tables, built once per test.
struct Tables(HashMap<String, Table>);

impl Tables {
    fn new() -> Self {
        Tables(HashMap::new())
    }

    fn get(&mut self, name: &str) -> &Table {
        self.0.entry(name.to_string()).or_insert_with(|| {
            Table::prebuilt(TableName::from_value(name).expect("table name")).expect("table")
        })
    }
}

// ---------------------------------------------------------------------------
// fixture tables: the functions of model.py
// ---------------------------------------------------------------------------

#[test]
fn fixture_get_sin_and_cos_theta() {
    list_table(
        "unit/resolve/mathavan2010__get_sin_and_cos_theta.json",
        Tol::Unit,
        |i| {
            let (s, c) = get_sin_and_cos_theta(g(i, "h"), g(i, "R"))?;
            Ok([s, c])
        },
    );
}

#[test]
fn fixture_calculate_slip_speeds_and_angles() {
    list_table(
        "unit/resolve/mathavan2010__calculate_slip_speeds_and_angles.json",
        Tol::Unit,
        |i| {
            let (a, b, c, d) = calculate_slip_speeds_and_angles(
                g(i, "R"),
                g(i, "sin_theta"),
                g(i, "cos_theta"),
                g(i, "vx"),
                g(i, "vy"),
                g(i, "omega_x"),
                g(i, "omega_y"),
                g(i, "omega_z"),
            );
            Ok([a, b, c, d])
        },
    );
}

#[test]
fn fixture_update_velocity() {
    list_table(
        "unit/resolve/mathavan2010__update_velocity.json",
        Tol::Unit,
        |i| {
            let (vx, vy) = update_velocity(
                g(i, "M"),
                g(i, "mu_s"),
                g(i, "mu_w"),
                g(i, "sin_theta"),
                g(i, "cos_theta"),
                g(i, "vx"),
                g(i, "vy"),
                g(i, "slip_angle"),
                g(i, "slip_angle_prime"),
                g(i, "delta_p"),
            )?;
            Ok([vx, vy])
        },
    );
}

#[test]
fn fixture_update_angular_velocity() {
    list_table(
        "unit/resolve/mathavan2010__update_angular_velocity.json",
        Tol::Unit,
        |i| {
            let (x, y, z) = update_angular_velocity(
                g(i, "M"),
                g(i, "R"),
                g(i, "mu_s"),
                g(i, "mu_w"),
                g(i, "sin_theta"),
                g(i, "cos_theta"),
                g(i, "omega_x"),
                g(i, "omega_y"),
                g(i, "omega_z"),
                g(i, "slip_angle"),
                g(i, "slip_angle_prime"),
                g(i, "delta_p"),
            )?;
            Ok([x, y, z])
        },
    );
}

#[test]
fn fixture_calculate_work_done() {
    list_table(
        "unit/resolve/mathavan2010__calculate_work_done.json",
        Tol::Unit,
        |i| {
            Ok([calculate_work_done(
                g(i, "vy"),
                g(i, "cos_theta"),
                g(i, "delta_p"),
            )])
        },
    );
}

#[test]
fn fixture_compression_phase() {
    list_table(
        "unit/resolve/mathavan2010__compression_phase.json",
        Tol::Iter,
        |i| {
            let t = compression_phase(
                g(i, "M"),
                g(i, "R"),
                g(i, "mu_s"),
                g(i, "mu_w"),
                g(i, "sin_theta"),
                g(i, "cos_theta"),
                g(i, "vx"),
                g(i, "vy"),
                g(i, "omega_x"),
                g(i, "omega_y"),
                g(i, "omega_z"),
                max_steps_of(i),
                delta_p_of(i),
            )?;
            Ok(tuple6(&t))
        },
    );
}

#[test]
fn fixture_restitution_phase() {
    list_table(
        "unit/resolve/mathavan2010__restitution_phase.json",
        Tol::Iter,
        |i| {
            let t = restitution_phase(
                g(i, "M"),
                g(i, "R"),
                g(i, "mu_s"),
                g(i, "mu_w"),
                g(i, "sin_theta"),
                g(i, "cos_theta"),
                g(i, "vx"),
                g(i, "vy"),
                g(i, "omega_x"),
                g(i, "omega_y"),
                g(i, "omega_z"),
                g(i, "target_work_rebound"),
                max_steps_of(i),
                delta_p_of(i),
            )?;
            Ok(tuple5(&t))
        },
    );
}

#[test]
fn fixture_solve() {
    list_table("unit/resolve/mathavan2010__solve.json", Tol::Iter, |i| {
        let t = solve(
            g(i, "M"),
            g(i, "R"),
            g(i, "h"),
            g(i, "ee"),
            g(i, "mu_s"),
            g(i, "mu_w"),
            g(i, "vx"),
            g(i, "vy"),
            g(i, "omega_x"),
            g(i, "omega_y"),
            g(i, "omega_z"),
            max_steps_of(i),
            delta_p_of(i),
        )?;
        Ok(tuple5(&t))
    });
}

#[test]
fn fixture_solve_paper() {
    list_table(
        "unit/resolve/mathavan2010__solve_paper.json",
        Tol::Iter,
        |i| {
            let t = solve_paper(
                g(i, "M"),
                g(i, "R"),
                g(i, "h"),
                g(i, "ee"),
                g(i, "mu_s"),
                g(i, "mu_w"),
                g(i, "v0"),
                g(i, "alpha"),
                g(i, "omega0S"),
                g(i, "omega0T"),
                max_steps_of(i),
                delta_p_of(i),
            )?;
            Ok(tuple5(&t))
        },
    );
}

// ---------------------------------------------------------------------------
// fixture tables: the model classes on the cushions of the tables
// ---------------------------------------------------------------------------

/// The `solve` step of a cushion table (`solve` runs on the raw input, without
/// `make_kiss`): the ball after the call and the id of the cushion.
fn cushion_table(rel: &str, circular: bool) {
    let t = load_table(rel);
    let max_steps = i64_of(&t.meta["model"]["max_steps"]);
    let delta_p = f64_of(&t.meta["model"]["delta_p"]);
    let mut tables = Tables::new();
    let n = t.cases.len();
    assert_eq!(n, 75, "{rel}: expected 75 cases");
    // The fixtures carry one `solve` result per case next to `make_kiss` and
    // `resolve`; `run_table` only knows `out`/`error`, so the rows are walked
    // through the raw document.
    let doc = pooltool::testkit::fixtures::load_json(rel);
    let mut failures = Vec::new();
    for (index, row) in doc["cases"].as_array().unwrap().iter().enumerate() {
        let i = &row["in"];
        let table = tables.get(str_of(&i["table"]));
        let cushion_id = str_of(&i["cushion"]);
        let run_solve = |i: &Value| -> Result<Ball> {
            let mut ball = ball_of(&i["ball"]);
            if circular {
                let seg = &table.cushion_segments.circular[cushion_id];
                Mathavan2010Circular::new(max_steps, delta_p).solve(&mut ball, seg)?;
            } else {
                let seg = &table.cushion_segments.linear[cushion_id];
                Mathavan2010Linear::new(max_steps, delta_p).solve(&mut ball, seg)?;
            }
            Ok(ball)
        };
        let outcome: Result<Ball> = run_solve(i);
        let solve = &row["solve"];
        let verdict: std::result::Result<(), String> =
            match (outcome, solve.get("out"), solve.get("error")) {
                (Ok(ball), Some(out), None) => {
                    let pair = out.as_array().unwrap();
                    if str_of(&pair[0]["id"]) != ball.id {
                        Err("ball id".to_string())
                    } else if str_of(&pair[1]["id"]) != cushion_id {
                        Err("cushion id".to_string())
                    } else {
                        check_ball_state(&ball, &pair[0]["state"], Tol::Iter).or_else(|m| {
                            let want: Vec<f64> = mat3(&pair[0]["state"]["rvw"])
                                .iter()
                                .flatten()
                                .copied()
                                .collect();
                            let got: Vec<f64> = ball.state.rvw.iter().flatten().copied().collect();
                            let run = |i: &Value| {
                                run_solve(i)
                                    .ok()
                                    .map(|b| b.state.rvw.iter().flatten().copied().collect())
                            };
                            if agrees_given_sensitivity(i, &got, &want, &run) {
                                Ok(())
                            } else {
                                Err(m)
                            }
                        })
                    }
                }
                (Err(e), None, Some(name)) if e.python_name() == name.as_str().unwrap() => Ok(()),
                (Err(e), _, _) => Err(format!("raised {} ({e})", e.python_name())),
                (Ok(_), _, _) => Err("returned, expected an error".to_string()),
            };
        if let Err(m) = verdict {
            failures.push(format!("  case {index}: {m}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{rel}: {} of {n} cases failed\n{}",
        failures.len(),
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn fixture_linear_cushion_default() {
    cushion_table(
        "unit/resolve/ball_linear_cushion__mathavan_2010__default.json",
        false,
    );
}

#[test]
fn fixture_linear_cushion_300_steps_delta_p_0p005() {
    cushion_table(
        "unit/resolve/ball_linear_cushion__mathavan_2010__300_steps_delta_p_0p005.json",
        false,
    );
}

#[test]
fn fixture_circular_cushion_default() {
    cushion_table(
        "unit/resolve/ball_circular_cushion__mathavan_2010__default.json",
        true,
    );
}

#[test]
fn fixture_circular_cushion_300_steps_delta_p_0p005() {
    cushion_table(
        "unit/resolve/ball_circular_cushion__mathavan_2010__300_steps_delta_p_0p005.json",
        true,
    );
}

// ---------------------------------------------------------------------------
// fixtures/c16/edge_cases.json
// ---------------------------------------------------------------------------

fn solve_mathavan_case(table: &Table, a: &Value) -> Result<Ball> {
    let cushion_id = str_of(&a["cushion"]);
    let mut ball = ball_of(&a["ball"]);
    let max_steps = max_steps_of(a);
    let delta_p = delta_p_of(a);
    match str_of(&a["kind"]) {
        "linear" => solve_mathavan(
            &mut ball,
            &table.cushion_segments.linear[cushion_id],
            max_steps,
            delta_p,
        )?,
        "circular" => solve_mathavan(
            &mut ball,
            &table.cushion_segments.circular[cushion_id],
            max_steps,
            delta_p,
        )?,
        other => panic!("unknown cushion kind {other}"),
    }
    Ok(ball)
}

/// The tolerance class of the function of an edge case (the loops are `Iter`,
/// the single formulas `Unit`).
fn edge_tol(fn_name: &str) -> Tol {
    match fn_name {
        "compression_phase" | "restitution_phase" | "solve" | "solve_paper" | "solve_mathavan" => {
            Tol::Iter
        }
        _ => Tol::Unit,
    }
}

/// The function `fn_name` of `model.py` on the arguments `a` of an edge case.
fn edge_values(fn_name: &str, a: &Value) -> Result<Vec<f64>> {
    match fn_name {
        "get_sin_and_cos_theta" => {
            get_sin_and_cos_theta(g(a, "h"), g(a, "R")).map(|(s, c)| vec![s, c])
        }
        "calculate_slip_speeds_and_angles" => {
            let (p, q, r, s) = calculate_slip_speeds_and_angles(
                g(a, "R"),
                g(a, "sin_theta"),
                g(a, "cos_theta"),
                g(a, "vx"),
                g(a, "vy"),
                g(a, "omega_x"),
                g(a, "omega_y"),
                g(a, "omega_z"),
            );
            Ok(vec![p, q, r, s])
        }
        "update_velocity" => update_velocity(
            g(a, "M"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "sin_theta"),
            g(a, "cos_theta"),
            g(a, "vx"),
            g(a, "vy"),
            g(a, "slip_angle"),
            g(a, "slip_angle_prime"),
            g(a, "delta_p"),
        )
        .map(|(x, y)| vec![x, y]),
        "update_angular_velocity" => update_angular_velocity(
            g(a, "M"),
            g(a, "R"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "sin_theta"),
            g(a, "cos_theta"),
            g(a, "omega_x"),
            g(a, "omega_y"),
            g(a, "omega_z"),
            g(a, "slip_angle"),
            g(a, "slip_angle_prime"),
            g(a, "delta_p"),
        )
        .map(|(x, y, z)| vec![x, y, z]),
        "calculate_work_done" => Ok(vec![calculate_work_done(
            g(a, "vy"),
            g(a, "cos_theta"),
            g(a, "delta_p"),
        )]),
        "compression_phase" => compression_phase(
            g(a, "M"),
            g(a, "R"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "sin_theta"),
            g(a, "cos_theta"),
            g(a, "vx"),
            g(a, "vy"),
            g(a, "omega_x"),
            g(a, "omega_y"),
            g(a, "omega_z"),
            max_steps_of(a),
            delta_p_of(a),
        )
        .map(|t| tuple6(&t).to_vec()),
        "restitution_phase" => restitution_phase(
            g(a, "M"),
            g(a, "R"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "sin_theta"),
            g(a, "cos_theta"),
            g(a, "vx"),
            g(a, "vy"),
            g(a, "omega_x"),
            g(a, "omega_y"),
            g(a, "omega_z"),
            g(a, "target_work_rebound"),
            max_steps_of(a),
            delta_p_of(a),
        )
        .map(|t| tuple5(&t).to_vec()),
        "solve" => solve(
            g(a, "M"),
            g(a, "R"),
            g(a, "h"),
            g(a, "ee"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "vx"),
            g(a, "vy"),
            g(a, "omega_x"),
            g(a, "omega_y"),
            g(a, "omega_z"),
            max_steps_of(a),
            delta_p_of(a),
        )
        .map(|t| tuple5(&t).to_vec()),
        "solve_paper" => solve_paper(
            g(a, "M"),
            g(a, "R"),
            g(a, "h"),
            g(a, "ee"),
            g(a, "mu_s"),
            g(a, "mu_w"),
            g(a, "v0"),
            g(a, "alpha"),
            g(a, "omega0S"),
            g(a, "omega0T"),
            max_steps_of(a),
            delta_p_of(a),
        )
        .map(|t| tuple5(&t).to_vec()),
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn edge_cases() {
    let t = load_table("c16/edge_cases.json");
    let mut tables = Tables::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    run_table(&t, |case: &Case| {
        let fn_name = str_of(&case.input["fn"]).to_string();
        let a = &case.input["args"];
        *counts.entry(fn_name.clone()).or_default() += 1;
        let tol = edge_tol(&fn_name);
        if fn_name == "solve_mathavan" {
            let table = tables.get(str_of(&a["table"]));
            let outcome = solve_mathavan_case(table, a);
            return check_outcome(case, outcome, |ball, out| {
                if ball.id != str_of(&out["id"]) {
                    return Err("ball id".to_string());
                }
                check_ball_state(ball, &out["state"], tol).or_else(|m| {
                    let want: Vec<f64> = mat3(&out["state"]["rvw"])
                        .iter()
                        .flatten()
                        .copied()
                        .collect();
                    let got: Vec<f64> = ball.state.rvw.iter().flatten().copied().collect();
                    let run = |args: &Value| {
                        solve_mathavan_case(table, args)
                            .ok()
                            .map(|b| b.state.rvw.iter().flatten().copied().collect())
                    };
                    if agrees_given_sensitivity(a, &got, &want, &run) {
                        Ok(())
                    } else {
                        Err(m)
                    }
                })
            });
        }
        let values = edge_values(&fn_name, a);
        check_outcome(case, values, |v, out| {
            let plain = check_list(v, out, tol);
            if plain.is_ok() || tol != Tol::Iter {
                return plain;
            }
            let run = |args: &Value| edge_values(&fn_name, args).ok();
            if agrees_given_sensitivity(a, v, &expected_list(out), &run) {
                Ok(())
            } else {
                plain
            }
        })
    });
    // Every function of model.py is exercised by the edge cases.
    for name in [
        "get_sin_and_cos_theta",
        "calculate_slip_speeds_and_angles",
        "update_velocity",
        "update_angular_velocity",
        "calculate_work_done",
        "compression_phase",
        "restitution_phase",
        "solve",
        "solve_paper",
        "solve_mathavan",
    ] {
        assert!(
            counts.get(name).copied().unwrap_or(0) > 0,
            "no edge case for {name}"
        );
    }
}

// ---------------------------------------------------------------------------
// unit tests of the ported behavior and quirks
// ---------------------------------------------------------------------------

#[test]
fn class_defaults_model_and_dim() {
    let l = Mathavan2010Linear::default();
    assert_eq!((l.max_steps, l.delta_p), (1000, 0.001));
    assert_eq!(l.model(), BallLCushionModel::MATHAVAN_2010);
    assert_eq!(l.dim(), Dim::TWO);
    let c = Mathavan2010Circular::default();
    assert_eq!((c.max_steps, c.delta_p), (1000, 0.001));
    assert_eq!(c.model(), BallCCushionModel::MATHAVAN_2010);
    assert_eq!(c.dim(), Dim::TWO);
    assert_eq!(c.model().value(), "mathavan_2010");
}

/// Quirk (inventory physics 14): the solver defaults differ from the class
/// defaults.
#[test]
fn solver_defaults_differ_from_class_defaults() {
    assert_eq!(DEFAULT_MAX_STEPS, 5000);
    assert_eq!(DEFAULT_DELTA_P, 0.0001);
    let l = Mathavan2010Linear::default();
    assert_ne!(l.max_steps, DEFAULT_MAX_STEPS);
    assert_ne!(l.delta_p, DEFAULT_DELTA_P);
}

#[test]
fn zero_divisions_raise() {
    let zd = |r: Result<_>| -> bool { matches!(r, Err(Error::ZeroDivision(_))) };
    let (st, ct) = get_sin_and_cos_theta(0.036, 0.028575).unwrap();
    assert!(zd(get_sin_and_cos_theta(0.036, 0.0).map(|_| ())));
    assert!(zd(get_sin_and_cos_theta(0.036, -0.0).map(|_| ())));
    assert!(zd(update_velocity(
        0.0, 0.2, 0.2, st, ct, 0.4, 1.5, 1.0, 4.0, 0.001
    )
    .map(|_| ())));
    assert!(zd(update_angular_velocity(
        0.17, 0.0, 0.2, 0.2, st, ct, 1.0, 2.0, 3.0, 1.0, 4.0, 0.001
    )
    .map(|_| ())));
    assert!(zd(compression_phase(
        0.17, 0.028575, 0.2, 0.2, st, ct, 0.4, 1.5, -20.0, 5.0, 3.0, 0, 0.001
    )
    .map(|_| ())));
    assert!(zd(restitution_phase(
        0.17, 0.028575, 0.2, 0.2, st, ct, 0.4, -1.5, -20.0, 5.0, 3.0, 0.1, 0, 0.001
    )
    .map(|_| ())));
}

#[test]
fn step_caps_raise_runtime_error_with_the_python_text() {
    let (st, ct) = get_sin_and_cos_theta(0.036, 0.028575).unwrap();
    // A negative max_steps makes the cap `10 * max_steps` negative: the first
    // step already exceeds it.
    let e = compression_phase(
        0.17, 0.028575, 0.2, 0.2, st, ct, 0.4, 1.5, -20.0, 5.0, 3.0, -1, 0.0001,
    )
    .unwrap_err();
    assert_eq!(e.python_name(), "RuntimeError");
    assert!(
        e.to_string()
            .contains("Solution not found in compression phase")
    );
    let e = restitution_phase(
        0.17, 0.028575, 0.2, 0.2, st, ct, 0.4, -1.5, -20.0, 5.0, 3.0, 0.5, -1, 0.0001,
    )
    .unwrap_err();
    assert_eq!(e.python_name(), "RuntimeError");
    assert!(
        e.to_string()
            .contains("Solution not found in restitution phase")
    );
}

#[test]
fn infinite_alpha_raises_value_error_in_solve_paper_only() {
    let args = |alpha: f64| {
        solve_paper(
            0.170097, 0.028575, 0.0371, 0.85, 0.2, 0.2, 2.0, alpha, 10.0, -8.0, 1000, 0.001,
        )
    };
    assert_eq!(args(f64::INFINITY).unwrap_err().python_name(), "ValueError");
    assert_eq!(
        args(f64::NEG_INFINITY).unwrap_err().python_name(),
        "ValueError"
    );
    // NaN does not raise in math.cos / math.sin: the loops are skipped and NaN comes out.
    let t = args(f64::NAN).unwrap();
    assert!(t.0.is_nan() && t.1.is_nan());
}

/// A ball that moves away from the cushion (`vy <= 0`): the compression phase
/// does not run, the work is zero and so is the target of the restitution
/// phase; the state comes back unchanged.
#[test]
fn ball_moving_away_is_returned_unchanged() {
    let (st, ct) = get_sin_and_cos_theta(0.036, 0.028575).unwrap();
    let t = compression_phase(
        0.170097, 0.028575, 0.2, 0.2, st, ct, 0.4, -1.5, -20.0, 5.0, 3.0, 1000, 0.001,
    )
    .unwrap();
    assert_eq!(t, (0.4, -1.5, -20.0, 5.0, 3.0, 0.0));
    let t = solve(
        0.170097, 0.028575, 0.036, 0.85, 0.2, 0.2, 0.4, -1.5, -20.0, 5.0, 3.0, 1000, 0.001,
    )
    .unwrap();
    assert_eq!(t, (0.4, -1.5, -20.0, 5.0, 3.0));
}

/// Without friction the normal velocity is reversed and scaled by `ee`
/// (a sanity check of the integration, not a parity test).
#[test]
fn frictionless_head_on_hit_rebounds_with_the_restitution() {
    let (m, r, h, ee) = (0.170097, 0.028575, 0.0371, 0.85);
    let (vx, vy, ox, oy, oz) =
        solve(m, r, h, ee, 0.0, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0, 20000, 1e-6).unwrap();
    assert!(vx.abs() < 1e-9, "vx = {vx}");
    assert!((vy + ee * 1.5).abs() < 1e-3, "vy = {vy}");
    assert!(ox.abs() < 1e-9 && oy.abs() < 1e-9 && oz.abs() < 1e-9);
}

/// `solve_mathavan` replaces the whole state: the time is back to the default
/// of `BallState(rvw, s)`, `t = 0` (see the `solve` rows of the cushion
/// fixtures, whose balls start at `t = 0.5`); id and parameters are kept.
#[test]
fn solve_mathavan_resets_t_and_keeps_id_and_params() {
    let mut tables = Tables::new();
    let table = tables.get("7 Ft Showood");
    let seg = &table.cushion_segments.linear["3"];
    let p = BallParams::default();
    let mut ball = Ball::from_fields(
        "7",
        BallState::new(
            [[0.0286, 0.5, p.R], [-1.0, 0.1, 0.0], [0.0, 0.0, 0.0]],
            constants::SLIDING,
            0.5,
        ),
        p,
        None,
        BallOrientation {
            pos: [1.0, 0.0, 0.0, 0.0],
            sphere: [1.0, 0.0, 0.0, 0.0],
        },
        BallHistory::default(),
        BallHistory::default(),
    );
    let before = ball.clone();
    solve_mathavan(&mut ball, seg, 1000, 0.001).unwrap();
    assert_eq!(ball.state.t, 0.0);
    assert_eq!(ball.id, "7");
    assert_eq!(ball.params, before.params);
    assert_eq!(ball.state.rvw[0], before.state.rvw[0]);
    assert!(
        ball.state.rvw[1][0] > 0.0,
        "the ball must leave the cushion"
    );
    // The input is not modified through any other path.
    assert_eq!(before.state.t, 0.5);
}

/// The ball on the axis of a circular cushion has no normal: NaN everywhere,
/// no error (numba array division does not raise); the motion state of a NaN
/// velocity is "airborne".
#[test]
fn ball_on_the_axis_of_a_circular_cushion_gives_nan() {
    let mut tables = Tables::new();
    let table = tables.get("7 Ft Showood");
    let seg = &table.cushion_segments.circular["11t"];
    let p = BallParams::default();
    let mut ball = Ball::from_fields(
        "1",
        BallState::new(
            [
                [seg.center[0], seg.center[1], p.R],
                [1.0, 0.5, 0.0],
                [0.0, 0.0, 0.0],
            ],
            constants::SLIDING,
            0.0,
        ),
        p,
        None,
        BallOrientation {
            pos: [1.0, 0.0, 0.0, 0.0],
            sphere: [1.0, 0.0, 0.0, 0.0],
        },
        BallHistory::default(),
        BallHistory::default(),
    );
    Mathavan2010Circular::default()
        .solve(&mut ball, seg)
        .unwrap();
    assert!(ball.state.rvw[1][0].is_nan());
    assert_eq!(ball.state.s, constants::AIRBORNE);
}
