//! Tests of work package C21: the resolver (`physics/resolve/{__init__, resolver, serialize}`,
//! `ball_cushion/__init__`, `transition/__init__`).
//!
//! * Fixtures of the oracle:
//!   `unit/registry/{models, default_resolvers}.json` (every slot, its enum and registry, the fields
//!   of each model with defaults, the two default resolvers),
//!   `serialization/config/` (`resolver_{2d,3d}_default.{yaml,json}`, `resolver_variants/*.yaml`,
//!   `behaviour.json`), `unit/resolve/ball_{linear,circular}_cushion__*.json` (the cushion slot
//!   enums: `make_kiss`, `solve`, `resolve` through the enum, and the `meta.model` map through the
//!   slot `Structure`), `simulation/**` (every event type resolved by `Resolver::resolve` from the
//!   recorded initial states, `meta.engine.resolver` read as JSON), and the files this package adds
//!   under `fixtures/c21/` (`oracle/gen_c21.py`): `display_models.json`, `load_or_reset.json`,
//!   `resolve_errors.json`, `transition.json`, `resolver_default_{2d,3d}.msgpack`.
//! * `tests/physics/resolve/test_resolver.py` of upstream, ported case by case (same names,
//!   snake_case). The rigged strategy of the Python tests cannot be written into an enum slot, so
//!   the height checks run on `_verify_ball_height` itself (what `resolve` calls after the
//!   strategy) and through `Resolver::resolve` with the real transition and pocket strategies;
//!   `test_default_resolvers_match_their_engine_dimensionality` needs the `SimulationEngine` (C22)
//!   and is checked here on the `dim` of every slot.
//! * Unit tests for every quirk of the package (named `quirk_*`).
//!
//! A one-call resolver is class `Unit`, a resolved event of a simulation `Step` (CONTRACT.md 5.6).

#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pooltool::config::paths;
use pooltool::constants::{self, MotionState};
use pooltool::error::{Error, Result};
use pooltool::events::datatypes::{Agent, AgentType, Event, EventType, Object};
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::Table;
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_ball::friction::{
    BallBallFrictionModel, BallBallFrictionStrategy, ball_ball_friction_models,
};
use pooltool::physics::resolve::ball_ball::{BallBallCollisionStrategy, BallBallStrategy};
use pooltool::physics::resolve::ball_cushion::{
    BallCCushionStrategy, BallLCushionStrategy, ball_ccushion_models, ball_lcushion_models,
};
use pooltool::physics::resolve::ball_off_table::{BallOffTableStrategy, ball_off_table_models};
use pooltool::physics::resolve::ball_pocket::{BallPocketStrategy, ball_pocket_models};
use pooltool::physics::resolve::ball_table::{BallTableStrategy, ball_table_models};
use pooltool::physics::resolve::models::{
    BallBallModel, BallCCushionModel, BallLCushionModel, BallOffTableModel, BallPocketModel,
    BallTableModel, BallTransitionModel, StickBallModel,
};
use pooltool::physics::resolve::resolver::{
    _verify_ball_height, Resolver, VERSION, default_resolver, default_resolver_3d,
    resolver_3d_path, resolver_path,
};
use pooltool::physics::resolve::stick_ball::{StickBallStrategy, stick_ball_models};
use pooltool::physics::resolve::transition::{
    BallTransitionStrategy, CanonicalTransition, ball_transition_models,
};
use pooltool::physics::resolve::{
    ball_ball::ball_ball_models, display_models_text, serialize::register_serialize_hooks,
};
use pooltool::serialize::{SerializeFormat, Structure, Value as SValue, from_msgpack};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{
    Case, Value, agrees_given_sensitivity, f64_of, i64_of, load_json, load_table, mat3, run_table,
    str_of, table_failures,
};
use pooltool::testkit::tol::{Tol, check_slice};

type Check = std::result::Result<(), String>;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fresh_dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("pooltool_c21_{}_{tag}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// The fixture JSON as a [`SValue`] tree (the strings `"NaN"`, `"Infinity"` and `"-Infinity"` are
/// floats, as everywhere in the fixtures).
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

/// Is the unstructured value the fixture's JSON (floats by bits, maps with their key order)?
fn value_eq_json(v: &SValue, j: &Value) -> bool {
    match (v, j) {
        (SValue::Null, Value::Null) => true,
        (SValue::Bool(a), Value::Bool(b)) => a == b,
        (SValue::Int(a), Value::Number(n)) => !n.is_f64() && n.as_i64() == Some(*a),
        (SValue::Float(a), Value::Number(n)) => {
            n.is_f64() && n.as_f64().unwrap().to_bits() == a.to_bits()
        }
        (SValue::Str(a), Value::String(b)) => a == b,
        (SValue::List(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| value_eq_json(x, y))
        }
        (SValue::Map(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|((ka, va), (kb, vb))| ka == kb && value_eq_json(va, vb))
        }
        _ => false,
    }
}

fn read_text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn state_of(j: &Value) -> BallState {
    BallState::new(mat3(&j["rvw"]), i64_of(&j["s"]), f64_of(&j["t"]))
}

fn params_of(j: &Value) -> BallParams {
    BallParams::structure(&to_svalue(j), SerializeFormat::JSON).expect("ball params")
}

/// A ball of a fixture: `{id, state, params}`.
fn ball_of(j: &Value) -> Ball {
    let mut ball = Ball::new(str_of(&j["id"]));
    ball.state = state_of(&j["state"]);
    ball.params = params_of(&j["params"]);
    ball
}

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).expect("table name")).expect("table")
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

// ---------------------------------------------------------------------------
// Registry: models.json and default_resolvers.json
// ---------------------------------------------------------------------------

/// What one slot gives the registry test: the slot name, the values of its enum (declaration
/// order), the keys of its registry, and per registry model its class name, and its default
/// strategy as the YAML writes it.
struct SlotData {
    slot: &'static str,
    enum_values: Vec<String>,
    registry: Vec<String>,
    models: Vec<(String, String, SValue)>,
}

macro_rules! slot_data {
    ($slot:literal, $Model:ty, $registry:expr, $Strategy:ty) => {{
        let models = $registry
            .iter()
            .map(|m| {
                let s = <$Strategy>::default_for(*m);
                let dbg = format!("{s:?}");
                let inner = dbg.split_once('(').expect("variant").1;
                let class: String = inner
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                (
                    m.value().to_string(),
                    class,
                    s.unstructure(SerializeFormat::YAML),
                )
            })
            .collect();
        SlotData {
            slot: $slot,
            enum_values: <$Model>::ALL
                .iter()
                .map(|m| m.value().to_string())
                .collect(),
            registry: $registry.iter().map(|m| m.value().to_string()).collect(),
            models,
        }
    }};
}

fn all_slots() -> Vec<SlotData> {
    vec![
        slot_data!(
            "ball_ball",
            BallBallModel,
            ball_ball_models(),
            BallBallStrategy
        ),
        slot_data!(
            "ball_linear_cushion",
            BallLCushionModel,
            ball_lcushion_models(),
            BallLCushionStrategy
        ),
        slot_data!(
            "ball_circular_cushion",
            BallCCushionModel,
            ball_ccushion_models(),
            BallCCushionStrategy
        ),
        slot_data!(
            "ball_pocket",
            BallPocketModel,
            ball_pocket_models(),
            BallPocketStrategy
        ),
        slot_data!(
            "stick_ball",
            StickBallModel,
            stick_ball_models(),
            StickBallStrategy
        ),
        slot_data!(
            "ball_table",
            BallTableModel,
            ball_table_models(),
            BallTableStrategy
        ),
        slot_data!(
            "ball_off_table",
            BallOffTableModel,
            ball_off_table_models(),
            BallOffTableStrategy
        ),
        slot_data!(
            "transition",
            BallTransitionModel,
            ball_transition_models(),
            BallTransitionStrategy
        ),
        slot_data!(
            "ball_ball_friction",
            BallBallFrictionModel,
            ball_ball_friction_models(),
            BallBallFrictionStrategy
        ),
    ]
}

#[test]
fn registry_models_match_the_fixture() {
    let fixture = load_json("unit/registry/models.json");
    let slots = all_slots();
    assert_eq!(
        fixture.as_object().unwrap().len(),
        slots.len(),
        "slots of the fixture"
    );
    for data in &slots {
        let fx = &fixture[data.slot];
        let fx_enum: Vec<&str> = fx["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(data.enum_values, fx_enum, "{}: enum values", data.slot);
        let fx_models = fx["models"].as_object().unwrap();
        let fx_keys: Vec<&String> = fx_models.keys().collect();
        assert_eq!(
            data.registry.iter().collect::<Vec<_>>(),
            fx_keys,
            "{}: registry order",
            data.slot
        );
        for (model, class, value) in &data.models {
            let fx_model = &fx_models[model];
            assert_eq!(
                class,
                fx_model["class"].as_str().unwrap(),
                "{}/{model}: class",
                data.slot
            );
            let fields = fx_model["fields"].as_array().unwrap();
            let SValue::Map(map) = value else {
                panic!("{}/{model}: not a map", data.slot)
            };
            let names: Vec<&str> = map.keys().map(String::as_str).collect();
            let fx_names: Vec<&str> = fields.iter().map(|f| f["name"].as_str().unwrap()).collect();
            assert_eq!(
                names, fx_names,
                "{}/{model}: field names and order",
                data.slot
            );
            for f in fields {
                let name = f["name"].as_str().unwrap();
                assert!(
                    value_eq_json(&map[name], &f["default"]),
                    "{}/{model}.{name}: {:?} vs {}",
                    data.slot,
                    map[name],
                    f["default"]
                );
            }
        }
    }
}

#[test]
fn default_resolvers_match_the_fixture() {
    let fixture = load_json("unit/registry/default_resolvers.json");
    for (key, resolver) in [("2d", default_resolver()), ("3d", default_resolver_3d())] {
        let value = resolver.unstructure(SerializeFormat::JSON);
        assert!(
            value_eq_json(&value, &fixture[key]),
            "default resolver {key}: {value:?} vs {}",
            fixture[key]
        );
        assert_eq!(resolver.version, Some(14));
    }
    assert_eq!(VERSION, 14);
}

/// `dim` of every slot of the default resolvers, for `SimulationEngine`'s validation (C22 runs the
/// engine; the slots that skip the check are ball-table and ball-off-table).
fn slot_dims(r: &Resolver) -> Vec<(&'static str, Dim)> {
    vec![
        ("ball_ball", r.ball_ball.dim()),
        ("ball_linear_cushion", r.ball_linear_cushion.dim()),
        ("ball_circular_cushion", r.ball_circular_cushion.dim()),
        ("ball_pocket", r.ball_pocket.dim()),
        ("stick_ball", r.stick_ball.dim()),
        ("transition", r.transition.dim()),
    ]
}

#[test]
fn test_default_resolvers_match_their_engine_dimensionality() {
    for (resolver, wanted) in [
        (default_resolver(), Dim::TWO),
        (default_resolver_3d(), Dim::THREE),
    ] {
        for (slot, dim) in slot_dims(&resolver) {
            assert!(
                dim == wanted || dim == Dim::BOTH,
                "{slot}: dim {dim:?} not usable by a {wanted:?} engine"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Resolver files: bytes, variants, behaviour
// ---------------------------------------------------------------------------

fn config_fixture(rel: &str) -> PathBuf {
    pooltool::testkit::fixtures::path(&format!("serialization/config/{rel}"))
}

#[test]
fn default_resolver_yaml_is_byte_identical() {
    // CONTRACT.md 4.4: the text is fixed
    for (name, resolver) in [("2d", default_resolver()), ("3d", default_resolver_3d())] {
        let dir = fresh_dir("yaml");
        let path = dir.join("resolver.yaml");
        resolver.save(&path).unwrap();
        let expected =
            std::fs::read(config_fixture(&format!("resolver_{name}_default.yaml"))).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            expected,
            "resolver_{name}_default.yaml"
        );

        let loaded =
            Resolver::load(config_fixture(&format!("resolver_{name}_default.yaml"))).unwrap();
        assert_eq!(loaded, resolver);
    }
}

#[test]
fn default_resolver_json_is_byte_identical() {
    for (name, resolver) in [("2d", default_resolver()), ("3d", default_resolver_3d())] {
        let dir = fresh_dir("json");
        let path = dir.join("resolver.json");
        resolver.save(&path).unwrap();
        let expected =
            std::fs::read(config_fixture(&format!("resolver_{name}_default.json"))).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            expected,
            "resolver_{name}_default.json"
        );
        assert_eq!(Resolver::load(&path).unwrap(), resolver);
    }
}

#[test]
fn resolver_variants_round_trip_and_differ_in_one_slot() {
    let dir = config_fixture("resolver_variants");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".yaml"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 21, "variant files");
    let tmp = fresh_dir("variants");
    for name in &names {
        let slot = name.split("__").next().unwrap();
        let base = if name.ends_with("__3d.yaml") {
            default_resolver_3d()
        } else {
            default_resolver()
        };
        let path = dir.join(name);
        let resolver = Resolver::load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));

        // written back, the file is the same
        let out = tmp.join(name);
        resolver.save(&out).unwrap();
        assert_eq!(read_text(&out), read_text(&path), "{name}: round trip");

        // only the named slot differs from the default
        let (SValue::Map(got), SValue::Map(base)) = (
            resolver.unstructure(SerializeFormat::YAML),
            base.unstructure(SerializeFormat::YAML),
        ) else {
            panic!("maps")
        };
        // the Stronge and the restitution variants set the parameter on both cushion slots
        let cushions = ["ball_linear_cushion", "ball_circular_cushion"];
        for (key, value) in &base {
            if key == slot {
                assert_ne!(&got[key], value, "{name}: {key} should differ");
            } else if cushions.contains(&slot) && cushions.contains(&key.as_str()) {
                // the other cushion slot may follow
            } else {
                assert_eq!(&got[key], value, "{name}: {key} should not differ");
            }
        }
    }
}

#[test]
fn behaviour_json_scenarios() {
    // upstream's `behaviour.json`: missing, malformed, old version, current
    let fixture = load_json("serialization/config/behaviour.json");
    for scenario in fixture["resolver"].as_array().unwrap() {
        let name = scenario["scenario"].as_str().unwrap();
        let dir = fresh_dir("behaviour");
        let path = dir.join("resolver.yaml");
        if let Some(before) = scenario["before"].as_str() {
            std::fs::write(&path, before).unwrap();
        }
        let resolver = Resolver::_load_or_reset(&path, default_resolver).unwrap();
        assert_eq!(
            resolver.version,
            scenario["result_version"].as_i64(),
            "{name}: version"
        );
        assert!(
            value_eq_json(
                &resolver.unstructure(SerializeFormat::JSON),
                &scenario["result"]
            ),
            "{name}: result"
        );
        assert_eq!(
            read_text(&path),
            scenario["after_file"].as_str().unwrap(),
            "{name}: file after"
        );
        let dump = dir.join(".resolver.yaml");
        match scenario["dump_file"].as_str() {
            Some(text) => assert_eq!(read_text(&dump), text, "{name}: dump"),
            None => assert!(!dump.exists(), "{name}: no dump expected"),
        }
    }
}

#[test]
fn load_or_reset_matches_the_oracle() {
    let fixture = load_json("c21/load_or_reset.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(
        cases.len() as i64,
        fixture["meta"]["n_cases"].as_i64().unwrap()
    );
    let mut failures = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let dir = fresh_dir(name);
        let path = dir.join("resolver.yaml");
        let before = case["before"].as_str().unwrap();
        std::fs::write(&path, before).unwrap();
        let got = Resolver::_load_or_reset(&path, default_resolver);
        let mut problems = Vec::new();
        match (&got, case.get("error").and_then(Value::as_str)) {
            (Ok(r), None) => {
                let expected: SValue =
                    pooltool::compat::json::loads(case["result"].as_str().unwrap()).unwrap();
                if r.unstructure(SerializeFormat::JSON) != expected {
                    problems.push("result differs".to_string());
                }
                if Some(r.version) != Some(case["result_version"].as_i64()) {
                    problems.push(format!("version {:?}", r.version));
                }
            }
            (Err(e), Some("TypeError")) if e.python_name() == "TypeError" => {}
            // the YAML reader's own errors: the class names of PyYAML are not part of the port
            (Err(_), Some("ParserError" | "ConstructorError")) => {}
            (got, want) => problems.push(format!("got {got:?}, wanted error {want:?}")),
        }
        let after = read_text(&path);
        if after != case["after_file"].as_str().unwrap() {
            problems.push("file after differs".into());
        }
        let dump = dir.join(".resolver.yaml");
        match case["dump_file"].as_str() {
            Some(text) => {
                if !dump.exists() || read_text(&dump) != text {
                    problems.push("dump differs".into());
                }
            }
            None => {
                if dump.exists() {
                    problems.push("unexpected dump".into());
                }
            }
        }
        if !problems.is_empty() {
            failures.push(format!("{name}: {}", problems.join(", ")));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn quirk_q_y15_missing_model_key_resets_the_file() {
    // The inventory says a slot without `model` raises a `KeyError` out of the handler; the oracle
    // shows cattrs wraps it, so the file is moved and the default written.
    let dir = fresh_dir("q_y15");
    let path = dir.join("resolver.yaml");
    let good = read_text(&config_fixture("resolver_2d_default.yaml"));
    let broken = good.replacen(
        "  model: canonical\n  dim: both\nstick_ball",
        "  dim: both\nstick_ball",
        1,
    );
    assert_ne!(broken, good);
    std::fs::write(&path, &broken).unwrap();
    let resolver = Resolver::_load_or_reset(&path, default_resolver).unwrap();
    assert_eq!(resolver, default_resolver());
    assert_eq!(read_text(&dir.join(".resolver.yaml")), broken);
    assert_eq!(read_text(&path), good);
}

#[test]
fn quirk_scalar_at_the_top_level_escapes_the_handler() {
    // `'version' in o` runs before cattrs' per-field handlers: TypeError, file untouched.
    for text in ["5\n", "true\n", "1.5\n", ""] {
        let dir = fresh_dir("scalar");
        let path = dir.join("resolver.yaml");
        std::fs::write(&path, text).unwrap();
        let err = Resolver::_load_or_reset(&path, default_resolver).unwrap_err();
        assert_eq!(err.python_name(), "TypeError", "{text:?}");
        assert_eq!(read_text(&path), text);
        assert!(!dir.join(".resolver.yaml").exists());
    }
    // a string or a list is a ClassValidationError and resets
    for text in ["abc\n", "- 1\n- 2\n", "{}\n"] {
        let dir = fresh_dir("not_a_map");
        let path = dir.join("resolver.yaml");
        std::fs::write(&path, text).unwrap();
        assert_eq!(
            Resolver::_load_or_reset(&path, default_resolver).unwrap(),
            default_resolver(),
            "{text:?}"
        );
        assert_eq!(read_text(&dir.join(".resolver.yaml")), text);
    }
}

#[test]
fn quirk_msgpack_resolver_has_no_model_keys_and_cannot_be_read() {
    let info = load_json("c21/msgpack_load.json");
    assert_eq!(
        info["load_msgpack_error"]["2d"].as_str(),
        Some("StructureHandlerNotFoundError")
    );
    for (name, resolver) in [("2d", default_resolver()), ("3d", default_resolver_3d())] {
        let dir = fresh_dir("msgpack");
        let path = dir.join("resolver.msgpack");
        resolver.save(&path).unwrap();
        let expected = std::fs::read(pooltool::testkit::fixtures::path(&format!(
            "c21/resolver_default_{name}.msgpack"
        )))
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), expected, "{name}: bytes");
        // the maps carry no `model` and no `dim`
        let value = from_msgpack(&path).unwrap();
        let SValue::Map(map) = &value else {
            panic!("map")
        };
        for (key, slot) in map {
            if key == "version" {
                continue;
            }
            let SValue::Map(slot) = slot else {
                panic!("slot map")
            };
            assert!(
                !slot.contains_key("model") && !slot.contains_key("dim"),
                "{key}"
            );
        }
        assert!(Resolver::load(&path).is_err());
    }
}

#[test]
fn resolver_default_writes_and_reloads_in_the_config_dir() {
    pooltool::testkit::isolate_config();
    let _ = std::fs::remove_file(resolver_path());
    let _ = std::fs::remove_file(resolver_3d_path());
    assert_eq!(resolver_path(), paths::physics_dir().join("resolver.yaml"));
    let created = Resolver::default(false).unwrap();
    assert!(resolver_path().exists());
    assert_eq!(Resolver::default(false).unwrap(), created);
    assert_eq!(created, default_resolver());
    let created_3d = Resolver::default(true).unwrap();
    assert!(resolver_3d_path().exists());
    assert_eq!(created_3d, default_resolver_3d());
}

#[test]
fn test_default_3d_resolver_is_written_and_reloaded() {
    let dir = fresh_dir("default3d");
    let path = dir.join("resolver_3d.yaml");

    let created = Resolver::_load_or_reset(&path, default_resolver_3d).unwrap();

    assert!(path.exists());
    assert_eq!(
        Resolver::_load_or_reset(&path, default_resolver_3d).unwrap(),
        created
    );
    assert_eq!(created, default_resolver_3d());
}

#[test]
fn register_serialize_hooks_is_callable() {
    // the hooks are the `Structure` impls; the function only keeps the name
    register_serialize_hooks();
}

// ---------------------------------------------------------------------------
// Slot enums: cushions through the unit/resolve tables
// ---------------------------------------------------------------------------

/// A sensitivity witness (CONTRACT.md 5.6): the case's input and a function that
/// recomputes the stage from a perturbed copy of it.
type Witness<'a> = (&'a Value, &'a dyn Fn(&Value) -> Option<Vec<f64>>);

/// A stage of a model table: name, cushion id returned, class, call.
type Stage<'a> = (
    &'a str,
    Option<&'a str>,
    Tol,
    &'a dyn Fn(&mut Ball) -> Result<()>,
);

/// `witness` is the input of the case and a function that recomputes the stage
/// from a perturbed copy of it (flattened `rvw`): the sensitivity witness of
/// CONTRACT.md 5.6, which accepts a platform difference of a case that shows
/// the same spread under one-ulp changes of its input.
fn cushion_stage(
    row: &Value,
    got: Result<Ball>,
    id: Option<&str>,
    tol: Tol,
    witness: Witness,
) -> Check {
    match (got, row.get("out"), row.get("error")) {
        (Ok(ball), Some(out), None) => {
            let exp_ball = if id.is_some() { &out[0] } else { out };
            if let Some(id) = id {
                assert_eq!(out[1]["id"].as_str(), Some(id));
            }
            state_eq(&ball.state, &exp_ball["state"], tol, "ball").or_else(|m| {
                let got: Vec<f64> = ball.state.rvw.iter().flatten().copied().collect();
                let want: Vec<f64> = mat3(&exp_ball["state"]["rvw"])
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                if agrees_given_sensitivity(witness.0, &got, &want, witness.1) {
                    Ok(())
                } else {
                    Err(m)
                }
            })
        }
        (Err(e), None, Some(name)) if Some(e.python_name()) == name.as_str() => Ok(()),
        (got, out, err) => Err(format!("got {got:?}, expected {out:?} {err:?}")),
    }
}

fn run_cushion_tables(kind: &str) -> usize {
    let dir = pooltool::testkit::fixtures_dir().join("unit/resolve");
    let prefix = format!("ball_{kind}_cushion__");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&prefix) && n.ends_with(".json"))
        .collect();
    names.sort();
    let mut ran = 0;
    let mut failures: Vec<String> = Vec::new();
    for name in names {
        let rel = format!("unit/resolve/{name}");
        let doc = load_json(&rel);
        let t = load_table(&rel);
        let model_map = to_svalue(&t.meta["model"]);
        let model_name = t.meta["model"]["model"].as_str().unwrap().to_string();
        let solve_tol = if model_name.starts_with("stronge") || model_name == "mathavan_2010" {
            Tol::Iter
        } else if model_name == "han_2005" {
            // trigonometric chain of the Han model (CONTRACT.md 5.6)
            Tol::Chain
        } else {
            Tol::Unit
        };

        // the `meta.model` map as pooltool wrote it: structure, then unstructure gives it back
        let linear = (kind == "linear").then(|| {
            let s = BallLCushionStrategy::structure(&model_map, SerializeFormat::JSON).unwrap();
            assert_eq!(
                s.unstructure(SerializeFormat::JSON),
                model_map,
                "{rel}: round trip"
            );
            assert_eq!(s.model().value(), model_name);
            s
        });
        let circular = (kind == "circular").then(|| {
            let s = BallCCushionStrategy::structure(&model_map, SerializeFormat::JSON).unwrap();
            assert_eq!(
                s.unstructure(SerializeFormat::JSON),
                model_map,
                "{rel}: round trip"
            );
            assert_eq!(s.model().value(), model_name);
            s
        });

        if let Some(msg) = table_failures(&t, |case: &Case| {
            let i = &case.input;
            let table = table_named(i["table"].as_str().unwrap());
            let cid = i["cushion"].as_str().unwrap();
            let raw = ball_of(&i["ball"]);
            let row = &doc["cases"][case.index];
            let stage = |f: &dyn Fn(&mut Ball) -> Result<()>| -> Result<Ball> {
                let mut b = raw.copy(false);
                f(&mut b)?;
                Ok(b)
            };
            // the stage recomputed from a perturbed input (sensitivity witness)
            let rerun = |f: &dyn Fn(&mut Ball) -> Result<()>, iv: &Value| -> Option<Vec<f64>> {
                let mut b = ball_of(&iv["ball"]);
                f(&mut b).ok()?;
                Some(b.state.rvw.iter().flatten().copied().collect())
            };
            let stages = |make_kiss: &dyn Fn(&mut Ball) -> Result<()>,
                          solve: &dyn Fn(&mut Ball) -> Result<()>,
                          resolve: &dyn Fn(&mut Ball) -> Result<()>| {
                let list: [Stage; 3] = [
                    ("make_kiss", None, Tol::Iter, make_kiss),
                    ("solve", Some(cid), solve_tol, solve),
                    ("resolve", Some(cid), Tol::Iter, resolve),
                ];
                for (name, id, tol, f) in list {
                    let again = |iv: &Value| rerun(f, iv);
                    cushion_stage(&row[name], stage(f), id, tol, (i, &again))
                        .map_err(|e| format!("{name}: {e}"))?;
                }
                Ok(())
            };
            if let Some(m) = &linear {
                let seg = table.cushion_segments.linear.get(cid).expect("cushion");
                stages(&|b| m.make_kiss(b, seg), &|b| m.solve(b, seg), &|b| {
                    m.resolve(b, seg)
                })
            } else {
                let m = circular.as_ref().unwrap();
                let seg = table.cushion_segments.circular.get(cid).expect("cushion");
                stages(&|b| m.make_kiss(b, seg), &|b| m.solve(b, seg), &|b| {
                    m.resolve(b, seg)
                })
            }
        }) {
            failures.push(msg);
        }
        ran += 1;
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
    ran
}

#[test]
fn linear_cushion_slot_enum_matches_the_unit_tables() {
    assert_eq!(run_cushion_tables("linear"), 12);
}

#[test]
fn circular_cushion_slot_enum_matches_the_unit_tables() {
    assert_eq!(run_cushion_tables("circular"), 12);
}

#[test]
fn cushion_registries_and_defaults() {
    let l: Vec<&str> = ball_lcushion_models().iter().map(|m| m.value()).collect();
    let c: Vec<&str> = ball_ccushion_models().iter().map(|m| m.value()).collect();
    assert_eq!(l, c);
    assert_eq!(
        l,
        [
            "mathavan_2010",
            "han_2005",
            "impulse_frictional_inelastic_2d",
            "impulse_frictional_inelastic_3d",
            "stronge_compliant_2d",
            "stronge_compliant_3d",
            "unrealistic"
        ]
    );
    // the dim of every model (CONTRACT.md 4.1: two, two, two, three, two, three, two)
    let dims = [
        Dim::TWO,
        Dim::TWO,
        Dim::TWO,
        Dim::THREE,
        Dim::TWO,
        Dim::THREE,
        Dim::TWO,
    ];
    for (model, dim) in ball_lcushion_models().iter().zip(dims) {
        let s = BallLCushionStrategy::default_for(*model);
        assert_eq!(s.model(), *model);
        assert_eq!(s.dim(), dim, "{model}");
    }
    for (model, dim) in ball_ccushion_models().iter().zip(dims) {
        let s = BallCCushionStrategy::default_for(*model);
        assert_eq!(s.model(), *model);
        assert_eq!(s.dim(), dim, "{model}");
    }
}

#[test]
fn slot_structure_round_trips_every_model_of_every_unit_table() {
    // every `meta.model` of unit/resolve: ball-ball, cushions, stick-ball, ball-table, off-table, pocket
    let dir = pooltool::testkit::fixtures_dir().join("unit/resolve");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") {
            continue;
        }
        let doc = load_json(&format!("unit/resolve/{name}"));
        let (Some(slot), Some(model)) = (doc["meta"]["slot"].as_str(), doc["meta"].get("model"))
        else {
            continue;
        };
        let m = to_svalue(model);
        let fmt = SerializeFormat::JSON;
        let back = match slot {
            "ball_ball" => BallBallStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "ball_linear_cushion" => BallLCushionStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "ball_circular_cushion" => BallCCushionStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "stick_ball" => StickBallStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "ball_table" => BallTableStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "ball_off_table" => BallOffTableStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "ball_pocket" => BallPocketStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            "transition" => BallTransitionStrategy::structure(&m, fmt)
                .unwrap()
                .unstructure(fmt),
            other => panic!("{name}: slot {other}"),
        };
        assert_eq!(back, m, "{name}");
        seen += 1;
    }
    assert_eq!(seen, 43, "tables with a model");
}

#[test]
fn slot_structure_rejects_what_cattrs_rejects() {
    let fmt = SerializeFormat::YAML;
    let map = |pairs: &[(&str, SValue)]| {
        SValue::Map(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    };
    let s = |x: &str| SValue::Str(x.to_string());
    // missing key, unknown model, a model of another slot
    assert_eq!(
        BallBallStrategy::structure(&map(&[]), fmt)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    assert_eq!(
        BallBallStrategy::structure(&map(&[("model", s("nonexistent"))]), fmt)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    assert_eq!(
        BallBallStrategy::structure(&map(&[("model", s("han_2005"))]), fmt)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    assert_eq!(
        BallTransitionStrategy::structure(&map(&[("model", SValue::Int(5))]), fmt)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    assert_eq!(
        BallLCushionStrategy::structure(&map(&[("model", SValue::List(vec![]))]), fmt)
            .unwrap_err()
            .python_name(),
        "TypeError"
    );
    assert_eq!(
        BallCCushionStrategy::structure(&SValue::Int(5), fmt)
            .unwrap_err()
            .python_name(),
        "TypeError"
    );
    // a value of the wrong type in a field is a ClassValidationError
    let bad = map(&[
        ("model", s("stronge_compliant_2d")),
        ("omega_ratio", s("abc")),
    ]);
    assert_eq!(
        BallLCushionStrategy::structure(&bad, fmt)
            .unwrap_err()
            .python_name(),
        "ClassValidationError"
    );
    // `dim` and `model` in a file are ignored; a missing parameter takes its attrs default
    let ok = map(&[("model", s("stronge_compliant_3d")), ("dim", s("two"))]);
    let strategy = BallLCushionStrategy::structure(&ok, fmt).unwrap();
    assert_eq!(
        strategy,
        BallLCushionStrategy::default_for(BallLCushionModel::STRONGE_COMPLIANT_3D)
    );
    assert_eq!(strategy.dim(), Dim::THREE);
    // the friction slot nested in a ball-ball model
    let friction = map(&[("model", s("average"))]);
    let both = map(&[("model", s("frictionless_elastic"))]);
    assert!(BallBallFrictionStrategy::structure(&friction, fmt).is_ok());
    assert!(BallBallStrategy::structure(&both, fmt).is_ok());
}

// ---------------------------------------------------------------------------
// display_models
// ---------------------------------------------------------------------------

#[test]
fn display_models_matches_the_oracle_text() {
    let fixture = load_json("c21/display_models.json");
    let expected = fixture["text"].as_str().unwrap();
    // the file of each model line is the Rust file of the port: check it exists, then compare
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut text = Vec::new();
    for line in display_models_text().split('\n') {
        if line.starts_with("  ") && !line.starts_with("    ") && line.ends_with(')') {
            let at = line.find(" (").unwrap();
            let file = &line[at + 2..line.len() - 1];
            assert!(
                root.join(file).is_file(),
                "{file} is not a file of the port"
            );
            text.push(format!("{} (FILE)", &line[..at]));
        } else {
            text.push(line.to_string());
        }
    }
    assert_eq!(text.join("\n"), expected);
}

#[test]
fn display_models_lists_the_fields_of_models_json() {
    // the table of fields has one row per registry model with the names of models.json
    let fixture = load_json("unit/registry/models.json");
    let text = display_models_text();
    for (slot, fx) in fixture.as_object().unwrap() {
        if slot == "ball_ball_friction" {
            continue; // quirk Q-Y20: not listed
        }
        for (model, m) in fx["models"].as_object().unwrap() {
            let header = if slot == "transition" {
                "ball_transition".to_string()
            } else {
                slot.clone()
            };
            let section = text.split(&format!("\n{header} models:\n")).nth(1).unwrap();
            let section = section.split("\n\n").next().unwrap_or(section);
            let start = section
                .find(&format!("  {model} ("))
                .unwrap_or_else(|| panic!("{slot}/{model}"));
            let block = &section[start..];
            let block: Vec<&str> = block
                .split('\n')
                .skip(1)
                .take_while(|l| l.starts_with("      - "))
                .collect();
            let names: Vec<&str> = block
                .iter()
                .map(|l| l.trim_start_matches("      - ").split(':').next().unwrap())
                .collect();
            let fx_names: Vec<&str> = m["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["name"].as_str().unwrap())
                .filter(|n| *n != "model")
                .collect();
            assert_eq!(names, fx_names, "{slot}/{model}");
        }
    }
}

// ---------------------------------------------------------------------------
// Transition
// ---------------------------------------------------------------------------

#[test]
fn transition_matches_the_oracle() {
    let t = load_table("c21/transition.json");
    let doc = load_json("c21/transition.json");
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let et = EventType::from_value(str_of(&i["event_type"])).unwrap();
        let mut ball = Ball::new("cue");
        ball.state = state_of(i);
        let got = CanonicalTransition.resolve(&mut ball, et);
        let row = &doc["cases"][case.index];
        match (got, case.out.as_ref(), case.error.as_deref()) {
            (Ok(()), Some(out), None) => state_eq(&ball.state, out, Tol::Exact, "ball"),
            (Err(e), None, Some(name)) if e.python_name() == name => {
                // the state at the moment of the assert: `s` is already the end state
                state_eq(
                    &ball.state,
                    &row["after"],
                    Tol::Exact,
                    "ball after the error",
                )
            }
            (got, out, err) => Err(format!("got {got:?}, expected {out:?} {err:?}")),
        }
    });
}

#[test]
fn transition_registry_and_defaults() {
    assert_eq!(ball_transition_models(), &[BallTransitionModel::CANONICAL]);
    let s = BallTransitionStrategy::default_for(BallTransitionModel::CANONICAL);
    assert_eq!(s, BallTransitionStrategy::default());
    assert_eq!(s.model(), BallTransitionModel::CANONICAL);
    assert_eq!(s.dim(), Dim::BOTH);
    let t = pooltool::physics::resolve::transition::_ball_transition_motion_states;
    assert_eq!(
        t(EventType::SPINNING_STATIONARY).unwrap(),
        (constants::SPINNING, constants::STATIONARY)
    );
    assert_eq!(
        t(EventType::ROLLING_STATIONARY).unwrap(),
        (constants::ROLLING, constants::STATIONARY)
    );
    assert_eq!(
        t(EventType::ROLLING_SPINNING).unwrap(),
        (constants::ROLLING, constants::SPINNING)
    );
    assert_eq!(
        t(EventType::SLIDING_ROLLING).unwrap(),
        (constants::SLIDING, constants::ROLLING)
    );
    assert_eq!(
        t(EventType::BALL_BALL).unwrap_err().python_name(),
        "AssertionError"
    );
}

#[test]
fn quirk_transition_start_state_message() {
    let mut ball = Ball::new("cue");
    ball.state = BallState::new([[0.0; 3]; 3], constants::SLIDING, 0.0);
    let err = CanonicalTransition
        .resolve(&mut ball, EventType::ROLLING_STATIONARY)
        .unwrap_err();
    assert_eq!(
        err,
        Error::Assertion("Start state was 2, expected 3".into())
    );
    // the state is untouched when the start state is wrong
    assert_eq!(ball.state.s, constants::SLIDING);
}

// ---------------------------------------------------------------------------
// Resolver.resolve: dispatch
// ---------------------------------------------------------------------------

fn agent_type_of(j: &Value) -> AgentType {
    AgentType::from_value(str_of(j)).unwrap()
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

/// `msgpack` file -> serde JSON (the fixture helpers work on JSON): ints stay ints, floats floats,
/// non-finite floats are the README's strings.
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

/// Resolve every event of a recorded shot from the recorded initial states and compare the
/// agents' final states and the balls with `states[k]`. Returns the number of events resolved.
fn resolve_shot(path: &Path) -> std::result::Result<usize, String> {
    let raw = from_msgpack(path).map_err(|e| e.to_string())?;
    let doc = svalue_to_json(&raw);
    let resolver = Resolver::structure(
        &to_svalue(&doc["meta"]["engine"]["resolver"]),
        SerializeFormat::JSON,
    )
    .map_err(|e| format!("meta.engine.resolver: {e}"))?;
    let input = raw.get("input").expect("input");
    let mut system = system_from_input(input);
    let ball_order: Vec<&str> = doc["meta"]["ball_order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let events = doc["events"].as_array().unwrap();
    let states = doc["states"].as_array().unwrap();
    let mut n = 0;

    for (k, ev) in events.iter().enumerate() {
        let what =
            |msg: &str| format!("{} event {k} ({}): {msg}", path.display(), ev["event_type"]);
        // put the agents in their recorded initial state
        let mut agents = Vec::new();
        for a in ev["agents"].as_array().unwrap() {
            let id = str_of(&a["id"]);
            let at = agent_type_of(&a["agent_type"]);
            match at {
                AgentType::BALL => {
                    system.balls.get_mut(id).unwrap().state = state_of(&a["initial"]);
                }
                AgentType::CUE => {
                    system.cue = Cue::structure(&to_svalue(&a["initial"]), SerializeFormat::JSON)
                        .map_err(|e| what(&e.to_string()))?;
                }
                AgentType::POCKET => {
                    let pocket = system.table.pockets.get_mut(id).unwrap();
                    pocket.contains = a["initial"]["contains"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_str().unwrap().to_string())
                        .collect();
                }
                _ => {}
            }
            agents.push(Agent::new(id, at));
        }
        let mut event = Event::new(
            EventType::from_value(str_of(&ev["event_type"])).unwrap(),
            agents,
            f64_of(&ev["time"]),
        );
        resolver
            .resolve(&mut system, &mut event)
            .map_err(|e| what(&e.to_string()))?;

        for (agent, fx) in event.agents.iter().zip(ev["agents"].as_array().unwrap()) {
            match agent.agent_type {
                AgentType::BALL => {
                    let Some(Object::Ball(initial)) = &agent.initial else {
                        return Err(what("ball agent without initial"));
                    };
                    state_eq(&initial.state, &fx["initial"], Tol::Exact, "initial")
                        .map_err(|e| what(&e))?;
                    let Some(Object::Ball(fin)) = &agent.final_ else {
                        return Err(what("ball agent without final"));
                    };
                    state_eq(&fin.state, &fx["final"], Tol::Step, "final").map_err(|e| what(&e))?;
                    let idx = ball_order.iter().position(|b| *b == agent.id).unwrap();
                    // `states[k]` is the history entry: its `t` is the event time, which a
                    // transition does not write into the ball (C22's simulate loop does)
                    let ball = &system.balls[&agent.id];
                    let mut exp = states[k][idx].clone();
                    exp["t"] = Value::from(ball.state.t);
                    state_eq(&ball.state, &exp, Tol::Step, "states[k]").map_err(|e| what(&e))?;
                }
                AgentType::POCKET => {
                    let sorted = |it: Vec<String>| {
                        let mut v = it;
                        v.sort();
                        v
                    };
                    let list = |j: &Value| -> Vec<String> {
                        j["contains"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_str().unwrap().to_string())
                            .collect()
                    };
                    let Some(Object::Pocket(initial)) = &agent.initial else {
                        return Err(what("pocket agent without initial"));
                    };
                    let Some(Object::Pocket(fin)) = &agent.final_ else {
                        return Err(what("pocket agent without final"));
                    };
                    if sorted(initial.contains.iter().cloned().collect())
                        != sorted(list(&fx["initial"]))
                        || sorted(fin.contains.iter().cloned().collect())
                            != sorted(list(&fx["final"]))
                    {
                        return Err(what("pocket contents"));
                    }
                }
                AgentType::CUE if agent.initial.is_none() || agent.final_.is_some() => {
                    return Err(what("cue snapshots"));
                }
                _ => {}
            }
        }
        n += 1;
    }
    Ok(n)
}

#[test]
fn resolve_every_event_of_the_simulation_fixtures() {
    let files = simulation_files();
    assert_eq!(files.len(), 194, "simulation shots");
    let mut total = 0;
    let mut failures = Vec::new();
    for path in &files {
        match resolve_shot(path) {
            Ok(n) => total += n,
            Err(e) => failures.push(e),
        }
        if failures.len() >= 10 {
            break;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let index = load_json("simulation/index.json");
    let expected: i64 = index["shots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["n_events"].as_i64().unwrap())
        .sum();
    assert_eq!(total as i64, expected, "events resolved");
}

#[test]
fn resolve_errors_match_the_oracle() {
    let t = load_table("c21/resolve_errors.json");
    run_table(&t, |case: &Case| {
        let i = &case.input;
        let mut shot = System::example().unwrap();
        let agents: Vec<Agent> = i["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| Agent::new(str_of(&a["id"]), agent_type_of(&a["agent_type"])))
            .collect();
        let mut event = Event::new(
            EventType::from_value(str_of(&i["event_type"])).unwrap(),
            agents,
            f64_of(&i["time"]),
        );
        let got = default_resolver().resolve(&mut shot, &mut event);
        match (got, case.out.as_ref(), case.error.as_deref()) {
            (Ok(()), Some(out), None) => {
                let initial: Vec<bool> = event.agents.iter().map(|a| a.initial.is_some()).collect();
                let fin: Vec<bool> = event.agents.iter().map(|a| a.final_.is_some()).collect();
                let exp = |k: &str| -> Vec<bool> {
                    out[k]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_bool().unwrap())
                        .collect()
                };
                if initial == exp("initial_set") && fin == exp("final_set") {
                    Ok(())
                } else {
                    Err(format!("snapshots {initial:?} {fin:?} vs {out}"))
                }
            }
            (Err(e), None, Some(name)) if e.python_name() == name => Ok(()),
            (got, out, err) => Err(format!("got {got:?}, expected {out:?} {err:?}")),
        }
    });
}

#[test]
fn quirk_collisions_set_the_time_transitions_do_not() {
    // BALL_TABLE sets `state.t = event.time`; a transition leaves `t` alone
    let mut shot = System::example().unwrap();
    let ball = shot.balls.get_mut("cue").unwrap();
    ball.state = BallState::new(
        [[0.5, 0.5, ball.params.R], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
        constants::ROLLING,
        0.25,
    );
    let mut event = Event::new(
        EventType::ROLLING_STATIONARY,
        vec![Agent::new("cue", AgentType::BALL)],
        7.0,
    );
    default_resolver().resolve(&mut shot, &mut event).unwrap();
    assert_eq!(shot.balls["cue"].state.t, 0.25);
    assert_eq!(shot.balls["cue"].state.s, constants::STATIONARY);

    // the pocket event: the ball is pocketed at the pocket center, `t` is the event time
    let pocket = shot.table.pockets.keys().next().unwrap().clone();
    let mut event = Event::new(
        EventType::BALL_POCKET,
        vec![
            Agent::new("cue", AgentType::BALL),
            Agent::new(&pocket, AgentType::POCKET),
        ],
        9.5,
    );
    default_resolver().resolve(&mut shot, &mut event).unwrap();
    assert_eq!(shot.balls["cue"].state.t, 9.5);
    assert_eq!(shot.balls["cue"].state.s, constants::POCKETED);
    assert!(shot.table.pockets[&pocket].contains.contains("cue"));
    // the snapshots: initial of both, final of both (ball and pocket only)
    assert!(
        event
            .agents
            .iter()
            .all(|a| a.initial.is_some() && a.final_.is_some())
    );
}

#[test]
fn quirk_none_event_only_records_initial_states() {
    let mut shot = System::example().unwrap();
    let before = shot.clone();
    let mut event = Event::new(
        EventType::NONE,
        vec![Agent::new("cue", AgentType::BALL)],
        3.0,
    );
    default_resolver().resolve(&mut shot, &mut event).unwrap();
    assert!(event.agents[0].initial.is_some());
    assert!(event.agents[0].final_.is_none());
    assert_eq!(shot, before);
}

#[test]
fn quirk_ball_ball_event_with_one_ball_twice_is_refused() {
    // Python hands the one object to the strategy twice; two `&mut` to one ball cannot be written.
    // The detector never makes such an event (deviation of the port, in the handoff).
    let mut shot = System::example().unwrap();
    let mut event = Event::new(
        EventType::BALL_BALL,
        vec![
            Agent::new("cue", AgentType::BALL),
            Agent::new("cue", AgentType::BALL),
        ],
        0.0,
    );
    let err = default_resolver()
        .resolve(&mut shot, &mut event)
        .unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
}

#[test]
fn quirk_resolve_reports_the_key_error_before_the_index_error() {
    let mut shot = System::example().unwrap();
    // `ids[0]` is looked up before `ids[1]` is read
    let mut event = Event::new(
        EventType::BALL_BALL,
        vec![Agent::new("cue", AgentType::BALL)],
        0.0,
    );
    assert_eq!(
        default_resolver()
            .resolve(&mut shot, &mut event)
            .unwrap_err()
            .python_name(),
        "IndexError"
    );
    // the initial snapshot of an unknown ball agent fails first
    let mut event = Event::new(
        EventType::BALL_BALL,
        vec![Agent::new("nope", AgentType::BALL)],
        0.0,
    );
    assert_eq!(
        default_resolver()
            .resolve(&mut shot, &mut event)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
}

// ---------------------------------------------------------------------------
// The height check (tests/physics/resolve/test_resolver.py)
// ---------------------------------------------------------------------------

const ON_TABLE_STATES: [MotionState; 4] = [
    constants::STATIONARY,
    constants::SPINNING,
    constants::SLIDING,
    constants::ROLLING,
];

fn with_cue_ball_at(z: f64, s: MotionState) -> (System, Event) {
    let mut shot = System::example().unwrap();
    let ball = shot.balls.get_mut("cue").unwrap();
    ball.state.rvw[0][2] = z;
    ball.state.s = s;
    let cushion = shot
        .table
        .cushion_segments
        .linear
        .keys()
        .next()
        .unwrap()
        .clone();
    let event = Event::new(
        EventType::BALL_LINEAR_CUSHION,
        vec![
            Agent::new("cue", AgentType::BALL),
            Agent::new(&cushion, AgentType::LINEAR_CUSHION_SEGMENT),
        ],
        0.0,
    );
    (shot, event)
}

/// The check `resolve` runs after the strategy, for a ball that the strategy left at height `z` in
/// state `s` (what the rigged cushion model of the Python tests plants).
fn resolve_rigged(z: f64, s: MotionState) -> Result<()> {
    let (shot, event) = with_cue_ball_at(z, s);
    _verify_ball_height(&shot.balls["cue"], &event)
}

fn cue_R() -> f64 {
    System::example().unwrap().balls["cue"].params.R
}

#[test]
fn test_resolve_allows_ball_at_exact_table_height() {
    let R = cue_R();
    for s in ON_TABLE_STATES.into_iter().chain([constants::AIRBORNE]) {
        resolve_rigged(R, s).unwrap();
        let (shot, _) = with_cue_ball_at(R, s);
        assert_eq!(shot.balls["cue"].state.rvw[0][2], R);
    }
}

#[test]
fn test_resolve_rejects_underground_ball() {
    let R = cue_R();
    for s in ON_TABLE_STATES.into_iter().chain([constants::AIRBORNE]) {
        for deficit in [1e-16, 0.01] {
            let err = resolve_rigged(R - deficit, s).unwrap_err();
            assert_eq!(err.python_name(), "SimulateError");
            assert!(err.message().contains("underground"), "{err}");
        }
    }
}

#[test]
fn test_resolve_rejects_floating_on_table_ball() {
    let R = cue_R();
    for s in ON_TABLE_STATES {
        for excess in [1e-16, 0.05] {
            let err = resolve_rigged(R + excess, s).unwrap_err();
            assert_eq!(err.python_name(), "SimulateError");
            assert!(err.message().contains("floating"), "{err}");
            assert!(
                err.message().contains(constants::state_name(s).unwrap()),
                "{err}"
            );
        }
    }
}

#[test]
fn test_resolve_allows_airborne_ball_above_table() {
    let R = cue_R();
    resolve_rigged(R + 0.05, constants::AIRBORNE).unwrap();
}

#[test]
fn test_resolve_allows_pocketed_ball_below_table() {
    resolve_rigged(-0.1, constants::POCKETED).unwrap();
    resolve_rigged(-0.1, constants::OFF_TABLE).unwrap();
}

/// The same checks through `Resolver::resolve` with a real strategy: a transition leaves the ball
/// at its height, so a ball set at `z` and the start state of the transition arrives at the end
/// state at `z`.
fn resolve_transition(event_type: EventType, start: MotionState, z: f64) -> Result<System> {
    let (mut shot, _) = with_cue_ball_at(z, start);
    shot.balls.get_mut("cue").unwrap().state.rvw[1] = [0.0; 3];
    shot.balls.get_mut("cue").unwrap().state.rvw[2] = [0.0; 3];
    let mut event = Event::new(event_type, vec![Agent::new("cue", AgentType::BALL)], 1.0);
    default_resolver().resolve(&mut shot, &mut event)?;
    Ok(shot)
}

#[test]
fn test_resolve_through_a_transition_checks_the_height() {
    let R = cue_R();
    let transitions = [
        (
            EventType::ROLLING_STATIONARY,
            constants::ROLLING,
            constants::STATIONARY,
        ),
        (
            EventType::ROLLING_SPINNING,
            constants::ROLLING,
            constants::SPINNING,
        ),
        (
            EventType::SLIDING_ROLLING,
            constants::SLIDING,
            constants::ROLLING,
        ),
    ];
    for (et, start, end) in transitions {
        let shot = resolve_transition(et, start, R).unwrap();
        assert_eq!(shot.balls["cue"].state.s, end);
        assert_eq!(shot.balls["cue"].state.rvw[0][2], R);
        for deficit in [1e-16, 0.01] {
            let err = resolve_transition(et, start, R - deficit).unwrap_err();
            assert_eq!(err.python_name(), "SimulateError");
            assert!(err.message().contains("underground"));
        }
        for excess in [1e-16, 0.05] {
            let err = resolve_transition(et, start, R + excess).unwrap_err();
            assert_eq!(err.python_name(), "SimulateError");
            assert!(err.message().contains("floating"));
        }
    }
}

#[test]
fn test_resolve_through_a_pocket_event_allows_a_ball_below_the_table() {
    let mut shot = System::example().unwrap();
    let pocket = shot.table.pockets.keys().next().unwrap().clone();
    let mut event = Event::new(
        EventType::BALL_POCKET,
        vec![
            Agent::new("cue", AgentType::BALL),
            Agent::new(&pocket, AgentType::POCKET),
        ],
        0.0,
    );
    default_resolver().resolve(&mut shot, &mut event).unwrap();
    assert_eq!(
        shot.balls["cue"].state.rvw[0][2],
        -shot.table.pockets[&pocket].depth
    );
}

#[test]
fn quirk_nan_height_passes_the_check() {
    // `z < R` and `z > R` are both false for NaN
    resolve_rigged(f64::NAN, constants::ROLLING).unwrap();
}

#[test]
fn quirk_floating_check_names_the_state_with_the_dict_value() {
    let R = cue_R();
    let err = resolve_rigged(R + 0.05, constants::SLIDING).unwrap_err();
    assert!(
        err.message().starts_with("Ball 'cue' is floating (z="),
        "{err}"
    );
    assert!(
        err.message()
            .contains("despite motion state 'sliding' after resolving"),
        "{err}"
    );
    let err = resolve_rigged(R - 0.01, constants::ROLLING).unwrap_err();
    assert!(
        err.message().starts_with("Ball 'cue' is underground (z="),
        "{err}"
    );
}

#[test]
fn resolver_is_send_and_sync() {
    // CONTRACT.md 2.12: the GUI simulates on a worker thread
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Resolver>();
}

#[test]
fn quirk_the_dump_of_an_earlier_reset_is_overwritten() {
    // `shutil.move(path, dump_path)` replaces an existing `.resolver.yaml`
    let dir = fresh_dir("dump_overwrite");
    let path = dir.join("resolver.yaml");
    let dump = dir.join(".resolver.yaml");
    std::fs::write(&dump, "old dump\n").unwrap();
    std::fs::write(&path, "ball_ball:\n  model: nonexistent\nversion: 14\n").unwrap();
    Resolver::_load_or_reset(&path, default_resolver).unwrap();
    assert_eq!(
        read_text(&dump),
        "ball_ball:\n  model: nonexistent\nversion: 14\n"
    );
    // a second reset over the same dump (an old version this time)
    let mut old = default_resolver();
    old.version = Some(13);
    old.save(&path).unwrap();
    let old_text = read_text(&path);
    Resolver::_load_or_reset(&path, default_resolver).unwrap();
    assert_eq!(read_text(&dump), old_text);
    assert_eq!(Resolver::load(&path).unwrap(), default_resolver());
}

#[test]
fn quirk_a_resolver_of_another_dimensionality_is_kept_as_it_is() {
    // `Resolver.default(is_3d=False)` keeps a 2D file even if someone put 3D strategies in it:
    // only the version decides, never the dimensionality (the engine validates `dim` later)
    let dir = fresh_dir("keep_3d");
    let path = dir.join("resolver.yaml");
    default_resolver_3d().save(&path).unwrap();
    let got = Resolver::_load_or_reset(&path, default_resolver).unwrap();
    assert_eq!(got, default_resolver_3d());
    assert!(!dir.join(".resolver.yaml").exists());
}
