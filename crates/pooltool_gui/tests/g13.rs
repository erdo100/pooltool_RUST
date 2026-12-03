//! Package G13: aim, view and stroke modes, cue avoidance (`ani/collision.py`,
//! `ani/modes/{aim, view, stroke}.py`).
//!
//! PREWORK state (written before G11 and G12 are merged): what needs neither the scene
//! nor the mode machinery is tested here.
//!
//! * **Keymaps and registrations** of the three modes against the traces of O03
//!   (`aim_controls`, `view_mode`, `stroke`): the keys of the keymap and the events
//!   that the registrations add to the baseline.
//! * **`min_theta` against the traces**: for the frames of `aim_controls`, `view_mode`
//!   and `stroke` in which the cue and the balls rested for three frames, the cue's
//!   collision segment is intersected with the four cushion planes and the ball
//!   capsules (a plain re-implementation of what Panda's traverser gives G10's
//!   `panda::collide`) and the entries go through [`CueAvoid::process_collision`]; the
//!   result must be the `min_theta` the real game recorded.
//! * The arithmetic of the input steps (power, elevation, english, stroke).
//!
//! * **The modes against the traces** (`aim_controls`, `stroke`, `view_mode`): the real
//!   modes on the real scene, camera, HUD and mode machinery frame by frame.

use std::collections::BTreeMap;

use bevy::prelude::*;
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::{
    TableName, default_specs_from_game_type, prebuilt_specs,
};
use pooltool::objects::table::datatypes::Table;
use pooltool::system::datatypes::System;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool_gui::action::Action;
use pooltool_gui::collision::{CollisionEntry, CueAvoid, CueAvoidNodes};
use pooltool_gui::modes::{aim, stroke, view};
use pooltool_gui::panda::hpr::hpr_to_quat;

// ---------------------------------------------------------------------------------
// Trace replay
// ---------------------------------------------------------------------------------

/// Accumulated state of a trace after each frame (`set` and `del` applied).
fn replay(name: &str) -> Vec<BTreeMap<String, Value>> {
    let trace = load_json(&format!("gui/traces/{name}.json"));
    let mut state: BTreeMap<String, Value> = BTreeMap::new();
    let mut out = Vec::new();
    for frame in trace["frames"].as_array().expect("frames") {
        if let Some(set) = frame["set"].as_object() {
            for (k, v) in set {
                state.insert(k.clone(), v.clone());
            }
        }
        if let Some(del) = frame["del"].as_array() {
            for k in del {
                state.remove(k.as_str().unwrap());
            }
        }
        out.push(state.clone());
    }
    out
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn keymap_keys(state: &BTreeMap<String, Value>) -> Vec<String> {
    let mut keys: Vec<String> = state
        .keys()
        .filter_map(|k| k.strip_prefix("keymap.").map(str::to_owned))
        .collect();
    keys.sort();
    keys
}

fn action_names(map: &[(Action, bool)]) -> Vec<String> {
    let mut v: Vec<String> = map.iter().map(|(a, _)| a.value().to_owned()).collect();
    v.sort();
    v
}

/// The first frame of `trace` in which `mode` is the current mode.
fn first_frame_in<'a>(
    frames: &'a [BTreeMap<String, Value>],
    mode: &str,
) -> &'a BTreeMap<String, Value> {
    frames
        .iter()
        .find(|s| s.get("mode").and_then(Value::as_str) == Some(mode))
        .unwrap_or_else(|| panic!("no frame in mode {mode}"))
}

/// The events registered before any mode registers its keys.
const BASELINE_EVENTS: [&str; 4] = ["close-scene", "enter-game", "toggle-help", "window-event"];

fn registered(events: &[(&str, Action, bool)]) -> Vec<String> {
    let mut v: Vec<String> = BASELINE_EVENTS.iter().map(|s| (*s).to_owned()).collect();
    for (name, _, _) in events {
        if !v.iter().any(|e| e == name) {
            v.push((*name).to_owned());
        }
    }
    v.sort();
    v
}

#[test]
fn aim_keymap_and_registrations_match_the_trace() {
    let frames = replay("aim_controls");
    let s = first_frame_in(&frames, "aim");
    assert_eq!(action_names(aim::DEFAULT_KEYMAP), keymap_keys(s));
    assert!(aim::DEFAULT_KEYMAP.iter().all(|(_, v)| !v));
    assert_eq!(registered(aim::KEY_EVENTS), str_list(&s["events"]));
}

#[test]
fn view_keymap_and_registrations_match_the_trace() {
    let frames = replay("view_mode");
    let s = first_frame_in(&frames, "view");
    assert_eq!(action_names(view::DEFAULT_KEYMAP), keymap_keys(s));
    assert_eq!(registered(view::KEY_EVENTS), str_list(&s["events"]));
}

#[test]
fn stroke_keymap_and_registrations_match_the_trace() {
    let frames = replay("stroke");
    let s = first_frame_in(&frames, "stroke");
    assert_eq!(action_names(stroke::DEFAULT_KEYMAP), keymap_keys(s));
    // `stroke` starts pressed, `fine_control` not
    assert_eq!(s["keymap.stroke"], Value::Bool(true));
    assert_eq!(s["keymap.fine_control"], Value::Bool(false));
    assert_eq!(registered(stroke::KEY_EVENTS), str_list(&s["events"]));
}

// ---------------------------------------------------------------------------------
// min_theta against the traces
// ---------------------------------------------------------------------------------

type V3 = [f64; 3];

fn v3(v: &Value) -> V3 {
    let a = v.as_array().expect("vec3");
    [
        a[0].as_f64().unwrap(),
        a[1].as_f64().unwrap(),
        a[2].as_f64().unwrap(),
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Length of the cue model along the cue's axis: `bounds[1][0] - bounds[0][0]` of
/// `cue_stick.get_tight_bounds()` for `assets/models/cue/cue/cue.glb`. The mesh spans
/// x in [-0.9912694096565247, 0.8200384378433228] (POSITION accessor of the glb), its
/// node is a half turn about an axis normal to x (so x flips) with translation
/// 0.8205033540725708; Panda computes the bounds in `f32`.
fn cue_model_length() -> f64 {
    let t = 0.820_503_35_f32;
    let min = t - 0.820_038_44_f32;
    let max = t + 0.991_269_4_f32;
    (max as f64) - (min as f64)
}

/// The system of a trace frame: the default table of nine ball, the balls where the
/// trace has them.
fn system_of(state: &BTreeMap<String, Value>) -> System {
    let table =
        Table::from_table_specs(&default_specs_from_game_type(GameType::NINEBALL)).expect("table");
    let mut balls: Vec<Ball> = Vec::new();
    for (key, value) in state {
        if let Some(id) = key.strip_prefix("scene.balls.") {
            let p = value.as_array().unwrap();
            let mut ball = Ball::dummy(id);
            ball.state.rvw[0] = [
                p[0].as_f64().unwrap(),
                p[1].as_f64().unwrap(),
                p[2].as_f64().unwrap(),
            ];
            balls.push(ball);
        }
    }
    let cue = Cue {
        cue_ball_id: "cue".to_owned(),
        ..Cue::default()
    };
    System::from_ball_list(cue, table, balls).expect("system")
}

/// The nodes of the cue as `CueAvoid` reads them, rebuilt from the trace values
/// (`scene.cue_nodes.*`): `cue_stick` hangs under `cue_stick_focus`, `cue_stick_model`
/// under `cue_stick` at `(R, 0, 0)`.
fn nodes_of(state: &BTreeMap<String, Value>, ball_radius: f64) -> CueAvoidNodes {
    let stick_pos = v3(&state["scene.cue_nodes.stick_pos"]);
    let focus_pos = v3(&state["scene.cue_nodes.focus_pos"]);
    let focus_hpr = v3(&state["scene.cue_nodes.focus_hpr"]);
    let q = hpr_to_quat(
        focus_hpr[0] as f32,
        focus_hpr[1] as f32,
        focus_hpr[2] as f32,
    );
    let local = Vec3::new(
        (stick_pos[0] + ball_radius) as f32,
        stick_pos[1] as f32,
        stick_pos[2] as f32,
    );
    let e = q * local;
    CueAvoidNodes {
        stick_model_pos: [
            focus_pos[0] + e.x as f64,
            focus_pos[1] + e.y as f64,
            focus_pos[2] + e.z as f64,
        ],
        stick_model_x: ball_radius,
        stick_y: stick_pos[1],
        stick_z: stick_pos[2],
        focus_h: focus_hpr[0],
        focus_r: focus_hpr[2],
        focus_pos,
        stick_length: cue_model_length(),
    }
}

/// The entries a horizontal segment from the tip `e`, `length` long along the
/// heading `h`, produces against the four cushion planes and the ball capsules.
fn entries_of(system: &System, e: V3, h_deg: f64, length: f64) -> Vec<CollisionEntry> {
    let h = h_deg.to_radians();
    let d = [h.cos(), h.sin(), 0.0];
    let mut out = Vec::new();

    // Cushions: planes with the normal into the table.
    let (cx, cy) = system.table.center().expect("center");
    let table_center = [cx, cy, 0.0];
    for id in ["3", "9", "12", "18"] {
        let cushion = &system.table.cushion_segments.linear[id];
        let n = cushion.get_normal_xy(&table_center);
        let s0 = dot(
            [
                e[0] - cushion.p1[0],
                e[1] - cushion.p1[1],
                e[2] - cushion.p1[2],
            ],
            n,
        );
        let s1 = s0 + length * dot(d, n);
        if s0 > 0.0 && s1 <= 0.0 {
            let t = s0 / (s0 - s1) * length;
            out.push(CollisionEntry {
                into_node_name: format!("cushion_cplane_{id}"),
                surface_point: Some([e[0] + t * d[0], e[1] + t * d[1], e[2] + t * d[2]]),
                surface_normal: n,
            });
        }
    }

    // Balls: vertical capsules of radius R + shaft radius at the tip.
    let r_tip = system.cue.specs.shaft_radius_at_tip;
    for (id, ball) in &system.balls {
        let big_r = ball.params.R;
        let rad = big_r + r_tip;
        let c = ball.state.rvw[0];
        let dz = (e[2] - c[2]).abs();
        let (rad_h, cap) = if dz <= big_r {
            (rad, None)
        } else {
            let dh = dz - big_r;
            if dh >= rad {
                continue;
            }
            (
                (rad * rad - dh * dh).sqrt(),
                Some(c[2] + big_r * (e[2] - c[2]).signum()),
            )
        };
        // |(e - c)_xy + t d_xy|^2 = rad_h^2, first root (entering)
        let (fx, fy) = (e[0] - c[0], e[1] - c[1]);
        let b = fx * d[0] + fy * d[1];
        let cc = fx * fx + fy * fy - rad_h * rad_h;
        let disc = b * b - cc;
        if disc < 0.0 {
            continue;
        }
        let t = -b - disc.sqrt();
        if t < 0.0 || t > length {
            continue;
        }
        let p = [e[0] + t * d[0], e[1] + t * d[1], e[2]];
        let normal = match cap {
            None => [(p[0] - c[0]) / rad, (p[1] - c[1]) / rad, 0.0],
            Some(cz) => [(p[0] - c[0]) / rad, (p[1] - c[1]) / rad, (p[2] - cz) / rad],
        };
        out.push(CollisionEntry {
            into_node_name: format!("ball_csphere_{id}"),
            surface_point: Some(p),
            surface_normal: normal,
        });
    }
    out
}

fn min_theta_of(state: &BTreeMap<String, Value>) -> f64 {
    let system = system_of(state);
    let nodes = nodes_of(state, system.balls["cue"].params.R);
    let entries = entries_of(
        &system,
        nodes.stick_model_pos,
        nodes.focus_h,
        nodes.stick_length,
    );
    let avoid = CueAvoid::new();
    let mut max = 0.0;
    for entry in &entries {
        let t = avoid.process_collision(entry, &nodes, &system).unwrap();
        if t > max {
            max = t;
        }
    }
    max
}

/// The paths that determine the entries of a frame.
fn geometry(state: &BTreeMap<String, Value>) -> Vec<(String, Value)> {
    state
        .iter()
        .filter(|(k, _)| k.starts_with("scene.cue_nodes.") || k.starts_with("scene.balls."))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Frames whose `min_theta` is a function of the state of the frame before: the
/// mode is aim or view, and the cue nodes and balls did not change over the last
/// three frames (the segment's roll lags by a frame, `collision_task` runs before
/// the mode's task).
fn static_frames(frames: &[BTreeMap<String, Value>]) -> Vec<usize> {
    let mut out = Vec::new();
    for i in 2..frames.len() {
        let mode = frames[i].get("mode").and_then(Value::as_str);
        if mode != Some("aim") && mode != Some("view") {
            continue;
        }
        if !frames[i].contains_key("scene.cue_nodes.focus_pos")
            || !frames[i - 1].contains_key("scene.cue_nodes.focus_pos")
            || !frames[i].contains_key("scene.min_theta")
        {
            continue;
        }
        let g = geometry(&frames[i - 2]);
        if g == geometry(&frames[i - 1]) && g == geometry(&frames[i]) && !g.is_empty() {
            out.push(i);
        }
    }
    out
}

fn check_min_theta_trace(name: &str) -> usize {
    let frames = replay(name);
    let mut checked = 0;
    let mut failures = Vec::new();
    for i in static_frames(&frames) {
        let expected = frames[i]["scene.min_theta"].as_f64().unwrap();
        // min_theta of frame i comes from the geometry of the frame before
        let actual = min_theta_of(&frames[i - 1]);
        if (actual - expected).abs() > 1e-3_f64.max(1e-4 * expected.abs()) {
            failures.push(format!("{name} frame {i}: {actual} != {expected}"));
        }
        checked += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    checked
}

#[test]
fn min_theta_of_the_aim_controls_trace() {
    let n = check_min_theta_trace("aim_controls");
    assert!(n >= 10, "only {n} static frames");
}

/// How many static frames of a trace have a blocking ball in the way of the cue
/// (entries `ball_csphere_<id>` of a ball other than the cue ball) and how many a
/// cushion.
fn contacts_in_trace(name: &str) -> (usize, usize) {
    let frames = replay(name);
    let (mut balls, mut cushions) = (0, 0);
    for i in static_frames(&frames) {
        let state = &frames[i - 1];
        let system = system_of(state);
        let nodes = nodes_of(state, system.balls["cue"].params.R);
        let entries = entries_of(
            &system,
            nodes.stick_model_pos,
            nodes.focus_h,
            nodes.stick_length,
        );
        if entries.iter().any(|e| {
            e.into_node_name.starts_with("ball_csphere_") && e.into_node_name != "ball_csphere_cue"
        }) {
            balls += 1;
        }
        if entries
            .iter()
            .any(|e| e.into_node_name.starts_with("cushion_cplane_"))
        {
            cushions += 1;
        }
    }
    (balls, cushions)
}

#[test]
fn the_traces_have_cushion_contacts_and_the_ball_contacts_are_tested_separately() {
    // every static frame has the cushion behind the cue ball in the way; no trace aims
    // the cue over another ball (the ball path is `a_blocking_ball_raises_the_cue`)
    let (balls, cushions) = contacts_in_trace("aim_controls");
    assert!(cushions >= 10, "{cushions}");
    let (view_balls, view_cushions) = contacts_in_trace("view_mode");
    assert!(view_cushions >= 5);
    assert_eq!(balls + view_balls, 0);
}

#[test]
fn min_theta_of_the_view_mode_trace() {
    let n = check_min_theta_trace("view_mode");
    assert!(n >= 5, "only {n} static frames");
}

// ---------------------------------------------------------------------------------
// The modes against the traces of O03
// ---------------------------------------------------------------------------------
//
// The modes run on the real scene (table, balls, cue with its collision segment), the
// real camera, the HUD and the mode machinery of G12; the stubs stand in for the modes
// of the other packages (menu, calculate, shot, call shot, ball in hand, pick ball, the
// camera slots). The script of a trace is fed frame by frame, the state of every frame
// is compared with the trace until a stub mode is entered.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bevy::asset::AssetMetaCheck;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::Settings;
use pooltool::ruleset::datatypes::{Player, Ruleset};
use pooltool::ruleset::get_ruleset;
use pooltool::system::datatypes::MultiSystem;
use pooltool::testkit::tol::Tol;
use pooltool_gui::camera::Camera;
use pooltool_gui::collision;
use pooltool_gui::hud::{Hud, set_game_access};
use pooltool_gui::modes::aim::{AimMode, set_can_shoot_access};
use pooltool_gui::modes::datatypes::{
    BaseMode, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager, change_mode, current_mode,
    get_keymap, init_modes, update_event_baseline, with_mgr, with_mode,
};
use pooltool_gui::modes::stroke::StrokeMode;
use pooltool_gui::modes::view::ViewMode;
use pooltool_gui::mouse::Mouse;
use pooltool_gui::objects::datatypes::Render;
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::text::FontPool;
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::scene::{SceneComponents, SceneController};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
use pooltool_gui::tasks;

thread_local! {
    static GAME: RefCell<Option<Box<dyn Ruleset>>> = const { RefCell::new(None) };
}

/// The game answers `can_shoot()` itself unless a test forces the answer.
static FORCE_CANNOT_SHOOT: AtomicBool = AtomicBool::new(false);

fn game_access(f: &mut dyn FnMut(Option<&mut (dyn Ruleset + 'static)>)) {
    GAME.with(|g| f(g.borrow_mut().as_deref_mut()));
}

fn can_shoot_access() -> Option<bool> {
    GAME.with(|g| {
        g.borrow().as_ref().map(|game| {
            !FORCE_CANNOT_SHOOT.load(Ordering::SeqCst) && game.base().shot_constraints.can_shoot()
        })
    })
}

/// `make_ruleset(GameType.NINEBALL)`: two players, no rules enforced.
fn attach_game() {
    let mut game = get_ruleset(GameType::NINEBALL, false)(None);
    game.base_mut().players = vec![Player::new("Player 1"), Player::new("Player 2")];
    GAME.with(|g| *g.borrow_mut() = Some(game));
    set_game_access(game_access);
    set_can_shoot_access(can_shoot_access);
}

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

/// The tests build real scenes, one at a time (they share the node tree of `render`
/// only per app, but loading models in parallel makes the machine crawl).
static SCENE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn isolate() {
    static READY: std::sync::Once = std::sync::Once::new();
    pooltool::testkit::isolate_config();
    READY.call_once(|| {
        pooltool::physics::resolve::resolver::Resolver::default(false).unwrap();
        pooltool::physics::resolve::resolver::Resolver::default(true).unwrap();
    });
}

/// A mode of another package: it enters and exits without a trace.
struct StubMode {
    base: ModeBase,
}

impl BaseMode for StubMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }
    fn enter(&mut self, _ctx: &mut Ctx, _args: ModeArgs) {}
    fn exit(&mut self, _ctx: &mut Ctx, _args: ModeArgs) {}
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

macro_rules! stub_factory {
    ($name:ident, $mode:expr) => {
        fn $name(_: &mut Ctx) -> Box<dyn BaseMode> {
            Box::new(StubMode {
                base: ModeBase::new($mode, &[(Action::quit, false)]).unwrap(),
            })
        }
    };
}
stub_factory!(stub_menu, Mode::menu);
stub_factory!(stub_calculate, Mode::calculate);
stub_factory!(stub_shot, Mode::shot);
stub_factory!(stub_call_shot, Mode::call_shot);
stub_factory!(stub_ball_in_hand, Mode::ball_in_hand);
stub_factory!(stub_pick_ball, Mode::pick_ball);

const NO_ENVIRONMENT: [SceneComponents; 3] = [
    SceneComponents::Table,
    SceneComponents::Balls,
    SceneComponents::Cue,
];

/// What a test changes about the game that starts.
#[derive(Clone, Copy)]
struct GameOptions {
    /// `settings.gameplay.cue_collision`.
    cue_collision: bool,
    /// How many systems the multisystem has.
    systems: usize,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            cue_collision: true,
            systems: 1,
        }
    }
}

/// `Interface._enter_game` after the menu: the system of the trace, `create_scene`,
/// the cue hidden, `cue_avoid.init_collisions()`, the HUD, then the aim mode.
fn enter_game(ctx: &mut Ctx, balls: &[(String, V3)], options: GameOptions) {
    let table =
        Table::from_table_specs(&default_specs_from_game_type(GameType::NINEBALL)).expect("table");
    let list: Vec<Ball> = balls
        .iter()
        .map(|(id, p)| {
            let mut ball = Ball::dummy(id);
            ball.state.rvw[0] = *p;
            ball
        })
        .collect();
    let mut cue = Cue::from_game_type(GameType::NINEBALL, None).expect("cue");
    cue.cue_ball_id = "cue".to_owned();
    let system = System::from_ball_list(cue, table, list).expect("system");
    let (w, l) = (system.table.w().unwrap(), system.table.l().unwrap());
    let radius = system
        .balls
        .values()
        .map(|b| b.params.R)
        .fold(f64::MIN, f64::max);
    let mut multisystem = MultiSystem::new();
    for _ in 1..options.systems {
        multisystem.append(system.clone());
    }
    multisystem.append(system);

    let mut settings = Settings::default();
    settings.graphics.table = false;
    settings.gameplay.cue_collision = options.cue_collision;
    let render = ctx.global().render;
    render.attach_new_node(ctx.world(), "scene");
    let mut scene = SceneController::new(multisystem, settings);
    scene.attach_system(0).unwrap();
    scene.buildup(ctx, Some(&NO_ENVIRONMENT)).unwrap();

    let table_node = scene.table().get_node("table").unwrap();
    ctx.slot_scope::<Camera, _>(|ctx, cam| {
        cam.fixate(ctx.world(), [w / 2.0, l / 2.0, radius], table_node);
    })
    .expect("camera");
    scene.cue().hide(ctx.world()).unwrap();
    ctx.global().register(scene);

    collision::init_collisions(ctx);

    Hud::install(ctx);
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.init(ctx, None).unwrap());

    change_mode(ctx, Mode::aim, ModeArgs::none(), ModeArgs::none());
}

/// `Interface.close_scene` (the handler of "close-scene"): the scene is torn down, the
/// HUD destroyed, the multisystem reset and the camera loses its fixation.
fn close_scene(ctx: &mut Ctx) {
    let render = ctx.global().render;
    // Panda keeps the camera node alive when the nodes above it go; here a removed node
    // takes its descendants with it, so the camera is parked below the root first.
    ctx.slot_scope::<Camera, _>(|ctx, cam| cam.node.reparent_to(ctx.world(), render));
    ctx.slot_scope::<SceneController, _>(|ctx, scene| {
        scene.teardown(ctx, Some(&NO_ENVIRONMENT));
        scene.strokes.clear();
        scene.multisystem.reset();
    });
    let scene_node = render.find(ctx.world(), "scene");
    if !scene_node.is_empty() {
        scene_node.remove_node(ctx.world());
    }
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.destroy(ctx));
    ctx.slot_scope::<Camera, _>(|_, cam| {
        cam.fixation = NodePath::empty();
        cam.fixation_object = NodePath::empty();
        cam.fixated = false;
    });
}

/// The balls of the game a trace starts next: the positions of the first frame of its
/// aim mode.
type NextBalls = Arc<Mutex<Vec<(String, V3)>>>;

fn balls_at(state: &BTreeMap<String, Value>) -> Vec<(String, V3)> {
    let mut balls: Vec<(String, V3)> = Vec::new();
    for (key, value) in state {
        if let Some(id) = key.strip_prefix("scene.balls.") {
            let p = value.as_array().unwrap();
            balls.push((
                id.to_owned(),
                [
                    p[0].as_f64().unwrap(),
                    p[1].as_f64().unwrap(),
                    p[2].as_f64().unwrap(),
                ],
            ));
        }
    }
    balls
}

/// The inputs of a trace: frame, events, pointer.
struct Input {
    frame: usize,
    events: Vec<String>,
    mouse: Option<(f64, f64)>,
}

fn inputs_of(name: &str) -> Vec<Input> {
    let trace = load_json(&format!("gui/traces/{name}.json"));
    trace["input"]
        .as_array()
        .expect("input")
        .iter()
        .map(|i| Input {
            frame: i["f"].as_u64().unwrap() as usize,
            events: str_list(&i["events"]),
            mouse: i["mouse"]
                .as_array()
                .map(|m| (m[0].as_f64().unwrap(), m[1].as_f64().unwrap())),
        })
        .collect()
}

/// What `Check` compares: the paths of the trace that the modes of this package
/// determine, with the state of the app after a frame.
struct Check<'a> {
    frame: usize,
    state: &'a BTreeMap<String, Value>,
    bad: Vec<String>,
}

impl Check<'_> {
    fn expected(&mut self, path: &str) -> Option<Value> {
        if let Some(v) = self.state.get(path) {
            Some(v.clone())
        } else {
            self.bad
                .push(format!("frame {}: {path} is not in the trace", self.frame));
            None
        }
    }

    fn num(&mut self, path: &str, mine: f64) {
        let frame = self.frame;
        if let Some(e) = self.expected(path).and_then(|v| v.as_f64())
            && !Tol::GuiF32.accepts(mine, e)
            && (mine - e).abs() > 1e-6
        {
            self.bad
                .push(format!("frame {frame}: {path}: {mine} != {e}"));
        }
    }

    fn nums(&mut self, path: &str, mine: &[f64]) {
        let frame = self.frame;
        let Some(e) = self.expected(path).and_then(|v| v.as_array().cloned()) else {
            return;
        };
        for (k, (m, e)) in mine.iter().zip(&e).enumerate() {
            let e = e.as_f64().unwrap();
            if !Tol::GuiF32.accepts(*m, e) && (m - e).abs() > 1e-6 {
                self.bad
                    .push(format!("frame {frame}: {path}[{k}]: {m} != {e}"));
            }
        }
    }

    /// Angles of a node: equal modulo a full turn.
    fn angles(&mut self, path: &str, mine: &[f64]) {
        let frame = self.frame;
        let Some(e) = self.expected(path).and_then(|v| v.as_array().cloned()) else {
            return;
        };
        for (k, (m, e)) in mine.iter().zip(&e).enumerate() {
            let e = e.as_f64().unwrap();
            let d = (m - e + 180.0).rem_euclid(360.0) - 180.0;
            if d.abs() > 2e-4 {
                self.bad
                    .push(format!("frame {frame}: {path}[{k}]: {m} != {e}"));
            }
        }
    }

    fn text(&mut self, path: &str, mine: &str) {
        let frame = self.frame;
        if let Some(e) = self
            .expected(path)
            .and_then(|v| v.as_str().map(str::to_owned))
            && e != mine
        {
            self.bad
                .push(format!("frame {frame}: {path}: {mine} != {e}"));
        }
    }

    fn flag(&mut self, path: &str, mine: bool) {
        let frame = self.frame;
        if let Some(e) = self.expected(path).and_then(|v| v.as_bool())
            && e != mine
        {
            self.bad
                .push(format!("frame {frame}: {path}: {mine} != {e}"));
        }
    }

    fn names(&mut self, path: &str, mine: &[String]) {
        let frame = self.frame;
        let Some(e) = self.expected(path).map(|v| str_list(&v)) else {
            return;
        };
        let mut mine = mine.to_vec();
        mine.sort();
        let mut e = e;
        e.sort();
        if mine != e {
            self.bad
                .push(format!("frame {frame}: {path}: {mine:?} != {e:?}"));
        }
    }
}

fn v3d(v: Vec3) -> [f64; 3] {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

fn mode_name(mode: Option<Mode>) -> &'static str {
    mode.map_or("none", Mode::value)
}

/// Compares everything the modes determine with the frame `state` of the trace.
fn observe(app: &mut App, frame: usize, state: &BTreeMap<String, Value>) -> Vec<String> {
    let mut check = Check {
        frame,
        state,
        bad: Vec::new(),
    };
    let mut ctx = Ctx::new(app.world_mut());

    let (mode, last_mode, stroked_from) =
        with_mgr(&mut ctx, |m| (m.mode, m.last_mode, m.mode_stroked_from));
    check.text("mode", mode_name(mode));
    check.text("last_mode", mode_name(last_mode));
    if mode.is_none() {
        return check.bad;
    }
    if let Some(v) = state.get("stroked_from") {
        let mine = mode_name(stroked_from);
        if v.as_str().unwrap_or("none") != mine && !(v.is_null() && mine == "none") {
            check
                .bad
                .push(format!("frame {frame}: stroked_from: {mine} != {v}"));
        }
    }

    // The keymap of the current mode.
    let keymap = get_keymap(&mut ctx).snapshot();
    let expected_keys: Vec<String> = state
        .keys()
        .filter_map(|k| k.strip_prefix("keymap.").map(str::to_owned))
        .collect();
    let mut mine_keys: Vec<String> = keymap.keys().map(|a| a.value().to_owned()).collect();
    mine_keys.sort();
    let mut expected_sorted = expected_keys.clone();
    expected_sorted.sort();
    if mine_keys != expected_sorted {
        check.bad.push(format!(
            "frame {frame}: keymap keys {mine_keys:?} != {expected_sorted:?}"
        ));
    }
    for (action, value) in &keymap {
        check.flag(&format!("keymap.{}", action.value()), *value);
    }

    // Events and tasks.
    let events = ctx.runtime().messenger.get_events();
    check.names("events", &events);
    let tasks_present: Vec<String> = [
        "aim_task",
        "view_task",
        "stroke_task",
        "shared_task",
        "collision_task",
    ]
    .iter()
    .filter(|name| tasks::has(&mut ctx, name))
    .map(|s| (*s).to_owned())
    .collect();
    let expected_tasks: Vec<String> = str_list(&state["tasks"])
        .into_iter()
        .filter(|t| {
            [
                "aim_task",
                "view_task",
                "stroke_task",
                "shared_task",
                "collision_task",
            ]
            .contains(&t.as_str())
        })
        .collect();
    let mut a = tasks_present.clone();
    a.sort();
    let mut b = expected_tasks;
    b.sort();
    if a != b {
        check
            .bad
            .push(format!("frame {frame}: tasks {a:?} != {b:?}"));
    }

    // The camera.
    ctx.slot_scope::<Camera, _>(|ctx, cam| {
        let world = ctx.world();
        check.nums("camera.pos", &v3d(cam.node.get_pos(world)));
        check.angles("camera.hpr", &v3d(cam.node.get_hpr(world)));
        check.nums("camera.fix_pos", &v3d(cam.fixation.get_pos(world)));
        check.angles("camera.fix_hpr", &v3d(cam.fixation.get_hpr(world)));
        check.num("camera.phi", cam.phi(world));
        check.num("camera.theta", cam.theta(world));
        let saved: Vec<String> = cam.states.keys().cloned().collect();
        check.names("camera.saved", &saved);
        if let Some(v) = state.get("camera.last_saved") {
            let mine = cam.last_state.as_deref();
            if v.as_str() != mine {
                check
                    .bad
                    .push(format!("frame {frame}: camera.last_saved: {mine:?} != {v}"));
            }
        }
    })
    .expect("camera");

    // The cue and the scene.
    let min_theta = collision::min_theta(&mut ctx);
    check.num("scene.min_theta", min_theta);
    let magnet_aim = with_mode(&mut ctx, Mode::aim, |m: &mut AimMode| {
        m.state().magnet_theta()
    });
    let magnet_view = with_mode(&mut ctx, Mode::view, |m: &mut ViewMode| {
        m.state().magnet_theta()
    });
    if let Some(v) = magnet_aim {
        check.flag("scene.magnet.aim", v);
    }
    if let Some(v) = magnet_view {
        check.flag("scene.magnet.view", v);
    }
    ctx.slot_scope::<SceneController, _>(|ctx, scene| {
        let world = ctx.world();
        let system = scene.multisystem.active().unwrap();
        let cue = &system.cue;
        check.num("scene.cue_system.V0", cue.V0);
        check.num("scene.cue_system.phi", cue.phi);
        check.num("scene.cue_system.theta", cue.theta);
        check.num("scene.cue_system.a", cue.a);
        check.num("scene.cue_system.b", cue.b);
        check.text("scene.cue_system.cue_ball_id", &cue.cue_ball_id);

        let render = scene.cue().get_render_state(world).unwrap();
        check.num("scene.cue_render.V0", render.V0);
        check.num("scene.cue_render.phi", render.phi);
        check.num("scene.cue_render.theta", render.theta);
        check.num("scene.cue_render.a", render.a);
        check.num("scene.cue_render.b", render.b);
        check.text("scene.cue_render.ball", &render.ball_id);
        check.flag("scene.cue_visible", scene.cue().visible(world).unwrap());

        let stick = scene.cue().get_node("cue_stick").unwrap();
        let focus = scene.cue().get_node("cue_stick_focus").unwrap();
        check.nums("scene.cue_nodes.stick_pos", &v3d(stick.get_pos(world)));
        check.nums("scene.cue_nodes.focus_pos", &v3d(focus.get_pos(world)));
        check.angles("scene.cue_nodes.focus_hpr", &v3d(focus.get_hpr(world)));
        let ball = scene.balls()["cue"].get_node("pos").unwrap();
        check.nums("scene.cue_ball_pos", &v3d(ball.get_pos(world)));
    })
    .expect("scene");

    // The HUD.
    ctx.slot_scope::<Hud, _>(|ctx, hud| {
        let world = ctx.world();
        let elements = hud.elements.as_ref().expect("hud");
        check.text("hud.english_text", &elements.english.text.get_text(world));
        check.text("hud.jack_text", &elements.jack.text.get_text(world));
        check.text("hud.power_text", &elements.power.text.get_text(world));
    })
    .expect("hud");

    check.bad
}

struct Replay {
    app: App,
    trace: Vec<BTreeMap<String, Value>>,
    inputs: Vec<Input>,
    /// Frame time at which the current stroke began.
    stroke_t0: Option<f64>,
    /// The balls of the game that `enter-game` starts.
    next_balls: NextBalls,
    /// The frame a scripted test continues with.
    next_frame: usize,
    /// Go on after a mode of another package: the app is put into the mode the trace
    /// has (those modes are stubs), through `close-scene` when it is the menu.
    follow_stubs: bool,
}

impl Replay {
    fn new(name: &str) -> Replay {
        Replay::with_options(name, GameOptions::default())
    }

    fn with_options(name: &str, options: GameOptions) -> Replay {
        isolate();
        let trace = replay(name);

        let next_balls: NextBalls = Arc::new(Mutex::new(Vec::new()));

        attach_game();
        let mut app = loader_app();
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            clock.set_mode(ClockMode::NonRealTime);
            clock.set_dt(1.0 / 45.0);
        }
        let mut ctx = Ctx::new(app.world_mut());

        // The mouse: its clock is a manual one that the replay sets every frame; its
        // `dt` is what a clock reports that a few microseconds passed between two
        // readings (the oracle's model of the helper clock, `MOUSE_READ_STEP`).
        let mut helper = Clock::manual();
        helper.set_mode(ClockMode::NonRealTime);
        helper.set_dt(-1e-5);
        helper.tick();
        let mut mouse = Mouse::with_clock(helper);
        mouse.watcher.has_mouse = true;
        mouse.init();
        ctx.global().mouse = mouse;

        let mut camera = Camera::new();
        camera.init(&mut ctx).unwrap();
        ctx.global().register(camera);

        let mut modes: Vec<(Mode, ModeFactory)> = vec![
            (Mode::aim, AimMode::factory as ModeFactory),
            (Mode::ball_in_hand, stub_ball_in_hand),
            (Mode::calculate, stub_calculate),
            (Mode::call_shot, stub_call_shot),
            (Mode::menu, stub_menu),
            (Mode::pick_ball, stub_pick_ball),
            (Mode::shot, stub_shot),
        ];
        modes.push((Mode::stroke, StrokeMode::factory));
        modes.push((Mode::view, ViewMode::factory));
        ctx.global().register(ModeManager::new(modes));
        init_modes(&mut ctx);

        for name in ["toggle-help", "window-event"] {
            tasks::register_event(&mut ctx, name, |_, _| {});
        }
        tasks::register_event(&mut ctx, "close-scene", |ctx, _| close_scene(ctx));
        let balls = Arc::clone(&next_balls);
        tasks::register_event(&mut ctx, "enter-game", move |ctx, _| {
            let balls = balls.lock().unwrap().clone();
            enter_game(ctx, &balls, options);
        });
        update_event_baseline(&mut ctx);
        change_mode(&mut ctx, Mode::menu, ModeArgs::none(), ModeArgs::none());

        Replay {
            app,
            trace,
            inputs: inputs_of(name),
            stroke_t0: None,
            next_balls,
            next_frame: 0,
            follow_stubs: false,
        }
    }

    /// Feeds frame `f` of the script and runs it; returns the mismatches with the
    /// trace, or `None` when the trace left the modes of this package (the mode of
    /// the app is then checked to be the same).
    fn step(&mut self, f: usize) -> Option<Vec<String>> {
        let (time, mode) = {
            let mut ctx = Ctx::new(self.app.world_mut());
            let time = ctx.clock().frame_time();
            (time, current_mode(&mut ctx))
        };

        // The helper clocks follow the frame time.
        {
            let mut ctx = Ctx::new(self.app.world_mut());
            ctx.global().mouse.clock_mut().set_real_time(time);
        }
        if let Some(t0) = self.stroke_t0 {
            let mut clock = Clock::manual();
            clock.set_real_time(time - t0);
            let mut ctx = Ctx::new(self.app.world_mut());
            ctx.slot_scope::<SceneController, _>(|_, scene| {
                scene.system_mut().cue.stroke_clock = clock;
            });
        }

        for input in self.inputs.iter().filter(|i| i.frame == f) {
            if let Some((x, y)) = input.mouse {
                let mut ctx = Ctx::new(self.app.world_mut());
                let mouse = &mut ctx.global().mouse;
                mouse.watcher.has_mouse = true;
                mouse.watcher.x = x as f32;
                mouse.watcher.y = y as f32;
            }
            for event in &input.events {
                // The menu's key `n` starts the game.
                let event = if mode == Some(Mode::menu) && event == "n" {
                    // the game of this frame: its balls are where the trace has them
                    *self.next_balls.lock().unwrap() = balls_at(&self.trace[f]);
                    "enter-game"
                } else {
                    event
                };
                self.app
                    .world_mut()
                    .resource_mut::<PandaRuntime>()
                    .input
                    .throw_event(event, Vec::new());
            }
        }
        self.app.update();

        let trace_mode = self.trace[f]
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_owned();
        let mut mine = {
            let mut ctx = Ctx::new(self.app.world_mut());
            mode_name(current_mode(&mut ctx))
        };
        const STUBS: [&str; 5] = [
            "calculate",
            "shot",
            "call_shot",
            "ball_in_hand",
            "pick_ball",
        ];
        if self.follow_stubs
            && STUBS.contains(&mine)
            && (STUBS.contains(&trace_mode.as_str()) || trace_mode == "menu")
            && mine != trace_mode
        {
            let target = Mode::from_value(&trace_mode).expect("a mode");
            let mut ctx = Ctx::new(self.app.world_mut());
            if target == Mode::menu {
                pooltool_gui::panda::messenger::send(&mut ctx, "close-scene", &[]);
            }
            change_mode(&mut ctx, target, ModeArgs::none(), ModeArgs::none());
            mine = mode_name(Some(target));
        }

        // Track the stroke clock for the next frame.
        if mine == "stroke" {
            if self.stroke_t0.is_none() {
                self.stroke_t0 = Some(time);
            }
        } else {
            self.stroke_t0 = None;
        }

        if trace_mode == "menu" || trace_mode == "none" {
            assert_eq!(mine, trace_mode, "frame {f}: mode");
            return Some(Vec::new());
        }
        if !["aim", "view", "stroke"].contains(&trace_mode.as_str()) {
            assert_eq!(mine, trace_mode, "frame {f}: mode");
            return if self.follow_stubs {
                Some(Vec::new())
            } else {
                None
            };
        }
        Some(observe(&mut self.app, f, &self.trace[f].clone()))
    }

    /// Runs the first `frames` frames of the script (`step` of each).
    fn run_to(&mut self, frames: usize) {
        for f in 0..frames {
            let bad = self.step(f).expect("the modes of this package");
            assert!(bad.is_empty(), "{bad:?}");
        }
        self.next_frame = frames;
    }

    /// One frame that the script does not know: the helper clocks follow the frame time.
    fn free_frame(&mut self, events: &[&str]) {
        let f = self.next_frame;
        let time = {
            let mut ctx = Ctx::new(self.app.world_mut());
            ctx.clock().frame_time()
        };
        {
            let mut ctx = Ctx::new(self.app.world_mut());
            ctx.global().mouse.clock_mut().set_real_time(time);
        }
        for event in events {
            self.app
                .world_mut()
                .resource_mut::<PandaRuntime>()
                .input
                .throw_event(event, Vec::new());
        }
        self.app.update();
        self.next_frame = f + 1;
    }

    fn mode(&mut self) -> Option<Mode> {
        let mut ctx = Ctx::new(self.app.world_mut());
        current_mode(&mut ctx)
    }

    fn with_scene<R>(&mut self, f: impl FnOnce(&mut Ctx, &mut SceneController) -> R) -> R {
        let mut ctx = Ctx::new(self.app.world_mut());
        ctx.slot_scope::<SceneController, _>(f).expect("scene")
    }

    /// Runs the whole script; returns how many frames were compared.
    fn run(&mut self) -> usize {
        let mut compared = 0;
        let mut failures = Vec::new();
        for f in 0..self.trace.len() {
            match self.step(f) {
                None => break,
                Some(bad) => {
                    if self.trace[f]
                        .get("mode")
                        .and_then(Value::as_str)
                        .is_some_and(|m| ["aim", "view", "stroke"].contains(&m))
                    {
                        compared += 1;
                    }
                    failures.extend(bad);
                }
            }
            if failures.len() > 40 {
                break;
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures.join("\n")
        );
        compared
    }
}

#[test]
fn aim_mode_follows_the_aim_controls_trace() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("aim_controls");
    let frames = replay.run();
    assert!(frames > 100, "{frames} frames compared");
}

#[test]
fn stroke_mode_follows_the_stroke_trace() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("stroke");
    let frames = replay.run();
    assert!(frames > 25, "{frames} frames compared");
}

#[test]
fn view_mode_follows_the_view_mode_trace() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("view_mode");
    let frames = replay.run();
    assert!(frames > 60, "{frames} frames compared");
}

#[test]
fn the_replay_notices_a_wrong_value() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("aim_controls");
    replay.trace[20].insert("camera.phi".into(), Value::from(5.0));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| replay.run()));
    assert!(result.is_err(), "a changed value must be reported");
}

#[test]
fn escape_in_aim_and_view_and_the_stroke_that_ignores_it_follow_quit_flows() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("quit_flows");
    // four games: escape in aim, escape in view, a shot (the stubs of calculate and shot
    // stand in, escape closes the scene from there), and escape in the stroke mode
    replay.follow_stubs = true;
    let frames = replay.run();
    assert!(frames >= 30, "{frames} frames compared");
    assert_eq!(replay.mode(), Some(Mode::aim));
}

#[test]
fn a_shot_from_the_view_mode_records_where_it_was_stroked_from() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("view_shots");
    replay.run();
    assert_eq!(replay.mode(), Some(Mode::calculate));
    let mut ctx = Ctx::new(replay.app.world_mut());
    assert_eq!(with_mgr(&mut ctx, |m| m.mode_stroked_from), Some(Mode::aim));
    let strokes = replay.with_scene(|_, scene| scene.strokes.len());
    assert_eq!(strokes, 1, "the shot has its (empty) stroke");
}

/// Resets `can_shoot` however the test ends.
struct CannotShoot;

impl CannotShoot {
    fn new() -> Self {
        FORCE_CANNOT_SHOOT.store(true, Ordering::SeqCst);
        CannotShoot
    }
}

impl Drop for CannotShoot {
    fn drop(&mut self) {
        FORCE_CANNOT_SHOOT.store(false, Ordering::SeqCst);
    }
}

#[test]
fn the_stroke_mode_asks_for_the_call_while_the_shot_is_not_allowed() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    // the overlay of `call_shot_eight` (frames 292 to 294) is white at 0.8
    let trace = load_json("gui/traces/call_shot_eight.json");
    let frames = replay("call_shot_eight");
    let key = format!("ui2d.t/{}/0", stroke::CALL_SHOT_MESSAGE_TITLE);
    let shown: Vec<usize> = (0..frames.len())
        .filter(|i| frames[*i].contains_key(&key))
        .collect();
    assert_eq!(shown, vec![292, 293, 294], "{}", trace["meta"]["name"]);
    let colour = frames[292][&key][4].as_array().unwrap().clone();
    let colour: Vec<f64> = colour.iter().map(|x| x.as_f64().unwrap()).collect();
    for (m, e) in stroke::CALL_SHOT_MESSAGE_TEXT_FG.iter().zip(&colour) {
        assert!(Tol::GuiF32.accepts(*e, *m), "{colour:?}");
    }

    let mut replay = Replay::new("aim_controls");
    replay.run_to(8);
    assert_eq!(replay.mode(), Some(Mode::aim));
    let _cannot = CannotShoot::new();

    replay.free_frame(&["s"]);
    assert_eq!(replay.mode(), Some(Mode::stroke));
    let has_message = |replay: &mut Replay| {
        let mut ctx = Ctx::new(replay.app.world_mut());
        with_mode(&mut ctx, Mode::stroke, |m: &mut StrokeMode| {
            m.has_call_shot_message()
        })
        .unwrap()
    };
    assert!(
        has_message(&mut replay),
        "the message appears in the frame of the entry"
    );
    replay.free_frame(&[]);
    replay.free_frame(&[]);
    assert!(has_message(&mut replay));
    assert_eq!(replay.mode(), Some(Mode::stroke));

    replay.free_frame(&["s-up"]);
    assert_eq!(
        replay.mode(),
        Some(Mode::aim),
        "released: back to the mode before"
    );
    assert!(
        !has_message(&mut replay),
        "the message is gone with the mode"
    );
    // the stroke mode hid the cue and put the stick back; the aim mode shows it again
    let (visible, stick_x) = replay.with_scene(|ctx, scene| {
        let stick = scene.cue().get_node("cue_stick").unwrap();
        (
            scene.cue().visible(ctx.world()).unwrap(),
            stick.get_x(ctx.world()),
        )
    });
    assert!(visible);
    assert_eq!(stick_x, 0.0);
}

#[test]
fn space_in_aim_takes_the_shot_only_when_the_game_allows_it() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("aim_controls");
    replay.run_to(8);

    {
        let _cannot = CannotShoot::new();
        replay.free_frame(&["space"]);
        assert_eq!(replay.mode(), Some(Mode::aim), "refused");
        let strokes = replay.with_scene(|_, scene| scene.strokes.len());
        assert_eq!(strokes, 0);
        replay.free_frame(&["space-up"]);
    }

    replay.free_frame(&["space"]);
    assert_eq!(replay.mode(), Some(Mode::calculate));
    let mut ctx = Ctx::new(replay.app.world_mut());
    assert_eq!(with_mgr(&mut ctx, |m| m.mode_stroked_from), Some(Mode::aim));
    // the cue of the multisystem is what the nodes showed
    let (cue, render) = replay.with_scene(|ctx, scene| {
        let render = scene.cue().get_render_state(ctx.world()).unwrap();
        (scene.multisystem.active().unwrap().cue.clone(), render)
    });
    assert_eq!(cue.phi, render.phi);
    assert_eq!(cue.theta, render.theta);
    assert_eq!((cue.a, cue.b), (render.a, render.b));
    assert_eq!(cue.V0, 2.0, "the power of the aim mode stays");
    let strokes = replay.with_scene(|_, scene| scene.strokes.len());
    assert_eq!(strokes, 1);
}

#[test]
fn init_collisions_declares_the_cue_nodes() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new("aim_controls");
    replay.run_to(4);
    let mut ctx = Ctx::new(replay.app.world_mut());
    let (nodes, handler) = ctx
        .slot_scope::<CueAvoid, _>(|_, avoid| (avoid.avoid_nodes, avoid.collision_handler.clone()))
        .expect("cue_avoid");
    let nodes = nodes.expect("avoid_nodes");
    assert!(handler.is_some());
    let trav = pooltool_gui::panda::collide::ctrav(&mut ctx).expect("base.cTrav");
    assert_eq!(trav.get_num_colliders(), 1, "the segment of the cue stick");
    let render = ctx.global().render;
    let scene = render.find(ctx.world(), "scene");
    assert_eq!(nodes.scene, scene);
    assert!(!nodes.cue_stick_focus.is_empty() && !nodes.cue_stick.is_empty());
    assert_eq!(
        nodes.cue_stick_model.get_name(ctx.world()),
        "cue_stick_model"
    );
    assert_eq!(nodes.cue_collision_node.get_name(ctx.world()), "cue_cseg");
    assert!(
        tasks::has(&mut ctx, "collision_task") && tasks::has(&mut ctx, "collisionLoop"),
        "the mode adds the task, the traverser needs its loop"
    );
    let has_focus = Ctx::new(replay.app.world_mut())
        .slot_scope::<SceneController, _>(|_, scene| scene.cue().has_focus)
        .unwrap();
    assert!(has_focus);
}

#[test]
fn without_the_setting_there_is_no_avoidance_at_all() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::with_options(
        "aim_controls",
        GameOptions {
            cue_collision: false,
            ..GameOptions::default()
        },
    );
    // the frames of the trace are a different game (min_theta of the cushion): only
    // the first one is fed, then the mode runs on its own
    let bad = replay.step(0).unwrap();
    assert!(bad.is_empty());
    replay.step(1).unwrap();
    replay.step(2).unwrap();
    assert_eq!(replay.mode(), Some(Mode::aim));
    for _ in 0..5 {
        replay.free_frame(&[]);
    }
    let mut ctx = Ctx::new(replay.app.world_mut());
    let avoid = ctx.slot_scope::<CueAvoid, _>(|_, a| a.clone());
    assert!(avoid.is_none_or(|a| a.avoid_nodes.is_none() && a.min_theta == 0.0));
    assert!(pooltool_gui::panda::collide::ctrav(&mut ctx).is_none());
    assert!(!tasks::has(&mut ctx, "collision_task"));
    assert!(tasks::has(&mut ctx, "aim_task"));
}

#[test]
fn p_up_in_aim_goes_to_the_previous_shot_only_when_there_is_one() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    // a single shot: the key is consumed, nothing else happens
    let mut replay = Replay::new("aim_controls");
    replay.run_to(8);
    replay.free_frame(&["p-up"]);
    assert_eq!(replay.mode(), Some(Mode::aim));
    let mut ctx = Ctx::new(replay.app.world_mut());
    assert!(!get_keymap(&mut ctx).get(Action::prev_shot));

    // two shots: the previous one is shown in the shot mode
    let mut replay = Replay::with_options(
        "aim_controls",
        GameOptions {
            systems: 2,
            ..GameOptions::default()
        },
    );
    replay.run_to(8);
    replay.free_frame(&["p-up"]);
    assert_eq!(replay.mode(), Some(Mode::shot));
    let index = replay.with_scene(|_, scene| scene.multisystem.active_index);
    assert_eq!(
        index,
        Some(1),
        "the shot before the first one is the last one"
    );
}

// ---------------------------------------------------------------------------------
// min_theta of the real game: cushions and balls in the way of the stick
// ---------------------------------------------------------------------------------

fn table_name(name: &str) -> TableName {
    match name {
        "7 Ft Showood" => TableName::SEVEN_FOOT_SHOWOOD,
        "Generic Snooker" => TableName::SNOOKER_GENERIC,
        "Billiard (work in progress)" => TableName::BILLIARD_WIP,
        "Sum to Three (work in progress)" => TableName::SUMTOTHREE_WIP,
        other => panic!("table {other}"),
    }
}

fn game_type(name: &str) -> GameType {
    match name {
        "Eight Ball" => GameType::EIGHTBALL,
        "Nine Ball" => GameType::NINEBALL,
        "Three Cushion" => GameType::THREECUSHION,
        "Snooker" => GameType::SNOOKER,
        "Sum to Three" => GameType::SUMTOTHREE,
        other => panic!("game {other}"),
    }
}

/// What `Interface.create_scene`, `visual.cue.hide()` and `cue_avoid.init_collisions()`
/// leave for the system of a record of the oracle (`fixtures/g10/cue_render.json`,
/// `fixtures/g13/min_theta.json`).
fn scene_of_record(ctx: &mut Ctx, record: &Value) {
    let table = Table::from_table_specs(&prebuilt_specs(table_name(
        record["table"].as_str().unwrap(),
    )))
    .unwrap();
    let balls: Vec<Ball> = record["balls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let xy = b["xy"].as_array().unwrap();
            let params = BallParams {
                R: b["R"].as_f64().unwrap(),
                ..BallParams::default()
            };
            Ball::create(
                b["id"].as_str().unwrap(),
                Some([xy[0].as_f64().unwrap(), xy[1].as_f64().unwrap()]),
                None,
                params,
            )
        })
        .collect();
    let mut cue = Cue::from_game_type(game_type(record["game"].as_str().unwrap()), None).unwrap();
    cue.cue_ball_id = record["cue_ball_id"].as_str().unwrap().to_owned();
    assert_eq!(
        cue.specs.shaft_radius_at_tip,
        record["shaft_radius_at_tip"].as_f64().unwrap()
    );
    let system = System::from_ball_list(cue, table, balls).unwrap();
    let mut multisystem = MultiSystem::new();
    multisystem.append(system);

    let mut settings = Settings::default();
    settings.graphics.table = false;
    let render = ctx.global().render;
    render.attach_new_node(ctx.world(), "scene");
    let mut scene = SceneController::new(multisystem, settings);
    scene.attach_system(0).unwrap();
    scene.buildup(ctx, Some(&NO_ENVIRONMENT)).unwrap();
    scene.cue().hide(ctx.world()).unwrap();
    ctx.global().register(scene);
    collision::init_collisions(ctx);
}

/// Every state of every scene of a fixture: the cue is posed, the segment laid flat,
/// the scene traversed, `collision_task` run, and `min_theta` compared. Returns the
/// number of states, those with a ball other than the cue ball in the way and the
/// largest deviation.
fn check_min_theta_fixture(path: &str) -> (usize, usize, f64) {
    let fixture = load_json(path);
    let mut app = loader_app();
    let (mut states, mut with_ball, mut worst) = (0, 0, 0.0_f64);
    let mut failures = Vec::new();
    for record in fixture["scenes"].as_array().unwrap() {
        let name = record["name"].as_str().unwrap();
        let mut ctx = Ctx::new(app.world_mut());
        scene_of_record(&mut ctx, record);
        let cue_ball = record["cue_ball_id"].as_str().unwrap().to_owned();

        for (k, state) in record["states"].as_array().unwrap().iter().enumerate() {
            let get = |key: &str| state[key].as_f64().unwrap();
            let (phi, theta, a, b) = (get("phi"), get("theta"), get("a"), get("b"));
            ctx.slot_scope::<SceneController, _>(|ctx, scene| {
                let cue = &mut scene.multisystem.active_mut().unwrap().cue;
                cue.phi = phi;
                cue.theta = theta;
                cue.a = a;
                cue.b = b;
                let cue = cue.clone();
                scene.system_mut().cue.set_cue(&cue);
                scene
                    .cue()
                    .set_render_state_as_object_state(ctx.world())
                    .unwrap();
                // lay the segment flat, then traverse (what the frame does)
                let focus = scene.cue().get_node("cue_stick_focus").unwrap();
                let cseg = scene.cue().get_node("cue_cseg").unwrap();
                let r = focus.get_r(ctx.world());
                cseg.set_r(ctx.world(), -r);
            })
            .unwrap();
            let render = ctx.global().render;
            let trav = pooltool_gui::panda::collide::ctrav(&mut ctx).unwrap();
            trav.traverse(ctx.world(), render);
            collision::collision_task(&mut ctx);
            let mine = collision::min_theta(&mut ctx);

            let blocked = state["entries"].as_array().unwrap().iter().any(|e| {
                let into = e["into"].as_str().unwrap();
                into.starts_with("ball_csphere_")
                    && into != format!("ball_csphere_{cue_ball}")
                    && e["has_surface_point"].as_bool().unwrap()
            });
            with_ball += usize::from(blocked);
            states += 1;

            let expected = state["min_theta"].as_f64().unwrap();
            worst = worst.max((mine - expected).abs());
            // Panda3D's capsule test runs in single precision: the normal of a ball
            // contact is off by up to 5e-5 (`panda::collide`), and `arccos` of it makes
            // the angle off by up to 3e-4 relative; the cushion planes are exact to f32
            let tol = if blocked {
                Tol::Close {
                    rtol: 5e-4,
                    atol: 2e-4,
                }
            } else {
                Tol::GuiF32
            };
            if !tol.accepts(mine, expected) {
                failures.push(format!(
                    "{path} {name} state {k} (blocked: {blocked}): {mine} != {expected}"
                ));
            }
        }

        // `Interface.close_scene`: the next scene must not meet this one's nodes
        let render = ctx.global().render;
        render.find(ctx.world(), "scene").remove_node(ctx.world());
        ctx.global().take::<SceneController>();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    (states, with_ball, worst)
}

#[test]
fn min_theta_matches_the_real_game_for_cushions_and_balls() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    isolate();
    let (n10, balls10, worst10) = check_min_theta_fixture("g10/cue_render.json");
    assert_eq!(n10, 240);
    assert!(balls10 >= 2, "{balls10}");
    let (n13, balls13, worst13) = check_min_theta_fixture("g13/min_theta.json");
    assert_eq!(n13, 280);
    assert!(balls13 >= 150, "{balls13} states with a blocking ball");
    eprintln!("min_theta: worst deviation {worst10:.3e} (g10), {worst13:.3e} (g13)");
}
