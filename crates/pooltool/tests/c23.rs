//! Tests of work package C23: ruleset base, utils and sandbox
//! (`ruleset/{datatypes, utils, sandbox}`).
//!
//! * Fixtures of the oracle: `rules/sandbox/syn_00.json` (twelve shots through
//!   `get_ruleset(game, enforce_rules=False)`, replayed against `RulelessMode`:
//!   `ShotInfo`, game attributes, cue ball id, ball states and log).
//! * `tests/ruleset/_helpers.py` (shared helpers, ported below as `make_shot`,
//!   `hit`, `rail`, `pocket`, `off_table`, `four_to_a_rail`) and
//!   `tests/ruleset/test_utils.py` of upstream, ported case by case (same names,
//!   snake_case).
//! * Unit tests for every function of `ruleset/utils.py`, the base-class
//!   behavior of `Ruleset` and every quirk of the package (Q-D2, Q-D3, Q-U1 to
//!   Q-U6, Q-S1).
//!
//! The numpy random stream is process-global; `Ball::create` draws from it, but
//! no test here depends on the drawn orientation.

#![allow(non_snake_case)]

use pooltool::compat::IndexMap;
use pooltool::compat::python::Counter;
use pooltool::constants::{OFF_TABLE, POCKETED, ROLLING, STATIONARY};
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
use pooltool::ruleset::datatypes::{
    BallInHandOptions, Log, Player, Ruleset, RulesetBase, ShotConstraints, ShotInfo,
};
use pooltool::ruleset::sandbox::RulelessMode;
use pooltool::ruleset::utils::{
    StateProbe, balls_that_hit_cushion, center_spot, foot_spot, get_ball_ids_on_table,
    get_highest_ball, get_id_of_first_ball_hit, get_lowest_ball,
    get_off_table_ball_ids_during_shot, get_out_of_play_ball_ids, get_pocketed_ball_ids,
    get_pocketed_ball_ids_during_shot, head_spot, head_string, is_ball_hit, is_ball_occupying,
    is_ball_off_table, is_ball_pocketed, is_ball_pocketed_in_pocket,
    is_beyond_head_string_at_start, is_lowest_hit_first, is_numbered_ball_pocketed,
    is_shot_called_if_required, is_target_group_hit_first, respot, spot_ball,
};
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{self, Value};
use pooltool::testkit::tol::{Tol, assert_f64};

// ---------------------------------------------------------------------------
// tests/ruleset/_helpers.py
// ---------------------------------------------------------------------------

fn table() -> Table {
    Table::default(TableType::POCKET).unwrap()
}

fn ball_at(id: &str, xy: (f64, f64)) -> Ball {
    Ball::create(id, Some([xy.0, xy.1]), None, BallParams::default())
}

fn wl() -> (f64, f64) {
    let t = table();
    (t.w().unwrap(), t.l().unwrap())
}

fn cue_for(cue_ball_id: &str) -> Cue {
    Cue {
        cue_ball_id: cue_ball_id.to_string(),
        ..Cue::default()
    }
}

/// A cue ball and the given object balls, the latter in a row clear of the
/// spots. Balls in `down` start the shot pocketed. `positions` override a
/// ball's position. The state at the start of the shot is recorded in each
/// ball's history.
fn make_shot(object_balls: &[&str], down: &[&str], positions: &[(&str, (f64, f64))]) -> System {
    let (w, l) = wl();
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
    System::new(cue_for("cue"), table(), balls).unwrap()
}

fn hit(shot: &mut System, ball_id: &str, other_id: &str, t: f64) {
    let event = ball_ball_collision(&shot.balls[ball_id], &shot.balls[other_id], t, false);
    shot.events.push(event);
}

fn rail(shot: &mut System, ball_id: &str, t: f64) {
    let tbl = table();
    let cushion = &tbl.cushion_segments.linear["3"];
    let event = ball_linear_cushion_collision(&shot.balls[ball_id], cushion, t, false);
    shot.events.push(event);
}

fn pocket(shot: &mut System, ball_id: &str, t: f64, pocket_id: &str) {
    let tbl = table();
    let event = ball_pocket_collision(&shot.balls[ball_id], &tbl.pockets[pocket_id], t, false);
    shot.events.push(event);
    shot.balls.get_mut(ball_id).unwrap().state.s = POCKETED;
}

fn off_table(shot: &mut System, ball_id: &str, t: f64) {
    let event = ball_off_table_collision(&shot.balls[ball_id], t, false);
    shot.events.push(event);
    shot.balls.get_mut(ball_id).unwrap().state.s = OFF_TABLE;
}

fn four_to_a_rail(shot: &mut System, ball_ids: &[&str]) {
    for (i, ball_id) in ball_ids.iter().enumerate() {
        rail(shot, ball_id, 0.5 + 0.1 * i as f64);
    }
}

fn xy(shot: &System, ball_id: &str) -> (f64, f64) {
    let rvw = &shot.balls[ball_id].state.rvw;
    (rvw[0][0], rvw[0][1])
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn set_ids(set: &pooltool::compat::IndexSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.iter().cloned().collect();
    v.sort();
    v
}

/// Append `history[-1]` equal to the current state at time `t` to every ball.
fn add_end_state(shot: &mut System, t: f64, pocketed: &[&str]) {
    for ball in shot.balls.values_mut() {
        let mut end = ball.state.clone();
        end.t = t;
        if pocketed.contains(&ball.id.as_str()) {
            end.s = POCKETED;
        }
        ball.history.add(&end).unwrap();
    }
}

// ---------------------------------------------------------------------------
// tests/ruleset/test_utils.py
// ---------------------------------------------------------------------------

const R: f64 = 0.028575;

/// `system_with(**positions)`: a cue ball off in a corner plus balls at the given
/// positions, and the ball "9" at (0.2, 0.1).
fn system_with(positions: &[(&str, (f64, f64))]) -> System {
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    balls.insert("cue".into(), ball_at("cue", (0.1, 0.1)));
    for (ball_id, p) in positions {
        balls.insert(ball_id.to_string(), ball_at(ball_id, *p));
    }
    balls.insert("9".into(), ball_at("9", (0.2, 0.1)));
    System::new(cue_for("cue"), table(), balls).unwrap()
}

/// `pytest.approx`-like: relative 1e-6 or the absolute tolerance.
fn approx(a: f64, b: f64, abs: f64) -> bool {
    (a - b).abs() <= abs.max(1e-6 * b.abs())
}

#[test]
fn test_free_spot_is_used_as_is() {
    let mut shot = system_with(&[]);
    let spot = foot_spot(&shot).unwrap();

    spot_ball(&mut shot, "9", spot, true).unwrap();

    let p = xy(&shot, "9");
    assert!(approx(p.0, spot.0, 1e-12) && approx(p.1, spot.1, 1e-12));
}

#[test]
fn test_blocked_spot_moves_down_the_long_string_first() {
    let (x, y) = foot_spot(&system_with(&[])).unwrap();
    let mut shot = system_with(&[("1", (x, y))]);

    let spot = foot_spot(&shot).unwrap();
    spot_ball(&mut shot, "9", spot, true).unwrap();

    let (sx, sy) = xy(&shot, "9");
    assert!(approx(sx, x, 1e-12));
    assert!(approx(sy, y + 2.0 * R, 1e-3), "sy = {sy}");
}

#[test]
fn test_fully_blocked_stretch_turns_around() {
    let (x, y) = foot_spot(&system_with(&[])).unwrap();
    let first = y + 0.01;
    let names: Vec<String> = (0..8).map(|i| (i + 1).to_string()).collect();
    let blockers: Vec<(&str, (f64, f64))> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), (x, first + 2.0 * R * i as f64)))
        .collect();
    let mut shot = system_with(&blockers);

    let spot = foot_spot(&shot).unwrap();
    spot_ball(&mut shot, "9", spot, true).unwrap();

    let (sx, sy) = xy(&shot, "9");
    assert!(approx(sx, x, 1e-12));
    assert!(approx(sy, first - 2.0 * R, 1e-3), "sy = {sy}");
}

#[test]
fn test_head_spot_search_runs_toward_the_head_rail() {
    let (x, y) = head_spot(&system_with(&[])).unwrap();
    let mut shot = system_with(&[("1", (x, y))]);

    let spot = head_spot(&shot).unwrap();
    spot_ball(&mut shot, "cue", spot, false).unwrap();

    let (sx, sy) = xy(&shot, "cue");
    assert!(approx(sx, x, 1e-12));
    assert!(approx(sy, y - 2.0 * R, 1e-3), "sy = {sy}");
}

// ---------------------------------------------------------------------------
// Fixture replay: rules/sandbox/syn_00.json
// ---------------------------------------------------------------------------

fn f(v: &Value) -> f64 {
    fixtures::f64_of(v)
}

fn agent_types(event_type: EventType) -> [AgentType; 2] {
    match event_type {
        EventType::BALL_BALL => [AgentType::BALL, AgentType::BALL],
        EventType::BALL_LINEAR_CUSHION => [AgentType::BALL, AgentType::LINEAR_CUSHION_SEGMENT],
        EventType::BALL_CIRCULAR_CUSHION => [AgentType::BALL, AgentType::CIRCULAR_CUSHION_SEGMENT],
        EventType::BALL_POCKET => [AgentType::BALL, AgentType::POCKET],
        other => panic!("event type {other:?} not in the sandbox fixture"),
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

    assert_eq!(shot["table"].as_str().unwrap(), "7 Ft Showood");
    let mut system = System::new(cue, table(), balls).unwrap();
    for e in shot["events"].as_array().unwrap() {
        let event_type = EventType::from_value(e["event_type"].as_str().unwrap()).unwrap();
        let types = agent_types(event_type);
        let agents: Vec<Agent> = e["ids"]
            .as_array()
            .unwrap()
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

#[test]
fn sandbox_fixture_replay() {
    let doc = fixtures::load_json("rules/sandbox/syn_00.json");
    let players: Vec<Player> = doc["meta"]["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Player::new(p.as_str().unwrap()))
        .collect();
    let mut game = RulelessMode::new(None);
    game.base_mut().players = players;

    let steps = doc["steps"].as_array().unwrap();
    assert_eq!(steps.len() as i64, doc["meta"]["n_shots"].as_i64().unwrap());
    let mut log_seen = 0;
    for (i, step) in steps.iter().enumerate() {
        let what = |s: &str| format!("step {i}: {s}");
        assert_eq!(
            game.base().shot_constraints,
            constraints_from(&step["constraints_before"]["constraints"]),
            "{}",
            what("constraints_before")
        );
        let mut shot = system_from_step(&step["shot"]);
        game.process_and_advance(&mut shot).unwrap();

        let want = &step["shot_info"];
        let info = game.base().shot_info().unwrap();
        assert_eq!(info.player.name, want["player"].as_str().unwrap());
        assert_eq!(info.legal, want["legal"].as_bool().unwrap());
        assert_eq!(info.reason, want["reason"].as_str().unwrap());
        assert_eq!(info.turn_over, want["turn_over"].as_bool().unwrap());
        assert_eq!(info.game_over, want["game_over"].as_bool().unwrap());
        assert_eq!(
            info.winner.as_ref().map(|w| w.name.as_str()),
            want["winner"].as_str()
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
            constraints_from(&after["shot_constraints"])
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
            assert_eq!(m.msg, w["msg"].as_str().unwrap());
            assert_eq!(m.sentiment, w["sentiment"].as_str().unwrap());
            assert_eq!(m.quiet, w["quiet"].as_bool().unwrap());
            assert!(!m.broadcast);
        }
        log_seen += msgs.len();
    }
    assert!(log_seen > 0);
}

// ---------------------------------------------------------------------------
// Unit tests: ruleset/datatypes
// ---------------------------------------------------------------------------

fn two_players() -> Vec<Player> {
    vec![Player::new("A"), Player::new("B")]
}

#[test]
fn player_is_ai_follows_the_ai_field() {
    use pooltool::ai::action::Action;
    use pooltool::ruleset::datatypes::AIPlayer;
    use std::sync::Arc;

    struct Dummy;
    impl AIPlayer for Dummy {
        fn decide(
            &self,
            _s: &System,
            _g: &dyn Ruleset,
            _cb: Option<&mut dyn FnMut(&Action)>,
        ) -> Action {
            Action::from_cue(&Cue::default())
        }
        fn apply(&self, _s: &mut System, _a: &Action) {}
    }
    assert!(!Player::new("x").is_ai());
    let ai: Arc<dyn AIPlayer> = Arc::new(Dummy);
    let p = Player::with_ai("y", ai.clone());
    assert!(p.is_ai());
    assert_eq!(p, Player::with_ai("y", ai));
    assert_ne!(p, Player::new("y"));
}

#[test]
fn log_add_msg_sets_update_only_for_loud_messages() {
    let mut log = Log::new();
    assert!(!log.update);
    log.add_msg("quiet one", "good", true);
    assert!(!log.update);
    log.add_msg("loud", "neutral", false);
    assert!(log.update);
    assert_eq!(log.msgs.len(), 2);
    assert_eq!(log.msgs[0].sentiment, "good");
    assert!(log.msgs[0].quiet);
    assert!(!log.msgs[1].broadcast);
    assert_eq!(log.msgs[1].elapsed.len(), 8);
}

#[test]
fn log_copy_is_independent_and_keeps_update() {
    let mut log = Log::new();
    log.add_msg("a", "neutral", false);
    let mut copy = log.copy();
    assert!(copy.update);
    copy.add_msg("b", "neutral", true);
    assert_eq!(log.msgs.len(), 1);
    assert_eq!(copy.msgs.len(), 2);
}

#[test]
fn ball_in_hand_options_values() {
    let values: Vec<&str> = BallInHandOptions::ALL.iter().map(|o| o.value()).collect();
    assert_eq!(values, ["none", "anywhere", "behind_line", "semicircle"]);
}

#[test]
fn shot_constraints_cueball_without_cueable() {
    let c = ShotConstraints::new(BallInHandOptions::NONE, None, None, vec![], false);
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    assert_eq!(c.cueball(&balls), Err(Error::Assertion(String::new())));

    balls.insert("3".into(), Ball::new("3"));
    balls.insert("yellow".into(), Ball::new("yellow"));
    assert_eq!(c.cueball(&balls).unwrap(), "yellow");
    balls.insert("white".into(), Ball::new("white"));
    assert_eq!(c.cueball(&balls).unwrap(), "white");
    balls.insert("cue".into(), Ball::new("cue"));
    assert_eq!(c.cueball(&balls).unwrap(), "cue");

    let mut only: IndexMap<String, Ball> = IndexMap::new();
    only.insert("7".into(), Ball::new("7"));
    only.insert("2".into(), Ball::new("2"));
    assert_eq!(c.cueball(&only).unwrap(), "7");
}

#[test]
fn shot_constraints_cueball_with_cueable_takes_the_first() {
    let c = ShotConstraints::new(
        BallInHandOptions::NONE,
        None,
        Some(ids(&["b", "a"])),
        vec![],
        false,
    );
    assert_eq!(c.cueball(&IndexMap::new()).unwrap(), "b");
    let empty = ShotConstraints::new(BallInHandOptions::NONE, None, Some(vec![]), vec![], false);
    assert!(matches!(
        empty.cueball(&IndexMap::new()),
        Err(Error::Index(_))
    ));
}

#[test]
fn shot_constraints_can_shoot() {
    let mut c = ShotConstraints::new(BallInHandOptions::NONE, None, None, vec![], false);
    assert!(c.can_shoot());
    c.call_shot = true;
    assert!(!c.can_shoot());
    c.ball_call = Some("8".into());
    assert!(!c.can_shoot());
    c.pocket_call = Some("lb".into());
    assert!(c.can_shoot());
    assert!(is_shot_called_if_required(&c));
    c.pocket_call = None;
    assert!(!is_shot_called_if_required(&c));
    c.call_shot = false;
    assert!(is_shot_called_if_required(&c));
}

#[test]
fn shot_info_is_unset_until_the_first_shot() {
    let game = RulelessMode::new(Some(two_players()));
    assert!(matches!(game.base().shot_info(), Err(Error::Attribute(_))));
}

fn names_of(players: Vec<&Player>) -> Vec<String> {
    players.iter().map(|p| p.name.clone()).collect()
}

#[test]
fn ruleset_initial_state_and_player_properties() {
    let game = RulelessMode::new(Some(two_players()));
    assert_eq!(game.base().active_idx, 0);
    assert_eq!(game.base().shot_number, 0);
    assert_eq!(game.base().turn_number, 0);
    assert_eq!(game.active_player().unwrap().name, "A");
    // Q-D3: before any turn the "last player" is the last in the order.
    assert_eq!(game.last_player().unwrap().name, "B");
    assert_eq!(names_of(game.player_order().unwrap()), ids(&["A", "B"]));
}

#[test]
fn ruleset_without_players_fails_like_python() {
    let mut game = RulelessMode::new(None);
    assert!(matches!(game.active_player(), Err(Error::Index(_))));
    assert!(matches!(game.last_player(), Err(Error::ZeroDivision(_))));
    assert!(matches!(
        game.set_next_player(),
        Err(Error::ZeroDivision(_))
    ));
    assert!(game.player_order().unwrap().is_empty());
}

#[test]
fn set_next_player_and_player_order_follow_the_turn_number() {
    let mut game = RulelessMode::new(Some(vec![
        Player::new("A"),
        Player::new("B"),
        Player::new("C"),
    ]));
    game.base_mut().turn_number = 4;
    game.set_next_player().unwrap();
    assert_eq!(game.base().active_idx, 1);
    // Q-D3: with more than two players it is the previous seat.
    assert_eq!(game.last_player().unwrap().name, "A");
    assert_eq!(
        names_of(game.player_order().unwrap()),
        ids(&["B", "C", "A"])
    );
}

#[test]
fn process_shot_replaces_the_score_and_advance_counts() {
    let mut game = RulelessMode::new(Some(two_players()));
    game.base_mut().score.set("A", 5);
    let mut shot = make_shot(&["1"], &[], &[]);
    game.process_shot(&mut shot).unwrap();
    // The sandbox ShotInfo carries an empty Counter, which replaces the score.
    assert!(game.base().score.is_empty());
    assert_eq!(game.base().shot_number, 0);
    game.advance(&mut shot).unwrap();
    assert_eq!(game.base().shot_number, 1);
    assert_eq!(game.base().turn_number, 0);
    assert_eq!(shot.cue.cue_ball_id, "cue");
}

#[test]
fn advance_before_process_shot_is_an_attribute_error() {
    let mut game = RulelessMode::new(Some(two_players()));
    let mut shot = make_shot(&["1"], &[], &[]);
    assert!(matches!(game.advance(&mut shot), Err(Error::Attribute(_))));
}

/// A ruleset whose shots end the game or the turn, to test the base `advance`.
struct Scripted {
    base: RulesetBase,
    info: ShotInfo,
}

impl Ruleset for Scripted {
    fn base(&self) -> &RulesetBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut RulesetBase {
        &mut self.base
    }
    fn build_shot_info(&mut self, _shot: &System) -> pooltool::error::Result<ShotInfo> {
        Ok(self.info.clone())
    }
    fn next_shot_constraints(
        &mut self,
        _shot: &System,
    ) -> pooltool::error::Result<ShotConstraints> {
        Ok(ShotConstraints::new(
            BallInHandOptions::SEMICIRCLE,
            None,
            Some(ids(&["white"])),
            vec![],
            false,
        ))
    }
    fn initial_shot_constraints(&self) -> ShotConstraints {
        ShotConstraints::new(BallInHandOptions::NONE, None, None, vec![], false)
    }
    fn respot_balls(&mut self, _shot: &mut System) -> pooltool::error::Result<()> {
        Ok(())
    }
    fn copy(&self) -> pooltool::error::Result<Box<dyn Ruleset>> {
        Err(Error::NotImplemented(String::new()))
    }
}

fn scripted(game_over: bool, turn_over: bool, winner: Option<Player>) -> Scripted {
    let players = two_players();
    let info = ShotInfo {
        player: players[0].clone(),
        legal: true,
        reason: String::new(),
        turn_over,
        game_over,
        winner,
        score: Counter::from_pairs([("A", 2)]),
        rerack: false,
    };
    let base = RulesetBase::new(
        Some(players),
        ShotConstraints::new(BallInHandOptions::NONE, None, None, vec![], false),
    );
    Scripted { base, info }
}

#[test]
fn advance_turn_over_moves_to_the_next_player_and_sets_the_cue_ball() {
    let mut game = scripted(false, true, None);
    let mut shot = make_shot(&["1"], &[], &[]);
    // The next cue ball must be among the balls for `System`, but `advance`
    // only writes the id.
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(game.base().turn_number, 1);
    assert_eq!(game.base().shot_number, 1);
    assert_eq!(game.base().active_idx, 1);
    assert_eq!(game.base().score.get("A"), 2);
    assert_eq!(
        game.base().shot_constraints.ball_in_hand,
        BallInHandOptions::SEMICIRCLE
    );
    assert_eq!(shot.cue.cue_ball_id, "white");
}

#[test]
fn advance_after_game_over_only_logs() {
    let winner = Player::new("A");
    let mut game = scripted(true, true, Some(winner));
    let mut shot = make_shot(&["1"], &[], &[]);
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(game.base().turn_number, 0);
    assert_eq!(game.base().shot_number, 0);
    assert_eq!(shot.cue.cue_ball_id, "cue");
    let log = &game.base().log;
    assert_eq!(log.msgs.len(), 1);
    assert_eq!(log.msgs[0].msg, "Game over! A wins!");
    assert_eq!(log.msgs[0].sentiment, "good");
    assert!(log.update);

    let mut tie = scripted(true, false, None);
    tie.process_and_advance(&mut shot).unwrap();
    assert_eq!(tie.base().log.msgs[0].msg, "Game over! Tie game!");
}

// ---------------------------------------------------------------------------
// Unit tests: ruleset/utils
// ---------------------------------------------------------------------------

#[test]
fn pocketed_and_off_table_lists_follow_the_events() {
    let mut shot = make_shot(&["1", "2", "3"], &[], &[]);
    pocket(&mut shot, "2", 0.3, "lb");
    pocket(&mut shot, "cue", 0.4, "rb");
    off_table(&mut shot, "3", 0.5);
    // A repeated event is kept (Q-U6).
    let tbl = table();
    let again = ball_pocket_collision(&shot.balls["2"], &tbl.pockets["lc"], 0.6, false);
    shot.events.push(again);

    assert_eq!(
        get_pocketed_ball_ids_during_shot(&shot, None).unwrap(),
        ids(&["2", "cue", "2"])
    );
    assert_eq!(
        get_pocketed_ball_ids_during_shot(&shot, Some(&["cue"])).unwrap(),
        ids(&["2", "2"])
    );
    assert_eq!(
        get_off_table_ball_ids_during_shot(&shot, None).unwrap(),
        ids(&["3"])
    );
    assert!(
        get_off_table_ball_ids_during_shot(&shot, Some(&["3"]))
            .unwrap()
            .is_empty()
    );
    // Ball order of `shot.balls`: 1, 2, 3, cue.
    assert_eq!(get_pocketed_ball_ids(&shot), ids(&["2", "cue"]));
    assert_eq!(get_out_of_play_ball_ids(&shot), ids(&["2", "3", "cue"]));
    assert!(is_ball_pocketed(&shot, "2").unwrap());
    assert!(!is_ball_pocketed(&shot, "1").unwrap());
    assert!(is_ball_off_table(&shot, "3").unwrap());
    assert!(!is_ball_off_table(&shot, "2").unwrap());
    assert!(is_ball_pocketed_in_pocket(&shot, "2", "lb").unwrap());
    assert!(is_ball_pocketed_in_pocket(&shot, "2", "lc").unwrap());
    assert!(!is_ball_pocketed_in_pocket(&shot, "2", "rb").unwrap());
    assert!(is_numbered_ball_pocketed(&shot).unwrap());
}

#[test]
fn numbered_ball_pocketed_ignores_the_cue_ball() {
    let mut shot = make_shot(&["1"], &[], &[]);
    pocket(&mut shot, "cue", 0.3, "lb");
    assert!(!is_numbered_ball_pocketed(&shot).unwrap());
}

#[test]
fn first_ball_hit_returns_the_other_ball() {
    let mut shot = make_shot(&["1", "2", "3"], &[], &[]);
    assert_eq!(get_id_of_first_ball_hit(&shot, "cue").unwrap(), None);
    assert!(!is_ball_hit(&shot));
    hit(&mut shot, "2", "3", 0.1);
    assert!(is_ball_hit(&shot));
    assert_eq!(get_id_of_first_ball_hit(&shot, "cue").unwrap(), None);
    // The cue ball is the second agent here.
    hit(&mut shot, "1", "cue", 0.2);
    hit(&mut shot, "cue", "3", 0.3);
    assert_eq!(
        get_id_of_first_ball_hit(&shot, "cue").unwrap(),
        Some("1".to_string())
    );
    assert!(is_target_group_hit_first(&shot, &ids(&["1", "2"]), "cue").unwrap());
    assert!(!is_target_group_hit_first(&shot, &ids(&["3"]), "cue").unwrap());
    // No hit at all: not in the group.
    let none = make_shot(&["1"], &[], &[]);
    assert!(!is_target_group_hit_first(&none, &ids(&["1"]), "cue").unwrap());
}

#[test]
fn respot_keeps_velocity_and_spin_and_sets_the_state_q_u1() {
    let mut shot = make_shot(&["1"], &[], &[]);
    {
        let ball = shot.balls.get_mut("1").unwrap();
        ball.state.rvw[1] = [1.0, 2.0, 3.0];
        ball.state.rvw[2] = [4.0, 5.0, 6.0];
        ball.state.s = ROLLING;
        ball.state.t = 7.5;
    }
    respot(&mut shot, "1", 0.3, 0.4, None).unwrap();
    let ball = &shot.balls["1"];
    assert_eq!(ball.state.rvw[0], [0.3, 0.4, ball.params.R]);
    assert_eq!(ball.state.rvw[1], [1.0, 2.0, 3.0]);
    assert_eq!(ball.state.rvw[2], [4.0, 5.0, 6.0]);
    assert_eq!(ball.state.s, STATIONARY);
    assert_eq!(ball.state.t, 7.5);
    assert_eq!(ball.history.len(), 1);
}

#[test]
fn respot_above_the_radius_is_not_implemented_and_unknown_ball_is_a_key_error() {
    let mut shot = make_shot(&["1"], &[], &[]);
    let r = shot.balls["1"].params.R;
    assert_eq!(
        respot(&mut shot, "1", 0.1, 0.1, Some(r + 1e-9)),
        Err(Error::NotImplemented("No airborne state exists".into()))
    );
    respot(&mut shot, "1", 0.1, 0.1, Some(r)).unwrap();
    respot(&mut shot, "1", 0.1, 0.1, Some(r - 0.001)).unwrap();
    assert_eq!(shot.balls["1"].state.rvw[0][2], r - 0.001);
    assert!(matches!(
        respot(&mut shot, "nope", 0.1, 0.1, None),
        Err(Error::Key(_))
    ));
}

#[test]
fn spots_and_head_string_use_the_table_dimensions() {
    let shot = make_shot(&["1"], &[], &[]);
    let (w, l) = wl();
    assert_eq!(head_string(&shot).unwrap(), l / 4.0);
    assert_eq!(foot_spot(&shot).unwrap(), (w / 2.0, l * 3.0 / 4.0));
    assert_eq!(head_spot(&shot).unwrap(), (w / 2.0, l / 4.0));
    assert_eq!(center_spot(&shot).unwrap(), (w / 2.0, l / 2.0));
}

#[test]
fn beyond_head_string_counts_a_ball_on_the_string() {
    let (w, l) = wl();
    let shot = make_shot(
        &["1", "2", "3"],
        &[],
        &[
            ("1", (w / 2.0, l / 4.0)),
            ("2", (w / 2.0, l / 4.0 - 1e-9)),
            ("3", (w / 2.0, 0.9 * l)),
        ],
    );
    assert!(is_beyond_head_string_at_start(&shot, "1").unwrap());
    assert!(!is_beyond_head_string_at_start(&shot, "2").unwrap());
    assert!(is_beyond_head_string_at_start(&shot, "3").unwrap());
}

#[test]
fn is_ball_occupying_uses_the_current_state_q_u4() {
    let (w, l) = wl();
    let mut shot = make_shot(
        &["1", "2"],
        &[],
        &[("1", (w / 2.0, l / 2.0)), ("2", (0.2, 0.2))],
    );
    assert_eq!(
        is_ball_occupying(&shot, "2", w / 2.0, l / 2.0).unwrap(),
        Some("1".to_string())
    );
    assert_eq!(
        is_ball_occupying(&shot, "2", w / 2.0 + 2.0 * R + 1e-6, l / 2.0).unwrap(),
        None
    );
    // Just inside two radii: still overlapping.
    assert_eq!(
        is_ball_occupying(&shot, "2", w / 2.0 + 2.0 * R - 1e-6, l / 2.0).unwrap(),
        Some("1".to_string())
    );
    // The ball itself and out-of-play balls do not count.
    assert_eq!(
        is_ball_occupying(&shot, "1", w / 2.0, l / 2.0).unwrap(),
        None
    );
    shot.balls.get_mut("1").unwrap().state.s = POCKETED;
    assert_eq!(
        is_ball_occupying(&shot, "2", w / 2.0, l / 2.0).unwrap(),
        None
    );
}

#[test]
fn spot_ball_quantizes_to_numpy_arange_values_q_u5() {
    // The ball blocks the spot; the first free y is an element of numpy's arange
    // grid (`y + i * delta` with `delta = (y + step) - y`).
    let (x, y) = foot_spot(&system_with(&[])).unwrap();
    let mut shot = system_with(&[("1", (x, y))]);
    spot_ball(&mut shot, "9", (x, y), true).unwrap();
    let got = xy(&shot, "9").1;
    let grid = pooltool::compat::numpy::arange(y, wl().1 - R, 1e-3).unwrap();
    assert!(grid.contains(&got), "{got} is not on the arange grid");
    assert!(got - y >= 2.0 * R - 1e-9 && got - y < 2.0 * R + 1e-3);
}

#[test]
fn spot_ball_without_room_is_a_value_error() {
    let (w, l) = wl();
    // A wall of balls across the whole long string.
    let mut positions: Vec<(String, (f64, f64))> = Vec::new();
    let mut y = R;
    let mut i = 1;
    while y < l {
        positions.push((format!("{}", i + 100), (w / 2.0, y)));
        y += 0.5 * R;
        i += 1;
    }
    let refs: Vec<(&str, (f64, f64))> = positions.iter().map(|(n, p)| (n.as_str(), *p)).collect();
    let mut shot = system_with(&refs);
    let err = spot_ball(&mut shot, "9", (w / 2.0, l / 2.0), true).unwrap_err();
    assert_eq!(
        err,
        Error::Value("No room on the long string to spot ball '9'".into())
    );
}

#[test]
fn spot_ball_ignores_out_of_play_balls() {
    let (x, y) = foot_spot(&system_with(&[])).unwrap();
    let mut shot = system_with(&[("1", (x, y))]);
    shot.balls.get_mut("1").unwrap().state.s = OFF_TABLE;
    spot_ball(&mut shot, "9", (x, y), true).unwrap();
    assert_eq!(xy(&shot, "9"), (x, y));
}

#[test]
fn ball_ids_on_table_read_the_history_ends() {
    let mut shot = make_shot(&["1", "2", "3"], &["3"], &[]);
    add_end_state(&mut shot, 1.0, &["2"]);

    assert_eq!(
        set_ids(&get_ball_ids_on_table(&shot, true, None).unwrap()),
        ids(&["1", "2", "cue"])
    );
    assert_eq!(
        set_ids(&get_ball_ids_on_table(&shot, false, None).unwrap()),
        ids(&["1", "cue"])
    );
    assert_eq!(
        set_ids(&get_ball_ids_on_table(&shot, true, Some(&["cue"])).unwrap()),
        ids(&["1", "2"])
    );
}

#[test]
fn lowest_ball_follows_the_probe_and_ignores_the_cue_ball() {
    let mut shot = make_shot(&["10", "2", "5"], &["2"], &[]);
    // Unsimulated: every probe reads the current state (Q-U2).
    assert_eq!(get_lowest_ball(&shot, StateProbe::START).unwrap().id, "5");
    assert_eq!(get_lowest_ball(&shot, StateProbe::CURRENT).unwrap().id, "5");

    // Simulated: START reads history[0] ("2" pocketed there), END history[-1].
    hit(&mut shot, "cue", "5", 0.1);
    add_end_state(&mut shot, 1.0, &["5"]);
    assert_eq!(get_lowest_ball(&shot, StateProbe::START).unwrap().id, "5");
    assert_eq!(get_lowest_ball(&shot, StateProbe::END).unwrap().id, "10");
    assert_eq!(get_lowest_ball(&shot, StateProbe::CURRENT).unwrap().id, "5");
    assert!(is_lowest_hit_first(&shot).unwrap());
}

#[test]
fn lowest_ball_probe_start_differs_from_current_when_simulated() {
    // "2" is on the table at the start but pocketed now.
    let mut shot = make_shot(&["2", "5"], &[], &[]);
    hit(&mut shot, "cue", "2", 0.1);
    pocket(&mut shot, "2", 0.2, "lb");
    add_end_state(&mut shot, 1.0, &[]);
    assert_eq!(get_lowest_ball(&shot, StateProbe::START).unwrap().id, "2");
    assert_eq!(get_lowest_ball(&shot, StateProbe::CURRENT).unwrap().id, "5");
    assert!(is_lowest_hit_first(&shot).unwrap());
}

#[test]
fn lowest_hit_first_is_false_without_a_hit() {
    let shot = make_shot(&["1"], &[], &[]);
    assert!(!is_lowest_hit_first(&shot).unwrap());
}

#[test]
fn lowest_ball_errors() {
    let shot = make_shot(&["1"], &["1"], &[]);
    assert_eq!(
        get_lowest_ball(&shot, StateProbe::START).unwrap_err(),
        Error::Assertion("No numbered balls on table".into())
    );
    // Q-U3: ids from 10000 are never selected.
    let big = make_shot(&["10000", "20000"], &[], &[]);
    assert!(matches!(
        get_lowest_ball(&big, StateProbe::START),
        Err(Error::Assertion(_))
    ));
    // A non-numeric id raises ValueError from int().
    let named = make_shot(&["x"], &[], &[]);
    assert!(matches!(
        get_lowest_ball(&named, StateProbe::START),
        Err(Error::Value(_))
    ));
    // int() accepts a sign, spaces and underscores.
    let odd = make_shot(&[" +1_0 "], &[], &[]);
    assert_eq!(
        get_lowest_ball(&odd, StateProbe::START).unwrap().id,
        " +1_0 "
    );
}

#[test]
fn highest_ball_reads_the_history_ends() {
    let mut shot = make_shot(&["3", "12", "7"], &[], &[]);
    assert_eq!(get_highest_ball(&shot, true).unwrap().id, "12");
    add_end_state(&mut shot, 1.0, &["12"]);
    assert_eq!(get_highest_ball(&shot, true).unwrap().id, "12");
    assert_eq!(get_highest_ball(&shot, false).unwrap().id, "7");
    let none = make_shot(&["0"], &[], &[]);
    assert_eq!(
        get_highest_ball(&none, true).unwrap_err(),
        Error::Assertion("No numbered balls on table".into())
    );
}

#[test]
fn balls_that_hit_cushion_collects_ball_ids_in_event_order() {
    let mut shot = make_shot(&["1", "2", "3"], &[], &[]);
    rail(&mut shot, "3", 0.1);
    rail(&mut shot, "cue", 0.2);
    rail(&mut shot, "3", 0.3);
    hit(&mut shot, "1", "2", 0.4);
    let all = balls_that_hit_cushion(&shot, None).unwrap();
    assert_eq!(all.iter().cloned().collect::<Vec<_>>(), ids(&["3", "cue"]));
    let no_cue = balls_that_hit_cushion(&shot, Some(&["cue"])).unwrap();
    assert_eq!(no_cue.iter().cloned().collect::<Vec<_>>(), ids(&["3"]));
}

#[test]
fn four_to_a_rail_helper_gives_four_cushion_balls() {
    let mut shot = make_shot(&["2", "3", "4", "5"], &[], &[]);
    four_to_a_rail(&mut shot, &["2", "3", "4", "5"]);
    assert_eq!(
        balls_that_hit_cushion(&shot, Some(&["cue"])).unwrap().len(),
        4
    );
}

// ---------------------------------------------------------------------------
// Unit tests: ruleset/sandbox
// ---------------------------------------------------------------------------

#[test]
fn sandbox_initial_constraints_and_copy() {
    let game = RulelessMode::new(Some(two_players()));
    let c = &game.base().shot_constraints;
    assert_eq!(c.ball_in_hand, BallInHandOptions::ANYWHERE);
    assert_eq!(c.movable, None);
    assert_eq!(c.cueable, None);
    assert!(c.hittable.is_empty());
    assert!(!c.call_shot);
    match game.copy() {
        Err(Error::NotImplemented(m)) => {
            assert_eq!(m, "RulelessMode copy needs to be implemented")
        }
        _ => panic!("copy must be NotImplementedError"),
    }
}

#[test]
fn sandbox_respots_only_the_cue_ball_q_s1() {
    let (w, l) = wl();
    let mut game = RulelessMode::new(Some(two_players()));
    let mut shot = make_shot(&["1", "2"], &[], &[]);
    pocket(&mut shot, "cue", 0.2, "lb");
    off_table(&mut shot, "2", 0.3);
    game.process_and_advance(&mut shot).unwrap();

    let cue = &shot.balls["cue"];
    assert_eq!(cue.state.s, STATIONARY);
    assert_eq!(cue.state.rvw[0], [w / 2.0, l * 1.0 / 4.0, cue.params.R]);
    assert_eq!(shot.balls["2"].state.s, OFF_TABLE);

    let msgs: Vec<&str> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| m.msg.as_str())
        .collect();
    assert_eq!(msgs, ["Ball(s) potted: cue"]);
    let info = game.base().shot_info().unwrap();
    assert!(info.legal && !info.turn_over && !info.game_over && info.winner.is_none());
    assert_eq!(info.player.name, "A");
}

#[test]
fn sandbox_process_shot_without_pockets_logs_nothing() {
    let mut game = RulelessMode::new(Some(two_players()));
    let mut shot = make_shot(&["1"], &[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    game.process_and_advance(&mut shot).unwrap();
    assert!(game.base().log.msgs.is_empty());
    assert!(!game.base().log.update);
}
