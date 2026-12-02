//! Tests of the GUI layout fixtures written by `oracle/gen_gui_layout.py` (package O01).
//!
//! No Python original: the fixtures in `fixtures/gui/layout/` are the reference for the GUI packages (G02, G05,
//! G07 to G09, G11). This file checks that they are complete and well formed (so that a half-written or stale
//! fixture directory fails here and not in a GUI test) and pins a few numbers that `port/gui.md` states, which
//! the dumps confirm. The numbers are f32 values written in their shortest f32 form; the comparisons use
//! `Tol::GuiF32`.

use pooltool::testkit::fixtures::{Value, load_json, path};
use pooltool::testkit::tol::{Tol, assert_f64};

const LAYOUT: &str = "gui/layout";

/// Every file the generator writes (66). A missing one is a failing test, never a skipped one.
const FILES: &[&str] = &[
    "frame_rate_meter.json",
    "hud_ball_in_hand.json",
    "hud_cue_a-0.45_b0.35_theta60_v7.json",
    "hud_cue_a0.1_b0.1_theta89.9_v0.05.json",
    "hud_cue_a0.3_b-0.2_theta12.5_v3.456.json",
    "hud_cue_a0_b0_theta0_v2.json",
    "hud_help_open.json",
    "hud_hint_shown.json",
    "hud_initial.json",
    "hud_log_3_messages.json",
    "hud_log_full.json",
    "hud_player_stats_active_2.json",
    "menu_game_setup.json",
    "menu_game_setup_popup_open.json",
    "menu_main_menu.json",
    "menu_main_menu_hover_new_game.json",
    "menu_settings.json",
    "menu_settings_scrolled_0_5.json",
    "menu_settings_scrolled_1_0.json",
    "overlay_ball_in_hand_invalid.json",
    "overlay_ball_in_hand_none_movable.json",
    "overlay_ball_in_hand_placement.json",
    "overlay_ball_in_hand_select.json",
    "overlay_calculating.json",
    "overlay_call_shot_ball.json",
    "overlay_call_shot_not_required.json",
    "overlay_call_shot_pocket.json",
    "overlay_cam_load_slots_2_5.json",
    "overlay_cam_save_slots_2_5.json",
    "overlay_compiling.json",
    "overlay_default_args.json",
    "overlay_game_over_tie.json",
    "overlay_game_over_winner.json",
    "overlay_purgatory.json",
    "overlay_shotviewer_title.json",
    "overlay_stroke_call_required.json",
    "scene_eightball.json",
    "scene_eightball_aim.json",
    "scene_environment.json",
    "scene_nineball.json",
    "scene_nineball_aim.json",
    "scene_snooker.json",
    "scene_snooker_aim.json",
    "scene_sumtothree.json",
    "scene_sumtothree_aim.json",
    "scene_threecushion.json",
    "scene_threecushion_aim.json",
    "text_HackNerdFontMono-Regular.json",
    "text_HackNerdFontMono-Regular_wrap_shadow.json",
    "text_LABTSECS.json",
    "text_LABTSECS_wrap_shadow.json",
    "text_LABTSECW.json",
    "text_LABTSECW_wrap_shadow.json",
    "text_default_font.json",
    "text_default_font_wrap_shadow.json",
    "widgets_check_button.json",
    "widgets_entry.json",
    "widgets_frames.json",
    "widgets_label_button.json",
    "widgets_option_menu_closed.json",
    "widgets_option_menu_popup_open.json",
    "widgets_scrolled_frame.json",
    "widgets_scrolled_frame_small_canvas.json",
    "widgets_scrolled_frame_value_0_25.json",
    "widgets_scrolled_frame_value_0_5.json",
    "widgets_scrolled_frame_value_1_0.json",
];

fn load(name: &str) -> Value {
    load_json(&format!("{LAYOUT}/{name}"))
}

fn nodes_of(doc: &Value) -> &Vec<Value> {
    doc["nodes"].as_array().expect("\"nodes\" array")
}

fn floats(v: &Value, n: usize, what: &str) -> Vec<f64> {
    let a = v
        .as_array()
        .unwrap_or_else(|| panic!("{what}: not an array: {v}"));
    assert_eq!(a.len(), n, "{what}: expected {n} numbers, got {v}");
    a.iter()
        .map(|x| {
            x.as_f64()
                .unwrap_or_else(|| panic!("{what}: not a number: {x}"))
        })
        .collect()
}

/// The first node with `name` (and, if given, `type`), skipping `state` nodes.
fn find<'a>(nodes: &'a [Value], name: &str, ty: Option<&str>) -> &'a Value {
    nodes
        .iter()
        .find(|n| n["name"] == name && n.get("kind").is_none() && ty.is_none_or(|t| n["type"] == t))
        .unwrap_or_else(|| panic!("node {name} not found"))
}

fn assert_vec(v: &Value, expected: &[f64], what: &str) {
    let got = floats(v, expected.len(), what);
    for (i, (g, e)) in got.iter().zip(expected).enumerate() {
        assert_f64(*g, *e, Tol::GuiF32, &format!("{what}[{i}]"));
    }
}

/// `pos` is omitted when it is (0, 0, 0).
fn pos_of(n: &Value) -> Vec<f64> {
    n.get("pos")
        .map_or_else(|| vec![0.0; 3], |p| floats(p, 3, "pos"))
}

#[test]
fn all_layout_files_exist() {
    for f in FILES {
        let p = path(&format!("{LAYOUT}/{f}"));
        assert!(p.is_file(), "fixture {} is missing", p.display());
    }
    // and nothing unlisted: a new file in the directory must be added to FILES
    let dir = path(LAYOUT);
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = FILES.iter().map(|s| (*s).to_owned()).collect();
    listed.sort();
    assert_eq!(
        on_disk, listed,
        "fixtures/gui/layout differs from the list in this test"
    );
}

#[test]
fn meta_is_consistent() {
    for f in FILES {
        let doc = load(f);
        let meta = &doc["meta"];
        assert_eq!(meta["window_size"], serde_json::json!([1400, 875]), "{f}");
        assert_eq!(meta["aspect_ratio"], 1.6, "{f}");
        assert!(
            meta["panda3d"].as_str().unwrap().starts_with("1.11"),
            "{f}: Panda version {}",
            meta["panda3d"]
        );
        assert_vec(
            &meta["aspect2d_scale"],
            &[0.625, 1.0, 1.0],
            &format!("{f} aspect2d_scale"),
        );
    }
}

#[test]
fn node_files_are_well_formed() {
    let mut total = 0usize;
    for f in FILES.iter().filter(|f| !f.starts_with("text_")) {
        let doc = load(f);
        let nodes = nodes_of(&doc);
        total += nodes.len();
        for (i, n) in nodes.iter().enumerate() {
            let what = format!("{f} node {i} ({})", n["name"]);
            assert!(n["type"].is_string(), "{what}: type");
            let parent = n["parent"]
                .as_i64()
                .unwrap_or_else(|| panic!("{what}: parent"));
            if parent < 0 {
                assert_eq!(parent, -1, "{what}");
                assert!(n["attach"].is_string(), "{what}: a root has attach");
            } else {
                assert!(
                    (parent as usize) < i,
                    "{what}: parent {parent} must come before"
                );
                assert!(n.get("attach").is_none(), "{what}: only roots have attach");
            }
            for key in ["pos", "hpr", "scale"] {
                if let Some(v) = n.get(key) {
                    floats(v, 3, &format!("{what} {key}"));
                }
            }
            if let Some(q) = n.get("quat") {
                floats(q, 4, &format!("{what} quat"));
            }
            if let Some(b) = n.get("bounds").filter(|b| !b.is_null()) {
                let lo = floats(&b[0], 3, &format!("{what} bounds min"));
                let hi = floats(&b[1], 3, &format!("{what} bounds max"));
                for k in 0..3 {
                    assert!(lo[k] <= hi[k], "{what}: bounds min > max on axis {k}");
                }
            }
            if let Some(g) = n.get("geom") {
                if let Some(j) = g.get("same_as") {
                    let j = j.as_u64().unwrap() as usize;
                    assert!(j < i, "{what}: same_as must point backwards");
                    assert!(
                        nodes[j]["geom"].get("geoms").is_some(),
                        "{what}: same_as {j} does not hold geometry"
                    );
                } else {
                    assert!(g["geoms"].is_array(), "{what}: geom block");
                }
            }
            if let Some(t) = n.get("text") {
                assert!(t["text"].is_string(), "{what}: text");
                // the extents of an empty TextNode are not recorded (uninitialised in Panda)
                if t["text"] != "" {
                    let l = t["left"].as_f64().unwrap_or_else(|| panic!("{what}: left"));
                    let r = t["right"].as_f64().unwrap();
                    let b = t["bottom"].as_f64().unwrap();
                    let top = t["top"].as_f64().unwrap();
                    assert!(l <= r && b <= top, "{what}: text extents {l} {r} {b} {top}");
                } else {
                    assert!(t.get("left").is_none(), "{what}: empty text has extents");
                }
            }
            if n["type"].as_str().unwrap().starts_with("PG") && n.get("kind").is_none() {
                floats(&n["pg"]["getFrame"], 4, &format!("{what} getFrame"));
            }
        }
    }
    assert!(total > 7_000, "only {total} nodes in all files");
}

#[test]
fn text_tables_cover_every_font() {
    for font in [
        "HackNerdFontMono-Regular",
        "LABTSECS",
        "LABTSECW",
        "default_font",
    ] {
        let doc = load(&format!("text_{font}.json"));
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() > 400, "{font}: {} cases", cases.len());
        let adv = doc["meta"]["advances"].as_object().unwrap();
        for code in (32..127).chain(160..256) {
            assert!(
                adv.contains_key(&code.to_string()),
                "{font}: advance of {code}"
            );
        }
        // every case: a string, a scale of the grid, an alignment; non-empty strings have extents and bounds
        for (i, c) in cases.iter().enumerate() {
            let text = c["in"]["text"].as_str().unwrap();
            let out = &c["out"];
            if text.is_empty() {
                assert!(out["bounds"].is_null(), "{font} case {i}");
                continue;
            }
            let (l, r) = (
                out["left"].as_f64().unwrap(),
                out["right"].as_f64().unwrap(),
            );
            assert!(l <= r, "{font} case {i} ({text:?})");
            if text.trim().is_empty() {
                continue; // a blank string has no geometry
            }
            let b = &out["bounds"];
            assert!(!b.is_null(), "{font} case {i} ({text:?}): no bounds");
            let w = b[1][0].as_f64().unwrap() - b[0][0].as_f64().unwrap();
            let h = b[1][2].as_f64().unwrap() - b[0][2].as_f64().unwrap();
            assert!(w > 0.0 && h > 0.0, "{font} case {i} ({text:?}): empty box");
        }
    }
}

#[test]
fn main_menu_matches_the_documented_layout() {
    // port/gui.md 9b: title at (-0.8, 0, 0.8) scale 0.12; buttons at x -0.63, scale 0.07
    let doc = load("menu_main_menu.json");
    let nodes = nodes_of(&doc);
    let canvas = find(nodes, "canvas", Some("ModelNode"));
    assert_vec(&canvas["pos"], &[0.0, 0.0, -0.7], "canvas pos");
    let label = find(nodes, "DirectLabel", None);
    assert_vec(&label["pos"], &[-0.8, 0.0, 0.8], "title pos");
    assert_vec(&label["scale"], &[0.12, 0.12, 0.12], "title scale");
    let mut buttons = nodes
        .iter()
        .filter(|n| n["type"] == "PGButton" && n.get("kind").is_none() && n["scale"][0] == 0.07)
        .collect::<Vec<_>>();
    assert_eq!(buttons.len(), 3, "New Game, Settings, Quit");
    buttons.sort_by(|a, b| pos_of(b)[2].partial_cmp(&pos_of(a)[2]).unwrap());
    // z of the three buttons, as the alignTo chain of the real menu computes them
    for (b, z) in buttons.iter().zip([0.6636111, 0.5757889, 0.48034444]) {
        let p = pos_of(b);
        assert_f64(p[0], -0.63, Tol::GuiF32, "button x");
        assert_f64(p[2], z, Tol::GuiF32, "button z");
    }
    // the back button of the other menus lives in the area, not in the canvas
    let setup = load("menu_game_setup.json");
    let sn = nodes_of(&setup);
    let area_idx = sn
        .iter()
        .position(|n| n["type"] == "PGScrollFrame")
        .unwrap();
    assert!(
        sn.iter().any(|n| n["type"] == "PGButton"
            && n["parent"] == area_idx
            && n.get("pos").is_some_and(|p| p[0] == -0.92)),
        "back button at x -0.92 under the scrolled frame"
    );
}

#[test]
fn hud_matches_the_documented_layout() {
    let doc = load("hud_initial.json");
    let nodes = nodes_of(&doc);
    // every element hangs under a `right_panel_hud` at (1.25, 0, 0) or is a text/image in aspect2d
    let panels: Vec<_> = nodes
        .iter()
        .filter(|n| n["name"] == "right_panel_hud")
        .collect();
    assert!(!panels.is_empty());
    for p in &panels {
        assert_vec(&p["pos"], &[1.25, 0.0, 0.0], "right_panel_hud pos");
    }
    // the English circle: scale 0.15, centre (1.40, -0.65) in aspect2d, so the box spans x 1.25..1.55
    let circle = nodes
        .iter()
        .find(|n| {
            n["name"] == "OnscreenImage"
                && n.get("scale").is_some_and(|s| s[0] == 0.15)
                && n["parent"] != -1
        })
        .expect("english circle");
    assert_vec(
        &circle["pos"],
        &[0.15, 0.0, -0.65],
        "circle pos (relative to the panel)",
    );
    let b = &circle["bounds"];
    assert_f64(b[0][0].as_f64().unwrap(), 1.25, Tol::GuiF32, "circle min x");
    assert_f64(b[1][0].as_f64().unwrap(), 1.55, Tol::GuiF32, "circle max x");
    // the texts, in document order
    let texts: Vec<_> = nodes
        .iter()
        .filter_map(|n| {
            n.get("text")
                .map(|t| t["text"].as_str().unwrap().to_owned())
        })
        .collect();
    for want in [
        "(0.000, 0.000)",
        "0.00 deg",
        "2.00 m/s",
        "Press 'h' to toggle help",
        "Player 1: 0",
        "Player 2: 0",
    ] {
        assert!(
            texts.iter().any(|t| t == want),
            "HUD text {want:?} missing: {texts:?}"
        );
    }
    // upstream quirk hud.py:400: the format after set() has no space after the comma
    let cue = load("hud_cue_a0.3_b-0.2_theta12.5_v3.456.json");
    let ct: Vec<_> = nodes_of(&cue)
        .iter()
        .filter_map(|n| {
            n.get("text")
                .map(|t| t["text"].as_str().unwrap().to_owned())
        })
        .collect();
    for want in ["(0.300,-0.200)", "12.50 deg", "3.46 m/s"] {
        assert!(ct.iter().any(|t| t == want), "{want:?} missing: {ct:?}");
    }
    // the help body has 27 rows (3 sections of titles included) and starts hidden
    let help = nodes
        .iter()
        .position(|n| n["name"] == "help")
        .expect("help node");
    assert_eq!(nodes[help]["hidden"], true);
    let rows = nodes
        .iter()
        .filter(|n| n["parent"] == help && n.get("text").is_some())
        .count();
    assert_eq!(rows, 27);
}

#[test]
fn scenes_have_the_documented_node_tree() {
    // game -> number of balls
    for (slug, n_balls) in [
        ("nineball", 10),
        ("eightball", 16),
        ("snooker", 22),
        ("threecushion", 3),
        ("sumtothree", 2),
    ] {
        let doc = load(&format!("scene_{slug}.json"));
        let nodes = nodes_of(&doc);
        let scene = find(nodes, "scene", None);
        assert_eq!(scene["attach"], "render", "{slug}");
        // a glTF table is a ModelRoot renamed "table"; the null model of the billiard tables is an empty node "table"
        let table = find(nodes, "table", None);
        let want = if slug == "threecushion" || slug == "sumtothree" {
            "PandaNode"
        } else {
            "ModelRoot"
        };
        assert_eq!(table["type"], want, "{slug}");
        let pos_nodes = nodes
            .iter()
            .filter(|n| {
                n["name"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("ball_") && s.ends_with("_position"))
            })
            .count();
        let shadows = nodes
            .iter()
            .filter(|n| n["name"].as_str().is_some_and(|s| s.starts_with("shadow_")))
            .count();
        assert_eq!(pos_nodes, n_balls, "{slug}: ball position nodes");
        assert_eq!(shadows, n_balls, "{slug}: shadow nodes");
        for name in [
            "cue_stick_focus",
            "camera_fixation",
            "room",
            "floor",
            "alight",
            "dlight_0",
        ] {
            find(nodes, name, None);
        }
        assert_eq!(
            nodes.iter().filter(|n| n["type"] == "Spotlight").count(),
            6,
            "{slug}: spotlights"
        );
        assert_eq!(
            nodes.iter().filter(|n| n["type"] == "PointLight").count(),
            4,
            "{slug}: point lights"
        );
        // room and floor sit at (w/2, l/2, -table.height)
        let (w, l, h) = (
            doc["meta"]["table_w"].as_f64().unwrap(),
            doc["meta"]["table_l"].as_f64().unwrap(),
            doc["meta"]["table_height"].as_f64().unwrap(),
        );
        for name in ["room", "floor"] {
            let p = pos_of(find(nodes, name, None));
            assert_f64(p[0], w / 2.0, Tol::GuiF32, "room x");
            assert_f64(p[1], l / 2.0, Tol::GuiF32, "room y");
            assert_f64(p[2], -h, Tol::GuiF32, "room z");
        }
        // camera: vertical fov 30, aspect 1.6 (horizontal 46.41), near 0.02
        let cam = &doc["meta"]["camera"];
        assert_vec(&cam["lens"]["fov"], &[46.411438, 30.0], "fov");
        assert_f64(
            cam["lens"]["near"].as_f64().unwrap(),
            0.02,
            Tol::GuiF32,
            "near",
        );
        // the fixation: H -90, R -10 at (w/2, l/2, max R)
        assert_vec(&cam["fixation_hpr"], &[-90.0, 0.0, -10.0], "fixation hpr");
        let fx = floats(&cam["fixation_pos"], 3, "fixation pos");
        assert_f64(fx[0], w / 2.0, Tol::GuiF32, "fixation x");
        assert_f64(fx[1], l / 2.0, Tol::GuiF32, "fixation y");
        // the aim file: cue stick subtree and camera fixation only
        let aim = load(&format!("scene_{slug}_aim.json"));
        let an = nodes_of(&aim);
        find(an, "cue_stick_focus", None);
        find(an, "cue_stick", None);
        find(an, "camera_fixation", None);
    }
}

#[test]
fn light_table_matches_the_documented_one() {
    // port/gui.md 10: ambient 0.1; six spotlights (two strengths); four point lights; one directional light
    let doc = load("scene_nineball.json");
    let nodes = nodes_of(&doc);
    assert_vec(
        &find(nodes, "alight", None)["light"]["color"],
        &[0.1, 0.1, 0.1, 1.0],
        "ambient",
    );
    assert_vec(
        &find(nodes, "dlight_0", None)["light"]["color"],
        &[2.4, 2.4, 2.1, 1.0],
        "directional",
    );
    assert_vec(
        &find(nodes, "slight_0", None)["light"]["color"],
        &[1.6, 1.6, 1.2, 1.0],
        "under_bar spot",
    );
    assert_vec(
        &find(nodes, "slight_5", None)["light"]["color"],
        &[3.2, 3.2, 2.4, 1.0],
        "cues spot",
    );
    assert_vec(
        &find(nodes, "plight_0", None)["light"]["color"],
        &[3.2, 3.2, 2.4, 1.0],
        "point",
    );
    assert_eq!(
        find(nodes, "slight_0", None)["light"]["shadow_caster"],
        true
    );
    assert_vec(
        &find(nodes, "slight_5", None)["light"]["lens"]["fov"],
        &[30.0, 30.0],
        "cues spot fov",
    );
}

#[test]
fn widget_files_hold_all_four_states_and_the_sampler_holder() {
    for f in [
        "widgets_label_button.json",
        "widgets_option_menu_closed.json",
        "widgets_check_button.json",
        "widgets_entry.json",
    ] {
        let doc = load(f);
        let nodes = nodes_of(&doc);
        let holder = find(nodes, "sampler", None);
        assert_eq!(holder["attach"], "render2d/aspect2d", "{f}");
        // every button has the four state definitions 0..3
        for (i, n) in nodes.iter().enumerate() {
            if n["type"] == "PGButton" && n.get("kind").is_none() {
                let mut seen = [false; 4];
                for s in nodes
                    .iter()
                    .filter(|s| s["parent"] == i && s["kind"] == "state")
                {
                    seen[s["state"].as_u64().unwrap() as usize] = true;
                }
                assert!(
                    seen.iter().all(|x| *x),
                    "{f}: button {i} lacks a state definition"
                );
            }
        }
    }
    // the popup of the pooltool dropdown (a DirectFrame of frame (0, 7.6043, -10.375, 0) under the option menu) is hidden when
    // closed; opened, it is shown and placed at (4.2021, 0, 3.325) in the menu's frame
    let popup = |doc: &Value| -> Value {
        nodes_of(doc)
            .iter()
            .find(|n| {
                n["type"] == "PGItem"
                    && n["pg"]["getFrame"][0] == 0.0
                    && n["pg"]["getFrame"][3] == 0.0
                    && (n["pg"]["getFrame"][1].as_f64().unwrap() - 7.604297).abs() < 1e-4
            })
            .expect("popup frame")
            .clone()
    };
    let closed = popup(&load("widgets_option_menu_closed.json"));
    assert_eq!(closed["hidden"], true);
    let open = popup(&load("widgets_option_menu_popup_open.json"));
    assert!(
        open.get("hidden").is_none() && open.get("visible").is_none(),
        "popup shown"
    );
    assert_vec(&open["pos"], &[4.2021484, 0.0, 3.325], "popup pos");
}

#[test]
fn overlays_carry_their_title_and_colors() {
    let doc = load("overlay_calculating.json");
    let nodes = nodes_of(&doc);
    let text = nodes
        .iter()
        .find_map(|n| n.get("text").filter(|t| t["text"] == "Calculating shot..."))
        .expect("title text");
    assert_eq!(text["font"], "LABTSECS");
    assert_vec(
        &text["text_color"],
        &[0.0, 0.0, 0.0, 1.0],
        "default text_fg",
    );
    let label = find(nodes, "DirectLabel", None);
    assert_vec(&label["pos"], &[0.0, 0.0, -0.2], "title pos");
    assert_vec(
        &label["scale"],
        &[0.105, 0.105, 0.105],
        "title scale = text_scale * 1.5",
    );
    // the instruction overlays use white text at scale 0.05 * 1.5
    let ins = load("overlay_call_shot_ball.json");
    let l = find(nodes_of(&ins), "DirectLabel", None);
    assert_vec(
        &l["scale"],
        &[0.075, 0.075, 0.075],
        "instruction title scale",
    );
}
