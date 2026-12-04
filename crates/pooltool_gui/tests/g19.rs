//! Package G19: the look-parity tool. The metric and the report are tested on
//! synthetic images (no GPU); the screens come from `fixtures/gui/screens/index.json`.

use std::path::PathBuf;

use pooltool_gui::parity::{ScreenKind, ScreenSpec};
use serde_json::Value;

fn index() -> Vec<Value> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/gui/screens/index.json");
    let text = std::fs::read_to_string(&path).expect("index.json (fixtures/gui/screens)");
    let root: Value = serde_json::from_str(&text).unwrap();
    root["screens"].as_array().unwrap().clone()
}

fn spec(id: &str) -> ScreenSpec {
    ScreenSpec {
        id: id.into(),
        title: String::new(),
        group: String::new(),
        python: false,
        png: None,
        game_type: None,
        table_name: None,
        seed: None,
        graphics: None,
        camera: None,
        scene: None,
        mode: None,
        shots: Vec::new(),
        rack: None,
    }
}

/// CONTRACT.md 10.3 lists 3D-1..6, 3D-7, 3D-8, 3D-9a..e, C-1..C-12 as the screens
/// that need no game: the tool renders exactly these now, and the six screens of the
/// stored cameras with `graphics.shadows = true` (3D-10..15, P04).
#[test]
fn every_scene_and_carom_screen_of_the_index_is_renderable_without_the_game() {
    let screens = index();
    let ids: Vec<&str> = screens.iter().map(|s| s["id"].as_str().unwrap()).collect();
    let kind_count = |k: ScreenKind| ids.iter().filter(|id| spec(id).kind() == k).count();
    assert_eq!(
        kind_count(ScreenKind::Scene3D),
        13 + 6,
        "3D-1..8, 3D-9a..e and the six shadow screens 3D-10..15"
    );
    assert_eq!(kind_count(ScreenKind::Carom), 12);
    assert_eq!(ids.len(), 13 + 6 + 12 + kind_count(ScreenKind::NeedsGame));
}

#[test]
fn scene_entries_carry_what_the_renderer_needs() {
    for s in index() {
        let id = s["id"].as_str().unwrap();
        if spec(id).kind() != ScreenKind::Scene3D {
            continue;
        }
        assert_eq!(s["python"], true, "{id}");
        assert!(s["png"].as_str().unwrap().ends_with(".png"), "{id}");
        assert_eq!(s["size"], serde_json::json!([1400, 875]), "{id}");
        for key in ["cam_hpr", "cam_pos", "fixation_hpr", "fixation_pos"] {
            assert_eq!(s["camera"][key].as_array().unwrap().len(), 3, "{id} {key}");
        }
        for key in [
            "room",
            "floor",
            "table",
            "shader",
            "lights",
            "physical_based_rendering",
        ] {
            assert!(s["settings"]["graphics"][key].is_boolean(), "{id} {key}");
        }
        assert!(s["seed"].is_u64(), "{id}");
        assert!(
            s["game_type"].is_string() && s["table_name"].is_string(),
            "{id}"
        );
    }
}

/// The oracle records the exact system of every scene screen (ball ids, positions,
/// orientations, ballset): the tool renders that system, so the comparison does not
/// measure which numbered ball the port's rack (sorted order, D7) puts where.
#[test]
fn scene_entries_record_the_oracles_system() {
    for s in index() {
        let id = s["id"].as_str().unwrap();
        if spec(id).kind() != ScreenKind::Scene3D {
            continue;
        }
        let balls = s["scene"]["balls"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: no scene"));
        assert!(!balls.is_empty(), "{id}");
        for (bid, b) in balls {
            assert_eq!(b["rvw"].as_array().unwrap().len(), 3, "{id} ball {bid}");
            assert!(b["R"].is_f64(), "{id} ball {bid}");
            for key in ["pos", "sphere"] {
                let q = &b["initial_orientation"][key];
                assert_eq!(q.as_array().unwrap().len(), 4, "{id} ball {bid} {key}");
            }
        }
        assert!(s["scene"]["cue"]["cue_ball_id"].is_string(), "{id}");
    }
}

#[test]
fn carom_screens_have_no_python_counterpart() {
    for s in index() {
        let id = s["id"].as_str().unwrap();
        if spec(id).kind() == ScreenKind::Carom {
            assert_eq!(s["python"], false, "{id}");
            assert!(s["png"].is_null(), "{id}");
            assert!(spec(id).carom_indices().is_some(), "{id}");
        }
    }
}

/// M-1..M-5, H-1..H-4, O-1..O-9, V-1, S-1: the screens the real game and viewer draw.
/// `examples/look_parity.rs` has a script of steps for each of them (the tool exits with
/// code 2 for an id without one, which `--list` makes visible).
#[test]
fn the_game_screens_of_the_index_are_the_twenty_of_the_contract() {
    let mut ids: Vec<String> = index()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .filter(|id| spec(id).kind() == ScreenKind::NeedsGame)
        .collect();
    ids.sort();
    let mut want: Vec<String> = (1..=5)
        .map(|n| format!("M-{n}"))
        .chain((1..=4).map(|n| format!("H-{n}")))
        .chain((1..=9).map(|n| format!("O-{n}")))
        .chain(["V-1".to_string(), "S-1".to_string()])
        .collect();
    want.sort();
    assert_eq!(ids, want);
}

/// What a game screen needs to start from the oracle's own game (P07): every H and O
/// screen carries the system it photographed; the two that play shots (H-3, O-5) carry the
/// system they started the shots from (the earlier screens of the oracle's run had moved
/// balls) and, for each shot, the target, V0 and the cue the aim mode had left at the
/// strike (theta follows the cue avoidance, which the port computes slightly differently).
#[test]
fn game_entries_record_the_system_and_the_shots_they_play() {
    let screens = index();
    for s in &screens {
        let id = s["id"].as_str().unwrap();
        let wants_scene = id.starts_with("H-") || id.starts_with("O-");
        if !wants_scene {
            continue;
        }
        let balls = s["scene"]["balls"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: no scene"));
        assert_eq!(balls.len(), 10, "{id}: nine balls and the cue ball");
        if id == "H-3" || id == "O-5" {
            assert_eq!(
                s["scene_before_shots"]["balls"].as_object().unwrap().len(),
                10,
                "{id}"
            );
            let shots = s["shots"]
                .as_array()
                .unwrap_or_else(|| panic!("{id}: no shots"));
            assert_eq!(shots.len(), 2, "{id}");
            for shot in shots {
                assert!(shot["target"].is_string() && shot["V0"].is_f64(), "{id}");
                for key in ["phi", "theta", "a", "b", "V0"] {
                    assert!(shot["cue"][key].is_f64(), "{id} cue {key}");
                }
            }
        } else {
            assert!(s.get("shots").is_none(), "{id}");
        }
    }
    // H-3 and O-5 play the same shots from the same system
    let by_id = |id: &str| screens.iter().find(|s| s["id"] == id).unwrap();
    assert_eq!(by_id("H-3")["shots"], by_id("O-5")["shots"]);
    assert_eq!(
        by_id("H-3")["scene_before_shots"],
        by_id("O-5")["scene_before_shots"]
    );
}

/// O-9 is the one game screen the port cannot take the way Python did (D3): the tool
/// reports it as a documented deviation, not as a failure.
#[test]
fn the_compile_overlay_is_a_documented_deviation() {
    use pooltool_gui::parity::{Outcome, ScreenResult, render_report};
    assert!(spec("O-9").documented_deviation().is_some());
    for id in ["H-1", "H-3", "O-1", "O-8", "M-1", "3D-1"] {
        assert!(spec(id).documented_deviation().is_none(), "{id}");
    }
    // P10 (D16): the readable menus are an intended deviation of M-2 to M-5
    for id in ["M-2", "M-3", "M-4", "M-5"] {
        assert!(spec(id).documented_deviation().is_some(), "{id}");
    }
    // D18: the classic look of `shader = false` is an intended deviation of 3D-8;
    // the default and the PBR screen stay 1:1.
    assert!(spec("3D-8").documented_deviation().is_some());
    for id in ["3D-2", "3D-7"] {
        assert!(spec(id).documented_deviation().is_none(), "{id}");
    }
    let result = ScreenResult {
        id: "O-9".into(),
        title: "compile overlay".into(),
        outcome: Outcome::Deviation("no warm-up simulation".into()),
        side_by_side: Some("O-9-side.png".into()),
        port_png: Some("O-9.png".into()),
    };
    assert!(result.is_ok());
    let report = render_report(&[result], true);
    assert!(
        report.contains("documented deviation: no warm-up simulation"),
        "{report}"
    );
}
