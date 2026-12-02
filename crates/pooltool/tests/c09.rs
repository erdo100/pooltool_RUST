//! Tests of work package C09: `objects/cue/datatypes.rs` and `ai/action.rs`.
//!
//! Upstream tests: `tests/objects/cue/test_datatypes.py` (ported case by case
//! below). Fixtures: the cue entries of `fixtures/unit/objects/params_and_specs.json`
//! (written by `oracle/gen_unit_objects.py`), and the cue files that pooltool
//! itself wrote, `fixtures/serialization/objects/cue*.{json,msgpack,yaml}`.
//! The `Display` text (Python `Cue.__repr__` without the address line) has no
//! fixture: its expected text is `str(float)` of the values, written out below.

use std::path::PathBuf;

use pooltool::ai::action::Action;
use pooltool::error::Error;
use pooltool::game::datatypes::GameType;
use pooltool::objects::cue::datatypes::{CUE_MODELS, Cue, CueSpecs, CueState, PrebuiltCueSpecs};
use pooltool::serialize::{
    SerializeFormat, Structure, Value, from_json, from_msgpack, from_yaml, to_json, to_msgpack,
    to_yaml,
};
use pooltool::testkit::fixtures::{f64_of, load_json, path as fixture_path, str_of};

fn specs_of(j: &serde_json::Value) -> CueSpecs {
    CueSpecs {
        brand: str_of(&j["brand"]).to_string(),
        M: f64_of(&j["M"]),
        length: f64_of(&j["length"]),
        tip_radius: f64_of(&j["tip_radius"]),
        shaft_radius_at_tip: f64_of(&j["shaft_radius_at_tip"]),
        shaft_radius_at_butt: f64_of(&j["shaft_radius_at_butt"]),
        end_mass: f64_of(&j["end_mass"]),
    }
}

fn cue_of(j: &serde_json::Value) -> Cue {
    Cue {
        id: str_of(&j["id"]).to_string(),
        V0: f64_of(&j["V0"]),
        phi: f64_of(&j["phi"]),
        theta: f64_of(&j["theta"]),
        a: f64_of(&j["a"]),
        b: f64_of(&j["b"]),
        cue_ball_id: str_of(&j["cue_ball_id"]).to_string(),
        specs: specs_of(&j["specs"]),
        model_name: j["model_name"].as_str().map(|s| s.to_string()),
    }
}

fn game_type_of(key: &str) -> GameType {
    GameType::from_value(key).expect("fixture game type")
}

// ---------------------------------------------------------------------------
// test_datatypes.py
// ---------------------------------------------------------------------------

#[test]
fn test_cue_copy() {
    let mut cue = Cue::default();
    let copy = cue.copy();

    // cue and copy equate
    assert_eq!(cue, copy);
    assert_eq!(cue.specs, copy.specs);

    // Python shares `specs` between the copies (`cue.specs is copy.specs`); the
    // port clones it. Both are frozen in Python, so nothing observable differs.
    // modifying cue doesn't affect copy
    cue.phi += 1.0;
    assert_ne!(cue, copy);
    assert_ne!(cue.phi, copy.phi);
}

#[test]
fn test_cue_specs_construction() {
    // Python: `CueSpecs()` raises TypeError. In Rust every field is required by
    // the struct literal, so the call does not compile; nothing to test at run time.

    // All prebuilt/default methods construct properly
    let _ = CueSpecs::default();
    let _ = CueSpecs::default_for(GameType::SNOOKER);
    let _ = CueSpecs::prebuilt(PrebuiltCueSpecs::POOL_GENERIC);
}

#[test]
fn test_cue_from_game_type() {
    assert_eq!(
        Cue::from_game_type(GameType::EIGHTBALL, None)
            .unwrap()
            .specs,
        CueSpecs::default()
    );
    assert_eq!(
        Cue::from_game_type(GameType::SNOOKER, None).unwrap().specs,
        CueSpecs::default_for(GameType::SNOOKER)
    );

    // ID is passed through
    assert_eq!(
        Cue::from_game_type(GameType::SNOOKER, None).unwrap().id,
        "cue_stick"
    );
    assert_eq!(
        Cue::from_game_type(GameType::SNOOKER, Some("other"))
            .unwrap()
            .id,
        "other"
    );
}

#[test]
fn test_cue_from_game_type_unknown() {
    // Python: `Cue.from_game_type("unknown_game")` raises NotImplementedError.
    // `GameType` is an enum, so an unknown game cannot be passed. The branch
    // is unreachable: every member of GameType has a cue, which is checked here.
    for game_type in GameType::ALL {
        assert!(
            Cue::from_game_type(*game_type, None).is_ok(),
            "{game_type:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Fixtures: params_and_specs.json (cue entries)
// ---------------------------------------------------------------------------

#[test]
fn fixture_cue_specs_prebuilt() {
    let table = load_json("unit/objects/params_and_specs.json");
    let prebuilt = &table["cue_specs_prebuilt"];
    let names = [
        ("pool_generic", PrebuiltCueSpecs::POOL_GENERIC),
        ("snooker_generic", PrebuiltCueSpecs::SNOOKER_GENERIC),
        ("billiard_generic", PrebuiltCueSpecs::BILLIARD_GENERIC),
    ];
    for (key, name) in names {
        assert_eq!(CueSpecs::prebuilt(name), specs_of(&prebuilt[key]), "{key}");
    }
}

#[test]
fn fixture_cue_specs_default_by_game() {
    let table = load_json("unit/objects/params_and_specs.json");
    let defaults = table["cue_specs_default_by_game"].as_object().unwrap();
    assert_eq!(defaults.len(), GameType::ALL.len());
    for (key, value) in defaults {
        let game_type = game_type_of(key);
        assert_eq!(CueSpecs::default_for(game_type), specs_of(value), "{key}");
    }
    // `CueSpecs.default()` is the pool cue, the default of the `specs` field.
    assert_eq!(
        CueSpecs::default(),
        specs_of(&defaults["Eight Ball"]),
        "CueSpecs::default()"
    );
}

#[test]
fn fixture_cue_from_game_type() {
    let table = load_json("unit/objects/params_and_specs.json");
    let cues = table["cue_from_game_type"].as_object().unwrap();
    for (key, value) in cues {
        let expected = cue_of(value);
        let actual = if key == "__Cue.default()__" {
            Cue::default()
        } else {
            Cue::from_game_type(game_type_of(key), None).unwrap()
        };
        assert_eq!(actual, expected, "{key}");
    }
}

#[test]
fn fixture_model_names_match_python() {
    // CUE_MODELS: pool and billiard use "cue", snooker "cue_snooker".
    assert_eq!(CUE_MODELS[&PrebuiltCueSpecs::POOL_GENERIC], "cue");
    assert_eq!(
        CUE_MODELS[&PrebuiltCueSpecs::SNOOKER_GENERIC],
        "cue_snooker"
    );
    assert_eq!(CUE_MODELS[&PrebuiltCueSpecs::BILLIARD_GENERIC], "cue");
}

// ---------------------------------------------------------------------------
// Upstream quirks (CONTRACT.md 12) and state methods
// ---------------------------------------------------------------------------

#[test]
fn quirk_billiard_specs_copied_from_pool() {
    // Upstream: "TODO: These are just copied from the pool cue specs". Only
    // end_mass differs (0.210/30 against 0.170097/30).
    let pool = CueSpecs::prebuilt(PrebuiltCueSpecs::POOL_GENERIC);
    let billiard = CueSpecs::prebuilt(PrebuiltCueSpecs::BILLIARD_GENERIC);
    assert_eq!(billiard.M, pool.M);
    assert_eq!(billiard.length, pool.length);
    assert_eq!(billiard.shaft_radius_at_tip, pool.shaft_radius_at_tip);
    assert_eq!(billiard.shaft_radius_at_butt, pool.shaft_radius_at_butt);
    assert_ne!(billiard.end_mass, pool.end_mass);
}

#[test]
fn quirk_default_map_billiard_cue_for_three_cushion_and_sum_to_three() {
    for game_type in [GameType::THREECUSHION, GameType::SUMTOTHREE] {
        assert_eq!(
            CueSpecs::default_for(game_type),
            CueSpecs::prebuilt(PrebuiltCueSpecs::BILLIARD_GENERIC)
        );
    }
}

#[test]
fn reset_state_restores_defaults_and_keeps_cue_ball_id() {
    let mut cue = Cue::default();
    cue.set_state(CueState {
        V0: Some(3.5),
        phi: Some(90.0),
        theta: Some(20.0),
        a: Some(0.5),
        b: Some(-0.5),
        cue_ball_id: Some("other_cue".to_string()),
    });
    cue.reset_state();
    assert_eq!(cue.V0, 2.0);
    assert_eq!(cue.phi, 0.0);
    assert_eq!(cue.theta, 0.0);
    assert_eq!(cue.a, 0.0);
    assert_eq!(cue.b, 0.25);
    assert_eq!(cue.cue_ball_id, "other_cue");
}

#[test]
fn set_state_none_leaves_fields_untouched() {
    let mut cue = Cue::default();
    cue.set_state(CueState {
        phi: Some(45.0),
        ..CueState::default()
    });
    assert_eq!(cue.phi, 45.0);
    assert_eq!(cue.V0, 2.0);
    assert_eq!(cue.b, 0.25);
    assert_eq!(cue.cue_ball_id, "cue");
}

#[test]
fn display_is_python_repr_without_address_line() {
    // Python: "\n".join([address, V0, phi, a, b, theta]) + "\n" with the address
    // line removed. Values: V0 1.5, phi 94.0, a -0.3, b -0.3, theta 0.0.
    let cue = Cue {
        V0: 1.5,
        phi: 94.0,
        theta: 0.0,
        a: -0.3,
        b: -0.3,
        ..Cue::default()
    };
    let expected = " ├── V0    : 1.5\n ├── phi   : 94.0\n ├── a     : -0.3\n ├── b     : -0.3\n └── theta : 0.0\n";
    assert_eq!(cue.to_string(), expected);
}

#[test]
fn display_default_cue() {
    let expected = " ├── V0    : 2.0\n ├── phi   : 0.0\n ├── a     : 0.0\n ├── b     : 0.25\n └── theta : 0.0\n";
    assert_eq!(Cue::default().to_string(), expected);
}

// ---------------------------------------------------------------------------
// Serialization: pooltool's own files (bytes must be equal)
// ---------------------------------------------------------------------------

fn tmp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("c09_{}_{name}", std::process::id()))
}

#[test]
fn serialization_cue_json_roundtrip_bytes() {
    let src = fixture_path("serialization/objects/cue.json");
    let value = from_json(&src).unwrap();
    let cue = Cue::structure(&value, SerializeFormat::JSON).unwrap();
    let out = tmp_path("cue.json");
    to_json(&cue.unstructure(SerializeFormat::JSON), &out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&src).unwrap());
    let _ = std::fs::remove_file(out);
}

#[test]
fn serialization_cue_specs_json_roundtrip_bytes() {
    let src = fixture_path("serialization/objects/cue_specs.json");
    let value = from_json(&src).unwrap();
    let specs = CueSpecs::structure(&value, SerializeFormat::JSON).unwrap();
    let out = tmp_path("cue_specs.json");
    to_json(&specs.unstructure(SerializeFormat::JSON), &out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&src).unwrap());
    let _ = std::fs::remove_file(out);
}

#[test]
fn serialization_cue_msgpack_roundtrip_bytes() {
    let src = fixture_path("serialization/objects/cue.msgpack");
    let value = from_msgpack(&src).unwrap();
    let cue = Cue::structure(&value, SerializeFormat::MSGPACK).unwrap();
    let out = tmp_path("cue.msgpack");
    to_msgpack(&cue.unstructure(SerializeFormat::MSGPACK), &out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&src).unwrap());
    let _ = std::fs::remove_file(out);
}

#[test]
fn serialization_cue_yaml_roundtrip_bytes() {
    let src = fixture_path("serialization/objects/cue.yaml");
    let value = from_yaml(&src).unwrap();
    let cue = Cue::structure(&value, SerializeFormat::YAML).unwrap();
    let out = tmp_path("cue.yaml");
    to_yaml(&cue.unstructure(SerializeFormat::YAML), &out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&src).unwrap());
    let _ = std::fs::remove_file(out);
}

#[test]
fn structure_missing_keys_take_attrs_defaults() {
    // cattrs: a key that is missing takes the attrs default (CueSpecs has none).
    let mut map = pooltool::compat::IndexMap::new();
    map.insert("V0".to_string(), Value::Float(3.0));
    let cue = Cue::structure(&Value::Map(map), SerializeFormat::JSON).unwrap();
    assert_eq!(cue.V0, 3.0);
    assert_eq!(cue.id, "cue_stick");
    assert_eq!(cue.b, 0.25);
    assert_eq!(cue.cue_ball_id, "cue");
    assert_eq!(cue.specs, CueSpecs::default());
    assert_eq!(cue.model_name, None);
}

#[test]
fn structure_missing_required_specs_field_is_error() {
    let mut map = pooltool::compat::IndexMap::new();
    map.insert("brand".to_string(), Value::Str("x".to_string()));
    let err = CueSpecs::structure(&Value::Map(map), SerializeFormat::JSON).unwrap_err();
    assert!(matches!(err, Error::Structure(_)), "{err:?}");
}

// ---------------------------------------------------------------------------
// ai/action.rs
// ---------------------------------------------------------------------------

#[test]
fn action_from_cue_and_apply_roundtrip() {
    let cue = Cue {
        V0: 1.5,
        phi: 94.0,
        theta: 10.0,
        a: -0.3,
        b: -0.3,
        ..Cue::default()
    };
    let action = Action::from_cue(&cue);
    assert_eq!(
        action,
        Action {
            V0: 1.5,
            phi: 94.0,
            theta: 10.0,
            a: -0.3,
            b: -0.3,
        }
    );

    let mut other = Cue::from_game_type(GameType::SNOOKER, Some("keep")).unwrap();
    action.apply(&mut other);
    assert_eq!(Action::from_cue(&other), action);
    // apply touches only the five cueing parameters
    assert_eq!(other.id, "keep");
    assert_eq!(other.cue_ball_id, "cue");
    assert_eq!(other.specs, CueSpecs::default_for(GameType::SNOOKER));
    assert_eq!(other.model_name.as_deref(), Some("cue_snooker"));
}
