//! Tests of work package C10: AI aim and pot (`ai/aim/*`, `ai/pot/*`).
//!
//! * Fixtures of the oracle (`fixtures/unit/ai/*.json`, all cases, all eight
//!   tables): `aim.at_pos`, `aim.at_ball`, `pot.calc_potting_angle`,
//!   `calc_shadow_ball_center`, `get_potting_point`, `viable_pockets`,
//!   `pick_easiest_pot`, `open_pockets`. Tolerances (CONTRACT 5.6): `Unit` for one
//!   call of a kernel, `Iter` for the bisection of `at_ball`, and
//!   `Close { rtol: 0, atol: 1e-12 }` for `angle_between_vectors` and everything
//!   built on it (the potting point of a corner pocket and what follows from it).
//! * Upstream has no pytest file for these two modules (`at_ball` is exercised by
//!   `tests/evolution/event_based/test_simulate.py`, which belongs to C28).
//! * Unit tests for every quirk of the package (Q-A2, Q-A3, Q-A5, Q-A6, Q-P1,
//!   Q-P3 and the lookups that raise `KeyError`).

#![allow(non_snake_case)]

use pooltool::ai::aim::{
    at_ball, at_ball_balls, at_ball_system, at_pos, at_pos_ball, at_pos_system,
};
use pooltool::ai::pot::PottingConfig;
use pooltool::ai::pot::core::{
    POCKET_JAW_MAP, angle_between_vectors, ball_ids_occluding_ballpath, calc_cut_angle,
    calc_potting_angle, calc_shadow_ball_center, get_potting_point, is_jaw_in_way,
    is_object_ball_occluded, is_pocket_occluded, is_room_for_cue_ball, open_pockets,
    pick_easiest_pot, potting_point_jaw_treatment, potting_point_side, required_precision,
    viable_pockets,
};
use pooltool::constants::{POCKETED, STATIONARY};
use pooltool::error::{Error, Result};
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::TableName;
use pooltool::objects::table::datatypes::Table;
use pooltool::serialize::{SerializeFormat, Structure, Value};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Case, check_outcome, load_table, run_table};
use pooltool::testkit::tol::{Tol, check_slice};
use serde_json::Value as J;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The tolerance of everything built on `angle_between_vectors` (CONTRACT 5.6).
const CLOSE: Tol = Tol::Close {
    rtol: 0.0,
    atol: 1e-12,
};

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

fn orientation() -> BallOrientation {
    BallOrientation {
        pos: [1.0; 4],
        sphere: [1.0; 4],
    }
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
        initial_orientation: orientation(),
        history: BallHistory::default(),
        history_cts: BallHistory::default(),
    }
}

fn table_named(name: &str) -> Table {
    Table::prebuilt(TableName::from_value(name).unwrap()).unwrap()
}

/// `{"cue", "table": {"name", ..}, "balls": [..]}` of the oracle.
fn system_of(d: &J) -> System {
    let cue = Cue::structure(&to_value(&d["cue"]), SerializeFormat::JSON).expect("cue");
    let balls: Vec<Ball> = d["balls"].as_array().unwrap().iter().map(ball_of).collect();
    System::from_ball_list(
        cue,
        table_named(d["table"]["name"].as_str().unwrap()),
        balls,
    )
    .expect("system")
}

fn pt2(v: &J) -> [f64; 2] {
    let a = v.as_array().unwrap();
    [f(&a[0]), f(&a[1])]
}

/// A ball of the eight-ball set at `(x, y)` in motion state `s`.
fn make_ball(id: &str, x: f64, y: f64, s: i64) -> Ball {
    let params = BallParams::default_for(GameType::EIGHTBALL);
    Ball {
        id: id.to_string(),
        state: BallState::new([[x, y, params.R], [0.0; 3], [0.0; 3]], s, 0.0),
        params,
        ballset: None,
        initial_orientation: orientation(),
        history: BallHistory::default(),
        history_cts: BallHistory::default(),
    }
}

fn scene(balls: Vec<Ball>) -> System {
    System::from_ball_list(
        Cue {
            cue_ball_id: "cue".to_string(),
            ..Cue::default()
        },
        table_named("7 Ft Showood"),
        balls,
    )
    .expect("system")
}

/// The usual two-ball scene: cue ball low, object ball up the table.
fn two_balls() -> System {
    scene(vec![
        make_ball("cue", 0.5, 0.6, STATIONARY),
        make_ball("1", 0.5, 1.4, STATIONARY),
    ])
}

fn is_error(r: Result<f64>, class: &str) -> bool {
    matches!(r, Err(e) if e.python_name() == class)
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

#[test]
fn fixture_aim_at_pos() {
    let table = load_table("unit/ai/aim_at_pos.json");
    run_table(&table, |case| {
        let cue_ball = ball_of(&case.input["cue_ball"]);
        let pos = fixtures::vec3(&case.input["pos"]);
        check_outcome(case, Ok(at_pos_ball(&cue_ball, &pos)), |got, out| {
            check_slice(&[*got], &[f(out)], Tol::Unit, "phi")
        })
    });
}

#[test]
fn fixture_aim_at_ball() {
    let table = load_table("unit/ai/aim_at_ball.json");
    run_table(&table, |case| {
        let cue_ball = ball_of(&case.input["cue_ball"]);
        let object_ball = ball_of(&case.input["object_ball"]);
        let cut = f(&case.input["cut"]);
        check_outcome(
            case,
            at_ball_balls(&cue_ball, &object_ball, cut),
            |got, out| check_slice(&[*got], &[f(out)], Tol::Iter, "phi"),
        )
    });
}

/// `at_ball(system, ball_id, cut)` is the same function behind the system form.
#[test]
fn fixture_aim_at_ball_system_form() {
    let table = load_table("unit/ai/aim_at_ball.json");
    run_table(&table, |case| {
        let cue_ball = ball_of(&case.input["cue_ball"]);
        let object_ball = ball_of(&case.input["object_ball"]);
        let cut = f(&case.input["cut"]);
        let cue = Cue {
            cue_ball_id: cue_ball.id.clone(),
            ..Cue::default()
        };
        let object_id = object_ball.id.clone();
        let system = System::from_ball_list(
            cue,
            table_named("7 Ft Showood"),
            vec![cue_ball, object_ball],
        )
        .map_err(|e| e.to_string())?;
        check_outcome(case, at_ball(&system, &object_id, cut), |got, out| {
            check_slice(&[*got], &[f(out)], Tol::Iter, "phi")
        })
    });
}

fn pot_scalar_case(case: &Case) -> (Ball, Ball, Table, String) {
    (
        ball_of(&case.input["cue_ball"]),
        ball_of(&case.input["object_ball"]),
        table_named(case.input["table"].as_str().unwrap()),
        case.input["pocket"].as_str().unwrap().to_string(),
    )
}

#[test]
fn fixture_pot_calc_potting_angle() {
    let table = load_table("unit/ai/pot_calc_potting_angle.json");
    run_table(&table, |case| {
        let (cue, ball, t, pid) = pot_scalar_case(case);
        let out = calc_potting_angle(&cue, &ball, &t, &t.pockets[&pid]);
        check_outcome(case, out, |got, exp| {
            check_slice(&[*got], &[f(exp)], CLOSE, "phi")
        })
    });
}

#[test]
fn fixture_pot_calc_shadow_ball_center() {
    let table = load_table("unit/ai/pot_calc_shadow_ball_center.json");
    run_table(&table, |case| {
        let (_, ball, t, pid) = pot_scalar_case(case);
        let out = calc_shadow_ball_center(&ball, &t, &t.pockets[&pid]);
        check_outcome(case, out, |got, exp| {
            check_slice(got, &pt2(exp), CLOSE, "shadow ball center")
        })
    });
}

#[test]
fn fixture_pot_get_potting_point() {
    let table = load_table("unit/ai/pot_get_potting_point.json");
    run_table(&table, |case| {
        let (_, ball, t, pid) = pot_scalar_case(case);
        let out = get_potting_point(&ball, &t, &t.pockets[&pid]);
        check_outcome(case, out, |got, exp| {
            check_slice(got, &pt2(exp), CLOSE, "potting point")
        })
    });
}

fn object_ball_of_case<'a>(system: &'a System, case: &Case) -> &'a Ball {
    &system.balls[case.input["object_ball"].as_str().unwrap()]
}

#[test]
fn fixture_pot_viable_pockets() {
    let table = load_table("unit/ai/pot_viable_pockets.json");
    run_table(&table, |case| {
        let system = system_of(&case.input["system"]);
        let ball = object_ball_of_case(&system, case);
        let balls: Vec<&Ball> = system.balls.values().collect();
        let cue = &system.balls["cue"];
        let out = viable_pockets(cue, ball, &system.table, &balls, None);
        check_outcome(case, out, |got, exp| {
            let exp = exp.as_array().unwrap();
            if got.len() != exp.len() {
                return Err(format!("{} pockets, expected {}", got.len(), exp.len()));
            }
            for ((id, precision), e) in got.iter().zip(exp) {
                let e = e.as_array().unwrap();
                if id != e[0].as_str().unwrap() {
                    return Err(format!("pocket {id}, expected {}", e[0]));
                }
                check_slice(&[*precision], &[f(&e[1])], CLOSE, "precision")?;
            }
            Ok(())
        })
    });
}

#[test]
fn fixture_pot_pick_easiest_pot() {
    let table = load_table("unit/ai/pot_pick_easiest_pot.json");
    run_table(&table, |case| {
        let system = system_of(&case.input["system"]);
        let ball = object_ball_of_case(&system, case);
        let out = pick_easiest_pot(&system, ball).map(|p| p.map(|p| p.id));
        check_outcome(case, out, |got, exp| match (got, exp) {
            (None, J::Null) => Ok(()),
            (Some(id), J::String(e)) if id == e => Ok(()),
            _ => Err(format!("{got:?}, expected {exp}")),
        })
    });
}

#[test]
fn fixture_pot_open_pockets() {
    let table = load_table("unit/ai/pot_open_pockets.json");
    run_table(&table, |case| {
        let system = system_of(&case.input["system"]);
        let ball = object_ball_of_case(&system, case);
        let balls: Vec<&Ball> = system.balls.values().collect();
        let out = open_pockets(ball, &system.table, &balls);
        check_outcome(case, out, |got, exp| {
            let exp: Vec<&str> = exp
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let got: Vec<&str> = got.iter().map(String::as_str).collect();
            if got == exp {
                Ok(())
            } else {
                Err(format!("{got:?}, expected {exp:?}"))
            }
        })
    });
}

/// Every fixture case is exercised; the counts are the oracle's.
#[test]
fn fixture_case_counts() {
    for (file, n) in [
        ("aim_at_ball", 200),
        ("aim_at_pos", 200),
        ("pot_calc_potting_angle", 120),
        ("pot_calc_shadow_ball_center", 120),
        ("pot_get_potting_point", 120),
        ("pot_open_pockets", 120),
        ("pot_pick_easiest_pot", 120),
        ("pot_viable_pockets", 120),
    ] {
        let t = load_table(&format!("unit/ai/{file}.json"));
        assert_eq!(t.cases.len(), n, "{file}");
        assert_eq!(t.meta["n_cases"].as_u64().unwrap() as usize, n, "{file}");
    }
}

/// On the reference platform the values that the contract only asks to match
/// within `Close` (they pass through `np.linalg.det`, `compat::numpy::det2`)
/// reproduce bit for bit as well.
#[test]
fn reference_platform_is_bitwise() {
    if !pooltool::testkit::tol::REFERENCE_PLATFORM {
        return;
    }
    let table = load_table("unit/ai/pot_calc_potting_angle.json");
    run_table(&table, |case| {
        let (cue, ball, t, pid) = pot_scalar_case(case);
        let got =
            calc_potting_angle(&cue, &ball, &t, &t.pockets[&pid]).map_err(|e| e.to_string())?;
        check_slice(&[got], &[f(case.out.as_ref().unwrap())], Tol::Unit, "phi")
    });
    let table = load_table("unit/ai/pot_get_potting_point.json");
    run_table(&table, |case| {
        let (_, ball, t, pid) = pot_scalar_case(case);
        let got = get_potting_point(&ball, &t, &t.pockets[&pid]).map_err(|e| e.to_string())?;
        check_slice(&got, &pt2(case.out.as_ref().unwrap()), Tol::Unit, "point")
    });
    let table = load_table("unit/ai/pot_viable_pockets.json");
    run_table(&table, |case| {
        let system = system_of(&case.input["system"]);
        let ball = object_ball_of_case(&system, case);
        let balls: Vec<&Ball> = system.balls.values().collect();
        let got = viable_pockets(&system.balls["cue"], ball, &system.table, &balls, None)
            .map_err(|e| e.to_string())?;
        let exp = case.out.as_ref().unwrap().as_array().unwrap();
        for ((_, p), e) in got.iter().zip(exp) {
            check_slice(
                &[*p],
                &[f(&e.as_array().unwrap()[1])],
                Tol::Unit,
                "precision",
            )?;
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------
// aim: quirks and errors
// ---------------------------------------------------------------------------

/// Q-A2: the truthiness test `if system and ball_id` makes an empty id the
/// generic `TypeError`, not a `KeyError`.
#[test]
fn at_ball_empty_ball_id_is_the_generic_type_error() {
    let system = two_balls();
    let err = at_ball_system(&system, "", 0.0).unwrap_err();
    assert_eq!(err.python_name(), "TypeError");
    assert_eq!(
        err.message(),
        "Invalid arguments: must provide 'cue_ball' and 'object_ball', or 'system' and 'ball_id'"
    );
    // an id that is not on the table is the dict lookup
    let err = at_ball_system(&system, "9", 0.0).unwrap_err();
    assert_eq!(err, Error::Key("'9'".to_string()));
}

#[test]
fn at_ball_cut_outside_89_is_an_assertion_error() {
    let a = make_ball("cue", 0.5, 0.5, STATIONARY);
    let b = make_ball("1", 0.5, 1.0, STATIONARY);
    for cut in [89.000001, -89.5, 90.0, f64::NAN, f64::INFINITY] {
        let err = at_ball_balls(&a, &b, cut).unwrap_err();
        assert_eq!(err.python_name(), "AssertionError", "cut {cut}");
        assert_eq!(err.message(), "Cut must be less than 89 and more than -89");
    }
    // the closed interval is accepted
    assert!(at_ball_balls(&a, &b, 89.0).is_ok());
    assert!(at_ball_balls(&a, &b, -89.0).is_ok());
}

/// A zero cut (also `-0.0`) is the straight shot: `at_pos` at the object ball.
#[test]
fn at_ball_cut_zero_is_at_pos() {
    let a = make_ball("cue", 0.4, 0.5, STATIONARY);
    let b = make_ball("1", 0.6, 1.2, STATIONARY);
    let straight = at_pos_ball(&a, &b.state.rvw[0]);
    assert_eq!(at_ball_balls(&a, &b, 0.0).unwrap(), straight);
    assert_eq!(at_ball_balls(&a, &b, -0.0).unwrap(), straight);
}

/// Q-A5: a negative cut ("left") adds dphi, a positive one subtracts it, and the
/// result is in `[0, 360)`.
#[test]
fn at_ball_cut_sign_convention_and_range() {
    let a = make_ball("cue", 0.5, 0.5, STATIONARY);
    let b = make_ball("1", 0.5, 1.5, STATIONARY); // straight up: phi = 90
    let phi0 = at_ball_balls(&a, &b, 0.0).unwrap();
    assert_eq!(phi0, 90.0);
    let right = at_ball_balls(&a, &b, 20.0).unwrap();
    let left = at_ball_balls(&a, &b, -20.0).unwrap();
    assert!(right < phi0 && left > phi0, "{right} {phi0} {left}");
    // symmetric about the straight line
    assert!(((phi0 - right) - (left - phi0)).abs() < 1e-3);
    // wraps into [0, 360): aim along +x (phi 0) with a positive cut
    let c = make_ball("1", 1.0, 0.5, STATIONARY);
    let wrapped = at_ball_balls(&a, &c, 10.0).unwrap();
    assert!((350.0..360.0).contains(&wrapped), "{wrapped}");
}

/// Q-A3: aiming at the cue ball's own position is NaN (0/0 in the unit vector),
/// not an error.
#[test]
fn at_pos_at_own_position_is_nan() {
    let a = make_ball("cue", 0.5, 0.5, STATIONARY);
    assert!(at_pos_ball(&a, &a.state.rvw[0]).is_nan());
}

/// Q-A4: only the xy direction matters.
#[test]
fn at_pos_ignores_z() {
    let a = make_ball("cue", 0.5, 0.5, STATIONARY);
    let low = at_pos_ball(&a, &[1.0, 1.5, 0.0]);
    let high = at_pos_ball(&a, &[1.0, 1.5, 0.5]);
    assert_eq!(low, high);
}

/// `at_pos(system, pos)` aims the system's cue ball; `KeyError` without one.
#[test]
fn at_pos_system_uses_the_cue_ball() {
    let system = two_balls();
    let pos = [0.5, 1.5, 0.0];
    assert_eq!(at_pos_system(&system, &pos).unwrap(), 90.0);
    assert_eq!(at_pos(&system, &pos).unwrap(), 90.0);

    let mut other = two_balls();
    other.cue.cue_ball_id = "nope".to_string();
    assert!(is_error(at_pos_system(&other, &pos), "KeyError"));
    assert!(is_error(at_ball_system(&other, "cue", 0.0), "KeyError"));
}

// ---------------------------------------------------------------------------
// pot: structure, quirks and errors
// ---------------------------------------------------------------------------

/// `pocket_jaw_map` as listed in the inventory (`rules.md` 18).
#[test]
fn pocket_jaw_map_data() {
    let expected = [
        ("lb", "1", "18", "1t", "2", "3", "2t", true),
        ("lc", "4", "3", "4t", "5", "6", "5t", false),
        ("lt", "7", "6", "7t", "8", "9", "8t", true),
        ("rb", "16", "15", "16t", "17", "18", "17t", true),
        ("rc", "13", "12", "13t", "14", "15", "14t", false),
        ("rt", "10", "9", "10t", "11", "12", "11t", true),
    ];
    assert_eq!(POCKET_JAW_MAP.len(), 6);
    for (i, (id, le, lr, lt, re, rr, rt, corner)) in expected.into_iter().enumerate() {
        let (key, jaw) = POCKET_JAW_MAP.get_index(i).unwrap();
        assert_eq!(key, id);
        assert_eq!(
            (
                jaw.left_edge.as_str(),
                jaw.left_rail.as_str(),
                jaw.left_tip.as_str(),
                jaw.right_edge.as_str(),
                jaw.right_rail.as_str(),
                jaw.right_tip.as_str(),
                jaw.corner
            ),
            (le, lr, lt, re, rr, rt, corner)
        );
    }
}

/// Every segment id of the map exists on the 7 foot table.
#[test]
fn pocket_jaw_map_ids_exist_on_the_table() {
    let table = table_named("7 Ft Showood");
    for jaw in POCKET_JAW_MAP.values() {
        for id in [
            &jaw.left_edge,
            &jaw.left_rail,
            &jaw.right_edge,
            &jaw.right_rail,
        ] {
            assert!(table.cushion_segments.linear.contains_key(id), "{id}");
        }
        for id in [&jaw.left_tip, &jaw.right_tip] {
            assert!(table.cushion_segments.circular.contains_key(id), "{id}");
        }
    }
}

/// A pocket whose id is not in `pocket_jaw_map` is a `KeyError` everywhere.
#[test]
fn unknown_pocket_id_is_a_key_error() {
    let table = table_named("7 Ft Showood");
    let ball = make_ball("1", 0.5, 1.0, STATIONARY);
    let cue = make_ball("cue", 0.5, 0.5, STATIONARY);
    let mut pocket = table.pockets["lb"].clone();
    pocket.id = "zz".to_string();
    let key = |e: Error| (e.python_name(), e.message().to_string());
    let expected = ("KeyError", "'zz'".to_string());

    assert_eq!(
        key(get_potting_point(&ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(potting_point_side(&ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(potting_point_jaw_treatment(&ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(calc_shadow_ball_center(&ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(calc_potting_angle(&cue, &ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(is_jaw_in_way(&ball, &table, &pocket).unwrap_err()),
        expected
    );
    assert_eq!(
        key(required_precision(&cue.state, &ball.state, &table, &pocket).unwrap_err()),
        expected
    );
}

/// A table without a segment of the jaw map is a `KeyError` on the first
/// missing one.
#[test]
fn table_without_the_pocket_segments_is_a_key_error() {
    let table = table_named("7 Ft Showood");
    let mut stripped = table.clone();
    stripped.cushion_segments.linear.shift_remove("18");
    let ball = make_ball("1", 0.5, 1.0, STATIONARY);
    let err = get_potting_point(&ball, &stripped, &table.pockets["lb"]).unwrap_err();
    assert_eq!(err, Error::Key("'18'".to_string()));
}

/// Q-P1: `ball_ids_occluding_ballpath` checks the state of the moving ball, not
/// of the other ball: a pocketed mover sees nothing, a pocketed blocker still
/// blocks.
#[test]
fn occlusion_tests_the_movers_state_not_the_blockers() {
    let mover = make_ball("1", 0.5, 0.5, STATIONARY);
    let blocker_gone = make_ball("2", 0.5, 0.8, POCKETED);
    let blocker_on = make_ball("3", 0.5, 0.9, STATIONARY);
    let aim = [0.5, 1.5];

    // a pocketed blocker is still found
    let found =
        ball_ids_occluding_ballpath(&mover, &aim, &[&mover, &blocker_gone, &blocker_on]).unwrap();
    assert_eq!(found.into_iter().collect::<Vec<_>>(), vec!["2", "3"]);
    // a pocketed mover finds nothing
    let pocketed_mover = make_ball("1", 0.5, 0.5, POCKETED);
    let found =
        ball_ids_occluding_ballpath(&pocketed_mover, &aim, &[&blocker_gone, &blocker_on]).unwrap();
    assert!(found.is_empty());
}

#[test]
fn occlusion_needs_the_blocker_between_the_two_points() {
    let mover = make_ball("1", 0.5, 0.5, STATIONARY);
    let behind = make_ball("2", 0.5, 0.3, STATIONARY); // s < 0
    let beyond = make_ball("3", 0.5, 1.8, STATIONARY); // s > 1
    let beside = make_ball("4", 0.5 + 0.0572, 1.0, STATIONARY); // 2R = 0.05715 apart
    let touching = make_ball("5", 0.5 + 0.0571, 1.2, STATIONARY); // just inside 2R
    let found = ball_ids_occluding_ballpath(
        &mover,
        &[0.5, 1.5],
        &[&mover, &behind, &beyond, &beside, &touching],
    )
    .unwrap();
    assert_eq!(found.into_iter().collect::<Vec<_>>(), vec!["5"]);
}

/// numba raises for a zero-length path (`p1 == p2`).
#[test]
fn occlusion_with_a_zero_length_path_is_a_zero_division() {
    let mover = make_ball("1", 0.5, 0.5, STATIONARY);
    let other = make_ball("2", 0.9, 0.9, STATIONARY);
    let err = ball_ids_occluding_ballpath(&mover, &[0.5, 0.5], &[&mover, &other]).unwrap_err();
    assert_eq!(err.python_name(), "ZeroDivisionError");
    // no other ball: the loop never divides
    assert!(
        ball_ids_occluding_ballpath(&mover, &[0.5, 0.5], &[&mover])
            .unwrap()
            .is_empty()
    );
}

/// Viable pockets are sorted by precision (Q-P3: `pick_easiest_pot` takes the
/// smallest window, the first, not the smallest cut), `max_cut` is honored.
#[test]
fn viable_pockets_are_sorted_and_pick_takes_the_first() {
    let system = two_balls();
    let ball = &system.balls["1"];
    let cue = &system.balls["cue"];
    let balls: Vec<&Ball> = system.balls.values().collect();
    let viable = viable_pockets(cue, ball, &system.table, &balls, None).unwrap();
    assert!(!viable.is_empty());
    for pair in viable.windows(2) {
        assert!(pair[0].1 <= pair[1].1, "{viable:?}");
    }
    let picked = pick_easiest_pot(&system, ball).unwrap().unwrap();
    assert_eq!(picked.id, viable[0].0);

    // a smaller limit never adds pockets, a negative one leaves none
    let strict = viable_pockets(cue, ball, &system.table, &balls, Some(0.001)).unwrap();
    assert!(strict.len() <= viable.len());
    let none = viable_pockets(cue, ball, &system.table, &balls, Some(-1.0)).unwrap();
    assert!(none.is_empty());
}

#[test]
fn pick_easiest_pot_needs_the_cue_ball_in_the_system() {
    let mut system = two_balls();
    system.cue.cue_ball_id = "none".to_string();
    let ball = system.balls["1"].clone();
    let err = pick_easiest_pot(&system, &ball).unwrap_err();
    assert_eq!(err, Error::Key("'none'".to_string()));
}

/// The room for the cue ball: no overlap with another ball, inside the cushions.
#[test]
fn room_for_cue_ball_checks_cushions_and_other_balls() {
    let table = table_named("7 Ft Showood");
    let pocket = &table.pockets["rt"];
    let ball = make_ball("1", 0.5, 1.4, STATIONARY);
    let shadow = calc_shadow_ball_center(&ball, &table, pocket).unwrap();
    let blocker = make_ball("2", shadow[0], shadow[1], STATIONARY);
    assert!(is_room_for_cue_ball(&ball, &table, pocket, &[&ball]).unwrap());
    assert!(!is_room_for_cue_ball(&ball, &table, pocket, &[&ball, &blocker]).unwrap());
    // a ball against the right cushion shot toward the left side pocket: the
    // shadow ball would be behind the cushion
    let wall = make_ball("1", table.w().unwrap() - 0.03, 0.99, STATIONARY);
    let side = &table.pockets["lc"];
    assert!(!is_room_for_cue_ball(&wall, &table, side, &[&wall]).unwrap());
}

/// `is_object_ball_occluded` leaves out the cue ball and the object ball; and
/// `is_pocket_occluded` counts the cue ball as a possible blocker (inventory 18).
#[test]
fn occlusion_of_the_two_paths() {
    let table = table_named("7 Ft Showood");
    let pocket = &table.pockets["rt"];
    let ball = make_ball("1", 0.5, 1.4, STATIONARY);
    let shadow = calc_shadow_ball_center(&ball, &table, pocket).unwrap();
    let cue = make_ball("cue", 0.2, 0.3, STATIONARY);
    let middle = make_ball(
        "2",
        0.2 + (shadow[0] - 0.2) * 0.5,
        0.3 + (shadow[1] - 0.3) * 0.5,
        STATIONARY,
    );
    assert!(!is_object_ball_occluded(&cue, &ball, &table, pocket, &[&cue, &ball]).unwrap());
    assert!(is_object_ball_occluded(&cue, &ball, &table, pocket, &[&cue, &ball, &middle]).unwrap());

    // the cue ball sitting between the object ball and the pocket blocks the pot
    let point = get_potting_point(&ball, &table, pocket).unwrap();
    let in_the_way = make_ball(
        "cue",
        ball.xyz()[0] + (point[0] - ball.xyz()[0]) * 0.5,
        ball.xyz()[1] + (point[1] - ball.xyz()[1]) * 0.5,
        STATIONARY,
    );
    assert!(!is_pocket_occluded(&ball, &table, pocket, &[&ball]).unwrap());
    assert!(is_pocket_occluded(&ball, &table, pocket, &[&ball, &in_the_way]).unwrap());
}

/// Corner pockets never have the jaw problem; a ball close to the rail in front
/// of a side pocket does.
#[test]
fn jaw_in_way_only_for_side_pockets() {
    let table = table_named("7 Ft Showood");
    let ball = make_ball("1", 0.03, 0.9, STATIONARY);
    for corner in ["lb", "lt", "rb", "rt"] {
        assert!(!is_jaw_in_way(&ball, &table, &table.pockets[corner]).unwrap());
    }
    // the open middle of the table: free
    let middle = make_ball("1", 0.5, 0.99, STATIONARY);
    assert!(!is_jaw_in_way(&middle, &table, &table.pockets["lc"]).unwrap());
}

/// The jaw treatment: a ball inside the jaws of a corner pocket aims at the
/// pocket center; further out, it does not.
#[test]
fn jaw_treatment_in_and_out_of_the_jaws() {
    let table = table_named("7 Ft Showood");
    let pocket = &table.pockets["lb"];
    let deep = make_ball("1", 0.03, 0.03, STATIONARY);
    let far = make_ball("1", 0.5, 1.0, STATIONARY);
    let center = [pocket.center[0], pocket.center[1]];
    assert_eq!(
        potting_point_jaw_treatment(&deep, &table, pocket).unwrap(),
        Some(center)
    );
    assert_eq!(get_potting_point(&deep, &table, pocket).unwrap(), center);
    assert_eq!(
        potting_point_jaw_treatment(&far, &table, pocket).unwrap(),
        None
    );
}

/// Side pocket potting point: the midpoint between the jaws, on the cushion line.
#[test]
fn side_pocket_potting_point_is_between_the_jaws() {
    let table = table_named("7 Ft Showood");
    let ball = make_ball("1", 0.5, 0.9, STATIONARY);
    let lc = potting_point_side(&ball, &table, &table.pockets["lc"]).unwrap();
    let rc = potting_point_side(&ball, &table, &table.pockets["rc"]).unwrap();
    assert_eq!(lc[0], 0.0);
    assert!((lc[1] - table.l().unwrap() / 2.0).abs() < 0.05, "{lc:?}");
    assert!((rc[0] - table.w().unwrap()).abs() < 1e-12);
}

/// Q-A6: the potting angle is atan2 degrees in (-180, 180]; `at_pos` is [0, 360).
#[test]
fn potting_angle_range_differs_from_at_pos() {
    let table = table_named("7 Ft Showood");
    let pocket = &table.pockets["rt"];
    let cue = make_ball("cue", 0.8, 1.7, STATIONARY);
    let ball = make_ball("1", 0.5, 0.5, STATIONARY);
    let potting = calc_potting_angle(&cue, &ball, &table, pocket).unwrap();
    let shadow = calc_shadow_ball_center(&ball, &table, pocket).unwrap();
    let aim = at_pos_ball(&cue, &[shadow[0], shadow[1], 0.0]);
    assert!(potting < 0.0, "{potting}");
    assert!(aim > 180.0, "{aim}");
    assert!((potting - (aim - 360.0)).abs() < 1e-9);
}

#[test]
fn angle_between_vectors_is_signed_degrees() {
    assert!((angle_between_vectors(&[1.0, 0.0], &[0.0, 1.0]) - 90.0).abs() < 1e-12);
    assert!((angle_between_vectors(&[1.0, 0.0], &[0.0, -1.0]) + 90.0).abs() < 1e-12);
    assert!((angle_between_vectors(&[1.0, 0.0], &[-1.0, 0.0]) - 180.0).abs() < 1e-12);
    assert_eq!(angle_between_vectors(&[2.0, 0.0], &[3.0, 0.0]), 0.0);
    // `calc_cut_angle` uses the first two coordinates only
    let cut = calc_cut_angle(&[0.0, 0.0, 9.0], &[1.0, 0.0, 9.0], &[1.0, 1.0, 9.0]);
    assert!((cut - 90.0).abs() < 1e-12);
}

/// `PottingConfig.default()` holds `calc_potting_angle` and `pick_easiest_pot`.
#[test]
fn potting_config_default_calls_the_defaults() {
    let config = PottingConfig::default();
    let system = two_balls();
    let ball = &system.balls["1"];
    let cue = &system.balls["cue"];
    let chosen = (config.choose_pocket)(&system, ball).unwrap();
    assert_eq!(chosen, pick_easiest_pot(&system, ball).unwrap());
    let pocket = chosen.expect("a viable pocket");
    assert_eq!(
        (config.calculate_angle)(cue, ball, &system.table, &pocket).unwrap(),
        calc_potting_angle(cue, ball, &system.table, &pocket).unwrap()
    );
}
