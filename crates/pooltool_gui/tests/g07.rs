//! Package G07: the menus (`ani/menu`).
//!
//! Builds the three menus headless and compares their scene graphs node by node with
//! `fixtures/gui/layout/menu_*.json` (package O01: the real pooltool, offscreen).
//! The comparison walker is the one of `g05.rs`, extended with the roots of a menu
//! (the scrolled area under `aspect2d` and the backdrop under `render2d`).

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::directgui::item::{self, PgKind, PgStateRoot};
use pooltool_gui::panda::gui2d::{ChildSort, OnscreenTextState};
use pooltool_gui::panda::text::assembler::Alignment;
use pooltool_gui::panda::text::{FontId, FontPool, TextNodeData};
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};

/// The app of the tests that compare the menus with the real pooltool: its menus are built
/// with the look of Python's widgets (`PythonMenuLook`, deviation D16 of CONTRACT.md).
pub fn gui_app() -> App {
    let mut app = readable_gui_app();
    app.insert_resource(pooltool_gui::menu::_datatypes::PythonMenuLook);
    app
}

/// The app with the readable menus of D16 (what the program builds).
pub fn readable_gui_app() -> App {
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

/// `ani.fonts.load_font(name)` with the menu's 90 pixels per unit for LABTSECW.
pub fn font(world: &mut World, name: &str) -> FontId {
    let font = pooltool_gui::fonts::load_font(world, Some(name)).expect("a known font");
    if name == "LABTSECW" {
        let mut pool = world.resource_mut::<FontPool>();
        if pool.get(font).get_num_pages() == 0 {
            assert!(pool.get_mut(font).set_pixels_per_unit(90.0));
        }
    }
    font
}

/// `clean_str` of the generator: the installation path becomes `<pooltool>/models`.
fn clean(s: &str) -> String {
    let dir = pooltool::assets::model_dir();
    let dir = dir.to_string_lossy().replace('\\', "/");
    s.replace('\\', "/").replace(&dir, "<pooltool>/models")
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn close(got: f32, want: &Value) -> bool {
    Tol::GuiF32.accepts(f64::from(got), f(want))
}

// ---------------------------------------------------------------------------
// the dump of a scene graph, in the order of oracle/gen_gui_layout.py
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Node,
    State,
    InState,
}

struct Dumped {
    np: NodePath,
    parent: i64,
    kind: Kind,
    state: usize,
    /// The item a state definition belongs to.
    item: Option<NodePath>,
}

fn sorted_children(world: &World, np: NodePath) -> Vec<NodePath> {
    let mut keyed: Vec<(i32, usize, NodePath)> = np
        .get_children(world)
        .into_iter()
        .filter(|c| {
            c.entity().is_some_and(|e| {
                world.get::<pooltool_gui::panda::gui2d::Draw2d>(e).is_none()
                    && world.get::<item::PgInternal>(e).is_none()
            })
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

#[derive(Clone, Copy)]
struct Opts {
    max_depth: Option<usize>,
    states: bool,
}

const FULL: Opts = Opts {
    max_depth: None,
    states: true,
};

#[allow(clippy::too_many_arguments)]
fn walk(
    world: &World,
    np: NodePath,
    parent: i64,
    kind: Kind,
    state: usize,
    item_np: Option<NodePath>,
    out: &mut Vec<Dumped>,
    opts: Opts,
    depth: usize,
) {
    let idx = out.len() as i64;
    out.push(Dumped {
        np,
        parent,
        kind,
        state,
        item: item_np,
    });
    if opts.max_depth.is_some_and(|m| depth >= m) {
        return;
    }
    let is_item = kind == Kind::Node && item::try_item(world, np).is_some();
    let me_item = if is_item { Some(np) } else { item_np };
    let mut states: Vec<(usize, NodePath)> = Vec::new();
    for c in sorted_children(world, np) {
        let e = c.entity().unwrap();
        if let Some(sr) = world.get::<PgStateRoot>(e) {
            states.push((sr.state, c));
            continue;
        }
        let k = if kind == Kind::Node {
            Kind::Node
        } else {
            Kind::InState
        };
        walk(world, c, idx, k, 0, me_item, out, opts, depth + 1);
    }
    states.sort_by_key(|s| s.0);
    if !opts.states {
        states.clear();
    }
    for (s, root) in states {
        let sidx = out.len() as i64;
        out.push(Dumped {
            np: root,
            parent: idx,
            kind: Kind::State,
            state: s,
            item: Some(np),
        });
        for c in sorted_children(world, root) {
            walk_in_state(world, c, sidx, np, out);
        }
    }
}

fn walk_in_state(
    world: &World,
    np: NodePath,
    parent: i64,
    item_np: NodePath,
    out: &mut Vec<Dumped>,
) {
    let idx = out.len() as i64;
    out.push(Dumped {
        np,
        parent,
        kind: Kind::InState,
        state: 0,
        item: Some(item_np),
    });
    for c in sorted_children(world, np) {
        walk_in_state(world, c, idx, item_np, out);
    }
}

fn type_name(world: &World, np: NodePath) -> &'static str {
    let e = np.entity().unwrap();
    if let Some(it) = world.get::<item::PgItem>(e) {
        return match it.kind {
            PgKind::Item => "PGItem",
            PgKind::Button(_) => "PGButton",
            PgKind::Entry(_) => "PGEntry",
            PgKind::SliderBar(_) => "PGSliderBar",
            PgKind::ScrollFrame(_) => "PGScrollFrame",
        };
    }
    if world.get::<TextNodeData>(e).is_some() {
        return "TextNode";
    }
    if world.get::<item::PgFrameGeom>(e).is_some() {
        return "GeomNode";
    }
    if world.get::<item::ModelNode>(e).is_some() {
        return "ModelNode";
    }
    if world
        .get::<pooltool_gui::panda::gui2d::DrawSet>(e)
        .is_some_and(|d| !d.entities.is_empty())
    {
        return "GeomNode";
    }
    "PandaNode"
}

fn mat_rows(m: Mat4) -> [[f32; 4]; 4] {
    // Panda's matrices are row-vector matrices: the translation is the last row.
    let c = m.to_cols_array_2d();
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = c[i][j];
        }
    }
    r
}

fn vec3_of(v: &Value) -> [f32; 3] {
    let a = v.as_array().unwrap();
    [f(&a[0]) as f32, f(&a[1]) as f32, f(&a[2]) as f32]
}

/// Compares the live graph under `root` with the nodes of a fixture; returns the mismatches.
/// Several roots, one after the other, as the dump of a screen lists them.
fn compare_roots(
    world: &mut World,
    roots: &[NodePath],
    fx: &Value,
    a2d: NodePath,
    label: &str,
    opts: Opts,
) -> Vec<String> {
    let mut dumped = Vec::new();
    for &root in roots {
        realize_states(world, root);
        walk(world, root, -1, Kind::Node, 0, None, &mut dumped, opts, 0);
    }
    let nodes = fx["nodes"].as_array().unwrap();
    let mut bad = Vec::new();
    if dumped.len() != nodes.len() {
        bad.push(format!(
            "{label}: {} nodes, fixture has {}",
            dumped.len(),
            nodes.len()
        ));
    }
    let n = dumped.len().min(nodes.len());
    for i in 0..n {
        let d = &dumped[i];
        let want = &nodes[i];
        let name = clean(&d.np.get_name(world));
        let ty = type_name(world, d.np);
        let at = format!("{label}: node {i} ({}, {ty})", want["name"]);
        let want_name = want["name"].as_str().unwrap();
        let name_ok = name == want_name
            || (want_name.is_empty() && ty == "TextNode")
            || (d.kind == Kind::State && name == want_name);
        if !name_ok {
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
        if d.kind != Kind::State {
            let wp = want.get("pos").map(vec3_of).unwrap_or([0.0; 3]);
            let ws = want.get("scale").map(vec3_of).unwrap_or([1.0; 3]);
            for k in 0..3 {
                if !Tol::GuiF32.accepts(f64::from(pos[k]), f64::from(wp[k])) {
                    bad.push(format!("{at}: pos {pos:?} != {wp:?}"));
                    break;
                }
            }
            for k in 0..3 {
                if !Tol::GuiF32.accepts(f64::from(sc[k]), f64::from(ws[k])) {
                    bad.push(format!("{at}: scale {sc:?} != {ws:?}"));
                    break;
                }
            }
        }
        // hidden flags
        if d.kind == Kind::Node {
            let own = matches!(
                world.get::<Visibility>(d.np.entity().unwrap()),
                Some(Visibility::Hidden)
            );
            let want_hidden = want
                .get("hidden")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if own != want_hidden {
                bad.push(format!("{at}: hidden {own} != {want_hidden}"));
            }
            let hidden_any = d.np.is_hidden(world);
            let want_invisible = want.get("visible").and_then(|v| v.as_bool()) == Some(false);
            if hidden_any != want_invisible {
                bad.push(format!("{at}: is_hidden {hidden_any} != {want_invisible}"));
            }
        }
        // bounds
        let bounds = match d.kind {
            Kind::Node => item::tight_bounds_rel(world, d.np, a2d),
            Kind::State => item::tight_bounds(world, d.np),
            Kind::InState => item::tight_bounds_rel(
                world,
                d.np,
                d.item.map(state_root_of(world, d.np)).unwrap_or(d.np),
            ),
        };
        match (&want["bounds"], bounds) {
            (Value::Null, None) => {}
            (Value::Array(w), Some((lo, hi))) => {
                let wl = vec3_of(&w[0]);
                let wh = vec3_of(&w[1]);
                let ok = (0..3).all(|k| {
                    Tol::GuiF32.accepts(f64::from(lo[k]), f64::from(wl[k]))
                        && Tol::GuiF32.accepts(f64::from(hi[k]), f64::from(wh[k]))
                });
                if !ok {
                    bad.push(format!("{at}: bounds {lo:?} {hi:?} != {w:?}"));
                }
                if let (Some(wa), Some(item_np)) = (want.get("bounds_a2d"), d.item) {
                    let m = item_np.get_mat_of(world, a2d);
                    let (mut mn, mut mx) =
                        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
                    for x in [lo.x, hi.x] {
                        for y in [lo.y, hi.y] {
                            for z in [lo.z, hi.z] {
                                let p = m.transform_point3(Vec3::new(x, y, z));
                                mn = mn.min(p);
                                mx = mx.max(p);
                            }
                        }
                    }
                    let al = vec3_of(&wa[0]);
                    let ah = vec3_of(&wa[1]);
                    let ok = (0..3).all(|k| {
                        Tol::GuiF32.accepts(f64::from(mn[k]), f64::from(al[k]))
                            && Tol::GuiF32.accepts(f64::from(mx[k]), f64::from(ah[k]))
                    });
                    if !ok {
                        bad.push(format!("{at}: bounds_a2d {mn:?} {mx:?} != {wa}"));
                    }
                }
            }
            (w, g) => bad.push(format!("{at}: bounds {g:?} != {w}")),
        }
        // text
        if let Some(t) = want.get("text") {
            let (text, l, r, b, tp, align) = {
                let data = world.get::<TextNodeData>(d.np.entity().unwrap()).unwrap();
                (
                    data.get_text().to_string(),
                    data.get_left(),
                    data.get_right(),
                    data.get_bottom(),
                    data.get_top(),
                    data.props.align,
                )
            };
            if text != t["text"].as_str().unwrap() {
                bad.push(format!("{at}: text {text:?} != {}", t["text"]));
            }
            if let Some(wl) = t.get("left").filter(|v| !v.is_null()) {
                for (nm, g, w) in [
                    ("left", l, wl),
                    ("right", r, &t["right"]),
                    ("bottom", b, &t["bottom"]),
                    ("top", tp, &t["top"]),
                ] {
                    if !close(g, w) {
                        bad.push(format!("{at}: text {nm} {g} != {w}"));
                    }
                }
            }
            let wa = t["align"].as_i64().unwrap() as i32;
            let mine = match align {
                Alignment::Left => 0,
                Alignment::Right => 1,
                _ => 2,
            };
            if mine != wa {
                bad.push(format!("{at}: align {align:?} != {wa}"));
            }
        }
        // pg
        if let Some(pg) = want.get("pg") {
            let it = item::item(world, d.np);
            let fr = it.frame;
            let wf = pg["getFrame"].as_array().unwrap();
            for k in 0..4 {
                if !close(fr[k], &wf[k]) {
                    bad.push(format!("{at}: frame {fr:?} != {}", pg["getFrame"]));
                    break;
                }
            }
            if it.active != pg["getActive"].as_bool().unwrap() {
                bad.push(format!("{at}: active {}", it.active));
            }
            if it.state as i64 != pg["getState"].as_i64().unwrap() {
                bad.push(format!("{at}: state {}", it.state));
            }
            if let PgKind::Entry(e) = &it.kind {
                let text: String = e.text.iter().collect();
                if text != pg["getText"].as_str().unwrap() {
                    bad.push(format!("{at}: entry text {text:?} != {}", pg["getText"]));
                }
                let checks = [
                    ("getCursorPosition", e.cursor_position as f64),
                    ("getMaxChars", e.max_chars as f64),
                    ("getMaxWidth", f64::from(e.max_width)),
                    ("getNumLines", e.num_lines as f64),
                ];
                for (k, got) in checks {
                    if (got - f(&pg[k])).abs() > 1e-5 {
                        bad.push(format!("{at}: {k} {got} != {}", pg[k]));
                    }
                }
                if e.overflow_mode != pg["getOverflowMode"].as_bool().unwrap() {
                    bad.push(format!("{at}: overflow mode {}", e.overflow_mode));
                }
            }
            if let Some(m) = want.get("to_a2d") {
                let mine = mat_rows(d.np.get_mat_of(world, a2d));
                let wm = m.as_array().unwrap();
                'o: for r in 0..4 {
                    for c in 0..4 {
                        if !close(mine[r][c], &wm[r][c]) {
                            bad.push(format!("{at}: to_a2d {mine:?} != {m}"));
                            break 'o;
                        }
                    }
                }
            }
        }
        // geometry
        if let Some(g) = want.get("geom")
            && g.get("same_as").is_none()
        {
            let e = d.np.entity().unwrap();
            if let Some(fg) = world.get::<item::PgFrameGeom>(e) {
                let gs = g["geoms"].as_array().unwrap();
                let geom = &fg.0;
                if g["num_vertices"].as_u64().unwrap() as usize != geom.vertices.len() {
                    bad.push(format!(
                        "{at}: {} vertices != {}",
                        geom.vertices.len(),
                        g["num_vertices"]
                    ));
                } else if let Some(wv) = gs[0].get("vertex") {
                    for (k, v) in wv.as_array().unwrap().iter().enumerate() {
                        let w = vec3_of(v);
                        let mine = geom.vertices[k];
                        if !(0..3).all(|c| Tol::GuiF32.accepts(f64::from(mine[c]), f64::from(w[c])))
                        {
                            bad.push(format!("{at}: vertex {k} {mine:?} != {w:?}"));
                            break;
                        }
                    }
                    if gs[0]["faces"].as_u64().unwrap() as usize != geom.num_faces() {
                        bad.push(format!(
                            "{at}: faces {} != {}",
                            geom.num_faces(),
                            gs[0]["faces"]
                        ));
                    }
                    let want_col = gs[0].get("color").or(gs[0].get("color_all"));
                    if let (Some(wc), Some(cols)) = (gs[0].get("color"), &geom.colors) {
                        for (k, v) in wc.as_array().unwrap().iter().enumerate() {
                            let a = v.as_array().unwrap();
                            if !(0..4).all(|c| Tol::GuiF32.accepts(f64::from(cols[k][c]), f(&a[c])))
                            {
                                bad.push(format!("{at}: color {k} {:?} != {v}", cols[k]));
                                break;
                            }
                        }
                    } else if let (Some(wc), None) = (gs[0].get("color_all"), &geom.colors) {
                        let a = wc.as_array().unwrap();
                        if !(0..4)
                            .all(|c| Tol::GuiF32.accepts(f64::from(geom.flat_color[c]), f(&a[c])))
                        {
                            bad.push(format!("{at}: color_all {:?} != {wc}", geom.flat_color));
                        }
                    }
                    let _ = want_col;
                }
            } else if world
                .get::<pooltool_gui::panda::gui2d::DrawSet>(e)
                .is_none()
            {
                bad.push(format!("{at}: no geometry"));
            }
        }
        let _ = OnscreenTextState {
            scale: (1.0, 1.0),
            pos: (0.0, 0.0),
            roll: 0.0,
            wordwrap: None,
            may_change: true,
        };
        let _ = d.state;
    }
    bad
}

fn state_root_of(world: &World, np: NodePath) -> impl Fn(NodePath) -> NodePath + '_ {
    // The root of the state definition the node sits in.
    move |_| {
        let mut cur = np;
        loop {
            let p = cur.get_parent(world);
            if cur
                .entity()
                .is_some_and(|e| world.get::<PgStateRoot>(e).is_some())
            {
                return cur;
            }
            if p.is_empty() {
                return np;
            }
            cur = p;
        }
    }
}

fn report(bad: Vec<String>) {
    assert!(
        bad.is_empty(),
        "{} mismatches, first: {:#?}",
        bad.len(),
        &bad[..bad.len().min(25)]
    );
}

/// Runs the frame sync twice (`boop(2)`).
fn boop(world: &mut World) {
    item::sync_pg_items(world);
    item::sync_pg_items(world);
}

// ---------------------------------------------------------------------------
// helpers of the menu tests
// ---------------------------------------------------------------------------

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use pooltool::config::{GraphicsConfig, Settings, SystemConfig, settings};
use pooltool_gui::menu::_datatypes::{
    BUTTON_FONT, BaseMenu, CleanupProtocol, ERROR_COLOR, INFO_COLOR, INPUT_MESSAGE, Menu,
    MenuButton, MenuCheckbox, MenuDropdown, MenuElement, MenuInput, MenuText, MenuTitle,
    TITLE_FONT, wrap_text,
};
use pooltool_gui::menu::_factory::{create_menu_element, python_float, python_int_of_float};
use pooltool_gui::menu::_registry::QuitRequested;
use pooltool_gui::menu::menus::settings::{SettingsMenu, clamp_fps_value};
use pooltool_gui::menu::{MenuNavigator, MenuRegistry};
use pooltool_gui::panda::Ctx;
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::directgui::widget::Widget;
use pooltool_gui::panda::messenger::{self, EventParam};
use pooltool_gui::tasks;

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

/// The tests share the settings file of the isolated config directory: one at a time,
/// each from the default settings (the oracle ran with them).
fn default_settings() -> MutexGuard<'static, ()> {
    let guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    pooltool::testkit::isolate_config();
    settings()
        .write(|s| *s = Settings::default())
        .expect("write the default settings");
    guard
}

fn show(world: &mut World, name: &str) {
    let mut ctx = Ctx::new(world);
    MenuRegistry::hide_all(&mut ctx);
    MenuRegistry::show_menu(&mut ctx, name).expect("a registered menu");
}

/// The settings menu as Python builds it: without the two carom dropdowns of D1.
fn show_python_settings(world: &mut World) {
    let mut ctx = Ctx::new(world);
    MenuRegistry::hide_all(&mut ctx);
    let menu = SettingsMenu::without_fields(ctx.world(), &["table_style", "cloth"]);
    MenuRegistry::show(&mut ctx, Box::new(menu));
}

fn current(world: &World) -> &dyn Menu {
    MenuRegistry::get_current_menu(world).expect("a menu on show")
}

fn roots(world: &World) -> (NodePath, NodePath) {
    let b = current(world).base();
    (b.area.0, b.area_backdrop.0)
}

fn elements(world: &World) -> Vec<MenuElement> {
    current(world).base().elements.elements.clone()
}

fn event_of(world: &World, w: Widget, prefix: &str) -> String {
    item::item(world, w.0).event(prefix)
}

fn send(world: &mut World, event: &str, args: &[EventParam]) {
    let mut ctx = Ctx::new(world);
    messenger::send(&mut ctx, event, args);
}

fn click(world: &mut World, w: Widget) {
    let ev = event_of(world, w, "click-mouse1-");
    send(world, &ev, &[]);
}

fn button(world: &World, text: &str) -> MenuButton {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Button(b) if b.text == text => Some(b),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no button {text}"))
}

fn checkbox(world: &World, name: &str) -> MenuCheckbox {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Checkbox(c) if c.name == name => Some(c),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no checkbox {name}"))
}

fn dropdown(world: &World, name: &str) -> MenuDropdown {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Dropdown(d) if d.name == name => Some(d),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no dropdown {name}"))
}

fn input(world: &World, name: &str) -> MenuInput {
    elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Input(i) if i.name == name => Some(i),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no input {name}"))
}

/// Chooses an item of a dropdown the way a click on it does.
fn choose(world: &mut World, d: &MenuDropdown, item_text: &str) {
    let index = d
        .options
        .iter()
        .position(|o| o == item_text)
        .expect("an item");
    let mut ctx = Ctx::new(world);
    pooltool_gui::panda::directgui::option_menu::set_item(&mut ctx, d.dropdown.0, index, true);
}

/// Types text into an entry and presses Enter.
fn commit(world: &mut World, i: &MenuInput, text: &str) {
    i.direct_entry.set_entry_text(world, text);
    let ev = event_of(world, i.direct_entry, "accept-enter-");
    send(world, &ev, &[]);
}

// ---------------------------------------------------------------------------
// the layouts against the oracle
// ---------------------------------------------------------------------------

fn layout(name: &str, fixture_name: &str, python_settings: bool) {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    if python_settings {
        show_python_settings(world);
    } else {
        show(world, name);
    }
    boop(world);
    boop(world);
    let (area, backdrop) = roots(world);
    let fx = fixture(fixture_name);
    assert!(fx["meta"]["menu_class"].as_str().is_some());
    report(compare_roots(
        world,
        &[area, backdrop],
        &fx,
        a2d,
        fixture_name,
        FULL,
    ));
}

fn fixture(name: &str) -> Value {
    load_json(&format!("gui/layout/{name}.json"))
}

#[test]
fn menu_main_menu_layout() {
    layout("main_menu", "menu_main_menu", false);
}

#[test]
fn menu_game_setup_layout() {
    layout("game_setup", "menu_game_setup", false);
}

#[test]
fn menu_settings_layout() {
    layout("settings", "menu_settings", true);
}

#[test]
fn menu_settings_scrolled() {
    for (value, name) in [
        (0.5_f32, "menu_settings_scrolled_0_5"),
        (1.0, "menu_settings_scrolled_1_0"),
    ] {
        let _guard = default_settings();
        let mut app = gui_app();
        let world = app.world_mut();
        let a2d = world.resource::<Global>().aspect2d;
        show_python_settings(world);
        boop(world);
        boop(world);
        let (area, backdrop) = roots(world);
        area.widget_scroll(world, value);
        boop(world);
        boop(world);
        let fx = fixture(name);
        report(compare_roots(
            world,
            &[area, backdrop],
            &fx,
            a2d,
            name,
            Opts {
                max_depth: Some(3),
                states: false,
            },
        ));
    }
}

/// `menu.area.verticalScroll.setValue(value)`.
trait ScrollExt {
    fn widget_scroll(self, world: &mut World, value: f32);
}

impl ScrollExt for NodePath {
    fn widget_scroll(self, world: &mut World, value: f32) {
        Widget(self)
            .vertical_scroll(world)
            .set_scroll_value(world, value);
    }
}

#[test]
fn menu_main_menu_hover_new_game() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    show(world, "main_menu");
    boop(world);
    boop(world);
    // btn = menu.elements.elements[1].button
    let (btn, description) = match &elements(world)[1] {
        MenuElement::Button(b) => (b.button, b.description.clone()),
        _ => panic!("the second element is a button"),
    };
    let (area, backdrop) = roots(world);
    let hover_control = current(world).base().hover();
    hover_control.highlight_button(world, btn);
    hover_control.display_button_info(world, &description, Vec2::new(-0.2, 0.1));
    let hover = hover_control.hover_msg().expect("a hover text").0;
    boop(world);
    let fx = fixture("menu_main_menu_hover_new_game");
    report(compare_roots(
        world,
        &[area, hover, backdrop],
        &fx,
        a2d,
        "hover",
        FULL,
    ));
}

#[test]
fn menu_game_setup_popup_open() {
    let _guard = default_settings();
    let mut app = readable_gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    boop(world);
    boop(world);
    // the first MenuDropdown
    let dd = elements(world)
        .into_iter()
        .find_map(|e| match e {
            MenuElement::Dropdown(d) => Some(d),
            _ => None,
        })
        .expect("a dropdown");
    dd.dropdown.show_popup_menu(world);
    boop(world);
    boop(world);
    // Deviation D16 (P10, readable menus): the popup of the dropdown is no longer laid
    // over the button as in Python (fixture `menu_game_setup_popup_open`); it opens
    // directly below the box, aligned to its left edge and at least as wide.
    let render2d = world.resource::<Global>().render2d;
    let popup = dd.dropdown.popup_menu(world);
    assert!(!popup.is_hidden(world));
    let bb = dd.dropdown.get_bounds(world, 0);
    let pb = Widget(popup).get_bounds(world, 0);
    let at = |world: &World, np: pooltool_gui::panda::NodePath, x: f32, z: f32| {
        render2d.get_relative_point(world, np, Vec3::new(x, 0.0, z))
    };
    let box_bottom_left = at(world, dd.dropdown.0, bb[0], bb[2]);
    let box_right = at(world, dd.dropdown.0, bb[1], bb[2]).x;
    let popup_top_left = at(world, popup, pb[0], pb[3]);
    let popup_right = at(world, popup, pb[1], pb[3]).x;
    assert!((popup_top_left.x - box_bottom_left.x).abs() < 1e-3);
    // directly below the box, or directly above it when there is no room below
    let box_top_left = at(world, dd.dropdown.0, bb[0], bb[3]);
    let popup_bottom_left = at(world, popup, pb[0], pb[2]);
    assert!(
        (popup_top_left.z - box_bottom_left.z).abs() < 1e-3
            || (popup_bottom_left.z - box_top_left.z).abs() < 1e-3
    );
    assert!(popup_right >= box_right - 1e-3);
}

// ---------------------------------------------------------------------------
// the registry and the navigation
// ---------------------------------------------------------------------------

fn name_on_show(world: &World) -> Option<&'static str> {
    MenuRegistry::get_current_menu(world).map(|m| m.name())
}

fn alive(world: &World, np: NodePath) -> bool {
    np.entity().is_some_and(|e| world.get_entity(e).is_ok())
}

#[test]
fn registry_names_and_unknown_menu() {
    let mut app = gui_app();
    let world = app.world_mut();
    assert_eq!(
        MenuRegistry::names(world),
        ["game_setup", "main_menu", "settings"]
    );
    let err = MenuRegistry::get_menu_class(world, "nope").err().unwrap();
    assert_eq!(err.python_name(), "KeyError");
    assert_eq!(err.message(), "Menu 'nope' not registered");
    assert!(name_on_show(world).is_none());
}

#[test]
fn base_menu_needs_a_name() {
    let mut app = gui_app();
    let err = BaseMenu::new(app.world_mut(), "_base").err().unwrap();
    assert_eq!(err.python_name(), "NotImplementedError");
}

#[test]
fn show_menu_replaces_and_cleans_up_the_menu_on_show() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "main_menu");
    assert_eq!(name_on_show(world), Some("main_menu"));
    let old_buttons: Vec<Widget> = elements(world)
        .iter()
        .filter_map(|e| match e {
            MenuElement::Button(b) => Some(b.button),
            _ => None,
        })
        .collect();
    assert_eq!(old_buttons.len(), 3);
    let (old_area, old_backdrop) = roots(world);

    let mut ctx = Ctx::new(world);
    MenuRegistry::show_menu(&mut ctx, "settings").unwrap();
    assert_eq!(name_on_show(world), Some("settings"));
    for b in old_buttons {
        assert!(
            !alive(world, b.0),
            "the buttons of the old menu are removed"
        );
    }
    // the backdrop and the area of the old menu are hidden, not removed (upstream leak)
    assert!(old_area.is_hidden(world) && old_backdrop.is_hidden(world));
    assert!(alive(world, old_area));

    // an unknown name hides the menu on show first and then raises
    let mut ctx = Ctx::new(world);
    let err = MenuRegistry::show_menu(&mut ctx, "nope").err().unwrap();
    assert_eq!(err.python_name(), "KeyError");
    assert!(elements(world).is_empty(), "the menu on show was hidden");

    let mut ctx = Ctx::new(world);
    MenuRegistry::hide_all(&mut ctx);
    assert!(name_on_show(world).is_none());
}

#[test]
fn the_buttons_navigate() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "main_menu");
    let new_game = button(world, "New Game").button;
    click(world, new_game);
    assert_eq!(name_on_show(world), Some("game_setup"));
    // the back button is the first element of the menu
    let back = match &elements(world)[0] {
        MenuElement::BackButton(b) => b.button,
        _ => panic!("the back button comes first"),
    };
    click(world, back);
    assert_eq!(name_on_show(world), Some("main_menu"));
    let settings_button = button(world, "Settings").button;
    click(world, settings_button);
    assert_eq!(name_on_show(world), Some("settings"));
    let back = match &elements(world)[0] {
        MenuElement::BackButton(b) => b.button,
        _ => panic!("the back button comes first"),
    };
    click(world, back);
    assert_eq!(name_on_show(world), Some("main_menu"));
}

#[test]
fn quit_and_start_game() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "main_menu");
    assert!(world.get_resource::<QuitRequested>().is_none());
    let quit = button(world, "Quit").button;
    click(world, quit);
    assert!(world.get_resource::<QuitRequested>().is_some());

    show(world, "game_setup");
    let entered = Arc::new(AtomicBool::new(false));
    let flag = entered.clone();
    world
        .resource_mut::<pooltool_gui::panda::PandaRuntime>()
        .messenger
        .accept(
            "enter-game",
            Box::new(move |_, _| flag.store(true, Ordering::SeqCst)),
        );
    let start = button(world, "Start Game").button;
    click(world, start);
    assert!(entered.load(Ordering::SeqCst), "`enter-game` was sent");
    // MenuNavigator::enter_game is the command itself
    entered.store(false, Ordering::SeqCst);
    MenuNavigator::enter_game(&mut Ctx::new(world));
    assert!(entered.load(Ordering::SeqCst));
}

#[test]
fn highlight_and_tooltip_follow_the_mouse() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "main_menu");
    let b = button(world, "New Game");
    let scale = |world: &World| b.button.get_scale(world).x;
    assert!((scale(world) - 0.07).abs() < 1e-6);
    let enter = event_of(world, b.button, "enter-");
    let exit = event_of(world, b.button, "exit-");
    send(world, &enter, &[]);
    assert!((scale(world) - 0.077).abs() < 1e-6, "{}", scale(world));
    send(world, &exit, &[]);
    assert!((scale(world) - 0.07).abs() < 1e-6);

    let info = b.info_button.expect("New Game has a description");
    let enter = event_of(world, info, "enter-");
    let exit = event_of(world, info, "exit-");
    assert!(current(world).base().hover_msg().is_none());
    send(world, &enter, &[]);
    let msg = current(world).base().hover_msg().expect("the tooltip");
    assert_eq!(
        msg.get_text(world, 0).as_deref(),
        Some("Play some pool. Shortcut: n")
    );
    send(world, &exit, &[]);
    assert!(!alive(world, msg.0), "the tooltip is removed again");
}

#[test]
fn menu_text_wraps_like_python() {
    let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau";
    // the 55 counts the letters of the words, not the spaces
    let wrapped = wrap_text(text, 55);
    let lines: Vec<&str> = wrapped.lines().collect();
    assert!(lines.len() >= 2);
    for line in &lines {
        let letters: usize = line.split(' ').map(|w| w.chars().count()).sum();
        assert!(letters <= 55, "{line}");
    }
    assert_eq!(lines.join(" "), text);
    assert_eq!(wrap_text("", 55), "");
    assert_eq!(wrap_text("  one   two ", 55), "one two");
    let mut app = gui_app();
    let t = MenuText::create(app.world_mut(), text);
    assert_eq!(t.wrapped_text, wrapped);
    assert_eq!(t.text, text);
    let _ = MenuTitle::create(app.world_mut(), "x", TITLE_FONT);
    let _ = BUTTON_FONT;
}

// ---------------------------------------------------------------------------
// settings written through the menus
// ---------------------------------------------------------------------------

fn general_yaml() -> String {
    std::fs::read_to_string(pooltool::config::paths::general_config()).expect("general.yaml")
}

#[test]
fn widgets_write_the_settings_file_like_python() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();

    // the settings menu: two check boxes and the frame rate
    show(world, "settings");
    let shadows = checkbox(world, "Environment Shadows");
    assert_eq!(shadows.checkbox.get_indicator_value(world), 0);
    click(world, shadows.checkbox);
    assert_eq!(shadows.checkbox.get_indicator_value(world), 1);
    let hud = checkbox(world, "HUD Elements");
    assert_eq!(hud.checkbox.get_indicator_value(world), 1);
    click(world, hud.checkbox);
    let fps = input(world, "Frame Rate");
    commit(world, &fps, "60");
    assert_eq!(fps.direct_entry.get_entry_text(world), "60");
    assert_eq!(fps.initial_value(), "60");

    // the game setup menu: the game type, the table and the two check boxes
    show(world, "game_setup");
    let game_type = dropdown(world, "Game Type");
    choose(world, &game_type, "Snooker");
    let table = dropdown(world, "Table");
    choose(world, &table, "Generic Snooker");
    click(world, checkbox(world, "Enforce Rules").checkbox);
    click(world, checkbox(world, "3D Physics").checkbox);

    // what the widgets wrote is the "modified" settings of the C13 fixtures (without
    // the system part, which no menu edits)
    let fixture_path =
        pooltool::testkit::fixtures_dir().join("serialization/config/general_modified.yaml");
    let mut expected = Settings::load(&fixture_path).expect("the modified settings");
    expected.system = SystemConfig::default();
    let tmp = std::env::temp_dir().join(format!("g07_expected_{}.yaml", std::process::id()));
    expected.save(&tmp).unwrap();
    let want = std::fs::read_to_string(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    let got = general_yaml();
    assert_eq!(got, want, "byte for byte what C13 writes for these values");

    // and the graphics and gameplay lines are those of the Python file
    let python = std::fs::read_to_string(&fixture_path)
        .unwrap()
        .replace("\r\n", "\n");
    let want_lines: Vec<&str> = python
        .lines()
        .take_while(|l| !l.starts_with("system:"))
        .collect();
    let got_lines: Vec<&str> = got
        .lines()
        .filter(|l| !l.starts_with("  table_style:") && !l.starts_with("  cloth:"))
        .take_while(|l| !l.starts_with("system:"))
        .collect();
    assert_eq!(got_lines, want_lines);
}

#[test]
fn a_dropdown_shows_the_setting_it_writes() {
    let _guard = default_settings();
    settings()
        .write(|s| s.gameplay.game_type = pooltool::game::datatypes::GameType::SNOOKER)
        .unwrap();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "game_setup");
    let d = dropdown(world, "Game Type");
    assert_eq!(d.initial_selection, "Snooker");
    assert_eq!(
        d.dropdown.get_selected(world).as_deref(),
        Some("Snooker"),
        "the option menu starts on the setting"
    );
    assert_eq!(
        d.options,
        [
            "Eight Ball",
            "Nine Ball",
            "Three Cushion",
            "Snooker",
            "Sum to Three"
        ]
    );
}

#[test]
fn the_carom_settings_have_dropdowns_and_write() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "settings");
    let style = dropdown(world, "Carom Table");
    choose(world, &style, "Black frame, V legs");
    let cloth = dropdown(world, "Carom Cloth");
    choose(world, &cloth, "Green");
    let g = settings().graphics().unwrap();
    assert_eq!(g.table_style.value(), "Black frame, V legs");
    assert_eq!(g.cloth.value(), "Green");
}

#[test]
fn integer_and_float_parsing_follow_python() {
    assert_eq!(python_int_of_float("3.7").unwrap(), 3);
    assert_eq!(python_int_of_float(" 60 ").unwrap(), 60);
    assert_eq!(python_int_of_float("-3.7").unwrap(), -3);
    assert_eq!(python_int_of_float("1e2").unwrap(), 100);
    assert_eq!(python_int_of_float("1_0").unwrap(), 10);
    for bad in ["", "abc", "1,5", "--1", "_1", "1__0"] {
        let e = python_int_of_float(bad).unwrap_err();
        assert_eq!(e.python_name(), "ValueError", "{bad}");
    }
    assert_eq!(
        python_int_of_float("abc").unwrap_err().message(),
        "could not convert string to float: 'abc'"
    );
    assert_eq!(
        python_int_of_float("nan").unwrap_err().message(),
        "cannot convert float NaN to integer"
    );
    let e = python_int_of_float("inf").unwrap_err();
    assert_eq!(e.python_name(), "OverflowError");
    assert_eq!(e.message(), "cannot convert float infinity to integer");
    assert!(python_float("Infinity").unwrap().is_infinite());
}

#[test]
fn fps_values_below_five_become_five() {
    assert_eq!(clamp_fps_value("2").unwrap(), "5");
    assert_eq!(clamp_fps_value("4.9").unwrap(), "5");
    assert_eq!(clamp_fps_value("5").unwrap(), "5");
    assert_eq!(
        clamp_fps_value("60.5").unwrap(),
        "60.5",
        "the text is passed on unchanged"
    );
    assert_eq!(clamp_fps_value("-10").unwrap(), "5");
    assert_eq!(
        clamp_fps_value("abc").unwrap_err().python_name(),
        "ValueError"
    );
}

#[test]
fn the_fps_entry_writes_and_sets_the_clock() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "settings");
    let fps = input(world, "Frame Rate");
    assert_eq!(fps.direct_entry.get_entry_text(world), "45");

    commit(world, &fps, "2");
    assert_eq!(settings().graphics().unwrap().fps, 5, "clamped to 5");
    assert_eq!(fps.direct_entry.get_entry_text(world), "5");
    assert_eq!(Ctx::new(world).clock().frame_rate(), 5.0);

    commit(world, &fps, "72.9");
    assert_eq!(settings().graphics().unwrap().fps, 72, "int(float(text))");
    assert_eq!(fps.direct_entry.get_entry_text(world), "72");
    assert_eq!(fps.initial_value(), "72");
    assert_eq!(Ctx::new(world).clock().frame_rate(), 72.0);
}

#[test]
fn a_frame_rate_that_is_not_a_number_raises_out_of_the_handler() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "settings");
    let fps = input(world, "Frame Rate");
    fps.direct_entry.set_entry_text(world, "abc");
    let ev = event_of(world, fps.direct_entry, "accept-enter-");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        send(world, &ev, &[]);
    }));
    let payload = result.expect_err("the handler raises");
    let text = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap();
    assert_eq!(text, "ValueError: could not convert string to float: 'abc'");
    // nothing was written
    assert_eq!(settings().graphics().unwrap().fps, 45);
}

#[test]
fn the_integer_input_shows_its_error_and_takes_the_text_back() {
    let _guard = default_settings();
    let mut app = gui_app();
    app.world_mut()
        .resource_scope(|_, _: Mut<pooltool_gui::panda::PandaRuntime>| {});
    let world = app.world_mut();
    // the factory's own element, without the frame rate wrapper of the settings menu
    let graphics = settings().graphics().unwrap();
    let field = GraphicsConfig::fields()
        .iter()
        .find(|f| f.name == "fps")
        .unwrap();
    let mut ctx = Ctx::new(world);
    let element = create_menu_element(&mut ctx, &graphics, field).unwrap();
    let MenuElement::Input(fps) = element else {
        panic!("an input");
    };
    let message_text = |world: &World| fps.message.get_text(world, 0).unwrap();
    assert_eq!(message_text(world), INPUT_MESSAGE);

    commit(world, &fps, "abc");
    assert_eq!(
        fps.direct_entry.get_entry_text(world),
        "45",
        "the text is taken back"
    );
    assert_eq!(message_text(world), "Error. Not an integer.");
    assert_eq!(settings().graphics().unwrap().fps, 45);
    let color = widget_frame_color(world, fps.message);
    assert_eq!(color, ERROR_COLOR);
    assert!(!fps.message.is_hidden(world));
    assert!(tasks::has(&mut Ctx::new(world), &fps.task_name()));

    // "nan" is a ValueError of int() too, "inf" an OverflowError that the entry shows
    commit(world, &fps, "nan");
    assert_eq!(message_text(world), "Error. Not an integer.");
    commit(world, &fps, "inf");
    assert_eq!(
        message_text(world),
        "cannot convert float infinity to integer"
    );
    assert_eq!(
        Ctx::new(world)
            .runtime()
            .task_mgr
            .get_tasks_named(&fps.task_name())
            .len(),
        1,
        "a second error replaces the pending hide task"
    );

    // the message goes after three seconds
    {
        let mut ctx = Ctx::new(world);
        ctx.clock().set_mode(ClockMode::NonRealTime);
        ctx.clock().set_dt(1.0);
    }
    for _ in 0..5 {
        app.update();
    }
    let world = app.world_mut();
    assert!(fps.message.is_hidden(world));
    assert_eq!(message_text(world), INPUT_MESSAGE);
    assert_eq!(widget_frame_color(world, fps.message), INFO_COLOR);
    assert!(!tasks::has(&mut Ctx::new(world), &fps.task_name()));

    // a good value is written and replaces the text with the cleaned one
    commit(world, &fps, " 61.9 ");
    assert_eq!(settings().graphics().unwrap().fps, 61);
    assert_eq!(fps.direct_entry.get_entry_text(world), "61");
}

fn widget_frame_color(world: &World, w: Widget) -> [f32; 4] {
    pooltool_gui::panda::directgui::widget::widget(world, w.0)
        .opts
        .frame_color[0]
}

#[test]
fn focus_shows_the_message_and_leaving_hides_it() {
    let _guard = default_settings();
    let mut app = gui_app();
    let world = app.world_mut();
    show(world, "settings");
    let fps = input(world, "Frame Rate");
    // add_input hides the message
    assert!(fps.message.is_hidden(world));
    assert!(!fps.has_focus());
    let focus_in = event_of(world, fps.direct_entry, "focus_in-");
    send(world, &focus_in, &[]);
    assert!(fps.has_focus());
    assert!(!fps.message.is_hidden(world));
    let focus_out = event_of(world, fps.direct_entry, "focus_out-");
    send(world, &focus_out, &[]);
    assert!(!fps.has_focus());
    assert!(fps.message.is_hidden(world));
}

#[test]
fn the_string_input_never_accepts() {
    let _guard = default_settings();
    // no field has the type `str`, so the command raises for every input
    use pooltool_gui::menu::_datatypes::InputCommand;
    let command: InputCommand = Arc::new(|_, v| {
        Err(pooltool::error::Error::Type(format!(
            "{v} must be a string."
        )))
    });
    let mut app = gui_app();
    let world = app.world_mut();
    let i = MenuInput::create(
        world,
        "Name",
        "x",
        "",
        command,
        TITLE_FONT,
        BUTTON_FONT,
        10.0,
    );
    commit(world, &i, "hello");
    assert_eq!(
        i.message.get_text(world, 0).as_deref(),
        Some("hello must be a string.")
    );
    assert_eq!(i.direct_entry.get_entry_text(world), "x");
    CleanupProtocol::cleanup(&i, world);
}

/// The dump calls `getStateDef(s)` for every state, which generates the frames.
fn realize_states(world: &mut World, root: NodePath) {
    let mut stack = vec![root];
    while let Some(np) = stack.pop() {
        if item::try_item(world, np).is_some() {
            let n = item::item(world, np).states.len();
            for s in 0..n {
                if item::has_state_def(world, np, s) {
                    item::get_state_def(world, np, s);
                }
            }
        }
        stack.extend(np.get_children(world));
    }
}

// ---------------------------------------------------------------------------
// with the mouse: the whole path from the cursor to the menu
// ---------------------------------------------------------------------------

use bevy::input::mouse::MouseButton;
use pooltool_gui::panda::PandaRuntime;
use pooltool_gui::panda::messenger::InputEvent;

fn input_app() -> App {
    let mut app = gui_app();
    pooltool_gui::panda::directgui::mouse::install(app.world_mut());
    app.update();
    app
}

/// The center of an item's frame in `render2d` coordinates.
fn center_of(world: &World, np: NodePath) -> Vec2 {
    let f = item::get_frame(world, np);
    let r2d = world.resource::<Global>().render2d;
    let m = np.get_mat_of(world, r2d);
    let p = m.transform_point3(Vec3::new((f[0] + f[1]) / 2.0, 0.0, (f[2] + f[3]) / 2.0));
    Vec2::new(p.x, p.z)
}

fn move_cursor(app: &mut App, p: Vec2) {
    let size = app.world().resource::<Global>().win.size();
    let px = (p.x + 1.0) / 2.0 * size.0 as f32;
    let py = (1.0 - p.y) / 2.0 * size.1 as f32;
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .push(InputEvent::CursorMoved { x: px, y: py });
    app.update();
}

fn press(app: &mut App, pressed: bool) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .push(InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed,
        });
    app.update();
}

#[test]
fn the_mouse_hovers_clicks_and_navigates() {
    let _guard = default_settings();
    let mut app = input_app();
    {
        let world = app.world_mut();
        let mut ctx = Ctx::new(world);
        MenuRegistry::show_menu(&mut ctx, "main_menu").unwrap();
    }
    app.update();
    let (new_game, settings_button) = {
        let world = app.world();
        (button(world, "New Game"), button(world, "Settings"))
    };

    // over the info button of "New Game": the tooltip stands at the mouse
    let info = new_game.info_button.unwrap();
    let c = center_of(app.world(), info.0);
    move_cursor(&mut app, c);
    app.update();
    let msg = current(app.world()).base().hover_msg().expect("a tooltip");
    let p = msg.get_pos(app.world());
    assert!((p.x - c.x * 1.6).abs() < 1e-3, "{p:?} {c:?}");
    // away from it again
    move_cursor(&mut app, Vec2::new(0.9, 0.9));
    app.update();
    assert!(!alive(app.world(), msg.0));

    // over "Settings": it grows; click: the settings menu replaces the main menu
    let c = center_of(app.world(), settings_button.button.0);
    move_cursor(&mut app, c);
    app.update();
    assert!((settings_button.button.get_scale(app.world()).x - 0.077).abs() < 1e-6);
    press(&mut app, true);
    press(&mut app, false);
    app.update();
    assert_eq!(name_on_show(app.world()), Some("settings"));
    assert!(!alive(app.world(), settings_button.button.0));
    app.update();
}
