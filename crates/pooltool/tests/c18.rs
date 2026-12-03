//! Tests of work package C18: `System`, `MultiSystem` and the simulation caches
//! (`system/datatypes`, `evolution/event_based/{_utils, cache, config}`).
//!
//! * Fixtures of the oracle: every System and MultiSystem file under
//!   `serialization/systems/` (JSON and msgpack, read and written back byte for
//!   byte), `System.example()` under `np.random.seed(7)` against
//!   `example_unsimulated.*`, `drop_continuized_history` against
//!   `example_continuized_dropped.*`, the caches inside
//!   `serialization/introspection/snapshot_sequence_example.json`,
//!   `unit/objects/system_methods.json`, `unit/detect/next_transition.json`,
//!   `unit/detect/transition_cache.json` and
//!   `unit/detect/collision_cache_invalidate.json`.
//! * `tests/system/test_datatypes.py` and `tests/serialize/test_serialize.py` of
//!   upstream, ported case by case (same names, snake_case). Where Python has
//!   no counterpart in the port's types the test says so: sets, `float32` and
//!   `int32` arrays do not exist in the file model (`serialize::Value` knows
//!   lists and `float64` arrays), so `SimpleObj.c` is a list and the other two
//!   arrays are left out. `test_histories_survive_a_save_and_load_round_trip`
//!   runs on the oracle's simulated and continuized system files, because
//!   `simulate` and `continuize` belong to C22.
//! * Unit tests for every quirk of the package.
//!
//! The numpy random stream is process-global (as in Python), so every test that
//! can draw from it holds `rng_guard()`.

#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use pooltool::compat::{IndexMap, json};
use pooltool::constants::{AIRBORNE, OFF_TABLE, POCKETED, ROLLING, SLIDING, SPINNING, STATIONARY};
use pooltool::error::{Error, Result};
use pooltool::events::datatypes::{Agent, AgentType, Event, EventType, Object};
use pooltool::events::factory::null_event;
use pooltool::evolution::event_based::_utils::_system_has_energy;
use pooltool::evolution::event_based::cache::{
    _next_transition, _null, CollisionCache, TransitionCache,
};
use pooltool::evolution::event_based::config::INCLUDED_EVENTS;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::ball::sets::BallSet;
use pooltool::objects::cue::datatypes::{Cue, CueState};
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::ptmath::compat::random;
use pooltool::serialize::{
    Fields, NdArray, SerializeFormat, Structure, Value, conversion, from_json, from_msgpack,
    to_json, to_msgpack,
};
use pooltool::system::datatypes::{_convert_balls, MultiSystem, System};
use pooltool::testkit::fixtures::{self, Case, load_json, load_table};
use pooltool::testkit::tol::{REFERENCE_PLATFORM, Tol, check_value_trees};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

static RNG: Mutex<()> = Mutex::new(());

/// Held by every test that draws from (or seeds) the numpy legacy stream.
fn rng_guard() -> MutexGuard<'static, ()> {
    RNG.lock().unwrap_or_else(|e| e.into_inner())
}

fn tmp_path(ext: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("pooltool_c18_{}_{n}.{ext}", std::process::id()))
}

/// The fixture JSON as a [`Value`] tree: the strings `"NaN"`, `"Infinity"` and
/// `"-Infinity"` (README: non-finite floats) are floats.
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

/// The bytes `conversion.unstructure_to(obj, path)` writes for a format.
fn file_bytes<T: Structure>(obj: &T, ext: &str) -> Vec<u8> {
    let path = tmp_path(ext);
    conversion()
        .unstructure_to(obj, &path, None)
        .expect("write");
    let bytes = std::fs::read(&path).expect("read back");
    let _ = std::fs::remove_file(&path);
    bytes
}

/// Where two files first differ, for a failure message.
fn first_diff(actual: &[u8], expected: &[u8]) -> String {
    let n = actual
        .iter()
        .zip(expected)
        .take_while(|(a, b)| a == b)
        .count();
    let show = |b: &[u8]| {
        String::from_utf8_lossy(&b[n.saturating_sub(30)..(n + 30).min(b.len())]).into_owned()
    };
    format!(
        "first difference at byte {n} (lengths {} and {}): got {:?}, expected {:?}",
        actual.len(),
        expected.len(),
        show(actual),
        show(expected)
    )
}

fn raw_value(path: &Path) -> Value {
    match path.extension().and_then(|e| e.to_str()) {
        Some("json") => from_json(path).expect("json"),
        Some("msgpack") => from_msgpack(path).expect("msgpack"),
        other => panic!("extension {other:?}"),
    }
}

/// Quirk Q-E1: Python wrote the time of the first event of a simulated system
/// as the integer `0`; reading the file turns it into `0.0` and a system that
/// was read and written again has the float in its file. A system that was
/// just simulated carries the int; this sets the same on a loaded system
/// wherever the file has an int, so that its file is the original.
fn restore_int_times(system: &mut System, raw: &Value) {
    let events = raw
        .get("events")
        .and_then(Value::as_list)
        .expect("events list");
    assert_eq!(events.len(), system.events.len());
    for (event, raw_event) in system.events.iter_mut().zip(events) {
        if matches!(raw_event.get("time"), Some(Value::Int(_))) {
            event.time_is_int = true;
        }
    }
}

fn ball_state(v: &J) -> BallState {
    BallState::structure(&to_value(v), SerializeFormat::JSON).expect("ball state")
}

fn ball_params(v: &J) -> BallParams {
    BallParams::structure(&to_value(v), SerializeFormat::JSON).expect("ball params")
}

/// `{"id", "state", "params"}` of the oracle (`dump_ball`).
fn ball_of(d: &J) -> Ball {
    Ball {
        id: d["id"].as_str().unwrap().to_string(),
        state: ball_state(&d["state"]),
        params: ball_params(&d["params"]),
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

/// `{"cue", "table": {"name", ..}, "balls": [..], "t"}` of the oracle
/// (`dump_system_input`, table replaced by its name).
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

fn check_state(ball: &Ball, exp: &J, what: &str) -> std::result::Result<(), String> {
    let rvw: Vec<f64> = ball.state.rvw.iter().flatten().copied().collect();
    let expected: Vec<f64> = exp["rvw"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row.as_array().unwrap().iter().map(f))
        .collect();
    pooltool::testkit::tol::check_slice(&rvw, &expected, Tol::Exact, &format!("{what} rvw"))?;
    if ball.state.s != exp["s"].as_i64().unwrap() {
        return Err(format!("{what}: s {} vs {}", ball.state.s, exp["s"]));
    }
    pooltool::testkit::tol::check_slice(
        &[ball.state.t],
        &[f(&exp["t"])],
        Tol::Exact,
        &format!("{what} t"),
    )
}

fn check_states(system: &System, exp: &J) -> std::result::Result<(), String> {
    let exp = exp.as_array().unwrap();
    if system.balls.len() != exp.len() {
        return Err(format!(
            "{} balls, expected {}",
            system.balls.len(),
            exp.len()
        ));
    }
    for (i, (ball, e)) in system.balls.values().zip(exp).enumerate() {
        check_state(ball, e, &format!("ball {i}"))?;
    }
    Ok(())
}

fn cases_of(op: &str) -> Vec<J> {
    let all = load_json("unit/objects/system_methods.json");
    all["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["op"] == op)
        .cloned()
        .collect()
}

fn fixture_systems_dir() -> PathBuf {
    fixtures::path("serialization/systems")
}

fn load_example_fixture(name: &str) -> System {
    System::load(fixture_systems_dir().join(name)).expect(name)
}

fn err_of<T: std::fmt::Debug>(r: Result<T>) -> Error {
    r.expect_err("expected an error")
}

// ---------------------------------------------------------------------------
// Upstream tests/system/test_datatypes.py
// ---------------------------------------------------------------------------

#[test]
fn test_cue_ball_id_mismatch() {
    let _g = rng_guard();
    let mut system = System::example().unwrap();

    // Cannot create instance with cue_ball_id not in balls
    system.cue.cue_ball_id = "absent".to_string();
    let e = err_of(System::new(
        system.cue.clone(),
        system.table.clone(),
        system.balls.clone(),
    ));
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(
        e.message(),
        "Mismatch in cue ball ID: 'absent' not found in the set of balls: ['cue', '1']. \
         Perhaps you should set `cue.cue_ball_id` before instancing a system?"
    );
}

#[test]
fn test_system_raises_on_unequal_radii() {
    let _g = rng_guard();
    let p1 = BallParams {
        R: 1.0,
        ..BallParams::default()
    };
    let p2 = BallParams {
        R: 1.5,
        ..BallParams::default()
    };
    let b1 = Ball::create("1", None, None, p1);
    let b2 = Ball::create("2", None, None, p2);

    let template = System::example().unwrap();

    let mut balls = IndexMap::new();
    balls.insert("1".to_string(), b1);
    balls.insert("2".to_string(), b2);
    let e = err_of(System::new(template.cue, template.table, balls));
    assert_eq!(e.python_name(), "AssertionError");
    assert!(e.message().contains("different radius"), "{}", e.message());
}

#[test]
fn test_histories_survive_a_save_and_load_round_trip() {
    // Upstream simulates and continuizes `System.example()`; the oracle's
    // file of exactly that (`example_continuized_dt0p05`) stands in for it.
    for ext in ["json", "msgpack"] {
        let system = load_example_fixture(&format!("example_continuized_dt0p05.{ext}"));
        assert!(system.continuized());
        let path = tmp_path(ext);
        system.save(&path, false).unwrap();
        let loaded = System::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        for (ball_id, ball) in &system.balls {
            assert!(!ball.history.empty());
            assert!(loaded.balls[ball_id].history == ball.history, "{ball_id}");
            assert!(
                loaded.balls[ball_id].history_cts == ball.history_cts,
                "{ball_id}"
            );
        }
        assert_eq!(loaded.balls.len(), 2);
    }
}

// ---------------------------------------------------------------------------
// Upstream tests/serialize/test_serialize.py
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct ImNested {
    a: bool,
    b: i64,
    c: String,
}

impl Structure for ImNested {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        pooltool::serialize::MapBuilder::new(fmt)
            .field("a", &self.a)
            .field("b", &self.b)
            .field("c", &self.c)
            .build()
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("ImNested", v, fmt)?;
        Ok(ImNested {
            a: f.req("a")?,
            b: f.req("b")?,
            c: f.req("c")?,
        })
    }
}

/// `c: set` is a sorted list here (the file model has no sets; cattrs writes a
/// set as a list too).
#[derive(Debug, Clone, PartialEq)]
struct SimpleObj {
    a: ImNested,
    b: f64,
    c: Vec<i64>,
    d: Vec<i64>,
}

impl Structure for SimpleObj {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        pooltool::serialize::MapBuilder::new(fmt)
            .field("a", &self.a)
            .field("b", &self.b)
            .field("c", &self.c)
            .field("d", &self.d)
            .build()
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("SimpleObj", v, fmt)?;
        Ok(SimpleObj {
            a: f.req("a")?,
            b: f.req("b")?,
            c: f.req("c")?,
            d: f.req("d")?,
        })
    }
}

pooltool::str_enum! {
    pub enum Categories {
        one = "one",
        two = "two",
        three = "three",
    }
}
pooltool::str_enum_structure!(Categories);

/// The `float32` and `int32` arrays of upstream are not part of the port's
/// file model (only `float64` arrays occur in pooltool's files).
#[derive(Debug, Clone, PartialEq)]
struct ComplexObj {
    base: SimpleObj,
    float64_array: NdArray,
    an_enum: Categories,
}

impl Structure for ComplexObj {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        let mut m = match self.base.unstructure(fmt) {
            Value::Map(m) => m,
            _ => unreachable!(),
        };
        m.insert("float64_array".into(), self.float64_array.unstructure(fmt));
        m.insert("an_enum".into(), self.an_enum.unstructure(fmt));
        Value::Map(m)
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("ComplexObj", v, fmt)?;
        Ok(ComplexObj {
            base: SimpleObj::structure(v, fmt)?,
            float64_array: f.req("float64_array")?,
            an_enum: f.req("an_enum")?,
        })
    }
}

fn simple_obj() -> SimpleObj {
    SimpleObj {
        a: ImNested {
            a: true,
            b: 42,
            c: "foo".to_string(),
        },
        b: 47.0,
        c: vec![1, 2, 3],
        d: vec![4, 3, 2, 1],
    }
}

fn complex_obj() -> ComplexObj {
    ComplexObj {
        base: simple_obj(),
        float64_array: NdArray::new(vec![3, 3], (0..9).map(f64::from).collect()),
        an_enum: Categories::three,
    }
}

const ALL_FORMATS: [SerializeFormat; 3] = [
    SerializeFormat::JSON,
    SerializeFormat::MSGPACK,
    SerializeFormat::YAML,
];
const ARRAY_FORMATS: [SerializeFormat; 2] = [SerializeFormat::JSON, SerializeFormat::MSGPACK];

fn tmp_with_format(fmt: SerializeFormat) -> PathBuf {
    tmp_path(fmt.ext())
}

#[test]
fn test_round_python_trip_simple() {
    for fmt in ALL_FORMATS {
        let obj = simple_obj();
        let c = conversion();
        let back: SimpleObj = c.structure(&c.unstructure(&obj, fmt), fmt).unwrap();
        assert_eq!(back, obj, "{fmt}");
    }
}

#[test]
fn test_round_python_trip_complex() {
    for fmt in ARRAY_FORMATS {
        let obj = complex_obj();
        let c = conversion();
        let back: ComplexObj = c.structure(&c.unstructure(&obj, fmt), fmt).unwrap();
        assert_eq!(back, obj, "{fmt}");
    }
}

#[test]
fn test_round_filesystem_trip_simple() {
    for fmt in ALL_FORMATS {
        let obj = simple_obj();
        let path = tmp_with_format(fmt);
        conversion()
            .unstructure_to(&obj, &path, Some(fmt.value()))
            .unwrap();
        let back: SimpleObj = conversion()
            .structure_from(&path, Some(fmt.value()))
            .unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(back, obj, "{fmt}");
    }
}

#[test]
fn test_round_filesystem_trip_complex() {
    for fmt in ARRAY_FORMATS {
        let obj = complex_obj();
        let path = tmp_with_format(fmt);
        conversion()
            .unstructure_to(&obj, &path, Some(fmt.value()))
            .unwrap();
        let back: ComplexObj = conversion()
            .structure_from(&path, Some(fmt.value()))
            .unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(back, obj, "{fmt}");
    }
}

#[test]
fn test_unstructure_json() {
    let uo = conversion().unstructure(&complex_obj(), SerializeFormat::JSON);

    // Arrays are nested lists
    let arr = uo.get("float64_array").unwrap();
    let rows = arr.as_list().expect("list");
    let first_row = rows[0].as_list().expect("list");
    assert!(matches!(first_row[0], Value::Float(_)));

    // Enums are strs and not Enums
    assert!(matches!(uo.get("an_enum"), Some(Value::Str(s)) if s == "three"));
}

#[test]
fn test_unstructure_to_json() {
    let obj = complex_obj();
    let fmt = SerializeFormat::JSON;
    let method_path = tmp_with_format(fmt);
    let manual_path = tmp_with_format(fmt);

    // Write with unstructure_to
    conversion()
        .unstructure_to(&obj, &method_path, Some(fmt.value()))
        .unwrap();

    // Write manually
    let uo = conversion().unstructure(&obj, fmt);
    to_json(&uo, &manual_path).unwrap();

    // Files are equal
    let (a, b) = (
        std::fs::read(&method_path).unwrap(),
        std::fs::read(&manual_path).unwrap(),
    );
    let _ = std::fs::remove_file(&method_path);
    let _ = std::fs::remove_file(&manual_path);
    assert_eq!(a, b);
}

#[test]
fn test_structure_json() {
    let c = conversion();
    let fmt = SerializeFormat::JSON;
    let uo = c.unstructure(&complex_obj(), fmt);
    let o: ComplexObj = c.structure(&uo, fmt).unwrap();

    // Array types are persistent
    assert_eq!(o.float64_array.shape, vec![3, 3]);
    assert_eq!(o.float64_array.data[4], 4.0);

    // Enums are Enums
    assert_eq!(o.an_enum, Categories::three);
}

#[test]
fn test_structure_from_json() {
    let fmt = SerializeFormat::JSON;
    let path = tmp_with_format(fmt);
    conversion()
        .unstructure_to(&complex_obj(), &path, Some(fmt.value()))
        .unwrap();

    // Read with structure_from
    let output: ComplexObj = conversion()
        .structure_from(&path, Some(fmt.value()))
        .unwrap();

    // Read manually
    let output_manual: ComplexObj = conversion()
        .structure(&from_json(&path).unwrap(), fmt)
        .unwrap();
    let _ = std::fs::remove_file(&path);

    assert_eq!(output, output_manual);
    assert_eq!(output.float64_array.shape, vec![3, 3]);
    assert_eq!(output.an_enum, Categories::three);
}

#[test]
fn test_unstructure_msgpack() {
    let obj = complex_obj();
    let uo = conversion().unstructure(&obj, SerializeFormat::MSGPACK);

    // Arrays are kept as arrays
    match uo.get("float64_array") {
        Some(Value::Array(a)) => assert_eq!(*a, obj.float64_array),
        other => panic!("expected an array, got {other:?}"),
    }

    // Enums are strs and not Enums
    assert!(matches!(uo.get("an_enum"), Some(Value::Str(s)) if s == "three"));
}

#[test]
fn test_unstructure_to_msgpack() {
    let obj = complex_obj();
    let fmt = SerializeFormat::MSGPACK;
    let method_path = tmp_with_format(fmt);
    let manual_path = tmp_with_format(fmt);

    conversion()
        .unstructure_to(&obj, &method_path, Some(fmt.value()))
        .unwrap();

    let uo = conversion().unstructure(&obj, fmt);
    to_msgpack(&uo, &manual_path).unwrap();

    let (a, b) = (
        std::fs::read(&method_path).unwrap(),
        std::fs::read(&manual_path).unwrap(),
    );
    let _ = std::fs::remove_file(&method_path);
    let _ = std::fs::remove_file(&manual_path);
    assert_eq!(a, b);
}

#[test]
fn test_structure_msgpack() {
    let c = conversion();
    let fmt = SerializeFormat::MSGPACK;
    let uo = c.unstructure(&complex_obj(), fmt);
    let o: ComplexObj = c.structure(&uo, fmt).unwrap();

    assert_eq!(o.float64_array.shape, vec![3, 3]);
    assert_eq!(o.an_enum, Categories::three);
}

#[test]
fn test_structure_from_msgpack() {
    let fmt = SerializeFormat::MSGPACK;
    let path = tmp_with_format(fmt);
    conversion()
        .unstructure_to(&complex_obj(), &path, Some(fmt.value()))
        .unwrap();

    let output: ComplexObj = conversion()
        .structure_from(&path, Some(fmt.value()))
        .unwrap();
    let output_manual: ComplexObj = conversion()
        .structure(&from_msgpack(&path).unwrap(), fmt)
        .unwrap();
    let _ = std::fs::remove_file(&path);

    assert_eq!(output, output_manual);
    assert_eq!(output.float64_array.shape, vec![3, 3]);
    assert_eq!(output.an_enum, Categories::three);
}

// ---------------------------------------------------------------------------
// Fixtures: System and MultiSystem files
// ---------------------------------------------------------------------------

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_files(&p, out);
        } else if matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("json" | "msgpack")
        ) {
            out.push(p);
        }
    }
}

#[test]
fn system_files_are_read_and_written_back_byte_for_byte() {
    let mut files = Vec::new();
    collect_files(&fixture_systems_dir(), &mut files);
    assert!(files.len() >= 250, "only {} files", files.len());

    let mut failures = Vec::new();
    let mut systems = 0;
    let mut multi = 0;
    for path in &files {
        let rel = path
            .strip_prefix(fixture_systems_dir())
            .unwrap()
            .display()
            .to_string();
        let expected = std::fs::read(path).unwrap();
        let raw = raw_value(path);
        let written = if rel.starts_with("multisystem") {
            multi += 1;
            let mut loaded = match MultiSystem::load(path) {
                Ok(m) => m,
                Err(e) => {
                    failures.push(format!("{rel}: load: {e}"));
                    continue;
                }
            };
            assert_eq!(loaded.active_index, None, "{rel}: Q-O20");
            let raw_systems = raw.get("multisystem").and_then(Value::as_list).unwrap();
            for (s, r) in loaded.multisystem.iter_mut().zip(raw_systems) {
                restore_int_times(s, r);
            }
            file_bytes(&loaded, path.extension().unwrap().to_str().unwrap())
        } else {
            systems += 1;
            let mut loaded = match System::load(path) {
                Ok(s) => s,
                Err(e) => {
                    failures.push(format!("{rel}: load: {e}"));
                    continue;
                }
            };
            restore_int_times(&mut loaded, &raw);
            file_bytes(&loaded, path.extension().unwrap().to_str().unwrap())
        };
        if written != expected {
            failures.push(format!("{rel}: {}", first_diff(&written, &expected)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} files differ:\n{}",
        failures.len(),
        files.len(),
        failures
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(multi, 2);
    assert!(systems >= 240, "{systems} systems");
}

#[test]
fn system_example_matches_the_oracle_files() {
    let _g = rng_guard();
    // `c.seed_globals(7); System.example()`
    random::seed(7);
    let system = System::example().unwrap();
    for ext in ["json", "msgpack"] {
        let expected =
            std::fs::read(fixture_systems_dir().join(format!("example_unsimulated.{ext}")))
                .unwrap();
        let written = file_bytes(&system, ext);
        if REFERENCE_PLATFORM {
            assert!(
                written == expected,
                "{ext}: {}",
                first_diff(&written, &expected)
            );
        } else {
            // The table geometry of the example goes through `sin`/`cos`: off
            // the reference platform the files agree node by node, floats
            // within `Chain` (CONTRACT.md 5.6).
            let written_path = tmp_path(ext);
            let expected_path = tmp_path(ext);
            std::fs::write(&written_path, &written).unwrap();
            std::fs::write(&expected_path, &expected).unwrap();
            let result = check_value_trees(
                &raw_value(&written_path),
                &raw_value(&expected_path),
                Tol::Chain,
                ext,
            );
            let _ = std::fs::remove_file(&written_path);
            let _ = std::fs::remove_file(&expected_path);
            result.unwrap();
        }
    }
    // ... and the file reads back to the same system.
    let loaded = load_example_fixture("example_unsimulated.json");
    if REFERENCE_PLATFORM {
        assert_eq!(loaded, system);
    } else {
        check_value_trees(
            &loaded.unstructure(SerializeFormat::JSON),
            &system.unstructure(SerializeFormat::JSON),
            Tol::Chain,
            "system",
        )
        .unwrap();
    }
    assert!(!system.simulated());
    assert!(!system.continuized());
}

#[test]
fn system_example_values() {
    let _g = rng_guard();
    let system = System::example().unwrap();
    let ids: Vec<&String> = system.balls.keys().collect();
    assert_eq!(ids, ["cue", "1"]);
    // Q-O20: the upstream docstring (phi 95.07, a 0.0) is stale; the code is:
    assert_eq!(system.cue.V0, 1.5);
    assert_eq!(system.cue.phi, 94.0);
    assert_eq!(system.cue.a, -0.3);
    assert_eq!(system.cue.b, -0.3);
    assert_eq!(system.cue.theta, 0.0);
    let (w, l) = (system.table.w().unwrap(), system.table.l().unwrap());
    let cue = system.balls["cue"].xyz();
    let one = system.balls["1"].xyz();
    assert_eq!(cue, [w / 2.0, l / 2.0, 0.028575]);
    assert_eq!(one, [w / 2.0, 3.0 / 4.0 * l, 0.028575]);
    for ball in system.balls.values() {
        assert_eq!(ball.ballset, Some(BallSet::new("pooltool_pocket").unwrap()));
    }
    // two balls of four draws each
    random::seed(3);
    let a = System::example().unwrap();
    random::seed(3);
    let b = System::example().unwrap();
    assert_eq!(a, b);
}

#[test]
fn drop_continuized_history_matches_the_oracle_files() {
    for ext in ["json", "msgpack"] {
        let source = fixture_systems_dir().join(format!("example_continuized_dt0p05.{ext}"));
        let mut system = System::load(&source).unwrap();
        restore_int_times(&mut system, &raw_value(&source));
        assert!(system.continuized());

        let path = tmp_path(ext);
        system.save(&path, true).unwrap();
        let written = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let expected =
            std::fs::read(fixture_systems_dir().join(format!("example_continuized_dropped.{ext}")))
                .unwrap();
        assert!(
            written == expected,
            "{ext}: {}",
            first_diff(&written, &expected)
        );

        // `self` keeps its continuous history (the copy is the one wiped) ...
        assert!(system.continuized());
        // ... and a file without it loads as not continuized.
        let dropped = load_example_fixture(&format!("example_continuized_dropped.{ext}"));
        assert!(!dropped.continuized());
        assert!(dropped.simulated());
    }
}

#[test]
fn multisystem_files_load_without_active_index() {
    for ext in ["json", "msgpack"] {
        let ms =
            MultiSystem::load(fixture_systems_dir().join(format!("multisystem3.{ext}"))).unwrap();
        assert_eq!(ms.len(), 3);
        assert_eq!(ms.active_index, None);
        // `active` asserts until `set_active` (Q-O20)
        assert_eq!(
            err_of(ms.active().map(|_| ())).python_name(),
            "AssertionError"
        );
        assert_eq!(ms.max_index(), 2);
        assert!(ms.iter().all(|s| s.simulated()));
    }
}

#[test]
fn loading_errors() {
    // a missing file is an AssertionError, an unknown extension a ValueError
    let e = err_of(System::load(tmp_path("json")));
    assert_eq!(e.python_name(), "AssertionError");
    let path = tmp_path("txt");
    std::fs::write(&path, "{}").unwrap();
    let e = err_of(System::load(&path));
    let _ = std::fs::remove_file(&path);
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(
        e.message(),
        "Converter object doesn't support extension: 'txt'"
    );

    // cattrs reports a failing validator as a ClassValidationError
    let mut raw = raw_value(&fixture_systems_dir().join("example_unsimulated.json"));
    if let Value::Map(m) = &mut raw
        && let Some(Value::Map(cue)) = m.get_mut("cue")
    {
        cue.insert("cue_ball_id".into(), Value::Str("absent".into()));
    }
    let e = err_of(System::structure(&raw, SerializeFormat::JSON));
    assert_eq!(e.python_name(), "ClassValidationError");
    assert!(e.message().contains("System"), "{}", e.message());

    // `t` and `events` may be missing; the rest may not
    let mut raw = raw_value(&fixture_systems_dir().join("example_unsimulated.json"));
    if let Value::Map(m) = &mut raw {
        m.shift_remove("t");
        m.shift_remove("events");
    }
    let s = System::structure(&raw, SerializeFormat::JSON).unwrap();
    assert_eq!(s.t, 0.0);
    assert!(s.events.is_empty());
    if let Value::Map(m) = &mut raw {
        m.shift_remove("balls");
    }
    let e = err_of(System::structure(&raw, SerializeFormat::JSON));
    assert_eq!(e.python_name(), "ClassValidationError");
}

// ---------------------------------------------------------------------------
// Fixtures: unit/objects/system_methods.json
// ---------------------------------------------------------------------------

#[test]
fn stop_balls_matches_the_oracle() {
    let cases = cases_of("stop_balls");
    assert_eq!(cases.len(), 20);
    for (i, c) in cases.iter().enumerate() {
        let mut system = system_of(&c["system"]);
        system.stop_balls();
        check_states(&system, &c["out"]).unwrap_or_else(|e| panic!("case {i}: {e}"));
    }
}

#[test]
fn is_balls_overlapping_matches_the_oracle() {
    let cases = cases_of("is_balls_overlapping");
    assert_eq!(cases.len(), 40);
    let mut overlapping = 0;
    for (i, c) in cases.iter().enumerate() {
        let system = system_of(&c["system"]);
        let got = system.is_balls_overlapping().unwrap();
        assert_eq!(got, c["out"].as_bool().unwrap(), "case {i}");
        overlapping += usize::from(got);
    }
    assert!(overlapping > 5 && overlapping < 40, "{overlapping}");
}

#[test]
fn randomize_positions_matches_the_oracle() {
    let _g = rng_guard();
    let cases = cases_of("randomize_positions");
    assert_eq!(cases.len(), 10);
    for (i, c) in cases.iter().enumerate() {
        let mut system = system_of(&c["system"]);
        random::seed(c["seed"].as_u64().unwrap() as u32);
        let ok = system.randomize_positions(None, 100).unwrap();
        assert_eq!(ok, c["out"]["ok"].as_bool().unwrap(), "case {i}");
        let got: Vec<f64> = system.balls.values().flat_map(|b| b.xyz()).collect();
        let expected: Vec<f64> = c["out"]["xyz"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p.as_array().unwrap().iter().map(f))
            .collect();
        pooltool::testkit::tol::check_slice(&got, &expected, Tol::Exact, "xyz")
            .unwrap_or_else(|e| panic!("case {i}: {e}"));
    }
}

#[test]
fn strike_and_cue_reset_state_match_the_oracle() {
    let strikes = cases_of("strike");
    let resets = cases_of("cue.reset_state");
    assert_eq!(strikes.len(), 10);
    assert_eq!(resets.len(), 10);
    let _g = rng_guard();
    for (i, c) in strikes.iter().enumerate() {
        let cue = Cue::structure(&to_value(&c["cue_before"]), SerializeFormat::JSON).unwrap();
        let mut system = System::example().unwrap();
        system.cue = cue;
        system.cue.cue_ball_id = "cue".to_string();
        let kw = &c["kwargs"];
        let get = |k: &str| kw.get(k).map(f);
        system
            .strike(CueState {
                V0: get("V0"),
                phi: get("phi"),
                theta: get("theta"),
                a: get("a"),
                b: get("b"),
                cue_ball_id: None,
            })
            .unwrap();
        assert_eq!(
            system.cue.unstructure(SerializeFormat::JSON),
            to_value(&c["out"]),
            "strike case {i}"
        );
    }
    for (i, c) in resets.iter().enumerate() {
        // the oracle dumps the cue after `reset_state()` into both fields
        let mut cue = Cue::structure(&to_value(&c["cue_before"]), SerializeFormat::JSON).unwrap();
        cue.reset_state();
        assert_eq!(
            cue.unstructure(SerializeFormat::JSON),
            to_value(&c["out"]),
            "reset case {i}"
        );
        assert_eq!(
            (cue.V0, cue.phi, cue.theta, cue.a, cue.b),
            (2.0, 0.0, 0.0, 0.0, 0.25)
        );
    }
}

fn validation_ball(id: &str, xy: [f64; 2], params: BallParams) -> Ball {
    Ball::create(id, Some(xy), None, params)
}

#[test]
fn system_validation_matches_the_oracle() {
    let _g = rng_guard();
    let cases = cases_of("System() validation");
    assert_eq!(cases.len(), 6);
    let default = BallParams::default;
    let ball_a = || validation_ball("cue", [0.5, 0.5], default());
    let table = || Table::default(TableType::POCKET).unwrap();
    let build = |name: &str| -> Result<usize> {
        let mut balls = IndexMap::new();
        match name {
            "unequal_radius" => {
                balls.insert("cue".to_string(), ball_a());
                balls.insert(
                    "1".to_string(),
                    validation_ball(
                        "1",
                        [0.3, 0.3],
                        BallParams {
                            R: 0.03,
                            ..default()
                        },
                    ),
                );
            }
            "unequal_mass" => {
                balls.insert("cue".to_string(), ball_a());
                balls.insert(
                    "1".to_string(),
                    validation_ball(
                        "1",
                        [0.3, 0.3],
                        BallParams {
                            m: 0.2,
                            ..default()
                        },
                    ),
                );
            }
            "key_mismatch" => {
                balls.insert("x".to_string(), ball_a());
            }
            "missing_cue_ball" => {
                balls.insert("cue".to_string(), ball_a());
                let cue = Cue {
                    cue_ball_id: "nope".to_string(),
                    ..Cue::default()
                };
                return System::new(cue, table(), balls).map(|s| s.balls.len());
            }
            "balls_as_list" => {
                return System::from_ball_list(Cue::default(), table(), vec![ball_a()])
                    .map(|s| s.balls.len());
            }
            "valid" => {
                balls.insert("cue".to_string(), ball_a());
            }
            other => panic!("unknown case {other}"),
        }
        System::new(Cue::default(), table(), balls).map(|s| s.balls.len())
    };
    for c in &cases {
        let name = c["case"].as_str().unwrap();
        match (build(name), c.get("error"), c.get("out")) {
            (Err(e), Some(expected), None) => {
                assert_eq!(e.python_name(), expected.as_str().unwrap(), "{name}")
            }
            (Ok(n), None, Some(out)) => {
                assert!(out["ok"].as_bool().unwrap());
                assert_eq!(n as u64, out["n_balls"].as_u64().unwrap(), "{name}");
            }
            (got, ..) => panic!("{name}: {got:?} against {c}"),
        }
    }
}

#[test]
fn flags_match_the_oracle() {
    let _g = rng_guard();
    let all = cases_of("flags");
    let flags = &all[0]["out"];
    // `simulate` is C22's: the first and the last flag are checked here on the
    // oracle's files of the same system, the middle ones on the example.
    let example = System::example().unwrap();
    assert_eq!(
        example.simulated(),
        flags["example_simulated"].as_bool().unwrap()
    );
    let sim = load_example_fixture("example_simulated.json");
    assert_eq!(sim.simulated(), flags["after_simulate"].as_bool().unwrap());
    assert_eq!(sim.continuized(), flags["continuized"].as_bool().unwrap());
    let cont = load_example_fixture("example_continuized_dt0p05.json");
    assert_eq!(
        cont.continuized(),
        flags["continuized_after"].as_bool().unwrap()
    );
}

#[test]
fn reset_balls_matches_the_oracle() {
    let all = cases_of("reset_balls");
    let c = &all[0];
    let mut sim = load_example_fixture("example_simulated.json");
    // the balls end in other states than they started in ...
    assert!(check_states(&sim, &c["out"]).is_err());
    sim.reset_balls();
    // ... and are back after the reset, `s` and `t` included
    check_states(&sim, &c["out"]).unwrap();
    // the history is not erased
    assert!(sim.simulated());
    assert!(sim.balls.values().all(|b| !b.history.empty()));
}

#[test]
fn reset_history_matches_the_oracle() {
    let all = cases_of("reset_history");
    let c = &all[0]["out"];
    let mut sim = load_example_fixture("example_continuized_dt0p05.json");
    assert!(sim.continuized());
    sim.reset_history();
    assert_eq!(sim.t, f(&c["t"]));
    assert_eq!(sim.events.len() as u64, c["n_events"].as_u64().unwrap());
    let lens: Vec<u64> = sim.balls.values().map(|b| b.history.len() as u64).collect();
    let expected: Vec<u64> = c["history_lens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(lens, expected);
    assert!(sim.balls.values().all(|b| b.history_cts.empty()));
    let ts: Vec<f64> = sim.balls.values().map(|b| b.state.t).collect();
    let expected: Vec<f64> = c["ball_t"].as_array().unwrap().iter().map(f).collect();
    assert_eq!(ts, expected);
    assert!(!sim.simulated());
    assert!(!sim.continuized());
}

#[test]
fn set_ballset_matches_the_oracle() {
    let _g = rng_guard();
    let all = cases_of("Ball.set_ballset");
    let cases = &all[0]["cases"];
    assert_eq!(cases.as_array().unwrap().len(), 24);
    for c in cases.as_array().unwrap() {
        let name = c["ballset"].as_str().unwrap();
        let id = c["ball_id"].as_str().unwrap();
        let mut ball = Ball::create(id, Some([0.5, 0.5]), None, BallParams::default());
        // Q-O7: no `ValueError` for ids the ballset has no model for
        assert_eq!(c["out"], "ok");
        ball.set_ballset(BallSet::new(name).unwrap());
        assert_eq!(ball.ballset.as_ref().unwrap().name, name);
    }

    let mut system = System::example().unwrap();
    system.set_ballset(&BallSet::new("billiard").unwrap());
    assert!(
        system
            .balls
            .values()
            .all(|b| b.ballset.as_ref().unwrap().name == "billiard")
    );
}

// ---------------------------------------------------------------------------
// Fixtures: unit/detect (the caches)
// ---------------------------------------------------------------------------

fn event_type_of(v: &J) -> EventType {
    EventType::from_value(v.as_str().unwrap()).unwrap()
}

/// `{"event_type", "time", "ids"}` of the oracle (`dump_event_brief`).
fn check_brief(event: &Event, exp: &J, what: &str) -> std::result::Result<(), String> {
    if event.event_type != event_type_of(&exp["event_type"]) {
        return Err(format!(
            "{what}: type {} expected {}",
            event.event_type, exp["event_type"]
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
    pooltool::testkit::tol::check_slice(
        &[event.time],
        &[f(&exp["time"])],
        Tol::Unit,
        &format!("{what} time"),
    )
}

#[test]
fn next_transition_matches_the_oracle() {
    let table = load_table("unit/detect/next_transition.json");
    assert_eq!(table.cases.len(), 240);
    let mut kinds = std::collections::BTreeSet::new();
    fixtures::run_table(&table, |case: &Case| {
        let ball = ball_of(&case.input["ball"]);
        let event = _next_transition(&ball).map_err(|e| e.to_string())?;
        let out = case.out.as_ref().ok_or("no out")?;
        kinds.insert(event.event_type.value());
        check_brief(&event, out, "transition")
    });
    // every kind of transition occurs in the table
    for kind in [
        EventType::NONE,
        EventType::SPINNING_STATIONARY,
        EventType::ROLLING_STATIONARY,
        EventType::ROLLING_SPINNING,
        EventType::SLIDING_ROLLING,
    ] {
        assert!(kinds.contains(kind.value()), "{kind} never occurs");
    }
}

fn collision_cache_of(times: &J) -> CollisionCache {
    let mut cache = CollisionCache::default();
    for (event_type, rows) in times.as_object().unwrap() {
        let mut inner = IndexMap::new();
        for row in rows.as_array().unwrap() {
            let row = row.as_array().unwrap();
            let (time, key) = row.split_last().unwrap();
            inner.insert(
                key.iter()
                    .map(|k| k.as_str().unwrap().to_string())
                    .collect::<Vec<_>>(),
                f(time),
            );
        }
        cache
            .times
            .insert(EventType::from_value(event_type).unwrap(), inner);
    }
    cache
}

fn check_cache_rows(cache: &CollisionCache, exp: &J) -> std::result::Result<(), String> {
    let exp = exp.as_object().unwrap();
    let got: Vec<&str> = cache.times.keys().map(|k| k.value()).collect();
    let want: Vec<&str> = exp.keys().map(String::as_str).collect();
    if got != want {
        return Err(format!("event types {got:?} expected {want:?}"));
    }
    for (event_type, rows) in exp {
        let inner = &cache.times[&EventType::from_value(event_type).unwrap()];
        let rows = rows.as_array().unwrap();
        if inner.len() != rows.len() {
            return Err(format!(
                "{event_type}: {} entries expected {}",
                inner.len(),
                rows.len()
            ));
        }
        for ((key, time), row) in inner.iter().zip(rows) {
            let row = row.as_array().unwrap();
            let (exp_time, exp_key) = row.split_last().unwrap();
            let exp_key: Vec<&str> = exp_key.iter().map(|k| k.as_str().unwrap()).collect();
            if key.iter().map(String::as_str).collect::<Vec<_>>() != exp_key {
                return Err(format!("{event_type}: key {key:?} expected {exp_key:?}"));
            }
            if !Tol::Exact.accepts(*time, f(exp_time)) {
                return Err(format!(
                    "{event_type} {key:?}: time {time} expected {exp_time}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn collision_cache_invalidate_matches_the_oracle() {
    let table = load_table("unit/detect/collision_cache_invalidate.json");
    assert_eq!(table.cases.len(), 120);
    let mut errors = 0;
    fixtures::run_table(&table, |case: &Case| {
        let mut cache = collision_cache_of(&case.input["times"]);
        let before = cache.size();
        let ev = &case.input["event"];
        let agents = ev["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| Agent::new(id.as_str().unwrap(), AgentType::BALL))
            .collect();
        let event = Event::new(event_type_of(&ev["event_type"]), agents, 1.0);
        let outcome = cache.invalidate(&event);
        if outcome.is_err() {
            errors += 1;
            // a failing call leaves the cache as it was
            assert_eq!(cache.size(), before);
        }
        fixtures::check_outcome(case, outcome, |_, out| {
            check_cache_rows(&cache, &out["times"])?;
            let size: usize = out["times"]
                .as_object()
                .unwrap()
                .values()
                .map(|rows| rows.as_array().unwrap().len())
                .sum();
            if cache.size() != size {
                return Err(format!("size {} expected {size}", cache.size()));
            }
            Ok(())
        })
    });
    assert_eq!(errors, 10, "the none event raises KeyError");
}

/// An `Event` from the oracle's slim form (`slim_event`): ball agents carry
/// `{"rvw", "s", "t"}` states, the other agents nothing that the cache reads.
fn slim_event_of(ev: &J, balls: &IndexMap<String, Ball>) -> Event {
    let agents = ev["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            let id = a["id"].as_str().unwrap();
            let agent_type = AgentType::from_value(a["agent_type"].as_str().unwrap()).unwrap();
            let mut agent = Agent::new(id, agent_type);
            if agent_type == AgentType::BALL {
                for (slot, key) in [(0, "initial"), (1, "final")] {
                    if a[key].is_null() {
                        continue;
                    }
                    let mut ball = balls[id].clone();
                    ball.state = ball_state(&a[key]);
                    let obj = Some(Object::Ball(ball));
                    if slot == 0 {
                        agent.initial = obj;
                    } else {
                        agent.final_ = obj;
                    }
                }
            }
            agent
        })
        .collect();
    Event::new(event_type_of(&ev["event_type"]), agents, f(&ev["time"]))
}

fn check_transitions(
    cache: &TransitionCache,
    exp: &J,
    next: &J,
    what: &str,
) -> std::result::Result<(), String> {
    let exp = exp.as_object().unwrap();
    let got: Vec<&str> = cache.transitions.keys().map(String::as_str).collect();
    let want: Vec<&str> = exp.keys().map(String::as_str).collect();
    if got != want {
        return Err(format!("{what}: keys {got:?} expected {want:?}"));
    }
    for (id, event) in &cache.transitions {
        check_brief(event, &exp[id], &format!("{what} {id}"))?;
    }
    check_brief(
        cache.get_next().map_err(|e| e.to_string())?,
        next,
        &format!("{what} get_next"),
    )
}

#[test]
fn transition_cache_matches_the_oracle() {
    let table = load_table("unit/detect/transition_cache.json");
    assert_eq!(table.cases.len(), 69);
    fixtures::run_table(&table, |case: &Case| {
        let balls: Vec<Ball> = case.input["balls"]
            .as_array()
            .unwrap()
            .iter()
            .map(ball_of)
            .collect();
        let cue = Cue {
            cue_ball_id: balls[0].id.clone(),
            ..Cue::default()
        };
        let system = System::from_ball_list(cue, Table::default(TableType::POCKET).unwrap(), balls)
            .map_err(|e| e.to_string())?;
        let out = case.out.as_ref().ok_or("no out")?;

        let mut cache = TransitionCache::create(&system).map_err(|e| e.to_string())?;
        check_transitions(&cache, &out["before"], &out["next_before"], "before")?;

        let event = slim_event_of(&case.input["event"], &system.balls);
        cache.update(&event).map_err(|e| e.to_string())?;
        check_transitions(&cache, &out["after"], &out["next_after"], "after")
    });
}

#[test]
fn caches_inside_the_snapshot_file_round_trip() {
    let path = fixtures::path("serialization/introspection/snapshot_sequence_example.json");
    let raw = from_json(&path).unwrap();
    let steps = raw.get("steps").and_then(Value::as_list).unwrap();
    assert!(steps.len() >= 3);
    let mut seen = 0;
    for step in steps {
        if let Some(raw_cache) = step.get("collision_cache").filter(|c| !c.is_null()) {
            let cache = CollisionCache::structure(raw_cache, SerializeFormat::JSON).unwrap();
            assert!(cache.size() > 0);
            assert_eq!(&cache.unstructure(SerializeFormat::JSON), raw_cache);
            // and as text: the key is `id1|id2`, infinity is bare
            let text = json::dumps(&cache.unstructure(SerializeFormat::JSON)).unwrap();
            assert!(text.contains("Infinity") && text.contains("|"));
            seen += 1;
        }
        if let Some(raw_cache) = step.get("transition_cache").filter(|c| !c.is_null()) {
            let cache = TransitionCache::structure(raw_cache, SerializeFormat::JSON).unwrap();
            assert!(!cache.transitions.is_empty());
            assert_eq!(&cache.unstructure(SerializeFormat::JSON), raw_cache);
            seen += 1;
        }
    }
    assert!(seen >= 4, "{seen} caches");
}

// ---------------------------------------------------------------------------
// Unit tests: quirks and behavior the fixtures do not show
// ---------------------------------------------------------------------------

fn pocket_system() -> System {
    let _g = rng_guard();
    System::example().unwrap()
}

#[test]
fn quirk_cue_ball_id_is_checked_only_at_construction() {
    // upstream's own test assigns `system.cue.cue_ball_id` freely
    let mut system = pocket_system();
    system.cue.cue_ball_id = "absent".to_string();
    // ... but copying builds a new System and raises like the constructor
    let e = err_of(system.copy());
    assert_eq!(e.python_name(), "ValueError");
}

#[test]
fn quirk_strike_asserts_after_mutating_q_o21() {
    let mut system = pocket_system();
    let e = err_of(system.strike(CueState {
        V0: Some(7.0),
        cue_ball_id: Some("ghost".to_string()),
        ..CueState::default()
    }));
    assert_eq!(e.python_name(), "AssertionError");
    // the cue has been changed all the same
    assert_eq!(system.cue.V0, 7.0);
    assert_eq!(system.cue.cue_ball_id, "ghost");
    // a valid strike works and keeps the other fields
    system
        .strike(CueState {
            cue_ball_id: Some("cue".to_string()),
            phi: Some(10.0),
            ..CueState::default()
        })
        .unwrap();
    assert_eq!((system.cue.V0, system.cue.phi), (7.0, 10.0));
}

#[test]
fn validator_messages() {
    let _g = rng_guard();
    let template = System::example().unwrap();
    let build = |key: &str, id: &str, params: BallParams| {
        let mut balls = IndexMap::new();
        balls.insert(
            "cue".to_string(),
            Ball::create("cue", None, None, BallParams::default()),
        );
        balls.insert(key.to_string(), Ball::create(id, None, None, params));
        System::new(template.cue.clone(), template.table.clone(), balls)
    };
    let d = BallParams::default();
    let e = err_of(build("7", "8", d));
    assert_eq!(e.python_name(), "AssertionError");
    assert_eq!(e.message(), "Key 7 does not match ball's id 8");
    let e = err_of(build("7", "7", BallParams { m: 1.0, ..d }));
    assert_eq!(e.message(), "Ball with id 7 has a different mass");
    let e = err_of(build("7", "7", BallParams { R: 1.0, ..d }));
    assert_eq!(e.message(), "Ball with id 7 has a different radius");
    // mass is compared first
    let e = err_of(build(
        "7",
        "7",
        BallParams {
            m: 1.0,
            R: 1.0,
            ..d
        },
    ));
    assert_eq!(e.message(), "Ball with id 7 has a different mass");
    // the same params are fine
    assert_eq!(build("7", "7", d).unwrap().balls.len(), 2);
}

#[test]
fn set_balls_validates_like_attrs_on_setattr() {
    let mut system = pocket_system();
    let before = system.balls.clone();
    let mut bad = system.balls.clone();
    bad.get_mut("1").unwrap().params.m = 9.0;
    let e = err_of(system.set_balls(bad));
    assert_eq!(e.python_name(), "AssertionError");
    assert_eq!(e.message(), "Ball with id 1 has a different mass");
    assert_eq!(system.balls, before);
    system.set_balls(before).unwrap();
}

#[test]
fn convert_balls_keeps_first_position_and_last_ball() {
    let _g = rng_guard();
    let a = Ball::create("a", Some([0.1, 0.1]), None, BallParams::default());
    let b = Ball::create("b", None, None, BallParams::default());
    let a2 = Ball::create("a", Some([0.2, 0.2]), None, BallParams::default());
    let balls = _convert_balls(vec![a, b, a2.clone()]);
    let ids: Vec<&String> = balls.keys().collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(balls["a"], a2);
}

#[test]
fn copy_is_independent() {
    let mut system = pocket_system();
    let copy = system.copy().unwrap();
    assert_eq!(copy, system);
    system.balls.get_mut("cue").unwrap().state.rvw[0][0] = 99.0;
    system.cue.V0 = 5.0;
    system.t = 3.0;
    system.events.push(null_event(1.0, false));
    assert_ne!(copy, system);
    assert_eq!(copy.cue.V0, 1.5);
    assert_eq!(copy.t, 0.0);
    assert!(copy.events.is_empty());
    assert_ne!(copy.balls["cue"].state.rvw[0][0], 99.0);
}

#[test]
fn update_history_reset_history_and_reset_balls() {
    let mut system = pocket_system();
    let start = system.balls["cue"].state.clone();
    // `_update_history` sets t, appends the state of every ball and the event
    system._update_history(null_event(0.0, false)).unwrap();
    let mut moved = system.clone();
    moved.balls.get_mut("cue").unwrap().state.rvw[0][0] = 0.123;
    moved.balls.get_mut("cue").unwrap().state.s = SLIDING;
    moved._update_history(null_event(1.5, false)).unwrap();
    assert_eq!(moved.t, 1.5);
    assert_eq!(moved.events.len(), 2);
    assert_eq!(moved.balls["cue"].history.len(), 2);
    assert_eq!(moved.balls["cue"].state.t, 1.5);
    assert!(moved.simulated());
    // time must not run backwards: the first ball fails, the system has moved
    let e = err_of(moved._update_history(null_event(1.0, false)));
    assert_eq!(e.python_name(), "AssertionError");
    assert_eq!(moved.t, 1.0);
    assert_eq!(moved.events.len(), 2);

    // reset_balls: back to history[0], `s` and `t` too
    moved.reset_balls();
    assert_eq!(moved.balls["cue"].state.rvw[0][0], start.rvw[0][0]);
    assert_eq!(moved.balls["cue"].state.s, STATIONARY);
    assert_eq!(moved.balls["cue"].state.t, 0.0);
    assert!(!moved.balls["cue"].history.empty());

    moved.reset_history();
    assert_eq!(moved.t, 0.0);
    assert!(!moved.simulated());
    assert!(moved.balls.values().all(|b| b.history.empty()));
}

#[test]
fn stop_balls_leaves_pocketed_and_off_table_balls() {
    let mut system = pocket_system();
    for (id, s) in [("cue", POCKETED), ("1", ROLLING)] {
        let b = system.balls.get_mut(id).unwrap();
        b.state.s = s;
        b.state.rvw[1] = [1.0, 2.0, 3.0];
        b.state.rvw[2] = [4.0, 5.0, 6.0];
    }
    system.stop_balls();
    assert_eq!(system.balls["cue"].state.s, POCKETED);
    assert_eq!(system.balls["cue"].state.rvw[1], [1.0, 2.0, 3.0]);
    assert_eq!(system.balls["1"].state.s, STATIONARY);
    assert_eq!(system.balls["1"].state.rvw[1], [0.0; 3]);
    assert_eq!(system.balls["1"].state.rvw[2], [0.0; 3]);
    system.balls.get_mut("1").unwrap().state.s = OFF_TABLE;
    system.balls.get_mut("1").unwrap().state.rvw[1] = [1.0, 0.0, 0.0];
    system.stop_balls();
    assert_eq!(system.balls["1"].state.s, OFF_TABLE);
    assert_eq!(system.balls["1"].state.rvw[1], [1.0, 0.0, 0.0]);
}

#[test]
fn randomize_positions_edge_cases() {
    let _g = rng_guard();
    let mut system = System::example().unwrap();
    // an unknown id is a KeyError (`self.balls[ball_id]`)
    let e = err_of(system.randomize_positions(Some(&["nope".to_string()]), 3));
    assert_eq!(e.python_name(), "KeyError");
    assert_eq!(e.message(), "'nope'");
    // only the named ball moves, and `niter = 0` tries nothing
    let before = system.balls["1"].xyz();
    random::seed(5);
    assert!(
        system
            .randomize_positions(Some(&["cue".to_string()]), 100)
            .unwrap()
    );
    assert_eq!(system.balls["1"].xyz(), before);
    let R = system.balls["cue"].params.R;
    let p = system.balls["cue"].xyz();
    assert_eq!(p[2], R);
    assert!(p[0] >= R && p[0] <= system.table.w().unwrap() - R);
    assert!(!system.randomize_positions(None, 0).unwrap());
    // two balls that cannot avoid each other leave the last attempt in place
    for ball in system.balls.values_mut() {
        ball.params.R = 2.0;
    }
    random::seed(1);
    let ok = system.randomize_positions(None, 4).unwrap();
    assert!(!ok);
    // `x` is drawn before `y`, ball after ball: replay the stream
    random::seed(1);
    let mut expect = Vec::new();
    let (w, l, R) = (system.table.w().unwrap(), system.table.l().unwrap(), 2.0);
    for _ in 0..8 {
        let x = R + (w - R - R) * random::rand();
        let y = R + (l - R - R) * random::rand();
        expect.push([x, y, R]);
    }
    assert_eq!(system.balls["cue"].xyz(), expect[6]);
    assert_eq!(system.balls["1"].xyz(), expect[7]);
}

#[test]
fn is_balls_overlapping_asserts_equal_radii() {
    let mut system = pocket_system();
    assert!(!system.is_balls_overlapping().unwrap());
    system.balls.get_mut("1").unwrap().params.R = 0.05;
    let e = err_of(system.is_balls_overlapping());
    assert_eq!(e.python_name(), "AssertionError");
    assert_eq!(e.message(), "Balls are assumed to be equal radii");
    // a single ball never overlaps with itself
    system.balls.shift_remove("1");
    assert!(!system.is_balls_overlapping().unwrap());
}

#[test]
fn multisystem_active_index_rules_q_o20() {
    let _g = rng_guard();
    let mut a = System::example().unwrap();
    let mut b = System::example().unwrap();
    b.table.height = 0.5;
    a.table.height = 0.7;
    let mut ms = MultiSystem::new();
    assert!(ms.empty());
    assert_eq!(ms.max_index(), -1);
    assert_eq!(
        err_of(ms.active().map(|_| ())).python_name(),
        "AssertionError"
    );

    ms.append(a.clone());
    assert_eq!(ms.active_index, Some(0));
    ms.append(b.clone());
    assert_eq!(ms.active_index, Some(0)); // only the first append sets it
    assert_eq!(ms.len(), 2);
    assert_eq!(ms.max_index(), 1);
    assert_eq!(ms.active().unwrap(), &a);

    // set_active moves the table of the old active system onto the new one
    ms.set_active(1).unwrap();
    assert_eq!(ms.active_index, Some(1));
    assert_eq!(ms.active().unwrap().table.height, 0.7);
    assert_eq!(ms.get(0).unwrap().table.height, 0.7);

    // negative indices: the table is moved to `multisystem[-1]`, then the index
    // becomes `len - 1`
    ms.get_mut(0).unwrap().table.height = 0.1;
    ms.set_active(0).unwrap(); // the table of system 1 (0.7) goes to 0
    assert_eq!(ms.get(0).unwrap().table.height, 0.7);
    ms.get_mut(0).unwrap().table.height = 0.2;
    ms.set_active(-1).unwrap(); // 0.2 goes to multisystem[-1]
    assert_eq!(ms.active_index, Some(1));
    assert_eq!(ms.get(1).unwrap().table.height, 0.2);

    // out of range: IndexError, with the index already stored
    let e = err_of(ms.set_active(5));
    assert_eq!(e.python_name(), "IndexError");
    assert_eq!(ms.active_index, Some(5));
    assert_eq!(err_of(ms.active().map(|_| ())).python_name(), "IndexError");

    // `extend` of nothing on an empty multisystem still activates index 0
    let mut empty = MultiSystem::new();
    empty.extend(Vec::new());
    assert_eq!(empty.active_index, Some(0));
    assert_eq!(
        err_of(empty.active().map(|_| ())).python_name(),
        "IndexError"
    );
    empty.extend(vec![a, b]);
    assert_eq!(empty.len(), 2);

    // without an active system `set_active` just stores the index, and a
    // negative one becomes `len - 1` (`-1` for an empty list)
    let mut ms = MultiSystem::new();
    ms.set_active(-3).unwrap();
    assert_eq!(ms.active_index, Some(-1));

    ms.reset();
    assert_eq!(ms.active_index, None);
    assert!(ms.empty());
    assert_eq!(ms.iter().count(), 0);
    assert_eq!((&ms).into_iter().count(), 0);
}

#[test]
fn multisystem_save_and_load_round_trip() {
    let _g = rng_guard();
    let mut ms = MultiSystem::new();
    ms.append(System::example().unwrap());
    ms.append(System::example().unwrap());
    for ext in ["json", "msgpack"] {
        let path = tmp_path(ext);
        ms.save(&path).unwrap();
        let loaded = MultiSystem::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.multisystem, ms.multisystem);
        // attrs eq includes `active_index`, which is not in the file
        assert_ne!(loaded, ms);
        assert_eq!(loaded.active_index, None);
        let raw = ms.unstructure(SerializeFormat::JSON);
        assert_eq!(
            raw.as_map().unwrap().keys().collect::<Vec<_>>(),
            ["multisystem"]
        );
    }
    // the key is optional (attrs default)
    let m = MultiSystem::structure(&Value::map(), SerializeFormat::JSON).unwrap();
    assert!(m.empty());
}

#[test]
fn quirk_t_is_an_int_when_the_last_event_time_is_an_int() {
    // Q-E1 reaches `System.t`: `_update_history` stores `event.time` itself.
    let mut system = pocket_system();
    assert_eq!(
        system.unstructure(SerializeFormat::JSON).get("t"),
        Some(&Value::Float(0.0))
    );
    system
        ._update_history(null_event(0.0, false).with_int_time())
        .unwrap();
    system
        ._update_history(null_event(0.0, false).with_int_time())
        .unwrap();
    for fmt in [SerializeFormat::JSON, SerializeFormat::MSGPACK] {
        assert_eq!(system.unstructure(fmt).get("t"), Some(&Value::Int(0)));
    }
    let text = json::dumps(&system.unstructure(SerializeFormat::JSON)).unwrap();
    assert!(
        text.contains(
            "\"t\": 0,
"
        ),
        "{text}"
    );
    // a `t` that has moved on, or an event with a float time, is a float
    system.t = 2.0;
    assert_eq!(
        system.unstructure(SerializeFormat::JSON).get("t"),
        Some(&Value::Float(2.0))
    );
    system.t = 0.0;
    system.events.last_mut().unwrap().time_is_int = false;
    assert_eq!(
        system.unstructure(SerializeFormat::JSON).get("t"),
        Some(&Value::Float(0.0))
    );
    // reading gives floats everywhere (cattrs `float(0)`), as upstream
    let back = System::structure(
        &system.unstructure(SerializeFormat::JSON),
        SerializeFormat::JSON,
    )
    .unwrap();
    assert_eq!(back.t, 0.0);
    assert!(!back.events[0].time_is_int);
}

#[test]
fn system_unstructure_layout() {
    let system = pocket_system();
    let raw = system.unstructure(SerializeFormat::JSON);
    let keys: Vec<&String> = raw.as_map().unwrap().keys().collect();
    assert_eq!(keys, ["cue", "table", "balls", "t", "events"]);
}

fn ball_in_state(id: &str, s: i64, rvw: [[f64; 3]; 3]) -> Ball {
    let mut ball = Ball::create(id, None, None, BallParams::default());
    ball.state = BallState::new(rvw, s, 0.0);
    ball
}

#[test]
fn next_transition_per_state_q_cache() {
    let _g = rng_guard();
    let R = BallParams::default().R;
    let at_rest = [[0.5, 0.5, R], [0.0; 3], [0.0; 3]];
    for s in [STATIONARY, POCKETED, AIRBORNE, OFF_TABLE] {
        let ev = _next_transition(&ball_in_state("1", s, at_rest)).unwrap();
        assert_eq!(ev.event_type, EventType::NONE, "{s}");
        assert_eq!(ev.time, f64::INFINITY);
        assert_eq!(ev.ids(), ["dummy"]);
    }
    // spinning
    let spinning = [[0.5, 0.5, R], [0.0; 3], [0.0, 0.0, 10.0]];
    let ev = _next_transition(&ball_in_state("1", SPINNING, spinning)).unwrap();
    assert_eq!(ev.event_type, EventType::SPINNING_STATIONARY);
    assert!(ev.time > 0.0 && ev.time.is_finite());
    assert_eq!(ev.ids(), ["1"]);
    // a ball that rolls: rolling_stationary if the spin dies first, else
    // rolling_spinning (`dtau_spin > dtau_roll`)
    let rolling = [[0.5, 0.5, R], [1.0, 0.0, 0.0], [0.0, 1.0 / R, 0.0]];
    let ev = _next_transition(&ball_in_state("1", ROLLING, rolling)).unwrap();
    assert_eq!(ev.event_type, EventType::ROLLING_STATIONARY);
    let rolling_spin = [[0.5, 0.5, R], [1.0, 0.0, 0.0], [0.0, 1.0 / R, 500.0]];
    let ev = _next_transition(&ball_in_state("1", ROLLING, rolling_spin)).unwrap();
    assert_eq!(ev.event_type, EventType::ROLLING_SPINNING);
    // sliding
    let sliding = [[0.5, 0.5, R], [1.0, 0.0, 0.0], [0.0; 3]];
    let ev = _next_transition(&ball_in_state("1", SLIDING, sliding)).unwrap();
    assert_eq!(ev.event_type, EventType::SLIDING_ROLLING);
    // the time is added to the ball's own time
    let mut b = ball_in_state("1", SLIDING, sliding);
    let t0 = _next_transition(&b).unwrap().time;
    b.state.t = 2.0;
    assert_eq!(_next_transition(&b).unwrap().time, 2.0 + t0);
    // a state that is none of the seven
    let e = err_of(_next_transition(&ball_in_state("1", 9, at_rest)));
    assert_eq!(e.python_name(), "NotImplementedError");
    assert_eq!(e.message(), "Unknown 'ball.state.s=9'");
}

#[test]
fn transition_cache_behavior() {
    let _g = rng_guard();
    // the default holds the null event, `create` does not
    let default = TransitionCache::default();
    assert_eq!(default.transitions.keys().collect::<Vec<_>>(), ["null"]);
    assert_eq!(default.get_next().unwrap().time, f64::INFINITY);
    assert_eq!(_null().len(), 1);

    let mut system = System::example().unwrap();
    let cache = TransitionCache::create(&system).unwrap();
    assert_eq!(cache.transitions.keys().collect::<Vec<_>>(), ["cue", "1"]);
    assert!(!cache.transitions.contains_key("null"));

    // an empty `create` has nothing to take the minimum of
    system.balls.clear();
    let empty = TransitionCache::create(&system).unwrap();
    let e = err_of(empty.get_next().map(|_| ()));
    assert_eq!(e.python_name(), "ValueError");
    assert_eq!(e.message(), "min() iterable argument is empty");

    // get_next: smallest time, the first of equal times wins
    let mut ties = IndexMap::new();
    let mk = |t: f64| null_event(t, false);
    ties.insert("a".to_string(), mk(2.0));
    ties.insert("b".to_string(), mk(1.0));
    ties.insert("c".to_string(), {
        let mut e = mk(1.0);
        e.agents[0].id = "c".to_string();
        e
    });
    let cache = TransitionCache::new(ties);
    assert_eq!(cache.get_next().unwrap().ids(), ["dummy"]);
    assert_eq!(cache.get_next().unwrap().time, 1.0);
    assert!(std::ptr::eq(
        cache.get_next().unwrap(),
        &cache.transitions["b"]
    ));
    let copy = cache.copy();
    assert_eq!(copy, cache);

    // update: ball agents only, from their *final* state; an existing key
    // keeps its position
    let mut system = System::example().unwrap();
    system.balls.get_mut("cue").unwrap().state.s = SLIDING;
    system.balls.get_mut("cue").unwrap().state.rvw[1] = [1.0, 0.0, 0.0];
    let mut cache = TransitionCache::create(&system).unwrap();
    assert_eq!(
        cache.transitions["cue"].event_type,
        EventType::SLIDING_ROLLING
    );
    let mut moved = system.balls["cue"].clone();
    moved.state.s = STATIONARY;
    let mut agent = Agent::new("cue", AgentType::BALL);
    agent.final_ = Some(Object::Ball(moved));
    let other = Agent::new("8t", AgentType::CIRCULAR_CUSHION_SEGMENT);
    let event = Event::new(EventType::BALL_CIRCULAR_CUSHION, vec![agent, other], 1.0);
    cache.update(&event).unwrap();
    assert_eq!(cache.transitions["cue"].event_type, EventType::NONE);
    assert_eq!(cache.transitions.keys().collect::<Vec<_>>(), ["cue", "1"]);
    assert_eq!(cache.transitions.len(), 2);

    // a ball agent without a final ball is an AssertionError
    let event = Event::new(
        EventType::BALL_CIRCULAR_CUSHION,
        vec![Agent::new("cue", AgentType::BALL)],
        1.0,
    );
    let e = err_of(cache.update(&event));
    assert_eq!(e.python_name(), "AssertionError");
}

#[test]
fn collision_cache_behavior() {
    let mut cache = CollisionCache::create();
    assert_eq!(cache.size(), 0);
    let mut bb = IndexMap::new();
    bb.insert(vec!["1".to_string(), "2".to_string()], 1.0);
    bb.insert(vec!["1".to_string(), "3".to_string()], 2.0);
    bb.insert(vec!["2".to_string(), "3".to_string()], 3.0);
    cache.times.insert(EventType::BALL_BALL, bb);
    let mut lc = IndexMap::new();
    lc.insert(vec!["1".to_string(), "3".to_string()], 4.0); // ball 1, cushion "3"
    lc.insert(vec!["3".to_string(), "1".to_string()], 5.0); // ball 3, cushion "1"
    cache.times.insert(EventType::BALL_LINEAR_CUSHION, lc);
    let mut sb = IndexMap::new();
    sb.insert(vec!["cue_stick".to_string(), "1".to_string()], 6.0);
    sb.insert(vec!["cue_stick".to_string(), "2".to_string()], 7.0);
    cache.times.insert(EventType::STICK_BALL, sb);
    assert_eq!(cache.size(), 7);
    let untouched = cache.copy();

    // a ball-ball event of 1 and 2 removes every pair with 1 or 2 and every
    // cushion time of 1 or 2; stick-ball looks at the ball slot only
    let event = Event::new(
        EventType::BALL_BALL,
        vec![
            Agent::new("1", AgentType::BALL),
            Agent::new("2", AgentType::BALL),
        ],
        1.0,
    );
    assert_eq!(cache._get_invalid_ball_ids(&event).unwrap(), ["1", "2"]);
    cache.invalidate(&event).unwrap();
    assert_eq!(cache.size(), 1);
    assert!(cache.times[&EventType::BALL_BALL].is_empty());
    assert!(
        cache.times.contains_key(&EventType::BALL_BALL),
        "empty types stay"
    );
    let lc = &cache.times[&EventType::BALL_LINEAR_CUSHION];
    assert_eq!(
        lc.keys().collect::<Vec<_>>(),
        [&vec!["3".to_string(), "1".to_string()]]
    );
    assert!(cache.times[&EventType::STICK_BALL].is_empty());
    // the copy did not change
    assert_eq!(untouched.size(), 7);

    // a transition of 3 removes what remains of 3; order of the rest is kept
    let mut again = untouched.copy();
    let t = Event::new(
        EventType::SLIDING_ROLLING,
        vec![Agent::new("3", AgentType::BALL)],
        1.0,
    );
    again.invalidate(&t).unwrap();
    assert_eq!(
        again.times[&EventType::BALL_BALL]
            .keys()
            .collect::<Vec<_>>(),
        [&vec!["1".to_string(), "2".to_string()]]
    );
    assert_eq!(
        again.times[&EventType::BALL_LINEAR_CUSHION]
            .keys()
            .collect::<Vec<_>>(),
        [&vec!["1".to_string(), "3".to_string()]]
    );

    // the none event: KeyError; a short event: IndexError; a short key too
    let e = err_of(again.invalidate(&null_event(0.0, false)));
    assert_eq!(e.python_name(), "KeyError");
    let e = err_of(again.invalidate(&Event::new(EventType::BALL_BALL, vec![], 0.0)));
    assert_eq!(e.python_name(), "IndexError");
    let mut damaged = CollisionCache::create();
    damaged.times.insert(
        EventType::BALL_BALL,
        IndexMap::from([(vec!["1".to_string()], 1.0)]),
    );
    let e = err_of(damaged.invalidate(&Event::new(
        EventType::BALL_BALL,
        vec![
            Agent::new("5", AgentType::BALL),
            Agent::new("6", AgentType::BALL),
        ],
        0.0,
    )));
    assert_eq!(e.python_name(), "IndexError");
}

#[test]
fn collision_cache_json_hook() {
    let mut cache = CollisionCache::create();
    cache.times.insert(
        EventType::BALL_BALL,
        IndexMap::from([
            (vec!["cue".to_string(), "1".to_string()], f64::INFINITY),
            (vec!["1".to_string(), "2".to_string()], 0.5),
        ]),
    );
    cache.times.insert(EventType::STICK_BALL, IndexMap::new());
    let raw = cache.unstructure(SerializeFormat::JSON);
    assert_eq!(
        json::dumps(&raw).unwrap(),
        "{\n  \"times\": {\n    \"ball_ball\": {\n      \"cue|1\": Infinity,\n      \"1|2\": 0.5\n    },\n    \"stick_ball\": {}\n  }\n}"
    );
    let back = CollisionCache::structure(&raw, SerializeFormat::JSON).unwrap();
    assert_eq!(back, cache);

    // ints are accepted as times, a missing "times" is a KeyError
    let text = r#"{"times": {"ball_table": {"a": 3}}}"#;
    let back =
        CollisionCache::structure(&json::loads(text).unwrap(), SerializeFormat::JSON).unwrap();
    assert_eq!(
        back.times[&EventType::BALL_TABLE][&vec!["a".to_string()]],
        3.0
    );
    let e = err_of(CollisionCache::structure(
        &Value::map(),
        SerializeFormat::JSON,
    ));
    assert_eq!(e.python_name(), "KeyError");
    let e = err_of(CollisionCache::structure(
        &json::loads(r#"{"times": {"nope": {}}}"#).unwrap(),
        SerializeFormat::JSON,
    ));
    assert_eq!(e.python_name(), "ValueError");
}

#[test]
fn system_has_energy() {
    let _g = rng_guard();
    let mut system = System::example().unwrap();
    // at rest on the table: no energy; the cue's V0 does not count
    assert!(!_system_has_energy(&system));
    system.cue.V0 = 50.0;
    assert!(!_system_has_energy(&system));
    // moving
    system.balls.get_mut("1").unwrap().state.rvw[1] = [0.1, 0.0, 0.0];
    assert!(_system_has_energy(&system));
    // pocketed and off-table balls are ignored, whatever their height
    system.balls.get_mut("1").unwrap().state.s = POCKETED;
    assert!(!_system_has_energy(&system));
    system.balls.get_mut("1").unwrap().state.s = OFF_TABLE;
    system.balls.get_mut("1").unwrap().state.rvw[0][2] = 5.0;
    assert!(!_system_has_energy(&system));
    // a ball that spins in place has energy
    system.balls.get_mut("1").unwrap().state = BallState::new(
        [[0.5, 0.5, 0.028575], [0.0; 3], [0.0, 0.0, 3.0]],
        SPINNING,
        0.0,
    );
    assert!(_system_has_energy(&system));
    // and one lifted off the surface (potential energy)
    system.balls.get_mut("1").unwrap().state =
        BallState::new([[0.5, 0.5, 0.2], [0.0; 3], [0.0; 3]], AIRBORNE, 0.0);
    assert!(_system_has_energy(&system));
}

#[test]
fn included_events_hold_all_twelve_types() {
    assert_eq!(INCLUDED_EVENTS.len(), 12);
    for t in EventType::ALL {
        assert!(INCLUDED_EVENTS.contains(t), "{t}");
    }
}
