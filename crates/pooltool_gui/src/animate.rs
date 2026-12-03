//! Port of pooltool/ani/animate.py
//!
//! The game flow: [`Interface`] (what `ShowBase` plus pooltool's set-up is in
//! Python), its three users [`Game`] (`run-pooltool`), [`ShotViewer`] (`pt.show`)
//! and [`FrameStepper`] (offscreen frame by frame), the window task and the
//! order of set-up and tear-down.
//!
//! # From Python to Rust
//!
//! | Python | Rust |
//! |---|---|
//! | `ShowBaseConfig`, `ShowBaseConfig.default()`, `DEFAULT_FBF_CONFIG` | [`ShowBaseConfig`], [`ShowBaseConfig::default`], [`DEFAULT_FBF_CONFIG`] |
//! | `Interface(ShowBase)` | [`Interface`]: the Bevy `App` is the `ShowBase`; [`Interface::new`] does what `__init__` does after the window exists |
//! | `Interface.close_scene`, `create_scene`, `monitor`, `increment_frame` | associated functions and tasks of the same names |
//! | `window_task` | [`window_task`] (decisions in [`enters_purgatory`] and [`window_task_resize`]) |
//! | `Game._create_system`, `_enter_game`, `attach_system`, `attach_ruleset` | [`create_system`], [`Game::enter_game`], [`attach_system`], [`attach_ruleset`] |
//! | `Game.start` (`taskMgr.run()`) | the caller's `App::run()`; [`build_app`] makes the app |
//! | `ShotViewer.show` | [`ShotViewer::show`] up to `taskMgr.run()`, which `interact::show` does |
//! | `FrameStepper.iterator` | [`FrameStepper::iterator`] and [`FrameIterator`] |
//! | `boop(frames)` | [`boop`] |
//! | the module singletons `visual`, `hud`, `cue_avoid`, `cam` | slots of `Global`, registered by [`Interface::new`] (the singletons that Python has from its imports) |
//! | the module singleton `multisystem` | [`SceneController::multisystem`] (port/gui.md 4), reached with [`with_multisystem`] |
//! | `Global.game` | [`attach_ruleset`], [`with_game`], and the adapter [`GameAdapter`] for the HUD, the shot mode and the modes of G14 (see there) |
//!
//! # What differs from Python
//!
//! * **`Global.game` is a thread-local** ([`GameAdapter`]): `Box<dyn Ruleset>` is not
//!   `Send + Sync`, so it cannot be a slot of `Global`. The HUD, the aim mode, the shot
//!   mode and the modes of G14 each ask for an accessor; [`install_singletons`] gives
//!   all of them the same game.
//! * **`_enter_game` does not simulate `System.example()`** (decision D3: nothing to
//!   compile), and `boop` renders nothing: the overlay "Compiling simulation code..." is
//!   shown and hidden in the same call, as in the traces.
//! * **`close_scene` parks the camera node below `render` first.** Python's `removeNode`
//!   detaches a subtree and the camera (a child of the fixation) lives on; here removing
//!   a node removes its descendants.
//! * **The game over screen reads a summary slot** that [`GameOverWithSummary`] fills from
//!   the ruleset when the mode is entered (the mode of G12 cannot read the ruleset).
//! * **The shot mode is wrapped** ([`ShotWithCollisions`]) until `modes/shot.rs` calls the
//!   real `cue_avoid.init_collisions()`.
//! * **The window loop is Bevy's**: `Game.start` / `taskMgr.run()` is `App::run`
//!   ([`run_game`]); a handler that fails ends the application with an error exit
//!   ([`fatal`]) where an exception ends Panda's `taskMgr.run()`.
//! * **`FrameStepper` needs the offscreen `App` of G20** (`image/interface.rs`):
//!   [`FrameStepper::setup_iteration`] and [`FrameIterator::next_frame`] work on any app
//!   that has made an [`Interface`].

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::*;
use pooltool::config::{GameplayConfig, GraphicsConfig, settings};
use pooltool::error::{Error, Result};
use pooltool::layouts::get_rack;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::prebuilt_specs;
use pooltool::objects::table::datatypes::Table;
use pooltool::ruleset::{Player, Ruleset, ShotConstraints, get_ruleset};
use pooltool::system::{MultiSystem, System};
use pooltool::utils::{Run, TableValue, get_total_memory_usage, human_readable_file_size};

use crate::camera::{Camera, CameraState};
use crate::collision::{self, CueAvoid};
use crate::constants::MENU_TEXT_SCALE;
use crate::globals::update_aspect2d;
use crate::hud::{Hud, HudElement};
use crate::menu::MenuRegistry;
use crate::modes::call_shot::{GameAccess, GameHandle};
use crate::modes::datatypes::{
    BaseMode, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager, change_mode, current_mode,
    get_keymap, init_modes, last_mode, update_event_baseline, with_mode,
};
use crate::modes::game_over::GameSummary;
use crate::modes::shot::{GameSlot, ShotEnter, ShotExit, ShotExitKey, ShotGame, ShotMode};
use crate::objects::datatypes::{Render, RenderError};
use crate::panda::clock::ClockMode;
use crate::panda::gui2d::OnscreenTextOptions;
use crate::panda::task::{Task, TaskStatus};
use crate::panda::text::assembler::Alignment;
use crate::panda::window::WindowProperties;
use crate::panda::{Ctx, NodePath};
use crate::scene::SceneController;
use crate::simplepbr::SimplePbrSettings;
use crate::tasks;
use crate::utils::gui::{TextOverlay, TextOverlayOptions, custom_onscreen_text};

// ---------------------------------------------------------------------------
// ShowBaseConfig
// ---------------------------------------------------------------------------

/// `window_type` of `ShowBase`: `"onscreen"` or `"offscreen"` (Python also
/// allows `None`, which means the same as the default of ShowBase: onscreen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowType {
    Onscreen,
    Offscreen,
}

/// `FrameBufferProperties` as far as pooltool sets them: every field is
/// "unset" until a setter is called, like Panda's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameBufferProperties {
    /// `setRgbColor(True)`.
    pub rgb_color: Option<bool>,
    /// `setRgbaBits(r, g, b, a)`.
    pub rgba_bits: Option<[u8; 4]>,
    /// `setDepthBits(n)`.
    pub depth_bits: Option<u8>,
}

/// `ShowBaseConfig` (an attrs class, all fields default to `None` / `False`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowBaseConfig {
    pub window_type: Option<WindowType>,
    pub window_size: Option<(u32, u32)>,
    pub fb_prop: Option<FrameBufferProperties>,
    pub monitor: bool,
}

impl ShowBaseConfig {
    /// `ShowBaseConfig()`: every field unset. (There is no `Default` impl on purpose:
    /// Python's `default()` is the onscreen configuration, see [`ShowBaseConfig::default`].)
    #[allow(clippy::new_without_default)]
    pub const fn new() -> ShowBaseConfig {
        ShowBaseConfig {
            window_type: None,
            window_size: None,
            fb_prop: None,
            monitor: false,
        }
    }

    /// `ShowBaseConfig.default()`: an onscreen window of the default size.
    #[allow(clippy::should_implement_trait)]
    pub const fn default() -> ShowBaseConfig {
        ShowBaseConfig {
            window_type: Some(WindowType::Onscreen),
            window_size: None,
            fb_prop: None,
            monitor: false,
        }
    }

    /// `attrs.evolve(config, monitor=monitor)`.
    pub const fn with_monitor(self, monitor: bool) -> ShowBaseConfig {
        ShowBaseConfig { monitor, ..self }
    }
}

/// `FBF_FBP`: RGB 8-8-8, no alpha, 24 bit depth.
pub const FBF_FBP: FrameBufferProperties = FrameBufferProperties {
    rgb_color: Some(true),
    rgba_bits: Some([8, 8, 8, 0]),
    depth_bits: Some(24),
};

/// `DEFAULT_FBF_CONFIG`: the offscreen configuration of `FrameStepper`.
pub const DEFAULT_FBF_CONFIG: ShowBaseConfig = ShowBaseConfig {
    window_type: Some(WindowType::Offscreen),
    window_size: None,
    fb_prop: Some(FBF_FBP),
    monitor: false,
};

/// The title of `ShotViewer.show`.
pub const DEFAULT_TITLE: &str = "Press <esc> to continue program execution";

/// Position of the viewer's title (`pos=(-1.55, -0.93)`, in `aspect2d`).
pub const TITLE_POS: (f32, f32) = (-1.55, -0.93);

/// Scale of the viewer's title: `menu_text_scale * 0.7`.
pub fn title_scale() -> f64 {
    MENU_TEXT_SCALE * 0.7
}

/// The frame rate of an offscreen `FrameStepper` ("Aim to render 10000 FPS so
/// the clock doesn't sleep between frames").
pub const FRAME_STEPPER_CLOCK_FPS: f64 = 10000.0;

/// The default size of `FrameStepper.iterator`: `(int(1.6 * 720), 720)`.
pub const FRAME_STEPPER_SIZE: (u32, u32) = (1152, 720);

/// The default `fps` of `FrameStepper.iterator`.
pub const FRAME_STEPPER_FPS: f64 = 30.0;

// ---------------------------------------------------------------------------
// multisystem and Global.game
// ---------------------------------------------------------------------------
//
// `multisystem` is the one of the scene (`SceneController::multisystem`, the module
// global of Python is not ported, port/gui.md 4).
//
// `Global.game` is the ruleset, a `Box<dyn Ruleset>`. The trait has no `Send + Sync`
// supertrait, so the box cannot sit in a `Global` slot (they require both). It lives
// in a thread-local owned by this module, and the GUI reaches it through [`with_game`]
// and through three adapters over it, which are registered when an [`Interface`] is
// made: `hud::set_game_access`, the slot [`GameSlot`] of the shot mode and the slot
// [`GameHandle`] of the modes of G14. All GUI code runs on the main thread (one
// exclusive system), so a thread-local is the same as a global there.

thread_local! {
    static GAME: std::cell::RefCell<Option<Box<dyn Ruleset>>> = const { std::cell::RefCell::new(None) };
}

/// `Game.attach_ruleset(ruleset)` / `Global.game = ruleset`.
pub fn attach_ruleset(ruleset: Box<dyn Ruleset>) {
    GAME.with(|g| *g.borrow_mut() = Some(ruleset));
}

/// `Global.game is not None`.
pub fn has_game() -> bool {
    GAME.with(|g| g.borrow().is_some())
}

/// `Global.game = None`; returns what was there.
pub fn detach_ruleset() -> Option<Box<dyn Ruleset>> {
    GAME.with(|g| g.borrow_mut().take())
}

/// Runs `f` with `Global.game` (`None` when no game is attached).
pub fn with_game<R>(f: impl FnOnce(Option<&mut (dyn Ruleset + 'static)>) -> R) -> R {
    GAME.with(|g| f(g.borrow_mut().as_deref_mut()))
}

/// Runs `f` with `Global.game`, which Python reads as `Global.game.<attribute>`:
/// without a game that raises `AttributeError` on `None`, here a panic (the GUI
/// treats an exception of a task as fatal).
fn game_or_panic<R>(attribute: &str, f: impl FnOnce(&mut (dyn Ruleset + 'static)) -> R) -> R {
    with_game(|game| match game {
        Some(game) => f(game),
        None => panic!("AttributeError: 'NoneType' object has no attribute '{attribute}'"),
    })
}

/// The adapter of `Global.game` for the shot mode, the modes of G14 and the HUD.
#[derive(Debug, Clone, Copy, Default)]
pub struct GameAdapter;

impl ShotGame for GameAdapter {
    fn process_and_advance(&mut self, shot: &mut System) -> Result<()> {
        game_or_panic("process_and_advance", |game| game.process_and_advance(shot))
    }

    fn game_over(&self) -> bool {
        game_or_panic("shot_info", |game| {
            game.base()
                .shot_info
                .as_ref()
                .unwrap_or_else(|| {
                    panic!("AttributeError: 'Game' object has no attribute 'shot_info'")
                })
                .game_over
        })
    }
}

impl GameAccess for GameAdapter {
    fn shot_constraints(&self) -> ShotConstraints {
        game_or_panic("shot_constraints", |game| {
            game.base().shot_constraints.clone()
        })
    }

    fn set_ball_call(&self, ball_id: Option<String>) {
        game_or_panic("shot_constraints", |game| {
            game.base_mut().shot_constraints.ball_call = ball_id;
        });
    }

    fn set_pocket_call(&self, pocket_id: Option<String>) {
        game_or_panic("shot_constraints", |game| {
            game.base_mut().shot_constraints.pocket_call = pocket_id;
        });
    }

    fn active_player_name(&self) -> String {
        game_or_panic("active_player", |game| {
            game.active_player()
                .unwrap_or_else(|e| panic!("{}: {e}", e.python_name()))
                .name
                .clone()
        })
    }

    /// Python's `Player` has no attribute `can_cue` (quirk of pick ball, which D4
    /// replaces): reading it raises `AttributeError`.
    fn active_player_can_cue(&self) -> Vec<String> {
        game_or_panic("active_player", |_| {
            panic!("AttributeError: 'Player' object has no attribute 'can_cue'")
        })
    }

    fn log_add_msg(&self, msg: &str, sentiment: &str) {
        game_or_panic("log", |game| {
            game.base_mut().log.add_msg(msg, sentiment, false);
        });
    }
}

/// The accessor `hud::set_game_access` takes.
fn hud_game_access(f: &mut dyn FnMut(Option<&mut (dyn Ruleset + 'static)>)) {
    with_game(f);
}

/// The accessor of `Global.game.shot_constraints.can_shoot()` for the aim mode.
fn can_shoot_access() -> Option<bool> {
    with_game(|game| game.map(|game| game.base().shot_constraints.can_shoot()))
}

/// `Game.attach_system(system)`: `multisystem.reset(); multisystem.append(system)`.
pub fn attach_system(ctx: &mut Ctx, system: System) {
    with_multisystem(ctx, |multisystem| {
        multisystem.reset();
        multisystem.append(system);
    });
}

/// Runs `f` on `multisystem`, the one of the scene (`visual`).
///
/// # Panics
///
/// When no [`Interface`] has been made (the scene is not registered).
pub fn with_multisystem<R>(ctx: &mut Ctx, f: impl FnOnce(&mut MultiSystem) -> R) -> R {
    ctx.slot_scope::<SceneController, _>(|_, scene| f(&mut scene.multisystem))
        .expect("the scene (`visual`) has not been registered: make an Interface first")
}

/// `visual`, as far as this module uses it: [`SceneController`] out of its slot.
fn with_visual<R>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx, &mut SceneController) -> R) -> R {
    ctx.slot_scope::<SceneController, _>(f)
        .expect("the scene (`visual`) has not been registered: make an Interface first")
}

/// A failure of the renders is an exception of the core or a `RuntimeError`.
fn render_error(error: RenderError) -> Error {
    match error {
        RenderError::Core(e) => e,
        other => Error::Runtime(other.to_string()),
    }
}

// ---------------------------------------------------------------------------
// boop, window task
// ---------------------------------------------------------------------------

/// `boop(frames)`: render a number of frames without running the tasks.
///
/// Bevy renders after the whole Panda frame, so a handler cannot render in the middle
/// of itself; this does nothing. Its only use is the "Compiling simulation code..."
/// overlay of [`Game::enter_game`], which exists in Python to be seen while the
/// simulation is compiled on the first call. With decision D3 there is no warm-up
/// simulation, so the overlay is shown and hidden in the same call, as the traces of
/// O03 show (they never see it either).
pub fn boop(_ctx: &mut Ctx, _frames: u32) {}

/// Whether the window task sends the game to purgatory: the window is not in the
/// foreground and the mode is none of `{purgatory, menu}`.
pub fn enters_purgatory(is_window_active: bool, mode_is_purgatory_or_menu: bool) -> bool {
    !is_window_active && !mode_is_purgatory_or_menu
}

/// The resize of `window_task`: the window is held at `aspect_ratio`.
///
/// Within 5 % of the ratio nothing happens (`None`). Otherwise the window gets the
/// size of the same area at exactly the ratio: `height = (area / ratio) ** (1 / 2)`,
/// `width = height * ratio`, both truncated (`int(...)`). Same arithmetic as
/// [`crate::panda::window::snap_to_aspect`], but in `f64` with the settings'
/// `f64` ratio, as Python does.
pub fn window_task_resize(
    requested_width: u32,
    requested_height: u32,
    aspect_ratio: f64,
) -> Option<(u32, u32)> {
    let w = f64::from(requested_width);
    let h = f64::from(requested_height);
    let diff = (w / h - aspect_ratio).abs();
    if diff / aspect_ratio < 0.05 {
        // If they are within 5% of the intended ratio, just let them be.
        return None;
    }
    let requested_area = w * h;
    let height = (requested_area / aspect_ratio).powf(1.0 / 2.0);
    let width = height * aspect_ratio;
    Some((width as u32, height as u32))
}

/// `window_task(win=None)`: routine for managing window activity and resizing.
///
/// Determines whether the window is active. If not, purgatory mode is entered, a
/// reduced FPS state. Then the window is held at the aspect ratio: for any size
/// the user chooses, the window is resized to the one with the same area at the
/// required ratio. Registered for the event `window-event`.
pub fn window_task(ctx: &mut Ctx) -> Result<()> {
    let is_window_active = ctx.global().win.foreground;
    if enters_purgatory(is_window_active, mode_is_purgatory_or_menu(ctx)) {
        change_mode(ctx, Mode::purgatory, ModeArgs::none(), ModeArgs::none());
    }

    let (requested_width, requested_height) = {
        let global = ctx.global();
        (global.win.get_x_size(), global.win.get_y_size())
    };
    let aspect_ratio = settings().system()?.aspect_ratio;
    if let Some(size) = window_task_resize(requested_width, requested_height, aspect_ratio) {
        ctx.global().win.request_properties(WindowProperties {
            size: Some(size),
            ..WindowProperties::default()
        });
    }
    Ok(())
}

/// `_resize_offscreen_window(size)`: `Global.base.win.setSize(...)`.
///
/// The offscreen render target (an `Image`) is resized by `image/interface.rs`
/// (G20), which owns the offscreen `App`; here the window state and the `aspect2d`
/// scale follow.
pub fn resize_offscreen_window(ctx: &mut Ctx, size: (u32, u32)) {
    ctx.global().win.set_size_from_system(size.0, size.1);
    update_aspect2d(ctx);
}

/// `_init_simplepbr()`: the settings of `simplepbr.init(enable_shadows=...,
/// max_lights=...)`. The pipeline itself is the plugin
/// [`crate::simplepbr::SimplePbrPlugin`]; this keeps its settings in step, and
/// `if not settings.graphics.shader: render.set_shader_off()` with them.
///
/// `enable_shadows` is [`crate::simplepbr::ShadowSettings`] (P04); like the rest it
/// is read here once, so changing `graphics.shadows` later changes nothing.
pub fn init_simplepbr(ctx: &mut Ctx) -> Result<()> {
    let graphics = settings().graphics()?;
    if let Some(mut pbr) = ctx.world().get_resource_mut::<SimplePbrSettings>() {
        pbr.max_lights = graphics.max_lights.max(0) as usize;
        pbr.shader_off = !graphics.shader;
    }
    if let Some(mut shadows) = ctx
        .world()
        .get_resource_mut::<crate::simplepbr::ShadowSettings>()
    {
        shadows.enable_shadows = graphics.shadows;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Interface
// ---------------------------------------------------------------------------

/// `Interface(ShowBase)`: the common part of [`Game`], [`ShotViewer`] and
/// [`FrameStepper`].
#[derive(Debug, Clone)]
pub struct Interface {
    pub showbase_config: ShowBaseConfig,
    /// `self.frame`: shared with the `increment_frame` task.
    frame: Arc<AtomicU64>,
}

impl Interface {
    /// `Interface.__init__` after `ShowBase` has made the window (here: after the
    /// `App` has made it). The order of Python is kept:
    ///
    /// 1. `setBackgroundColor(0.04, 0.04, 0.04)`: the lens of [`Camera::init`]
    ///    carries it.
    /// 2. `simplepbr.init` and `render.set_shader_off()` ([`init_simplepbr`]).
    /// 3. `mouse.init()` if the window is a graphics window.
    /// 4. `cam.init()`.
    /// 5. The clock: `MLimited` at `settings.graphics.fps`.
    /// 6. `Global.register_mode_mgr(ModeManager(all_modes, visual))` and
    ///    `init_modes()`, after the singletons that Python has from the imports:
    ///    `visual`, `hud`, `cue_avoid` and the adapters of `Global.game`
    ///    ([`install_singletons`]).
    /// 7. The task `increment_frame`, and `monitor` when asked.
    /// 8. [`Interface::listen_constant_events`].
    pub fn new(ctx: &mut Ctx, config: ShowBaseConfig) -> Result<Interface> {
        let graphics = settings().graphics()?;
        init_simplepbr(ctx)?;

        if config.window_type != Some(WindowType::Offscreen) {
            // `isinstance(self.win, GraphicsWindow)`
            ctx.global().mouse.init();
        }

        let mut cam = Camera::new();
        cam.init(ctx)?;
        ctx.global().register(cam);

        set_clock_limited(ctx, graphics.fps as f64);

        install_singletons(ctx)?;
        register_mode_mgr_and_init_modes(ctx);

        let interface = Interface {
            showbase_config: config,
            frame: Arc::new(AtomicU64::new(0)),
        };
        let frame = Arc::clone(&interface.frame);
        tasks::add(ctx, "increment_frame", move |_ctx, _task| {
            frame.fetch_add(1, Ordering::Relaxed);
            TaskStatus::Cont
        });

        if config.monitor {
            let frame = Arc::clone(&interface.frame);
            tasks::add(ctx, "monitor", move |ctx, task| monitor(ctx, task, &frame));
        }

        Interface::listen_constant_events(ctx);
        Ok(interface)
    }

    /// `self.frame`: the number of frames since the interface was made.
    pub fn frame(&self) -> u64 {
        self.frame.load(Ordering::Relaxed)
    }

    /// `_listen_constant_events()`: events that are mode independent.
    pub fn listen_constant_events(ctx: &mut Ctx) {
        tasks::register_event(ctx, "window-event", |ctx, _params| {
            if let Err(error) = window_task(ctx) {
                fatal(ctx, &error);
            }
        });
        tasks::register_event(ctx, "close-scene", |ctx, _params| {
            Interface::close_scene(ctx);
        });
        tasks::register_event(ctx, "toggle-help", |ctx, _params| {
            hud_toggle_help(ctx);
        });
    }

    /// `close_scene()`: tears the scene down. Order of Python:
    ///
    /// 1. leave parallel mode, `visual.teardown()`, `visual.strokes.clear()`;
    /// 2. remove the node `scene` from `render`;
    /// 3. `hud.destroy()`;
    /// 4. `multisystem.reset()`;
    /// 5. forget the camera's fixation (`fixation = None`, `fixation_object = None`,
    ///    `fixated = False`);
    /// 6. `gc.collect()` (nothing to do).
    pub fn close_scene(ctx: &mut Ctx) {
        let render = ctx.global().render;

        // Python's `removeNode` detaches the subtree and the camera node (a child of
        // the fixation, which is below the table) lives on in the `Camera` object, to
        // be reparented by the next `fixate`. Removing a node here despawns its
        // descendants, so the camera node is taken out first: below `render`, with its
        // local transform, as `init` made it.
        ctx.slot_scope::<Camera, _>(|ctx, cam| {
            if !cam.node.is_empty() {
                cam.node.reparent_to(ctx.world(), render);
            }
        });

        // Ensure parallel mode is exited
        with_visual(ctx, |ctx, visual| {
            if visual.is_parallel_mode()
                && let Err(error) = visual.exit_parallel_mode(ctx)
            {
                panic!("{}: {error}", error.python_name());
            }
            if !visual.systems.is_empty() {
                // (`visual.system` raises `KeyError` in Python before a system was
                // attached; a scene that was never built has nothing to take down.)
                visual.teardown(ctx, None);
            }
            visual.strokes.clear();
        });

        let scene_node = render.find(ctx.world(), "scene");
        if !scene_node.is_empty() {
            scene_node.remove_node(ctx.world());
        }

        hud_destroy(ctx);

        with_multisystem(ctx, |multisystem| multisystem.reset());

        ctx.slot_scope::<Camera, _>(|_ctx, cam| {
            cam.fixation = NodePath::empty();
            cam.fixation_object = NodePath::empty();
            cam.fixated = false;
        });
    }

    /// `create_scene()`: "Create a scene from multisystem".
    ///
    /// The node `scene` under `render`, the system attached to the scene
    /// (`visual.attach_system`, `buildup`), and the camera fixated on the middle
    /// of the table at the height of the largest ball radius.
    pub fn create_scene(ctx: &mut Ctx) -> Result<()> {
        let render = ctx.global().render;
        render.attach_new_node(ctx.world(), "scene");

        // The scene renders with the settings as they are now (Python reads the module
        // global at each use).
        let current = settings().get()?;
        let (R, w, l, table_node) = with_visual(ctx, |ctx, visual| -> Result<_> {
            visual.settings = current;
            let active_index = visual.multisystem.active_index;
            // `visual.attach_system(multisystem.active_index)`; `None` is a `TypeError`.
            let index = active_index.ok_or_else(|| {
                Error::Type("list indices must be integers or slices, not NoneType".to_owned())
            })?;
            visual
                .attach_system(
                    usize::try_from(index)
                        .map_err(|_| Error::Index("list index out of range".to_owned()))?,
                )
                .map_err(render_error)?;
            visual.buildup(ctx, None).map_err(render_error)?;

            let active = visual.multisystem.active()?;
            let mut R = f64::NEG_INFINITY;
            for ball in active.balls.values() {
                // Python's `max([...])`
                if ball.params.R > R {
                    R = ball.params.R;
                }
            }
            let (w, l) = (active.table.w()?, active.table.l()?);
            let table_node = visual.table().get_node("table")?;
            Ok((R, w, l, table_node))
        })?;
        ctx.slot_scope::<Camera, _>(|ctx, cam| {
            cam.fixate(ctx.world(), [w / 2.0, l / 2.0, R], table_node);
        });
        Ok(())
    }

    /// `stop()`: "Called when window exited" (`sys.exit()`): the application ends
    /// with success.
    pub fn stop(ctx: &mut Ctx) {
        ctx.world().write_message(AppExit::Success);
    }
}

/// `Global.clock.setMode(ClockObject.MLimited)` and `setFrameRate(fps)`.
fn set_clock_limited(ctx: &mut Ctx, fps: f64) {
    let mut clock = ctx.clock();
    clock.set_mode(ClockMode::Limited);
    clock.set_frame_rate(fps);
}

/// An exception that leaves a handler or a task ends Panda's `taskMgr.run()` and
/// the program; here the error is printed and the application exits with an error.
pub fn fatal(ctx: &mut Ctx, error: &Error) {
    eprintln!("pooltool: {}: {error}", error.python_name());
    ctx.world().write_message(AppExit::error());
}

/// The rows of the per-frame table of `Interface.monitor`:
/// `Mode`, `Last`, `Tasks`, `Memory`, `Actions`.
pub fn monitor_data(
    mode: &str,
    last_mode: &str,
    tasks: &[String],
    memory_bytes: u64,
    actions: &[String],
) -> Vec<(String, TableValue)> {
    let list = |items: &[String]| {
        let quoted: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
        TableValue::Str(format!("[{}]", quoted.join(", ")))
    };
    vec![
        ("Mode".to_owned(), TableValue::Str(mode.to_owned())),
        ("Last".to_owned(), TableValue::Str(last_mode.to_owned())),
        ("Tasks".to_owned(), list(tasks)),
        (
            "Memory".to_owned(),
            TableValue::Str(human_readable_file_size(memory_bytes as f64)),
        ),
        ("Actions".to_owned(), list(actions)),
    ]
}

/// What `monitor` reads from the mode manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorModeInfo {
    pub mode: String,
    pub last_mode: String,
    /// The actions of the keymap that are down.
    pub actions: Vec<String>,
}

/// `Interface.monitor` (task `monitor`): one table per frame, except in purgatory
/// or before a mode was entered.
fn monitor(ctx: &mut Ctx, _task: &mut Task, frame: &AtomicU64) -> TaskStatus {
    let Some(info) = monitor_mode_info(ctx) else {
        // `Global.mode_mgr.mode == Mode.purgatory or Global.mode_mgr.mode is None`
        return TaskStatus::Cont;
    };
    let task_names = ctx.runtime().task_mgr.all_task_names();
    let data = monitor_data(
        &info.mode,
        &info.last_mode,
        &task_names,
        get_total_memory_usage(),
        &info.actions,
    );
    Run::new().table(
        &data,
        &format!("Frame {}", frame.load(Ordering::Relaxed)),
        "cyan",
    );
    TaskStatus::Cont
}

// ---------------------------------------------------------------------------
// The app
// ---------------------------------------------------------------------------

/// The configuration the startup system reads.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ConfigResource(pub ShowBaseConfig);

/// The `App` of the program: the window of 1400x875, the Panda runtime and the
/// pipeline of simplepbr. What `ShowBase.__init__` makes in Python. The caller
/// adds a startup system that makes the [`Game`] or the [`ShotViewer`] and calls
/// `run()`.
///
/// This is the onscreen app (the window of 1400x875). The offscreen `App` of
/// `WindowType::Offscreen` (no window, the camera renders into an `Image` of the
/// requested size) is made by `image/interface.rs` (G20), which then makes an
/// [`Interface`] or a [`FrameStepper`] on it.
pub fn build_app(config: ShowBaseConfig) -> App {
    use bevy::asset::AssetMetaCheck;
    use bevy::window::WindowPlugin;

    let mut app = App::new();
    let plugins = DefaultPlugins
        .set(AssetPlugin {
            file_path: crate::assets::asset_dir().to_string_lossy().into_owned(),
            meta_check: AssetMetaCheck::Never,
            ..default()
        })
        .set(ImagePlugin::default())
        // `ShotViewer.show` is called from the thread of the caller (`pt.show()` in a
        // Python script runs on its main thread, a Rust program's `show` may not); the
        // event loop of the window runs on whichever thread calls `App::run`. (macOS
        // allows the main thread only.)
        .set(bevy::winit::WinitPlugin {
            run_on_any_thread: cfg!(not(target_os = "macos")),
        });
    app.add_plugins(plugins.set(WindowPlugin {
        primary_window: Some(crate::panda::window::primary_window()),
        ..default()
    }));
    app.add_plugins((crate::PooltoolGuiPlugin, crate::simplepbr::SimplePbrPlugin))
        .insert_resource(SimplePbrSettings::default())
        .insert_resource(ConfigResource(config));
    app
}

/// The startup system of `run-pooltool`: `Game(config)`.
pub fn start_game(world: &mut World) {
    let config = world
        .get_resource::<ConfigResource>()
        .map_or(ShowBaseConfig::default(), |c| c.0);
    let result = Game::new(&mut Ctx::new(world), config);
    match result {
        Ok(game) => {
            world.insert_resource(game);
        }
        Err(error) => fatal(&mut Ctx::new(world), &error),
    }
}

/// `run-pooltool`: `play = Game(config); play.start()`. Returns when the
/// application exits.
pub fn run_game(config: ShowBaseConfig) {
    let mut app = build_app(config);
    app.add_systems(Startup, start_game);
    app.run();
}

// ---------------------------------------------------------------------------
// FrameStepper
// ---------------------------------------------------------------------------

/// `FrameStepper`: step through a shot frame by frame.
#[derive(Resource, Debug, Clone)]
pub struct FrameStepper {
    pub interface: Interface,
}

/// The number of frames of an animation of `duration` seconds sampled at `fps`:
/// `int(playback.duration * fps) + 1`.
pub fn frame_count(duration: f64, fps: f64) -> usize {
    (duration * fps) as usize + 1
}

/// The playback time of frame `frame`: `frame / fps`.
pub fn frame_time(frame: usize, fps: f64) -> f64 {
    frame as f64 / fps
}

/// The generator `FrameStepper._iterator` after its first `yield frames`.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameIterator {
    frames: usize,
    fps: f64,
    next: usize,
}

impl FrameIterator {
    /// `frames`: the length of the iterator.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// The frame `next_frame` will produce.
    pub fn position(&self) -> usize {
        self.next
    }

    /// `next(iterator)`: `playback.seek(frame / fps)`, then one step of the task
    /// manager (`Global.task_mgr.step()`, here one `app.update()`, which also
    /// renders), then the frame number. `None` when the iterator is exhausted.
    pub fn next_frame(&mut self, app: &mut App) -> Option<usize> {
        if self.next >= self.frames {
            return None;
        }
        let frame = self.next;
        let t = frame_time(frame, self.fps);
        let mut ctx = Ctx::new(app.world_mut());
        if let Err(error) = with_visual(&mut ctx, |ctx, visual| visual.seek(ctx, t)) {
            panic!("{}: {error}", error.python_name());
        }
        app.update();
        self.next += 1;
        Some(frame)
    }
}

impl FrameStepper {
    /// `FrameStepper(config=DEFAULT_FBF_CONFIG)`: an interface, with a clock that
    /// aims at 10000 frames per second so that it does not sleep between frames.
    pub fn new(ctx: &mut Ctx, config: ShowBaseConfig) -> Result<FrameStepper> {
        let interface = Interface::new(ctx, config)?;
        set_clock_limited(ctx, FRAME_STEPPER_CLOCK_FPS);
        Ok(FrameStepper { interface })
    }

    /// `_iterator(system, size, fps)` up to the first `yield`: resets the
    /// multisystem to this one system, resizes the window, creates the scene
    /// without the camera's fixation object, builds the shot animation without the
    /// cue's stroke ("so the playback starts at the strike") and counts the
    /// frames.
    ///
    /// `size`: the number of pixels in x and y. If x:y != 1.6, the aspect ratio
    /// will look distorted. `fps`: the rate at which the shot is iterated through.
    /// The system is not modified (Python appends it itself and the scene reads
    /// it; a copy keeps `system` untouched here).
    pub fn setup_iteration(
        &self,
        ctx: &mut Ctx,
        system: &System,
        size: (u32, u32),
        fps: f64,
    ) -> Result<FrameIterator> {
        with_multisystem(ctx, |multisystem| {
            multisystem.reset();
            multisystem.append(system.clone());
        });

        resize_offscreen_window(ctx, size);

        Interface::create_scene(ctx)?;

        // We don't want the camera fixation point object in this
        let fixation_object = ctx
            .global()
            .get::<Camera>()
            .map(|cam| cam.fixation_object)
            .unwrap_or_else(NodePath::empty);
        if !fixation_object.is_empty() {
            fixation_object.remove_node(ctx.world());
        }

        // Nor the cue, so the playback starts at the strike
        let duration = with_visual(ctx, |ctx, visual| -> Result<f64> {
            visual
                .build_shot_animation(ctx, false, 0.0)
                .map_err(render_error)?;
            // `playback = visual.playback; assert playback is not None`
            let playback = visual
                .playback
                .as_ref()
                .ok_or_else(|| Error::Assertion(String::new()))?;
            Ok(playback.duration())
        })?;

        Ok(FrameIterator {
            frames: frame_count(duration, fps),
            fps,
            next: 0,
        })
    }

    /// `iterator(system, size, fps)`: the iterator and its length.
    pub fn iterator(
        &self,
        app: &mut App,
        system: &System,
        size: (u32, u32),
        fps: f64,
    ) -> Result<(FrameIterator, usize)> {
        let iterator = self.setup_iteration(&mut Ctx::new(app.world_mut()), system, size, fps)?;
        let frames = iterator.frames();
        Ok((iterator, frames))
    }
}

// ---------------------------------------------------------------------------
// ShotViewer
// ---------------------------------------------------------------------------

/// What `ShotViewer.show` accepts: `System | MultiSystem`.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum Shots {
    One(System),
    Many(MultiSystem),
}

impl From<&System> for Shots {
    fn from(system: &System) -> Shots {
        Shots::One(system.clone())
    }
}

impl From<System> for Shots {
    fn from(system: System) -> Shots {
        Shots::One(system)
    }
}

impl From<&MultiSystem> for Shots {
    fn from(multisystem: &MultiSystem) -> Shots {
        Shots::Many(multisystem.clone())
    }
}

impl From<MultiSystem> for Shots {
    fn from(multisystem: MultiSystem) -> Shots {
        Shots::Many(multisystem)
    }
}

/// `ShotViewer`: an interface for viewing shots from within the program.
///
/// Only one instance can be created per process (Panda3D allows one `ShowBase`;
/// here one `App`). `interact::show` keeps it.
#[derive(Resource, Debug, Clone)]
pub struct ShotViewer {
    pub interface: Interface,
    /// `self.title_node` (a `CustomOnscreenText`, hidden until `show`).
    pub title_node: NodePath,
    /// Whether `_start` ran (`_stop` undoes it).
    pub started: bool,
}

impl ShotViewer {
    /// `ShotViewer.__init__(config=None)`: an interface, the (hidden, empty)
    /// title, and the shot mode set to view only ("This prevents giving cue stick
    /// control to the user and dictates that esc key closes scene rather than
    /// going to a menu"). Python then calls `_stop()` to close the window; the
    /// `App` of [`crate::interact`] opens its window only when it runs, so nothing
    /// is opened here.
    pub fn new(ctx: &mut Ctx, config: Option<ShowBaseConfig>) -> Result<ShotViewer> {
        let config = config.unwrap_or(ShowBaseConfig::default());
        let interface = Interface::new(ctx, config)?;
        ShotViewer::listen_constant_events(ctx);
        let title_node = create_title(ctx, "");

        // `Global.mode_mgr.modes[Mode.shot].view_only = True`
        with_mode::<ShotMode, _>(ctx, Mode::shot, |shot| shot.view_only = true);

        Ok(ShotViewer {
            interface,
            title_node,
            started: false,
        })
    }

    /// `ShotViewer._listen_constant_events`: the events of [`Interface`] and
    /// `stop`. (`Interface::new` registers the first group; this adds the second.)
    pub fn listen_constant_events(ctx: &mut Ctx) {
        tasks::register_event(ctx, "stop", |ctx, _params| {
            ShotViewer::stop(ctx);
        });
    }

    /// `_start()`: `openMainWindow(keepCamera=True)`, a new simplepbr pipeline,
    /// `mouse.init()`.
    pub fn start(&mut self, ctx: &mut Ctx) -> Result<()> {
        init_simplepbr(ctx)?;
        ctx.global().mouse.init();
        self.started = true;
        Ok(())
    }

    /// `_stop()` (event `stop`): clean up simplepbr resources, destroy the title,
    /// close the window and stop the task manager. Here the application exits.
    pub fn stop(ctx: &mut Ctx) {
        destroy_title(ctx);
        Interface::stop(ctx);
    }

    /// `show(shot_or_shots, title, camera_state)` up to `Global.task_mgr.run()`,
    /// which the `App` of [`crate::interact::show`] does.
    ///
    /// Opens the interactive interface for one or more shots. If a multisystem is
    /// passed, the systems can be scrolled through by pressing `n` and `p`; press
    /// `Enter` to toggle parallel visualization mode (only in the viewer, not in
    /// the game).
    ///
    /// Order: `_start`; the multisystem is reset and filled; the scene is
    /// created; the camera loads `camera_state`, or the saved state `last_scene`
    /// (`ok_if_not_exists=True`); the title is made and shown; the HUD starts
    /// without its help text when `settings.graphics.hud`; the event baseline of
    /// the mode manager is updated; the mode changes to `shot` with
    /// `build_animations=True, loop=True`.
    pub fn show(
        &mut self,
        ctx: &mut Ctx,
        shot_or_shots: Shots,
        title: &str,
        camera_state: Option<&CameraState>,
    ) -> Result<()> {
        self.start(ctx)?;

        with_multisystem(ctx, |multisystem| {
            multisystem.reset();
            match shot_or_shots {
                Shots::One(system) => multisystem.append(system),
                Shots::Many(many) => {
                    for shot in many.multisystem {
                        multisystem.append(shot);
                    }
                }
            }
        });

        Interface::create_scene(ctx)?;

        let mut result = Ok(());
        ctx.slot_scope::<Camera, _>(|ctx, cam| {
            result = match camera_state {
                None => cam.load_saved_state(ctx.world(), "last_scene", true),
                Some(state) => cam.load_state(ctx.world(), state),
            };
        });
        result?;

        destroy_title(ctx);
        self.title_node = create_title(ctx, title);
        if !self.title_node.is_empty() {
            self.title_node.show(ctx.world());
        }

        let graphics: GraphicsConfig = settings().graphics()?;
        if graphics.hud {
            hud_init(ctx, &[HudElement::help_text])?;
        }

        update_event_baseline(ctx);
        change_mode(
            ctx,
            Mode::shot,
            ModeArgs::none(),
            ModeArgs::new(ShotEnter {
                build_animations: true,
                loop_: true,
            }),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Game
// ---------------------------------------------------------------------------

/// `Game`: runs the pooltool application.
#[derive(Resource, Debug, Clone)]
pub struct Game {
    pub interface: Interface,
}

/// `Game._create_system()`: "Create the multisystem and game objects".
///
/// The ruleset of `gameplay` (`get_ruleset(game_type, enforce_rules)`) with the
/// players "Player 1" and "Player 2"; the table of `table_name`; the rack with
/// `spacing_factor=1e-3`; the cue of the game type whose cue ball is the one the
/// ruleset's first shot constraints allow.
pub fn create_system_from(gameplay: &GameplayConfig) -> Result<(Box<dyn Ruleset>, System)> {
    let game_type = gameplay.game_type;
    let mut game = get_ruleset(game_type, gameplay.enforce_rules)(None);
    game.base_mut().players = vec![Player::new("Player 1"), Player::new("Player 2")];

    let table = Table::from_table_specs(&prebuilt_specs(gameplay.table_name))?;
    let balls = get_rack(game_type, &table, None, None, 1e-3)?;
    let mut cue = Cue::from_game_type(game_type, None)?;
    cue.cue_ball_id = game.base().shot_constraints.cueball(&balls)?;
    let shot = System::new(cue, table, balls)?;
    Ok((game, shot))
}

/// [`create_system_from`] with `settings.gameplay`.
pub fn create_system() -> Result<(Box<dyn Ruleset>, System)> {
    create_system_from(&settings().gameplay()?)
}

impl Game {
    /// `Game.__init__(config=None)`: an interface; `enter-game` listened for; the
    /// event baseline of the mode manager; the mode `menu`.
    ///
    /// (`Global.task_mgr.setupTaskChain("simulation", numThreads=1)`: the chain is
    /// `tasks::add_threaded`.)
    pub fn new(ctx: &mut Ctx, config: ShowBaseConfig) -> Result<Game> {
        let interface = Interface::new(ctx, config)?;

        tasks::register_event(ctx, "enter-game", |ctx, _params| {
            if let Err(error) = Game::enter_game(ctx) {
                fatal(ctx, &error);
            }
        });

        update_event_baseline(ctx);
        change_mode(ctx, Mode::menu, ModeArgs::none(), ModeArgs::none());
        Ok(Game { interface })
    }

    /// `_create_system()`: creates the system and the ruleset and attaches both.
    pub fn create_system(ctx: &mut Ctx) -> Result<()> {
        let (game, shot) = create_system()?;
        attach_system(ctx, shot);
        attach_ruleset(game);
        Ok(())
    }

    /// `_enter_game()`: "Close the menu, setup the visualization, and start the
    /// game".
    ///
    /// A new game is made when there is none or the multisystem is empty
    /// (`Global.game` stays set after a game closed, the multisystem does not). Then:
    /// `MenuRegistry.hide_all()`, [`Interface::create_scene`], the cue hidden, the
    /// cue avoidance's collisions, the HUD (`settings.graphics.hud`), the overlay
    /// "Compiling simulation code..." for two rendered frames (decision D3: no
    /// warm-up simulation), and the mode `aim`.
    pub fn enter_game(ctx: &mut Ctx) -> Result<()> {
        let multisystem_empty = with_multisystem(ctx, |multisystem| multisystem.empty());
        if !has_game() || multisystem_empty {
            Game::create_system(ctx)?;
        }

        MenuRegistry::hide_all(ctx);
        Interface::create_scene(ctx)?;
        with_visual(ctx, |ctx, visual| visual.cue().hide(ctx.world())).map_err(render_error)?;
        collision::init_collisions(ctx);

        if settings().graphics()?.hud {
            hud_init(ctx, &[])?;
        }

        let overlay = show_overlay(ctx, "Compiling simulation code...");
        boop(ctx, 2);
        hide_overlay(ctx, overlay);

        change_mode(ctx, Mode::aim, ModeArgs::none(), ModeArgs::none());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// The singletons, the modes, the HUD, the overlays
// ---------------------------------------------------------------------------

/// What Python has from its imports: `visual` (empty multisystem, the settings of
/// now), `hud`, `cue_avoid`, and the adapters of `Global.game`. Registered once;
/// whatever is registered stays.
fn install_singletons(ctx: &mut Ctx) -> Result<()> {
    let current = settings().get()?;
    {
        let mut global = ctx.global();
        if global.get::<SceneController>().is_none() {
            global.register(SceneController::new(MultiSystem::new(), current));
        }
        if global.get::<GameSlot>().is_none() {
            global.register(GameSlot(Box::new(GameAdapter)));
        }
        if global.get::<GameHandle>().is_none() {
            global.register(GameHandle(Arc::new(GameAdapter)));
        }
        if global.get::<GameSummary>().is_none() {
            global.register(GameSummary::default());
        }
    }
    Hud::install(ctx);
    CueAvoid::install(ctx);
    crate::hud::set_game_access(hud_game_access);
    crate::modes::aim::set_can_shoot_access(can_shoot_access);
    Ok(())
}

/// `all_modes`: every mode, in the alphabetical order of the Python imports. (The
/// list [`crate::modes::all_modes`] of G12 holds the modes of G12 and G13 only.)
/// The game over screen is wrapped by [`GameOverWithSummary`].
pub fn all_modes_of_the_game() -> Vec<(Mode, ModeFactory)> {
    use crate::modes::{
        aim::AimMode, ball_in_hand::BallInHandMode, calculate::CalculateMode,
        call_shot::CallShotMode, cam_load::CamLoadMode, cam_save::CamSaveMode, menu::MenuMode,
        pick_ball::PickBallMode, purgatory::PurgatoryMode, stroke::StrokeMode, view::ViewMode,
    };
    vec![
        (Mode::aim, AimMode::factory as ModeFactory),
        (Mode::ball_in_hand, BallInHandMode::factory),
        (Mode::calculate, CalculateMode::factory),
        (Mode::call_shot, CallShotMode::factory),
        (Mode::cam_load, CamLoadMode::factory),
        (Mode::cam_save, CamSaveMode::factory),
        (Mode::game_over, GameOverWithSummary::factory),
        (Mode::menu, MenuMode::factory),
        (Mode::pick_ball, PickBallMode::factory),
        (Mode::purgatory, PurgatoryMode::factory),
        (Mode::shot, ShotWithCollisions::factory),
        (Mode::stroke, StrokeMode::factory),
        (Mode::view, ViewMode::factory),
    ]
}

/// `Global.register_mode_mgr(ModeManager(all_modes, visual))` and
/// `Global.mode_mgr.init_modes()`.
fn register_mode_mgr_and_init_modes(ctx: &mut Ctx) {
    ctx.global()
        .register(ModeManager::new(all_modes_of_the_game()));
    init_modes(ctx);
}

/// The game over screen reads `Global.game` when it is entered (`shot_info.winner`,
/// the players and their score); the mode of G12 reads the slot [`GameSummary`]
/// instead, because the ruleset cannot be a slot. This wrapper fills the slot from
/// the ruleset at the moment the mode is entered, and is the mode otherwise.
pub struct GameOverWithSummary {
    inner: crate::modes::game_over::GameOverMode,
}

impl GameOverWithSummary {
    /// The factory for [`all_modes_of_the_game`].
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(GameOverWithSummary {
            inner: crate::modes::game_over::GameOverMode::new(ctx),
        })
    }
}

/// `Global.game.shot_info.winner` and `Global.game.players` with their score.
pub fn game_summary() -> GameSummary {
    game_or_panic("shot_info", |game| {
        let base = game.base();
        let shot_info = base.shot_info.as_ref().unwrap_or_else(|| {
            panic!("AttributeError: 'Game' object has no attribute 'shot_info'")
        });
        GameSummary {
            winner: shot_info.winner.as_ref().map(|p| p.name.clone()),
            scores: base
                .players
                .iter()
                .map(|p| (p.name.clone(), base.score.get(&p.name)))
                .collect(),
        }
    })
}

impl BaseMode for GameOverWithSummary {
    fn base(&self) -> &ModeBase {
        self.inner.base()
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let summary = game_summary();
        ctx.global().register(summary);
        self.inner.enter(ctx, args);
    }

    fn exit(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        self.inner.exit(ctx, args);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self.inner.as_any_mut()
    }
}

/// The shot mode, with the part of `cue_avoid.init_collisions()` that its file still
/// leaves out.
///
/// `modes/shot.rs` (G15) calls the stub `init_cue_avoid_collisions`, which gives the cue
/// its focus ball and builds no collision nodes (the cue avoidance of G13 did not exist
/// then). The aim mode that follows an advanced or reset shot reads those nodes: with
/// the stale ones of the old system its `collision_task` fails
/// (`CueAvoid :: no collision solver for node`; trace `stroke`, frame 343). Python calls
/// `cue_avoid.init_collisions()` in `exit` after `switch_rendered_system` for the key
/// `advance`, and for the key `reset` when the shot replayed is not the latest; this
/// wrapper does the same after the inner `exit`, with the real function.
///
/// Open point for G15: the stub of `shot.rs` should call
/// `collision::init_collisions_in`; then this wrapper is not needed
/// (`ShotMode::factory` goes back into `all_modes_of_the_game`).
pub struct ShotWithCollisions {
    inner: ShotMode,
}

impl ShotWithCollisions {
    /// The factory for [`all_modes_of_the_game`].
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(ShotWithCollisions {
            inner: ShotMode::new(ctx),
        })
    }
}

impl BaseMode for ShotWithCollisions {
    fn base(&self) -> &ModeBase {
        self.inner.base()
    }

    fn enter(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        self.inner.enter(ctx, args);
    }

    fn exit(&mut self, ctx: &mut Ctx, args: ModeArgs) {
        let ShotExit { key } = args.take::<ShotExit>().unwrap_or_default();
        // `multisystem.active_index != len(multisystem) - 1`
        let replaying_an_older_shot = ctx
            .slot_scope::<SceneController, _>(|_, scene| {
                scene.multisystem.active_index != Some(scene.multisystem.len() as isize - 1)
            })
            .unwrap_or(false);
        self.inner.exit(ctx, ModeArgs::new(ShotExit { key }));
        let rebuild = match key {
            ShotExitKey::Advance => true,
            ShotExitKey::Reset => replaying_an_older_shot,
            ShotExitKey::Soft => false,
        };
        if rebuild {
            collision::init_collisions(ctx);
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self.inner.as_any_mut()
    }
}

/// `Global.mode_mgr.mode in {Mode.purgatory, Mode.menu}`.
fn mode_is_purgatory_or_menu(ctx: &mut Ctx) -> bool {
    matches!(current_mode(ctx), Some(Mode::purgatory | Mode::menu))
}

/// `Global.mode_mgr.mode`, `.last_mode` and the actions of
/// `Global.mode_mgr.get_keymap()` that are down; `None` in purgatory or before
/// the first mode.
fn monitor_mode_info(ctx: &mut Ctx) -> Option<MonitorModeInfo> {
    let mode = current_mode(ctx);
    if matches!(mode, None | Some(Mode::purgatory)) {
        return None;
    }
    let mode = mode?;
    let keymap = get_keymap(ctx).snapshot();
    Some(MonitorModeInfo {
        mode: mode.value().to_owned(),
        last_mode: last_mode(ctx).map_or_else(|| "None".to_owned(), |m| m.value().to_owned()),
        actions: keymap
            .iter()
            .filter(|(_, down)| **down)
            .map(|(action, _)| action.value().to_owned())
            .collect(),
    })
}

/// `hud.init(hide=hide)` (the viewer hides the help text, the game hides nothing).
fn hud_init(ctx: &mut Ctx, hide: &[HudElement]) -> Result<()> {
    let hide = if hide.is_empty() { None } else { Some(hide) };
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.init(ctx, hide))
        .expect("the HUD has not been installed: make an Interface first")
}

/// `hud.destroy()`.
fn hud_destroy(ctx: &mut Ctx) {
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.destroy(ctx));
}

/// `hud.toggle_help()` (event `toggle-help`).
fn hud_toggle_help(ctx: &mut Ctx) {
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.toggle_help(ctx));
}

/// `autils.TextOverlay(title=..., frame_color=(0, 0, 0, 0.4), title_pos=(0, 0, 0)).show()`.
fn show_overlay(ctx: &mut Ctx, title: &str) -> TextOverlay {
    let overlay = TextOverlay::new(
        ctx.world(),
        TextOverlayOptions {
            title: title.to_owned(),
            frame_color: [0.0, 0.0, 0.0, 0.4],
            title_pos: Vec3::ZERO,
            ..TextOverlayOptions::default()
        },
    );
    overlay.show(ctx.world());
    overlay
}

/// `code_comp_menu.hide()`. (Python leaks the hidden overlay; here its nodes go.)
fn hide_overlay(ctx: &mut Ctx, overlay: TextOverlay) {
    overlay.hide(ctx.world());
    overlay.title_menu_backdrop.destroy(ctx.world());
    overlay.title_menu.destroy(ctx.world());
}

/// `autils.CustomOnscreenText(text=title, pos=TITLE_POS, scale=title_scale(),
/// fg=(1, 1, 1, 1), align=TextNode.ALeft, parent=Global.aspect2d)`, hidden.
fn create_title(ctx: &mut Ctx, title: &str) -> NodePath {
    let aspect2d = ctx.global().aspect2d;
    let scale = title_scale() as f32;
    let text = custom_onscreen_text(
        ctx.world(),
        None,
        OnscreenTextOptions {
            text: title.to_owned(),
            pos: TITLE_POS,
            scale: Some((scale, scale)),
            fg: Some([1.0, 1.0, 1.0, 1.0]),
            align: Some(Alignment::Left),
            parent: Some(aspect2d),
            ..OnscreenTextOptions::default()
        },
    );
    text.np.hide(ctx.world());
    ctx.global().register(TitleNode(text.np));
    text.np
}

/// `self.title_node.destroy()`: the node of the title of the viewer, if it has one.
fn destroy_title(ctx: &mut Ctx) {
    let title = ctx.global().take::<TitleNode>();
    if let Some(TitleNode(node)) = title
        && !node.is_empty()
    {
        node.remove_node(ctx.world());
    }
}

/// The slot of the title of the viewer (`self.title_node`), so that the handler of the
/// event `stop`, which has no viewer at hand, can destroy it.
#[derive(Debug, Clone, Copy)]
struct TitleNode(NodePath);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_base_config_default_is_onscreen() {
        let c = ShowBaseConfig::default();
        assert_eq!(c.window_type, Some(WindowType::Onscreen));
        assert_eq!(c.window_size, None);
        assert_eq!(c.fb_prop, None);
        assert!(!c.monitor);
        assert!(ShowBaseConfig::default().with_monitor(true).monitor);
        assert_eq!(ShowBaseConfig::new().window_type, None);
    }

    #[test]
    fn offscreen_config_has_the_frame_buffer_of_python() {
        assert_eq!(DEFAULT_FBF_CONFIG.window_type, Some(WindowType::Offscreen));
        let fb = DEFAULT_FBF_CONFIG.fb_prop.unwrap();
        assert_eq!(fb.rgb_color, Some(true));
        assert_eq!(fb.rgba_bits, Some([8, 8, 8, 0]));
        assert_eq!(fb.depth_bits, Some(24));
    }

    #[test]
    fn purgatory_only_for_inactive_windows_outside_menu_and_purgatory() {
        assert!(enters_purgatory(false, false));
        assert!(!enters_purgatory(false, true));
        assert!(!enters_purgatory(true, false));
        assert!(!enters_purgatory(true, true));
    }

    #[test]
    fn window_within_five_percent_is_left_alone() {
        assert_eq!(window_task_resize(1400, 875, 1.6), None);
        // 3 % off the ratio.
        assert_eq!(window_task_resize(1442, 875, 1.6), None);
    }

    #[test]
    fn window_off_the_ratio_keeps_its_area() {
        // 1000 x 1000: height = sqrt(1e6 / 1.6) = 790.569..., width = 1264.911...
        assert_eq!(window_task_resize(1000, 1000, 1.6), Some((1264, 790)));
        assert_eq!(window_task_resize(2000, 500, 1.6), Some((1264, 790)));
    }

    #[test]
    fn frames_of_an_animation() {
        assert_eq!(frame_count(0.0, 30.0), 1);
        assert_eq!(frame_count(2.0, 30.0), 61);
        // int() truncates.
        assert_eq!(frame_count(2.019, 30.0), 61);
        assert_eq!(frame_time(15, 30.0), 0.5);
        assert_eq!(FRAME_STEPPER_SIZE, ((1.6_f64 * 720.0) as u32, 720));
    }

    #[test]
    fn title_scale_is_seven_tenths_of_the_menu_text() {
        assert!((title_scale() - 0.049).abs() < 1e-12);
    }

    #[test]
    fn monitor_rows_are_in_the_order_of_python() {
        let rows = monitor_data(
            "aim",
            "menu",
            &["a".to_owned(), "b".to_owned()],
            0,
            &["zoom".to_owned()],
        );
        let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["Mode", "Last", "Tasks", "Memory", "Actions"]);
        assert_eq!(rows[2].1, TableValue::Str("['a', 'b']".to_owned()));
        assert_eq!(rows[3].1, TableValue::Str("0 B".to_owned()));
    }
}
