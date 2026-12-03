//! Package G11: scene, playback, off-table tail, system render (`ani/scene.py`,
//! `ani/playback.py`, `ani/off_table.py`, `system/render.py`).
//!
//! * **The off-table tail** (`fixtures/g11/off_table_tails.json`, `off_table_shots.json`):
//!   the numba function `_tail` bit for bit, `with_tail` of the oracle's continuized
//!   histories, and `SystemRender::resample_in` of shots simulated here
//!   (`tests/ani/test_off_table.py`, `test_system_render.py`).
//! * **Playback timing** (`fixtures/g11/playback.json`): `ShotPlayback` driven like the
//!   Python tests drive it (clock tick, interval step, `tick`) against the traces of
//!   Panda3D, scripts of `play`/`pause`/`seek`/... on trees of waits (the millisecond
//!   rounding of `Sequence`, the stroke offset, the speed, hooks, loops); and the
//!   state table of `tests/ani/test_playback.py`.
//! * **What `clearToInitial` does** (`fixtures/g11/interval_effects.json`).
//!
//! * **The stroke of the shot tree** (`fixtures/g11/stroke_tracks.json`): whether each cue
//!   stick is shown and where it is after every `setT` of a tree of delayed strokes.
//! * **The scene** (`fixtures/g11/scene.json`, `scene_systems/`): scripted scenes of the
//!   real application (build, seek, play, advance, shot switching, parallel mode, speed
//!   changes) and the state of the playback and of every ball and cue node after each
//!   step; the tests of `tests/ani/test_off_table_render.py` on the scene; and the
//!   scene's own tasks, hooks and lifecycle.

use pooltool::constants as c;
use std::sync::{Arc, Mutex};

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::Settings;
use pooltool::events::datatypes::Event;
use pooltool::events::datatypes::EventType;
use pooltool::events::factory::null_event;
use pooltool::evolution::continuous::continuize_ball;
use pooltool::evolution::engine::SimulationEngine;
use pooltool::evolution::event_based::simulate::{
    SimulateOptions, simulate_copy, simulate_in_place,
};
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallState};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::datatypes::{Table, TableType};
use pooltool::physics::resolve::resolver::default_resolver_3d;
use pooltool::system::datatypes::MultiSystem;
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{
    Case, Value, f64_of, f64s, i64_of, load_table, mat3, run_table, str_of, vec3,
};
use pooltool::testkit::tol::{Tol, check_slice};
use pooltool_gui::globals::Global;
use pooltool_gui::hud::Hud;
use pooltool_gui::objects::ball::render::get_quat;
use pooltool_gui::objects::cue::render::{CueRender, StrokeRecording};
use pooltool_gui::objects::datatypes::{Render, RenderError};
use pooltool_gui::off_table::{self, _tail, FADE_START, TAIL_DURATION};
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::playback::{CueStroke, HookId, StrokeEntry};
use pooltool_gui::playback::{
    IntervalState, PlaybackState, ShotPlayback, ShotTree, TreeClock, to_ticks,
};
use pooltool_gui::scene::{
    IVAL_TASK, PARALLEL_INACTIVE_ALPHA, SceneComponents, SceneController, TICK_TASK,
};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
use pooltool_gui::system::render::SystemRender;
use pooltool_gui::table_box::TableBox;
use pooltool_gui::tasks;

type Check = Result<(), String>;

/// Points the config directory at a temporary one and creates both resolver
/// YAMLs once. Upstream's `Resolver.default` writes a missing file without any
/// locking, so two tests that simulate at the same time in a fresh directory
/// can read a half-written file; every test calls this first and the files
/// exist before any of them simulates.
fn isolate() {
    static READY: std::sync::Once = std::sync::Once::new();
    pooltool::testkit::isolate_config();
    READY.call_once(|| {
        pooltool::physics::resolve::resolver::Resolver::default(false).unwrap();
        pooltool::physics::resolve::resolver::Resolver::default(true).unwrap();
    });
}

fn flat3(m: &[[f64; 3]]) -> Vec<f64> {
    m.iter().flat_map(|r| r.iter().copied()).collect()
}

fn flat_rvws(rvws: &[[[f64; 3]; 3]]) -> Vec<f64> {
    rvws.iter().flat_map(|m| flat3(m)).collect()
}

fn mats(v: &Value) -> Vec<[[f64; 3]; 3]> {
    v.as_array().expect("array").iter().map(mat3).collect()
}

fn history_of(j: &Value) -> BallHistory {
    let rvws = mats(&j["rvws"]);
    let ss = f64s(&j["ss"]);
    let ts = f64s(&j["ts"]);
    BallHistory::from_vectorization(Some((&rvws, &ss, &ts))).expect("history")
}

fn check_history(actual: &BallHistory, expected: &Value, tol: Tol, what: &str) -> Check {
    let exp = history_of(expected);
    check_slice(
        &flat_rvws(actual.rvws()),
        &flat_rvws(exp.rvws()),
        tol,
        &format!("{what}.rvws"),
    )?;
    check_slice(actual.ss(), exp.ss(), tol, &format!("{what}.ss"))?;
    check_slice(actual.ts(), exp.ts(), tol, &format!("{what}.ts"))
}

fn box_of(j: &Value) -> TableBox {
    TableBox::new(
        f64_of(&j["w"]),
        f64_of(&j["l"]),
        f64_of(&j["x_min"]),
        f64_of(&j["x_max"]),
        f64_of(&j["y_min"]),
        f64_of(&j["y_max"]),
        f64_of(&j["top"]),
        f64_of(&j["floor"]),
    )
}

// ---------------------------------------------------------------------------
// _tail
// ---------------------------------------------------------------------------

#[test]
fn tail_matches_the_oracle_bit_for_bit() {
    isolate();
    let table = load_table("g11/off_table_tails.json");
    assert!(table.cases.len() >= 60);
    run_table(&table, |case: &Case| -> Check {
        let i = &case.input;
        let (rvws, ss) = _tail(
            vec3(&i["r0"]),
            vec3(&i["v0"]),
            vec3(&i["w0"]),
            f64_of(&i["R"]),
            f64_of(&i["g"]),
            f64_of(&i["x_min"]),
            f64_of(&i["x_max"]),
            f64_of(&i["y_min"]),
            f64_of(&i["y_max"]),
            f64_of(&i["top"]),
            f64_of(&i["floor"]),
            f64_of(&i["dt"]),
            i64_of(&i["n"]) as usize,
        );
        let out = case.out.as_ref().ok_or("no output")?;
        check_slice(
            &flat_rvws(&rvws),
            &flat_rvws(&mats(&out["rvws"])),
            Tol::Exact,
            "rvws",
        )?;
        check_slice(&ss, &f64s(&out["ss"]), Tol::Exact, "ss")
    });
}

#[test]
fn tail_covers_every_branch() {
    isolate();
    // the oracle cases land on the rail, on the floor, settle and roll off the rail edge
    let table = load_table("g11/off_table_tails.json");
    let mut states = std::collections::BTreeSet::new();
    for case in &table.cases {
        for s in f64s(&case.out.as_ref().unwrap()["ss"]) {
            states.insert(s as i64);
        }
    }
    assert!(states.contains(&c::AIRBORNE));
    assert!(states.contains(&c::ROLLING));
    assert!(states.contains(&c::STATIONARY));
}

// ---------------------------------------------------------------------------
// with_tail, resample
// ---------------------------------------------------------------------------

fn fly_off(x0: f64, v: [f64; 3], height: f64, w: [f64; 3]) -> System {
    isolate();
    let table = Table::default(TableType::POCKET).unwrap();
    let mut ball = Ball::create("cue", None, None, BallParams::default());
    ball.state.rvw[0] = [x0, table.l().unwrap() / 4.0, ball.params.R + height];
    ball.state.rvw[1] = v;
    ball.state.rvw[2] = w;
    ball.state.s = c::AIRBORNE;
    let mut shot = System::from_ball_list(Cue::default(), table, vec![ball]).unwrap();
    let engine = SimulationEngine::new(true, Some(default_resolver_3d())).unwrap();
    let options = SimulateOptions {
        engine: Some(&engine),
        ..SimulateOptions::default()
    };
    simulate_in_place(&mut shot, &options).unwrap();
    shot
}

fn launch(case: &Case) -> System {
    let i = &case.input;
    fly_off(
        f64_of(&i["x0"]),
        vec3(&i["v"]),
        f64_of(&i["height"]),
        vec3(&i["w"]),
    )
}

#[test]
fn with_tail_matches_the_oracle() {
    isolate();
    let table = load_table("g11/off_table_shots.json");
    let mut with_crossing = 0;
    run_table(&table, |case: &Case| -> Check {
        let out = case.out.as_ref().ok_or("no output")?;
        if out["crossing"].is_null() {
            return Ok(());
        }
        with_crossing += 1;
        let i = &case.input;
        let exit = &out["crossing"]["exit"];
        let exit_state = BallState::new(mat3(&exit["rvw"]), i64_of(&exit["s"]), f64_of(&exit["t"]));
        let history = off_table::with_tail(
            &history_of(&out["continuized"]),
            &exit_state,
            &BallParams::default(),
            &box_of(&i["box"]),
            f64_of(&i["dt"]),
        )
        .map_err(|e| e.to_string())?;
        check_history(&history, &out["with_tail"], Tol::Exact, "with_tail")?;
        assert!(!history.ss().contains(&(c::OFF_TABLE as f64)));
        Ok(())
    });
    assert!(with_crossing >= 16);
}

#[test]
fn crossing_and_resample_match_the_oracle() {
    isolate();
    let table = load_table("g11/off_table_shots.json");
    run_table(&table, |case: &Case| -> Check {
        let out = case.out.as_ref().ok_or("no output")?;
        let shot = launch(case);
        let crossing = off_table::crossing_event(&shot, "cue");
        if out["crossing"].is_null() {
            return if crossing.is_none() {
                Ok(())
            } else {
                Err("a crossing the oracle does not have".into())
            };
        }
        let crossing = crossing.ok_or("no crossing event")?;
        let expected = f64_of(&out["crossing"]["time"]);
        if !Tol::Step.accepts(crossing.time, expected) {
            return Err(format!("crossing time {} vs {expected}", crossing.time));
        }
        let exit = off_table::exit_state(crossing).map_err(|e| e.to_string())?;
        let exp = &out["crossing"]["exit"];
        check_slice(
            &flat3(&exit.rvw),
            &flat3(&mat3(&exp["rvw"])),
            Tol::Step,
            "exit.rvw",
        )?;
        if exit.s != c::AIRBORNE {
            return Err("the exit state is not airborne".into());
        }

        let i = &case.input;
        let dt = f64_of(&i["dt"]);
        let mut render = SystemRender::from_system(&shot);
        render
            .resample_in(&box_of(&i["box"]), dt)
            .map_err(|e| e.to_string())?;
        let ball_render = &render.balls["cue"];
        let res = &out["resample"];
        check_history(
            &ball_render.history,
            &res["history"],
            Tol::Shot,
            "resample.history",
        )?;
        if ball_render.left_table_at != Some(crossing.time) {
            return Err("left_table_at is not the crossing time".into());
        }
        if !Tol::Step.accepts(
            ball_render.left_table_at.unwrap(),
            f64_of(&res["left_table_at"]),
        ) {
            return Err("left_table_at differs".into());
        }
        let quats: Vec<f64> = ball_render.quats.iter().flatten().copied().collect();
        let exp_quats: Vec<f64> = res["quats"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(f64s)
            .collect();
        check_slice(&quats, &exp_quats, Tol::GuiF32, "quats")?;
        check_slice(
            &ball_render.shadow_zs,
            &f64s(&res["shadow_zs"]),
            Tol::GuiF32,
            "shadow_zs",
        )?;
        if ball_render.quats.len() != ball_render.history.len()
            || ball_render.shadow_zs.len() != ball_render.history.len()
        {
            return Err("quats and shadow_zs are not one per state".into());
        }
        Ok(())
    });
}

fn upstream_box(table: &Table) -> TableBox {
    TableBox::new(
        table.w().unwrap(),
        table.l().unwrap(),
        -0.15,
        table.w().unwrap() + 0.15,
        -0.15,
        table.l().unwrap() + 0.15,
        0.047,
        -0.708,
    )
}

#[test]
fn ball_that_stays_on_the_table_has_no_crossing_event() {
    isolate();
    let shot = simulate_copy(&System::example().unwrap(), &SimulateOptions::default()).unwrap();
    assert!(off_table::crossing_event(&shot, "cue").is_none());
}

#[test]
fn tail_lasts_the_tail_duration_and_ends_halted() {
    isolate();
    let shot = fly_off(0.1, [-2.0, 0.3, 1.0], 0.2, [1.0, 2.0, 3.0]);
    let ball = &shot.balls["cue"];
    let dt = 0.01;
    let crossing = off_table::crossing_event(&shot, "cue").unwrap();
    let exit = off_table::exit_state(crossing).unwrap();
    assert_eq!(exit.t, crossing.time);
    assert_eq!(exit.s, c::AIRBORNE);
    let frozen = ball.history.get(-1).unwrap();
    assert_eq!(exit.rvw[0], frozen.rvw[0]);
    assert!(exit.rvw[1][0] < 0.0);
    assert_eq!(frozen.s, c::OFF_TABLE);
    assert_eq!(frozen.rvw[1], [0.0; 3]);

    let continuized = continuize_ball(ball, dt).unwrap();
    let history = off_table::with_tail(
        &continuized,
        &exit,
        &ball.params,
        &upstream_box(&shot.table),
        dt,
    )
    .unwrap();
    assert!(continuized.ss().contains(&(c::OFF_TABLE as f64)));
    assert!(!history.ss().contains(&(c::OFF_TABLE as f64)));
    let ts = history.ts();
    let tail_start = ts.iter().position(|t| *t >= crossing.time).unwrap();
    assert_eq!(ts[tail_start], crossing.time);
    assert!((ts[ts.len() - 1] - (crossing.time + TAIL_DURATION)).abs() < 1e-9);
    assert!(
        ts[tail_start..]
            .windows(2)
            .all(|w| (w[1] - w[0] - dt).abs() < 1e-9)
    );
    assert_eq!(*history.ss().last().unwrap(), c::STATIONARY as f64);
    assert_eq!(history.rvws().last().unwrap()[1], [0.0; 3]);
    assert_eq!(history.rvws().last().unwrap()[2], [0.0; 3]);
    const { assert!(FADE_START < TAIL_DURATION) };
    // before the crossing the history is the continuized one
    assert_eq!(
        &history.rvws()[..tail_start],
        &continuized.rvws()[..tail_start]
    );
}

#[test]
fn with_tail_without_an_off_table_state_is_an_assertion_error() {
    isolate();
    let shot = simulate_copy(&System::example().unwrap(), &SimulateOptions::default()).unwrap();
    let ball = &shot.balls["cue"];
    let h = continuize_ball(ball, 0.01).unwrap();
    let state = BallState::new(ball.state.rvw, c::AIRBORNE, 0.0);
    let err = off_table::with_tail(&h, &state, &ball.params, &upstream_box(&shot.table), 0.01)
        .unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
}

// ---------------------------------------------------------------------------
// SystemRender (tests/ani/test_system_render.py)
// ---------------------------------------------------------------------------

#[test]
fn resample_leaves_the_system_untouched_and_matches_continuize() {
    isolate();
    let system = simulate_copy(&System::example().unwrap(), &SimulateOptions::default()).unwrap();
    let before = system.clone();
    let box_ = upstream_box(&system.table);

    let mut render = SystemRender::from_system(&system);
    render.resample_in(&box_, 0.02).unwrap();
    render.resample_in(&box_, 0.01).unwrap();

    assert_eq!(system, before);
    assert!(!system.continuized());
    for (ball_id, ball_render) in &render.balls {
        let expected = continuize_ball(&system.balls[ball_id], 0.01).unwrap();
        assert_eq!(ball_render.history.len(), expected.len());
        assert_eq!(ball_render.quats.len(), expected.len());
        assert_eq!(ball_render.history.rvws(), expected.rvws());
        assert_eq!(ball_render.history.ts(), expected.ts());
        assert_eq!(ball_render.left_table_at, None);
    }
}

#[test]
fn unsimulated_system_gives_empty_histories() {
    isolate();
    let system = System::example().unwrap();
    let mut render = SystemRender::from_system(&system);
    render
        .resample_in(&upstream_box(&system.table), 0.01)
        .unwrap();
    for ball_render in render.balls.values() {
        assert!(ball_render.history.empty());
        assert!(ball_render.quats.is_empty());
    }
}

// ---------------------------------------------------------------------------
// tests/ani/test_off_table.py, case by case
// ---------------------------------------------------------------------------

/// `fast`: clears the rail entirely and lands on the floor.
fn fast() -> System {
    fly_off(0.1, [-2.0, 0.3, 1.0], 0.2, [1.0, 2.0, 3.0])
}

/// `slow`: lands on the rail top and slides off its edge.
fn slow() -> System {
    fly_off(0.05, [-0.5, 0.0, 1.2], 0.05, [1.0, 2.0, 3.0])
}

/// `_render_history(shot)`: the history with the tail and the index where the tail starts.
fn render_history(shot: &System) -> (BallHistory, usize) {
    let ball = &shot.balls["cue"];
    let crossing = off_table::crossing_event(shot, "cue").expect("a crossing");
    let history = off_table::with_tail(
        &continuize_ball(ball, 0.01).unwrap(),
        &off_table::exit_state(crossing).unwrap(),
        &ball.params,
        &upstream_box(&shot.table),
        0.01,
    )
    .unwrap();
    let tail_start = history
        .ts()
        .iter()
        .position(|t| *t >= crossing.time)
        .unwrap();
    (history, tail_start)
}

#[test]
fn exit_state_is_the_airborne_state_at_the_crossing() {
    isolate();
    let shot = fast();
    let crossing = off_table::crossing_event(&shot, "cue").unwrap();
    let exit = off_table::exit_state(crossing).unwrap();
    let frozen = shot.balls["cue"].history.get(-1).unwrap();

    assert_eq!(exit.t, crossing.time);
    assert_eq!(exit.s, c::AIRBORNE);
    assert_eq!(exit.rvw[0], frozen.rvw[0]);
    assert!(exit.rvw[1][0] < 0.0);
    assert_eq!(frozen.s, c::OFF_TABLE);
    assert!(frozen.rvw[1].iter().all(|v| *v == 0.0));
}

#[test]
fn tail_replaces_the_frozen_states() {
    isolate();
    let shot = fast();
    let continuized = continuize_ball(&shot.balls["cue"], 0.01).unwrap();
    let (history, tail_start) = render_history(&shot);

    assert!(continuized.ss().contains(&(c::OFF_TABLE as f64)));
    assert!(!history.ss().contains(&(c::OFF_TABLE as f64)));
    assert_eq!(
        &history.rvws()[..tail_start],
        &continuized.rvws()[..tail_start]
    );
    assert_eq!(&history.ts()[..tail_start], &continuized.ts()[..tail_start]);
    assert!(history.ts().windows(2).all(|w| w[1] - w[0] > 0.0));
}

#[test]
fn tail_moves_away_from_the_table_and_never_enters_it() {
    isolate();
    for shot in [fast(), slow()] {
        let r = shot.balls["cue"].params.R;
        let box_ = upstream_box(&shot.table);
        let (history, tail_start) = render_history(&shot);
        let positions: Vec<[f64; 3]> = history.rvws()[tail_start..].iter().map(|s| s[0]).collect();

        assert!(positions.windows(2).all(|w| w[1][0] - w[0][0] <= 0.0));
        for [x, y, z] in positions {
            let surface = if box_.contains(x, y) {
                box_.top
            } else {
                box_.floor
            };
            assert!(z - r >= surface - 1e-9, "{x} {y} {z}");
        }
    }
}

#[test]
fn fast_ball_clears_the_rail_and_bounces_on_the_floor() {
    isolate();
    let shot = fast();
    let r = shot.balls["cue"].params.R;
    let (history, tail_start) = render_history(&shot);
    let lowest = history.rvws()[tail_start..]
        .iter()
        .map(|s| s[0][2] - r)
        .fold(f64::INFINITY, f64::min);

    assert!((lowest - -0.708).abs() <= 1e-6 * 0.708, "{lowest}");
    let last = history.rvws().last().unwrap()[0];
    assert!(!upstream_box(&shot.table).contains(last[0], last[1]));
}

#[test]
fn slow_ball_lands_on_the_rail_top_and_slides_off_it() {
    isolate();
    let shot = slow();
    let r = shot.balls["cue"].params.R;
    let box_ = upstream_box(&shot.table);
    let (history, tail_start) = render_history(&shot);
    let positions: Vec<[f64; 3]> = history.rvws()[tail_start..].iter().map(|s| s[0]).collect();

    let on_rail = positions
        .iter()
        .filter(|[x, y, z]| box_.contains(*x, *y) && (z - r - 0.047).abs() <= 1e-6 * 0.047)
        .count();
    assert!(on_rail > 1, "{on_rail}");

    let [x, y, z] = *positions.last().unwrap();
    assert!(!box_.contains(x, y));
    assert!(z - r < 0.047);
}

#[test]
fn resample_attaches_the_tail_and_the_crossing_time() {
    isolate();
    let shot = fast();
    let crossing = off_table::crossing_event(&shot, "cue").unwrap().time;

    let mut render = SystemRender::from_system(&shot);
    render
        .resample_in(&upstream_box(&shot.table), 0.01)
        .unwrap();
    let ball_render = &render.balls["cue"];

    assert_eq!(ball_render.left_table_at, Some(crossing));
    let last = *ball_render.history.ts().last().unwrap();
    assert!((last - (crossing + TAIL_DURATION)).abs() <= 1e-6 * (crossing + TAIL_DURATION));
    assert_eq!(ball_render.quats.len(), ball_render.history.len());
    assert_eq!(ball_render.shadow_zs.len(), ball_render.history.len());
    assert!(!ball_render.history.ss().contains(&(c::OFF_TABLE as f64)));
}

#[test]
fn resample_leaves_a_ball_on_the_table_alone() {
    isolate();
    let shot = simulate_copy(&System::example().unwrap(), &SimulateOptions::default()).unwrap();
    let mut render = SystemRender::from_system(&shot);
    render
        .resample_in(&upstream_box(&shot.table), 0.01)
        .unwrap();

    for (ball_id, ball_render) in &render.balls {
        assert_eq!(ball_render.left_table_at, None);
        assert_eq!(
            ball_render.history,
            continuize_ball(&shot.balls[ball_id], 0.01).unwrap()
        );
    }
}

// ---------------------------------------------------------------------------
// Playback
// ---------------------------------------------------------------------------

/// The state of an interval in `getState()` numbers (0 initial, 1 started, 2 paused, 3 final).
fn state_number(s: IntervalState) -> i64 {
    match s {
        IntervalState::Initial => 0,
        IntervalState::Started => 1,
        IntervalState::Paused => 2,
        IntervalState::Final => 3,
    }
}

#[test]
fn clear_to_initial_resets_state_and_time_only() {
    isolate();
    let table = load_table("g11/interval_effects.json");
    run_table(&table, |case: &Case| -> Check {
        let out = case.out.as_ref().ok_or("no output")?;
        let mut clock = TreeClock::new(1100);
        let name = str_of(&case.input["name"]);
        clock.set_t(0.6);
        match name {
            "clear_to_initial" => clock.clear_to_initial(),
            "pause" => clock.pause(),
            "set_t_then_clear" => {
                clock.start(0.0, false);
                clock.pause();
                clock.set_t(0.9);
                clock.clear_to_initial();
            }
            "finish_then_clear" => clock.clear_to_initial(),
            other => return Err(format!("unknown case {other}")),
        }
        // `pause` on an interval that was only `set_t` leaves it paused at 0.6
        let (t, state) = (f64_of(&out["t_after"]), i64_of(&out["state_after"]));
        if clock.get_t() != t || state_number(clock.state()) != state {
            return Err(format!(
                "{name}: got t {} state {}, expected t {t} state {state}",
                clock.get_t(),
                state_number(clock.state())
            ));
        }
        Ok(())
    });
}

fn events_of(times: &Value) -> Vec<Event> {
    f64s(times)
        .into_iter()
        .map(|t| null_event(t, false))
        .collect()
}

fn tree_of(sc: &Value) -> ShotTree {
    let stroke = to_ticks(f64_of(&sc["stroke"]));
    let balls: i64 = f64s(&sc["waits"]).into_iter().map(to_ticks).sum();
    ShotTree::new(stroke, balls, f64_of(&sc["trailing_buffer"]))
}

fn snap(pb: &ShotPlayback) -> (f64, &'static str, bool) {
    (pb.t(), pb.state().value(), pb.loop_())
}

#[test]
fn playback_traces_match_panda() {
    isolate();
    let table = load_table("g11/playback.json");
    // The frame times are the ones Panda's clock reported (`now`, `now_after`): its
    // non-real-time clock does not accumulate like a plain sum of `dt`.
    let mut fired_total = 0;
    run_table(&table, |case: &Case| -> Check {
        let sc = &case.input;
        let out = case.out.as_ref().ok_or("no output")?;
        let name = str_of(&sc["name"]);
        let tree = tree_of(sc);
        let events: Vec<(usize, Vec<Event>)> = sc["events"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.parse().unwrap(), events_of(v)))
            .collect();
        let events_ref: Vec<(usize, &[Event])> =
            events.iter().map(|(k, v)| (*k, v.as_slice())).collect();
        let mut pb = ShotPlayback::from_parts(
            tree,
            sc["loop"].as_bool().unwrap(),
            f64_of(&sc["speed"]),
            &events_ref,
        );
        let hook = pb.add_hook(Box::new(|_| true));

        if pb.start() != f64_of(&out["start"]) || pb.duration() != f64_of(&out["duration"]) {
            return Err(format!(
                "{name}: start {} duration {} vs {} {}",
                pb.start(),
                pb.duration(),
                f64_of(&out["start"]),
                f64_of(&out["duration"])
            ));
        }

        let script = sc["script"].as_object().unwrap();
        let frames = out["frames"].as_array().unwrap();
        assert_eq!(frames.len() as i64, i64_of(&sc["frames"]));
        for (f, expected) in frames.iter().enumerate() {
            let now = f64_of(&expected["now"]);
            if let Some(ops) = script.get(&f.to_string()) {
                for op in ops.as_array().unwrap() {
                    let op = op.as_array().unwrap();
                    match str_of(&op[0]) {
                        "play" => pb.play(now),
                        "pause" => pb.pause(),
                        "resume" => pb.resume(now),
                        "stop" => pb.stop(),
                        "restart" => pb.restart(now),
                        "seek" => pb.seek(now, f64_of(&op[1])),
                        "step" => pb.step(now, f64_of(&op[1])),
                        "loop" => pb.set_loop(now, true),
                        "unloop" => pb.set_loop(now, false),
                        other => return Err(format!("{name}: unknown op {other}")),
                    }
                }
            }
            let check = |what: &str, got: (f64, &str, bool), exp: &Value| -> Check {
                let (t, state, looping) = got;
                if t != f64_of(&exp["t"])
                    || state != str_of(&exp["state"])
                    || looping != exp["loop"].as_bool().unwrap()
                {
                    return Err(format!(
                        "{name} frame {f} {what}: got {got:?}, expected {exp}"
                    ));
                }
                Ok(())
            };
            check("after ops", snap(&pb), &expected["after_ops"])?;
            pb.step_frame(f64_of(&expected["now_after"]));
            check("after step", snap(&pb), &expected["after_step"])?;
            let fired: Vec<(f64, usize)> = pb
                .tick()
                .into_iter()
                .inspect(|h| assert_eq!(h.hook, hook))
                .map(|h| (h.event.time, h.index))
                .collect();
            let exp_fired: Vec<(f64, usize)> = expected["fired"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (f64_of(&p[0]), i64_of(&p[1]) as usize))
                .collect();
            if fired != exp_fired {
                return Err(format!(
                    "{name} frame {f}: hooks {fired:?}, expected {exp_fired:?}"
                ));
            }
            fired_total += fired.len();
            if pb.finished() != expected["finished"].as_bool().unwrap() {
                return Err(format!("{name} frame {f}: finished"));
            }
        }
        pb.destroy();
        let (t, state, _) = snap(&pb);
        let exp = &out["after_destroy"];
        if t != f64_of(&exp["t"]) || state != str_of(&exp["state"]) {
            return Err(format!("{name}: after destroy {t} {state}"));
        }
        Ok(())
    });
    assert!(fired_total > 100, "the scripts fire hooks ({fired_total})");
}

// The state table of tests/ani/test_playback.py
const DT: f64 = 0.1;

fn bring_to(state: PlaybackState, clock: &mut Clock, loop_: bool) -> ShotPlayback {
    let tree = ShotTree::new(0, 1000, 0.0);
    let mut pb = ShotPlayback::new(tree, 0.0, 1.0, loop_, &[]);
    let advance = |pb: &mut ShotPlayback, clock: &mut Clock, frames: usize| {
        for _ in 0..frames {
            clock.tick();
            pb.step_frame(clock.frame_time());
        }
    };
    if state == PlaybackState::Stopped {
        return pb;
    }
    pb.play(clock.frame_time());
    match state {
        PlaybackState::Paused => {
            advance(&mut pb, clock, 2);
            pb.pause();
        }
        PlaybackState::Finished => advance(&mut pb, clock, 20),
        _ => advance(&mut pb, clock, 2),
    }
    assert_eq!(pb.state(), state);
    pb
}

#[test]
fn state_table() {
    isolate();
    use PlaybackState::{Finished, Paused, Playing, Stopped};
    let table = [
        (Stopped, "play", Playing),
        (Playing, "play", Playing),
        (Paused, "play", Playing),
        (Finished, "play", Playing),
        (Stopped, "pause", Stopped),
        (Playing, "pause", Paused),
        (Paused, "pause", Paused),
        (Finished, "pause", Finished),
        (Stopped, "resume", Stopped),
        (Playing, "resume", Playing),
        (Paused, "resume", Playing),
        (Finished, "resume", Finished),
        (Stopped, "stop", Stopped),
        (Playing, "stop", Stopped),
        (Paused, "stop", Stopped),
        (Finished, "stop", Stopped),
        (Stopped, "restart", Stopped),
        (Playing, "restart", Playing),
        (Paused, "restart", Paused),
        (Finished, "restart", Playing),
        (Stopped, "seek", Stopped),
        (Playing, "seek", Playing),
        (Paused, "seek", Paused),
        (Finished, "seek", Paused),
        (Stopped, "step", Stopped),
        (Playing, "step", Playing),
        (Paused, "step", Paused),
        (Finished, "step", Paused),
    ];
    for (start, op, expected) in table {
        let mut clock = Clock::manual();
        clock.set_mode(ClockMode::NonRealTime);
        clock.set_dt(DT);
        let mut pb = bring_to(start, &mut clock, false);
        let now = clock.frame_time();
        match op {
            "play" => pb.play(now),
            "pause" => pb.pause(),
            "resume" => pb.resume(now),
            "stop" => pb.stop(),
            "restart" => pb.restart(now),
            "seek" => pb.seek(now, 0.5),
            "step" => pb.step(now, -0.3),
            _ => unreachable!(),
        }
        assert_eq!(pb.state(), expected, "{start:?} {op}");
    }
}

#[test]
fn seek_clamps_and_round_trips_in_simulation_seconds() {
    isolate();
    // the shot of `_shot(speed=2)`: a stroke of 0.3, balls that move for 1.0, a buffer of 0.5
    let tree = ShotTree::new(300, 1300, 0.5);
    let mut pb = ShotPlayback::from_parts(tree, false, 2.0, &[]);
    assert!((pb.t() - -0.6).abs() < 1e-12);
    assert!((pb.start() - -0.6).abs() < 1e-12);
    assert!((pb.duration() - 3.0).abs() < 1e-12);
    pb.seek(0.0, 1.0);
    assert!((pb.t() - 1.0).abs() < 1e-12);
    pb.step(0.0, -0.25);
    assert!((pb.t() - 0.75).abs() < 1e-12);
    pb.seek(0.0, -5.0);
    assert_eq!(pb.t(), pb.start());
    pb.seek(0.0, 50.0);
    assert_eq!(pb.t(), pb.duration());
}

#[test]
fn seeks_set_an_effect_and_destroy_does_not() {
    isolate();
    let tree = ShotTree::new(0, 1000, 0.0);
    let mut pb = ShotPlayback::new(tree, 0.0, 1.0, false, &[]);
    assert_eq!(pb.take_effect(), None);
    pb.seek(0.0, 0.5);
    assert_eq!(pb.take_effect(), Some(0.5));
    assert_eq!(pb.take_effect(), None);
    pb.destroy();
    assert_eq!(pb.take_effect(), None);
}

// ---------------------------------------------------------------------------
// tests/ani/test_playback.py, case by case (the state table is `state_table`)
// ---------------------------------------------------------------------------

const DURATION: f64 = 1.0;

/// The clock of the `advance` fixture: non-real-time, `DT` seconds per frame.
fn frame_clock() -> Clock {
    let mut clock = Clock::manual();
    clock.set_mode(ClockMode::NonRealTime);
    clock.set_dt(DT);
    clock
}

/// `advance(frames)`: `clock.tick()` and the interval step, and `tick()` of the hooks
/// when `fired` is given (`_run`).
fn advance(pb: &mut ShotPlayback, clock: &mut Clock, frames: usize) {
    for _ in 0..frames {
        clock.tick();
        pb.step_frame(clock.frame_time());
    }
}

/// `_playback(loop)`: `ShotPlayback(Sequence(Wait(DURATION)), 0.0, 1.0, loop, {})`.
fn plain_playback(loop_: bool) -> ShotPlayback {
    ShotPlayback::new(ShotTree::new(0, 1000, 0.0), 0.0, 1.0, loop_, &[])
}

/// `pytest.approx(b)`: relative 1e-6, absolute 1e-12.
fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= (1e-6 * b.abs()).max(1e-12)
}

#[test]
fn starts_stopped_at_zero() {
    isolate();
    let pb = plain_playback(false);
    assert_eq!(pb.state(), PlaybackState::Stopped);
    assert_eq!(pb.t(), 0.0);
    assert_eq!(pb.duration(), DURATION);
    assert!(!pb.finished());
}

#[test]
fn play_advances_and_finishes() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = plain_playback(false);
    pb.play(clock.frame_time());
    assert_eq!(pb.state(), PlaybackState::Playing);
    advance(&mut pb, &mut clock, 5);
    assert!(approx(pb.t(), 0.5), "{}", pb.t());
    advance(&mut pb, &mut clock, 10);
    assert!(pb.finished());
    assert_eq!(pb.state(), PlaybackState::Finished);
}

#[test]
fn looping_playback_never_finishes() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = plain_playback(true);
    pb.play(clock.frame_time());
    advance(&mut pb, &mut clock, 25);
    assert_eq!(pb.state(), PlaybackState::Playing);
    assert!((0.0..DURATION).contains(&pb.t()), "{}", pb.t());
}

#[test]
fn pause_freezes_time_and_resume_continues() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = plain_playback(false);
    pb.play(clock.frame_time());
    advance(&mut pb, &mut clock, 3);
    pb.pause();
    let t = pb.t();
    advance(&mut pb, &mut clock, 3);
    assert_eq!(pb.t(), t);
    pb.resume(clock.frame_time());
    advance(&mut pb, &mut clock, 2);
    assert!(approx(pb.t(), t + 2.0 * DT), "{}", pb.t());
}

const NOT_PLAYING: [PlaybackState; 3] = [
    PlaybackState::Stopped,
    PlaybackState::Paused,
    PlaybackState::Finished,
];

#[test]
fn seek_moves_time_when_not_playing() {
    isolate();
    for start in NOT_PLAYING {
        let mut clock = frame_clock();
        let mut pb = bring_to(start, &mut clock, false);
        pb.seek(clock.frame_time(), 0.5);
        assert!(approx(pb.t(), 0.5), "{start:?}");
        pb.step(clock.frame_time(), 0.2);
        assert!(approx(pb.t(), 0.7), "{start:?}");
    }
}

#[test]
fn seek_clamps_to_tree() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Paused, &mut clock, false);
    pb.seek(clock.frame_time(), -1.0);
    assert_eq!(pb.t(), 0.0);
    pb.seek(clock.frame_time(), 5.0);
    assert_eq!(pb.t(), DURATION);
}

#[test]
fn step_is_ignored_while_playing() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Playing, &mut clock, false);
    let t = pb.t();
    pb.step(clock.frame_time(), 0.5);
    assert_eq!(pb.t(), t);
}

#[test]
fn restart_moves_to_start() {
    isolate();
    for start in [
        PlaybackState::Playing,
        PlaybackState::Paused,
        PlaybackState::Finished,
    ] {
        let mut clock = frame_clock();
        let mut pb = bring_to(start, &mut clock, false);
        pb.restart(clock.frame_time());
        assert_eq!(pb.t(), 0.0, "{start:?}");
    }
}

#[test]
fn play_from_stopped_starts_at_seeked_time() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = plain_playback(false);
    pb.seek(clock.frame_time(), 0.5);
    pb.play(clock.frame_time());
    advance(&mut pb, &mut clock, 1);
    assert!(approx(pb.t(), 0.5 + DT), "{}", pb.t());
}

#[test]
fn seek_right_after_play_is_honored() {
    isolate();
    for start in [PlaybackState::Stopped, PlaybackState::Paused] {
        let mut clock = frame_clock();
        let mut pb = bring_to(start, &mut clock, false);
        pb.play(clock.frame_time());
        pb.seek(clock.frame_time(), 0.5);
        advance(&mut pb, &mut clock, 1);
        assert!(approx(pb.t(), 0.5 + DT), "{start:?}: {}", pb.t());
    }
}

#[test]
fn seek_while_playing_is_honored() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Playing, &mut clock, false);
    pb.seek(clock.frame_time(), 0.5);
    advance(&mut pb, &mut clock, 1);
    assert!(approx(pb.t(), 0.5 + DT), "{}", pb.t());
}

#[test]
fn restart_right_after_play_is_honored() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Paused, &mut clock, false);
    pb.play(clock.frame_time());
    pb.restart(clock.frame_time());
    advance(&mut pb, &mut clock, 1);
    assert!(approx(pb.t(), DT), "{}", pb.t());
}

#[test]
fn play_after_finished_starts_over() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Finished, &mut clock, false);
    pb.play(clock.frame_time());
    advance(&mut pb, &mut clock, 1);
    assert!(approx(pb.t(), DT), "{}", pb.t());
}

#[test]
fn changing_loop_while_playing_keeps_time() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Playing, &mut clock, false);
    let t = pb.t();
    pb.set_loop(clock.frame_time(), true);
    assert_eq!(pb.state(), PlaybackState::Playing);
    assert!(approx(pb.t(), t), "{} vs {t}", pb.t());
    advance(&mut pb, &mut clock, 20);
    assert_eq!(pb.state(), PlaybackState::Playing);
}

#[test]
fn destroy_returns_to_stopped() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = bring_to(PlaybackState::Playing, &mut clock, false);
    pb.destroy();
    assert_eq!(pb.state(), PlaybackState::Stopped);
}

/// `_shot(speed, events)`: a stroke of 0.3 playback seconds, balls that move for 1.0, and
/// a 0.5 buffer.
fn shot(speed: f64, events: &[(usize, Vec<f64>)]) -> ShotPlayback {
    let events: Vec<(usize, Vec<Event>)> = events
        .iter()
        .map(|(i, times)| (*i, times.iter().map(|t| null_event(*t, false)).collect()))
        .collect();
    let refs: Vec<(usize, &[Event])> = events.iter().map(|(i, e)| (*i, e.as_slice())).collect();
    ShotPlayback::from_parts(ShotTree::new(300, 1300, 0.5), false, speed, &refs)
}

#[test]
fn time_is_simulation_seconds_with_the_strike_at_zero() {
    isolate();
    let pb = shot(2.0, &[]);
    assert!(approx(pb.t(), -0.6));
    assert!(approx(pb.start(), -0.6));
    assert!(approx(pb.duration(), 3.0));
    assert_eq!(pb.speed(), 2.0);
}

#[test]
fn seek_round_trips_in_simulation_seconds() {
    isolate();
    let mut pb = shot(2.0, &[]);
    pb.seek(0.0, 0.0);
    assert!(approx(pb.t(), 0.0));
    pb.seek(0.0, 1.0);
    assert!(approx(pb.t(), 1.0));
    pb.step(0.0, -0.25);
    assert!(approx(pb.t(), 0.75));
    pb.seek(0.0, -5.0);
    assert!(approx(pb.t(), pb.start()));
    pb.seek(0.0, 50.0);
    assert!(approx(pb.t(), pb.duration()));
}

#[test]
fn restart_returns_to_the_start_of_the_stroke() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(2.0, &[]);
    pb.play(clock.frame_time());
    advance(&mut pb, &mut clock, 5);
    pb.restart(clock.frame_time());
    assert!(approx(pb.t(), pb.start()));
}

/// `_record(playback)`: every event, time and system index.
fn record(pb: &mut ShotPlayback) -> HookId {
    pb.add_hook(Box::new(|_| true))
}

/// `_run(playback, advance, frames)`: a frame, then `tick()` of the hooks; the events
/// `(time, system)` that fired.
fn run(pb: &mut ShotPlayback, clock: &mut Clock, frames: usize) -> Vec<(f64, usize)> {
    let mut fired = Vec::new();
    for _ in 0..frames {
        advance(pb, clock, 1);
        fired.extend(pb.tick().into_iter().map(|f| (f.event.time, f.index)));
    }
    fired
}

#[test]
fn hooks_fire_once_per_event_in_time_order() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(1.0, &[(0, vec![0.0, 0.4, 0.9]), (1, vec![0.5])]);
    record(&mut pb);
    pb.play(clock.frame_time());
    let fired = run(&mut pb, &mut clock, 30);
    assert!(pb.finished());
    assert_eq!(fired, [(0.0, 0), (0.4, 0), (0.5, 1), (0.9, 0)]);
}

#[test]
fn hooks_respect_the_filter() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(1.0, &[(0, vec![0.0, 0.4])]);
    pb.add_hook(Box::new(|e| e.time > 0.1));
    pb.play(clock.frame_time());
    let fired = run(&mut pb, &mut clock, 30);
    assert_eq!(fired, [(0.4, 0)]);
}

#[test]
fn hooks_do_not_fire_on_seek_or_step() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(1.0, &[(0, vec![0.0, 0.4, 0.9])]);
    record(&mut pb);
    pb.seek(clock.frame_time(), 0.5);
    assert!(pb.tick().is_empty());
    pb.step(clock.frame_time(), 0.3);
    assert!(pb.tick().is_empty());
    pb.play(clock.frame_time());
    let fired = run(&mut pb, &mut clock, 30);
    assert_eq!(fired, [(0.9, 0)]);
}

#[test]
fn seek_while_playing_skips_the_passed_events() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(1.0, &[(0, vec![0.0, 0.4, 0.9])]);
    record(&mut pb);
    pb.play(clock.frame_time());
    let mut fired = run(&mut pb, &mut clock, 4);
    pb.seek(clock.frame_time(), 0.8);
    fired.extend(run(&mut pb, &mut clock, 30));
    assert_eq!(fired, [(0.0, 0), (0.9, 0)]);
}

#[test]
fn hooks_fire_again_on_each_loop() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(1.0, &[(0, vec![0.0, 0.9])]);
    pb.set_loop(clock.frame_time(), true);
    record(&mut pb);
    pb.play(clock.frame_time());
    let fired = run(&mut pb, &mut clock, 34);
    assert_eq!(fired, [(0.0, 0), (0.9, 0), (0.0, 0), (0.9, 0)]);
}

#[test]
fn hooks_scale_with_playback_speed() {
    isolate();
    let mut clock = frame_clock();
    let mut pb = shot(2.0, &[(0, vec![0.0, 0.4, 1.9])]);
    record(&mut pb);
    pb.play(clock.frame_time());
    let mut fired = run(&mut pb, &mut clock, 6);
    assert_eq!(
        fired.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [0.0, 0.4]
    );
    fired.extend(run(&mut pb, &mut clock, 30));
    assert_eq!(
        fired.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [0.0, 0.4, 1.9]
    );
}

#[test]
fn null_events_are_events() {
    isolate();
    assert_eq!(null_event(0.0, false).event_type, EventType::NONE);
}

// ---------------------------------------------------------------------------
// The stroke of the shot tree
// ---------------------------------------------------------------------------

static SCENE: Mutex<()> = Mutex::new(());

/// An `App` that loads assets like the real one but has no window and no GPU.
fn loader_app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: pooltool::assets::root().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<WinitPlugin>(),
    );
    app.add_plugins((PandaRuntimePlugin, LoaderPlugin))
        .init_asset::<SimplePbrMaterial>()
        .init_resource::<SimplePbrSettings>()
        .init_resource::<MaterialCache>()
        .init_resource::<FontPool>();
    app.finish();
    app.cleanup();
    app
}

#[test]
fn stroke_tracks_match_panda() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    isolate();
    let mut app = loader_app();
    let table = load_table("g11/stroke_tracks.json");
    let mut samples = 0;
    let mut skipped = 0;
    run_table(&table, |case: &Case| -> Check {
        let input = &case.input;
        let out = case.out.as_ref().ok_or("no output")?;
        let world = app.world_mut();
        let render = world.resource::<Global>().render;
        let scene = render.find(world, "scene");
        let scene = if scene.is_empty() {
            render.attach_new_node(world, "scene")
        } else {
            scene
        };
        if scene.find(world, "table").is_empty() {
            scene.attach_new_node(world, "table");
        }
        let mut cue = CueRender::new(&Cue::default());
        cue.render(world).map_err(|e| e.to_string())?;

        // the strokes of the case, one sequence each
        let mut entries = Vec::new();
        for (k, s) in input["strokes"].as_array().unwrap().iter().enumerate() {
            let xs = f64s(&s["xs"]);
            let durations = f64s(&s["durations"]);
            let (y, z) = (f64_of(&s["y"]) as f32, f64_of(&s["z"]) as f32);
            let stick = cue.get_node("cue_stick").unwrap();
            stick.set_pos(world, Vec3::new(xs[0] as f32, y, z));
            let mut times = vec![0.0];
            for d in &durations {
                times.push(times.last().unwrap() + d);
            }
            let sequence = cue
                .get_stroke_sequence(world, &StrokeRecording::new(xs.clone(), times))
                .map_err(|e| e.to_string())?;
            let start = [xs[0] as f32, y, z];
            if sequence.is_empty() != durations.is_empty() {
                return Err(format!("case {}: a stroke of lerps", input["case"]));
            }
            entries.push(StrokeEntry {
                system: k,
                track: Box::new(CueStroke { sequence, start }),
            });
        }
        let expected_durations = f64s(&input["durations"]);
        for (entry, d) in entries.iter().zip(&expected_durations) {
            if entry.track.duration_ticks() != to_ticks(*d) {
                return Err(format!(
                    "stroke duration {} vs {d}",
                    entry.track.duration_ticks()
                ));
            }
        }
        let tree = ShotTree::from_tracks(Vec::new(), entries, 0.0);
        if (tree.duration() - f64_of(&out["duration"])).abs() > 1e-12 {
            return Err(format!(
                "duration {} vs {}",
                tree.duration(),
                out["duration"]
            ));
        }
        for sample in out["samples"].as_array().unwrap() {
            let t = f64_of(&sample["t"]);
            let hidden = sample["hidden"].as_array().unwrap();
            let x = f64s(&sample["x"]);
            for (k, (_, got)) in tree.stroke_samples(t).into_iter().enumerate() {
                let shown = !hidden[k].as_bool().unwrap();
                if got.shown != shown {
                    return Err(format!(
                        "case {} mode {} t {t} stroke {k}: shown {} vs {shown}",
                        input["case"], input["mode"], got.shown
                    ));
                }
                // a stroke whose lerps all round to no time at all: from the finished
                // state Panda leaves a stick that was set to its start where it is when the
                // tree is set to time zero; the port puts it at the end of the stroke
                if tree.strokes[k].track.duration_ticks() == 0 && got.pos.is_some() {
                    skipped += 1;
                    continue;
                }
                if let Some(pos) = got.pos
                    && !Tol::GuiF32.accepts(f64::from(pos[0]), x[k])
                {
                    return Err(format!(
                        "case {} mode {} t {t} stroke {k}: x {} vs {}",
                        input["case"], input["mode"], pos[0], x[k]
                    ));
                }
                samples += 1;
            }
        }
        for entry in &tree.strokes {
            let _ = entry;
        }
        // the sticks are in the table node of the one scene: clean up for the next case
        cue.remove_nodes(world);
        Ok(())
    });
    assert!(samples > 5000, "{samples} samples, {skipped} skipped");
    assert!(skipped < 200, "{skipped} skipped");
}

// ---------------------------------------------------------------------------
// The scene
// ---------------------------------------------------------------------------

fn load_system(name: &str) -> System {
    isolate();
    System::load(pooltool::testkit::fixtures::path(&format!(
        "g11/scene_systems/{name}.msgpack"
    )))
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

const NO_ENVIRONMENT: [SceneComponents; 3] = [
    SceneComponents::Table,
    SceneComponents::Balls,
    SceneComponents::Cue,
];

/// An application with a scene of the systems `group` of the oracle (`create_scene`
/// without the camera) and a clock of 0.1 s per frame.
struct Harness {
    app: App,
    scene: SceneController,
}

impl Harness {
    fn new(group: &str, components: Option<&[SceneComponents]>) -> Self {
        let mut app = loader_app();
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            clock.set_mode(ClockMode::NonRealTime);
            clock.set_dt(0.1);
        }
        let mut multisystem = MultiSystem::new();
        for i in 0.. {
            let path = pooltool::testkit::fixtures::path(&format!(
                "g11/scene_systems/{group}_{i}.msgpack"
            ));
            if !path.exists() {
                break;
            }
            multisystem.append(load_system(&format!("{group}_{i}")));
        }
        assert!(!multisystem.is_empty(), "no systems for {group}");
        let mut scene = SceneController::new(multisystem, Settings::default());
        let world = app.world_mut();
        let render = world.resource::<Global>().render;
        render.attach_new_node(world, "scene");
        scene
            .attach_system(scene.multisystem.active_index.unwrap() as usize)
            .unwrap();
        let mut ctx = Ctx::new(world);
        scene.buildup(&mut ctx, components).unwrap();
        Self { app, scene }
    }

    fn ctx(&mut self) -> (Ctx<'_>, &mut SceneController) {
        (Ctx::new(self.app.world_mut()), &mut self.scene)
    }

    fn alpha(&mut self, ball: &str) -> f64 {
        let world = self.app.world_mut();
        let node = self.scene.balls()[ball].get_node("pos").unwrap();
        f64::from(node.get_color_scale(world).w)
    }

    fn run(&mut self, op: &[Value]) -> Result<(), String> {
        let name = str_of(&op[0]);
        let crossing = self
            .scene
            .systems
            .get(&self.scene.active)
            .and_then(|s| s.balls.get("cue"))
            .and_then(|b| b.left_table_at);
        let (mut ctx, scene) = self.ctx();
        let e = |e: RenderError| format!("{name}: {e}");
        match name {
            "build" => scene
                .build_shot_animation(&mut ctx, op[1].as_bool().unwrap(), f64_of(&op[2]))
                .map_err(e),
            "seek" => {
                let t = match &op[1] {
                    Value::String(s) => match s.as_str() {
                        "crossing+fade_start/2" => crossing.unwrap() + FADE_START / 2.0,
                        "crossing+(fade_start+tail)/2" => {
                            crossing.unwrap() + (FADE_START + TAIL_DURATION) / 2.0
                        }
                        "crossing+tail-0.1" => crossing.unwrap() + TAIL_DURATION - 0.1,
                        "crossing+0.3" => crossing.unwrap() + 0.3,
                        "end" => scene.playback.as_ref().unwrap().duration(),
                        other => return Err(format!("unknown time {other}")),
                    },
                    v => f64_of(v),
                };
                scene.seek(&mut ctx, t).map_err(e)
            }
            "play" => scene.play(&mut ctx).map_err(e),
            "pause" => scene.pause(&mut ctx).map_err(e),
            "resume" => scene.resume(&mut ctx).map_err(e),
            "stop" => scene.stop(&mut ctx).map_err(e),
            "restart" => scene.restart(&mut ctx).map_err(e),
            "step" => scene.step(&mut ctx, f64_of(&op[1])).map_err(e),
            "loop" => scene
                .set_loop(&mut ctx, op[1].as_bool().unwrap())
                .map_err(e),
            "advance" => {
                for _ in 0..i64_of(&op[1]) {
                    ctx.clock().tick();
                    scene.step_frame(&mut ctx).map_err(e)?;
                }
                Ok(())
            }
            "record_stroke" => {
                scene.record_stroke(StrokeRecording::new(f64s(&op[1]), f64s(&op[2])));
                Ok(())
            }
            "switch_to_shot" => scene
                .switch_to_shot(&mut ctx, i64_of(&op[1]) as isize)
                .map_err(e),
            "switch_rendered_system" => scene
                .switch_rendered_system(&mut ctx, i64_of(&op[1]) as isize)
                .map_err(e),
            "enter_parallel" => scene.enter_parallel_mode(&mut ctx).map_err(e),
            "exit_parallel" => scene.exit_parallel_mode(&mut ctx).map_err(e),
            "change_speed" => scene.change_speed(&mut ctx, f64_of(&op[1])).map_err(e),
            "rebuild" => scene.rebuild_animation(&mut ctx).map_err(e),
            "set_alpha" => scene
                .systems
                .get_mut(&(i64_of(&op[1]) as usize))
                .unwrap()
                .balls
                .get_mut(str_of(&op[2]))
                .unwrap()
                .set_alpha(ctx.world(), f64_of(&op[3]))
                .map_err(e),
            other => Err(format!("unknown op {other}")),
        }
    }

    /// The state the oracle recorded after a step, against the scene's.
    fn check(&mut self, expected: &Value, what: &str) -> Result<(), String> {
        let close = |actual: f64, expected: f64, field: &str| -> Result<(), String> {
            if Tol::GuiF32.accepts(actual, expected) {
                Ok(())
            } else {
                Err(format!("{what}: {field}: {actual} vs {expected}"))
            }
        };
        let same = |actual: &[f64], expected: &[f64], field: &str| -> Result<(), String> {
            for (k, (a, b)) in actual.iter().zip(expected).enumerate() {
                close(*a, *b, &format!("{field}[{k}]"))?;
            }
            Ok(())
        };
        let eq = |actual: String, expected: String, field: &str| -> Result<(), String> {
            if actual == expected {
                Ok(())
            } else {
                Err(format!("{what}: {field}: {actual} vs {expected}"))
            }
        };
        let scene = &self.scene;
        eq(
            scene.active.to_string(),
            expected["active"].to_string(),
            "active",
        )?;
        eq(
            format!("{:?}", scene.systems.keys().copied().collect::<Vec<_>>()),
            format!(
                "{:?}",
                expected["systems_rendered"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as usize)
                    .collect::<Vec<_>>()
            ),
            "systems rendered",
        )?;
        eq(
            scene.is_parallel_mode().to_string(),
            expected["parallel"].to_string(),
            "parallel",
        )?;
        close(scene.playback_speed, f64_of(&expected["speed"]), "speed")?;
        eq(
            format!("{:?}", scene.multisystem.active_index),
            format!("Some({})", expected["multisystem_active"]),
            "multisystem active",
        )?;
        match (&scene.playback, &expected["playback"]) {
            (None, Value::Null) => {}
            (Some(pb), e) if !e.is_null() => {
                close(pb.t(), f64_of(&e["t"]), "t")?;
                close(pb.duration(), f64_of(&e["duration"]), "duration")?;
                close(pb.start(), f64_of(&e["start"]), "start")?;
                close(pb.speed(), f64_of(&e["speed"]), "playback speed")?;
                eq(
                    pb.state().value().into(),
                    str_of(&e["state"]).into(),
                    "state",
                )?;
                eq(pb.loop_().to_string(), e["loop"].to_string(), "loop")?;
            }
            (got, e) => return Err(format!("{what}: playback {got:?} vs {e}")),
        }

        let world = self.app.world();
        let rendered = expected["rendered"].as_object().unwrap();
        for (idx, expected_system) in rendered {
            let system = &scene.systems[&idx.parse::<usize>().unwrap()];
            for (ball_id, b) in expected_system["balls"].as_object().unwrap() {
                let ball = &system.balls[ball_id];
                let (pos, shadow) = (
                    ball.get_node("pos").unwrap(),
                    ball.get_node("shadow").unwrap(),
                );
                let p = pos.get_pos(world);
                same(
                    &[p.x, p.y, p.z].map(f64::from),
                    &f64s(&b["pos"]),
                    &format!("system {idx} ball {ball_id} pos"),
                )?;
                // the intervals leave quaternions that are not of unit length, which the node
                // stores normalized (the pose is the same, `objects::ball::render::set_quat`)
                let q = get_quat(world, pos).map(f64::from);
                let want = f64s(&b["quat"]);
                let norm = want.iter().map(|x| x * x).sum::<f64>().sqrt();
                let want: Vec<f64> = want.iter().map(|x| x / norm).collect();
                let sign = if q.iter().zip(&want).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                same(
                    &q.map(|x| x * sign),
                    &want,
                    &format!("system {idx} ball {ball_id} quat"),
                )?;
                close(
                    f64::from(pos.get_color_scale(world).w),
                    f64_of(&b["alpha"]),
                    &format!("system {idx} ball {ball_id} alpha"),
                )?;
                eq(
                    pos.is_hidden(world).to_string(),
                    b["hidden"].to_string(),
                    &format!("system {idx} ball {ball_id} hidden"),
                )?;
                let s = shadow.get_pos(world);
                same(
                    &[s.x, s.y, s.z].map(f64::from),
                    &f64s(&b["shadow_pos"]),
                    &format!("system {idx} ball {ball_id} shadow"),
                )?;
                eq(
                    shadow.is_hidden(world).to_string(),
                    b["shadow_hidden"].to_string(),
                    &format!("system {idx} ball {ball_id} shadow hidden"),
                )?;
            }
            let stick = system.cue.get_node("cue_stick").unwrap();
            eq(
                stick.is_hidden(world).to_string(),
                expected_system["stick_hidden"].to_string(),
                &format!("system {idx} stick hidden"),
            )?;
            let p = stick.get_pos(world);
            same(
                &[p.x, p.y, p.z].map(f64::from),
                &f64s(&expected_system["stick_pos"]),
                &format!("system {idx} stick pos"),
            )?;
            eq(
                system
                    .cue
                    .get_node("cue_stick_model")
                    .unwrap()
                    .is_hidden(world)
                    .to_string(),
                expected_system["model_hidden"].to_string(),
                &format!("system {idx} model hidden"),
            )?;
            if let Ok(focus) = system.cue.get_node("cue_stick_focus") {
                let p = focus.get_pos(world);
                same(
                    &[p.x, p.y, p.z].map(f64::from),
                    &f64s(&expected_system["focus_pos"]),
                    &format!("system {idx} focus pos"),
                )?;
                let hpr = focus.get_hpr(world);
                let want = f64s(&expected_system["focus_hpr"]);
                for (k, (a, b)) in [hpr.x, hpr.y, hpr.z].iter().zip(&want).enumerate() {
                    let d = (f64::from(*a) - b).rem_euclid(360.0);
                    if d.min(360.0 - d) > 1e-3 {
                        return Err(format!("{what}: system {idx} focus hpr[{k}]: {a} vs {b}"));
                    }
                }
            } else if !expected_system["focus_pos"].is_null() {
                return Err(format!("{what}: system {idx} has no focus node"));
            }
        }
        Ok(())
    }
}

#[test]
fn scene_matches_the_oracle() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let table = load_table("g11/scene.json");
    let mut steps = 0;
    run_table(&table, |case: &Case| -> Check {
        let name = str_of(&case.input["name"]);
        let out = case.out.as_ref().ok_or("no output")?;
        let mut h = Harness::new(str_of(&case.input["systems"]), Some(&NO_ENVIRONMENT));
        for (k, step) in out["steps"].as_array().unwrap().iter().enumerate() {
            let op = step["op"].as_array().unwrap();
            let what = format!("{name} step {k} {}", step["op"]);
            h.run(op).map_err(|e| format!("{what}: {e}"))?;
            h.check(&step["after"], &what)?;
            steps += 1;
        }
        Ok(())
    });
    assert!(steps > 90, "{steps} steps");
}

// ---------------------------------------------------------------------------
// tests/ani/test_off_table_render.py
// ---------------------------------------------------------------------------

fn flyaway() -> Harness {
    Harness::new("flyaway", Some(&NO_ENVIRONMENT))
}

fn build_without_stroke(h: &mut Harness) -> f64 {
    let (mut ctx, scene) = h.ctx();
    scene.build_shot_animation(&mut ctx, false, 0.0).unwrap();
    scene.balls()["cue"]
        .left_table_at
        .expect("the ball left the table")
}

fn seek(h: &mut Harness, t: f64) {
    let (mut ctx, scene) = h.ctx();
    scene.seek(&mut ctx, t).unwrap();
}

#[test]
fn playback_runs_to_the_end_of_the_tail() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = flyaway();
    let crossing = build_without_stroke(&mut h);
    let last = h
        .scene
        .multisystem
        .active()
        .unwrap()
        .events
        .last()
        .unwrap()
        .time;
    assert_eq!(last, crossing);
    let duration = h.scene.playback.as_ref().unwrap().duration();
    assert!(
        (duration - (crossing + TAIL_DURATION)).abs() <= 0.02,
        "{duration}"
    );
}

#[test]
fn ball_fades_after_leaving_and_reappears_on_rewind() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = flyaway();
    let crossing = build_without_stroke(&mut h);

    seek(&mut h, crossing + FADE_START / 2.0);
    assert_eq!(h.alpha("cue"), 1.0);

    seek(&mut h, crossing + (FADE_START + TAIL_DURATION) / 2.0);
    let alpha = h.alpha("cue");
    assert!(0.0 < alpha && alpha < 1.0, "{alpha}");

    let end = h.scene.playback.as_ref().unwrap().duration();
    seek(&mut h, end);
    assert_eq!(h.alpha("cue"), 0.0);

    seek(&mut h, 0.0);
    assert_eq!(h.alpha("cue"), 1.0);
}

#[test]
fn looping_playback_comes_back_at_full_opacity() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = flyaway();
    build_without_stroke(&mut h);
    {
        let (mut ctx, scene) = h.ctx();
        scene.set_loop(&mut ctx, true).unwrap();
        scene.play(&mut ctx).unwrap();
    }
    let duration = h.scene.playback.as_ref().unwrap().duration();
    let mut lowest_alpha = 1.0_f64;
    let mut last_t = h.scene.playback.as_ref().unwrap().t();
    let mut wrapped = false;
    for _ in 0..(2.0 * duration / 0.1) as usize {
        {
            let (mut ctx, scene) = h.ctx();
            ctx.clock().tick();
            scene.step_frame(&mut ctx).unwrap();
        }
        let t = h.scene.playback.as_ref().unwrap().t();
        if t < last_t {
            wrapped = true;
            break;
        }
        last_t = t;
        lowest_alpha = lowest_alpha.min(h.alpha("cue"));
    }
    assert!(wrapped, "Playback never wrapped");
    assert!(lowest_alpha < 0.5, "{lowest_alpha}");
    assert!(h.scene.playback.as_ref().unwrap().t() < FADE_START);
    assert_eq!(h.alpha("cue"), 1.0);
}

#[test]
fn fade_scales_a_dimmed_ball() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = flyaway();
    {
        let (mut ctx, scene) = h.ctx();
        scene
            .system_mut()
            .balls
            .get_mut("cue")
            .unwrap()
            .set_alpha(ctx.world(), PARALLEL_INACTIVE_ALPHA)
            .unwrap();
    }
    let crossing = build_without_stroke(&mut h);

    seek(&mut h, crossing + FADE_START / 2.0);
    assert!((h.alpha("cue") - PARALLEL_INACTIVE_ALPHA).abs() <= 1e-3);

    seek(&mut h, crossing + (FADE_START + TAIL_DURATION) / 2.0);
    assert!((h.alpha("cue") - PARALLEL_INACTIVE_ALPHA / 2.0).abs() <= 0.05);
}

#[test]
fn ball_that_starts_off_the_table_is_hidden() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = flyaway();
    {
        // `finished = multisystem.active; next_shot = finished.copy(); next_shot.reset_history()`
        let mut next_shot = h.scene.multisystem.active().unwrap().copy().unwrap();
        next_shot.reset_history();
        assert_eq!(next_shot.balls["cue"].state.s, c::OFF_TABLE);
        h.scene.multisystem.append(next_shot);
        let (mut ctx, scene) = h.ctx();
        let max_index = scene.multisystem.max_index();
        scene.switch_rendered_system(&mut ctx, max_index).unwrap();
    }
    let world = h.app.world();
    let cue = &h.scene.balls()["cue"];
    assert!(cue.get_node("pos").unwrap().is_hidden(world));
    assert!(cue.get_node("shadow").unwrap().is_hidden(world));
}

// ---------------------------------------------------------------------------
// The scene's own behavior
// ---------------------------------------------------------------------------

#[test]
fn switch_to_shot_updates_the_hud_cue() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new("example", Some(&NO_ENVIRONMENT));
    let (mut ctx, scene) = h.ctx();
    // Without a HUD, or with one that is not initialized, nothing happens
    scene.switch_to_shot(&mut ctx, 1).unwrap();
    Hud::install(&mut ctx);
    scene.switch_to_shot(&mut ctx, 0).unwrap();
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.init(ctx, None).unwrap());

    let powers: Vec<f64> = (0..2)
        .map(|i| scene.multisystem.multisystem[i].cue.V0)
        .collect();
    assert_ne!(powers[0], powers[1]);
    for shot in [1_usize, 0, 1] {
        scene.switch_to_shot(&mut ctx, shot as isize).unwrap();
        let text = ctx
            .slot_scope::<Hud, _>(|ctx, hud| {
                hud.elements
                    .as_ref()
                    .unwrap()
                    .power
                    .text
                    .get_text(ctx.world())
            })
            .unwrap();
        assert_eq!(text, format!("{:.2} m/s", powers[shot]));
    }
}

#[test]
fn scene_tasks_tick_the_playback_and_resume_a_rebuilt_one() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new("example", Some(&NO_ENVIRONMENT));
    {
        let (mut ctx, scene) = h.ctx();
        scene.build_shot_animation(&mut ctx, true, 0.0).unwrap();
        scene.play(&mut ctx).unwrap();
        assert!(tasks::has(&mut ctx, TICK_TASK));
        assert!(tasks::has(&mut ctx, IVAL_TASK));
    }
    // the scene lives in its slot while the frames run
    let scene = std::mem::replace(
        &mut h.scene,
        SceneController::new(MultiSystem::new(), Settings::default()),
    );
    h.app.world_mut().resource_mut::<Global>().register(scene);
    for _ in 0..3 {
        h.app.update();
    }
    let state = |app: &mut App| -> (PlaybackState, f64) {
        let global = app.world().resource::<Global>();
        let pb = global
            .get::<SceneController>()
            .unwrap()
            .playback
            .as_ref()
            .unwrap();
        (pb.state(), pb.t())
    };
    let (s, t) = state(&mut h.app);
    assert_eq!(s, PlaybackState::Playing);
    assert!(t > 0.0, "the ivalLoop task stepped the tree: {t}");

    // a speed change while playing rebuilds paused; the next frame resumes it
    {
        let mut ctx = Ctx::new(h.app.world_mut());
        ctx.slot_scope::<SceneController, _>(|ctx, scene| scene.change_speed(ctx, 2.0).unwrap())
            .unwrap();
    }
    let (s, _) = state(&mut h.app);
    assert_eq!(s, PlaybackState::Paused);
    h.app.update();
    h.app.update();
    let (s, _) = state(&mut h.app);
    assert_eq!(s, PlaybackState::Playing);

    // teardown removes the tasks and the nodes
    let mut ctx = Ctx::new(h.app.world_mut());
    ctx.slot_scope::<SceneController, _>(|ctx, scene| scene.teardown(ctx, None))
        .unwrap();
    assert!(!tasks::has(&mut ctx, TICK_TASK));
    assert!(!tasks::has(&mut ctx, IVAL_TASK));
}

#[test]
fn hooks_fire_for_the_events_the_playback_passes() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new("example", Some(&NO_ENVIRONMENT));
    let fired: Arc<Mutex<Vec<(f64, usize)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&fired);
    let (mut ctx, scene) = h.ctx();
    assert!(
        scene
            .add_hook(Box::new(|_| true), Box::new(|_, _, _| {}))
            .is_none()
    );
    scene.build_shot_animation(&mut ctx, false, 0.0).unwrap();
    let id = scene.add_hook(
        Box::new(|e| e.event_type == EventType::BALL_BALL),
        Box::new(move |_, e, index| sink.lock().unwrap().push((e.time, index))),
    );
    assert!(id.is_some());
    scene.play(&mut ctx).unwrap();
    for _ in 0..30 {
        ctx.clock().tick();
        scene.step_frame(&mut ctx).unwrap();
        scene.tick(&mut ctx);
    }
    let expected: Vec<f64> = scene.multisystem.multisystem[0]
        .events
        .iter()
        .filter(|e| e.event_type == EventType::BALL_BALL)
        .map(|e| e.time)
        .collect();
    let got = fired.lock().unwrap().clone();
    assert!(!got.is_empty());
    assert!(got.iter().all(|(_, i)| *i == 0));
    let times: Vec<f64> = got.iter().map(|(t, _)| *t).collect();
    let passed = scene.playback.as_ref().unwrap().t();
    assert_eq!(
        times,
        expected
            .into_iter()
            .filter(|t| *t <= passed)
            .collect::<Vec<_>>()
    );
}

#[test]
fn buildup_and_teardown_of_every_component() {
    isolate();
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new("example", None);
    assert!(h.scene.environment.room_loaded && h.scene.environment.floor_loaded);
    assert!(h.scene.environment.lights_loaded);
    assert!(h.scene.table().rendered());
    assert!(h.scene.cue().rendered());
    assert!(h.scene.balls().values().all(|b| b.rendered()));
    let (mut ctx, scene) = h.ctx();
    scene.teardown(&mut ctx, None);
    assert!(!scene.environment.room_loaded && !scene.environment.lights_loaded);
    assert!(!scene.table().rendered());
    assert!(!scene.cue().rendered());
    assert!(scene.balls().values().all(|b| !b.rendered()));
    assert_eq!(
        SceneComponents::ALL.map(SceneComponents::value),
        ["table", "cue", "balls", "environment"]
    );
}
