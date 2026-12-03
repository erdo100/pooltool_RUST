//! The harness of the G16 tests: a headless app, the lock, and the helpers that the
//! tests of `g16.rs` and `g16_traces.rs` share.
#![allow(dead_code)]

use std::sync::{Mutex, MutexGuard};

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::GameplayConfig;
use pooltool::game::datatypes::GameType;
use pooltool::objects::cue::datatypes::CueState;
use pooltool::objects::table::collection::TableName;
use pooltool::system::System;
use pooltool_gui::animate::{Game, Interface, ShotViewer, ShowBaseConfig, detach_ruleset};
use pooltool_gui::globals::Global;
use pooltool_gui::modes::datatypes::{
    Mode, ModeArgs, change_mode, current_mode, last_mode, update_event_baseline,
};
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::playback::PlaybackState;
use pooltool_gui::scene::SceneController;
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
use pooltool_gui::tasks;

/// One app at a time: the scene shares nodes of the world, and `Global.game` is a
/// thread-local that a test of another thread must not see.
static LOCK: Mutex<()> = Mutex::new(());

/// The lock of the tests that make an app themselves.
pub fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn isolate() {
    static READY: std::sync::Once = std::sync::Once::new();
    pooltool::testkit::isolate_config();
    READY.call_once(|| {
        pooltool::physics::resolve::resolver::Resolver::default(false).unwrap();
        pooltool::physics::resolve::resolver::Resolver::default(true).unwrap();
    });
}

/// An app with the asset loader and the Panda runtime, no window, no GPU.
pub fn loader_app() -> App {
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

/// A headless app on a clock that goes `dt` seconds per frame, and the lock.
pub struct Rig {
    pub app: App,
    dt: f64,
    _guard: MutexGuard<'static, ()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        // `Global.game` outlives a test in its thread-local.
        detach_ruleset();
    }
}

impl Rig {
    pub fn new(dt: f64) -> Rig {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        isolate();
        detach_ruleset();
        let mut app = loader_app();
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            clock.set_mode(ClockMode::NonRealTime);
            clock.set_dt(dt);
        }
        Rig {
            app,
            dt,
            _guard: guard,
        }
    }

    /// The clock goes `dt` seconds per frame again. The interface asks for a limited
    /// clock (`setMode(MLimited)`); the conftest and the trace generator keep the clock
    /// at non-real time instead ("pooltool's own calls are recorded, not applied").
    pub fn pin_clock(&mut self) {
        let dt = self.dt;
        let mut rt = self.app.world_mut().resource_mut::<PandaRuntime>();
        let clock = rt.task_mgr.clock_mut();
        clock.set_mode(ClockMode::NonRealTime);
        clock.set_dt(dt);
    }

    pub fn ctx(&mut self) -> Ctx<'_> {
        Ctx::new(self.app.world_mut())
    }

    /// `Interface(config)`, then `Global.mode_mgr.update_event_baseline()` (the
    /// `interface` fixture of the conftest).
    pub fn interface(&mut self, config: ShowBaseConfig) -> Interface {
        let interface = Interface::new(&mut self.ctx(), config).unwrap();
        self.pin_clock();
        update_event_baseline(&mut self.ctx());
        interface
    }

    pub fn game(&mut self) -> Game {
        let game = Game::new(&mut self.ctx(), ShowBaseConfig::default()).unwrap();
        self.pin_clock();
        game
    }

    pub fn viewer(&mut self) -> ShotViewer {
        let viewer = ShotViewer::new(&mut self.ctx(), None).unwrap();
        self.pin_clock();
        viewer
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.update();
        }
    }

    /// `advance(frames)` of the conftest: the clock and the interval manager step.
    pub fn advance(&mut self, n: usize) {
        self.frames(n);
    }

    pub fn throw(&mut self, event: &str) {
        self.app
            .world_mut()
            .resource_mut::<PandaRuntime>()
            .input
            .throw_event(event, Vec::new());
    }

    /// `Global.base.messenger.send(event)`: the handlers run at once.
    pub fn send(&mut self, event: &str) {
        pooltool_gui::panda::messenger::send(&mut self.ctx(), event, &[]);
    }

    pub fn accepts(&mut self, event: &str) -> bool {
        self.app
            .world()
            .resource::<PandaRuntime>()
            .messenger
            .is_accepting(event)
    }

    pub fn has_task(&mut self, name: &str) -> bool {
        tasks::has(&mut self.ctx(), name)
    }

    pub fn mode(&mut self) -> Option<Mode> {
        current_mode(&mut self.ctx())
    }

    pub fn last_mode(&mut self) -> Option<Mode> {
        last_mode(&mut self.ctx())
    }

    pub fn global(&self) -> &Global {
        self.app.world().resource::<Global>()
    }

    pub fn scene<R>(&self, f: impl FnOnce(&SceneController) -> R) -> R {
        f(self.global().get::<SceneController>().expect("scene"))
    }

    pub fn with_scene<R>(&mut self, f: impl FnOnce(&mut Ctx, &mut SceneController) -> R) -> R {
        self.ctx()
            .slot_scope::<SceneController, _>(f)
            .expect("scene")
    }

    pub fn change(&mut self, mode: Mode, enter: ModeArgs) {
        change_mode(&mut self.ctx(), mode, ModeArgs::none(), enter);
    }

    pub fn cue_visible(&mut self) -> bool {
        self.with_scene(|ctx, scene| scene.cue().visible(ctx.world()).unwrap())
    }

    /// State, time, speed, loop and start of the playback of the scene.
    pub fn playback(&self) -> (PlaybackState, f64, f64, bool, f64) {
        self.scene(|s| {
            let p = s.playback.as_ref().expect("playback");
            (p.state(), p.t(), p.speed(), p.loop_(), p.start())
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.global().win.size()
    }
}

pub fn gameplay(game_type: GameType, table_name: TableName, enforce_rules: bool) -> GameplayConfig {
    GameplayConfig {
        game_type,
        table_name,
        enforce_rules,
        three_dimensional: false,
        cue_collision: true,
    }
}

/// The example shot at `V0`, simulated.
pub fn simulated_example(v0: f64) -> System {
    let mut shot = System::example().unwrap();
    shot.cue.set_state(CueState {
        V0: Some(v0),
        ..Default::default()
    });
    pooltool::evolution::event_based::simulate::simulate_in_place(&mut shot, &Default::default())
        .unwrap();
    shot
}
