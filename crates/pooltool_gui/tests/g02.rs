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
    (
        "HackNerdFontMono-Regular",
        Some("HackNerdFontMono-Regular.ttf"),
        40.0,
    ),
    ("LABTSECS", Some("LABTSECS.ttf"), 40.0),
    ("LABTSECW", Some("LABTSECW.ttf"), 90.0),
    ("LABTSECW_40", Some("LABTSECW.ttf"), 40.0),
    ("default_font", None, 40.0),
];

fn load_font(name: &str) -> DynamicTextFont {
    let (_, file, ppu) = FONTS
        .iter()
        .find(|(n, _, _)| *n == name)
        .expect("known font");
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
            Tol::GuiF32.accepts(
                f64::from(font.get_space_advance()),
                f(&meta["space_advance"])
            ),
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
        assert!(
            bad.is_empty(),
            "{name}: {} advance mismatches, first: {:?}",
            bad.len(),
            &bad[..bad.len().min(8)]
        );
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
        assert!(
            bad.is_empty(),
            "{name}: {} quad mismatches, first: {:?}",
            bad.len(),
            &bad[..bad.len().min(8)]
        );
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
            want.insert(
                (p[0].as_u64().unwrap() as u32, p[1].as_u64().unwrap() as u32),
                p[2].as_i64().unwrap(),
            );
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
                let text: String = [char::from_u32(a).unwrap(), char::from_u32(b).unwrap()]
                    .iter()
                    .collect();
                let got = width_units(&mut font, &text, unit) - single[&a] - single[&b];
                let expected = want.get(&(a, b)).copied().unwrap_or(0);
                checked += 1;
                if got != expected {
                    bad.push(format!("({a},{b}): {got} != {expected}"));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{name}: {} of {checked} pairs differ, first: {:?}",
            bad.len(),
            &bad[..bad.len().min(10)]
        );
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
            let (l, r, b, tp, rows) = t.text_node.read(world, |d| {
                (
                    d.get_left(),
                    d.get_right(),
                    d.get_bottom(),
                    d.get_top(),
                    d.get_num_rows(),
                )
            });
            for (name, got, want) in [
                ("left", l, left),
                ("right", r, &out["right"]),
                ("bottom", b, &out["bottom"]),
                ("top", tp, &out["top"]),
            ] {
                if !close(got, want) {
                    bad.push(format!("{label}: {name} {got} != {want}"));
                }
            }
            let want_rows = out
                .get("num_rows")
                .map(|v| v.as_u64().unwrap() as usize)
                .unwrap_or(1);
            if rows != want_rows {
                bad.push(format!("{label}: rows {rows} != {want_rows}"));
            }
        }
        let first = text.split('\n').next().unwrap();
        let calc = if first.is_empty() {
            0.0
        } else {
            t.text_node.calc_width(world, first)
        };
        if !close(calc, &out["calc_width"]) {
            bad.push(format!(
                "{label}: calc_width {calc} != {}",
                out["calc_width"]
            ));
        }
        // tight bounds in aspect2d
        let got = t.np.get_tight_bounds(world);
        match (&out["bounds"], got) {
            (Value::Null, None) => {}
            (Value::Array(want), Some((min, max))) => {
                let lo = want[0].as_array().unwrap();
                let hi = want[1].as_array().unwrap();
                for (i, (g, w)) in min
                    .to_array()
                    .iter()
                    .zip(lo)
                    .chain(max.to_array().iter().zip(hi))
                    .enumerate()
                {
                    if !close(*g, w) {
                        bad.push(format!(
                            "{label}: bounds component {i}: {min:?} {max:?} != {want:?}"
                        ));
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
    [
        f(&a[0]) as f32,
        f(&a[1]) as f32,
        f(&a[2]) as f32,
        f(&a[3]) as f32,
    ]
}

/// `OnscreenText(**kw)` of one case of `geoms.json`.
fn options_of(world: &mut World, case: &Value, root: NodePath) -> OnscreenTextOptions {
    let input = &case["in"];
    let font_name = case["font"].as_str().unwrap();
    // a font of its own per case: the fixture's glyphs are slotted in first-use order
    let font = world
        .resource_mut::<FontPool>()
        .add_font(load_font(font_name));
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
    for (key, slot) in [
        ("fg", &mut o.fg),
        ("bg", &mut o.bg),
        ("shadow", &mut o.shadow),
        ("frame", &mut o.frame),
    ] {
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
        DrawGeometry::Triangles { vertices, .. } => {
            vertices.iter().map(|v| (v.pos, v.color)).collect()
        }
        DrawGeometry::Lines { strips, color, .. } => strips
            .iter()
            .flat_map(|s| {
                // a closed strip repeats its first point
                let n = if s.len() > 1 && s.first() == s.last() {
                    s.len() - 1
                } else {
                    s.len()
                };
                s[..n].iter().map(|p| (*p, *color))
            })
            .collect(),
    }
}

fn color_close(got: [f32; 4], want: [f32; 4]) -> bool {
    got.iter()
        .zip(want)
        .all(|(g, w)| (g - w).abs() <= 1.0 / 255.0 + 1e-6)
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
        let (l, r, b, tp, rows) = t.text_node.read(world, |d| {
            (
                d.get_left(),
                d.get_right(),
                d.get_bottom(),
                d.get_top(),
                d.get_num_rows(),
            )
        });
        for (name, got, want) in [
            ("left", l, &ex["left"]),
            ("right", r, &ex["right"]),
            ("bottom", b, &ex["bottom"]),
            ("top", tp, &ex["top"]),
        ] {
            if !close(got, want) {
                bad.push(format!("{label}: {name} {got} != {want}"));
            }
        }
        if rows as u64 != ex["rows"].as_u64().unwrap() {
            bad.push(format!("{label}: rows {rows} != {}", ex["rows"]));
        }
        if let Some(c) = case.get("card_actual") {
            let got = t.text_node.read(world, |d| d.get_card_actual());
            if !got
                .iter()
                .zip(c.as_array().unwrap())
                .all(|(g, w)| close(*g, w))
            {
                bad.push(format!("{label}: card_actual {got:?} != {c}"));
            }
        }
        if let Some(c) = case.get("frame_actual") {
            let got = t.text_node.read(world, |d| d.get_frame_actual());
            if !got
                .iter()
                .zip(c.as_array().unwrap())
                .all(|(g, w)| close(*g, w))
            {
                bad.push(format!("{label}: frame_actual {got:?} != {c}"));
            }
        }
        match (
            &case["bounds"],
            pooltool_gui::panda::gui2d::get_tight_bounds(world, t.np),
        ) {
            (Value::Null, None) => {}
            (Value::Array(want), Some((min, max))) => {
                let flat: Vec<f32> = min.to_array().into_iter().chain(max.to_array()).collect();
                let want_flat: Vec<&Value> = want
                    .iter()
                    .flat_map(|v| v.as_array().unwrap().iter())
                    .collect();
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
            bad.push(format!(
                "{label}: {} batches != {} geoms",
                batches.len(),
                geoms.len()
            ));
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
                    DrawGeometry::Triangles { .. } => {
                        !is_lines && (b.name == "text") == has_texture
                    }
                })
                .unwrap_or_else(|| panic!("{label}: no batch for {geom}"));
            let verts = batch_vertices(batch);
            let want = geom["vertices"].as_array().unwrap();
            if verts.len() != want.len() {
                bad.push(format!(
                    "{label}/{}: {} vertices != {}",
                    batch.name,
                    verts.len(),
                    want.len()
                ));
                continue;
            }
            let flat = geom["flat_color"]
                .as_array()
                .map(|_| array4(&geom["flat_color"]));
            for (i, ((p, c), w)) in verts.iter().zip(want).enumerate() {
                let wp = w["p"].as_array().unwrap();
                let got = *p;
                if !(0..3).all(|k| close(got[k], &wp[k])) {
                    bad.push(format!(
                        "{label}/{} vertex {i}: {got:?} != {wp:?}",
                        batch.name
                    ));
                    break;
                }
                let want_color = match (&w.get("color"), flat) {
                    (Some(c), _) => Some(array4(c)),
                    (None, Some(f)) => Some(f),
                    _ => None,
                };
                if let (Some(wc), true) = (
                    want_color,
                    batch.vertex_colors || matches!(batch.geometry, DrawGeometry::Lines { .. }),
                ) && !color_close(*c, wc)
                {
                    bad.push(format!(
                        "{label}/{} vertex {i}: color {c:?} != {wc:?}",
                        batch.name
                    ));
                    break;
                }
            }
            if let DrawGeometry::Triangles { vertices, .. } = &batch.geometry {
                for (i, (v, w)) in vertices.iter().zip(want).enumerate() {
                    if let Some(uv) = w.get("uv")
                        && !(0..2).all(|k| close(v.uv[k], &uv[k]))
                    {
                        bad.push(format!(
                            "{label}/{} vertex {i}: uv {:?} != {uv}",
                            batch.name, v.uv
                        ));
                        break;
                    }
                }
            }
            let alpha = geom["transparency"].as_u64().unwrap() == 1;
            if batch.alpha != alpha {
                bad.push(format!(
                    "{label}/{}: alpha {} != {alpha}",
                    batch.name, batch.alpha
                ));
            }
        }
        t.destroy(world);
    }
    assert!(
        bad.is_empty(),
        "{} mismatches, first: {:#?}",
        bad.len(),
        &bad[..bad.len().min(15)]
    );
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
    assert_eq!(
        frame_rate_meter::UPDATE_INTERVAL,
        f(&cfg["frame-rate-meter-update-interval"])
    );
    assert_eq!(
        frame_rate_meter::SCALE,
        f(&cfg["frame-rate-meter-scale"]) as f32
    );
    assert_eq!(
        frame_rate_meter::SIDE_MARGINS,
        f(&cfg["frame-rate-meter-side-margins"]) as f32
    );
    assert_eq!(
        i64::from(frame_rate_meter::LAYER_SORT),
        cfg["frame-rate-meter-layer-sort"].as_i64().unwrap()
    );
    assert_eq!(cfg["frame-rate-meter-text-pattern"], "%0.1f fps");
    assert_eq!(FrameRateMeter::text_for(45.0), "45.0 fps");
    assert_eq!(FrameRateMeter::text_for(59.94), "59.9 fps");

    let mut app = gui_app();
    let world = app.world_mut();
    frame_rate_meter::set_frame_rate_meter(world, true);
    let meter = world
        .remove_resource::<FrameRateMeter>()
        .expect("the meter exists");
    // the initial text, the transform, the card, the alignment, the color, the font
    assert_eq!(
        meter.text_node.get_text(world),
        meta["initial_text"].as_str().unwrap()
    );
    let (m, align, card, color, has_card) = meter.text_node.read(world, |d| {
        (
            d.get_transform(),
            d.props.align,
            d.get_card_color(),
            d.get_text_color(),
            d.has_card(),
        )
    });
    let want = meta["transform"].as_array().unwrap();
    for (r, row) in want.iter().enumerate() {
        for (c, v) in row.as_array().unwrap().iter().enumerate() {
            // Panda's matrix has the translation in row 3; glam's columns are Panda's rows
            assert!(
                close(m.col(r)[c], v),
                "transform [{r}][{c}]: {} != {v}",
                m.col(r)[c]
            );
        }
    }
    assert_eq!(align, Alignment::Right);
    assert_eq!(meta["align"].as_u64(), Some(1));
    assert_eq!(card, array4(&meta["card_color"]));
    assert_eq!(color, array4(&meta["text_color"]));
    assert_eq!(has_card, meta["has_card"].as_bool().unwrap());
    let font = meter.text_node.get_font(world);
    assert_eq!(
        world.resource::<FontPool>().get(font).get_name(),
        meta["font"].as_str().unwrap()
    );
    assert!(close(
        world.resource::<FontPool>().get(font).get_line_height(),
        &meta["line_height"]
    ));

    let mut bad = Vec::new();
    for case in fx["cases"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        meter.text_node.set_text(world, text);
        let (l, r, b, t, card) = meter.text_node.read(world, |d| {
            (
                d.get_left(),
                d.get_right(),
                d.get_bottom(),
                d.get_top(),
                d.get_card_actual(),
            )
        });
        for (name, got, want) in [
            ("left", l, &case["left"]),
            ("right", r, &case["right"]),
            ("bottom", b, &case["bottom"]),
            ("top", t, &case["top"]),
        ] {
            if !close(got, want) {
                bad.push(format!("{text}: {name} {got} != {want}"));
            }
        }
        if !card
            .iter()
            .zip(case["card_actual"].as_array().unwrap())
            .all(|(g, w)| close(*g, w))
        {
            bad.push(format!("{text}: card {card:?} != {}", case["card_actual"]));
        }
        let np = meter.text_node.node_path();
        match (
            &case["geom_bounds"],
            pooltool_gui::panda::gui2d::get_tight_bounds(world, np),
        ) {
            (Value::Array(want), Some((min, max))) => {
                let flat: Vec<f32> = min.to_array().into_iter().chain(max.to_array()).collect();
                let want_flat: Vec<&Value> = want
                    .iter()
                    .flat_map(|v| v.as_array().unwrap().iter())
                    .collect();
                if !flat.iter().zip(want_flat).all(|(g, w)| close(*g, w)) {
                    bad.push(format!("{text}: bounds {min:?} {max:?} != {want:?}"));
                }
            }
            (want, got) => bad.push(format!("{text}: bounds {got:?} != {want}")),
        }
    }
    assert!(
        bad.is_empty(),
        "{} mismatches: {:#?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
    world.insert_resource(meter);
}

#[test]
fn frame_rate_meter_updates_every_interval_and_goes_away() {
    let mut app = gui_app();
    let world = app.world_mut();
    world
        .resource_mut::<pooltool_gui::panda::PandaRuntime>()
        .task_mgr
        .clock_mut()
        .set_real_time(0.0);
    frame_rate_meter::set_frame_rate_meter(world, true);
    assert_eq!(
        world.resource::<FrameRateMeter>().text_node.get_text(world),
        "0.0 fps"
    );
    // placed at the upper right corner with the window's aspect
    let root = world.resource::<FrameRateMeter>().root;
    let (w, h) = world.resource::<Global>().win.size();
    assert_eq!(root.get_pos(world), Vec3::new(1.0, 0.0, 1.0));
    assert!(close(
        root.get_scale(world).x,
        &Value::from(f64::from(h) / f64::from(w))
    ));
    // a second call does not make a second meter
    frame_rate_meter::set_frame_rate_meter(world, true);
    frame_rate_meter::set_frame_rate_meter(world, false);
    assert!(!world.contains_resource::<FrameRateMeter>());
    assert!(
        world.get_entity(root.entity().unwrap()).is_err(),
        "the meter's nodes are removed with it"
    );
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
        let (l, r, b, tp, rows) = t.text_node.read(world, |d| {
            (
                d.get_left(),
                d.get_right(),
                d.get_bottom(),
                d.get_top(),
                d.get_num_rows(),
            )
        });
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
                (
                    d.props.align,
                    d.get_text_color(),
                    d.get_transform(),
                    d.get_shadow(),
                    d.get_shadow_color(),
                    d.get_text().to_string(),
                )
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
                        bad.push(format!(
                            "{label}: transform [{r}][{c}] {} != {v}",
                            m.col(r)[c]
                        ));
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
                    let want_flat: Vec<&Value> = want
                        .iter()
                        .flat_map(|v| v.as_array().unwrap().iter())
                        .collect();
                    if !flat.iter().zip(want_flat).all(|(g, w)| close(*g, w)) {
                        bad.push(format!("{label}: bounds {min:?} {max:?} != {want:?}"));
                    }
                }
                (want, got) => bad.push(format!("{label}: bounds {got:?} != {want}")),
            }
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

// ---------------------------------------------------------------------------
// the 2D layer: bins, cards, lines, images, draw order, colors
// ---------------------------------------------------------------------------

use pooltool_gui::panda::gui2d::{
    BINS, CardMaker, ImageSource, LineSegs, OnscreenImage, OnscreenImageOptions, bin_sort,
    get_tight_bounds, load_texture, sync_gui2d,
};
use pooltool_gui::panda::nodepath::Transparency;

fn bounds(world: &World, np: NodePath) -> ([f32; 3], [f32; 3]) {
    let (min, max) = get_tight_bounds(world, np).expect("a node with geometry");
    (min.to_array(), max.to_array())
}

/// The depth bias `sync_gui2d` gave the draw entities of a node (their drawing rank).
fn ranks(world: &World, np: NodePath) -> Vec<f32> {
    let set = world
        .get::<pooltool_gui::panda::gui2d::DrawSet>(np.entity().unwrap())
        .expect("a draw set");
    set.entities
        .iter()
        .map(|e| {
            let handle = world
                .get::<MeshMaterial3d<StandardMaterial>>(*e)
                .expect("a material");
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&handle.0)
                .unwrap()
                .depth_bias
        })
        .collect()
}

fn base_color(world: &World, np: NodePath) -> [f32; 4] {
    let set = world
        .get::<pooltool_gui::panda::gui2d::DrawSet>(np.entity().unwrap())
        .expect("a draw set");
    let handle = world
        .get::<MeshMaterial3d<StandardMaterial>>(set.entities[0])
        .expect("a material");
    let c = world
        .resource::<Assets<StandardMaterial>>()
        .get(&handle.0)
        .unwrap()
        .base_color
        .to_linear();
    // the numbers of pooltool's colors go to the shader unconverted (P02, gui2d.rs)
    [c.red, c.green, c.blue, c.alpha]
}

#[test]
fn the_bins_sort_as_panda_sorts_them() {
    assert_eq!(
        BINS,
        [
            ("background", 10),
            ("opaque", 20),
            ("transparent", 30),
            ("fixed", 40),
            ("unsorted", 50),
            ("gui-popup", 60)
        ]
    );
    assert_eq!(bin_sort("fixed"), 40);
    assert_eq!(bin_sort("gui-popup"), 60);
    assert_eq!(
        bin_sort("no such bin"),
        50,
        "an unknown bin sorts as unsorted"
    );
}

#[test]
fn a_card_has_panda_frame_and_uv_order() {
    let mut app = gui_app();
    let world = app.world_mut();
    let mut cm = CardMaker::new("card");
    assert_eq!(cm.get_frame(), [-1.0, 1.0, -1.0, 1.0]);
    cm.set_frame(-0.5, 1.5, 0.25, 0.75);
    cm.set_uv_range(0.25, 0.75, 0.1, 0.9);
    let batch = cm.batch();
    let DrawGeometry::Triangles { vertices, indices } = &batch.geometry else {
        panic!("a card is triangles")
    };
    // left top, left bottom, right top, right bottom (the order of Panda's triangle strip)
    let want = [
        (-0.5, 0.75, 0.25, 0.9),
        (-0.5, 0.25, 0.25, 0.1),
        (1.5, 0.75, 0.75, 0.9),
        (1.5, 0.25, 0.75, 0.1),
    ];
    for (v, (x, z, u, w)) in vertices.iter().zip(want) {
        assert_eq!(v.pos, [x, 0.0, z]);
        assert_eq!(v.uv, [u, w]);
    }
    assert_eq!(indices, &vec![0, 1, 2, 2, 1, 3]);
    assert!(!batch.alpha, "a card without a color does not blend");
    let np = cm.generate(world);
    assert_eq!(bounds(world, np), ([-0.5, 0.0, 0.25], [1.5, 0.0, 0.75]));
    cm.set_frame_fullscreen_quad();
    assert_eq!(cm.get_frame(), [0.0, 1.0, 0.0, 1.0]);
    cm.set_color([0.1, 0.2, 0.3, 0.5]);
    let batch = cm.batch();
    assert!(batch.alpha && batch.vertex_colors);
    cm.set_has_uvs(false);
    let DrawGeometry::Triangles { vertices, .. } = &cm.batch().geometry else {
        panic!()
    };
    assert!(vertices.iter().all(|v| v.uv == [0.0, 0.0]));
}

#[test]
fn line_segs_make_poly_lines_with_their_points_as_bounds() {
    let mut app = gui_app();
    let world = app.world_mut();
    let mut ls = LineSegs::new("lines");
    assert!(ls.is_empty());
    ls.set_color([1.0, 0.0, 0.0, 1.0]);
    ls.set_thickness(3.0);
    ls.move_to(-0.5, 0.0, -0.25);
    ls.draw_to(0.5, 0.0, -0.25);
    ls.draw_to(0.5, 0.0, 0.75);
    ls.set_color([0.0, 1.0, 0.0, 1.0]);
    ls.move_to(0.0, 0.0, 0.0);
    ls.draw_to(0.25, 0.0, 0.0);
    assert!(!ls.is_empty());
    let batches = ls.batches();
    assert_eq!(batches.len(), 2, "one batch per strip");
    for (b, (n, color)) in batches
        .iter()
        .zip([(3, [1.0, 0.0, 0.0, 1.0]), (2, [0.0, 1.0, 0.0, 1.0])])
    {
        let DrawGeometry::Lines {
            strips,
            color: c,
            thickness,
        } = &b.geometry
        else {
            panic!("lines")
        };
        assert_eq!((strips[0].len(), *c, *thickness), (n, color, 3.0));
    }
    let np = ls.create(world);
    assert_eq!(bounds(world, np), ([-0.5, 0.0, -0.25], [0.5, 0.0, 0.75]));
    // a single point draws nothing
    let mut dot = LineSegs::new("dot");
    dot.move_to(0.0, 0.0, 0.0);
    assert!(dot.is_empty() && dot.batches().is_empty());
}

fn logo_path() -> std::path::PathBuf {
    pooltool::assets::logo_dir().join("logo.png")
}

#[test]
fn an_onscreen_image_is_a_two_by_two_card_with_its_texture() {
    let mut app = gui_app();
    let world = app.world_mut();
    let a2d = world.resource::<Global>().aspect2d;
    let (w, h) = image::image_dimensions(logo_path()).unwrap();
    let texture = load_texture(world, &logo_path()).unwrap();
    assert_eq!(
        (
            texture.get_orig_file_x_size(),
            texture.get_orig_file_y_size()
        ),
        (w, h)
    );
    assert_eq!(
        load_texture(world, &logo_path()).unwrap().handle,
        texture.handle,
        "a texture is loaded once"
    );
    assert!(load_texture(world, std::path::Path::new("no/such/file.png")).is_err());

    let mut img = OnscreenImage::new(
        world,
        ImageSource::File(logo_path()),
        OnscreenImageOptions {
            pos: Some(Vec3::new(0.5, 0.0, -0.25)),
            scale: Some(Vec3::new(0.2, 1.0, 0.1)),
            hpr: Some(Vec3::new(0.0, 0.0, 30.0)),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(img.np.get_parent(world), a2d);
    assert_eq!(img.np.get_pos(world), Vec3::new(0.5, 0.0, -0.25));
    assert_eq!(img.np.get_scale(world), Vec3::new(0.2, 1.0, 0.1));
    let ([x0, _, z0], [x1, _, z1]) = bounds(world, img.np);
    for (got, want) in [(x0, -1.0), (x1, 1.0), (z0, -1.0), (z1, 1.0)] {
        assert!(
            (got - want).abs() < 1e-5,
            "the card itself spans -1 to 1: {got}"
        );
    }
    // set_image keeps the parent and the transform
    let mat = img.np.get_mat(world);
    img.set_image(world, ImageSource::File(logo_path()))
        .unwrap();
    assert_eq!(img.np.get_parent(world), a2d);
    assert!(img.np.get_mat(world).abs_diff_eq(mat, 1e-6));
    img.destroy(world);
    assert!(
        OnscreenImage::new(
            world,
            ImageSource::File("missing.png".into()),
            Default::default()
        )
        .is_err()
    );
}

#[test]
fn the_draw_order_follows_the_bins_then_the_scene_graph() {
    let mut app = gui_app();
    let world = app.world_mut();
    let r2d = world.resource::<Global>().render2d;
    let card = |world: &mut World, name: &str| {
        let np = CardMaker::new(name).generate(world);
        np.reparent_to(world, r2d);
        np
    };
    // attached first to last; the expected drawing order is listed below
    let transparent_a = card(world, "transparent_a");
    transparent_a.set_transparency(world, Transparency::Alpha);
    let opaque_a = card(world, "opaque_a");
    let fixed_2 = card(world, "fixed_2");
    fixed_2.set_bin(world, "fixed", 2);
    let fixed_1 = card(world, "fixed_1");
    fixed_1.set_bin(world, "fixed", 1);
    let unsorted = card(world, "unsorted");
    unsorted.set_bin(world, "unsorted", 0);
    let popup = card(world, "popup");
    popup.set_bin(world, "gui-popup", 0);
    let background = card(world, "background");
    background.set_bin(world, "background", 0);
    let opaque_b = card(world, "opaque_b");
    let transparent_b = card(world, "transparent_b");
    transparent_b.set_transparency(world, Transparency::Alpha);
    sync_gui2d(world);
    let order = [
        background,
        opaque_a,
        opaque_b,
        transparent_a,
        transparent_b,
        fixed_1,
        fixed_2,
        unsorted,
        popup,
    ];
    let r: Vec<f32> = order.iter().map(|n| ranks(world, *n)[0]).collect();
    assert!(
        r.windows(2).all(|w| w[0] < w[1]),
        "drawing ranks {r:?} follow bin, then draw order, then the graph"
    );
    // a node's own sort among its siblings: later siblings draw later, ChildSort reorders
    let late = card(world, "late");
    let early = card(world, "early");
    world
        .entity_mut(early.entity().unwrap())
        .insert(pooltool_gui::panda::gui2d::ChildSort(-1));
    sync_gui2d(world);
    assert!(
        ranks(world, early)[0] < ranks(world, opaque_a)[0],
        "a negative sort draws before its siblings"
    );
    assert!(ranks(world, late)[0] > ranks(world, opaque_b)[0]);
}

#[test]
fn colors_follow_the_node_and_transparency() {
    let mut app = gui_app();
    let world = app.world_mut();
    let r2d = world.resource::<Global>().render2d;
    let card = CardMaker::new("card").generate(world);
    card.reparent_to(world, r2d);
    card.set_color(world, Vec4::new(0.2, 0.4, 0.6, 0.5));
    sync_gui2d(world);
    // without TransparencyAttrib the alpha of a color is ignored
    assert_eq!(base_color(world, card), [0.2, 0.4, 0.6, 1.0]);
    card.set_transparency(world, Transparency::Alpha);
    sync_gui2d(world);
    assert_eq!(base_color(world, card), [0.2, 0.4, 0.6, 0.5]);
    // the color scale multiplies, on this node and on the ones above
    r2d.set_color_scale(world, Vec4::new(0.5, 1.0, 1.0, 0.5));
    sync_gui2d(world);
    let c = base_color(world, card);
    assert!(
        (c[0] - 0.1).abs() < 1e-6 && (c[3] - 0.25).abs() < 1e-6,
        "{c:?}"
    );
    r2d.set_color_scale(world, Vec4::ONE);
    // a hidden node is not visited, a detached one is not drawn
    card.hide(world);
    sync_gui2d(world);
    let stray = CardMaker::new("stray").generate(world);
    sync_gui2d(world);
    let e = world
        .get::<pooltool_gui::panda::gui2d::DrawSet>(stray.entity().unwrap())
        .unwrap()
        .entities[0];
    assert_eq!(world.get::<Visibility>(e), Some(&Visibility::Hidden));
}

// ---------------------------------------------------------------------------
// the orientation of uploaded images: Panda's uvs have v pointing up
// ---------------------------------------------------------------------------

#[test]
fn a_font_page_is_uploaded_bottom_row_first_so_the_glyph_uvs_find_the_glyph() {
    let mut font = load_font("default_font");
    let a = assembler::assemble(&mut font, "T", &TextProps::default());
    let quad = a.placed[0].glyph.quad.expect("T has a quad");
    let page = font.get_page(quad.page).expect("the page");
    let data = page.rgba_for_upload();
    let (w, h) = (page.x_size as f32, page.y_size as f32);
    // wgpu samples v = 0 at the first row of the data, u = 0 at the first column
    let coverage = |v0: f32, v1: f32| -> u32 {
        let (r0, r1) = ((v0 * h).floor() as usize, (v1 * h).ceil() as usize);
        let (c0, c1) = (
            (quad.uvs[0] * w).floor() as usize,
            (quad.uvs[2] * w).ceil() as usize,
        );
        let mut sum = 0;
        for r in r0..r1 {
            for c in c0..c1 {
                sum += u32::from(data[(r * page.x_size as usize + c) * 4 + 3]);
            }
        }
        sum
    };
    // the quad's uvs: (u_left, v_bottom, u_right, v_top) with v_top the larger one
    let (v_bottom, v_top) = (quad.uvs[1], quad.uvs[3]);
    assert!(v_top > v_bottom);
    let third = (v_top - v_bottom) / 3.0;
    let top_bar = coverage(v_top - third, v_top);
    let foot = coverage(v_bottom, v_bottom + third);
    assert!(
        top_bar > 0 && top_bar > foot * 2,
        "the bar of a T is at the top: top {top_bar}, bottom {foot}"
    );
    // the same glyph read the other way round would be wrong
    assert_eq!(data.len(), (page.x_size * page.y_size * 4) as usize);
    assert!(data.chunks(4).all(|p| p[..3] == [255, 255, 255]));
}

#[test]
fn a_texture_file_is_uploaded_bottom_row_first() {
    let mut app = gui_app();
    let world = app.world_mut();
    let dir = std::env::temp_dir().join(format!("pooltool_g02_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two_by_two.png");
    let mut img = image::RgbaImage::new(2, 2);
    img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255])); // top left: red
    img.put_pixel(1, 0, image::Rgba([0, 255, 0, 255])); // top right: green
    img.put_pixel(0, 1, image::Rgba([0, 0, 255, 255])); // bottom left: blue
    img.put_pixel(1, 1, image::Rgba([9, 9, 9, 255])); // bottom right: grey
    img.save(&path).unwrap();
    let texture = load_texture(world, &path).unwrap();
    let images = world.resource::<Assets<Image>>();
    let data = images.get(&texture.handle).unwrap().data.clone().unwrap();
    // the first row of the data is the bottom row of the picture (v = 0 at the bottom)
    assert_eq!(&data[..8], &[0, 0, 255, 255, 9, 9, 9, 255]);
    assert_eq!(&data[8..16], &[255, 0, 0, 255, 0, 255, 0, 255]);
    let _ = std::fs::remove_dir_all(&dir);
}
