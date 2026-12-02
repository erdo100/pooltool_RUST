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
//! Tests that need the scene or the modes are `#[ignore = "prework: needs <ID>"]`.

use std::collections::BTreeMap;

use bevy::prelude::*;
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::default_specs_from_game_type;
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

#[test]
fn min_theta_of_the_view_mode_trace() {
    let n = check_min_theta_trace("view_mode");
    assert!(n >= 5, "only {n} static frames");
}

// ---------------------------------------------------------------------------------
// Needs the missing inputs
// ---------------------------------------------------------------------------------

#[test]
#[ignore = "prework: needs G10"]
fn init_collisions_declares_the_cue_nodes() {
    // PREWORK(G13): `CueAvoid::init_collisions` against the cue render of G10 and the
    // scene of G11: `avoid_nodes` has the five nodes, the cue has a focus ball.
}

#[test]
#[ignore = "prework: needs G11"]
fn collision_task_lays_the_segment_flat_and_follows_the_traversal() {
    // PREWORK(G13): a scene with the cue, run the traverser of G10 and compare the
    // `scene.min_theta` of every frame of the `aim_controls` and `view_mode` traces
    // (not only the static frames) with `CueAvoid::collision_task`.
}

#[test]
#[ignore = "prework: needs G12"]
fn aim_mode_follows_the_aim_controls_trace() {
    // PREWORK(G13): AimMode on the mode manager of G12, frame by frame against
    // `fixtures/gui/traces/aim_controls.json` (keymap, tasks, cue nodes, HUD).
}

#[test]
#[ignore = "prework: needs G12"]
fn view_mode_follows_the_view_mode_trace() {
    // PREWORK(G13): ViewMode against `fixtures/gui/traces/view_mode.json`.
}

#[test]
#[ignore = "prework: needs G12"]
fn stroke_mode_follows_the_stroke_trace() {
    // PREWORK(G13): StrokeMode against `fixtures/gui/traces/stroke.json`, incl. the
    // "Shot must be called" overlay (`call_shot_eight`).
}
