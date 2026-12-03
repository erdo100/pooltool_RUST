//! Package G15: calculate and shot modes (`ani/modes/calculate.py`, `shot.py`).
//!
//! The pure decision logic is unit-tested in `modes/shot.rs` and `modes/calculate.rs`.
//! Here the modes run headless over the real scene (G11), camera (G06), mode manager
//! (G12) and the real simulation, with test doubles for the three things that are not
//! merged: the aim mode (G13), the cue avoidance (G13, a no-op) and the game (G16).
//!
//! The mode traces of O03 (`fixtures/gui/traces`) need the whole game (menu, aim,
//! stroke, HUD, ruleset): `tests/g16_traces.rs` replays them frame by frame
//! (`full_game_traces_replay` below checks that every trace named here has its replay
//! there). What is checked here without the game: the events and tasks that a mode
//! leaves registered (read from the frames of the traces in which the mode is current),
//! and the sequence of modes of `game_over` (Q-GU12).

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::Settings;
use pooltool::error::Result as CoreResult;
use pooltool::system::datatypes::{MultiSystem, System};
use pooltool::testkit::fixtures::Value;
use pooltool_gui::action::Action;
use pooltool_gui::camera::Camera;
use pooltool_gui::globals::Global;
use pooltool_gui::modes::calculate::{CalculateMode, SIMULATION_TASK};
use pooltool_gui::modes::datatypes::{
    AimEnter, BaseMode, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager, add_shared_task,
    change_mode, current_mode, init_modes, last_mode, update_event_baseline, with_mgr, with_mode,
};
use pooltool_gui::modes::shot::{
    GameSlot, ShotEnter, ShotGame, ShotMode, find_next_valid_shot, find_previous_valid_shot,
};
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::task::TaskStatus;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::playback::PlaybackState;
use pooltool_gui::scene::{SceneComponents, SceneController};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
use pooltool_gui::tasks;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

fn isolate() {
    static READY: std::sync::Once = std::sync::Once::new();
    pooltool::testkit::isolate_config();
    READY.call_once(|| {
        pooltool::physics::resolve::resolver::Resolver::default(false).unwrap();
        pooltool::physics::resolve::resolver::Resolver::default(true).unwrap();
    });
}

/// One scene at a time (the scene shares nodes of the world and the GPU-less app is slow
/// to build).
static SCENE: Mutex<()> = Mutex::new(());

const NO_ENVIRONMENT: [SceneComponents; 3] = [
    SceneComponents::Table,
    SceneComponents::Balls,
    SceneComponents::Cue,
];

type Log = Arc<Mutex<Vec<String>>>;

#[derive(Resource, Clone, Default)]
struct TestLog(Log);

fn note(ctx: &mut Ctx, text: String) {
    let log = ctx.world().resource::<TestLog>().0.clone();
    log.lock().unwrap().push(text);
}

fn log_of(app: &App) -> Vec<String> {
    app.world().resource::<TestLog>().0.lock().unwrap().clone()
}

/// A stand-in for a mode of another package: records `enter` and `exit`.
struct StandIn {
    base: ModeBase,
    name: Mode,
}

impl BaseMode for StandIn {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let load = args.take::<AimEnter>().map(|a| a.load_prev_cam);
        note(ctx, format!("enter {} {:?}", self.name.value(), load));
        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        add_shared_task(ctx, self.base.keymap());
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        note(ctx, format!("exit {}", self.name.value()));
        tasks::remove(ctx, "shared_task");
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn stand_in(name: Mode) -> Box<dyn BaseMode> {
    Box::new(StandIn {
        base: ModeBase::new(name, &[(Action::quit, false)]).unwrap(),
        name,
    })
}

fn aim_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    stand_in(Mode::aim)
}

fn menu_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    stand_in(Mode::menu)
}

fn game_over_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    stand_in(Mode::game_over)
}

/// The events every mode leaves alone (what the game registers before a mode starts).
const BASELINE: [&str; 4] = ["close-scene", "enter-game", "toggle-help", "window-event"];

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

fn load_system(name: &str) -> System {
    System::load(pooltool::testkit::fixtures::path(&format!(
        "g11/scene_systems/{name}.msgpack"
    )))
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

struct FakeGame {
    calls: Arc<Mutex<u32>>,
    over: bool,
}

impl ShotGame for FakeGame {
    fn process_and_advance(&mut self, _shot: &mut System) -> CoreResult<()> {
        *self.calls.lock().unwrap() += 1;
        Ok(())
    }

    fn game_over(&self) -> bool {
        self.over
    }
}

struct Game {
    app: App,
    calls: Arc<Mutex<u32>>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

fn hold_simulation(g: &mut Game) {
    g.with_ctx(|ctx| tasks::add(ctx, SIMULATION_TASK, |_, _| TaskStatus::Cont));
}

impl Game {
    /// A scene of the systems `group` (or of `multisystem`, when it has any), a fixated
    /// camera with a stored `aim` state, the mode manager with calculate, shot and the
    /// stand-ins, and a fake game.
    fn new(group: &str, over: bool, mut multisystem: MultiSystem) -> Self {
        isolate();
        let guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
        isolate();
        let mut app = loader_app();
        app.insert_resource(TestLog::default());
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            clock.set_mode(ClockMode::NonRealTime);
            clock.set_dt(0.1);
        }
        if multisystem.empty() {
            for i in 0.. {
                let path = pooltool::testkit::fixtures::path(&format!(
                    "g11/scene_systems/{group}_{i}.msgpack"
                ));
                if !path.exists() {
                    break;
                }
                multisystem.append(load_system(&format!("{group}_{i}")));
            }
        }
        assert!(!multisystem.empty(), "no systems for {group}");
        let calls = Arc::new(Mutex::new(0));
        let mut scene = SceneController::new(multisystem, Settings::default());
        let world = app.world_mut();
        let render = world.resource::<Global>().render;
        render.attach_new_node(world, "scene");
        scene
            .attach_system(scene.multisystem.active_index.unwrap() as usize)
            .unwrap();
        let mut ctx = Ctx::new(world);
        scene.buildup(&mut ctx, Some(&NO_ENVIRONMENT)).unwrap();

        let mut cam = Camera::new();
        cam.init(&mut ctx).unwrap();
        let render = ctx.global().render;
        cam.fixate(ctx.world(), [0.0, 0.0, 0.0], render);
        cam.store_state(ctx.world(), "aim", false).unwrap();

        let modes: Vec<(Mode, ModeFactory)> = vec![
            (Mode::aim, aim_factory as ModeFactory),
            (Mode::calculate, CalculateMode::factory),
            (Mode::game_over, game_over_factory),
            (Mode::menu, menu_factory),
            (Mode::shot, ShotMode::factory),
        ];
        {
            let mut global = ctx.global();
            global.register(scene);
            global.register(cam);
            global.register(ModeManager::new(modes));
            global.register(GameSlot(Box::new(FakeGame {
                calls: Arc::clone(&calls),
                over,
            })));
        }
        for event in BASELINE {
            tasks::register_event(&mut ctx, event, |_, _| {});
        }
        init_modes(&mut ctx);
        update_event_baseline(&mut ctx);
        Self {
            app,
            calls,
            _guard: guard,
        }
    }

    fn with_ctx<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let mut ctx = Ctx::new(self.app.world_mut());
        f(&mut ctx)
    }

    fn change(&mut self, mode: Mode, enter: ModeArgs) {
        self.with_ctx(|ctx| change_mode(ctx, mode, ModeArgs::none(), enter));
    }

    fn enter_shot(&mut self, loop_: bool) {
        self.change(
            Mode::shot,
            ModeArgs::new(ShotEnter {
                build_animations: true,
                loop_,
            }),
        );
    }

    fn press(&mut self, event: &str) {
        self.app
            .world_mut()
            .resource_mut::<PandaRuntime>()
            .input
            .throw_event(event, Vec::new());
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.update();
        }
    }

    fn mode(&mut self) -> Option<Mode> {
        self.with_ctx(current_mode)
    }

    fn last_mode(&mut self) -> Option<Mode> {
        self.with_ctx(last_mode)
    }

    fn events(&mut self) -> BTreeSet<String> {
        self.with_ctx(|ctx| ctx.runtime().messenger.get_events().into_iter().collect())
    }

    fn tasks(&mut self) -> BTreeSet<String> {
        self.with_ctx(|ctx| {
            ctx.runtime()
                .task_mgr
                .all_task_names()
                .into_iter()
                .collect()
        })
    }

    fn scene<R>(&self, f: impl FnOnce(&SceneController) -> R) -> R {
        let global = self.app.world().resource::<Global>();
        f(global.get::<SceneController>().expect("scene"))
    }

    fn playback(&self) -> (PlaybackState, f64, f64, bool) {
        self.scene(|s| {
            let p = s.playback.as_ref().expect("playback");
            (p.state(), p.t(), p.speed(), p.loop_())
        })
    }

    fn camera_states(&self) -> Vec<String> {
        let global = self.app.world().resource::<Global>();
        global
            .get::<Camera>()
            .unwrap()
            .states
            .keys()
            .cloned()
            .collect()
    }
}

/// The events and tasks of the frame of `trace` in which `mode` becomes current for the
/// `nth` time.
fn trace_frame(trace: &str, mode: &str, nth: usize) -> (BTreeSet<String>, BTreeSet<String>) {
    let json = std::fs::read_to_string(pooltool::testkit::fixtures::path(&format!(
        "gui/traces/{trace}.json"
    )))
    .unwrap();
    let doc: Value = serde_json::from_str(&json).unwrap();
    let mut state: std::collections::HashMap<String, Value> = Default::default();
    let mut seen = 0;
    let mut prev = String::new();
    for frame in doc["frames"].as_array().unwrap() {
        if let Some(set) = frame.get("set").and_then(Value::as_object) {
            for (k, v) in set {
                state.insert(k.clone(), v.clone());
            }
        }
        let current = state
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if current == mode && prev != mode {
            if seen == nth {
                let names = |key: &str| -> BTreeSet<String> {
                    state[key]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_str().unwrap().to_string())
                        .collect()
                };
                return (names("events"), names("tasks"));
            }
            seen += 1;
        }
        prev = current;
    }
    panic!("{trace}: mode {mode} #{nth} not found");
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// Pure logic (also in the unit tests of the modules)
// ---------------------------------------------------------------------------

#[test]
fn shot_navigation_wraps_and_skips_the_unplayed_system() {
    let simulated = [true, true, false];
    assert_eq!(find_next_valid_shot(&simulated, 1), 0);
    assert_eq!(find_previous_valid_shot(&simulated, 0), 1);
}

// ---------------------------------------------------------------------------
// Registered events and tasks against the traces
// ---------------------------------------------------------------------------

#[test]
fn shot_mode_registers_the_events_and_tasks_of_the_traces() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::shot));
    // `shot_cycle`: the frame in which the game's shot mode starts.
    let (events, trace_tasks) = trace_frame("shot_cycle", "shot", 0);
    assert_eq!(g.events(), events);
    for name in ["shared_task", "shot_animation_task", "shot_view_task"] {
        assert!(trace_tasks.contains(name));
        assert!(g.tasks().contains(name), "{name} is not running");
    }
    assert!(g.tasks().contains("shot_playback_tick"));
    // Leaving removes the events of the mode and the three tasks.
    g.change(Mode::aim, ModeArgs::none());
    let events = g.events();
    assert!(!events.contains("space") && !events.contains("arrow_up"));
    for name in ["shot_animation_task", "shot_view_task"] {
        assert!(!g.tasks().contains(name), "{name} survived the exit");
    }
}

#[test]
fn calculate_mode_registers_the_events_and_tasks_of_the_traces() {
    let mut g = Game::new("example", false, MultiSystem::new());
    // Hold the simulation open with a task of the same name, as a long calculation would.
    hold_simulation(&mut g);
    g.change(Mode::calculate, ModeArgs::none());
    g.frames(1);
    let (events, trace_tasks) = trace_frame("calculate_keys", "calculate", 0);
    assert_eq!(g.events(), events);
    for name in ["calculate_view_task", "shared_task", "run_simulation"] {
        assert!(trace_tasks.contains(name));
        assert!(g.tasks().contains(name), "{name} is not running");
    }
    g.change(Mode::menu, ModeArgs::none());
    assert!(!g.tasks().contains("calculate_view_task"));
    assert!(
        g.tasks().contains(SIMULATION_TASK),
        "exit leaves the simulation running, as Python does"
    );
    assert_eq!(g.events().intersection(&set(&["a", "v", "h"])).count(), 0);
}

// ---------------------------------------------------------------------------
// Calculate
// ---------------------------------------------------------------------------

fn overlay_visible(g: &mut Game) -> bool {
    g.with_ctx(|ctx| with_mode::<CalculateMode, _>(ctx, Mode::calculate, |m| m.overlay_visible()))
        .unwrap()
}

#[test]
fn calculate_shows_the_overlay_after_a_quarter_second_and_waits_for_the_simulation() {
    let mut g = Game::new("example", false, MultiSystem::new());
    hold_simulation(&mut g);
    g.change(Mode::calculate, ModeArgs::none());
    // dt = 0.1 s: task.time is 0.0, 0.1, 0.2 (no overlay), 0.3 (overlay)
    g.frames(3);
    assert!(!overlay_visible(&mut g));
    g.frames(2);
    assert!(overlay_visible(&mut g));
    assert_eq!(g.mode(), Some(Mode::calculate));
    // The simulation is done: the next frame changes to the shot, which builds its animation.
    g.with_ctx(|ctx| tasks::remove(ctx, SIMULATION_TASK));
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::shot));
    assert_eq!(g.last_mode(), Some(Mode::calculate));
    let (state, t, speed, loop_) = g.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert_eq!((t, speed, loop_), (0.0, 1.0, false));
    // The overlay went with the mode.
    let hidden = g.with_ctx(|ctx| {
        with_mode::<CalculateMode, _>(ctx, Mode::calculate, |m| !m.overlay_visible())
    });
    assert_eq!(hidden, Some(true));
}

#[test]
fn calculate_runs_the_simulation_and_changes_to_the_shot() {
    // A system that has not been simulated: the example system, struck.
    isolate();
    let mut multisystem = MultiSystem::new();
    multisystem.append(System::example().unwrap());
    let mut g = Game::new("example", false, multisystem);
    assert!(!g.scene(|s| s.multisystem.active().unwrap().simulated()));

    g.change(Mode::calculate, ModeArgs::none());
    assert!(g.tasks().contains(SIMULATION_TASK));
    let mut frames = 0;
    while g.mode() == Some(Mode::calculate) {
        g.frames(1);
        frames += 1;
        assert!(frames < 6000, "the simulation did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(g.mode(), Some(Mode::shot));
    assert!(g.scene(|s| s.multisystem.active().unwrap().simulated()));
    let (state, _, _, _) = g.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert!(!g.tasks().contains(SIMULATION_TASK));
}

#[test]
fn calculate_zoom_and_move_do_not_show_the_overlay() {
    let mut g = Game::new("example", false, MultiSystem::new());
    hold_simulation(&mut g);
    g.change(Mode::calculate, ModeArgs::none());
    g.press("mouse1");
    g.frames(5);
    assert!(
        !overlay_visible(&mut g),
        "zoom branch never shows the overlay"
    );
    g.press("mouse1-up");
    g.press("v");
    g.frames(5);
    assert!(
        !overlay_visible(&mut g),
        "move branch never shows the overlay"
    );
    g.press("v-up");
    g.frames(1);
    assert!(
        overlay_visible(&mut g),
        "the rotate branch does, after 0.25 s"
    );
}

// ---------------------------------------------------------------------------
// Shot
// ---------------------------------------------------------------------------

#[test]
fn shot_enter_builds_plays_and_loops_on_request() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    let (state, t, speed, loop_) = g.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert_eq!((t, speed, loop_), (0.0, 1.0, false));
    g.change(Mode::aim, ModeArgs::none());

    g.enter_shot(true);
    let (state, _, _, loop_) = g.playback();
    assert_eq!(state, PlaybackState::Playing);
    assert!(loop_);
}

#[test]
fn space_toggles_pause_and_arrows_change_speed() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    g.frames(3);
    assert_eq!(g.playback().0, PlaybackState::Playing);
    g.press("space");
    g.frames(1);
    assert_eq!(g.playback().0, PlaybackState::Paused);
    let t = g.playback().1;
    g.frames(2);
    assert_eq!(g.playback().1, t, "paused playback stands still");
    g.press("space");
    g.frames(1);
    assert_eq!(g.playback().0, PlaybackState::Playing);

    g.press("arrow_up");
    g.frames(1);
    assert_eq!(g.playback().2, 2.0);
    assert!(g.playback().3, "a speed change enters loop mode");
    g.press("arrow_down");
    g.press("arrow_down");
    g.frames(2);
    assert_eq!(g.playback().2, 0.5);
}

#[test]
fn rewind_fast_forward_and_restart_move_the_playback() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(true);
    g.frames(1);
    g.press("space");
    g.frames(1);
    assert_eq!(g.playback().0, PlaybackState::Paused);

    let t0 = g.playback().1;
    g.press("arrow_right");
    g.frames(1);
    let t1 = g.playback().1;
    assert!(
        (t1 - t0 - 0.03).abs() < 1e-6,
        "one frame of fast forward: {}",
        t1 - t0
    );
    g.press("arrow_right-up");
    g.press("f");
    g.press("arrow_left");
    g.frames(1);
    let t2 = g.playback().1;
    assert!((t1 - t2 - 0.008).abs() < 1e-6, "fine rewind: {}", t1 - t2);
    g.press("arrow_left-up");
    g.press("f-up");
    g.frames(1);

    g.press("r");
    g.frames(1);
    let (_, t, _, loop_) = g.playback();
    assert!(loop_, "restart loops");
    assert!(t < t1, "restart goes to the start: {t}");
}

#[test]
fn next_and_previous_shot_switch_the_active_system() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    g.frames(1);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(0));
    g.press("n-up");
    g.frames(2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(1));
    assert!(g.playback().3, "switching shots loops");
    g.press("p-up");
    g.frames(2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(0));
    g.press("p-up");
    g.frames(2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(1), "wraps");
    assert_eq!(g.mode(), Some(Mode::shot));
}

#[test]
fn the_playback_ending_advances_to_a_new_system() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    // Play until the playback is over: the view task changes to aim with exit `advance`.
    let mut frames = 0;
    while g.mode() == Some(Mode::shot) {
        g.frames(1);
        frames += 1;
        assert!(frames < 2000, "the playback never finished");
    }
    assert_eq!(g.mode(), Some(Mode::aim));
    assert_eq!(
        *g.calls.lock().unwrap(),
        1,
        "process_and_advance was called once"
    );
    // The shot of system 0 was shown, so the last one (1) was processed and a new system
    // was appended after it.
    assert_eq!(g.scene(|s| s.multisystem.len()), 3);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(2));
    assert!(!g.scene(|s| s.multisystem.active().unwrap().simulated()));
    let phi = g.scene(|s| s.multisystem.active().unwrap().cue.phi);
    assert_eq!(phi, 0.0, "the new system's cue is reset");
    assert_eq!(g.scene(|s| s.active), 2, "the new system is rendered");
    assert!(log_of(&g.app).contains(&"enter aim None".to_string()));
    assert!(g.tasks().contains("shared_task"));
    assert!(!g.tasks().contains("shot_view_task"));
}

#[test]
fn a_is_advance_and_leaves_an_unsimulated_last_system_alone() {
    // [simulated, fresh]: the last system is the new one already.
    isolate();
    let mut multisystem = MultiSystem::new();
    multisystem.append(load_system("example_0"));
    let mut fresh = load_system("example_0");
    fresh.reset_history();
    multisystem.append(fresh);
    let mut g = Game::new("example", false, multisystem);
    g.enter_shot(false);
    g.frames(1);
    g.press("a");
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::aim));
    assert_eq!(*g.calls.lock().unwrap(), 0, "nothing to process");
    assert_eq!(g.scene(|s| s.multisystem.len()), 2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(1));
}

#[test]
fn game_over_changes_mode_inside_the_change_to_aim() {
    // Q-GU12 (trace `game_over`): `game_over` is entered inside `change_mode(aim)`, and
    // the aim mode is the current one afterwards, with `last_mode` still the shot.
    let mut g = Game::new("example", true, MultiSystem::new());
    g.enter_shot(false);
    g.frames(1);
    g.press("a");
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::aim));
    assert_eq!(g.last_mode(), Some(Mode::shot));
    assert_eq!(
        log_of(&g.app),
        ["enter game_over None", "enter aim None"],
        "game_over was entered, never left, and aim followed"
    );
}

#[test]
fn undo_resets_the_shot_and_returns_to_the_mode_that_stroked() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.with_ctx(|ctx| with_mgr(ctx, |m| m.mode_stroked_from = Some(Mode::aim)));
    g.enter_shot(false);
    g.frames(3);
    assert!(g.scene(|s| s.multisystem.active().unwrap().simulated()));
    g.press("z");
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::aim));
    assert!(
        log_of(&g.app).contains(&"enter aim Some(true)".to_string()),
        "aim is entered with load_prev_cam: {:?}",
        log_of(&g.app)
    );
    // The shot was taken back: the system has no history, the balls stand at the start.
    assert!(!g.scene(|s| s.multisystem.active().unwrap().simulated()));
    assert_eq!(g.scene(|s| s.multisystem.len()), 2, "no new system");
    let at_start = g.scene(|s| {
        let sys = s.multisystem.active().unwrap();
        sys.balls
            .values()
            .all(|b| b.history.empty() && b.state.t == 0.0)
    });
    assert!(at_start);
    assert_eq!(*g.calls.lock().unwrap(), 0);
}

#[test]
fn undo_of_an_earlier_shot_switches_to_the_latest_system() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.with_ctx(|ctx| with_mgr(ctx, |m| m.mode_stroked_from = Some(Mode::aim)));
    g.enter_shot(false);
    g.frames(1);
    // Look at shot 0 while system 1 is the latest
    g.press("p-up");
    g.frames(2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(1));
    g.press("p-up");
    g.frames(2);
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(0));
    g.press("z");
    g.frames(1);
    assert_eq!(g.mode(), Some(Mode::aim));
    assert_eq!(g.scene(|s| s.multisystem.active_index), Some(1));
    assert_eq!(g.scene(|s| s.active), 1);
}

#[test]
fn view_only_escape_closes_the_scene_and_stops() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.with_ctx(|ctx| with_mode::<ShotMode, _>(ctx, Mode::shot, |m| m.view_only = true));
    let closed = Arc::new(Mutex::new(Vec::<String>::new()));
    for event in ["close-scene", "stop"] {
        let sink = Arc::clone(&closed);
        let name = event.to_string();
        g.with_ctx(|ctx| {
            tasks::register_event(ctx, event, move |_, _| {
                sink.lock().unwrap().push(name.clone())
            })
        });
    }
    // what the game registers before a mode starts stays when the mode ends
    g.with_ctx(update_event_baseline);
    g.enter_shot(true);
    g.frames(1);
    let events = g.events();
    assert!(
        events.contains("enter-up"),
        "the parallel key is only registered in view"
    );
    assert!(
        !events.contains("a") && !events.contains("z"),
        "no aim, no undo"
    );
    g.press("escape");
    g.frames(2);
    assert_eq!(g.mode(), None, "end_mode");
    assert!(g.camera_states().contains(&"last_scene".to_string()));
    g.frames(1);
    assert_eq!(*closed.lock().unwrap(), ["close-scene", "stop"]);
}

#[test]
fn view_only_enter_toggles_parallel_mode() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.with_ctx(|ctx| with_mode::<ShotMode, _>(ctx, Mode::shot, |m| m.view_only = true));
    g.enter_shot(true);
    g.frames(1);
    g.press("enter-up");
    g.frames(1);
    assert!(g.scene(|s| s.is_parallel_mode()));
    g.press("enter-up");
    g.frames(1);
    assert!(!g.scene(|s| s.is_parallel_mode()));
    // Leaving the mode while parallel leaves parallel mode.
    g.press("enter-up");
    g.frames(1);
    assert!(g.scene(|s| s.is_parallel_mode()));
    g.change(Mode::aim, ModeArgs::none());
    assert!(!g.scene(|s| s.is_parallel_mode()));
}

#[test]
fn parallel_key_does_nothing_in_the_game() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(true);
    g.frames(1);
    assert!(!g.events().contains("enter-up"));
    g.press("enter-up");
    g.frames(1);
    assert!(!g.scene(|s| s.is_parallel_mode()));
}

#[test]
fn escape_in_the_game_quits_to_the_menu() {
    let mut g = Game::new("example", false, MultiSystem::new());
    g.enter_shot(false);
    g.frames(1);
    g.press("escape");
    g.frames(2);
    assert_eq!(g.mode(), Some(Mode::menu));
}

// ---------------------------------------------------------------------------
// Traces that need the whole game
// ---------------------------------------------------------------------------

#[test]
fn full_game_traces_replay() {
    // The traces of the calculate and shot modes run through the whole game, frame by
    // frame, in `tests/g16_traces.rs`; the three with `sim_delay_frames` hold the
    // simulation thread back like the oracle does (`SimulationHold`).
    const REPLAYS: &str = include_str!("g16_traces.rs");
    for name in [
        "shot_cycle",
        "game_over",
        "view_shots",
        "calculate_keys",
        "calculate_escape",
        "purgatory_calculate",
    ] {
        assert!(
            pooltool::testkit::fixtures::path(&format!("gui/traces/{name}.json")).exists(),
            "{name}: the trace is missing"
        );
        assert!(
            REPLAYS.contains(&format!("fn {name}_matches_o03()"))
                && REPLAYS.contains(&format!("replay({name:?});")),
            "tests/g16_traces.rs does not replay the trace {name}"
        );
    }
}
