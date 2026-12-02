//! Tests of work package C26: snooker (`ruleset/snooker/{balls, utils, core}`).
//!
//! * Fixtures of the oracle: `rules/snooker/{sim_00..02, syn_00..03}.json` (seven
//!   sequences, replayed through `Snooker::process_and_advance`: `ShotInfo`, game
//!   attributes incl. the phase, cue ball id, ball states after respotting and log).
//! * `tests/ruleset/test_snooker.py` of upstream, ported case by case (same
//!   names, snake_case), with the helpers of `tests/ruleset/_helpers.py` it uses.
//! * Unit tests for every function of the package and the quirks Q-SN1, Q-SN2,
//!   Q-SN3 (see the handoff) and Q-D2.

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
use pooltool::objects::ball::datatypes::{Ball, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::ruleset::datatypes::{BallInHandOptions, Player, Ruleset, ShotConstraints};
use pooltool::ruleset::snooker::balls::{
    BallGroup, BallInfo, ball_info, ball_infos, ball_infos_dict,
};
use pooltool::ruleset::snooker::core::{
    _Snooker, Snooker, decide_winner, is_game_over, is_legal, is_turn_over,
};
use pooltool::ruleset::snooker::utils::{
    GamePhase, Reason, are_reds_done, game_phase, get_color_balls_to_be_potted,
    get_continued_player_ball_group, get_foul_points, get_lowest_pottable,
    get_next_player_ball_group, get_on_balls, is_cue_ball_out_of_play, is_off_ball_hit_first,
    is_off_ball_pocketed, is_transition_to_sequential_mode, on_final_black, spot_colour,
    spot_colours, spot_cue_ball, spot_of,
};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Value};
use pooltool::testkit::tol::{Tol, assert_f64};

// ---------------------------------------------------------------------------
// tests/ruleset/_helpers.py (the part test_snooker.py uses): the cushion and
// pocket objects of the helper come from the default pocket table.
// ---------------------------------------------------------------------------

fn pocket_table() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

fn snooker_table() -> Table {
    Table::default(TableType::SNOOKER).unwrap()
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

// ---------------------------------------------------------------------------
// tests/ruleset/test_snooker.py: module level helpers
// ---------------------------------------------------------------------------

type Xy = (f64, f64);

fn reds() -> &'static [&'static str] {
    BallGroup::REDS.balls()
}

fn colours() -> &'static [&'static str] {
    BallGroup::COLORS.balls()
}

fn ball_radius() -> f64 {
    // `Ball.create("black").params.R`
    BallParams::default().R
}

fn players() -> Vec<Player> {
    vec![Player::new("A"), Player::new("B")]
}

fn wl() -> (f64, f64) {
    let t = snooker_table();
    (t.w().unwrap(), t.l().unwrap())
}

fn ball_at(id: &str, xy: Xy) -> Ball {
    Ball::create(id, Some([xy.0, xy.1]), None, BallParams::default())
}

fn cue_for(cue_ball_id: &str) -> Cue {
    Cue {
        cue_ball_id: cue_ball_id.to_string(),
        ..Cue::default()
    }
}

fn spot(ball_id: &str) -> Xy {
    spot_of(&frame(&[], &[]), ball_id).unwrap()
}

/// Every ball on its spot, the reds in a row across the table above the blue.
///
/// Balls in `down` start the stroke pocketed. `positions` override positions.
fn frame(down: &[&str], positions: &[(&str, Xy)]) -> System {
    let (_, l) = wl();
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for (i, red) in reds().iter().enumerate() {
        balls.insert(
            red.to_string(),
            ball_at(red, (0.1 + 0.11 * i as f64, 0.65 * l)),
        );
    }
    for colour in colours().iter().chain(["white"].iter()) {
        balls.insert(colour.to_string(), ball_at(colour, (0.0, 0.0)));
    }
    let mut shot = System::new(cue_for("white"), snooker_table(), balls).unwrap();
    for colour in colours().iter().chain(["white"].iter()) {
        let xy = spot_of(&shot, colour).unwrap();
        let rvw = &mut shot.balls.get_mut(*colour).unwrap().state.rvw;
        rvw[0][0] = xy.0;
        rvw[0][1] = xy.1;
    }
    for (ball_id, xy) in positions {
        let rvw = &mut shot.balls.get_mut(*ball_id).unwrap().state.rvw;
        rvw[0][0] = xy.0;
        rvw[0][1] = xy.1;
    }
    for ball_id in down {
        shot.balls.get_mut(*ball_id).unwrap().state.s = POCKETED;
    }
    for ball in shot.balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    shot
}

fn on_reds() -> Snooker {
    Snooker::new(Some(players()))
}

/// A frame in the sequential phase with player A on `colour`.
fn on_colour(colour: &str) -> Snooker {
    let mut game = Snooker::new(Some(players()));
    game.phase = GamePhase::SEQUENTIAL;
    game.base_mut().shot_constraints = ShotConstraints {
        ball_in_hand: BallInHandOptions::NONE,
        movable: Some(vec![]),
        cueable: Some(vec!["white".to_string()]),
        hittable: vec![colour.to_string()],
        call_shot: true,
        ball_call: Some(colour.to_string()),
        pocket_call: Some("lb".to_string()),
    };
    game
}

/// Record the end of the stroke in each ball's history, then process it.
fn play(game: &mut Snooker, shot: &mut System) {
    for ball in shot.balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    game.process_and_advance(shot).unwrap();
}

fn position(shot: &System, ball_id: &str) -> Xy {
    let rvw = &shot.balls[ball_id].state.rvw;
    (rvw[0][0], rvw[0][1])
}

/// `pytest.approx` on a pair: relative 1e-6, absolute `abs`.
fn approx(a: f64, b: f64, abs: f64) -> bool {
    (a - b).abs() <= abs.max(1e-6 * b.abs())
}

fn approx_xy(a: Xy, b: Xy) -> bool {
    approx(a.0, b.0, 1e-12) && approx(a.1, b.1, 1e-12)
}

fn info(game: &Snooker) -> &pooltool::ruleset::datatypes::ShotInfo {
    game.base().shot_info().unwrap()
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// tests/ruleset/test_snooker.py
// ---------------------------------------------------------------------------

#[test]
fn test_cue_ball_forced_off_is_a_foul_with_the_cue_ball_in_hand() {
    // Rules 11(b)(x) and Section 2 Rule 9(a)(iii).
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    off_table(&mut shot, "white", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::CUE_OFF_TABLE.value());
    assert_eq!(info(&game).score.get("B"), 4);
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::SEMICIRCLE
    );
    assert_eq!(shot.balls["white"].state.s, STATIONARY);
    assert!(approx_xy(position(&shot, "white"), spot("white")));
}

#[test]
fn test_red_forced_off_is_a_foul_and_is_not_replaced() {
    // Rules 11(b)(x) and 3(i).
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    off_table(&mut shot, "red_01", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::BALL_OFF_TABLE.value());
    assert_eq!(info(&game).score.get("B"), 4);
    assert_eq!(shot.balls["red_01"].state.s, OFF_TABLE);
}

#[test]
fn test_colour_forced_off_costs_its_value_and_is_respotted() {
    // Rules 11(b)(x) and 7.
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    rail(&mut shot, "red_01", 0.3);
    off_table(&mut shot, "black", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(!info(&game).legal);
    assert_eq!(info(&game).score.get("B"), 7);
    assert_eq!(shot.balls["black"].state.s, STATIONARY);
    assert!(approx_xy(position(&shot, "black"), spot("black")));
}

#[test]
fn test_colour_pocketed_on_a_foul_is_respotted() {
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "pink", 0.1);
    pocket(&mut shot, "pink", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert_eq!(info(&game).reason, Reason::OFF_BALL_HIT_FIRST.value());
    assert_eq!(info(&game).score.get("B"), 6);
    assert!(approx_xy(position(&shot, "pink"), spot("pink")));
}

#[test]
fn test_occupied_spot_sends_the_colour_to_the_highest_free_spot() {
    // Rule 7(e): the blue's spot is covered and the black's spot is free.
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown"]);
    let mut shot = frame(&down, &[("black", spot("blue"))]);
    hit(&mut shot, "white", "blue", 0.1);
    off_table(&mut shot, "blue", 0.5);

    let mut game = on_colour("blue");
    play(&mut game, &mut shot);

    assert!(approx_xy(position(&shot, "blue"), spot("black")));
    assert!(approx_xy(position(&shot, "black"), spot("blue")));
    assert_eq!(game.base().shot_constraints.hittable, strs(&["blue"]));
}

#[test]
fn test_all_spots_occupied_places_the_colour_toward_the_top_cushion() {
    // Rule 7(g): every spot holds a colour, so the black goes up the table.
    let mut shot = frame(&[], &[("red_01", spot("black"))]);
    hit(&mut shot, "white", "red_02", 0.1);
    rail(&mut shot, "red_02", 0.3);
    off_table(&mut shot, "black", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    let (bx, by) = spot("black");
    let (x, y) = position(&shot, "black");
    assert!(approx(x, bx, 1e-12));
    assert!(approx(y, by + 2.0 * ball_radius(), 1e-3), "y = {y}");
}

#[test]
fn test_colours_are_spotted_highest_value_first() {
    // Rule 7(f): the black takes the shared spot and the pink goes above it.
    let mut shot = frame(&[], &[("red_01", spot("pink"))]);
    hit(&mut shot, "white", "red_02", 0.1);
    rail(&mut shot, "red_02", 0.3);
    off_table(&mut shot, "pink", 0.5);
    off_table(&mut shot, "black", 0.6);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(approx_xy(position(&shot, "black"), spot("black")));
    let (px, py) = spot("pink");
    let (x, y) = position(&shot, "pink");
    assert!(approx(x, px, 1e-12));
    assert!(y > py);
}

#[test]
fn test_cue_ball_in_hand_avoids_a_ball_on_its_spot() {
    let mut shot = frame(&[], &[("red_01", spot("white"))]);
    hit(&mut shot, "white", "red_02", 0.1);
    off_table(&mut shot, "white", 0.5);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    let (wx, wy) = spot("white");
    let (x, y) = position(&shot, "white");
    assert!(approx(x, wx, 1e-12));
    assert!(approx(y, wy - 2.0 * ball_radius(), 1e-3), "y = {y}");
}

#[test]
fn test_forcing_off_the_ball_on_in_the_sequential_phase_respots_it() {
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown"]);
    let mut shot = frame(&down, &[("blue", (0.3, 0.3))]);
    hit(&mut shot, "white", "blue", 0.1);
    off_table(&mut shot, "blue", 0.5);

    let mut game = on_colour("blue");
    play(&mut game, &mut shot);

    assert!(!info(&game).legal);
    assert_eq!(info(&game).score.get("B"), 5);
    assert!(approx_xy(position(&shot, "blue"), spot("blue")));
    assert_eq!(game.base().shot_constraints.hittable, strs(&["blue"]));
}

// ---------------------------------------------------------------------------
// Fixture replay: rules/snooker/*.json
// ---------------------------------------------------------------------------

fn f(v: &Value) -> f64 {
    fixtures::f64_of(v)
}

fn agent_types(event_type: EventType) -> Vec<AgentType> {
    match event_type {
        EventType::BALL_BALL => vec![AgentType::BALL, AgentType::BALL],
        EventType::BALL_LINEAR_CUSHION => vec![AgentType::BALL, AgentType::LINEAR_CUSHION_SEGMENT],
        EventType::BALL_CIRCULAR_CUSHION => {
            vec![AgentType::BALL, AgentType::CIRCULAR_CUSHION_SEGMENT]
        }
        EventType::BALL_POCKET => vec![AgentType::BALL, AgentType::POCKET],
        EventType::STICK_BALL => vec![AgentType::CUE, AgentType::BALL],
        EventType::NONE => vec![AgentType::NULL],
        EventType::BALL_OFF_TABLE
        | EventType::SPINNING_STATIONARY
        | EventType::ROLLING_STATIONARY
        | EventType::ROLLING_SPINNING
        | EventType::SLIDING_ROLLING => vec![AgentType::BALL],
        other => panic!("event type {other:?} not in the snooker fixtures"),
    }
}

/// A `System` built from the `shot` object of a step (see `fixtures/README.md`,
/// `rules/`): balls with `history = [first, last]` and the final state `last`.
fn system_from_step(shot: &Value) -> System {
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

    assert_eq!(shot["table"].as_str().unwrap(), "Generic Snooker");
    let mut system = System::new(cue, snooker_table(), balls).unwrap();
    for e in shot["events"].as_array().unwrap() {
        let event_type = EventType::from_value(e["event_type"].as_str().unwrap()).unwrap();
        let ids = e["ids"].as_array().unwrap();
        let types = agent_types(event_type);
        assert_eq!(ids.len(), types.len());
        let agents: Vec<Agent> = ids
            .iter()
            .zip(types)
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

fn counter_matches(c: &Counter, v: &Value) -> bool {
    let m = v.as_object().unwrap();
    c.len() == m.len() && m.iter().all(|(k, n)| c.get(k) == n.as_i64().unwrap())
}

/// Replays one sequence; returns the number of steps.
fn replay(file: &str) -> usize {
    let doc = fixtures::load_json(file);
    let game_players: Vec<Player> = doc["meta"]["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Player::new(p.as_str().unwrap()))
        .collect();
    assert_eq!(doc["meta"]["game"].as_str().unwrap(), "Snooker");
    let mut game = _Snooker::new(Some(game_players));

    let steps = doc["steps"].as_array().unwrap();
    assert_eq!(steps.len() as i64, doc["meta"]["n_shots"].as_i64().unwrap());
    for (i, step) in steps.iter().enumerate() {
        let what = |s: &str| format!("{file} step {i}: {s}");

        // The harness sets the calls where the shot must be called; the rest of
        // the constraints are what the ruleset held.
        let before = constraints_from(&step["constraints_before"]["constraints"]);
        let mut held = game.base().shot_constraints.clone();
        if before.call_shot {
            held.ball_call = before.ball_call.clone();
            held.pocket_call = before.pocket_call.clone();
        }
        assert_eq!(held, before, "{}", what("constraints_before"));
        game.base_mut().shot_constraints = held;

        let mut shot = system_from_step(&step["shot"]);
        game.process_and_advance(&mut shot).unwrap();

        let want = &step["shot_info"];
        let got = game.base().shot_info().unwrap();
        assert_eq!(got.player.name, want["player"].as_str().unwrap());
        assert_eq!(
            got.legal,
            want["legal"].as_bool().unwrap(),
            "{}",
            what("legal")
        );
        assert_eq!(
            got.reason,
            want["reason"].as_str().unwrap(),
            "{}",
            what("reason")
        );
        assert_eq!(
            got.turn_over,
            want["turn_over"].as_bool().unwrap(),
            "{}",
            what("turn_over")
        );
        assert_eq!(
            got.game_over,
            want["game_over"].as_bool().unwrap(),
            "{}",
            what("game_over")
        );
        assert_eq!(
            got.winner.as_ref().map(|w| w.name.as_str()),
            want["winner"].as_str(),
            "{}",
            what("winner")
        );
        assert!(
            counter_matches(&got.score, &want["score"]),
            "{}",
            what("score")
        );
        assert_eq!(got.rerack, want["rerack"].as_bool().unwrap());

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
            what("next constraints")
        );
        assert_eq!(
            game.phase.value(),
            after["phase"].as_str().unwrap(),
            "{}",
            what("phase")
        );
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

        // The log accumulates over the sequence (`log` holds all messages so far).
        let want_log = step["log"].as_array().unwrap();
        let msgs = &base.log.msgs;
        assert_eq!(msgs.len(), want_log.len(), "{}", what("log length"));
        for (m, w) in msgs.iter().zip(want_log) {
            assert_eq!(m.msg, w["msg"].as_str().unwrap(), "{}", what("log msg"));
            assert_eq!(m.sentiment, w["sentiment"].as_str().unwrap());
            assert_eq!(m.quiet, w["quiet"].as_bool().unwrap());
            assert!(!m.broadcast);
        }
    }
    steps.len()
}

#[test]
fn snooker_fixture_replay_sim_00() {
    assert!(replay("rules/snooker/sim_00.json") > 0);
}

#[test]
fn snooker_fixture_replay_sim_01() {
    assert!(replay("rules/snooker/sim_01.json") > 0);
}

#[test]
fn snooker_fixture_replay_sim_02() {
    assert!(replay("rules/snooker/sim_02.json") > 0);
}

#[test]
fn snooker_fixture_replay_syn_00() {
    assert!(replay("rules/snooker/syn_00.json") > 0);
}

#[test]
fn snooker_fixture_replay_syn_01() {
    assert!(replay("rules/snooker/syn_01.json") > 0);
}

#[test]
fn snooker_fixture_replay_syn_02() {
    assert!(replay("rules/snooker/syn_02.json") > 0);
}

#[test]
fn snooker_fixture_replay_syn_03() {
    assert!(replay("rules/snooker/syn_03.json") > 0);
}

/// `fixtures/c26/game_over.json`: strokes on the final black (made by
/// `oracle/gen_c26.py`), one fresh game per case.
#[test]
fn game_over_fixture_replay() {
    let doc = fixtures::load_json("c26/game_over.json");
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len() as i64, doc["meta"]["n_cases"].as_i64().unwrap());
    let mut n_errors = 0;
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let what = |s: &str| format!("{name}: {s}");

        let initial = &case["initial"];
        let ps: Vec<Player> = initial["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| Player::new(p.as_str().unwrap()))
            .collect();
        let mut game = Snooker::new(Some(ps));
        game.phase = GamePhase::from_value(initial["phase"].as_str().unwrap()).unwrap();
        game.base_mut().shot_constraints = constraints_from(&initial["constraints"]);
        game.base_mut().score = Counter::from_pairs(
            initial["score"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_i64().unwrap())),
        );

        let mut shot = system_from_step(&case["shot"]);
        let result = game.process_and_advance(&mut shot);

        let want = &case["shot_info"];
        let got = game.base().shot_info().unwrap();
        assert_eq!(got.player.name, want["player"].as_str().unwrap());
        assert_eq!(
            got.legal,
            want["legal"].as_bool().unwrap(),
            "{}",
            what("legal")
        );
        assert_eq!(
            got.reason,
            want["reason"].as_str().unwrap(),
            "{}",
            what("reason")
        );
        assert_eq!(
            got.turn_over,
            want["turn_over"].as_bool().unwrap(),
            "{}",
            what("turn_over")
        );
        assert_eq!(
            got.game_over,
            want["game_over"].as_bool().unwrap(),
            "{}",
            what("game_over")
        );
        assert_eq!(
            got.winner.as_ref().map(|w| w.name.as_str()),
            want["winner"].as_str(),
            "{}",
            what("winner")
        );
        assert!(
            counter_matches(&got.score, &want["score"]),
            "{}",
            what("score")
        );

        let want_log = case["log"].as_array().unwrap();
        let msgs = &game.base().log.msgs;
        assert_eq!(msgs.len(), want_log.len(), "{}", what("log length"));
        for (m, w) in msgs.iter().zip(want_log) {
            assert_eq!(m.msg, w["msg"].as_str().unwrap());
            assert_eq!(m.sentiment, w["sentiment"].as_str().unwrap());
        }

        if let Some(error) = case["error"].as_str() {
            n_errors += 1;
            assert_eq!(
                result.unwrap_err().python_name(),
                error,
                "{}",
                what("error")
            );
            continue;
        }
        result.unwrap();

        let after = &case["game_after"];
        let base = game.base();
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
            what("constraints")
        );
        assert_eq!(game.phase.value(), after["phase"].as_str().unwrap());
        assert_eq!(
            shot.cue.cue_ball_id,
            case["cue_ball_id_after"].as_str().unwrap()
        );
        for (id, want) in case["balls_after"].as_object().unwrap() {
            let ball = &shot.balls[id];
            for (k, expected) in fixtures::vec3(&want["xyz"]).iter().enumerate() {
                assert_f64(ball.state.rvw[0][k], *expected, Tol::Exact, &what(id));
            }
            assert_eq!(ball.state.s, fixtures::i64_of(&want["s"]), "{}", what(id));
        }
    }
    assert_eq!(n_errors, doc["meta"]["n_errors"].as_i64().unwrap());
    assert!(n_errors >= 1);
}

#[test]
fn snooker_fixtures_cover_the_index() {
    let index = fixtures::load_json("rules/index.json");
    let n = index["sequences"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["id"].as_str().unwrap().starts_with("snooker/"))
        .count();
    assert_eq!(n, 7);
}

// ---------------------------------------------------------------------------
// Unit tests: balls.py
// ---------------------------------------------------------------------------

#[test]
fn ball_group_balls_and_values() {
    assert_eq!(BallGroup::REDS.value(), "reds");
    assert_eq!(BallGroup::COLORS.value(), "colors");
    assert_eq!(BallGroup::REDS.balls().len(), 15);
    assert_eq!(BallGroup::REDS.balls()[0], "red_01");
    assert_eq!(BallGroup::REDS.balls()[14], "red_15");
    assert_eq!(
        BallGroup::COLORS.balls(),
        ["yellow", "green", "brown", "blue", "pink", "black"]
    );
    assert_eq!(BallGroup::COLORS.balls_vec(), strs(colours()));
}

#[test]
fn ball_group_get_matches_subsets() {
    assert_eq!(BallGroup::get(&["red_03"]).unwrap(), BallGroup::REDS);
    assert_eq!(
        BallGroup::get(&["red_03", "red_15"]).unwrap(),
        BallGroup::REDS
    );
    assert_eq!(BallGroup::get(&["black"]).unwrap(), BallGroup::COLORS);
    assert_eq!(
        BallGroup::get(&["pink", "yellow"]).unwrap(),
        BallGroup::COLORS
    );
    assert_eq!(BallGroup::get(reds()).unwrap(), BallGroup::REDS);
    assert_eq!(BallGroup::get(colours()).unwrap(), BallGroup::COLORS);
}

#[test]
fn ball_group_get_rejects_mixed_and_unknown_balls() {
    let err = BallGroup::get(&["red_01", "black"]).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(
        err.message(),
        "Cannot match ('red_01', 'black') to a BallGroup"
    );
    let err = BallGroup::get(&["white"]).unwrap_err();
    assert_eq!(err.message(), "Cannot match ('white',) to a BallGroup");
    assert!(BallGroup::get(&["red_16"]).is_err());
}

#[test]
fn quirk_q_sn1_empty_tuple_is_the_colors_group() {
    // `all([])` is true and the colours are tested first; the branch before
    // them (`balls in _group_to_balls_dict`) never fires.
    let none: [&str; 0] = [];
    assert_eq!(BallGroup::get(&none).unwrap(), BallGroup::COLORS);
}

#[test]
fn ball_infos_dict_has_the_eight_kinds_in_order() {
    let dict = ball_infos_dict();
    let keys: Vec<&str> = dict.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "white", "red", "yellow", "green", "brown", "blue", "pink", "black"
        ]
    );
    let rows: Vec<(bool, i64, i64)> = dict
        .values()
        .map(|i| (i.color, i.order, i.points))
        .collect();
    assert_eq!(
        rows,
        [
            (false, -1, 4),
            (false, -1, 1),
            (true, 0, 2),
            (true, 1, 3),
            (true, 2, 4),
            (true, 3, 5),
            (true, 4, 6),
            (true, 5, 7),
        ]
    );
    for (key, info) in dict {
        assert_eq!(&info.id, key);
    }
}

#[test]
fn ball_info_respots_come_from_the_colour_spots() {
    assert_eq!(ball_info("red").unwrap().respot, None);
    assert_eq!(
        ball_info("white").unwrap().respot,
        Some((7.0 / 12.0, 0.2045))
    );
    assert_eq!(ball_info("yellow").unwrap().respot, Some((0.666, 0.2045)));
    assert_eq!(ball_info("green").unwrap().respot, Some((0.333, 0.2045)));
    assert_eq!(ball_info("brown").unwrap().respot, Some((0.5, 0.2045)));
    assert_eq!(ball_info("blue").unwrap().respot, Some((0.5, 0.5)));
    assert_eq!(ball_info("pink").unwrap().respot, Some((0.5, 0.75)));
    assert_eq!(ball_info("black").unwrap().respot, Some((0.5, 10.0 / 11.0)));
}

#[test]
fn ball_info_maps_every_red_to_the_red_kind() {
    for red in reds() {
        let info = ball_info(red).unwrap();
        assert_eq!(info.id, "red");
        assert_eq!(info.points, 1);
        assert!(!info.color);
    }
    assert_eq!(ball_info("red").unwrap().id, "red");
}

#[test]
fn ball_info_of_an_unknown_id_is_a_key_error() {
    for id in ["cue", "red", "orange", "reddish", "Red_01"] {
        if id == "red" {
            continue;
        }
        let err = ball_info(id).unwrap_err();
        assert_eq!(err.python_name(), "KeyError", "{id}");
        assert_eq!(err.message(), format!("'{id}'"));
    }
}

#[test]
fn ball_infos_with_and_without_ids() {
    let all = ball_infos::<&str>(None).unwrap();
    assert_eq!(all.len(), 8);
    assert_eq!(all["pink"], *ball_info("pink").unwrap());

    let some = ball_infos(Some(&["red_04", "black", "red_09"])).unwrap();
    let keys: Vec<&str> = some.keys().map(String::as_str).collect();
    assert_eq!(keys, ["red_04", "black", "red_09"]);
    assert_eq!(some["red_04"].id, "red");
    assert_eq!(some["black"].points, 7);

    assert!(ball_infos(Some(&["black", "cue"])).is_err());
    let empty: [&str; 0] = [];
    assert!(ball_infos(Some(&empty)).unwrap().is_empty());
}

#[test]
fn ball_info_new_computes_the_spot_for_every_kind_but_red() {
    let info = BallInfo::new("red", false, -1, 1);
    assert_eq!(info.respot, None);
    let info = BallInfo::new("blue", true, 3, 5);
    assert_eq!(info.respot, Some((0.5, 0.5)));
}

// ---------------------------------------------------------------------------
// Unit tests: utils.py
// ---------------------------------------------------------------------------

#[test]
fn reason_values() {
    let values: Vec<&str> = Reason::ALL.iter().map(|r| r.value()).collect();
    assert_eq!(
        values,
        [
            "",
            "Cue ball in pocket!",
            "Cue ball forced off the table!",
            "No ball contacted!",
            "First contact made with a ball that's not on!",
            "Pocketed a ball that's not on!",
            "Forced a ball off the table!",
        ]
    );
}

#[test]
fn game_phase_values() {
    assert_eq!(GamePhase::SEQUENTIAL.value(), "sequential");
    assert_eq!(GamePhase::ALTERNATING.value(), "alternating");
}

#[test]
fn spot_of_scales_the_relative_spot_with_the_table() {
    let shot = frame(&[], &[]);
    let (w, l) = wl();
    assert_eq!(spot_of(&shot, "blue").unwrap(), (0.5 * w, 0.5 * l));
    assert_eq!(spot_of(&shot, "black").unwrap(), (0.5 * w, 10.0 / 11.0 * l));
    assert_eq!(
        spot_of(&shot, "white").unwrap(),
        (7.0 / 12.0 * w, 0.2045 * l)
    );
}

#[test]
fn spot_of_a_red_is_an_assertion_error() {
    let shot = frame(&[], &[]);
    let err = spot_of(&shot, "red_01").unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
    assert_eq!(err.message(), "'red_01' has no spot");
    assert_eq!(spot_of(&shot, "cue").unwrap_err().python_name(), "KeyError");
}

#[test]
fn spot_colour_uses_its_own_spot_when_free() {
    let mut shot = frame(&[], &[("black", (0.1, 0.1))]);
    spot_colour(&mut shot, "black").unwrap();
    assert!(approx_xy(position(&shot, "black"), spot("black")));
    assert_eq!(shot.balls["black"].state.s, STATIONARY);
}

#[test]
fn spot_colour_of_a_red_fails() {
    let mut shot = frame(&[], &[]);
    assert!(spot_colour(&mut shot, "red_01").is_err());
}

#[test]
fn spot_colours_sorts_by_value_and_is_stable() {
    // Every colour sits on the pink's spot but the pink itself is free: with
    // the black first (highest value), it takes its own spot, then the pink.
    let mut shot = frame(&[], &[("black", spot("pink")), ("pink", (0.1, 0.1))]);
    spot_colours(&mut shot, &["pink", "black"]).unwrap();
    assert!(approx_xy(position(&shot, "black"), spot("black")));
    assert!(approx_xy(position(&shot, "pink"), spot("pink")));

    // An empty list does nothing; an unknown id is a KeyError.
    let none: [&str; 0] = [];
    spot_colours(&mut shot, &none).unwrap();
    assert!(spot_colours(&mut shot, &["cue"]).is_err());
}

#[test]
fn spot_cue_ball_goes_to_its_spot_or_toward_the_head_rail() {
    let mut shot = frame(&[], &[("white", (0.1, 0.1))]);
    spot_cue_ball(&mut shot).unwrap();
    assert!(approx_xy(position(&shot, "white"), spot("white")));

    let mut shot = frame(&[], &[("white", (0.1, 0.1)), ("red_01", spot("white"))]);
    spot_cue_ball(&mut shot).unwrap();
    let (x, y) = position(&shot, "white");
    let (wx, wy) = spot("white");
    assert!(approx(x, wx, 1e-12));
    assert!(y < wy);
}

#[test]
fn next_ball_group_follows_the_reds_on_the_table() {
    let shot = frame(&[], &[]);
    assert_eq!(get_next_player_ball_group(&shot).unwrap(), BallGroup::REDS);

    let shot = frame(reds(), &[]);
    assert_eq!(
        get_next_player_ball_group(&shot).unwrap(),
        BallGroup::COLORS
    );

    // One red left on the table.
    let mut down = reds().to_vec();
    down.pop();
    let shot = frame(&down, &[]);
    assert!(!are_reds_done(&shot).unwrap());
    assert_eq!(get_next_player_ball_group(&shot).unwrap(), BallGroup::REDS);
}

#[test]
fn are_reds_done_reads_the_end_of_the_shot() {
    // Reds that are down at the start but the history's last state decides.
    let mut shot = frame(&[], &[]);
    for red in reds() {
        let ball = shot.balls.get_mut(*red).unwrap();
        let mut end = ball.state.clone();
        end.s = POCKETED;
        ball.history.add(&end).unwrap();
    }
    assert!(are_reds_done(&shot).unwrap());
}

#[test]
fn continued_ball_group_alternates_between_reds_and_colours() {
    let shot = frame(&[], &[]);
    let on_red = on_reds().base().shot_constraints.clone();
    assert_eq!(
        get_continued_player_ball_group(&shot, &on_red).unwrap(),
        BallGroup::COLORS
    );

    let on_black = on_colour("black").base().shot_constraints.clone();
    assert_eq!(
        get_continued_player_ball_group(&shot, &on_black).unwrap(),
        BallGroup::REDS
    );

    // Without reds it is the colours whatever the constraints say (and the
    // constraints are not even read: an unknown group does not fail).
    let shot = frame(reds(), &[]);
    let mut odd = on_red.clone();
    odd.hittable = strs(&["white"]);
    assert_eq!(
        get_continued_player_ball_group(&shot, &odd).unwrap(),
        BallGroup::COLORS
    );
    let shot = frame(&[], &[]);
    assert!(get_continued_player_ball_group(&shot, &odd).is_err());
}

#[test]
fn game_phase_and_the_transition_shot() {
    // Reds on the table: alternating.
    let shot = frame(&[], &[]);
    assert_eq!(game_phase(&shot, true).unwrap(), GamePhase::ALTERNATING);

    // All reds down and a red pocketed in this shot: the transitional shot.
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    for red in reds() {
        shot.balls.get_mut(*red).unwrap().state.s = POCKETED;
    }
    pocket(&mut shot, "red_01", 0.5);
    for ball in shot.balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    assert!(is_transition_to_sequential_mode(&shot, true).unwrap());
    assert!(!is_transition_to_sequential_mode(&shot, false).unwrap());
    assert_eq!(game_phase(&shot, true).unwrap(), GamePhase::ALTERNATING);
    assert_eq!(game_phase(&shot, false).unwrap(), GamePhase::SEQUENTIAL);

    // No red pocketed during the shot: sequential.
    let mut shot = frame(reds(), &[]);
    hit(&mut shot, "white", "blue", 0.1);
    for ball in shot.balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }
    assert!(!is_transition_to_sequential_mode(&shot, true).unwrap());
    assert_eq!(game_phase(&shot, true).unwrap(), GamePhase::SEQUENTIAL);
}

#[test]
fn on_final_black_needs_exactly_the_cue_ball_and_the_black() {
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown", "blue", "pink"]);
    assert!(on_final_black(&frame(&down, &[])).unwrap());

    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown", "blue"]);
    assert!(!on_final_black(&frame(&down, &[])).unwrap());

    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown", "blue", "pink", "white"]);
    assert!(!on_final_black(&frame(&down, &[])).unwrap());

    assert!(!on_final_black(&frame(&[], &[])).unwrap());
}

#[test]
fn get_on_balls_in_each_mode() {
    // On the reds: every red is on.
    let c = on_reds().base().shot_constraints.clone();
    assert_eq!(get_on_balls(&c).unwrap(), strs(reds()));

    // Sequential: the single hittable colour.
    let c = on_colour("blue").base().shot_constraints.clone();
    assert_eq!(get_on_balls(&c).unwrap(), strs(&["blue"]));

    // Alternating on colours: the called ball.
    let mut c = ShotConstraints::new(
        BallInHandOptions::NONE,
        None,
        None,
        BallGroup::COLORS.balls_vec(),
        true,
    );
    c.ball_call = Some("pink".to_string());
    assert_eq!(get_on_balls(&c).unwrap(), strs(&["pink"]));
}

#[test]
fn get_on_balls_asserts_a_call_when_on_colours() {
    let mut c = ShotConstraints::new(
        BallInHandOptions::NONE,
        None,
        None,
        BallGroup::COLORS.balls_vec(),
        false,
    );
    assert_eq!(
        get_on_balls(&c),
        Err(Error::Assertion(
            "Call shot must be true in this instance".to_string()
        ))
    );
    c.call_shot = true;
    assert_eq!(
        get_on_balls(&c),
        Err(Error::Assertion(
            "Ball must be called by this point".to_string()
        ))
    );
    c.hittable = strs(&["white"]);
    assert_eq!(get_on_balls(&c).unwrap_err().python_name(), "ValueError");
}

#[test]
fn off_ball_pocketed_and_hit_first() {
    // On reds: a colour pocketed is an off ball, the cue ball is excepted.
    let c = on_reds().base().shot_constraints.clone();
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "white", 0.4);
    assert!(!is_off_ball_pocketed(&shot, &c).unwrap());
    assert!(!is_off_ball_hit_first(&shot, &c).unwrap());
    pocket(&mut shot, "red_04", 0.5);
    assert!(!is_off_ball_pocketed(&shot, &c).unwrap());
    pocket(&mut shot, "pink", 0.6);
    assert!(is_off_ball_pocketed(&shot, &c).unwrap());

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "pink", 0.1);
    assert!(is_off_ball_hit_first(&shot, &c).unwrap());

    // No ball hit at all: the first hit is not an on ball.
    let shot = frame(&[], &[]);
    assert!(is_off_ball_hit_first(&shot, &c).unwrap());
}

#[test]
fn cue_ball_out_of_play_covers_pocketed_and_off_the_table() {
    let mut shot = frame(&[], &[]);
    assert!(!is_cue_ball_out_of_play(&shot).unwrap());
    pocket(&mut shot, "white", 0.1);
    assert!(is_cue_ball_out_of_play(&shot).unwrap());
    let mut shot = frame(&[], &[]);
    off_table(&mut shot, "white", 0.1);
    assert!(is_cue_ball_out_of_play(&shot).unwrap());
}

#[test]
fn lowest_pottable_is_the_lowest_colour_in_play() {
    let shot = frame(&[], &[]);
    assert_eq!(get_lowest_pottable(&shot).unwrap(), "yellow");

    let shot = frame(&["yellow", "green"], &[]);
    assert_eq!(get_lowest_pottable(&shot).unwrap(), "brown");

    let mut shot = frame(&[], &[]);
    off_table(&mut shot, "yellow", 0.1);
    pocket(&mut shot, "green", 0.2);
    assert_eq!(get_lowest_pottable(&shot).unwrap(), "brown");

    let shot = frame(colours(), &[]);
    let err = get_lowest_pottable(&shot).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(err.message(), "min() iterable argument is empty");
}

#[test]
fn lowest_pottable_fails_on_an_unknown_ball() {
    let mut shot = frame(&[], &[]);
    shot.balls
        .insert("extra".to_string(), ball_at("extra", (0.2, 0.2)));
    assert_eq!(
        get_lowest_pottable(&shot).unwrap_err().python_name(),
        "KeyError"
    );
}

#[test]
fn colour_balls_to_be_potted_from_the_lowest_up() {
    let shot = frame(&["yellow", "green"], &[]);
    assert_eq!(
        get_color_balls_to_be_potted(&shot, true, "brown").unwrap(),
        strs(&["brown", "blue", "pink", "black"])
    );
    // A legal shot never re-adds the call.
    assert_eq!(
        get_color_balls_to_be_potted(&shot, true, "brown")
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn colour_balls_to_be_potted_readds_an_illegally_potted_call() {
    // The pocketed call is out of play, so the lowest pottable colour is the
    // next one up; the call is then appended.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "yellow", 0.1);
    let balls = get_color_balls_to_be_potted(&shot, false, "yellow").unwrap();
    assert_eq!(
        balls,
        strs(&["green", "brown", "blue", "pink", "black", "yellow"])
    );

    let mut shot = frame(&[], &[]);
    off_table(&mut shot, "yellow", 0.1);
    assert_eq!(
        get_color_balls_to_be_potted(&shot, false, "yellow")
            .unwrap()
            .len(),
        6
    );

    // Not pocketed or not a foul: no extra entry.
    let shot = frame(&[], &[]);
    assert_eq!(
        get_color_balls_to_be_potted(&shot, false, "yellow")
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn quirk_q_sn2_a_call_above_the_lowest_colour_is_listed_twice() {
    // The blue is pocketed in a foul while the yellow is still in play: the
    // blue is already in the list (its value is above the lowest's) and is
    // appended again.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "blue", 0.1);
    let balls = get_color_balls_to_be_potted(&shot, false, "blue").unwrap();
    assert_eq!(
        balls,
        strs(&["yellow", "green", "brown", "blue", "pink", "black", "blue"])
    );
    // Spotting it twice does no harm.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "blue", 0.1);
    spot_colours(&mut shot, &balls).unwrap();
    assert!(approx_xy(position(&shot, "blue"), spot("blue")));
}

#[test]
fn a_legal_pot_of_the_ball_on_stays_down_and_a_foul_pot_is_respotted() {
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown"]);

    // Legal: the blue is potted in sequence and stays down.
    let mut shot = frame(&down, &[]);
    hit(&mut shot, "white", "blue", 0.1);
    pocket(&mut shot, "blue", 0.2);
    let mut game = on_colour("blue");
    play(&mut game, &mut shot);
    assert!(info(&game).legal);
    assert_eq!(game.base().score.get("A"), 5);
    assert_eq!(shot.balls["blue"].state.s, POCKETED);
    assert_eq!(game.base().shot_constraints.hittable, strs(&["pink"]));
    assert_eq!(
        game.base().shot_constraints.ball_call,
        Some("pink".to_string())
    );

    // Foul (pink touched first): the blue is spotted and still on.
    let mut shot = frame(&down, &[]);
    hit(&mut shot, "white", "pink", 0.1);
    pocket(&mut shot, "blue", 0.2);
    let mut game = on_colour("blue");
    play(&mut game, &mut shot);
    assert!(!info(&game).legal);
    assert_eq!(shot.balls["blue"].state.s, STATIONARY);
    assert!(approx_xy(position(&shot, "blue"), spot("blue")));
    assert_eq!(game.base().shot_constraints.hittable, strs(&["blue"]));
}

#[test]
fn foul_points_are_at_least_four() {
    assert_eq!(get_foul_points(&["white"]).unwrap(), 4);
    assert_eq!(get_foul_points(&["white", "red_01"]).unwrap(), 4);
    assert_eq!(get_foul_points(&["white", "yellow"]).unwrap(), 4);
    assert_eq!(get_foul_points(&["white", "blue"]).unwrap(), 5);
    assert_eq!(get_foul_points(&["white", "pink", "black"]).unwrap(), 7);
    assert_eq!(get_foul_points(&["red_03"]).unwrap(), 4);
}

#[test]
fn foul_points_without_balls_or_with_an_unknown_ball_fail() {
    let none: [&str; 0] = [];
    let err = get_foul_points(&none).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(err.message(), "max() iterable argument is empty");
    assert_eq!(
        get_foul_points(&["cue"]).unwrap_err().python_name(),
        "KeyError"
    );
}

// ---------------------------------------------------------------------------
// Unit tests: core.py
// ---------------------------------------------------------------------------

#[test]
fn initial_constraints_put_the_cue_ball_in_the_d() {
    let game = on_reds();
    let c = &game.base().shot_constraints;
    assert_eq!(c.ball_in_hand, BallInHandOptions::SEMICIRCLE);
    assert_eq!(c.movable, Some(strs(&["white"])));
    assert_eq!(c.cueable, Some(strs(&["white"])));
    assert_eq!(c.hittable, strs(reds()));
    assert!(!c.call_shot);
    assert_eq!(c.ball_call, None);
    assert_eq!(c.pocket_call, None);
    assert_eq!(game.initial_shot_constraints(), *c);
    assert_eq!(game.phase, GamePhase::ALTERNATING);
    assert_eq!(game.active_group().unwrap(), BallGroup::REDS);
}

#[test]
fn copy_is_not_implemented() {
    let err = on_reds().copy().err().unwrap();
    assert_eq!(err.python_name(), "NotImplementedError");
    assert_eq!(err.message(), "Snooker copy needs to be implemented");
}

#[test]
fn is_legal_names_the_first_foul() {
    let c = on_reds().base().shot_constraints.clone();

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    assert_eq!(is_legal(&shot, &c).unwrap(), (true, Reason::NONE));

    // cue ball pocketed beats everything
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "pink", 0.1);
    pocket(&mut shot, "white", 0.2);
    off_table(&mut shot, "red_05", 0.3);
    assert_eq!(is_legal(&shot, &c).unwrap(), (false, Reason::CUE_POCKETED));

    let mut shot = frame(&[], &[]);
    off_table(&mut shot, "white", 0.2);
    assert_eq!(is_legal(&shot, &c).unwrap(), (false, Reason::CUE_OFF_TABLE));

    let shot = frame(&[], &[]);
    assert_eq!(is_legal(&shot, &c).unwrap(), (false, Reason::NO_BALL_HIT));

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "blue", 0.1);
    assert_eq!(
        is_legal(&shot, &c).unwrap(),
        (false, Reason::OFF_BALL_HIT_FIRST)
    );

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "green", 0.2);
    assert_eq!(
        is_legal(&shot, &c).unwrap(),
        (false, Reason::OFF_BALL_POCKETED)
    );

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    off_table(&mut shot, "red_02", 0.2);
    assert_eq!(
        is_legal(&shot, &c).unwrap(),
        (false, Reason::BALL_OFF_TABLE)
    );
}

#[test]
fn is_turn_over_for_each_outcome() {
    let c = on_reds().base().shot_constraints.clone();

    // illegal
    let shot = frame(&[], &[]);
    assert!(is_turn_over(&shot, &c, false).unwrap());

    // legal, nothing potted
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    assert!(is_turn_over(&shot, &c, true).unwrap());

    // legal red pot continues, also several reds
    pocket(&mut shot, "red_01", 0.2);
    assert!(!is_turn_over(&shot, &c, true).unwrap());
    pocket(&mut shot, "red_02", 0.3);
    assert!(!is_turn_over(&shot, &c, true).unwrap());
}

#[test]
fn is_turn_over_asserts_the_invariants_of_a_legal_shot() {
    let c = on_reds().base().shot_constraints.clone();

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "white", 0.2);
    assert_eq!(
        is_turn_over(&shot, &c, true),
        Err(Error::Assertion(
            "Legal shot has cue in pocket?".to_string()
        ))
    );

    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "pink", 0.2);
    assert_eq!(
        is_turn_over(&shot, &c, true),
        Err(Error::Assertion(
            "Legal shot w/ off-ball pocketed?".to_string()
        ))
    );

    // Two colours sunk on a colour.
    let c = on_colour("blue").base().shot_constraints.clone();
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "blue", 0.1);
    pocket(&mut shot, "blue", 0.2);
    pocket(&mut shot, "blue", 0.3);
    assert_eq!(
        is_turn_over(&shot, &c, true),
        Err(Error::Assertion(
            "Legal shot has multi colors sank?".to_string()
        ))
    );
}

#[test]
fn is_game_over_only_on_the_final_black() {
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown", "blue", "pink"]);

    // Not the final black: never over.
    let shot = frame(&[], &[]);
    assert!(!is_game_over(&shot, true).unwrap());
    assert!(!is_game_over(&shot, false).unwrap());

    // Final black: a foul ends the frame; so does potting the black.
    let mut shot = frame(&down, &[]);
    hit(&mut shot, "white", "black", 0.1);
    assert!(!is_game_over(&shot, true).unwrap());
    assert!(is_game_over(&shot, false).unwrap());
    pocket(&mut shot, "black", 0.2);
    assert!(is_game_over(&shot, true).unwrap());

    // The cue ball in the pocket alone does not end a legal shot.
    let mut shot = frame(&down, &[]);
    pocket(&mut shot, "white", 0.2);
    assert!(!is_game_over(&shot, true).unwrap());
}

#[test]
fn decide_winner_cases() {
    let ps = players();
    let score = Counter::from_pairs([("A", 10), ("B", 4)]);
    assert_eq!(decide_winner(&ps, &score, false).unwrap(), None);
    assert_eq!(
        decide_winner(&ps, &score, true).unwrap(),
        Some(Player::new("A"))
    );

    let tie = Counter::from_pairs([("A", 4), ("B", 4)]);
    assert_eq!(decide_winner(&ps, &tie, true).unwrap(), None);

    // The only key with the maximum wins, also a negative maximum and zero.
    let one = Counter::from_pairs([("B", 0)]);
    assert_eq!(
        decide_winner(&ps, &one, true).unwrap(),
        Some(Player::new("B"))
    );

    let unknown = Counter::from_pairs([("C", 3)]);
    let err = decide_winner(&ps, &unknown, true).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(
        err.message(),
        "points key 'C' doesn't match passed Player names"
    );

    let err = decide_winner(&ps, &Counter::new(), true).unwrap_err();
    assert_eq!(err.message(), "max() iterable argument is empty");
    assert_eq!(decide_winner(&ps, &Counter::new(), false).unwrap(), None);
}

#[test]
fn legal_red_pots_score_one_each_and_the_player_continues() {
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "red_01", 0.2);
    pocket(&mut shot, "red_02", 0.3);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert_eq!(info(&game).score.get("A"), 2);
    assert_eq!(game.base().score.get("A"), 2);
    // The same player is on a colour next, with the shot to be called.
    let c = &game.base().shot_constraints;
    assert_eq!(c.hittable, BallGroup::COLORS.balls_vec());
    assert!(c.call_shot);
    assert_eq!(c.ball_call, None);
    assert_eq!(c.pocket_call, Some("lb".to_string()));
    assert_eq!(c.ball_in_hand, BallInHandOptions::NONE);
    assert_eq!(c.movable, Some(vec![]));
    assert_eq!(game.base().active_idx, 0);
    assert_eq!(game.phase, GamePhase::ALTERNATING);
    assert_eq!(game.base().log.msgs.len(), 1);
    assert_eq!(
        game.base().log.msgs[0].msg,
        "Ball(s) potted: red_01, red_02"
    );
    assert_eq!(game.base().log.msgs[0].sentiment, "good");
}

#[test]
fn legal_colour_pot_scores_its_value_and_is_respotted() {
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "pink", 0.1);
    pocket(&mut shot, "pink", 0.2);

    let mut game = on_reds();
    // A is on colours, calling the pink.
    game.base_mut().shot_constraints = ShotConstraints {
        ball_in_hand: BallInHandOptions::NONE,
        movable: Some(vec![]),
        cueable: Some(strs(&["white"])),
        hittable: BallGroup::COLORS.balls_vec(),
        call_shot: true,
        ball_call: Some("pink".to_string()),
        pocket_call: Some("lb".to_string()),
    };
    play(&mut game, &mut shot);

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert_eq!(game.base().score.get("A"), 6);
    assert!(approx_xy(position(&shot, "pink"), spot("pink")));
    assert_eq!(shot.balls["pink"].state.s, STATIONARY);
    assert_eq!(
        game.base().shot_constraints.hittable,
        BallGroup::REDS.balls_vec()
    );
}

#[test]
fn a_miss_ends_the_turn_and_the_other_player_takes_over() {
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert!(info(&game).legal);
    assert!(info(&game).turn_over);
    assert_eq!(game.base().active_idx, 1);
    assert_eq!(game.base().turn_number, 1);
    assert_eq!(game.base().shot_number, 1);
    assert_eq!(game.base().score.len(), 0);
    let msgs: Vec<&str> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| m.msg.as_str())
        .collect();
    // `last_player` is read before `advance`: on the first turn it is the last
    // seat (the base-class quirk), so B "is up" although A just played.
    assert_eq!(msgs, ["B is up!"]);
}

#[test]
fn a_foul_scores_for_the_last_player_and_logs_the_reason() {
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    pocket(&mut shot, "black", 0.2);

    let mut game = on_reds();
    play(&mut game, &mut shot);

    assert_eq!(info(&game).reason, Reason::OFF_BALL_POCKETED.value());
    // `last_player` on the first turn is the last seat: B gets the 7.
    assert_eq!(info(&game).score.get("B"), 7);
    let msgs: Vec<(&str, &str)> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| (m.msg.as_str(), m.sentiment.as_str()))
        .collect();
    assert_eq!(
        msgs,
        [
            ("Ball(s) potted: black", "neutral"),
            ("Illegal shot! Pocketed a ball that's not on!", "bad"),
            ("B is up!", "good"),
        ]
    );
}

#[test]
fn quirk_q_d2_the_score_and_the_shot_info_share_their_counts() {
    // Python keeps one Counter in `Ruleset.score` and in `ShotInfo.score`, so a
    // later `get_score` changes both.
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "red_01", 0.1);
    let mut game = on_reds();
    play(&mut game, &mut shot);
    assert_eq!(info(&game).score.len(), 0);

    let foul = frame(&[], &[]);
    // After A's miss `active_idx` is still 0 (`advance` moved to 1 already:
    // `turn_number = 1`), so `last_player` is A.
    assert_eq!(game.base().active_idx, 1);
    let score = game.get_score(&foul, true, false).unwrap();
    assert_eq!(score.get("A"), 4);
    assert_eq!(game.base().score.get("A"), 4);
    assert_eq!(info(&game).score.get("A"), 4);
}

#[test]
fn get_score_asserts_a_legal_shot_without_the_cue_ball_and_non_reds() {
    // Legal, not turn over, with the white pocketed.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "white", 0.1);
    let mut game = on_reds();
    assert_eq!(
        game.get_score(&shot, false, true),
        Err(Error::Assertion(
            "Legal shot with white ball pocketed?".to_string()
        ))
    );

    // A colour pocketed while on reds.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "pink", 0.1);
    assert_eq!(
        game.get_score(&shot, false, true),
        Err(Error::Assertion("Legal shot with non-red?".to_string()))
    );

    // Two balls on colours.
    let mut game = on_colour("blue");
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "blue", 0.1);
    pocket(&mut shot, "pink", 0.2);
    assert_eq!(
        game.get_score(&shot, false, true),
        Err(Error::Assertion(
            "Only one ball can be potted on colors".to_string()
        ))
    );

    // A red on colours.
    let mut shot = frame(&[], &[]);
    pocket(&mut shot, "red_01", 0.1);
    assert!(game.get_score(&shot, false, true).is_err());
}

#[test]
fn get_score_foul_takes_the_called_ball_into_account() {
    let mut game = on_colour("black");
    let mut shot = frame(&[], &[]);
    hit(&mut shot, "white", "yellow", 0.1);
    let score = game.get_score(&shot, true, false).unwrap();
    // The ball on is the black (7) although only the yellow was touched; the
    // active player is the first seat, `last_player` the last.
    assert_eq!(score.get("B"), 7);
}

#[test]
fn quirk_q_sn3_shot_info_reads_before_the_first_shot_fail() {
    let game = on_reds();
    let err = game.base().shot_info().unwrap_err();
    assert_eq!(err.python_name(), "AttributeError");
    let mut game = on_reds();
    let shot = frame(&[], &[]);
    // `next_shot_constraints` reads `self.shot_info.legal`.
    assert_eq!(
        game.next_shot_constraints(&shot).unwrap_err().python_name(),
        "AttributeError"
    );
}

fn final_black_frame() -> System {
    let mut down: Vec<&str> = reds().to_vec();
    down.extend(["yellow", "green", "brown", "blue", "pink"]);
    frame(&down, &[])
}

#[test]
fn the_frame_ends_in_a_tie_on_equal_points() {
    // A foul on the final black ends the frame; B (the last seat) gets 7.
    let mut shot = final_black_frame();
    let mut game = on_colour("black");
    game.base_mut().score = Counter::from_pairs([("A", 7), ("B", 0)]);
    play(&mut game, &mut shot);

    let i = info(&game);
    assert!(!i.legal);
    assert_eq!(i.reason, Reason::NO_BALL_HIT.value());
    assert!(i.game_over);
    assert_eq!(i.winner, None);
    assert_eq!(i.score.get("A"), 7);
    assert_eq!(i.score.get("B"), 7);
    let last = game.base().log.msgs.last().unwrap();
    assert_eq!(last.msg, "Game over! Tie game!");
}

#[test]
fn the_frame_goes_to_the_higher_score() {
    let mut shot = final_black_frame();
    let mut game = on_colour("black");
    game.base_mut().score = Counter::from_pairs([("A", 20), ("B", 7)]);
    play(&mut game, &mut shot);

    assert!(info(&game).game_over);
    assert_eq!(info(&game).winner, Some(Player::new("A")));
    assert_eq!(info(&game).score.get("B"), 14);
    let last = game.base().log.msgs.last().unwrap();
    assert_eq!(last.msg, "Game over! A wins!");
    // A game-ending shot does not advance the counters.
    assert_eq!(game.base().shot_number, 0);
    assert_eq!(game.base().turn_number, 0);
}

#[test]
fn quirk_q_sn3_potting_the_final_black_fails_in_respot_balls() {
    // Upstream: `respot_balls` runs on the game-ending shot too, and with every
    // colour out of play `get_lowest_pottable` takes `min([])`.
    let mut shot = final_black_frame();
    hit(&mut shot, "white", "black", 0.1);
    pocket(&mut shot, "black", 0.2);
    for ball in shot.balls.values_mut() {
        let state = ball.state.clone();
        ball.history.add(&state).unwrap();
    }

    let mut game = on_colour("black");
    let err = game.process_and_advance(&mut shot).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(err.message(), "min() iterable argument is empty");
    // `process_shot` had already stored the shot info.
    assert!(info(&game).game_over);
    assert_eq!(info(&game).score.get("A"), 7);
}

#[test]
fn potting_the_last_red_gives_the_pick_of_any_colour_and_then_the_sequence() {
    // The last red goes down legally: the same player continues on any colour
    // (alternating phase, call needed), the next stroke is sequential.
    let mut down: Vec<&str> = reds().to_vec();
    let last_red = down.pop().unwrap();
    let mut shot = frame(&down, &[]);
    hit(&mut shot, "white", last_red, 0.1);
    pocket(&mut shot, last_red, 0.2);

    let mut game = on_reds();
    play(&mut game, &mut shot);
    assert_eq!(game.phase, GamePhase::ALTERNATING);
    assert_eq!(
        game.base().shot_constraints.hittable,
        BallGroup::COLORS.balls_vec()
    );
    assert!(game.base().shot_constraints.call_shot);
    assert_eq!(game.base().shot_constraints.ball_call, None);

    // A pots the blue: now sequential, the yellow is on, no call needed to be
    // chosen.
    game.base_mut().shot_constraints.ball_call = Some("blue".to_string());
    let mut shot = frame(reds(), &[]);
    hit(&mut shot, "white", "blue", 0.1);
    pocket(&mut shot, "blue", 0.2);
    play(&mut game, &mut shot);
    assert_eq!(game.phase, GamePhase::SEQUENTIAL);
    assert_eq!(game.base().shot_constraints.hittable, strs(&["yellow"]));
    assert_eq!(
        game.base().shot_constraints.ball_call,
        Some("yellow".to_string())
    );
    assert!(game.base().shot_constraints.call_shot);
    assert_eq!(game.base().score.get("A"), 1 + 5);
}
