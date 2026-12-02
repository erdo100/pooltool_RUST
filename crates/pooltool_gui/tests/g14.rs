//! Package G14: call shot, ball in hand and pick ball modes (pure logic).
//!
//! The traces O03 and the mode plumbing (G12) are not merged yet; these tests
//! cover the selection, placement validity and constraint logic against the
//! Python source.

use pooltool::constants::{POCKETED, ROLLING, STATIONARY};
use pooltool::objects::table::components::Pocket;
use pooltool::ruleset::datatypes::{BallInHandOptions, ShotConstraints};
use pooltool_gui::modes::ball_in_hand::MSG_SELECT_BALL;
use pooltool_gui::modes::ball_in_hand::*;
use pooltool_gui::modes::call_shot::{self as cs, *};
use pooltool_gui::modes::pick_ball::*;

fn ball(id: &str, x: f64, y: f64, s: i64) -> BallInfo {
    BallInfo {
        id: id.into(),
        pos: [x, y, 0.028575],
        state: s,
        radius: 0.028575,
    }
}

fn constraints(movable: Option<Vec<&str>>, call_shot: bool) -> ShotConstraints {
    ShotConstraints::new(
        BallInHandOptions::ANYWHERE,
        movable.map(|m| m.into_iter().map(String::from).collect()),
        None,
        vec!["1".into(), "2".into(), "3".into()],
        call_shot,
    )
}

fn balls() -> Vec<BallInfo> {
    vec![
        ball("cue", 0.5, 0.5, STATIONARY),
        ball("1", 0.1, 0.1, STATIONARY),
        ball("2", 0.9, 0.9, ROLLING),
        ball("3", 0.2, 0.2, POCKETED),
    ]
}

fn pockets() -> Vec<Pocket> {
    vec![
        Pocket::new("lb", [0.0, 0.0, 0.0], 0.06, None, None).unwrap(),
        Pocket::new("rt", [1.0, 2.0, 0.0], 0.06, None, None).unwrap(),
    ]
}

#[test]
fn call_shot_closest_ball_skips_pocketed_and_unhittable() {
    let c = constraints(None, true);
    let b = balls();
    let got = CallShotMode::find_closest_ball(&b, &c, [0.21, 0.21, 0.0]).unwrap();
    assert_eq!(got.id, "1");
    let none = CallShotMode::find_closest_ball(&b[..1], &c, [0.0; 3]);
    assert!(none.is_none());
}

#[test]
fn call_shot_full_selection() {
    let mut c = constraints(None, true);
    let b = balls();
    let p = pockets();
    let mut mode = CallShotMode::new();
    assert_eq!(
        mode.enter(&c),
        CallShotEffect::ShowMessage(cs::MSG_SELECT_BALL)
    );
    let mut km = CallShotKeymap::default();

    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert_eq!(fx, vec![CallShotEffect::AddBallHighlight("1".into())]);

    km.next = true;
    let (_, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert!(!km.next);
    assert_eq!(c.ball_call.as_deref(), Some("1"));
    assert_eq!(mode.picking, Some(Picking::Pocket));
    assert_eq!(fx[0], CallShotEffect::ShowTransBall);

    // Pocket phase: highlight moves to the closest pocket, click confirms.
    km.next = true;
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.9, 1.9, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(c.pocket_call.as_deref(), Some("rt"));
    assert!(fx.contains(&CallShotEffect::LogNeutral(
        "Player 1 called the 1 in the 'rt' pocket".into()
    )));
    assert_eq!(fx.last(), Some(&CallShotEffect::ChangeModeToLast));
}

#[test]
fn call_shot_not_required_and_key_release() {
    let mut c = constraints(None, false);
    let b = balls();
    let p = pockets();
    let mut mode = CallShotMode::new();
    assert_eq!(
        mode.enter(&c),
        CallShotEffect::ShowMessage(cs::MSG_NOT_REQUIRED)
    );
    let mut km = CallShotKeymap::default();
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "P",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert_eq!(fx, vec![CallShotEffect::ShowMessage(cs::MSG_NOT_REQUIRED)]);
    km.call_shot = false;
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "P",
        })
        .unwrap();
    assert_eq!(
        (st, fx),
        (TaskStatus::Done, vec![CallShotEffect::ChangeModeToLast])
    );
}

#[test]
fn call_shot_confirm_without_ball_is_python_crash() {
    let mut c = constraints(None, true);
    c.hittable.clear();
    let b = balls();
    let p = pockets();
    let mut mode = CallShotMode::new();
    mode.enter(&c);
    let mut km = CallShotKeymap {
        next: true,
        ..Default::default()
    };
    let r = mode.call_shot_task(CallShotFrame {
        keymap: &mut km,
        fixation: [0.0; 3],
        balls: &b,
        pockets: &p,
        constraints: &mut c,
        player_name: "P",
    });
    assert!(matches!(r, Err(pooltool::error::Error::Assertion(_))));
}

#[test]
fn highlight_animation_values() {
    let (h, a, s) = cs::highlight_animation(0.0);
    assert_eq!((h, a, s), (0.12, 0.27, 2.2));
}

#[test]
fn ball_in_hand_enter_phases() {
    let ids = ["cue", "1", "2"];
    let mut m = BallInHandMode::new();
    let c = constraints(None, true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_SELECT_BALL)
    );
    assert_eq!(m.picking, Some(BallInHandPicking::Ball));

    let mut m = BallInHandMode::new();
    let c = constraints(Some(vec![]), true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_NO_BALLS)
    );
    assert_eq!(m.picking, None);

    let mut m = BallInHandMode::new();
    let c = constraints(Some(vec!["cue"]), true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_PLACE_BALL)
    );
    assert_eq!(m.grabbed_ball.as_deref(), Some("cue"));

    let mut m = BallInHandMode::new();
    let c = constraints(Some(vec!["nope"]), true);
    assert!(matches!(
        m.enter(&c, &ids),
        Err(pooltool::error::Error::Key(_))
    ));
}

#[test]
fn ball_in_hand_placement_overlap_boundary() {
    let b = balls();
    let grabbed = &b[0];
    // just inside 2R is invalid (the test is `<=`; exact equality is not
    // representable in floats here).
    let touching = [0.1 + 2.0 * 0.028575 - 1e-6, 0.1, 0.028575];
    assert!(!BallInHandMode::placement_valid(grabbed, touching, &b));
    let apart = [0.1 + 2.0 * 0.028575 + 1e-6, 0.1, 0.028575];
    assert!(BallInHandMode::placement_valid(grabbed, apart, &b));
    // the grabbed ball itself and pocketed balls: pocketed ball "3" at (0.2,0.2)
    // still blocks (Python does not look at the state).
    assert!(!BallInHandMode::placement_valid(
        grabbed,
        [0.2, 0.2, 0.028575],
        &b
    ));
}

#[test]
fn ball_in_hand_movable_count_and_closest() {
    let b = balls();
    let c = constraints(None, true);
    assert_eq!(BallInHandMode::movable_count(&c, &b), 3);
    let c = constraints(Some(vec!["1", "2"]), true);
    assert_eq!(BallInHandMode::movable_count(&c, &b), 2);
    let got = BallInHandMode::find_closest_ball(&b, &c, [0.4, 0.4, 0.0]).unwrap();
    assert_eq!(got.id, "1");
}

#[test]
fn ball_in_hand_pick_and_place_flow() {
    let b = balls();
    let c = constraints(Some(vec!["1", "2"]), true);
    let mut m = BallInHandMode::new();
    m.enter(&c, &["cue", "1", "2"]).unwrap();
    let mut km = BallInHandKeymap::default();
    let node = [0.1, 0.1, 0.028575];
    let (_, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            grabbed_node_pos: node,
            constraints: &c,
        })
        .unwrap();
    assert_eq!(
        fx,
        vec![BallInHandEffect::AddGrabSelectionHighlight("1".into())]
    );
    km.next = true;
    m.ball_in_hand_task(BallInHandFrame {
        keymap: &mut km,
        fixation: [0.1, 0.1, 0.0],
        balls: &b,
        grabbed_node_pos: node,
        constraints: &c,
    })
    .unwrap();
    assert_eq!(m.picking, Some(BallInHandPicking::Placement));

    // invalid: on top of ball "cue"
    km.next = true;
    let (_, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.5, 0.5, 0.0],
            balls: &b,
            grabbed_node_pos: [0.5, 0.5, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert!(fx.contains(&BallInHandEffect::ShowMessage(MSG_INVALID)));
    assert!(fx.contains(&BallInHandEffect::ResetInstructionAfter(1.5)));

    // valid: two movable balls -> back to selection, stays in the mode
    km.next = true;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.7, 0.3, 0.0],
            balls: &b,
            grabbed_node_pos: [0.7, 0.3, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert!(fx.contains(&BallInHandEffect::CommitPlacement("1".into())));
    assert_eq!(m.picking, Some(BallInHandPicking::Ball));
    assert_eq!(m.grabbed_ball, None);
}

#[test]
fn ball_in_hand_single_movable_exits_and_none_option_idles() {
    let b = balls();
    let mut c = constraints(Some(vec!["cue"]), true);
    let mut m = BallInHandMode::new();
    m.enter(&c, &["cue"]).unwrap();
    let mut km = BallInHandKeymap {
        next: true,
        ..Default::default()
    };
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.7, 0.3, 0.0],
            balls: &b,
            grabbed_node_pos: [0.7, 0.3, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(
        fx.last(),
        Some(&BallInHandEffect::ChangeModeToLast {
            load_prev_cam: true
        })
    );

    c.ball_in_hand = BallInHandOptions::NONE;
    km.next = true;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            grabbed_node_pos: [0.0; 3],
            constraints: &c,
        })
        .unwrap();
    assert_eq!((st, fx.len()), (TaskStatus::Cont, 0));
    assert!(km.next, "NONE returns before the keymap is touched");

    km.ball_in_hand = false;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            grabbed_node_pos: [0.0; 3],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(
        fx,
        vec![BallInHandEffect::ChangeModeToLast {
            load_prev_cam: false
        }]
    );
}

#[test]
fn pick_ball_prints_once_and_returns() {
    let mut m = PickBallMode::new();
    let (st, fx) = m.pick_ball_task();
    assert_eq!(st, cs::TaskStatus::Done);
    assert_eq!(
        fx,
        vec![
            PickBallEffect::PrintStderr(
                "NotImplementedError: Woops, this is in a broken state, don't press that".into()
            ),
            PickBallEffect::ChangeModeToLast
        ]
    );
    let (_, fx) = m.pick_ball_task();
    assert_eq!(fx, vec![PickBallEffect::ChangeModeToLast]);
}

#[test]
fn pick_ball_find_closest_respects_can_cue() {
    let b = balls();
    let can = vec!["2".to_string(), "3".to_string()];
    let got = PickBallMode::find_closest_ball(&b, &can, [0.2, 0.2, 0.0]).unwrap();
    assert_eq!(got.id, "2");
}

#[test]
#[ignore = "prework: needs G12"]
fn modes_register_keymaps_like_keys_md() {
    // Needs the G12 BaseMode: escape -> quit, c/c-up -> call_shot, g/g-up ->
    // ball_in_hand, q/q-up -> pick_ball, mouse1-up -> next/done.
    unimplemented!();
}

#[test]
#[ignore = "prework: needs G12"]
fn trace_o03_call_shot_ball_in_hand_pick_ball() {
    // Compare against the O03 traces once the mode machinery exists.
    unimplemented!();
}
