//! Package G06: the camera (`ani/camera/`).
//!
//! Replays the scenarios of `fixtures/g06/camera_ops.json` (a real Panda3D `Camera`
//! on a window-less `ShowBase`, written by `oracle/gen_g06.py`) on
//! [`pooltool_gui::camera::Camera`] with the tolerance class `GuiF32`, and checks
//! `CameraState` (JSON round trip, `random`) against `fixtures/g06/camera_state_files.json`.
//! The upstream test suite has no camera tests; the quirk tests are unit tests.

use bevy::prelude::*;
use pooltool::error::Error;
use pooltool::objects::table::datatypes::Table;
use pooltool::objects::table::specs::TableType;
use pooltool::ptmath::compat::random;
use pooltool::testkit::fixtures::{Value, load_json, load_table, run_table};
use pooltool::testkit::tol::Tol;
use pooltool_gui::camera::{Camera, CameraState, camera_states};
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn v3(v: &Value) -> [f64; 3] {
    let a = v.as_array().expect("vec3");
    [f(&a[0]), f(&a[1]), f(&a[2])]
}

fn opt_v3(v: &Value) -> Option<[f64; 3]> {
    if v.is_null() { None } else { Some(v3(v)) }
}

fn state_of(v: &Value) -> CameraState {
    CameraState {
        cam_hpr: v3(&v["cam_hpr"]),
        cam_pos: v3(&v["cam_pos"]),
        fixation_hpr: opt_v3(&v["fixation_hpr"]),
        fixation_pos: opt_v3(&v["fixation_pos"]),
    }
}

fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(PandaRuntimePlugin);
    app
}

fn close(a: f64, e: f64) -> bool {
    Tol::GuiF32.accepts(a, e)
}

fn assert_pos(a: [f64; 3], e: [f64; 3], what: &str) {
    for i in 0..3 {
        assert!(close(a[i], e[i]), "{what}: {a:?} != {e:?}");
    }
}

/// HPR angles agree modulo 360 degrees (Panda normalizes differently in places).
fn assert_hpr(a: [f64; 3], e: [f64; 3], what: &str) {
    for i in 0..3 {
        let diff = (a[i] - e[i] + 180.0).rem_euclid(360.0) - 180.0;
        assert!(
            close(a[i], a[i] - diff),
            "{what}: {a:?} != {e:?} (component {i})"
        );
    }
}

fn assert_opt_pos(a: Option<[f64; 3]>, e: &Value, what: &str) {
    match (a, opt_v3(e)) {
        (None, None) => {}
        (Some(a), Some(e)) => assert_pos(a, e, what),
        (a, e) => panic!("{what}: {a:?} != {e:?}"),
    }
}

fn assert_opt_hpr(a: Option<[f64; 3]>, e: &Value, what: &str) {
    match (a, opt_v3(e)) {
        (None, None) => {}
        (Some(a), Some(e)) => assert_hpr(a, e, what),
        (a, e) => panic!("{what}: {a:?} != {e:?}"),
    }
}

/// The snapshot of the oracle (`snapshot` in `gen_g06.py`) against the camera.
fn check_snapshot(cam: &Camera, world: &World, snap: &Value, what: &str) {
    let state = cam.state(world);
    assert_pos(state.cam_pos, v3(&snap["pos"]), &format!("{what}: pos"));
    assert_hpr(state.cam_hpr, v3(&snap["hpr"]), &format!("{what}: hpr"));
    assert_opt_pos(
        state.fixation_pos,
        &snap["fix_pos"],
        &format!("{what}: fix_pos"),
    );
    assert_opt_hpr(
        state.fixation_hpr,
        &snap["fix_hpr"],
        &format!("{what}: fix_hpr"),
    );
    if cam.fixated {
        let phi = cam.phi(world);
        let theta = cam.theta(world);
        // phi is taken modulo 360, so 0 and 360 are one angle.
        let dphi = (phi - f(&snap["phi"]) + 180.0).rem_euclid(360.0) - 180.0;
        assert!(
            close(phi, phi - dphi),
            "{what}: phi {phi} != {}",
            snap["phi"]
        );
        assert!(
            close(theta, f(&snap["theta"])),
            "{what}: theta {theta} != {}",
            snap["theta"]
        );
        let s = cam.fixation_object.get_scale(world);
        assert_pos(
            [f64::from(s.x), f64::from(s.y), f64::from(s.z)],
            v3(&snap["obj_scale"]),
            &format!("{what}: obj_scale"),
        );
    } else {
        assert!(snap["phi"].is_null(), "{what}: oracle camera is fixated");
    }
    let names: Vec<&str> = snap["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    let have: Vec<&str> = cam.states.keys().map(String::as_str).collect();
    assert_eq!(have, names, "{what}: stored states");
    assert_eq!(
        cam.last_state.as_deref(),
        snap["last_state"].as_str(),
        "{what}: last_state"
    );
}

/// Python's stub mouse reports exactly `dx` and `dy`: put the cursor at the origin,
/// forget the movement, then move it by the (f32) amounts.
fn script_mouse(ctx: &mut Ctx, dx: f64, dy: f64) {
    let mut g = ctx.global();
    let m = &mut g.mouse;
    m.watcher.has_mouse = true;
    m.watcher.x = 0.0;
    m.watcher.y = 0.0;
    m.touch();
    m.watcher.x = dx as f32;
    m.watcher.y = dy as f32;
}

fn apply(cam: &mut Camera, ctx: &mut Ctx, op: &Value) -> Result<(), Error> {
    let name = op["op"].as_str().unwrap();
    match name {
        "zoom" => cam.zoom(ctx.world(), f(&op["s"])),
        "rotate" => {
            let opt = |k: &str| {
                if op[k].is_null() {
                    None
                } else {
                    Some(f(&op[k]))
                }
            };
            cam.rotate(ctx.world(), opt("phi"), opt("theta"))
        }
        "move_fixation" => cam.move_fixation(ctx.world(), v3(&op["pos"])),
        "store_state" => cam.store_state(
            ctx.world(),
            op["name"].as_str().unwrap(),
            op["overwrite"].as_bool().unwrap(),
        ),
        "load_saved_state" => cam.load_saved_state(
            ctx.world(),
            op["name"].as_str().unwrap(),
            op["ok_if_not_exists"].as_bool().unwrap(),
        ),
        "load_state" => cam.load_state(ctx.world(), &state_of(&op["state"])),
        "zoom_via_mouse" | "rotate_via_mouse" | "move_fixation_via_mouse" => {
            script_mouse(ctx, f(&op["dx"]), f(&op["dy"]));
            match name {
                "zoom_via_mouse" => cam.zoom_via_mouse(ctx),
                "rotate_via_mouse" => cam.rotate_via_mouse(
                    ctx,
                    op["fine"].as_bool().unwrap(),
                    op["theta_only"].as_bool().unwrap(),
                ),
                _ => cam.move_fixation_via_mouse(ctx),
            }
        }
        other => panic!("unknown op {other}"),
    }
}

// ------------------------------------------------------------------ scenarios

#[test]
fn camera_ops_match_panda3d() {
    let fx = load_json("g06/camera_ops.json");
    let scenarios = fx["cases"].as_array().expect("cases");
    assert!(scenarios.len() >= 8);
    let mut steps_checked = 0;
    let mut errors_checked = 0;
    for sc in scenarios {
        let name = sc["name"].as_str().unwrap();
        let mut app = headless_app();
        let mut ctx = Ctx::new(app.world_mut());
        let mut cam = Camera::new();
        cam.init(&mut ctx).unwrap();
        if !sc["fixate"].is_null() {
            let render = ctx.global().render;
            let table = render.attach_new_node(ctx.world(), "table");
            cam.fixate(ctx.world(), v3(&sc["fixate"]["pos"]), table);
        }
        check_snapshot(
            &cam,
            ctx.world(),
            &sc["initial"],
            &format!("{name}: initial"),
        );
        for (i, (op, step)) in sc["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(sc["steps"].as_array().unwrap())
            .enumerate()
        {
            let what = format!("{name}: step {i} ({})", op["op"]);
            let result = apply(&mut cam, &mut ctx, op);
            match (&result, step.get("error").and_then(Value::as_str)) {
                (Ok(()), None) => {}
                (Err(e), Some(py)) => {
                    assert_eq!(e.python_name(), py, "{what}: error class");
                    errors_checked += 1;
                }
                (Ok(()), Some(py)) => panic!("{what}: Python raised {py}, Rust did not"),
                (Err(e), None) => panic!("{what}: Rust raised {e}, Python did not"),
            }
            check_snapshot(&cam, ctx.world(), step, &what);
            steps_checked += 1;
        }
    }
    assert!(steps_checked > 500, "only {steps_checked} steps");
    assert!(errors_checked >= 3, "only {errors_checked} errors");
}

// --------------------------------------------------------------- CameraState

#[test]
fn stored_states_are_the_files_of_the_oracle() {
    let table = load_table("g06/camera_state_files.json");
    let mut named = 0;
    run_table(&table, |case| {
        let Some(name) = case.input.get("name") else {
            return Ok(());
        };
        let name = name.as_str().unwrap();
        let out = case.out.as_ref().unwrap();
        let expected = state_of(&out["state"]);
        let got = camera_states()
            .get(name)
            .ok_or_else(|| format!("no stored state {name}"))?;
        if *got != expected {
            return Err(format!("{name}: {got:?} != {expected:?}"));
        }
        named += 1;
        Ok(())
    });
    assert_eq!(named, 6);
    assert_eq!(camera_states().len(), 6);
}

#[test]
fn state_json_round_trip_writes_what_python_writes() {
    let table = load_table("g06/camera_state_files.json");
    let dir = std::env::temp_dir().join(format!("g06_states_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    run_table(&table, |case| {
        let Some(name) = case.input.get("name") else {
            return Ok(());
        };
        let name = name.as_str().unwrap();
        let out = case.out.as_ref().unwrap();
        let state = state_of(&out["state"]);
        let path = dir.join(format!("{name}.json"));
        state.to_json(&path).map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let text = text.replace("\r\n", "\n");
        let expected = out["json_text"].as_str().unwrap();
        if text != expected {
            return Err(format!("{name}: written\n{text}\nexpected\n{expected}"));
        }
        let back = CameraState::from_json(&path).map_err(|e| e.to_string())?;
        if back != state {
            return Err(format!("{name}: round trip {back:?} != {state:?}"));
        }
        Ok(())
    });
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn random_state_matches_numpy_seeds() {
    let table = load_table("g06/camera_state_files.json");
    let mut n = 0;
    run_table(&table, |case| {
        let Some(seed) = case.input.get("seed") else {
            return Ok(());
        };
        random::seed(seed.as_u64().unwrap() as u32);
        let t = Table::default(TableType::POCKET).map_err(|e| e.to_string())?;
        let got = CameraState::random(&t).map_err(|e| e.to_string())?;
        let e = state_of(&case.out.as_ref().unwrap()["state"]);
        let pairs = [
            (got.cam_hpr, e.cam_hpr),
            (got.cam_pos, e.cam_pos),
            (got.fixation_hpr.unwrap(), e.fixation_hpr.unwrap()),
            (got.fixation_pos.unwrap(), e.fixation_pos.unwrap()),
        ];
        for (a, b) in pairs {
            for i in 0..3 {
                if !Tol::Unit.accepts(a[i], b[i]) {
                    return Err(format!("seed {seed}: {got:?} != {e:?}"));
                }
            }
        }
        n += 1;
        Ok(())
    });
    assert_eq!(n, 10);
}

#[test]
fn state_without_a_key_is_a_structuring_error() {
    let dir = std::env::temp_dir().join(format!("g06_bad_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.json");
    std::fs::write(&path, r#"{"cam_hpr": [0, 0, 0], "cam_pos": [1, 2]}"#).unwrap();
    let err = CameraState::from_json(&path).unwrap_err();
    assert!(matches!(err, Error::Structure(_)), "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

// -------------------------------------------------------------------- quirks

fn fixated_camera(app: &mut App) -> Camera {
    let mut ctx = Ctx::new(app.world_mut());
    let mut cam = Camera::new();
    cam.init(&mut ctx).unwrap();
    let render = ctx.global().render;
    let table: NodePath = render.attach_new_node(ctx.world(), "table");
    cam.fixate(ctx.world(), [0.5, 1.0, 0.03], table);
    cam
}

#[test]
fn zoom_before_fixate_moves_then_raises_attribute_error() {
    let mut app = headless_app();
    let mut ctx = Ctx::new(app.world_mut());
    let mut cam = Camera::new();
    cam.init(&mut ctx).unwrap();
    cam.node.set_pos(ctx.world(), Vec3::new(2.0, 0.0, 0.0));
    let err = cam.zoom(ctx.world(), 0.5).unwrap_err();
    assert_eq!(err.python_name(), "AttributeError");
    assert_eq!(cam.node.get_x(ctx.world()), 1.0);
}

#[test]
fn rotate_does_not_clamp_theta() {
    let mut app = headless_app();
    let cam = fixated_camera(&mut app);
    cam.rotate(app.world_mut(), Some(10.0), Some(120.0))
        .unwrap();
    assert!(close(cam.theta(app.world()), 120.0));
}

#[test]
fn rotate_via_mouse_clamps_theta_to_zero_and_ninety() {
    let mut app = headless_app();
    let cam = fixated_camera(&mut app);
    let mut ctx = Ctx::new(app.world_mut());
    script_mouse(&mut ctx, 0.0, 1000.0);
    cam.rotate_via_mouse(&mut ctx, false, false).unwrap();
    assert!(close(cam.theta(ctx.world()), 0.0) || cam.theta(ctx.world()).abs() < 1e-4);
    script_mouse(&mut ctx, 0.0, -1000.0);
    cam.rotate_via_mouse(&mut ctx, false, false).unwrap();
    assert!(close(cam.theta(ctx.world()), 90.0));
}

#[test]
fn fine_control_never_changes_theta() {
    let mut app = headless_app();
    let cam = fixated_camera(&mut app);
    let mut ctx = Ctx::new(app.world_mut());
    let before = cam.theta(ctx.world());
    script_mouse(&mut ctx, 0.2, 0.3);
    cam.rotate_via_mouse(&mut ctx, true, false).unwrap();
    assert!(close(cam.theta(ctx.world()), before));
}

#[test]
fn null_fixation_state_on_fixated_camera_moves_node_then_raises_type_error() {
    let mut app = headless_app();
    let cam = fixated_camera(&mut app);
    let state = CameraState {
        cam_hpr: [90.0, 0.0, 5.0],
        cam_pos: [1.5, 0.0, 0.0],
        fixation_hpr: None,
        fixation_pos: None,
    };
    let err = cam.load_state(app.world_mut(), &state).unwrap_err();
    assert_eq!(err.python_name(), "TypeError");
    assert!(close(f64::from(cam.node.get_x(app.world())), 1.5));
}

#[test]
fn store_state_refuses_to_overwrite_and_load_of_a_missing_name_fails() {
    let mut app = headless_app();
    let mut cam = fixated_camera(&mut app);
    cam.store_state(app.world(), "a", false).unwrap();
    let err = cam.store_state(app.world(), "a", false).unwrap_err();
    assert_eq!(err.python_name(), "PoolToolError");
    cam.store_state(app.world(), "a", true).unwrap();
    assert!(
        cam.load_saved_state(app.world_mut(), "nope", false)
            .is_err()
    );
    cam.load_saved_state(app.world_mut(), "nope", true).unwrap();
}
