//! Package G02: text, fonts, the 2D layer and the frame-rate meter.
//!
//! Replays `fixtures/gui/g02/*.json` (written by `oracle/gen_g02.py` from Panda3D
//! itself) and `fixtures/gui/layout/text_*.json` (package O01) on
//! `pooltool_gui::panda::text`. The layout tests need no window and no GPU.

use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::panda::text::assembler::{self, Alignment, TextProps};
use pooltool_gui::panda::text::font::DynamicTextFont;

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn font_path(file: &str) -> std::path::PathBuf {
    pooltool::assets::font_dir().join(file)
}

/// The four fonts of the fixtures: `(fixture name, font file or None for the default font, pixels per unit)`.
const FONTS: [(&str, Option<&str>, f32); 5] = [
    ("HackNerdFontMono-Regular", Some("HackNerdFontMono-Regular.ttf"), 40.0),
    ("LABTSECS", Some("LABTSECS.ttf"), 40.0),
    ("LABTSECW", Some("LABTSECW.ttf"), 90.0),
    ("LABTSECW_40", Some("LABTSECW.ttf"), 40.0),
    ("default_font", None, 40.0),
];

fn load_font(name: &str) -> DynamicTextFont {
    let (_, file, ppu) = FONTS.iter().find(|(n, _, _)| *n == name).expect("known font");
    let mut font = match file {
        Some(file) => DynamicTextFont::load(&font_path(file)).expect("font file"),
        None => pooltool_gui::panda::text::default_text_font(),
    };
    if font.get_pixels_per_unit() != *ppu {
        assert!(font.set_pixels_per_unit(*ppu));
    }
    font
}

fn width_units(font: &mut DynamicTextFont, text: &str, unit: f64) -> i64 {
    let a = assembler::assemble(font, text, &TextProps::default());
    (f64::from(a.lr[0] - a.ul[0]) * unit).round() as i64
}

fn glyph_fixture(name: &str) -> Value {
    load_json(&format!("gui/g02/glyphs_{name}.json"))
}

#[test]
fn glyph_advances_match_panda() {
    for (name, _, _) in FONTS {
        let mut font = load_font(name);
        let fx = glyph_fixture(name);
        let meta = &fx["meta"];
        assert!(
            Tol::GuiF32.accepts(f64::from(font.get_line_height()), f(&meta["line_height"])),
            "{name}: line height {} != {}",
            font.get_line_height(),
            f(&meta["line_height"])
        );
        assert!(
            Tol::GuiF32.accepts(f64::from(font.get_space_advance()), f(&meta["space_advance"])),
            "{name}: space advance {} != {}",
            font.get_space_advance(),
            f(&meta["space_advance"])
        );
        let mut bad = Vec::new();
        for g in fx["glyphs"].as_array().unwrap() {
            let code = g["code"].as_u64().unwrap() as u32;
            let c = char::from_u32(code).unwrap();
            let unit = f(&meta["units_per_text_unit"]);
            let units = width_units(&mut font, &c.to_string(), unit);
            if units != g["units"].as_i64().unwrap() {
                bad.push(format!("{code}: hb {units} != {}", g["units"]));
            }
            let calc = f64::from(assembler::calc_width(&mut font, &TextProps::default(), c));
            if !Tol::GuiF32.accepts(calc, f(&g["calc_width"])) {
                bad.push(format!("{code}: calc_width {calc} != {}", g["calc_width"]));
            }
        }
        assert!(bad.is_empty(), "{name}: {} advance mismatches, first: {:?}", bad.len(), &bad[..bad.len().min(8)]);
    }
}

#[test]
fn glyph_quads_match_panda() {
    for (name, _, _) in FONTS {
        let mut font = load_font(name);
        let fx = glyph_fixture(name);
        let mut bad = Vec::new();
        for g in fx["glyphs"].as_array().unwrap() {
            let code = g["code"].as_u64().unwrap() as u32;
            let c = char::from_u32(code).unwrap();
            let a = assembler::assemble(&mut font, &c.to_string(), &TextProps::default());
            let quad = a.placed.first().and_then(|p| p.glyph.quad);
            match (&g["quad"], quad) {
                (Value::Null, None) => {}
                (Value::Array(want), Some(q)) => {
                    for i in 0..4 {
                        if !Tol::GuiF32.accepts(f64::from(q.dimensions[i]), f(&want[i])) {
                            bad.push(format!("{code}: quad {:?} != {want:?}", q.dimensions));
                            break;
                        }
                    }
                }
                (want, got) => bad.push(format!("{code}: quad {got:?} != {want}")),
            }
        }
        assert!(bad.is_empty(), "{name}: {} quad mismatches, first: {:?}", bad.len(), &bad[..bad.len().min(8)]);
    }
}

#[test]
fn kerning_matches_panda() {
    for (name, _, _) in FONTS {
        let mut font = load_font(name);
        let fx = load_json(&format!("gui/g02/kerning_{name}.json"));
        let unit = f(&fx["meta"]["units_per_text_unit"]);
        let glyphs = glyph_fixture(name);
        let codes: Vec<u32> = glyphs["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["code"].as_u64().unwrap() as u32)
            .collect();
        let mut want = std::collections::HashMap::new();
        for p in fx["pairs"].as_array().unwrap() {
            let p = p.as_array().unwrap();
            want.insert((p[0].as_u64().unwrap() as u32, p[1].as_u64().unwrap() as u32), p[2].as_i64().unwrap());
        }
        let mut single = std::collections::HashMap::new();
        for &c in &codes {
            let s = char::from_u32(c).unwrap().to_string();
            single.insert(c, width_units(&mut font, &s, unit));
        }
        let mut bad = Vec::new();
        let mut checked = 0;
        for &a in &codes {
            for &b in &codes {
                if b == 32 {
                    continue; // a trailing space is dropped
                }
                let text: String = [char::from_u32(a).unwrap(), char::from_u32(b).unwrap()].iter().collect();
                let got = width_units(&mut font, &text, unit) - single[&a] - single[&b];
                let expected = want.get(&(a, b)).copied().unwrap_or(0);
                checked += 1;
                if got != expected {
                    bad.push(format!("({a},{b}): {got} != {expected}"));
                }
            }
        }
        assert!(bad.is_empty(), "{name}: {} of {checked} pairs differ, first: {:?}", bad.len(), &bad[..bad.len().min(10)]);
    }
}

#[allow(dead_code)]
fn default_props(align: Alignment) -> TextProps {
    TextProps {
        align,
        ..TextProps::default()
    }
}

// ---------------------------------------------------------------------------
// whole strings: the text tables of fixtures/gui/layout (package O01)
// ---------------------------------------------------------------------------

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::gui2d::{OnscreenText, OnscreenTextOptions};
use pooltool_gui::panda::text::{FontId, FontPool, TextNode};
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};

/// A headless app with the Panda runtime and the asset stores the 2D layer fills.
fn gui_app() -> App {
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default(), PandaRuntimePlugin));
    app.init_asset::<Mesh>().init_asset::<Image>().init_asset::<StandardMaterial>();
    app.init_resource::<FontPool>();
    app
}

fn align_of(name: &str) -> Alignment {
    match name {
        "left" => Alignment::Left,
        "right" => Alignment::Right,
        "center" => Alignment::Center,
        other => panic!("unknown alignment {other}"),
    }
}

/// The font of a text fixture the way pooltool loads it: from the font pool, with the
/// menu's `setPixelsPerUnit(90)` for LABTSECW while it has no pages.
fn fixture_font(world: &mut World, name: &str) -> FontId {
    match name {
        "default_font" => TextNode::get_default_font(world),
        other => {
            let font = pooltool_gui::fonts::load_font(world, Some(other)).expect("a known font");
            if other == "LABTSECW" {
                let mut pool = world.resource_mut::<FontPool>();
                if pool.get(font).get_num_pages() == 0 {
                    assert!(pool.get_mut(font).set_pixels_per_unit(90.0));
                }
            }
            font
        }
    }
}

fn close(got: f32, want: &Value) -> bool {
    Tol::GuiF32.accepts(f64::from(got), f(want))
}

fn text_cases_for(font_name: &str) {
    let mut app = gui_app();
    let world = app.world_mut();
    let font = fixture_font(world, font_name);
    let fx = load_json(&format!("gui/layout/text_{font_name}.json"));
    let a2d = world.resource::<Global>().aspect2d;
    let root = a2d.attach_new_node(world, "text_samples");
    let mut bad: Vec<String> = Vec::new();
    let cases = fx["cases"].as_array().unwrap();
    for case in cases {
        let input = &case["in"];
        let text = input["text"].as_str().unwrap();
        let scale = f(&input["scale"]) as f32;
        let opts = OnscreenTextOptions {
            text: text.to_string(),
            font: Some(font),
            scale: Some((scale, scale)),
            align: Some(align_of(input["align"].as_str().unwrap())),
            parent: Some(root),
            fg: Some([1.0; 4]),
            ..Default::default()
        };
        let t = OnscreenText::new(world, opts);
        let out = &case["out"];
        let label = format!("{text:?} scale {scale} {}", input["align"]);
        // extents (not recorded for the empty text)
        if let Some(left) = out.get("left") {
            let (l, r, b, tp, rows) =
                t.text_node.read(world, |d| (d.get_left(), d.get_right(), d.get_bottom(), d.get_top(), d.get_num_rows()));
            for (name, got, want) in [("left", l, left), ("right", r, &out["right"]), ("bottom", b, &out["bottom"]), ("top", tp, &out["top"])] {
                if !close(got, want) {
                    bad.push(format!("{label}: {name} {got} != {want}"));
                }
            }
            let want_rows = out.get("num_rows").map(|v| v.as_u64().unwrap() as usize).unwrap_or(1);
            if rows != want_rows {
                bad.push(format!("{label}: rows {rows} != {want_rows}"));
            }
        }
        let first = text.split('\n').next().unwrap();
        let calc = if first.is_empty() { 0.0 } else { t.text_node.calc_width(world, first) };
        if !close(calc, &out["calc_width"]) {
            bad.push(format!("{label}: calc_width {calc} != {}", out["calc_width"]));
        }
        // tight bounds in aspect2d
        let got = t.np.get_tight_bounds(world);
        match (&out["bounds"], got) {
            (Value::Null, None) => {}
            (Value::Array(want), Some((min, max))) => {
                let lo = want[0].as_array().unwrap();
                let hi = want[1].as_array().unwrap();
                for (i, (g, w)) in min.to_array().iter().zip(lo).chain(max.to_array().iter().zip(hi)).enumerate() {
                    if !close(*g, w) {
                        bad.push(format!("{label}: bounds component {i}: {min:?} {max:?} != {want:?}"));
                        break;
                    }
                }
            }
            (want, got) => bad.push(format!("{label}: bounds {got:?} != {want}")),
        }
        t.destroy(world);
    }
    assert!(
        bad.is_empty(),
        "{font_name}: {} mismatches in {} cases, first: {:#?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(12)]
    );
}

#[test]
fn text_layout_hack() {
    text_cases_for("HackNerdFontMono-Regular");
}

#[test]
fn text_layout_labtsecs() {
    text_cases_for("LABTSECS");
}

#[test]
fn text_layout_labtsecw() {
    text_cases_for("LABTSECW");
}

#[test]
fn text_layout_default_font() {
    text_cases_for("default_font");
}

#[allow(dead_code)]
fn unused(_: NodePath) {}

// ---------------------------------------------------------------------------
// the geometry of OnscreenText cases (fixtures/gui/g02/geoms.json)
// ---------------------------------------------------------------------------

use pooltool_gui::panda::gui2d::{DrawBatch, DrawGeometry, TextStyle};

fn array4(v: &Value) -> [f32; 4] {
    let a = v.as_array().expect("four numbers");
    [f(&a[0]) as f32, f(&a[1]) as f32, f(&a[2]) as f32, f(&a[3]) as f32]
}

/// `OnscreenText(**kw)` of one case of `geoms.json`.
fn options_of(world: &mut World, case: &Value, root: NodePath) -> OnscreenTextOptions {
    let input = &case["in"];
    let font_name = case["font"].as_str().unwrap();
    // a font of its own per case: the fixture's glyphs are slotted in first-use order
    let font = world.resource_mut::<FontPool>().add_font(load_font(font_name));
    let mut o = OnscreenTextOptions {
        text: input["text"].as_str().unwrap().to_string(),
        font: Some(font),
        parent: Some(root),
        ..Default::default()
    };
    if let Some(s) = input.get("scale") {
        o.scale = Some(match s {
            Value::Array(a) => (f(&a[0]) as f32, f(&a[1]) as f32),
            n => (f(n) as f32, f(n) as f32),
        });
    }
    if input.get("style").is_some() {
        o.style = TextStyle::Plain;
    }
    for (key, slot) in [("fg", &mut o.fg), ("bg", &mut o.bg), ("shadow", &mut o.shadow), ("frame", &mut o.frame)] {
        if let Some(c) = input.get(key) {
            *slot = Some(array4(c));
        }
    }
    if let Some(p) = input.get("pos") {
        o.pos = (f(&p[0]) as f32, f(&p[1]) as f32);
    }
    if let Some(p) = input.get("shadowOffset") {
        o.shadow_offset = (f(&p[0]) as f32, f(&p[1]) as f32);
    }
    if let Some(r) = input.get("roll") {
        o.roll = f(r) as f32;
    }
    if let Some(a) = input.get("align") {
        o.align = Some(match a.as_u64().unwrap() {
            0 => Alignment::Left,
            1 => Alignment::Right,
            _ => Alignment::Center,
        });
    }
    if let Some(w) = input.get("wordwrap") {
        o.wordwrap = Some(f(w) as f32);
    }
    o
}

/// The vertex positions of a batch (x scaled by the root's 0.625) and colors.
fn batch_vertices(b: &DrawBatch) -> Vec<([f32; 3], [f32; 4])> {
    match &b.geometry {
        DrawGeometry::Triangles { vertices, .. } => vertices.iter().map(|v| (v.pos, v.color)).collect(),
        DrawGeometry::Lines { strips, color, .. } => strips
            .iter()
            .flat_map(|s| {
                // a closed strip repeats its first point
                let n = if s.len() > 1 && s.first() == s.last() { s.len() - 1 } else { s.len() };
                s[..n].iter().map(|p| (*p, *color))
            })
            .collect(),
    }
}

fn color_close(got: [f32; 4], want: [f32; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 1.0 / 255.0 + 1e-6)
}

#[test]
fn onscreen_text_geometry_matches_panda() {
    let fx = load_json("gui/g02/geoms.json");
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    let root = a2d.attach_new_node(world, "root");
    root.set_scale(world, Vec3::new(0.625, 1.0, 1.0));
    let mut bad: Vec<String> = Vec::new();
    for case in fx["cases"].as_array().unwrap() {
        let label = case["label"].as_str().unwrap().to_string();
        let opts = options_of(world, case, root);
        let t = OnscreenText::new(world, opts);
        let ex = &case["extents"];
        let (l, r, b, tp, rows) =
            t.text_node.read(world, |d| (d.get_left(), d.get_right(), d.get_bottom(), d.get_top(), d.get_num_rows()));
        for (name, got, want) in [("left", l, &ex["left"]), ("right", r, &ex["right"]), ("bottom", b, &ex["bottom"]), ("top", tp, &ex["top"])] {
            if !close(got, want) {
                bad.push(format!("{label}: {name} {got} != {want}"));
            }
        }
        if rows as u64 != ex["rows"].as_u64().unwrap() {
            bad.push(format!("{label}: rows {rows} != {}", ex["rows"]));
        }
        if let Some(c) = case.get("card_actual") {
            let got = t.text_node.read(world, |d| d.get_card_actual());
            if !got.iter().zip(c.as_array().unwrap()).all(|(g, w)| close(*g, w)) {
                bad.push(format!("{label}: card_actual {got:?} != {c}"));
            }
        }
        if let Some(c) = case.get("frame_actual") {
            let got = t.text_node.read(world, |d| d.get_frame_actual());
            if !got.iter().zip(c.as_array().unwrap()).all(|(g, w)| close(*g, w)) {
                bad.push(format!("{label}: frame_actual {got:?} != {c}"));
            }
        }
        match (&case["bounds"], pooltool_gui::panda::gui2d::get_tight_bounds(world, t.np)) {
            (Value::Null, None) => {}
            (Value::Array(want), Some((min, max))) => {
                let flat: Vec<f32> = min.to_array().into_iter().chain(max.to_array()).collect();
                let want_flat: Vec<&Value> = want.iter().flat_map(|v| v.as_array().unwrap().iter()).collect();
                if !flat.iter().zip(want_flat).all(|(g, w)| close(*g, w)) {
                    bad.push(format!("{label}: bounds {min:?} {max:?} != {want:?}"));
                }
            }
            (want, got) => bad.push(format!("{label}: bounds {got:?} != {want}")),
        }

        // geometry, geom by geom (Panda draws the opaque ones first: frame after text in the
        // fixture, before it in the batches, so geoms are matched by kind)
        let batches = t.text_node.read(world, |d| d.batches());
        let geoms = case["geoms"].as_array().unwrap();
        if batches.len() != geoms.len() {
            bad.push(format!("{label}: {} batches != {} geoms", batches.len(), geoms.len()));
            t.destroy(world);
            continue;
        }
        for geom in geoms {
            let is_lines = geom["primitives"][0]["type"] == "GeomLinestrips";
            let has_texture = geom["has_texture"].as_bool().unwrap();
            let batch = batches
                .iter()
                .find(|b| match &b.geometry {
                    DrawGeometry::Lines { .. } => is_lines,
                    DrawGeometry::Triangles { .. } => !is_lines && (b.name == "text") == has_texture,
                })
                .unwrap_or_else(|| panic!("{label}: no batch for {geom}"));
            let verts = batch_vertices(batch);
            let want = geom["vertices"].as_array().unwrap();
            if verts.len() != want.len() {
                bad.push(format!("{label}/{}: {} vertices != {}", batch.name, verts.len(), want.len()));
                continue;
            }
            let flat = geom["flat_color"].as_array().map(|_| array4(&geom["flat_color"]));
            for (i, ((p, c), w)) in verts.iter().zip(want).enumerate() {
                let wp = w["p"].as_array().unwrap();
                                let got = *p;
                if !(0..3).all(|k| close(got[k], &wp[k])) {
                    bad.push(format!("{label}/{} vertex {i}: {got:?} != {wp:?}", batch.name));
                    break;
                }
                let want_color = match (&w.get("color"), flat) {
                    (Some(c), _) => Some(array4(c)),
                    (None, Some(f)) => Some(f),
                    _ => None,
                };
                if let (Some(wc), true) = (want_color, batch.vertex_colors || matches!(batch.geometry, DrawGeometry::Lines { .. })) {
                    if !color_close(*c, wc) {
                        bad.push(format!("{label}/{} vertex {i}: color {c:?} != {wc:?}", batch.name));
                        break;
                    }
                }
            }
            if let DrawGeometry::Triangles { vertices, .. } = &batch.geometry {
                for (i, (v, w)) in vertices.iter().zip(want).enumerate() {
                    if let Some(uv) = w.get("uv")
                        && !(0..2).all(|k| close(v.uv[k], &uv[k]))
                    {
                        bad.push(format!("{label}/{} vertex {i}: uv {:?} != {uv}", batch.name, v.uv));
                        break;
                    }
                }
            }
            let alpha = geom["transparency"].as_u64().unwrap() == 1;
            if batch.alpha != alpha {
                bad.push(format!("{label}/{}: alpha {} != {alpha}", batch.name, batch.alpha));
            }
        }
        t.destroy(world);
    }
    assert!(bad.is_empty(), "{} mismatches, first: {:#?}", bad.len(), &bad[..bad.len().min(15)]);
}

// ---------------------------------------------------------------------------
// the frame-rate meter (fixtures/gui/g02/frame_rate_meter.json)
// ---------------------------------------------------------------------------

use pooltool_gui::panda::frame_rate_meter::{self, FrameRateMeter};

#[test]
fn frame_rate_meter_matches_panda() {
    let fx = load_json("gui/g02/frame_rate_meter.json");
    let meta = &fx["meta"];
    let cfg = &meta["config"];
    assert_eq!(frame_rate_meter::UPDATE_INTERVAL, f(&cfg["frame-rate-meter-update-interval"]));
    assert_eq!(frame_rate_meter::SCALE, f(&cfg["frame-rate-meter-scale"]) as f32);
    assert_eq!(frame_rate_meter::SIDE_MARGINS, f(&cfg["frame-rate-meter-side-margins"]) as f32);
    assert_eq!(i64::from(frame_rate_meter::LAYER_SORT), cfg["frame-rate-meter-layer-sort"].as_i64().unwrap());
    assert_eq!(cfg["frame-rate-meter-text-pattern"], "%0.1f fps");
    assert_eq!(FrameRateMeter::text_for(45.0), "45.0 fps");
    assert_eq!(FrameRateMeter::text_for(59.94), "59.9 fps");

    let mut app = gui_app();
    let world = app.world_mut();
    frame_rate_meter::set_frame_rate_meter(world, true);
    let meter = world.remove_resource::<FrameRateMeter>().expect("the meter exists");
    // the initial text, the transform, the card, the alignment, the color, the font
    assert_eq!(meter.text_node.get_text(world), meta["initial_text"].as_str().unwrap());
    let (m, align, card, color, has_card) = meter.text_node.read(world, |d| {
        (d.get_transform(), d.props.align, d.get_card_color(), d.get_text_color(), d.has_card())
    });
    let want = meta["transform"].as_array().unwrap();
    for (r, row) in want.iter().enumerate() {
        for (c, v) in row.as_array().unwrap().iter().enumerate() {
            // Panda's matrix has the translation in row 3; glam's columns are Panda's rows
            assert!(close(m.col(r)[c], v), "transform [{r}][{c}]: {} != {v}", m.col(r)[c]);
        }
    }
    assert_eq!(align, Alignment::Right);
    assert_eq!(meta["align"].as_u64(), Some(1));
    assert_eq!(card, array4(&meta["card_color"]));
    assert_eq!(color, array4(&meta["text_color"]));
    assert_eq!(has_card, meta["has_card"].as_bool().unwrap());
    let font = meter.text_node.get_font(world);
    assert_eq!(world.resource::<FontPool>().get(font).get_name(), meta["font"].as_str().unwrap());
    assert!(close(world.resource::<FontPool>().get(font).get_line_height(), &meta["line_height"]));

    let mut bad = Vec::new();
    for case in fx["cases"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        meter.text_node.set_text(world, text);
        let (l, r, b, t, card) =
            meter.text_node.read(world, |d| (d.get_left(), d.get_right(), d.get_bottom(), d.get_top(), d.get_card_actual()));
        for (name, got, want) in [("left", l, &case["left"]), ("right", r, &case["right"]), ("bottom", b, &case["bottom"]), ("top", t, &case["top"])] {
            if !close(got, want) {
                bad.push(format!("{text}: {name} {got} != {want}"));
            }
        }
        if !card.iter().zip(case["card_actual"].as_array().unwrap()).all(|(g, w)| close(*g, w)) {
            bad.push(format!("{text}: card {card:?} != {}", case["card_actual"]));
        }
        let np = meter.text_node.node_path();
        match (&case["geom_bounds"], pooltool_gui::panda::gui2d::get_tight_bounds(world, np)) {
            (Value::Array(want), Some((min, max))) => {
                let flat: Vec<f32> = min.to_array().into_iter().chain(max.to_array()).collect();
                let want_flat: Vec<&Value> = want.iter().flat_map(|v| v.as_array().unwrap().iter()).collect();
                if !flat.iter().zip(want_flat).all(|(g, w)| close(*g, w)) {
                    bad.push(format!("{text}: bounds {min:?} {max:?} != {want:?}"));
                }
            }
            (want, got) => bad.push(format!("{text}: bounds {got:?} != {want}")),
        }
    }
    assert!(bad.is_empty(), "{} mismatches: {:#?}", bad.len(), &bad[..bad.len().min(10)]);
    world.insert_resource(meter);
}

#[test]
fn frame_rate_meter_updates_every_interval_and_goes_away() {
    let mut app = gui_app();
    let world = app.world_mut();
    world.resource_mut::<pooltool_gui::panda::PandaRuntime>().task_mgr.clock_mut().set_real_time(0.0);
    frame_rate_meter::set_frame_rate_meter(world, true);
    assert_eq!(world.resource::<FrameRateMeter>().text_node.get_text(world), "0.0 fps");
    // placed at the upper right corner with the window's aspect
    let root = world.resource::<FrameRateMeter>().root;
    let (w, h) = world.resource::<Global>().win.size();
    assert_eq!(root.get_pos(world), Vec3::new(1.0, 0.0, 1.0));
    assert!(close(root.get_scale(world).x, &Value::from(f64::from(h) / f64::from(w))));
    // a second call does not make a second meter
    frame_rate_meter::set_frame_rate_meter(world, true);
    frame_rate_meter::set_frame_rate_meter(world, false);
    assert!(!world.contains_resource::<FrameRateMeter>());
    assert!(world.get_entity(root.entity().unwrap()).is_err(), "the meter's nodes are removed with it");
}

#[test]
fn frame_rate_meter_text_follows_the_clock_every_one_and_a_half_seconds() {
    let mut app = gui_app();
    let world = app.world_mut();
    let tick = |world: &mut World, t: f64| {
        let mut rt = world.resource_mut::<pooltool_gui::panda::PandaRuntime>();
        rt.task_mgr.clock_mut().set_real_time(t);
        rt.task_mgr.clock_mut().tick();
    };
    tick(world, 0.0);
    frame_rate_meter::set_frame_rate_meter(world, true);
    let text = |world: &mut World| world.resource::<FrameRateMeter>().text_node.get_text(world);
    assert_eq!(text(world), "0.0 fps");
    for t in [0.5, 1.0] {
        tick(world, t);
        frame_rate_meter::update_frame_rate_meter(world);
    }
    assert_eq!(text(world), "0.0 fps", "no update before 1.5 s have passed");
    tick(world, 1.6);
    frame_rate_meter::update_frame_rate_meter(world);
    assert_eq!(text(world), "1.9 fps");
    tick(world, 1.7);
    frame_rate_meter::update_frame_rate_meter(world);
    assert_eq!(text(world), "1.9 fps", "the next update is 1.5 s later");
}

// ---------------------------------------------------------------------------
// word wrap and shadow: fixtures/gui/layout/text_<font>_wrap_shadow.json (package O01)
// ---------------------------------------------------------------------------

fn wrap_shadow_cases_for(font_name: &str) {
    let mut app = gui_app();
    let world = app.world_mut();
    let font = fixture_font(world, font_name);
    let fx = load_json(&format!("gui/layout/text_{font_name}_wrap_shadow.json"));
    let a2d = world.resource::<Global>().aspect2d;
    let root = a2d.attach_new_node(world, "wrap_samples");
    let mut bad: Vec<String> = Vec::new();
    let cases = fx["cases"].as_array().unwrap();
    for case in cases {
        let input = &case["in"];
        let out = &case["out"];
        let text = input["text"].as_str().unwrap();
        let mut o = OnscreenTextOptions {
            text: text.to_string(),
            font: Some(font),
            parent: Some(root),
            fg: Some([1.0; 4]),
            ..Default::default()
        };
        if let Some(a) = input.get("align") {
            o.align = Some(align_of(a.as_str().unwrap()));
        }
        if let Some(w) = input.get("wordwrap") {
            o.wordwrap = Some(f(w) as f32);
        }
        if let Some(s) = input.get("shadow") {
            o.shadow = Some(array4(s));
            // the HUD's "Points" text: the fixture's transform holds its position
            o.pos = (-0.33, 0.36);
        }
        if let Some(s) = input.get("scale") {
            o.scale = Some((f(s) as f32, f(s) as f32));
        }
        let t = OnscreenText::new(world, o);
        let label = format!("{text:?} {input}");
        let block = out.get("text").unwrap_or(out);
        let (l, r, b, tp, rows) =
            t.text_node.read(world, |d| (d.get_left(), d.get_right(), d.get_bottom(), d.get_top(), d.get_num_rows()));
        for (name, got) in [("left", l), ("right", r), ("bottom", b), ("top", tp)] {
            if !close(got, &block[name]) {
                bad.push(format!("{label}: {name} {got} != {}", block[name]));
            }
        }
        if rows as u64 != block["num_rows"].as_u64().unwrap() {
            bad.push(format!("{label}: rows {rows} != {}", block["num_rows"]));
        }
        if out.get("text").is_some() {
            // the TextNode's own state and the tight bounds in aspect2d
            let t_out = &out["text"];
            let (align, color, m, shadow, shadow_color, text_now) = t.text_node.read(world, |d| {
                (d.props.align, d.get_text_color(), d.get_transform(), d.get_shadow(), d.get_shadow_color(), d.get_text().to_string())
            });
            if text_now != t_out["text"].as_str().unwrap() {
                bad.push(format!("{label}: text {text_now:?}"));
            }
            if t_out["align"].as_u64() != Some(2) || align != Alignment::Center {
                bad.push(format!("{label}: align {align:?}"));
            }
            if color != array4(&t_out["text_color"]) {
                bad.push(format!("{label}: text color {color:?}"));
            }
            for (r, row) in t_out["transform"].as_array().unwrap().iter().enumerate() {
                for (c, v) in row.as_array().unwrap().iter().enumerate() {
                    if !close(m.col(r)[c], v) {
                        bad.push(format!("{label}: transform [{r}][{c}] {} != {v}", m.col(r)[c]));
                    }
                }
            }
            let want_shadow = t_out["shadow"].as_array().unwrap();
            match shadow {
                Some(s) if close(s[0], &want_shadow[0]) && close(s[1], &want_shadow[1]) => {}
                other => bad.push(format!("{label}: shadow {other:?} != {want_shadow:?}")),
            }
            if shadow_color != array4(&t_out["shadow_color"]) {
                bad.push(format!("{label}: shadow color {shadow_color:?}"));
            }
            match (&out["bounds"], t.np.get_tight_bounds(world)) {
                (Value::Array(want), Some((min, max))) => {
                    let flat: Vec<f32> = min.to_array().into_iter().chain(max.to_array()).collect();
                    let want_flat: Vec<&Value> = want.iter().flat_map(|v| v.as_array().unwrap().iter()).collect();
                    if !flat.iter().zip(want_flat).all(|(g, w)| close(*g, w)) {
                        bad.push(format!("{label}: bounds {min:?} {max:?} != {want:?}"));
                    }
                }
                (want, got) => bad.push(format!("{label}: bounds {got:?} != {want}")),
            }
        }
        t.destroy(world);
    }
    assert!(bad.is_empty(), "{font_name}: {} mismatches in {} cases, first: {:#?}", bad.len(), cases.len(), &bad[..bad.len().min(12)]);
}

#[test]
fn wrap_and_shadow_hack() {
    wrap_shadow_cases_for("HackNerdFontMono-Regular");
}

#[test]
fn wrap_and_shadow_labtsecs() {
    wrap_shadow_cases_for("LABTSECS");
}

#[test]
fn wrap_and_shadow_labtsecw() {
    wrap_shadow_cases_for("LABTSECW");
}

#[test]
fn wrap_and_shadow_default_font() {
    wrap_shadow_cases_for("default_font");
}
