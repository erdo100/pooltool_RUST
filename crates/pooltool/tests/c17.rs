//! Tests of work package C17: the pocket, table, off-table and stick resolvers
//! (`physics/resolve/{ball_pocket, ball_table, ball_off_table, stick_ball}`).
//!
//! * Fixtures of the oracle (`fixtures/unit/resolve/`, written by
//!   `oracle/gen_unit_resolve.py`): `cue_strike`, `get_squirt_angle`,
//!   `frictional_inelastic_table_resolve_ball_table`,
//!   `frictionless_inelastic_table_resolve_ball_table`, `ball_table__*`,
//!   `ball_off_table__freeze`, `ball_pocket__canonical`,
//!   `stick_ball__instantaneous_point_*` (every case, every entry point:
//!   `make_kiss`, `solve`, `resolve`), and the resolver YAML/JSON files of
//!   `fixtures/serialization/config/` for the `Structure` impls of the models.
//! * `tests/physics/resolve/{ball_off_table/test_freeze.py, ball_stick/test_squirt.py,
//!   ball_table/test_ball_table.py, test_frictional_inelastic.py,
//!   test_frictionless_inelastic.py}` of upstream, ported case by case (same
//!   names, snake_case).
//! * Unit tests for every quirk of the package (named `quirk_*`).
//!
//! A one-call resolver is class `Unit` (CONTRACT.md 5.6): bitwise on the
//! reference platform.

#![allow(non_snake_case)]

use std::path::PathBuf;

use pooltool::compat::IndexSet;
use pooltool::constants;
use pooltool::error::{Error, Result};
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::{Cue, CueSpecs};
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::components::Pocket;
use pooltool::objects::table::datatypes::Table;
use pooltool::physics::dimensionality::Dim;
use pooltool::physics::resolve::ball_off_table::{
    BallOffTableCollisionStrategy, BallOffTableModel, BallOffTableStrategy, FreezeOffTable,
    ball_off_table_models,
};
use pooltool::physics::resolve::ball_pocket::{
    BallPocketModel, BallPocketStrategy, CanonicalBallPocket, ball_pocket_models,
};
use pooltool::physics::resolve::ball_table::core::bounce_height;
use pooltool::physics::resolve::ball_table::frictional_inelastic::{
    _resolve_ball_table as resolve_ball_table_frictional, FrictionalInelasticTable,
};
use pooltool::physics::resolve::ball_table::frictionless_inelastic::{
    _resolve_ball_table as resolve_ball_table_frictionless, FrictionlessInelasticTable,
};
use pooltool::physics::resolve::ball_table::{
    BallTableCollisionStrategy, BallTableModel, BallTableStrategy, CoreBallTableCollision,
    ball_table_models,
};
use pooltool::physics::resolve::stick_ball::instantaneous_point::cue_strike;
use pooltool::physics::resolve::stick_ball::squirt::get_squirt_angle;
use pooltool::physics::resolve::stick_ball::{
    CoreStickBallCollision, InstantaneousPoint2D, InstantaneousPoint3D, StickBallCollisionStrategy,
    StickBallModel, StickBallStrategy, stick_ball_models,
};
use pooltool::ptmath::utils::cross;
use pooltool::serialize::{self, SerializeFormat, Structure, Value as SValue};
use pooltool::testkit::fixtures::{
    self, Case, Value, f64_of, f64s, load_json, load_table, mat3, run_table, str_of, vec3,
};
use pooltool::testkit::tol::{Tol, check_slice};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

type Check = std::result::Result<(), String>;

fn params_of(j: &Value) -> BallParams {
    BallParams {
        m: f64_of(&j["m"]),
        R: f64_of(&j["R"]),
        u_s: f64_of(&j["u_s"]),
        u_r: f64_of(&j["u_r"]),
        u_sp_proportionality: f64_of(&j["u_sp_proportionality"]),
        u_b: f64_of(&j["u_b"]),
        e_b: f64_of(&j["e_b"]),
        e_t: f64_of(&j["e_t"]),
        e_c: f64_of(&j["e_c"]),
        f_c: f64_of(&j["f_c"]),
        g: f64_of(&j["g"]),
    }
}

fn state_of(j: &Value) -> BallState {
    BallState::new(mat3(&j["rvw"]), fixtures::i64_of(&j["s"]), f64_of(&j["t"]))
}

/// A ball of a fixture: `{id, state, params}`.
fn ball_of(j: &Value) -> Ball {
    let mut ball = Ball::new(str_of(&j["id"]));
    ball.state = state_of(&j["state"]);
    ball.params = params_of(&j["params"]);
    ball
}

fn cue_of(j: &Value) -> Cue {
    let s = &j["specs"];
    Cue {
        id: str_of(&j["id"]).to_string(),
        V0: f64_of(&j["V0"]),
        phi: f64_of(&j["phi"]),
        theta: f64_of(&j["theta"]),
        a: f64_of(&j["a"]),
        b: f64_of(&j["b"]),
        cue_ball_id: str_of(&j["cue_ball_id"]).to_string(),
        specs: CueSpecs {
            brand: str_of(&s["brand"]).to_string(),
            M: f64_of(&s["M"]),
            length: f64_of(&s["length"]),
            tip_radius: f64_of(&s["tip_radius"]),
            shaft_radius_at_tip: f64_of(&s["shaft_radius_at_tip"]),
            shaft_radius_at_butt: f64_of(&s["shaft_radius_at_butt"]),
            end_mass: f64_of(&s["end_mass"]),
        },
        model_name: j["model_name"].as_str().map(|s| s.to_string()),
    }
}

fn cue_matches(cue: &Cue, j: &Value, what: &str) -> Check {
    if *cue != cue_of(j) {
        return Err(format!("{what}: the cue changed"));
    }
    Ok(())
}

/// `{id, state}` of an output ball: id and motion state equal, `t` exact, `rvw`
/// with class `Chain` (the cue strike and the stick-ball models go through
/// `sin`, `cos`, `atan2` and cancelling sums, CONTRACT.md 5.6).
fn ball_matches(ball: &Ball, j: &Value, what: &str) -> Check {
    if ball.id != str_of(&j["id"]) {
        return Err(format!("{what}: id {} vs {}", ball.id, str_of(&j["id"])));
    }
    let st = &j["state"];
    if ball.state.s != fixtures::i64_of(&st["s"]) {
        return Err(format!(
            "{what}: s {} vs {}",
            ball.state.s,
            fixtures::i64_of(&st["s"])
        ));
    }
    check_slice(
        &[ball.state.t],
        &[f64_of(&st["t"])],
        Tol::Exact,
        &format!("{what}.t"),
    )?;
    let flat: Vec<f64> = ball.state.rvw.iter().flatten().copied().collect();
    let exp: Vec<f64> = mat3(&st["rvw"]).iter().flatten().copied().collect();
    check_slice(&flat, &exp, Tol::Chain, &format!("{what}.rvw"))
}

fn model_value(meta: &Value) -> SValue {
    pooltool::compat::json::loads(&meta["model"].to_string()).expect("model JSON")
}

fn rows(rel: &str) -> (Value, Vec<Value>) {
    let v = load_json(rel);
    let cases = v["cases"].as_array().expect("cases").clone();
    (v["meta"].clone(), cases)
}

#[track_caller]
fn run_rows(rel: &str, check: impl FnMut(&Value, &Value) -> Check) {
    if let Some(msg) = rows_failures(rel, check) {
        panic!("{msg}");
    }
}

/// Like [`run_rows`], returning the failure report (for tests that run several
/// files and report them together).
fn rows_failures(rel: &str, mut check: impl FnMut(&Value, &Value) -> Check) -> Option<String> {
    let (meta, cases) = rows(rel);
    assert!(!cases.is_empty(), "{rel}: no cases");
    let mut failures = Vec::new();
    for (i, c) in cases.iter().enumerate() {
        if let Err(msg) = check(&meta, c) {
            failures.push(format!("  case {i}: {msg}"));
        }
    }
    if failures.is_empty() {
        return None;
    }
    let n = failures.len();
    failures.truncate(10);
    Some(format!(
        "{rel}: {n} of {} cases failed\n{}",
        cases.len(),
        failures.join("\n")
    ))
}

fn table_pocket(table: &str, pocket: &str, contains: &[Value]) -> Pocket {
    let table = Table::prebuilt(TableName::from_value(table).unwrap()).unwrap();
    let mut pocket = table.pockets[pocket].clone();
    pocket.contains = contains
        .iter()
        .map(|c| str_of(c).to_string())
        .collect::<IndexSet<String>>();
    pocket
}

fn fixture_dir() -> PathBuf {
    pooltool::testkit::fixtures_dir()
}

// ---------------------------------------------------------------------------
// Fixtures: function tables
// ---------------------------------------------------------------------------

#[test]
fn get_squirt_angle_matches_the_oracle() {
    run_table(
        &load_table("unit/resolve/get_squirt_angle.json"),
        |case: &Case| {
            let i = &case.input;
            let got = get_squirt_angle(
                f64_of(&i["m_b"]),
                f64_of(&i["m_e"]),
                f64_of(&i["a"]),
                f64_of(&i["throttle"]),
            );
            fixtures::check_outcome(case, got, |v, out| {
                check_slice(&[*v], &[f64_of(out)], Tol::Unit, "squirt angle")
            })
        },
    );
}

#[test]
fn cue_strike_matches_the_oracle() {
    run_table(
        &load_table("unit/resolve/cue_strike.json"),
        |case: &Case| {
            let i = &case.input;
            let got = cue_strike(
                f64_of(&i["m"]),
                f64_of(&i["M"]),
                f64_of(&i["R"]),
                f64_of(&i["V0"]),
                f64_of(&i["phi"]),
                f64_of(&i["theta"]),
                vec3(&i["Q"]),
            );
            fixtures::check_outcome(case, got, |(v, w), out| {
                check_slice(v, &f64s(&out[0]), Tol::Chain, "v")?;
                check_slice(w, &f64s(&out[1]), Tol::Chain, "w")
            })
        },
    );
}

#[test]
fn frictional_inelastic_resolve_ball_table_matches_the_oracle() {
    run_table(
        &load_table("unit/resolve/frictional_inelastic_table_resolve_ball_table.json"),
        |case: &Case| {
            let i = &case.input;
            let got = resolve_ball_table_frictional(
                mat3(&i["rvw"]),
                f64_of(&i["R"]),
                f64_of(&i["u"]),
                f64_of(&i["e"]),
            );
            fixtures::check_outcome(case, got, |rvw, out| {
                let flat: Vec<f64> = rvw.iter().flatten().copied().collect();
                let exp: Vec<f64> = mat3(out).iter().flatten().copied().collect();
                check_slice(&flat, &exp, Tol::Unit, "rvw")
            })
        },
    );
}

#[test]
fn frictionless_inelastic_resolve_ball_table_matches_the_oracle() {
    let table = load_table("unit/resolve/frictionless_inelastic_table_resolve_ball_table.json");
    assert_eq!(table.cases.iter().filter(|c| c.error.is_some()).count(), 2);
    run_table(&table, |case: &Case| {
        let i = &case.input;
        let got = resolve_ball_table_frictionless(f64_of(&i["vz0"]), f64_of(&i["e_t"]));
        fixtures::check_outcome(case, got, |v, out| {
            check_slice(&[*v], &[f64_of(out)], Tol::Unit, "vz")
        })
    });
}

// ---------------------------------------------------------------------------
// Fixtures: resolver tables
// ---------------------------------------------------------------------------

/// Every `ball_table__*` file: `make_kiss`, `solve` (on the raw input) and
/// `resolve` of the model the file's `meta.model` describes (read through the
/// model's `Structure`).
#[test]
fn ball_table_models_match_the_oracle() {
    let files = [
        "ball_table__frictional_inelastic__default",
        "ball_table__frictional_inelastic__min_bounce_0",
        "ball_table__frictional_inelastic__min_bounce_0p05",
        "ball_table__frictionless_inelastic__default",
        "ball_table__frictionless_inelastic__min_bounce_0p05",
    ];
    let mut n_cases = 0;
    for file in files {
        let rel = format!("unit/resolve/{file}.json");
        run_rows(&rel, |meta, case| {
            n_cases += 1;
            let model = BallTableStrategy::structure(&model_value(meta), SerializeFormat::JSON)
                .map_err(|e| format!("model: {e}"))?;
            if model.model().value() != str_of(&meta["model"]["model"]) {
                return Err("model name".into());
            }
            let ball = ball_of(&case["in"]["ball"]);

            let mut b = ball.clone();
            model.make_kiss(&mut b);
            ball_matches(&b, &case["make_kiss"]["out"], "make_kiss")?;

            let mut b = ball.clone();
            model.solve(&mut b).map_err(|e| format!("solve: {e}"))?;
            ball_matches(&b, &case["solve"]["out"], "solve")?;

            let mut b = ball.clone();
            model.resolve(&mut b).map_err(|e| format!("resolve: {e}"))?;
            ball_matches(&b, &case["resolve"]["out"], "resolve")
        });
    }
    assert_eq!(n_cases, 5 * 90);
}

#[test]
fn ball_off_table_freeze_matches_the_oracle() {
    run_rows("unit/resolve/ball_off_table__freeze.json", |meta, case| {
        let model = BallOffTableStrategy::structure(&model_value(meta), SerializeFormat::JSON)
            .map_err(|e| format!("model: {e}"))?;
        // the oracle records that the slot has no `make_kiss`
        if str_of(&case["make_kiss"]["error"]) != "NoMakeKiss" {
            return Err("fixture: make_kiss entry".into());
        }
        let ball = ball_of(&case["in"]["ball"]);

        let mut b = ball.clone();
        model.solve(&mut b).map_err(|e| format!("solve: {e}"))?;
        ball_matches(&b, &case["solve"]["out"], "solve")?;

        let mut b = ball.clone();
        model.resolve(&mut b).map_err(|e| format!("resolve: {e}"))?;
        ball_matches(&b, &case["resolve"]["out"], "resolve")
    });
}

#[test]
fn ball_pocket_canonical_matches_the_oracle() {
    run_rows("unit/resolve/ball_pocket__canonical.json", |meta, case| {
        let model = BallPocketStrategy::structure(&model_value(meta), SerializeFormat::JSON)
            .map_err(|e| format!("model: {e}"))?;
        if model.dim().value() != str_of(&meta["model"]["dim"]) {
            return Err("dim".into());
        }
        let i = &case["in"];
        let mut ball = ball_of(&i["ball"]);
        let mut pocket = table_pocket(
            str_of(&i["table"]),
            str_of(&i["pocket"]),
            i["pocket_contains"].as_array().unwrap(),
        );
        model.resolve(&mut ball, &mut pocket);

        let out = &case["resolve"]["out"];
        ball_matches(&ball, &out[0], "ball")?;
        if pocket.id != str_of(&out[1]["id"]) {
            return Err("pocket id".into());
        }
        let mut got: Vec<&str> = pocket.contains.iter().map(|s| s.as_str()).collect();
        got.sort_unstable();
        let mut exp: Vec<&str> = out[1]["contains"]
            .as_array()
            .unwrap()
            .iter()
            .map(str_of)
            .collect();
        exp.sort_unstable();
        if got != exp {
            return Err(format!("pocket contains {got:?} vs {exp:?}"));
        }
        Ok(())
    });
}

#[test]
fn stick_ball_instantaneous_point_matches_the_oracle() {
    let files = [
        "stick_ball__instantaneous_point_2d__default",
        "stick_ball__instantaneous_point_2d__no_english_no_squirt",
        "stick_ball__instantaneous_point_3d__default",
        "stick_ball__instantaneous_point_3d__english_0p5_squirt_1p5",
    ];
    let mut reports = Vec::new();
    for file in files {
        reports.extend(rows_failures(
            &format!("unit/resolve/{file}.json"),
            |meta, case| {
                let model = StickBallStrategy::structure(&model_value(meta), SerializeFormat::JSON)
                    .map_err(|e| format!("model: {e}"))?;
                if model.dim().value() != str_of(&meta["model"]["dim"]) {
                    return Err("dim".into());
                }
                let i = &case["in"];
                let cue = cue_of(&i["cue"]);
                let ball = ball_of(&i["ball"]);

                let mut b = ball.clone();
                model
                    .solve(&cue, &mut b)
                    .map_err(|e| format!("solve: {e}"))?;
                cue_matches(&cue, &case["solve"]["out"][0], "solve")?;
                ball_matches(&b, &case["solve"]["out"][1], "solve")?;

                let mut b = ball.clone();
                model
                    .resolve(&cue, &mut b)
                    .map_err(|e| format!("resolve: {e}"))?;
                ball_matches(&b, &case["resolve"]["out"][1], "resolve")
            },
        ));
    }
    assert!(reports.is_empty(), "{}", reports.join("\n"));
}

// ---------------------------------------------------------------------------
// Fixtures: the resolver files (Structure of the models)
// ---------------------------------------------------------------------------

fn config_value(rel: &str) -> SValue {
    let path = fixture_dir().join("serialization/config").join(rel);
    if rel.ends_with(".json") {
        serialize::from_json(&path).expect("json")
    } else {
        serialize::from_yaml(&path).expect("yaml")
    }
}

/// Every slot of the files `resolver_*_default.json` and of the variants that
/// set one of the slots of this package: reading the slot and writing it back
/// gives the same tree (same keys in the same order, `model` and `dim` after
/// the init fields).
#[test]
fn resolver_files_round_trip_through_the_models() {
    let mut files: Vec<String> = vec![
        "resolver_2d_default.json".into(),
        "resolver_3d_default.json".into(),
        "resolver_2d_default.yaml".into(),
        "resolver_3d_default.yaml".into(),
    ];
    let mut variants: Vec<String> =
        std::fs::read_dir(fixture_dir().join("serialization/config/resolver_variants"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("ball_table") || n.starts_with("stick_ball"))
            .map(|n| format!("resolver_variants/{n}"))
            .collect();
    variants.sort();
    assert_eq!(variants.len(), 4);
    files.extend(variants);

    for fmt_file in files {
        let tree = config_value(&fmt_file);
        let fmt = if fmt_file.ends_with(".json") {
            SerializeFormat::JSON
        } else {
            SerializeFormat::YAML
        };
        let slot = |name: &str| {
            tree.get(name)
                .unwrap_or_else(|| panic!("{fmt_file}: {name}"))
        };

        let pocket = BallPocketStrategy::structure(slot("ball_pocket"), fmt).unwrap();
        assert_eq!(pocket.unstructure(fmt), *slot("ball_pocket"), "{fmt_file}");

        let stick = StickBallStrategy::structure(slot("stick_ball"), fmt).unwrap();
        assert_eq!(stick.unstructure(fmt), *slot("stick_ball"), "{fmt_file}");

        let table = BallTableStrategy::structure(slot("ball_table"), fmt).unwrap();
        assert_eq!(table.unstructure(fmt), *slot("ball_table"), "{fmt_file}");

        let off = BallOffTableStrategy::structure(slot("ball_off_table"), fmt).unwrap();
        assert_eq!(off.unstructure(fmt), *slot("ball_off_table"), "{fmt_file}");
    }
}

#[test]
fn default_resolver_slots_are_the_documented_models() {
    let tree = config_value("resolver_2d_default.json");
    let fmt = SerializeFormat::JSON;
    assert_eq!(
        BallTableStrategy::structure(tree.get("ball_table").unwrap(), fmt).unwrap(),
        BallTableStrategy::FrictionalInelastic(FrictionalInelasticTable::new(0.005))
    );
    assert_eq!(
        StickBallStrategy::structure(tree.get("stick_ball").unwrap(), fmt).unwrap(),
        StickBallStrategy::InstantaneousPoint2D(InstantaneousPoint2D::new(1.0, 1.0))
    );
    let tree3 = config_value("resolver_3d_default.json");
    assert_eq!(
        StickBallStrategy::structure(tree3.get("stick_ball").unwrap(), fmt).unwrap(),
        StickBallStrategy::InstantaneousPoint3D(InstantaneousPoint3D::new(1.0, 1.0))
    );
    let variant =
        config_value("resolver_variants/stick_ball__instantaneous_point_2d_throttles__2d.yaml");
    let stick =
        StickBallStrategy::structure(variant.get("stick_ball").unwrap(), SerializeFormat::YAML)
            .unwrap();
    assert!(matches!(stick, StickBallStrategy::InstantaneousPoint2D(_)));
}

#[test]
fn structure_dispatch_errors() {
    let fmt = SerializeFormat::YAML;
    let mut m = pooltool::compat::IndexMap::new();
    // no `model` key: KeyError (resolver.py hook reads v["model"])
    let e = BallTableStrategy::structure(&SValue::Map(m.clone()), fmt).unwrap_err();
    assert_eq!(e.python_name(), "KeyError");
    // unknown model: KeyError (dict lookup)
    m.insert("model".into(), SValue::Str("bouncy".into()));
    for e in [
        BallTableStrategy::structure(&SValue::Map(m.clone()), fmt).unwrap_err(),
        BallOffTableStrategy::structure(&SValue::Map(m.clone()), fmt).unwrap_err(),
        BallPocketStrategy::structure(&SValue::Map(m.clone()), fmt).unwrap_err(),
        StickBallStrategy::structure(&SValue::Map(m.clone()), fmt).unwrap_err(),
    ] {
        assert_eq!(e.python_name(), "KeyError");
    }
    // a model of another slot is not in this slot's registry
    m.insert("model".into(), SValue::Str("frictional_inelastic".into()));
    assert_eq!(
        StickBallStrategy::structure(&SValue::Map(m.clone()), fmt)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    // a wrong type of a field is a ClassValidationError
    m.insert("min_bounce_height".into(), SValue::Str("high".into()));
    assert_eq!(
        BallTableStrategy::structure(&SValue::Map(m), fmt)
            .unwrap_err()
            .python_name(),
        "ClassValidationError"
    );
}

// ---------------------------------------------------------------------------
// Registries
// ---------------------------------------------------------------------------

#[test]
fn registries_list_the_models_in_registry_order() {
    assert_eq!(
        ball_table_models(),
        &[
            BallTableModel::FRICTIONLESS_INELASTIC,
            BallTableModel::FRICTIONAL_INELASTIC
        ]
    );
    assert_eq!(ball_off_table_models(), &[BallOffTableModel::FREEZE]);
    assert_eq!(ball_pocket_models(), &[BallPocketModel::CANONICAL]);
    assert_eq!(
        stick_ball_models(),
        &[
            StickBallModel::INSTANTANEOUS_POINT_2D,
            StickBallModel::INSTANTANEOUS_POINT_3D
        ]
    );
}

/// Every model of every enum of this package has exactly one registry entry
/// (an enumeration test in the spirit of the contract: a new model fails here
/// until it is registered).
#[test]
fn registries_cover_every_model_of_the_enums() {
    let mut seen: Vec<_> = ball_table_models().to_vec();
    seen.sort();
    let mut all = BallTableModel::ALL.to_vec();
    all.sort();
    assert_eq!(seen, all);
    assert_eq!(ball_off_table_models().len(), BallOffTableModel::ALL.len());
    assert_eq!(ball_pocket_models().len(), BallPocketModel::ALL.len());
    assert_eq!(stick_ball_models().len(), StickBallModel::ALL.len());

    for m in ball_table_models() {
        assert_eq!(BallTableStrategy::default_for(*m).model(), *m);
    }
    for m in ball_off_table_models() {
        assert_eq!(BallOffTableStrategy::default_for(*m).model(), *m);
    }
    for m in ball_pocket_models() {
        assert_eq!(BallPocketStrategy::default_for(*m).model(), *m);
    }
    for m in stick_ball_models() {
        assert_eq!(StickBallStrategy::default_for(*m).model(), *m);
    }
}

#[test]
fn registry_off_table() {
    // test_freeze.py::test_registry: ball_off_table_models[FREEZE] is FreezeOffTable
    assert_eq!(
        BallOffTableStrategy::default_for(BallOffTableModel::FREEZE),
        BallOffTableStrategy::Freeze(FreezeOffTable::new())
    );
}

#[test]
fn dims_of_the_models() {
    assert_eq!(CanonicalBallPocket::new().dim(), Dim::BOTH);
    assert_eq!(InstantaneousPoint2D::default().dim(), Dim::BOTH);
    assert_eq!(InstantaneousPoint3D::default().dim(), Dim::THREE);
    assert_eq!(
        StickBallStrategy::default_for(StickBallModel::INSTANTANEOUS_POINT_2D).dim(),
        Dim::BOTH
    );
    assert_eq!(
        StickBallStrategy::default_for(StickBallModel::INSTANTANEOUS_POINT_3D).dim(),
        Dim::THREE
    );
}

// ---------------------------------------------------------------------------
// test_freeze.py
// ---------------------------------------------------------------------------

fn airborne_ball() -> Ball {
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    ball.state.rvw[0] = [-0.05, 0.5, 0.1];
    ball.state.rvw[1] = [-2.0, 0.3, 1.0];
    ball.state.rvw[2] = [1.0, 2.0, 3.0];
    ball.state.s = constants::AIRBORNE;
    ball
}

fn approx(a: &[f64], b: &[f64]) {
    // pytest.approx: rel 1e-6, abs 1e-12
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x - y).abs() <= (1e-6 * y.abs()).max(1e-12),
            "{a:?} vs {b:?}"
        );
    }
}

#[test]
fn test_freeze_keeps_position_and_removes_momentum() {
    let mut ball = airborne_ball();
    let position = ball.state.rvw[0];

    FreezeOffTable::new().resolve(&mut ball).unwrap();

    assert_eq!(ball.state.s, constants::OFF_TABLE);
    approx(&ball.state.rvw[0], &position);
    approx(&ball.state.rvw[1], &[0.0; 3]);
    approx(&ball.state.rvw[2], &[0.0; 3]);
}

#[test]
fn test_resolve_copies_unless_inplace() {
    // Python's `inplace=False` copies; the Rust resolver always acts in place,
    // so the non-inplace form clones first (CONTRACT.md 2.8).
    let ball = airborne_ball();
    let mut resolved = ball.clone();
    FreezeOffTable::new().resolve(&mut resolved).unwrap();

    assert_eq!(resolved.state.s, constants::OFF_TABLE);
    assert_eq!(ball.state.s, constants::AIRBORNE);
    approx(&ball.state.rvw[1], &[-2.0, 0.3, 1.0]);
}

// ---------------------------------------------------------------------------
// test_squirt.py
// ---------------------------------------------------------------------------

fn isclose(a: f64, b: f64) -> bool {
    // np.isclose defaults
    (a - b).abs() <= 1e-8 + 1e-5 * b.abs()
}

#[test]
fn test_get_squirt_angle() {
    // Define ball and cue such that the m_r is 20
    let ball_params = BallParams::default_for(GameType::EIGHTBALL);
    let cue_specs = CueSpecs {
        end_mass: ball_params.m / 20.0,
        ..CueSpecs::default()
    };

    let expected = 1.1993583313332898 * std::f64::consts::PI / 180.0;

    // Left spin yields negative dphi
    let answer = get_squirt_angle(ball_params.m, cue_specs.end_mass, 0.2, 1.0).unwrap();
    assert!(isclose(answer, -expected));

    // Right spin yields positive dphi
    let answer = get_squirt_angle(ball_params.m, cue_specs.end_mass, -0.2, 1.0).unwrap();
    assert!(isclose(answer, expected));

    // Throttle halves the dphi
    let answer = get_squirt_angle(ball_params.m, cue_specs.end_mass, -0.2, 0.5).unwrap();
    assert!(isclose(answer, expected / 2.0));
}

// ---------------------------------------------------------------------------
// test_ball_table.py
// ---------------------------------------------------------------------------

fn rel_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= (1e-7 * a.abs().max(b.abs())).max(0.0)
}

#[test]
fn test_bounce_height() {
    for (vz, g, expected) in [
        (4.0, 9.8, 0.5 * 16.0 / 9.8),
        (0.0, 9.8, 0.0),
        (10.0, 9.8, 0.5 * 100.0 / 9.8),
        (2.5, 10.0, 0.5 * 6.25 / 10.0),
    ] {
        let result = bounce_height(vz, g).unwrap();
        assert!(rel_close(result, expected), "{vz} {g}: {result}");
    }
}

#[test]
fn test_bounce_height_negative_vz() {
    let vz: f64 = -3.0;
    let g = 9.8;
    let expected = 0.5 * vz.powf(2.0) / g;
    assert!(rel_close(bounce_height(vz, g).unwrap(), expected));
}

/// The two models of `models = [FrictionlessInelasticTable(), FrictionalInelasticTable()]`.
fn table_models() -> Vec<BallTableStrategy> {
    vec![
        BallTableStrategy::FrictionlessInelastic(FrictionlessInelasticTable::default()),
        BallTableStrategy::FrictionalInelastic(FrictionalInelasticTable::default()),
    ]
}

fn example() -> Ball {
    Ball::create("cue", Some([0.0, 0.0]), None, BallParams::default())
}

/// `-np.logspace(-5, 4, 10, base=10)`
fn vz0s() -> Vec<f64> {
    (0..10).map(|i| -10f64.powf(-5.0 + i as f64)).collect()
}

#[test]
fn test_non_negative_output_velocity() {
    for model in table_models() {
        for vz0 in vz0s() {
            let mut ball = example();
            ball.state.rvw[1][2] = vz0;
            model.resolve(&mut ball).unwrap();
            assert!(ball.state.rvw[1][2] >= 0.0, "{model:?} {vz0}");
        }
    }
}

#[test]
fn test_decaying_velocity() {
    for model in table_models() {
        for vz0 in vz0s() {
            let mut ball = example();
            ball.state.rvw[1][2] = vz0;
            model.resolve(&mut ball).unwrap();
            assert!(ball.state.rvw[1][2] <= -vz0, "{model:?} {vz0}");
        }
    }
}

#[test]
fn test_positive_incoming_velocity_fails() {
    for model in table_models() {
        let mut ball = example();
        ball.state.rvw[1][2] = 1.0;
        let e = model.resolve(&mut ball).unwrap_err();
        assert_eq!(e.python_name(), "ValueError");
        assert!(e.to_string().contains("can't collide with table surface"));
    }
}

#[test]
fn test_zero_incoming_velocity_fails() {
    for model in table_models() {
        let mut ball = example();
        ball.state.rvw[1][2] = 0.0;
        let e = model.resolve(&mut ball).unwrap_err();
        assert_eq!(e.python_name(), "ValueError");
        assert!(e.to_string().contains("can't collide with table surface"));
    }
}

/// A very small incoming velocity leads to a non-airborne outgoing state.
///
/// This avoids perpetual bouncing (the dichotomy paradox).
#[test]
fn test_non_airborne_outgoing_state() {
    for model in table_models() {
        let mut ball = example();
        ball.state.rvw[1][2] = -0.001;
        model.resolve(&mut ball).unwrap();
        assert_ne!(ball.state.s, constants::AIRBORNE);
        assert_eq!(ball.state.rvw[1][2], 0.0);
    }
}

// ---------------------------------------------------------------------------
// test_frictional_inelastic.py
// ---------------------------------------------------------------------------

const UNIT_Z: [f64; 3] = [0.0, 0.0, 1.0];

fn params() -> BallParams {
    BallParams::default_for(GameType::THREECUSHION)
}

/// Land a ball with velocity v and angular velocity w; return the new rvw.
fn land(v: [f64; 3], w: [f64; 3]) -> [[f64; 3]; 3] {
    let p = params();
    let mut ball = Ball::new("cue");
    ball.params = p;
    ball.state = BallState::new([[0.7, 1.4, p.R], v, w], constants::AIRBORNE, 0.0);
    let model = FrictionalInelasticTable::default();
    CoreBallTableCollision::resolve(&model, &mut ball).unwrap();
    ball.state.rvw
}

/// `np.testing.assert_allclose(actual, desired, rtol, atol)`
fn assert_allclose(actual: &[f64], desired: &[f64], rtol: f64, atol: f64) {
    for (a, d) in actual.iter().zip(desired) {
        assert!(
            (a - d).abs() <= atol + rtol * d.abs(),
            "{actual:?} vs {desired:?}"
        );
    }
}

/// Covers both branches: roll_fraction 1 sticks, roll_fraction 0 slips.
///
/// The spin change must equal the angular impulse of the model's own linear impulse
/// at the contact point: dw = (5 / 2R) * (dv x z).
#[test]
fn test_landing_keeps_w_z_and_matches_angular_impulse() {
    let R = params().R;
    for roll_fraction in [1.0, 0.98, 0.9, 0.7, 0.0] {
        for w_z in [-20.0, 0.0, 35.0] {
            let v = [0.3, 1.5, -0.15];
            let w = [-roll_fraction * v[1] / R, roll_fraction * v[0] / R, w_z];

            let rvw = land(v, w);

            assert!((rvw[2][2] - w_z).abs() <= 1e-12, "{roll_fraction} {w_z}");
            let dv: [f64; 3] = std::array::from_fn(|i| rvw[1][i] - v[i]);
            let c = cross(&dv, &UNIT_Z);
            let desired: Vec<f64> = c.iter().map(|x| 2.5 / R * x).collect();
            let actual: Vec<f64> = (0..3).map(|i| rvw[2][i] - w[i]).collect();
            assert_allclose(&actual, &desired, 1e-7, 1e-9);
        }
    }
}

/// The outcome is continuous where the no-slip and slip branches meet.
#[test]
fn test_landing_continuous_at_branch_switch() {
    let p = params();
    for w_z in [-20.0, 35.0] {
        let v = [0.0, 1.5, -0.15];
        // Natural roll about x, plus a lateral contact slip R*|w_y| right at the Coulomb
        // limit: (2/7)|u| = u_s (1 + e_t) |v_z|.
        let limit = 3.5 * p.u_s * (1.0 + p.e_t) * -v[2];

        let below = land(v, [-v[1] / p.R, limit * (1.0 - 1e-7) / p.R, w_z]);
        let above = land(v, [-v[1] / p.R, limit * (1.0 + 1e-7) / p.R, w_z]);

        for row in 1..3 {
            assert_allclose(&below[row], &above[row], 1e-5, 1e-6);
        }
    }
}

// ---------------------------------------------------------------------------
// test_frictionless_inelastic.py
// ---------------------------------------------------------------------------

#[test]
fn test_resolve_ball_table_valid() {
    for (vz0, e_t, expected) in [
        (-5.0, 0.9, 4.5),
        (-1.0, 1.0, 1.0),
        (-2.0, 0.5, 1.0),
        (-3.5, 0.75, 2.625),
    ] {
        let got = resolve_ball_table_frictionless(vz0, e_t).unwrap();
        assert!(rel_close(got, expected) || (got - expected).abs() <= 1e-9);
    }
}

#[test]
fn test_resolve_ball_table_invalid() {
    for (vz0, e_t) in [(0.0, 1.0), (1.0, 0.5), (2.0, 0.9)] {
        let e = resolve_ball_table_frictionless(vz0, e_t).unwrap_err();
        assert_eq!(e.python_name(), "ValueError");
        assert!(e.to_string().contains("can't collide with table surface"));
    }
}

// ---------------------------------------------------------------------------
// Quirks and edge cases of the port
// ---------------------------------------------------------------------------

/// `FreezeOffTable.solve` edits the state in place: the time `t` survives
/// (the other resolvers build a new `BallState` and reset `t` to 0).
#[test]
fn quirk_freeze_keeps_t_while_the_table_models_reset_it() {
    let mut ball = airborne_ball();
    ball.state.t = 0.75;
    FreezeOffTable::new().solve(&mut ball).unwrap();
    assert_eq!(ball.state.t, 0.75);

    for model in table_models() {
        let mut ball = example();
        ball.state.t = 0.75;
        ball.state.rvw[1][2] = -0.5;
        model.resolve(&mut ball).unwrap();
        assert_eq!(ball.state.t, 0.0, "{model:?}");
    }
}

/// The pocket resolver places the ball at `-pocket.depth`, whatever the table
/// specs say (Q-O11: `Pocket.depth` stays 0.08), and `t` is reset to 0.
#[test]
fn quirk_pocketed_ball_sits_at_minus_the_pocket_depth() {
    let mut pocket = table_pocket("7 Ft Showood", "lb", &[]);
    assert_eq!(pocket.depth, 0.08);
    let mut ball = airborne_ball();
    ball.state.t = 1.25;
    CanonicalBallPocket::new().resolve(&mut ball, &mut pocket);
    assert_eq!(ball.state.rvw[0], [pocket.a(), pocket.b(), -0.08]);
    assert_eq!(ball.state.rvw[1], [0.0; 3]);
    assert_eq!(ball.state.rvw[2], [0.0; 3]);
    assert_eq!(ball.state.s, constants::POCKETED);
    assert_eq!(ball.state.t, 0.0);
    assert!(pocket.contains.contains("cue"));

    // a custom depth is used as given
    pocket.depth = 0.3;
    let mut ball = airborne_ball();
    CanonicalBallPocket::new().resolve(&mut ball, &mut pocket);
    assert_eq!(ball.state.rvw[0][2], -0.3);
}

/// Pocketing the same ball twice keeps one entry (`set.add`).
#[test]
fn quirk_pocket_contains_is_a_set() {
    let mut pocket = table_pocket("7 Ft Showood", "lb", &[]);
    for _ in 0..2 {
        let mut ball = airborne_ball();
        CanonicalBallPocket::new().resolve(&mut ball, &mut pocket);
    }
    assert_eq!(pocket.contains.len(), 1);
}

/// `make_kiss` moves the ball vertically to `z = R` before `solve`; `solve`
/// alone does not.
#[test]
fn quirk_make_kiss_sets_z_to_the_radius_and_solve_does_not() {
    let model = FrictionalInelasticTable::default();
    let mut ball = example();
    ball.state.rvw[0][2] = 0.1;
    ball.state.rvw[1][2] = -0.5;
    let mut solved = ball.clone();
    CoreBallTableCollision::solve(&model, &mut solved).unwrap();
    assert_eq!(solved.state.rvw[0][2], 0.1);
    CoreBallTableCollision::make_kiss(&model, &mut ball);
    assert_eq!(ball.state.rvw[0][2], ball.params.R);
}

/// The Python `bounce_height` takes floats: `g == 0` raises. The resolvers pass
/// `np.float64` values, which give infinity, so a model with `g == 0` bounces
/// forever instead of raising.
#[test]
fn quirk_bounce_height_zero_g() {
    assert_eq!(
        bounce_height(1.0, 0.0).unwrap_err().python_name(),
        "ZeroDivisionError"
    );
    assert_eq!(
        bounce_height(1e200, 9.8).unwrap_err().python_name(),
        "OverflowError"
    );

    for model in table_models() {
        let mut ball = example();
        ball.params.g = 0.0;
        ball.state.rvw[1][2] = -0.001;
        model.resolve(&mut ball).unwrap();
        // inf < min_bounce_height is false: the tiny bounce is kept
        assert!(ball.state.rvw[1][2] > 0.0, "{model:?}");
        assert_eq!(ball.state.s, constants::AIRBORNE);
    }
}

/// A NaN z-velocity passes the `vz >= 0` check (the comparison is false) and
/// comes out as NaN.
#[test]
fn quirk_nan_vz_is_not_rejected() {
    let got = resolve_ball_table_frictionless(f64::NAN, 0.5).unwrap();
    assert!(got.is_nan());
}

/// numba raises for the scalar `2.5 / R` of the slip branch, but not for the
/// array division `cross(..)[:2] / R` of the no-slip branch.
#[test]
fn quirk_frictional_table_zero_radius() {
    // slip branch: large horizontal velocity, tiny normal velocity
    let rvw = [[0.0, 0.0, 0.0], [1.0, 0.0, -0.01], [0.0, 0.0, 0.0]];
    let e = resolve_ball_table_frictional(rvw, 0.0, 0.2, 0.5).unwrap_err();
    assert_eq!(e.python_name(), "ZeroDivisionError");

    // no-slip branch (no relative velocity at the contact point): inf or NaN
    let rvw = [[0.0, 0.0, 0.0], [0.0, 0.0, -0.01], [0.0, 0.0, 0.0]];
    let out = resolve_ball_table_frictional(rvw, 0.0, 0.2, 0.5).unwrap();
    assert!(out[2][0].is_nan() && out[2][1].is_nan());
}

/// `FrictionalInelasticTable` never touches `w_z`, in both branches (the
/// docstring of the unit tests of upstream).
#[test]
fn frictional_table_keeps_the_vertical_spin() {
    for (v, w) in [
        ([0.0, 0.0, -0.3], [0.0, 0.0, 40.0]),
        ([2.0, 1.0, -0.3], [0.0, 0.0, -40.0]),
    ] {
        let out = resolve_ball_table_frictional([[0.0, 0.0, 0.028575], v, w], 0.028575, 0.2, 0.5)
            .unwrap();
        assert_eq!(out[2][2], w[2]);
    }
}

/// `get_squirt_angle`: `throttle = 0` gives `-0.0` for a positive angle (the
/// sign of the product `-throttle * angle`), and `|a| > 1` makes `sqrt(1 - a**2)`
/// NaN without an exception.
#[test]
fn quirk_squirt_angle_edge_cases() {
    let m = BallParams::default().m;
    let off = get_squirt_angle(m, 0.01, 0.5, 0.0).unwrap();
    assert_eq!(off, 0.0);
    // a positive angle times `-throttle` (-0.0) is -0.0: the sign is kept
    assert!(get_squirt_angle(m, 0.01, 0.5, 1.0).unwrap() < 0.0);
    assert!(off.is_sign_negative());
    assert!(get_squirt_angle(m, 0.01, 1.5, 1.0).unwrap().is_nan());
    // both masses are Python floats: a zero end mass raises
    assert_eq!(
        get_squirt_angle(m, 0.0, 0.5, 1.0)
            .unwrap_err()
            .python_name(),
        "ZeroDivisionError"
    );
    assert_eq!(
        get_squirt_angle(m, 0.01, 1e200, 1.0)
            .unwrap_err()
            .python_name(),
        "OverflowError"
    );
}

/// The squirt turns the velocity of an off-centre hit, `squirt_throttle = 0`
/// switches it off, and `english_throttle` scales only the spin.
#[test]
fn stick_ball_throttles() {
    let cue = Cue {
        a: 0.3,
        b: 0.1,
        theta: 5.0,
        phi: 40.0,
        ..Cue::default()
    };
    let ball0 = {
        let mut b = Ball::create("cue", Some([0.5, 0.5]), None, BallParams::default());
        b.state.s = constants::STATIONARY;
        b
    };

    let run = |english: f64, squirt: f64| {
        let mut b = ball0.clone();
        InstantaneousPoint3D::new(english, squirt)
            .resolve(&cue, &mut b)
            .unwrap();
        b.state
    };
    let base = run(1.0, 1.0);
    let no_squirt = run(1.0, 0.0);
    let half_spin = run(0.5, 1.0);

    // the speed is the same, the direction differs
    let speed = |v: &[f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    assert!((speed(&base.rvw[1]) - speed(&no_squirt.rvw[1])).abs() < 1e-12);
    assert_ne!(base.rvw[1], no_squirt.rvw[1]);
    // english only scales w (exactly, `w * english_throttle`)
    assert_eq!(base.rvw[1], half_spin.rvw[1]);
    for i in 0..3 {
        assert_eq!(half_spin.rvw[2][i], base.rvw[2][i] * 0.5);
    }
    // the ball keeps its position and the new state starts at t = 0
    assert_eq!(base.rvw[0], ball0.state.rvw[0]);
    assert_eq!(base.t, 0.0);
}

/// 2D model: the vertical velocity is zeroed after the 3D strike and the
/// motion state is classified again; 3D keeps an elevated cue's `v_z`.
#[test]
fn quirk_2d_stick_ball_zeroes_vz() {
    let cue = Cue {
        theta: 30.0,
        b: 0.0,
        ..Cue::default()
    };
    let ball0 = Ball::create("cue", Some([0.5, 0.5]), None, BallParams::default());

    let mut b3 = ball0.clone();
    InstantaneousPoint3D::default()
        .resolve(&cue, &mut b3)
        .unwrap();
    // the cue presses down: the ball gets a negative v_z and is airborne
    assert!(b3.state.rvw[1][2] < 0.0);
    assert_eq!(b3.state.s, constants::AIRBORNE);

    let mut b2 = ball0.clone();
    InstantaneousPoint2D::default()
        .resolve(&cue, &mut b2)
        .unwrap();
    assert_eq!(b2.state.rvw[1][2], 0.0);
    assert_eq!(b2.state.s, constants::SLIDING);
    // everything but v_z equals the 3D result
    assert_eq!(b2.state.rvw[1][0], b3.state.rvw[1][0]);
    assert_eq!(b2.state.rvw[1][1], b3.state.rvw[1][1]);
    assert_eq!(b2.state.rvw[2], b3.state.rvw[2]);
}

/// `cue_c = sqrt(1 - a**2 - b**2)` is NaN when the offsets leave the unit disc,
/// and the strike produces NaN velocities without an error.
#[test]
fn quirk_offset_outside_the_ball_gives_nan() {
    let cue = Cue {
        a: 0.9,
        b: 0.9,
        ..Cue::default()
    };
    let mut ball = Ball::create("cue", Some([0.5, 0.5]), None, BallParams::default());
    InstantaneousPoint3D::default()
        .resolve(&cue, &mut ball)
        .unwrap();
    assert!(ball.state.rvw[1].iter().all(|x| x.is_nan()));
}

/// `m / M` divides two Python floats: a massless cue raises.
#[test]
fn quirk_cue_strike_zero_cue_mass() {
    let e = cue_strike(0.17, 0.0, 0.028, 2.0, 10.0, 5.0, [0.0, 0.028, 0.0]).unwrap_err();
    assert_eq!(e.python_name(), "ZeroDivisionError");
    // `R**2` of a Python float overflows
    let e = cue_strike(0.17, 0.5, 1e200, 2.0, 10.0, 5.0, [0.0, 0.028, 0.0]).unwrap_err();
    assert_eq!(e.python_name(), "OverflowError");
}

/// `cue_strike` does not change its caller's angles (Python rebinds locals).
#[test]
fn quirk_cue_strike_angles_are_by_value() {
    let phi = 33.0;
    let theta = 7.0;
    let a = cue_strike(0.17, 0.567, 0.0285, 2.0, phi, theta, [0.0, 0.0285, 0.0]).unwrap();
    let b = cue_strike(0.17, 0.567, 0.0285, 2.0, phi, theta, [0.0, 0.0285, 0.0]).unwrap();
    assert_eq!(a, b);
    // a centre hit with phi = 0 sends the ball along +x of the table
    let (v, _) = cue_strike(0.17, 0.567, 0.0285, 2.0, 0.0, 0.0, [0.0, 0.0285, 0.0]).unwrap();
    assert!(v[0] > 1.0 && v[1].abs() < 1e-12 && v[2].abs() < 1e-12);
}

/// The protocol traits are implemented by every model (a compile-time check
/// with a runtime assertion on the `dim` of each stick-ball model).
#[test]
fn protocol_traits_are_implemented() {
    fn is_table<T: BallTableCollisionStrategy>(_: &T) {}
    fn is_off<T: BallOffTableCollisionStrategy>(_: &T) {}
    fn is_stick<T: StickBallCollisionStrategy>(t: &T) -> Dim {
        t.dim()
    }
    is_table(&FrictionalInelasticTable::default());
    is_table(&FrictionlessInelasticTable::default());
    is_off(&FreezeOffTable::new());
    assert_eq!(is_stick(&InstantaneousPoint3D::default()), Dim::THREE);
    assert_eq!(is_stick(&InstantaneousPoint2D::default()), Dim::BOTH);
    let _: Result<()> = Err(Error::Value(String::new()));
}
