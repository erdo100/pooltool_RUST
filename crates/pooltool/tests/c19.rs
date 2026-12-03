//! Tests of work package C19: ball-ball, ball-table and stick-ball detection
//! (`evolution/event_based/detect/{ball_ball, ball_table, stick_ball}`).
//!
//! * Fixtures of the oracle, every case, class `Iter` (one detector time: a
//!   polynomial root), `Unit` (selecting a root) or
//!   `Exact` (event types, ids): `unit/detect/get_smallest_approaching_root`,
//!   `get_smallest_approaching_root_realistic`, `ball_ball_collision_time`,
//!   `ball_ball_collision_time_2d`, `ball_table_collision_time`, and the system
//!   tables `system_get_next_ball_ball_event_2d`, `..._3d`,
//!   `system_get_next_ball_table_event`, `system_get_next_stick_ball_event`.
//! * `tests/evolution/event_based/test_ball_ball.py`, `test_ball_table.py` and
//!   `test_stick_ball.py` of upstream, ported case by case (same names,
//!   snake_case). `test_landing_on_a_ball_resolves_both_events` runs
//!   `simulate` and `build_3d_engine`, which belong to C22; here its detection
//!   half is checked (`landing_on_a_ball_both_events_are_due_at_once`) and the
//!   simulation half is left to C22.
//! * Unit tests for every quirk of the package.
//!
//! `Ball::create` draws four numbers from the numpy stream; no test here
//! depends on the numbers, so no test holds the stream.

#![allow(non_snake_case)]

use num_complex::Complex64;
use pooltool::compat::IndexMap;
use pooltool::constants::{
    AIRBORNE, MotionState, OFF_TABLE, POCKETED, ROLLING, SLIDING, SPINNING, STATIONARY,
};
use pooltool::error::{Error, Result};
use pooltool::events::datatypes::{Event, EventType};
use pooltool::evolution::event_based::cache::CollisionCache;
use pooltool::evolution::event_based::detect::ball_ball::{
    ball_ball_collision_time, ball_ball_collision_time_2d, get_next_ball_ball_event,
    get_smallest_approaching_root,
};
use pooltool::evolution::event_based::detect::ball_table::{
    ball_table_collision_time, get_next_ball_table_event,
};
use pooltool::evolution::event_based::detect::stick_ball::get_next_stick_ball_event;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::{Cue, CueState};
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::physics::evolve::evolve_ball_motion;
use pooltool::physics::utils::get_airborne_time;
use pooltool::ptmath::roots::quadratic;
use pooltool::ptmath::utils::cross;
use pooltool::serialize::{SerializeFormat, Structure, Value};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Case, load_table, run_table};
use pooltool::testkit::tol::{Tol, check_slice};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The fixture JSON as a [`Value`] tree: the strings `"NaN"`, `"Infinity"` and
/// `"-Infinity"` are floats.
fn to_value(v: &J) -> Value {
    match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().expect("f64")),
        },
        J::String(s) => match s.as_str() {
            "NaN" => Value::Float(f64::NAN),
            "Infinity" => Value::Float(f64::INFINITY),
            "-Infinity" => Value::Float(f64::NEG_INFINITY),
            other => Value::Str(other.to_string()),
        },
        J::Array(items) => Value::List(items.iter().map(to_value).collect()),
        J::Object(map) => Value::Map(map.iter().map(|(k, x)| (k.clone(), to_value(x))).collect()),
    }
}

fn f(v: &J) -> f64 {
    fixtures::f64_of(v)
}

/// `{"id", "state", "params"}` of the oracle (`dump_ball`).
fn ball_of(d: &J) -> Ball {
    Ball {
        id: d["id"].as_str().unwrap().to_string(),
        state: BallState::structure(&to_value(&d["state"]), SerializeFormat::JSON)
            .expect("ball state"),
        params: BallParams::structure(&to_value(&d["params"]), SerializeFormat::JSON)
            .expect("ball params"),
        ballset: None,
        initial_orientation: BallOrientation {
            pos: [1.0; 4],
            sphere: [1.0; 4],
        },
        history: BallHistory::default(),
        history_cts: BallHistory::default(),
    }
}

/// `{"cue", "table": {"name", ..}, "balls": [..], "t"}` of the oracle
/// (`dump_system_input`, table replaced by its name).
fn system_of(d: &J) -> System {
    let cue = Cue::structure(&to_value(&d["cue"]), SerializeFormat::JSON).expect("cue");
    let balls: Vec<Ball> = d["balls"].as_array().unwrap().iter().map(ball_of).collect();
    let table =
        Table::prebuilt(TableName::from_value(d["table"]["name"].as_str().unwrap()).unwrap())
            .unwrap();
    let mut system = System::from_ball_list(cue, table, balls).expect("system");
    system.t = f(&d["t"]);
    system
}

fn rvw_of(v: &J) -> [[f64; 3]; 3] {
    fixtures::mat3(v)
}

fn complex_roots(v: &J) -> Vec<Complex64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let (re, im) = fixtures::complex(c);
            Complex64::new(re, im)
        })
        .collect()
}

/// `p12` of the oracle as a `(3, n)` array with `n` 2 or 3, run through the
/// generic function.
fn smallest_approaching_root_of(roots: &[Complex64], p12: &J) -> f64 {
    let rows: Vec<Vec<f64>> = p12.as_array().unwrap().iter().map(fixtures::f64s).collect();
    assert_eq!(rows.len(), 3);
    match rows[0].len() {
        2 => {
            let p: [[f64; 2]; 3] = std::array::from_fn(|i| [rows[i][0], rows[i][1]]);
            get_smallest_approaching_root(roots, &p)
        }
        3 => {
            let p: [[f64; 3]; 3] = std::array::from_fn(|i| [rows[i][0], rows[i][1], rows[i][2]]);
            get_smallest_approaching_root(roots, &p)
        }
        n => panic!("p12 with {n} columns"),
    }
}

/// The `{event_type, time, ids}` of a case, against an event.
fn check_brief(event: &Event, out: &J) -> std::result::Result<(), String> {
    let expected_type = out["event_type"].as_str().unwrap();
    if event.event_type.value() != expected_type {
        return Err(format!(
            "event type {} vs expected {expected_type}",
            event.event_type.value()
        ));
    }
    let expected_ids: Vec<String> = out["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_string())
        .collect();
    if event.ids() != expected_ids {
        return Err(format!(
            "ids {:?} vs expected {expected_ids:?}",
            event.ids()
        ));
    }
    check_slice(&[event.time], &[f(&out["time"])], Tol::Iter, "time")
}

/// A detector time is the root of a quartic or quadratic polynomial: class
/// `Iter` (a root near a double root moves by far more than an ulp when the
/// coefficients move by one, CONTRACT.md 5.6).
fn check_f64_out(case: &Case, actual: Result<f64>) -> std::result::Result<(), String> {
    fixtures::check_outcome(case, actual, |t, out| {
        check_slice(&[*t], &[f(out)], Tol::Iter, "time")
    })
}

fn isclose(a: f64, b: f64) -> bool {
    // numpy: |a - b| <= atol + rtol * |b|
    (a - b).abs() <= 1e-8 + 1e-5 * b.abs()
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        isclose(actual, expected),
        "actual={actual}, expected={expected}"
    );
}

fn table_default() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

fn ball_at(id: &str, xy: [f64; 2]) -> Ball {
    Ball::create(id, Some(xy), None, BallParams::default())
}

fn ball_with_radius(id: &str, xy: [f64; 2], R: f64) -> Ball {
    let params = BallParams {
        R,
        ..BallParams::default()
    };
    Ball::create(id, Some(xy), None, params)
}

/// `_make_rolling_ball` of the upstream tests.
fn make_rolling_ball(id: &str, xy: [f64; 2], velocity: f64) -> Ball {
    let mut ball = ball_at(id, xy);
    let v = [0.0, velocity, 0.0];
    let w = cross(&[0.0, 0.0, 1.0], &v).map(|x| x / ball.params.R);
    ball.state.rvw[1] = v;
    ball.state.rvw[2] = w;
    ball.state.s = ROLLING;
    ball
}

/// `System(cue=cue, table=table, balls={"cue": .., "1": ..})`.
fn system_of_balls(cue: Cue, table: Table, balls: Vec<Ball>) -> System {
    System::from_ball_list(cue, table, balls).expect("system")
}

fn detect_ball_ball(system: &System, is_3d: bool) -> Event {
    get_next_ball_ball_event(system, &mut CollisionCache::create(), is_3d).expect("detect")
}

fn direct_2d(a: &Ball, b: &Ball, mu1: f64, mu2: f64) -> f64 {
    ball_ball_collision_time_2d(
        &a.state.rvw,
        &b.state.rvw,
        a.state.s,
        b.state.s,
        mu1,
        mu2,
        a.params.m,
        b.params.m,
        a.params.g,
        b.params.g,
        a.params.R,
    )
    .expect("2d time")
}

fn state_with(s: MotionState, rvw: [[f64; 3]; 3]) -> BallState {
    BallState::new(rvw, s, 0.0)
}

// ---------------------------------------------------------------------------
// Fixture tables
// ---------------------------------------------------------------------------

#[test]
fn get_smallest_approaching_root_matches_the_oracle() {
    let table = load_table("unit/detect/get_smallest_approaching_root.json");
    assert_eq!(table.cases.len(), 250);
    run_table(&table, |case| {
        let roots = complex_roots(&case.input["roots"]);
        let t = smallest_approaching_root_of(&roots, &case.input["p12"]);
        fixtures::check_outcome(case, Ok(t), |t, out| {
            check_slice(&[*t], &[f(out)], Tol::Unit, "time")
        })
    });
}

#[test]
fn get_smallest_approaching_root_realistic_matches_the_oracle() {
    let table = load_table("unit/detect/get_smallest_approaching_root_realistic.json");
    assert_eq!(table.cases.len(), 320);
    run_table(&table, |case| {
        let roots = complex_roots(&case.input["roots"]);
        let t = smallest_approaching_root_of(&roots, &case.input["p12"]);
        fixtures::check_outcome(case, Ok(t), |t, out| {
            check_slice(&[*t], &[f(out)], Tol::Unit, "time")
        })
    });
}

#[test]
fn ball_ball_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_ball_collision_time.json");
    assert_eq!(table.cases.len(), 320);
    run_table(&table, |case| {
        let b1 = ball_of(&case.input["ball1"]);
        let b2 = ball_of(&case.input["ball2"]);
        check_f64_out(case, ball_ball_collision_time(&b1, &b2))
    });
}

#[test]
fn ball_ball_collision_time_2d_matches_the_oracle() {
    let table = load_table("unit/detect/ball_ball_collision_time_2d.json");
    assert_eq!(table.cases.len(), 320);
    run_table(&table, |case| {
        let i = &case.input;
        let t = ball_ball_collision_time_2d(
            &rvw_of(&i["rvw1"]),
            &rvw_of(&i["rvw2"]),
            fixtures::i64_of(&i["s1"]),
            fixtures::i64_of(&i["s2"]),
            f(&i["mu1"]),
            f(&i["mu2"]),
            f(&i["m1"]),
            f(&i["m2"]),
            f(&i["g1"]),
            f(&i["g2"]),
            f(&i["R"]),
        );
        check_f64_out(case, t)
    });
}

#[test]
fn ball_table_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_table_collision_time.json");
    assert_eq!(table.cases.len(), 240);
    run_table(&table, |case| {
        let i = &case.input;
        let t = ball_table_collision_time(
            &rvw_of(&i["rvw"]),
            fixtures::i64_of(&i["s"]),
            f(&i["g"]),
            f(&i["R"]),
        );
        check_f64_out(case, Ok(t))
    });
}

fn system_table(rel: &str, n: usize, detect: impl Fn(&System) -> Result<Event>) {
    let table = load_table(rel);
    assert_eq!(table.cases.len(), n);
    run_table(&table, |case| {
        let system = system_of(&case.input["system"]);
        fixtures::check_outcome(case, detect(&system), check_brief)
    });
}

#[test]
fn get_next_ball_ball_event_2d_matches_the_oracle() {
    system_table(
        "unit/detect/system_get_next_ball_ball_event_2d.json",
        90,
        |s| get_next_ball_ball_event(s, &mut CollisionCache::create(), false),
    );
}

#[test]
fn get_next_ball_ball_event_3d_matches_the_oracle() {
    system_table(
        "unit/detect/system_get_next_ball_ball_event_3d.json",
        90,
        |s| get_next_ball_ball_event(s, &mut CollisionCache::create(), true),
    );
}

#[test]
fn get_next_ball_table_event_matches_the_oracle() {
    system_table(
        "unit/detect/system_get_next_ball_table_event.json",
        90,
        |s| get_next_ball_table_event(s, &mut CollisionCache::create()),
    );
}

#[test]
fn get_next_stick_ball_event_matches_the_oracle() {
    system_table(
        "unit/detect/system_get_next_stick_ball_event.json",
        90,
        |s| get_next_stick_ball_event(s, &mut CollisionCache::create()),
    );
}

#[test]
fn the_tables_exercise_finite_times_and_both_outcomes() {
    // The oracle tables must hold finite times as well as "never": otherwise a
    // detector that always answers infinity would pass them.
    for (rel, min_finite) in [
        ("unit/detect/ball_ball_collision_time.json", 30),
        ("unit/detect/ball_ball_collision_time_2d.json", 30),
        ("unit/detect/ball_table_collision_time.json", 30),
        ("unit/detect/get_smallest_approaching_root.json", 5),
    ] {
        let table = load_table(rel);
        let finite = table
            .cases
            .iter()
            .filter(|c| f(c.out.as_ref().unwrap()).is_finite())
            .count();
        assert!(finite >= min_finite, "{rel}: {finite} finite times");
        assert!(finite < table.cases.len(), "{rel}: no infinite time");
    }
    for rel in [
        "unit/detect/system_get_next_ball_ball_event_2d.json",
        "unit/detect/system_get_next_ball_ball_event_3d.json",
        "unit/detect/system_get_next_stick_ball_event.json",
    ] {
        let table = load_table(rel);
        let finite = table
            .cases
            .iter()
            .filter(|c| f(&c.out.as_ref().unwrap()["time"]).is_finite())
            .count();
        assert!(finite > 0, "{rel}: no finite time");
        assert!(finite < table.cases.len(), "{rel}: no infinite time");
    }
}

// ---------------------------------------------------------------------------
// Upstream tests/evolution/event_based/test_ball_ball.py
// ---------------------------------------------------------------------------

#[test]
fn test_sliding_ball_collision_time() {
    for is_3d in [true, false] {
        let table = table_default();
        let cue = Cue::default();
        let (w, l) = (table.w().unwrap(), table.l().unwrap());

        let cue_ball_position = (1.0 / 4.0) * l;
        let one_ball_position = (3.0 / 4.0) * l;
        let mut cue_ball = ball_at("cue", [w / 2.0, cue_ball_position]);
        let one_ball = ball_at("1", [w / 2.0, one_ball_position]);

        let distance =
            (one_ball_position - cue_ball_position).abs() - (cue_ball.params.R + one_ball.params.R);
        let speed = 5.0;

        cue_ball.state.rvw[1] = [0.0, speed, 0.0];
        cue_ball.state.s = SLIDING;

        // Constant sliding deceleration a = u_s*g.  d = speed*t - 0.5*a*t**2  =>
        // smaller positive root gives the collision time.
        let a = cue_ball.params.u_s * cue_ball.params.g;
        let expected = (speed - (speed * speed - 2.0 * a * distance).sqrt()) / a;

        let system = system_of_balls(cue, table, vec![cue_ball, one_ball]);
        let event = detect_ball_ball(&system, is_3d);
        assert_eq!(event.event_type, EventType::BALL_BALL);
        assert_close(event.time, expected);
    }
}

#[test]
fn test_parallel_rolling_balls_do_not_collide() {
    // Parallel rolling balls at fixed separation never collide.
    for is_3d in [true, false] {
        let table = table_default();
        let (w, l) = (table.w().unwrap(), table.l().unwrap());
        let cue_ball = make_rolling_ball("cue", [w / 2.0, l / 4.0], 1.0);
        let one_ball = make_rolling_ball("1", [w / 2.0, 3.0 * l / 4.0], 1.0);

        let system = system_of_balls(
            Cue::default(),
            table,
            vec![cue_ball.clone(), one_ball.clone()],
        );
        let event = detect_ball_ball(&system, is_3d);
        assert_eq!(event.time, f64::INFINITY);

        if !is_3d {
            let actual = direct_2d(
                &cue_ball,
                &one_ball,
                cue_ball.params.u_r,
                one_ball.params.u_r,
            );
            assert_eq!(actual, f64::INFINITY);
        }
    }
}

#[test]
fn test_parallel_rolling_balls_collide_from_quadratic_root_2d() {
    // The 2D detector handles finite roots when the quartic term is zero.
    let table = table_default();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());

    let cue_ball = make_rolling_ball("cue", [w / 2.0, l / 4.0], 2.0);
    let R = cue_ball.params.R;
    let center_gap = 4.0 * R;
    let one_ball = make_rolling_ball("1", [w / 2.0, l / 4.0 + center_gap], 1.0);

    let expected = (center_gap - 2.0 * R) / (cue_ball.state.rvw[1][1] - one_ball.state.rvw[1][1]);

    let system = system_of_balls(Cue::default(), table, vec![cue_ball, one_ball]);
    let event = detect_ball_ball(&system, false);
    assert_close(event.time, expected);
}

#[test]
fn test_tangent_parallel_rolling_balls_only_collide_when_closing() {
    for (cue_velocity, one_velocity, expected) in [
        (2.0, 1.0, 0.0),
        (1.0, 1.0, f64::INFINITY),
        (1.0, 2.0, f64::INFINITY),
    ] {
        for is_3d in [true, false] {
            let cue_ball = make_rolling_ball("cue", [0.0, 0.0], cue_velocity);
            let one_ball = make_rolling_ball("1", [0.0, 2.0 * cue_ball.params.R], one_velocity);

            let system = system_of_balls(
                Cue::default(),
                table_default(),
                vec![cue_ball.clone(), one_ball.clone()],
            );

            let direct = direct_2d(
                &cue_ball,
                &one_ball,
                cue_ball.params.u_r,
                one_ball.params.u_r,
            );
            let event = detect_ball_ball(&system, is_3d);

            if expected == f64::INFINITY {
                assert_eq!(direct, f64::INFINITY);
                assert_eq!(event.time, f64::INFINITY);
            } else {
                assert_eq!(direct, expected);
                assert_eq!(event.time, expected);
            }
        }
    }
}

#[test]
fn test_get_smallest_approaching_root() {
    // Only roots where the balls are moving toward each other are collisions.
    //
    // The relative position moves along x as `x0 + v0 * t + q * t**2` and contact
    // happens at `|x| = 0.25`. The roots are those of `(q t^2 + v0 t + x0)^2 -
    // 0.25^2` (what `np.roots` returns upstream), found as the roots of
    // `q t^2 + v0 t + x0 = +-0.25`.
    let contact = 0.25;
    let cases = [
        // (id, x0, v0, q, expected)
        ("approaching-keeps-entry-not-exit", 0.5, -1.0, 0.0, 0.25),
        (
            "overlapping-only-exit-remains",
            0.1,
            -1.0,
            0.0,
            f64::INFINITY,
        ),
        ("touching-moving-apart", 0.25, 1.0, 0.0, f64::INFINITY),
        ("touching-moving-together", 0.25, -1.0, 0.0, 0.0),
        ("exit-while-accelerating", 0.2, -1.0, 2.0, f64::INFINITY),
    ];
    for (id, x0, v0, q, expected) in cases {
        let p12 = [[x0, 0.0], [v0, 0.0], [q, 0.0]];
        let mut roots = Vec::new();
        for sign in [contact, -contact] {
            for r in quadratic::solve(q, v0, x0 - sign) {
                if !r.re.is_nan() {
                    roots.push(r);
                }
            }
        }
        let actual = get_smallest_approaching_root(&roots, &p12);
        if expected.is_infinite() {
            assert_eq!(actual, f64::INFINITY, "{id}");
        } else {
            assert!(
                (actual - expected).abs() <= 1e-6 + 1e-6 * expected.abs(),
                "{id}: {actual}"
            );
        }
    }
}

#[test]
fn test_touching_balls_moving_apart_do_not_collide() {
    // A ball spinning away from the ball it touches is not a collision. The
    // radius is a power of two so the balls are exactly `2R` apart.
    for is_3d in [true, false] {
        let R = 2.0_f64.powi(-5);
        let mut cue_ball = ball_with_radius("cue", [0.5, 0.5], R);
        cue_ball.state.rvw[2] = [30.0, 0.0, 0.0];
        cue_ball.state.s = SLIDING;
        let one_ball = ball_with_radius("1", [0.5, 0.5 + 2.0 * R], R);

        let system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, one_ball]);
        let event = detect_ball_ball(&system, is_3d);
        assert_eq!(event.time, f64::INFINITY);
    }
}

#[test]
fn test_airborne_balls_colliding() {
    let table = table_default();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());

    let cue_ball_position = (1.0 / 4.0) * l;
    let one_ball_position = (3.0 / 4.0) * l;
    let mut cue_ball = ball_at("cue", [w / 2.0, cue_ball_position]);
    let mut one_ball = ball_at("1", [w / 2.0, one_ball_position]);

    let distance =
        (one_ball_position - cue_ball_position).abs() - (cue_ball.params.R + one_ball.params.R);
    let speed = 1.0;

    cue_ball.state.rvw[0][2] = 100.0;
    cue_ball.state.rvw[1] = [0.0, speed, 0.0];
    cue_ball.state.s = AIRBORNE;

    one_ball.state.rvw[0][2] = 100.0;
    one_ball.state.s = AIRBORNE;

    let system = system_of_balls(Cue::default(), table, vec![cue_ball, one_ball]);
    let event = detect_ball_ball(&system, true);
    assert_eq!(event.event_type, EventType::BALL_BALL);
    assert_close(event.time, distance / speed);
}

#[test]
fn test_ball_falls_on_top_of_ball() {
    let table = table_default();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());

    let mut one_ball = ball_at("1", [w / 2.0, l / 2.0]);
    one_ball.state.s = STATIONARY;

    let mut cue_ball = ball_at("cue", [w / 2.0, l / 2.0]);
    cue_ball.state.s = AIRBORNE;

    // Place cue ball 10 radii above one ball
    cue_ball.state.rvw[0][2] = 10.0 * cue_ball.params.R;

    // Since cue ball is landing on one ball instead of table, effective airborne
    // time is cue ball height minus one ball's diameter.
    let mut rvw_shifted = cue_ball.state.rvw;
    rvw_shifted[0][2] -= 2.0 * one_ball.params.R;
    let expected_time = get_airborne_time(&rvw_shifted, cue_ball.params.R, cue_ball.params.g);

    let system = system_of_balls(Cue::default(), table, vec![cue_ball, one_ball]);
    let event = detect_ball_ball(&system, true);
    assert_eq!(event.event_type, EventType::BALL_BALL);
    assert_close(event.time, expected_time);
}

#[test]
fn test_rolling_balls_uneven_radii_collision_geometry() {
    // Two rolling balls of different radii collide at a slanted line of centers.
    //
    // `System` asserts equal radii in its validator; upstream builds the system
    // inside `attrs.validators.disabled()`, here the fields are filled directly.
    let table = table_default();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());

    let R1 = 0.02;
    let R2 = 0.04;

    let mut ball1 = ball_with_radius("cue", [w / 2.0 - 0.3, l / 2.0], R1);
    let mut ball2 = ball_with_radius("1", [w / 2.0 + 0.3, l / 2.0], R2);

    let v1 = [1.0, 0.0, 0.0];
    let v2 = [-1.0, 0.0, 0.0];

    ball1.state.rvw[1] = v1;
    ball1.state.rvw[2] = cross(&[0.0, 0.0, 1.0], &v1).map(|x| x / R1);
    ball1.state.s = ROLLING;

    ball2.state.rvw[1] = v2;
    ball2.state.rvw[2] = cross(&[0.0, 0.0, 1.0], &v2).map(|x| x / R2);
    ball2.state.s = ROLLING;

    let mut balls = IndexMap::new();
    balls.insert("cue".to_string(), ball1.clone());
    balls.insert("1".to_string(), ball2.clone());
    let system = System {
        cue: Cue::default(),
        table,
        balls,
        t: 0.0,
        events: Vec::new(),
    };

    let event = detect_ball_ball(&system, true);
    assert_eq!(event.event_type, EventType::BALL_BALL);
    let t = event.time;
    assert!(t.is_finite(), "expected a finite collision time, got {t}");

    let evolve = |b: &Ball| {
        evolve_ball_motion(
            b.state.s,
            &b.state.rvw,
            b.params.R,
            b.params.m,
            b.params.u_s,
            b.params.u_sp(),
            b.params.u_r,
            b.params.g,
            t,
        )
        .unwrap()
        .0
    };
    let pos1 = evolve(&ball1)[0];
    let pos2 = evolve(&ball2)[0];

    let xy_dist = ((pos1[0] - pos2[0]).powi(2) + (pos1[1] - pos2[1]).powi(2)).sqrt();
    let dist_3d =
        ((pos1[0] - pos2[0]).powi(2) + (pos1[1] - pos2[1]).powi(2) + (pos1[2] - pos2[2]).powi(2))
            .sqrt();

    // At contact: xy_dist**2 + (R2 - R1)**2 = (R1 + R2)**2  =>  xy_dist = 2 * sqrt(R1 * R2)
    let expected_xy_dist = 2.0 * (R1 * R2).sqrt();
    assert!(
        isclose(xy_dist, expected_xy_dist),
        "xy_dist={xy_dist} should equal 2*sqrt(R1*R2)={expected_xy_dist}"
    );
    assert!(
        isclose(dist_3d, R1 + R2),
        "dist_3d={dist_3d} should equal R1+R2={}",
        R1 + R2
    );
}

// ---------------------------------------------------------------------------
// Upstream tests/evolution/event_based/test_ball_table.py
// ---------------------------------------------------------------------------

fn example_system() -> System {
    System::example().expect("example system")
}

fn first_ball_id(system: &System) -> String {
    system.balls.keys().next().unwrap().clone()
}

#[test]
fn test_no_airborne_balls_returns_inf_time() {
    // In a default 2D scene no ball is airborne, so the emitted event has time=inf.
    let system = example_system();
    let event = get_next_ball_table_event(&system, &mut CollisionCache::create()).unwrap();
    assert_eq!(event.event_type, EventType::BALL_TABLE);
    assert_eq!(event.time, f64::INFINITY);
}

#[test]
fn test_airborne_ball_returns_finite_time() {
    // An airborne ball at apex over the table returns the physics-derived drop time.
    let mut system = example_system();
    let id = first_ball_id(&system);
    {
        let ball = system.balls.get_mut(&id).unwrap();
        ball.state.rvw[0][2] = ball.params.R + 0.1;
        ball.state.rvw[1][2] = 0.0;
        ball.state.s = AIRBORNE;
    }
    let ball = &system.balls[&id];

    let event = get_next_ball_table_event(&system, &mut CollisionCache::create()).unwrap();

    let expected = get_airborne_time(&ball.state.rvw, ball.params.R, ball.params.g);
    assert_eq!(event.event_type, EventType::BALL_TABLE);
    assert_close(event.time, expected);
}

#[test]
fn test_returns_soonest_ball() {
    // When multiple balls are airborne, the one with the shortest drop time wins.
    let mut system = example_system();
    let ids: Vec<String> = system.balls.keys().cloned().collect();
    assert!(ids.len() >= 2);

    {
        let high = system.balls.get_mut(&ids[0]).unwrap();
        high.state.rvw[0][2] = high.params.R + 0.5;
        high.state.rvw[1][2] = 0.0;
        high.state.s = AIRBORNE;
    }
    {
        let low = system.balls.get_mut(&ids[1]).unwrap();
        low.state.rvw[0][2] = low.params.R + 0.05;
        low.state.rvw[1][2] = 0.0;
        low.state.s = AIRBORNE;
    }

    let event = get_next_ball_table_event(&system, &mut CollisionCache::create()).unwrap();

    assert_eq!(event.event_type, EventType::BALL_TABLE);
    assert_eq!(event.ids()[0], ids[1]);
}

#[test]
fn landing_on_a_ball_both_events_are_due_at_once() {
    // Detection half of `test_landing_on_a_ball_resolves_both_events`: a ball
    // touching down exactly as it touches another ball makes both events due at
    // `t = 0`. The simulation half (`simulate`, `build_3d_engine`) is C22's.
    let table = table_default();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let resting = ball_at("resting", [w / 2.0, l / 4.0]);

    let mut landing = Ball::create("landing", None, None, BallParams::default());
    let R = landing.params.R;
    landing.state.rvw[0] = [w / 2.0 - 2.0 * R + 1e-9, l / 4.0, R];
    landing.state.rvw[1] = [1.0, 0.0, -0.5];
    landing.state.s = AIRBORNE;

    let cue = Cue {
        cue_ball_id: "landing".to_string(),
        ..Cue::default()
    };
    let shot = system_of_balls(cue, table, vec![resting, landing]);

    let table_event = get_next_ball_table_event(&shot, &mut CollisionCache::create()).unwrap();
    assert_eq!(table_event.event_type, EventType::BALL_TABLE);
    assert_eq!(table_event.time, 0.0);
    assert_eq!(table_event.ids(), vec!["landing".to_string()]);

    let ball_event = detect_ball_ball(&shot, true);
    assert_eq!(ball_event.event_type, EventType::BALL_BALL);
    assert_eq!(ball_event.time, 0.0);
}

// ---------------------------------------------------------------------------
// Upstream tests/evolution/event_based/test_stick_ball.py
// ---------------------------------------------------------------------------

fn struck_system() -> System {
    let mut shot = example_system();
    shot.strike(CueState {
        V0: Some(2.0),
        phi: Some(90.0),
        ..CueState::default()
    })
    .unwrap();
    shot
}

#[test]
fn test_strike_is_detected_at_rest() {
    let system = struck_system();
    let event = get_next_stick_ball_event(&system, &mut CollisionCache::create()).unwrap();
    assert_eq!(event.time, 0.0);
}

#[test]
fn test_pocketed_cue_ball_is_not_struck() {
    // Regression: striking a pocketed cue ball looped forever. The strike
    // resolver keeps a ball below the cloth labelled pocketed, so the ball never
    // evolves, the clock stays at zero, and the system still reads as at rest.
    // Every detection then scheduled another strike at t=0.
    let mut system = struck_system();
    let id = system.cue.cue_ball_id.clone();
    {
        let cue_ball = system.balls.get_mut(&id).unwrap();
        cue_ball.state.rvw[0][2] = -0.1;
        cue_ball.state.s = POCKETED;
    }

    let event = get_next_stick_ball_event(&system, &mut CollisionCache::create()).unwrap();

    assert_eq!(event.time, f64::INFINITY);
}

// ---------------------------------------------------------------------------
// Unit tests for the quirks and the behavior the tables do not pin down
// ---------------------------------------------------------------------------

fn at_rest(xy: [f64; 2], id: &str) -> Ball {
    let mut b = ball_at(id, xy);
    b.state = state_with(STATIONARY, [[xy[0], xy[1], b.params.R], [0.0; 3], [0.0; 3]]);
    b
}

fn sliding_toward(id: &str, xy: [f64; 2], v: [f64; 3]) -> Ball {
    let mut b = ball_at(id, xy);
    b.state = state_with(SLIDING, [[xy[0], xy[1], b.params.R], v, [0.0; 3]]);
    b
}

#[test]
fn ball_ball_cache_keeps_a_computed_pair() {
    // A pair that is in the cache is not recomputed, even when the balls changed.
    let cue_ball = sliding_toward("cue", [0.5, 0.5], [0.0, 3.0, 0.0]);
    let one_ball = at_rest([0.5, 1.0], "1");
    let mut system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, one_ball]);
    let mut cache = CollisionCache::create();

    let first = get_next_ball_ball_event(&system, &mut cache, true).unwrap();
    assert!(first.time.is_finite());
    assert_eq!(cache.times[&EventType::BALL_BALL].len(), 1);

    system.balls.get_mut("cue").unwrap().state.rvw[1] = [1.0, 0.0, 0.0];
    let second = get_next_ball_ball_event(&system, &mut cache, true).unwrap();
    assert_eq!(second.time.to_bits(), first.time.to_bits());

    // A fresh cache sees the new velocity: the balls no longer meet.
    let fresh = get_next_ball_ball_event(&system, &mut CollisionCache::create(), true).unwrap();
    assert_eq!(fresh.time, f64::INFINITY);
}

#[test]
fn ball_ball_event_time_is_shot_time_plus_dtau() {
    let cue_ball = sliding_toward("cue", [0.5, 0.5], [0.0, 3.0, 0.0]);
    let one_ball = at_rest([0.5, 1.0], "1");
    let mut system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, one_ball]);
    let at_zero = detect_ball_ball(&system, true).time;
    system.t = 3.0;
    let later = detect_ball_ball(&system, true).time;
    assert_eq!(later, 3.0 + at_zero);
    assert_eq!(detect_ball_ball(&system, false).time, 3.0 + at_zero);
}

#[test]
fn ball_ball_pair_never_collides_when_a_ball_is_out_of_play() {
    for out in [POCKETED, OFF_TABLE] {
        let mut cue_ball = sliding_toward("cue", [0.5, 0.5], [0.0, 1.0, 0.0]);
        cue_ball.state.s = out;
        let one_ball = at_rest([0.5, 0.6], "1");
        let system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, one_ball]);
        for is_3d in [true, false] {
            let mut cache = CollisionCache::create();
            let event = get_next_ball_ball_event(&system, &mut cache, is_3d).unwrap();
            assert_eq!(event.time, f64::INFINITY);
            assert_eq!(
                cache.times[&EventType::BALL_BALL][&vec!["cue".to_string(), "1".to_string()]],
                f64::INFINITY
            );
        }
    }
}

#[test]
fn ball_ball_two_nontranslating_balls_never_collide_even_when_apart() {
    let mut a = at_rest([0.5, 0.5], "cue");
    a.state.s = SPINNING;
    let b = at_rest([0.5, 0.9], "1");
    let system = system_of_balls(Cue::default(), table_default(), vec![a, b]);
    assert_eq!(detect_ball_ball(&system, true).time, f64::INFINITY);
    assert_eq!(detect_ball_ball(&system, false).time, f64::INFINITY);
}

#[test]
fn ball_ball_overlapping_pair_collides_now_at_the_system_time() {
    let a = at_rest([0.5, 0.5], "cue");
    let b = at_rest([0.5, 0.5 + 0.03], "1"); // closer than 2R = 0.05715
    let mut system = system_of_balls(Cue::default(), table_default(), vec![a, b]);
    system.t = 1.25;
    for is_3d in [true, false] {
        // Both balls are stationary: the non-translating rule precedes the
        // overlap rule.
        assert_eq!(detect_ball_ball(&system, is_3d).time, f64::INFINITY);
    }
    // Make one ball move so that the overlap rule is reached.
    system.balls.get_mut("cue").unwrap().state =
        state_with(SLIDING, [[0.5, 0.5, 0.028575], [0.0, 0.1, 0.0], [0.0; 3]]);
    for is_3d in [true, false] {
        let event = detect_ball_ball(&system, is_3d);
        assert_eq!(event.event_type, EventType::BALL_BALL);
        assert_eq!(event.time, 1.25);
    }
}

#[test]
fn ball_ball_overlap_is_strict() {
    // Exactly `2R` apart is not overlapping (`<`): the detector computes a time.
    let R = 2.0_f64.powi(-5);
    let mut a = ball_with_radius("cue", [0.5, 0.5], R);
    a.state = state_with(SLIDING, [[0.5, 0.5, R], [0.0, 1.0, 0.0], [0.0; 3]]);
    let b = ball_with_radius("1", [0.5, 0.5 + 2.0 * R], R);
    let mut system = system_of_balls(Cue::default(), table_default(), vec![a, b]);
    system.t = 7.0;
    let event = detect_ball_ball(&system, true);
    assert_eq!(event.time, 7.0);
}

#[test]
fn ball_ball_picks_the_earliest_pair_and_the_first_of_equal_times() {
    // Three balls: "cue" slides toward "2" (far) and "1" (near).
    let cue_ball = sliding_toward("cue", [0.5, 0.3], [0.0, 2.0, 0.0]);
    let far = at_rest([0.5, 1.2], "2");
    let near = at_rest([0.5, 0.8], "1");
    let system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, far, near]);
    for is_3d in [true, false] {
        let event = detect_ball_ball(&system, is_3d);
        assert_eq!(event.ids(), vec!["cue".to_string(), "1".to_string()]);
    }

    // Two pairs with the same (infinite) time: the first pair in combination
    // order wins.
    let a = at_rest([0.2, 0.2], "cue");
    let b = at_rest([0.4, 0.4], "1");
    let c = at_rest([0.6, 0.6], "2");
    let system = system_of_balls(Cue::default(), table_default(), vec![a, b, c]);
    let event = detect_ball_ball(&system, true);
    assert_eq!(event.event_type, EventType::BALL_BALL);
    assert_eq!(event.time, f64::INFINITY);
    assert_eq!(event.ids(), vec!["cue".to_string(), "1".to_string()]);
}

#[test]
fn ball_ball_only_the_cue_ball_gives_the_null_event() {
    let system = system_of_balls(
        Cue::default(),
        table_default(),
        vec![at_rest([0.5, 0.5], "cue")],
    );
    let mut cache = CollisionCache::create();
    let event = get_next_ball_ball_event(&system, &mut cache, true).unwrap();
    assert_eq!(event.event_type, EventType::NONE);
    assert_eq!(event.time, f64::INFINITY);
    // The empty per-type cache was created all the same (`setdefault`).
    assert!(cache.times[&EventType::BALL_BALL].is_empty());
}

#[test]
fn ball_ball_nan_time_wins_only_when_first() {
    // Python's `min(cache, key=...)`: a NaN key never replaces the current best,
    // and a first NaN is never replaced. A NaN time needs a NaN system time (the
    // detectors never return NaN themselves: the root filter drops it).
    let moving = sliding_toward("1", [0.5, 0.5], [0.0, 3.0, 0.0]);
    let target = at_rest([0.5, 1.0], "2");
    let mut gone = at_rest([0.2, 0.2], "3");
    gone.state.s = POCKETED;

    // Pairs in order: (1, 2) NaN, (1, 3) inf, (2, 3) inf: the NaN stays.
    let cue = Cue {
        cue_ball_id: "1".to_string(),
        ..Cue::default()
    };
    let mut system = system_of_balls(
        cue.clone(),
        table_default(),
        vec![moving.clone(), target.clone(), gone.clone()],
    );
    system.t = f64::NAN;
    let event = detect_ball_ball(&system, true);
    assert!(event.time.is_nan());
    assert_eq!(event.ids(), vec!["1".to_string(), "2".to_string()]);

    // Pairs in order: (3, 1) inf, (3, 2) inf, (1, 2) NaN: the first inf stays.
    let mut system = system_of_balls(cue, table_default(), vec![gone, moving, target]);
    system.t = f64::NAN;
    let event = detect_ball_ball(&system, true);
    assert_eq!(event.time, f64::INFINITY);
    assert_eq!(event.ids(), vec!["3".to_string(), "1".to_string()]);
}

#[test]
fn ball_ball_unknown_motion_state_is_a_value_error_in_3d_only() {
    // 3D: `ball_position_polynomial` raises for a state that is none of the
    // seven. 2D: the state is treated like a moving one, no error.
    let mut a = sliding_toward("cue", [0.5, 0.5], [0.0, 1.0, 0.0]);
    a.state.s = 9;
    let b = at_rest([0.5, 1.0], "1");
    let system = system_of_balls(Cue::default(), table_default(), vec![a.clone(), b.clone()]);

    let err = get_next_ball_ball_event(&system, &mut CollisionCache::create(), true).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(matches!(
        ball_ball_collision_time(&a, &b),
        Err(Error::Value(_))
    ));
    assert!(get_next_ball_ball_event(&system, &mut CollisionCache::create(), false).is_ok());
}

#[test]
fn ball_ball_error_leaves_the_pairs_computed_before_in_the_cache() {
    // Pair ("cue", "1") is fine, pair ("cue", "2") raises: the first stays cached.
    let cue_ball = sliding_toward("cue", [0.5, 0.5], [0.0, 1.0, 0.0]);
    let one = at_rest([0.5, 1.0], "1");
    let mut two = sliding_toward("2", [0.2, 0.2], [0.0, 1.0, 0.0]);
    two.state.s = 9;
    let system = system_of_balls(Cue::default(), table_default(), vec![cue_ball, one, two]);
    let mut cache = CollisionCache::create();
    assert!(get_next_ball_ball_event(&system, &mut cache, true).is_err());
    let times = &cache.times[&EventType::BALL_BALL];
    assert_eq!(times.len(), 1);
    assert!(times.contains_key(&vec!["cue".to_string(), "1".to_string()]));
}

#[test]
fn ball_ball_2d_asserts_when_the_cubic_term_is_not_zero_for_a_zero_quartic_one() {
    // `a == 0.0` and `b != 0.0` (here NaN) hits `assert b == 0.0`: the second
    // ball rolls without friction at an infinite speed.
    let rvw1 = [[0.0, 0.0, 0.028575], [0.0; 3], [0.0; 3]];
    let rvw2 = [[1.0, 0.0, 0.028575], [f64::INFINITY, 0.0, 0.0], [0.0; 3]];
    let r = ball_ball_collision_time_2d(
        &rvw1, &rvw2, STATIONARY, ROLLING, 0.01, 0.0, 0.17, 0.17, 9.81, 9.81, 0.028575,
    );
    assert!(matches!(r, Err(Error::Assertion(_))), "{r:?}");
}

#[test]
fn ball_ball_3d_asserts_when_the_cubic_term_is_not_zero_for_a_zero_quartic_one() {
    // `C[4] == 0.0` and `C[3] != 0.0` (NaN) hits `assert C[3] == 0.0`: airborne
    // balls without gravity, one of them at an infinite speed.
    let mut a = ball_at("cue", [0.0, 0.0]);
    a.params.g = 0.0;
    a.state = state_with(
        AIRBORNE,
        [[0.0, 0.0, 0.1], [f64::INFINITY, 0.0, 0.0], [0.0; 3]],
    );
    let mut b = ball_at("1", [1.0, 0.0]);
    b.params.g = 0.0;
    b.state = state_with(AIRBORNE, [[1.0, 0.0, 0.1], [0.0; 3], [0.0; 3]]);
    let r = ball_ball_collision_time(&a, &b);
    assert!(matches!(r, Err(Error::Assertion(_))), "{r:?}");
}

#[test]
fn ball_ball_2d_airborne_state_is_treated_as_moving() {
    // The 2D function only excludes four states; an airborne ball takes the
    // moving branch (with `mu` given by the caller).
    let a = sliding_toward("cue", [0.5, 0.5], [0.0, 3.0, 0.0]);
    let mut b = at_rest([0.5, 1.0], "1");
    b.state = state_with(AIRBORNE, [[0.5, 1.0, 0.028575], [0.0; 3], [0.0; 3]]);
    let t = direct_2d(&a, &b, a.params.u_s, b.params.u_r);
    assert!(t.is_finite());
}

#[test]
fn get_smallest_approaching_root_edge_cases() {
    let p12 = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
    // No roots.
    assert_eq!(get_smallest_approaching_root(&[], &p12), f64::INFINITY);
    // A NaN root is skipped (`0.0 <= t` is false).
    let nan = Complex64::new(f64::NAN, 0.0);
    assert_eq!(get_smallest_approaching_root(&[nan], &p12), f64::INFINITY);
    // Negative roots are skipped, a complex root is not real.
    let neg = Complex64::new(-1.0, 0.0);
    let complex = Complex64::new(0.5, 0.5);
    assert_eq!(
        get_smallest_approaching_root(&[neg, complex], &p12),
        f64::INFINITY
    );
    // The smaller of two qualifying roots wins, whatever the order.
    let r1 = Complex64::new(0.25, 0.0);
    let r2 = Complex64::new(0.75, 0.0);
    // r(t) = 1 - t, v = -1: closing = -(1 - t) < 0 for t < 1: both qualify.
    assert_eq!(get_smallest_approaching_root(&[r2, r1], &p12), 0.25);
    assert_eq!(get_smallest_approaching_root(&[r1, r2], &p12), 0.25);
    // A root at exactly closing == 0 does not qualify (`>= 0.0` is skipped).
    let r3 = Complex64::new(1.0, 0.0);
    assert_eq!(get_smallest_approaching_root(&[r3], &p12), f64::INFINITY);
    // The imaginary tolerance of `is_real_number`: |im| < 1e-9 for |re| > 1e-3.
    let nearly = Complex64::new(0.5, 5e-10);
    assert_eq!(get_smallest_approaching_root(&[nearly], &p12), 0.5);
    let not_quite = Complex64::new(0.5, 2e-9);
    assert_eq!(
        get_smallest_approaching_root(&[not_quite], &p12),
        f64::INFINITY
    );
}

#[test]
fn ball_table_time_is_infinite_unless_airborne() {
    let rvw = [[0.5, 0.5, 0.1], [0.0, 0.0, 0.0], [0.0; 3]];
    for s in [STATIONARY, SPINNING, SLIDING, ROLLING, POCKETED, OFF_TABLE] {
        assert_eq!(
            ball_table_collision_time(&rvw, s, 9.81, 0.028575),
            f64::INFINITY
        );
    }
    let t = ball_table_collision_time(&rvw, AIRBORNE, 9.81, 0.028575);
    assert!(t.is_finite() && t > 0.0);
    // `g == 0` never lands.
    assert_eq!(
        ball_table_collision_time(&rvw, AIRBORNE, 0.0, 0.028575),
        f64::INFINITY
    );
}

#[test]
fn ball_table_quirk_complex_roots_give_the_larger_real_part() {
    // Q-Y6 (`get_airborne_time`): a ball that never reaches the plane gets the
    // larger real part of the complex roots as its time, not infinity. A ball
    // rising away below the plane's reach (z below R, no vertical speed, falling
    // upward under negative g) is such a case; the detector passes it on.
    let rvw = [[0.5, 0.5, 0.01], [0.0, 0.0, 0.0], [0.0; 3]];
    let t = ball_table_collision_time(&rvw, AIRBORNE, -9.81, 0.028575);
    assert_eq!(t, get_airborne_time(&rvw, 0.028575, -9.81));
}

#[test]
fn ball_table_cache_keeps_a_computed_ball() {
    let mut system = example_system();
    let id = first_ball_id(&system);
    let mut cache = CollisionCache::create();
    let first = get_next_ball_table_event(&system, &mut cache).unwrap();
    assert_eq!(first.time, f64::INFINITY);
    assert_eq!(
        cache.times[&EventType::BALL_TABLE].len(),
        system.balls.len()
    );

    {
        let ball = system.balls.get_mut(&id).unwrap();
        ball.state.rvw[0][2] = ball.params.R + 0.1;
        ball.state.s = AIRBORNE;
    }
    // Stale cache: still infinite. Fresh cache: finite.
    assert_eq!(
        get_next_ball_table_event(&system, &mut cache).unwrap().time,
        f64::INFINITY
    );
    assert!(
        get_next_ball_table_event(&system, &mut CollisionCache::create())
            .unwrap()
            .time
            .is_finite()
    );
}

#[test]
fn ball_table_time_is_shot_time_plus_dtau_and_ties_go_to_the_first_ball() {
    let mut system = example_system();
    system.t = 2.5;
    let event = get_next_ball_table_event(&system, &mut CollisionCache::create()).unwrap();
    assert_eq!(event.time, f64::INFINITY);
    // All balls tie at infinity: the first ball is the agent.
    assert_eq!(event.ids(), vec![first_ball_id(&system)]);

    let id = first_ball_id(&system);
    {
        let ball = system.balls.get_mut(&id).unwrap();
        ball.state.rvw[0][2] = ball.params.R + 0.1;
        ball.state.rvw[1][2] = 0.0;
        ball.state.s = AIRBORNE;
    }
    let ball = &system.balls[&id];
    let dtau = get_airborne_time(&ball.state.rvw, ball.params.R, ball.params.g);
    let event = get_next_ball_table_event(&system, &mut CollisionCache::create()).unwrap();
    assert_eq!(event.time, 2.5 + dtau);
}

#[test]
fn stick_ball_event_ids_and_agents() {
    let system = struck_system();
    let event = get_next_stick_ball_event(&system, &mut CollisionCache::create()).unwrap();
    assert_eq!(event.event_type, EventType::STICK_BALL);
    assert_eq!(
        event.ids(),
        vec![system.cue.id.clone(), system.cue.cue_ball_id.clone()]
    );
}

#[test]
fn stick_ball_needs_rest_time_zero_and_a_queued_strike() {
    let ids = |s: &System| {
        get_next_stick_ball_event(s, &mut CollisionCache::create())
            .unwrap()
            .time
    };

    // V0 == 0: no strike queued.
    let mut system = struck_system();
    system.cue.V0 = 0.0;
    assert_eq!(ids(&system), f64::INFINITY);

    // t != 0.
    let mut system = struck_system();
    system.t = 0.5;
    assert_eq!(ids(&system), f64::INFINITY);

    // Off the table.
    let mut system = struck_system();
    let id = system.cue.cue_ball_id.clone();
    system.balls.get_mut(&id).unwrap().state.s = OFF_TABLE;
    assert_eq!(ids(&system), f64::INFINITY);

    // Energy in the system (a moving ball in play).
    let mut system = struck_system();
    let other: String = system
        .balls
        .keys()
        .find(|k| **k != system.cue.cue_ball_id)
        .unwrap()
        .clone();
    {
        let b = system.balls.get_mut(&other).unwrap();
        b.state.rvw[1] = [1.0, 0.0, 0.0];
        b.state.s = SLIDING;
    }
    assert_eq!(ids(&system), f64::INFINITY);

    // A pocketed ball with energy does not count: the strike is queued.
    system.balls.get_mut(&other).unwrap().state.s = POCKETED;
    assert_eq!(ids(&system), 0.0);
}

#[test]
fn stick_ball_cache_keeps_the_first_answer() {
    let mut system = struck_system();
    let mut cache = CollisionCache::create();
    let first = get_next_stick_ball_event(&system, &mut cache).unwrap();
    assert_eq!(first.time, 0.0);
    // The system changes, the cached time stays (also the early return).
    system.cue.V0 = 0.0;
    system.t = 1.0;
    let second = get_next_stick_ball_event(&system, &mut cache).unwrap();
    assert_eq!(second.time, 0.0);
    let ids = vec![system.cue.id.clone(), system.cue.cue_ball_id.clone()];
    assert_eq!(cache.times[&EventType::STICK_BALL][&ids], 0.0);
}

#[test]
fn stick_ball_cached_infinity_stays() {
    let mut system = struck_system();
    system.cue.V0 = 0.0;
    let mut cache = CollisionCache::create();
    assert_eq!(
        get_next_stick_ball_event(&system, &mut cache).unwrap().time,
        f64::INFINITY
    );
    system.cue.V0 = 2.0;
    assert_eq!(
        get_next_stick_ball_event(&system, &mut cache).unwrap().time,
        f64::INFINITY
    );
}

#[test]
fn stick_ball_unknown_cue_ball_is_a_key_error() {
    let mut system = struck_system();
    system.cue.cue_ball_id = "nobody".to_string();
    let err = get_next_stick_ball_event(&system, &mut CollisionCache::create()).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");
}
