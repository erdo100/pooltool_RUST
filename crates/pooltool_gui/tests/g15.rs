//! Package G15: calculate and shot modes against the O03 traces.
//!
//! The pure decision logic of the modes is unit-tested in `modes/shot.rs` and
//! `modes/calculate.rs`. The trace replays need the scene (G11) and the mode manager (G12).

use pooltool_gui::modes::shot::{find_next_valid_shot, find_previous_valid_shot};

#[test]
fn shot_navigation_wraps_and_skips_the_unplayed_system() {
    let simulated = [true, true, false];
    assert_eq!(find_next_valid_shot(&simulated, 1), 0);
    assert_eq!(find_previous_valid_shot(&simulated, 0), 1);
}

#[test]
#[ignore = "prework: needs G11"]
fn shot_cycle_trace() {
    // PREWORK(G15): needs G11/G12: replay fixtures/gui/traces/shot_cycle.json (pause,
    // scrub, speeds, restart, next/previous shot, advance, undo with z, escape).
}

#[test]
#[ignore = "prework: needs G12"]
fn game_over_trace_q_gu12() {
    // PREWORK(G15): needs G12: replay fixtures/gui/traces/game_over.json (nested
    // change_mode(game_over) inside ShotMode::exit("advance")).
}

#[test]
#[ignore = "prework: needs G11"]
fn view_shots_and_calculate_traces() {
    // PREWORK(G15): needs G11/G12: replay view_shots.json, calculate_keys.json,
    // calculate_escape.json.
}
