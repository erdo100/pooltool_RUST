//! Package G12: the mode machinery (`ani/modes/datatypes.py`, `purgatory`,
//! `cam_load`, `cam_save`, `game_over`, `menu`).
//!
//! Headless: the Panda runtime without a window. The expected behavior comes
//! from the Python source and the traces of O03 (`fixtures/gui/traces`:
//! `purgatory`, `cam_slots`, `cam_load_escape`, `menu_escape_quit`,
//! `quit_flows`); the traces themselves need the whole game (aim, shot, HUD)
//! and are replayed by `tests/g16_traces.rs` (`replay_of_the_mode_traces` below
//! checks that every trace named here has its replay there).

use std::any::Any;
use std::sync::{Arc, Mutex};

use bevy::app::AppExit;
use bevy::prelude::*;
use pooltool_gui::action::Action;
use pooltool_gui::camera::Camera;
use pooltool_gui::globals::Global;
use pooltool_gui::modes::cam_load::CamLoadMode;
use pooltool_gui::modes::cam_save::CamSaveMode;
use pooltool_gui::modes::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager,
    add_shared_task, change_mode, current_mode, get_keymap, init_modes, last_mode, start_mode,
    update_event_baseline, with_mgr, with_mode,
};
use pooltool_gui::modes::game_over::{GameOverMode, GameSummary};
use pooltool_gui::modes::menu::{MenuBackend, MenuMode};
use pooltool_gui::modes::purgatory::PurgatoryMode;
use pooltool_gui::modes::{all_modes, cam_load, cam_save, menu, purgatory};
use pooltool_gui::panda::messenger::{self, EventParam};
use pooltool_gui::panda::task::TaskStatus;
use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::tasks;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

type Log = Arc<Mutex<Vec<String>>>;

fn log_of(app: &App) -> Vec<String> {
    app.world().resource::<TestLog>().0.lock().unwrap().clone()
}

#[derive(Resource, Clone)]
struct TestLog(Log);

fn note(ctx: &mut Ctx, text: &str) {
    let log = ctx.world().resource::<TestLog>().0.clone();
    log.lock().unwrap().push(text.to_string());
}

/// A mode of the test: records `enter` and `exit`, listens to key `x`, and
/// adds the shared task when it asks for it.
struct TestMode {
    base: ModeBase,
    name: Mode,
    shared: bool,
}

const TEST_KEYMAP: &[(Action, bool)] = &[
    (Action::quit, false),
    (Action::introspect, false),
    (Action::show_help, false),
    (Action::cam_load, false),
    (Action::cam_save, false),
    (Action::aim, false),
];

impl BaseMode for TestMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let load = args.take::<AimEnter>();
        note(
            ctx,
            &format!(
                "enter {} {:?}",
                self.name.value(),
                load.map(|a| a.load_prev_cam)
            ),
        );
        self.base.register_keymap_event(ctx, "x", Action::aim, true);
        for (key, action) in [
            ("escape", Action::quit),
            ("i", Action::introspect),
            ("h", Action::show_help),
            ("2", Action::cam_load),
            ("1", Action::cam_save),
        ] {
            self.base.register_keymap_event(ctx, key, action, true);
        }
        if self.shared {
            let keymap = self.base.keymap();
            add_shared_task(ctx, keymap);
        }
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        note(ctx, &format!("exit {}", self.name.value()));
        tasks::remove(ctx, "shared_task");
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn test_mode(name: Mode, shared: bool) -> Box<dyn BaseMode> {
    Box::new(TestMode {
        base: ModeBase::new(name, TEST_KEYMAP).unwrap(),
        name,
        shared,
    })
}

fn aim_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    test_mode(Mode::aim, true)
}
fn view_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    test_mode(Mode::view, true)
}
fn menu_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
    test_mode(Mode::menu, false)
}

fn app_with(modes: Vec<(Mode, ModeFactory)>) -> App {
    let mut app = App::new();
    app.add_plugins(PandaRuntimePlugin);
    app.insert_resource(TestLog(Log::default()));
    let mut ctx = Ctx::new(app.world_mut());
    ctx.global().register(ModeManager::new(modes));
    init_modes(&mut ctx);
    app
}

fn test_app() -> App {
    app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::view, view_factory),
        (Mode::menu, menu_factory),
    ])
}

fn with_ctx<R>(app: &mut App, f: impl FnOnce(&mut Ctx) -> R) -> R {
    let mut ctx = Ctx::new(app.world_mut());
    f(&mut ctx)
}

fn press(app: &mut App, event: &str) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .throw_event(event, Vec::new());
}

fn events(app: &mut App) -> Vec<String> {
    with_ctx(app, |ctx| ctx.runtime().messenger.get_events())
}

fn mode_of(app: &mut App) -> Option<Mode> {
    with_ctx(app, current_mode)
}

fn change(app: &mut App, mode: Mode) {
    with_ctx(app, |ctx| {
        change_mode(ctx, mode, ModeArgs::none(), ModeArgs::none())
    });
}

fn add_camera(app: &mut App) {
    with_ctx(app, |ctx| {
        let mut cam = Camera::new();
        cam.init(ctx).unwrap();
        ctx.global().register(cam);
    });
}

fn camera_states(app: &mut App) -> Vec<String> {
    with_ctx(app, |ctx| {
        ctx.global()
            .get::<Camera>()
            .unwrap()
            .states
            .keys()
            .cloned()
            .collect()
    })
}

// ---------------------------------------------------------------------------
// The machine
// ---------------------------------------------------------------------------

#[test]
fn change_mode_runs_exit_then_enter_and_keeps_last_mode() {
    let mut app = test_app();
    change(&mut app, Mode::aim);
    assert_eq!(mode_of(&mut app), Some(Mode::aim));
    assert_eq!(with_ctx(&mut app, last_mode), None);

    change(&mut app, Mode::view);
    assert_eq!(mode_of(&mut app), Some(Mode::view));
    assert_eq!(with_ctx(&mut app, last_mode), Some(Mode::aim));
    assert_eq!(
        log_of(&app),
        ["enter aim None", "exit aim", "enter view None"]
    );
}

#[test]
fn events_after_the_baseline_go_with_the_mode() {
    let mut app = test_app();
    with_ctx(&mut app, |ctx| {
        tasks::register_event(ctx, "baseline-event", |_, _| {});
        update_event_baseline(ctx);
        assert_eq!(
            ctx.runtime().messenger.get_events(),
            ["baseline-event"].map(String::from)
        );
    });
    change(&mut app, Mode::aim);
    let during = events(&mut app);
    assert!(during.contains(&"x".to_string()));
    assert!(during.contains(&"baseline-event".to_string()));

    change(&mut app, Mode::view);
    // The events of aim are gone, the ones of view are registered again.
    let after = events(&mut app);
    assert!(after.contains(&"baseline-event".to_string()));
    assert_eq!(after.iter().filter(|e| *e == "x").count(), 1);

    with_ctx(&mut app, |ctx| {
        pooltool_gui::modes::datatypes::end_mode(ctx, ModeArgs::none())
    });
    assert_eq!(events(&mut app), ["baseline-event"].map(String::from));
    assert_eq!(mode_of(&mut app), None);
}

#[test]
fn the_keymap_follows_events_and_is_reset_on_exit() {
    let mut app = test_app();
    change(&mut app, Mode::aim);
    let keymap = with_ctx(&mut app, get_keymap);
    assert!(!keymap.get(Action::aim));
    press(&mut app, "x");
    app.update();
    assert!(keymap.get(Action::aim));
    change(&mut app, Mode::view);
    assert!(!keymap.get(Action::aim), "reset_action_states after exit");
}

#[test]
fn shared_task_quit_closes_the_scene_and_goes_to_the_menu() {
    let mut app = test_app();
    with_ctx(&mut app, |ctx| {
        tasks::register_event(ctx, "close-scene", |ctx, _| note(ctx, "close-scene"));
        update_event_baseline(ctx);
    });
    change(&mut app, Mode::aim);
    press(&mut app, "escape");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::menu));
    assert_eq!(with_ctx(&mut app, last_mode), Some(Mode::aim));
    assert_eq!(
        log_of(&app),
        [
            "enter aim None",
            "close-scene",
            "exit aim",
            "enter menu None"
        ]
    );
}

#[test]
fn shared_task_introspect_and_help() {
    let mut app = test_app();
    with_ctx(&mut app, |ctx| {
        tasks::register_event(ctx, "toggle-help", |ctx, _| note(ctx, "toggle-help"));
        update_event_baseline(ctx);
    });
    change(&mut app, Mode::aim);
    let keymap = with_ctx(&mut app, get_keymap);
    press(&mut app, "i");
    app.update();
    assert!(!keymap.get(Action::introspect), "consumed");
    assert_eq!(
        with_ctx(&mut app, |c| with_mgr(c, |m| m.introspect_calls)),
        1
    );
    press(&mut app, "h");
    app.update();
    assert!(log_of(&app).contains(&"toggle-help".to_string()));
    assert!(!keymap.get(Action::show_help));
}

#[test]
fn shared_task_cam_keys_enter_the_slot_modes_once() {
    let mut app = app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::cam_save, |_| test_mode(Mode::cam_save, true)),
        (Mode::cam_load, |_| test_mode(Mode::cam_load, true)),
        (Mode::menu, menu_factory),
    ]);
    change(&mut app, Mode::aim);
    press(&mut app, "1");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_save));
    assert_eq!(with_ctx(&mut app, last_mode), Some(Mode::aim));
    // Quirk: the mode was entered from inside the running shared task, so
    // Panda still found that task and the add of cam_save was skipped: key 2
    // leads nowhere (trace `cam_slots`, `cam_load_escape`).
    press(&mut app, "2");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_save));
    assert!(!with_ctx(&mut app, |c| tasks::has(c, "shared_task")));
}

#[test]
fn with_mode_reaches_the_concrete_mode() {
    let mut app = test_app();
    let name = with_ctx(&mut app, |ctx| {
        with_mode::<TestMode, _>(ctx, Mode::aim, |m| {
            m.shared = false;
            m.name
        })
    });
    assert_eq!(name, Some(Mode::aim));
    let wrong = with_ctx(&mut app, |ctx| {
        with_mode::<PurgatoryMode, _>(ctx, Mode::aim, |_| ())
    });
    assert_eq!(wrong, None);
}

#[test]
#[should_panic(expected = "KeyError")]
fn starting_a_mode_that_was_not_built_is_a_key_error() {
    let mut app = test_app();
    with_ctx(&mut app, |ctx| {
        start_mode(ctx, Mode::shot, ModeArgs::none())
    });
}

#[test]
fn all_modes_lists_the_modes_of_g12() {
    let modes: Vec<Mode> = all_modes().iter().map(|(m, _)| *m).collect();
    for m in [
        Mode::cam_load,
        Mode::cam_save,
        Mode::game_over,
        Mode::menu,
        Mode::purgatory,
    ] {
        assert!(modes.contains(&m), "{m:?}");
    }
}

// ---------------------------------------------------------------------------
// Purgatory (trace `purgatory`)
// ---------------------------------------------------------------------------

fn purgatory_app() -> App {
    pooltool::testkit::isolate_config();
    app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::purgatory, PurgatoryMode::factory),
    ])
}

fn overlay_visible(app: &mut App) -> bool {
    with_ctx(app, |ctx| {
        with_mode::<PurgatoryMode, _>(ctx, Mode::purgatory, |m| m.dim_overlay.is_visible())
    })
    .unwrap()
}

#[test]
fn purgatory_resumes_on_click_and_follows_the_window_for_the_frame_rate() {
    let mut app = purgatory_app();
    change(&mut app, Mode::aim);
    // The window loses the foreground: purgatory (animate.window_task).
    app.world_mut().resource_mut::<Global>().win.foreground = false;
    change(&mut app, Mode::purgatory);
    assert!(overlay_visible(&mut app));
    assert_eq!(
        with_ctx(&mut app, |ctx| ctx.runtime().messenger.get_events()),
        ["mouse1-up", "mouse1-down"].map(String::from)
    );

    app.update();
    let (fps, fps_inactive) = purgatory::graphics_fps();
    assert_eq!(with_ctx(&mut app, |c| c.clock().frame_rate()), fps_inactive);

    // The window is active again, but nothing resumes without a click.
    app.world_mut().resource_mut::<Global>().win.foreground = true;
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::purgatory));
    assert_eq!(with_ctx(&mut app, |c| c.clock().frame_rate()), fps);

    press(&mut app, "mouse1-down");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::purgatory));
    press(&mut app, "mouse1-up");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::aim));
    assert_eq!(with_ctx(&mut app, last_mode), Some(Mode::purgatory));
    assert!(!overlay_visible_after_exit(&mut app));
    assert_eq!(with_ctx(&mut app, |c| c.clock().frame_rate()), fps);
    assert!(!with_ctx(&mut app, |c| tasks::has(c, "purgatory_task")));
}

fn overlay_visible_after_exit(app: &mut App) -> bool {
    overlay_visible(app)
}

// ---------------------------------------------------------------------------
// Camera slots (traces `cam_slots`, `cam_load_escape`)
// ---------------------------------------------------------------------------

fn slot_app() -> App {
    let mut app = app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::view, view_factory),
        (Mode::cam_save, CamSaveMode::factory),
        (Mode::cam_load, CamLoadMode::factory),
    ]);
    add_camera(&mut app);
    app
}

#[test]
fn cam_save_stores_the_slot_under_the_pointer_and_returns_with_load_prev_cam() {
    let mut app = slot_app();
    change(&mut app, Mode::aim);
    press(&mut app, "1");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_save));

    let specs = with_ctx(&mut app, |ctx| {
        with_mode::<CamSaveMode, _>(ctx, Mode::cam_save, |m| {
            m.cam_save_slots.as_ref().unwrap().buttons().to_vec()
        })
    })
    .unwrap();
    assert_eq!(specs.len(), 9);
    assert_eq!(specs[0].text[2], "write");
    with_ctx(&mut app, |ctx| {
        with_mode::<CamSaveMode, _>(ctx, Mode::cam_save, |m| m.update_save_selection(Some(3)))
    });
    press(&mut app, "1-up");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::aim));
    assert_eq!(camera_states(&mut app), ["save_3"]);
    assert_eq!(
        log_of(&app).last().map(String::as_str),
        Some("enter aim Some(true)")
    );
}

#[test]
fn cam_save_without_a_slot_stores_nothing() {
    let mut app = slot_app();
    change(&mut app, Mode::view);
    press(&mut app, "1");
    app.update();
    press(&mut app, "1-up");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::view));
    assert!(camera_states(&mut app).is_empty());
    assert_eq!(
        log_of(&app).last().map(String::as_str),
        Some("enter view None"),
        "no load_prev_cam from the view mode"
    );
}

#[test]
fn cam_load_rewrites_aim_to_view_and_loads_the_slot() {
    let mut app = slot_app();
    with_ctx(&mut app, |ctx| {
        ctx.slot_scope::<Camera, _>(|ctx, cam| {
            cam.store_state(ctx.world(), "save_2", false).unwrap();
        })
    });
    change(&mut app, Mode::aim);
    press(&mut app, "2");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_load));
    assert_eq!(
        with_ctx(&mut app, last_mode),
        Some(Mode::view),
        "aim became view"
    );
    let verbs: Vec<String> = with_ctx(&mut app, |ctx| {
        with_mode::<CamLoadMode, _>(ctx, Mode::cam_load, |m| {
            m.cam_load_slots
                .as_ref()
                .unwrap()
                .buttons()
                .iter()
                .map(|b| b.text[2].clone())
                .collect()
        })
    })
    .unwrap();
    assert_eq!(verbs[1], "load");
    assert_eq!(verbs[0], "empty");

    with_ctx(&mut app, |ctx| {
        with_mode::<CamLoadMode, _>(ctx, Mode::cam_load, |m| m.update_load_selection(Some(2)))
    });
    press(&mut app, "2-up");
    app.update();
    // The load from aim ends in view mode (the lie of cam_load.enter).
    assert_eq!(mode_of(&mut app), Some(Mode::view));
}

#[test]
fn escape_in_a_slot_mode_does_nothing() {
    // The shared task of the slot mode was not added (the old one is still
    // registered, `tasks.add` finds it), and the slot modes themselves have no
    // task that reads `quit`: escape only sets the flag (trace `cam_slots`).
    let mut app = slot_app();
    change(&mut app, Mode::view);
    press(&mut app, "2");
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_load));
    press(&mut app, "escape");
    app.update();
    app.update();
    assert_eq!(mode_of(&mut app), Some(Mode::cam_load));
    let keymap = with_ctx(&mut app, get_keymap);
    assert!(keymap.get(Action::quit));
}

// ---------------------------------------------------------------------------
// Menu mode (traces `menu_escape_quit`, `menu_n_in_entry`)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FakeMenu {
    current: Mutex<Option<String>>,
    focused: Mutex<bool>,
    calls: Mutex<Vec<String>>,
}

struct FakeBackend(Arc<FakeMenu>);

impl MenuBackend for FakeBackend {
    fn current_menu(&self, _ctx: &mut Ctx) -> Option<String> {
        self.0.current.lock().unwrap().clone()
    }
    fn show_menu(&self, _ctx: &mut Ctx, name: &str) {
        *self.0.current.lock().unwrap() = Some(name.to_string());
        self.0.calls.lock().unwrap().push(format!("show {name}"));
    }
    fn hide_all(&self, _ctx: &mut Ctx) {
        self.0.calls.lock().unwrap().push("hide_all".into());
    }
    fn unfocus_input(&self, _ctx: &mut Ctx) -> bool {
        std::mem::take(&mut *self.0.focused.lock().unwrap())
    }
    fn scroll_pages(&self, _ctx: &mut Ctx, pages: i32) {
        self.0.calls.lock().unwrap().push(format!("scroll {pages}"));
    }
}

/// `menu_app` hands its backend to the menu factory through one static slot,
/// so two tests that build a menu at the same time would build each other's
/// menu (the slot of the second overwrites the first before its factory runs:
/// the first test then saw two "show main_menu" calls on Linux). The tests
/// that use `menu_app` hold this lock for their whole run.
static MENU_APP_LOCK: Mutex<()> = Mutex::new(());

fn menu_app() -> (App, Arc<FakeMenu>, std::sync::MutexGuard<'static, ()>) {
    let guard = MENU_APP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = Arc::new(FakeMenu::default());
    let mut app = test_app();
    // Replace the test menu by the real MenuMode over the fake backend.
    let backend: Arc<dyn MenuBackend> = Arc::new(FakeBackend(fake.clone()));
    with_ctx(&mut app, |ctx| {
        ctx.global().register(ModeManager::new(vec![
            (Mode::aim, aim_factory as ModeFactory),
            (Mode::menu, aim_factory), // placeholder, replaced below
        ]));
    });
    // A manager that builds the real menu mode from the backend: the factory
    // is a plain fn, so the backend travels through a static slot.
    static BACKEND: Mutex<Option<Arc<dyn MenuBackend>>> = Mutex::new(None);
    *BACKEND.lock().unwrap() = Some(backend);
    fn factory(_: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(MenuMode::new(BACKEND.lock().unwrap().clone().unwrap()))
    }
    with_ctx(&mut app, |ctx| {
        ctx.global().register(ModeManager::new(vec![
            (Mode::aim, aim_factory as ModeFactory),
            (Mode::menu, factory),
        ]));
        init_modes(ctx);
    });
    (app, fake, guard)
}

#[test]
fn menu_shows_main_menu_scrolls_starts_a_game_and_hides_on_exit() {
    let (mut app, fake, _lock) = menu_app();
    with_ctx(&mut app, |ctx| {
        tasks::register_event(ctx, "enter-game", |ctx, _| note(ctx, "enter-game"));
        update_event_baseline(ctx);
    });
    change(&mut app, Mode::menu);
    assert_eq!(fake.calls.lock().unwrap().as_slice(), ["show main_menu"]);
    assert!(with_ctx(&mut app, |c| tasks::has(c, "menu_task")));

    press(&mut app, "wheel_down");
    app.update();
    press(&mut app, "wheel_up");
    app.update();
    assert_eq!(
        fake.calls.lock().unwrap()[1..],
        ["scroll 1", "scroll -1"].map(String::from)
    );
    let keymap = with_ctx(&mut app, get_keymap);
    assert!(!keymap.get(Action::scroll_up), "consumed");

    press(&mut app, "n");
    app.update();
    assert!(log_of(&app).contains(&"enter-game".to_string()));
    assert!(
        !with_ctx(&mut app, |c| tasks::has(c, "menu_task")),
        "task.done"
    );

    change(&mut app, Mode::aim);
    assert_eq!(fake.calls.lock().unwrap().last().unwrap(), "hide_all");
}

#[test]
fn escape_in_the_menu_unfocuses_an_input_first_and_quits_otherwise() {
    let (mut app, fake, _lock) = menu_app();
    change(&mut app, Mode::menu);
    *fake.focused.lock().unwrap() = true;
    press(&mut app, "escape");
    app.update();
    let keymap = with_ctx(&mut app, get_keymap);
    assert!(!keymap.get(Action::exit), "the escape was used up");
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());

    press(&mut app, "escape-up");
    app.update();
    press(&mut app, "escape");
    app.update();
    assert!(!app.world().resource::<Messages<AppExit>>().is_empty());
}

// ---------------------------------------------------------------------------
// Game over
// ---------------------------------------------------------------------------

#[test]
fn game_over_builds_and_removes_its_screen() {
    let mut app = app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::game_over, GameOverMode::factory),
    ]);
    with_ctx(&mut app, |ctx| {
        ctx.global().register(GameSummary {
            winner: Some("Player 1".into()),
            scores: vec![("Player 1".into(), 2), ("Player 2".into(), 1)],
        });
    });
    change(&mut app, Mode::game_over);
    let (title, texts, visible) = with_ctx(&mut app, |ctx| {
        with_mode::<GameOverMode, _>(ctx, Mode::game_over, |m| {
            let menu = m.game_over_menu.as_ref().unwrap();
            (menu.title.clone(), m.text.len(), menu.is_visible())
        })
    })
    .unwrap();
    assert_eq!(title, "Game over! Player 1 wins!");
    assert_eq!(texts, 3);
    assert!(visible);
    assert_eq!(events(&mut app), ["escape"]);
    press(&mut app, "escape");
    app.update();
    assert!(
        with_ctx(&mut app, get_keymap).get(Action::quit),
        "set, never consumed"
    );
    change(&mut app, Mode::aim);
    let gone = with_ctx(&mut app, |ctx| {
        with_mode::<GameOverMode, _>(ctx, Mode::game_over, |m| {
            m.game_over_menu.is_none() && m.text.is_empty()
        })
    });
    assert_eq!(gone, Some(true));
}

// ---------------------------------------------------------------------------
// Needs the missing inputs
// ---------------------------------------------------------------------------

fn real_menu_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        bevy::asset::AssetPlugin::default(),
        PandaRuntimePlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    app.init_resource::<pooltool_gui::panda::text::FontPool>();
    app.insert_resource(TestLog(Log::default()));
    with_ctx(&mut app, |ctx| {
        ctx.global().register(ModeManager::new(vec![
            (Mode::aim, aim_factory as ModeFactory),
            (Mode::menu, MenuMode::factory),
        ]));
        init_modes(ctx);
    });
    app
}

#[test]
fn menu_mode_over_the_menu_registry() {
    // MenuMode::factory over the real registry: main menu shown on enter, the
    // wheel scrolls the area by a page, escape quits (trace menu_escape_quit),
    // `n` starts the game (Q-GU15, trace menu_n_in_entry).
    use pooltool_gui::menu::MenuRegistry;
    let mut app = real_menu_app();
    with_ctx(&mut app, |ctx| {
        tasks::register_event(ctx, "enter-game", |ctx, _| note(ctx, "enter-game"));
        update_event_baseline(ctx);
    });
    change(&mut app, Mode::menu);
    let name = MenuRegistry::get_current_menu(app.world()).map(|m| m.name());
    assert_eq!(name, Some("main_menu"));

    // Exit hides every menu.
    change(&mut app, Mode::aim);
    assert!(MenuRegistry::get_current_menu(app.world()).is_none());

    // Back in the menu mode, `n` sends enter-game and ends the menu task.
    change(&mut app, Mode::menu);
    press(&mut app, "n");
    app.update();
    app.update();
    let log = app.world().resource::<TestLog>().0.clone();
    assert!(log.lock().unwrap().contains(&"enter-game".to_string()));
    assert!(!with_ctx(&mut app, |c| tasks::has(c, "menu_task")));

    // Escape with nothing focused quits the application.
    change(&mut app, Mode::aim);
    change(&mut app, Mode::menu);
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());
    press(&mut app, "escape");
    app.update();
    app.update();
    assert!(!app.world().resource::<Messages<AppExit>>().is_empty());
}

#[test]
fn slot_buttons_and_overlays_are_real_widgets() {
    // The nine buttons of cam_save/cam_load with their WITHIN/WITHOUT bindings:
    // the pointer over a button picks the slot, leaving it clears the pick.
    use pooltool_gui::panda::directgui::item;
    use pooltool_gui::panda::directgui::option_menu::{WITHIN, WITHOUT};
    use pooltool_gui::panda::messenger;
    let mut app = real_menu_app();
    let selection = Arc::new(Mutex::new(None));
    let overlay = with_ctx(&mut app, |ctx| {
        let mut overlay =
            pooltool_gui::modes::datatypes::Overlay::new(ctx, "t", [0.0, 0.0, 0.0, 0.2], [0.0; 3]);
        let specs = pooltool_gui::modes::datatypes::slot_button_specs(|s| s == 2, "load", "empty");
        overlay.add_slot_buttons(ctx, specs, Arc::clone(&selection));
        overlay.show(ctx);
        overlay
    });
    assert!(overlay.is_visible());
    assert_eq!(overlay.button_widgets().len(), 9);
    let third = overlay.button_widgets()[2];
    let within = item::item(app.world(), third.0).event(WITHIN);
    let without = item::item(app.world(), third.0).event(WITHOUT);
    with_ctx(&mut app, |ctx| messenger::send(ctx, &within, &[]));
    assert_eq!(*selection.lock().unwrap(), Some(3));
    with_ctx(&mut app, |ctx| messenger::send(ctx, &without, &[]));
    assert_eq!(*selection.lock().unwrap(), None);
}

/// The traces of O03 that exercise the modes of this package. They need the whole game,
/// so `tests/g16_traces.rs` replays them frame by frame against the real modes of G12 to
/// G15; this test keeps that list and the replays together: a trace of the index that is
/// named here and has no replay fails, as does a replay without its trace.
#[test]
fn replay_of_the_mode_traces() {
    const REPLAYS: &str = include_str!("g16_traces.rs");
    let index = pooltool::testkit::fixtures::load_json("gui/traces/index.json");
    let in_index: Vec<&str> = index["scenarios"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    for name in [
        "purgatory",
        "purgatory_calculate",
        "cam_slots",
        "cam_slots_shot",
        "cam_load_escape",
        "quit_flows",
        "game_over",
        "menu_escape_quit",
    ] {
        assert!(in_index.contains(&name), "{name} is not in the trace index");
        assert!(
            REPLAYS.contains(&format!("fn {name}_matches_o03()"))
                && REPLAYS.contains(&format!("replay({name:?});")),
            "tests/g16_traces.rs does not replay the trace {name}"
        );
    }
}

/// `GameOverMode.enter` with `Global.game` a nine-ball ruleset after the winning shot
/// (the game's wrapper reads the ruleset, `animate::game_summary`): title "Game over!
/// Player 1 wins!" and the points table.
#[test]
fn game_over_overlay_over_a_ruleset() {
    use pooltool::compat::python::Counter;
    use pooltool::game::datatypes::GameType;
    use pooltool::ruleset::datatypes::{Player, ShotInfo};
    use pooltool::ruleset::get_ruleset;
    use pooltool_gui::animate::{
        GameOverWithSummary, attach_ruleset, detach_ruleset, game_summary,
    };

    let (one, two) = (Player::new("Player 1"), Player::new("Player 2"));
    let mut game = get_ruleset(GameType::NINEBALL, true)(None);
    game.base_mut().players = vec![one.clone(), two];
    game.base_mut().score = Counter::from_pairs([("Player 1", 4), ("Player 2", 1)]);
    game.base_mut().shot_info = Some(ShotInfo {
        player: one.clone(),
        legal: true,
        reason: String::new(),
        turn_over: false,
        game_over: true,
        winner: Some(one),
        score: Counter::new(),
        rerack: false,
    });
    attach_ruleset(game);
    assert_eq!(
        game_summary(),
        GameSummary {
            winner: Some("Player 1".into()),
            scores: vec![("Player 1".into(), 4), ("Player 2".into(), 1)],
        }
    );

    let mut app = app_with(vec![
        (Mode::aim, aim_factory as ModeFactory),
        (Mode::game_over, GameOverWithSummary::factory),
    ]);
    change(&mut app, Mode::game_over);
    let (title, texts, visible) = with_ctx(&mut app, |ctx| {
        with_mode::<GameOverMode, _>(ctx, Mode::game_over, |m| {
            let menu = m.game_over_menu.as_ref().unwrap();
            (menu.title.clone(), m.text.len(), menu.is_visible())
        })
    })
    .unwrap();
    detach_ruleset();
    assert_eq!(title, "Game over! Player 1 wins!");
    assert_eq!(texts, 3);
    assert!(visible);
}

#[allow(dead_code)]
fn unused(_: KeymapHandle, _: EventParam, _: TaskStatus) {
    let _ = messenger::send;
    let _ = (cam_load::TITLE, cam_save::TITLE, menu::DEFAULT_KEYMAP);
}
