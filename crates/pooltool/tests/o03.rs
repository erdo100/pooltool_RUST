//! Tests of the mode traces (package O03): `fixtures/gui/traces/`.
//!
//! The traces are reference data for the GUI packages (G06, G12 to G16). This file checks that
//! the data is complete and self-consistent, and pins the facts the traces were made to settle
//! (CONTRACT.md 12.1: Q-GU12 and Q-GU15, plus the quirks the traces turned up). It also holds the
//! reference decoder of the frame format (`Replay`), which the GUI tests can copy.
//!
//! Format: `fixtures/gui/traces/README.md`.

use std::collections::BTreeMap;

use pooltool::testkit::fixtures::{Value, load_json};

const SUB: &str = "gui/traces";

fn index() -> Value {
    load_json(&format!("{SUB}/index.json"))
}

fn trace(name: &str) -> Value {
    load_json(&format!("{SUB}/{name}.json"))
}

/// Flattened state of a trace, frame by frame: `set` overwrites paths, `del` removes them.
struct Replay<'a> {
    frames: &'a Vec<Value>,
    state: BTreeMap<String, Value>,
    next: usize,
}

impl<'a> Replay<'a> {
    fn new(trace: &'a Value) -> Self {
        Replay {
            frames: trace["frames"].as_array().expect("frames"),
            state: BTreeMap::new(),
            next: 0,
        }
    }

    /// Apply the next frame; returns it.
    fn advance(&mut self) -> Option<&'a Value> {
        let fr = self.frames.get(self.next)?;
        assert_eq!(
            fr["f"].as_u64(),
            Some(self.next as u64),
            "frame numbers run 0, 1, 2, ..."
        );
        if let Some(set) = fr.get("set") {
            for (k, v) in set.as_object().expect("set is an object") {
                self.state.insert(k.clone(), v.clone());
            }
        }
        if let Some(del) = fr.get("del") {
            for k in del.as_array().expect("del is a list") {
                self.state.remove(k.as_str().expect("path"));
            }
        }
        self.next += 1;
        Some(fr)
    }

    fn str(&self, path: &str) -> Option<&str> {
        self.state.get(path).and_then(|v| v.as_str())
    }

    fn bool(&self, path: &str) -> Option<bool> {
        self.state.get(path).and_then(|v| v.as_bool())
    }

    fn has_text(&self, text: &str) -> bool {
        let prefix = format!("ui2d.t/{text}/");
        self.state.keys().any(|k| k.starts_with(&prefix))
    }
}

/// (frame, mode) every time the mode changes.
fn mode_timeline(trace: &Value) -> Vec<(u64, String)> {
    let mut r = Replay::new(trace);
    let mut out: Vec<(u64, String)> = vec![];
    while let Some(fr) = r.advance() {
        let mode = r.str("mode").unwrap_or("").to_string();
        if out.last().map(|(_, m)| m != &mode).unwrap_or(true) {
            out.push((fr["f"].as_u64().unwrap(), mode));
        }
    }
    out
}

fn modes(trace: &Value) -> Vec<String> {
    mode_timeline(trace).into_iter().map(|(_, m)| m).collect()
}

#[test]
fn index_lists_every_trace_with_its_frames() {
    let idx = index();
    assert_eq!(idx["format"], 1);
    let scenarios = idx["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 20, "{} scenarios", scenarios.len());
    for sc in scenarios {
        let name = sc["name"].as_str().unwrap();
        let t = trace(name);
        assert_eq!(t["meta"]["name"], sc["name"]);
        let frames = t["frames"].as_array().unwrap();
        assert_eq!(
            frames.len() as u64,
            sc["frames_run"].as_u64().unwrap(),
            "{name}"
        );
        assert!(!frames.is_empty(), "{name}");
        let ended = sc["ended_by"].as_str().unwrap();
        assert!(
            ["frames", "exit", "exception", "stop"].contains(&ended),
            "{name}: {ended}"
        );
    }
}

#[test]
fn every_trace_replays_with_consistent_frames() {
    let idx = index();
    for sc in idx["scenarios"].as_array().unwrap() {
        let name = sc["name"].as_str().unwrap();
        let t = trace(name);
        let mut r = Replay::new(&t);
        let mut n = 0;
        while r.advance().is_some() {
            n += 1;
            // the group paths every frame must have after the first one
            assert!(r.state.contains_key("mode"), "{name} frame {n}: no mode");
            assert!(
                r.state.contains_key("keymap")
                    || r.state.keys().any(|k| k.starts_with("keymap."))
                    || r.str("mode") == Some("none"),
                "{name}"
            );
        }
        assert_eq!(n, t["frames"].as_array().unwrap().len());
        // inputs point at real frames
        for inp in t["input"].as_array().unwrap() {
            assert!(inp["f"].as_u64().unwrap() < t["meta"]["frames_planned"].as_u64().unwrap());
        }
    }
}

/// Every binding row of `port/keys.md` B.1 is exercised by at least one scenario.
#[test]
fn every_row_of_keys_md_is_covered() {
    let idx = index();
    let cov = idx["coverage"].as_array().unwrap();
    let keys_md = std::fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../port/keys.md"),
    )
    .expect("port/keys.md");
    let mut in_b1 = false;
    let mut rows = 0;
    for line in keys_md.lines() {
        if line.starts_with("## B.1") {
            in_b1 = true;
            continue;
        }
        if line.starts_with("## B.2") {
            break;
        }
        if in_b1 && line.starts_with('|') {
            let first = line.trim_matches('|').split('|').next().unwrap().trim();
            if first != "Mode" && !first.chars().all(|c| c == '-') {
                rows += 1;
            }
        }
    }
    assert_eq!(cov.len(), rows, "index.json lists every row of keys.md B.1");
    for c in cov {
        assert!(
            !c["scenarios"].as_array().unwrap().is_empty(),
            "no scenario covers {}",
            c["row"]
        );
    }
}

/// Q-GU12: the game over screen is entered inside `ShotMode.exit`, in the middle of the change
/// to aim. The mode `game_over` is never the mode of a frame; the overlay stays up.
#[test]
fn q_gu12_game_over_is_entered_inside_the_change_to_aim() {
    let t = trace("game_over");
    let m = modes(&t);
    assert!(!m.iter().any(|x| x == "game_over"), "{m:?}");
    assert_eq!(m, ["menu", "aim", "calculate", "shot", "aim", "menu"]);

    let mut r = Replay::new(&t);
    let mut seen_over_in_aim = false;
    let mut seen_over_in_menu = false;
    while r.advance().is_some() {
        let over = r.has_text("Game over! Player 1 wins!");
        match r.str("mode") {
            Some("aim") if over => {
                seen_over_in_aim = true;
                assert_eq!(r.bool("game.shot_info.game_over"), Some(true));
                assert_eq!(r.str("last_mode"), Some("shot"));
                assert!(r.has_text("Points\n"));
            }
            Some("menu") if over => seen_over_in_menu = true,
            _ => {}
        }
    }
    assert!(seen_over_in_aim, "the overlay is shown over the aim mode");
    assert!(
        seen_over_in_menu,
        "and never hidden: it is still there in the main menu"
    );
}

/// Q-GU15: the key `n` thrown while an entry has focus starts the game.
#[test]
fn q_gu15_n_in_a_focused_entry_starts_the_game() {
    let t = trace("menu_n_in_entry");
    assert_eq!(modes(&t), ["menu", "aim"]);
    let desc = t["meta"]["description"].as_str().unwrap();
    assert!(desc.contains("does not suppress key events"));
}

#[test]
fn pick_ball_mode_raises_on_its_first_task_run() {
    for name in ["pick_ball_aim", "view_mode"] {
        let t = trace(name);
        assert_eq!(t["meta"]["ended_by"], "exception", "{name}");
        let last = t["frames"].as_array().unwrap().last().unwrap();
        assert!(
            last["exception"]
                .as_str()
                .unwrap()
                .starts_with("NotImplementedError")
        );
        assert_eq!(modes(&t).last().unwrap(), "pick_ball");
    }
}

/// Escape in call-shot and in ball-in-hand mode closes the scene first and then leaves the mode,
/// which dereferences the removed nodes: the program raises.
#[test]
fn escape_in_call_shot_and_ball_in_hand_raises() {
    let t = trace("call_shot_escape");
    assert_eq!(t["meta"]["ended_by"], "exception");
    assert!(
        t["frames"].as_array().unwrap().last().unwrap()["exception"]
            .as_str()
            .unwrap()
            .starts_with("AttributeError")
    );
    let t = trace("ball_in_hand_nine");
    assert_eq!(t["meta"]["ended_by"], "exception");
    assert!(
        t["frames"].as_array().unwrap().last().unwrap()["exception"]
            .as_str()
            .unwrap()
            .starts_with("KeyError")
    );
}

/// The camera slot modes add no `shared_task` (the one of the mode they came from is still
/// registered while it runs), so escape does nothing in them.
#[test]
fn escape_does_nothing_in_the_camera_slot_modes() {
    let t = trace("cam_slots");
    let mut r = Replay::new(&t);
    while r.advance().is_some() {
        if matches!(r.str("mode"), Some("cam_save") | Some("cam_load")) {
            let tasks = r.state["tasks"].as_array().unwrap();
            assert!(!tasks.iter().any(|x| x == "shared_task"));
        }
    }
}

/// Without a delay the simulation chain finishes inside the frame of the shot, so calculate mode
/// lasts one frame; `calculate_keys` holds it for 30 frames.
#[test]
fn calculate_mode_lasts_as_long_as_the_simulation() {
    let t = trace("shot_cycle");
    let tl = mode_timeline(&t);
    let calc = tl.iter().position(|(_, m)| m == "calculate").unwrap();
    assert_eq!(tl[calc + 1].1, "shot");
    assert_eq!(tl[calc + 1].0 - tl[calc].0, 1);

    let t = trace("calculate_keys");
    let tl = mode_timeline(&t);
    let calc = tl.iter().position(|(_, m)| m == "calculate").unwrap();
    assert_eq!(tl[calc + 1].1, "shot");
    assert_eq!(tl[calc + 1].0 - tl[calc].0, 30);
    let mut r = Replay::new(&t);
    let mut overlay_at = None;
    while let Some(fr) = r.advance() {
        if overlay_at.is_none() && r.has_text("Calculating shot...") {
            overlay_at = fr["f"].as_u64();
        }
    }
    // shown once the task is older than 0.25 s (12 frames at 45 fps)
    let start = tl[calc].0;
    assert!(overlay_at.unwrap() - start >= 12, "{overlay_at:?} {start}");
}

#[test]
fn the_shot_viewer_traces_end_with_stop() {
    for name in ["viewer_single", "viewer_multi"] {
        let t = trace(name);
        assert_eq!(t["meta"]["kind"], "viewer");
        assert_eq!(t["meta"]["ended_by"], "stop", "{name}");
        assert_eq!(modes(&t).first().unwrap(), "shot");
    }
}

#[test]
fn window_events_end_in_purgatory_and_the_click_resumes() {
    let t = trace("purgatory");
    assert_eq!(modes(&t), ["menu", "aim", "purgatory", "aim"]);
    let mut r = Replay::new(&t);
    let mut resized = false;
    while let Some(fr) = r.advance() {
        if let Some(reqs) = fr.get("window_requests") {
            resized |= reqs
                .as_array()
                .unwrap()
                .iter()
                .any(|q| q.get("size").is_some());
        }
    }
    assert!(resized, "window_task asked for a corrected size");
}
