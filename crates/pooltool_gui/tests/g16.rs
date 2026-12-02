//! Package G16: game, viewer, entry point (`ani/animate.py`, `interact.py`, `main.py`).
//!
//! PREWORK state: the tests that run now check the parts of the game flow that
//! need none of the unmerged packages (G05 widgets, G07 menus, G08 HUD, G11 scene,
//! G12 to G15 modes): the set-up order of `Interface`, the window task, the
//! creation of the game (`_create_system`), the camera's fixation, `close_scene`,
//! the `stop` event, the frame arithmetic of `FrameStepper`. The tests that need
//! the missing packages are written as `#[ignore = "prework: needs <ID>"]` with
//! the steps of the Python test (`tests/ani/test_modes.py`, `conftest.py`) or of
//! the O03 trace (`fixtures/gui/traces/*.json`) in their bodies.

use bevy::prelude::*;
use pooltool::config::GameplayConfig;
use pooltool::game::datatypes::GameType;
use pooltool::objects::table::collection::TableName;
use pooltool_gui::animate::{
    DEFAULT_FBF_CONFIG, FRAME_STEPPER_CLOCK_FPS, Game, Interface, ShotViewer, ShowBaseConfig,
    attach_ruleset, create_system_from, detach_ruleset, frame_count, has_game, multisystem_slot,
    with_game,
};
use pooltool_gui::camera::Camera;
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::tasks;

fn headless_app() -> App {
    pooltool::testkit::isolate_config();
    let mut app = App::new();
    app.add_plugins(PandaRuntimePlugin);
    app
}

fn has_task(app: &mut App, name: &str) -> bool {
    tasks::has(&mut Ctx::new(app.world_mut()), name)
}

fn accepts(app: &mut App, event: &str) -> bool {
    app.world_mut()
        .resource::<PandaRuntime>()
        .messenger
        .is_accepting(event)
}

fn throw(app: &mut App, event: &str) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .throw_event(event, Vec::new());
}

// ---------------------------------------------------------------------------
// Interface
// ---------------------------------------------------------------------------

#[test]
fn interface_sets_up_like_python() {
    let mut app = headless_app();
    let interface = {
        let mut ctx = Ctx::new(app.world_mut());
        Interface::new(&mut ctx, ShowBaseConfig::default()).unwrap()
    };

    // `Global.clock.setMode(MLimited)`, `setFrameRate(settings.graphics.fps)`.
    {
        let mut ctx = Ctx::new(app.world_mut());
        let clock = ctx.clock();
        assert_eq!(clock.mode(), ClockMode::Limited);
        assert_eq!(clock.frame_rate(), 45.0);
    }
    // `mouse.init()` (a graphics window), `cam.init()`.
    assert!(
        app.world()
            .resource::<pooltool_gui::globals::Global>()
            .mouse
            .initialized
    );
    assert!(
        app.world()
            .resource::<pooltool_gui::globals::Global>()
            .get::<Camera>()
            .is_some()
    );
    // The tasks and the mode independent events.
    assert!(has_task(&mut app, "increment_frame"));
    assert!(!has_task(&mut app, "monitor"));
    for event in ["window-event", "close-scene", "toggle-help"] {
        assert!(accepts(&mut app, event), "{event}");
    }
    assert!(!accepts(&mut app, "stop"));
    assert_eq!(interface.frame(), 0);
}

#[test]
fn interface_counts_frames() {
    let mut app = headless_app();
    let interface =
        Interface::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(interface.frame(), 5);
}

#[test]
fn monitor_task_only_when_asked() {
    let mut app = headless_app();
    let config = ShowBaseConfig::default().with_monitor(true);
    Interface::new(&mut Ctx::new(app.world_mut()), config).unwrap();
    assert!(has_task(&mut app, "monitor"));
    // Without a mode manager (G12) the task returns at once, and keeps running.
    app.update();
    assert!(has_task(&mut app, "monitor"));
}

#[test]
fn offscreen_interface_does_not_initialize_the_mouse() {
    let mut app = headless_app();
    Interface::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG).unwrap();
    assert!(
        !app.world()
            .resource::<pooltool_gui::globals::Global>()
            .mouse
            .initialized
    );
}

#[test]
fn window_event_holds_the_aspect_ratio() {
    let mut app = headless_app();
    Interface::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    app.world_mut()
        .resource_mut::<pooltool_gui::globals::Global>()
        .win
        .set_size_from_system(1000, 1000);
    throw(&mut app, "window-event");
    app.update();
    // Same area at the ratio 1.6: the 1000 x 1000 window becomes 1264 x 790.
    let size = app
        .world()
        .resource::<pooltool_gui::globals::Global>()
        .win
        .size();
    assert_eq!(size, (1264, 790));
}

#[test]
fn window_event_within_five_percent_changes_nothing() {
    let mut app = headless_app();
    Interface::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    throw(&mut app, "window-event");
    app.update();
    let size = app
        .world()
        .resource::<pooltool_gui::globals::Global>()
        .win
        .size();
    assert_eq!(size, (1400, 875));
}

// ---------------------------------------------------------------------------
// Game: the system
// ---------------------------------------------------------------------------

fn gameplay(game_type: GameType, table_name: TableName, enforce_rules: bool) -> GameplayConfig {
    GameplayConfig {
        game_type,
        table_name,
        enforce_rules,
        three_dimensional: false,
        cue_collision: true,
    }
}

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
    detach_ruleset();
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
fn enter_game_creates_the_game_and_the_scene() {
    let mut app = headless_app();
    detach_ruleset();
    Game::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    assert!(accepts(&mut app, "enter-game"));
    assert!(!has_game());

    // `Global.game` is None, so `_create_system()` runs.
    Game::enter_game(&mut Ctx::new(app.world_mut())).unwrap();
    assert!(has_game());

    let global = app.world().resource::<pooltool_gui::globals::Global>();
    let multisystem = global.get::<pooltool::MultiSystem>().unwrap();
    assert_eq!(multisystem.len(), 1);
    // `render.attachNewNode("scene")`
    let scene = global.render.find(app.world(), "scene");
    assert!(!scene.is_empty());
    // `cam.fixate(pos=(w/2, l/2, R), ...)`
    let cam = global.get::<Camera>().unwrap();
    assert!(cam.fixated);
    let system = multisystem.active().unwrap();
    let (w, l) = (system.table.w().unwrap(), system.table.l().unwrap());
    let pos = cam.fixation.get_pos(app.world());
    assert!((f64::from(pos.x) - w / 2.0).abs() < 1e-5);
    assert!((f64::from(pos.y) - l / 2.0).abs() < 1e-5);
    detach_ruleset();
}

#[test]
fn enter_game_keeps_the_game_but_makes_a_system_when_the_multisystem_is_empty() {
    let mut app = headless_app();
    detach_ruleset();
    Game::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    Game::enter_game(&mut Ctx::new(app.world_mut())).unwrap();
    // Escape: `close-scene`, which empties the multisystem; `Global.game` stays.
    throw(&mut app, "close-scene");
    app.update();
    assert!(has_game());
    {
        let mut ctx = Ctx::new(app.world_mut());
        assert!(multisystem_slot(&mut ctx.global()).empty());
    }
    Game::enter_game(&mut Ctx::new(app.world_mut())).unwrap();
    {
        let mut ctx = Ctx::new(app.world_mut());
        assert_eq!(multisystem_slot(&mut ctx.global()).len(), 1);
    }
    detach_ruleset();
}

#[test]
fn close_scene_tears_down_in_python_order() {
    let mut app = headless_app();
    detach_ruleset();
    Game::new(&mut Ctx::new(app.world_mut()), ShowBaseConfig::default()).unwrap();
    Game::enter_game(&mut Ctx::new(app.world_mut())).unwrap();

    throw(&mut app, "close-scene");
    app.update();

    let global = app.world().resource::<pooltool_gui::globals::Global>();
    // The node `scene` is gone, the multisystem is empty, the camera forgot its fixation.
    assert!(global.render.find(app.world(), "scene").is_empty());
    assert!(global.get::<pooltool::MultiSystem>().unwrap().empty());
    let cam = global.get::<Camera>().unwrap();
    assert!(!cam.fixated);
    assert!(cam.fixation.is_empty());
    assert!(cam.fixation_object.is_empty());
    // Python's `removeNode` leaves the camera node alive (a child of the removed
    // fixation); here it is parked below `render` with its local transform.
    assert_eq!(cam.node.get_parent(app.world()), global.render);
    assert_eq!(cam.node.get_pos(app.world()), Vec3::new(2.0, 0.0, 0.0));
    detach_ruleset();
}

// ---------------------------------------------------------------------------
// ShotViewer, FrameStepper
// ---------------------------------------------------------------------------

#[test]
fn shot_viewer_listens_for_stop_and_stop_exits() {
    let mut app = headless_app();
    ShotViewer::new(&mut Ctx::new(app.world_mut()), None).unwrap();
    assert!(accepts(&mut app, "stop"));
    assert!(accepts(&mut app, "close-scene"));
    assert!(app.should_exit().is_none());

    throw(&mut app, "stop");
    app.update();
    assert_eq!(app.should_exit(), Some(AppExit::Success));
}

#[test]
fn shot_viewer_show_fills_the_multisystem_and_makes_the_scene() {
    let mut app = headless_app();
    let mut viewer = ShotViewer::new(&mut Ctx::new(app.world_mut()), None).unwrap();
    let system = pooltool::System::example().unwrap();
    let shots = pooltool::MultiSystem::from_systems(vec![system.clone(), system.clone(), system]);
    viewer
        .show(
            &mut Ctx::new(app.world_mut()),
            (&shots).into(),
            "title",
            None,
        )
        .unwrap();
    let global = app.world().resource::<pooltool_gui::globals::Global>();
    let multisystem = global.get::<pooltool::MultiSystem>().unwrap();
    assert_eq!(multisystem.len(), 3);
    assert_eq!(multisystem.active_index, Some(0));
    assert!(!global.render.find(app.world(), "scene").is_empty());
    assert!(viewer.started);
}

#[test]
fn frame_stepper_clock_does_not_sleep() {
    let mut app = headless_app();
    pooltool_gui::animate::FrameStepper::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG)
        .unwrap();
    let mut ctx = Ctx::new(app.world_mut());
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

// ---------------------------------------------------------------------------
// Ignored: they need the packages that are not merged yet
// ---------------------------------------------------------------------------
//
// The first group is `tests/ani/test_modes.py` with `conftest.py` (fixtures:
// `advance(frames)` steps the clock by DT and the interval manager; `shots` are
// two simulated `System.example()` at V0 1.5 and 3.0; `scene` fills the
// multisystem with copies, `create_scene`, `cue_avoid.init_collisions()`, and at
// the end `mode_mgr.end_mode()` and `close_scene()`). `_record_stroke` records the
// positions [0, .05, .1, .15, .2, .15, .1, .05, 0, -.02] at 10 times in 0..0.6 s.
// The second group is the O03 traces of `fixtures/gui/traces/`.

macro_rules! prework_tests {
    ($reason:literal; $($name:ident => $what:literal,)*) => {
        $(
            #[test]
            #[ignore = $reason]
            fn $name() {
                unimplemented!($what);
            }
        )*
    };
}

prework_tests! {
    "prework: needs G15";
    taken_shot_plays_once_from_the_strike =>
        "record a stroke; change_mode(shot, build_animations=True); advance(1); playback PLAYING, not loop, t >= 0, cue hidden",
    viewed_shot_loops_from_the_start_of_the_stroke =>
        "record a stroke; change_mode(shot, build_animations, loop); playback.loop, start ~ -0.6, t == start; advance(1): cue visible",
    cue_hidden_by_a_mode_is_shown_by_the_replayed_stroke =>
        "change_mode(view): cue hidden; record stroke; shot(loop): advance(1) cue visible; seek(0): advance(1) cue hidden",
    entering_without_building_keeps_the_playback =>
        "scene.switch_to_shot(1); change_mode(shot) without build_animations keeps the same playback object and state",
    soft_exit_removes_the_tasks_and_keeps_the_playback =>
        "enter shot; tasks shot_view_task and shot_animation_task exist; end_mode(): both gone, playback kept",
    space_toggles_pause_and_arrows_change_speed =>
        "messenger.send space: PAUSED, space: PLAYING, arrow_up: speed 2.0 and loop kept, arrow_down: speed 1.0",
    scrubbing_while_paused_moves_with_the_playback_speed =>
        "pause; fast_forward moves t by a step; arrow_down halves the next step; rewind returns to t",
    speed_change_while_playing_resumes_next_frame_at_the_same_time =>
        "build_shot_animation; play; advance(3); change_speed(2.0): PAUSED at t; within two steps PLAYING at t",
}

prework_tests! {
    "prework: needs G13";
    undo_returns_to_aim_with_the_shot_unsimulated_and_the_cue_shown =>
        "change_mode(aim); mode_stroked_from = aim; shot; change_mode(aim, exit key reset, load_prev_cam): playback None, not simulated, cue visible, aim_task",
    view_mode_hides_the_cue_and_aim_mode_shows_it =>
        "aim: cue visible, aim_task; view: cue hidden, view_task, no aim_task; end_mode: no view_task",
}

prework_tests! {
    "prework: needs G11";
    recorded_stroke_replays_after_switching_shots =>
        "record stroke; switch_to_shot(1): start 0.0; switch_to_shot(0): start ~ -0.6; seek(start + 0.1): cue visible",
    shot_taken_without_stroking_replays_without_a_stroke =>
        "record stroke, then an empty recording; shot(build_animations, loop): playback.start == 0.0",
    replayed_cue_is_posed_at_its_shots_cue_ball =>
        "switch_to_shot(1), (0): cue_stick_focus H == phi + 180, -R == theta, pos == cue ball history[0] position",
}

prework_tests! {
    "prework: needs G12";
    trace_menu_escape_quit_matches_o03 =>
        "fixtures/gui/traces/menu_escape_quit.json: n into a game, escape back to the main menu, click, escape quits (exit)",
    trace_quit_flows_matches_o03 =>
        "fixtures/gui/traces/quit_flows.json: escape in aim, view, shot and stroke; n starts a new game after each",
    trace_purgatory_matches_o03 =>
        "fixtures/gui/traces/purgatory.json: focus loss in the menu ignored, resize corrected, focus loss in aim -> purgatory, click resumes",
    trace_menu_gui_matches_o03 =>
        "fixtures/gui/traces/menu_gui.json: menus through widget events; Start Game into aim",
}

prework_tests! {
    "prework: needs G15";
    trace_viewer_single_matches_o03 =>
        "fixtures/gui/traces/viewer_single.json: ShotViewer.show with one shot, loop, pause, scrub, escape stops the viewer",
    trace_viewer_multi_matches_o03 =>
        "fixtures/gui/traces/viewer_multi.json: three shots, n and p, parallel mode with enter, escape",
    trace_game_over_matches_o03 =>
        "fixtures/gui/traces/game_over.json: Q-GU12 through Game.attach_system / attach_ruleset before enter-game",
    trace_shot_cycle_matches_o03 =>
        "fixtures/gui/traces/shot_cycle.json: aim, calculate, shot, advance, undo, escape",
}

prework_tests! {
    "prework: needs G11";
    frame_stepper_iterator_counts_the_frames_of_the_example_shot =>
        "FrameStepper.iterator(System.example() simulated, (230, 144), 30): frames == int(duration * 30) + 1 as in oracle gen_g20.py; iterating yields 0..frames",
    enter_game_hides_the_cue_inits_collisions_and_enters_aim =>
        "enter_game: visual.cue hidden, cue_avoid collisions initialised, HUD up, mode aim (needs G13 for aim)",
}

prework_tests! {
    "prework: needs G13";
    interact_show_opens_the_viewer_on_screen =>
        "pooltool_gui::interact::show(&System::example() simulated) opens the window; escape closes it and returns (reference machine only)",
}
