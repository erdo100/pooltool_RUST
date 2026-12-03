//! Package G16: the whole game flow against the mode traces of O03
//! (`fixtures/gui/traces`, `fixtures/gui/traces/README.md`).
//!
//! The real [`Game`] (or [`ShotViewer`]) runs headless on the frame clock of the trace
//! (1/45 s per frame, three ticks before the first step like Panda's start-up). The
//! input of the script (events, pointer, focus, resize) is fed frame by frame, and after
//! each frame the discrete state of the app is compared with the state of the trace:
//!
//! mode, last mode, stroked-from mode, the registered events, the pooltool tasks, the
//! keymap of the current mode, the window focus, the scene (rendered, systems, active
//! index, simulated, parallel, playback state, loop and speed), the HUD and the game
//! (players, active player, score).
//!
//! What is not compared and why: positions of balls, cue and camera, the HUD texts and
//! the 2D scene graph (`ui2d.*`, `scene.balls.*`, `camera.*`, `hud.*` text): the modes
//! of G12 to G15 have their own tests against them (`tests/g13.rs` and others), the
//! racks are made by the layouts of the core (their tests), and the traces of the
//! simulation depend on those. The widget interactions of `menu_gui` (`gui`) are not
//! replayed (see the test of that name).

#[path = "g16/common.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use common::{Rig, simulated_example};
use pooltool::config::{Settings, settings};
use pooltool::game::datatypes::GameType;
use pooltool::system::MultiSystem;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool_gui::animate::{
    ShotViewer, attach_ruleset, attach_system, create_system_from, with_game,
};
use pooltool_gui::camera::Camera;
use pooltool_gui::globals::Global;
use pooltool_gui::hud::Hud;
use pooltool_gui::menu::_datatypes::MenuElement;
use pooltool_gui::menu::MenuRegistry;
use pooltool_gui::modes::calculate::SimulationHold;
use pooltool_gui::modes::cam_load::CamLoadMode;
use pooltool_gui::modes::cam_save::CamSaveMode;
use pooltool_gui::modes::datatypes::{Mode, current_mode, get_keymap, with_mgr, with_mode};
use pooltool_gui::modes::shot::ShotMode;
use pooltool_gui::mouse::Mouse;
use pooltool_gui::objects::datatypes::Render;
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::panda::directgui::item;
use pooltool_gui::panda::directgui::option_menu::{
    B1PRESS, B1RELEASE, ENTER, EXIT, WITHIN, WITHOUT, set_item,
};
use pooltool_gui::panda::directgui::widget::Widget;
use pooltool_gui::panda::window::WindowMouseMode;
use pooltool_gui::panda::{Ctx, PandaRuntime};
use pooltool_gui::playback::PlaybackState;
use pooltool_gui::scene::SceneController;

/// The names Panda's own tasks have in the traces; every other name is pooltool's.
const PANDA_TASKS: [&str; 9] = [
    "audioLoop",
    "collisionLoop",
    "dataLoop",
    "eventManager",
    "garbageCollectStates",
    "igLoop",
    "ivalLoop",
    "resetPrevTransform",
    "simplepbr update",
];

/// The seed of the generator of the traces.
const TRACE_SEED: i128 = 20260101;

/// How long the replay waits for the simulation thread (the real game has no thread in
/// the traces: "calculate lasts one frame").
const SIMULATION_WAIT: std::time::Duration = std::time::Duration::from_millis(400);

#[derive(Debug, Clone, Default)]
struct Input {
    frame: usize,
    events: Vec<String>,
    mouse: Option<(f64, f64)>,
    focus: Option<bool>,
    resize: Option<(u32, u32)>,
    gui: Vec<Value>,
}

struct Trace {
    meta: Value,
    inputs: Vec<Input>,
    /// The accumulated state after each frame, and what else the frame says.
    frames: Vec<(BTreeMap<String, Value>, Value)>,
}

fn load_trace(name: &str) -> Trace {
    let doc = load_json(&format!("gui/traces/{name}.json"));
    let strings = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| a.iter().map(|s| s.as_str().unwrap().to_owned()).collect())
            .unwrap_or_default()
    };
    let inputs = doc["input"]
        .as_array()
        .expect("input")
        .iter()
        .map(|i| Input {
            frame: i["f"].as_u64().unwrap() as usize,
            events: strings(&i["events"]),
            mouse: i["mouse"]
                .as_array()
                .map(|m| (m[0].as_f64().unwrap(), m[1].as_f64().unwrap())),
            focus: i["focus"].as_bool(),
            resize: i["resize"]
                .as_array()
                .map(|r| (r[0].as_u64().unwrap() as u32, r[1].as_u64().unwrap() as u32)),
            gui: i["gui"].as_array().cloned().unwrap_or_default(),
        })
        .collect();
    let mut state: BTreeMap<String, Value> = BTreeMap::new();
    let mut frames = Vec::new();
    for frame in doc["frames"].as_array().expect("frames") {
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
        frames.push((state.clone(), frame.clone()));
    }
    Trace {
        meta: doc["meta"].clone(),
        inputs,
        frames,
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn names(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().map(text).collect())
        .unwrap_or_default()
}

/// A mode as the trace has it: its name, `null` between modes.
fn mode_value(mode: Option<Mode>) -> Value {
    mode.map_or(Value::Null, |m| Value::String(m.value().to_owned()))
}

/// Task names that Panda has (and the trace lists), or that only the port has.
fn is_pooltool_task(name: &str) -> bool {
    // `LerpFunctionInterval-...-play` are the tasks of Panda's started intervals (the
    // fade of the ball highlights); the port samples its intervals (port/gui.md 1).
    !PANDA_TASKS.contains(&name)
        && !RUST_ONLY_TASKS.contains(&name)
        && !name.starts_with("LerpFunctionInterval-")
}

/// The tasks of the port that have no name in the trace: `shot_playback_ival` is the
/// `ivalLoop` of Panda (the playback's interval step); `pgMouse` and `pgSync` are
/// the mouse watcher and the cull traversal of Panda's C++ (the first menu installs
/// them, P02).
const RUST_ONLY_TASKS: [&str; 3] = ["shot_playback_ival", "pgMouse", "pgSync"];

/// Whether an event is one of DirectGui's widgets (`click-mouse1-pg11`, `adjust-pg6`,
/// `enter-pg4`...): the traces list key, mouse and message events only.
fn is_widget_event(name: &str) -> bool {
    match name.rfind("-pg") {
        Some(i) => name[i + 3..].chars().all(|c| c.is_ascii_digit()) && i + 3 < name.len(),
        None => false,
    }
}

/// What the trace's settings overrides mean: `{"gameplay": {"game_type": "Nine Ball",
/// "enforce_rules": true}}` is all the scripts use.
fn apply_overrides(overrides: &Value) {
    settings()
        .write(|s| {
            *s = Settings::default();
            if let Some(gameplay) = overrides["gameplay"].as_object() {
                for (key, value) in gameplay {
                    match key.as_str() {
                        "game_type" => {
                            s.gameplay.game_type =
                                GameType::from_value(value.as_str().unwrap()).expect("a game type");
                        }
                        "enforce_rules" => s.gameplay.enforce_rules = value.as_bool().unwrap(),
                        other => panic!("trace setting gameplay.{other} is not handled"),
                    }
                }
            }
        })
        .unwrap();
}

/// Puts the default settings back (a trace may change them through the menu).
struct RestoreSettings;

impl Drop for RestoreSettings {
    fn drop(&mut self) {
        let _ = settings().write(|s| *s = Settings::default());
    }
}

impl Drop for Replay {
    /// A thread that is still held (a replay that failed early) must not wait for ever.
    fn drop(&mut self) {
        if let Some(hold) = &self.hold {
            hold.0.store(false, Ordering::SeqCst);
        }
    }
}

/// A replay of one trace.
struct Replay {
    rig: Rig,
    trace: Trace,
    name: String,
    /// The frames compared so far.
    compared: usize,
    /// The frame time at which the current stroke began (the stroke clock of the cue is
    /// bound to the frame clock, like in the trace generator).
    stroke_t0: Option<f64>,
    _restore: RestoreSettings,
    viewer: Option<ShotViewer>,
    /// The scenarios with `sim_delay_frames` hold `run_simulation` back: the gate of the
    /// simulation thread, closed from the start (see [`Replay::release_simulation`]).
    hold: Option<SimulationHold>,
    /// How many frames in a row `run_simulation` existed at their end.
    simulation_frames: usize,
}

impl Replay {
    fn new(name: &str) -> Replay {
        let trace = load_trace(name);
        let dt = trace.meta["dt"].as_f64().unwrap();
        let mut rig = Rig::new(dt);
        let restore = RestoreSettings;
        apply_overrides(&trace.meta["settings"]);

        // The mouse's helper clock is manual (the replay sets it every frame), and its
        // reading step is the one the oracle models (`mouse_read_step`).
        let mut helper = Clock::manual();
        helper.set_mode(ClockMode::NonRealTime);
        helper.set_dt(-1e-5);
        helper.tick();
        rig.app.world_mut().resource_mut::<Global>().mouse = Mouse::with_clock(helper);

        // "Seeds: `random.seed(20260101)` and `np.random.seed(20260101)` before the game is
        // built" (README of the traces): the core's generators are Python's, so the racks
        // of the games the trace starts are the ones it has.
        pooltool::compat::py_random::seed(TRACE_SEED);
        pooltool::ptmath::compat::random::seed(TRACE_SEED as u32);

        let kind = trace.meta["kind"].as_str().unwrap().to_owned();
        let mut viewer = None;
        if kind == "game" {
            rig.game();
            match trace.meta["setup"].as_str() {
                Some("game_over") => {
                    // `Game.attach_system` / `attach_ruleset` before `enter-game`
                    // (the balls of `setup_info`: only the cue ball and the 9).
                    let info = &trace.meta["setup_info"];
                    let (game, mut shot) =
                        create_system_from(&settings().gameplay().unwrap()).unwrap();
                    let balls = info["balls"].as_object().expect("balls");
                    shot.balls.retain(|id, _| balls.contains_key(id));
                    for (id, pos) in balls {
                        let p = pos.as_array().unwrap();
                        let ball = shot.balls.get_mut(id).expect("a ball of the rack");
                        ball.state.rvw[0] = [
                            p[0].as_f64().unwrap(),
                            p[1].as_f64().unwrap(),
                            ball.state.rvw[0][2],
                        ];
                    }
                    attach_system(&mut rig.ctx(), shot);
                    attach_ruleset(game);
                }
                None => {}
                Some(other) => panic!("setup {other}"),
            }
            // Panda's start-up ticks the clock twice before the first step.
            rig.tick_clock(2);
        } else {
            let v = rig.viewer();
            let shots = match trace.meta["setup"].as_str().unwrap() {
                "single" => MultiSystem::from_systems(vec![simulated_example(2.0)]),
                "multi" => MultiSystem::from_systems(vec![
                    simulated_example(1.5),
                    simulated_example(3.0),
                    simulated_example(2.2),
                ]),
                other => panic!("setup {other}"),
            };
            let mut v = v;
            rig.tick_clock(3);
            v.show(
                &mut rig.ctx(),
                (&shots).into(),
                "Press <esc> to continue program execution",
                None,
            )
            .unwrap();
            viewer = Some(v);
        }
        let hold = (trace.meta["sim_delay_frames"].as_u64().unwrap_or(0) > 0).then(|| {
            let hold = SimulationHold(Arc::new(AtomicBool::new(true)));
            rig.ctx().global().register(hold.clone());
            hold
        });
        Replay {
            rig,
            trace,
            name: name.to_owned(),
            compared: 0,
            stroke_t0: None,
            _restore: restore,
            viewer,
            hold,
            simulation_frames: 0,
        }
    }

    /// Opens the gate of the simulation thread in the frame where Python's task ends. The
    /// traces hold `run_simulation` back for `sim_delay_frames` (30) frames of its own
    /// `task.time`; the task, added in frame 10, is gone at the end of frame 39 in all three
    /// (`calculate_keys`, `calculate_escape`, `purgatory_calculate`), so the thread is
    /// released when `sim_delay_frames - 1` frames have ended with the task present.
    /// Returns whether the thread is free to run.
    fn release_simulation(&mut self) -> bool {
        let Some(hold) = &self.hold else {
            return true;
        };
        let delay = self.trace.meta["sim_delay_frames"].as_u64().unwrap() as usize;
        if self.simulation_frames + 1 >= delay {
            hold.0.store(false, Ordering::SeqCst);
        }
        !hold.0.load(Ordering::SeqCst)
    }

    fn ended_by(&self) -> String {
        text(&self.trace.meta["ended_by"])
    }

    /// Feeds the script of frame `f`.
    fn feed(&mut self, f: usize) {
        let time = {
            let mut ctx = self.rig.ctx();
            ctx.clock().frame_time()
        };
        {
            let mut ctx = self.rig.ctx();
            ctx.global().mouse.clock_mut().set_real_time(time);
        }
        if let Some(t0) = self.stroke_t0 {
            let mut clock = Clock::manual();
            clock.set_real_time(time - t0);
            self.rig.with_scene(|_, scene| {
                scene.system_mut().cue.stroke_clock = clock;
            });
        }
        let inputs: Vec<Input> = self
            .trace
            .inputs
            .iter()
            .filter(|i| i.frame == f)
            .cloned()
            .collect();
        for input in inputs {
            {
                let mut ctx = self.rig.ctx();
                let mut global = ctx.global();
                if let Some((x, y)) = input.mouse {
                    global.mouse.watcher.has_mouse = true;
                    global.mouse.watcher.x = x as f32;
                    global.mouse.watcher.y = y as f32;
                }
                if let Some(focus) = input.focus {
                    global.win.foreground = focus;
                }
                if let Some((w, h)) = input.resize {
                    global.win.set_size_from_system(w, h);
                }
            }
            for event in &input.events {
                self.rig.throw(event);
            }
            for op in &input.gui {
                self.do_gui(f, op);
            }
        }
    }

    /// The widget a script step names: a button of the camera slot overlay
    /// (`slot:<n>`) or an element of the current menu (`find_menu_item` of the trace
    /// generator: a button by its text, `info:<text>`, `back`, a checkbox, dropdown or
    /// input by its name).
    fn find_widget(&mut self, target: &str) -> (Widget, Vec<String>) {
        if let Some(n) = target.strip_prefix("slot:") {
            let index: usize = n.parse().expect("a slot number");
            let mut ctx = self.rig.ctx();
            let buttons = match current_mode(&mut ctx) {
                Some(Mode::cam_load) => {
                    with_mode::<CamLoadMode, _>(&mut ctx, Mode::cam_load, |m| {
                        m.cam_load_slots
                            .as_ref()
                            .map(|o| o.button_widgets().to_vec())
                    })
                }
                Some(Mode::cam_save) => {
                    with_mode::<CamSaveMode, _>(&mut ctx, Mode::cam_save, |m| {
                        m.cam_save_slots
                            .as_ref()
                            .map(|o| o.button_widgets().to_vec())
                    })
                }
                other => panic!("slot buttons in mode {other:?}"),
            }
            .flatten()
            .expect("the overlay of the slot buttons");
            return (buttons[index - 1], Vec::new());
        }
        let world = self.rig.app.world();
        let menu = MenuRegistry::get_current_menu(world).expect("no menu is shown");
        let info = target.strip_prefix("info:");
        for element in &menu.base().elements.elements {
            match element {
                MenuElement::Button(b) => {
                    if target == b.text {
                        return (b.button, Vec::new());
                    }
                    if info == Some(b.text.as_str())
                        && let Some(w) = b.info_button
                    {
                        return (w, Vec::new());
                    }
                }
                MenuElement::BackButton(b) if target == "back" => return (b.button, Vec::new()),
                MenuElement::Checkbox(c) => {
                    if target == c.name {
                        return (c.checkbox, Vec::new());
                    }
                    if info == Some(c.name.as_str())
                        && let Some(w) = c.info_button
                    {
                        return (w, Vec::new());
                    }
                }
                MenuElement::Dropdown(d) => {
                    if target == d.name {
                        return (d.dropdown, d.options.clone());
                    }
                    if info == Some(d.name.as_str())
                        && let Some(w) = d.info_button
                    {
                        return (w, Vec::new());
                    }
                }
                MenuElement::Input(i) => {
                    if target == i.name {
                        return (i.direct_entry, Vec::new());
                    }
                    if info == Some(i.name.as_str())
                        && let Some(w) = i.info_button
                    {
                        return (w, Vec::new());
                    }
                }
                _ => {}
            }
        }
        panic!("menu item {target:?} not found");
    }

    /// One scripted widget interaction: what the MouseWatcher would have caused. The
    /// events the item would throw are sent (the handlers of DirectGui and of the menus
    /// run as they do), `select` picks a dropdown entry, `focus` and `set_text` work on
    /// an entry, `commit` is its accept event.
    fn do_gui(&mut self, f: usize, op: &Value) {
        let kind = op["op"].as_str().unwrap();
        let target = op["target"].as_str().unwrap();
        let (widget, options) = self.find_widget(target);
        let id = |rig: &Rig, prefix: &str| item::item(rig.app.world(), widget.0).event(prefix);
        let events: Vec<String> = match kind {
            "enter" | "within" => vec![id(&self.rig, ENTER), id(&self.rig, WITHIN)],
            "exit" | "without" => vec![id(&self.rig, EXIT), id(&self.rig, WITHOUT)],
            "click" => vec![
                id(&self.rig, ENTER),
                id(&self.rig, WITHIN),
                id(&self.rig, B1PRESS),
                id(&self.rig, B1RELEASE),
                id(&self.rig, "click-mouse1-"),
            ],
            "commit" => vec![id(&self.rig, "accept-enter-")],
            _ => Vec::new(),
        };
        match kind {
            "select" => {
                // `widget["items"].index(value)`: the items of the dropdown.
                let value = op["value"].as_str().unwrap().to_owned();
                let index = options
                    .iter()
                    .position(|i| *i == value)
                    .unwrap_or_else(|| panic!("frame {f}: {value} is not an item of {target}"));
                let mut ctx = self.rig.ctx();
                set_item(&mut ctx, widget.0, index, true);
            }
            "focus" => {
                let focus = op["value"].as_bool().unwrap_or(true);
                widget.set_entry_focus(self.rig.app.world_mut(), focus);
            }
            "set_text" => {
                let text = op["value"].as_str().unwrap();
                widget.set_entry_text(self.rig.app.world_mut(), text);
            }
            _ => {}
        }
        for event in events {
            self.rig.send(&event);
        }
    }

    /// Runs frame `f`: feeds it, steps, and compares. Returns the mismatches, and
    /// whether the app asked to exit.
    fn step(&mut self, f: usize) -> (Vec<String>, bool) {
        if std::env::var_os("G16_VERBOSE").is_some() {
            eprintln!("{}: frame {f}", self.name);
        }
        let time = self.rig.ctx().clock().frame_time();
        let raises = self.trace.frames[f].1["exception"]
            .as_str()
            .map(str::to_owned);
        let stepped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.feed(f);
            if self.rig.has_task("run_simulation") && self.release_simulation() {
                // The simulation of the trace ran in the first poll; a thread needs a
                // moment.
                std::thread::sleep(SIMULATION_WAIT);
            }
            self.rig.frames(1);
        }));
        if self.rig.has_task("run_simulation") {
            self.simulation_frames += 1;
        } else {
            self.simulation_frames = 0;
        }
        if let Some(exception) = raises {
            // An exception of a task ends the trace in its frame. A panic is the port's
            // exception (the tasks of the modes panic where Python raises).
            let bad = if stepped.is_err() {
                Vec::new()
            } else {
                vec![format!(
                    "frame {f}: the trace raises {exception}, the port does not"
                )]
            };
            self.compared += 1;
            return (bad, true);
        }
        if let Err(payload) = stepped {
            std::panic::resume_unwind(payload);
        }
        // Track the stroke clock for the next frame.
        if observe_mode(&mut self.rig) == Some(Mode::stroke) {
            self.stroke_t0.get_or_insert(time);
        } else {
            self.stroke_t0 = None;
        }
        let exited = self.rig.app.should_exit().is_some();
        let bad = self.compare(f, exited);
        self.compared += 1;
        (bad, exited)
    }

    fn compare(&mut self, f: usize, exited: bool) -> Vec<String> {
        let (mut expected, frame) = self.trace.frames[f].clone();
        if let Some(tasks) = expected.get("tasks").cloned() {
            expected.insert(
                "tasks".to_owned(),
                json_list(
                    names(Some(&tasks))
                        .into_iter()
                        .filter(|n| is_pooltool_task(n)),
                ),
            );
        }
        let mut mine = observe(&mut self.rig);
        if mine["mode"] == "calculate" {
            // The trace has no thread: the simulation ran in the first poll, in the
            // frame the mode was entered. The thread of the port delivers its result
            // in the next frame, where the mode changes at once like the trace's.
            for map in [&mut mine, &mut expected] {
                map.remove("scene.simulated");
                if let Some(tasks) = map.get("tasks").cloned() {
                    map.insert(
                        "tasks".to_owned(),
                        json_list(
                            names(Some(&tasks))
                                .into_iter()
                                .filter(|n| n != "run_simulation"),
                        ),
                    );
                }
            }
        }
        for map in [&mut mine, &mut expected] {
            normalize_ball_ids(map);
        }
        let mut bad = Vec::new();
        let expect_exit = frame["exit"].as_str().is_some()
            || (f + 1 == self.trace.frames.len() && self.ended_by() == "stop");
        if expect_exit != exited {
            bad.push(format!(
                "frame {f}: exit is {exited}, the trace has {expect_exit}"
            ));
        }
        for (path, value) in &mine {
            let Some(want) = expected.get(path) else {
                // Paths the trace does not have are the keymap of no mode, the playback
                // of no scene and so on: they must be absent in mine too.
                bad.push(format!("frame {f}: {path} = {value}, the trace has none"));
                continue;
            };
            if !same(path, want, value) {
                if want.is_array() && value.is_array() && !path.starts_with("scene.balls") {
                    // The lists of names: say what differs.
                    let (a, b) = (names(Some(value)), names(Some(want)));
                    bad.push(format!(
                        "frame {f}: {path}: only in the port {:?}, only in the trace {:?}",
                        a.difference(&b).collect::<Vec<_>>(),
                        b.difference(&a).collect::<Vec<_>>()
                    ));
                } else {
                    let (v, w) = (value.to_string(), want.to_string());
                    let cut = |s: &str| s.chars().take(160).collect::<String>();
                    bad.push(format!(
                        "frame {f}: {path} is {}, the trace has {}",
                        cut(&v),
                        cut(&w)
                    ));
                }
            }
        }
        for path in expected.keys() {
            if COMPARED_PREFIXES
                .iter()
                .any(|p| path == p || path.starts_with(&format!("{p}.")))
                && !mine.contains_key(path)
                && !expected[path].is_null()
            {
                bad.push(format!(
                    "frame {f}: {path} is missing (the trace has {})",
                    expected[path]
                ));
            }
        }
        bad
    }

    /// Runs the whole script and returns the mismatches.
    fn run(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        let frames = self.trace.frames.len();
        for f in 0..frames {
            let (bad, exited) = self.step(f);
            all.extend(bad);
            if all.len() > 30 {
                break;
            }
            if exited {
                break;
            }
        }
        all
    }
}

/// The paths of the trace that are compared: a path under one of them that the trace has
/// and the app has not is a mismatch.
const COMPARED_PREFIXES: [&str; 19] = [
    "scene.balls_other",
    "mode",
    "last_mode",
    "stroked_from",
    "events",
    "tasks",
    "keymap",
    "window.foreground",
    "scene.rendered",
    "scene.systems",
    "scene.active_index",
    "scene.simulated",
    "scene.parallel",
    "scene.playback_speed",
    "scene.playback.state",
    "hud.initialized",
    "game.players",
    "game.active_idx",
    "shot_view_only",
];

/// The racks of the port have the positions of Python's but not always the ids: where a
/// blueprint allows several ids, Python picks `random.choice(list(set))`, whose order
/// depends on string hashing, and the port picks from the sorted order (D7 of
/// `layouts.rs`). What belongs to one id (`scene.balls.<id>`, `update_shadow_<id>`)
/// is therefore compared as a whole: the positions of the balls other than the cue
/// ball as a set, the shadow tasks as a number.
fn normalize_ball_ids(map: &mut BTreeMap<String, Value>) {
    let mut positions: Vec<Vec<f64>> = Vec::new();
    let keys: Vec<String> = map
        .keys()
        .filter(|k| k.starts_with("scene.balls.") && *k != "scene.balls.cue")
        .cloned()
        .collect();
    for key in keys {
        let value = map.remove(&key).unwrap();
        positions.push(
            value
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect(),
        );
    }
    if !positions.is_empty() {
        map.insert(
            "scene.balls_other".to_owned(),
            Value::Array(
                positions
                    .into_iter()
                    .map(|p| Value::Array(p.into_iter().map(Value::from).collect()))
                    .collect(),
            ),
        );
    }
    if let Some(tasks) = map.get("tasks").cloned() {
        let all = names(Some(&tasks));
        let shadows = all
            .iter()
            .filter(|n| {
                n.strip_prefix("update_shadow_")
                    .is_some_and(|id| id != "cue")
            })
            .count();
        let mut rest: Vec<String> = all
            .into_iter()
            .filter(|n| !n.starts_with("update_shadow_") || n == "update_shadow_cue")
            .collect();
        rest.push(format!("update_shadow_x{shadows}"));
        rest.sort();
        map.insert("tasks".to_owned(), json_list(rest));
    }
}

/// Positions of the balls in a frame come from a simulation and travel through `f32`
/// nodes: they agree to this distance in metres.
const BALL_TOLERANCE: f64 = 2e-4;

/// See [`same`]: the ball that glides between two call-shot highlights.
const GLIDE_TOLERANCE: f64 = 1e-2;

fn same(path: &str, want: &Value, mine: &Value) -> bool {
    if path == "scene.balls_other" {
        // Two sets of positions: every one of the port has a partner in the trace.
        let points = |v: &Value| -> Vec<Vec<f64>> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    p.as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect()
                })
                .collect()
        };
        let (want, mine) = (points(want), points(mine));
        let mut free: Vec<bool> = vec![true; want.len()];
        return want.len() == mine.len()
            && mine.iter().all(|p| {
                // A highlighted ball (scale 1.3 in the call-shot mode) glides to the next
                // ball in 0.07 s; the playback of the port samples that interval at the
                // frame times, Panda's interval manager steps it in its own phase: up to
                // 5 mm apart in flight.
                let tolerance = if p[3] > 1.01 {
                    GLIDE_TOLERANCE
                } else {
                    BALL_TOLERANCE
                };
                let found = want.iter().enumerate().position(|(i, q)| {
                    free[i] && p.iter().zip(q).all(|(x, y)| (x - y).abs() < tolerance)
                });
                found.is_some_and(|i| {
                    free[i] = false;
                    true
                })
            });
    }
    if path.starts_with("scene.balls.")
        && let (Some(a), Some(b)) = (want.as_array(), mine.as_array())
    {
        return a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < BALL_TOLERANCE);
    }
    match (want.as_f64(), mine.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => want == mine,
    }
}

fn json_list(items: impl IntoIterator<Item = String>) -> Value {
    Value::Array(items.into_iter().map(Value::String).collect())
}

/// The state of the app, as the paths of the trace.
fn observe(rig: &mut Rig) -> BTreeMap<String, Value> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let mut ctx = rig.ctx();
    let mode = pooltool_gui::modes::datatypes::current_mode(&mut ctx);
    out.insert(
        "mode".into(),
        Value::String(mode.map_or("none", Mode::value).to_owned()),
    );
    let (last, stroked) = with_mgr(&mut ctx, |m| (m.last_mode, m.mode_stroked_from));
    out.insert("last_mode".into(), mode_value(last));
    out.insert("stroked_from".into(), mode_value(stroked));

    let mut events: Vec<String> = ctx
        .runtime()
        .messenger
        .get_events()
        .into_iter()
        .filter(|e| !is_widget_event(e))
        .collect();
    events.sort();
    out.insert("events".into(), json_list(events));
    let mut tasks: Vec<String> = ctx
        .runtime()
        .task_mgr
        .all_task_names()
        .into_iter()
        .filter(|n| is_pooltool_task(n))
        .collect();
    tasks.sort();
    tasks.dedup();
    out.insert("tasks".into(), json_list(tasks));

    if mode.is_some() {
        for (action, down) in get_keymap(&mut ctx).snapshot() {
            out.insert(format!("keymap.{}", action.value()), Value::Bool(down));
        }
    }

    out.insert(
        "window.foreground".into(),
        Value::Bool(ctx.global().win.foreground),
    );

    // The scene.
    let scene = ctx.slot_scope::<SceneController, _>(|ctx, scene| {
        // `scene.balls.<id>`: position and scale of the ball nodes (not while the shot
        // plays: the trace has them in no frame of the mode `shot`).
        let mut ball_positions: Vec<(String, Vec<f64>)> = Vec::new();
        if !scene.systems.is_empty()
            && !scene.multisystem.empty()
            && current_mode(ctx) != Some(Mode::shot)
        {
            for (id, ball) in scene.balls() {
                let node = ball.get_node("pos").expect("the node pos of a ball");
                let p = node.get_pos(ctx.world());
                let s = node.get_scale(ctx.world());
                ball_positions.push((
                    id.clone(),
                    vec![
                        f64::from(p.x),
                        f64::from(p.y),
                        f64::from(p.z),
                        f64::from(s.x),
                    ],
                ));
            }
        }
        let rendered = !scene.systems.is_empty() && !scene.multisystem.empty();
        let active = scene.multisystem.active_index;
        let simulated: Vec<bool> = scene
            .multisystem
            .multisystem
            .iter()
            .map(|s| s.simulated())
            .collect();
        let playback = scene.playback.as_ref().map(|p| {
            (
                p.state().value().to_owned(),
                p.loop_(),
                p.speed(),
                p.start(),
                p.t(),
            )
        });
        (
            rendered,
            scene.multisystem.len(),
            active,
            simulated,
            scene.is_parallel_mode(),
            scene.playback_speed,
            playback,
            ball_positions,
        )
    });
    if let Some((rendered, systems, active, simulated, parallel, speed, playback, balls)) = scene {
        for (id, values) in balls {
            out.insert(
                format!("scene.balls.{id}"),
                Value::Array(values.into_iter().map(Value::from).collect()),
            );
        }
        out.insert("scene.rendered".into(), Value::Bool(rendered));
        out.insert("scene.systems".into(), Value::from(systems));
        if rendered {
            out.insert(
                "scene.active_index".into(),
                active.map_or(Value::Null, Value::from),
            );
            out.insert(
                "scene.simulated".into(),
                Value::Array(simulated.into_iter().map(Value::Bool).collect()),
            );
            out.insert("scene.parallel".into(), Value::Bool(parallel));
            out.insert("scene.playback_speed".into(), Value::from(speed));
        }
        if let (true, Some((state, loop_, speed, start, t))) = (rendered, playback) {
            out.insert("scene.playback.state".into(), state.into());
            out.insert("scene.playback.loop".into(), Value::Bool(loop_));
            out.insert("scene.playback.speed".into(), Value::from(speed));
            out.insert("scene.playback.start".into(), Value::from(start));
            out.insert("scene.playback.t".into(), Value::from(t));
        }
    }

    let hud = ctx
        .global()
        .get::<Hud>()
        .map(|h| h.initialized)
        .unwrap_or(false);
    out.insert("hud.initialized".into(), Value::Bool(hud));

    with_game(|game| {
        if let Some(game) = game {
            let base = game.base();
            out.insert(
                "game.players".into(),
                json_list(base.players.iter().map(|p| p.name.clone())),
            );
            out.insert("game.active_idx".into(), Value::from(base.active_idx));
        }
    });

    if let Some(view_only) = with_mode::<ShotMode, _>(&mut ctx, Mode::shot, |m| m.view_only) {
        out.insert("shot_view_only".into(), Value::Bool(view_only));
    }
    let _ = (
        Camera::new,
        WindowMouseMode::Absolute,
        PlaybackState::Playing,
    );
    let _: Option<&PandaRuntime> = None;
    let _: Option<&Ctx> = None;
    out
}

impl Rig {
    fn tick_clock(&mut self, n: usize) {
        let mut rt = self.app.world_mut().resource_mut::<PandaRuntime>();
        for _ in 0..n {
            rt.task_mgr.clock_mut().tick();
        }
    }
}

fn observe_mode(rig: &mut Rig) -> Option<Mode> {
    pooltool_gui::modes::datatypes::current_mode(&mut rig.ctx())
}

fn replay(name: &str) {
    replay_until(name, usize::MAX);
}

/// [`replay`] of the first `frames` frames of the trace.
fn replay_until(name: &str, frames: usize) {
    // The random streams of the core are process-global and a replay seeds
    // them before it builds its game: two replays at the same time would
    // draw each other's racks (`call_shot_eight` failed that way when the
    // test threads overlapped). Replays run one at a time.
    static REPLAY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _lock = REPLAY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Replay::new(name);
    replay.trace.frames.truncate(frames);
    let bad = replay.run();
    assert!(
        bad.is_empty(),
        "{name}: {} mismatches in {} frames:\n{}",
        bad.len(),
        replay.compared,
        bad.join("\n")
    );
    let _ = &replay.viewer;
}

#[test]
fn menu_escape_quit_matches_o03() {
    replay("menu_escape_quit");
}

#[test]
fn quit_flows_matches_o03() {
    replay("quit_flows");
}

#[test]
fn purgatory_matches_o03() {
    replay("purgatory");
}

#[test]
fn shot_cycle_matches_o03() {
    replay("shot_cycle");
}

#[test]
fn game_over_matches_o03() {
    replay("game_over");
}

#[test]
fn viewer_single_matches_o03() {
    replay("viewer_single");
}

#[test]
fn viewer_multi_matches_o03() {
    replay("viewer_multi");
}

#[test]
fn aim_controls_matches_o03() {
    replay("aim_controls");
}

#[test]
fn stroke_matches_o03() {
    replay("stroke");
}

#[test]
fn view_shots_matches_o03() {
    replay("view_shots");
}

#[test]
fn cam_slots_matches_o03() {
    replay("cam_slots");
}

#[test]
fn cam_slots_shot_matches_o03() {
    replay("cam_slots_shot");
}

#[test]
fn cam_load_escape_matches_o03() {
    replay("cam_load_escape");
}

#[test]
fn menu_n_in_entry_matches_o03() {
    replay("menu_n_in_entry");
}

#[test]
fn ball_in_hand_free_matches_o03() {
    replay("ball_in_hand_free");
}

#[test]
fn ball_in_hand_nine_matches_o03() {
    replay("ball_in_hand_nine");
}

#[test]
fn call_shot_eight_matches_o03() {
    replay("call_shot_eight");
}

#[test]
fn call_shot_escape_matches_o03() {
    replay("call_shot_escape");
}

// The three traces that hold the simulation back for 30 frames (`sim_delay_frames`).

#[test]
fn calculate_keys_matches_o03() {
    replay("calculate_keys");
}

#[test]
fn calculate_escape_matches_o03() {
    replay("calculate_escape");
}

#[test]
fn purgatory_calculate_matches_o03() {
    replay("purgatory_calculate");
}

#[test]
fn menu_n_in_entry_matches_o03_with_gui() {
    // (the same trace as above; kept apart so that a failure names the widget layer)
    replay("menu_n_in_entry");
}

#[test]
fn menu_gui_matches_o03() {
    replay("menu_gui");
}

#[test]
fn menu_fps_error_matches_o03() {
    replay("menu_fps_error");
}
