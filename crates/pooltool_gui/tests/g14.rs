//! Package G14: call shot, ball in hand and pick ball modes.
//!
//! The first half tests the pure logic (selection, placement validity,
//! constraints) against the Python source. The second half (`rig`) runs the
//! three modes over the mode manager of G12 and a scene of G11 (table, balls,
//! cue; no window, no GPU) and compares what they register with the traces of
//! O03 (`call_shot_escape`, `call_shot_eight`, `ball_in_hand_free`,
//! `ball_in_hand_nine`, `pick_ball_aim`). The traces themselves need the aim
//! and shot modes of G13 and G15 and are replayed by G16.

use pooltool::constants::{POCKETED, ROLLING, STATIONARY};
use pooltool::objects::table::components::Pocket;
use pooltool::ruleset::datatypes::{BallInHandOptions, ShotConstraints};
use pooltool_gui::modes::ball_in_hand::MSG_SELECT_BALL;
use pooltool_gui::modes::ball_in_hand::*;
use pooltool_gui::modes::call_shot::{self as cs, *};
use pooltool_gui::modes::pick_ball::*;

fn ball(id: &str, x: f64, y: f64, s: i64) -> BallInfo {
    BallInfo {
        id: id.into(),
        pos: [x, y, 0.028575],
        state: s,
        radius: 0.028575,
    }
}

fn constraints(movable: Option<Vec<&str>>, call_shot: bool) -> ShotConstraints {
    ShotConstraints::new(
        BallInHandOptions::ANYWHERE,
        movable.map(|m| m.into_iter().map(String::from).collect()),
        None,
        vec!["1".into(), "2".into(), "3".into()],
        call_shot,
    )
}

fn balls() -> Vec<BallInfo> {
    vec![
        ball("cue", 0.5, 0.5, STATIONARY),
        ball("1", 0.1, 0.1, STATIONARY),
        ball("2", 0.9, 0.9, ROLLING),
        ball("3", 0.2, 0.2, POCKETED),
    ]
}

fn pockets() -> Vec<Pocket> {
    vec![
        Pocket::new("lb", [0.0, 0.0, 0.0], 0.06, None, None).unwrap(),
        Pocket::new("rt", [1.0, 2.0, 0.0], 0.06, None, None).unwrap(),
    ]
}

#[test]
fn call_shot_closest_ball_skips_pocketed_and_unhittable() {
    let c = constraints(None, true);
    let b = balls();
    let got = CallShotLogic::find_closest_ball(&b, &c, [0.21, 0.21, 0.0]).unwrap();
    assert_eq!(got.id, "1");
    let none = CallShotLogic::find_closest_ball(&b[..1], &c, [0.0; 3]);
    assert!(none.is_none());
}

#[test]
fn call_shot_full_selection() {
    let mut c = constraints(None, true);
    let b = balls();
    let p = pockets();
    let mut mode = CallShotLogic::new();
    assert_eq!(
        mode.enter(&c),
        CallShotEffect::ShowMessage(cs::MSG_SELECT_BALL)
    );
    let mut km = CallShotKeymap::default();

    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert_eq!(fx, vec![CallShotEffect::AddBallHighlight("1".into())]);

    km.next = true;
    let (_, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert!(!km.next);
    assert_eq!(c.ball_call.as_deref(), Some("1"));
    assert_eq!(mode.picking, Some(Picking::Pocket));
    assert_eq!(fx[0], CallShotEffect::ShowTransBall);

    // Pocket phase: highlight moves to the closest pocket, click confirms.
    km.next = true;
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.9, 1.9, 0.0],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "Player 1",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(c.pocket_call.as_deref(), Some("rt"));
    assert!(fx.contains(&CallShotEffect::LogNeutral(
        "Player 1 called the 1 in the 'rt' pocket".into()
    )));
    assert_eq!(fx.last(), Some(&CallShotEffect::ChangeModeToLast));
}

#[test]
fn call_shot_not_required_and_key_release() {
    let mut c = constraints(None, false);
    let b = balls();
    let p = pockets();
    let mut mode = CallShotLogic::new();
    assert_eq!(
        mode.enter(&c),
        CallShotEffect::ShowMessage(cs::MSG_NOT_REQUIRED)
    );
    let mut km = CallShotKeymap::default();
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "P",
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert_eq!(fx, vec![CallShotEffect::ShowMessage(cs::MSG_NOT_REQUIRED)]);
    km.call_shot = false;
    let (st, fx) = mode
        .call_shot_task(CallShotFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            pockets: &p,
            constraints: &mut c,
            player_name: "P",
        })
        .unwrap();
    assert_eq!(
        (st, fx),
        (TaskStatus::Done, vec![CallShotEffect::ChangeModeToLast])
    );
}

#[test]
fn call_shot_confirm_without_ball_is_python_crash() {
    let mut c = constraints(None, true);
    c.hittable.clear();
    let b = balls();
    let p = pockets();
    let mut mode = CallShotLogic::new();
    mode.enter(&c);
    let mut km = CallShotKeymap {
        next: true,
        ..Default::default()
    };
    let r = mode.call_shot_task(CallShotFrame {
        keymap: &mut km,
        fixation: [0.0; 3],
        balls: &b,
        pockets: &p,
        constraints: &mut c,
        player_name: "P",
    });
    assert!(matches!(r, Err(pooltool::error::Error::Assertion(_))));
}

#[test]
fn highlight_animation_values() {
    let (h, a, s) = cs::highlight_animation(0.0);
    assert_eq!((h, a, s), (0.12, 0.27, 2.2));
}

#[test]
fn ball_in_hand_enter_phases() {
    let ids = ["cue", "1", "2"];
    let mut m = BallInHandLogic::new();
    let c = constraints(None, true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_SELECT_BALL)
    );
    assert_eq!(m.picking, Some(BallInHandPicking::Ball));

    let mut m = BallInHandLogic::new();
    let c = constraints(Some(vec![]), true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_NO_BALLS)
    );
    assert_eq!(m.picking, None);

    let mut m = BallInHandLogic::new();
    let c = constraints(Some(vec!["cue"]), true);
    assert_eq!(
        m.enter(&c, &ids).unwrap(),
        BallInHandEffect::ShowMessage(MSG_PLACE_BALL)
    );
    assert_eq!(m.grabbed_ball.as_deref(), Some("cue"));

    let mut m = BallInHandLogic::new();
    let c = constraints(Some(vec!["nope"]), true);
    assert!(matches!(
        m.enter(&c, &ids),
        Err(pooltool::error::Error::Key(_))
    ));
}

#[test]
fn ball_in_hand_placement_overlap_boundary() {
    let b = balls();
    let grabbed = &b[0];
    // just inside 2R is invalid (the test is `<=`; exact equality is not
    // representable in floats here).
    let touching = [0.1 + 2.0 * 0.028575 - 1e-6, 0.1, 0.028575];
    assert!(!BallInHandLogic::placement_valid(grabbed, touching, &b));
    let apart = [0.1 + 2.0 * 0.028575 + 1e-6, 0.1, 0.028575];
    assert!(BallInHandLogic::placement_valid(grabbed, apart, &b));
    // the grabbed ball itself and pocketed balls: pocketed ball "3" at (0.2,0.2)
    // still blocks (Python does not look at the state).
    assert!(!BallInHandLogic::placement_valid(
        grabbed,
        [0.2, 0.2, 0.028575],
        &b
    ));
}

#[test]
fn ball_in_hand_movable_count_and_closest() {
    let b = balls();
    let c = constraints(None, true);
    assert_eq!(BallInHandLogic::movable_count(&c, &b), 3);
    let c = constraints(Some(vec!["1", "2"]), true);
    assert_eq!(BallInHandLogic::movable_count(&c, &b), 2);
    let got = BallInHandLogic::find_closest_ball(&b, &c, [0.4, 0.4, 0.0]).unwrap();
    assert_eq!(got.id, "1");
}

#[test]
fn ball_in_hand_pick_and_place_flow() {
    let b = balls();
    let c = constraints(Some(vec!["1", "2"]), true);
    let mut m = BallInHandLogic::new();
    m.enter(&c, &["cue", "1", "2"]).unwrap();
    let mut km = BallInHandKeymap::default();
    let node = [0.1, 0.1, 0.028575];
    let (_, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.1, 0.1, 0.0],
            balls: &b,
            grabbed_node_pos: node,
            constraints: &c,
        })
        .unwrap();
    assert_eq!(
        fx,
        vec![BallInHandEffect::AddGrabSelectionHighlight("1".into())]
    );
    km.next = true;
    m.ball_in_hand_task(BallInHandFrame {
        keymap: &mut km,
        fixation: [0.1, 0.1, 0.0],
        balls: &b,
        grabbed_node_pos: node,
        constraints: &c,
    })
    .unwrap();
    assert_eq!(m.picking, Some(BallInHandPicking::Placement));

    // invalid: on top of ball "cue"
    km.next = true;
    let (_, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.5, 0.5, 0.0],
            balls: &b,
            grabbed_node_pos: [0.5, 0.5, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert!(fx.contains(&BallInHandEffect::ShowMessage(MSG_INVALID)));
    assert!(fx.contains(&BallInHandEffect::ResetInstructionAfter(1.5)));

    // valid: two movable balls -> back to selection, stays in the mode
    km.next = true;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.7, 0.3, 0.0],
            balls: &b,
            grabbed_node_pos: [0.7, 0.3, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Cont);
    assert!(fx.contains(&BallInHandEffect::CommitPlacement("1".into())));
    assert_eq!(m.picking, Some(BallInHandPicking::Ball));
    assert_eq!(m.grabbed_ball, None);
}

#[test]
fn ball_in_hand_single_movable_exits_and_none_option_idles() {
    let b = balls();
    let mut c = constraints(Some(vec!["cue"]), true);
    let mut m = BallInHandLogic::new();
    m.enter(&c, &["cue"]).unwrap();
    let mut km = BallInHandKeymap {
        next: true,
        ..Default::default()
    };
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.7, 0.3, 0.0],
            balls: &b,
            grabbed_node_pos: [0.7, 0.3, 0.028575],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(
        fx.last(),
        Some(&BallInHandEffect::ChangeModeToLast {
            load_prev_cam: true
        })
    );

    c.ball_in_hand = BallInHandOptions::NONE;
    km.next = true;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            grabbed_node_pos: [0.0; 3],
            constraints: &c,
        })
        .unwrap();
    assert_eq!((st, fx.len()), (TaskStatus::Cont, 0));
    assert!(km.next, "NONE returns before the keymap is touched");

    km.ball_in_hand = false;
    let (st, fx) = m
        .ball_in_hand_task(BallInHandFrame {
            keymap: &mut km,
            fixation: [0.0; 3],
            balls: &b,
            grabbed_node_pos: [0.0; 3],
            constraints: &c,
        })
        .unwrap();
    assert_eq!(st, TaskStatus::Done);
    assert_eq!(
        fx,
        vec![BallInHandEffect::ChangeModeToLast {
            load_prev_cam: false
        }]
    );
}

#[test]
fn pick_ball_prints_once_and_returns() {
    let mut m = PickBallLogic::new();
    let (st, fx) = m.pick_ball_task();
    assert_eq!(st, cs::TaskStatus::Done);
    assert_eq!(
        fx,
        vec![
            PickBallEffect::PrintStderr(
                "NotImplementedError: Woops, this is in a broken state, don't press that".into()
            ),
            PickBallEffect::ChangeModeToLast
        ]
    );
    let (_, fx) = m.pick_ball_task();
    assert_eq!(fx, vec![PickBallEffect::ChangeModeToLast]);
}

#[test]
fn pick_ball_find_closest_respects_can_cue() {
    let b = balls();
    let can = vec!["2".to_string(), "3".to_string()];
    let got = PickBallLogic::find_closest_ball(&b, &can, [0.2, 0.2, 0.0]).unwrap();
    assert_eq!(got.id, "2");
}

// ---------------------------------------------------------------------------
// The modes over the mode manager and a scene
// ---------------------------------------------------------------------------

mod rig {
    use std::any::Any;
    use std::sync::{Arc, Mutex};

    use bevy::asset::AssetMetaCheck;
    use bevy::prelude::*;
    use bevy::render::RenderPlugin;
    use bevy::render::settings::{RenderCreation, WgpuSettings};
    use bevy::window::ExitCondition;
    use bevy::winit::WinitPlugin;
    use pooltool::config::Settings;
    use pooltool::game::datatypes::GameType;
    use pooltool::layouts::get_rack;
    use pooltool::objects::cue::datatypes::Cue;
    use pooltool::objects::table::datatypes::{Table, TableType};
    use pooltool::ruleset::datatypes::{BallInHandOptions, ShotConstraints};
    use pooltool::system::datatypes::{MultiSystem, System};
    use pooltool_gui::action::Action;
    use pooltool_gui::camera::Camera;
    use pooltool_gui::globals::Global;
    use pooltool_gui::modes::ball_in_hand::BallInHandMode;
    use pooltool_gui::modes::call_shot::{self, CallShotMode, GameAccess, GameHandle};
    use pooltool_gui::modes::datatypes::{
        BaseMode, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager, change_mode, current_mode,
        get_keymap, init_modes, last_mode, update_event_baseline,
    };
    use pooltool_gui::modes::pick_ball::PickBallMode;
    use pooltool_gui::panda::clock::ClockMode;
    use pooltool_gui::panda::loader::LoaderPlugin;
    use pooltool_gui::panda::text::FontPool;
    use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
    use pooltool_gui::scene::{SceneComponents, SceneController};
    use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};

    pub static SCENE: Mutex<()> = Mutex::new(());

    pub fn isolate() {
        static READY: std::sync::Once = std::sync::Once::new();
        pooltool::testkit::isolate_config();
        READY.call_once(|| {
            pooltool::physics::resolve::resolver::Resolver::default(false).unwrap();
            pooltool::physics::resolve::resolver::Resolver::default(true).unwrap();
        });
    }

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

    /// `Global.game`: constraints, a log and the active player.
    pub struct FakeGame {
        pub constraints: Mutex<ShotConstraints>,
        pub log: Mutex<Vec<(String, String)>>,
        pub can_cue: Vec<String>,
    }

    impl GameAccess for FakeGame {
        fn shot_constraints(&self) -> ShotConstraints {
            self.constraints.lock().unwrap().clone()
        }
        fn set_ball_call(&self, ball_id: Option<String>) {
            self.constraints.lock().unwrap().ball_call = ball_id;
        }
        fn set_pocket_call(&self, pocket_id: Option<String>) {
            self.constraints.lock().unwrap().pocket_call = pocket_id;
        }
        fn active_player_name(&self) -> String {
            "Player 1".to_string()
        }
        fn active_player_can_cue(&self) -> Vec<String> {
            self.can_cue.clone()
        }
        fn log_add_msg(&self, msg: &str, sentiment: &str) {
            self.log
                .lock()
                .unwrap()
                .push((msg.to_string(), sentiment.to_string()));
        }
    }

    /// The mode the three modes come from (`aim`, `view`): only its keymap.
    struct Stub {
        base: ModeBase,
    }

    impl BaseMode for Stub {
        fn base(&self) -> &ModeBase {
            &self.base
        }
        fn enter(&mut self, _ctx: &mut Ctx, _args: ModeArgs) {}
        fn exit(&mut self, _ctx: &mut Ctx, _args: ModeArgs) {}
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    fn aim_factory(_: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Stub {
            base: ModeBase::new(Mode::aim, &[(Action::quit, false)]).unwrap(),
        })
    }

    pub struct Rig {
        pub app: App,
        pub game: Arc<FakeGame>,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Rig {
        pub fn new(constraints: ShotConstraints, can_cue: &[&str]) -> Rig {
            isolate();
            let guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
            let mut app = loader_app();
            {
                let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
                let clock = rt.task_mgr.clock_mut();
                clock.set_mode(ClockMode::NonRealTime);
                clock.set_dt(0.1);
            }
            // A nine ball rack on a pocket table.
            let table = Table::default(TableType::POCKET).unwrap();
            let balls = get_rack(GameType::NINEBALL, &table, None, None, 1e-3).unwrap();
            let cue = Cue::from_game_type(GameType::NINEBALL, None).unwrap();
            let mut multisystem = MultiSystem::new();
            multisystem.append(System::new(cue, table, balls).unwrap());
            let mut scene = SceneController::new(multisystem, Settings::default());
            let world = app.world_mut();
            let render = world.resource::<Global>().render;
            render.attach_new_node(world, "scene");
            scene
                .attach_system(scene.multisystem.active_index.unwrap() as usize)
                .unwrap();
            let mut ctx = Ctx::new(world);
            scene
                .buildup(
                    &mut ctx,
                    Some(&[
                        SceneComponents::Table,
                        SceneComponents::Balls,
                        SceneComponents::Cue,
                    ]),
                )
                .unwrap();
            ctx.global().register(scene);

            let mut cam = Camera::new();
            cam.init(&mut ctx).unwrap();
            let render = ctx.global().render;
            cam.fixate(ctx.world(), [0.5, 1.0, 0.0], render);
            ctx.global().register(cam);

            let game = Arc::new(FakeGame {
                constraints: Mutex::new(constraints),
                log: Mutex::new(Vec::new()),
                can_cue: can_cue.iter().map(|s| s.to_string()).collect(),
            });
            ctx.global().register(GameHandle(game.clone()));

            ctx.global().register(ModeManager::new(vec![
                (Mode::aim, aim_factory as ModeFactory),
                (Mode::call_shot, CallShotMode::factory),
                (Mode::ball_in_hand, BallInHandMode::factory),
                (Mode::pick_ball, PickBallMode::factory),
            ]));
            init_modes(&mut ctx);
            update_event_baseline(&mut ctx);
            Rig {
                app,
                game,
                _guard: guard,
            }
        }

        pub fn ctx<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R) -> R {
            let mut ctx = Ctx::new(self.app.world_mut());
            f(&mut ctx)
        }

        pub fn change(&mut self, mode: Mode) {
            self.ctx(|ctx| change_mode(ctx, mode, ModeArgs::none(), ModeArgs::none()));
        }

        pub fn press(&mut self, event: &str) {
            self.app
                .world_mut()
                .resource_mut::<PandaRuntime>()
                .input
                .throw_event(event, Vec::new());
        }

        pub fn mode(&mut self) -> Option<Mode> {
            self.ctx(current_mode)
        }

        pub fn last_mode(&mut self) -> Option<Mode> {
            self.ctx(last_mode)
        }

        pub fn keymap(&mut self, action: Action) -> bool {
            self.ctx(|ctx| get_keymap(ctx).get(action))
        }

        pub fn tasks(&mut self) -> Vec<String> {
            self.ctx(|ctx| ctx.runtime().task_mgr.all_task_names())
        }

        pub fn events(&mut self) -> Vec<String> {
            self.ctx(|ctx| ctx.runtime().messenger.get_events())
        }

        /// Puts the camera fixation at `(x, y)` (what the mouse does).
        pub fn fixate_at(&mut self, x: f32, y: f32) {
            self.ctx(|ctx| {
                let fixation = ctx.global().get::<Camera>().unwrap().fixation;
                fixation.set_x(ctx.world(), x);
                fixation.set_y(ctx.world(), y);
            });
        }

        pub fn ball_pos(&mut self, id: &str) -> [f64; 3] {
            self.ctx(|ctx| {
                let g = ctx.global();
                g.get::<SceneController>().unwrap().balls()[id]
                    .ball()
                    .state
                    .rvw[0]
            })
        }

        pub fn node_pos(&mut self, id: &str) -> Vec3 {
            self.ctx(|ctx| {
                let nodes = call_shot::ball_nodes(ctx, id);
                nodes.pos.get_pos(ctx.world())
            })
        }

        pub fn system_ball_pos(&mut self, id: &str) -> [f64; 3] {
            self.ctx(|ctx| {
                let g = ctx.global();
                let scene = g.get::<SceneController>().unwrap();
                scene.multisystem.active().unwrap().balls[id].state.rvw[0]
            })
        }
    }

    pub fn shot_constraints(call_shot: bool, movable: Option<Vec<&str>>) -> ShotConstraints {
        let hittable = ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        ShotConstraints::new(
            BallInHandOptions::ANYWHERE,
            movable.map(|m| m.into_iter().map(String::from).collect()),
            None,
            hittable,
            call_shot,
        )
    }
}

// The tests.

use pooltool_gui::action::Action;
use pooltool_gui::modes::ball_in_hand::BallInHandPicking;
use pooltool_gui::modes::call_shot;
use pooltool_gui::modes::call_shot::Picking;
use pooltool_gui::modes::datatypes::Mode;
use rig::{Rig, shot_constraints};

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// Frame 0 of the first frame of `mode` in the trace `name`: the events the
/// mode registered (without the baseline of the game), its tasks (without the
/// frame work of the scene and the HUD) and its keymap.
fn trace_enter(name: &str, mode: &str) -> (Vec<String>, Vec<String>, Vec<(String, bool)>) {
    let trace = pooltool::testkit::fixtures::load_json(&format!("gui/traces/{name}.json"));
    let frames = trace["frames"].as_array().unwrap();
    let mut events = Vec::new();
    let mut tasks = Vec::new();
    let mut keymap: Vec<(String, bool)> = Vec::new();
    let mut found = false;
    for frame in frames {
        let set = &frame["set"];
        if set["mode"] == mode {
            found = true;
        }
        if found {
            events = set["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e.as_str().unwrap().to_string())
                .collect();
            tasks = set["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e.as_str().unwrap().to_string())
                .collect();
            keymap = set
                .as_object()
                .unwrap()
                .iter()
                .filter_map(|(k, v)| {
                    k.strip_prefix("keymap.")
                        .map(|a| (a.to_string(), v.as_bool().unwrap()))
                })
                .collect();
            break;
        }
    }
    assert!(found, "{mode} not in {name}");
    let baseline = ["close-scene", "enter-game", "toggle-help", "window-event"];
    events.retain(|e| !baseline.contains(&e.as_str()));
    tasks.retain(|t| t.ends_with("_task"));
    (sorted(events), sorted(tasks), keymap)
}

fn is_hidden(rig: &mut Rig, node: pooltool_gui::panda::NodePath) -> bool {
    rig.ctx(|ctx| node.is_hidden(ctx.world()))
}

fn scale_of(rig: &mut Rig, id: &str) -> f32 {
    let pos = rig.ctx(|ctx| call_shot::ball_nodes(ctx, id).pos);
    rig.ctx(|ctx| pos.get_scale(ctx.world()).x)
}

#[test]
fn call_shot_registers_like_the_trace() {
    for name in ["call_shot_escape", "call_shot_eight"] {
        let (events, tasks, keymap) = trace_enter(name, "call_shot");
        let mut rig = Rig::new(shot_constraints(true, None), &[]);
        rig.change(Mode::aim);
        rig.change(Mode::call_shot);
        assert_eq!(sorted(rig.events()), events, "{name}");
        let ours: Vec<String> = sorted(
            rig.tasks()
                .into_iter()
                .filter(|t| t.ends_with("_task") && t != "shot_playback_tick")
                .collect(),
        );
        assert_eq!(ours, tasks, "{name}");
        for (action, state) in keymap {
            if action == "call_shot" || action == "next" {
                assert_eq!(rig.keymap(action_of(&action)), state, "{name} {action}");
            }
        }
        assert_eq!(rig.last_mode(), Some(Mode::aim));
        assert_eq!(rig.mode(), Some(Mode::call_shot));
    }
}

fn action_of(name: &str) -> Action {
    Action::ALL
        .iter()
        .copied()
        .find(|a| a.value() == name)
        .unwrap()
}

#[test]
fn call_shot_picks_a_ball_then_a_pocket() {
    let mut rig = Rig::new(shot_constraints(true, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::call_shot);
    // The first frame: the closest hittable ball to the fixation (the camera
    // is fixated at (0.5, 1.0): ball 1 is the nearest).
    rig.fixate_at(0.4953, 1.4859);
    rig.app.update();
    let tasks = rig.tasks();
    assert!(tasks.contains(&"call_shot_ball_highlight_animation".to_string()));
    assert!(
        !tasks.contains(&"update_shadow_1".to_string()),
        "the shadow task of the highlighted ball is stopped"
    );
    assert!((scale_of(&mut rig, "1") - 1.3).abs() < 1e-5);

    // A click selects the ball; the ghost ball appears.
    rig.press("mouse1-up");
    rig.app.update();
    assert_eq!(
        rig.ctx(|ctx| call_shot::game(ctx).shot_constraints().ball_call),
        Some("1".to_string())
    );
    assert!(!rig.keymap(Action::next), "next is consumed");

    // The pocket closest to the fixation gets the ball.
    rig.fixate_at(0.99, 1.98);
    rig.app.update();
    rig.app.update();
    rig.app.update();
    let pos = rig.node_pos("1");
    assert!((f64::from(pos.x) - 1.020086352775479).abs() < 1e-5, "{pos}");
    assert!(
        (f64::from(pos.y) - 2.0106863527754792).abs() < 1e-5,
        "{pos}"
    );

    rig.press("mouse1-up");
    rig.app.update();
    assert_eq!(
        rig.game.log.lock().unwrap().clone(),
        vec![(
            "Player 1 called the 1 in the 'rt' pocket".to_string(),
            "neutral".to_string()
        )]
    );
    let c = rig.game.shot_constraints();
    assert_eq!(c.ball_call.as_deref(), Some("1"));
    assert_eq!(c.pocket_call.as_deref(), Some("rt"));

    // Back to the mode before, with everything cleaned up.
    assert_eq!(rig.mode(), Some(Mode::aim));
    assert_eq!(rig.last_mode(), Some(Mode::call_shot));
    let tasks = rig.tasks();
    assert!(!tasks.iter().any(|t| t == "call_shot_task"
        || t == "call_shot_ball_highlight_animation"
        || t == "shared_task"));
    assert!(tasks.contains(&"update_shadow_1".to_string()));
    assert!((scale_of(&mut rig, "1") - 1.0).abs() < 1e-5);
    let back = rig.ball_pos("1");
    let pos = rig.node_pos("1");
    assert!(
        (f64::from(pos.x) - back[0]).abs() < 1e-5,
        "ball is put back"
    );
    assert!((f64::from(pos.y) - back[1]).abs() < 1e-5);
    assert!(
        rig.ctx(|ctx| ctx.runtime().messenger.get_events())
            .is_empty()
    );
}

#[test]
fn call_shot_state_follows_the_selection() {
    let mut rig = Rig::new(shot_constraints(true, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::call_shot);
    rig.fixate_at(0.4953, 1.4859);
    rig.app.update();
    let (picking, closest) = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<call_shot::CallShotMode, _>(
            ctx,
            Mode::call_shot,
            |m| (m.picking(), m.closest_ball()),
        )
        .unwrap()
    });
    assert_eq!(picking, Some(Picking::Ball));
    assert_eq!(closest.as_deref(), Some("1"));
}

#[test]
fn call_shot_not_required_waits_for_the_key_release() {
    let mut rig = Rig::new(shot_constraints(false, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::call_shot);
    rig.fixate_at(0.4953, 1.4859);
    rig.press("mouse1-up");
    rig.app.update();
    rig.app.update();
    let tasks = rig.tasks();
    assert!(!tasks.contains(&"call_shot_ball_highlight_animation".to_string()));
    assert_eq!(rig.mode(), Some(Mode::call_shot));
    assert!(rig.game.shot_constraints().ball_call.is_none());
    // The message of the mode is on the screen exactly once.
    let overlay = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<call_shot::CallShotMode, _>(
            ctx,
            Mode::call_shot,
            |m| m.instruction_message().current(),
        )
        .unwrap()
    });
    assert_eq!(overlay, Some(call_shot::MSG_NOT_REQUIRED));

    rig.press("c-up");
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::aim));
    let overlay = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<call_shot::CallShotMode, _>(
            ctx,
            Mode::call_shot,
            |m| m.instruction_message().current(),
        )
        .unwrap()
    });
    assert_eq!(overlay, None, "the message is gone on exit");
}

#[test]
fn ball_in_hand_registers_like_the_trace() {
    for (name, movable) in [("ball_in_hand_free", None), ("ball_in_hand_nine", None)] {
        let (events, tasks, keymap) = trace_enter(name, "ball_in_hand");
        let mut rig = Rig::new(shot_constraints(false, movable), &[]);
        rig.change(Mode::aim);
        rig.change(Mode::ball_in_hand);
        assert_eq!(sorted(rig.events()), events, "{name}");
        let ours: Vec<String> = sorted(
            rig.tasks()
                .into_iter()
                .filter(|t| t.ends_with("_task") && t != "shot_playback_tick")
                .collect(),
        );
        assert_eq!(ours, tasks, "{name}");
        for (action, state) in keymap {
            if action == "ball_in_hand" || action == "next" {
                assert_eq!(rig.keymap(action_of(&action)), state, "{name} {action}");
            }
        }
    }
}

fn picking(rig: &mut Rig) -> Option<BallInHandPicking> {
    rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| m.picking())
        .unwrap()
    })
}

fn grabbed(rig: &mut Rig) -> Option<String> {
    rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| m.grabbed_ball())
        .unwrap()
    })
}

#[test]
fn ball_in_hand_grabs_moves_and_places_a_ball() {
    let mut rig = Rig::new(shot_constraints(false, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::ball_in_hand);
    assert_eq!(picking(&mut rig), Some(BallInHandPicking::Ball));

    // The ball closest to the fixation is highlighted.
    rig.fixate_at(0.4953, 1.5849);
    rig.app.update();
    assert_eq!(grabbed(&mut rig).as_deref(), Some("9"));
    assert!(
        rig.tasks()
            .contains(&"grab_selection_highlight_animation".to_string())
    );
    assert!((scale_of(&mut rig, "9") - 1.3).abs() < 1e-5);

    // A click grabs it: the fixation goes to the ball, the ghost stays.
    rig.press("mouse1-up");
    rig.app.update();
    assert_eq!(picking(&mut rig), Some(BallInHandPicking::Placement));
    assert!(
        !rig.tasks()
            .contains(&"grab_selection_highlight_animation".to_string())
    );
    assert!((scale_of(&mut rig, "9") - 1.0).abs() < 1e-5);
    let ghost = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| m.trans_ball())
        .unwrap()
    });
    let ghost = ghost.expect("the ghost ball");
    assert!(!is_hidden(&mut rig, ghost));
    let fixation = rig.ctx(|ctx| {
        let f = ctx
            .global()
            .get::<pooltool_gui::camera::Camera>()
            .unwrap()
            .fixation;
        f.get_pos(ctx.world())
    });
    assert!((f64::from(fixation.x) - 0.4953).abs() < 1e-3, "{fixation}");

    // The ball follows the fixation.
    rig.fixate_at(0.2, 0.3);
    rig.app.update();
    let pos = rig.node_pos("9");
    assert!(
        (pos.x - 0.2).abs() < 1e-6 && (pos.y - 0.3).abs() < 1e-6,
        "{pos}"
    );
    let old = rig.ball_pos("9");
    assert!(
        (old[0] - 0.4953).abs() < 1e-3,
        "the object state is unchanged until the click"
    );

    // A click on a free spot places it: the render, the scene copy and the
    // game's ball agree; with other balls movable the mode asks for the next.
    rig.press("mouse1-up");
    rig.app.update();
    let placed = rig.ball_pos("9");
    assert_eq!(placed[0] as f32, 0.2_f32);
    assert_eq!(placed[1] as f32, 0.3_f32);
    assert_eq!(placed[2], 0.028575, "z is patched to the radius");
    assert_eq!(rig.system_ball_pos("9"), placed);
    assert_eq!(picking(&mut rig), Some(BallInHandPicking::Ball));
    assert_eq!(grabbed(&mut rig), None);
    assert_eq!(rig.mode(), Some(Mode::ball_in_hand));
    let ghost = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| m.trans_ball())
        .unwrap()
    });
    assert!(ghost.is_none(), "the ghost is removed");

    // Releasing g leaves the mode.
    rig.press("g-up");
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::aim));
    let tasks = rig.tasks();
    assert!(
        !tasks
            .iter()
            .any(|t| t == "ball_in_hand_task" || t == "shared_task")
    );
}

#[test]
fn ball_in_hand_refuses_an_overlapping_placement_and_clears_the_message() {
    let mut rig = Rig::new(shot_constraints(false, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::ball_in_hand);
    rig.fixate_at(0.4953, 1.5849);
    rig.app.update();
    rig.press("mouse1-up");
    rig.app.update();
    // On top of ball 1.
    rig.fixate_at(0.49532, 1.48589);
    rig.app.update();
    rig.press("mouse1-up");
    rig.app.update();
    assert_eq!(picking(&mut rig), Some(BallInHandPicking::Placement));
    let message = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| {
            m.instruction_message().current()
        })
        .unwrap()
    });
    assert_eq!(
        message,
        Some(pooltool_gui::modes::ball_in_hand::MSG_INVALID)
    );
    assert!(rig.tasks().contains(&"reset_instruction".to_string()));
    let moved = rig.ball_pos("9");
    assert!((moved[0] - 0.4953).abs() < 1e-3, "nothing was committed");

    // After 1.5 s (0.1 s per frame) the message is hidden and the task is gone.
    for _ in 0..16 {
        rig.app.update();
    }
    assert!(!rig.tasks().contains(&"reset_instruction".to_string()));
    let message = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| {
            m.instruction_message().current()
        })
        .unwrap()
    });
    assert_eq!(message, None);

    // Leaving without a placement puts the ball back where its state is.
    rig.press("g-up");
    rig.app.update();
    let pos = rig.node_pos("9");
    let state = rig.ball_pos("9");
    assert!((f64::from(pos.x) - state[0]).abs() < 1e-5);
    assert!((f64::from(pos.y) - state[1]).abs() < 1e-5);
}

#[test]
fn ball_in_hand_with_one_movable_ball_starts_in_placement_and_leaves_after_it() {
    let mut rig = Rig::new(shot_constraints(false, Some(vec!["cue"])), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::ball_in_hand);
    assert_eq!(picking(&mut rig), Some(BallInHandPicking::Placement));
    assert_eq!(grabbed(&mut rig).as_deref(), Some("cue"));
    rig.fixate_at(0.5, 0.4);
    rig.app.update();
    rig.press("mouse1-up");
    rig.app.update();
    let placed = rig.ball_pos("cue");
    assert_eq!(placed[0] as f32, 0.5_f32);
    assert_eq!(placed[1] as f32, 0.4_f32);
    assert_eq!(rig.system_ball_pos("cue"), placed);
    assert_eq!(rig.mode(), Some(Mode::aim), "one movable ball: done");
}

#[test]
fn ball_in_hand_without_movable_balls_and_with_none_does_nothing() {
    let mut rig = Rig::new(shot_constraints(false, Some(vec![])), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::ball_in_hand);
    assert_eq!(picking(&mut rig), None);
    rig.fixate_at(0.4953, 1.5849);
    rig.press("mouse1-up");
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::ball_in_hand));
    let message = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<
            pooltool_gui::modes::ball_in_hand::BallInHandMode,
            _,
        >(ctx, Mode::ball_in_hand, |m| {
            m.instruction_message().current()
        })
        .unwrap()
    });
    assert_eq!(
        message,
        Some(pooltool_gui::modes::ball_in_hand::MSG_NO_BALLS)
    );
    drop(rig);

    let mut rig = Rig::new(shot_constraints(false, None), &[]);
    rig.game.constraints.lock().unwrap().ball_in_hand = BallInHandOptions::NONE;
    rig.change(Mode::aim);
    rig.change(Mode::ball_in_hand);
    rig.fixate_at(0.4953, 1.5849);
    rig.app.update();
    assert_eq!(grabbed(&mut rig), None, "NONE: the task idles");
    assert!(
        !rig.tasks()
            .contains(&"grab_selection_highlight_animation".to_string())
    );
}

#[test]
fn pick_ball_registers_like_the_trace_prints_and_returns_to_the_previous_mode() {
    let (events, tasks, keymap) = trace_enter("pick_ball_aim", "pick_ball");
    let mut rig = Rig::new(shot_constraints(false, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::pick_ball);
    assert_eq!(sorted(rig.events()), events);
    let ours: Vec<String> = sorted(
        rig.tasks()
            .into_iter()
            .filter(|t| t.ends_with("_task") && t != "shot_playback_tick")
            .collect(),
    );
    assert_eq!(ours, tasks);
    for (action, state) in keymap {
        if action == "pick_ball" || action == "done" {
            assert_eq!(rig.keymap(action_of(&action)), state, "{action}");
        }
    }
    assert_eq!(rig.mode(), Some(Mode::pick_ball));

    // D4: the task prints once to stderr and the mode returns.
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::aim));
    assert_eq!(rig.last_mode(), Some(Mode::pick_ball));
    assert!(
        !rig.tasks()
            .iter()
            .any(|t| t == "pick_ball_task" || t == "shared_task")
    );
    assert!(rig.events().is_empty());

    // It can be entered again.
    rig.change(Mode::pick_ball);
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::aim));
}

#[test]
fn modes_without_a_game_panic_like_python() {
    // `Global.game` is `None` before a game starts: `AttributeError`.
    let mut rig = Rig::new(shot_constraints(true, None), &[]);
    rig.change(Mode::aim);
    rig.ctx(|ctx| {
        ctx.global().take::<call_shot::GameHandle>();
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.change(Mode::call_shot);
    }));
    assert!(result.is_err());
}

#[test]
fn call_shot_leaving_in_the_pocket_phase_cleans_up_and_keeps_the_ball_call() {
    let mut rig = Rig::new(shot_constraints(true, None), &[]);
    rig.change(Mode::aim);
    rig.change(Mode::call_shot);
    rig.fixate_at(0.4953, 1.4859);
    rig.app.update();
    rig.press("mouse1-up");
    rig.app.update();
    rig.fixate_at(0.0, 0.0);
    rig.app.update();
    let trans = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<call_shot::CallShotMode, _>(
            ctx,
            Mode::call_shot,
            |m| (m.trans_ball(), m.closest_pocket()),
        )
        .unwrap()
    });
    let ghost = trans.0.expect("ghost ball");
    assert!(!is_hidden(&mut rig, ghost), "shown once the ball is called");
    assert_eq!(trans.1.as_deref(), Some("lb"));

    // `c` released before the pocket is chosen.
    rig.press("c-up");
    rig.app.update();
    assert_eq!(rig.mode(), Some(Mode::aim));
    let c = rig.game.shot_constraints();
    assert_eq!(c.ball_call.as_deref(), Some("1"));
    assert_eq!(c.pocket_call, None);
    assert!(rig.game.log.lock().unwrap().is_empty());
    assert!((scale_of(&mut rig, "1") - 1.0).abs() < 1e-5);
    assert!(rig.tasks().contains(&"update_shadow_1".to_string()));
}

#[test]
fn call_shot_only_considers_hittable_balls() {
    let mut c = shot_constraints(true, None);
    c.hittable = vec!["9".to_string()];
    let mut rig = Rig::new(c, &[]);
    rig.change(Mode::aim);
    rig.change(Mode::call_shot);
    rig.fixate_at(0.4953, 1.4859);
    rig.app.update();
    let closest = rig.ctx(|ctx| {
        pooltool_gui::modes::datatypes::with_mode::<call_shot::CallShotMode, _>(
            ctx,
            Mode::call_shot,
            |m| m.closest_ball(),
        )
        .unwrap()
    });
    assert_eq!(closest.as_deref(), Some("9"));
}
