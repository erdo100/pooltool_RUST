//! Work package C20: detection of ball-cushion, ball-pocket and ball-off-table
//! events (`evolution/event_based/detect/{ball_cushion, ball_pocket,
//! ball_off_table}.rs`).
//!
//! * the oracle's tables under `unit/detect/` (every case, tolerance class
//!   `Iter`: one detector time is a polynomial root, and off the reference
//!   platform a root near a double root moves by far more than an ulp when a
//!   coefficient moves by one),
//! * the upstream pytest files `test_ball_cushion.py`, `test_ball_pocket.py`
//!   and `test_ball_off_table.py`, case by case, with the same names in
//!   snake_case. The tests that run a whole simulation (`simulate`,
//!   `SimulationEngine`) or the ball-ball detector belong to C22 and C19 and
//!   are listed at the end of this file,
//! * unit tests for the quirks (quirk numbers of `port/inventory/physics.md`
//!   section 9).

#![allow(non_snake_case)]

use num_complex::Complex64;

use pooltool::compat::IndexMap;
use pooltool::constants::{self, AIRBORNE, OFF_TABLE, ROLLING, SLIDING, STATIONARY};
use pooltool::error::Error;
use pooltool::events::datatypes::{Event, EventType};
use pooltool::evolution::event_based::_utils::_system_has_energy;
use pooltool::evolution::event_based::cache::CollisionCache;
use pooltool::evolution::event_based::detect::ball_cushion::{
    ball_linear_cushion_segment_collision_time, ball_vertical_cylinder_collision_time,
    ball_vertical_plane_collision_time, get_next_ball_circular_cushion_event,
    get_next_ball_linear_cushion_event, min_key, select_ball_linear_cushion_segment_collision_root,
};
use pooltool::evolution::event_based::detect::ball_off_table::{
    ball_off_table_time, get_next_ball_off_table_event, off_table_bounds, pocket_circles,
};
use pooltool::evolution::event_based::detect::ball_pocket::{
    ball_pocket_collision_time, ball_pocket_collision_time_if_airborne, get_next_ball_pocket_event,
};
use pooltool::game::datatypes::GameType;
use pooltool::layouts::get_rack;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::components::{CircularCushionSegment, LinearCushionSegment, Pocket};
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::physics::evolve::evolve_ball_motion;
use pooltool::physics::utils::get_airborne_time;
use pooltool::ptmath;
use pooltool::serialize::{SerializeFormat, Structure, Value};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Case, load_table};
use pooltool::testkit::tol::{Tol, check_slice};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const R_DEFAULT: f64 = 0.028575;
const G_DEFAULT: f64 = 9.81;

type Check = std::result::Result<(), String>;

/// The fixture JSON as a [`Value`] tree (`"NaN"`, `"Infinity"` and
/// `"-Infinity"` are floats).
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

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).unwrap()).unwrap()
}

/// `{"cue", "table": {"name", ..}, "balls": [..], "t"}` of the oracle.
fn system_of(d: &J) -> System {
    let cue = Cue::structure(&to_value(&d["cue"]), SerializeFormat::JSON).expect("cue");
    let balls: Vec<Ball> = d["balls"].as_array().unwrap().iter().map(ball_of).collect();
    let mut system = System::from_ball_list(
        cue,
        table_named(d["table"]["name"].as_str().unwrap()),
        balls,
    )
    .expect("system");
    system.t = f(&d["t"]);
    system
}

fn rvw_of(v: &J) -> [[f64; 3]; 3] {
    fixtures::mat3(v)
}

/// A detector time is the root of a polynomial: class `Iter` (CONTRACT.md 5.6).
fn same_time(actual: f64, expected: &J, what: &str) -> Check {
    check_slice(&[actual], &[f(expected)], Tol::Iter, what)
}

/// `{"event_type", "time", "ids"}` of the oracle (`dump_event_brief`).
fn check_brief(event: &Event, exp: &J, what: &str) -> Check {
    let expected_type = EventType::from_value(exp["event_type"].as_str().unwrap()).unwrap();
    if event.event_type != expected_type {
        return Err(format!(
            "{what}: type {} expected {expected_type}",
            event.event_type
        ));
    }
    let ids: Vec<String> = exp["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    if event.ids() != ids {
        return Err(format!("{what}: ids {:?} expected {ids:?}", event.ids()));
    }
    same_time(event.time, &exp["time"], &format!("{what} time"))
}

/// pytest's `approx` (relative 1e-6, absolute 1e-12).
fn approx(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    (a - b).abs() <= f64::max(1e-6 * b.abs(), 1e-12)
}

#[track_caller]
fn assert_approx(a: f64, b: f64) {
    assert!(approx(a, b), "{a} != approx({b})");
}

fn pocket_table() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

// ---------------------------------------------------------------------------
// Fixtures: unit/detect
// ---------------------------------------------------------------------------

#[test]
fn select_ball_linear_cushion_segment_collision_root_matches_the_oracle() {
    let table = load_table("unit/detect/select_ball_linear_cushion_segment_collision_root.json");
    assert_eq!(table.cases.len(), 560);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let roots: Vec<Complex64> = case.input["roots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let (re, im) = fixtures::complex(r);
                Complex64::new(re, im)
            })
            .collect();
        let p = rvw_of(&case.input["p"]);
        let c = fixtures::vec3(&case.input["c"]);
        let t = select_ball_linear_cushion_segment_collision_root(
            &roots,
            &p,
            &c,
            f(&case.input["cushion_length"]),
        );
        let out = case.out.as_ref().ok_or("no out")?;
        if t.is_finite() {
            finite += 1;
        }
        same_time(t, out, "root")
    });
    assert!(finite > 20, "only {finite} finite roots in the table");
}

#[test]
fn ball_vertical_plane_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_vertical_plane_collision_time.json");
    assert_eq!(table.cases.len(), 480);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let t = table_named(i["table"].as_str().unwrap());
        let cushion = &t.cushion_segments.linear[i["cushion"].as_str().unwrap()];
        let outcome = ball_vertical_plane_collision_time(
            &rvw_of(&i["rvw"]),
            fixtures::i64_of(&i["s"]),
            cushion.lx(),
            cushion.ly(),
            cushion.l0(),
            &cushion.p1,
            &cushion.p2,
            cushion.direction,
            f(&i["mu"]),
            f(&i["m"]),
            f(&i["g"]),
            f(&i["R"]),
            cushion.nose_radius,
            cushion.height(),
        );
        fixtures::check_outcome(case, outcome, |t, out| {
            if t.is_finite() {
                finite += 1;
            }
            same_time(*t, out, "time")
        })
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn ball_linear_cushion_segment_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_linear_cushion_segment_collision_time.json");
    assert_eq!(table.cases.len(), 360);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let t = table_named(i["table"].as_str().unwrap());
        let cushion = &t.cushion_segments.linear[i["cushion"].as_str().unwrap()];
        let ball = ball_of(&i["ball"]);
        let outcome = ball_linear_cushion_segment_collision_time(&ball, cushion);
        fixtures::check_outcome(case, outcome, |t, out| {
            if t.is_finite() {
                finite += 1;
            }
            same_time(*t, out, "time")
        })
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn ball_vertical_cylinder_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_vertical_cylinder_collision_time.json");
    assert_eq!(table.cases.len(), 300);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let t = table_named(i["table"].as_str().unwrap());
        let cushion = &t.cushion_segments.circular[i["cushion"].as_str().unwrap()];
        let outcome = ball_vertical_cylinder_collision_time(
            &rvw_of(&i["rvw"]),
            fixtures::i64_of(&i["s"]),
            cushion.a(),
            cushion.b(),
            cushion.radius,
            f(&i["mu"]),
            f(&i["m"]),
            f(&i["g"]),
            f(&i["R"]),
            cushion.nose_radius,
            cushion.height(),
        );
        fixtures::check_outcome(case, outcome, |t, out| {
            if t.is_finite() {
                finite += 1;
            }
            same_time(*t, out, "time")
        })
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn ball_pocket_collision_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_pocket_collision_time.json");
    assert_eq!(table.cases.len(), 360);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let outcome = ball_pocket_collision_time(
            &rvw_of(&i["rvw"]),
            fixtures::i64_of(&i["s"]),
            f(&i["a"]),
            f(&i["b"]),
            f(&i["r"]),
            f(&i["mu"]),
            f(&i["m"]),
            f(&i["g"]),
            f(&i["R"]),
        );
        fixtures::check_outcome(case, outcome, |t, out| {
            if t.is_finite() {
                finite += 1;
            }
            same_time(*t, out, "time")
        })
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn ball_pocket_collision_time_if_airborne_matches_the_oracle() {
    let table = load_table("unit/detect/ball_pocket_collision_time_if_airborne.json");
    assert_eq!(table.cases.len(), 320);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let t = ball_pocket_collision_time_if_airborne(
            &rvw_of(&i["rvw"]),
            f(&i["a"]),
            f(&i["b"]),
            f(&i["r"]),
            f(&i["g"]),
            f(&i["R"]),
        );
        if t.is_finite() {
            finite += 1;
        }
        same_time(t, case.out.as_ref().ok_or("no out")?, "time")
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn ball_pocket_collision_time_airborne_dispatch_matches_the_oracle() {
    let table = load_table("unit/detect/ball_pocket_collision_time_airborne_dispatch.json");
    assert_eq!(table.cases.len(), 320);
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        assert_eq!(fixtures::i64_of(&i["s"]), AIRBORNE);
        let outcome = ball_pocket_collision_time(
            &rvw_of(&i["rvw"]),
            AIRBORNE,
            f(&i["a"]),
            f(&i["b"]),
            f(&i["r"]),
            f(&i["mu"]),
            f(&i["m"]),
            f(&i["g"]),
            f(&i["R"]),
        );
        fixtures::check_outcome(case, outcome, |t, out| same_time(*t, out, "time"))
    });
}

#[test]
fn ball_off_table_time_matches_the_oracle() {
    let table = load_table("unit/detect/ball_off_table_time.json");
    assert_eq!(table.cases.len(), 270);
    let mut finite = 0;
    fixtures::run_table(&table, |case: &Case| {
        let i = &case.input;
        let outcome = ball_off_table_time(
            &rvw_of(&i["rvw"]),
            fixtures::i64_of(&i["s"]),
            f(&i["x_min"]),
            f(&i["x_max"]),
            f(&i["y_min"]),
            f(&i["y_max"]),
            &fixtures::f64s(&i["pocket_a"]),
            &fixtures::f64s(&i["pocket_b"]),
            &fixtures::f64s(&i["pocket_r"]),
            f(&i["R"]),
            f(&i["g"]),
        );
        fixtures::check_outcome(case, outcome, |t, out| {
            if t.is_finite() {
                finite += 1;
            }
            same_time(*t, out, "time")
        })
    });
    assert!(finite > 20, "only {finite} finite times in the table");
}

#[test]
fn off_table_bounds_matches_the_oracle() {
    let table = load_table("unit/detect/off_table_bounds.json");
    assert_eq!(table.cases.len(), 4);
    fixtures::run_table(&table, |case: &Case| {
        let t = table_named(case.input["table"].as_str().unwrap());
        let (x_min, x_max, y_min, y_max) = off_table_bounds(&t).map_err(|e| e.to_string())?;
        let out = case.out.as_ref().ok_or("no out")?;
        check_slice(
            &[x_min, x_max, y_min, y_max],
            &fixtures::f64s(out),
            Tol::Exact,
            "bounds",
        )
    });
}

/// One of the five `system_get_next_*` tables: a fresh cache, the event's
/// type, ids and time.
fn run_system_table(
    rel: &str,
    n_cases: usize,
    mut next: impl FnMut(&System, &mut CollisionCache) -> pooltool::error::Result<Event>,
) -> Vec<Event> {
    let table = load_table(rel);
    assert_eq!(table.cases.len(), n_cases, "{rel}");
    let mut events = Vec::new();
    fixtures::run_table(&table, |case: &Case| {
        let system = system_of(&case.input["system"]);
        let mut cache = CollisionCache::default();
        let event = next(&system, &mut cache).map_err(|e| e.to_string())?;
        let out = case.out.as_ref().ok_or("no out")?;
        check_brief(&event, out, "event")?;
        events.push(event);
        Ok(())
    });
    events
}

#[test]
fn get_next_ball_linear_cushion_event_2d_matches_the_oracle() {
    let events = run_system_table(
        "unit/detect/system_get_next_ball_linear_cushion_event_2d.json",
        90,
        |system, cache| get_next_ball_linear_cushion_event(system, cache, false),
    );
    let finite = events.iter().filter(|e| e.time.is_finite()).count();
    assert!(finite > 10, "only {finite} finite events");
}

#[test]
fn get_next_ball_linear_cushion_event_3d_matches_the_oracle() {
    let events = run_system_table(
        "unit/detect/system_get_next_ball_linear_cushion_event_3d.json",
        90,
        |system, cache| get_next_ball_linear_cushion_event(system, cache, true),
    );
    let finite = events.iter().filter(|e| e.time.is_finite()).count();
    assert!(finite > 10, "only {finite} finite events");
}

#[test]
fn get_next_ball_circular_cushion_event_matches_the_oracle() {
    let events = run_system_table(
        "unit/detect/system_get_next_ball_circular_cushion_event.json",
        90,
        get_next_ball_circular_cushion_event,
    );
    let finite = events.iter().filter(|e| e.time.is_finite()).count();
    assert!(finite > 10, "only {finite} finite events");
}

#[test]
fn get_next_ball_pocket_event_matches_the_oracle() {
    let events = run_system_table(
        "unit/detect/system_get_next_ball_pocket_event.json",
        90,
        get_next_ball_pocket_event,
    );
    let finite = events.iter().filter(|e| e.time.is_finite()).count();
    assert!(finite > 10, "only {finite} finite events");
}

#[test]
fn get_next_ball_off_table_event_matches_the_oracle() {
    let events = run_system_table(
        "unit/detect/system_get_next_ball_off_table_event.json",
        90,
        get_next_ball_off_table_event,
    );
    let finite = events.iter().filter(|e| e.time.is_finite()).count();
    assert!(finite > 10, "only {finite} finite events");
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_ball_cushion.py
// ---------------------------------------------------------------------------

const HEIGHT: f64 = 0.64 * 2.0 * 0.028575;

fn cushion(nose_radius: f64) -> LinearCushionSegment {
    LinearCushionSegment::new(
        "c",
        [1.0, 0.0, HEIGHT],
        [1.0, 1.0, HEIGHT],
        nose_radius,
        None,
    )
    .unwrap()
}

fn ball(x: f64, vx: f64) -> Ball {
    let mut ball = Ball::create("cue", Some([x, 0.5]), None, BallParams::default());
    ball.state.rvw[1] = [vx, 0.0, 0.0];
    ball.state.s = SLIDING;
    ball
}

fn collision_time(ball: &Ball, cushion: &LinearCushionSegment) -> f64 {
    ball_vertical_plane_collision_time(
        &ball.state.rvw,
        ball.state.s,
        cushion.lx(),
        cushion.ly(),
        cushion.l0(),
        &cushion.p1,
        &cushion.p2,
        cushion.direction,
        ball.params.u_s,
        ball.params.m,
        ball.params.g,
        ball.params.R,
        cushion.nose_radius,
        cushion.height(),
    )
    .unwrap()
}

fn contact_distance(ball: &Ball, cushion: &LinearCushionSegment) -> f64 {
    let R = ball.params.R;
    ((R + cushion.nose_radius).powf(2.0) - (cushion.height() - R).powf(2.0)).sqrt()
}

fn evolved(ball: &Ball, t: f64) -> [[f64; 3]; 3] {
    evolve_ball_motion(
        ball.state.s,
        &ball.state.rvw,
        ball.params.R,
        ball.params.m,
        ball.params.u_s,
        ball.params.u_sp(),
        ball.params.u_r,
        ball.params.g,
        t,
    )
    .unwrap()
    .0
}

#[test]
fn test_detection_matches_nose_cylinder_contact() {
    // "The ball is detected where its center touches the nose cylinder, not at R."
    for nose_radius in [0.001, 0.005] {
        let cushion = cushion(nose_radius);
        let ball = ball(0.9, 1.0);

        let t = collision_time(&ball, &cushion);
        let rvw = evolved(&ball, t);

        assert_approx(1.0 - rvw[0][0], contact_distance(&ball, &cushion));
    }
}

#[test]
fn test_ball_inside_contact_band_moving_away_is_not_detected() {
    // "A ball left just inside the contact distance and receding never re-collides."
    let cushion = cushion(0.001);
    let mut ball = ball(1.0, -1.0);
    ball.state.rvw[0][0] = 1.0 - contact_distance(&ball, &cushion) + 1e-4;

    assert_eq!(collision_time(&ball, &cushion), f64::INFINITY);
}

fn collision_time_3d(ball: &Ball, cushion: &LinearCushionSegment) -> f64 {
    ball_linear_cushion_segment_collision_time(ball, cushion).unwrap()
}

#[test]
fn test_3d_detection_matches_nose_cylinder_contact() {
    // "The 3D detector also finds contact where the center meets the nose cylinder."
    let cushion = cushion(0.001);
    let ball = ball(0.9, 1.0);

    let t = collision_time_3d(&ball, &cushion);
    let rvw = evolved(&ball, t);

    assert_approx(1.0 - rvw[0][0], contact_distance(&ball, &cushion));
}

#[test]
fn test_3d_detection_ignores_the_line_beyond_the_segment() {
    // "A ball aimed past the end of a finite segment never collides with it."
    let cushion = cushion(0.001);
    let mut ball = ball(0.9, 1.0);
    ball.state.rvw[0][1] = 1.5;

    assert_eq!(collision_time_3d(&ball, &cushion), f64::INFINITY);
}

#[test]
fn test_3d_detection_ignores_receding_airborne_ball_inside_nose_cylinder() {
    // "An airborne ball just inside the nose cylinder and flying away never collides."
    let cushion = cushion(0.001);
    let mut ball = ball(1.0, -1.0);
    ball.state.rvw[0][0] = 1.0 - (ball.params.R + cushion.nose_radius) + 1e-4;
    ball.state.rvw[0][2] = cushion.height();
    ball.state.s = AIRBORNE;

    assert_eq!(collision_time_3d(&ball, &cushion), f64::INFINITY);
}

fn circular_cushion(nose_radius: f64) -> CircularCushionSegment {
    CircularCushionSegment::new(
        "j",
        [1.0, 0.5, HEIGHT],
        0.02,
        nose_radius,
        0.0,
        2.0 * std::f64::consts::PI,
    )
}

fn circular_collision_time(ball: &Ball, cushion: &CircularCushionSegment) -> f64 {
    ball_vertical_cylinder_collision_time(
        &ball.state.rvw,
        ball.state.s,
        cushion.a(),
        cushion.b(),
        cushion.radius,
        ball.params.u_s,
        ball.params.m,
        ball.params.g,
        ball.params.R,
        cushion.nose_radius,
        cushion.height(),
    )
    .unwrap()
}

#[test]
fn test_circular_detection_matches_nose_tube_contact() {
    // "A ball on the table is detected when its center is R + nose_radius from the
    // nose circle."
    for nose_radius in [0.001, 0.005] {
        let cushion = circular_cushion(nose_radius);
        let ball = ball(0.9, 1.0);

        let t = circular_collision_time(&ball, &cushion);
        let rvw = evolved(&ball, t);

        let nose_point = cushion.nearest_nose_point(&rvw[0]);
        let diff = [
            rvw[0][0] - nose_point[0],
            rvw[0][1] - nose_point[1],
            rvw[0][2] - nose_point[2],
        ];
        assert_approx(ptmath::norm3d(&diff), ball.params.R + nose_radius);
    }
}

#[test]
fn test_circular_detection_ignores_ball_passing_wide() {
    let cushion = circular_cushion(0.001);
    let mut ball = ball(0.9, 1.0);
    ball.state.rvw[0][1] = 0.5 + cushion.radius + ball.params.R + 0.01;

    assert_eq!(circular_collision_time(&ball, &cushion), f64::INFINITY);
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_ball_pocket.py
// ---------------------------------------------------------------------------

fn airborne_rvw(x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64) -> [[f64; 3]; 3] {
    [[x, y, z], [vx, vy, vz], [0.0, 0.0, 0.0]]
}

#[test]
fn test_vertical_drop_into_pocket_center() {
    // "Strategy 1: ball with no xy velocity drops straight into the pocket."
    let (a, b, r) = (0.5, 0.5, 0.05);
    let rvw = airborne_rvw(0.5, 0.5, R_DEFAULT + 0.1, 0.0, 0.0, 0.0);

    let t = ball_pocket_collision_time_if_airborne(&rvw, a, b, r, G_DEFAULT, R_DEFAULT);

    let airborne_time = get_airborne_time(&rvw, R_DEFAULT, G_DEFAULT);
    assert_approx(t, airborne_time - constants::EPS);
}

#[test]
fn test_fast_low_traverse_returns_cylinder_midpoint() {
    // "Strategy 2: ball skims through the cylinder fast and low enough to ricochet."
    let (a, b, r) = (0.0, 0.0, 0.05);
    let rvw = airborne_rvw(-1.0, 0.0, 1.2 * R_DEFAULT, 100.0, 0.0, 0.0);

    let t = ball_pocket_collision_time_if_airborne(&rvw, a, b, r, G_DEFAULT, R_DEFAULT);

    // Trajectory crosses cylinder at t=0.0095 (influx) and t=0.0105 (outflux).
    assert!((t - 0.01).abs() <= 1e-6, "{t}");
}

#[test]
fn test_fly_over_returns_inf() {
    // "Both influx and outflux above 7/5*R: ball flies over the pocket."
    let (a, b, r) = (0.0, 0.0, 0.05);
    let rvw = airborne_rvw(-1.0, 0.0, 0.5, 1.0, 0.0, 0.0);

    let t = ball_pocket_collision_time_if_airborne(&rvw, a, b, r, G_DEFAULT, R_DEFAULT);

    assert_eq!(t, f64::INFINITY);
}

#[test]
fn test_detector_skips_when_no_pockets() {
    // "A table without pockets short-circuits to an inf-time null event."
    let table = Table::default(TableType::BILLIARD).unwrap();

    let mut ball = Ball::create("cue", None, None, BallParams::default());
    ball.state.rvw[0][2] = ball.params.R + 0.1;
    ball.state.s = AIRBORNE;

    let cue = Cue {
        cue_ball_id: "cue".to_string(),
        ..Cue::default()
    };
    let shot = System::from_ball_list(cue, table, vec![ball]).unwrap();

    let event = get_next_ball_pocket_event(&shot, &mut CollisionCache::default()).unwrap();
    assert_eq!(event.time, f64::INFINITY);
    assert_eq!(event.event_type, EventType::NONE);
}

#[test]
fn test_immediate_landing_inside_pocket_is_not_scheduled_in_the_past() {
    // A ball at cloth height moving down over a pocket lands now, so the time is
    // zero. Regression: subtracting the precedence epsilon from a zero landing
    // time produced a negative time.
    let (a, b, r) = (0.0, 0.0, 0.05);
    let mut rvw = airborne_rvw(0.3 * r, 0.0, R_DEFAULT, 0.2, 0.0, 0.0);
    rvw[1][2] = -1e-3;

    let t = ball_pocket_collision_time_if_airborne(&rvw, a, b, r, G_DEFAULT, R_DEFAULT);

    assert_eq!(t, 0.0);
    assert!(t.is_sign_positive());
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_ball_off_table.py
// ---------------------------------------------------------------------------

fn launch(ball: &mut Ball, xy: (f64, f64), height: f64, v: [f64; 3]) {
    ball.state.rvw[0] = [xy.0, xy.1, ball.params.R + height];
    ball.state.rvw[1] = v;
    ball.state.s = AIRBORNE;
}

fn example_system() -> System {
    System::example().unwrap()
}

fn first_ball_id(system: &System) -> String {
    system.balls.keys().next().unwrap().clone()
}

fn off_table_time(ball: &Ball, table: &Table) -> f64 {
    let (x_min, x_max, y_min, y_max) = off_table_bounds(table).unwrap();
    let (a, b, r) = pocket_circles(table);
    ball_off_table_time(
        &ball.state.rvw,
        ball.state.s,
        x_min,
        x_max,
        y_min,
        y_max,
        &a,
        &b,
        &r,
        ball.params.R,
        ball.params.g,
    )
    .unwrap()
}

#[test]
fn test_no_airborne_balls_returns_inf_time() {
    let system = example_system();
    let event = get_next_ball_off_table_event(&system, &mut CollisionCache::default()).unwrap();
    assert_eq!(event.event_type, EventType::BALL_OFF_TABLE);
    assert_eq!(event.time, f64::INFINITY);
}

#[test]
fn test_airborne_ball_without_horizontal_velocity_returns_inf() {
    let mut system = example_system();
    let id = first_ball_id(&system);
    let center = system.table.center().unwrap();
    launch(
        system.balls.get_mut(&id).unwrap(),
        center,
        0.1,
        [0.0, 0.0, 1.0],
    );

    let event = get_next_ball_off_table_event(&system, &mut CollisionCache::default()).unwrap();
    assert_eq!(event.time, f64::INFINITY);
}

#[test]
fn test_airborne_ball_returns_boundary_crossing_time() {
    let mut system = example_system();
    let id = first_ball_id(&system);
    let l = system.table.l().unwrap();
    launch(
        system.balls.get_mut(&id).unwrap(),
        (0.1, l / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );

    let event = get_next_ball_off_table_event(&system, &mut CollisionCache::default()).unwrap();

    let (x_min, _, _, _) = off_table_bounds(&system.table).unwrap();
    assert_eq!(event.ids()[0], id);
    assert_approx(event.time, (0.1 - x_min) / 2.0);
}

#[test]
fn test_returns_soonest_ball() {
    let mut system = example_system();
    let ids: Vec<String> = system.balls.keys().cloned().collect();
    let (near, far) = (ids[0].clone(), ids[1].clone());
    let l = system.table.l().unwrap();
    launch(
        system.balls.get_mut(&near).unwrap(),
        (0.1, l / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );
    launch(
        system.balls.get_mut(&far).unwrap(),
        (0.5, l / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );

    let event = get_next_ball_off_table_event(&system, &mut CollisionCache::default()).unwrap();
    assert_eq!(event.ids()[0], near);
}

/// "An airborne ball heading straight for the left side pocket's mouth."
fn side_pocket_flight(table: &Table, v: [f64; 3]) -> Ball {
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(&mut ball, (0.2, table.l().unwrap() / 2.0), 0.05, v);
    ball
}

fn disk_exit_time(ball: &Ball, a: f64, b: f64, r: f64) -> f64 {
    let [x, y, _] = ball.state.rvw[0];
    let [vx, vy, _] = ball.state.rvw[1];
    let (px, py) = (x - a, y - b);
    let A = vx * vx + vy * vy;
    let B = 2.0 * (px * vx + py * vy);
    let C = px * px + py * py - r * r;
    (-B + (B * B - 4.0 * A * C).sqrt()) / (2.0 * A)
}

#[test]
fn test_path_through_pocket_defers_to_circle_exit() {
    // "Crossing the edge on the way into a pocket is not leaving the table."
    let table = pocket_table();
    let ball = side_pocket_flight(&table, [-3.0, 0.0, 1.5]);
    let pocket = &table.pockets["lc"];

    let t = off_table_time(&ball, &table);

    assert_approx(
        t,
        disk_exit_time(&ball, pocket.a(), pocket.b(), pocket.radius),
    );
    assert!(t > 0.2 / 3.0);

    let (rvw, s) = evolve_ball_motion(
        ball.state.s,
        &ball.state.rvw,
        ball.params.R,
        ball.params.m,
        ball.params.u_s,
        ball.params.u_sp(),
        ball.params.u_r,
        ball.params.g,
        t,
    )
    .unwrap();
    let [x, y, z] = rvw[0];

    assert_eq!(s, AIRBORNE);
    assert!(z > ball.params.R);
    assert_approx((x - pocket.a()).hypot(y - pocket.b()), pocket.radius);
    assert!(x < pocket.a());
}

const POCKET_RADIUS: f64 = 0.062;

/// "A billiard table: no pockets, so each test adds only the pocket it is about."
fn billiard() -> Table {
    Table::default(TableType::BILLIARD).unwrap()
}

fn add_pocket(table: &Table, pocket_id: &str, xy: (f64, f64)) -> Table {
    let pocket = Pocket::new(pocket_id, [xy.0, xy.1, 0.0], POCKET_RADIUS, None, None).unwrap();
    let mut table = table.clone();
    table.pockets.insert(pocket_id.to_string(), pocket);
    table
}

/// "An airborne ball at the table's center flying toward the low-x edge."
fn edge_ball(table: &Table) -> Ball {
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(&mut ball, table.center().unwrap(), 0.3, [-2.0, 0.0, 0.0]);
    ball
}

#[test]
fn test_interior_pocket_on_the_track_does_not_open_the_boundary() {
    // "A pocket inside the playing surface is passed before the edge is reached."
    let billiard = billiard();
    let ball = edge_ball(&billiard);
    let (cx, cy) = billiard.center().unwrap();
    let table = add_pocket(&billiard, "mid", (cx / 2.0, cy));

    assert_approx(
        off_table_time(&ball, &table),
        off_table_time(&ball, &billiard),
    );
    assert_approx(off_table_time(&ball, &table), cx / 2.0);
}

#[test]
fn test_interior_pocket_around_the_ball_does_not_open_the_boundary() {
    let billiard = billiard();
    let ball = edge_ball(&billiard);
    let (cx, cy) = billiard.center().unwrap();
    let table = add_pocket(&billiard, "mid", (cx, cy));

    assert_approx(
        off_table_time(&ball, &table),
        off_table_time(&ball, &billiard),
    );
}

#[test]
fn test_exterior_pocket_off_the_track_does_not_open_the_boundary() {
    // "A pocket beyond the edge but away from the track has no effect."
    let billiard = billiard();
    let ball = edge_ball(&billiard);
    let (_, cy) = billiard.center().unwrap();
    let table = add_pocket(&billiard, "side", (-0.2, cy + 0.5));

    assert_approx(
        off_table_time(&ball, &table),
        off_table_time(&ball, &billiard),
    );
}

#[test]
fn test_path_missing_every_pocket_leaves_at_the_edge() {
    let table = pocket_table();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(
        &mut ball,
        (0.1, table.l().unwrap() / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );

    assert_approx(off_table_time(&ball, &table), 0.1 / 2.0);
}

#[test]
fn test_frozen_off_table_ball_carries_no_energy() {
    // "Regression: its height above the cloth used to count as potential energy."
    let table = pocket_table();
    let balls = get_rack(GameType::NINEBALL, &table, None, None, 1e-3).unwrap();
    let mut shot = System::new(Cue::default(), table.clone(), balls).unwrap();
    let l = table.l().unwrap();
    let gone = shot.balls.get_mut("3").unwrap();
    let R = gone.params.R;
    gone.state.rvw[0] = [-0.03, l / 4.0, R + 0.1];
    gone.state.s = OFF_TABLE;

    assert!(!_system_has_energy(&shot));
}

// ---------------------------------------------------------------------------
// Quirks (inventory physics section 9 and the notes of 2.6, 2.8, 2.9)
// ---------------------------------------------------------------------------

/// Q-Y7: the 2D plane time evolves the ball with `mu` as both `u_s` and `u_r`,
/// so a sliding ball that turns to rolling before the cushion keeps decaying
/// with the sliding friction.
#[test]
fn q_y7_the_plane_time_uses_mu_for_both_frictions() {
    let cushion = cushion(0.001);
    // The slide lasts 2 v / (7 u_s g) = 0.146 s and covers 0.125 m; the contact is
    // 0.17 m away, so the ball rolls the last part of the way.
    let ball = ball(0.8, 1.0);
    let mu = ball.params.u_s;

    let t = collision_time(&ball, &cushion);
    assert!(t.is_finite());

    // with mu for both: the contact distance is reached at t ...
    let (rvw, _) = evolve_ball_motion(
        ball.state.s,
        &ball.state.rvw,
        ball.params.R,
        ball.params.m,
        mu,
        1.0,
        mu,
        ball.params.g,
        t,
    )
    .unwrap();
    assert_approx(1.0 - rvw[0][0], contact_distance(&ball, &cushion));

    // ... with the real rolling friction it is not: the ball is further along
    let rvw_real = evolved(&ball, t);
    assert!(rvw_real[0][0] > rvw[0][0] + 1e-3);
}

/// The plane time ignores the position polynomial and the 3D time does not:
/// a ball that decelerates to a stop before the cushion is found by neither.
#[test]
fn a_ball_that_stops_before_the_cushion_never_collides() {
    let cushion = cushion(0.001);
    let mut ball = ball(0.2, 0.3);
    ball.state.s = ROLLING;
    ball.state.rvw[2] = [0.0, 0.3 / R_DEFAULT, 0.0];
    // v^2 / (2 u_r g) = 0.46 m, the cushion is 0.8 m away
    assert_eq!(collision_time_3d(&ball, &cushion), f64::INFINITY);
}

/// Q-Y: `ball_pocket.py:132` returns `airborne_time - EPS` ("just less than
/// the table collision"): the result is strictly smaller than the landing time.
#[test]
fn airborne_pocket_time_is_just_before_the_landing() {
    let rvw = airborne_rvw(0.5, 0.5, R_DEFAULT + 0.1, 0.0, 0.0, 0.0);
    let landing = get_airborne_time(&rvw, R_DEFAULT, G_DEFAULT);
    let t = ball_pocket_collision_time_if_airborne(&rvw, 0.5, 0.5, 0.05, G_DEFAULT, R_DEFAULT);
    assert!(t < landing);
    assert_eq!(t, landing - constants::EPS);
}

/// The time functions return infinity for a ball that does not translate.
#[test]
fn nontranslating_balls_never_collide() {
    let cushion = cushion(0.001);
    let circular = circular_cushion(0.001);
    for s in [
        constants::SPINNING,
        constants::POCKETED,
        STATIONARY,
        OFF_TABLE,
    ] {
        let mut b = ball(0.9, 1.0);
        b.state.s = s;
        assert_eq!(collision_time(&b, &cushion), f64::INFINITY);
        assert_eq!(circular_collision_time(&b, &circular), f64::INFINITY);
        assert_eq!(
            ball_pocket_collision_time(
                &b.state.rvw,
                s,
                0.9,
                0.5,
                0.05,
                0.2,
                b.params.m,
                b.params.g,
                b.params.R
            )
            .unwrap(),
            f64::INFINITY
        );
    }
}

/// A nose that does not reach the ball's equator has no contact distance
/// (`contact_squared <= 0`): infinity.
#[test]
fn a_cushion_the_ball_cannot_touch_has_no_collision_time() {
    // height - R > R + nose_radius
    let high =
        LinearCushionSegment::new("c", [1.0, 0.0, 0.2], [1.0, 1.0, 0.2], 0.001, None).unwrap();
    assert_eq!(collision_time(&ball(0.9, 1.0), &high), f64::INFINITY);

    let high_circular = CircularCushionSegment::new("j", [1.0, 0.5, 0.2], 0.02, 0.001, 0.0, 6.0);
    assert_eq!(
        circular_collision_time(&ball(0.9, 1.0), &high_circular),
        f64::INFINITY
    );
}

/// `ball_off_table_time`: `t_edge` is clamped at zero for a ball that is
/// already outside and moving away.
#[test]
fn off_table_time_of_a_ball_already_outside_is_zero() {
    let table = pocket_table();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(&mut ball, (-0.2, 0.5), 0.1, [-1.0, 0.0, 0.0]);
    let t = off_table_time(&ball, &table);
    assert_eq!(t, 0.0);
    assert!(t.is_sign_positive());
}

/// `ball_off_table_time` is only for airborne balls.
#[test]
fn off_table_time_of_a_ball_on_the_table_is_infinite() {
    let table = pocket_table();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(&mut ball, (0.2, 0.5), 0.1, [-1.0, 0.0, 0.0]);
    ball.state.s = SLIDING;
    assert_eq!(off_table_time(&ball, &table), f64::INFINITY);
}

/// A table without circular or linear cushions answers with a null event.
#[test]
fn tables_without_the_cushion_kind_give_null_events() {
    let mut table = billiard();
    assert!(!table.has_circular_cushions());
    let cue = Cue {
        cue_ball_id: "cue".to_string(),
        ..Cue::default()
    };
    let ball = ball(0.5, 1.0);
    let mut shot = System::from_ball_list(cue, table.clone(), vec![ball]).unwrap();

    let event =
        get_next_ball_circular_cushion_event(&shot, &mut CollisionCache::default()).unwrap();
    assert_eq!(event.event_type, EventType::NONE);
    assert_eq!(event.time, f64::INFINITY);

    table.cushion_segments.linear.clear();
    shot.table = table;
    for is_3d in [false, true] {
        let event =
            get_next_ball_linear_cushion_event(&shot, &mut CollisionCache::default(), is_3d)
                .unwrap();
        assert_eq!(event.event_type, EventType::NONE);
        assert_eq!(event.time, f64::INFINITY);
    }
}

/// The off-table detector fills the cache only for balls that are not cached
/// yet ("stale"), and `min(cache, key=...)` returns the first minimal entry.
#[test]
fn off_table_cache_keeps_its_entries_and_ties_go_to_the_first() {
    let mut system = example_system();
    let ids: Vec<String> = system.balls.keys().cloned().collect();
    let l = system.table.l().unwrap();
    launch(
        system.balls.get_mut(&ids[1]).unwrap(),
        (0.1, l / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );

    // an entry that disagrees with the ball is kept, not recomputed
    let mut cache = CollisionCache::default();
    cache
        .times
        .entry(EventType::BALL_OFF_TABLE)
        .or_default()
        .insert(vec![ids[1].clone()], 7.0);
    let event = get_next_ball_off_table_event(&system, &mut cache).unwrap();
    // ids[0] was stale: its time is inf; the cached 7.0 of ids[1] is the minimum
    assert_eq!(event.ids()[0], ids[1]);
    assert_eq!(event.time, 7.0);
    let row = &cache.times[&EventType::BALL_OFF_TABLE];
    assert_eq!(row[&vec![ids[0].clone()]], f64::INFINITY);
    assert_eq!(row[&vec![ids[1].clone()]], 7.0);

    // a tie between two entries goes to the first one in insertion order
    let mut tie = IndexMap::new();
    tie.insert(vec!["b".to_string()], 1.0);
    tie.insert(vec!["a".to_string()], 1.0);
    tie.insert(vec!["c".to_string()], 2.0);
    let (key, time) = min_key(&tie).unwrap();
    assert_eq!((key.clone(), time), (vec!["b".to_string()], 1.0));
}

/// `min()` of an empty cache is a `ValueError`.
#[test]
fn min_of_an_empty_cache_is_a_value_error() {
    let empty = IndexMap::new();
    match min_key(&empty) {
        Err(e @ Error::Value(_)) => assert_eq!(e.python_name(), "ValueError"),
        other => panic!("expected ValueError, got {other:?}"),
    }
}

/// Collision times in the cache are absolute: `shot.t + dtau`.
#[test]
fn cached_times_are_absolute() {
    let mut system = example_system();
    system.t = 3.0;
    let id = first_ball_id(&system);
    let l = system.table.l().unwrap();
    launch(
        system.balls.get_mut(&id).unwrap(),
        (0.1, l / 4.0),
        0.1,
        [-2.0, 0.0, 0.0],
    );
    let event = get_next_ball_off_table_event(&system, &mut CollisionCache::default()).unwrap();
    assert_approx(event.time, 3.0 + 0.1 / 2.0);
}

// ---------------------------------------------------------------------------
// Not ported here (they need parts of the port that belong to other packages)
// ---------------------------------------------------------------------------
//
// C22 (`simulate`, `SimulationEngine`), end-to-end tests of upstream:
//   test_ball_pocket.py:  test_airborne_ball_above_pocket_is_pocketed,
//                         test_ball_landing_in_pocket_immediately_is_pocketed
//   test_ball_off_table.py: test_flight_into_side_pocket_is_pocketed,
//                         test_flight_over_side_pocket_leaves_at_its_far_side,
//                         test_ball_flying_over_cushion_goes_off_table,
//                         test_low_hop_hits_cushion_instead,
//                         test_shot_proceeds_with_a_ball_off_table,
//                         test_off_table_ball_takes_part_in_no_collisions
// C19 (`get_next_ball_ball_event`):
//   test_ball_off_table.py: test_ball_intersecting_a_frozen_ball_is_not_colliding
