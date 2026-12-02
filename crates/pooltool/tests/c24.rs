//! Tests of work package C24: nine-ball, three-cushion and sum to three
//! (`ruleset/{nine_ball, three_cushion, sum_to_three}`).
//!
//! * Fixtures of the oracle: `rules/{nineball, threecushion, sumtothree}/{sim_00..02,
//!   syn_00..03}.json` (21 sequences, replayed shot by shot through
//!   `process_and_advance`: `ShotInfo`, game attributes, cue ball id, ball states
//!   and log).
//! * Upstream pytest files `tests/ruleset/test_nine_ball.py`,
//!   `test_three_cushion.py` (with the ten `test_shots/*.msgpack` files, copied to
//!   `fixtures/upstream_tests/ruleset/test_shots/`) and `test_sum_to_three.py`,
//!   ported case by case (same names, snake_case).
//! * Unit tests for every quirk of the package (Q-N1 to Q-N6, Q-T1 to Q-T6, Q-3a
//!   to Q-3c, Q-D2 as it shows in these games).

#![allow(non_snake_case)]

use pooltool::compat::IndexMap;
use pooltool::compat::python::Counter;
use pooltool::constants::{OFF_TABLE, POCKETED, STATIONARY};
use pooltool::error::Error;
use pooltool::events::datatypes::{Agent, AgentType, Event, EventType};
use pooltool::events::factory::{
    ball_ball_collision, ball_linear_cushion_collision, ball_off_table_collision,
    ball_pocket_collision,
};
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::ruleset::datatypes::{BallInHandOptions, Player, Ruleset, ShotConstraints};
use pooltool::ruleset::nine_ball::{self, NineBall};
use pooltool::ruleset::sum_to_three::{self, SumToThree};
use pooltool::ruleset::three_cushion::{self, ThreeCushion};
use pooltool::ruleset::utils::{center_spot, foot_spot, head_spot};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Value};
use pooltool::testkit::tol::{Tol, assert_f64};

// ---------------------------------------------------------------------------
// Helpers (tests/ruleset/_helpers.py)
// ---------------------------------------------------------------------------

fn pocket_table() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

fn billiard_table() -> Table {
    Table::default(TableType::BILLIARD).unwrap()
}

fn ball_at(id: &str, xy: (f64, f64)) -> Ball {
    Ball::create(id, Some([xy.0, xy.1]), None, BallParams::default())
}

fn cue_for(cue_ball_id: &str) -> Cue {
    Cue {
        cue_ball_id: cue_ball_id.to_string(),
        ..Cue::default()
    }
}

/// `make_shot(object_balls, down, **positions)`.
fn make_pool_shot(
    object_balls: &[&str],
    down: &[&str],
    positions: &[(&str, (f64, f64))],
) -> System {
    let t = pocket_table();
    let (w, l) = (t.w().unwrap(), t.l().unwrap());
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for (i, ball_id) in object_balls.iter().enumerate() {
        let xy = (0.1 + 0.05 * i as f64, 0.6 * l);
        balls.insert(ball_id.to_string(), ball_at(ball_id, xy));
    }
    balls.insert("cue".to_string(), ball_at("cue", (w / 2.0, l / 4.0)));
    for (ball_id, xy) in positions {
        balls.insert(ball_id.to_string(), ball_at(ball_id, *xy));
    }
    for ball_id in down {
        balls.get_mut(*ball_id).unwrap().state.s = POCKETED;
    }
    for ball in balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    System::new(cue_for("cue"), t, balls).unwrap()
}

fn hit(shot: &mut System, ball_id: &str, other_id: &str, t: f64) {
    let event = ball_ball_collision(&shot.balls[ball_id], &shot.balls[other_id], t, false);
    shot.events.push(event);
}

fn rail(shot: &mut System, ball_id: &str, t: f64) {
    let tbl = pocket_table();
    let cushion = &tbl.cushion_segments.linear["3"];
    let event = ball_linear_cushion_collision(&shot.balls[ball_id], cushion, t, false);
    shot.events.push(event);
}

fn pocket(shot: &mut System, ball_id: &str, t: f64) {
    let tbl = pocket_table();
    let event = ball_pocket_collision(&shot.balls[ball_id], &tbl.pockets["lb"], t, false);
    shot.events.push(event);
    shot.balls.get_mut(ball_id).unwrap().state.s = POCKETED;
}

fn off_table(shot: &mut System, ball_id: &str, t: f64) {
    let event = ball_off_table_collision(&shot.balls[ball_id], t, false);
    shot.events.push(event);
    shot.balls.get_mut(ball_id).unwrap().state.s = OFF_TABLE;
}

fn four_to_a_rail(shot: &mut System) {
    for (i, ball_id) in ["2", "3", "4", "5"].iter().enumerate() {
        rail(shot, ball_id, 0.5 + 0.1 * i as f64);
    }
}

fn xy(shot: &System, ball_id: &str) -> (f64, f64) {
    let rvw = &shot.balls[ball_id].state.rvw;
    (rvw[0][0], rvw[0][1])
}

/// `pytest.approx` on a point: relative 1e-6, absolute 1e-12.
fn approx_point(a: (f64, f64), b: (f64, f64)) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() <= (1e-6 * y.abs()).max(1e-12);
    close(a.0, b.0) && close(a.1, b.1)
}

fn counter_of(pairs: &[(&str, i64)]) -> Counter {
    Counter::from_pairs(pairs.iter().map(|(k, v)| (k.to_string(), *v)))
}

fn players_ab() -> Vec<Player> {
    vec![Player::new("A"), Player::new("B")]
}

// ---------------------------------------------------------------------------
// Fixture replay: rules/{nineball, threecushion, sumtothree}
// ---------------------------------------------------------------------------

fn f(v: &Value) -> f64 {
    fixtures::f64_of(v)
}

fn agent_types(event_type: EventType, n: usize) -> Vec<AgentType> {
    match event_type {
        EventType::BALL_BALL => vec![AgentType::BALL, AgentType::BALL],
        EventType::BALL_LINEAR_CUSHION => vec![AgentType::BALL, AgentType::LINEAR_CUSHION_SEGMENT],
        EventType::BALL_CIRCULAR_CUSHION => {
            vec![AgentType::BALL, AgentType::CIRCULAR_CUSHION_SEGMENT]
        }
        EventType::BALL_POCKET => vec![AgentType::BALL, AgentType::POCKET],
        EventType::STICK_BALL => vec![AgentType::CUE, AgentType::BALL],
        EventType::NONE => vec![AgentType::NULL],
        _ => {
            assert_eq!(n, 1, "transition events have one ball agent");
            vec![AgentType::BALL]
        }
    }
}

fn system_from_step(shot: &Value, table: Table) -> System {
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for b in shot["balls"].as_array().unwrap() {
        let id = b["id"].as_str().unwrap();
        let params = BallParams {
            R: f(&b["R"]),
            ..BallParams::default()
        };
        let mut ball = Ball::create(id, None, None, params);
        let state = |s: &Value| {
            let mut rvw = [[0.0; 3]; 3];
            rvw[0] = fixtures::vec3(&s["xyz"]);
            BallState::new(rvw, fixtures::i64_of(&s["s"]), 0.0)
        };
        ball.history.add(&state(&b["first"])).unwrap();
        ball.history.add(&state(&b["last"])).unwrap();
        ball.state = state(&b["last"]);
        balls.insert(id.to_string(), ball);
    }

    let c = &shot["cue"];
    let cue = Cue {
        cue_ball_id: c["cue_ball_id"].as_str().unwrap().to_string(),
        V0: f(&c["V0"]),
        phi: f(&c["phi"]),
        theta: f(&c["theta"]),
        a: f(&c["a"]),
        b: f(&c["b"]),
        ..Cue::default()
    };

    let mut system = System::new(cue, table, balls).unwrap();
    for e in shot["events"].as_array().unwrap() {
        let event_type = EventType::from_value(e["event_type"].as_str().unwrap()).unwrap();
        let ids = e["ids"].as_array().unwrap();
        let agents: Vec<Agent> = ids
            .iter()
            .zip(agent_types(event_type, ids.len()))
            .map(|(id, t)| Agent::new(id.as_str().unwrap(), t))
            .collect();
        system
            .events
            .push(Event::new(event_type, agents, f(&e["time"])));
    }
    system
}

fn constraints_from(v: &Value) -> ShotConstraints {
    let list = |v: &Value| -> Option<Vec<String>> {
        v.as_array()
            .map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect())
    };
    let opt = |v: &Value| v.as_str().map(str::to_string);
    ShotConstraints {
        ball_in_hand: BallInHandOptions::from_value(v["ball_in_hand"].as_str().unwrap()).unwrap(),
        movable: list(&v["movable"]),
        cueable: list(&v["cueable"]),
        hittable: list(&v["hittable"]).unwrap(),
        call_shot: v["call_shot"].as_bool().unwrap(),
        ball_call: opt(&v["ball_call"]),
        pocket_call: opt(&v["pocket_call"]),
    }
}

/// Same keys and counts (a missing key reads 0, so a stored zero equals a
/// missing key) and the same number of stored keys.
fn counter_matches(c: &Counter, v: &Value) -> bool {
    let m = v.as_object().unwrap();
    c.len() == m.len() && m.iter().all(|(k, n)| c.get(k) == n.as_i64().unwrap())
}

/// Replays one sequence. `extra` checks the game specific attributes.
fn replay<G: Ruleset>(
    path: &str,
    table: impl Fn() -> Table,
    mut game: G,
    extra: impl Fn(&G, &Value, &str),
) -> usize {
    let doc = fixtures::load_json(path);
    let players: Vec<Player> = doc["meta"]["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Player::new(p.as_str().unwrap()))
        .collect();
    game.base_mut().players = players;

    let steps = doc["steps"].as_array().unwrap();
    assert_eq!(steps.len() as i64, doc["meta"]["n_shots"].as_i64().unwrap());
    for (i, step) in steps.iter().enumerate() {
        let what = |s: &str| format!("{path} step {i}: {s}");
        assert_eq!(
            game.base().shot_constraints,
            constraints_from(&step["constraints_before"]["constraints"]),
            "{}",
            what("constraints_before")
        );
        let mut shot = system_from_step(&step["shot"], table());
        game.process_and_advance(&mut shot).unwrap();

        let want = &step["shot_info"];
        let info = game.base().shot_info().unwrap();
        assert_eq!(info.player.name, want["player"].as_str().unwrap());
        assert_eq!(
            info.legal,
            want["legal"].as_bool().unwrap(),
            "{}",
            what("legal")
        );
        assert_eq!(
            info.reason,
            want["reason"].as_str().unwrap(),
            "{}",
            what("reason")
        );
        assert_eq!(
            info.turn_over,
            want["turn_over"].as_bool().unwrap(),
            "{}",
            what("turn_over")
        );
        assert_eq!(
            info.game_over,
            want["game_over"].as_bool().unwrap(),
            "{}",
            what("game_over")
        );
        assert_eq!(
            info.winner.as_ref().map(|w| w.name.as_str()),
            want["winner"].as_str(),
            "{}",
            what("winner")
        );
        assert!(
            counter_matches(&info.score, &want["score"]),
            "{}",
            what("score")
        );
        assert_eq!(info.rerack, want["rerack"].as_bool().unwrap());

        let after = &step["game_after"];
        let base = game.base();
        let names: Vec<&str> = base.players.iter().map(|p| p.name.as_str()).collect();
        let want_names: Vec<&str> = after["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        assert_eq!(names, want_names);
        assert_eq!(
            base.active_idx as i64,
            after["active_idx"].as_i64().unwrap()
        );
        assert!(
            counter_matches(&base.score, &after["score"]),
            "{}",
            what("game score")
        );
        assert_eq!(base.shot_number, after["shot_number"].as_i64().unwrap());
        assert_eq!(base.turn_number, after["turn_number"].as_i64().unwrap());
        assert_eq!(
            base.shot_constraints,
            constraints_from(&after["shot_constraints"]),
            "{}",
            what("shot_constraints")
        );
        extra(&game, after, &what("game_after"));
        assert_eq!(
            shot.cue.cue_ball_id,
            step["cue_ball_id_after"].as_str().unwrap(),
            "{}",
            what("cue ball id")
        );

        for (id, want) in step["balls_after"].as_object().unwrap() {
            let ball = &shot.balls[id];
            let p = fixtures::vec3(&want["xyz"]);
            for (k, expected) in p.iter().enumerate() {
                assert_f64(
                    ball.state.rvw[0][k],
                    *expected,
                    Tol::Exact,
                    &what(&format!("{id}.xyz[{k}]")),
                );
            }
            assert_eq!(ball.state.s, fixtures::i64_of(&want["s"]), "{}", what(id));
        }

        let want_log = step["log"].as_array().unwrap();
        let msgs = &base.log.msgs;
        assert_eq!(msgs.len(), want_log.len(), "{}", what("log length"));
        for (m, w) in msgs.iter().zip(want_log) {
            assert_eq!(m.msg, w["msg"].as_str().unwrap());
            assert_eq!(m.sentiment, w["sentiment"].as_str().unwrap());
            assert_eq!(m.quiet, w["quiet"].as_bool().unwrap());
            assert!(!m.broadcast);
        }
    }
    steps.len()
}

const SEQUENCES: [&str; 7] = [
    "sim_00", "sim_01", "sim_02", "syn_00", "syn_01", "syn_02", "syn_03",
];

#[test]
fn nine_ball_fixture_replay() {
    let mut shots = 0;
    for name in SEQUENCES {
        shots += replay(
            &format!("rules/nineball/{name}.json"),
            pocket_table,
            NineBall::new(None),
            |game, after, what| {
                assert!(
                    counter_matches(&game.consecutive_fouls, &after["consecutive_fouls"]),
                    "{what}: consecutive_fouls {:?}",
                    game.consecutive_fouls
                );
            },
        );
    }
    assert_eq!(shots, 7 + 8 + 8 + 9 + 14 + 1 + 5);
}

#[test]
fn three_cushion_fixture_replay() {
    let mut shots = 0;
    for name in SEQUENCES {
        shots += replay(
            &format!("rules/threecushion/{name}.json"),
            || Table::from_game_type(GameType::THREECUSHION).unwrap(),
            ThreeCushion::new(None),
            |game, after, what| {
                assert_eq!(
                    game.win_condition,
                    after["win_condition"].as_i64().unwrap(),
                    "{what}"
                );
            },
        );
    }
    assert_eq!(shots, 12 * 3 + 24 * 4);
}

#[test]
fn sum_to_three_fixture_replay() {
    let mut shots = 0;
    for name in SEQUENCES {
        shots += replay(
            &format!("rules/sumtothree/{name}.json"),
            || Table::from_game_type(GameType::SUMTOTHREE).unwrap(),
            SumToThree::new(None),
            |game, after, what| {
                assert_eq!(
                    game.win_condition,
                    after["win_condition"].as_i64().unwrap(),
                    "{what}"
                );
            },
        );
    }
    assert_eq!(shots, 12 * 3 + 24 * 4);
}

// ---------------------------------------------------------------------------
// tests/ruleset/test_nine_ball.py
// ---------------------------------------------------------------------------

const OBJECT_BALLS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

fn make_shot(down: &[&str], positions: &[(&str, (f64, f64))]) -> System {
    make_pool_shot(&OBJECT_BALLS, down, positions)
}

fn breaking_game() -> NineBall {
    NineBall::new(Some(players_ab()))
}

/// A game past the break, with player A at the table.
fn game_on(lowest: &str) -> NineBall {
    let mut game = NineBall::new(Some(players_ab()));
    game.base_mut().shot_number = 1;
    game.base_mut().shot_constraints.hittable = vec![lowest.to_string()];
    game.base_mut().shot_constraints.ball_in_hand = BallInHandOptions::NONE;
    game
}

fn info(game: &dyn Ruleset) -> &pooltool::ruleset::datatypes::ShotInfo {
    game.base().shot_info().unwrap()
}

fn active(game: &dyn Ruleset) -> &str {
    &game.active_player().unwrap().name
}

#[test]
fn test_legal_break_with_a_pocketed_ball_keeps_the_table() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "2", 0.4);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert_eq!(active(&game), "A");
    assert_eq!(game.base().shot_constraints.hittable, vec!["1"]);
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::NONE
    );
}

#[test]
fn test_legal_break_without_a_pocketed_ball_passes_the_turn() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    four_to_a_rail(&mut shot);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(info(&game).turn_over);
    assert_eq!(active(&game), "B");
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::NONE
    );
}

#[test]
fn test_break_short_of_the_requirement_is_a_foul_with_ball_in_hand() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, nine_ball::Reason::ILLEGAL_BREAK.value());
    assert_eq!(active(&game), "B");
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::ANYWHERE
    );
}

#[test]
fn test_break_must_contact_the_one_first() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "2", 0.1);
    four_to_a_rail(&mut shot);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(
        info(&game).reason,
        nine_ball::Reason::WRONG_BALL_FIRST.value()
    );
}

#[test]
fn test_nine_on_the_break_wins() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "9", 0.4);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).winner.as_ref().unwrap().name, "A");
}

#[test]
fn test_nine_on_a_break_scratch_is_spotted_and_play_continues() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "9", 0.4);
    pocket(&mut shot, "cue", 0.5);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert!(!info(&game).game_over);
    assert_eq!(shot.balls["9"].state.s, STATIONARY);
    assert!(approx_point(xy(&shot, "9"), foot_spot(&shot).unwrap()));
    assert_eq!(active(&game), "B");
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::ANYWHERE
    );
}

#[test]
fn test_cue_ball_off_the_table_is_a_scratch() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    off_table(&mut shot, "cue", 1.0);

    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, nine_ball::Reason::SCRATCH.value());
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::ANYWHERE
    );
    assert_eq!(shot.balls["cue"].state.s, STATIONARY);
}

#[test]
fn test_object_ball_off_the_table_is_a_foul_and_is_not_spotted() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4);
    off_table(&mut shot, "2", 0.6);

    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(
        info(&game).reason,
        nine_ball::Reason::BALL_OFF_TABLE.value()
    );
    assert_eq!(shot.balls["2"].state.s, OFF_TABLE);
    assert_eq!(game.base().shot_constraints.hittable, vec!["3"]);
}

#[test]
fn test_nine_off_the_table_is_spotted() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    off_table(&mut shot, "9", 0.6);

    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert!(!info(&game).game_over);
    assert_eq!(shot.balls["9"].state.s, STATIONARY);
    assert!(approx_point(xy(&shot, "9"), foot_spot(&shot).unwrap()));
}

#[test]
fn test_spotted_nine_is_the_next_object_ball_when_it_was_the_last() {
    let mut shot = make_shot(&["1", "2", "3", "4", "5", "6", "7", "8"], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    pocket(&mut shot, "9", 0.4);
    pocket(&mut shot, "cue", 0.5);

    let mut game = game_on("9");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).game_over);
    assert_eq!(game.base().shot_constraints.hittable, vec!["9"]);
    assert_eq!(active(&game), "B");
}

#[test]
fn test_legally_pocketing_the_nine_wins() {
    let mut shot = make_shot(&["1", "2", "3", "4", "5", "6", "7", "8"], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    pocket(&mut shot, "9", 0.4);

    let mut game = game_on("9");
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).winner.as_ref().unwrap().name, "A");
}

#[test]
fn test_no_rail_after_contact_is_a_foul() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);

    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, nine_ball::Reason::NO_RAIL.value());
}

fn foul_shot() -> System {
    make_shot(&[], &[])
}

fn legal_miss() -> System {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    shot
}

#[test]
fn test_three_consecutive_fouls_lose_the_rack() {
    let mut game = game_on("1");

    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert!(!info(&game).game_over);
    assert!(
        game.base()
            .log
            .msgs
            .iter()
            .any(|entry| entry.msg.contains("two fouls"))
    );

    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).reason, nine_ball::Reason::THREE_FOULS.value());
    assert_eq!(info(&game).winner.as_ref().unwrap().name, "B");
}

#[test]
fn test_a_legal_shot_resets_the_foul_count() {
    let mut game = game_on("1");

    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();

    assert!(!info(&game).game_over);
    assert_eq!(game.consecutive_fouls["A"], 1);
}

// ---------------------------------------------------------------------------
// tests/ruleset/test_three_cushion.py
// ---------------------------------------------------------------------------

fn carom_shot(cue: &str, positions: &[(&str, (f64, f64))]) -> System {
    let t = billiard_table();
    let (w, l) = (t.w().unwrap(), t.l().unwrap());
    let mut xyz: IndexMap<String, (f64, f64)> = IndexMap::new();
    xyz.insert("white".into(), (w / 2.0 + 0.1825, l / 4.0));
    xyz.insert("yellow".into(), (w / 2.0, l / 4.0));
    xyz.insert("red".into(), (w / 2.0, 3.0 * l / 4.0));
    for (id, p) in positions {
        xyz.insert(id.to_string(), *p);
    }
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for (id, p) in &xyz {
        balls.insert(id.clone(), ball_at(id, *p));
    }
    for ball in balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    System::new(cue_for(cue), t, balls).unwrap()
}

fn three_cushions_then_yellow(shot: &mut System) {
    hit(shot, "white", "red", 0.1);
    rail(shot, "white", 0.2);
    rail(shot, "white", 0.3);
    rail(shot, "white", 0.4);
    hit(shot, "white", "yellow", 0.5);
}

fn tc_game_on(opening: bool) -> ThreeCushion {
    let mut game = ThreeCushion::new(Some(players_ab()));
    if !opening {
        game.base_mut().shot_number = 1;
    }
    game
}

#[test]
fn test_three_cushions_before_the_second_ball_is_a_point() {
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);

    let mut game = tc_game_on(false);
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert_eq!(info(&game).score["A"], 1);
    assert_eq!(active(&game), "A");
}

#[test]
fn test_opening_stroke_must_be_played_on_the_red() {
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "yellow", 0.1);
    for t in [0.2, 0.3, 0.4] {
        rail(&mut shot, "white", t);
    }
    hit(&mut shot, "white", "red", 0.5);

    let mut game = tc_game_on(true);
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(
        info(&game).reason,
        three_cushion::Reason::RED_NOT_FIRST.value()
    );
    assert!(info(&game).turn_over);
    assert_eq!(info(&game).score["A"], 0);
    assert_eq!(
        game.base().shot_constraints.cueable,
        Some(vec!["yellow".to_string()])
    );
}

#[test]
fn test_after_the_opening_either_ball_may_be_played_first() {
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "yellow", 0.1);
    for t in [0.2, 0.3, 0.4] {
        rail(&mut shot, "white", t);
    }
    hit(&mut shot, "white", "red", 0.5);

    let mut game = tc_game_on(false);
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert_eq!(info(&game).score["A"], 1);
}

#[test]
fn test_a_cannon_with_a_ball_off_the_table_does_not_count() {
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    off_table(&mut shot, "yellow", 0.6);

    let mut game = tc_game_on(false);
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(
        info(&game).reason,
        three_cushion::Reason::BALLS_OUTSIDE.value()
    );
    assert!(info(&game).turn_over);
    assert_eq!(info(&game).score["A"], 0);
}

#[test]
fn test_jumped_ball_returns_to_its_spot() {
    type Spot = fn(&System) -> pooltool::error::Result<(f64, f64)>;
    let cases: [(&str, Spot); 3] = [
        ("red", foot_spot),
        ("white", head_spot),
        ("yellow", center_spot),
    ];
    for (ball_id, spot) in cases {
        let t = billiard_table();
        let (w, l) = (t.w().unwrap(), t.l().unwrap());
        let mut shot = carom_shot(
            "white",
            &[
                ("white", (0.3, 0.3)),
                ("yellow", (w - 0.3, l - 0.3)),
                ("red", (0.3, l - 0.3)),
            ],
        );
        hit(&mut shot, "white", "red", 0.1);
        off_table(&mut shot, ball_id, 0.5);

        let mut game = tc_game_on(false);
        game.process_and_advance(&mut shot).unwrap();

        assert_eq!(shot.balls[ball_id].state.s, STATIONARY, "{ball_id}");
        assert!(
            approx_point(xy(&shot, ball_id), spot(&shot).unwrap()),
            "{ball_id}"
        );
        for other in shot.balls.keys() {
            assert_eq!(shot.balls[other].state.s, STATIONARY, "{other}");
        }
    }
}

#[test]
fn test_occupied_spot_sends_the_ball_to_the_occupants_spot() {
    let l = billiard_table().l().unwrap();
    let yellow = foot_spot(&carom_shot("white", &[])).unwrap();
    let mut shot = carom_shot(
        "white",
        &[
            ("white", (0.3, 0.3)),
            ("yellow", yellow),
            ("red", (0.3, l - 0.3)),
        ],
    );
    hit(&mut shot, "white", "red", 0.1);
    off_table(&mut shot, "red", 0.5);

    let mut game = tc_game_on(false);
    game.process_and_advance(&mut shot).unwrap();

    assert!(approx_point(xy(&shot, "red"), center_spot(&shot).unwrap()));
    assert!(approx_point(xy(&shot, "yellow"), foot_spot(&shot).unwrap()));
}

#[test]
fn test_two_jumped_balls_are_both_spotted() {
    let l = billiard_table().l().unwrap();
    let yellow = head_spot(&carom_shot("white", &[])).unwrap();
    let mut shot = carom_shot(
        "white",
        &[
            ("white", (0.3, 0.3)),
            ("yellow", yellow),
            ("red", (0.3, l - 0.3)),
        ],
    );
    hit(&mut shot, "white", "red", 0.1);
    off_table(&mut shot, "red", 0.5);
    off_table(&mut shot, "white", 0.6);

    let mut game = tc_game_on(false);
    game.process_and_advance(&mut shot).unwrap();

    assert!(approx_point(xy(&shot, "red"), foot_spot(&shot).unwrap()));
    assert!(approx_point(
        xy(&shot, "white"),
        center_spot(&shot).unwrap()
    ));
    assert!(approx_point(xy(&shot, "yellow"), head_spot(&shot).unwrap()));
}

#[test]
fn test_three_cushion() {
    let files = [
        ("01_test_shot_no_point", false),
        ("01a_test_shot_no_point", false),
        ("02_test_shot_ispoint", true),
        ("02a_test_shot_ispoint", true),
        ("03_test_shot_ispoint", true),
        ("03a_test_shot_ispoint", true),
        ("04_test_shot_no_point", false),
        ("04a_test_shot_no_point", false),
        ("05_test_shot_ispoint", true),
        ("05a_test_shot_ispoint", true),
    ];
    for (name, expected) in files {
        let path = fixtures::path(&format!("upstream_tests/ruleset/test_shots/{name}.msgpack"));
        let shot = System::load(&path).unwrap();
        assert_eq!(three_cushion::is_point(&shot).unwrap(), expected, "{name}");
    }
}

// ---------------------------------------------------------------------------
// tests/ruleset/test_sum_to_three.py
// ---------------------------------------------------------------------------

fn head_spot_xy() -> (f64, f64) {
    let t = billiard_table();
    (t.w().unwrap() / 2.0, t.l().unwrap() / 4.0)
}

fn foot_spot_xy() -> (f64, f64) {
    let t = billiard_table();
    (t.w().unwrap() / 2.0, 3.0 * t.l().unwrap() / 4.0)
}

fn stroke(positions: &[(&str, (f64, f64))]) -> System {
    let mut xyz: IndexMap<String, (f64, f64)> = IndexMap::new();
    xyz.insert("cue".into(), head_spot_xy());
    xyz.insert("object".into(), foot_spot_xy());
    for (id, p) in positions {
        xyz.insert(id.to_string(), *p);
    }
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for (id, p) in &xyz {
        balls.insert(id.clone(), ball_at(id, *p));
    }
    for ball in balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    System::new(cue_for("cue"), billiard_table(), balls).unwrap()
}

fn s3_game() -> SumToThree {
    SumToThree::new(Some(players_ab()))
}

fn three_cushions_between_them(shot: &mut System) {
    rail(shot, "cue", 0.1);
    hit(shot, "cue", "object", 0.2);
    rail(shot, "cue", 0.3);
    rail(shot, "object", 0.4);
}

#[test]
fn test_three_cushions_in_total_is_a_point() {
    let mut shot = stroke(&[]);
    three_cushions_between_them(&mut shot);

    let mut g = s3_game();
    g.process_and_advance(&mut shot).unwrap();

    assert!(info(&g).legal);
    assert!(!info(&g).turn_over);
    assert_eq!(info(&g).score["A"], 1);
    assert_eq!(active(&g), "A");
}

#[test]
fn test_other_cushion_counts_pass_the_turn() {
    for cushions in [2, 4] {
        let mut shot = stroke(&[]);
        hit(&mut shot, "cue", "object", 0.1);
        for i in 0..cushions {
            rail(&mut shot, "cue", 0.2 + 0.1 * i as f64);
        }

        let mut g = s3_game();
        g.process_and_advance(&mut shot).unwrap();

        assert!(info(&g).legal);
        assert!(info(&g).turn_over);
        assert_eq!(info(&g).score["A"], 0);
        assert_eq!(active(&g), "B");
    }
}

#[test]
fn test_no_contact_passes_the_turn() {
    let mut shot = stroke(&[]);
    for i in 0..3 {
        rail(&mut shot, "cue", 0.1 + 0.1 * i as f64);
    }

    let mut g = s3_game();
    g.process_and_advance(&mut shot).unwrap();

    assert!(info(&g).turn_over);
    assert_eq!(info(&g).score["A"], 0);
}

#[test]
fn test_a_point_with_a_ball_off_the_table_does_not_count() {
    let mut shot = stroke(&[]);
    three_cushions_between_them(&mut shot);
    off_table(&mut shot, "object", 0.5);

    let mut g = s3_game();
    g.process_and_advance(&mut shot).unwrap();

    assert!(!info(&g).legal);
    assert_eq!(info(&g).reason, sum_to_three::Reason::BALLS_OUTSIDE.value());
    assert!(info(&g).turn_over);
    assert_eq!(info(&g).score["A"], 0);
}

#[test]
fn test_jumped_ball_returns_to_its_starting_spot() {
    type Spot = fn(&System) -> pooltool::error::Result<(f64, f64)>;
    let cases: [(&str, Spot); 2] = [("cue", head_spot), ("object", foot_spot)];
    for (ball_id, spot) in cases {
        let mut shot = stroke(&[("cue", (0.3, 0.3)), ("object", (0.9, 2.0))]);
        hit(&mut shot, "cue", "object", 0.1);
        off_table(&mut shot, ball_id, 0.5);

        let mut g = s3_game();
        g.process_and_advance(&mut shot).unwrap();

        assert_eq!(shot.balls[ball_id].state.s, STATIONARY);
        assert!(approx_point(xy(&shot, ball_id), spot(&shot).unwrap()));
    }
}

#[test]
fn test_jumped_ball_takes_the_other_spot_when_its_own_is_occupied() {
    let mut shot = stroke(&[("cue", foot_spot_xy()), ("object", (0.9, 2.0))]);
    hit(&mut shot, "cue", "object", 0.1);
    off_table(&mut shot, "object", 0.5);

    let mut g = s3_game();
    g.process_and_advance(&mut shot).unwrap();

    assert!(approx_point(xy(&shot, "object"), head_spot(&shot).unwrap()));
    assert!(approx_point(xy(&shot, "cue"), foot_spot(&shot).unwrap()));
}

#[test]
fn test_both_balls_off_the_table_return_to_their_own_spots() {
    let mut shot = stroke(&[("cue", (0.3, 0.3)), ("object", (0.9, 2.0))]);
    hit(&mut shot, "cue", "object", 0.1);
    off_table(&mut shot, "cue", 0.4);
    off_table(&mut shot, "object", 0.5);

    let mut g = s3_game();
    g.process_and_advance(&mut shot).unwrap();

    assert!(approx_point(xy(&shot, "cue"), head_spot(&shot).unwrap()));
    assert!(approx_point(xy(&shot, "object"), foot_spot(&shot).unwrap()));
}

// ---------------------------------------------------------------------------
// Unit tests: nine-ball quirks and details
// ---------------------------------------------------------------------------

#[test]
fn nine_ball_reason_texts() {
    use nine_ball::Reason;
    assert_eq!(Reason::NONE.value(), "");
    assert_eq!(Reason::SCRATCH.value(), "Cue ball scratched!");
    assert_eq!(Reason::NO_BALL_HIT.value(), "No ball contacted");
    assert_eq!(
        Reason::WRONG_BALL_FIRST.value(),
        "Lowest ball not hit first"
    );
    assert_eq!(
        Reason::ILLEGAL_BREAK.value(),
        "No ball pocketed and fewer than 4 balls driven to a rail"
    );
    assert_eq!(
        Reason::NO_RAIL.value(),
        "Cushion not contacted after first contact"
    );
    assert_eq!(Reason::BALL_OFF_TABLE.value(), "Ball driven off the table");
    assert_eq!(Reason::THREE_FOULS.value(), "Three consecutive fouls!");
}

#[test]
fn nine_ball_initial_constraints() {
    let game = NineBall::new(None);
    let c = &game.base().shot_constraints;
    assert_eq!(c.ball_in_hand, BallInHandOptions::BEHIND_LINE);
    assert_eq!(c.movable, Some(vec!["cue".to_string()]));
    assert_eq!(c.cueable, Some(vec!["cue".to_string()]));
    assert_eq!(c.hittable, vec!["1"]);
    assert!(!c.call_shot);
}

#[test]
fn nine_ball_no_ball_hit_is_reported_before_the_wrong_ball() {
    let shot = make_shot(&[], &[]);
    assert_eq!(
        nine_ball::is_legal(&shot, false).unwrap(),
        (false, nine_ball::Reason::NO_BALL_HIT)
    );
}

#[test]
fn nine_ball_scratch_comes_first() {
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "cue", 0.2);
    assert_eq!(
        nine_ball::is_legal(&shot, true).unwrap(),
        (false, nine_ball::Reason::SCRATCH)
    );
}

#[test]
fn nine_ball_points_are_one_per_ball_and_two_for_the_nine_q_n1() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4);
    pocket(&mut shot, "9", 0.5);

    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).game_over);
    assert_eq!(info(&game).score["A"], 3);
}

#[test]
fn nine_ball_legal_shot_without_points_drops_the_key_q_n1() {
    // `Counter + Counter({name: 0})` drops non-positive entries.
    let mut game = game_on("1");
    game.process_and_advance(&mut legal_miss()).unwrap();
    assert!(!info(&game).score.contains_key("A"));
    assert_eq!(info(&game).score["A"], 0);
}

#[test]
fn nine_ball_illegal_shot_keeps_previous_counter_q_n1() {
    let mut game = game_on("1");
    game.base_mut().score = counter_of(&[("A", 4), ("B", 0)]);
    game.process_and_advance(&mut foul_shot()).unwrap();
    // Returned untouched, zero entries included.
    assert!(info(&game).score.contains_key("B"));
    assert_eq!(info(&game).score["A"], 4);
}

#[test]
fn nine_ball_legal_shot_with_scratch_asserts() {
    // `get_score` asserts that no cue ball is pocketed on a legal shot.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "cue", 0.2);
    let game = game_on("1");
    assert!(matches!(
        game.get_score(&shot, true),
        Err(Error::Assertion(m)) if m == "Legal shot has cue ball in pocket?"
    ));
}

#[test]
fn nine_ball_copy_drops_shot_info_q_n2() {
    let mut game = game_on("1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert!(game.base().shot_info.is_some());
    game.base_mut().score = counter_of(&[("A", 2)]);

    let copy = game.copy().unwrap();
    assert!(copy.base().shot_info.is_none());
    assert_eq!(copy.base().score["A"], 2);
    assert_eq!(copy.base().shot_number, game.base().shot_number);
    assert_eq!(copy.base().turn_number, game.base().turn_number);
    assert_eq!(copy.base().active_idx, game.base().active_idx);
    assert_eq!(copy.base().players, game.base().players);
    assert_eq!(copy.base().shot_constraints, game.base().shot_constraints);
    assert_eq!(copy.base().log.msgs.len(), game.base().log.msgs.len());
}

#[test]
fn nine_ball_copy_is_independent() {
    let mut game = game_on("1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    let mut copy = game.copy().unwrap();
    copy.base_mut().score.set("A", 9);
    copy.base_mut().log.add_msg("x", "neutral", false);
    assert_eq!(game.base().score["A"], 0);
    assert!(game.base().log.msgs.iter().all(|m| m.msg != "x"));
}

#[test]
fn nine_ball_foul_counter_belongs_to_the_player_q_n4() {
    // B's shots do not reset A's count, and A's two fouls stay two across B's turns.
    let mut game = game_on("1");
    game.process_and_advance(&mut foul_shot()).unwrap(); // A foul 1
    game.process_and_advance(&mut legal_miss()).unwrap(); // B legal
    game.process_and_advance(&mut foul_shot()).unwrap(); // A foul 2
    assert_eq!(game.consecutive_fouls["A"], 2);
    assert_eq!(game.consecutive_fouls["B"], 0);
    assert!(game.consecutive_fouls.contains_key("B"));
}

#[test]
fn nine_ball_warning_is_logged_once_at_two_fouls() {
    let mut game = game_on("1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();
    let warning = game
        .base()
        .log
        .msgs
        .iter()
        .find(|m| m.msg.starts_with("Warning:"))
        .unwrap();
    assert_eq!(
        warning.msg,
        "Warning: A is on two fouls. A third loses the rack."
    );
    assert_eq!(warning.sentiment, "bad");
}

#[test]
fn nine_ball_third_foul_winner_is_the_last_player() {
    let mut game = game_on("1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();
    game.process_and_advance(&mut legal_miss()).unwrap();
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert!(info(&game).game_over);
    // `advance` after a game-ending shot only logs the result.
    let last = game.base().log.msgs.last().unwrap();
    assert_eq!(last.msg, "Game over! B wins!");
    assert_eq!(game.base().turn_number, 4);
}

#[test]
fn nine_ball_log_messages_and_sentiments() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4);
    off_table(&mut shot, "2", 0.6);
    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();

    let msgs: Vec<(&str, &str)> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| (m.msg.as_str(), m.sentiment.as_str()))
        .collect();
    assert_eq!(
        msgs,
        vec![
            ("Ball(s) potted: 1", "neutral"),
            ("Ball(s) off the table: 2", "bad"),
            ("Illegal shot! Ball driven off the table", "bad"),
            ("B is up!", "good"),
        ]
    );
}

#[test]
fn nine_ball_potted_message_is_good_when_the_turn_goes_on() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "2", 0.4);
    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(game.base().log.msgs.len(), 1);
    assert_eq!(game.base().log.msgs[0].msg, "Ball(s) potted: 2");
    assert_eq!(game.base().log.msgs[0].sentiment, "good");
}

#[test]
fn nine_ball_cue_is_spotted_on_the_head_spot_after_a_foul() {
    let mut shot = make_shot(&[], &[("cue", (0.2, 0.2))]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();
    assert!(!info(&game).legal);
    assert!(approx_point(xy(&shot, "cue"), head_spot(&shot).unwrap()));
}

#[test]
fn nine_ball_spotted_nine_goes_down_the_long_string_when_blocked() {
    let (fx, fy) = foot_spot(&make_shot(&[], &[])).unwrap();
    let mut shot = make_shot(&[], &[("1", (fx, fy))]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    off_table(&mut shot, "9", 0.6);
    let mut game = game_on("1");
    game.process_and_advance(&mut shot).unwrap();
    let (x, y) = xy(&shot, "9");
    assert!((x - fx).abs() < 1e-12);
    assert!(y > fy);
}

#[test]
fn nine_ball_break_requirement_counts_distinct_object_balls() {
    let mut shot = make_shot(&[], &[]);
    // Four rail hits by the same ball are one ball, the cue ball is excluded.
    for i in 0..4 {
        rail(&mut shot, "2", 0.5 + 0.1 * i as f64);
    }
    rail(&mut shot, "cue", 1.0);
    assert!(!nine_ball::is_break_requirement_met(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    four_to_a_rail(&mut shot);
    assert!(nine_ball::is_break_requirement_met(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "7", 0.3);
    assert!(nine_ball::is_break_requirement_met(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "cue", 0.3);
    assert!(!nine_ball::is_break_requirement_met(&shot).unwrap());
}

#[test]
fn nine_ball_cushion_after_first_contact_is_strictly_after_q_n6() {
    // A cushion hit at the same time as the first contact does not count; one
    // before it does not either.
    let mut shot = make_shot(&[], &[]);
    rail(&mut shot, "1", 0.05);
    hit(&mut shot, "cue", "1", 0.1);
    assert_eq!(
        nine_ball::is_legal(&shot, false).unwrap(),
        (false, nine_ball::Reason::NO_RAIL)
    );

    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.1);
    assert_eq!(
        nine_ball::is_legal(&shot, false).unwrap(),
        (false, nine_ball::Reason::NO_RAIL)
    );

    // Any ball's cushion hit after the contact counts (the cue ball's too).
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "cue", 0.2);
    assert_eq!(
        nine_ball::is_legal(&shot, false).unwrap(),
        (true, nine_ball::Reason::NONE)
    );
}

#[test]
fn nine_ball_pocketed_ball_replaces_the_rail_off_the_break() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "3", 0.4);
    assert_eq!(
        nine_ball::is_legal(&shot, false).unwrap(),
        (true, nine_ball::Reason::NONE)
    );
}

#[test]
fn nine_ball_turn_over_game_over_and_spotting_predicates() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "9", 0.4);
    assert!(!nine_ball::is_turn_over(&shot, true).unwrap());
    assert!(nine_ball::is_turn_over(&shot, false).unwrap());
    assert!(nine_ball::is_game_over(&shot, true).unwrap());
    assert!(!nine_ball::is_game_over(&shot, false).unwrap());
    assert!(nine_ball::needs_spotting(&shot, false).unwrap());
    assert!(!nine_ball::needs_spotting(&shot, true).unwrap());

    let mut shot = make_shot(&[], &[]);
    off_table(&mut shot, "9", 0.4);
    assert!(nine_ball::needs_spotting(&shot, true).unwrap());
}

#[test]
fn nine_ball_a_shot_with_no_numbered_balls_left_errors() {
    // `get_lowest_ball` asserts when no numbered ball is on the table.
    let mut shot = make_pool_shot(&["1"], &["1"], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = game_on("1");
    let err = game.process_and_advance(&mut shot).unwrap_err();
    assert!(matches!(err, Error::Assertion(_)), "{err:?}");
}

// ---------------------------------------------------------------------------
// Unit tests: three-cushion quirks and details
// ---------------------------------------------------------------------------

#[test]
fn three_cushion_reason_texts_and_initial_constraints() {
    use three_cushion::Reason;
    assert_eq!(Reason::NONE.value(), "");
    assert_eq!(Reason::BALLS_OUTSIDE.value(), "Ball(s) off the table");
    assert_eq!(
        Reason::RED_NOT_FIRST.value(),
        "The opening stroke must be played directly on the red"
    );
    assert_eq!(three_cushion::RED, "red");

    let game = ThreeCushion::new(None);
    assert_eq!(game.win_condition, 10);
    let c = &game.base().shot_constraints;
    assert_eq!(c.ball_in_hand, BallInHandOptions::NONE);
    assert_eq!(c.movable, Some(Vec::new()));
    assert_eq!(c.cueable, Some(vec!["white".to_string()]));
    assert_eq!(c.hittable, vec!["red"]);
    assert_eq!(ThreeCushion::with_win_condition(None, 3).win_condition, 3);
}

#[test]
fn three_cushion_copy_is_not_implemented() {
    let game = ThreeCushion::new(None);
    assert!(matches!(game.copy(), Err(Error::NotImplemented(_))));
}

#[test]
fn three_cushion_next_cue_rotation_q_t3() {
    let nc = |c: &str, n: usize| three_cushion::next_cue(c, n).unwrap();
    assert_eq!(nc("white", 3), "yellow");
    assert_eq!(nc("yellow", 3), "red");
    assert_eq!(nc("red", 3), "white");
    assert_eq!(nc("yellow", 2), "white");
    assert_eq!(nc("white", 2), "yellow");
    // Q-T3: "red" maps to "yellow" for two players.
    assert_eq!(nc("red", 2), "yellow");
    assert!(matches!(
        three_cushion::next_cue("green", 2),
        Err(Error::Assertion(_))
    ));
    assert!(matches!(
        three_cushion::next_cue("white", 4),
        Err(Error::Assertion(_))
    ));
    assert!(matches!(
        three_cushion::next_cue("white", 1),
        Err(Error::Assertion(_))
    ));
}

#[test]
fn three_cushion_game_over_is_equality_q_t1() {
    let a = Player::new("A");
    let score = counter_of(&[("A", 10)]);
    assert!(three_cushion::is_game_over(&score, &a, false, 10));
    assert!(!three_cushion::is_game_over(&score, &a, true, 10));
    // Strictly `==`: a score above the win condition does not end the game.
    let score = counter_of(&[("A", 11)]);
    assert!(!three_cushion::is_game_over(&score, &a, false, 10));
    assert!(!three_cushion::is_game_over(&Counter::new(), &a, false, 10));
}

#[test]
fn three_cushion_winning_point_ends_the_game_and_names_the_winner() {
    let mut game = ThreeCushion::with_win_condition(Some(players_ab()), 2);
    game.base_mut().shot_number = 1;
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    game.process_and_advance(&mut shot).unwrap();
    assert!(!info(&game).game_over);

    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).game_over);
    assert_eq!(info(&game).winner.as_ref().unwrap().name, "A");
    assert_eq!(info(&game).score["A"], 2);
    assert_eq!(
        game.base().log.msgs.last().unwrap().msg,
        "Game over! A wins!"
    );
    // No "is up!" message on the winning shot (turn_over is false).
    assert!(
        game.base()
            .log
            .msgs
            .iter()
            .all(|m| !m.msg.ends_with("is up!"))
    );
}

#[test]
fn three_cushion_a_foul_with_a_valid_cannon_gives_no_point_q_t2() {
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    assert!(three_cushion::is_point(&shot).unwrap());
    off_table(&mut shot, "yellow", 0.6);
    // `is_point` ignores legality; `is_turn_over` combines the two.
    assert!(three_cushion::is_point(&shot).unwrap());
    assert!(three_cushion::is_turn_over(&shot, false).unwrap());
}

#[test]
fn three_cushion_point_needs_three_cushions_before_the_second_ball() {
    // Cushions after the second contact do not count.
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    rail(&mut shot, "white", 0.2);
    rail(&mut shot, "white", 0.3);
    hit(&mut shot, "white", "yellow", 0.4);
    rail(&mut shot, "white", 0.5);
    assert!(!three_cushion::is_point(&shot).unwrap());

    // The cue ball's own cushion hits only (another ball's do not count, Q-T6).
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    rail(&mut shot, "red", 0.2);
    rail(&mut shot, "red", 0.3);
    rail(&mut shot, "white", 0.35);
    hit(&mut shot, "white", "yellow", 0.4);
    assert!(!three_cushion::is_point(&shot).unwrap());

    // A repeated contact with the first ball is not the second ball.
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    rail(&mut shot, "white", 0.2);
    rail(&mut shot, "white", 0.3);
    rail(&mut shot, "white", 0.4);
    hit(&mut shot, "white", "red", 0.5);
    assert!(!three_cushion::is_point(&shot).unwrap());
}

#[test]
fn three_cushion_cushion_at_the_time_of_the_second_contact_does_not_count() {
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    rail(&mut shot, "white", 0.2);
    rail(&mut shot, "white", 0.3);
    rail(&mut shot, "white", 0.5);
    hit(&mut shot, "white", "yellow", 0.5);
    assert!(!three_cushion::is_point(&shot).unwrap());
}

#[test]
fn three_cushion_no_first_ball_hit_is_a_foul_on_the_opening() {
    let shot = carom_shot("white", &[]);
    assert_eq!(
        three_cushion::is_legal(&shot, true).unwrap(),
        (false, three_cushion::Reason::RED_NOT_FIRST)
    );
    assert_eq!(
        three_cushion::is_legal(&shot, false).unwrap(),
        (true, three_cushion::Reason::NONE)
    );
}

#[test]
fn three_cushion_off_table_is_checked_before_the_opening_rule() {
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "yellow", 0.1);
    off_table(&mut shot, "red", 0.2);
    assert_eq!(
        three_cushion::is_legal(&shot, true).unwrap(),
        (false, three_cushion::Reason::BALLS_OUTSIDE)
    );
}

#[test]
fn three_cushion_cue_ball_rotates_when_the_turn_is_over() {
    let mut game = tc_game_on(false);
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    game.process_and_advance(&mut shot).unwrap();
    // The shooter's ball id rotates and `advance` sets it on the cue.
    assert_eq!(shot.cue.cue_ball_id, "yellow");
    assert_eq!(
        game.base().shot_constraints.cueable,
        Some(vec!["yellow".to_string()])
    );
    assert!(game.base().shot_constraints.hittable.is_empty());
    assert_eq!(active(&game), "B");

    // Continuing the turn keeps the ball.
    let mut game = tc_game_on(false);
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(shot.cue.cue_ball_id, "white");
}

#[test]
fn three_cushion_with_three_players_the_red_comes_after_the_yellow() {
    let mut game = ThreeCushion::new(Some(vec![
        Player::new("A"),
        Player::new("B"),
        Player::new("C"),
    ]));
    game.base_mut().shot_number = 1;
    game.base_mut().shot_constraints.cueable = Some(vec!["yellow".to_string()]);
    let mut shot = carom_shot("yellow", &[]);
    hit(&mut shot, "yellow", "white", 0.1);
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(shot.cue.cue_ball_id, "red");
}

#[test]
fn three_cushion_spots_order_and_errors_q_t4() {
    let shot = carom_shot("white", &[]);
    let spots = three_cushion::spots(&shot).unwrap();
    let keys: Vec<&str> = spots.keys().map(|k| k.as_str()).collect();
    assert_eq!(keys, vec!["red", "white", "yellow"]);
    assert_eq!(spots["red"], foot_spot(&shot).unwrap());
    assert_eq!(spots["white"], head_spot(&shot).unwrap());
    assert_eq!(spots["yellow"], center_spot(&shot).unwrap());

    // The shooter's ball decides which ball is the opponent's.
    let shot = carom_shot("yellow", &[]);
    let keys: Vec<String> = three_cushion::spots(&shot)
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, vec!["red", "yellow", "white"]);

    // Exactly three balls are required (`(opponent,) = [...]`).
    let two = {
        let mut s = carom_shot("white", &[]);
        s.balls.shift_remove("yellow");
        s
    };
    assert!(matches!(three_cushion::spots(&two), Err(Error::Value(_))));
    let four = carom_shot("white", &[("extra", (0.2, 0.2))]);
    assert!(matches!(three_cushion::spots(&four), Err(Error::Value(_))));
}

#[test]
fn three_cushion_spotting_order_is_red_shooter_opponent() {
    // Red and white off the table, yellow sits on the red's spot: the red must
    // wait for no one (white is spotted after the red, on the head spot).
    let l = billiard_table().l().unwrap();
    let yellow = foot_spot(&carom_shot("white", &[])).unwrap();
    let mut shot = carom_shot(
        "white",
        &[
            ("white", (0.3, 0.3)),
            ("yellow", yellow),
            ("red", (0.3, l - 0.3)),
        ],
    );
    off_table(&mut shot, "white", 0.1);
    off_table(&mut shot, "red", 0.2);
    three_cushion::spot_jumped_balls(&mut shot, &["white".to_string(), "red".to_string()]).unwrap();
    // Red first: its spot (foot) is taken by yellow, so it takes yellow's spot,
    // the centre; then white goes to its head spot.
    assert!(approx_point(xy(&shot, "red"), center_spot(&shot).unwrap()));
    assert!(approx_point(xy(&shot, "white"), head_spot(&shot).unwrap()));
}

#[test]
fn three_cushion_chain_of_occupied_spots_is_followed_q_t4() {
    // Red jumped; yellow sits on the red's spot (foot) and white on yellow's spot
    // (centre): red follows the chain foot -> centre -> head and lands on white's
    // own head spot. (The "Every spot is occupied" assertion needs one ball that
    // overlaps two spots, which no standard table allows.)
    let t = billiard_table();
    let (w, l) = (t.w().unwrap(), t.l().unwrap());
    let foot = (w / 2.0, 3.0 * l / 4.0);
    let center = (w / 2.0, l / 2.0);
    let head = (w / 2.0, l / 4.0);
    let mut shot = carom_shot(
        "white",
        &[("white", center), ("yellow", foot), ("red", (0.3, 0.3))],
    );
    off_table(&mut shot, "red", 0.1);
    three_cushion::spot_jumped_balls(&mut shot, &["red".to_string()]).unwrap();
    assert!(approx_point(xy(&shot, "red"), head));
}

#[test]
fn three_cushion_unknown_jumped_ball_is_a_value_error() {
    let mut shot = carom_shot("white", &[]);
    let err = three_cushion::spot_jumped_balls(&mut shot, &["blue".to_string()]).unwrap_err();
    assert!(matches!(err, Error::Value(m) if m == "'blue' is not in list"));
}

#[test]
fn three_cushion_log_messages() {
    let mut game = tc_game_on(true);
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "yellow", 0.1);
    game.process_and_advance(&mut shot).unwrap();
    let msgs: Vec<(&str, &str)> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| (m.msg.as_str(), m.sentiment.as_str()))
        .collect();
    assert_eq!(
        msgs,
        vec![
            (
                "Foul! The opening stroke must be played directly on the red",
                "bad"
            ),
            ("B is up!", "good"),
        ]
    );
}

#[test]
fn three_cushion_score_mutates_in_place_and_updates_the_old_shot_info_q_d2() {
    // Python: `ShotInfo.score` and `Ruleset.score` are one `Counter`; the next
    // shot's in-place increment is visible through the previous `ShotInfo`.
    let mut game = tc_game_on(false);
    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(info(&game).score["A"], 1);

    let mut shot = carom_shot("white", &[]);
    three_cushions_then_yellow(&mut shot);
    let new = game.build_shot_info(&shot).unwrap();
    assert_eq!(new.score["A"], 2);
    assert_eq!(game.base().score["A"], 2);
    // Not yet processed, but the old info shares the counter.
    assert_eq!(game.base().shot_info().unwrap().score["A"], 2);
}

#[test]
fn three_cushion_turn_over_returns_the_same_score() {
    let mut game = tc_game_on(false);
    game.base_mut().score = counter_of(&[("B", 3)]);
    let mut shot = carom_shot("white", &[]);
    hit(&mut shot, "white", "red", 0.1);
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(info(&game).score, counter_of(&[("B", 3)]));
    assert_eq!(game.base().score, counter_of(&[("B", 3)]));
}

// ---------------------------------------------------------------------------
// Unit tests: sum-to-three quirks and details
// ---------------------------------------------------------------------------

#[test]
fn sum_to_three_constants_and_initial_constraints() {
    assert_eq!(sum_to_three::CUE, "cue");
    assert_eq!(sum_to_three::OBJECT, "object");
    assert_eq!(
        sum_to_three::CUSHIONS,
        [
            EventType::BALL_LINEAR_CUSHION,
            EventType::BALL_CIRCULAR_CUSHION
        ]
    );
    assert_eq!(sum_to_three::Reason::NONE.value(), "");
    assert_eq!(
        sum_to_three::Reason::BALLS_OUTSIDE.value(),
        "Ball(s) off the table"
    );
    let game = SumToThree::new(None);
    assert_eq!(game.win_condition, 10);
    let c = &game.base().shot_constraints;
    assert_eq!(c.ball_in_hand, BallInHandOptions::NONE);
    assert_eq!(c.movable, Some(Vec::new()));
    assert_eq!(c.cueable, Some(vec!["cue".to_string()]));
    assert_eq!(c.hittable, vec!["object"]);
    assert_eq!(SumToThree::with_win_condition(None, 4).win_condition, 4);
    assert!(matches!(game.copy(), Err(Error::NotImplemented(_))));
}

#[test]
fn sum_to_three_cushions_count_over_the_whole_shot_q_3a() {
    // Cushions before the ball-ball contact and by either ball count; the
    // total must be exactly three.
    let mut shot = stroke(&[]);
    rail(&mut shot, "object", 0.05);
    rail(&mut shot, "cue", 0.06);
    rail(&mut shot, "cue", 0.07);
    hit(&mut shot, "cue", "object", 0.1);
    assert!(sum_to_three::is_point(&shot).unwrap());

    // A ball-ball hit is enough, whichever balls, and three cushions after it.
    let mut shot = stroke(&[]);
    hit(&mut shot, "cue", "object", 0.1);
    for t in [0.2, 0.3, 0.4, 0.5] {
        rail(&mut shot, "cue", t);
    }
    assert!(!sum_to_three::is_point(&shot).unwrap());

    // No ball-ball hit: no point even with three cushions.
    let mut shot = stroke(&[]);
    for t in [0.2, 0.3, 0.4] {
        rail(&mut shot, "cue", t);
    }
    assert!(!sum_to_three::is_point(&shot).unwrap());
}

#[test]
fn sum_to_three_game_over_is_equality() {
    let a = Player::new("A");
    assert!(sum_to_three::is_game_over(
        &counter_of(&[("A", 10)]),
        &a,
        false,
        10
    ));
    assert!(!sum_to_three::is_game_over(
        &counter_of(&[("A", 11)]),
        &a,
        false,
        10
    ));
    assert!(!sum_to_three::is_game_over(
        &counter_of(&[("A", 10)]),
        &a,
        true,
        10
    ));
}

#[test]
fn sum_to_three_winning_stroke_ends_the_game() {
    let mut g = SumToThree::with_win_condition(Some(players_ab()), 1);
    let mut shot = stroke(&[]);
    three_cushions_between_them(&mut shot);
    g.process_and_advance(&mut shot).unwrap();
    assert!(info(&g).game_over);
    assert_eq!(info(&g).winner.as_ref().unwrap().name, "A");
    assert_eq!(g.base().log.msgs.last().unwrap().msg, "Game over! A wins!");
}

#[test]
fn sum_to_three_ignores_the_cue_ball_id_q_3c() {
    // A shot whose cue ball id is something else still counts "cue" / "object".
    let mut shot = stroke(&[]);
    shot.cue.cue_ball_id = "other".to_string();
    three_cushions_between_them(&mut shot);
    assert!(sum_to_three::is_point(&shot).unwrap());
}

#[test]
fn sum_to_three_constraints_stay_the_same_object_value() {
    let mut g = s3_game();
    let before = g.base().shot_constraints.clone();
    let mut shot = stroke(&[]);
    hit(&mut shot, "cue", "object", 0.1);
    g.process_and_advance(&mut shot).unwrap();
    assert_eq!(g.base().shot_constraints, before);
    assert_eq!(shot.cue.cue_ball_id, "cue");
}

#[test]
fn sum_to_three_spots_and_single_swap_q_3b() {
    let shot = stroke(&[]);
    let spots = sum_to_three::spots(&shot).unwrap();
    assert_eq!(spots["cue"], head_spot(&shot).unwrap());
    assert_eq!(spots["object"], foot_spot(&shot).unwrap());

    // Unknown id: KeyError.
    let mut shot = stroke(&[]);
    let err = sum_to_three::spot_jumped_balls(&mut shot, &["x".to_string()]).unwrap_err();
    assert!(matches!(err, Error::Key(_)));
}

#[test]
fn sum_to_three_jumped_balls_are_spotted_in_event_order_q_3b() {
    // Both off the table: each goes to its own spot, whatever the order.
    let mut shot = stroke(&[("cue", (0.3, 0.3)), ("object", (0.9, 2.0))]);
    off_table(&mut shot, "object", 0.1);
    off_table(&mut shot, "cue", 0.2);
    sum_to_three::spot_jumped_balls(&mut shot, &["object".to_string(), "cue".to_string()]).unwrap();
    assert!(approx_point(xy(&shot, "object"), foot_spot(&shot).unwrap()));
    assert!(approx_point(xy(&shot, "cue"), head_spot(&shot).unwrap()));
}

#[test]
fn sum_to_three_log_messages() {
    let mut g = s3_game();
    let mut shot = stroke(&[]);
    hit(&mut shot, "cue", "object", 0.1);
    off_table(&mut shot, "object", 0.2);
    g.process_and_advance(&mut shot).unwrap();
    let msgs: Vec<(&str, &str)> = g
        .base()
        .log
        .msgs
        .iter()
        .map(|m| (m.msg.as_str(), m.sentiment.as_str()))
        .collect();
    assert_eq!(
        msgs,
        vec![("Foul! Ball(s) off the table", "bad"), ("B is up!", "good")]
    );
}

#[test]
fn sum_to_three_score_mutates_in_place_and_updates_the_old_shot_info_q_d2() {
    let mut g = s3_game();
    let mut shot = stroke(&[]);
    three_cushions_between_them(&mut shot);
    g.process_and_advance(&mut shot).unwrap();
    assert_eq!(info(&g).score["A"], 1);

    let mut shot = stroke(&[]);
    three_cushions_between_them(&mut shot);
    let new = g.build_shot_info(&shot).unwrap();
    assert_eq!(new.score["A"], 2);
    assert_eq!(g.base().shot_info().unwrap().score["A"], 2);
}
