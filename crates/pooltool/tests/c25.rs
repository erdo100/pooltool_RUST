//! Tests of work package C25: eight-ball (`ruleset/eight_ball`).
//!
//! * Fixtures of the oracle: `rules/eightball/{sim_00..02, syn_00..03}.json`
//!   (seven games, 53 shots: `ShotInfo`, every attribute of the ruleset after
//!   `process_and_advance`, cue ball id, ball states and the log). The oracle's
//!   re-racks draw from the unseeded global generators (quirk Q-E1), so the
//!   balls after a re-rack are checked on invariants (CONTRACT 5.5): every ball
//!   stationary, the same ids, the 8-ball and the cue ball and the multiset of
//!   all positions within the jitter of the oracle's rack.
//! * `tests/ruleset/test_eight_ball.py` of upstream, ported case by case (same
//!   names, snake_case; the parametrized test becomes one test per case).
//!   `tests/ruleset/_helpers.py` is copied in the form C23 ported it.
//! * Unit tests for every function of the module and for the quirks Q-E1 to
//!   Q-E11.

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
use pooltool::ruleset::datatypes::{BallInHandOptions, Player, Ruleset, ShotConstraints, ShotInfo};
use pooltool::ruleset::eight_ball::{
    _EightBall, BallGroup, EightBall, Reason, decide_winner, get_next_hittable_balls,
    is_break_requirement_met, is_game_over, is_legal, is_turn_over, rerack,
};
use pooltool::ruleset::utils::{get_out_of_play_ball_ids, head_string, is_ball_pocketed};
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

/// `make_shot(object_balls, down, **positions)` of `_helpers.py`.
fn make_shot_of(
    object_balls: &[String],
    down: &[&str],
    positions: &[(&str, (f64, f64))],
) -> System {
    let (w, l) = wl();
    let mut balls: IndexMap<String, Ball> = IndexMap::new();
    for (i, ball_id) in object_balls.iter().enumerate() {
        let xy = (0.1 + 0.05 * i as f64, 0.6 * l);
        balls.insert(ball_id.clone(), ball_at(ball_id, xy));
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

fn object_balls() -> Vec<String> {
    (1..=15).map(|i| i.to_string()).collect()
}

/// The test file's own `make_shot(down, **positions)`.
fn make_shot(down: &[&str], positions: &[(&str, (f64, f64))]) -> System {
    make_shot_of(&object_balls(), down, positions)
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

fn four_to_a_rail(shot: &mut System) {
    for (i, ball_id) in ["2", "3", "4", "5"].iter().enumerate() {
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

// ---------------------------------------------------------------------------
// tests/ruleset/test_eight_ball.py
// ---------------------------------------------------------------------------

fn players() -> Vec<Player> {
    vec![Player::new("A"), Player::new("B")]
}

const PARAMS_R: f64 = 0.028575;

fn breaking_game() -> EightBall {
    _EightBall::new(Some(players()), true)
}

/// A game past the break, with player A at the table.
fn game_on(
    hittable: BallGroup,
    ball_call: Option<&str>,
    pocket_call: Option<&str>,
    ball_in_hand: BallInHandOptions,
    three_foul_rule: bool,
) -> EightBall {
    let mut game = EightBall::new(Some(players()), three_foul_rule);
    game.breaking = false;
    game.base_mut().shot_constraints = ShotConstraints {
        ball_in_hand,
        movable: Some(vec![]),
        cueable: Some(ids(&["cue"])),
        hittable: hittable.balls(),
        call_shot: true,
        ball_call: ball_call.map(str::to_string),
        pocket_call: pocket_call.map(str::to_string),
    };
    game
}

fn game_on_simple(hittable: BallGroup, ball_call: &str) -> EightBall {
    game_on(
        hittable,
        Some(ball_call),
        Some("lb"),
        BallInHandOptions::NONE,
        true,
    )
}

fn info(game: &EightBall) -> &ShotInfo {
    game.base().shot_info().unwrap()
}

fn active_name(game: &EightBall) -> String {
    game.active_player().unwrap().name.clone()
}

fn winner_name(game: &EightBall) -> Option<String> {
    info(game).winner.as_ref().map(|w| w.name.clone())
}

fn constraints(game: &EightBall) -> &ShotConstraints {
    &game.base().shot_constraints
}

#[test]
fn test_legal_break_with_a_pocketed_ball_keeps_the_table() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert!(!info(&game).rerack);
    assert_eq!(active_name(&game), "A");
    assert!(!game.breaking);
    assert_eq!(constraints(&game).hittable, BallGroup::UNDECIDED.balls());
    assert!(constraints(&game).call_shot);
    assert_eq!(constraints(&game).ball_in_hand, BallInHandOptions::NONE);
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
    assert_eq!(active_name(&game), "B");
    assert_eq!(constraints(&game).ball_in_hand, BallInHandOptions::NONE);
}

#[test]
fn test_illegal_break_is_reracked_and_the_opponent_breaks() {
    // 3.0: fewer than four balls to a rail and nothing pocketed.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    {
        let rvw = &mut shot.balls.get_mut("1").unwrap().state.rvw;
        rvw[0][0] = 0.3;
        rvw[0][1] = 0.3;
    }

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    let (_, l) = wl();
    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::ILLEGAL_BREAK.value());
    assert!(info(&game).rerack);
    assert!(game.breaking);
    assert_eq!(active_name(&game), "B");
    assert_eq!(*constraints(&game), game.initial_shot_constraints());
    assert!(shot.balls.values().all(|ball| ball.state.s == STATIONARY));
    assert!(xy(&shot, "8").1 > 0.7 * l);
    assert!(xy(&shot, "cue").1 < head_string(&shot).unwrap());
}

#[test]
fn test_scratch_on_a_legal_break_gives_ball_in_hand_behind_the_line() {
    // 3.0, Foul On Break.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    four_to_a_rail(&mut shot);
    pocket(&mut shot, "cue", 1.0, "lb");

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::SCRATCH.value());
    assert!(!info(&game).rerack);
    assert!(!game.breaking);
    assert_eq!(active_name(&game), "B");
    assert_eq!(
        constraints(&game).ball_in_hand,
        BallInHandOptions::BEHIND_LINE
    );
    assert_eq!(shot.balls["cue"].state.s, STATIONARY);
}

#[test]
fn test_ball_off_the_table_on_the_break_is_a_foul_and_stays_down() {
    // 3.0 break fouls and 7.5: the ball is pocketed, not spotted.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    four_to_a_rail(&mut shot);
    off_table(&mut shot, "9", 1.0);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::BALL_OFF_TABLE.value());
    assert_eq!(
        constraints(&game).ball_in_hand,
        BallInHandOptions::BEHIND_LINE
    );
    assert_eq!(shot.balls["9"].state.s, OFF_TABLE);
    assert!(get_out_of_play_ball_ids(&shot).contains(&"9".to_string()));
}

#[test]
fn test_eight_on_the_break_wins() {
    // 4.1.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(winner_name(&game).as_deref(), Some("A"));
}

#[test]
fn test_eight_on_the_break_with_a_scratch_loses() {
    // 4.2.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    pocket(&mut shot, "cue", 0.5, "lb");

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert!(!info(&game).rerack);
    assert_eq!(winner_name(&game).as_deref(), Some("B"));
}

#[test]
fn test_eight_off_the_table_on_the_break_loses() {
    // 7.5 note: removing the 8-ball from the table loses the game.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    four_to_a_rail(&mut shot);
    off_table(&mut shot, "8", 1.0);

    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).reason, Reason::EIGHT_BALL_OFF_TABLE.value());
    assert_eq!(winner_name(&game).as_deref(), Some("B"));
}

#[test]
fn test_respotted_cue_ball_avoids_a_ball_on_the_head_spot() {
    let (w, l) = wl();
    let mut shot = make_shot(&[], &[("1", (w / 2.0, l / 4.0))]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    pocket(&mut shot, "cue", 1.0, "lb");

    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();

    let (x, y) = xy(&shot, "cue");
    assert_eq!(shot.balls["cue"].state.s, STATIONARY);
    assert!((x - w / 2.0).abs() <= 1e-6 * (w / 2.0));
    assert!((y - (l / 4.0 - 2.0 * PARAMS_R)).abs() <= 1e-3);
}

#[test]
fn test_cue_ball_off_the_table_is_a_scratch() {
    // 7.2.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    off_table(&mut shot, "cue", 1.0);

    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::SCRATCH.value());
    assert_eq!(constraints(&game).ball_in_hand, BallInHandOptions::ANYWHERE);
    assert_eq!(shot.balls["cue"].state.s, STATIONARY);
}

#[test]
fn test_object_ball_off_the_table_is_a_foul_that_counts_as_pocketed() {
    // 7.5: the shooter's own ball off the table still comes off their count.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    off_table(&mut shot, "2", 0.6);

    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();

    assert!(!info(&game).legal);
    assert_eq!(info(&game).reason, Reason::BALL_OFF_TABLE.value());
    assert!(info(&game).turn_over);
    assert_eq!(info(&game).score["A"], 2);
    assert_eq!(shot.balls["2"].state.s, OFF_TABLE);
}

#[test]
fn test_balls_off_the_table_clear_a_group() {
    let mut shot = make_shot(&["1", "2", "3", "4", "5", "6"], &[]);
    hit(&mut shot, "cue", "7", 0.1);
    off_table(&mut shot, "7", 0.5);

    assert_eq!(
        BallGroup::SOLIDS.cont(&shot, Some("7")).unwrap(),
        BallGroup::EIGHT
    );
    assert_eq!(BallGroup::STRIPES.next(&shot).unwrap(), BallGroup::EIGHT);
}

#[test]
fn test_eight_off_the_table_loses() {
    // 7.5 note.
    let mut shot = make_shot(&["1", "2", "3", "4", "5", "6", "7"], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    off_table(&mut shot, "8", 0.5);

    let mut game = game_on_simple(BallGroup::EIGHT, "8");
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).reason, Reason::EIGHT_BALL_OFF_TABLE.value());
    assert_eq!(winner_name(&game).as_deref(), Some("B"));
}

fn first_contact_must_be_beyond_the_head_string(y: f64, legal: bool) {
    // 3.0, Foul On Break: a ball resting on the head string is beyond it.
    let (w, _) = wl();
    let mut shot = make_shot(&[], &[("1", (w / 4.0, y))]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);

    let mut game = game_on(
        BallGroup::UNDECIDED,
        Some("1"),
        Some("lb"),
        BallInHandOptions::BEHIND_LINE,
        true,
    );
    game.process_and_advance(&mut shot).unwrap();

    assert_eq!(info(&game).legal, legal);
    if !legal {
        assert_eq!(info(&game).reason, Reason::BALL_IN_KITCHEN.value());
    }
}

#[test]
fn test_first_contact_must_be_beyond_the_head_string_after_a_break_foul_l_8_false() {
    let (_, l) = wl();
    first_contact_must_be_beyond_the_head_string(l / 8.0, false);
}

#[test]
fn test_first_contact_must_be_beyond_the_head_string_after_a_break_foul_l_4_true() {
    let (_, l) = wl();
    first_contact_must_be_beyond_the_head_string(l / 4.0, true);
}

#[test]
fn test_first_contact_must_be_beyond_the_head_string_after_a_break_foul_l_2_true() {
    let (_, l) = wl();
    first_contact_must_be_beyond_the_head_string(l / 2.0, true);
}

#[test]
fn test_kitchen_rule_does_not_apply_with_ball_in_hand_anywhere() {
    let (w, l) = wl();
    let mut shot = make_shot(&[], &[("1", (w / 4.0, l / 8.0))]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);

    let mut game = game_on(
        BallGroup::UNDECIDED,
        Some("1"),
        Some("lb"),
        BallInHandOptions::ANYWHERE,
        true,
    );
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
}

fn foul_shot() -> System {
    make_shot(&[], &[])
}

fn legal_miss() -> System {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    rail(&mut shot, "9", 0.5);
    shot
}

fn call(game: &mut EightBall, ball_id: &str) {
    let c = &mut game.base_mut().shot_constraints;
    c.ball_call = Some(ball_id.to_string());
    c.pocket_call = Some("lb".to_string());
}

#[test]
fn test_three_consecutive_fouls_lose_the_game() {
    // 8.2: the second foul is announced, the third loses.
    let mut game = game_on_simple(BallGroup::UNDECIDED, "1");

    game.process_and_advance(&mut foul_shot()).unwrap();
    call(&mut game, "9");
    game.process_and_advance(&mut legal_miss()).unwrap();
    call(&mut game, "1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert!(!info(&game).game_over);
    assert!(
        game.base()
            .log
            .msgs
            .iter()
            .any(|entry| entry.msg.contains("two fouls"))
    );

    call(&mut game, "9");
    game.process_and_advance(&mut legal_miss()).unwrap();
    call(&mut game, "1");
    game.process_and_advance(&mut foul_shot()).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).reason, Reason::THREE_FOULS.value());
    assert_eq!(winner_name(&game).as_deref(), Some("B"));
}

#[test]
fn test_a_legal_shot_resets_the_foul_count() {
    let mut game = game_on_simple(BallGroup::UNDECIDED, "1");

    game.process_and_advance(&mut foul_shot()).unwrap();
    call(&mut game, "9");
    game.process_and_advance(&mut legal_miss()).unwrap();
    call(&mut game, "1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    call(&mut game, "9");
    game.process_and_advance(&mut legal_miss()).unwrap();

    call(&mut game, "1");
    game.process_and_advance(&mut legal_miss()).unwrap();
    call(&mut game, "9");
    game.process_and_advance(&mut legal_miss()).unwrap();
    call(&mut game, "1");
    game.process_and_advance(&mut foul_shot()).unwrap();

    assert!(!info(&game).game_over);
    assert_eq!(game.consecutive_fouls["A"], 1);
}

#[test]
fn test_three_foul_rule_can_be_turned_off() {
    let mut game = game_on(
        BallGroup::UNDECIDED,
        Some("1"),
        Some("lb"),
        BallInHandOptions::NONE,
        false,
    );

    for _ in 0..3 {
        call(&mut game, "1");
        game.process_and_advance(&mut foul_shot()).unwrap();
        call(&mut game, "9");
        game.process_and_advance(&mut legal_miss()).unwrap();
    }

    assert!(!info(&game).game_over);
    assert_eq!(game.consecutive_fouls["A"], 3);
}

#[test]
fn test_is_ball_pocketed_matches_the_whole_id() {
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "11", 0.4, "lb");

    assert!(is_ball_pocketed(&shot, "11").unwrap());
    assert!(!is_ball_pocketed(&shot, "1").unwrap());
}

// ---------------------------------------------------------------------------
// Fixture replay: rules/eightball/*.json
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
        other => panic!("event type {other:?} not in the eight-ball fixtures"),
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
        let id_list = e["ids"].as_array().unwrap();
        assert_eq!(id_list.len(), types.len());
        let agents: Vec<Agent> = id_list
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
    c.len() == m.len()
        && m.iter()
            .all(|(k, n)| c.contains_key(k) && c.get(k) == n.as_i64().unwrap())
}

/// The balls after a re-rack against the oracle's rack (invariants, CONTRACT 5.5):
/// every ball stationary, the same ids, the cue ball and the 8-ball at the
/// oracle's positions, and every position of the oracle's rack matched by one of
/// ours, up to the jitter of the rack (`R * spacing_factor` per ball and axis).
fn check_rerack(shot: &System, want: &Value, what: &str) {
    let want = want.as_object().unwrap();
    assert_eq!(shot.balls.len(), want.len(), "{what}: ball count");
    let tol = 1e-4;

    let mut ours: Vec<(f64, f64)> = Vec::new();
    let mut theirs: Vec<(f64, f64)> = Vec::new();
    for (id, w) in want {
        let ball = shot
            .balls
            .get(id)
            .unwrap_or_else(|| panic!("{what}: ball {id} missing"));
        assert_eq!(ball.state.s, STATIONARY, "{what}: {id} stationary");
        assert_eq!(ball.state.s, fixtures::i64_of(&w["s"]), "{what}: {id}");
        let p = fixtures::vec3(&w["xyz"]);
        // z is the radius of the shot's ball, untouched by the rack.
        assert_eq!(ball.state.rvw[0][2], p[2], "{what}: {id} z");
        let (x, y) = (ball.state.rvw[0][0], ball.state.rvw[0][1]);
        if id == "8" || id == "cue" {
            assert!(
                (x - p[0]).abs() <= tol && (y - p[1]).abs() <= tol,
                "{what}: {id} at ({x}, {y}), oracle ({}, {})",
                p[0],
                p[1]
            );
        }
        ours.push((x, y));
        theirs.push((p[0], p[1]));
    }

    for (x, y) in ours {
        let k = theirs
            .iter()
            .position(|(tx, ty)| (x - tx).abs() <= tol && (y - ty).abs() <= tol)
            .unwrap_or_else(|| panic!("{what}: no oracle slot near ({x}, {y})"));
        theirs.swap_remove(k);
    }
    assert!(theirs.is_empty());
}

fn replay(file: &str) -> usize {
    let doc = fixtures::load_json(&format!("rules/eightball/{file}.json"));
    let players: Vec<Player> = doc["meta"]["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Player::new(p.as_str().unwrap()))
        .collect();
    let mut game = EightBall::new(Some(players), true);

    let steps = doc["steps"].as_array().unwrap();
    assert_eq!(steps.len() as i64, doc["meta"]["n_shots"].as_i64().unwrap());
    let mut reracks = 0;
    for (i, step) in steps.iter().enumerate() {
        let what = |s: &str| format!("{file} step {i}: {s}");

        // The harness set the calls where the shot must be called; everything else
        // is what the ruleset held after the previous shot.
        let before = constraints_from(&step["constraints_before"]["constraints"]);
        {
            let c = &mut game.base_mut().shot_constraints;
            c.ball_call = before.ball_call.clone();
            c.pocket_call = before.pocket_call.clone();
        }
        assert_eq!(
            game.base().shot_constraints,
            before,
            "{}",
            what("constraints_before")
        );

        let mut shot = system_from_step(&step["shot"]);
        game.process_and_advance(&mut shot).unwrap();

        let want = &step["shot_info"];
        let got = info(&game);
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
        assert_eq!(
            got.rerack,
            want["rerack"].as_bool().unwrap(),
            "{}",
            what("rerack")
        );

        let after = &step["game_after"];
        let names: Vec<&str> = game
            .base()
            .players
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        let want_names: Vec<&str> = after["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        assert_eq!(names, want_names);
        assert_eq!(
            game.breaking,
            after["breaking"].as_bool().unwrap(),
            "{}",
            what("breaking")
        );
        assert_eq!(
            game.three_foul_rule,
            after["three_foul_rule"].as_bool().unwrap()
        );
        assert!(
            counter_matches(&game.consecutive_fouls, &after["consecutive_fouls"]),
            "{}",
            what("consecutive_fouls")
        );
        assert_eq!(
            game.base().active_idx as i64,
            after["active_idx"].as_i64().unwrap(),
            "{}",
            what("active_idx")
        );
        assert!(
            counter_matches(&game.base().score, &after["score"]),
            "{}",
            what("game score")
        );
        assert_eq!(
            game.base().shot_number,
            after["shot_number"].as_i64().unwrap()
        );
        assert_eq!(
            game.base().turn_number,
            after["turn_number"].as_i64().unwrap()
        );
        assert_eq!(
            game.base().shot_constraints,
            constraints_from(&after["shot_constraints"]),
            "{}",
            what("shot_constraints")
        );
        assert_eq!(
            shot.cue.cue_ball_id,
            step["cue_ball_id_after"].as_str().unwrap(),
            "{}",
            what("cue ball id")
        );

        if got.rerack {
            reracks += 1;
            check_rerack(&shot, &step["balls_after"], &what("rerack"));
        } else {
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
        }

        // The log accumulates over the sequence (`log` holds all messages so far).
        let want_log = step["log"].as_array().unwrap();
        let msgs = &game.base().log.msgs;
        assert_eq!(msgs.len(), want_log.len(), "{}", what("log length"));
        for (m, w) in msgs.iter().zip(want_log) {
            assert_eq!(m.msg, w["msg"].as_str().unwrap(), "{}", what("log msg"));
            assert_eq!(m.sentiment, w["sentiment"].as_str().unwrap());
            assert_eq!(m.quiet, w["quiet"].as_bool().unwrap());
            assert!(!m.broadcast);
        }
    }
    reracks
}

#[test]
fn eightball_fixture_sim_00() {
    replay("sim_00");
}

#[test]
fn eightball_fixture_sim_01() {
    replay("sim_01");
}

#[test]
fn eightball_fixture_sim_02() {
    replay("sim_02");
}

#[test]
fn eightball_fixture_syn_00() {
    replay("syn_00");
}

#[test]
fn eightball_fixture_syn_01() {
    // Step 0 is an illegal break: a re-rack.
    assert_eq!(replay("syn_01"), 1);
}

#[test]
fn eightball_fixture_syn_02() {
    replay("syn_02");
}

#[test]
fn eightball_fixture_syn_03() {
    // Step 0 is an illegal break: a re-rack.
    assert_eq!(replay("syn_03"), 1);
}

#[test]
fn eightball_fixture_index_lists_the_seven_sequences() {
    let index = fixtures::load_json("rules/index.json");
    let n = index["sequences"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["id"].as_str().unwrap().starts_with("eightball/"))
        .count();
    assert_eq!(n, 7);
}

// ---------------------------------------------------------------------------
// Unit tests: Reason, BallGroup
// ---------------------------------------------------------------------------

#[test]
fn reason_values_are_the_user_visible_strings() {
    let expected = [
        ("NONE", ""),
        (
            "ILLEGAL_BREAK",
            "Illegal break: no ball pocketed and fewer than 4 balls to a rail",
        ),
        ("SCRATCH", "Cue ball scratched!"),
        ("NO_BALL_HIT", "No ball contacted"),
        ("BAD_HIT", "First contact wasn't made with target balls"),
        (
            "BALL_IN_KITCHEN",
            "Object ball behind the head string after a break foul",
        ),
        ("NO_RAIL", "Cushion not contacted after first contact"),
        ("BALL_OFF_TABLE", "Ball driven off the table"),
        ("NOT_CALLED", "Shot not called, but it was required!"),
        (
            "EIGHT_BALL_FOUL",
            "8-ball sunk illegally (out of turn, wrong pocket or on a foul)!",
        ),
        ("EIGHT_BALL_OFF_TABLE", "8-ball driven off the table!"),
        ("THREE_FOULS", "Three consecutive fouls!"),
    ];
    assert_eq!(Reason::ALL.len(), expected.len());
    for (reason, (name, value)) in Reason::ALL.iter().zip(expected) {
        assert_eq!(reason.name(), name);
        assert_eq!(reason.value(), value);
        assert_eq!(reason.to_string(), value);
    }
}

#[test]
fn ball_group_values_and_balls() {
    let values: Vec<&str> = BallGroup::ALL.iter().map(|g| g.value()).collect();
    assert_eq!(values, ["solids", "stripes", "undecided", "eight"]);

    assert_eq!(
        BallGroup::SOLIDS.balls(),
        ids(&["1", "2", "3", "4", "5", "6", "7"])
    );
    assert_eq!(
        BallGroup::STRIPES.balls(),
        ids(&["9", "10", "11", "12", "13", "14", "15"])
    );
    assert_eq!(
        BallGroup::UNDECIDED.balls(),
        ids(&[
            "1", "2", "3", "4", "5", "6", "7", "9", "10", "11", "12", "13", "14", "15"
        ])
    );
    assert_eq!(BallGroup::EIGHT.balls(), ids(&["8"]));
}

#[test]
fn ball_group_get_is_the_inverse_of_balls() {
    for group in BallGroup::ALL {
        assert_eq!(BallGroup::get(&group.balls()).unwrap(), *group);
    }
}

#[test]
fn ball_group_get_needs_the_exact_tuple_q_e3() {
    // Q-E3: any other tuple (even a subset or another order) is a KeyError.
    let err = BallGroup::get(&ids(&["1", "2"])).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");
    assert_eq!(err.to_string(), "('1', '2')");

    let err = BallGroup::get(&ids(&["8", "8"])).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");

    let err = BallGroup::get(&ids(&["3"])).unwrap_err();
    assert_eq!(err.to_string(), "('3',)");

    let mut reversed = BallGroup::SOLIDS.balls();
    reversed.reverse();
    assert!(BallGroup::get(&reversed).is_err());
    assert!(BallGroup::get(&[]).is_err());
}

fn balls_down(down: &[&str]) -> System {
    make_shot(down, &[])
}

#[test]
fn ball_group_next_undecided_stays_undecided() {
    let shot = balls_down(&["1", "9"]);
    assert_eq!(
        BallGroup::UNDECIDED.next(&shot).unwrap(),
        BallGroup::UNDECIDED
    );
}

#[test]
fn ball_group_next_swaps_the_groups_until_one_is_done() {
    let shot = balls_down(&[]);
    assert_eq!(BallGroup::SOLIDS.next(&shot).unwrap(), BallGroup::STRIPES);
    assert_eq!(BallGroup::STRIPES.next(&shot).unwrap(), BallGroup::SOLIDS);

    // The opponent's group is done: the next player is on the 8-ball.
    let shot = balls_down(&["9", "10", "11", "12", "13", "14", "15"]);
    assert_eq!(BallGroup::SOLIDS.next(&shot).unwrap(), BallGroup::EIGHT);
    assert_eq!(BallGroup::STRIPES.next(&shot).unwrap(), BallGroup::SOLIDS);

    let shot = balls_down(&["1", "2", "3", "4", "5", "6", "7"]);
    assert_eq!(BallGroup::STRIPES.next(&shot).unwrap(), BallGroup::EIGHT);
    assert_eq!(BallGroup::SOLIDS.next(&shot).unwrap(), BallGroup::STRIPES);
}

#[test]
fn ball_group_next_from_eight() {
    let stripes = ["9", "10", "11", "12", "13", "14", "15"];
    let solids = ["1", "2", "3", "4", "5", "6", "7"];

    let both: Vec<&str> = solids.iter().chain(stripes.iter()).copied().collect();
    assert_eq!(
        BallGroup::EIGHT.next(&balls_down(&both)).unwrap(),
        BallGroup::EIGHT
    );
    assert_eq!(
        BallGroup::EIGHT.next(&balls_down(&stripes)).unwrap(),
        BallGroup::SOLIDS
    );
    assert_eq!(
        BallGroup::EIGHT.next(&balls_down(&solids)).unwrap(),
        BallGroup::STRIPES
    );

    let err = BallGroup::EIGHT.next(&balls_down(&[])).unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(
        err.to_string(),
        "Currently BallGroup.EIGHT, but neither solids nor stripes are done"
    );
}

#[test]
fn ball_group_next_counts_exactly_seven_balls_out_of_play() {
    // Six of seven is not done.
    let shot = balls_down(&["9", "10", "11", "12", "13", "14"]);
    assert_eq!(BallGroup::SOLIDS.next(&shot).unwrap(), BallGroup::STRIPES);
}

#[test]
fn ball_group_cont_without_a_call_is_the_break() {
    let shot = balls_down(&[]);
    assert_eq!(
        BallGroup::UNDECIDED.cont(&shot, None).unwrap(),
        BallGroup::UNDECIDED
    );
    // `assert self is BallGroup.UNDECIDED`
    for group in [BallGroup::SOLIDS, BallGroup::STRIPES, BallGroup::EIGHT] {
        let err = group.cont(&shot, None).unwrap_err();
        assert_eq!(err.python_name(), "AssertionError");
    }
}

#[test]
fn ball_group_cont_decides_the_group_from_the_called_ball() {
    let shot = balls_down(&[]);
    assert_eq!(
        BallGroup::UNDECIDED.cont(&shot, Some("3")).unwrap(),
        BallGroup::SOLIDS
    );
    assert_eq!(
        BallGroup::UNDECIDED.cont(&shot, Some("12")).unwrap(),
        BallGroup::STRIPES
    );

    // The 8-ball (or anything else) cannot be called when undecided.
    for call in ["8", "cue", "16", "0"] {
        let err = BallGroup::UNDECIDED.cont(&shot, Some(call)).unwrap_err();
        assert_eq!(err.python_name(), "ValueError");
        assert_eq!(
            err.to_string(),
            "Cannot call anything but STRIPES or SOLIDS when UNDECIDED"
        );
    }
}

#[test]
fn ball_group_cont_keeps_the_group_and_upgrades_to_eight() {
    let shot = balls_down(&[]);
    assert_eq!(
        BallGroup::SOLIDS.cont(&shot, Some("1")).unwrap(),
        BallGroup::SOLIDS
    );
    assert_eq!(
        BallGroup::STRIPES.cont(&shot, Some("9")).unwrap(),
        BallGroup::STRIPES
    );
    // A call of the other group does not change this player's group.
    assert_eq!(
        BallGroup::SOLIDS.cont(&shot, Some("9")).unwrap(),
        BallGroup::SOLIDS
    );

    let shot = balls_down(&["1", "2", "3", "4", "5", "6", "7"]);
    assert_eq!(
        BallGroup::SOLIDS.cont(&shot, Some("7")).unwrap(),
        BallGroup::EIGHT
    );
    assert_eq!(
        BallGroup::UNDECIDED.cont(&shot, Some("7")).unwrap(),
        BallGroup::EIGHT
    );
    // The stripes are not done.
    assert_eq!(
        BallGroup::STRIPES.cont(&shot, Some("9")).unwrap(),
        BallGroup::STRIPES
    );
    assert_eq!(
        BallGroup::EIGHT.cont(&shot, Some("8")).unwrap(),
        BallGroup::EIGHT
    );
}

// ---------------------------------------------------------------------------
// Unit tests: module functions
// ---------------------------------------------------------------------------

#[test]
fn is_break_requirement_met_pocketed_ball_or_four_to_a_rail() {
    let shot = make_shot(&[], &[]);
    assert!(!is_break_requirement_met(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "5", 0.4, "lb");
    assert!(is_break_requirement_met(&shot).unwrap());

    // The cue ball in a pocket is no requirement.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "cue", 0.4, "lb");
    assert!(!is_break_requirement_met(&shot).unwrap());

    // Four distinct balls to a rail; the same ball four times does not count.
    let mut shot = make_shot(&[], &[]);
    four_to_a_rail(&mut shot);
    assert!(is_break_requirement_met(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    for i in 0..4 {
        rail(&mut shot, "2", 0.5 + 0.1 * i as f64);
    }
    assert!(!is_break_requirement_met(&shot).unwrap());

    // The cue ball to a rail does not count either.
    let mut shot = make_shot(&[], &[]);
    for (i, id) in ["cue", "2", "3", "4"].iter().enumerate() {
        rail(&mut shot, id, 0.5 + 0.1 * i as f64);
    }
    assert!(!is_break_requirement_met(&shot).unwrap());
}

fn constraints_for(
    hittable: BallGroup,
    ball_in_hand: BallInHandOptions,
    ball_call: Option<&str>,
    pocket_call: Option<&str>,
    call_shot: bool,
) -> ShotConstraints {
    ShotConstraints {
        ball_in_hand,
        movable: Some(vec![]),
        cueable: Some(ids(&["cue"])),
        hittable: hittable.balls(),
        call_shot,
        ball_call: ball_call.map(str::to_string),
        pocket_call: pocket_call.map(str::to_string),
    }
}

fn solids_called() -> ShotConstraints {
    constraints_for(
        BallGroup::SOLIDS,
        BallInHandOptions::NONE,
        Some("1"),
        Some("lb"),
        true,
    )
}

#[test]
fn is_legal_break_decision_order() {
    let c = constraints_for(
        BallGroup::UNDECIDED,
        BallInHandOptions::BEHIND_LINE,
        None,
        None,
        false,
    );

    // Requirement unmet: illegal break (even with a scratch).
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "cue", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &c, true).unwrap(),
        (false, Reason::ILLEGAL_BREAK)
    );

    // Requirement met, scratch.
    let mut shot = make_shot(&[], &[]);
    four_to_a_rail(&mut shot);
    pocket(&mut shot, "cue", 0.9, "lb");
    assert_eq!(is_legal(&shot, &c, true).unwrap(), (false, Reason::SCRATCH));

    // Requirement met, an object ball off the table.
    let mut shot = make_shot(&[], &[]);
    four_to_a_rail(&mut shot);
    off_table(&mut shot, "9", 0.9);
    assert_eq!(
        is_legal(&shot, &c, true).unwrap(),
        (false, Reason::BALL_OFF_TABLE)
    );

    // The 8-ball off the table beats everything, also on the break.
    let mut shot = make_shot(&[], &[]);
    off_table(&mut shot, "8", 0.9);
    assert_eq!(
        is_legal(&shot, &c, true).unwrap(),
        (false, Reason::EIGHT_BALL_OFF_TABLE)
    );

    // A legal break: nothing is checked about whom the cue ball hit.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "5", 0.4, "lb");
    assert_eq!(is_legal(&shot, &c, true).unwrap(), (true, Reason::NONE));
}

#[test]
fn is_legal_eight_pocketed_on_a_legal_break_is_legal_q_e5() {
    // Q-E5: the 8-ball check of the non-break path is not applied to the break.
    let c = constraints_for(
        BallGroup::UNDECIDED,
        BallInHandOptions::BEHIND_LINE,
        None,
        None,
        false,
    );
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    assert_eq!(is_legal(&shot, &c, true).unwrap(), (true, Reason::NONE));
    assert!(is_game_over(&shot).unwrap());
}

#[test]
fn is_legal_non_break_decision_order() {
    // 1. scratch
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "cue", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::SCRATCH)
    );

    // 2. no ball hit at all
    let mut shot = make_shot(&[], &[]);
    rail(&mut shot, "cue", 0.4);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::NO_BALL_HIT)
    );

    // 3. first contact with a ball of the wrong group
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    rail(&mut shot, "9", 0.5);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::BAD_HIT)
    );

    // 4. no cushion after first contact and nothing pocketed
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::NO_RAIL)
    );

    // A cushion before the first contact does not count.
    let mut shot = make_shot(&[], &[]);
    rail(&mut shot, "cue", 0.05);
    hit(&mut shot, "cue", "1", 0.1);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::NO_RAIL)
    );

    // A cushion at the very time of first contact does not count (strict `>`).
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.1);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::NO_RAIL)
    );

    // Any ball's cushion hit after first contact does.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "13", 0.5);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (true, Reason::NONE)
    );

    // A pocketed numbered ball replaces the cushion.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (true, Reason::NONE)
    );

    // 5. an object ball off the table
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    off_table(&mut shot, "13", 0.7);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::BALL_OFF_TABLE)
    );

    // 6. not called
    let c = constraints_for(BallGroup::SOLIDS, BallInHandOptions::NONE, None, None, true);
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    rail(&mut shot, "1", 0.5);
    assert_eq!(
        is_legal(&shot, &c, false).unwrap(),
        (false, Reason::NOT_CALLED)
    );
}

#[test]
fn is_legal_first_foul_in_order_wins() {
    // A scratch and a bad hit and no rail: only the scratch is reported.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    pocket(&mut shot, "cue", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::SCRATCH)
    );

    // A cue ball off the table is a scratch as well.
    let mut shot = make_shot(&[], &[]);
    off_table(&mut shot, "cue", 0.4);
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::SCRATCH)
    );
}

#[test]
fn is_legal_eight_ball_pocketed_incorrectly_overrides_every_reason() {
    // Out of turn: "8" is not hittable (a group is still open), whatever else.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::EIGHT_BALL_FOUL)
    );

    // It replaces an earlier reason (here: a scratch).
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    pocket(&mut shot, "cue", 0.5, "lb");
    assert_eq!(
        is_legal(&shot, &solids_called(), false).unwrap(),
        (false, Reason::EIGHT_BALL_FOUL)
    );

    // On the 8-ball in the called pocket: legal.
    let c8 = constraints_for(
        BallGroup::EIGHT,
        BallInHandOptions::NONE,
        Some("8"),
        Some("lb"),
        true,
    );
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    assert_eq!(is_legal(&shot, &c8, false).unwrap(), (true, Reason::NONE));

    // Wrong pocket: the 8-ball foul.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "rb");
    assert_eq!(
        is_legal(&shot, &c8, false).unwrap(),
        (false, Reason::EIGHT_BALL_FOUL)
    );
}

#[test]
fn eight_ball_pocket_id_is_read_from_the_first_pocket_event_q_e7() {
    let c8 = constraints_for(
        BallGroup::EIGHT,
        BallInHandOptions::NONE,
        Some("8"),
        Some("rb"),
        true,
    );
    // First event in "lb", second in the called pocket "rb": the first one counts.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    pocket(&mut shot, "8", 0.5, "rb");
    assert_eq!(
        is_legal(&shot, &c8, false).unwrap(),
        (false, Reason::EIGHT_BALL_FOUL)
    );

    // Reversed: the first one is the called pocket.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "rb");
    pocket(&mut shot, "8", 0.5, "lb");
    assert_eq!(is_legal(&shot, &c8, false).unwrap(), (true, Reason::NONE));

    // Without a pocket call the comparison with `None` is never equal.
    let c8 = constraints_for(
        BallGroup::EIGHT,
        BallInHandOptions::NONE,
        Some("8"),
        None,
        false,
    );
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    assert_eq!(
        is_legal(&shot, &c8, false).unwrap(),
        (false, Reason::EIGHT_BALL_FOUL)
    );
}

#[test]
fn is_turn_over_cases() {
    // An illegal shot always passes the turn (no further checks).
    let shot = make_shot(&[], &[]);
    assert!(is_turn_over(&shot, &solids_called(), false).unwrap());

    // Called shot: over unless the called ball dropped in the called pocket.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "1", 0.4, "lb");
    assert!(!is_turn_over(&shot, &solids_called(), true).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "1", 0.4, "rb");
    assert!(is_turn_over(&shot, &solids_called(), true).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "2", 0.4, "lb");
    assert!(is_turn_over(&shot, &solids_called(), true).unwrap());

    // Not a called shot (the break): over unless a pocketed ball is hittable.
    let c = constraints_for(
        BallGroup::UNDECIDED,
        BallInHandOptions::BEHIND_LINE,
        None,
        None,
        false,
    );
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "3", 0.4, "lb");
    assert!(!is_turn_over(&shot, &c, true).unwrap());

    let shot = make_shot(&[], &[]);
    assert!(is_turn_over(&shot, &c, true).unwrap());

    // The 8-ball is not hittable on the break, so it does not keep the turn.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "8", 0.4, "lb");
    assert!(is_turn_over(&shot, &c, true).unwrap());
}

#[test]
fn is_turn_over_assertions_q_e8() {
    // A "legal" shot with the cue ball pocketed.
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "cue", 0.4, "lb");
    let err = is_turn_over(&shot, &solids_called(), true).unwrap_err();
    assert!(matches!(&err, Error::Assertion(m) if m == "Legal shot has cue in pocket?"));
    assert_eq!(err.python_name(), "AssertionError");

    // A called shot without the calls.
    let shot = make_shot(&[], &[]);
    for (ball_call, pocket_call) in [(None, None), (Some("1"), None), (None, Some("lb"))] {
        let c = constraints_for(
            BallGroup::SOLIDS,
            BallInHandOptions::NONE,
            ball_call,
            pocket_call,
            true,
        );
        let err = is_turn_over(&shot, &c, true).unwrap_err();
        assert_eq!(err.python_name(), "AssertionError");
    }
}

#[test]
fn is_game_over_is_the_eight_ball_leaving_play() {
    let shot = make_shot(&[], &[]);
    assert!(!is_game_over(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "8", 0.4, "lb");
    assert!(is_game_over(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    off_table(&mut shot, "8", 0.4);
    assert!(is_game_over(&shot).unwrap());

    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "7", 0.4, "lb");
    off_table(&mut shot, "9", 0.5);
    assert!(!is_game_over(&shot).unwrap());
}

#[test]
fn decide_winner_cases_and_q_e6() {
    let a = Player::new("A");
    let b = Player::new("B");
    assert_eq!(decide_winner(false, true, &a, &b), None);
    assert_eq!(decide_winner(false, false, &a, &b), None);
    assert_eq!(decide_winner(true, true, &a, &b), Some(a.clone()));
    assert_eq!(decide_winner(true, false, &a, &b), Some(b.clone()));
}

#[test]
fn winner_is_the_last_player_with_three_players_q_e6() {
    // Q-E6: `last_player` is the seat before the active one, not "the opponent".
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    off_table(&mut shot, "8", 0.5);

    let mut game = EightBall::new(
        Some(vec![Player::new("A"), Player::new("B"), Player::new("C")]),
        true,
    );
    game.base_mut().active_idx = 1;
    game.base_mut().turn_number = 1;
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).game_over);
    assert_eq!(info(&game).player.name, "B");
    assert_eq!(winner_name(&game).as_deref(), Some("A"));
}

#[test]
fn get_next_hittable_balls_follows_the_turn_over_flag() {
    let shot = make_shot(&[], &[]);
    let mut shot_info = ShotInfo {
        player: Player::new("A"),
        legal: true,
        reason: String::new(),
        turn_over: true,
        game_over: false,
        winner: None,
        score: Counter::new(),
        rerack: false,
    };
    let solids = solids_called();

    assert_eq!(
        get_next_hittable_balls(&shot, &solids, &shot_info).unwrap(),
        BallGroup::STRIPES.balls()
    );

    shot_info.turn_over = false;
    assert_eq!(
        get_next_hittable_balls(&shot, &solids, &shot_info).unwrap(),
        BallGroup::SOLIDS.balls()
    );

    // Q-E3: any other hittable tuple is a KeyError.
    let mut odd = solids;
    odd.hittable = ids(&["1"]);
    let err = get_next_hittable_balls(&shot, &odd, &shot_info).unwrap_err();
    assert_eq!(err.python_name(), "KeyError");
}

// ---------------------------------------------------------------------------
// Unit tests: EightBall
// ---------------------------------------------------------------------------

#[test]
fn constructor_and_initial_constraints() {
    let game = EightBall::new(Some(players()), true);
    assert!(game.breaking);
    assert!(game.three_foul_rule);
    assert!(game.consecutive_fouls.is_empty());
    assert_eq!(game.base().shot_number, 0);
    assert_eq!(game.base().turn_number, 0);
    assert!(game.base().shot_info.is_none());

    let expected = ShotConstraints {
        ball_in_hand: BallInHandOptions::BEHIND_LINE,
        movable: Some(ids(&["cue"])),
        cueable: Some(ids(&["cue"])),
        hittable: BallGroup::UNDECIDED.balls(),
        call_shot: false,
        ball_call: None,
        pocket_call: None,
    };
    assert_eq!(*constraints(&game), expected);
    assert_eq!(game.initial_shot_constraints(), expected);

    assert!(!EightBall::new(None, false).three_foul_rule);
    let d = EightBall::default();
    assert!(d.three_foul_rule && d.base().players.is_empty());
}

#[test]
fn active_group_follows_the_hittable_tuple() {
    let game = breaking_game();
    assert_eq!(game.active_group().unwrap(), BallGroup::UNDECIDED);

    let game = game_on_simple(BallGroup::STRIPES, "9");
    assert_eq!(game.active_group().unwrap(), BallGroup::STRIPES);

    let mut game = breaking_game();
    game.base_mut().shot_constraints.hittable = ids(&["1", "2"]);
    assert_eq!(game.active_group().unwrap_err().python_name(), "KeyError");
}

#[test]
fn copy_is_not_implemented() {
    let game = breaking_game();
    let err = game.copy().err().unwrap();
    assert_eq!(err.python_name(), "NotImplementedError");
    assert_eq!(err.to_string(), "EightBall copy needs to be implemented");
}

#[test]
fn breaking_is_cleared_when_the_next_constraints_are_built_q_e4() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");

    let mut game = breaking_game();
    game.process_shot(&mut shot).unwrap();
    // `process_shot` leaves `breaking` alone; `advance` clears it.
    assert!(game.breaking);
    game.advance(&mut shot).unwrap();
    assert!(!game.breaking);
}

#[test]
fn breaking_survives_a_rerack_and_a_game_over() {
    // Rerack: `next_shot_constraints` returns before clearing `breaking`.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).rerack);
    assert!(game.breaking);

    // Game over: `advance` never builds the next constraints.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).game_over);
    assert!(game.breaking);
}

#[test]
fn rerack_turn_bookkeeping() {
    // The turn passes (an illegal break is a foul without ball in hand), the shot
    // counter moves on, the opponent breaks a new rack.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).turn_over);
    assert_eq!(game.base().turn_number, 1);
    assert_eq!(game.base().shot_number, 1);
    assert_eq!(active_name(&game), "B");
    assert_eq!(
        constraints(&game).ball_in_hand,
        BallInHandOptions::BEHIND_LINE
    );
    assert!(!constraints(&game).call_shot);
    // A re-rack is not a foul that is counted (`process_shot` returns early).
    assert!(game.consecutive_fouls.is_empty());

    let last = game.base().log.msgs.last().unwrap();
    assert_eq!(
        last.msg,
        format!("{}. Re-rack, B breaks.", Reason::ILLEGAL_BREAK)
    );
    assert_eq!(last.sentiment, "bad");
    assert_eq!(game.base().log.msgs.len(), 1);
}

#[test]
fn next_shot_constraints_ball_in_hand() {
    // Foul on the break: behind the line, cue ball movable.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    four_to_a_rail(&mut shot);
    pocket(&mut shot, "cue", 1.0, "lb");
    let mut game = breaking_game();
    game.process_and_advance(&mut shot).unwrap();
    let c = constraints(&game);
    assert_eq!(c.ball_in_hand, BallInHandOptions::BEHIND_LINE);
    assert_eq!(c.movable, Some(ids(&["cue"])));
    assert_eq!(c.cueable, Some(ids(&["cue"])));
    assert!(c.call_shot);
    assert!(c.ball_call.is_none() && c.pocket_call.is_none());

    // A later foul: anywhere.
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert_eq!(constraints(&game).ball_in_hand, BallInHandOptions::ANYWHERE);
    assert_eq!(constraints(&game).movable, Some(ids(&["cue"])));
    assert_eq!(constraints(&game).hittable, BallGroup::STRIPES.balls());

    // A legal shot: no ball in hand, nothing movable (an empty list, not None).
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(constraints(&game).ball_in_hand, BallInHandOptions::NONE);
    assert_eq!(constraints(&game).movable, Some(vec![]));
    assert_eq!(constraints(&game).hittable, BallGroup::SOLIDS.balls());
}

#[test]
fn groups_are_decided_by_the_first_called_ball_pocketed() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    pocket(&mut shot, "9", 0.4, "lb");

    let mut game = game_on(
        BallGroup::UNDECIDED,
        Some("9"),
        Some("lb"),
        BallInHandOptions::NONE,
        true,
    );
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(!info(&game).turn_over);
    assert_eq!(constraints(&game).hittable, BallGroup::STRIPES.balls());
    assert_eq!(active_name(&game), "A");
    // The group was undecided when the shot was scored: no points yet.
    assert!(info(&game).score.is_empty());
}

#[test]
fn get_score_counts_both_groups_from_the_active_players_view() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    pocket(&mut shot, "3", 0.5, "lb");
    pocket(&mut shot, "10", 0.6, "lb");
    off_table(&mut shot, "11", 0.7);

    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    let score = game.get_score(&shot).unwrap();
    assert_eq!(score.get("A"), 2);
    assert_eq!(score.get("B"), 2);
    // Insertion order: active player first.
    assert_eq!(score.keys().collect::<Vec<_>>(), ["A", "B"]);

    game.base_mut().shot_constraints.hittable = BallGroup::STRIPES.balls();
    let score = game.get_score(&shot).unwrap();
    assert_eq!(score.get("A"), 2);
    assert_eq!(score.get("B"), 2);

    // A zero count is stored (Counter({...}) keeps zeros).
    let shot = make_shot(&[], &[]);
    let score = game.get_score(&shot).unwrap();
    assert!(score.contains_key("A") && score.contains_key("B"));
    assert_eq!(score.total(), 0);
}

#[test]
fn get_score_undecided_is_an_empty_counter() {
    let mut shot = make_shot(&[], &[]);
    pocket(&mut shot, "1", 0.4, "lb");
    let game = game_on_simple(BallGroup::UNDECIDED, "1");
    assert!(game.get_score(&shot).unwrap().is_empty());
}

#[test]
fn get_score_on_the_eight_uses_the_previous_shots_legality_q_e2() {
    // The active player has cleared the solids and shoots the 8 into the called
    // pocket: the bonus point depends on `shot_info` of the PREVIOUS shot.
    let solids = ["1", "2", "3", "4", "5", "6", "7"];
    let mut shot = make_shot(&solids, &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");

    let mut game = game_on_simple(BallGroup::EIGHT, "8");

    // No previous shot at all: AttributeError (reached only when the 8 drops in
    // the called pocket).
    let err = game.get_score(&shot).unwrap_err();
    assert_eq!(err.python_name(), "AttributeError");

    let previous = |legal: bool| ShotInfo {
        player: Player::new("B"),
        legal,
        reason: String::new(),
        turn_over: true,
        game_over: false,
        winner: None,
        score: Counter::new(),
        rerack: false,
    };

    game.base_mut().shot_info = Some(previous(true));
    let score = game.get_score(&shot).unwrap();
    assert_eq!((score.get("A"), score.get("B")), (8, 0));

    game.base_mut().shot_info = Some(previous(false));
    let score = game.get_score(&shot).unwrap();
    assert_eq!((score.get("A"), score.get("B")), (7, 0));
}

#[test]
fn get_score_on_the_eight_without_the_pocketing_never_reads_shot_info() {
    let solids = ["1", "2", "3", "4", "5", "6", "7"];
    let shot = make_shot(&solids, &[]);
    let game = game_on_simple(BallGroup::EIGHT, "8");
    // The `and` short-circuits: no AttributeError although `shot_info` is unset.
    let score = game.get_score(&shot).unwrap();
    assert_eq!((score.get("A"), score.get("B")), (7, 0));
}

#[test]
fn get_score_on_the_eight_heuristic_q_e11() {
    let solids = ["1", "2", "3", "4", "5", "6", "7"];
    let stripes = ["9", "10", "11", "12", "13", "14", "15"];

    // Stripes cleared, solids not: the active player counts the stripes.
    let shot = make_shot(&stripes, &[]);
    let game = game_on_simple(BallGroup::EIGHT, "8");
    let score = game.get_score(&shot).unwrap();
    assert_eq!((score.get("A"), score.get("B")), (7, 0));

    // Both groups cleared: counted as if the active player held the solids.
    let both: Vec<&str> = solids.iter().chain(stripes.iter()).copied().collect();
    let shot = make_shot(&both, &[]);
    let score = game.get_score(&shot).unwrap();
    assert_eq!((score.get("A"), score.get("B")), (7, 7));
}

#[test]
fn get_score_on_the_eight_asserts_the_calls() {
    let solids = ["1", "2", "3", "4", "5", "6", "7"];
    let shot = make_shot(&solids, &[]);

    // `assert ball_call == "8"`
    let game = game_on(
        BallGroup::EIGHT,
        Some("1"),
        Some("lb"),
        BallInHandOptions::NONE,
        true,
    );
    assert_eq!(
        game.get_score(&shot).unwrap_err().python_name(),
        "AssertionError"
    );
    let game = game_on(BallGroup::EIGHT, None, None, BallInHandOptions::NONE, true);
    assert_eq!(
        game.get_score(&shot).unwrap_err().python_name(),
        "AssertionError"
    );

    // `assert pocket_call is not None`
    let game = game_on(
        BallGroup::EIGHT,
        Some("8"),
        None,
        BallInHandOptions::NONE,
        true,
    );
    assert_eq!(
        game.get_score(&shot).unwrap_err().python_name(),
        "AssertionError"
    );
}

#[test]
fn winning_the_game_on_the_eight_scores_the_point() {
    let solids = ["1", "2", "3", "4", "5", "6", "7"];
    let mut shot = make_shot(&solids, &[]);
    hit(&mut shot, "cue", "8", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");

    let mut game = game_on_simple(BallGroup::EIGHT, "8");
    // The previous shot was legal (Q-E2 makes this matter).
    game.base_mut().shot_info = Some(ShotInfo {
        player: Player::new("A"),
        legal: true,
        reason: String::new(),
        turn_over: false,
        game_over: false,
        winner: None,
        score: Counter::new(),
        rerack: false,
    });
    game.process_and_advance(&mut shot).unwrap();

    assert!(info(&game).legal);
    assert!(info(&game).game_over);
    assert_eq!(winner_name(&game).as_deref(), Some("A"));
    assert_eq!(info(&game).score.get("A"), 8);
    assert!(
        game.base()
            .log
            .msgs
            .iter()
            .any(|m| m.msg == "Game over! A wins!")
    );
    // `advance` returned at the game over: nothing moved on.
    assert_eq!(game.base().shot_number, 0);
}

#[test]
fn respot_balls_only_the_cue_ball_after_a_foul() {
    // A legal shot respots nothing.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    let before = xy(&shot, "cue");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();
    assert_eq!(xy(&shot, "cue"), before);
    assert_eq!(shot.balls["1"].state.s, POCKETED);

    // A foul puts the cue ball on the head spot; pocketed object balls stay down.
    let (w, l) = wl();
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "9", 0.1);
    pocket(&mut shot, "11", 0.4, "lb");
    pocket(&mut shot, "cue", 0.5, "lb");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();
    let (x, y) = xy(&shot, "cue");
    assert_f64(x, w / 2.0, Tol::Exact, "cue x");
    assert_f64(y, l / 4.0, Tol::Exact, "cue y");
    assert_eq!(shot.balls["cue"].state.s, STATIONARY);
    assert_eq!(shot.balls["11"].state.s, POCKETED);
}

#[test]
fn log_messages_and_sentiments() {
    // A legal pot that keeps the table: "good".
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "1", 0.4, "lb");
    pocket(&mut shot, "2", 0.5, "lb");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();
    let msgs = &game.base().log.msgs;
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].msg, "Ball(s) potted: 1, 2");
    assert_eq!(msgs[0].sentiment, "good");
    assert!(!msgs[0].quiet);

    // Potted on a turn over: "neutral", the off-table message, the foul, the
    // "is up" message with the opponent's group name.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "9", 0.4, "lb");
    off_table(&mut shot, "13", 0.6);
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_and_advance(&mut shot).unwrap();
    let got: Vec<(&str, &str)> = game
        .base()
        .log
        .msgs
        .iter()
        .map(|m| (m.msg.as_str(), m.sentiment.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("Ball(s) potted: 9", "neutral"),
            ("Ball(s) off the table: 13", "bad"),
            ("Illegal shot! Ball driven off the table", "bad"),
            ("B is up! Aiming at: stripes", "good"),
        ]
    );

    // No "is up" message at the game over.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.process_shot(&mut shot).unwrap();
    assert!(!game.base().log.msgs.iter().any(|m| m.msg.contains("is up")));
}

#[test]
fn the_second_foul_logs_the_warning_only_with_the_rule_on() {
    for three_foul_rule in [true, false] {
        let mut game = game_on(
            BallGroup::UNDECIDED,
            Some("1"),
            Some("lb"),
            BallInHandOptions::NONE,
            three_foul_rule,
        );
        game.process_and_advance(&mut foul_shot()).unwrap();
        call(&mut game, "9");
        game.process_and_advance(&mut legal_miss()).unwrap();
        call(&mut game, "1");
        game.process_and_advance(&mut foul_shot()).unwrap();

        let warned = game
            .base()
            .log
            .msgs
            .iter()
            .find(|m| m.msg == "Warning: A is on two fouls. A third loses the game.");
        assert_eq!(warned.is_some(), three_foul_rule);
        if let Some(m) = warned {
            assert_eq!(m.sentiment, "bad");
        }
    }
}

#[test]
fn consecutive_fouls_only_store_players_who_shot() {
    let mut game = game_on_simple(BallGroup::UNDECIDED, "1");
    assert!(game.consecutive_fouls.is_empty());
    game.process_and_advance(&mut foul_shot()).unwrap();
    assert!(game.consecutive_fouls.contains_key("A"));
    assert!(!game.consecutive_fouls.contains_key("B"));
    assert_eq!(game.consecutive_fouls.get("A"), 1);
}

#[test]
fn a_third_foul_on_the_break_rerack_is_not_counted() {
    // `not rerack and not game_over and _is_third_foul`: an illegal break with two
    // earlier fouls (impossible in play, but the guard is in the code) re-racks.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = breaking_game();
    game.consecutive_fouls.set("A", 2);
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).rerack);
    assert!(!info(&game).game_over);
    assert_eq!(info(&game).reason, Reason::ILLEGAL_BREAK.value());
}

#[test]
fn a_third_foul_after_the_eight_is_pocketed_keeps_the_eight_ball_reason() {
    // `not game_over`: the game is already over through the 8-ball.
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    pocket(&mut shot, "8", 0.4, "lb");
    let mut game = game_on_simple(BallGroup::SOLIDS, "1");
    game.consecutive_fouls.set("A", 2);
    game.process_and_advance(&mut shot).unwrap();
    assert!(info(&game).game_over);
    assert_eq!(info(&game).reason, Reason::EIGHT_BALL_FOUL.value());
    assert_eq!(winner_name(&game).as_deref(), Some("B"));
}

#[test]
fn the_third_foul_rule_only_counts_the_active_players_fouls() {
    let mut shot = foul_shot();
    let mut game = game_on_simple(BallGroup::UNDECIDED, "1");
    game.consecutive_fouls.set("B", 2);
    game.process_and_advance(&mut shot).unwrap();
    assert!(!info(&game).game_over);
}

// ---------------------------------------------------------------------------
// Unit tests: rerack (Q-E1, invariants only)
// ---------------------------------------------------------------------------

#[test]
fn rerack_returns_every_ball_to_a_fresh_rack() {
    let (w, l) = wl();
    let mut shot = make_shot(&["3"], &[]);
    off_table_state(&mut shot, "9");
    shot.balls.get_mut("5").unwrap().state.s = 2;
    shot.balls.get_mut("5").unwrap().state.rvw[1] = [1.0, 2.0, 0.0];
    let history_len = shot.balls["5"].history.len();

    rerack(&mut shot).unwrap();

    // Every ball (cue ball included) is stationary on the table.
    for ball in shot.balls.values() {
        assert_eq!(ball.state.s, STATIONARY, "{}", ball.id);
        assert_eq!(ball.state.rvw[0][2], PARAMS_R);
    }
    // Velocity, spin and history are untouched (Q-U1).
    assert_eq!(shot.balls["5"].state.rvw[1], [1.0, 2.0, 0.0]);
    assert_eq!(shot.balls["5"].history.len(), history_len);

    // The apex ball sits on the foot-spot side, the 8-ball in the middle of the
    // third row, the cue ball behind the head string.
    let (x8, y8) = xy(&shot, "8");
    assert!((x8 - w / 2.0).abs() < 1e-3);
    assert!(y8 > 0.7 * l);
    assert!(xy(&shot, "cue").1 < head_string(&shot).unwrap());

    // All balls apart from each other.
    let positions: Vec<(String, (f64, f64))> = shot
        .balls
        .keys()
        .map(|id| (id.clone(), xy(&shot, id)))
        .collect();
    for (i, (a, pa)) in positions.iter().enumerate() {
        for (b, pb) in &positions[i + 1..] {
            let d = ((pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2)).sqrt();
            assert!(d >= 2.0 * PARAMS_R - 1e-9, "{a} and {b} overlap: {d}");
        }
    }
}

fn off_table_state(shot: &mut System, ball_id: &str) {
    shot.balls.get_mut(ball_id).unwrap().state.s = OFF_TABLE;
}

#[test]
fn rerack_is_not_deterministic_without_a_seed_q_e1() {
    let mut first = make_shot(&[], &[]);
    let mut second = make_shot(&[], &[]);
    rerack(&mut first).unwrap();
    rerack(&mut second).unwrap();

    // The rack draws its jitter from the process-wide generators: two racks differ.
    let differs = first
        .balls
        .keys()
        .any(|id| xy(&first, id) != xy(&second, id));
    assert!(differs);
}

#[test]
fn rerack_asserts_the_balls_match_a_rack() {
    // Only some balls: the sets differ.
    let ids_few: Vec<String> = ["1", "2", "3"].iter().map(|s| s.to_string()).collect();
    let mut shot = make_shot_of(&ids_few, &[], &[]);
    let err = rerack(&mut shot).unwrap_err();
    assert!(
        matches!(&err, Error::Assertion(m) if m == "Shot balls do not match an 8-ball rack"),
        "{err:?}"
    );

    // An extra ball.
    let mut shot = make_shot(&[], &[("16", (0.3, 0.3))]);
    assert_eq!(
        rerack(&mut shot).unwrap_err().python_name(),
        "AssertionError"
    );
}

#[test]
fn process_shot_reracks_through_respot_balls_and_keeps_the_history() {
    let mut shot = make_shot(&[], &[]);
    hit(&mut shot, "cue", "1", 0.1);
    let mut game = breaking_game();
    game.process_shot(&mut shot).unwrap();
    assert!(info(&game).rerack);
    // The cue ball's start state in the history is the old one.
    assert_eq!(shot.balls["cue"].history.len(), 1);
}
