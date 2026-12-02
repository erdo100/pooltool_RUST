//! Work package C28: integration tests of the simulation (no source file; the code under test
//! belongs to C18, C20, C21 and C22).
//!
//! * **Full shots** over `fixtures/simulation/**` (class `Shot`, CONTRACT.md 5.6): every one of
//!   the 194 shots is simulated from its recorded input with the engine of its `meta.engine`
//!   (`max_events = 4000`, as the oracle ran them) and compared with the recorded run: the event
//!   list (type, agents with their `initial` and `final` states, time), every ball's whole
//!   history (`states[k]` after event k) and the final state. On the reference platform the
//!   comparison is bit for bit and a shot must match entirely. On other platforms a time that
//!   differs by more than `Shot` ends the comparison of that shot (the index is printed), and a
//!   shot that `fixtures/c28/chaos.json` marks as `chaotic` (its event sequence changes under a
//!   one-ulp perturbation of the cue ball or the cue azimuth) is compared only up to its
//!   `first_divergence`.
//! * The resolver variants (`simulation/models/*`: every non-default strategy of every slot,
//!   5 shots each), the 3D shots (54, on 3D engines) and the games (5 games x 10 default shots, 3
//!   shots on the 3D engine, 8 pot attempts on the pocket tables) are checked for coverage
//!   against the oracle's other fixtures, so that a new variant without shots fails here.
//! * The upstream pytest files `tests/evolution/event_based/test_simulate.py` and
//!   `test_collision_cache_invalidation.py`, case by case with the same names in snake_case.
//!   Differences are noted at the test: `pytest.monkeypatch` of the module level tables and of
//!   `CollisionCache.invalidate` cannot be written (Rust has one implementation: the "original"
//!   algorithm is the test's own function and the simulation loop of the reference run is
//!   written with `_SimulationState`), `CannedDetector` cannot replace the engine's detector
//!   (the detector is a struct), so the "event in the past" test makes the real detector's
//!   transition lie in the past by moving the clock.
//! * A timing table (Rust against the oracle's recorded Python time, `oracle/timing/
//!   c28_python.json`), printed by `timing_table_rust_against_python` (run with `--nocapture`).
//!
//! The numpy random stream is process-global, as in Python: no test here compares random values.

#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use pooltool::ai::aim;
use pooltool::compat::{IndexMap, IndexSet};
use pooltool::constants;
use pooltool::error::Error;
use pooltool::events::datatypes::{AgentType, Event, EventType, Object};
use pooltool::events::factory::{
    ball_ball_collision, ball_pocket_collision, null_event, rolling_stationary_transition,
    stick_ball_collision,
};
use pooltool::events::filter::{by_time, by_type, filter_ball, filter_events, filter_type};
use pooltool::events::utils::event_type_to_ball_indices;
use pooltool::evolution::continuous::continuize_in_place;
use pooltool::evolution::engine::SimulationEngine;
use pooltool::evolution::event_based::_utils::_system_has_energy;
use pooltool::evolution::event_based::cache::{CollisionCache, TransitionCache};
use pooltool::evolution::event_based::detect::ball_ball::{
    ball_ball_collision_time_2d, get_next_ball_ball_event,
};
use pooltool::evolution::event_based::detect::detector::EventDetector;
use pooltool::evolution::event_based::simulate::{
    _SimulationState, SimulateOptions, simulate, simulate_copy, simulate_in_place,
};
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::ball::sets::BallSet;
use pooltool::objects::cue::datatypes::{Cue, CueState};
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::objects::table::specs::{BilliardTableSpecs, TableSpecs};
use pooltool::physics::utils::rel_velocity;
use pooltool::ptmath::cross;
use pooltool::ptmath::roots::quadratic;
use pooltool::serialize::{SerializeFormat, Structure, Value as SValue, conversion, from_msgpack};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Value, f64_of, i64_of, load_json, mat3, str_of};
use pooltool::testkit::tol::{REFERENCE_PLATFORM, Tol, check_slice};

type Check = std::result::Result<(), String>;

/// `max_events` of the oracle's runs (`gen_simulation.MAX_EVENTS`).
const MAX_EVENTS: i64 = 4000;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fresh_dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("pooltool_c28_{}_{tag}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn isolate() {
    pooltool::testkit::isolate_config();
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

/// `msgpack` file -> serde JSON: non-finite floats are the README's strings.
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

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).expect("table name")).expect("table")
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

fn state_eq(got: &BallState, exp: &Value, tol: Tol, what: &str) -> Check {
    let rvw: Vec<f64> = got.rvw.iter().flatten().copied().collect();
    let expected: Vec<f64> = mat3(&exp["rvw"]).iter().flatten().copied().collect();
    check_slice(&rvw, &expected, tol, &format!("{what} rvw"))?;
    if got.s != i64_of(&exp["s"]) {
        return Err(format!("{what}: s {} vs {}", got.s, exp["s"]));
    }
    check_slice(&[got.t], &[f64_of(&exp["t"])], tol, &format!("{what} t"))
}

/// Every `.msgpack` below `fixtures/simulation`, sorted, with its id (`<game>/<name>`).
fn simulation_files() -> Vec<(String, PathBuf)> {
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
    let root = fixtures::path("simulation");
    let mut paths = Vec::new();
    walk(&root, &mut paths);
    paths
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(&root).unwrap().with_extension("");
            (rel.to_string_lossy().replace('\\', "/"), p)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Full shots over simulation/**
// ---------------------------------------------------------------------------

/// How far a shot was compared.
#[derive(Debug, Default)]
struct Compared {
    /// Events compared (all of them for a complete shot).
    events: usize,
    /// Events of the recorded shot.
    total: usize,
    /// Why the comparison stopped early (never on the reference platform).
    stopped: Option<String>,
    /// Event types of the Rust run (for the counts of the index).
    counts: IndexMap<String, usize>,
}

fn check_agent(
    got: &pooltool::events::datatypes::Agent,
    exp: &Value,
    tol: Tol,
    what: &str,
) -> Check {
    if got.id != str_of(&exp["id"]) {
        return Err(format!("{what}: agent id {} vs {}", got.id, exp["id"]));
    }
    if got.agent_type.value() != str_of(&exp["agent_type"]) {
        return Err(format!(
            "{what}: agent type {} vs {}",
            got.agent_type.value(),
            exp["agent_type"]
        ));
    }
    match got.agent_type {
        AgentType::BALL => {
            for (label, ours, theirs) in [
                ("initial", &got.initial, &exp["initial"]),
                ("final", &got.final_, &exp["final"]),
            ] {
                let Some(Object::Ball(ball)) = ours else {
                    return Err(format!("{what}: ball agent without {label}"));
                };
                state_eq(&ball.state, theirs, tol, &format!("{what} {label}"))?;
            }
        }
        AgentType::CUE => {
            let Some(Object::Cue(cue)) = &got.initial else {
                return Err(format!("{what}: cue agent without initial"));
            };
            let expected = Cue::structure(&to_svalue(&exp["initial"]), SerializeFormat::JSON)
                .map_err(|e| format!("{what}: cue: {e}"))?;
            check_slice(
                &[cue.V0, cue.phi, cue.theta, cue.a, cue.b],
                &[
                    expected.V0,
                    expected.phi,
                    expected.theta,
                    expected.a,
                    expected.b,
                ],
                tol,
                &format!("{what} cue"),
            )?;
            if cue.id != expected.id || cue.cue_ball_id != expected.cue_ball_id {
                return Err(format!("{what}: cue ids"));
            }
        }
        AgentType::POCKET => {
            for (label, ours, theirs) in [
                ("initial", &got.initial, &exp["initial"]),
                ("final", &got.final_, &exp["final"]),
            ] {
                let Some(Object::Pocket(pocket)) = ours else {
                    return Err(format!("{what}: pocket agent without {label}"));
                };
                let contains: Vec<String> = pocket.contains.iter().cloned().collect();
                if sorted(contains) != sorted(id_list(&theirs["contains"])) {
                    return Err(format!("{what}: pocket contents {label}"));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Event `k`: type, time, agents. `Err(Hard)` for a difference that fails on every platform,
/// `Err(Soft)` for a time that is off by more than `Shot` (only an error on the reference platform).
enum Mismatch {
    Hard(String),
    Soft(String),
}

fn check_event(got: &Event, exp: &Value, k: usize) -> Result<(), Mismatch> {
    let what = format!("events[{k}]");
    let expected_type = EventType::from_value(str_of(&exp["event_type"])).unwrap();
    if got.event_type != expected_type {
        return Err(Mismatch::Hard(format!(
            "{what}: type {} expected {expected_type}",
            got.event_type
        )));
    }
    let agents = exp["agents"].as_array().unwrap();
    if got.agents.len() != agents.len() {
        return Err(Mismatch::Hard(format!(
            "{what}: {} agents, expected {}",
            got.agents.len(),
            agents.len()
        )));
    }
    let ids: Vec<String> = agents
        .iter()
        .map(|a| str_of(&a["id"]).to_string())
        .collect();
    if got.ids() != ids {
        return Err(Mismatch::Hard(format!(
            "{what}: ids {:?} expected {ids:?}",
            got.ids()
        )));
    }
    check_slice(
        &[got.time],
        &[f64_of(&exp["time"])],
        Tol::Shot,
        &format!("{what} time"),
    )
    .map_err(Mismatch::Soft)?;
    for (agent, fx) in got.agents.iter().zip(agents) {
        check_agent(agent, fx, Tol::Shot, &what).map_err(Mismatch::Soft)?;
    }
    Ok(())
}

/// A full shot: the recorded event list, histories and final states against `simulate`.
/// `limit` is the number of events to compare at most (the `first_divergence` of a chaotic shot
/// off the reference platform).
fn full_shot(path: &Path, limit: Option<usize>) -> Result<Compared, String> {
    let raw = from_msgpack(path).map_err(|e| e.to_string())?;
    let doc = svalue_to_json(&raw);
    let name = path.display().to_string();
    let engine = engine_of_shot(&doc)?;
    let system = system_from_input(raw.get("input").expect("input"));
    let options = SimulateOptions {
        engine: Some(&engine),
        max_events: MAX_EVENTS,
        ..SimulateOptions::default()
    };
    let shot = simulate_copy(&system, &options).map_err(|e| format!("{name}: {e}"))?;
    let events = doc["events"].as_array().unwrap();
    let mut out = Compared {
        total: events.len(),
        ..Compared::default()
    };
    for e in &shot.events {
        *out.counts
            .entry(e.event_type.value().to_string())
            .or_insert(0) += 1;
    }
    if !shot.simulated() {
        return Err(format!("{name}: the shot is not marked simulated"));
    }

    let mut upto = events.len().min(shot.events.len());
    if let Some(limit) = limit {
        upto = upto.min(limit);
    }
    for k in 0..upto {
        match check_event(&shot.events[k], &events[k], k) {
            Ok(()) => out.events = k + 1,
            Err(Mismatch::Hard(e)) => return Err(format!("{name}: {e}")),
            Err(Mismatch::Soft(e)) if REFERENCE_PLATFORM => return Err(format!("{name}: {e}")),
            Err(Mismatch::Soft(e)) => {
                out.stopped = Some(format!("event {k}: {e}"));
                break;
            }
        }
    }
    if out.stopped.is_none() && upto < events.len() {
        if limit.is_some_and(|l| l <= upto) && !REFERENCE_PLATFORM {
            out.stopped = Some(format!("chaotic shot: compared up to event {upto}"));
        } else {
            return Err(format!(
                "{name}: {} events, expected {}",
                shot.events.len(),
                events.len()
            ));
        }
    }
    if shot.events.len() > upto && out.stopped.is_none() {
        return Err(format!(
            "{name}: {} events, expected {}",
            shot.events.len(),
            events.len()
        ));
    }

    // the histories: `states[k]` is every ball after event k
    let ball_order = id_list(&doc["meta"]["ball_order"]);
    if shot.balls.keys().cloned().collect::<Vec<_>>() != ball_order {
        return Err(format!("{name}: ball order {:?}", shot.balls.keys()));
    }
    let states = doc["states"].as_array().unwrap();
    for (i, id) in ball_order.iter().enumerate() {
        let ball = &shot.balls[id];
        if ball.history.len() != shot.events.len() {
            return Err(format!(
                "{name}: ball {id} has {} history entries for {} events",
                ball.history.len(),
                shot.events.len()
            ));
        }
        for (k, after_k) in states.iter().enumerate().take(out.events) {
            let got = ball.history.get(k as isize).map_err(|e| e.to_string())?;
            state_eq(
                &got,
                &after_k[i],
                Tol::Shot,
                &format!("{name}: history {id}[{k}]"),
            )?;
        }
    }
    if out.stopped.is_none() {
        // the final state, the final time
        let last = &states[states.len() - 1];
        for (i, id) in ball_order.iter().enumerate() {
            state_eq(
                &shot.balls[id].state,
                &last[i],
                Tol::Shot,
                &format!("{name}: final {id}"),
            )?;
        }
        check_slice(
            &[shot.t],
            &[f64_of(&doc["meta"]["final_t"])],
            Tol::Shot,
            &format!("{name}: final time"),
        )?;
        // the pockets hold what the `ball_pocket` events put there
        for pocket in shot.table.pockets.values() {
            let expected: Vec<String> = events
                .iter()
                .filter(|e| {
                    str_of(&e["event_type"]) == "ball_pocket"
                        && str_of(&e["agents"][1]["id"]) == pocket.id
                })
                .map(|e| str_of(&e["agents"][0]["id"]).to_string())
                .collect();
            let contains: Vec<String> = pocket.contains.iter().cloned().collect();
            if sorted(contains) != sorted(expected) {
                return Err(format!("{name}: contents of pocket {}", pocket.id));
            }
        }
    }
    Ok(out)
}

fn chaos() -> Value {
    load_json("c28/chaos.json")
}

#[test]
fn every_simulation_shot_matches_the_recorded_run() {
    isolate();
    let files = simulation_files();
    assert_eq!(files.len(), 194, "simulation shots");
    let chaos = chaos();
    let mut failures = Vec::new();
    let mut complete = 0;
    let mut events_compared = 0;
    let mut events_total = 0;
    let mut stopped = Vec::new();
    let mut counts: IndexMap<String, usize> = IndexMap::new();
    for (id, path) in &files {
        let entry = &chaos["shots"][id.as_str()];
        assert!(!entry.is_null(), "chaos.json has no entry for {id}");
        let limit = if REFERENCE_PLATFORM || !entry["chaotic"].as_bool().unwrap() {
            None
        } else {
            Some(entry["first_divergence"].as_u64().unwrap() as usize)
        };
        match full_shot(path, limit) {
            Ok(c) => {
                events_compared += c.events;
                events_total += c.total;
                if let Some(why) = &c.stopped {
                    stopped.push(format!("{id}: {why}"));
                } else {
                    complete += 1;
                    for (k, n) in &c.counts {
                        *counts.entry(k.clone()).or_insert(0) += n;
                    }
                }
            }
            Err(e) => failures.push(e),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    println!(
        "C28 full shots: {complete} of {} complete, {events_compared} of {events_total} events compared",
        files.len()
    );
    for s in &stopped {
        println!("C28 stopped early: {s}");
    }
    if REFERENCE_PLATFORM {
        assert_eq!(
            complete,
            files.len(),
            "every shot matches bit for bit on the reference platform"
        );
        assert_eq!(events_compared, events_total);
        // the event counts of the index are the counts of the Rust run
        let index = load_json("simulation/index.json");
        let mut expected: IndexMap<String, usize> = IndexMap::new();
        for shot in index["shots"].as_array().unwrap() {
            for (k, n) in shot["event_counts"].as_object().unwrap() {
                *expected.entry(k.clone()).or_insert(0) += n.as_u64().unwrap() as usize;
            }
        }
        let mut got: Vec<_> = counts.into_iter().collect();
        let mut want: Vec<_> = expected.into_iter().collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "event counts of the index");
    }
}

/// The oracle's categories of shots: what the index and the folders say about the 194.
#[test]
fn the_shots_cover_games_models_and_the_3d_engine() {
    let index = load_json("simulation/index.json");
    let shots = index["shots"].as_array().unwrap();
    assert_eq!(shots.len(), 194);
    let files: Vec<String> = simulation_files().into_iter().map(|(id, _)| id).collect();
    let mut ids: Vec<String> = shots.iter().map(|s| str_of(&s["id"]).to_string()).collect();
    ids.sort();
    assert_eq!(ids, files, "index.json and the files list the same shots");

    // games: 10 default shots, 3 on the 3D engine; eightball, nineball and snooker 8 pot attempts
    for game in [
        "eightball",
        "nineball",
        "threecushion",
        "snooker",
        "sumtothree",
    ] {
        let of = |kind: &str| {
            ids.iter()
                .filter(|i| i.starts_with(&format!("{game}/{kind}_")))
                .count()
        };
        assert_eq!(of("default"), 10, "{game} default shots");
        assert_eq!(of("3d"), 3, "{game} 3D shots");
        let pots = if ["eightball", "nineball", "snooker"].contains(&game) {
            8
        } else {
            0
        };
        assert_eq!(of("pot"), pots, "{game} pot attempts");
    }

    // 3D shots run on 3D engines, the others on 2D engines, except the strategy shots of `__3d__`
    let mut n3d = 0;
    for shot in shots {
        let id = str_of(&shot["id"]);
        let is_3d = shot["is_3d"].as_bool().unwrap();
        n3d += is_3d as usize;
        let slot_3d = id.contains("__3d__");
        let default_3d = id.contains("/3d_")
            || ["pot_05", "pot_06", "pot_07"]
                .iter()
                .any(|p| id.ends_with(p));
        if id.starts_with("models/") {
            assert_eq!(is_3d, slot_3d, "{id}");
        } else {
            assert_eq!(is_3d, default_3d, "{id}");
        }
    }
    assert_eq!(n3d, 54, "shots on the 3D engine");

    // models: every non-default strategy of the registry has its shots (5 each) and its YAML
    let variants_dir = fixtures::path("serialization/config/resolver_variants");
    let mut variants: Vec<String> = std::fs::read_dir(&variants_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".yaml"))
        .map(|n| n.trim_end_matches(".yaml").to_string())
        .collect();
    variants.sort();
    assert_eq!(variants.len(), 21, "resolver variants");
    for variant in &variants {
        let n = ids
            .iter()
            .filter(|i| {
                i.strip_prefix("models/")
                    .and_then(|r| r.rsplit_once("__"))
                    .is_some_and(|(stem, k)| stem == variant && k.parse::<usize>().is_ok())
            })
            .count();
        assert_eq!(n, 5, "shots of the variant {variant}");
    }
    let model_shots = ids.iter().filter(|i| i.starts_with("models/")).count();
    assert_eq!(
        model_shots,
        variants.len() * 5,
        "no shot of a model without a variant file"
    );
}

/// Every model engine of the shots is built from the shot's own `meta.engine`: the engine of a
/// shot of variant `slot__model__dim` has that model in its slot (the resolver parts are C21's
/// tests; this checks that the shots use what their name says).
#[test]
fn model_shots_run_on_the_engine_their_name_says() {
    isolate();
    for (id, path) in simulation_files() {
        let Some(rest) = id.strip_prefix("models/") else {
            continue;
        };
        let raw = from_msgpack(&path).unwrap();
        let doc = svalue_to_json(&raw);
        let mut parts = rest.split("__");
        let slot = parts.next().unwrap().to_string();
        let model_part = parts.next().unwrap();
        let resolver = &doc["meta"]["engine"]["resolver"];
        // the file's resolver has one entry per slot; the slot's model is not the default one
        let entry = &resolver[slot.as_str()];
        assert!(
            entry.is_object(),
            "{id}: resolver slot {slot} in {resolver}"
        );
        let model = str_of(&entry["model"]);
        // names such as `stronge_compliant_2d_omega_1_3` extend the model name
        assert!(
            model_part.starts_with(model.trim_end_matches("_2d").trim_end_matches("_3d")),
            "{id}: model {model} in a shot named {model_part}"
        );
        engine_of_shot(&doc).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
}

#[test]
fn chaos_json_flags_the_unstable_shots() {
    let chaos = chaos();
    let index = load_json("simulation/index.json");
    let shots = chaos["shots"].as_object().unwrap();
    assert_eq!(shots.len(), 194);
    let mut chaotic = 0;
    for entry in index["shots"].as_array().unwrap() {
        let id = str_of(&entry["id"]);
        let flag = &shots[id];
        assert_eq!(flag["n_events"], entry["n_events"], "{id}");
        let divergence = &flag["first_divergence"];
        match flag["chaotic"].as_bool().unwrap() {
            true => {
                chaotic += 1;
                let d = divergence.as_u64().unwrap();
                assert!(d <= entry["n_events"].as_u64().unwrap(), "{id}: {d}");
            }
            false => assert!(divergence.is_null(), "{id}"),
        }
    }
    assert_eq!(chaotic as u64, chaos["meta"]["n_chaotic"].as_u64().unwrap());
}

/// A one-ulp change of the cue ball's position or of the cue azimuth leads the Rust port to the
/// same event sequences as the oracle found for pooltool (type and agents per event index).
#[test]
fn chaos_flags_are_reproduced_by_the_port() {
    isolate();
    let chaos = chaos();
    let up = |x: f64| {
        f64::from_bits(if x >= 0.0 {
            x.to_bits() + 1
        } else {
            x.to_bits() - 1
        })
    };
    let mut checked = 0;
    for (id, path) in simulation_files() {
        let flag = &chaos["shots"][id.as_str()];
        // all chaotic shots, and every tenth of the others, to keep the test short
        if !flag["chaotic"].as_bool().unwrap() && checked % 10 != 0 {
            checked += 1;
            continue;
        }
        checked += 1;
        let raw = from_msgpack(&path).unwrap();
        let doc = svalue_to_json(&raw);
        let engine = engine_of_shot(&doc).unwrap();
        let system = system_from_input(raw.get("input").unwrap());
        let options = SimulateOptions {
            engine: Some(&engine),
            max_events: MAX_EVENTS,
            ..SimulateOptions::default()
        };
        let signature = |shot: &System| -> Vec<(EventType, Vec<String>)> {
            shot.events
                .iter()
                .map(|e| (e.event_type, e.ids()))
                .collect()
        };
        let base = signature(&simulate_copy(&system, &options).unwrap());
        for (name, expected) in flag["perturbations"].as_object().unwrap() {
            let mut other = system.copy().unwrap();
            let cue_ball = other.cue.cue_ball_id.clone();
            match name.as_str() {
                "cue_ball_x" => {
                    let b = other.balls.get_mut(&cue_ball).unwrap();
                    b.state.rvw[0][0] = up(b.state.rvw[0][0]);
                }
                "cue_ball_y" => {
                    let b = other.balls.get_mut(&cue_ball).unwrap();
                    b.state.rvw[0][1] = up(b.state.rvw[0][1]);
                }
                "cue_phi" => other.cue.phi = up(other.cue.phi),
                other => panic!("perturbation {other}"),
            }
            let result = simulate_copy(&other, &options);
            let got = match result {
                Err(_) => Some(0),
                Ok(shot) => {
                    let sig = signature(&shot);
                    let k = base.iter().zip(&sig).position(|(a, b)| a != b);
                    k.or((base.len() != sig.len()).then(|| base.len().min(sig.len())))
                }
            };
            if REFERENCE_PLATFORM {
                assert_eq!(got.map(|k| k as u64), expected.as_u64(), "{id} {name}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The timing table
// ---------------------------------------------------------------------------

/// Rust against the recorded Python time per shot group. Printed, never asserted: the machine
/// decides. Run with `cargo test -p pooltool --test c28 timing_table -- --nocapture`.
#[test]
fn timing_table_rust_against_python() {
    isolate();
    let python_path = fixtures::path("..")
        .join("oracle")
        .join("timing")
        .join("c28_python.json");
    let python: Value = serde_json::from_str(
        &std::fs::read_to_string(&python_path)
            .unwrap_or_else(|e| panic!("{}: {e}", python_path.display())),
    )
    .unwrap();
    let python_seconds: IndexMap<String, f64> = python["shots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (str_of(&s["id"]).to_string(), f64_of(&s["seconds"])))
        .collect();

    const REPEATS: usize = 5;
    // (group, python s, rust s, shots, events)
    let mut groups: IndexMap<String, (f64, f64, usize, usize)> = IndexMap::new();
    for (id, path) in simulation_files() {
        let raw = from_msgpack(&path).unwrap();
        let doc = svalue_to_json(&raw);
        let engine = engine_of_shot(&doc).unwrap();
        let system = system_from_input(raw.get("input").unwrap());
        let options = SimulateOptions {
            engine: Some(&engine),
            max_events: MAX_EVENTS,
            ..SimulateOptions::default()
        };
        simulate_copy(&system, &options).unwrap(); // warm-up, as the Python run
        let mut best = f64::INFINITY;
        for _ in 0..REPEATS {
            // Python's `simulate(system, engine=engine, max_events=...)` copies the system
            let t = Instant::now();
            let shot = simulate_copy(&system, &options).unwrap();
            best = best.min(t.elapsed().as_secs_f64());
            drop(shot);
        }
        let group = match id.split_once('/') {
            Some(("models", _)) => "models/*".to_string(),
            Some((game, rest)) if rest.starts_with("default") => format!("{game} default"),
            Some((game, rest)) if rest.starts_with("3d") => format!("{game} 3d"),
            Some((game, _)) => format!("{game} pot"),
            None => id.clone(),
        };
        let python_time = python_seconds[&id];
        let n_events = doc["events"].as_array().unwrap().len();
        let entry = groups.entry(group).or_insert((0.0, 0.0, 0, 0));
        entry.0 += python_time;
        entry.1 += best;
        entry.2 += 1;
        entry.3 += n_events;
    }
    let (mut tp, mut tr, mut ts, mut te) = (0.0, 0.0, 0, 0);
    println!("| group | shots | events | Python (s) | Rust (s) | factor |");
    println!("|---|---|---|---|---|---|");
    for (group, (p, r, n, e)) in &groups {
        println!("| {group} | {n} | {e} | {p:.4} | {r:.4} | {:.1} |", p / r);
        tp += p;
        tr += r;
        ts += n;
        te += e;
    }
    println!(
        "| total | {ts} | {te} | {tp:.4} | {tr:.4} | {:.1} |",
        tp / tr
    );
    assert_eq!(ts, 194);
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_simulate.py
// ---------------------------------------------------------------------------

fn example() -> System {
    isolate();
    System::example().expect("System.example()")
}

fn detector() -> EventDetector {
    EventDetector::default_detector()
}

/// `pytest.approx(expected, abs=tolerance)`.
#[track_caller]
fn assert_approx_abs(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != approx({expected}, abs={tolerance})"
    );
}

fn upstream_test_data(name: &str) -> PathBuf {
    fixtures::path("upstream_tests/evolution/event_based/test_data").join(name)
}

#[test]
fn test_simulate_inplace() {
    isolate();
    // First, we don't modify in place
    let mut system = example();
    let simulated_system = simulate(
        &mut system,
        &SimulateOptions {
            inplace: false,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    // The passed system is not simulated
    assert!(!system.simulated());
    // The returned system is
    assert!(simulated_system.simulated());

    // Now, we modify in place
    let mut system = example();
    let simulated_system = simulate(
        &mut system,
        &SimulateOptions {
            inplace: true,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    // The passed system is simulated
    assert!(system.simulated());
    // The returned system is simulated (Python returns the object itself; Rust a clone, which
    // holds the same events)
    assert!(simulated_system.simulated());
    assert_eq!(simulated_system.events.len(), system.events.len());
    assert_eq!(simulated_system.t, system.t);
}

#[test]
fn test_simulate_continuize() {
    isolate();
    let mut system = example();
    simulate_in_place(
        &mut system,
        &SimulateOptions {
            continuous: false,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    // System is not continuized
    assert!(!system.continuized());

    for ball in system.balls.values() {
        // history_cts is empty
        assert_eq!(ball.history_cts.len(), 0);
        // history is not
        assert!(!ball.history.is_empty());
    }

    let mut system = example();
    simulate_in_place(
        &mut system,
        &SimulateOptions {
            continuous: true,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    // System is continuized
    assert!(system.continuized());

    for ball in system.balls.values() {
        // history_cts is populated
        assert!(!ball.history_cts.is_empty());
        // history is too
        assert!(!ball.history.is_empty());
    }
}

/// The three "cases that once broke the game" are msgpack systems of upstream's tests.
fn load_case(name: &str) -> System {
    isolate();
    System::load(upstream_test_data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A case that once broke the game. In this shot, the next event should be a ball_ball event of
/// the balls `1` and `cue` at 0.048943195.
#[test]
fn test_case1() {
    let mut shot = load_case("case1.msgpack");
    for ball in shot.balls.values_mut() {
        ball.state = ball.history.get(0).unwrap();
    }
    shot.reset_history();

    let next_event = detector().get_next_event(&shot, None, None).unwrap();

    let expected = ball_ball_collision(
        &shot.balls["1"],
        &shot.balls["cue"],
        0.048943195217641386,
        false,
    );
    assert_eq!(next_event.agents, expected.agents);
    assert_approx_abs(next_event.time, expected.time, 1e-9);
}

/// A case that once broke the game. The next event should be ball_pocket of the ball `8` and the
/// pocket `lc` at 0.089330336.
#[test]
fn test_case2() {
    let shot = load_case("case2.msgpack");

    let next_event = detector().get_next_event(&shot, None, None).unwrap();

    let expected = ball_pocket_collision(
        &shot.balls["8"],
        &shot.table.pockets["lc"],
        0.08933033587481054,
        false,
    );

    assert_eq!(next_event.agents, expected.agents);
    assert_approx_abs(next_event.time, expected.time, 1e-9);
}

fn ball_ball_time_2d(ball1: &Ball, ball2: &Ball) -> f64 {
    let mu = |ball: &Ball| {
        if ball.state.s == constants::SLIDING {
            ball.params.u_s
        } else {
            ball.params.u_r
        }
    };
    ball_ball_collision_time_2d(
        &ball1.state.rvw,
        &ball2.state.rvw,
        ball1.state.s,
        ball2.state.s,
        mu(ball1),
        mu(ball2),
        ball1.params.m,
        ball2.params.m,
        ball1.params.g,
        ball2.params.g,
        ball1.params.R,
    )
    .unwrap()
}

/// A case that once broke the game: balls 2 and 5 collide at 0.000005810, and a later candidate
/// (6 and 8 at 0.000006211) must not be chosen, because balls 2 and 5 would end up intersecting.
#[test]
fn test_case3() {
    let shot = load_case("case3.msgpack");

    let ball1 = &shot.balls["2"];
    let ball2 = &shot.balls["5"];

    let event = detector().get_next_event(&shot, None, None).unwrap();

    let expected = 5.810383731499328e-06;
    let calculated = ball_ball_time_2d(ball1, ball2);

    assert_approx_abs(event.time, expected, 1e-9);
    assert_approx_abs(calculated, expected, 1e-9);
}

/// An UNSOLVED case that leads to a near-infinite event loop. Upstream only loads it (a
/// simulation would go on for a very long time); so does this port.
#[test]
fn test_case4() {
    let shot = load_case("case4.msgpack");
    assert!(shot.balls.len() > 1);
}

/// `np.isclose(physics.rel_velocity(rvw, R), 0).all()`.
#[track_caller]
fn assert_rolling(rvw: &[[f64; 3]; 3], R: f64) {
    for x in rel_velocity(rvw, R) {
        assert!(x.abs() <= 1e-8, "not rolling: {x}");
    }
}

/// `np.linspace(start, stop, num)`.
fn linspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    let div = (num - 1) as f64;
    let step = (stop - start) / div;
    let mut out: Vec<f64> = (0..num).map(|i| i as f64 * step + start).collect();
    if let Some(last) = out.last_mut() {
        *last = stop;
    }
    out
}

fn two_ball_system(table: Table, ball: Ball, cue_ball: Ball) -> System {
    let mut balls = IndexMap::new();
    balls.insert("1".to_string(), ball);
    balls.insert("cue".to_string(), cue_ball);
    System::new(Cue::default(), table, balls).unwrap()
}

fn ball_at(id: &str, x: f64, y: f64) -> Ball {
    Ball::create(id, Some([x, y]), None, BallParams::default())
}

/// A very narrow hit: with phi just short of 90 degrees there is no collision, just long of it
/// there is. The quartic solvers must be able to distinguish between the two scenarios.
#[test]
fn test_grazing_ball_ball_collision() {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let ball = ball_at("1", table.w().unwrap() / 2.0, table.l().unwrap() / 2.0);
    let R = ball.params.R;
    let cue_ball = ball_at(
        "cue",
        table.w().unwrap() / 2.0 + 2.0 * R,
        table.l().unwrap() / 2.0 - 1.0,
    );
    let template = two_ball_system(table, ball, cue_ball);

    for phi in linspace(89.999, 90.001, 20) {
        let mut system = template.copy().unwrap();
        // `_move_cue`
        let v = [
            0.5 * (phi * std::f64::consts::PI / 180.0).cos(),
            0.5 * (phi * std::f64::consts::PI / 180.0).sin(),
            0.0,
        ];
        let c = cross(&[0.0, 0.0, 1.0], &v);
        let w = [c[0] / R, c[1] / R, c[2] / R];
        {
            let cue_ball = system.balls.get_mut("cue").unwrap();
            cue_ball.state.rvw[1] = v;
            cue_ball.state.rvw[2] = w;
            cue_ball.state.s = constants::ROLLING;
            // The cue is truly rolling
            assert_rolling(&cue_ball.state.rvw, cue_ball.params.R);
        }

        let root = ball_ball_time_2d(&system.balls["cue"], &system.balls["1"]);

        if phi < 90.0 {
            assert_eq!(root, f64::INFINITY, "phi = {phi}");
        }
        if phi > 90.0 {
            assert_ne!(root, f64::INFINITY, "phi = {phi}");
        }
    }
}

/// A hit with two touching or almost touching balls: a cue ball is hit into the 1 ball at point
/// blank with various states and the existence of the collision is asserted.
#[test]
fn test_almost_touching_ball_ball_collision() {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let ball = ball_at("1", w / 2.0, l / 2.0);
    let R = ball.params.R;
    let cue_ball = ball_at("cue", w / 2.0 + 2.0 * R, l / 2.0);
    let template = two_ball_system(table, ball, cue_ball);

    // The correct time until collision: rx(t) = r0x - V0 * t + 1/2 * mu_r * g * t**2, solved
    // for tf, where rx(tf) = 2 * R and r0x = 2 * R + eps.
    let true_time_to_collision = |eps: f64, V0: f64, mu_r: f64, g: f64| {
        let mut collision_time = f64::INFINITY;
        for t in quadratic::solve(0.5 * mu_r * g, -V0, eps) {
            if t.re >= 0.0 && t.re < collision_time {
                collision_time = t.re;
            }
        }
        collision_time
    };

    let V0 = 2.0;
    // `np.logspace(-12, -1, 20)`
    for exponent in linspace(-12.0, -1.0, 20) {
        let eps = 10f64.powf(exponent);
        let mut system = template.copy().unwrap();
        {
            // `_apply_parameters`
            let rx = w / 2.0 + 2.0 * R + eps;
            let v = [-V0, 0.0, 0.0];
            let c = cross(&[0.0, 0.0, 1.0], &v);
            let cue_ball = system.balls.get_mut("cue").unwrap();
            cue_ball.state.rvw[0][0] = rx;
            cue_ball.state.rvw[1] = v;
            cue_ball.state.rvw[2] = [c[0] / R, c[1] / R, c[2] / R];
            cue_ball.state.s = constants::ROLLING;
            // The cue is truly rolling
            assert_rolling(&cue_ball.state.rvw, R);
        }

        let cue_ball = &system.balls["cue"];
        let truth = true_time_to_collision(eps, V0, cue_ball.params.u_r, cue_ball.params.g);
        let calculated = ball_ball_time_2d(cue_ball, &system.balls["1"]);

        let diff = (calculated - truth).abs();
        assert!(diff < 10e-12, "eps {eps}: {calculated} vs {truth}"); // Less than 10 femptosecond difference
    }
}

/// Two already intersecting balls collide: they are detected as a collision at time == shot.t
/// (the improved `make_kiss` separates them).
fn ball_ball_collision_for_intersecting_balls(is_3d: bool) {
    isolate();
    let table = Table::from_table_specs(&TableSpecs::Billiard(BilliardTableSpecs {
        l: 10.0,
        w: 10.0,
        ..BilliardTableSpecs::default()
    }))
    .unwrap();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let ball = ball_at("1", w / 2.0, l / 2.0);
    let R = ball.params.R;
    let cue_ball = ball_at("cue", w / 2.0 + R, l / 2.0);
    let mut system = two_ball_system(table, ball, cue_ball);

    let v = [-0.5, 0.0, 0.0];
    let c = cross(&[0.0, 0.0, 1.0], &v);
    {
        let cue_ball = system.balls.get_mut("cue").unwrap();
        cue_ball.state.rvw[1] = v;
        cue_ball.state.rvw[2] = [c[0] / R, c[1] / R, c[2] / R];
        cue_ball.state.s = constants::ROLLING;
        // The cue is truly rolling
        assert_rolling(&cue_ball.state.rvw, cue_ball.params.R);
    }

    assert_eq!(
        detector()
            .get_next_event(&system, None, None)
            .unwrap()
            .event_type,
        EventType::BALL_BALL
    );
    let mut cache = CollisionCache::create();
    let collision_event = get_next_ball_ball_event(&system, &mut cache, is_3d).unwrap();
    assert_ne!(collision_event.time, f64::INFINITY);
    assert_eq!(collision_event.time, 0.0);
}

#[test]
fn test_ball_ball_collision_for_intersecting_balls_3d() {
    ball_ball_collision_for_intersecting_balls(true);
}

#[test]
fn test_ball_ball_collision_for_intersecting_balls_2d() {
    ball_ball_collision_for_intersecting_balls(false);
}

/// Ball positions in history are not modified by resolver operations (`evolve_ball_motion`
/// returns copies): ball `1` starts stationary, the cue ball hits it at t = 0.33 (third event),
/// and its position at t = 0 must remain unchanged after the collision.
#[test]
fn test_ball_history_immutability() {
    let system = example();

    let ball_1_initial_position = system.balls["1"].state.rvw[0];

    let simulated = simulate_copy(&system, &SimulateOptions::default()).unwrap();

    assert!(!simulated.balls["1"].history.is_empty());

    let ball_1_history_t0_position = simulated.balls["1"].history.get(0).unwrap().rvw[0];

    assert_eq!(
        ball_1_history_t0_position, ball_1_initial_position,
        "Ball '1' position at t=0 was modified by make_kiss during collision"
    );
}

#[test]
fn test_system_has_energy() {
    let mut system = example();
    assert!(!_system_has_energy(&system));

    // We change the cue stick parameters, but energy is only calculated for balls.
    system
        .strike(CueState {
            V0: Some(4.0),
            ..CueState::default()
        })
        .unwrap();
    assert!(!_system_has_energy(&system));

    // After simulation, the balls have no energy because they come to a rest
    simulate_in_place(&mut system, &SimulateOptions::default()).unwrap();
    assert!(!_system_has_energy(&system));

    // If we change to an intermediate state, there is energy in the system
    let event_step = 3;
    for ball in system.balls.values_mut() {
        ball.state = ball.history.get(event_step).unwrap();
    }
    assert!(_system_has_energy(&system));

    // An airborne ball at apex (vz=0, KE=0) still has potential energy.
    let mut system = example();
    let ball = system.balls.values_mut().next().unwrap();
    ball.state.rvw[0][2] = 0.3;
    ball.state.rvw[1] = [0.0; 3];
    ball.state.rvw[2] = [0.0; 3];
    ball.state.s = constants::AIRBORNE;
    assert!(_system_has_energy(&system));
}

/// Stick-ball events are properly detected as the first event: at t=0, no ball energy and a cue
/// with V0 > 0, `EventDetector.get_next_event` returns the stick-ball collision at t = 0, which
/// goes through the normal event resolution pipeline.
#[test]
fn test_stick_ball_event_detection() {
    let system = example();

    assert_eq!(system.t, 0.0);
    assert!(!_system_has_energy(&system));
    assert!(system.cue.V0 > 0.0);

    let event = detector().get_next_event(&system, None, None).unwrap();

    assert_eq!(event.event_type, EventType::STICK_BALL);
    assert_eq!(event.time, 0.0);
    assert_eq!(
        event.ids(),
        vec!["cue_stick".to_string(), "cue".to_string()]
    );

    let simulated = simulate_copy(&system, &SimulateOptions::default()).unwrap();

    assert!(simulated.events.len() >= 2);
    assert_eq!(simulated.events[0].event_type, EventType::NONE);
    assert_eq!(simulated.events[0].time, 0.0);
    assert_eq!(simulated.events[1].event_type, EventType::STICK_BALL);
    assert_eq!(simulated.events[1].time, 0.0);
    assert!(simulated.events[2].time > 0.0);
}

/// The Newton's cradle system: balls 1, 2 and 3 in a line, the cue ball on the same line of
/// centers some distance away.
fn newtons_cradle() -> System {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let ball_radius = BallParams::default().R;
    let ballset = || Some(BallSet::new("pooltool_pocket").unwrap());

    let mut balls: Vec<Ball> = (0..3)
        .map(|i| {
            Ball::create(
                &(i + 1).to_string(),
                Some([0.5 * w, 0.4 * l + 2.0 * i as f64 * ball_radius]),
                ballset(),
                BallParams::default(),
            )
        })
        .collect();
    balls.push(Ball::create(
        "cue",
        Some([0.5 * w, 0.1 * l]),
        ballset(),
        BallParams::default(),
    ));

    System::from_ball_list(Cue::default(), table, balls).unwrap()
}

/// The collisions of the first millisecond after the first ball-ball collision; the last ball is
/// hit exactly once and the chain is cue-1, 1-2, 2-3.
fn check_newtons_cradle_chain(system: &System) {
    // Define a 1-millisecond window that starts from the first collision.
    let first_collision = &filter_type(&system.events, EventType::BALL_BALL)[0];
    let start_time = first_collision.time - 1e-9;
    let end_time = first_collision.time + 1e-3;

    let collision_chain = filter_events(
        &system.events,
        vec![
            by_time(start_time, true),
            by_time(end_time, false),
            by_type(EventType::BALL_BALL),
        ],
    )
    .unwrap();

    // The last ball should be involved in exactly one collision, since a near-elastic
    // collision should effectively halt the second-last ball while sending the last ball
    // flying away, precluding followup collisions.
    assert_eq!(filter_ball(&collision_chain, "3", false).len(), 1);

    // We don't assert how the second wave collision waves play out, but we know the
    // collision sequence up until the last ball is hit: a chain of events where momentum
    // is transfered sequentially through the line of balls.
    let expected_collision_order = [["cue", "1"], ["1", "2"], ["2", "3"]];

    assert!(collision_chain.len() >= expected_collision_order.len());

    for (idx, expected) in expected_collision_order.iter().enumerate() {
        let expected: IndexSet<String> = expected.iter().map(|s| s.to_string()).collect();
        let actual: IndexSet<String> = collision_chain[idx].ids().into_iter().collect();
        assert_eq!(expected, actual, "collision {idx}");
    }
}

/// Newton's cradle when the incoming ball has backspin: after the first collision the ball's
/// spin pulls it away from the line of centers, avoiding a chain of followup collisions.
#[test]
fn test_newtons_cradle_backspin() {
    let mut system = newtons_cradle();

    let phi = aim::at_ball(&system, "1", 0.0).unwrap();
    system
        .strike(CueState {
            V0: Some(2.0),
            b: Some(-0.5),
            phi: Some(phi),
            ..CueState::default()
        })
        .unwrap();
    let system = simulate(
        &mut system,
        &SimulateOptions {
            max_events: 10,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    check_newtons_cradle_chain(&system);
}

/// Newton's cradle when the incoming ball has rolling spin: harder, because the spin triggers
/// many followup collisions that ultimately push the whole line of balls forwards.
#[test]
fn test_newtons_cradle_rolling_spin() {
    let mut system = newtons_cradle();

    let phi = aim::at_ball(&system, "1", 0.0).unwrap();
    system
        .strike(CueState {
            V0: Some(2.0),
            phi: Some(phi),
            ..CueState::default()
        })
        .unwrap();
    simulate_in_place(
        &mut system,
        &SimulateOptions {
            inplace: true,
            max_events: 10,
            ..SimulateOptions::default()
        },
    )
    .unwrap();

    check_newtons_cradle_chain(&system);
}

/// `engine_with_canned_events([null_event(time=event_time)])` makes the detector return an event
/// in the past. The engine's detector is a struct here, so the same situation is built with the
/// real detector: a lone sliding ball whose transition lies `lag` seconds before the clock.
fn simulate_rejects_event_scheduled_in_the_past(lag: f64) {
    let mut shot = example();
    shot.cue.set_state(CueState {
        V0: Some(0.0),
        ..CueState::default()
    });
    {
        let ball = shot.balls.get_mut("cue").unwrap();
        ball.state = BallState::new(
            [[0.5, 0.5, ball.params.R], [0.1, 0.0, 0.0], [0.0, 0.0, 0.0]],
            constants::SLIDING,
            0.0,
        );
    }
    // the next event is the sliding -> rolling transition of the cue ball; the clock is `lag`
    // after it
    let transition_time = TransitionCache::create(&shot)
        .unwrap()
        .get_next()
        .unwrap()
        .time;
    assert!(transition_time > 0.0 && transition_time < 1.0);
    shot.t = transition_time + lag;

    isolate();
    let engine = SimulationEngine::new(false, None).unwrap();
    let mut sim = _SimulationState::new(
        &mut shot,
        &engine,
        None,
        SimulateOptions::default().include,
        0,
    )
    .unwrap();
    let err = sim.step().unwrap_err();
    assert!(matches!(err, Error::Simulate(_)), "{err:?}");
    assert_eq!(err.python_name(), "SimulateError");
    assert!(
        err.to_string()
            .contains("before the current simulation time"),
        "{err}"
    );
}

#[test]
fn test_simulate_rejects_event_scheduled_in_the_past_minus_1() {
    simulate_rejects_event_scheduled_in_the_past(1.0);
}

#[test]
fn test_simulate_rejects_event_scheduled_in_the_past_minus_1e_13() {
    simulate_rejects_event_scheduled_in_the_past(1e-13);
}

// ---------------------------------------------------------------------------
// tests/evolution/event_based/test_collision_cache_invalidation.py
// ---------------------------------------------------------------------------

type Ordered = Vec<(EventType, Vec<(Vec<String>, f64)>)>;

/// `_ordered(cache)`: the categories and their entries, in insertion order.
fn ordered(cache: &CollisionCache) -> Ordered {
    cache
        .times
        .iter()
        .map(|(kind, entries)| {
            (
                *kind,
                entries.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            )
        })
        .collect()
}

fn key(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

/// `_original_invalidate`: the per-entry lookup used before the optimization. As upstream, it
/// raises (`IndexError`) for a key that is too short before deleting from its category.
fn original_invalidate(cache: &mut CollisionCache, event: &Event) -> pooltool::error::Result<()> {
    let invalid_ball_ids = cache._get_invalid_ball_ids(event)?;
    for (event_type, event_times) in cache.times.iter_mut() {
        let mut keys_to_delete = Vec::new();
        for key in event_times.keys() {
            let ball_indices = event_type_to_ball_indices(*event_type).unwrap_or(&[]);
            let mut any = false;
            for &idx in ball_indices {
                let id = key
                    .get(idx)
                    .ok_or_else(|| Error::Index("tuple index out of range".to_string()))?;
                if invalid_ball_ids.contains(id) {
                    any = true;
                    break;
                }
            }
            if any {
                keys_to_delete.push(key.clone());
            }
        }
        for key in keys_to_delete {
            event_times.shift_remove(&key);
        }
    }
    Ok(())
}

/// Mutation of a category after the cache is built (Python: through an alias; here: through
/// `times`), copies and serialization of a cache, `invalidate` twice, the original unchanged.
#[test]
fn test_public_cache_mutation_copy_and_serialization() {
    isolate();
    let dir = fresh_dir("cache");
    let mut cache = CollisionCache::create();
    let mut entries: IndexMap<Vec<String>, f64> = IndexMap::new();
    entries.insert(key(&["a", "b"]), 1.0);
    entries.insert(key(&["b", "a"]), 2.0);
    entries.insert(key(&["b", "b"]), 3.0);
    cache.times.insert(EventType::BALL_LINEAR_CUSHION, entries);
    cache.times.insert(EventType::BALL_BALL, {
        let mut m = IndexMap::new();
        m.insert(key(&["a", "b"]), 4.0);
        m
    });
    cache.times.insert(EventType::NONE, {
        let mut m = IndexMap::new();
        m.insert(key(&["a"]), 5.0);
        m
    });
    // A caller can modify a category after the cache has been created.
    cache
        .times
        .get_mut(&EventType::BALL_LINEAR_CUSHION)
        .unwrap()
        .insert(key(&["a", "a"]), 6.0);
    let original = ordered(&cache);
    let copied = cache.copy();
    let path = dir.join("cache.json");
    conversion().unstructure_to(&cache, &path, None).unwrap();
    let reopened: CollisionCache = conversion().structure_from(&path, None).unwrap();

    let a = Ball::new("a");
    let event = rolling_stationary_transition(&a, 0.5, false);
    let expected: Ordered = vec![
        (
            EventType::BALL_LINEAR_CUSHION,
            vec![(key(&["b", "a"]), 2.0), (key(&["b", "b"]), 3.0)],
        ),
        (EventType::BALL_BALL, vec![]),
        (EventType::NONE, vec![(key(&["a"]), 5.0)]),
    ];
    for mut restored in [copied, reopened] {
        assert_eq!(ordered(&restored), original);
        restored.invalidate(&event).unwrap();
        restored.invalidate(&event).unwrap();
        assert_eq!(ordered(&restored), expected);
    }
    assert_eq!(ordered(&cache), original);

    cache.invalidate(&event).unwrap();
    assert_eq!(ordered(&cache), expected);
    let mut empty = CollisionCache::create();
    empty.invalidate(&event).unwrap();
    assert_eq!(empty.size(), 0);
}

/// A small deterministic generator (the test needs "random" caches, not Python's stream; the
/// "original" it is compared with is computed here, not read from a file).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 31) as f64
    }
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

/// Random caches over every event type (also the types without a ball-index mapping), five ids
/// and keys of four ids: the cache invalidates exactly as the original per-entry lookup, in the
/// full order of the categories and entries. Python's test also patches the mapping of two types
/// (an empty set and a three-slot set); the mapping here is the real one.
#[test]
fn test_seeded_cache_matches_original_in_full_order() {
    isolate();
    let mut rng = Lcg(473);
    let a = Ball::new("a");
    let b = Ball::new("b");
    let table = Table::default(TableType::POCKET).unwrap();
    let cue = Cue {
        id: "b".to_string(),
        cue_ball_id: "a".to_string(),
        ..Cue::default()
    };
    let first_pocket = table.pockets.values().next().unwrap();
    let mut events = vec![
        rolling_stationary_transition(&a, 0.5, false),
        ball_ball_collision(&a, &b, 0.5, false),
        stick_ball_collision(&cue, &a, 0.5, false),
        ball_pocket_collision(&a, first_pocket, 0.5, false),
    ];
    let mut kinds: Vec<EventType> = EventType::ALL.to_vec();
    let identifiers = ["a", "b", "c", "d", "e"];
    for _ in 0..48 {
        rng.shuffle(&mut kinds);
        let mut cache = CollisionCache::create();
        for kind in &kinds {
            let mut entries: IndexMap<Vec<String>, f64> = IndexMap::new();
            for _ in 0..rng.below(30) {
                let k: Vec<String> = (0..4)
                    .map(|_| identifiers[rng.below(identifiers.len())].to_string())
                    .collect();
                entries.insert(k, rng.unit());
            }
            cache.times.insert(*kind, entries);
        }
        let mut expected = cache.copy();
        rng.shuffle(&mut events);
        for event in &events {
            original_invalidate(&mut expected, event).unwrap();
            cache.invalidate(event).unwrap();
            assert_eq!(ordered(&cache), ordered(&expected));
        }
    }
}

/// A key that is too short still raises (`IndexError`) before anything is deleted from its
/// category, and an event without a ball mapping raises `KeyError`.
fn malformed_key_still_raises(kind: EventType) {
    let a = Ball::new("a");
    let event = rolling_stationary_transition(&a, 0.5, false);
    let mut cache = CollisionCache::create();
    cache.times.insert(kind, {
        let mut m = IndexMap::new();
        m.insert(key(&["a", "b"]), 1.0);
        m.insert(key(&[]), 2.0);
        m
    });
    let mut expected = cache.copy();
    let err = original_invalidate(&mut expected, &event).unwrap_err();
    assert_eq!(err.python_name(), "IndexError");
    let err = cache.invalidate(&event).unwrap_err();
    assert_eq!(err.python_name(), "IndexError");
    assert_eq!(ordered(&cache), ordered(&expected));
    let err = cache.invalidate(&null_event(0.5, false)).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");
}

#[test]
fn test_malformed_key_still_raises_before_deleting_from_its_category_ball_linear_cushion() {
    malformed_key_still_raises(EventType::BALL_LINEAR_CUSHION);
}

#[test]
fn test_malformed_key_still_raises_before_deleting_from_its_category_ball_ball() {
    malformed_key_still_raises(EventType::BALL_BALL);
}

/// `_cushion_tie`: identical distances and speeds toward opposite long cushions; the balls
/// occupy separate lanes, so each collision is independent of the other.
fn cushion_tie() -> System {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let w = table.w().unwrap();
    let mut balls = vec![ball_at("cue", 0.25, 0.5), ball_at("target", w - 0.25, 1.25)];
    for (ball, speed) in balls.iter_mut().zip([-1.0, 1.0]) {
        ball.state.s = constants::ROLLING;
        ball.state.rvw[1][0] = speed;
        ball.state.rvw[2][1] = speed / ball.params.R;
    }
    let mut cue = Cue::default();
    cue.set_state(CueState {
        V0: Some(0.0),
        ..CueState::default()
    });
    System::from_ball_list(cue, table, balls).unwrap()
}

/// `_cluster`: a cue ball and a triangle of six balls.
fn cluster() -> System {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    let cue_ball = ball_at("cue", w / 2.0, l / 4.0);
    let spacing = 2.004 * cue_ball.params.R;
    let mut balls = vec![cue_ball];
    for row in 0..3 {
        for column in 0..=row {
            let x = w / 2.0 + (column as f64 - row as f64 / 2.0) * spacing;
            let y = l * 0.64 + row as f64 * spacing * 3f64.sqrt() / 2.0;
            balls.push(ball_at(&format!("{row}-{column}"), x, y));
        }
    }
    let mut cue = Cue::default();
    cue.set_state(CueState {
        V0: Some(3.2),
        phi: Some(90.05),
        ..CueState::default()
    });
    System::from_ball_list(cue, table, balls).unwrap()
}

/// The reference run of the upstream test: `simulate(shot, continuous=True, dt=0.01)` with the
/// original `invalidate` instead of the shipped one (the loop of `simulate`, written with
/// `_SimulationState`).
fn simulate_with_original_invalidate(shot: &System) -> System {
    let engine = SimulationEngine::new(false, None).unwrap();
    let mut shot = shot.copy().unwrap();
    {
        let mut sim = _SimulationState::new(
            &mut shot,
            &engine,
            None,
            SimulateOptions::default().include,
            0,
        )
        .unwrap();
        sim.init().unwrap();
        while !sim.done {
            let event = sim.step().unwrap();
            if !sim.done && sim.include.contains(&event.event_type) {
                sim.transition_cache.update(&event).unwrap();
                original_invalidate(&mut sim.collision_cache, &event).unwrap();
            }
        }
    }
    continuize_in_place(&mut shot, 0.01).unwrap();
    shot
}

fn complete_shot_matches_original_exactly(name: &str, shot: System) {
    isolate();
    let changed = simulate_copy(
        &shot,
        &SimulateOptions {
            continuous: true,
            dt: Some(0.01),
            ..SimulateOptions::default()
        },
    )
    .unwrap();
    let reference = simulate_with_original_invalidate(&shot);

    // Includes ordered events, agent snapshots, pockets, and every sparse and continuous ball
    // state. The bookkeeping change requires exact equality.
    let dir = fresh_dir(name);
    let (changed_path, reference_path) = (dir.join("changed.msgpack"), dir.join("base.msgpack"));
    changed.save(&changed_path, false).unwrap();
    reference.save(&reference_path, false).unwrap();
    assert_eq!(
        std::fs::read(&changed_path).unwrap(),
        std::fs::read(&reference_path).unwrap()
    );
    assert!(changed.continuized());

    match name {
        "tie" => {
            let rail = filter_type(&changed.events, EventType::BALL_LINEAR_CUSHION);
            assert_ne!(rail[0].ids()[0], rail[1].ids()[0]);
            assert_eq!(rail[0].time, rail[1].time);
        }
        "cluster" => {
            let n = changed
                .events
                .iter()
                .filter(|e| e.event_type == EventType::BALL_BALL)
                .count();
            assert!(n >= 6, "{n} ball-ball events");
        }
        _ => assert!(
            changed
                .events
                .iter()
                .any(|e| e.event_type == EventType::BALL_POCKET)
        ),
    }
}

#[test]
fn test_complete_shot_matches_original_exactly_pot() {
    complete_shot_matches_original_exactly("pot", example());
}

#[test]
fn test_complete_shot_matches_original_exactly_tie() {
    complete_shot_matches_original_exactly("tie", cushion_tie());
}

#[test]
fn test_complete_shot_matches_original_exactly_cluster() {
    complete_shot_matches_original_exactly("cluster", cluster());
}
