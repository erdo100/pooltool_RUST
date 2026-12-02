//! Work package C22: the evolution loop (`evolution/event_based/detect/detector.rs`,
//! `evolution/{engine, continuous}.rs`, `evolution/event_based/{simulate, introspection}.rs`).
//!
//! * The oracle's tables and shots:
//!   `unit/detect/event_detector_get_next_event.json` (every case, class `Step`),
//!   `simulation/**` (stepwise parity as `fixtures/README.md` describes it: for every event
//!   index k the detected next event equals `fresh_next[k]` and `events[k+1]`, evolving the
//!   balls gives the agents' `initial` states, resolving gives the agents' `final` states and
//!   `states[k+1]`; class `Step`), a full-shot run of every shot (class `Shot`; C28 owns the
//!   official full-shot tests, this one checks that the loop reproduces the recorded event
//!   lists), `serialization/introspection/snapshot_sequence_example.json` (read, written back
//!   byte for byte, and rebuilt by `simulate_with_snapshots`), and the `continuize` and
//!   `interpolate` parts of `playback/*.msgpack`.
//! * The upstream pytest files `tests/evolution/test_engine.py`, `test_continuous.py` and
//!   `event_based/test_detector.py`, `event_based/test_introspection.py`, case by case with the
//!   same names in snake_case. Differences are noted at the test: the dimension of a strategy
//!   cannot be patched (it is a method), so the tests that patch it use real strategies of the
//!   other dimension; "is" checks of Python (`is not`) cannot be written; `SimulationEngine(
//!   detector=...)` and a strategy without `dim` cannot be written in Rust's types.
//! * Unit tests for every quirk of the package (named `quirk_*`).

#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pooltool::compat::IndexSet;
use pooltool::constants;
use pooltool::error::Error;
use pooltool::events::datatypes::{Agent, AgentType, Event, EventType, Object};
use pooltool::events::factory::{
    ball_ball_collision, ball_circular_cushion_collision, ball_linear_cushion_collision,
    ball_off_table_collision, ball_pocket_collision, null_event, sliding_rolling_transition,
    stick_ball_collision,
};
use pooltool::evolution::continuous::{
    continuize, continuize_ball, continuize_copy, interpolate_ball_states,
};
use pooltool::evolution::engine::SimulationEngine;
use pooltool::evolution::event_based::detect::detector::{_get_event_priority, EventDetector};
use pooltool::evolution::event_based::introspection::{
    SimulateWithSnapshotsOptions, SimulationSnapshotSequence, simulate_with_snapshots,
};
use pooltool::evolution::event_based::simulate::{
    _SimulationState, SimulateOptions, default_engine, simulate, simulate_copy,
};
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_ball::BallBallStrategy;
use pooltool::physics::resolve::models::{BallBallModel, StickBallModel};
use pooltool::physics::resolve::resolver::{Resolver, default_resolver, default_resolver_3d};
use pooltool::physics::resolve::stick_ball::StickBallStrategy;
use pooltool::serialize::{SerializeFormat, Structure, Value as SValue, from_msgpack};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{
    Case, Value, f64_of, i64_of, load_json, load_table, mat3, run_table, str_of,
};
use pooltool::testkit::tol::{REFERENCE_PLATFORM, Tol, check_slice};

type Check = std::result::Result<(), String>;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fresh_dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("pooltool_c22_{}_{tag}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// The fixture JSON as an [`SValue`] tree (`"NaN"`, `"Infinity"` and `"-Infinity"` are floats).
fn to_svalue(v: &Value) -> SValue {
    match v {
        Value::Null => SValue::Null,
        Value::Bool(b) => SValue::Bool(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) if !n.is_f64() => SValue::Int(i),
            _ => SValue::Float(n.as_f64().expect("f64")),
        },
        Value::String(s) => match s.as_str() {
            "NaN" => SValue::Float(f64::NAN),
            "Infinity" => SValue::Float(f64::INFINITY),
            "-Infinity" => SValue::Float(f64::NEG_INFINITY),
            other => SValue::Str(other.to_string()),
        },
        Value::Array(items) => SValue::List(items.iter().map(to_svalue).collect()),
        Value::Object(map) => {
            SValue::Map(map.iter().map(|(k, x)| (k.clone(), to_svalue(x))).collect())
        }
    }
}

/// `msgpack` file -> serde JSON (the fixture helpers work on JSON): non-finite floats are the
/// README's strings.
fn svalue_to_json(v: &SValue) -> Value {
    match v {
        SValue::Null => Value::Null,
        SValue::Bool(b) => Value::Bool(*b),
        SValue::Int(i) => Value::from(*i),
        SValue::Float(f) if f.is_nan() => Value::from("NaN"),
        SValue::Float(f) if f.is_infinite() => {
            Value::from(if *f > 0.0 { "Infinity" } else { "-Infinity" })
        }
        SValue::Float(f) => serde_json::Number::from_f64(*f).map(Value::Number).unwrap(),
        SValue::Str(s) => Value::String(s.clone()),
        SValue::List(l) => Value::Array(l.iter().map(svalue_to_json).collect()),
        SValue::Map(m) => Value::Object(
            m.iter()
                .map(|(k, x)| (k.clone(), svalue_to_json(x)))
                .collect(),
        ),
        other => panic!("not plain msgpack: {other:?}"),
    }
}

fn state_of(j: &Value) -> BallState {
    BallState::new(mat3(&j["rvw"]), i64_of(&j["s"]), f64_of(&j["t"]))
}

fn params_of(j: &Value) -> BallParams {
    BallParams::structure(&to_svalue(j), SerializeFormat::JSON).expect("ball params")
}

fn ball_of(j: &Value) -> Ball {
    let mut ball = Ball::new(str_of(&j["id"]));
    ball.state = state_of(&j["state"]);
    ball.params = params_of(&j["params"]);
    ball
}

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).expect("table name")).expect("table")
}

/// `{"cue", "table": {"name", ..}, "balls": [..], "t"}` of the oracle (`unit/detect/system_*`).
fn system_of(d: &Value) -> System {
    let cue = Cue::structure(&to_svalue(&d["cue"]), SerializeFormat::JSON).expect("cue");
    let balls: Vec<Ball> = d["balls"].as_array().unwrap().iter().map(ball_of).collect();
    let mut system =
        System::from_ball_list(cue, table_named(str_of(&d["table"]["name"])), balls).expect("sys");
    system.t = f64_of(&d["t"]);
    system
}

fn state_eq(got: &BallState, exp: &Value, tol: Tol, what: &str) -> Check {
    let rvw: Vec<f64> = got.rvw.iter().flatten().copied().collect();
    let expected: Vec<f64> = mat3(&exp["rvw"]).iter().flatten().copied().collect();
    check_slice(&rvw, &expected, tol, &format!("{what} rvw"))?;
    if got.s != i64_of(&exp["s"]) {
        return Err(format!("{what}: s {} vs {}", got.s, exp["s"]));
    }
    check_slice(&[got.t], &[f64_of(&exp["t"])], tol, &format!("{what} t"))
}

/// `{"event_type", "time", "ids"}` of the oracle (`dump_event_brief`).
fn check_brief(event: &Event, exp: &Value, tol: Tol, what: &str) -> Check {
    let expected_type = EventType::from_value(str_of(&exp["event_type"])).unwrap();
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
        .map(|v| str_of(v).to_string())
        .collect();
    if event.ids() != ids {
        return Err(format!("{what}: ids {:?} expected {ids:?}", event.ids()));
    }
    check_slice(
        &[event.time],
        &[f64_of(&exp["time"])],
        tol,
        &format!("{what} time"),
    )
}

fn isolate() {
    pooltool::testkit::isolate_config();
}

fn example() -> System {
    isolate();
    System::example().expect("System.example()")
}

fn engine_2d() -> SimulationEngine {
    isolate();
    SimulationEngine::new(false, None).expect("engine")
}

fn engine_3d() -> SimulationEngine {
    isolate();
    SimulationEngine::new(true, Some(default_resolver_3d())).expect("3d engine")
}

fn simulated_example() -> System {
    let system = example();
    simulate_copy(&system, &SimulateOptions::default()).expect("simulate")
}

// ---------------------------------------------------------------------------
// unit/detect/event_detector_get_next_event.json
// ---------------------------------------------------------------------------

#[test]
fn event_detector_get_next_event_matches_the_oracle() {
    let table = load_table("unit/detect/event_detector_get_next_event.json");
    assert_eq!(table.cases.len(), 300);
    run_table(&table, |case: &Case| {
        let system = system_of(&case.input["system"]);
        let detector = EventDetector::new(case.input["is_3d"].as_bool().unwrap());
        let got = detector.get_next_event(&system, None, None);
        pooltool::testkit::fixtures::check_outcome(case, got, |event, out| {
            check_brief(event, out, Tol::Step, "event")
        })
    });
}

// ---------------------------------------------------------------------------
// simulation/**: stepwise parity and full shots
// ---------------------------------------------------------------------------

fn simulation_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "msgpack") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&pooltool::testkit::fixtures::path("simulation"), &mut out);
    out
}

/// The system of a simulation fixture's `input` (a plain msgpack value).
fn system_from_input(input: &SValue) -> System {
    let get = |v: &SValue, k: &str| v.get(k).unwrap_or_else(|| panic!("key {k}")).clone();
    let cue = Cue::structure(&get(input, "cue"), SerializeFormat::JSON).expect("cue");
    let SValue::List(balls) = get(input, "balls") else {
        panic!("balls")
    };
    let balls: Vec<Ball> = balls
        .iter()
        .map(|b| {
            let SValue::Str(id) = get(b, "id") else {
                panic!("id")
            };
            let mut ball = Ball::new(&id);
            ball.state = BallState::structure(&get(b, "state"), SerializeFormat::JSON).unwrap();
            ball.params = BallParams::structure(&get(b, "params"), SerializeFormat::JSON).unwrap();
            ball
        })
        .collect();
    let SValue::Str(table) = get(&get(input, "table"), "name") else {
        panic!("table")
    };
    let mut system = System::from_ball_list(cue, table_named(&table), balls).expect("system");
    system.t = match get(input, "t") {
        SValue::Float(t) => t,
        SValue::Int(t) => t as f64,
        other => panic!("t: {other:?}"),
    };
    system
}

/// The engine of `meta.engine` (`{"is_3d", "resolver"}`).
fn engine_of_shot(doc: &Value) -> Result<SimulationEngine, String> {
    SimulationEngine::structure(&to_svalue(&doc["meta"]["engine"]), SerializeFormat::JSON)
        .map_err(|e| format!("meta.engine: {e}"))
}

fn id_list(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|v| str_of(v).to_string())
        .collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// Stepwise parity of one shot: for `k = 0 ..= n-3` detect, evolve and resolve `events[k+1]`
/// from `states[k]` with fresh caches. Returns the number of steps.
fn step_shot(path: &Path) -> std::result::Result<usize, String> {
    let raw = from_msgpack(path).map_err(|e| e.to_string())?;
    let doc = svalue_to_json(&raw);
    let name = path.display().to_string();
    let engine = engine_of_shot(&doc)?;
    let mut system = system_from_input(raw.get("input").expect("input"));
    let ball_order = id_list(&doc["meta"]["ball_order"]);
    let events = doc["events"].as_array().unwrap();
    let states = doc["states"].as_array().unwrap();
    let fresh_next = doc["fresh_next"].as_array().unwrap();
    let n = events.len();
    let mut steps = 0;

    for k in 0..n.saturating_sub(2) {
        let nxt = &events[k + 1];
        let what = |msg: &str| format!("{name} step {k} ({}): {msg}", nxt["event_type"]);

        // the state after event k
        system.t = f64_of(&events[k]["time"]);
        for (i, id) in ball_order.iter().enumerate() {
            system.balls.get_mut(id).unwrap().state = state_of(&states[k][i]);
        }
        for pocket in system.table.pockets.values_mut() {
            pocket.contains = IndexSet::new();
        }
        for earlier in &events[..=k] {
            if str_of(&earlier["event_type"]) == "ball_pocket" {
                let agents = earlier["agents"].as_array().unwrap();
                let ball = str_of(&agents[0]["id"]).to_string();
                let pocket = str_of(&agents[1]["id"]);
                system
                    .table
                    .pockets
                    .get_mut(pocket)
                    .unwrap()
                    .contains
                    .insert(ball);
            }
        }

        // 1. detect: `fresh_next[k]` (type, ids, time); the recorded `events[k+1]` has the same
        // type and ids but may differ in the last bits of its time, because the real run takes
        // a collision time from a cache that was filled at an earlier clock reading
        let detected = engine
            .detector
            .get_next_event(&system, None, None)
            .map_err(|e| what(&e.to_string()))?;
        check_brief(&detected, &fresh_next[k], Tol::Step, "fresh_next").map_err(|e| what(&e))?;
        let ids: Vec<String> = nxt["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| str_of(&a["id"]).to_string())
            .collect();
        if detected.event_type.value() != str_of(&nxt["event_type"]) || detected.ids() != ids {
            return Err(what("the detected event is not the recorded one"));
        }

        // 2. evolve every ball to the time of the recorded event
        let time = f64_of(&nxt["time"]);
        let mut event = Event::new(
            detected.event_type,
            nxt["agents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| {
                    Agent::new(
                        str_of(&a["id"]),
                        AgentType::from_value(str_of(&a["agent_type"])).unwrap(),
                    )
                })
                .collect(),
            time,
        );
        let dt = time - system.t;
        _SimulationState::evolve(&mut system, dt).map_err(|e| what(&e.to_string()))?;
        for agent in nxt["agents"].as_array().unwrap() {
            if str_of(&agent["agent_type"]) == "ball" {
                let id = str_of(&agent["id"]);
                state_eq(
                    &system.balls[id].state,
                    &agent["initial"],
                    Tol::Step,
                    "initial",
                )
                .map_err(|e| what(&e))?;
            }
        }

        // 3. resolve
        engine
            .resolver
            .resolve(&mut system, &mut event)
            .map_err(|e| what(&e.to_string()))?;
        for (agent, fx) in event.agents.iter().zip(nxt["agents"].as_array().unwrap()) {
            match agent.agent_type {
                AgentType::BALL => {
                    let Some(Object::Ball(fin)) = &agent.final_ else {
                        return Err(what("ball agent without final"));
                    };
                    state_eq(&fin.state, &fx["final"], Tol::Step, "final").map_err(|e| what(&e))?;
                }
                AgentType::POCKET => {
                    let (Some(Object::Pocket(initial)), Some(Object::Pocket(fin))) =
                        (&agent.initial, &agent.final_)
                    else {
                        return Err(what("pocket agent without snapshots"));
                    };
                    if sorted(initial.contains.iter().cloned().collect())
                        != sorted(id_list(&fx["initial"]["contains"]))
                        || sorted(fin.contains.iter().cloned().collect())
                            != sorted(id_list(&fx["final"]["contains"]))
                    {
                        return Err(what("pocket contents"));
                    }
                }
                _ => {}
            }
        }
        // `_update_history` sets the time of every ball to the event time
        for (i, id) in ball_order.iter().enumerate() {
            let ball = system.balls.get_mut(id).unwrap();
            ball.state.t = event.time;
            state_eq(
                &ball.state,
                &states[k + 1][i],
                Tol::Step,
                &format!("states[k+1] {id}"),
            )
            .map_err(|e| what(&e))?;
        }
        steps += 1;
    }
    Ok(steps)
}

#[test]
fn stepwise_parity_over_every_simulation_shot() {
    isolate();
    let files = simulation_files();
    assert_eq!(files.len(), 194, "simulation shots");
    let mut total = 0;
    let mut failures = Vec::new();
    for path in &files {
        match step_shot(path) {
            Ok(n) => total += n,
            Err(e) => failures.push(e),
        }
        if failures.len() >= 10 {
            break;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // events - 2 per shot: the first and the last `none` event are not steps; every step checks
    // detect, evolve and resolve (12 321 checks in the oracle's count)
    let index = load_json("simulation/index.json");
    let expected: i64 = index["shots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["n_events"].as_i64().unwrap() - 2)
        .sum();
    assert_eq!(total as i64, expected, "steps checked");
}

/// A full shot: the recorded event list and final states against `simulate`.
fn full_shot(path: &Path) -> std::result::Result<usize, String> {
    let raw = from_msgpack(path).map_err(|e| e.to_string())?;
    let doc = svalue_to_json(&raw);
    let name = path.display().to_string();
    let engine = engine_of_shot(&doc)?;
    let system = system_from_input(raw.get("input").expect("input"));
    let options = SimulateOptions {
        engine: Some(&engine),
        ..SimulateOptions::default()
    };
    let shot = simulate_copy(&system, &options).map_err(|e| format!("{name}: {e}"))?;
    let events = doc["events"].as_array().unwrap();
    if shot.events.len() != events.len() {
        return Err(format!(
            "{name}: {} events, expected {}",
            shot.events.len(),
            events.len()
        ));
    }
    for (k, (got, exp)) in shot.events.iter().zip(events).enumerate() {
        let brief = serde_json::json!({
            "event_type": exp["event_type"],
            "time": exp["time"],
            "ids": exp["agents"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect::<Vec<_>>(),
        });
        if let Err(e) = check_brief(got, &brief, Tol::Shot, &format!("events[{k}]")) {
            // C28: off the reference platform only the prefix before the first time
            // mismatch is compared
            if !REFERENCE_PLATFORM && got.event_type.value() == str_of(&exp["event_type"]) {
                return Ok(k);
            }
            return Err(format!("{name}: {e}"));
        }
    }
    let ball_order = id_list(&doc["meta"]["ball_order"]);
    let states = doc["states"].as_array().unwrap();
    let last = &states[states.len() - 1];
    for (i, id) in ball_order.iter().enumerate() {
        state_eq(
            &shot.balls[id].state,
            &last[i],
            Tol::Shot,
            &format!("final {id}"),
        )
        .map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(events.len())
}

#[test]
fn every_simulation_shot_runs_to_the_recorded_event_list() {
    isolate();
    let files = simulation_files();
    assert_eq!(files.len(), 194, "simulation shots");
    let mut failures = Vec::new();
    for path in &files {
        if let Err(e) = full_shot(path) {
            failures.push(e);
        }
        if failures.len() >= 10 {
            break;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------
// serialization/introspection/snapshot_sequence_example.json
// ---------------------------------------------------------------------------

const SNAPSHOT_EXAMPLE: &str = "serialization/introspection/snapshot_sequence_example.json";

/// Tolerance-aware equality of two unstructured trees (`Step` for floats; the layout, the
/// strings, the integers and the keys are exact).
fn trees_close(a: &SValue, b: &SValue, path: &str) -> Check {
    match (a, b) {
        (SValue::Float(x), SValue::Float(y)) => check_slice(&[*x], &[*y], Tol::Step, path),
        // Q-E1: a time that Python writes as the int 0 is read as 0.0
        (SValue::Int(x), SValue::Float(y)) | (SValue::Float(y), SValue::Int(x)) => {
            check_slice(&[*x as f64], &[*y], Tol::Step, path)
        }
        (SValue::List(x), SValue::List(y)) => {
            if x.len() != y.len() {
                return Err(format!("{path}: {} items vs {}", x.len(), y.len()));
            }
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                trees_close(p, q, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (SValue::Map(x), SValue::Map(y)) => {
            let kx: Vec<&String> = x.keys().collect();
            let ky: Vec<&String> = y.keys().collect();
            if kx != ky {
                return Err(format!("{path}: keys {kx:?} vs {ky:?}"));
            }
            for (k, p) in x {
                trees_close(p, &y[k], &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        _ if a == b => Ok(()),
        _ => Err(format!("{path}: {a:?} vs {b:?}")),
    }
}

#[test]
fn snapshot_sequence_example_round_trips_byte_for_byte() {
    isolate();
    let path = pooltool::testkit::fixtures::path(SNAPSHOT_EXAMPLE);
    let seq = SimulationSnapshotSequence::load(&path).expect("load");
    assert_eq!(seq.len(), 5);
    let out = fresh_dir("snap").join("seq.json");
    seq.save(&out).expect("save");
    // Q-E1: Python writes the time of the first event as the int `0`; reading gives 0.0, which
    // is written as `0.0`. Those are the only lines that may differ.
    let ours = std::fs::read_to_string(&out).unwrap();
    let theirs = std::fs::read_to_string(&path).unwrap();
    let (ours, theirs): (Vec<&str>, Vec<&str>) = (ours.lines().collect(), theirs.lines().collect());
    assert_eq!(ours.len(), theirs.len());
    let mut int_times = 0;
    for (i, (a, b)) in ours.iter().zip(&theirs).enumerate() {
        if a != b {
            let ok = [
                ("\"t\": 0.0,", "\"t\": 0,"),
                ("\"time\": 0.0", "\"time\": 0"),
            ]
            .iter()
            .any(|(x, y)| a.trim() == *x && b.trim() == *y);
            assert!(ok, "line {}: {a:?} vs {b:?}", i + 1);
            int_times += 1;
        }
    }
    assert!(int_times > 0);
}

#[test]
fn snapshot_sequence_example_is_rebuilt_by_simulate_with_snapshots() {
    isolate();
    let path = pooltool::testkit::fixtures::path(SNAPSHOT_EXAMPLE);
    let expected = SimulationSnapshotSequence::load(&path).expect("load");
    // `simulate_with_snapshots(System.example(), max_events=3)`; the example's ball
    // orientations are random, so the system is the one the oracle recorded
    let system = expected.steps[0].system.clone();
    let options = SimulateWithSnapshotsOptions {
        max_events: 3,
        ..SimulateWithSnapshotsOptions::default()
    };
    let (_, got) = simulate_with_snapshots(&system, &options).expect("simulate_with_snapshots");
    assert_eq!(got.len(), expected.len());
    let a = got.unstructure(SerializeFormat::JSON);
    let b = expected.unstructure(SerializeFormat::JSON);
    trees_close(&a, &b, "sequence").unwrap();
}

// ---------------------------------------------------------------------------
// playback/*.msgpack: continuize and interpolate
// ---------------------------------------------------------------------------

fn history_of(j: &Value) -> BallHistory {
    let rvws: Vec<[[f64; 3]; 3]> = j["rvws"].as_array().unwrap().iter().map(mat3).collect();
    let ss: Vec<f64> = j["ss"].as_array().unwrap().iter().map(f64_of).collect();
    let ts: Vec<f64> = j["ts"].as_array().unwrap().iter().map(f64_of).collect();
    BallHistory::from_vectorization(Some((&rvws, &ss, &ts))).expect("history")
}

fn same_history(got: &BallHistory, exp: &Value, tol: Tol, what: &str) -> Check {
    let (rvws, ss, ts) = got.vectorize().map_err(|e| e.to_string())?;
    let e_ts: Vec<f64> = exp["ts"].as_array().unwrap().iter().map(f64_of).collect();
    if ts.len() != e_ts.len() {
        return Err(format!(
            "{what}: {} states, expected {}",
            ts.len(),
            e_ts.len()
        ));
    }
    check_slice(&ts, &e_ts, tol, &format!("{what} ts"))?;
    let e_ss: Vec<f64> = exp["ss"].as_array().unwrap().iter().map(f64_of).collect();
    check_slice(&ss, &e_ss, Tol::Exact, &format!("{what} ss"))?;
    let flat: Vec<f64> = rvws.iter().flatten().flatten().copied().collect();
    let e_flat: Vec<f64> = exp["rvws"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| mat3(m).into_iter().flatten().collect::<Vec<_>>())
        .collect();
    check_slice(&flat, &e_flat, tol, &format!("{what} rvws"))
}

fn playback_files() -> Vec<PathBuf> {
    [
        "eightball_small",
        "threecushion_small",
        "snooker_small",
        "eightball_3d",
    ]
    .iter()
    .map(|n| pooltool::testkit::fixtures::path(&format!("playback/{n}.msgpack")))
    .collect()
}

fn playback_ball(doc: &Value, id: &str) -> Ball {
    let mut ball = Ball::new(id);
    ball.params = params_of(&doc["params"][id]);
    ball.history = history_of(&doc["history"][id]);
    ball
}

#[test]
fn continuize_matches_the_oracle() {
    for path in playback_files() {
        let doc = svalue_to_json(&from_msgpack(&path).unwrap());
        let mut checked = 0;
        for (key, entry) in doc["continuize"].as_object().unwrap() {
            let dt = f64_of(&entry["dt"]);
            for (id, exp) in entry["balls"].as_object().unwrap() {
                let ball = playback_ball(&doc, id);
                let got = continuize_ball(&ball, dt).expect("continuize_ball");
                same_history(
                    &got,
                    exp,
                    Tol::Unit,
                    &format!("{} dt={key} {id}", path.display()),
                )
                .unwrap();
                checked += 1;
            }
        }
        assert!(checked > 0);
    }
}

#[test]
fn interpolate_ball_states_matches_the_oracle() {
    for path in playback_files() {
        let doc = svalue_to_json(&from_msgpack(&path).unwrap());
        let cases = doc["interpolate"].as_array().unwrap();
        assert!(!cases.is_empty());
        let mut errors = 0;
        for (i, case) in cases.iter().enumerate() {
            let ball = playback_ball(&doc, str_of(&case["ball"]));
            let ts: Vec<f64> = case["timestamps"]
                .as_array()
                .unwrap()
                .iter()
                .map(f64_of)
                .collect();
            let got = interpolate_ball_states(&ball, &ts, case["extrapolate"].as_bool().unwrap());
            let what = format!("{} case {i}", path.display());
            match (got, case.get("states"), case.get("error")) {
                (Ok(states), Some(exp), None) => {
                    let exp = exp.as_array().unwrap();
                    assert_eq!(states.len(), exp.len(), "{what}");
                    for (s, e) in states.iter().zip(exp) {
                        state_eq(s, e, Tol::Unit, &what).unwrap();
                    }
                }
                (Err(e), None, Some(name)) => {
                    assert_eq!(e.python_name(), str_of(name), "{what}: {e}");
                    errors += 1;
                }
                (got, ..) => panic!("{what}: {got:?}"),
            }
        }
        assert!(errors > 0, "no error case in {}", path.display());
    }
}

// ---------------------------------------------------------------------------
// tests/evolution/test_engine.py
// ---------------------------------------------------------------------------

#[test]
fn test_default_engine_constructs() {
    let engine = engine_2d();
    assert!(!engine.is_3d);
}

#[test]
fn test_3d_engine_constructs() {
    // Python patches every strategy of the default resolver to `Dim.THREE`; the real 3D
    // resolver is the equivalent
    let engine = engine_3d();
    assert!(engine.is_3d);
    assert!(engine.detector.is_3d);
}

#[test]
fn test_3d_engine_with_all_2d_strategies_raises() {
    isolate();
    let err = SimulationEngine::new(true, None).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(
        err.to_string().contains("incompatible with is_3d=True"),
        "{err}"
    );
}

#[test]
fn test_validation_error_identifies_offending_strategy() {
    isolate();
    let err = SimulationEngine::new(true, None).unwrap_err();
    assert!(err.to_string().contains("Resolver."), "{err}");
}

#[test]
fn test_3d_engine_rejects_one_dim_two_strategy() {
    isolate();
    let mut resolver = default_resolver_3d();
    resolver.ball_ball = BallBallStrategy::default_for(BallBallModel::FRICTIONAL_INELASTIC_2D);
    let err = SimulationEngine::new(true, Some(resolver)).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    let text = err.to_string();
    assert!(
        text.contains("Resolver.ball_ball (FrictionalInelastic2D) has dim=two")
            && text.contains("incompatible with is_3d=True; expected three or both"),
        "{text}"
    );
}

#[test]
fn test_dim_both_strategy_accepted_in_2d() {
    // `InstantaneousPoint2D` has `dim=both`
    isolate();
    let resolver = default_resolver();
    assert_eq!(resolver.stick_ball.dim(), Dim::BOTH);
    SimulationEngine::new(false, Some(resolver)).unwrap();
}

#[test]
fn test_dim_both_strategy_accepted_in_3d() {
    isolate();
    let mut resolver = default_resolver_3d();
    resolver.stick_ball = StickBallStrategy::default_for(StickBallModel::INSTANTANEOUS_POINT_2D);
    assert_eq!(resolver.stick_ball.dim(), Dim::BOTH);
    SimulationEngine::new(true, Some(resolver)).unwrap();
}

#[test]
fn test_airborne_only_strategies_exempt_from_dim_validation() {
    // `ball_table` and `ball_off_table` carry no `dim` (Python: `not hasattr(.., "dim")`); the
    // 2D engine accepts a resolver whatever they are, and so does the 3D one
    isolate();
    SimulationEngine::new(false, Some(default_resolver())).unwrap();
    SimulationEngine::new(true, Some(default_resolver_3d())).unwrap();
}

// `test_strategy_missing_dim_raises` (a strategy without `dim`) and
// `test_detector_is_not_constructor_passable` (`SimulationEngine(detector=...)`) have no
// counterpart: every slot enum has a `dim()` and `new` takes no detector.

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_detector.py
// ---------------------------------------------------------------------------

fn detector_system() -> System {
    isolate();
    System::from_ball_list(
        Cue::default(),
        Table::default(TableType::POCKET).unwrap(),
        vec![
            Ball::create("cue", Some([0.5, 0.5]), None, BallParams::default()),
            Ball::create("1", Some([0.7, 0.5]), None, BallParams::default()),
            Ball::create("2", Some([0.9, 0.5]), None, BallParams::default()),
        ],
    )
    .unwrap()
}

/// One event of each type, all at the same simulation time.
fn make_events(s: &System) -> Vec<(&'static str, Event)> {
    let cue = &s.balls["cue"];
    vec![
        ("stick_ball", stick_ball_collision(&s.cue, cue, 0.0, false)),
        (
            "pocket",
            ball_pocket_collision(cue, s.table.pockets.values().next().unwrap(), 0.0, false),
        ),
        ("transition", sliding_rolling_transition(cue, 0.0, false)),
        ("off_table", ball_off_table_collision(cue, 0.0, false)),
        (
            "ball_ball",
            ball_ball_collision(cue, &s.balls["1"], 0.0, false),
        ),
        (
            "linear_cushion",
            ball_linear_cushion_collision(
                cue,
                s.table.cushion_segments.linear.values().next().unwrap(),
                0.0,
                false,
            ),
        ),
        (
            "circular_cushion",
            ball_circular_cushion_collision(
                cue,
                s.table.cushion_segments.circular.values().next().unwrap(),
                0.0,
                false,
            ),
        ),
        ("none", null_event(0.0, false)),
    ]
}

#[test]
fn test_event_priority_sorts_by_tier() {
    let system = detector_system();
    let events = make_events(&system);
    let mut keyed: Vec<(i64, f64, &str)> = events
        .iter()
        .map(|(name, e)| {
            let (tier, energy) = _get_event_priority(e, &system).unwrap();
            (tier, -energy, *name)
        })
        .collect();
    // `sorted(..., key=(tier, -energy))` is stable
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.partial_cmp(&b.1).unwrap()));
    let tiers: Vec<i64> = keyed.iter().map(|k| k.0).collect();
    let mut sorted_tiers = tiers.clone();
    sorted_tiers.sort();
    assert_eq!(tiers, sorted_tiers, "tiers should be non-decreasing");
    assert_eq!(keyed[0].2, "stick_ball");
    assert_eq!(keyed[keyed.len() - 1].2, "none");
}

#[test]
fn test_pocket_outranks_off_table_for_the_same_ball() {
    let system = detector_system();
    let events = make_events(&system);
    let get = |name: &str| &events.iter().find(|(n, _)| *n == name).unwrap().1;
    let (pocket_tier, pocket_energy) = _get_event_priority(get("pocket"), &system).unwrap();
    let (off_tier, off_energy) = _get_event_priority(get("off_table"), &system).unwrap();
    assert_eq!(pocket_energy, off_energy);
    assert!(pocket_tier < off_tier);
}

// ---------------------------------------------------------------------------
// tests/evolution/test_continuous.py
// ---------------------------------------------------------------------------

#[test]
fn test_continuize_inplace() {
    // Simulate a system
    let system = simulated_example();

    // Now continuize it (no inplace)
    let mut original = system.clone();
    let continuized_system = continuize(&mut original, 0.01, false).unwrap();

    // Passed system is not continuized
    assert!(!original.continuized());

    // Returned system is
    assert!(continuized_system.continuized());

    // Simulate another system
    let mut system = simulated_example();

    // Now continuize it (inplace)
    let continuized_system = continuize(&mut system, 0.01, true).unwrap();

    // Passed system is continuized
    assert!(system.continuized());

    // Returned system is continuized, and it is the passed system (a clone of it here)
    assert!(continuized_system.continuized());
    assert_eq!(continuized_system, system);
}

#[test]
fn test_continuize_ball_is_the_per_ball_work_of_continuize() {
    let system = simulated_example();
    let reference = continuize_copy(&system, 0.01).unwrap();

    for (ball_id, ball) in &system.balls {
        let history = continuize_ball(ball, 0.01).unwrap();
        let (rvws, ss, ts) = history.vectorize().unwrap();
        let (e_rvws, e_ss, e_ts) = reference.balls[ball_id].history_cts.vectorize().unwrap();
        assert_eq!(rvws, e_rvws);
        assert_eq!(ss, e_ss);
        assert_eq!(ts, e_ts);
        assert!(ball.history_cts.empty());
    }
}

#[test]
fn test_continuize_ball_ends_with_a_single_final_state() {
    let system = simulated_example();
    let ball = &system.balls["cue"];

    let history = continuize_ball(ball, 0.01).unwrap();

    assert_eq!(history.get(-1).unwrap(), ball.history.get(-1).unwrap());
    assert!(history.get(-2).unwrap().t < history.get(-1).unwrap().t);
}

#[test]
fn test_interpolate_ball_states_exact_match() {
    // Simulate and continuize a system
    let system = simulated_example();
    let ball = &system.balls["cue"];

    // Pick specific timestamps from history
    let t0 = ball.history.get(3).unwrap().t;
    let t1 = ball.history.get(4).unwrap().t;

    // Interpolate at those exact timestamps
    let states = interpolate_ball_states(ball, &[t0, t1], false).unwrap();

    // Should match exactly
    assert_eq!(states.len(), 2);
    assert_eq!(states[0], ball.history.get(3).unwrap());
    assert_eq!(states[1], ball.history.get(4).unwrap());
}

#[test]
fn test_interpolate_ball_states_intermediate() {
    let system = simulated_example();
    let ball = &system.balls["cue"];

    // Pick a timestamp between two history entries
    let t0 = ball.history.get(0).unwrap().t;
    let t1 = ball.history.get(1).unwrap().t;
    let t_mid = (t0 + t1) / 2.0;

    // Interpolate at the midpoint
    let states = interpolate_ball_states(ball, &[t_mid], false).unwrap();

    // Should be a valid state
    assert_eq!(states[0].t, t_mid);
}

#[test]
fn test_interpolate_ball_states_out_of_range() {
    let system = simulated_example();
    let ball = &system.balls["cue"];

    // Timestamp before history starts
    let t_before = ball.history.get(0).unwrap().t - 1.0;

    // Timestamp after history ends
    let t_after = ball.history.get(-1).unwrap().t + 1.0;

    // Raises error when extrapolate is False
    assert_eq!(
        interpolate_ball_states(ball, &[t_before], false)
            .unwrap_err()
            .python_name(),
        "ValueError"
    );
    assert_eq!(
        interpolate_ball_states(ball, &[t_after], false)
            .unwrap_err()
            .python_name(),
        "ValueError"
    );

    // Returns boundary states when extrapolate is True
    let before_states = interpolate_ball_states(ball, &[t_before], true).unwrap();
    assert_eq!(before_states.len(), 1);
    assert_eq!(before_states[0], ball.history.get(0).unwrap());

    let after_states = interpolate_ball_states(ball, &[t_after], true).unwrap();
    assert_eq!(after_states.len(), 1);
    assert_eq!(after_states[0], ball.history.get(-1).unwrap());
}

#[test]
fn test_interpolate_ball_states_empty_history() {
    // Create a ball with empty history
    let system = example();
    let ball = &system.balls["cue"];

    // Should raise error
    let err = interpolate_ball_states(ball, &[0.5], false).unwrap_err();
    assert_eq!(
        err,
        Error::Value("Cannot interpolate from empty history".into())
    );
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_introspection.py
// ---------------------------------------------------------------------------

fn snapshots_of_example() -> (System, SimulationSnapshotSequence) {
    let system = example();
    simulate_with_snapshots(&system, &SimulateWithSnapshotsOptions::default()).unwrap()
}

#[test]
fn test_simulate_with_snapshots_equivalence_with_simulate() {
    // Tests that `simulate_with_snapshots` returns same thing as `simulate`.
    let system = example();
    let (result, _) =
        simulate_with_snapshots(&system, &SimulateWithSnapshotsOptions::default()).unwrap();
    assert_eq!(
        result,
        simulate_copy(&system, &SimulateOptions::default()).unwrap()
    );
}

#[test]
fn test_snapshot_sequence_roundtrip() {
    let (_, seq) = snapshots_of_example();
    let output = fresh_dir("roundtrip").join("seq.json");
    seq.save(&output).unwrap();
    assert_eq!(seq, SimulationSnapshotSequence::load(&output).unwrap());
}

#[test]
fn test_selected_event_in_all_possible_events() {
    let (_, seq) = snapshots_of_example();
    for step in 0..seq.len() - 1 {
        let snapshot = seq.get(step as isize).unwrap();
        let all_events = snapshot.get_prospective_events().unwrap();
        let first_event = &all_events[0];

        assert_eq!(snapshot.next_event.event_type, first_event.event_type);
        assert_eq!(snapshot.next_event.time, first_event.time);
    }
}

#[test]
fn test_pre_evolve_equals_snapshot_system() {
    // `pre_evolve_system` returns an equal system (a copy: Rust has no `is`)
    let (_, seq) = snapshots_of_example();
    for step in 0..seq.len() {
        let snapshot = seq.get(step as isize).unwrap();
        assert_eq!(snapshot.pre_evolve_system().unwrap(), snapshot.system);
    }
}

#[test]
fn test_post_evolve_advances_time() {
    let (_, seq) = snapshots_of_example();
    for step in 0..seq.len() {
        let snapshot = seq.get(step as isize).unwrap();
        let event = &snapshot.next_event;
        let post_evolve = snapshot.post_evolve_system(event).unwrap();
        assert_eq!(post_evolve.t, event.time);
    }
}

#[test]
fn test_post_resolve_of_n_equals_pre_evolve_of_n_plus_1() {
    let (_, seq) = snapshots_of_example();
    for step in 0..seq.len() - 1 {
        let current = seq.get(step as isize).unwrap();
        let next = seq.get(step as isize + 1).unwrap();

        let post_resolve = current.post_resolve_system(&current.next_event).unwrap();
        let pre_evolve_next = next.pre_evolve_system().unwrap();

        assert_eq!(post_resolve, pre_evolve_next, "step {step}");
    }
}

#[test]
fn test_system_state_progression() {
    // pre_evolve -> post_evolve -> post_resolve
    let (_, seq) = snapshots_of_example();
    for step in 0..seq.len() {
        let snapshot = seq.get(step as isize).unwrap();
        let event = &snapshot.next_event;

        let pre_evolve = snapshot.pre_evolve_system().unwrap();
        let post_evolve = snapshot.post_evolve_system(event).unwrap();
        let post_resolve = snapshot.post_resolve_system(event).unwrap();

        assert!(pre_evolve.t <= post_evolve.t);
        assert_eq!(post_evolve.t, event.time);
        assert_eq!(post_resolve.t, event.time);
    }
}

// ---------------------------------------------------------------------------
// Quirks and unit tests of the port
// ---------------------------------------------------------------------------

/// Q-Y1: `SimulationEngine(is_3d=True)` takes the 2D default resolver and fails.
#[test]
fn quirk_3d_engine_default_resolver_is_the_2d_one() {
    isolate();
    let err = SimulationEngine::new(true, None).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(
        err.to_string()
            .starts_with("Resolver.ball_ball (FrictionalInelastic2D) has dim=two,"),
        "{err}"
    );
}

/// Q-Y4: `max_events` is compared with `>` after the event is resolved: `max_events = 3` ends
/// the simulation with five events resolved (the oracle's snapshot example has five steps).
#[test]
fn quirk_max_events_stops_one_event_late() {
    let system = example();
    let options = SimulateOptions {
        max_events: 3,
        ..SimulateOptions::default()
    };
    let shot = simulate_copy(&system, &options).unwrap();
    // the first `none`, five events, the closing `none`
    assert_eq!(shot.events.len(), 7);
    assert_eq!(shot.events[0].event_type, EventType::NONE);
    assert_eq!(shot.events[6].event_type, EventType::NONE);
    // the balls are stopped
    for ball in shot.balls.values() {
        assert!(constants::is_out_of_play(ball.state.s) || ball.state.s == constants::STATIONARY);
    }
}

/// Q-E1: the first event's time is the Python int `0`; so is the last when nothing moved.
#[test]
fn quirk_first_event_time_is_an_int() {
    let shot = simulated_example();
    let SValue::Map(system) = shot.unstructure(SerializeFormat::JSON) else {
        panic!("map")
    };
    let SValue::List(events) = &system["events"] else {
        panic!("events")
    };
    let SValue::Map(first) = &events[0] else {
        panic!("event")
    };
    assert_eq!(first["time"], SValue::Int(0));
    let SValue::Map(second) = &events[1] else {
        panic!("event")
    };
    assert!(
        matches!(second["time"], SValue::Float(_)),
        "{:?}",
        second["time"]
    );

    // a shot nothing happens in: both `none` events at the int 0, and `t` too
    let mut still = example();
    still.cue.V0 = 0.0;
    let shot = simulate_copy(&still, &SimulateOptions::default()).unwrap();
    assert_eq!(shot.events.len(), 2, "{:?}", shot.events);
    let SValue::Map(system) = shot.unstructure(SerializeFormat::JSON) else {
        panic!("map")
    };
    assert_eq!(system["t"], SValue::Int(0));
    let SValue::List(events) = &system["events"] else {
        panic!("events")
    };
    for e in events {
        let SValue::Map(e) = e else { panic!("event") };
        assert_eq!(e["time"], SValue::Int(0));
    }
}

/// The transition cache hands out its own event object in Python, and `resolve` fills it in:
/// the snapshot's copy of the cache shows the resolved transition (with `initial` and `final`).
#[test]
fn quirk_snapshot_transition_cache_holds_the_resolved_transition() {
    let (_, seq) = snapshots_of_example();
    let mut found = 0;
    for snapshot in &seq.steps {
        let event = &snapshot.next_event;
        if event.event_type.is_transition() {
            let cached = &snapshot.transition_cache.transitions[&event.agents[0].id];
            assert_eq!(cached, event);
            assert!(cached.agents[0].initial.is_some() && cached.agents[0].final_.is_some());
            found += 1;
        }
    }
    assert!(found > 0, "the example has transitions");

    // and an event cached at one step and resolved at a later one shows its agents' states in
    // the earlier snapshots too (`Event.copy()` shares the agents)
    let aliased = seq.steps.iter().any(|snapshot| {
        snapshot
            .transition_cache
            .transitions
            .iter()
            .any(|(id, cached)| {
                *id != snapshot.next_event.agents[0].id && cached.agents[0].initial.is_some()
            })
    });
    assert!(aliased, "no cached transition shows a later resolution");
}

/// `simulate(inplace)`: the passed system is the simulated one, a copy leaves it alone.
#[test]
fn simulate_inplace_flag() {
    let mut system = example();
    assert!(!system.simulated());

    let copy = simulate(&mut system, &SimulateOptions::default()).unwrap();
    assert!(!system.simulated());
    assert!(copy.simulated());

    let options = SimulateOptions {
        inplace: true,
        ..SimulateOptions::default()
    };
    let returned = simulate(&mut system, &options).unwrap();
    assert!(system.simulated());
    assert_eq!(returned, system);
    assert_eq!(copy, system);
}

/// `simulate(continuous=True)` continuizes with `dt = 0.01` unless one is given.
#[test]
fn simulate_continuous() {
    let system = example();
    let options = SimulateOptions {
        continuous: true,
        ..SimulateOptions::default()
    };
    let shot = simulate_copy(&system, &options).unwrap();
    for ball in shot.balls.values() {
        assert!(!ball.history_cts.empty());
    }
    assert_eq!(
        shot,
        continuize_copy(
            &simulate_copy(&system, &SimulateOptions::default()).unwrap(),
            0.01
        )
        .unwrap()
    );

    let options = SimulateOptions {
        continuous: true,
        dt: Some(0.05),
        ..SimulateOptions::default()
    };
    let coarse = simulate_copy(&system, &options).unwrap();
    assert!(
        coarse.balls["cue"].history_cts.len() < shot.balls["cue"].history_cts.len(),
        "a larger dt gives fewer states"
    );
}

/// `t_final` ends the simulation after the first event at or beyond it.
#[test]
fn simulate_t_final() {
    let system = example();
    let full = simulate_copy(&system, &SimulateOptions::default()).unwrap();
    let options = SimulateOptions {
        t_final: Some(0.5),
        ..SimulateOptions::default()
    };
    let shot = simulate_copy(&system, &options).unwrap();
    assert!(shot.events.len() < full.events.len());
    let last = shot.events.last().unwrap();
    assert_eq!(last.event_type, EventType::NONE);
    assert!(shot.events[shot.events.len() - 2].time >= 0.5);
    assert!(shot.events[shot.events.len() - 3].time < 0.5);
}

/// `include` with every event type that occurs in a 2D shot gives the default result; the
/// `ball_table` and `ball_off_table` events only occur in 3D shots (Q-Y3: leaving out an event
/// type that does occur never ends the simulation, so that is not tested).
#[test]
fn simulate_include_restricts_the_resolved_events() {
    let system = example();
    let mut include: IndexSet<EventType> = IndexSet::new();
    for event_type in pooltool::evolution::event_based::config::INCLUDED_EVENTS.iter() {
        if *event_type != EventType::BALL_TABLE && *event_type != EventType::BALL_OFF_TABLE {
            include.insert(*event_type);
        }
    }
    let options = SimulateOptions {
        include,
        ..SimulateOptions::default()
    };
    assert_eq!(
        simulate_copy(&system, &options).unwrap(),
        simulate_copy(&system, &SimulateOptions::default()).unwrap()
    );
}

#[test]
fn default_engine_is_built_once() {
    isolate();
    let a = default_engine().unwrap() as *const SimulationEngine;
    let b = default_engine().unwrap() as *const SimulationEngine;
    assert_eq!(a, b);
    assert!(!default_engine().unwrap().is_3d);
}

/// An event scheduled in the past is a `SimulateError`: a sliding ball whose transition is due
/// at 0.2 s or so, with the clock at 2 s.
#[test]
fn step_rejects_an_event_in_the_past() {
    let mut system = example();
    let engine = engine_2d();
    let ball = system.balls.get_mut("cue").unwrap();
    ball.state = BallState::new(
        [[0.5, 0.5, ball.params.R], [0.1, 0.0, 0.0], [0.0, 0.0, 0.0]],
        constants::SLIDING,
        0.0,
    );
    system.t = 2.0;
    let mut sim = _SimulationState::new(
        &mut system,
        &engine,
        None,
        SimulateOptions::default().include,
        0,
    )
    .unwrap();
    let err = sim.step().unwrap_err();
    assert_eq!(err.python_name(), "SimulateError", "{err}");
}

// ---------------------------------------------------------------------------
// Tests of other upstream files that run `simulate` (the packages that own the detectors and
// the resolver left them to this one): `test_ball_pocket.py`, `test_ball_off_table.py`,
// `test_ball_table.py` and `test_resolver.py`
// ---------------------------------------------------------------------------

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

fn launch(ball: &mut Ball, xy: (f64, f64), height: f64, v: [f64; 3]) {
    ball.state.rvw[0] = [xy.0, xy.1, ball.params.R + height];
    ball.state.rvw[1] = v;
    ball.state.s = constants::AIRBORNE;
}

fn pocket_table() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

/// `SimulationEngine(is_3d=True, resolver=Resolver.default(is_3d=True))`.
fn engine_3d_from_yaml() -> SimulationEngine {
    isolate();
    SimulationEngine::new(true, Some(Resolver::default(true).unwrap())).unwrap()
}

fn one_ball_shot(table: Table, ball: Ball) -> System {
    System::from_ball_list(Cue::default(), table, vec![ball]).unwrap()
}

fn simulate_in_place_with(shot: &mut System, engine: &SimulationEngine) {
    let options = SimulateOptions {
        engine: Some(engine),
        inplace: true,
        ..SimulateOptions::default()
    };
    simulate(shot, &options).unwrap();
}

fn count(shot: &System, event_type: EventType) -> usize {
    shot.events
        .iter()
        .filter(|e| e.event_type == event_type)
        .count()
}

// `build_3d_engine()` of the upstream helpers patches the `dim` of the 2D default strategies to
// `Dim.THREE`; the tests below run on the real 3D resolver (a `dim` is not patchable)

#[test]
fn test_airborne_ball_above_pocket_is_pocketed() {
    // End-to-end: an airborne ball dropping into a pocket produces a BALL_POCKET event.
    let engine = engine_3d();
    let table = pocket_table();
    let pocket = table.pockets.values().next().unwrap();

    let mut ball = Ball::create("cue", None, None, BallParams::default());
    ball.state.rvw[0] = [pocket.a(), pocket.b(), ball.params.R + 0.1];
    ball.state.s = constants::AIRBORNE;

    let mut shot = one_ball_shot(table.clone(), ball);
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(count(&shot, EventType::BALL_POCKET), 1);
    assert_eq!(shot.balls["cue"].state.s, constants::POCKETED);
}

#[test]
fn test_ball_landing_in_pocket_immediately_is_pocketed() {
    // End-to-end: the pocket event outranks the simultaneous table collision.
    let engine = engine_3d();
    let table = pocket_table();
    let pocket = table.pockets.values().next().unwrap();

    let mut ball = Ball::create("cue", None, None, BallParams::default());
    ball.state.rvw[0] = [pocket.a() + 0.3 * pocket.radius, pocket.b(), ball.params.R];
    ball.state.rvw[1] = [0.2, 0.0, -1e-3];
    ball.state.s = constants::AIRBORNE;

    let mut shot = one_ball_shot(table.clone(), ball);
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(shot.events[1].event_type, EventType::BALL_POCKET);
    assert_eq!(shot.balls["cue"].state.s, constants::POCKETED);
}

#[test]
fn test_landing_on_a_ball_resolves_both_events() {
    // A ball touching down exactly as it touches another ball is handled either way. Both
    // events are due at once and share a priority tier. Whichever resolves first invalidates
    // the other, which is recomputed from the new state and resolved when it is next due,
    // which may be a hair later than the original instant.
    let engine = engine_3d();
    let table = pocket_table();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let resting = Ball::create(
        "resting",
        Some([w / 2.0, l / 4.0]),
        None,
        BallParams::default(),
    );

    let mut landing = Ball::create("landing", None, None, BallParams::default());
    let R = landing.params.R;
    landing.state.rvw[0] = [w / 2.0 - 2.0 * R + 1e-9, l / 4.0, R];
    landing.state.rvw[1] = [1.0, 0.0, -0.5];
    landing.state.s = constants::AIRBORNE;

    let cue = Cue {
        cue_ball_id: "landing".to_string(),
        ..Cue::default()
    };
    let mut shot = System::from_ball_list(cue, table.clone(), vec![resting, landing]).unwrap();
    simulate_in_place_with(&mut shot, &engine);

    let first_two: Vec<EventType> = shot.events[1..3].iter().map(|e| e.event_type).collect();
    assert!(
        first_two.contains(&EventType::BALL_TABLE) && first_two.contains(&EventType::BALL_BALL)
    );
    assert_eq!(shot.events[1].time, 0.0);
    assert!(shot.events[2].time < 1e-3);
    assert!(constants::is_on_table(shot.balls["landing"].state.s));
    assert!(constants::is_on_table(shot.balls["resting"].state.s));
}

fn side_pocket_flight(table: &Table, v: [f64; 3]) -> Ball {
    // An airborne ball heading straight for the left side pocket's mouth.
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
fn test_flight_into_side_pocket_is_pocketed() {
    // Regression: the ball used to freeze at the edge before it could be pocketed.
    let engine = engine_3d_from_yaml();
    let table = pocket_table();
    let ball = side_pocket_flight(&table, [-2.0, 0.0, 0.3]);

    let mut shot = one_ball_shot(table, ball);
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(count(&shot, EventType::BALL_POCKET), 1);
    assert_eq!(count(&shot, EventType::BALL_OFF_TABLE), 0);
    assert_eq!(shot.balls["cue"].state.s, constants::POCKETED);
}

#[test]
fn test_flight_over_side_pocket_leaves_at_its_far_side() {
    // A ball clearing the pocket leaves the table where it exits the pocket circle.
    let engine = engine_3d_from_yaml();
    let table = pocket_table();
    let ball = side_pocket_flight(&table, [-3.0, 0.0, 1.5]);
    let pocket = table.pockets["lc"].clone();
    let t_exit = disk_exit_time(&ball, pocket.a(), pocket.b(), pocket.radius);

    let mut shot = one_ball_shot(table, ball);
    simulate_in_place_with(&mut shot, &engine);

    let off: Vec<&Event> = shot
        .events
        .iter()
        .filter(|e| e.event_type == EventType::BALL_OFF_TABLE)
        .collect();
    assert_eq!(off.len(), 1);
    assert_approx(off[0].time, t_exit);
    assert_eq!(count(&shot, EventType::BALL_POCKET), 0);
    assert_eq!(shot.balls["cue"].state.s, constants::OFF_TABLE);
    assert_approx(
        shot.balls["cue"].state.rvw[0][0],
        pocket.a() - pocket.radius,
    );
}

#[test]
fn test_ball_flying_over_cushion_goes_off_table() {
    // A ball clearing the cushion crosses the boundary, freezes there, and the shot ends.
    let engine = engine_3d_from_yaml();
    let table = pocket_table();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(
        &mut ball,
        (0.1, table.l().unwrap() / 4.0),
        0.2,
        [-2.0, 0.0, 1.0],
    );

    let mut shot = one_ball_shot(table.clone(), ball);
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(count(&shot, EventType::BALL_OFF_TABLE), 1);
    assert_eq!(count(&shot, EventType::BALL_LINEAR_CUSHION), 0);

    let state = &shot.balls["cue"].state;
    let (x_min, _, _, _) =
        pooltool::evolution::event_based::detect::ball_off_table::off_table_bounds(&table).unwrap();
    assert_eq!(state.s, constants::OFF_TABLE);
    assert!(state.rvw.iter().flatten().all(|x| x.is_finite()));
    assert_approx(state.rvw[0][0], x_min);
    for k in 0..3 {
        assert_approx(state.rvw[1][k], 0.0);
        assert_approx(state.rvw[2][k], 0.0);
    }
    assert!(shot.events.last().unwrap().time < 1.0);
}

#[test]
fn test_low_hop_hits_cushion_instead() {
    // A ball too low to clear the cushion collides with it and stays on the table.
    let engine = engine_3d_from_yaml();
    let table = pocket_table();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    launch(
        &mut ball,
        (0.1, table.l().unwrap() / 4.0),
        0.002,
        [-2.0, 0.0, 0.0],
    );

    let mut shot = one_ball_shot(table, ball);
    simulate_in_place_with(&mut shot, &engine);

    assert!(count(&shot, EventType::BALL_LINEAR_CUSHION) >= 1);
    assert_eq!(count(&shot, EventType::BALL_OFF_TABLE), 0);
    assert!(constants::is_on_table(shot.balls["cue"].state.s));
}

fn rack_with_ball_off_table() -> System {
    // A nine-ball rack whose 3 ball sits frozen off the table at rail height.
    let table = pocket_table();
    let balls = pooltool::layouts::get_rack(
        pooltool::game::datatypes::GameType::NINEBALL,
        &table,
        None,
        None,
        1e-3,
    )
    .unwrap();
    let l = table.l().unwrap();
    let mut shot = System::new(Cue::default(), table, balls).unwrap();
    let gone = shot.balls.get_mut("3").unwrap();
    gone.state.rvw[0] = [-0.03, l / 4.0, gone.params.R + 0.1];
    gone.state.s = constants::OFF_TABLE;
    shot
}

#[test]
fn test_shot_proceeds_with_a_ball_off_table() {
    // Regression: the phantom energy suppressed the cue strike, so no shot happened.
    isolate();
    let engine = engine_3d_from_yaml();
    let mut shot = rack_with_ball_off_table();
    shot.strike(pooltool::objects::cue::datatypes::CueState {
        V0: Some(2.0),
        phi: Some(90.0),
        ..Default::default()
    })
    .unwrap();
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(count(&shot, EventType::STICK_BALL), 1);
    assert_eq!(shot.balls["3"].state.s, constants::OFF_TABLE);
}

#[test]
fn test_off_table_ball_takes_part_in_no_collisions() {
    // A ball flying through a frozen off-table ball is not deflected by it.
    //
    // Balls leaving along the same trajectory pile up at the same boundary point, so the
    // later ball's path runs straight through the earlier one. Out-of-play balls take
    // part in no physics, so no collision may be detected and the frozen ball must stay
    // exactly as it was.
    let engine = engine_3d_from_yaml();
    let table = pocket_table();
    let mut frozen = Ball::create("frozen", None, None, BallParams::default());
    let (x_min, _, _, _) =
        pooltool::evolution::event_based::detect::ball_off_table::off_table_bounds(&table).unwrap();
    frozen.state.rvw[0] = [x_min, table.l().unwrap() / 4.0, frozen.params.R + 0.1];
    frozen.state.s = constants::OFF_TABLE;
    let frozen_rvw = frozen.state.rvw;

    let mut flying = Ball::create("flying", None, None, BallParams::default());
    launch(
        &mut flying,
        (0.3, table.l().unwrap() / 4.0),
        0.1,
        [-2.0, 0.0, 0.8],
    );
    let flying_R = flying.params.R;
    let frozen_R = frozen.params.R;

    let cue = Cue {
        cue_ball_id: "flying".to_string(),
        ..Cue::default()
    };
    let mut shot = System::from_ball_list(cue, table, vec![frozen, flying]).unwrap();
    simulate_in_place_with(&mut shot, &engine);

    assert_eq!(count(&shot, EventType::BALL_BALL), 0);
    assert_eq!(count(&shot, EventType::BALL_OFF_TABLE), 1);
    assert_eq!(shot.balls["frozen"].state.s, constants::OFF_TABLE);
    for (row, expected) in shot.balls["frozen"].state.rvw.iter().zip(&frozen_rvw) {
        for (x, e) in row.iter().zip(expected) {
            assert_approx(*x, *e);
        }
    }
    assert_eq!(shot.balls["flying"].state.s, constants::OFF_TABLE);

    assert!(pooltool::ptmath::is_overlapping(
        &shot.balls["flying"].state.rvw,
        &shot.balls["frozen"].state.rvw,
        flying_R,
        frozen_R,
        0.0,
    ));
}

#[test]
fn test_default_resolvers_match_their_engine_dimensionality() {
    isolate();
    SimulationEngine::new(false, Some(default_resolver())).unwrap();
    SimulationEngine::new(true, Some(default_resolver_3d())).unwrap();
}

#[test]
fn test_histories_survive_a_save_and_load_round_trip() {
    // tests/system/test_datatypes.py (needs `simulate` and `continuize`)
    for ext in ["json", "msgpack"] {
        let mut system = simulated_example();
        continuize(&mut system, 0.01, true).unwrap();

        let path = fresh_dir("histories").join(format!("shot.{ext}"));
        system.save(&path, false).unwrap();
        let loaded = System::load(&path).unwrap();

        for (ball_id, ball) in &system.balls {
            assert_eq!(loaded.balls[ball_id].history, ball.history, "{ext}");
            assert_eq!(loaded.balls[ball_id].history_cts, ball.history_cts, "{ext}");
        }
    }
}
