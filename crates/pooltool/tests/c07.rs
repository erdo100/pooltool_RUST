//! Tests of work package C07: ball params, ballsets, ball datatypes and `NullObject`.
//!
//! * Fixtures of the oracle: `unit/objects/params_and_specs.json` (prebuilt
//!   params, defaults per game, validation), `unit/objects/ballsets.json`,
//!   `unit/objects/system_methods.json` (`Ball.set_ballset`),
//!   `serialization/objects/ball_params.*` and `ball_with_history.*` (files,
//!   read and written back byte for byte) and `fixtures/c07/*.json`, written by
//!   `oracle/gen_c07.py` (error messages, the numpy random stream, capacities,
//!   equality and the files of many more shapes of history and ball).
//! * `tests/objects/ball/test_datatypes.py` of upstream, ported case by case
//!   (same names, snake_case). A frozen-instance check (`FrozenInstanceError`)
//!   has no counterpart: `BallOrientation` and `BallParams` are plain `Copy`
//!   values, and `test_ball_params` / `test_ball_orientation` keep what remains.
//! * Unit tests for every quirk of the package.
//!
//! The numpy random stream is process-global (as in Python), so every test that
//! can draw from it holds `rng_guard()`.

#![allow(non_snake_case)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use pooltool::compat::IndexMap;
use pooltool::constants::{POCKETED, STATIONARY};
use pooltool::error::{Error, Result};
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::{
    _null_rvw, Ball, BallHistory, BallOrientation, BallState,
};
use pooltool::objects::ball::params::{BallParams, PrebuiltBallParams};
use pooltool::objects::ball::sets::{BallSet, ballsets, get_ballset, get_ballset_names};
use pooltool::objects::datatypes::NullObject;
use pooltool::ptmath::compat::random;
use pooltool::serialize::{SerializeFormat, Structure, Value, conversion};
use pooltool::testkit::fixtures::{self, load_json};
use pooltool::testkit::tol::Tol;
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

static RNG: Mutex<()> = Mutex::new(());

/// Held by every test that draws from (or seeds) the numpy legacy stream.
fn rng_guard() -> MutexGuard<'static, ()> {
    RNG.lock().unwrap_or_else(|e| e.into_inner())
}

fn same(a: f64, b: f64) -> bool {
    Tol::Exact.accepts(a, b)
}

fn same_slice(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(*x, *y))
}

fn f(v: &J) -> f64 {
    fixtures::f64_of(v)
}

fn floats(v: &J) -> Vec<f64> {
    fixtures::f64s(v)
}

fn rvw_of(v: &J) -> [[f64; 3]; 3] {
    fixtures::mat3(v)
}

fn state_of(v: &J) -> BallState {
    BallState::new(rvw_of(&v["rvw"]), v["s"].as_i64().expect("s"), f(&v["t"]))
}

fn states_of(v: &J) -> Vec<BallState> {
    v.as_array().expect("states").iter().map(state_of).collect()
}

fn history_of(v: &J) -> BallHistory {
    BallHistory::from_states(&states_of(v)).expect("fixture states are nondecreasing")
}

fn states_eq(a: &BallState, expected: &J) -> bool {
    let e = state_of(expected);
    a.s == e.s
        && same(a.t, e.t)
        && a.rvw
            .iter()
            .flatten()
            .zip(e.rvw.iter().flatten())
            .all(|(x, y)| same(*x, *y))
}

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).expect("hex"))
        .collect()
}

/// The fixture JSON as a [`Value`] tree for `Structure::structure`: the strings
/// `"NaN"`, `"Infinity"` and `"-Infinity"` (README: non-finite floats) are floats.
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

fn tmp_path(ext: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("pooltool_c07_{}_{n}.{ext}", std::process::id()))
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

/// `conversion.structure_from(path, T)` of some bytes.
fn read_bytes<T: Structure>(bytes: &[u8], ext: &str) -> Result<T> {
    let path = tmp_path(ext);
    std::fs::write(&path, bytes).expect("write");
    let result = conversion().structure_from::<T>(&path, None);
    let _ = std::fs::remove_file(&path);
    result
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

/// One case of a `fixtures/c07` table (the generic loader drops `message`).
struct Row {
    index: usize,
    input: J,
    out: Option<J>,
    error: Option<String>,
    message: Option<String>,
}

fn rows(name: &str) -> Vec<Row> {
    let rel = format!("c07/{name}.json");
    let doc = load_json(&rel);
    let cases = doc["cases"].as_array().expect("cases");
    assert!(!cases.is_empty(), "{rel}: no cases");
    assert_eq!(
        doc["meta"]["n_cases"].as_u64().unwrap() as usize,
        cases.len(),
        "{rel}"
    );
    cases
        .iter()
        .enumerate()
        .map(|(index, c)| Row {
            index,
            input: c["in"].clone(),
            out: c.get("out").cloned(),
            error: c.get("error").and_then(|e| e.as_str()).map(str::to_owned),
            message: c.get("message").and_then(|e| e.as_str()).map(str::to_owned),
        })
        .collect()
}

/// Run a check on every row; fail with the first mismatches.
#[track_caller]
fn run(name: &str, check: impl Fn(&Row) -> std::result::Result<(), String>) {
    let all = rows(name);
    let mut failures = Vec::new();
    for row in &all {
        if let Err(msg) = check(row) {
            failures.push(format!("  case {} ({}): {msg}", row.index, row.input));
        }
    }
    if !failures.is_empty() {
        let n = failures.len();
        failures.truncate(8);
        panic!(
            "c07/{name}: {n} of {} cases failed\n{}",
            all.len(),
            failures.join("\n")
        );
    }
}

/// An outcome against a row: an error matches by Python class (and by message
/// when `with_message`), a value through `check_out`.
fn outcome<T>(
    row: &Row,
    result: Result<T>,
    with_message: bool,
    check_out: impl FnOnce(&T, &J) -> std::result::Result<(), String>,
) -> std::result::Result<(), String> {
    match (result, &row.out, &row.error) {
        (Ok(v), Some(out), None) => check_out(&v, out),
        (Err(e), None, Some(name)) => {
            if e.python_name() != name {
                return Err(format!(
                    "raised {} ({e:?}), expected {name}",
                    e.python_name()
                ));
            }
            if with_message && Some(e.message()) != row.message.as_deref() {
                return Err(format!(
                    "message {:?}, expected {:?}",
                    e.message(),
                    row.message
                ));
            }
            Ok(())
        }
        (Ok(_), None, Some(name)) => Err(format!("returned, expected {name}")),
        (Err(e), Some(_), _) => Err(format!(
            "raised {} ({e:?}), expected a result",
            e.python_name()
        )),
        _ => Err("malformed case".into()),
    }
}

fn check_params(p: &BallParams, out: &J) -> std::result::Result<(), String> {
    let pairs = [
        ("m", p.m),
        ("R", p.R),
        ("u_s", p.u_s),
        ("u_r", p.u_r),
        ("u_sp_proportionality", p.u_sp_proportionality),
        ("u_b", p.u_b),
        ("e_b", p.e_b),
        ("e_t", p.e_t),
        ("e_c", p.e_c),
        ("f_c", p.f_c),
        ("g", p.g),
        ("u_sp", p.u_sp()),
    ];
    for (name, value) in pairs {
        if !same(value, f(&out[name])) {
            return Err(format!("{name}: got {value:e}, expected {}", out[name]));
        }
    }
    Ok(())
}

fn check_orientation(o: &BallOrientation, out: &J) -> std::result::Result<(), String> {
    if !same_slice(&o.pos, &floats(&out["pos"])) {
        return Err(format!("pos {:?} vs {}", o.pos, out["pos"]));
    }
    if !same_slice(&o.sphere, &floats(&out["sphere"])) {
        return Err(format!("sphere {:?} vs {}", o.sphere, out["sphere"]));
    }
    Ok(())
}

fn check_history(h: &BallHistory, out: &J) -> std::result::Result<(), String> {
    if h.len() != out["len"].as_u64().unwrap() as usize {
        return Err(format!("len {} vs {}", h.len(), out["len"]));
    }
    if h.capacity() != out["capacity"].as_u64().unwrap() as usize {
        return Err(format!("capacity {} vs {}", h.capacity(), out["capacity"]));
    }
    let rvws: Vec<[[f64; 3]; 3]> = out["rvws"].as_array().unwrap().iter().map(rvw_of).collect();
    for (i, (a, b)) in h.rvws().iter().zip(&rvws).enumerate() {
        if !a
            .iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(x, y)| same(*x, *y))
        {
            return Err(format!("rvws[{i}] differs"));
        }
    }
    if !same_slice(h.ss(), &floats(&out["ss"])) {
        return Err("ss differ".into());
    }
    if !same_slice(h.ts(), &floats(&out["ts"])) {
        return Err("ts differ".into());
    }
    Ok(())
}

fn params_from_kwargs(kwargs: &J) -> BallParams {
    let mut p = BallParams::default();
    for (name, value) in kwargs.as_object().expect("kwargs") {
        let x = f(value);
        match name.as_str() {
            "m" => p.m = x,
            "R" => p.R = x,
            "u_s" => p.u_s = x,
            "u_r" => p.u_r = x,
            "u_sp_proportionality" => p.u_sp_proportionality = x,
            "u_b" => p.u_b = x,
            "e_b" => p.e_b = x,
            "e_t" => p.e_t = x,
            "e_c" => p.e_c = x,
            "f_c" => p.f_c = x,
            "g" => p.g = x,
            other => panic!("unknown BallParams field {other}"),
        }
    }
    p
}

// ---------------------------------------------------------------------------
// Fixtures of the other generators
// ---------------------------------------------------------------------------

#[test]
fn prebuilt_ball_params_match_the_oracle() {
    let doc = load_json("unit/objects/params_and_specs.json");
    let prebuilt = doc["ball_params_prebuilt"].as_object().unwrap();
    assert_eq!(prebuilt.len(), PrebuiltBallParams::ALL.len());
    for name in PrebuiltBallParams::ALL {
        let expected = &prebuilt[name.value()];
        let p = BallParams::prebuilt(*name);
        check_params(&p, expected).unwrap_or_else(|e| panic!("{name}: {e}"));
        // `prebuilt` is also what `PrebuiltBallParams` structures to
        let v = name.unstructure(SerializeFormat::JSON);
        assert_eq!(
            PrebuiltBallParams::structure(&v, SerializeFormat::JSON).unwrap(),
            *name
        );
    }
}

#[test]
fn default_ball_params_per_game_match_the_oracle() {
    let doc = load_json("unit/objects/params_and_specs.json");
    let by_game = doc["ball_params_default_by_game"].as_object().unwrap();
    assert_eq!(by_game.len(), GameType::ALL.len());
    for game in GameType::ALL {
        let p = BallParams::default_for(*game);
        check_params(&p, &by_game[game.value()]).unwrap_or_else(|e| panic!("{game}: {e}"));
    }
    // `BallParams()` is the pool preset
    assert_eq!(
        BallParams::default(),
        BallParams::default_for(GameType::EIGHTBALL)
    );
}

#[test]
fn ball_params_validation_matches_the_oracle() {
    let doc = load_json("unit/objects/params_and_specs.json");
    let cases = doc["ball_params_validation"].as_array().unwrap();
    assert_eq!(cases.len(), 20);
    for case in cases {
        let field = case["field"].as_str().unwrap();
        let value = f(&case["value"]);
        let kwargs = serde_json::json!({ field: case["value"].clone() });
        let params = params_from_kwargs(&kwargs);
        assert_eq!(
            params.validate().is_ok(),
            case["valid"].as_bool().unwrap(),
            "{field}={value:e}"
        );
    }
}

#[test]
fn ballsets_match_the_oracle() {
    let _g = rng_guard();
    let doc = load_json("unit/objects/ballsets.json");
    let expected = doc.as_object().unwrap();
    assert_eq!(
        get_ballset_names(),
        expected.keys().cloned().collect::<Vec<_>>(),
        "names, in the (sorted) order of the oracle"
    );
    for (name, e) in expected {
        let ballset = get_ballset(name).unwrap();
        assert_eq!(ballset.name, *name);
        let model_ids: Vec<String> = e["model_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        assert_eq!(ballset.ids(), model_ids, "{name}: ids");

        let conversion_map = ballset._conversion_dict().unwrap();
        let expected_map = e["conversion"].as_object().unwrap();
        assert_eq!(
            conversion_map.len(),
            expected_map.len(),
            "{name}: conversion"
        );
        for (k, v) in expected_map {
            assert_eq!(
                conversion_map.get(k).map(String::as_str),
                v.as_str(),
                "{name}: {k}"
            );
        }
        // key order of the file is kept
        assert_eq!(
            conversion_map.keys().collect::<Vec<_>>(),
            expected_map.keys().collect::<Vec<_>>(),
            "{name}: conversion order"
        );

        for (id, file) in e["ball_paths"].as_object().unwrap() {
            let path = ballset.ball_path(id).unwrap();
            assert_eq!(
                path.file_name().unwrap().to_str().unwrap(),
                file.as_str().unwrap()
            );
            assert_eq!(path.parent().unwrap(), ballset.path());
            assert!(path.exists(), "{}", path.display());
        }
    }
}

#[test]
fn set_ballset_of_the_oracle_never_fails() {
    let _g = rng_guard();
    let doc = load_json("unit/objects/system_methods.json");
    let op = doc["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "Ball.set_ballset")
        .expect("Ball.set_ballset in system_methods.json");
    let cases = op["cases"].as_array().unwrap();
    assert!(cases.len() >= 20);
    for case in cases {
        assert_eq!(case["out"], "ok", "{case}");
        let ballset = get_ballset(case["ballset"].as_str().unwrap()).unwrap();
        let mut ball = Ball::dummy(case["ball_id"].as_str().unwrap());
        assert!(ball.ballset.is_none());
        ball.set_ballset(ballset.clone());
        assert_eq!(ball.ballset, Some(ballset));
    }
}

#[test]
fn ball_params_files_round_trip() {
    let expected = BallParams::default();
    for ext in ["json", "msgpack", "yaml"] {
        let p = fixtures::path(&format!("serialization/objects/ball_params.{ext}"));
        let original = std::fs::read(&p).unwrap();
        let params: BallParams = conversion().structure_from(&p, None).unwrap();
        assert_eq!(params, expected, "{ext}");
        assert_eq!(file_bytes(&params, ext), original, "{ext}: bytes written");
    }
}

#[test]
fn ball_with_history_files_round_trip() {
    let _g = rng_guard();
    let mut balls = Vec::new();
    for ext in ["json", "msgpack"] {
        let p = fixtures::path(&format!("serialization/objects/ball_with_history.{ext}"));
        let original = std::fs::read(&p).unwrap();
        let ball: Ball = conversion().structure_from(&p, None).unwrap();
        assert_eq!(file_bytes(&ball, ext), original, "{ext}: bytes written");
        balls.push(ball);
    }
    let ball = &balls[0];
    assert_eq!(ball.id, "cue");
    assert_eq!(ball.state.s, POCKETED);
    assert_eq!(ball.ballset, Some(get_ballset("pooltool_pocket").unwrap()));
    assert!(ball.history.len() > 2);
    assert!(ball.history_cts.is_empty());
    assert_eq!(
        ball.history.get(-1).unwrap().t,
        ball.history.ts()[ball.history.len() - 1]
    );
    // both formats describe the same ball
    assert_eq!(balls[0], balls[1]);
    // the continuous history is empty in both, so msgpack wrote nil
    assert_eq!(balls[1].history_cts, BallHistory::default());
}

// ---------------------------------------------------------------------------
// fixtures/c07
// ---------------------------------------------------------------------------

#[test]
fn orientation_random_matches_the_oracle() {
    let _g = rng_guard();
    run("orientation_random", |row| {
        random::seed(row.input["seed"].as_u64().unwrap() as u32);
        let out = row.out.as_ref().unwrap();
        for (i, expected) in out["orientations"].as_array().unwrap().iter().enumerate() {
            let o = BallOrientation::random();
            check_orientation(&o, expected).map_err(|e| format!("draw {i}: {e}"))?;
        }
        let next = random::rand();
        if !same(next, f(&out["next"])) {
            return Err(format!("next draw {next:e} vs {}", out["next"]));
        }
        Ok(())
    });
}

#[test]
fn ball_draws_match_the_oracle() {
    let _g = rng_guard();
    run("ball_draws", |row| {
        random::seed(row.input["seed"].as_u64().unwrap() as u32);
        let mut balls: Vec<Ball> = Vec::new();
        for (k, op) in row.input["ops"].as_array().unwrap().iter().enumerate() {
            let ball = match op.as_str().unwrap() {
                "new" => Ball::new(&format!("b{k}")),
                "create" => Ball::create(
                    &format!("c{k}"),
                    Some([0.5, 1.5]),
                    None,
                    BallParams {
                        m: 0.2,
                        ..BallParams::default()
                    },
                ),
                "dummy" => Ball::dummy("dummy"),
                "structure_minimal" => {
                    let v = to_value(&serde_json::json!({ "id": format!("s{k}") }));
                    Ball::structure(&v, SerializeFormat::JSON).map_err(|e| e.to_string())?
                }
                "structure_full" => {
                    let v = to_value(&serde_json::json!({
                        "id": format!("f{k}"),
                        "initial_orientation": {"pos": [1, 1, 1, 1], "sphere": [0.5, 0.25, 0.125, 0.0625]},
                    }));
                    Ball::structure(&v, SerializeFormat::JSON).map_err(|e| e.to_string())?
                }
                "copy" => balls.last().unwrap().copy(false),
                "copy_drop" => balls.last().unwrap().copy(true),
                other => panic!("unknown op {other}"),
            };
            balls.push(ball);
        }
        let out = row.out.as_ref().unwrap();
        for (i, expected) in out["orientations"].as_array().unwrap().iter().enumerate() {
            check_orientation(&balls[i].initial_orientation, expected)
                .map_err(|e| format!("ball {i}: {e}"))?;
        }
        let next = random::rand();
        if !same(next, f(&out["next"])) {
            return Err(format!("next draw {next:e} vs {}", out["next"]));
        }
        Ok(())
    });
}

#[test]
fn ball_params_match_the_oracle() {
    run("ball_params", |row| {
        let p = params_from_kwargs(&row.input["kwargs"]);
        outcome(row, p.validate().map(|_| p), true, check_params)
    });
}

#[test]
fn ball_params_new_is_the_validating_constructor() {
    run("ball_params", |row| {
        let p = params_from_kwargs(&row.input["kwargs"]);
        let built = BallParams::new(
            p.m,
            p.R,
            p.u_s,
            p.u_r,
            p.u_sp_proportionality,
            p.u_b,
            p.e_b,
            p.e_t,
            p.e_c,
            p.f_c,
            p.g,
        );
        outcome(row, built, true, check_params)
    });
}

#[test]
fn ball_params_structure_matches_the_oracle() {
    run("ball_params_structure", |row| {
        for fmt in SerializeFormat::ALL {
            let v = to_value(&row.input["value"]);
            let result = BallParams::structure(&v, *fmt);
            outcome(row, result, false, check_params).map_err(|e| format!("{fmt}: {e}"))?;
        }
        Ok(())
    });
}

fn add_all(states: &[BallState]) -> (BallHistory, Option<usize>, Option<Error>) {
    let mut h = BallHistory::default();
    for (i, s) in states.iter().enumerate() {
        if let Err(e) = h.add(s) {
            return (h, Some(i), Some(e));
        }
    }
    (h, None, None)
}

#[test]
fn history_add_matches_the_oracle() {
    run("history_add", |row| {
        let states = states_of(&row.input["states"]);
        let (h, error_at, error) = add_all(&states);
        let out = row.out.as_ref().unwrap();
        check_history(&h, &out["history"])?;
        if error_at != out["error_at"].as_u64().map(|x| x as usize) {
            return Err(format!("error_at {error_at:?} vs {}", out["error_at"]));
        }
        if let Some(e) = error
            && (e.python_name() != "AssertionError" || Some(e.message()) != out["message"].as_str())
        {
            return Err(format!("raised {e:?}"));
        }
        Ok(())
    });
}

#[test]
fn history_get_matches_the_oracle() {
    run("history_get", |row| {
        let h = history_of(&row.input["states"]);
        let i = row.input["index"].as_i64().unwrap() as isize;
        outcome(row, h.get(i), true, |s, out| {
            if states_eq(s, out) {
                Ok(())
            } else {
                Err(format!("{s:?} vs {out}"))
            }
        })
    });
}

#[test]
fn history_from_vectorization_matches_the_oracle() {
    run("history_from_vectorization", |row| {
        let rvws: Vec<[[f64; 3]; 3]> = row.input["rvws"]
            .as_array()
            .unwrap()
            .iter()
            .map(rvw_of)
            .collect();
        let ss = floats(&row.input["ss"]);
        let ts = floats(&row.input["ts"]);
        let result = BallHistory::from_vectorization(Some((&rvws, &ss, &ts)));
        outcome(row, result, true, |h, out| {
            check_history(h, out)?;
            for (i, (s, e)) in h.iter().zip(out["states"].as_array().unwrap()).enumerate() {
                if !states_eq(&s, e) {
                    return Err(format!("state {i}: {s:?} vs {e}"));
                }
            }
            if h.copy().capacity() as u64 != out["copy_capacity"].as_u64().unwrap() {
                return Err("capacity of the copy".into());
            }
            let mut h = h.clone();
            let last_t = h.ts().last().copied().unwrap_or(0.0);
            h.add(&BallState::new([[0.0; 3]; 3], 3, last_t + 1.0))
                .map_err(|e| e.to_string())?;
            if h.capacity() as u64 != out["capacity_after_add"].as_u64().unwrap() {
                return Err(format!("capacity after add {}", h.capacity()));
            }
            if h.len() as u64 != out["len_after_add"].as_u64().unwrap() {
                return Err("len after add".into());
            }
            Ok(())
        })
    });
}

#[test]
fn history_eq_matches_the_oracle() {
    run("history_eq", |row| {
        let a = history_of(&row.input["a"]);
        let b = history_of(&row.input["b"]);
        let expected = row.out.as_ref().unwrap().as_bool().unwrap();
        if (a == b) != expected || (b == a) != expected {
            return Err(format!("== is {}, expected {expected}", a == b));
        }
        Ok(())
    });
}

#[test]
fn ball_state_eq_matches_the_oracle() {
    run("ball_state_eq", |row| {
        let a = state_of(&row.input["a"]);
        let b = state_of(&row.input["b"]);
        let expected = row.out.as_ref().unwrap().as_bool().unwrap();
        if (a == b) != expected {
            return Err(format!("== is {}, expected {expected}", a == b));
        }
        Ok(())
    });
}

#[test]
fn history_files_match_the_oracle() {
    run("history_files", |row| {
        let h = history_of(&row.input["states"]);
        let out = row.out.as_ref().unwrap();
        for ext in ["json", "yaml", "msgpack"] {
            let expected: Vec<u8> = if ext == "msgpack" {
                unhex(out[ext].as_str().unwrap())
            } else {
                out[ext].as_str().unwrap().as_bytes().to_vec()
            };
            let written = file_bytes(&h, ext);
            if written != expected {
                return Err(format!("{ext}: {}", first_diff(&written, &expected)));
            }
            // reading the Python file gives the history back
            let back: BallHistory =
                read_bytes(&expected, ext).map_err(|e| format!("{ext}: {e:?}"))?;
            if back != h {
                return Err(format!("{ext}: history read back differs"));
            }
        }
        Ok(())
    });
}

fn ball_from_description(d: &J) -> Ball {
    random::seed(d["seed"].as_u64().unwrap() as u32);
    let ballset = d["ballset"].as_str().map(|n| get_ballset(n).unwrap());
    let xy = d["xy"].as_array().map(|a| [f(&a[0]), f(&a[1])]);
    let params = params_from_kwargs(&d["params"]);
    let mut ball = Ball::create(d["id"].as_str().unwrap(), xy, ballset, params);
    if !d["state"].is_null() {
        ball.state = state_of(&d["state"]);
    }
    for s in states_of(&d["states"]) {
        ball.history.add(&s).unwrap();
    }
    for s in states_of(&d["states_cts"]) {
        ball.history_cts.add(&s).unwrap();
    }
    ball
}

#[test]
fn ball_files_match_the_oracle() {
    let _g = rng_guard();
    run("ball_files", |row| {
        let ball = ball_from_description(&row.input);
        let out = row.out.as_ref().unwrap();
        check_orientation(&ball.initial_orientation, &out["orientation"])?;
        for ext in ["json", "msgpack"] {
            let expected: Vec<u8> = if ext == "msgpack" {
                unhex(out[ext].as_str().unwrap())
            } else {
                out[ext].as_str().unwrap().as_bytes().to_vec()
            };
            let written = file_bytes(&ball, ext);
            if written != expected {
                return Err(format!("{ext}: {}", first_diff(&written, &expected)));
            }
            let back: Ball = read_bytes(&expected, ext).map_err(|e| format!("{ext}: {e:?}"))?;
            if back != ball {
                return Err(format!("{ext}: ball read back differs"));
            }
        }
        Ok(())
    });
}

#[test]
fn null_object_matches_the_oracle() {
    run("null_object", |row| {
        let obj = match row.input["id"].as_str() {
            None => NullObject::default(),
            Some(id) => NullObject::new(id),
        };
        let out = row.out.as_ref().unwrap();
        if obj.id != out["id"].as_str().unwrap()
            || obj.copy().id != out["copy_id"].as_str().unwrap()
        {
            return Err("id".into());
        }
        for ext in ["json", "yaml", "msgpack"] {
            let expected: Vec<u8> = if ext == "msgpack" {
                unhex(out[ext].as_str().unwrap())
            } else {
                out[ext].as_str().unwrap().as_bytes().to_vec()
            };
            let written = file_bytes(&obj, ext);
            if written != expected {
                return Err(format!("{ext}: {}", first_diff(&written, &expected)));
            }
            let back: NullObject =
                read_bytes(&expected, ext).map_err(|e| format!("{ext}: {e:?}"))?;
            if back != obj {
                return Err(format!("{ext}: read back differs"));
            }
        }
        let empty = NullObject::structure(&Value::map(), SerializeFormat::JSON).unwrap();
        if empty.id != out["structured_empty"].as_str().unwrap() {
            return Err("structuring {}".into());
        }
        Ok(())
    });
}

#[test]
fn ballset_matches_the_oracle() {
    let _g = rng_guard();
    run("ballset", |row| {
        let ballset = get_ballset(row.input["ballset"].as_str().unwrap()).unwrap();
        match row.input["id"].as_str() {
            None => {
                let out = row.out.as_ref().unwrap();
                let ids: Vec<String> = out["ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap().to_string())
                    .collect();
                if ballset.ids() != ids {
                    return Err(format!("ids {:?}", ballset.ids()));
                }
                let map = ballset._conversion_dict().map_err(|e| e.to_string())?;
                let expected: IndexMap<String, String> = out["conversion"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                    .collect();
                if map != expected {
                    return Err("conversion map".into());
                }
                Ok(())
            }
            Some(id) => {
                // Both calls succeed or fail together, with the same message.
                let model = ballset._ensure_valid(id);
                let path = ballset.ball_path(id);
                outcome(row, model, true, |m, out| {
                    if m != out["model_id"].as_str().unwrap() {
                        return Err(format!("model id {m}"));
                    }
                    let file = path.as_ref().map_err(|e| e.to_string())?;
                    if file.file_name().unwrap().to_str().unwrap()
                        != out["ball_path"].as_str().unwrap()
                    {
                        return Err(format!("ball_path {}", file.display()));
                    }
                    Ok(())
                })?;
                if let (Err(a), true) = (&path, row.error.is_some())
                    && Some(a.message()) != row.message.as_deref()
                {
                    return Err(format!("ball_path message {:?}", a.message()));
                }
                Ok(())
            }
        }
    });
}

#[test]
fn ballset_lookup_matches_the_oracle() {
    let _g = rng_guard();
    run("ballset_lookup", |row| {
        let name = row.input["name"].as_str();
        match row.input["call"].as_str().unwrap() {
            "get_ballset" => outcome(row, get_ballset(name.unwrap()), true, |b, out| {
                (b.name == out.as_str().unwrap())
                    .then_some(())
                    .ok_or_else(|| b.name.clone())
            }),
            "BallSet" => outcome(row, BallSet::new(name.unwrap()), false, |b, out| {
                (b.name == out.as_str().unwrap())
                    .then_some(())
                    .ok_or_else(|| b.name.clone())
            }),
            "get_ballset_names" => {
                let expected: Vec<String> = row
                    .out
                    .as_ref()
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap().to_string())
                    .collect();
                (get_ballset_names() == expected)
                    .then_some(())
                    .ok_or_else(|| "names".to_string())
            }
            other => panic!("unknown call {other}"),
        }
    });
}

// ---------------------------------------------------------------------------
// tests/objects/ball/test_datatypes.py
// ---------------------------------------------------------------------------

#[test]
fn test__null_rvw() {
    // Assert unique array for multiple calls
    let mut rvw = _null_rvw();
    rvw[0] = [1.0, 1.0, 1.0];
    let rvw2 = _null_rvw();
    assert_ne!(rvw, rvw2);
    assert!(rvw2[0].iter().all(|x| x.is_nan()));
    assert_eq!(rvw2[1], [0.0; 3]);
    assert_eq!(rvw2[2], [0.0; 3]);
}

#[test]
fn test_ball_orientation() {
    let _g = rng_guard();
    // Frozen: a plain Copy value; a copy equals the original and changes to
    // the copy do not reach it.
    let orientation = BallOrientation::random();
    let other = orientation.copy();
    assert_eq!(other, orientation);
    let changed = BallOrientation {
        pos: [0.0; 4],
        ..other
    };
    assert_ne!(changed, orientation);
    assert_eq!(orientation.pos, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn test_ball_state_default() {
    let ball = BallState::default();
    assert_eq!(ball.s, STATIONARY);
    assert_eq!(ball.t, 0.0);
    let null = _null_rvw();
    assert!(
        ball.rvw
            .iter()
            .flatten()
            .zip(null.iter().flatten())
            .all(|(a, b)| same(*a, *b))
    );
}

#[test]
fn test_ball_state_copy() {
    let mut state = BallState::default();
    let other = state.copy();

    // The states are equal but they are different objects
    assert!(!std::ptr::eq(&state, &other));
    assert_eq!(state, other);

    state.rvw[0] = [1.0, 1.0, 1.0];

    // After modifying original they are no longer equal
    assert_ne!(state, other);
}

#[test]
fn test_ball_history_empty() {
    let empty_history = BallHistory::default();
    assert_eq!(empty_history.len(), 0);
    assert!(empty_history.empty());
    assert!(empty_history.is_empty());
}

#[test]
fn test_ball_history_empty_serialization() {
    // Test that an empty BallHistory can be serialized and deserialized.
    let empty_history = BallHistory::default();

    // Test both JSON and MSGPACK formats
    for fmt in [SerializeFormat::JSON, SerializeFormat::MSGPACK] {
        let serialized = conversion().unstructure(&empty_history, fmt);
        let deserialized: BallHistory = conversion().structure(&serialized, fmt).unwrap();

        // Verify both are empty
        assert!(deserialized.empty());
        assert_eq!(empty_history, deserialized);
    }
    // msgpack writes nil, JSON writes {"states": []}
    assert_eq!(
        conversion().unstructure(&empty_history, SerializeFormat::MSGPACK),
        Value::Null
    );
    let json = conversion().unstructure(&empty_history, SerializeFormat::JSON);
    assert_eq!(json.get("states"), Some(&Value::List(vec![])));
}

#[test]
fn test_ball_history_equality() {
    // BallHistory contains BallState, which uses a special __eq__ that handles
    // numpy arrays.
    let mut state1 = BallState::default();
    state1.rvw[0] = [1.0, 1.0, 1.0];

    let mut state2 = BallState::default();
    state2.rvw[0] = [2.0, 2.0, 2.0];

    let history1 = BallHistory::from_states(&[state1]).unwrap();
    let history2 = BallHistory::from_states(&[state2]).unwrap();

    assert_eq!(history1, history1);
    assert_eq!(history2, history2);
    assert_ne!(history1, history2);
}

#[test]
fn test_ball_history_vectorize() {
    let mut history = BallHistory::default();

    // Empty history raises ValueError
    let err = history.vectorize().unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(err.message().contains("History is empty"));

    // Append same state 10 times
    let mut state = BallState::default();
    state.rvw[0] = [1.0, 1.0, 1.0];
    for _ in 0..10 {
        history.add(&state).unwrap();
    }

    let (rvws, motion_states, t) = history.vectorize().unwrap();

    assert_eq!(rvws, vec![state.rvw; 10]);
    assert_eq!(motion_states, vec![0.0; 10]);
    assert_eq!(t, vec![0.0; 10]);

    // Round trip
    let (r, s, ts) = history.vectorize().unwrap();
    let back = BallHistory::from_vectorization(Some((&r, &s, &ts))).unwrap();
    assert_eq!(back, history);
}

#[test]
fn test_ball_history_from_vectorization_rejects_decreasing_times() {
    let rvws = vec![[[0.0; 3]; 3]; 3];
    let ss = vec![0.0; 3];
    let ts = vec![0.0, 2.0, 1.0];

    let err = BallHistory::from_vectorization(Some((&rvws, &ss, &ts))).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(err.message().contains("nondecreasing"));
}

#[test]
fn test_ball_history_copy() {
    // Create a history of 10 states
    let mut history = BallHistory::default();
    let mut state = BallState::default();
    state.rvw[0] = [1.0, 1.0, 1.0];
    for _ in 0..10 {
        history.add(&state).unwrap();
    }

    // Create a copy of history
    let copy = history.copy();

    // Copy equals original
    assert_eq!(copy, history);

    // Modifying original does not modify copy
    history.ts_mut()[0] = 100.0;
    history.rvws_mut()[0][0] = [0.0, 0.0, 0.0];
    assert_ne!(copy, history);
}

#[test]
fn test_ball_history_add() {
    // Init history
    let mut history = BallHistory::default();
    assert!(history.empty());

    // Make state with t = 1
    let mut state = BallState {
        t: 1.0,
        ..BallState::default()
    };

    // Add state to history
    history.add(&state).unwrap();
    assert!(!history.empty());

    // `add` copies the state's values into the history, so the state can change
    // without the history following
    assert_eq!(history.get(0).unwrap(), state);
    state.t = 2.0;
    assert_ne!(history.get(0).unwrap(), state);

    // You can't add a state with a time less than the last entry
    let mut new_state = state.copy();
    new_state.t = 0.0;
    let err = history.add(&new_state).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
    assert_eq!(history.len(), 1, "a refused state is not added");

    // Making time of state greater than the last entry works
    state.t = 2.0;
    history.add(&state).unwrap();
    assert_eq!(history.len(), 2);
}

#[test]
fn test_ball_history_grows_by_doubling_and_keeps_its_states() {
    let mut history = BallHistory::default();
    assert_eq!(history.capacity(), 0);

    let add = |history: &mut BallHistory, i: usize| {
        let mut state = BallState::default();
        state.rvw[0] = [i as f64, i as f64, i as f64];
        state.t = i as f64;
        history.add(&state).unwrap();
    };

    add(&mut history, 0);
    assert_eq!(history.capacity(), 16);

    for i in 1..16 {
        add(&mut history, i);
    }
    assert_eq!(history.len(), 16);
    assert_eq!(history.capacity(), 16);

    add(&mut history, 16);
    assert_eq!(history.len(), 17);
    assert_eq!(history.capacity(), 32);

    for i in 17..33 {
        add(&mut history, i);
    }
    assert_eq!(history.len(), 33);
    assert_eq!(history.capacity(), 64);

    let arange: Vec<f64> = (0..33).map(|i| i as f64).collect();
    assert_eq!(history.ts(), arange.as_slice());
    let xs: Vec<f64> = history.rvws().iter().map(|rvw| rvw[0][0]).collect();
    assert_eq!(xs, arange);
    assert_eq!(history.get(-1).unwrap().t, 32.0);
    assert_eq!(history.vectorize().unwrap().2.len(), 33);
    assert_eq!(history.copy().len(), 33);
}

#[test]
fn test_ball_params() {
    let params = BallParams::default();

    // Params are frozen: a modified copy is a different value
    let mut changed = params;
    changed.u_r = 4.0;
    assert_ne!(changed, params);
    assert_eq!(params.u_r, 0.01);

    // Partial specification OK
    let other = BallParams {
        m: 0.24,
        ..BallParams::default()
    };
    assert_ne!(params.m, other.m);
    assert_eq!(params.R, other.R);
    assert_eq!(params.u_r, other.u_r);
    assert_eq!(params.u_sp(), other.u_sp());
}

#[test]
fn test_ballset() {
    let _g = rng_guard();
    // Valid ballset
    let ballset1 = get_ballset("pooltool_pocket").unwrap();
    assert!(ballset1.ids().iter().any(|id| id == "cue"));

    let params = BallParams {
        m: 24.0,
        g: 10.8,
        ..BallParams::default()
    };
    let mut ball = Ball::create("cue", Some([4.0, 2.0]), None, params);
    assert!(ball.ballset.is_none());
    ball.set_ballset(ballset1.clone());
    assert_eq!(ball.ballset.as_ref(), Some(&ballset1));

    let ball = Ball::create("cue", Some([4.0, 2.0]), Some(ballset1.clone()), params);
    assert_eq!(ball.ballset.as_ref(), Some(&ballset1));
}

#[test]
fn test_ball_copy() {
    let _g = rng_guard();
    let params = BallParams {
        m: 24.0,
        g: 10.8,
        ..BallParams::default()
    };
    let mut ball = Ball::create("cue", Some([4.0, 2.0]), None, params);
    let copy = ball.copy(false);

    // Ball and copy equate
    assert_eq!(ball, copy);

    // Various changes to ball do not affect copy...

    // Assigning new params does not modify copy
    assert_eq!(ball.params, copy.params);
    ball.params = BallParams {
        m: 42.0,
        ..BallParams::default()
    };
    assert_ne!(ball.params, copy.params);

    // Assigning new orientation does not modify copy
    assert_eq!(ball.initial_orientation, copy.initial_orientation);
    ball.initial_orientation = BallOrientation::random();
    assert_ne!(ball.initial_orientation, copy.initial_orientation);

    // Modifying state does not modify copy
    assert_eq!(ball.state, copy.state);
    ball.state.rvw[0] = [1.0, 1.0, 1.0];
    assert_ne!(ball.state, copy.state);
}

// ---------------------------------------------------------------------------
// Unit tests for the quirks and the Rust shape of the port
// ---------------------------------------------------------------------------

/// Q-O5: the quaternion is divided by the norm of its first three components.
#[test]
fn q_o5_random_orientation_is_not_a_unit_quaternion() {
    let _g = rng_guard();
    random::seed(42);
    let o = BallOrientation::random();
    // np.random.seed(42); 2 * np.random.rand(4) - 1
    let r = [
        0.3745401188473625,
        0.9507143064099162,
        0.7319939418114051,
        0.5986584841970366,
    ];
    let tmp: Vec<f64> = r.iter().map(|x| 2.0 * x - 1.0).collect();
    let norm3 = (tmp[0] * tmp[0] + tmp[1] * tmp[1] + tmp[2] * tmp[2]).sqrt();
    assert_eq!(o.pos, [1.0; 4]);
    for i in 0..4 {
        assert_eq!(o.sphere[i], tmp[i] / norm3);
    }
    let full_norm = o.sphere.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!(full_norm > 1.0, "not unit length: {full_norm}");
}

/// A ball built without an orientation draws four numbers; one built with an
/// orientation (struct literal or `from_fields`) draws none.
#[test]
fn ball_draws_four_numbers_unless_given_an_orientation() {
    let _g = rng_guard();
    random::seed(9);
    let first = random::rand();
    random::seed(9);
    let _ = Ball::new("a");
    random::rand();
    random::seed(9);
    let _ = Ball::new("a");
    let fifth = random::rand();
    random::seed(9);
    for _ in 0..4 {
        random::rand();
    }
    assert_eq!(fifth, random::rand());
    assert_ne!(fifth, first);

    random::seed(9);
    let given = BallOrientation {
        pos: [1.0; 4],
        sphere: [0.0, 1.0, 0.0, 0.0],
    };
    let _ = Ball::from_fields(
        "b",
        BallState::default(),
        BallParams::default(),
        None,
        given,
        BallHistory::default(),
        BallHistory::default(),
    );
    assert_eq!(random::rand(), first, "no draw for an explicit orientation");
}

/// Q-O6: `history[i]` hands out a copy here (a view of the storage in Python).
#[test]
fn q_o6_history_get_is_a_copy() {
    let mut state = BallState::default();
    state.rvw[0] = [1.0, 2.0, 3.0];
    let history = BallHistory::from_states(&[state]).unwrap();
    let mut got = history.get(0).unwrap();
    got.rvw[0] = [9.0; 3];
    assert_eq!(got.rvw[0], [9.0; 3]);
    assert_eq!(history.rvws()[0][0], [1.0, 2.0, 3.0]);
}

/// Q-O7: `set_ballset` validates nothing; the missing model is noticed in
/// `ball_path`.
#[test]
fn q_o7_set_ballset_accepts_an_id_without_a_model() {
    let _g = rng_guard();
    let mut ball = Ball::dummy("zzz");
    let ballset = get_ballset("pooltool_pocket").unwrap();
    ball.set_ballset(ballset.clone());
    assert_eq!(ball.ballset.as_ref(), Some(&ballset));
    let err = ballset.ball_path(&ball.id).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert!(
        err.message()
            .starts_with("Ball ID 'zzz' doesn't match to BallSet: ['1', '10', ")
    );
}

/// Q-O8: the motion states are stored as floats and read back through `int()`
/// (truncation toward zero); the capacity starts at 16 and doubles.
#[test]
fn q_o8_motion_states_are_floats_read_back_as_int() {
    let rvws = vec![[[0.0; 3]; 3]; 4];
    let ss = vec![2.7, -1.5, 3.0, 6.9];
    let ts = vec![0.0; 4];
    let h = BallHistory::from_vectorization(Some((&rvws, &ss, &ts))).unwrap();
    let got: Vec<i64> = h.iter().map(|s| s.s).collect();
    assert_eq!(got, vec![2, -1, 3, 6]);
    assert_eq!(h.ss(), ss.as_slice());
    assert_eq!(h.get(1).unwrap().s, -1);
    assert_eq!(h.capacity(), 4);

    let mut h = BallHistory::default();
    h.add(&BallState::new([[0.0; 3]; 3], POCKETED, 0.0))
        .unwrap();
    assert_eq!(h.ss(), &[4.0]);
}

/// Deviation from Python (see the handoff): a motion state that `int()` cannot
/// convert is refused when the history is built; Python fails when it is read.
#[test]
fn from_vectorization_rejects_motion_states_int_cannot_read() {
    let rvws = vec![[[0.0; 3]; 3]; 1];
    let ts = vec![0.0];
    for bad in [f64::NAN, f64::INFINITY, 1e30] {
        assert!(
            BallHistory::from_vectorization(Some((&rvws, &[bad], &ts))).is_err(),
            "{bad}"
        );
    }
    // arrays of different lengths cannot exist in a Rust history
    let err = BallHistory::from_vectorization(Some((&rvws, &[0.0, 1.0], &ts))).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
}

/// Q-O9: only five parameters are validated.
#[test]
fn q_o9_only_friction_parameters_are_validated() {
    let unvalidated = BallParams {
        m: -1.0,
        R: 0.0,
        e_b: -2.0,
        e_t: -3.0,
        e_c: -4.0,
        g: 0.0,
        ..BallParams::default()
    };
    assert!(unvalidated.validate().is_ok());
    for name in ["u_s", "u_r", "u_sp_proportionality", "u_b", "f_c"] {
        let bad = params_from_kwargs(&serde_json::json!({ name: 0.0 }));
        let err = bad.validate().unwrap_err();
        assert_eq!(err.python_name(), "ValueError");
        assert_eq!(err.message(), format!("{name} must be positive, got 0.0"));
    }
    // NaN passes: `nan <= 0` is false
    assert!(
        params_from_kwargs(&serde_json::json!({"u_s": "NaN"}))
            .validate()
            .is_ok()
    );
}

/// Q-O10: a regular file of the name passes the existence check; the ids are
/// sorted and contain `shadow`; the ballsets are listed by name.
#[test]
fn q_o10_ballset_checks_and_order() {
    let _g = rng_guard();
    let names = get_ballset_names();
    assert_eq!(
        names,
        vec!["billiard", "generic_snooker", "pooltool_pocket"]
    );
    let sets = ballsets();
    assert_eq!(sets.keys().cloned().collect::<Vec<_>>(), names);
    for set in sets.values() {
        let mut sorted = set.ids();
        sorted.sort();
        assert_eq!(set.ids(), sorted);
        assert!(set.ids().iter().any(|id| id == "shadow"));
    }

    // `not exists and not is_dir`: an existing regular file is a valid name
    let root = std::env::temp_dir().join(format!("pooltool_c07_assets_{}", std::process::id()));
    let balls = root.join("models").join("balls");
    std::fs::create_dir_all(balls.join("real")).unwrap();
    std::fs::write(balls.join("plain_file"), b"x").unwrap();
    std::fs::write(balls.join("real").join("1.glb"), b"x").unwrap();
    std::fs::write(balls.join("real").join("2.glb"), b"x").unwrap();
    std::fs::write(balls.join("real").join("2.png"), b"x").unwrap();
    std::fs::write(balls.join("real").join("endsglb"), b"x").unwrap();
    // SAFETY: the variable is read by `assets::root` only; every test that
    // creates a `BallSet` holds the guard, which this test holds too.
    let previous = std::env::var_os(pooltool::assets::ASSETS_ENV);
    unsafe { std::env::set_var(pooltool::assets::ASSETS_ENV, &root) };
    let result = std::panic::catch_unwind(|| {
        assert!(BallSet::new("plain_file").is_ok(), "a file passes (quirk)");
        assert!(BallSet::new("missing").is_err());
        let real = BallSet::new("real").unwrap();
        assert_eq!(real.ids(), vec!["1", "2", "endsglb"], "*glb, stem, sorted");
        assert_eq!(get_ballset_names(), vec!["real"], "only directories");
        assert!(real._conversion_dict().unwrap().is_empty());
    });
    match previous {
        Some(p) => unsafe { std::env::set_var(pooltool::assets::ASSETS_ENV, p) },
        None => unsafe { std::env::remove_var(pooltool::assets::ASSETS_ENV) },
    }
    let _ = std::fs::remove_dir_all(&root);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn ball_xyz_vel_avel_are_the_rows_of_rvw() {
    let _g = rng_guard();
    let mut ball = Ball::dummy("dummy");
    ball.state.rvw = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]];
    assert_eq!(ball.xyz(), [1.0, 2.0, 3.0]);
    assert_eq!(ball.vel(), [4.0, 5.0, 6.0]);
    assert_eq!(ball.avel(), [7.0, 8.0, 9.0]);
}

#[test]
fn ball_create_puts_the_ball_on_the_table() {
    let _g = rng_guard();
    let params = BallParams::default_for(GameType::THREECUSHION);
    let ball = Ball::create("1", Some([0.4, 1.2]), None, params);
    assert_eq!(ball.xyz(), [0.4, 1.2, params.R]);
    let without = Ball::create("1", None, None, params);
    assert!(without.xyz().iter().all(|x| x.is_nan()));
}

#[test]
fn ball_copy_drop_history_and_capacity() {
    let _g = rng_guard();
    let mut ball = Ball::dummy("1");
    for i in 0..20 {
        let s = BallState {
            t: f64::from(i),
            ..BallState::default()
        };
        ball.history.add(&s).unwrap();
    }
    assert_eq!(ball.history.capacity(), 32);
    let copy = ball.copy(false);
    assert_eq!(copy, ball);
    assert_eq!(
        copy.history.capacity(),
        20,
        "copy goes through from_vectorization"
    );
    let dropped = ball.copy(true);
    assert!(dropped.history.is_empty() && dropped.history_cts.is_empty());
    assert_eq!(dropped.id, "1");
    assert_ne!(dropped, ball);
}

#[test]
fn history_debug_is_the_python_repr() {
    let mut h = BallHistory::default();
    assert_eq!(format!("{h:?}"), "BallHistory(len=0)");
    h.add(&BallState::default()).unwrap();
    assert_eq!(format!("{h:?}"), "BallHistory(len=1)");
}

#[test]
fn history_get_index_errors() {
    let h = BallHistory::from_states(&[BallState::default(), BallState::default()]).unwrap();
    assert!(h.get(-2).is_ok() && h.get(1).is_ok());
    for i in [-3, 2, isize::MAX, isize::MIN] {
        let e = h.get(i).unwrap_err();
        assert_eq!(e.python_name(), "IndexError", "{i}");
        assert_eq!(e.message(), "range object index out of range");
    }
}

#[test]
fn ball_structure_errors_are_class_validation_errors() {
    let _g = rng_guard();
    let bad_set = to_value(&serde_json::json!({"id": "x", "ballset": {"name": "nope"}}));
    let e = Ball::structure(&bad_set, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");
    let no_id =
        to_value(&serde_json::json!({"state": {"rvw": [[0, 0, 0], [0, 0, 0], [0, 0, 0]], "s": 0}}));
    let e = Ball::structure(&no_id, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");
    let bad_params = to_value(&serde_json::json!({"id": "x", "params": {"u_s": -1.0}}));
    let e = Ball::structure(&bad_params, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "ClassValidationError");

    // times that decrease are an AssertionError inside the history hook
    let decreasing = to_value(&serde_json::json!({"states": [
        {"rvw": [[0, 0, 0], [0, 0, 0], [0, 0, 0]], "s": 0, "t": 1.0},
        {"rvw": [[0, 0, 0], [0, 0, 0], [0, 0, 0]], "s": 0, "t": 0.5},
    ]}));
    let e = BallHistory::structure(&decreasing, SerializeFormat::JSON).unwrap_err();
    assert_eq!(e.python_name(), "AssertionError");
    let missing = to_value(&serde_json::json!({}));
    assert_eq!(
        BallHistory::structure(&missing, SerializeFormat::JSON)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
}

#[test]
fn ball_state_structure_defaults_and_conversions() {
    // `t` has a default; `s` and `t` convert like int() and float()
    let v = to_value(&serde_json::json!({"rvw": [[1, 2, 3], [4, 5, 6], [7, 8, 9]], "s": 3.0}));
    let s = BallState::structure(&v, SerializeFormat::JSON).unwrap();
    assert_eq!((s.s, s.t), (3, 0.0));
    assert_eq!(s.rvw[2], [7.0, 8.0, 9.0]);
    let bad = to_value(&serde_json::json!({"rvw": [[1, 2, 3], [4, 5, 6]], "s": 0}));
    assert_eq!(
        BallState::structure(&bad, SerializeFormat::JSON)
            .unwrap_err()
            .python_name(),
        "ClassValidationError"
    );
}

#[test]
fn orientation_structure_reads_tuples_not_arrays() {
    let o = BallOrientation {
        pos: [1.0; 4],
        sphere: [0.25, -0.5, 0.75, 1.0],
    };
    for fmt in SerializeFormat::ALL {
        let v = o.unstructure(*fmt);
        // lists in every format (Python tuples), never numpy arrays
        assert!(matches!(v.get("pos"), Some(Value::List(_))), "{fmt}");
        assert_eq!(BallOrientation::structure(&v, *fmt).unwrap(), o);
    }
    let short = to_value(&serde_json::json!({"pos": [1, 1, 1], "sphere": [1, 1, 1, 1]}));
    assert!(BallOrientation::structure(&short, SerializeFormat::JSON).is_err());
}

#[test]
fn ball_keeps_the_declaration_order_of_its_fields() {
    let _g = rng_guard();
    let v = Ball::dummy("x").unstructure(SerializeFormat::JSON);
    let keys: Vec<&String> = v.as_map().unwrap().keys().collect();
    assert_eq!(
        keys,
        vec![
            "id",
            "state",
            "params",
            "ballset",
            "initial_orientation",
            "history",
            "history_cts"
        ]
    );
    let p = BallParams::default().unstructure(SerializeFormat::JSON);
    let keys: Vec<&String> = p.as_map().unwrap().keys().collect();
    assert_eq!(
        keys,
        vec![
            "m",
            "R",
            "u_s",
            "u_r",
            "u_sp_proportionality",
            "u_b",
            "e_b",
            "e_t",
            "e_c",
            "f_c",
            "g"
        ]
    );
}
