//! Package G01: the Panda runtime on Bevy, headless.
//!
//! Replays the scenarios of `fixtures/gui/g01/*.json` (written by
//! `oracle/gen_g01.py` from Panda3D itself) on `pooltool_gui::panda`, and tests
//! the parts that have no Panda trace: key names, modifier prefixes, the frame
//! order of input, events and tasks, the mouse units, the frame limiter and the
//! window arithmetic. No window and no GPU is needed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bevy::input::keyboard::{Key, KeyCode};
use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::action::Action;
use pooltool_gui::globals::Global;
use pooltool_gui::mouse::MouseMode;
use pooltool_gui::panda::clock::{Clock, ClockMode};
use pooltool_gui::panda::hpr::{hpr_to_mat3, hpr_to_quat, quat_to_hpr};
use pooltool_gui::panda::lerp::{self, Blend, Interval, IntervalId};
use pooltool_gui::panda::messenger::{self, EventParam, InputEvent};
use pooltool_gui::panda::task::{TaskOptions, TaskStatus};
use pooltool_gui::panda::window::{WindowMouseMode, snap_to_aspect};
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntime, PandaRuntimePlugin};
use pooltool_gui::tasks;

const FIXTURE_DIR: &str = "gui/g01";

fn fixture(name: &str) -> Value {
    load_json(&format!("{FIXTURE_DIR}/{name}"))
}

fn cases(name: &str) -> Vec<Value> {
    fixture(name)["cases"].as_array().expect("cases").clone()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec3");
    Vec3::new(f(&a[0]) as f32, f(&a[1]) as f32, f(&a[2]) as f32)
}

/// GuiF32 comparison of two vectors, with a message that names the case.
fn assert_vec(actual: Vec3, expected: Vec3, what: &str) {
    for (i, (a, e)) in actual
        .to_array()
        .iter()
        .zip(expected.to_array())
        .enumerate()
    {
        assert!(
            Tol::GuiF32.accepts(f64::from(*a), f64::from(e)),
            "{what}: component {i}: {actual:?} != {expected:?}"
        );
    }
}

/// Compares HPR angles modulo 360 degrees (+180 and -180 are the same roll).
fn assert_angles(actual: Vec3, expected: Vec3, what: &str) {
    for (a, e) in actual.to_array().iter().zip(expected.to_array()) {
        let diff = (f64::from(*a) - f64::from(e) + 180.0).rem_euclid(360.0) - 180.0;
        // `e` shifted by whole turns to the value nearest to `a`.
        let shifted = f64::from(*a) - diff;
        assert!(
            Tol::GuiF32.accepts(f64::from(*a), shifted),
            "{what}: {actual:?} != {expected:?}"
        );
    }
}

/// An `App` with the headless runtime and a clock that advances 0.1 s per frame.
fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(PandaRuntimePlugin);
    let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
    let clock = rt.task_mgr.clock_mut();
    clock.set_mode(ClockMode::NonRealTime);
    clock.set_dt(0.1);
    app
}

fn with_ctx<R>(app: &mut App, run: impl FnOnce(&mut Ctx) -> R) -> R {
    let mut ctx = Ctx::new(app.world_mut());
    run(&mut ctx)
}

// ---------------------------------------------------------------------------
// HPR
// ---------------------------------------------------------------------------

#[test]
fn hpr_conversions_match_panda3d() {
    let mut checked = 0;
    for case in cases("hpr.json") {
        let hpr = vec3(&case["in"]["hpr"]);
        let out = &case["out"];
        let what = format!("hpr {hpr:?}");

        // Quaternion (the sign of a quaternion is not observable).
        let e = out["quat"].as_array().unwrap();
        let expected = Quat::from_xyzw(
            f(&e[1]) as f32,
            f(&e[2]) as f32,
            f(&e[3]) as f32,
            f(&e[0]) as f32,
        );
        let q = hpr_to_quat(hpr.x, hpr.y, hpr.z);
        let sign = if q.dot(expected) < 0.0 { -1.0 } else { 1.0 };
        for (a, b) in q.to_array().iter().zip(expected.to_array()) {
            assert!(
                Tol::GuiF32.accepts(f64::from(sign * a), f64::from(b)),
                "{what}: quat {q:?} vs {expected:?}"
            );
        }

        // Matrix: Panda's rows are the images of the basis vectors, the columns of ours.
        let m = hpr_to_mat3(hpr.x, hpr.y, hpr.z);
        let rows = out["mat"].as_array().unwrap();
        for (r, row) in rows.iter().enumerate() {
            let expected = vec3(row);
            let image = match r {
                0 => m.x_axis,
                1 => m.y_axis,
                _ => m.z_axis,
            };
            assert_vec(image, expected, &format!("{what}: basis image {r}"));
        }

        // get_hpr after set_hpr returns the angles as they were set.
        let mut world = World::new();
        let render = NodePath::new_root(&mut world, "render");
        let node = render.attach_new_node(&mut world, "n");
        node.set_hpr(&mut world, hpr);
        assert_vec(
            node.get_hpr(&world),
            vec3(&out["get_hpr"]),
            &format!("{what}: get_hpr"),
        );

        // get_hpr of an orientation set by quaternion decomposes it. The
        // decomposition is unique except at pitch +-90 degrees (gimbal lock),
        // where only the rotation has to agree.
        let from_quat = quat_to_hpr(expected);
        let expected_hpr = vec3(&out["hpr_from_quat"]);
        if expected_hpr.y.abs() > 89.9 {
            let a = hpr_to_mat3(from_quat.x, from_quat.y, from_quat.z);
            let b = hpr_to_mat3(expected_hpr.x, expected_hpr.y, expected_hpr.z);
            assert!(
                a.abs_diff_eq(b, 1e-4),
                "{what}: gimbal lock decomposition {from_quat:?} vs {expected_hpr:?}"
            );
        } else {
            assert_angles(from_quat, expected_hpr, &format!("{what}: hpr from quat"));
        }
        checked += 1;
    }
    assert!(checked >= 100, "{checked} cases");
}

// ---------------------------------------------------------------------------
// NodePath
// ---------------------------------------------------------------------------

fn tree() -> (World, NodePath, NodePath, NodePath, NodePath, NodePath) {
    let mut w = World::new();
    let render = NodePath::new_root(&mut w, "render");
    let a = render.attach_new_node(&mut w, "a");
    a.set_pos(&mut w, Vec3::new(1.5, -2.25, 0.125));
    a.set_hpr(&mut w, Vec3::new(30.0, 20.0, 10.0));
    a.set_scale_all(&mut w, 2.0);
    let b = a.attach_new_node(&mut w, "b");
    b.set_pos(&mut w, Vec3::new(0.3, 0.7, -0.1));
    b.set_hpr(&mut w, Vec3::new(-45.0, 0.0, 90.0));
    let c = b.attach_new_node(&mut w, "c");
    c.set_pos(&mut w, Vec3::new(0.01, 0.02, 0.03));
    let other = render.attach_new_node(&mut w, "other");
    other.set_pos(&mut w, Vec3::new(-0.5, 0.25, 1.0));
    other.set_hpr(&mut w, Vec3::new(200.0, -30.0, 15.0));
    (w, render, a, b, c, other)
}

fn nodepath_case(name: &str) -> Value {
    cases("vectors.json")
        .into_iter()
        .find(|c| c["in"]["case"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))["out"]
        .clone()
}

#[test]
fn nodepath_relative_transforms_match_panda3d() {
    let (w, render, _a, b, c, other) = tree();
    let out = nodepath_case("tree");
    assert_vec(
        c.get_pos_of(&w, render),
        vec3(&out["c_pos_in_render"]),
        "c in render",
    );
    assert_vec(
        c.get_pos_of(&w, other),
        vec3(&out["c_pos_in_other"]),
        "c in other",
    );
    assert_vec(
        c.get_scale_of(&w, render),
        vec3(&out["c_scale_in_render"]),
        "scale of c in render",
    );
    let probes = [
        Vec3::ZERO,
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::new(0.1, -0.2, 0.3),
    ];
    for (i, p) in probes.iter().enumerate() {
        assert_vec(
            other.get_relative_point(&w, c, *p),
            vec3(&out["relative_points"][i]),
            &format!("relative point {i}"),
        );
        assert_vec(
            other.get_relative_vector(&w, c, *p),
            vec3(&out["relative_vectors"][i]),
            &format!("relative vector {i}"),
        );
    }
    // The matrix of b relative to render: Panda's rows are our columns.
    let m = b.get_mat_of(&w, render);
    let rows = out["b_mat_in_render"].as_array().unwrap();
    for (r, row) in rows.iter().enumerate() {
        let row = row.as_array().unwrap();
        let col = m.col(r);
        for (k, expected) in row.iter().enumerate() {
            assert!(
                Tol::GuiF32.accepts(f64::from(col[k]), f(expected)),
                "b mat [{r}][{k}]: {} vs {}",
                col[k],
                f(expected)
            );
        }
    }
}

#[test]
fn wrt_reparent_to_keeps_the_world_transform_like_panda3d() {
    let (mut w, render, _a, b, _c, other) = tree();
    let out = nodepath_case("wrt_reparent_to");
    let c2 = b.attach_new_node(&mut w, "c2");
    c2.set_pos(&mut w, Vec3::new(0.4, 0.5, 0.6));
    c2.set_hpr(&mut w, Vec3::new(15.0, 25.0, 35.0));
    assert_vec(
        c2.get_pos_of(&w, render),
        vec3(&out["world_before"][0]),
        "world before",
    );
    c2.wrt_reparent_to(&mut w, other);
    assert_vec(c2.get_pos(&w), vec3(&out["local_pos"]), "local pos");
    assert_vec(c2.get_scale(&w), vec3(&out["local_scale"]), "local scale");
    assert_vec(c2.get_hpr(&w), vec3(&out["local_hpr"]), "local hpr");
    assert_vec(
        c2.get_pos_of(&w, render),
        vec3(&out["world_after"][0]),
        "world after",
    );

    // reparent_to keeps the local transform instead.
    let out = nodepath_case("reparent_to");
    let c3 = b.attach_new_node(&mut w, "c3");
    c3.set_pos(&mut w, Vec3::new(0.4, 0.5, 0.6));
    c3.reparent_to(&mut w, other);
    assert_vec(c3.get_pos(&w), vec3(&out["local_pos"]), "reparent local");
    assert_vec(
        c3.get_pos_of(&w, render),
        vec3(&out["world_pos"]),
        "reparent world",
    );
}

#[test]
fn look_at_matches_panda3d() {
    let mut w = World::new();
    let render = NodePath::new_root(&mut w, "render");
    let out = nodepath_case("look_at");
    for entry in out.as_array().unwrap() {
        let n = render.attach_new_node(&mut w, "look");
        let expected_hpr = vec3(&entry["hpr"]);
        if entry["target"] == "fixation" {
            let fix = render.attach_new_node(&mut w, "fix");
            let cam = fix.attach_new_node(&mut w, "cam");
            cam.set_pos(&mut w, Vec3::new(2.0, 0.0, 0.0));
            cam.look_at_node(&mut w, fix);
            assert_vec(cam.get_hpr(&w), expected_hpr, "camera look_at fixation");
            assert_vec(
                cam.get_hpr(&w),
                Vec3::new(90.0, 0.0, 0.0),
                "camera hpr is (90, 0, 0)",
            );
            continue;
        }
        n.set_pos(&mut w, Vec3::new(0.1, -0.2, 0.3));
        n.look_at(&mut w, vec3(&entry["target"]));
        let hpr = n.get_hpr(&w);
        // Same orientation (up to the decomposition at gimbal lock).
        let a = hpr_to_mat3(hpr.x, hpr.y, hpr.z);
        let b = hpr_to_mat3(expected_hpr.x, expected_hpr.y, expected_hpr.z);
        assert!(
            a.abs_diff_eq(b, 1e-4),
            "look_at {:?}: {hpr:?} vs {expected_hpr:?}",
            entry["target"]
        );
        if expected_hpr.y.abs() < 80.0 {
            assert_angles(hpr, expected_hpr, &format!("look_at {:?}", entry["target"]));
        }
    }
}

#[test]
fn getters_round_trip_through_f32_like_panda3d() {
    let mut w = World::new();
    let render = NodePath::new_root(&mut w, "render");
    let out = nodepath_case("f32");
    let n = render.attach_new_node(&mut w, "f32");
    n.set_pos(&mut w, Vec3::new(0.1, 0.2, 1.0 / 3.0));
    n.set_scale_all(&mut w, 0.0025);
    n.set_hpr(&mut w, Vec3::new(539.94, 0.0, -90.0));
    assert_vec(n.get_pos(&w), vec3(&out["pos"]), "pos");
    assert_vec(n.get_scale(&w), vec3(&out["scale"]), "scale");
    assert_vec(n.get_hpr(&w), vec3(&out["hpr"]), "hpr");
    assert_eq!(f64::from(n.get_h(&w)), f(&out["h"]));

    let out = nodepath_case("components");
    let n = render.attach_new_node(&mut w, "comp");
    n.set_hpr(&mut w, Vec3::new(10.0, 20.0, 30.0));
    n.set_h(&mut w, 100.0);
    n.set_p(&mut w, -20.0);
    n.set_r(&mut w, 45.0);
    assert_vec(n.get_hpr(&w), vec3(&out["hpr"]), "components");

    // hpr stays as set after set_pos and set_scale; set_quat decomposes.
    let out = nodepath_case("hpr_kept");
    let n = render.attach_new_node(&mut w, "keep");
    n.set_hpr(&mut w, Vec3::new(539.94, 10.0, -90.0));
    n.set_pos(&mut w, Vec3::new(1.0, 2.0, 3.0));
    n.set_scale_all(&mut w, 2.0);
    assert_vec(n.get_hpr(&w), vec3(&out["after_set_pos"]), "after set_pos");
    let q = n.get_quat(&w);
    n.set_quat(&mut w, q);
    assert_vec(
        n.get_hpr(&w),
        vec3(&out["after_set_quat"]),
        "after set_quat",
    );
}

#[test]
fn find_matches_panda3d() {
    let mut w = World::new();
    let render = NodePath::new_root(&mut w, "render");
    let scene = render.attach_new_node(&mut w, "scene");
    let table = scene.attach_new_node(&mut w, "table");
    table.attach_new_node(&mut w, "deep");
    scene.attach_new_node(&mut w, "room");
    let out = nodepath_case("find");
    let found = |path: &str| !render.find(&w, path).is_empty();
    assert_eq!(found("scene"), out["scene"].as_bool().unwrap());
    assert_eq!(found("scene/table"), out["scene/table"].as_bool().unwrap());
    assert_eq!(found("table"), out["table"].as_bool().unwrap());
    assert_eq!(found("**/table"), out["**/table"].as_bool().unwrap());
    assert_eq!(found("**/deep"), out["**/deep"].as_bool().unwrap());
    assert_eq!(
        render.find(&w, "scene/*").get_name(&w),
        out["scene/*"].as_str().unwrap()
    );
    assert_eq!(
        render.find(&w, "nothing").is_empty(),
        out["nothing"].as_bool().unwrap()
    );
}

// ---------------------------------------------------------------------------
// Blends and intervals
// ---------------------------------------------------------------------------

#[test]
fn blend_types_match_panda3d() {
    for case in cases("blend.json") {
        let blend = Blend::from_name(case["in"]["blend"].as_str().unwrap()).unwrap();
        for pair in case["out"].as_array().unwrap() {
            let (t, expected) = (f(&pair[0]), f(&pair[1]));
            let got = blend.apply(t);
            assert!(
                Tol::GuiF32.accepts(got, expected),
                "{blend:?}({t}) = {got}, Panda {expected}"
            );
        }
    }
}

type Log = Arc<Mutex<Vec<Value>>>;

fn lerp_leaf(
    log: &Log,
    step: &Arc<AtomicUsize>,
    name: &'static str,
    from: f64,
    to: f64,
    duration: f64,
    blend: Blend,
) -> Interval {
    let (log, step) = (log.clone(), step.clone());
    Interval::lerp_func(
        move |_ctx, value| {
            log.lock().unwrap().push(serde_json::json!({
                "f": step.load(Ordering::SeqCst), "e": "func", "iv": name, "v": value
            }));
        },
        from,
        to,
        duration,
        blend,
    )
}

#[test]
fn intervals_match_panda3d() {
    for case in cases("intervals.json") {
        let name = case["in"]["name"].as_str().unwrap().to_string();
        let log: Log = Arc::default();
        let step = Arc::new(AtomicUsize::new(0));
        let mut app = headless_app();
        let ease = Blend::EaseInOut;
        let built: Vec<(&str, Interval)> = match name.as_str() {
            "lerpfunc_noblend" => vec![(
                "a",
                lerp_leaf(&log, &step, "a", 0.0, 1.0, 0.45, Blend::NoBlend),
            )],
            "lerpfunc_ease" => vec![("a", lerp_leaf(&log, &step, "a", 2.0, -1.0, 0.45, ease))],
            "lerpfunc_pause_resume" | "lerpfunc_finish" => {
                vec![(
                    "a",
                    lerp_leaf(&log, &step, "a", 0.0, 1.0, 0.65, Blend::NoBlend),
                )]
            }
            "lerpfunc_loop" => vec![(
                "a",
                lerp_leaf(&log, &step, "a", 0.0, 1.0, 0.22, Blend::NoBlend),
            )],
            "parallel" => vec![(
                "p",
                Interval::parallel(vec![
                    lerp_leaf(&log, &step, "x", 0.0, 1.0, 0.07, ease),
                    lerp_leaf(&log, &step, "y", 5.0, 6.0, 0.35, ease),
                ]),
            )],
            "empty_parallel" => vec![("p", Interval::parallel(vec![]))],
            "sequence" => vec![(
                "s",
                Interval::sequence(vec![
                    lerp_leaf(&log, &step, "a", 0.0, 1.0, 0.25, Blend::NoBlend),
                    Interval::wait(0.12),
                    lerp_leaf(&log, &step, "b", 3.0, 4.0, 0.25, Blend::NoBlend),
                ]),
            )],
            other => panic!("scenario {other} has no builder"),
        };
        let ids: Vec<(&str, IntervalId)> = built
            .into_iter()
            .map(|(key, iv)| {
                (
                    key,
                    app.world_mut()
                        .resource_mut::<PandaRuntime>()
                        .intervals
                        .add(iv),
                )
            })
            .collect();
        let id_of = |key: &str| ids.iter().find(|(k, _)| *k == key).unwrap().1;

        let steps = case["in"]["steps"].as_u64().unwrap() as usize;
        let script = case["in"]["script"].as_object().unwrap();
        for i in 0..steps {
            step.store(i, Ordering::SeqCst);
            if let Some(ops) = script.get(&i.to_string()) {
                for op in ops.as_array().unwrap() {
                    let (verb, key) = (op[0].as_str().unwrap(), op[1].as_str().unwrap());
                    let id = id_of(key);
                    with_ctx(&mut app, |ctx| match verb {
                        "start" => lerp::start(ctx, id),
                        "loop" => lerp::loop_(ctx, id),
                        "pause" => lerp::pause(ctx, id),
                        "resume" => lerp::resume(ctx, id),
                        "finish" => lerp::finish(ctx, id),
                        v => panic!("verb {v}"),
                    });
                    let playing = app
                        .world()
                        .resource::<PandaRuntime>()
                        .intervals
                        .is_playing(id);
                    log.lock().unwrap().push(serde_json::json!({
                        "f": i, "e": verb, "iv": key, "playing": playing
                    }));
                }
            }
            app.update();
            for (key, id) in &ids {
                let playing = app
                    .world()
                    .resource::<PandaRuntime>()
                    .intervals
                    .is_playing(*id);
                log.lock().unwrap().push(serde_json::json!({
                    "f": i, "e": "after_step", "iv": key, "playing": playing
                }));
            }
        }

        let got = log.lock().unwrap().clone();
        let expected = case["out"].as_array().unwrap();
        assert_eq!(
            got.len(),
            expected.len(),
            "interval scenario {name}: entries\n got {got:#?}\n expected {expected:#?}"
        );
        for (g, e) in got.iter().zip(expected) {
            assert_eq!(g["f"], e["f"], "{name}: {g} vs {e}");
            assert_eq!(g["e"], e["e"], "{name}: {g} vs {e}");
            assert_eq!(g["iv"], e["iv"], "{name}: {g} vs {e}");
            if e["e"] == "func" {
                assert!(
                    Tol::GuiF32.accepts(f(&g["v"]), f(&e["v"])),
                    "{name}: {g} vs {e}"
                );
            } else {
                assert_eq!(g["playing"], e["playing"], "{name}: {g} vs {e}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

struct Replay {
    trace: Arc<Mutex<Vec<Value>>>,
    step: Arc<AtomicUsize>,
}

fn task_options(spec: &Value) -> TaskOptions {
    TaskOptions {
        sort: spec.get("sort").map_or(0, |v| v.as_i64().unwrap() as i32),
        priority: spec
            .get("priority")
            .map_or(0, |v| v.as_i64().unwrap() as i32),
        delay: spec.get("delay").map(f),
    }
}

fn run_ops(replay: &Arc<Replay>, ctx: &mut Ctx, ops: &Value) {
    for op in ops.as_array().into_iter().flatten() {
        match op["op"].as_str().unwrap() {
            "add" => add_task(replay, ctx, &op["task"], None, false),
            "add_if_absent" => add_task(replay, ctx, &op["task"], None, true),
            "later" => add_task(replay, ctx, &op["task"], Some(f(&op["delay"])), false),
            "remove" => {
                ctx.runtime().task_mgr.remove(op["name"].as_str().unwrap());
            }
            "has" => {
                let name = op["name"].as_str().unwrap();
                let value = ctx.runtime().task_mgr.has_task_named(name);
                replay.trace.lock().unwrap().push(serde_json::json!({
                    "f": replay.step.load(Ordering::SeqCst), "e": "has", "name": name, "value": value
                }));
            }
            other => panic!("op {other}"),
        }
    }
}

fn add_task(
    replay: &Arc<Replay>,
    ctx: &mut Ctx,
    spec: &Value,
    later: Option<f64>,
    if_absent: bool,
) {
    let name = spec["name"].as_str().unwrap().to_string();
    let options = task_options(spec);
    let spec = spec.clone();
    let replay2 = replay.clone();
    let runs = Arc::new(AtomicUsize::new(0));
    let func = move |ctx: &mut Ctx, task: &mut pooltool_gui::panda::task::Task| {
        let n = runs.fetch_add(1, Ordering::SeqCst);
        replay2.trace.lock().unwrap().push(serde_json::json!({
            "f": replay2.step.load(Ordering::SeqCst), "e": "run", "task": spec["name"],
            "n": n, "time": task.time, "frame": task.frame
        }));
        let on_run = &spec["on_run"];
        let ops = on_run
            .get(n.to_string())
            .or_else(|| on_run.get("*"))
            .cloned()
            .unwrap_or(Value::Null);
        run_ops(&replay2, ctx, &ops);
        let ret = &spec["ret"];
        let ret = ret
            .get(n.to_string())
            .or_else(|| ret.get("*"))
            .and_then(|v| v.as_str())
            .unwrap_or("cont")
            .to_string();
        match ret.as_str() {
            "cont" => TaskStatus::Cont,
            "done" | "none" => TaskStatus::Done,
            r if r.starts_with("again:") => {
                task.delay_time = Some(r[6..].parse().unwrap());
                TaskStatus::Again
            }
            r => panic!("ret {r}"),
        }
    };
    if if_absent {
        tasks::add_with(ctx, &name, options, func);
    } else if let Some(delay) = later {
        ctx.runtime()
            .task_mgr
            .do_method_later(delay, &name, options, Box::new(func));
    } else {
        ctx.runtime().task_mgr.add(&name, options, Box::new(func));
    }
}

const DEFAULT_TASKS: [&str; 3] = ["dataLoop", "eventManager", "ivalLoop"];

#[test]
fn task_manager_matches_panda3d() {
    for case in cases("tasks.json") {
        let input = &case["in"];
        let name = input["name"].as_str().unwrap();
        let mut app = headless_app();
        let replay = Arc::new(Replay {
            trace: Arc::default(),
            step: Arc::new(AtomicUsize::new(0)),
        });
        with_ctx(&mut app, |ctx| run_ops(&replay, ctx, &input["setup"]));
        let steps = input["steps"].as_u64().unwrap() as usize;
        for i in 0..steps {
            replay.step.store(i, Ordering::SeqCst);
            let between = input["between"]
                .get(i.to_string())
                .cloned()
                .unwrap_or(Value::Null);
            with_ctx(&mut app, |ctx| run_ops(&replay, ctx, &between));
            app.update();
        }
        let mut left: Vec<String> = app
            .world()
            .resource::<PandaRuntime>()
            .task_mgr
            .all_task_names()
            .into_iter()
            .filter(|n| !DEFAULT_TASKS.contains(&n.as_str()))
            .collect();
        left.sort();

        let got = replay.trace.lock().unwrap().clone();
        let expected = case["out"]["trace"].as_array().unwrap();
        assert_eq!(
            got.len(),
            expected.len(),
            "scenario {name}: trace length
 got {got:#?}
want {expected:#?}"
        );
        for (g, e) in got.iter().zip(expected) {
            assert_eq!(g["f"], e["f"], "{name}: {g} vs {e}");
            assert_eq!(g["e"], e["e"], "{name}: {g} vs {e}");
            if e["e"] == "run" {
                assert_eq!(g["task"], e["task"], "{name}: order: {g} vs {e}");
                assert_eq!(g["n"], e["n"], "{name}: {g} vs {e}");
                assert_eq!(g["frame"], e["frame"], "{name}: task.frame: {g} vs {e}");
                assert!(
                    (f(&g["time"]) - f(&e["time"])).abs() < 1e-9,
                    "{name}: task.time: {g} vs {e}"
                );
            } else {
                assert_eq!(g["name"], e["name"], "{name}: {g} vs {e}");
                assert_eq!(g["value"], e["value"], "{name}: has(): {g} vs {e}");
            }
        }
        let want: Vec<String> = case["out"]["left"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(left, want, "{name}: tasks left");
    }
}

// ---------------------------------------------------------------------------
// Messenger
// ---------------------------------------------------------------------------

struct MessengerRun {
    log: Arc<Mutex<Vec<Value>>>,
    baseline: Arc<Mutex<Vec<String>>>,
}

fn param_to_json(p: &EventParam) -> Value {
    match p {
        EventParam::Str(s) => Value::String(s.clone()),
        EventParam::Int(i) => serde_json::json!(i),
        EventParam::Float(x) => serde_json::json!(x),
        EventParam::Bool(b) => serde_json::json!(b),
    }
}

fn json_to_param(v: &Value) -> EventParam {
    match v {
        Value::String(s) => EventParam::Str(s.clone()),
        Value::Bool(b) => EventParam::Bool(*b),
        Value::Number(n) if n.is_i64() => EventParam::Int(n.as_i64().unwrap()),
        Value::Number(n) => EventParam::Float(n.as_f64().unwrap()),
        other => panic!("event argument {other}"),
    }
}

fn messenger_ops(run: &Arc<MessengerRun>, ctx: &mut Ctx, ops: &Value) {
    for op in ops.as_array().into_iter().flatten() {
        match op["op"].as_str().unwrap() {
            "accept" => {
                let event = op["event"].as_str().unwrap().to_string();
                let spec = op["handler"].clone();
                let run2 = run.clone();
                let extra: Vec<EventParam> = spec["extra"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(json_to_param)
                    .collect();
                tasks::register_event(ctx, &event, move |ctx, sent| {
                    let args: Vec<Value> =
                        extra.iter().chain(sent.iter()).map(param_to_json).collect();
                    run2.log.lock().unwrap().push(serde_json::json!({
                        "e": "call", "h": spec["id"], "args": args
                    }));
                    messenger_ops(&run2, ctx, &spec["ops"]);
                });
            }
            "ignore" => ctx
                .runtime()
                .messenger
                .ignore(op["event"].as_str().unwrap()),
            "send" => {
                let args: Vec<EventParam> = op["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(json_to_param)
                    .collect();
                messenger::send(ctx, op["event"].as_str().unwrap(), &args);
            }
            "events" => {
                let events = ctx.runtime().messenger.get_events();
                run.log
                    .lock()
                    .unwrap()
                    .push(serde_json::json!({"e": "events", "value": events}));
            }
            "accepting" => {
                let event = op["event"].as_str().unwrap();
                let value = ctx.runtime().messenger.is_accepting(event);
                run.log
                    .lock()
                    .unwrap()
                    .push(serde_json::json!({"e": "accepting", "event": event, "value": value}));
            }
            "baseline" => *run.baseline.lock().unwrap() = ctx.runtime().messenger.get_events(),
            "remove_mode_events" => {
                // ModeManager.remove_mode_events
                let baseline = run.baseline.lock().unwrap().clone();
                for event in ctx.runtime().messenger.get_events() {
                    if baseline.contains(&event) {
                        continue;
                    }
                    ctx.runtime().messenger.ignore(&event);
                }
            }
            other => panic!("op {other}"),
        }
    }
}

#[test]
fn messenger_matches_panda3d() {
    for case in cases("messenger.json") {
        let name = case["in"]["name"].as_str().unwrap();
        let mut app = headless_app();
        // A fresh messenger (Python: messenger.clear()).
        app.world_mut()
            .resource_mut::<PandaRuntime>()
            .messenger
            .ignore_all();
        let run = Arc::new(MessengerRun {
            log: Arc::default(),
            baseline: Arc::default(),
        });
        with_ctx(&mut app, |ctx| messenger_ops(&run, ctx, &case["in"]["ops"]));
        let got = run.log.lock().unwrap().clone();
        let want = case["out"].as_array().unwrap();
        assert_eq!(&got, want, "messenger scenario {name}");
    }
}

// ---------------------------------------------------------------------------
// Key and mouse names
// ---------------------------------------------------------------------------

fn named_keys() -> Vec<(&'static str, KeyCode)> {
    use KeyCode::*;
    vec![
        ("escape", Escape),
        ("space", Space),
        ("enter", Enter),
        ("tab", Tab),
        ("backspace", Backspace),
        ("delete", Delete),
        ("arrow_left", ArrowLeft),
        ("arrow_right", ArrowRight),
        ("arrow_up", ArrowUp),
        ("arrow_down", ArrowDown),
        ("lshift", ShiftLeft),
        ("rshift", ShiftRight),
        ("lcontrol", ControlLeft),
        ("rcontrol", ControlRight),
        ("lalt", AltLeft),
        ("ralt", AltRight),
        ("lmeta", SuperLeft),
        ("rmeta", SuperRight),
        ("home", Home),
        ("end", End),
        ("page_up", PageUp),
        ("page_down", PageDown),
        ("insert", Insert),
        ("caps_lock", CapsLock),
        ("num_lock", NumLock),
    ]
}

#[test]
fn key_names_are_the_names_of_pandas_button_registry() {
    let buttons = cases("keys.json");
    let registry = buttons[0]["out"].as_array().unwrap();
    // Every name the port sends exists in Panda's registry, with the same alias.
    for (label, code) in named_keys() {
        let entry = registry
            .iter()
            .find(|e| e["label"] == label)
            .unwrap_or_else(|| panic!("{label} not in fixture"));
        assert_eq!(entry["registered"], true, "{label}");
        assert_eq!(messenger::key_code_name(code), Some(label), "{label}");
        let alias = messenger::modifier_alias(label);
        assert_eq!(alias, entry["alias"].as_str(), "alias of {label}");
        let names = messenger::button_names(
            &Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            code,
        );
        assert_eq!(names[0], label);
        assert_eq!(
            names.get(1).map(String::as_str),
            alias,
            "{label}: generic name follows"
        );
    }
    // The generic modifier names are registered too.
    for generic in ["shift", "control", "alt", "meta"] {
        let entry = registry.iter().find(|e| e["label"] == generic).unwrap();
        assert_eq!(entry["registered"], true, "{generic}");
    }
    // Mouse buttons and the wheel.
    for (label, button) in [
        ("mouse1", MouseButton::Left),
        ("mouse2", MouseButton::Middle),
        ("mouse3", MouseButton::Right),
    ] {
        assert_eq!(messenger::mouse_button_name(button), Some(label));
        let entry = registry.iter().find(|e| e["label"] == label).unwrap();
        assert_eq!(entry["name"], label);
    }
    for label in ["wheel_up", "wheel_down"] {
        assert!(
            registry
                .iter()
                .any(|e| e["label"] == label && e["registered"] == true)
        );
    }
    // Letters and digits come from the layout.
    let ascii = buttons[1]["out"].as_array().unwrap();
    for (i, ch) in "abcdefghijklmnopqrstuvwxyz0123456789".chars().enumerate() {
        let names = messenger::button_names(&Key::Character(ch.to_string().into()), KeyCode::KeyA);
        assert_eq!(names, vec![ascii[i].as_str().unwrap().to_string()]);
        // Shift makes the layout report the capital; Panda's name stays lower case.
        let upper = messenger::button_names(
            &Key::Character(ch.to_ascii_uppercase().to_string().into()),
            KeyCode::KeyA,
        );
        assert_eq!(upper, names);
    }
}

#[test]
fn key_codes_of_the_game_keys_map_to_their_letters() {
    // The keys of port/keys.md as physical key codes (fallback of the layout names).
    for (code, name) in [
        (KeyCode::KeyA, "a"),
        (KeyCode::KeyN, "n"),
        (KeyCode::KeyZ, "z"),
        (KeyCode::Digit1, "1"),
        (KeyCode::Digit2, "2"),
    ] {
        assert_eq!(messenger::key_code_name(code), Some(name));
    }
}

// ---------------------------------------------------------------------------
// Frame: input, events, tasks
// ---------------------------------------------------------------------------

fn key(code: KeyCode, text: &str, pressed: bool, repeat: bool) -> InputEvent {
    InputEvent::Key {
        logical: Key::Character(text.into()),
        code,
        pressed,
        repeat,
    }
}

fn record_events(app: &mut App, events: &[&str]) -> Arc<Mutex<Vec<String>>> {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    for event in events {
        let seen = seen.clone();
        let name = event.to_string();
        with_ctx(app, |ctx| {
            tasks::register_event(ctx, &name.clone(), move |_, _| {
                seen.lock().unwrap().push(name.clone())
            })
        });
    }
    seen
}

fn push(app: &mut App, event: InputEvent) {
    app.world_mut()
        .resource_mut::<PandaRuntime>()
        .input
        .push(event);
}

#[test]
fn keys_send_press_repeat_and_up_events() {
    let mut app = headless_app();
    let seen = record_events(
        &mut app,
        &[
            "a",
            "a-repeat",
            "a-up",
            "shift-a",
            "escape",
            "escape-up",
            "mouse1",
            "mouse1-up",
            "wheel_up",
            "wheel_up-up",
            "wheel_down",
        ],
    );
    push(&mut app, key(KeyCode::KeyA, "a", true, false));
    push(&mut app, key(KeyCode::KeyA, "a", true, true));
    push(&mut app, key(KeyCode::KeyA, "a", false, false));
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Escape,
            code: KeyCode::Escape,
            pressed: true,
            repeat: false,
        },
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Escape,
            code: KeyCode::Escape,
            pressed: false,
            repeat: false,
        },
    );
    push(
        &mut app,
        InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        },
    );
    push(
        &mut app,
        InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: false,
        },
    );
    push(&mut app, InputEvent::Wheel { y: 1.0 });
    push(&mut app, InputEvent::Wheel { y: -3.0 });
    app.update();
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "a",
            "a-repeat",
            "a-up",
            "escape",
            "escape-up",
            "mouse1",
            "mouse1-up",
            "wheel_up",
            "wheel_up-up",
            "wheel_down"
        ]
    );
}

#[test]
fn modifiers_prefix_press_and_repeat_but_not_up_events() {
    let mut app = headless_app();
    let seen = record_events(
        &mut app,
        &[
            "shift-a",
            "shift-a-repeat",
            "a-up",
            "a",
            "shift-control-a",
            "shift-mouse1",
            "shift",
            "lshift",
            "lshift-up",
            "shift-up",
        ],
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftLeft,
            pressed: true,
            repeat: false,
        },
    );
    push(&mut app, key(KeyCode::KeyA, "A", true, false));
    push(&mut app, key(KeyCode::KeyA, "A", true, true));
    push(
        &mut app,
        InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        },
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Control,
            code: KeyCode::ControlLeft,
            pressed: true,
            repeat: false,
        },
    );
    push(&mut app, key(KeyCode::KeyA, "A", true, false));
    push(&mut app, key(KeyCode::KeyA, "A", false, false));
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Control,
            code: KeyCode::ControlLeft,
            pressed: false,
            repeat: false,
        },
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftLeft,
            pressed: false,
            repeat: false,
        },
    );
    push(&mut app, key(KeyCode::KeyA, "a", true, false));
    app.update();
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "lshift",
            "shift",
            "shift-a",
            "shift-a-repeat",
            "shift-mouse1",
            "shift-control-a",
            "a-up",
            "lshift-up",
            "shift-up",
            "a"
        ]
    );
    assert_eq!(
        app.world()
            .resource::<PandaRuntime>()
            .input
            .modifiers
            .prefix(),
        ""
    );
}

#[test]
fn two_shift_keys_keep_the_modifier_until_both_are_released() {
    let mut app = headless_app();
    let seen = record_events(&mut app, &["shift-b", "b"]);
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftLeft,
            pressed: true,
            repeat: false,
        },
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftRight,
            pressed: true,
            repeat: false,
        },
    );
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftLeft,
            pressed: false,
            repeat: false,
        },
    );
    push(&mut app, key(KeyCode::KeyB, "B", true, false));
    push(
        &mut app,
        InputEvent::Key {
            logical: Key::Shift,
            code: KeyCode::ShiftRight,
            pressed: false,
            repeat: false,
        },
    );
    push(&mut app, key(KeyCode::KeyB, "b", true, false));
    app.update();
    assert_eq!(*seen.lock().unwrap(), ["shift-b", "b"]);
}

#[test]
fn a_frame_dispatches_events_before_the_tasks_of_sort_zero() {
    let mut app = headless_app();
    let order: Arc<Mutex<Vec<String>>> = Arc::default();
    let o = order.clone();
    with_ctx(&mut app, |ctx| {
        tasks::add(ctx, "pooltool_task", {
            let o = order.clone();
            move |_, _| {
                o.lock().unwrap().push("task".into());
                TaskStatus::Cont
            }
        });
        tasks::register_event(ctx, "n", move |_, _| {
            o.lock().unwrap().push("event n".into())
        });
    });
    push(&mut app, key(KeyCode::KeyN, "n", true, false));
    app.update();
    app.update();
    assert_eq!(*order.lock().unwrap(), ["event n", "task", "task"]);
}

#[test]
fn task_helpers_follow_tasks_py() {
    let mut app = headless_app();
    let runs = Arc::new(AtomicUsize::new(0));
    with_ctx(&mut app, |ctx| {
        for _ in 0..2 {
            let runs = runs.clone();
            tasks::add(ctx, "once", move |_, _| {
                runs.fetch_add(1, Ordering::SeqCst);
                TaskStatus::Cont
            });
        }
        assert!(tasks::has(ctx, "once"));
        assert!(!tasks::has(ctx, "never"));
    });
    app.update();
    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "add does not add a task of the same name twice"
    );
    with_ctx(&mut app, |ctx| {
        tasks::remove(ctx, "once");
        tasks::remove(ctx, "once");
        assert!(!tasks::has(ctx, "once"));
    });
    app.update();
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn task_time_is_the_seconds_since_the_task_was_added() {
    let mut app = headless_app();
    let times: Arc<Mutex<Vec<f64>>> = Arc::default();
    let t = times.clone();
    with_ctx(&mut app, |ctx| {
        tasks::add(ctx, "timer", move |_, task| {
            t.lock().unwrap().push(task.time);
            if task.time > 0.25 {
                TaskStatus::Done
            } else {
                TaskStatus::Cont
            }
        });
    });
    for _ in 0..6 {
        app.update();
    }
    let times = times.lock().unwrap().clone();
    assert_eq!(times.len(), 4);
    for (i, time) in times.iter().enumerate() {
        assert!((time - 0.1 * i as f64).abs() < 1e-9, "{times:?}");
    }
}

#[test]
fn a_threaded_task_exists_until_its_result_arrives() {
    let mut app = headless_app();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let result: Arc<Mutex<Option<u32>>> = Arc::default();
    let r = result.clone();
    with_ctx(&mut app, |ctx| {
        tasks::add_threaded(
            ctx,
            "run_simulation",
            move || {
                wait.recv().unwrap();
                42u32
            },
            move |_, value| *r.lock().unwrap() = Some(value),
        );
        assert!(tasks::has(ctx, "run_simulation"));
    });
    app.update();
    assert!(with_ctx(&mut app, |ctx| tasks::has(ctx, "run_simulation")));
    assert_eq!(*result.lock().unwrap(), None);
    release.send(()).unwrap();
    for _ in 0..200 {
        app.update();
        if result.lock().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(*result.lock().unwrap(), Some(42));
    app.update();
    assert!(!with_ctx(&mut app, |ctx| tasks::has(ctx, "run_simulation")));
}

#[test]
fn window_and_focus_events_become_window_event() {
    let mut app = headless_app();
    let seen = record_events(&mut app, &["window-event"]);
    push(&mut app, InputEvent::Focus(false));
    push(
        &mut app,
        InputEvent::Resized {
            width: 1000,
            height: 1000,
        },
    );
    app.update();
    assert_eq!(seen.lock().unwrap().len(), 2);
    let g = app.world().resource::<Global>();
    assert!(!g.win.foreground);
    assert_eq!(g.win.size(), (1000, 1000));
    // aspect2d follows the window.
    assert_eq!(g.aspect2d.get_scale(app.world()), Vec3::new(1.0, 1.0, 1.0));
}

// ---------------------------------------------------------------------------
// Mouse
// ---------------------------------------------------------------------------

#[test]
fn mouse_units_follow_the_window_and_relative_mode_accumulates_motion() {
    let mut app = headless_app();
    app.world_mut().resource_mut::<Global>().mouse.init();
    push(
        &mut app,
        InputEvent::CursorMoved {
            x: 1050.0,
            y: 218.75,
        },
    );
    app.update();
    {
        let g = app.world().resource::<Global>();
        assert!(g.mouse.watcher.has_mouse);
        assert!((g.mouse.get_x() - 0.5).abs() < 1e-6);
        assert!((g.mouse.get_y() - 0.5).abs() < 1e-6);
    }
    // Relative mode: the cursor is hidden and locked, motion accumulates in the same units.
    app.world_mut()
        .resource_mut::<Global>()
        .mouse
        .mode(MouseMode::RELATIVE);
    app.update();
    {
        let g = app.world().resource::<Global>();
        assert!(g.win.cursor_hidden);
        assert_eq!(g.win.mouse_mode, WindowMouseMode::Relative);
    }
    app.world_mut().resource_mut::<Global>().mouse.touch();
    push(
        &mut app,
        InputEvent::MouseMotion {
            dx: 140.0,
            dy: -87.5,
        },
    );
    // A cursor position report does not move the pointer in relative mode.
    push(&mut app, InputEvent::CursorMoved { x: 0.0, y: 0.0 });
    app.update();
    {
        let g = app.world().resource::<Global>();
        assert!(
            (g.mouse.get_dx() - 0.2).abs() < 1e-6,
            "{}",
            g.mouse.get_dx()
        );
        assert!(
            (g.mouse.get_dy() - 0.2).abs() < 1e-6,
            "{}",
            g.mouse.get_dy()
        );
    }
    app.world_mut()
        .resource_mut::<Global>()
        .mouse
        .mode(MouseMode::ABSOLUTE);
    app.update();
    let g = app.world().resource::<Global>();
    assert!(!g.win.cursor_hidden);
    assert_eq!(g.win.mouse_mode, WindowMouseMode::Absolute);
}

#[test]
fn cursor_leaving_the_window_zeroes_the_position() {
    let mut app = headless_app();
    push(&mut app, InputEvent::CursorMoved { x: 100.0, y: 100.0 });
    push(&mut app, InputEvent::CursorLeft);
    app.update();
    let g = app.world().resource::<Global>();
    assert!(!g.mouse.watcher.has_mouse);
    assert_eq!(g.mouse.get_xy(), (0.0, 0.0));
}

// ---------------------------------------------------------------------------
// Window, clock
// ---------------------------------------------------------------------------

#[test]
fn window_task_arithmetic_keeps_the_area_at_the_locked_aspect() {
    assert_eq!(snap_to_aspect(1400, 875, 1.6), None);
    let (w, h) = snap_to_aspect(1400, 400, 1.6).unwrap();
    let ratio = f64::from(w) / f64::from(h);
    assert!((ratio - 1.6).abs() < 0.01, "{w}x{h}");
    assert!((f64::from(w) * f64::from(h) / (1400.0 * 400.0) - 1.0).abs() < 0.01);
}

#[test]
fn the_default_window_is_1400_by_875() {
    let mut app = headless_app();
    let g = app.world_mut().resource::<Global>();
    assert_eq!(g.win.size(), (1400, 875));
    assert_eq!(g.win.title, "pooltool");
}

/// The frame system ticks the limiter once per update: on a simulated clock the
/// rate is exact on every platform.
#[test]
fn frame_limiter_holds_45_and_5_fps_through_the_frame_system() {
    for (fps, frames) in [(45.0_f64, 30usize), (5.0, 6)] {
        let mut app = App::new();
        app.add_plugins(PandaRuntimePlugin);
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            *clock = Clock::manual();
            clock.set_mode(ClockMode::Limited);
            clock.set_frame_rate(fps);
        }
        app.update();
        let start = app
            .world_mut()
            .resource_mut::<PandaRuntime>()
            .task_mgr
            .clock_mut()
            .real_time();
        for _ in 0..frames {
            app.update();
        }
        let end = app
            .world_mut()
            .resource_mut::<PandaRuntime>()
            .task_mgr
            .clock_mut()
            .real_time();
        let measured = frames as f64 / (end - start);
        assert!(
            (measured - fps).abs() <= 1e-9 * fps,
            "{fps} fps requested, {measured:.6} simulated"
        );
    }
}

/// The same against the system clock: held within 10 % on the reference
/// platform; on another platform a shared CI runner can wake up late, so the
/// test only demands that the limiter is not faster than requested
/// (CONTRACT.md 5.6, timing tests).
#[test]
fn frame_limiter_sleeps_in_real_time_through_the_frame_system() {
    for (fps, frames) in [(45.0_f64, 30usize), (5.0, 6)] {
        let mut app = App::new();
        app.add_plugins(PandaRuntimePlugin);
        {
            let mut rt = app.world_mut().resource_mut::<PandaRuntime>();
            let clock = rt.task_mgr.clock_mut();
            clock.set_mode(ClockMode::Limited);
            clock.set_frame_rate(fps);
        }
        app.update();
        let start = std::time::Instant::now();
        for _ in 0..frames {
            app.update();
        }
        let measured = frames as f64 / start.elapsed().as_secs_f64();
        if cfg!(all(windows, target_arch = "x86_64")) {
            assert!(
                (measured - fps).abs() <= 0.1 * fps,
                "{fps} fps requested, {measured:.2} measured"
            );
        } else {
            assert!(
                measured <= 1.1 * fps,
                "{fps} fps requested, {measured:.2} measured (too fast)"
            );
        }
    }
}

#[test]
fn clock_is_global_clock() {
    let mut app = headless_app();
    with_ctx(&mut app, |ctx| {
        ctx.clock().set_mode(ClockMode::Limited);
        ctx.clock().set_frame_rate(45.0);
        assert_eq!(ctx.clock().mode(), ClockMode::Limited);
        assert_eq!(ctx.clock().frame_rate(), 45.0);
    });
    let _ = Clock::new();
}

#[test]
fn actions_are_the_strenum_of_action_py() {
    assert_eq!(Action::exec_shot.value(), "exec_shot");
    assert_eq!(
        Action::from_value("fine_control").unwrap(),
        Action::fine_control
    );
    assert!(Action::from_value("nope").is_err());
}

// ---------------------------------------------------------------------------
// Globals and slots
// ---------------------------------------------------------------------------

#[test]
fn slots_can_be_used_together_with_the_context() {
    struct ModeManager {
        mode: &'static str,
    }
    let mut app = headless_app();
    app.world_mut()
        .resource_mut::<Global>()
        .register(ModeManager { mode: "menu" });
    let result = with_ctx(&mut app, |ctx| {
        ctx.slot_scope::<ModeManager, _>(|ctx, mm| {
            // The slot is out of the global while it is borrowed, the rest of
            // the world is available.
            assert!(ctx.global().get::<ModeManager>().is_none());
            let render = ctx.global().render;
            let node = render.attach_new_node(ctx.world(), "scene");
            assert!(!node.is_empty());
            mm.mode = "aim";
            mm.mode
        })
    });
    assert_eq!(result, Some("aim"));
    assert_eq!(
        app.world()
            .resource::<Global>()
            .get::<ModeManager>()
            .unwrap()
            .mode,
        "aim"
    );
    // An empty slot gives None.
    struct Other;
    assert!(with_ctx(&mut app, |ctx| ctx.slot_scope::<Other, _>(|_, _| ())).is_none());
}

#[test]
fn the_three_roots_exist_and_aspect2d_is_scaled_to_the_window() {
    let app = headless_app();
    let g = app.world().resource::<Global>();
    let (render, render2d, aspect2d) = (g.render, g.render2d, g.aspect2d);
    let w = app.world();
    assert_eq!(render.get_name(w), "render");
    assert_eq!(render2d.get_name(w), "render2d");
    assert_eq!(aspect2d.get_parent(w), render2d);
    assert!(render.get_parent(w).is_empty());
    // A point at x = 1.6 on aspect2d is at the right edge (x = 1) of render2d.
    let right = aspect2d.get_relative_point(w, aspect2d, Vec3::ZERO);
    assert_eq!(right, Vec3::ZERO);
    let p = render2d.get_relative_point(w, aspect2d, Vec3::new(1.6, 0.0, 1.0));
    assert!(p.abs_diff_eq(Vec3::new(1.0, 0.0, 1.0), 1e-6), "{p:?}");
}

#[test]
fn frame_runs_the_default_tasks_in_pandas_sort_order() {
    let mut app = headless_app();
    let names: Vec<String> = app
        .world()
        .resource::<PandaRuntime>()
        .task_mgr
        .all_task_names();
    assert_eq!(names, ["dataLoop", "eventManager", "ivalLoop"]);
    // An interval sees the frame the same step its start was requested before it.
    let seen: Arc<Mutex<Vec<f64>>> = Arc::default();
    let s = seen.clone();
    let id = app
        .world_mut()
        .resource_mut::<PandaRuntime>()
        .intervals
        .add(Interval::lerp_func(
            move |_, v| s.lock().unwrap().push(v),
            0.0,
            1.0,
            0.25,
            Blend::NoBlend,
        ));
    with_ctx(&mut app, |ctx| lerp::start(ctx, id));
    app.update();
    assert_eq!(*seen.lock().unwrap(), [0.0]);
}
