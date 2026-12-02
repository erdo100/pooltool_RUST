//! Tests of work package C11: layouts and racks (`layouts.py`).
//!
//! * The fixture tables of `fixtures/layouts/` (`jump.json`, `blueprint_*.json`, `racks.json`,
//!   `racks_other_tables.json`, `generate_layout.json`). Those racks were made with
//!   `PYTHONHASHSEED=0`: slot positions are compared exactly (`Unit`), a ball id only where one id
//!   was allowed at the slot, otherwise the id must be one of the allowed ones and the set of ids
//!   must be the same (CONTRACT.md 5.5, D7).
//! * `fixtures/c11/` (written by `oracle/gen_c11.py`): racks and explicit layouts with
//!   `random.choice` sorted, as the port does it, so ids, positions and orientations match exactly
//!   and both random streams must be at the same place afterwards.
//! * `tests/test_layouts.py` of upstream, case by case.
//! * Unit tests for every quirk ported (Q-L1, Q-L2).
//!
//! The random generators are process-global; every test takes `LOCK` so that tests do not draw
//! from each other's stream.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

use pooltool::compat::{IndexMap, IndexSet, py_random};
use pooltool::error::Error;
use pooltool::game::datatypes::GameType;
use pooltool::layouts::{
    _game_rack_map, _get_anchor_translation, _get_ball_ids, _get_eight_ball_rack, _wiggle, BallPos,
    Dir, Jump, LayoutKwargs, Pos, PosLike, RelativeTo, Translation, ball_cluster_blueprint,
    eight_ball_blueprint, generate_layout, get_rack, nine_ball_blueprint, snooker_blueprint,
    snooker_color_locs, sum_to_three_blueprint, three_cushion_blueprint,
};
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::ball::sets::{BallSet, get_ballset};
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::Table;
use pooltool::objects::table::specs::TableType;
use pooltool::ptmath::compat::random as np_random;
use pooltool::ptmath::norm3d;
use pooltool::ptmath::utils::is_overlapping;
use pooltool::testkit::fixtures::{self, Value, f64_of, f64s, str_of};
use pooltool::testkit::tol::{Tol, check_slice};

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

type R<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn ids(items: &[&str]) -> IndexSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn seed_globals(seed: u64) {
    py_random::seed(seed as i128);
    np_random::seed(seed as u32);
}

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).unwrap()).unwrap()
}

fn game_of(v: &Value) -> GameType {
    GameType::from_value(str_of(v)).unwrap()
}

fn params_named(name: &str) -> Option<BallParams> {
    match name {
        "default" => None,
        "pool" => Some(BallParams::default_for(GameType::EIGHTBALL)),
        "snooker" => Some(BallParams::default_for(GameType::SNOOKER)),
        "billiard" => Some(BallParams::default_for(GameType::THREECUSHION)),
        // BallParams(R=0.03, u_s=0.3, e_c=0.8)
        "r03" => Some(BallParams {
            R: 0.03,
            u_s: 0.3,
            e_c: 0.8,
            ..BallParams::default()
        }),
        other => panic!("unknown params name {other}"),
    }
}

fn ballset_named(v: &Value) -> Option<BallSet> {
    v.as_str().map(|name| get_ballset(name).unwrap())
}

fn num(actual: f64, expected: &Value, tol: Tol, what: &str) -> R<()> {
    check_slice(&[actual], &[f64_of(expected)], tol, what)
}

fn nums(actual: &[f64], expected: &Value, tol: Tol, what: &str) -> R<()> {
    check_slice(actual, &f64s(expected), tol, what)
}

/// The two stream values after a call: `random.random()` and `np.random.rand()`.
fn check_streams(expected: &Value) -> R<()> {
    if expected.is_null() {
        return Ok(());
    }
    let r = py_random::random();
    let n = np_random::rand();
    num(r, &expected["random"], Tol::Exact, "python stream").map_err(|e| format!("random: {e}"))?;
    num(n, &expected["numpy"], Tol::Exact, "numpy stream").map_err(|e| format!("numpy: {e}"))
}

fn translation_of(v: &Value) -> Translation {
    match v {
        Value::String(s) => match Dir::from_value(s) {
            Ok(dir) => Translation::Dir(dir),
            Err(_) => Translation::Angle(f64_of(v)),
        },
        other => Translation::Angle(f64_of(other)),
    }
}

fn translation_json(t: &Translation) -> Value {
    match t {
        Translation::Dir(dir) => Value::String(dir.value().to_string()),
        Translation::Angle(a) => serde_json::json!(a),
    }
}

/// `BallPos` as the oracle dumps it (attrs fields; `Pos` parents carry no ids).
fn relative_json(relative_to: &RelativeTo) -> Value {
    match relative_to {
        RelativeTo::Anchor((x, y)) => serde_json::json!([x, y]),
        RelativeTo::Pos(p) => serde_json::json!({
            "loc": p.loc.iter().map(translation_json).collect::<Vec<_>>(),
            "relative_to": relative_json(&p.relative_to),
        }),
        RelativeTo::BallPos(p) => ball_pos_json(p),
    }
}

fn ball_pos_json(p: &BallPos) -> Value {
    let mut sorted: Vec<&String> = p.ids.iter().collect();
    sorted.sort();
    serde_json::json!({
        "loc": p.loc.iter().map(translation_json).collect::<Vec<_>>(),
        "relative_to": relative_json(&p.relative_to),
        "ids": sorted,
    })
}

/// A blueprint as `gen_c11.py` encodes it (`enc_pos`).
fn decode_pos(v: &Value) -> (Vec<Translation>, RelativeTo, Option<IndexSet<String>>, bool) {
    let loc: Vec<Translation> = v["loc"]
        .as_array()
        .unwrap()
        .iter()
        .map(translation_of)
        .collect();
    let relative_to = match &v["relative_to"] {
        Value::Array(a) => RelativeTo::Anchor((f64_of(&a[0]), f64_of(&a[1]))),
        nested => {
            let (loc, rel, ids, is_ball) = decode_pos(nested);
            if is_ball {
                RelativeTo::BallPos(std::sync::Arc::new(BallPos::new(loc, rel, ids.unwrap())))
            } else {
                RelativeTo::Pos(std::sync::Arc::new(Pos::new(loc, rel)))
            }
        }
    };
    let is_ball = v["kind"] == "ballpos";
    let ids = v["ids"]
        .as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect());
    (loc, relative_to, ids, is_ball)
}

fn decode_blueprint(v: &Value) -> Vec<BallPos> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let (loc, rel, ids, is_ball) = decode_pos(p);
            assert!(is_ball, "blueprint entries are BallPos");
            BallPos::new(loc, rel, ids.unwrap())
        })
        .collect()
}

/// One ball of a `c11` fixture: every field exact.
fn check_ball_exact(ball: &Ball, exp: &Value, what: &str) -> R<()> {
    if ball.id != str_of(&exp["id"]) {
        return Err(format!("{what}: id {} expected {}", ball.id, exp["id"]));
    }
    nums(&ball.xyz(), &exp["xyz"], Tol::Unit, &format!("{what} xyz"))?;
    check_ball_rest(ball, exp, Tol::Unit, what)
}

/// State, ballset, params and (if given) orientation of a ball.
fn check_ball_rest(ball: &Ball, exp: &Value, tol: Tol, what: &str) -> R<()> {
    if i64::from(ball.state.s as u8) != exp["s"].as_i64().unwrap() {
        return Err(format!("{what}: motion state"));
    }
    let name = ball.ballset.as_ref().map(|b| b.name.as_str());
    if name != exp["ballset"].as_str() {
        return Err(format!(
            "{what}: ballset {name:?} expected {}",
            exp["ballset"]
        ));
    }
    let p = &ball.params;
    let ep = &exp["params"];
    for (field, actual) in [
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
    ] {
        num(
            actual,
            &ep[field],
            Tol::Exact,
            &format!("{what} params.{field}"),
        )?;
    }
    if !exp["orientation"].is_null() {
        nums(
            &ball.initial_orientation.pos,
            &exp["orientation"]["pos"],
            tol,
            &format!("{what} orientation.pos"),
        )?;
        nums(
            &ball.initial_orientation.sphere,
            &exp["orientation"]["sphere"],
            tol,
            &format!("{what} orientation.sphere"),
        )?;
    }
    Ok(())
}

fn check_balls_exact(balls: &IndexMap<String, Ball>, exp: &Value) -> R<()> {
    let exp = exp.as_array().unwrap();
    if balls.len() != exp.len() {
        return Err(format!("{} balls, expected {}", balls.len(), exp.len()));
    }
    for (i, (ball, e)) in balls.values().zip(exp).enumerate() {
        check_ball_exact(ball, e, &format!("ball {i}"))?;
    }
    Ok(())
}

fn kwargs_of(v: &Value) -> LayoutKwargs {
    LayoutKwargs {
        spacing_factor: v.get("spacing_factor").map(f64_of),
        seed: v.get("seed").map(|s| s.as_i64().unwrap() as i128),
    }
}

// ---------------------------------------------------------------------------
// Upstream tests: tests/test_layouts.py
// ---------------------------------------------------------------------------

#[test]
fn test_get_ball_ids() {
    let anchor = (0.5, 0.5);
    let trans = Jump::UP(1);
    let ball_pos_1 = BallPos::new(trans.clone(), anchor.into(), ids(&["1", "2"]));
    let ball_pos_2 = BallPos::new(trans, anchor.into(), ids(&["1", "3", "4"]));

    let result = _get_ball_ids(&[ball_pos_1, ball_pos_2]);
    assert_eq!(result, ids(&["1", "2", "3", "4"]));
}

#[test]
fn test_get_anchor_translation_direct() {
    // BallPos directly references an Anchor
    let anchor = (0.5, 0.5);
    let trans = Jump::UP(1);
    let ball_pos = BallPos::new(trans.clone(), anchor.into(), ids(&["1"]));

    let (anchor_result, translation_result) = _get_anchor_translation(&ball_pos);
    assert_eq!(anchor_result, anchor);
    assert_eq!(translation_result, trans);
}

#[test]
fn test_get_anchor_translation_multi_level() {
    // Multiple levels of positions before reaching the Anchor
    let anchor = (0.5, 0.5);
    let trans1 = Jump::UP(1);
    let pos1 = Pos::new(trans1.clone(), anchor.into());
    let trans2 = Jump::LEFT(1);
    let pos2 = Pos::new(trans2.clone(), pos1.into());
    let trans3 = Jump::DOWN(1);
    let ball_pos = BallPos::new(trans3.clone(), pos2.into(), ids(&["1"]));

    let (anchor_result, translation_result) = _get_anchor_translation(&ball_pos);
    assert_eq!(anchor_result, anchor);
    let expected: Vec<Translation> = [trans3, trans2, trans1].concat();
    assert_eq!(translation_result, expected);
}

#[test]
fn test_get_anchor_translation_mixed_hierarchy() {
    // A mix of Pos and BallPos in the parent hierarchy
    let anchor = (0.5, 0.5);
    let trans1 = Jump::UP(1);
    let pos1 = Pos::new(trans1.clone(), anchor.into());
    let trans2 = Jump::LEFT(1);
    let ball_pos1 = BallPos::new(trans2.clone(), pos1.into(), ids(&["1"]));
    let trans3 = Jump::DOWN(1);
    let ball_pos2 = BallPos::new(trans3.clone(), ball_pos1.into(), ids(&["2"]));

    let (anchor_result, translation_result) = _get_anchor_translation(&ball_pos2);
    assert_eq!(anchor_result, anchor);
    let expected: Vec<Translation> = [trans3, trans2, trans1].concat();
    assert_eq!(translation_result, expected);
}

#[test]
fn test_get_translation() {
    // radius 10; (directions, expected x, expected y)
    let radius = 10.0;
    let a = 3.0f64.sqrt();
    let cases: Vec<(Vec<Dir>, f64, f64)> = vec![
        (vec![Dir::LEFT], -20.0, 0.0),
        (vec![Dir::RIGHT], 20.0, 0.0),
        (vec![Dir::UP], 0.0, 20.0),
        (vec![Dir::DOWN], 0.0, -20.0),
        (vec![Dir::UPRIGHT], 10.0, 10.0 * a),
        (vec![Dir::DOWNRIGHT], 10.0, -10.0 * a),
        (vec![Dir::UPLEFT], -10.0, 10.0 * a),
        (vec![Dir::DOWNLEFT], -10.0, -10.0 * a),
        // Neutralizations
        (vec![Dir::LEFT, Dir::RIGHT], 0.0, 0.0),
        (vec![Dir::UP, Dir::DOWN], 0.0, 0.0),
        (vec![Dir::UPLEFT, Dir::DOWNRIGHT], 0.0, 0.0),
        (vec![Dir::UPRIGHT, Dir::DOWNLEFT], 0.0, 0.0),
    ];
    for (directions, expected_x, expected_y) in cases {
        let (mut x, mut y) = (0.0, 0.0);
        for direction in &directions {
            let trans = vec![Translation::Dir(*direction)];
            let (dx, dy) = Jump::eval(&trans, radius);
            x += dx;
            y += dy;
        }
        assert_eq!(x, expected_x, "{directions:?}");
        assert_eq!(y, expected_y, "{directions:?}");
    }
}

const SPACING_FACTOR: f64 = 0.1;

fn get_two_ball_rack(seed: Option<i128>) -> IndexMap<String, Ball> {
    let ball_params = BallParams {
        R: 0.03,
        ..BallParams::default()
    };
    let ball_one = BallPos::new(vec![], (0.5, 0.5).into(), ids(&["1", "2"]));
    let two = BallPos::new(Jump::LEFT(1), ball_one.clone().into(), ids(&["1", "2"]));
    generate_layout(
        &[ball_one, two],
        &Table::default(TableType::POCKET).unwrap(),
        None,
        Some(ball_params),
        SPACING_FACTOR,
        seed,
    )
    .unwrap()
}

#[test]
fn test_wiggle() {
    let _g = lock();
    for _ in 0..1000 {
        let rack = get_two_ball_rack(None);
        let ball1 = &rack["1"];
        let ball2 = &rack["2"];
        let diff: [f64; 3] = std::array::from_fn(|i| ball1.state.rvw[0][i] - ball2.state.rvw[0][i]);
        let distance = norm3d(&diff) - 2.0 * ball1.params.R;

        // Distance always greater than 0
        assert!(distance > 0.0);

        // Distance never greater than 4 * R * spacing_factor
        assert!(distance < 4.0 * SPACING_FACTOR * ball1.params.R);
    }
}

struct SeedTestResult {
    ascending_order: bool,
    ball1_pos: [f64; 3],
    ball2_pos: [f64; 3],
}

impl SeedTestResult {
    fn from_rack(balls: &IndexMap<String, Ball>) -> SeedTestResult {
        SeedTestResult {
            ascending_order: balls["1"].state.rvw[0][0] < balls["2"].state.rvw[0][0],
            ball1_pos: balls["1"].state.rvw[0],
            ball2_pos: balls["2"].state.rvw[0],
        }
    }
}

#[test]
fn test_seed() {
    let _g = lock();
    // Random seed
    let results_random_seed: Vec<SeedTestResult> = (0..20)
        .map(|_| SeedTestResult::from_rack(&get_two_ball_rack(None)))
        .collect();

    let all_ascending = results_random_seed.iter().all(|r| r.ascending_order);
    let all_descending = results_random_seed.iter().all(|r| !r.ascending_order);

    // Random, so odds of this is 1/2^19
    assert!(!all_ascending && !all_descending);

    // Random, so positional perturbations (wiggle) ensure different vectors each trial
    for (i, r1) in results_random_seed.iter().enumerate() {
        for r2 in &results_random_seed[i + 1..] {
            assert_ne!(r1.ball1_pos, r2.ball1_pos);
            assert_ne!(r1.ball2_pos, r2.ball2_pos);
        }
    }

    // Fixed seed
    let results_fixed_seed: Vec<SeedTestResult> = (0..20)
        .map(|_| SeedTestResult::from_rack(&get_two_ball_rack(Some(42))))
        .collect();

    let all_ascending = results_fixed_seed.iter().all(|r| r.ascending_order);
    let all_descending = results_fixed_seed.iter().all(|r| !r.ascending_order);

    // Fixed, so ball order is preserved
    assert!(all_ascending || all_descending);

    // Fixed, so positions are identical
    for (i, r1) in results_fixed_seed.iter().enumerate() {
        for r2 in &results_fixed_seed[i + 1..] {
            assert_eq!(r1.ball1_pos, r2.ball1_pos);
            assert_eq!(r1.ball2_pos, r2.ball2_pos);
        }
    }
}

fn rack_no_overlapping_balls(game_type: GameType) {
    let _g = lock();
    // Generate 200 racks and verify no balls are overlapping.
    for _ in 0..200 {
        let ball_params = BallParams::default_for(game_type);
        let rack = get_rack(
            game_type,
            &Table::default(TableType::POCKET).unwrap(),
            Some(ball_params),
            None,
            1e-5, // Small spacing factor to more likely expose issues
        )
        .unwrap();

        let balls: Vec<&Ball> = rack.values().collect();
        for (i, ball1) in balls.iter().enumerate() {
            for (j, ball2) in balls.iter().enumerate() {
                if i >= j {
                    continue;
                }
                assert!(
                    !is_overlapping(
                        &ball1.state.rvw,
                        &ball2.state.rvw,
                        ball_params.R,
                        ball_params.R,
                        0.0
                    ),
                    "Balls {} and {} are overlapping in {game_type} rack",
                    ball1.id,
                    ball2.id
                );
            }
        }
    }
}

#[test]
fn test_rack_no_overlapping_balls_eightball() {
    rack_no_overlapping_balls(GameType::EIGHTBALL);
}

#[test]
fn test_rack_no_overlapping_balls_nineball() {
    rack_no_overlapping_balls(GameType::NINEBALL);
}

#[test]
fn test_rack_no_overlapping_balls_snooker() {
    rack_no_overlapping_balls(GameType::SNOOKER);
}

// ---------------------------------------------------------------------------
// Fixtures: layouts/
// ---------------------------------------------------------------------------

#[test]
fn fixture_dir_translation_map() {
    let v = fixtures::load_json("layouts/jump.json");
    let map = Dir::translation_map();
    let exp = v["dir_translation_map"].as_object().unwrap();
    assert_eq!(map.len(), exp.len());
    for (dir, (x, y)) in &map {
        let e = f64s(&exp[dir.value()]);
        assert_eq!([*x, *y], [e[0], e[1]], "{dir}");
    }
    // upstream's insertion order
    let order: Vec<&str> = map.keys().map(|d| d.value()).collect();
    assert_eq!(
        order,
        [
            "left",
            "right",
            "up",
            "down",
            "upright",
            "downright",
            "upleft",
            "downleft"
        ]
    );
}

#[test]
fn fixture_jump_eval() {
    let v = fixtures::load_json("layouts/jump.json");
    let mut failures = vec![];
    for (i, case) in v["cases"].as_array().unwrap().iter().enumerate() {
        let r = case["in"]["R"].as_f64().unwrap();
        let translations: Vec<Translation> = case["translations"]
            .as_array()
            .unwrap()
            .iter()
            .map(translation_of)
            .collect();
        let jump = case["in"]["jump"].as_str().unwrap();
        let q = case["in"]["quantity"].as_i64();
        // The constructor produces the translations the oracle recorded (angles bitwise).
        let built: Option<Vec<Translation>> = q.map(|q| match jump {
            "LEFT" => Jump::LEFT(q),
            "RIGHT" => Jump::RIGHT(q),
            "UP" => Jump::UP(q),
            "DOWN" => Jump::DOWN(q),
            "UPLEFT" => Jump::UPLEFT(q),
            "UPRIGHT" => Jump::UPRIGHT(q),
            "DOWNRIGHT" => Jump::DOWNRIGHT(q),
            "DOWNLEFT" => Jump::DOWNLEFT(q),
            "ANGLE" => Jump::ANGLE(case["in"]["degrees"].as_f64().unwrap(), q),
            other => panic!("unknown jump {other}"),
        });
        if let Some(built) = &built
            && *built != translations
        {
            failures.push(format!(
                "case {i}: translations {built:?} != {translations:?}"
            ));
            continue;
        }
        let (dx, dy) = Jump::eval(&translations, r);
        let tol = if translations
            .iter()
            .any(|t| matches!(t, Translation::Angle(_)))
        {
            Tol::Unit
        } else {
            Tol::Exact
        };
        if let Err(e) = nums(&[dx, dy], &case["out"], tol, "eval") {
            failures.push(format!("case {i}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn blueprint_of(game: GameType, table: &Table) -> Vec<BallPos> {
    match game {
        GameType::NINEBALL => nine_ball_blueprint(),
        GameType::EIGHTBALL => eight_ball_blueprint(),
        GameType::THREECUSHION => three_cushion_blueprint(),
        GameType::SUMTOTHREE => sum_to_three_blueprint(),
        GameType::SNOOKER => snooker_blueprint(
            table,
            &BallParams::default_for(GameType::SNOOKER),
            pooltool::layouts::DEFAULT_SPACING_FACTOR,
        )
        .unwrap(),
    }
}

#[test]
fn fixture_blueprints() {
    for slug in [
        "eightball",
        "nineball",
        "snooker",
        "sumtothree",
        "threecushion",
    ] {
        let v = fixtures::load_json(&format!("layouts/blueprint_{slug}.json"));
        let game = game_of(&v["game"]);
        let table = table_named(str_of(&v["table"]));
        let blueprint = blueprint_of(game, &table);
        let exp = v["positions"].as_array().unwrap();
        assert_eq!(blueprint.len(), exp.len(), "{slug}");
        for (i, (pos, e)) in blueprint.iter().zip(exp).enumerate() {
            assert_eq!(&ball_pos_json(pos), e, "{slug} position {i}");
        }
    }
}

#[test]
fn snooker_colors_in_upstream_order() {
    let colors = snooker_color_locs();
    let names: Vec<&str> = colors.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["white", "yellow", "green", "brown", "blue", "black", "pink"]
    );
    assert_eq!(
        colors["white"].relative_to,
        RelativeTo::Anchor((7.0 / 12.0, 0.2045))
    );
    assert_eq!(
        colors["black"].relative_to,
        RelativeTo::Anchor((0.5, 10.0 / 11.0))
    );
}

/// Slot positions exactly; ids only where the oracle's hash seed does not matter (see the header).
fn check_rack_hashseed(
    balls: &IndexMap<String, Ball>,
    exp: &Value,
    blueprint: &[BallPos],
) -> R<()> {
    let exp = exp.as_array().unwrap();
    if balls.len() != exp.len() || balls.len() != blueprint.len() {
        return Err(format!(
            "{} balls, {} expected, {} slots",
            balls.len(),
            exp.len(),
            blueprint.len()
        ));
    }
    let mut mine = BTreeSet::new();
    let mut theirs = BTreeSet::new();
    for (i, ((ball, e), slot)) in balls.values().zip(exp).zip(blueprint).enumerate() {
        nums(&ball.xyz(), &e["xyz"], Tol::Unit, &format!("slot {i} xyz"))?;
        let their_id = str_of(&e["id"]);
        if !slot.ids.contains(&ball.id) || !slot.ids.contains(their_id) {
            return Err(format!("slot {i}: {} / {their_id} not allowed", ball.id));
        }
        if slot.ids.len() == 1 && ball.id != their_id {
            return Err(format!("slot {i}: id {} expected {their_id}", ball.id));
        }
        mine.insert(ball.id.clone());
        theirs.insert(their_id.to_string());
        if !e["params"].is_null() {
            check_ball_rest(
                ball,
                &serde_json::json!({"s": e["s"], "ballset": e["ballset"], "params": e["params"],
                                    "orientation": null}),
                Tol::Exact,
                &format!("slot {i}"),
            )?;
        }
    }
    if mine != theirs {
        return Err(format!("id sets differ: {mine:?} vs {theirs:?}"));
    }
    Ok(())
}

#[test]
fn fixture_racks() {
    let _g = lock();
    let v = fixtures::load_json("layouts/racks.json");
    let racks = v["racks"].as_array().unwrap();
    assert_eq!(racks.len(), 120);
    let mut failures = vec![];
    for (i, rack) in racks.iter().enumerate() {
        let game = game_of(&rack["game"]);
        let table = table_named(str_of(&rack["table"]));
        seed_globals(rack["seed"].as_u64().unwrap());
        let spacing = f64_of(&rack["spacing_factor"]);
        let balls = get_rack(game, &table, None, None, spacing).unwrap();
        let blueprint = blueprint_of(game, &table);
        if let Err(e) = check_rack_hashseed(&balls, &rack["balls"], &blueprint) {
            failures.push(format!("rack {i} ({game}, seed {}): {e}", rack["seed"]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

#[test]
fn fixture_racks_other_tables() {
    let _g = lock();
    let v = fixtures::load_json("layouts/racks_other_tables.json");
    let racks = v["racks"].as_array().unwrap();
    assert_eq!(racks.len(), 45);
    let mut failures = vec![];
    for (i, rack) in racks.iter().enumerate() {
        let game = game_of(&rack["game"]);
        let table = table_named(str_of(&rack["table"]));
        seed_globals(rack["seed"].as_u64().unwrap());
        let got = get_rack(game, &table, None, None, 1e-3);
        let res: R<()> = match (got, rack.get("error")) {
            (Ok(balls), None) => {
                let blueprint = blueprint_of(game, &table);
                check_rack_hashseed(&balls, &rack["balls"], &blueprint)
            }
            (Err(e), Some(name)) if e.python_name() == str_of(name) => Ok(()),
            (Err(e), other) => Err(format!(
                "raised {} ({e}), expected {other:?}",
                e.python_name()
            )),
            (Ok(_), Some(name)) => Err(format!("returned, expected {name}")),
        };
        if let Err(e) = res {
            failures.push(format!("rack {i} ({game} on {}): {e}", rack["table"]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn fixture_generate_layout() {
    let _g = lock();
    let v = fixtures::load_json("layouts/generate_layout.json");
    let table = table_named("7 Ft Showood");
    let blueprint = nine_ball_blueprint();
    for (i, case) in v["cases"].as_array().unwrap().iter().enumerate() {
        let seed = case["seed_arg"].as_i64().map(i128::from);
        seed_globals(case["global_seed_if_none"].as_u64().unwrap());
        let r = f64_of(&case["R"]);
        // the oracle passed the eight-ball or the snooker params (by radius)
        let params = if r == 0.028575 {
            BallParams::default_for(GameType::EIGHTBALL)
        } else {
            BallParams::default_for(GameType::SNOOKER)
        };
        let balls = generate_layout(&blueprint, &table, None, Some(params), 1e-3, seed).unwrap();
        let exp: Vec<Value> = case["balls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                serde_json::json!({"id": b["id"], "xyz": b["xyz"], "s": 0, "ballset": null,
                                       "params": null})
            })
            .collect();
        check_rack_hashseed(&balls, &Value::Array(exp), &blueprint)
            .unwrap_or_else(|e| panic!("case {i}: {e}"));
    }
}

// ---------------------------------------------------------------------------
// Fixtures: c11/
// ---------------------------------------------------------------------------

#[test]
fn fixture_c11_racks() {
    let _g = lock();
    let table = fixtures::load_table("c11/racks.json");
    let raw = fixtures::load_json("c11/racks.json");
    let streams: Vec<Value> = raw["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["streams"].clone())
        .collect();
    fixtures::run_table(&table, |case| {
        let inp = &case.input;
        let game = game_of(&inp["game"]);
        let table = table_named(str_of(&inp["table"]));
        seed_globals(inp["global_seed"].as_u64().unwrap());
        let outcome = get_rack(
            game,
            &table,
            params_named(str_of(&inp["ball_params"])),
            ballset_named(&inp["ballset"]),
            f64_of(&inp["spacing_factor"]),
        );
        fixtures::check_outcome(case, outcome, check_balls_exact)?;
        check_streams(&streams[case.index])
    });
}

#[test]
fn fixture_c11_rack_functions() {
    let _g = lock();
    let table = fixtures::load_table("c11/rack_functions.json");
    let raw = fixtures::load_json("c11/rack_functions.json");
    let streams: Vec<Value> = raw["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["streams"].clone())
        .collect();
    fixtures::run_table(&table, |case| {
        let inp = &case.input;
        let game = game_of(&inp["game"]);
        let table = table_named(str_of(&inp["table"]));
        seed_globals(inp["global_seed"].as_u64().unwrap());
        let outcome = _game_rack_map(game)(&table, None, None, kwargs_of(&inp["kwargs"]));
        fixtures::check_outcome(case, outcome, check_balls_exact)?;
        check_streams(&streams[case.index])
    });
}

#[test]
fn fixture_c11_generate_layout() {
    let _g = lock();
    let table = fixtures::load_table("c11/generate_layout.json");
    let raw = fixtures::load_json("c11/generate_layout.json");
    let streams: Vec<Value> = raw["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["streams"].clone())
        .collect();
    fixtures::run_table(&table, |case| {
        let inp = &case.input;
        let blueprint = decode_blueprint(&inp["blueprint"]);
        let t = table_named(str_of(&inp["table"]));
        seed_globals(inp["global_seed"].as_u64().unwrap());
        let seed = inp["seed"].as_i64().map(i128::from);
        let outcome = generate_layout(
            &blueprint,
            &t,
            ballset_named(&inp["ballset"]),
            params_named(str_of(&inp["ball_params"])),
            f64_of(&inp["spacing_factor"]),
            seed,
        );
        fixtures::check_outcome(case, outcome, check_balls_exact)?;
        check_streams(&streams[case.index])
    });
}

#[test]
fn fixture_c11_wiggle() {
    let _g = lock();
    let table = fixtures::load_table("c11/wiggle.json");
    let raw = fixtures::load_json("c11/wiggle.json");
    fixtures::run_table(&table, |case| {
        let inp = &case.input;
        np_random::seed(inp["seed"].as_u64().unwrap() as u32);
        let (x, y) = _wiggle(f64_of(&inp["x"]), f64_of(&inp["y"]), f64_of(&inp["spacer"]));
        nums(&[x, y], case.out.as_ref().unwrap(), Tol::Unit, "wiggle")?;
        // the python stream is untouched by _wiggle; only numpy's position is checked
        let n = np_random::rand();
        num(
            n,
            &raw["cases"][case.index]["streams"]["numpy"],
            Tol::Exact,
            "numpy stream",
        )
    });
}

#[test]
fn fixture_c11_jump_eval() {
    let table = fixtures::load_table("c11/jump_eval.json");
    fixtures::run_table(&table, |case| {
        let inp = &case.input;
        let out = case.out.as_ref().unwrap();
        if let (Some(ts), Some(_)) = (inp.get("translations"), inp.get("R")) {
            let t: Vec<Translation> = ts.as_array().unwrap().iter().map(translation_of).collect();
            let (dx, dy) = Jump::eval(&t, f64_of(&inp["R"]));
            let tol = if t.iter().any(|t| matches!(t, Translation::Angle(_))) {
                Tol::Unit
            } else {
                Tol::Exact
            };
            return nums(&[dx, dy], out, tol, "eval");
        }
        let built = if let Some(jump) = inp.get("jump") {
            let q = inp["quantity"].as_i64().unwrap();
            match str_of(jump) {
                "LEFT" => Jump::LEFT(q),
                "RIGHT" => Jump::RIGHT(q),
                "UPLEFT" => Jump::UPLEFT(q),
                "DOWNRIGHT" => Jump::DOWNRIGHT(q),
                other => panic!("unknown jump {other}"),
            }
        } else {
            Jump::ANGLE(f64_of(&inp["degrees"]), 1)
        };
        let expected: Vec<Translation> =
            out.as_array().unwrap().iter().map(translation_of).collect();
        // NaN angles: compare bit patterns of the translation lists
        let same = built.len() == expected.len()
            && built.iter().zip(&expected).all(|(a, b)| match (a, b) {
                (Translation::Angle(x), Translation::Angle(y)) => {
                    (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
                }
                (a, b) => a == b,
            });
        if same {
            Ok(())
        } else {
            Err(format!("{built:?} != {expected:?}"))
        }
    });
}

// ---------------------------------------------------------------------------
// Quirks and unit tests
// ---------------------------------------------------------------------------

#[test]
fn quirk_eight_ball_rack_ignores_ball_params() {
    // Q-L1: `_get_eight_ball_rack` never forwards `ball_params` to `generate_layout`.
    let _g = lock();
    let table = Table::default(TableType::POCKET).unwrap();
    let snooker = BallParams::default_for(GameType::SNOOKER);
    seed_globals(3);
    let with_params = get_rack(GameType::EIGHTBALL, &table, Some(snooker), None, 1e-3).unwrap();
    seed_globals(3);
    let without = get_rack(GameType::EIGHTBALL, &table, None, None, 1e-3).unwrap();
    for (a, b) in with_params.values().zip(without.values()) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.xyz(), b.xyz());
        assert_eq!(a.params, BallParams::default());
    }
    // the other games do use them
    seed_globals(3);
    let nine = get_rack(GameType::NINEBALL, &table, Some(snooker), None, 1e-3).unwrap();
    assert!(nine.values().all(|b| b.params == snooker));
}

#[test]
fn quirk_seed_out_of_range_fails_after_python_seed() {
    // Q-L2: `random.seed(seed)` runs before `np.random.seed(seed)`, which rejects seeds outside
    // 0..2**32; the Python generator stays seeded.
    let _g = lock();
    let table = Table::default(TableType::POCKET).unwrap();
    let blueprint = nine_ball_blueprint();
    for seed in [-1i128, 1 << 32, 1 << 40] {
        py_random::seed(5);
        let err = generate_layout(&blueprint, &table, None, None, 1e-3, Some(seed)).unwrap_err();
        assert!(matches!(err, Error::Value(_)), "{seed}: {err}");
        py_random::seed(seed);
        let expected = py_random::random();
        // generate_layout seeded the Python generator with `seed` before failing
        py_random::seed(5);
        let _ = generate_layout(&blueprint, &table, None, None, 1e-3, Some(seed));
        assert_eq!(py_random::random(), expected, "seed {seed}");
    }
}

#[test]
fn unsatisfiable_blueprint_is_an_assertion_error() {
    let _g = lock();
    let table = Table::default(TableType::POCKET).unwrap();
    let blueprint = [
        BallPos::new(vec![], (0.5, 0.25).into(), ids(&["a"])),
        BallPos::new(vec![], (0.5, 0.75).into(), ids(&["a"])),
    ];
    let err = generate_layout(&blueprint, &table, None, None, 1e-3, Some(1)).unwrap_err();
    assert!(matches!(err, Error::Assertion(_)));
    let err = generate_layout(
        &[BallPos::new(vec![], (0.5, 0.25).into(), IndexSet::new())],
        &table,
        None,
        None,
        1e-3,
        Some(1),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Assertion(_)));
}

#[test]
fn empty_blueprint_gives_no_balls() {
    let _g = lock();
    let table = Table::default(TableType::POCKET).unwrap();
    assert!(
        generate_layout(&[], &table, None, None, 1e-3, None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn ball_cluster_blueprint_chains_relative_positions() {
    let seed = BallPos::new(vec![], (0.5, 0.75).into(), ids(&["1"]));
    let bp = ball_cluster_blueprint(
        seed.clone(),
        vec![
            (Jump::UPLEFT(1), ids(&["2"])),
            (Jump::RIGHT(2), ids(&["3"])),
        ],
    );
    assert_eq!(bp.len(), 3);
    assert_eq!(bp[0], seed);
    // each entry is relative to the one before it
    assert_eq!(bp[1].relative_to, RelativeTo::from(bp[0].clone()));
    assert_eq!(bp[2].relative_to, RelativeTo::from(bp[1].clone()));
    let (anchor, translation) = _get_anchor_translation(&bp[2]);
    assert_eq!(anchor, (0.5, 0.75));
    assert_eq!(translation, [Jump::RIGHT(2), Jump::UPLEFT(1)].concat());
    assert_eq!(bp[2].loc(), &Jump::RIGHT(2)[..]);
}

#[test]
fn jump_angle_is_numpy_radians() {
    // np.radians(x) = x * (pi / 180)
    for degrees in [0.0, 30.0, 60.0, 90.0, 123.4, -45.0, 1e6] {
        let expected = degrees * (std::f64::consts::PI / 180.0);
        assert_eq!(
            Jump::ANGLE(degrees, 2),
            vec![Translation::Angle(expected); 2]
        );
    }
    // negative quantities give an empty list, as `[x] * -1`
    assert!(Jump::LEFT(-1).is_empty());
    assert!(Jump::ANGLE(10.0, 0).is_empty());
}

#[test]
fn rack_with_ballset_and_params_arguments() {
    let _g = lock();
    let table = Table::default(TableType::POCKET).unwrap();
    let billiard = get_ballset("billiard").unwrap();
    seed_globals(1);
    let rack = get_rack(
        GameType::NINEBALL,
        &table,
        None,
        Some(billiard.clone()),
        1e-3,
    )
    .unwrap();
    assert!(rack.values().all(|b| b.ballset.as_ref() == Some(&billiard)));
    // sum to three has no default ballset
    seed_globals(1);
    let rack = get_rack(
        GameType::SUMTOTHREE,
        &table_named("Sum to Three (work in progress)"),
        None,
        None,
        1e-3,
    )
    .unwrap();
    assert!(rack.values().all(|b| b.ballset.is_none()));
    // a rack function through the kwargs path
    seed_globals(1);
    let rack = _get_eight_ball_rack(
        &table,
        None,
        None,
        LayoutKwargs {
            spacing_factor: Some(0.0),
            seed: Some(7),
        },
    )
    .unwrap();
    assert_eq!(rack.len(), 16);
}
