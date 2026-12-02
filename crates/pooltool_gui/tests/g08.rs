//! Package G08: the HUD (`ani/hud.py`).
//!
//! Rebuilds the screens of `fixtures/gui/layout/hud_*.json` (package O01, written by
//! `oracle/gen_gui_layout.py` from Panda3D itself) headless, in the order of the
//! generator, and compares the scene graph node by node: names, node types, parents,
//! local transforms, hidden flags, bounds in `aspect2d`, texts with their colors and
//! alignment, transparency and color scale. Then the behavior the dumps cannot show:
//! the task `update_hud`, the fade-in of the log messages and the glow of
//! "BALL IN HAND". No window and no GPU.

#![allow(clippy::field_reassign_with_default)]

use std::cell::RefCell;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::ruleset::datatypes::{BallInHandOptions, Player, Ruleset};
use pooltool::ruleset::get_ruleset;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::globals::Global;
use pooltool_gui::hud::{
    BALL_IN_HAND_TASK, HELP_ROWS, Hud, HudElement, UPDATE_HUD_TASK, has_game, set_game_access,
};
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::directgui::item;
use pooltool_gui::panda::gui2d::{ChildSort, DrawSet};
use pooltool_gui::panda::lerp;
use pooltool_gui::panda::nodepath::{NodeAttribs, Transparency};
use pooltool_gui::panda::text::assembler::Alignment;
use pooltool_gui::panda::text::{FontPool, TextNodeData};
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntime, PandaRuntimePlugin};

// ---------------------------------------------------------------------------
// the game (Global.game)
// ---------------------------------------------------------------------------

thread_local! {
    static GAME: RefCell<Option<Box<dyn Ruleset>>> = const { RefCell::new(None) };
}

fn access(f: &mut dyn FnMut(Option<&mut (dyn Ruleset + 'static)>)) {
    GAME.with(|g| f(g.borrow_mut().as_deref_mut()));
}

fn with_game<R>(f: impl FnOnce(&mut dyn Ruleset) -> R) -> R {
    GAME.with(|g| f(g.borrow_mut().as_deref_mut().expect("a game")))
}

/// `make_ruleset(GameType.NINEBALL)` of the generator: two players, no rules enforced.
fn attach_game() {
    let mut game = get_ruleset(GameType::NINEBALL, false)(None);
    game.base_mut().players = vec![Player::new("Player 1"), Player::new("Player 2")];
    GAME.with(|g| *g.borrow_mut() = Some(game));
    set_game_access(access);
}

fn detach_game() {
    GAME.with(|g| *g.borrow_mut() = None);
}

// ---------------------------------------------------------------------------
// app and helpers
// ---------------------------------------------------------------------------

fn gui_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        PandaRuntimePlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    app.init_resource::<FontPool>();
    app
}

/// A frame takes 0.1 s of Panda time.
fn timed_app() -> App {
    let mut app = gui_app();
    {
        let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
        let clock = rt.task_mgr.clock_mut();
        clock.set_mode(ClockMode::NonRealTime);
        clock.set_dt(0.1);
    }
    app
}

fn hud_do<R>(world: &mut World, f: impl FnOnce(&mut Ctx, &mut Hud) -> R) -> R {
    let mut ctx = Ctx::new(world);
    ctx.slot_scope::<Hud, _>(f).expect("the hud slot")
}

fn hud_init(world: &mut World, hide: Option<&[HudElement]>) {
    let mut ctx = Ctx::new(world);
    Hud::install(&mut ctx);
    ctx.slot_scope::<Hud, _>(|ctx, hud| hud.init(ctx, hide).unwrap());
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn vec3_of(v: &Value) -> [f32; 3] {
    let a = v.as_array().unwrap();
    [f(&a[0]) as f32, f(&a[1]) as f32, f(&a[2]) as f32]
}

fn ok(got: f32, want: f64) -> bool {
    Tol::GuiF32.accepts(f64::from(got), want)
}

// ---------------------------------------------------------------------------
// the dump of the graph, as oracle/gen_gui_layout.py lists it
// ---------------------------------------------------------------------------

struct Dumped {
    np: NodePath,
    parent: i64,
}

fn sorted_children(world: &World, np: NodePath) -> Vec<NodePath> {
    let mut keyed: Vec<(i32, usize, NodePath)> = np
        .get_children(world)
        .into_iter()
        .filter(|c| {
            c.entity()
                .is_some_and(|e| world.get::<pooltool_gui::panda::gui2d::Draw2d>(e).is_none())
        })
        .enumerate()
        .map(|(i, c)| {
            (
                c.entity()
                    .and_then(|e| world.get::<ChildSort>(e).map(|s| s.0))
                    .unwrap_or(0),
                i,
                c,
            )
        })
        .collect();
    keyed.sort_by_key(|&(s, i, _)| (s, i));
    keyed.into_iter().map(|(_, _, c)| c).collect()
}

fn walk(world: &World, np: NodePath, parent: i64, out: &mut Vec<Dumped>) {
    let idx = out.len() as i64;
    out.push(Dumped { np, parent });
    for c in sorted_children(world, np) {
        walk(world, c, idx, out);
    }
}

/// Everything below `aspect2d`, then everything below `render2d` that is not `aspect2d`:
/// the HUD is the only thing in the 2D graph, and the generator dumps `render2d`.
fn dump(world: &World) -> Vec<Dumped> {
    let (aspect2d, render2d) = {
        let g = world.resource::<Global>();
        (g.aspect2d, g.render2d)
    };
    let mut out = Vec::new();
    for c in sorted_children(world, aspect2d) {
        walk(world, c, -1, &mut out);
    }
    for c in sorted_children(world, render2d) {
        if c != aspect2d {
            walk(world, c, -1, &mut out);
        }
    }
    out
}

fn type_name(world: &World, np: NodePath) -> &'static str {
    let e = np.entity().unwrap();
    if world.get::<TextNodeData>(e).is_some() {
        return "TextNode";
    }
    if world
        .get::<DrawSet>(e)
        .is_some_and(|d| !d.entities.is_empty())
    {
        return "GeomNode";
    }
    "PandaNode"
}

/// Compares the live graph with the nodes of a fixture; returns the mismatches.
fn compare(world: &World, fx: &Value, label: &str) -> Vec<String> {
    let a2d = world.resource::<Global>().aspect2d;
    let dumped = dump(world);
    let nodes = fx["nodes"].as_array().unwrap();
    let mut bad = Vec::new();
    if dumped.len() != nodes.len() {
        bad.push(format!(
            "{label}: {} nodes, fixture has {}",
            dumped.len(),
            nodes.len()
        ));
    }
    for i in 0..dumped.len().min(nodes.len()) {
        let d = &dumped[i];
        let want = &nodes[i];
        let name = d.np.get_name(world);
        let ty = type_name(world, d.np);
        let at = format!("{label}: node {i} ({:?} {ty})", want["name"]);
        let want_name = want["name"].as_str().unwrap();
        if !(name == want_name || (want_name.is_empty() && ty == "TextNode")) {
            bad.push(format!("{at}: name {name:?}"));
        }
        if want["type"].as_str().unwrap() != ty {
            bad.push(format!("{at}: type {ty} != {}", want["type"]));
            continue;
        }
        if want["parent"].as_i64().unwrap() != d.parent {
            bad.push(format!("{at}: parent {} != {}", d.parent, want["parent"]));
        }
        // local transform
        let pos = d.np.get_pos(world).to_array();
        let sc = d.np.get_scale(world).to_array();
        let wp = want.get("pos").map(vec3_of).unwrap_or([0.0; 3]);
        let ws = want.get("scale").map(vec3_of).unwrap_or([1.0; 3]);
        if !(0..3).all(|k| ok(pos[k], f64::from(wp[k]))) {
            bad.push(format!("{at}: pos {pos:?} != {wp:?}"));
        }
        if !(0..3).all(|k| ok(sc[k], f64::from(ws[k]))) {
            bad.push(format!("{at}: scale {sc:?} != {ws:?}"));
        }
        // hidden flags
        let own = matches!(
            world.get::<Visibility>(d.np.entity().unwrap()),
            Some(Visibility::Hidden)
        );
        let want_hidden = want.get("hidden").and_then(|v| v.as_bool()) == Some(true);
        if own != want_hidden {
            bad.push(format!("{at}: hidden {own} != {want_hidden}"));
        }
        let invisible = d.np.is_hidden(world);
        let want_invisible = want.get("visible").and_then(|v| v.as_bool()) == Some(false);
        if invisible != want_invisible {
            bad.push(format!("{at}: is_hidden {invisible} != {want_invisible}"));
        }
        // bounds in aspect2d
        let bounds = item::tight_bounds_rel(world, d.np, a2d);
        // a node with a zero scale has no bounds in Panda (`degenerate`)
        let degenerate = want.get("degenerate").and_then(|v| v.as_bool()) == Some(true);
        match (&want["bounds"], bounds) {
            _ if degenerate => {}
            (Value::Null, None) => {}
            (Value::Array(w), Some((lo, hi))) => {
                let wl = vec3_of(&w[0]);
                let wh = vec3_of(&w[1]);
                let fits =
                    (0..3).all(|k| ok(lo[k], f64::from(wl[k])) && ok(hi[k], f64::from(wh[k])));
                if !fits {
                    bad.push(format!("{at}: bounds {lo:?} {hi:?} != {w:?}"));
                }
            }
            (w, g) => bad.push(format!("{at}: bounds {g:?} != {w}")),
        }
        // text
        if let Some(t) = want.get("text") {
            let e = d.np.entity().unwrap();
            let data = world.get::<TextNodeData>(e).unwrap();
            if data.get_text() != t["text"].as_str().unwrap() {
                bad.push(format!("{at}: text {:?} != {}", data.get_text(), t["text"]));
            }
            let wa = t["align"].as_i64().unwrap();
            let mine = match data.props.align {
                Alignment::Left => 0,
                Alignment::Right => 1,
                _ => 2,
            };
            if mine != wa {
                bad.push(format!("{at}: align {mine} != {wa}"));
            }
            let color = data.get_text_color();
            let wc = t["text_color"].as_array().unwrap();
            if !(0..4).all(|k| ok(color[k], f(&wc[k]))) {
                bad.push(format!("{at}: text color {color:?} != {}", t["text_color"]));
            }
            // the transform of the text: scale, roll and position of OnscreenText
            let tr = data.get_transform().to_cols_array_2d();
            let wt = t["transform"].as_array().unwrap();
            for r in 0..4 {
                for c in 0..4 {
                    if !ok(tr[r][c], f(&wt[r][c])) {
                        bad.push(format!(
                            "{at}: transform [{r}][{c}] {} != {}",
                            tr[r][c], wt[r][c]
                        ));
                    }
                }
            }
            if let Some(wl) = t.get("left").filter(|v| !v.is_null()) {
                for (nm, g, w) in [
                    ("left", data.get_left(), wl),
                    ("right", data.get_right(), &t["right"]),
                    ("bottom", data.get_bottom(), &t["bottom"]),
                    ("top", data.get_top(), &t["top"]),
                ] {
                    if !ok(g, f(w)) {
                        bad.push(format!("{at}: text {nm} {g} != {w}"));
                    }
                }
            }
        }
        // transparency and color scale
        let attribs = world
            .get::<NodeAttribs>(d.np.entity().unwrap())
            .cloned()
            .unwrap_or_default();
        let sa = want.get("state_attribs");
        let want_alpha = sa
            .and_then(|s| s.get("transparency"))
            .and_then(|v| v.as_i64())
            == Some(1);
        if (attribs.transparency == Transparency::Alpha) != want_alpha {
            bad.push(format!("{at}: transparency {:?}", attribs.transparency));
        }
        let want_scale = match sa.and_then(|s| s.get("color_scale")) {
            Some(v) => {
                let a = v.as_array().unwrap();
                [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
            }
            None => [1.0; 4],
        };
        let got = attribs.color_scale.to_array();
        if !(0..4).all(|k| ok(got[k], want_scale[k])) {
            bad.push(format!("{at}: color_scale {got:?} != {want_scale:?}"));
        }
        match (sa.and_then(|s| s.get("color")), attribs.color) {
            (None, None) => {}
            (Some(w), Some(g)) => {
                let a = w.as_array().unwrap();
                if !(0..4).all(|k| ok(g[k], f(&a[k]))) {
                    bad.push(format!("{at}: color {g:?} != {w}"));
                }
            }
            (w, g) => bad.push(format!("{at}: color {g:?} != {w:?}")),
        }
    }
    bad
}

fn report(bad: Vec<String>) {
    assert!(
        bad.is_empty(),
        "{} mismatches, first: {:#?}",
        bad.len(),
        &bad[..bad.len().min(25)]
    );
}

fn fixture(name: &str) -> Value {
    load_json(&format!("gui/layout/{name}.json"))
}

fn snap(world: &World, name: &str) -> Vec<String> {
    compare(world, &fixture(name), name)
}

// ---------------------------------------------------------------------------
// the screens, in the order of the generator (the state carries over)
// ---------------------------------------------------------------------------

fn update_cue(world: &mut World, a: f64, b: f64, theta: f64, v0: f64) {
    let mut cue = Cue::default();
    cue.a = a;
    cue.b = b;
    cue.theta = theta;
    cue.V0 = v0;
    let ball = Ball::dummy("cue");
    hud_do(world, |ctx, hud| {
        hud.update_cue(ctx, &cue, Some(&ball)).unwrap()
    });
}

fn broadcast(world: &mut World, msg: &str, sentiment: &str) {
    hud_do(world, |ctx, hud| {
        let log = &mut hud.elements.as_mut().unwrap().log_win;
        let color = log.color(sentiment).unwrap();
        log.broadcast_msg(ctx, msg, Some(color));
    });
}

fn finish_fades(world: &mut World) {
    let ids: Vec<_> = hud_do(world, |_, hud| {
        hud.elements
            .as_ref()
            .unwrap()
            .log_win
            .fades
            .iter()
            .map(|(_, id)| *id)
            .collect()
    });
    let mut ctx = Ctx::new(world);
    for id in ids {
        lerp::finish(&mut ctx, id);
    }
}

fn update_player_stats(world: &mut World) {
    hud_do(world, |ctx, hud| {
        let elements = hud.elements.as_mut().unwrap();
        with_game(|game| elements.player_stats.update(ctx, game.base()));
    });
}

#[test]
fn hud_screens_against_the_oracle() {
    let mut app = gui_app();
    let world = app.world_mut();
    attach_game();

    hud_init(world, None);
    update_player_stats(world);

    let mut bad = Vec::new();
    bad.extend(snap(world, "hud_initial"));

    // the hint is shown by update_hud every frame; the generator shows it by hand
    hud_do(world, |ctx, hud| {
        let hint = hud.elements.as_ref().unwrap().help_text.help_hint.unwrap();
        hint.show(ctx.world());
    });
    bad.extend(snap(world, "hud_hint_shown"));

    hud_do(world, |ctx, hud| hud.toggle_help(ctx));
    bad.extend(snap(world, "hud_help_open"));
    hud_do(world, |ctx, hud| hud.toggle_help(ctx));

    for (slug, a, b, theta, v0) in [
        ("a0_b0_theta0_v2", 0.0, 0.0, 0.0, 2.0),
        ("a0.3_b-0.2_theta12.5_v3.456", 0.3, -0.2, 12.5, 3.456),
        ("a-0.45_b0.35_theta60_v7", -0.45, 0.35, 60.0, 7.0),
        ("a0.1_b0.1_theta89.9_v0.05", 0.1, 0.1, 89.9, 0.05),
    ] {
        update_cue(world, a, b, theta, v0);
        bad.extend(snap(world, &format!("hud_cue_{slug}")));
    }

    for (msg, sentiment) in [
        ("(0.0) Player 1 breaks", "neutral"),
        ("(1.5) Foul: cue ball scratched", "bad"),
        ("(2.0) Ball 1 pocketed", "good"),
    ] {
        broadcast(world, msg, sentiment);
    }
    finish_fades(world);
    bad.extend(snap(world, "hud_log_3_messages"));

    for i in 0..9 {
        broadcast(
            world,
            &format!("(3.{i}) message number {}", i + 4),
            "neutral",
        );
    }
    finish_fades(world);
    bad.extend(snap(world, "hud_log_full"));

    hud_do(world, |ctx, hud| {
        let b = &mut hud.elements.as_mut().unwrap().ball_in_hand;
        b.update(ctx, BallInHandOptions::ANYWHERE);
    });
    bad.extend(snap(world, "hud_ball_in_hand"));
    hud_do(world, |ctx, hud| {
        let b = &mut hud.elements.as_mut().unwrap().ball_in_hand;
        b.update(ctx, BallInHandOptions::NONE);
    });

    with_game(|game| {
        game.base_mut().score.set("Player 1", 3);
        game.base_mut().score.set("Player 2", 12);
        game.base_mut().active_idx = 1;
    });
    update_player_stats(world);
    bad.extend(snap(world, "hud_player_stats_active_2"));

    hud_do(world, |ctx, hud| hud.destroy(ctx));
    detach_game();
    report(bad);
}

// ---------------------------------------------------------------------------
// behavior
// ---------------------------------------------------------------------------

#[test]
fn help_rows_in_the_scene_follow_the_table() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    let (help_node, hint) = hud_do(world, |_, hud| {
        let h = &hud.elements.as_ref().unwrap().help_text;
        (h.help_node.unwrap(), h.help_hint.unwrap())
    });
    let rows: Vec<String> = help_node
        .get_children(world)
        .iter()
        .map(|c| {
            world
                .get::<TextNodeData>(c.entity().unwrap())
                .unwrap()
                .get_text()
                .to_string()
        })
        .collect();
    let want: Vec<String> = HELP_ROWS.iter().map(|(t, _)| t.to_string()).collect();
    assert_eq!(rows, want);
    // initially hidden, hint too
    assert!(help_node.is_hidden(world));
    assert!(hint.is_hidden(world));
}

#[test]
fn toggle_flips_the_body_and_show_never_shows_it() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    let node = hud_do(world, |_, hud| {
        hud.elements.as_ref().unwrap().help_text.help_node.unwrap()
    });
    assert!(node.is_hidden(world));
    hud_do(world, |ctx, hud| hud.toggle_help(ctx));
    assert!(!node.is_hidden(world));
    // `show` shows the hint and the body only if `display` (never true)
    hud_do(world, |ctx, hud| {
        use pooltool_gui::hud::BaseHudElement;
        let help = &mut hud.elements.as_mut().unwrap().help_text;
        help.hide(ctx);
        assert!(node.is_hidden(ctx.world()));
        help.show(ctx);
        assert!(
            node.is_hidden(ctx.world()),
            "display is false: the body stays hidden"
        );
        assert!(!help.help_hint.unwrap().is_hidden(ctx.world()));
    });
}

#[test]
fn toggle_help_before_init_does_nothing() {
    let mut app = gui_app();
    let world = app.world_mut();
    let mut ctx = Ctx::new(world);
    Hud::install(&mut ctx);
    ctx.slot_scope::<Hud, _>(|ctx, hud| {
        hud.toggle_help(ctx);
        let cue = Cue::default();
        hud.update_cue(ctx, &cue, None).unwrap();
        hud.destroy(ctx);
        assert!(!hud.initialized);
    });
}

#[test]
fn hide_list_hides_the_elements() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(
        world,
        Some(&[HudElement::help_text, HudElement::logo, HudElement::power]),
    );
    hud_do(world, |ctx, hud| {
        let e = hud.elements.as_ref().unwrap();
        let w = ctx.world();
        assert!(e.help_text.help_hint.unwrap().is_hidden(w));
        assert!(e.logo.img.is_hidden(w));
        assert!(e.power.np.is_hidden(w));
        assert!(!e.english.circle.is_hidden(w));
        assert!(!e.jack.arc.is_hidden(w));
    });
}

#[test]
fn update_hud_task_is_added_once_and_removed_by_destroy() {
    let mut app = timed_app();
    let world = app.world_mut();
    hud_init(world, None);
    assert!(
        world
            .resource::<PandaRuntime>()
            .task_mgr
            .has_task_named(UPDATE_HUD_TASK)
    );
    hud_init(world, None);
    assert_eq!(
        world
            .resource::<PandaRuntime>()
            .task_mgr
            .get_tasks_named(UPDATE_HUD_TASK)
            .len(),
        1
    );
    hud_do(world, |ctx, hud| hud.destroy(ctx));
    assert!(
        !world
            .resource::<PandaRuntime>()
            .task_mgr
            .has_task_named(UPDATE_HUD_TASK)
    );
}

#[test]
fn hint_is_shown_again_in_every_frame_even_without_a_game() {
    let mut app = timed_app();
    detach_game();
    let world = app.world_mut();
    set_game_access(access);
    assert!(!has_game());
    hud_init(world, Some(&[HudElement::help_text]));
    let hint = hud_do(world, |_, hud| {
        hud.elements.as_ref().unwrap().help_text.help_hint.unwrap()
    });
    assert!(hint.is_hidden(world));
    app.update();
    assert!(
        !hint.is_hidden(app.world()),
        "update_hud undoes the hide request"
    );
}

#[test]
fn log_messages_are_broadcast_once_with_a_fade_and_the_order_of_the_dump() {
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    with_game(|game| {
        let log = &mut game.base_mut().log;
        log.add_msg("Player 1 breaks", "neutral", false);
        log.add_msg("quiet note", "neutral", true);
        log.add_msg("Foul", "bad", false);
    });
    app.update();
    let world = app.world_mut();
    // two messages shown, the quiet one is never broadcast; update flag cleared
    let (texts, fades) = hud_do(world, |ctx, hud| {
        let log = &hud.elements.as_ref().unwrap().log_win;
        let texts: Vec<String> = log
            .on_screen
            .iter()
            .map(|t| t.get_text(ctx.world()))
            .collect();
        (texts, log.fades.len())
    });
    assert_eq!(fades, 2);
    // newest first: slot 0 is the lowest line
    assert!(texts[0].ends_with("Foul"), "{texts:?}");
    assert!(texts[1].ends_with("Player 1 breaks"), "{texts:?}");
    assert!(texts[0].starts_with("(00:00:0"), "{texts:?}");
    with_game(|game| {
        let log = &game.base().log;
        assert!(!log.update);
        assert!(log.msgs[0].broadcast && !log.msgs[1].broadcast && log.msgs[2].broadcast);
    });
    // a second frame broadcasts nothing new
    app.update();
    let world = app.world_mut();
    assert_eq!(
        hud_do(world, |_, hud| hud
            .elements
            .as_ref()
            .unwrap()
            .log_win
            .on_screen
            .len()),
        10
    );
    detach_game();
}

#[test]
fn fade_in_runs_over_0_6_seconds() {
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    // frame 1 starts the fade (its first step is at local time 0)
    with_game(|game| game.base_mut().log.add_msg("hello", "good", false));
    app.update();
    let newest = |app: &App| -> f32 {
        let world = app.world();
        let np = {
            let hud = world.resource::<Global>().get::<Hud>().unwrap();
            hud.elements.as_ref().unwrap().log_win.on_screen[0].np
        };
        np.get_color_scale(world).w
    };
    let mut alphas = vec![newest(&app)];
    for _ in 0..8 {
        app.update();
        alphas.push(newest(&app));
    }
    assert_eq!(alphas[0], 0.0);
    // rises by 0.1/0.6 per frame, monotonic, ends at exactly 1
    for w in alphas.windows(2) {
        assert!(w[1] >= w[0], "{alphas:?}");
    }
    assert!((alphas[3] - 0.5).abs() < 1e-3, "{alphas:?}");
    assert_eq!(*alphas.last().unwrap(), 1.0, "{alphas:?}");
    detach_game();
}

#[test]
fn eleventh_message_drops_the_oldest_and_stops_its_fade() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    for i in 0..11 {
        broadcast(world, &format!("m{i}"), "neutral");
    }
    hud_do(world, |ctx, hud| {
        let log = &hud.elements.as_ref().unwrap().log_win;
        assert_eq!(log.on_screen.len(), 10);
        assert_eq!(
            log.fades.len(),
            10,
            "the fade of every removed text is gone"
        );
        // the ten empty slots were popped from the end by the first ten messages;
        // the 11th pops the oldest message `m0`
        let texts: Vec<String> = log
            .on_screen
            .iter()
            .map(|t| t.get_text(ctx.world()))
            .collect();
        assert_eq!(texts[0], "m10");
        assert_eq!(texts[9], "m1");
        for (i, t) in log.on_screen.iter().enumerate() {
            let (x, y) = t.get_text_pos(ctx.world());
            assert!((x + 1.55).abs() < 1e-6);
            assert!((f64::from(y) - (-0.95 + 0.05 * i as f64)).abs() < 1e-6);
        }
    });
}

#[test]
fn unknown_sentiment_is_a_key_error() {
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    with_game(|game| game.base_mut().log.add_msg("odd", "weird", false));
    let err = hud_do(world, |ctx, hud| hud.update_log_window(ctx).unwrap_err());
    assert_eq!(err.python_name(), "KeyError");
    detach_game();
}

#[test]
fn player_stats_are_rebuilt_every_frame() {
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    app.update();
    let first: Vec<NodePath> = {
        let hud = app.world().resource::<Global>().get::<Hud>().unwrap();
        hud.elements
            .as_ref()
            .unwrap()
            .player_stats
            .on_screen
            .iter()
            .map(|t| t.np)
            .collect()
    };
    assert_eq!(first.len(), 2);
    app.update();
    let world = app.world();
    let hud = world.resource::<Global>().get::<Hud>().unwrap();
    let second: Vec<NodePath> = hud
        .elements
        .as_ref()
        .unwrap()
        .player_stats
        .on_screen
        .iter()
        .map(|t| t.np)
        .collect();
    assert_eq!(second.len(), 2);
    for (a, b) in first.iter().zip(&second) {
        assert!(
            world.get_entity(a.entity().unwrap()).is_err(),
            "the old text is gone"
        );
        assert!(world.get_entity(b.entity().unwrap()).is_ok());
    }
    detach_game();
}

#[test]
fn ball_in_hand_glows_and_resets_to_the_active_color() {
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    let text = hud_do(world, |_, hud| {
        hud.elements.as_ref().unwrap().ball_in_hand.text.unwrap()
    });
    assert!(text.is_hidden(world));
    with_game(|game| game.base_mut().shot_constraints.ball_in_hand = BallInHandOptions::ANYWHERE);
    // frame 1: update_hud shows the text and adds the task, which runs in the same frame
    app.update();
    let world = app.world_mut();
    assert!(!text.is_hidden(world));
    assert!(
        world
            .resource::<PandaRuntime>()
            .task_mgr
            .has_task_named(BALL_IN_HAND_TASK)
    );
    let mut seen = Vec::new();
    for _ in 0..12 {
        app.update();
        let world = app.world();
        let fg = text.get_fg(world);
        let (sx, _) = text.get_text_scale(world);
        seen.push((fg, sx));
    }
    for (fg, sx) in &seen {
        assert_eq!(&fg[..3], &[0.5, 1.0, 0.5]);
        assert!(fg[3] >= 0.7 - 1e-6 && fg[3] <= 1.0 + 1e-6, "{fg:?}");
        assert!(*sx >= 0.05 - 1e-7 && *sx <= 0.05 * 1.02 + 1e-7, "{sx}");
    }
    // the glow moves: alpha is not constant over a period of 1 s
    let min = seen.iter().map(|s| s.0[3]).fold(f32::MAX, f32::min);
    let max = seen.iter().map(|s| s.0[3]).fold(f32::MIN, f32::max);
    assert!(max - min > 0.2, "{min} {max}");
    // off: hidden, task removed, color reset to active and scale to 0.05
    with_game(|game| game.base_mut().shot_constraints.ball_in_hand = BallInHandOptions::NONE);
    app.update();
    let world = app.world();
    assert!(text.is_hidden(world));
    assert!(
        !world
            .resource::<PandaRuntime>()
            .task_mgr
            .has_task_named(BALL_IN_HAND_TASK)
    );
    assert_eq!(text.get_fg(world), [0.5, 1.0, 0.5, 1.0]);
    assert_eq!(text.get_text_scale(world), (0.05, 0.05));
    detach_game();
}

#[test]
fn glow_formula_at_a_quarter_period() {
    // task.time = 0.25 s: phase = pi/2, sin = 1: alpha 1.0, scale 1.02
    let mut app = timed_app();
    attach_game();
    let world = app.world_mut();
    hud_init(world, None);
    let text = hud_do(world, |_, hud| {
        hud.elements.as_ref().unwrap().ball_in_hand.text.unwrap()
    });
    let mut ctx = Ctx::new(world);
    ctx.slot_scope::<Hud, _>(|ctx, hud| {
        let b = &mut hud.elements.as_mut().unwrap().ball_in_hand;
        b.visible = true;
        let mut task = pooltool_gui::panda::task::Task {
            id: pooltool_gui::panda::task::TaskId(1),
            name: "x".into(),
            time: 0.25,
            frame: 0,
            dt: 0.1,
            delay_time: None,
        };
        let status = b.animate_glow(ctx, &task);
        assert_eq!(status, pooltool_gui::panda::task::TaskStatus::Cont);
        let fg = text.get_fg(ctx.world());
        assert!((fg[3] - 1.0).abs() < 1e-6);
        assert!((text.get_text_scale(ctx.world()).0 - 0.051).abs() < 1e-6);
        // task.time = 0.75: sin = -1: alpha 0.7, scale 1.0
        task.time = 0.75;
        b.animate_glow(ctx, &task);
        let fg = text.get_fg(ctx.world());
        assert!((fg[3] - 0.7).abs() < 1e-6);
        assert!((text.get_text_scale(ctx.world()).0 - 0.05).abs() < 1e-6);
        // invisible: the task ends
        b.visible = false;
        assert_eq!(
            b.animate_glow(ctx, &task),
            pooltool_gui::panda::task::TaskStatus::Done
        );
    });
    detach_game();
}

#[test]
fn power_bar_clamps_and_formats() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    for (v0, fg, bg, text) in [
        (0.0, 0.0, 1.0, "0.00 m/s"),
        (0.05, 0.0, 1.0, "0.05 m/s"),
        (3.525, 0.5, 0.5, "3.52 m/s"), // 3.525 is just below the tie in binary: Python gives 3.52 too
        (7.0, 1.0, 0.0, "7.00 m/s"),
        (9.5, 1.0, 0.0, "9.50 m/s"),
    ] {
        hud_do(world, |ctx, hud| {
            let p = &mut hud.elements.as_mut().unwrap().power;
            p.set(ctx, v0);
            let w = ctx.world();
            assert_eq!(p.text.get_text(w), text);
            assert!((p.fg.get_scale(w).x - fg).abs() < 1e-6, "{v0}");
            assert!((p.bg.get_scale(w).x - bg).abs() < 1e-6, "{v0}");
        });
    }
}

#[test]
fn english_text_has_no_space_after_the_comma_and_keeps_the_sign_of_zero() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    hud_do(world, |ctx, hud| {
        let e = &mut hud.elements.as_mut().unwrap().english;
        assert_eq!(e.text.get_text(ctx.world()), "(0.000, 0.000)");
        e.set(ctx, 0.0, -0.0);
        assert_eq!(e.text.get_text(ctx.world()), "(0.000,-0.000)");
        e.set(ctx, 0.12349, -0.45051);
        assert_eq!(e.text.get_text(ctx.world()), "(0.123,-0.451)");
        // crosshairs are mirrored in x
        assert_eq!(
            e.crosshairs.get_pos(ctx.world()),
            Vec3::new(-0.12349, 0.0, -0.45051)
        );
    });
}

#[test]
fn destroy_twice_and_reinit_start_from_scratch() {
    let mut app = gui_app();
    let world = app.world_mut();
    hud_init(world, None);
    hud_do(world, |ctx, hud| {
        hud.destroy(ctx);
        hud.destroy(ctx);
    });
    let after = dump(world).len();
    assert_eq!(after, 0, "no node of the HUD is left");
    hud_init(world, None);
    // help rows start at row 0 again (a new `Help()`), the dump is the same size as at the start
    assert_eq!(
        dump(world).len(),
        57,
        "the 59 nodes of hud_initial without the two player texts"
    );
}
