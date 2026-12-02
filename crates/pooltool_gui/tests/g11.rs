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
//! The tests that need the scene (the cue render of G10, the HUD of G08) are ignored
//! with the reason `prework: needs <ID>`; the real package fills them in.

use pooltool::constants as c;
use pooltool::events::datatypes::Event;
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
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{
    Case, Value, f64_of, f64s, i64_of, load_table, mat3, run_table, str_of, vec3,
};
use pooltool::testkit::tol::{Tol, check_slice};
use pooltool_gui::off_table::{self, _tail, FADE_START, TAIL_DURATION};
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::playback::{
    IntervalState, PlaybackState, ShotPlayback, ShotTree, TreeClock, to_ticks,
};
use pooltool_gui::system::render::SystemRender;
use pooltool_gui::table_box::TableBox;

type Check = Result<(), String>;

fn isolate() {
    pooltool::testkit::isolate_config();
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
// Needs the scene (G10: cue render; G08: HUD)
// ---------------------------------------------------------------------------

// PREWORK(G11): the five tests of `tests/ani/test_off_table_render.py` run on a
// `SceneController` with a rendered cue (`flyaway_scene`): `SystemRender::pose_cue`
// and the stroke tracks need G10's `CueRender`.

#[test]
#[ignore = "prework: needs G10"]
fn playback_runs_to_the_end_of_the_tail() {
    // build_shot_animation(animate_stroke=False); playback.duration == crossing + TAIL_DURATION (abs 0.02)
    todo!("port of test_playback_runs_to_the_end_of_the_tail")
}

#[test]
#[ignore = "prework: needs G10"]
fn ball_fades_after_leaving_and_reappears_on_rewind() {
    // alpha 1.0 at crossing + FADE_START / 2, in (0, 1) at the middle of the fade, 0.0 at the
    // end, 1.0 again after seek(0)
    todo!("port of test_ball_fades_after_leaving_and_reappears_on_rewind")
}

#[test]
#[ignore = "prework: needs G10"]
fn looping_playback_comes_back_at_full_opacity() {
    todo!("port of test_looping_playback_comes_back_at_full_opacity")
}

#[test]
#[ignore = "prework: needs G10"]
fn fade_scales_a_dimmed_ball() {
    todo!("port of test_fade_scales_a_dimmed_ball")
}

#[test]
#[ignore = "prework: needs G10"]
fn ball_that_starts_off_the_table_is_hidden() {
    todo!("port of test_ball_that_starts_off_the_table_is_hidden")
}

#[test]
#[ignore = "prework: needs G08"]
fn switch_to_shot_updates_the_hud_cue() {
    // `switch_to_shot` calls `hud.update_cue(system_cue, ball)`
    todo!("needs the HUD of G08")
}
