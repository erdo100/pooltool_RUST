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
    use pooltool_gui::modes::ball_in_hand::{self, BallInHandMode, BallInHandPicking};
    use pooltool_gui::modes::call_shot::{self, CallShotMode, GameAccess, GameHandle, Picking};
    use pooltool_gui::modes::datatypes::{
        BaseMode, Mode, ModeArgs, ModeBase, ModeFactory, ModeManager, change_mode, current_mode,
        get_keymap, init_modes, last_mode, update_event_baseline,
    };
    use pooltool_gui::modes::pick_ball::PickBallMode;
    use pooltool_gui::panda::loader::LoaderPlugin;
    use pooltool_gui::panda::text::FontPool;
    use pooltool_gui::panda::{Ctx, PandaRuntime, PandaRuntimePlugin};
    use pooltool_gui::scene::{SceneComponents, SceneController};
    use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
    use pooltool_gui::tasks;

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
                g.get::<SceneController>().unwrap().balls()[id].ball().state.rvw[0]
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

        pub fn ball_ids(&mut self) -> Vec<String> {
            self.ctx(|ctx| {
                call_shot::snapshot_balls(ctx)
                    .into_iter()
                    .map(|b| b.id)
                    .collect()
            })
        }

        pub fn pockets(&mut self) -> Vec<pooltool::objects::table::components::Pocket> {
            self.ctx(call_shot::snapshot_pockets)
        }

        pub fn quiet(&mut self) {
            self.ctx(|ctx| {
                tasks::has(ctx, "shared_task");
            });
        }
    }

    pub fn constraints(call_shot: bool, movable: Option<Vec<&str>>) -> ShotConstraints {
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

    #[allow(dead_code)]
    pub fn unused() -> (Picking, BallInHandPicking, &'static str) {
        (
            Picking::Ball,
            BallInHandPicking::Ball,
            ball_in_hand::HIGHLIGHT_TASK,
        )
    }
}

#[test]
fn rig_explores_the_scene() {
    let mut rig = rig::Rig::new(rig::constraints(true, None), &["1"]);
    let ids = rig.ball_ids();
    println!("balls {ids:?}");
    for id in &ids {
        println!("{id} {:?}", rig.ball_pos(id));
    }
    let pockets = rig.pockets();
    println!("pockets {:?}", pockets.iter().map(|p| (&p.id, p.center)).collect::<Vec<_>>());
    println!("tasks {:?}", rig.tasks());
    rig.change(pooltool_gui::modes::datatypes::Mode::aim);
    rig.change(pooltool_gui::modes::datatypes::Mode::call_shot);
    println!("tasks {:?}", rig.tasks());
    println!("events {:?}", rig.events());
}
