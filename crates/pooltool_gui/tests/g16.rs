//! Package G16: game, viewer, entry point (`ani/animate.py`, `interact.py`, `main.py`).
//!
//! The tests run the real [`Game`], [`ShotViewer`] and [`FrameStepper`] headless: the
//! Bevy app has the asset, loader and Panda runtime plugins but no window and no GPU
//! (as in `tests/g15.rs`), and every test holds one lock because the scene shares the
//! world's nodes and `Global.game` is a thread-local.
//!
//! * Set-up of the interface, the window task, the creation of the game, `enter_game`,
//!   `close_scene`, the viewer and the frame stepper.
//! * `tests/ani/test_modes.py` with `conftest.py`, case by case (the `scene` fixture is
//!   [`scene_rig`], the `advance` fixture is [`Rig::advance`]).
//!
//! The O03 traces of the whole game flow are replayed in `tests/g16_traces.rs`.

#[path = "g16/common.rs"]
mod common;

use bevy::prelude::*;
use common::{Rig, gameplay, simulated_example};
use pooltool::game::datatypes::GameType;
use pooltool::objects::table::collection::TableName;
use pooltool::system::MultiSystem;
use pooltool_gui::action::Action;
use pooltool_gui::animate::{
    DEFAULT_FBF_CONFIG, FRAME_STEPPER_CLOCK_FPS, FrameStepper, Game, Interface, ShowBaseConfig,
    attach_ruleset, attach_system, create_system_from, detach_ruleset, frame_count, has_game,
    with_game, with_multisystem,
};
use pooltool_gui::camera::Camera;
use pooltool_gui::collision::CueAvoid;
use pooltool_gui::hud::Hud;
use pooltool_gui::modes::datatypes::{
    AimEnter, Mode, ModeArgs, change_mode, end_mode, get_keymap, with_mgr, with_mode,
};
use pooltool_gui::modes::shot::{ShotEnter, ShotExit, ShotExitKey, ShotMode};
use pooltool_gui::objects::cue::render::StrokeRecording;
use pooltool_gui::objects::datatypes::Render;
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::playback::PlaybackState;
use pooltool_gui::scene::SceneController;

// ---------------------------------------------------------------------------
// Interface
// ---------------------------------------------------------------------------

#[test]
fn interface_sets_up_like_python() {
    let mut rig = Rig::new(1.0 / 45.0);
    // (not `rig.interface()`: that pins the clock to non-real time again)
    let interface = Interface::new(&mut rig.ctx(), ShowBaseConfig::default()).unwrap();

    // `Global.clock.setMode(MLimited)`, `setFrameRate(settings.graphics.fps)`.
    {
        let mut ctx = rig.ctx();
        let clock = ctx.clock();
        assert_eq!(clock.mode(), ClockMode::Limited);
        assert_eq!(clock.frame_rate(), 45.0);
    }
    // `mouse.init()` (a graphics window), `cam.init()`.
    assert!(rig.global().mouse.initialized);
    assert!(rig.global().get::<Camera>().is_some());
    // The singletons of the imports: `visual`, `hud`, `cue_avoid`.
    assert!(rig.global().get::<SceneController>().is_some());
    assert!(rig.global().get::<Hud>().is_some());
    assert!(rig.global().get::<CueAvoid>().is_some());
    // The mode manager has every mode.
    let modes = with_mgr(&mut rig.ctx(), |m| {
        pooltool_gui::animate::all_modes_of_the_game()
            .iter()
            .all(|(mode, _)| m.has_mode(*mode))
    });
    assert!(modes);
    assert_eq!(rig.mode(), None);
    // The tasks and the mode independent events.
    assert!(rig.has_task("increment_frame"));
    assert!(!rig.has_task("monitor"));
    for event in ["window-event", "close-scene", "toggle-help"] {
        assert!(rig.accepts(event), "{event}");
    }
    assert!(!rig.accepts("stop"));
    assert_eq!(interface.frame(), 0);
}

#[test]
fn interface_counts_frames() {
    let mut rig = Rig::new(1.0 / 45.0);
    let interface = rig.interface(ShowBaseConfig::default());
    rig.frames(5);
    assert_eq!(interface.frame(), 5);
}

#[test]
fn monitor_task_only_when_asked_and_not_before_a_mode() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.interface(ShowBaseConfig::default().with_monitor(true));
    assert!(rig.has_task("monitor"));
    // No mode yet (`Global.mode_mgr.mode is None`): the task returns at once, and
    // keeps running.
    rig.frames(1);
    assert!(rig.has_task("monitor"));
}

#[test]
fn offscreen_interface_does_not_initialize_the_mouse() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.interface(DEFAULT_FBF_CONFIG);
    assert!(!rig.global().mouse.initialized);
}

#[test]
fn window_event_holds_the_aspect_ratio() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.interface(ShowBaseConfig::default());
    rig.app
        .world_mut()
        .resource_mut::<pooltool_gui::globals::Global>()
        .win
        .set_size_from_system(1000, 1000);
    rig.throw("window-event");
    rig.frames(1);
    // Same area at the ratio 1.6: the 1000 x 1000 window becomes 1264 x 790.
    assert_eq!(rig.size(), (1264, 790));
}

#[test]
fn window_event_within_five_percent_changes_nothing() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.interface(ShowBaseConfig::default());
    rig.throw("window-event");
    rig.frames(1);
    assert_eq!(rig.size(), (1400, 875));
}

#[test]
fn window_event_without_focus_enters_purgatory_except_in_menu_and_purgatory() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    assert_eq!(rig.mode(), Some(Mode::menu));
    rig.app
        .world_mut()
        .resource_mut::<pooltool_gui::globals::Global>()
        .win
        .foreground = false;
    rig.throw("window-event");
    rig.frames(1);
    assert_eq!(rig.mode(), Some(Mode::menu), "the menu is left alone");

    rig.throw("n");
    rig.frames(2);
    assert_eq!(rig.mode(), Some(Mode::aim));
    rig.throw("window-event");
    rig.frames(1);
    assert_eq!(rig.mode(), Some(Mode::purgatory));
    // A second event does not change the mode again.
    rig.throw("window-event");
    rig.frames(1);
    assert_eq!(rig.mode(), Some(Mode::purgatory));
    assert_eq!(rig.last_mode(), Some(Mode::aim));
}

// ---------------------------------------------------------------------------
// Game: the system
// ---------------------------------------------------------------------------

#[test]
fn create_system_for_every_game_type() {
    pooltool::testkit::isolate_config();
    let games = [
        (GameType::EIGHTBALL, TableName::SEVEN_FOOT_SHOWOOD),
        (GameType::NINEBALL, TableName::SEVEN_FOOT_SHOWOOD),
        (GameType::THREECUSHION, TableName::BILLIARD_WIP),
        (GameType::SNOOKER, TableName::SNOOKER_GENERIC),
        (GameType::SUMTOTHREE, TableName::SUMTOTHREE_WIP),
    ];
    for (game_type, table_name) in games {
        for enforce_rules in [false, true] {
            let config = gameplay(game_type, table_name, enforce_rules);
            let (game, shot) = create_system_from(&config)
                .unwrap_or_else(|e| panic!("{game_type:?} {enforce_rules}: {e}"));
            let names: Vec<&str> = game
                .base()
                .players
                .iter()
                .map(|p| p.name.as_str())
                .collect();
            assert_eq!(names, ["Player 1", "Player 2"]);
            assert!(!shot.balls.is_empty());
            // The cue ball is one the first shot allows.
            assert!(shot.balls.contains_key(&shot.cue.cue_ball_id));
            assert!(game.base().shot_constraints.cueball(&shot.balls).is_ok());
        }
    }
}

#[test]
fn ruleless_mode_without_enforced_rules() {
    pooltool::testkit::isolate_config();
    let config = gameplay(GameType::EIGHTBALL, TableName::SEVEN_FOOT_SHOWOOD, false);
    let (game, shot) = create_system_from(&config).unwrap();
    // Ruleless mode: the cue ball is the one called "cue".
    assert_eq!(shot.cue.cue_ball_id, "cue");
    assert_eq!(game.base().turn_number, 0);
}

#[test]
fn attached_ruleset_is_the_global_game() {
    let _rig = Rig::new(1.0 / 45.0);
    assert!(!has_game());
    let (game, _) = create_system_from(&gameplay(
        GameType::NINEBALL,
        TableName::SEVEN_FOOT_SHOWOOD,
        false,
    ))
    .unwrap();
    attach_ruleset(game);
    assert!(has_game());
    assert_eq!(with_game(|g| g.map(|g| g.base().players.len())), Some(2));
    assert!(detach_ruleset().is_some());
    assert!(!has_game());
}

// ---------------------------------------------------------------------------
// Game: entering a game, the scene
// ---------------------------------------------------------------------------

#[test]
fn game_starts_in_the_menu_and_listens_for_enter_game() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    assert!(rig.accepts("enter-game"));
    assert_eq!(rig.mode(), Some(Mode::menu));
    assert!(!has_game());
    // The baseline: the events that stay when a mode ends.
    let baseline = with_mgr(&mut rig.ctx(), |m| m.baseline_events().to_vec());
    for event in ["close-scene", "enter-game", "toggle-help", "window-event"] {
        assert!(baseline.iter().any(|e| e == event), "{event}");
    }
}

#[test]
fn enter_game_creates_the_game_the_scene_and_the_aim_mode() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();

    // `Global.game` is None, so `_create_system()` runs.
    Game::enter_game(&mut rig.ctx()).unwrap();
    assert!(has_game());
    assert_eq!(rig.mode(), Some(Mode::aim));
    assert_eq!(rig.last_mode(), Some(Mode::menu));

    // `render.attachNewNode("scene")`
    assert!(
        !rig.global()
            .render
            .find(rig.app.world(), "scene")
            .is_empty()
    );
    // `cam.fixate(pos=(w/2, l/2, R), node=table)`; the aim mode then moves the
    // fixation to the cue ball (trace `shot_cycle`, frame 2: `camera.fix_pos` is the
    // cue ball's position).
    let cam = rig.global().get::<Camera>().unwrap();
    assert!(cam.fixated);
    assert_eq!(rig.scene(|s| s.multisystem.len()), 1);
    let (cue_ball, balls) = rig.scene(|s| {
        let system = s.multisystem.active().unwrap();
        (
            system.balls[&system.cue.cue_ball_id].state.rvw[0],
            system.balls.len(),
        )
    });
    assert!(balls > 0);
    let pos = cam.fixation.get_pos(rig.app.world());
    assert!((f64::from(pos.x) - cue_ball[0]).abs() < 1e-5);
    assert!((f64::from(pos.y) - cue_ball[1]).abs() < 1e-5);
    // The HUD is up (`settings.graphics.hud`), the aim mode shows the cue.
    assert!(rig.global().get::<Hud>().unwrap().initialized);
    assert!(rig.has_task("aim_task"));
    assert!(rig.has_task("collision_task"));
    assert!(rig.cue_visible());
}

#[test]
fn enter_game_inits_the_collisions_of_the_cue_avoidance() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    Game::enter_game(&mut rig.ctx()).unwrap();
    let nodes = rig
        .global()
        .get::<CueAvoid>()
        .unwrap()
        .avoid_nodes
        .is_some();
    assert!(nodes, "cue_avoid.init_collisions() ran");
}

#[test]
fn enter_game_keeps_the_game_but_makes_a_system_when_the_multisystem_is_empty() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    Game::enter_game(&mut rig.ctx()).unwrap();
    // Escape: `close-scene`, which empties the multisystem; `Global.game` stays.
    rig.send("close-scene");
    assert!(has_game());
    assert!(with_multisystem(&mut rig.ctx(), |m| m.empty()));
    Game::enter_game(&mut rig.ctx()).unwrap();
    assert_eq!(with_multisystem(&mut rig.ctx(), |m| m.len()), 1);
}

#[test]
fn attached_system_and_ruleset_are_used_by_enter_game() {
    // The `game_over` trace: `Game.attach_system` / `attach_ruleset` before `enter-game`.
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    let (game, mut shot) = create_system_from(&gameplay(
        GameType::NINEBALL,
        TableName::SEVEN_FOOT_SHOWOOD,
        true,
    ))
    .unwrap();
    shot.balls.retain(|id, _| id == "cue" || id == "9");
    attach_system(&mut rig.ctx(), shot);
    attach_ruleset(game);
    Game::enter_game(&mut rig.ctx()).unwrap();
    assert_eq!(
        rig.scene(|s| s.multisystem.active().unwrap().balls.len()),
        2
    );
    assert_eq!(rig.mode(), Some(Mode::aim));
}

#[test]
fn close_scene_tears_down_in_python_order() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    Game::enter_game(&mut rig.ctx()).unwrap();

    // (The shared task of the aim mode sends this event and then changes to the menu;
    // the event alone would leave the tasks of the aim mode without a scene.)
    rig.send("close-scene");

    let world = rig.app.world();
    let global = rig.global();
    // The node `scene` is gone, the multisystem is empty, the camera forgot its fixation.
    assert!(global.render.find(world, "scene").is_empty());
    assert!(rig.scene(|s| s.multisystem.empty()));
    assert!(rig.scene(|s| s.strokes.is_empty()));
    assert!(!global.get::<Hud>().unwrap().initialized);
    let cam = global.get::<Camera>().unwrap();
    assert!(!cam.fixated);
    assert!(cam.fixation.is_empty());
    assert!(cam.fixation_object.is_empty());
    // Python's `removeNode` leaves the camera node alive (a child of the removed
    // fixation); here it is parked below `render` with its local transform.
    assert_eq!(cam.node.get_parent(world), global.render);
    assert_eq!(cam.node.get_pos(world), Vec3::new(2.0, 0.0, 0.0));
}

#[test]
fn close_scene_without_a_scene_is_harmless() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    rig.send("close-scene");
    assert!(rig.scene(|s| s.multisystem.empty()));
}

#[test]
fn escape_in_aim_returns_to_the_menu_and_n_starts_a_new_game() {
    // `menu_escape_quit` and `quit_flows`: escape sets the quit flag, the shared task
    // sends `close-scene` and changes to the menu; the game stays, the scene goes.
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    rig.throw("n");
    rig.frames(2);
    assert_eq!(rig.mode(), Some(Mode::aim));
    rig.throw("escape");
    rig.frames(2);
    assert_eq!(rig.mode(), Some(Mode::menu));
    assert!(has_game());
    assert!(rig.scene(|s| s.multisystem.empty()));
    assert!(
        rig.global()
            .render
            .find(rig.app.world(), "scene")
            .is_empty()
    );
    rig.throw("n");
    rig.frames(2);
    assert_eq!(rig.mode(), Some(Mode::aim));
    assert_eq!(rig.scene(|s| s.multisystem.len()), 1);
}

#[test]
fn escape_in_the_menu_quits_the_program() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.game();
    assert!(rig.app.should_exit().is_none());
    rig.throw("escape");
    rig.frames(2);
    assert_eq!(rig.app.should_exit(), Some(AppExit::Success));
}

// ---------------------------------------------------------------------------
// ShotViewer, FrameStepper
// ---------------------------------------------------------------------------

#[test]
fn shot_viewer_listens_for_stop_and_stop_exits() {
    let mut rig = Rig::new(1.0 / 45.0);
    rig.viewer();
    assert!(rig.accepts("stop"));
    assert!(rig.accepts("close-scene"));
    assert!(rig.app.should_exit().is_none());
    // `Global.mode_mgr.modes[Mode.shot].view_only = True`
    let view_only = with_mode::<ShotMode, _>(&mut rig.ctx(), Mode::shot, |m| m.view_only);
    assert_eq!(view_only, Some(true));

    rig.throw("stop");
    rig.frames(1);
    assert_eq!(rig.app.should_exit(), Some(AppExit::Success));
}

#[test]
fn shot_viewer_show_fills_the_multisystem_and_loops_the_first_shot() {
    let mut rig = Rig::new(1.0 / 45.0);
    let mut viewer = rig.viewer();
    let shots = MultiSystem::from_systems(vec![
        simulated_example(1.5),
        simulated_example(3.0),
        simulated_example(2.2),
    ]);
    viewer
        .show(&mut rig.ctx(), (&shots).into(), "a title", None)
        .unwrap();
    assert!(viewer.started);
    assert_eq!(rig.scene(|s| s.multisystem.len()), 3);
    assert_eq!(rig.scene(|s| s.multisystem.active_index), Some(0));
    assert!(
        !rig.global()
            .render
            .find(rig.app.world(), "scene")
            .is_empty()
    );
    assert_eq!(rig.mode(), Some(Mode::shot));
    let (state, t, speed, loop_, start) = rig.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert!(loop_);
    assert_eq!((t, speed), (start, 1.0));
    // The title is shown, the HUD is up.
    assert!(!viewer.title_node.is_hidden(rig.app.world()));
    assert!(rig.global().get::<Hud>().unwrap().initialized);
    // `n` and `p` scroll through the shots; `enter` is parallel mode (view only).
    rig.throw("n-up");
    rig.frames(2);
    assert_eq!(rig.scene(|s| s.multisystem.active_index), Some(1));
    rig.throw("enter-up");
    rig.frames(2);
    assert!(rig.scene(|s| s.is_parallel_mode()));
    // Escape closes the scene and stops the viewer.
    rig.throw("escape");
    // (The runner of the app looks at the exit after every frame; a message lives two.)
    let mut exit = None;
    for _ in 0..4 {
        rig.frames(1);
        exit = exit.or(rig.app.should_exit());
    }
    assert!(rig.scene(|s| s.multisystem.empty()));
    assert_eq!(exit, Some(AppExit::Success));
}

#[test]
fn shot_viewer_keys_that_are_not_bound_in_view_only_do_nothing() {
    let mut rig = Rig::new(1.0 / 45.0);
    let mut viewer = rig.viewer();
    viewer
        .show(
            &mut rig.ctx(),
            (&simulated_example(2.0)).into(),
            "title",
            None,
        )
        .unwrap();
    assert_eq!(rig.scene(|s| s.multisystem.len()), 1);
    assert_eq!(rig.mode(), Some(Mode::shot));
    // `a` (advance) is not bound in view-only mode: nothing changes.
    rig.throw("a");
    rig.frames(2);
    assert_eq!(rig.mode(), Some(Mode::shot));
}

#[test]
fn frame_stepper_clock_does_not_sleep() {
    let mut rig = Rig::new(1.0 / 45.0);
    FrameStepper::new(&mut rig.ctx(), DEFAULT_FBF_CONFIG).unwrap();
    let mut ctx = rig.ctx();
    let clock = ctx.clock();
    assert_eq!(clock.mode(), ClockMode::Limited);
    assert_eq!(clock.frame_rate(), FRAME_STEPPER_CLOCK_FPS);
}

#[test]
fn frame_count_is_int_of_duration_times_fps_plus_one() {
    // The example shot at 30 fps: `int(duration * 30) + 1`.
    assert_eq!(frame_count(3.4, 30.0), 103);
    assert_eq!(frame_count(0.0333, 30.0), 1);
}

#[test]
fn frame_stepper_iterator_counts_the_frames_of_the_example_shot() {
    let mut rig = Rig::new(1.0 / 45.0);
    let stepper = FrameStepper::new(&mut rig.ctx(), DEFAULT_FBF_CONFIG).unwrap();
    let shot = simulated_example(2.0);
    let (mut iterator, frames) = stepper
        .iterator(&mut rig.app, &shot, (230, 144), 30.0)
        .unwrap();
    let duration = rig.scene(|s| s.playback.as_ref().unwrap().duration());
    assert_eq!(frames, (duration * 30.0) as usize + 1);
    assert_eq!(iterator.frames(), frames);
    assert!(frames > 30, "the shot lasts more than a second: {frames}");
    // The window of the offscreen buffer has the size that was asked for.
    assert_eq!(rig.size(), (230, 144));
    // "We don't want the camera fixation point object in this": the smiley is gone.
    let world = rig.app.world();
    let fixation = rig.global().get::<Camera>().unwrap().fixation;
    assert!(
        fixation
            .get_children(world)
            .iter()
            .all(|child| child.get_name(world) != "smiley")
    );
    // The shot is not modified, and no stroke is built ("the playback starts at the
    // strike").
    assert!(shot.simulated());
    assert!(rig.scene(|s| s.playback.as_ref().unwrap().start() == 0.0));

    // Iterating yields 0..frames and seeks the playback to `frame / fps`.
    let mut seen = Vec::new();
    while let Some(frame) = iterator.next_frame(&mut rig.app) {
        seen.push(frame);
        if frame == 15 {
            let t = rig.scene(|s| s.playback.as_ref().unwrap().t());
            assert!((t - 0.5).abs() < 1e-9, "t = {t}");
        }
    }
    assert_eq!(seen, (0..frames).collect::<Vec<_>>());
    assert_eq!(iterator.next_frame(&mut rig.app), None);
}

// ---------------------------------------------------------------------------
// tests/ani/test_modes.py with conftest.py
// ---------------------------------------------------------------------------

const STROKE_SECONDS: f64 = 0.6;

/// The `scene` fixture: an interface (`Interface(DEFAULT_FBF_CONFIG)`), a scene of two
/// simulated shots (V0 1.5 and 3.0) with the mode manager idle, and
/// `cue_avoid.init_collisions()`.
fn scene_rig() -> Rig {
    let mut rig = Rig::new(0.1);
    rig.interface(DEFAULT_FBF_CONFIG);
    let shots = [simulated_example(1.5), simulated_example(3.0)];
    with_multisystem(&mut rig.ctx(), |m| {
        m.reset();
        for shot in &shots {
            m.append(shot.copy().unwrap());
        }
    });
    Interface::create_scene(&mut rig.ctx()).unwrap();
    pooltool_gui::collision::init_collisions(&mut rig.ctx());
    rig
}

/// `_record_stroke(scene)`: the positions a player would have traced for the active
/// shot, at ten times in `0..0.6` s.
fn record_stroke(rig: &mut Rig) {
    let positions = [0.0, 0.05, 0.1, 0.15, 0.2, 0.15, 0.1, 0.05, 0.0, -0.02];
    let n = positions.len();
    let times: Vec<f64> = (0..n)
        .map(|i| STROKE_SECONDS * i as f64 / (n - 1) as f64)
        .collect();
    rig.with_scene(|_, scene| {
        scene.record_stroke(StrokeRecording::new(positions.to_vec(), times));
    });
}

fn enter_shot_mode(rig: &mut Rig, build_animations: bool, loop_: bool) {
    rig.change(
        Mode::shot,
        ModeArgs::new(ShotEnter {
            build_animations,
            loop_,
        }),
    );
}

#[test]
fn taken_shot_plays_once_from_the_strike() {
    let mut rig = scene_rig();
    record_stroke(&mut rig);
    enter_shot_mode(&mut rig, true, false);
    rig.advance(1);

    let (state, t, _, loop_, _) = rig.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert!(!loop_);
    assert!(t >= 0.0);
    assert!(!rig.cue_visible());
}

#[test]
fn viewed_shot_loops_from_the_start_of_the_stroke() {
    let mut rig = scene_rig();
    record_stroke(&mut rig);
    enter_shot_mode(&mut rig, true, true);

    let (_, t, _, loop_, start) = rig.playback();
    assert!(loop_);
    assert!((start + STROKE_SECONDS).abs() <= 0.01, "start = {start}");
    assert!((t - start).abs() < 1e-9);

    rig.advance(1);
    assert!(rig.cue_visible());
}

#[test]
fn cue_hidden_by_a_mode_is_shown_by_the_replayed_stroke() {
    let mut rig = scene_rig();
    rig.change(Mode::view, ModeArgs::none());
    assert!(!rig.cue_visible());

    record_stroke(&mut rig);
    enter_shot_mode(&mut rig, true, true);
    rig.advance(1);
    assert!(rig.cue_visible());

    rig.with_scene(|ctx, scene| scene.seek(ctx, 0.0).unwrap());
    rig.advance(1);
    assert!(!rig.cue_visible());
}

#[test]
fn entering_without_building_keeps_the_playback() {
    let mut rig = scene_rig();
    rig.with_scene(|ctx, scene| scene.switch_to_shot(ctx, 1).unwrap());
    let id = rig.scene(|s| s.playback_id());
    assert!(rig.scene(|s| s.playback.is_some()));
    let state = rig.playback().0;

    enter_shot_mode(&mut rig, false, false);

    assert_eq!(rig.scene(|s| s.playback_id()), id);
    assert_eq!(rig.playback().0, state);
}

#[test]
fn soft_exit_removes_the_tasks_and_keeps_the_playback() {
    let mut rig = scene_rig();
    enter_shot_mode(&mut rig, true, false);
    assert!(rig.has_task("shot_view_task"));
    assert!(rig.has_task("shot_animation_task"));

    end_mode(&mut rig.ctx(), ModeArgs::none());

    assert!(!rig.has_task("shot_view_task"));
    assert!(!rig.has_task("shot_animation_task"));
    assert!(rig.scene(|s| s.playback.is_some()));
}

#[test]
fn space_toggles_pause_and_arrows_change_speed() {
    let mut rig = scene_rig();
    enter_shot_mode(&mut rig, true, false);

    rig.send("space");
    assert_eq!(rig.playback().0, PlaybackState::Paused);

    rig.send("space");
    assert_eq!(rig.playback().0, PlaybackState::Playing);

    rig.send("arrow_up");
    assert_eq!(rig.scene(|s| s.playback_speed), 2.0);
    assert!(rig.playback().3);

    rig.send("arrow_down");
    assert_eq!(rig.scene(|s| s.playback_speed), 1.0);
}

#[test]
fn undo_returns_to_aim_with_the_shot_unsimulated_and_the_cue_shown() {
    let mut rig = scene_rig();
    rig.change(Mode::aim, ModeArgs::none());
    with_mgr(&mut rig.ctx(), |m| m.mode_stroked_from = Some(Mode::aim));
    enter_shot_mode(&mut rig, true, false);

    change_mode(
        &mut rig.ctx(),
        Mode::aim,
        ModeArgs::new(ShotExit {
            key: ShotExitKey::Reset,
        }),
        ModeArgs::new(AimEnter {
            load_prev_cam: true,
        }),
    );

    assert!(rig.scene(|s| s.playback.is_none()));
    assert!(!rig.scene(|s| s.multisystem.active().unwrap().simulated()));
    assert!(rig.cue_visible());
    assert!(rig.has_task("aim_task"));
}

#[test]
fn view_mode_hides_the_cue_and_aim_mode_shows_it() {
    let mut rig = scene_rig();
    rig.change(Mode::aim, ModeArgs::none());
    assert!(rig.cue_visible());
    assert!(rig.has_task("aim_task"));

    rig.change(Mode::view, ModeArgs::none());
    assert!(!rig.cue_visible());
    assert!(rig.has_task("view_task"));
    assert!(!rig.has_task("aim_task"));

    end_mode(&mut rig.ctx(), ModeArgs::none());
    assert!(!rig.has_task("view_task"));
}

#[test]
fn scrubbing_while_paused_moves_with_the_playback_speed() {
    let mut rig = scene_rig();
    enter_shot_mode(&mut rig, true, false);

    rig.send("space");
    assert_eq!(rig.playback().0, PlaybackState::Paused);
    let t = rig.playback().1;
    // `mode.keymap[Action.fast_forward] = True; mode.shot_animation_task(task)`: the
    // keymap is the mode's, the task is the one the mode registered; one frame runs it.
    let keymap = get_keymap(&mut rig.ctx());
    keymap.set(Action::fast_forward, true);
    rig.frames(1);
    let full_speed_step = rig.playback().1 - t;
    assert!(full_speed_step > 0.0);

    rig.send("arrow_down");
    assert_eq!(rig.playback().0, PlaybackState::Paused);
    let t = rig.playback().1;
    rig.frames(1);
    let half = rig.playback().1 - t;
    assert!(
        (half - full_speed_step / 2.0).abs() < 1e-9,
        "{half} against {full_speed_step}"
    );

    keymap.set(Action::fast_forward, false);
    keymap.set(Action::rewind, true);
    rig.frames(1);
    assert!((rig.playback().1 - t).abs() < 1e-9);
}

#[test]
fn recorded_stroke_replays_after_switching_shots() {
    let mut rig = scene_rig();
    record_stroke(&mut rig);

    rig.with_scene(|ctx, scene| scene.switch_to_shot(ctx, 1).unwrap());
    assert!(rig.scene(|s| s.playback.is_some()));
    assert_eq!(rig.playback().4, 0.0);

    rig.with_scene(|ctx, scene| scene.switch_to_shot(ctx, 0).unwrap());
    let start = rig.playback().4;
    assert!((start + STROKE_SECONDS).abs() <= 0.01, "start = {start}");

    rig.with_scene(|ctx, scene| scene.seek(ctx, start + 0.1).unwrap());
    assert!(rig.cue_visible());
}

#[test]
fn shot_taken_without_stroking_replays_without_a_stroke() {
    let mut rig = scene_rig();
    record_stroke(&mut rig);
    rig.with_scene(|_, scene| scene.record_stroke(StrokeRecording::default()));

    enter_shot_mode(&mut rig, true, true);

    assert_eq!(rig.playback().4, 0.0);
}

#[test]
fn replayed_cue_is_posed_at_its_shots_cue_ball() {
    let mut rig = scene_rig();
    record_stroke(&mut rig);
    rig.with_scene(|ctx, scene| scene.switch_to_shot(ctx, 1).unwrap());
    rig.with_scene(|ctx, scene| scene.switch_to_shot(ctx, 0).unwrap());

    let (phi, theta, position) = rig.scene(|s| {
        let shot = s.multisystem.active().unwrap();
        let cue_ball = &shot.balls[&shot.cue.cue_ball_id];
        (
            shot.cue.phi,
            shot.cue.theta,
            cue_ball.history.get(0).unwrap().rvw[0],
        )
    });
    let (h, r, pos) = rig.with_scene(|ctx, scene| {
        let focus = scene.cue().get_node("cue_stick_focus").unwrap();
        (
            f64::from(focus.get_h(ctx.world())),
            f64::from(focus.get_r(ctx.world())),
            focus.get_pos(ctx.world()),
        )
    });
    assert!((h.rem_euclid(360.0) - (phi + 180.0).rem_euclid(360.0)).abs() < 1e-3);
    assert!((-r - theta).abs() < 1e-3);
    for (i, expected) in position.iter().enumerate() {
        assert!((f64::from(pos[i]) - expected).abs() < 1e-5);
    }
}

#[test]
fn speed_change_while_playing_resumes_next_frame_at_the_same_time() {
    let mut rig = scene_rig();
    rig.with_scene(|ctx, scene| {
        scene.build_shot_animation(ctx, true, 0.0).unwrap();
        scene.play(ctx).unwrap();
    });
    rig.advance(3);
    let t = rig.playback().1;

    rig.with_scene(|ctx, scene| scene.change_speed(ctx, 2.0).unwrap());
    let (state, rebuilt_t, ..) = rig.playback();
    assert_eq!(state, PlaybackState::Paused);
    assert!((rebuilt_t - t).abs() < 1e-9);

    for _ in 0..2 {
        rig.frames(1);
        if rig.playback().0 == PlaybackState::Playing {
            break;
        }
    }
    assert_eq!(rig.playback().0, PlaybackState::Playing);
    assert!((rig.playback().1 - t).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// On screen (reference machine only: they open a window)
// ---------------------------------------------------------------------------

/// The frame counter of the on-screen tests, and the events they throw: `(frame, event)`.
#[derive(Resource)]
struct Script {
    frame: usize,
    events: Vec<(usize, &'static str)>,
    exit_frame: usize,
}

fn run_script(world: &mut World) {
    let mut script = world.remove_resource::<Script>().expect("script");
    script.frame += 1;
    for (frame, event) in &script.events {
        if *frame == script.frame {
            world
                .resource_mut::<pooltool_gui::panda::PandaRuntime>()
                .input
                .throw_event(event, Vec::new());
        }
    }
    if script.frame == script.exit_frame {
        world.write_message(AppExit::error());
    }
    world.insert_resource(script);
}

#[test]
#[ignore = "opens a window: needs a display and a GPU (run with --ignored on the reference machine)"]
fn interact_show_opens_the_viewer_on_screen_and_escape_closes_it() {
    // `pooltool_gui::interact::show(&System)` builds this app; the test adds the script
    // that presses escape after a second (60 frames), and a last resort at 600 frames.
    let _rig_lock = common::lock();
    common::isolate();
    let mut app = pooltool_gui::animate::build_app(ShowBaseConfig::default());
    app.insert_resource(Script {
        frame: 0,
        events: vec![(60, "escape")],
        exit_frame: 600,
    });
    app.add_systems(Startup, |world: &mut World| {
        let mut ctx = pooltool_gui::panda::Ctx::new(world);
        let mut viewer = pooltool_gui::animate::ShotViewer::new(&mut ctx, None).unwrap();
        viewer
            .show(
                &mut ctx,
                (&simulated_example(2.0)).into(),
                "Press <esc> to continue program execution",
                None,
            )
            .unwrap();
        world.insert_resource(viewer);
    });
    app.add_systems(Update, run_script);
    assert_eq!(app.run(), AppExit::Success, "escape stops the viewer");
}

#[test]
#[ignore = "opens a window: needs a display and a GPU (run with --ignored on the reference machine)"]
fn game_on_screen_menu_to_aim_to_menu() {
    // The game of `run-pooltool`: `n` starts a game, escape returns to the menu, escape
    // quits.
    let _rig_lock = common::lock();
    common::isolate();
    let mut app = pooltool_gui::animate::build_app(ShowBaseConfig::default());
    app.insert_resource(Script {
        frame: 0,
        events: vec![
            (30, "n"),
            (32, "n-up"),
            (90, "escape"),
            (92, "escape-up"),
            (150, "escape"),
        ],
        exit_frame: 600,
    });
    app.add_systems(Startup, pooltool_gui::animate::start_game);
    app.add_systems(Update, run_script);
    assert_eq!(app.run(), AppExit::Success, "escape in the menu quits");
    detach_ruleset();
}
