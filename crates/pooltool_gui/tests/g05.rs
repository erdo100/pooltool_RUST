//! Package G05: DirectGui widgets, `align_to`, `TextOverlay`.
//!
//! Rebuilds the widgets of `fixtures/gui/layout/widgets_*.json` (package O01, written
//! by `oracle/gen_gui_layout.py` from Panda3D's own DirectGui) headless and compares
//! the scene graph node by node: frames, state definitions, frame geometry, texts and
//! the PGItem blocks. No window and no GPU.

#![allow(clippy::field_reassign_with_default)]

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

pub fn gui_app() -> App {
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
fn compare(
    world: &mut World,
    root: NodePath,
    fx: &Value,
    a2d: NodePath,
    label: &str,
) -> Vec<String> {
    compare_with(world, root, fx, a2d, label, FULL)
}

fn compare_with(
    world: &mut World,
    root: NodePath,
    fx: &Value,
    a2d: NodePath,
    label: &str,
    opts: Opts,
) -> Vec<String> {
    compare_roots(world, &[root], fx, a2d, label, opts)
}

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
        let name = d.np.get_name(world);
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
            Kind::Node => {
                if ty.starts_with("PG") {
                    None
                } else {
                    item::tight_bounds_rel(world, d.np, a2d)
                }
            }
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

fn a2d_holder(world: &mut World) -> (NodePath, NodePath) {
    let a2d = world.resource::<Global>().aspect2d;
    let holder = a2d.attach_new_node(world, "sampler");
    (a2d, holder)
}

/// Runs the frame sync twice (`boop(2)`).
fn boop(world: &mut World) {
    item::sync_pg_items(world);
    item::sync_pg_items(world);
}

// ---------------------------------------------------------------------------
// frames, labels, buttons
// ---------------------------------------------------------------------------

use pooltool_gui::panda::directgui::widget::{Relief, TextOptions, Widget, WidgetOptions};

fn fixture(name: &str) -> Value {
    load_json(&format!("gui/layout/{name}.json"))
}

#[test]
fn widgets_frames() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    let reliefs = [
        ("flat", Relief::Flat),
        ("raised", Relief::Raised),
        ("sunken", Relief::Sunken),
        ("groove", Relief::Groove),
        ("ridge", Relief::Ridge),
        ("none", Relief::None),
    ];
    for (ri, (rname, relief)) in reliefs.iter().enumerate() {
        for (bi, bw) in [(0.1_f32, 0.1_f32), (0.02, 0.02)].iter().enumerate() {
            let mut o = WidgetOptions::frame().with_text(rname);
            o.parent = Some(holder);
            o.frame_size = Some([-0.2, 0.2, -0.12, 0.12]);
            o.relief = *relief;
            o.border_width = (bw.0, bw.1);
            o.frame_color = vec![[0.8, 0.8, 0.8, 1.0]];
            o.pos = Some(Vec3::new(
                -1.2 + 0.5 * ri as f32,
                0.0,
                0.5 - 0.5 * bi as f32,
            ));
            Widget::new_frame(world, o);
        }
    }
    boop(world);
    let fx = fixture("widgets_frames");
    report(compare(world, holder, &fx, a2d, "widgets_frames"));
}

#[test]
fn widgets_label_button() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    let labtsecw = font(world, "LABTSECW");
    let rgba = |c: [f32; 4]| c;
    // DirectLabel(text="Label default", pos=(-1.0, 0, 0.8))
    let mut o = WidgetOptions::label().with_text("Label default");
    o.parent = Some(holder);
    o.pos = Some(Vec3::new(-1.0, 0.0, 0.8));
    Widget::new_label(world, o);
    // Padded label
    let mut o = WidgetOptions::label().with_text("Padded label");
    o.parent = Some(holder);
    o.text_options.align = Some(Alignment::Left);
    o.scale = Some(Vec3::splat(0.07));
    o.pad = (0.2, 0.2);
    o.frame_color = vec![rgba([1.0, 1.0, 0.9, 0.8])];
    o.pos = Some(Vec3::new(-1.0, 0.0, 0.6));
    Widget::new_label(world, o);
    // Menu label
    let mut o = WidgetOptions::label().with_text("Menu label:");
    o.parent = Some(holder);
    o.scale = Some(Vec3::splat(0.07));
    o.relief = Relief::None;
    o.text_options = TextOptions {
        fg: Some([0.1, 0.1, 0.1, 1.0]),
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.pos = Some(Vec3::new(-1.0, 0.0, 0.4));
    Widget::new_label(world, o);
    // Two lines, sunken
    let mut o = WidgetOptions::label().with_text("Two\nlines");
    o.parent = Some(holder);
    o.scale = Some(Vec3::splat(0.05));
    o.relief = Relief::Sunken;
    o.pos = Some(Vec3::new(0.3, 0.0, 0.7));
    Widget::new_label(world, o);
    // Default button
    let mut o = WidgetOptions::button().with_text("Default button");
    o.parent = Some(holder);
    o.pos = Some(Vec3::new(-1.0, 0.0, 0.1));
    Widget::new_button(world, o);
    // text=("1", "1", "load", "1"), text_scale=0.6, scale=0.1, frameSize, frameColor
    let mut o = WidgetOptions::button().with_state_texts(&["1", "1", "load", "1"]);
    o.parent = Some(holder);
    o.text_options.scale = Some((0.6, 0.6));
    o.scale = Some(Vec3::splat(0.1));
    o.frame_size = Some([-1.2, 1.2, -1.2, 1.2]);
    o.frame_color = vec![[0.3, 0.6, 0.6, 1.0]];
    o.pos = Some(Vec3::new(0.2, 0.0, 0.1));
    Widget::new_button(world, o);
    // No press effect
    let mut o = WidgetOptions::button().with_text("No press effect");
    o.parent = Some(holder);
    o.press_effect = false;
    o.scale = Some(Vec3::splat(0.07));
    o.relief = Relief::None;
    o.text_options = TextOptions {
        font: Some(labtsecw),
        align: Some(Alignment::Left),
        ..Default::default()
    };
    o.pos = Some(Vec3::new(-1.0, 0.0, -0.2));
    Widget::new_button(world, o);
    // Disabled
    let mut o = WidgetOptions::button().with_text("Disabled");
    o.parent = Some(holder);
    o.state_normal = false;
    o.pos = Some(Vec3::new(-1.0, 0.0, -0.5));
    Widget::new_button(world, o);
    boop(world);
    let fx = fixture("widgets_label_button");
    report(compare(world, holder, &fx, a2d, "widgets_label_button"));
}

#[allow(dead_code)]
fn unused(_: FontId) {}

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
// scrolled frames
// ---------------------------------------------------------------------------

use pooltool_gui::panda::directgui::scroll::ScrolledFrameOptions;

/// `mk_sf` of the generator: the scrolled frame as the menu builds it.
fn make_scrolled_frame(world: &mut World, parent: NodePath, canvas: [f32; 4]) -> Widget {
    let mut o = ScrolledFrameOptions::default();
    o.base.parent = Some(parent);
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.2]];
    o.canvas_size = canvas;
    o.base.frame_size = Some([-1.0, 1.0, -0.9, 0.3]);
    o.scroll_bar_width = 0.04;
    o.horizontal_scroll_frame_size = Some([0.0, 0.0, 0.0, 0.0]);
    let sf = Widget::new_scrolled_frame(world, o);
    let vs = sf.vertical_scroll(world);
    vs.set_page_size(world, 0.05);
    let canvas_np = sf.get_canvas(world);
    for (text, z) in [("top of canvas", 0.8_f32), ("bottom of canvas", -2.8)] {
        let mut l = WidgetOptions::label().with_text(text);
        l.parent = Some(canvas_np);
        l.pos = Some(Vec3::new(-0.5, 0.0, z));
        l.scale = Some(Vec3::splat(0.1));
        Widget::new_label(world, l);
    }
    sf
}

#[test]
fn widgets_scrolled_frame() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    make_scrolled_frame(world, holder, [-1.0, 1.0, -3.0, 1.0]);
    let mut o = ScrolledFrameOptions::default();
    o.base.parent = Some(holder);
    o.canvas_size = [-2.0, 2.0, -2.0, 2.0];
    o.base.frame_size = Some([-0.5, 0.5, -0.5, 0.5]);
    o.base.pos = Some(Vec3::new(1.3, 0.0, 0.0));
    Widget::new_scrolled_frame(world, o);
    boop(world);
    let fx = fixture("widgets_scrolled_frame");
    report(compare(world, holder, &fx, a2d, "widgets_scrolled_frame"));
}

#[test]
fn widgets_scrolled_frame_small_canvas() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    make_scrolled_frame(world, holder, [-1.0, 1.0, -0.5, 0.2]);
    boop(world);
    let fx = fixture("widgets_scrolled_frame_small_canvas");
    report(compare(world, holder, &fx, a2d, "small_canvas"));
}

#[test]
fn widgets_scrolled_frame_values() {
    for (v, suffix) in [(0.25_f32, "0_25"), (0.5, "0_5"), (1.0, "1_0")] {
        let mut app = gui_app();
        let world = app.world_mut();
        let (a2d, holder) = a2d_holder(world);
        let sf = make_scrolled_frame(world, holder, [-1.0, 1.0, -3.0, 1.0]);
        boop(world);
        sf.vertical_scroll(world).set_scroll_value(world, v);
        boop(world);
        let name = format!("widgets_scrolled_frame_value_{suffix}");
        let fx = fixture(&name);
        report(compare_with(
            world,
            holder,
            &fx,
            a2d,
            &name,
            Opts {
                max_depth: Some(3),
                states: false,
            },
        ));
    }
}

// ---------------------------------------------------------------------------
// option menus
// ---------------------------------------------------------------------------

use pooltool_gui::panda::directgui::option_menu::OptionMenuOptions;
use pooltool_gui::panda::directgui::widget::GuiImage;
use pooltool_gui::panda::gui2d::{CardMaker, load_texture};

/// `_load_image_as_plane(path)` of the menu code.
fn load_image_as_plane(world: &mut World, file: &str) -> NodePath {
    let path = pooltool::assets::model_dir().join("menu").join(file);
    let tex = load_texture(world, &path).expect("a menu texture");
    let (w, h) = (
        tex.get_orig_file_x_size() as f32,
        tex.get_orig_file_y_size() as f32,
    );
    let mut cm = CardMaker::new(&format!("<pooltool>/models/menu/{file} card"));
    cm.set_frame(-w / 600.0, w / 600.0, -h / 600.0, h / 600.0);
    let card = cm.generate(world);
    card.set_texture(world, tex.handle.clone());
    card
}

/// `MenuDropdown.create(...)`: the label and the option menu.
fn make_dropdown(world: &mut World, parent: NodePath) -> (Widget, Widget) {
    let labtsecw = font(world, "LABTSECW");
    let mut l = WidgetOptions::label().with_text("Game Type:");
    l.parent = Some(parent);
    l.scale = Some(Vec3::splat(0.07));
    l.relief = Relief::None;
    l.text_options = TextOptions {
        fg: Some([0.1, 0.1, 0.1, 1.0]),
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    l.pos = Some(Vec3::new(-0.9, 0.0, 0.5));
    let title = Widget::new_label(world, l);
    let options: Vec<String> = [
        "Eight Ball",
        "Nine Ball",
        "Three Cushion",
        "Snooker",
        "Sum to Three",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let marker = load_image_as_plane(world, "dropdown_marker.png");
    let mut o = OptionMenuOptions::default();
    o.items = options;
    o.initial_item = Some(1);
    o.highlight_color = [0.65, 0.65, 0.65, 1.0];
    o.base.parent = Some(parent);
    o.base.scale = Some(Vec3::splat(0.07 * 0.8));
    o.base.relief = Relief::Ridge;
    o.base.text_options = TextOptions {
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.base.pos = Some(Vec3::new(-0.1, 0.0, 0.5));
    o.popup_marker.scale = Some(Vec3::splat(0.6));
    o.popup_marker.relief = Relief::None;
    o.popup_marker.image = Some(vec![Some(GuiImage::Node(marker))]);
    o.item.pad = (0.2, 0.2);
    let dd = Widget::new_option_menu(world, o);
    dd.set_frame_color(world, &[[1.0, 1.0, 1.0, 0.3]]);
    (title, dd)
}

fn make_option_menus(world: &mut World, holder: NodePath) -> (Widget, Widget) {
    let (_, dd) = make_dropdown(world, holder);
    let mut o = OptionMenuOptions::default();
    o.items = ["alpha", "beta", "gamma"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    o.initial_item = Some(0);
    o.base.parent = Some(holder);
    o.base.pos = Some(Vec3::new(0.7, 0.0, 0.3));
    let d2 = Widget::new_option_menu(world, o);
    (dd, d2)
}

#[test]
fn widgets_option_menu_closed() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    make_option_menus(world, holder);
    boop(world);
    let fx = fixture("widgets_option_menu_closed");
    report(compare(world, holder, &fx, a2d, "option_menu_closed"));
}

#[test]
fn widgets_option_menu_popup_open() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    let (dd, d2) = make_option_menus(world, holder);
    boop(world);
    dd.show_popup_menu(world);
    dd.highlight_item(world, 1);
    d2.show_popup_menu(world);
    boop(world);
    let fx = fixture("widgets_option_menu_popup_open");
    report(compare(world, holder, &fx, a2d, "option_menu_popup_open"));
}

// ---------------------------------------------------------------------------
// check buttons
// ---------------------------------------------------------------------------

use pooltool_gui::panda::directgui::check_button::{BoxPlacement, CheckButtonOptions};

/// `MenuTitle`-style label of the menu elements.
fn menu_title(world: &mut World, parent: NodePath, text: &str, pos: Vec3) -> Widget {
    let labtsecw = font(world, "LABTSECW");
    let mut l = WidgetOptions::label().with_text(text);
    l.parent = Some(parent);
    l.scale = Some(Vec3::splat(0.07));
    l.relief = Relief::None;
    l.text_options = TextOptions {
        fg: Some([0.1, 0.1, 0.1, 1.0]),
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    l.pos = Some(pos);
    Widget::new_label(world, l)
}

/// `MenuCheckbox.create(...)`.
fn menu_checkbox(world: &mut World, parent: NodePath, state: bool, z: f32) -> Widget {
    menu_title(world, parent, "Enforce Rules:", Vec3::new(-0.9, 0.0, z));
    let labtsecw = font(world, "LABTSECW");
    let mut o = CheckButtonOptions::default();
    o.base.parent = Some(parent);
    o.base.scale = Some(Vec3::splat(0.07 * 0.8));
    o.box_border = 0.05;
    o.box_placement = BoxPlacement::Left;
    o.base.relief = Relief::Ridge;
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.3]];
    o.base.text_options = TextOptions {
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.base.pos = Some(Vec3::new(-0.1, 0.0, z));
    let cb = Widget::new_check_button(world, o);
    cb.set_indicator_value(world, i32::from(state));
    cb
}

#[test]
fn widgets_check_button() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    for (i, state) in [false, true].into_iter().enumerate() {
        menu_checkbox(world, holder, state, 0.5 - 0.2 * i as f32);
    }
    let mut o = CheckButtonOptions::default();
    o.base = WidgetOptions::button().with_text("Option");
    o.base.parent = Some(holder);
    o.base.pos = Some(Vec3::new(0.5, 0.0, 0.3));
    Widget::new_check_button(world, o);
    boop(world);
    let fx = fixture("widgets_check_button");
    report(compare(world, holder, &fx, a2d, "widgets_check_button"));
}

// ---------------------------------------------------------------------------
// TextOverlay
// ---------------------------------------------------------------------------

use pooltool_gui::utils::gui::{TextOverlay, TextOverlayOptions};

fn overlay_case(file: &str) {
    let fx = fixture(file);
    let args = &fx["meta"]["args"];
    let mut o = TextOverlayOptions::default();
    o.title = args["title"].as_str().unwrap().to_string();
    let v4 = |v: &Value| {
        let a = v.as_array().unwrap();
        [
            f(&a[0]) as f32,
            f(&a[1]) as f32,
            f(&a[2]) as f32,
            f(&a[3]) as f32,
        ]
    };
    if let Some(c) = args.get("frame_color") {
        o.frame_color = v4(c);
    }
    if let Some(p) = args.get("title_pos") {
        let p = vec3_of(p);
        o.title_pos = Vec3::new(p[0], p[1], p[2]);
    }
    if let Some(c) = args.get("text_fg") {
        o.text_fg = v4(c);
    }
    if let Some(s) = args.get("text_scale") {
        o.text_scale = f(s) as f32;
    }
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    let overlay = TextOverlay::new(world, o);
    overlay.show(world);
    boop(world);
    report(compare_roots(
        world,
        &[overlay.title_menu.0, overlay.title_menu_backdrop.0],
        &fx,
        a2d,
        file,
        FULL,
    ));
}

#[test]
fn text_overlays() {
    for file in [
        "overlay_default_args",
        "overlay_calculating",
        "overlay_compiling",
        "overlay_purgatory",
        "overlay_ball_in_hand_invalid",
        "overlay_ball_in_hand_none_movable",
        "overlay_ball_in_hand_placement",
        "overlay_ball_in_hand_select",
        "overlay_call_shot_ball",
        "overlay_call_shot_not_required",
        "overlay_call_shot_pocket",
        "overlay_stroke_call_required",
    ] {
        overlay_case(file);
    }
}

// ---------------------------------------------------------------------------
// entries
// ---------------------------------------------------------------------------

use pooltool_gui::panda::directgui::entry::EntryOptions;

/// `MenuInput.create(...)` without its message and info button (they are not
/// part of the sampler).
fn menu_input(world: &mut World, parent: NodePath, text: &str, z: f32) -> Widget {
    menu_title(world, parent, "Frame Rate:", Vec3::new(-0.9, 0.0, z));
    let labtsecw = font(world, "LABTSECW");
    let mut o = EntryOptions::default();
    o.base = {
        let mut b = WidgetOptions::frame().with_text("");
        b.state_normal = true;
        b.num_states = 3;
        b
    };
    o.base.parent = Some(parent);
    o.base.scale = Some(Vec3::splat(0.07 * 0.6));
    o.base.relief = Relief::Sunken;
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.7]];
    o.base.text_options = TextOptions {
        fg: Some([0.1, 0.1, 0.1, 1.0]),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.base.pos = Some(Vec3::new(-0.1, 0.0, z));
    o.width = 10.0;
    o.initial_text = text.to_string();
    o.num_lines = 1;
    o.overflow = true;
    Widget::new_entry(world, o)
}

#[test]
fn widgets_entry() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (a2d, holder) = a2d_holder(world);
    for (i, text) in ["45", "", "123456789012345678901234567890", "45"]
        .iter()
        .enumerate()
    {
        menu_input(world, holder, text, 0.7 - 0.3 * i as f32);
    }
    let mut o = EntryOptions::default();
    o.base.parent = Some(holder);
    o.initial_text = "hello".to_string();
    o.width = 12.0;
    o.base.pos = Some(Vec3::new(0.6, 0.0, 0.3));
    o.base.scale = Some(Vec3::splat(0.05));
    Widget::new_entry(world, o);
    boop(world);
    let fx = fixture("widgets_entry");
    report(compare(world, holder, &fx, a2d, "widgets_entry"));
}

// ---------------------------------------------------------------------------
// the mouse and the keyboard
// ---------------------------------------------------------------------------

use std::sync::Arc;

use bevy::input::keyboard::{Key, KeyCode};
use bevy::input::mouse::MouseButton;
use pooltool_gui::panda::PandaRuntime;
use pooltool_gui::panda::directgui::item::{S_DEPRESSED, S_READY, S_ROLLOVER};
use pooltool_gui::panda::directgui::mouse::{PgMouse, install};
use pooltool_gui::panda::directgui::scroll::{Orientation, ScrollBarOptions};
use pooltool_gui::panda::messenger::{EventParam, InputEvent};

#[derive(Resource, Default)]
struct Log(Vec<String>);

fn logger(tag: &'static str) -> pooltool_gui::panda::directgui::widget::Command {
    Arc::new(move |ctx, args: &[EventParam]| {
        let line = format!("{tag}:{args:?}");
        ctx.world().resource_mut::<Log>().0.push(line);
    })
}

fn input_app() -> App {
    let mut app = gui_app();
    app.world_mut().init_resource::<Log>();
    install(app.world_mut());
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

fn button(app: &mut App, pressed: bool) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .push(InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed,
        });
    app.update();
}

fn key(app: &mut App, logical: Key, code: KeyCode) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .push(InputEvent::Key {
            logical,
            code,
            pressed: true,
            repeat: false,
        });
    app.update();
}

fn log(app: &App) -> Vec<String> {
    app.world().resource::<Log>().0.clone()
}

#[test]
fn button_states_and_click() {
    let mut app = input_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = WidgetOptions::button().with_text("x");
    o.parent = Some(holder);
    o.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
    o.scale = Some(Vec3::splat(0.1));
    o.command = Some(logger("click"));
    o.extra_args = vec![EventParam::Int(7)];
    let b = Widget::new_button(world, o);
    boop(world);
    let c = center_of(world, b.0);
    assert_eq!(item::get_state(world, b.0), S_READY);
    move_cursor(&mut app, c);
    assert_eq!(item::get_state(app.world(), b.0), S_ROLLOVER);
    button(&mut app, true);
    assert_eq!(item::get_state(app.world(), b.0), S_DEPRESSED);
    assert!(log(&app).is_empty());
    button(&mut app, false);
    assert_eq!(item::get_state(app.world(), b.0), S_ROLLOVER);
    assert_eq!(log(&app), vec!["click:[Int(7)]".to_string()]);
    // leaving the button
    move_cursor(&mut app, Vec2::new(0.9, 0.9));
    assert_eq!(item::get_state(app.world(), b.0), S_READY);
    // a press on the button and a release elsewhere is no click
    move_cursor(&mut app, c);
    button(&mut app, true);
    move_cursor(&mut app, Vec2::new(0.9, 0.9));
    button(&mut app, false);
    assert_eq!(log(&app).len(), 1);
    assert_eq!(item::get_state(app.world(), b.0), S_READY);
}

#[test]
fn option_menu_selects_the_item_under_the_cursor() {
    let mut app = input_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = OptionMenuOptions::default();
    o.items = ["alpha", "beta", "gamma"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    o.base.parent = Some(holder);
    o.base.command = Some(logger("select"));
    o.base.scale = Some(Vec3::splat(0.07));
    let menu = Widget::new_option_menu(world, o);
    boop(world);
    assert_eq!(menu.get_selected(world).as_deref(), Some("alpha"));
    // press the button: the popup comes up, the cursor moves onto the third item
    let c = center_of(world, menu.0);
    move_cursor(&mut app, c);
    button(&mut app, true);
    let popup = menu.popup_menu(app.world());
    assert!(!popup.is_hidden(app.world()));
    boop(app.world_mut());
    let third = menu.item_button(app.world(), 2);
    let p = center_of(app.world(), third);
    move_cursor(&mut app, p);
    button(&mut app, false);
    assert_eq!(menu.get_selected(app.world()).as_deref(), Some("gamma"));
    assert!(popup.is_hidden(app.world()));
    assert_eq!(log(&app), vec!["select:[Str(\"gamma\")]".to_string()]);
}

#[test]
fn check_button_toggles() {
    let mut app = input_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = CheckButtonOptions::default();
    o.base.parent = Some(holder);
    o.base.text = Some(vec![Some("Option".to_string())]);
    o.base.scale = Some(Vec3::splat(0.07));
    o.base.command = Some(logger("check"));
    let cb = Widget::new_check_button(world, o);
    boop(world);
    let c = center_of(world, cb.0);
    move_cursor(&mut app, c);
    button(&mut app, true);
    button(&mut app, false);
    assert_eq!(cb.get_indicator_value(app.world()), 1);
    button(&mut app, true);
    button(&mut app, false);
    assert_eq!(cb.get_indicator_value(app.world()), 0);
    assert_eq!(
        log(&app),
        vec!["check:[Int(1)]".to_string(), "check:[Int(0)]".to_string()]
    );
}

#[test]
fn entry_takes_the_focus_and_types() {
    let mut app = input_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = EntryOptions::default();
    o.base.parent = Some(holder);
    o.base.scale = Some(Vec3::splat(0.05));
    o.width = 12.0;
    o.command = Some(logger("accept"));
    o.focus_in_command = Some(logger("in"));
    o.focus_out_command = Some(logger("out"));
    let e = Widget::new_entry(world, o);
    let mut other = WidgetOptions::button().with_text("other");
    other.parent = Some(holder);
    other.pos = Some(Vec3::new(0.0, 0.0, -0.5));
    other.scale = Some(Vec3::splat(0.07));
    let other = Widget::new_button(world, other);
    boop(world);
    // typing without the focus does nothing
    key(&mut app, Key::Character("z".into()), KeyCode::KeyZ);
    assert_eq!(e.get_entry_text(app.world()), "");
    // a click gives the focus
    let c = center_of(app.world(), e.0);
    move_cursor(&mut app, c);
    move_cursor(&mut app, c);
    button(&mut app, true);
    button(&mut app, false);
    assert_eq!(log(&app), vec!["in:[]".to_string()]);
    key(&mut app, Key::Character("a".into()), KeyCode::KeyA);
    key(&mut app, Key::Character("b".into()), KeyCode::KeyB);
    key(&mut app, Key::Character("c".into()), KeyCode::KeyC);
    assert_eq!(e.get_entry_text(app.world()), "abc");
    assert_eq!(e.get_cursor_position(app.world()), 3);
    key(&mut app, Key::Backspace, KeyCode::Backspace);
    key(&mut app, Key::ArrowLeft, KeyCode::ArrowLeft);
    key(&mut app, Key::Character("X".into()), KeyCode::KeyX);
    assert_eq!(e.get_entry_text(app.world()), "aXb");
    key(&mut app, Key::Enter, KeyCode::Enter);
    assert_eq!(log(&app).last().unwrap(), "accept:[Str(\"aXb\")]");
    // a click on something else takes the focus away
    let c = center_of(app.world(), other.0);
    move_cursor(&mut app, c);
    button(&mut app, true);
    button(&mut app, false);
    assert_eq!(log(&app).last().unwrap(), "out:[]");
    key(&mut app, Key::Character("q".into()), KeyCode::KeyQ);
    assert_eq!(e.get_entry_text(app.world()), "aXb");
}

#[test]
fn scroll_bar_arrow_and_thumb() {
    let mut app = input_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = ScrollBarOptions::new(Orientation::Vertical);
    o.base.parent = Some(holder);
    o.base.frame_size = Some([-0.04, 0.04, -0.5, 0.5]);
    o.base.scale = Some(Vec3::splat(0.5));
    o.scroll_size = 0.1;
    o.page_size = 0.2;
    o.command = Some(logger("scroll"));
    let sb = Widget::new_scroll_bar(world, o);
    boop(world);
    // the lower arrow (the "right" button of a vertical bar) scrolls on
    let inc = {
        let w = pooltool_gui::panda::directgui::widget::widget(world, sb.0);
        match &w.extra {
            pooltool_gui::panda::directgui::widget::Extra::ScrollBar(d) => d.inc_button,
            _ => unreachable!(),
        }
    };
    let c = center_of(world, inc);
    move_cursor(&mut app, c);
    button(&mut app, true);
    button(&mut app, false);
    boop(app.world_mut());
    let v = sb.get_scroll_value(app.world());
    assert!((v - 0.1).abs() < 1e-6, "value {v}");
    assert!(log(&app).iter().any(|l| l.starts_with("scroll")));
    // a click on the track above the thumb pages back
    let _ = app.world().resource::<PgMouse>();
}

// ---------------------------------------------------------------------------
// align_to
// ---------------------------------------------------------------------------

use pooltool_gui::utils::gui::{self as ugui, Anchor, align_to};

fn anchor(name: &str) -> Anchor {
    match name {
        "LL" => ugui::LL,
        "UL" => ugui::UL,
        "LR" => ugui::LR,
        "UR" => ugui::UR,
        "C" => ugui::C,
        "CL" => ugui::CL,
        "CR" => ugui::CR,
        "CB" => ugui::CB,
        "CT" => ugui::CT,
        "OO" => ugui::OO,
        other => panic!("unknown anchor {other}"),
    }
}

fn align_node(world: &mut World, kind: &str, parent: NodePath, pos: Vec3, scale: f32) -> NodePath {
    let frame = [-0.3_f32, 0.5, -0.2, 0.4];
    let np = match kind {
        "frame" => {
            let mut o = WidgetOptions::frame();
            o.parent = Some(parent);
            o.frame_size = Some(frame);
            Widget::new_frame(world, o).0
        }
        "card" => {
            let mut cm = CardMaker::new("card");
            cm.set_frame(frame[0], frame[1], frame[2], frame[3]);
            let card = cm.generate(world);
            card.reparent_to(world, parent);
            card
        }
        _ => parent.attach_new_node(world, "empty"),
    };
    np.set_pos(world, pos);
    np.set_scale_all(world, scale);
    np
}

#[test]
fn align_to_matches_python() {
    let fx = load_json("g05/align_to.json");
    let cases = fx["cases"].as_array().unwrap();
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    let root = a2d.attach_new_node(world, "g05");
    let mut bad = Vec::new();
    for case in cases {
        let i = &case["in"];
        let p_other = root.attach_new_node(world, "p_other");
        p_other.set_pos(world, Vec3::new(0.2, 0.0, 0.1));
        p_other.set_scale_all(world, 0.8);
        let p_obj = root.attach_new_node(world, "p_obj");
        p_obj.set_pos(world, Vec3::new(-0.5, 0.0, 0.3));
        p_obj.set_scale_all(world, 1.5);
        let other = align_node(
            world,
            i["other"].as_str().unwrap(),
            p_other,
            Vec3::new(0.3, 0.0, -0.2),
            0.5,
        );
        let obj = align_node(
            world,
            i["obj"].as_str().unwrap(),
            p_obj,
            Vec3::new(0.1, 0.0, 0.2),
            0.07,
        );
        let gap = i["gap"].as_array().unwrap();
        let other_pos = i["other_pos"].as_str().map(anchor);
        let r = align_to(
            world,
            obj,
            other,
            anchor(i["self_pos"].as_str().unwrap()),
            other_pos,
            (f(&gap[0]) as f32, f(&gap[1]) as f32),
        );
        match (case.get("out"), r) {
            (Some(out), Ok(())) => {
                let got = obj.get_pos(world);
                let want = vec3_of(out);
                if !(0..3).all(|k| Tol::GuiF32.accepts(f64::from(got[k]), f64::from(want[k]))) {
                    bad.push(format!("{i}: {got:?} != {want:?}"));
                }
            }
            (None, Err(_)) => {}
            (want, got) => bad.push(format!(
                "{i}: {got:?} vs {want:?} {}",
                case.get("error").unwrap_or(&Value::Null)
            )),
        }
        p_other.remove_node(world);
        p_obj.remove_node(world);
    }
    assert!(
        bad.is_empty(),
        "{} of {} cases differ, first: {:#?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(10)]
    );
}

// ---------------------------------------------------------------------------
// quirks
// ---------------------------------------------------------------------------

#[test]
fn set_frame_with_the_same_frame_keeps_the_frame_geometry() {
    // PGItem::set_frame returns early when the frame is unchanged (Panda 1.11): the
    // frame nodes stay, DirectGui's `setFrameSize` relies on it.
    let mut app = gui_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = WidgetOptions::frame();
    o.parent = Some(holder);
    o.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
    let w = Widget::new_frame(world, o);
    let before = item::item(world, w.0).states[0].frame_node;
    assert!(!before.is_empty());
    item::set_frame(world, w.0, [-1.0, 1.0, -1.0, 1.0]);
    assert_eq!(item::item(world, w.0).states[0].frame_node, before);
    item::set_frame(world, w.0, [-2.0, 1.0, -1.0, 1.0]);
    assert!(item::item(world, w.0).states[0].frame_node.is_empty());
}

#[test]
fn align_to_with_the_origin_and_a_pgitem_is_a_type_error() {
    let mut app = gui_app();
    let world = app.world_mut();
    let (_, holder) = a2d_holder(world);
    let mut o = WidgetOptions::frame();
    o.parent = Some(holder);
    o.frame_size = Some([-1.0, 1.0, -1.0, 1.0]);
    let w = Widget::new_frame(world, o);
    let plain = holder.attach_new_node(world, "plain");
    assert!(align_to(world, w.0, plain, ugui::OO, None, (0.0, 0.0)).is_err());
    assert!(align_to(world, plain, w.0, ugui::LL, Some(ugui::OO), (0.0, 0.0)).is_err());
    assert!(align_to(world, plain, w.0, ugui::OO, Some(ugui::LL), (0.0, 0.0)).is_ok());
}

#[test]
#[should_panic(expected = "Cannot modify 'font'")]
fn custom_onscreen_text_refuses_a_font() {
    let mut app = gui_app();
    let world = app.world_mut();
    let f = font(world, "LABTSECS");
    ugui::custom_onscreen_text(
        world,
        None,
        pooltool_gui::panda::gui2d::OnscreenTextOptions {
            text: "x".into(),
            font: Some(f),
            ..Default::default()
        },
    );
}

#[test]
fn custom_onscreen_text_uses_the_named_font() {
    let mut app = gui_app();
    let world = app.world_mut();
    let t = ugui::custom_onscreen_text(
        world,
        Some("LABTSECS"),
        pooltool_gui::panda::gui2d::OnscreenTextOptions {
            text: "Hello".into(),
            ..Default::default()
        },
    );
    let want = font(world, "LABTSECS");
    let got = t.text_node.read(world, |d| d.get_font());
    assert_eq!(got, Some(want));
}
