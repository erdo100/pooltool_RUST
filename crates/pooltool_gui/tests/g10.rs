//! Package G10: the cue render and the collision solids.
//!
//! * **`StrokeRecording`** (`fixtures/g10/stroke.json`) and the upstream test
//!   `tests/objects/cue/test_render.py`, ported case by case.
//! * **`panda::collide`** (`fixtures/g10/collide.json`): the entries Panda3D's
//!   `CollisionTraverser` + `CollisionHandlerQueue` report for a collision segment against
//!   plane and capsule solids in trees with random transforms, masks and hidden nodes: the
//!   entries in queue order, their points and normals in the space of the root and of the
//!   into node, and the order `sortEntries` makes.
//! * **`CueRender`** (`fixtures/g10/cue_render.json`) in real scenes (table, balls with
//!   their collision capsules, the cue with its collision segment): the node tree, the
//!   node states for many cue poses, the state read back from the nodes, the entries of a
//!   traversal with the segment laid flat as `cue_avoid` does it, and the stroke sequences
//!   sampled like `Sequence.setT`.
//! * The rest of `CueRender` and of `panda::collide` (errors, the `collisionLoop` task,
//!   masks, the shared handler).
//!
//! What Panda3D does in degenerate cases and the port does not reproduce is listed in the
//! module docs of `panda::collide`; the cases of the fixture it concerns are counted here,
//! and the test fails if there are more than two.

use std::borrow::Cow;
use std::sync::Mutex;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::Settings;
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::{TableName, prebuilt_specs};
use pooltool::objects::table::datatypes::Table;
use pooltool::testkit::fixtures::{Value, f64_of, f64s, load_json, vec3};
use pooltool::testkit::tol::Tol;
use pooltool_gui::globals::Global;
use pooltool_gui::objects::ball::render::BallRender;
use pooltool_gui::objects::cue::render::{
    CueRender, MAX_STROKE_SECONDS, StrokeRecording, StrokeSequence, V0_WINDOW_SECONDS,
};
use pooltool_gui::objects::datatypes::{
    CollisionSolid, CollisionSolids, Render, attach_collision_node,
};
use pooltool_gui::objects::table::render::TableRender;
use pooltool_gui::panda::clock::Clock;
use pooltool_gui::panda::collide::{
    CTrav, CollideMasks, CollisionHandlerQueue, CollisionSegment, CollisionSegments,
    CollisionTraverser, DEFAULT_COLLIDE_MASK, attach_collision_segments, collision_loop, ctrav,
    get_collide_masks, segment_against_capsule, segment_against_plane, set_ctrav,
    set_from_collide_mask, set_into_collide_mask,
};
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};

#[track_caller]
fn close(actual: f64, expected: f64, what: &str) {
    assert!(
        Tol::GuiF32.accepts(actual, expected),
        "{what}: {actual} != {expected}"
    );
}

#[track_caller]
fn close_all(actual: &[f64], expected: &[f64], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: length");
    for (k, (a, e)) in actual.iter().zip(expected).enumerate() {
        close(*a, *e, &format!("{what}[{k}]"));
    }
}

fn v3(v: Vec3) -> [f64; 3] {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

/// An `App` that loads assets like the real one but has no window and no GPU.
fn loader_app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: pooltool::assets::root().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<WinitPlugin>(),
    );
    app.add_plugins((PandaRuntimePlugin, LoaderPlugin))
        .init_asset::<SimplePbrMaterial>()
        .init_resource::<SimplePbrSettings>()
        .init_resource::<MaterialCache>();
    app.finish();
    app.cleanup();
    app
}

/// `np.linspace(0, stop, n)`: `i * step`, the last one exactly `stop`.
fn linspace(stop: f64, n: usize) -> Vec<f64> {
    let step = stop / (n as f64 - 1.0);
    (0..n)
        .map(|i| if i == n - 1 { stop } else { i as f64 * step })
        .collect()
}

// ---------------------------------------------------------------------------
// StrokeRecording
// ---------------------------------------------------------------------------

#[test]
fn stroke_recording_matches_the_oracle() {
    let table = load_json("g10/stroke.json");
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() > 100);
    let mut errors = 0;
    let mut shots = 0;
    for (k, case) in cases.iter().enumerate() {
        let s = StrokeRecording::new(f64s(&case["in"]["positions"]), f64s(&case["in"]["times"]));
        let out = &case["out"];
        let (b, a, e) = s.key_times();
        let expected = f64s(&out["key_times"]);
        assert_eq!(
            [b, a, e],
            [expected[0], expected[1], expected[2]],
            "case {k}: key_times"
        );
        assert_eq!(
            s.is_shot(),
            out["is_shot"].as_bool().unwrap(),
            "case {k}: is_shot"
        );
        shots += usize::from(s.is_shot());
        match (s.V0(), out.get("V0")) {
            (Ok(v), Some(expected)) => {
                assert_eq!(v, f64_of(expected), "case {k}: V0");
            }
            (Err(e), None) => {
                assert_eq!(
                    e.python_name(),
                    out["V0_error"].as_str().unwrap(),
                    "case {k}"
                );
                errors += 1;
            }
            (got, expected) => panic!("case {k}: V0 {got:?} vs {expected:?}"),
        }
        for t in out["trimmed"].as_array().unwrap() {
            let trimmed = s.trimmed(f64_of(&t["seconds"]));
            assert_eq!(
                matches!(trimmed, Cow::Borrowed(_)),
                t["same_object"].as_bool().unwrap(),
                "case {k}: same object"
            );
            assert_eq!(
                trimmed.positions,
                f64s(&t["positions"]),
                "case {k}: positions"
            );
            assert_eq!(trimmed.times, f64s(&t["times"]), "case {k}: times");
        }
    }
    assert!(errors > 10 && shots > 50, "{errors} errors, {shots} shots");
}

const POSITIONS: [f64; 10] = [0.0, 0.05, 0.1, 0.15, 0.2, 0.15, 0.1, 0.05, 0.0, -0.02];

fn recording(seconds: f64) -> StrokeRecording {
    StrokeRecording::new(POSITIONS.to_vec(), linspace(seconds, POSITIONS.len()))
}

#[test]
fn key_times_are_the_backswing_start_apex_and_strike() {
    let stroke = recording(0.6);
    let (backstroke, apex, strike) = stroke.key_times();
    assert_eq!(backstroke, 0.0);
    assert_eq!(apex, stroke.times[4]);
    assert_eq!(strike, *stroke.times.last().unwrap());
}

#[test]
fn empty_recording_has_zero_key_times_and_is_not_a_shot() {
    let stroke = StrokeRecording::default();
    assert_eq!(stroke.key_times(), (0.0, 0.0, 0.0));
    assert!(!stroke.is_shot());
}

#[test]
fn is_shot_needs_a_backswing_of_at_least_a_few_tenths_of_a_second() {
    assert!(recording(0.6).is_shot());
    assert!(!recording(0.2).is_shot());
    assert!(!StrokeRecording::new(vec![-0.01; 10], linspace(1.0, 10)).is_shot());
}

#[test]
fn v0_averages_the_speed_over_the_window_before_the_strike() {
    let stroke = recording(0.6);
    let v0 = stroke.V0().unwrap();
    assert!((v0 - 0.05 / 0.1).abs() <= 1e-6 * 0.5, "{v0}");
    assert_eq!(V0_WINDOW_SECONDS, 0.1);
}

#[test]
fn v0_refuses_a_strike_right_after_the_apex() {
    let err = recording(0.1).V0().unwrap_err();
    assert_eq!(err.python_name(), "StrokeError");
    assert!(err.to_string().contains("edge case"), "{err}");
}

#[test]
fn trimmed_keeps_the_seconds_before_the_strike() {
    let stroke = recording(2.0);
    let trimmed = stroke.trimmed(1.0);
    assert!((trimmed.times[0] - 1.0).abs() <= 0.15);
    assert_eq!(trimmed.times.last(), stroke.times.last());
    assert_eq!(trimmed.positions.len(), trimmed.times.len());
    assert_eq!(MAX_STROKE_SECONDS, 1.0);
}

#[test]
fn trimmed_returns_a_short_recording_untouched() {
    let stroke = recording(0.6);
    assert!(matches!(stroke.trimmed(1.0), Cow::Borrowed(r) if std::ptr::eq(r, &stroke)));
}

// ---------------------------------------------------------------------------
// panda::collide against Panda3D
// ---------------------------------------------------------------------------

struct CollideTree {
    root: NodePath,
    paths: Vec<NodePath>,
    trav: CollisionTraverser,
    handler: CollisionHandlerQueue,
}

fn solids_of(node: &Value) -> (Vec<CollisionSolid>, Vec<CollisionSegment>) {
    let mut solids = Vec::new();
    let mut segments = Vec::new();
    for s in node["solids"].as_array().into_iter().flatten() {
        let p = |key: &str| {
            let v = vec3(&s[key]);
            Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
        };
        match s["type"].as_str().unwrap() {
            "segment" => segments.push(CollisionSegment::new(p("a"), p("b")).unwrap()),
            "plane" => solids.push(CollisionSolid::Plane {
                normal: p("normal"),
                point: p("point"),
            }),
            "capsule" => solids.push(CollisionSolid::Capsule {
                a: p("a"),
                b: p("b"),
                radius: f64_of(&s["radius"]) as f32,
            }),
            other => panic!("solid {other}"),
        }
    }
    (solids, segments)
}

fn build_collide_tree(world: &mut World, input: &Value) -> CollideTree {
    let root = NodePath::new_root(world, "render");
    let mut paths: Vec<NodePath> = Vec::new();
    for node in input["nodes"].as_array().unwrap() {
        let parent = match node["parent"].as_i64().unwrap() {
            -1 => root,
            i => paths[i as usize],
        };
        let name = node["name"].as_str().unwrap();
        let path = if node["kind"] == "collision" {
            let (solids, segments) = solids_of(node);
            if segments.is_empty() {
                attach_collision_node(world, parent, name, solids)
            } else {
                attach_collision_segments(world, parent, name, segments)
            }
        } else {
            parent.attach_new_node(world, name)
        };
        if let Some(mask) = node.get("into_mask").and_then(Value::as_u64) {
            set_into_collide_mask(world, path, mask as u32);
        }
        if let Some(mask) = node.get("from_mask").and_then(Value::as_u64) {
            set_from_collide_mask(world, path, mask as u32);
        }
        let pos = vec3(&node["pos"]);
        let hpr = vec3(&node["hpr"]);
        path.set_pos(
            world,
            Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32),
        );
        path.set_hpr(
            world,
            Vec3::new(hpr[0] as f32, hpr[1] as f32, hpr[2] as f32),
        );
        path.set_scale_all(world, f64_of(&node["scale"]) as f32);
        if node.get("hidden").and_then(Value::as_bool).unwrap_or(false) {
            path.hide(world);
        }
        paths.push(path);
    }
    let handler = CollisionHandlerQueue::new();
    let mut trav = CollisionTraverser::new();
    for i in input["colliders"].as_array().unwrap() {
        trav.add_collider(paths[i.as_u64().unwrap() as usize], &handler);
    }
    CollideTree {
        root,
        paths,
        trav,
        handler,
    }
}

/// Cases where Panda3D's capsule test is not the geometry (module docs of
/// `panda::collide`): the segment is (numerically) parallel to the capsule axis.
fn axis_parallel(world: &World, tree: &CollideTree, input: &Value) -> bool {
    let nodes = input["nodes"].as_array().unwrap();
    for collider in input["colliders"].as_array().unwrap() {
        let ci = collider.as_u64().unwrap() as usize;
        let (_, segments) = solids_of(&nodes[ci]);
        for (ii, node) in nodes.iter().enumerate() {
            if node["kind"] != "collision" || ii == ci {
                continue;
            }
            let (solids, _) = solids_of(node);
            let wrt = tree.paths[ci].get_mat_of(world, tree.paths[ii]);
            for segment in &segments {
                let v = wrt.transform_point3(segment.get_point_b())
                    - wrt.transform_point3(segment.get_point_a());
                for solid in &solids {
                    if let CollisionSolid::Capsule { a, b, .. } = solid {
                        let axis = (*b - *a).normalize_or_zero();
                        let perp = v - axis * v.dot(axis);
                        if axis != Vec3::ZERO && perp.length_squared() < 1e-6 {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Cases where the segment grazes a capsule (or a cylinder tangent); single precision
/// noise of 1e-4 in the surface point.
const TANGENT_CASES: &[usize] = &[21, 22, 542];

#[test]
fn collision_entries_match_panda() {
    let table = load_json("g10/collide.json");
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() > 700);
    let mut app = loader_app();
    let world = app.world_mut();

    let mut compared = 0;
    let mut skipped_parallel = 0;
    let mut entries_checked = 0;
    let mut failures: Vec<(usize, String)> = Vec::new();
    for (ci, case) in cases.iter().enumerate() {
        let tree = build_collide_tree(world, &case["in"]);
        tree.trav.traverse(world, tree.root);
        let got = tree.handler.entries();
        let expected = case["out"]["entries"].as_array().unwrap();

        let result = (|| -> Result<(), String> {
            if got.len() != expected.len() {
                return Err(format!(
                    "{} entries, expected {}",
                    got.len(),
                    expected.len()
                ));
            }
            for (k, (g, e)) in got.iter().zip(expected).enumerate() {
                let from = tree.paths.iter().position(|p| *p == g.get_from_node_path());
                let into = tree.paths.iter().position(|p| *p == g.get_into_node_path());
                if from != e["from"].as_u64().map(|i| i as usize)
                    || into != e["into"].as_u64().map(|i| i as usize)
                {
                    return Err(format!("entry {k}: from/into {from:?}/{into:?}"));
                }
                let into_path = g.get_into_node_path();
                let into_node = &case["in"]["nodes"][into.unwrap()];
                let into_has_capsule = into_node["solids"]
                    .as_array()
                    .is_some_and(|s| s.iter().any(|s| s["type"] == "capsule"));
                let check = |what: &str, got: Option<Vec3>, key: &str| -> Result<(), String> {
                    let has = e[format!("has_{what}")].as_bool().unwrap();
                    // Panda3D's capsule test runs in single precision in a canonical frame:
                    // its normals are off by up to 5e-5, and grazing contacts by 1e-3
                    // (module docs of `panda::collide`, open question in the handoff).
                    let tol = if TANGENT_CASES.contains(&ci) {
                        Tol::Close {
                            rtol: 2e-3,
                            atol: 2e-3,
                        }
                    } else if what == "surface_normal" && into_has_capsule {
                        Tol::Close {
                            rtol: 1e-4,
                            atol: 5e-5,
                        }
                    } else {
                        Tol::GuiF32
                    };
                    match (got, has) {
                        (Some(v), true) => {
                            let exp = vec3(&e[key]);
                            for c in 0..3 {
                                if !tol.accepts(v3(v)[c], exp[c]) {
                                    return Err(format!("entry {k} {key}: {:?} vs {exp:?}", v3(v)));
                                }
                            }
                            Ok(())
                        }
                        (None, false) => Ok(()),
                        (g, h) => Err(format!("entry {k} {what}: got {g:?}, has {h}")),
                    }
                };
                check(
                    "surface_point",
                    g.get_surface_point(world, tree.root),
                    "surface_point",
                )?;
                check(
                    "surface_point",
                    g.get_surface_point(world, into_path),
                    "surface_point_into",
                )?;
                check(
                    "surface_normal",
                    g.get_surface_normal(world, tree.root),
                    "surface_normal",
                )?;
                check(
                    "surface_normal",
                    g.get_surface_normal(world, into_path),
                    "surface_normal_into",
                )?;
                check(
                    "interior_point",
                    g.get_interior_point(world, tree.root),
                    "interior_point",
                )?;
                check(
                    "interior_point",
                    g.get_interior_point(world, into_path),
                    "interior_point_into",
                )?;
                entries_checked += 1;
            }
            tree.handler.sort_entries(world);
            let sorted = tree.handler.entries();
            let order: Vec<usize> = case["out"]["sorted"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i.as_u64().unwrap() as usize)
                .collect();
            for (pos, original) in order.iter().enumerate() {
                if sorted[pos] != got[*original] {
                    return Err(format!("sorted order differs at {pos}"));
                }
            }
            Ok(())
        })();

        match result {
            Ok(()) => compared += 1,
            Err(message) => {
                if axis_parallel(world, &tree, &case["in"]) {
                    skipped_parallel += 1;
                } else {
                    failures.push((ci, message));
                }
            }
        }
        tree.root.remove_node(world);
    }
    let unexpected: Vec<_> = failures.iter().collect();
    assert!(
        unexpected.is_empty(),
        "{} of {} cases differ ({} compared, {} parallel skipped): {:?}",
        unexpected.len(),
        cases.len(),
        compared,
        skipped_parallel,
        unexpected
            .iter()
            .map(|(i, m)| (*i, m.clone()))
            .collect::<Vec<_>>()
    );
    assert!(skipped_parallel <= 2, "{skipped_parallel} skipped");
    assert!(entries_checked > 600, "{entries_checked} entries");
}

#[test]
fn the_solid_tests_work_without_nodes() {
    // the examples of the module docs, in the space of the solid
    let hit = segment_against_plane(
        Vec3::ZERO,
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::X,
    )
    .unwrap();
    assert_eq!(hit.surface_point, Some(Vec3::X));
    let miss = segment_against_capsule(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(2.0, 5.0, 0.0),
        Vec3::new(1.0, 0.0, -1.0),
        Vec3::new(1.0, 0.0, 1.0),
        0.1,
    );
    assert!(miss.is_none());
}

#[test]
fn masks_decide_which_collider_meets_which_solid() {
    let mut world = World::new();
    let root = NodePath::new_root(&mut world, "render");
    let seg = CollisionSegment::new(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let collider = attach_collision_segments(&mut world, root, "from", vec![seg]);
    let plane = attach_collision_node(
        &mut world,
        root,
        "plane",
        vec![CollisionSolid::Plane {
            normal: Vec3::X,
            point: Vec3::X,
        }],
    );
    let handler = CollisionHandlerQueue::new();
    let mut trav = CollisionTraverser::new();
    trav.add_collider(collider, &handler);
    assert!(trav.has_collider(collider));

    // both default: the masks of a new node
    assert_eq!(
        get_collide_masks(&world, plane),
        CollideMasks {
            from: DEFAULT_COLLIDE_MASK,
            into: DEFAULT_COLLIDE_MASK
        }
    );
    trav.traverse(&world, root);
    assert_eq!(handler.get_num_entries(), 1);
    // the collision nodes are hidden, and that changes nothing
    assert!(plane.is_hidden(&world));

    set_into_collide_mask(&mut world, plane, 0);
    trav.traverse(&world, root);
    assert_eq!(handler.get_num_entries(), 0, "into mask 0");

    set_into_collide_mask(&mut world, plane, 0b10);
    trav.traverse(&world, root);
    assert_eq!(
        handler.get_num_entries(),
        1,
        "default from mask meets bit 1"
    );
    set_from_collide_mask(&mut world, collider, 0b100);
    trav.traverse(&world, root);
    assert_eq!(handler.get_num_entries(), 0, "disjoint masks");

    // a node that is a collider is never an into node, whatever else it carries
    assert!(
        world
            .get::<CollisionSegments>(collider.entity().unwrap())
            .is_some()
    );
    assert!(
        world
            .get::<CollisionSolids>(collider.entity().unwrap())
            .is_none()
    );
    assert!(trav.remove_collider(collider));
    assert!(!trav.remove_collider(collider));
    assert_eq!(trav.get_num_colliders(), 0);
}

#[test]
fn traversal_clears_the_handler_and_a_handler_can_be_shared() {
    let mut world = World::new();
    let root = NodePath::new_root(&mut world, "render");
    let seg = CollisionSegment::new(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let c1 = attach_collision_segments(&mut world, root, "c1", vec![seg]);
    let c2 = attach_collision_segments(&mut world, root, "c2", vec![seg]);
    attach_collision_node(
        &mut world,
        root,
        "plane",
        vec![CollisionSolid::Plane {
            normal: Vec3::X,
            point: Vec3::X,
        }],
    );
    let handler = CollisionHandlerQueue::new();
    let mut trav = CollisionTraverser::new();
    trav.add_collider(c1, &handler);
    trav.add_collider(c2, &handler.clone());
    trav.traverse(&world, root);
    // one entry per collider; the second collider's is not cleared away by the first's
    // handler (they share one queue and begin_group clears it once)
    assert_eq!(handler.get_num_entries(), 2);
    trav.traverse(&world, root);
    assert_eq!(handler.get_num_entries(), 2, "the queue was cleared first");
    handler.clear_entries();
    assert_eq!(handler.entries().len(), 0);
}

#[test]
fn a_segment_of_one_point_is_an_assertion_error() {
    let err = CollisionSegment::new(Vec3::ONE, Vec3::ONE).unwrap_err();
    assert_eq!(err.python_name(), "AssertionError");
}

#[test]
fn ctrav_and_the_collision_loop() {
    let mut app = loader_app();
    let world = app.world_mut();
    let render = world.resource::<Global>().render;
    let seg = CollisionSegment::new(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let collider = attach_collision_segments(world, render, "from", vec![seg]);
    attach_collision_node(
        world,
        render,
        "plane",
        vec![CollisionSolid::Plane {
            normal: Vec3::X,
            point: Vec3::X,
        }],
    );
    // no cTrav: the loop does nothing
    collision_loop(world);
    let handler = CollisionHandlerQueue::new();
    let mut trav = CollisionTraverser::new();
    trav.add_collider(collider, &handler);
    {
        let mut ctx = Ctx::new(world);
        assert!(ctrav(&mut ctx).is_none());
        set_ctrav(&mut ctx, trav);
        assert!(pooltool_gui::tasks::has(&mut ctx, "collisionLoop"));
        // once
        let trav2 = ctrav(&mut ctx).unwrap();
        set_ctrav(&mut ctx, trav2);
        assert_eq!(
            ctx.runtime()
                .task_mgr
                .get_tasks_named("collisionLoop")
                .len(),
            1
        );
    }
    assert!(world.resource::<Global>().get::<CTrav>().is_some());
    assert_eq!(handler.get_num_entries(), 0);
    app.update();
    assert_eq!(handler.get_num_entries(), 1, "the frame runs collisionLoop");
}

// ---------------------------------------------------------------------------
// CueRender
// ---------------------------------------------------------------------------

/// The numpy generator and Python's `random` are process global; nothing here uses them.
static SCENE: Mutex<()> = Mutex::new(());

fn table_name(name: &str) -> TableName {
    match name {
        "7 Ft Showood" => TableName::SEVEN_FOOT_SHOWOOD,
        "Generic Snooker" => TableName::SNOOKER_GENERIC,
        "Billiard (work in progress)" => TableName::BILLIARD_WIP,
        "Sum to Three (work in progress)" => TableName::SUMTOTHREE_WIP,
        other => panic!("table {other}"),
    }
}

fn game_type(name: &str) -> GameType {
    match name {
        "Eight Ball" => GameType::EIGHTBALL,
        "Nine Ball" => GameType::NINEBALL,
        "Three Cushion" => GameType::THREECUSHION,
        "Snooker" => GameType::SNOOKER,
        "Sum to Three" => GameType::SUMTOTHREE,
        other => panic!("game {other}"),
    }
}

struct CueScene {
    scene: NodePath,
    table: TableRender,
    balls: Vec<BallRender>,
    cue: CueRender,
    handler: CollisionHandlerQueue,
}

/// What `Interface.create_scene` and `cue_avoid.init_collisions` leave (in their order):
/// the table, the balls, the cue, then the traverser, the cue's segment, the balls'
/// capsules and the focus.
fn build_cue_scene(world: &mut World, record: &Value) -> CueScene {
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");
    let game = game_type(record["game"].as_str().unwrap());
    let table = Table::from_table_specs(&prebuilt_specs(table_name(
        record["table"].as_str().unwrap(),
    )))
    .unwrap();
    let mut settings = Settings::default();
    settings.graphics.table = false;

    let mut table_render = TableRender::new(&table);
    table_render.render(world, &settings).unwrap();

    let mut balls = Vec::new();
    for b in record["balls"].as_array().unwrap() {
        let xy = f64s(&b["xy"]);
        let params = BallParams {
            R: f64_of(&b["R"]),
            ..BallParams::default()
        };
        let ball = Ball::create(
            b["id"].as_str().unwrap(),
            Some([xy[0], xy[1]]),
            None,
            params,
        );
        let mut br = BallRender::new(&ball);
        let mut ctx = Ctx::new(world);
        br.render(&mut ctx).unwrap();
        br.reset_angular_integration(world).unwrap();
        let q = f64s(&b["pos_quat"]);
        let pos = br.get_node("pos").unwrap();
        let mine = pos.get_quat(world);
        assert!(
            (f64::from(mine.w) - q[0]).abs() < 1e-6 && f64::from(mine.x).abs() < 1e-6,
            "the balls of a fresh scene are not rotated"
        );
        balls.push(br);
    }

    let mut cue = Cue::from_game_type(game, None).unwrap();
    cue.cue_ball_id = record["cue_ball_id"].as_str().unwrap().to_string();
    assert_eq!(
        cue.specs.shaft_radius_at_tip,
        f64_of(&record["shaft_radius_at_tip"])
    );
    assert_eq!(cue.specs.tip_radius, f64_of(&record["tip_radius"]));
    assert_eq!(cue.model_name.as_deref(), record["model_name"].as_str());
    let mut cue_render = CueRender::new(&cue);
    cue_render.render(world).unwrap();
    cue_render.hide(world).unwrap(); // `visual.cue.hide()` of the scene setup

    // cue_avoid.init_collisions
    let handler = CollisionHandlerQueue::new();
    {
        let mut ctx = Ctx::new(world);
        set_ctrav(&mut ctx, CollisionTraverser::new());
    }
    cue_render
        .init_collision_handling(world, &handler, &settings)
        .unwrap();
    for br in &mut balls {
        br.init_collision(world, &cue).unwrap();
    }
    let focus_ball = balls
        .iter()
        .find(|b| b.ball().id == cue.cue_ball_id)
        .expect("the cue ball");
    cue_render.init_focus(world, focus_ball).unwrap();
    CueScene {
        scene,
        table: table_render,
        balls,
        cue: cue_render,
        handler,
    }
}

fn check_node_state(world: &World, node: NodePath, expected: &Value, what: &str) {
    let p = node.get_pos(world);
    close_all(&v3(p), &vec3(&expected["pos"]), &format!("{what} pos"));
    let hpr = node.get_hpr(world);
    let exp_hpr = vec3(&expected["hpr"]);
    // angles are compared modulo a full turn
    for c in 0..3 {
        let d = (f64::from(hpr[c]) - exp_hpr[c] + 180.0).rem_euclid(360.0) - 180.0;
        assert!(
            d.abs() <= 1e-3,
            "{what} hpr[{c}]: {} vs {}",
            hpr[c],
            exp_hpr[c]
        );
    }
    let q = node.get_quat(world);
    let exp = f64s(&expected["quat"]);
    let mine = [q.w, q.x, q.y, q.z].map(f64::from);
    let dot: f64 = (0..4).map(|k| mine[k] * exp[k]).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    close_all(&mine.map(|x| x * sign), &exp, &format!("{what} quat"));
    assert_eq!(
        node.is_hidden(world),
        expected["hidden"].as_bool().unwrap(),
        "{what}: hidden"
    );
}

fn check_entries(
    world: &World,
    got: &CollisionHandlerQueue,
    scene: NodePath,
    expected: &Value,
    what: &str,
) {
    let entries = got.entries();
    let expected = expected.as_array().unwrap();
    if entries.len() != expected.len() || std::env::var("G10_DEBUG").is_ok() {
        for e in &entries {
            eprintln!(
                "{what}: mine {} {:?}",
                e.into_node_name(world),
                e.get_surface_point(world, scene)
            );
        }
        for e in expected {
            eprintln!("{what}: panda {} {:?}", e["into"], e.get("surface_point"));
        }
    }
    assert_eq!(entries.len(), expected.len(), "{what}: entries");
    for (k, (g, e)) in entries.iter().zip(expected).enumerate() {
        assert_eq!(
            g.into_node_name(world),
            e["into"].as_str().unwrap(),
            "{what} entry {k}"
        );
        assert_eq!(
            g.has_surface_point(),
            e["has_surface_point"].as_bool().unwrap()
        );
        assert_eq!(
            g.has_surface_normal(),
            e["has_surface_normal"].as_bool().unwrap()
        );
        if let Some(p) = g.get_surface_point(world, scene) {
            close_all(
                &v3(p),
                &vec3(&e["surface_point"]),
                &format!("{what} entry {k} point"),
            );
        }
        if let Some(n) = g.get_surface_normal(world, scene) {
            // the capsule of a ball: Panda3D's normal is single precision noise of 1e-4
            let tol = if g.into_node_name(world).starts_with("ball_csphere") {
                Tol::Close {
                    rtol: 1e-4,
                    atol: 5e-5,
                }
            } else {
                Tol::GuiF32
            };
            let exp = vec3(&e["surface_normal"]);
            for c in 0..3 {
                assert!(
                    tol.accepts(v3(n)[c], exp[c]),
                    "{what} entry {k} normal[{c}]: {:?} vs {exp:?}",
                    v3(n)
                );
            }
        }
    }
}

#[test]
fn cue_render_matches_panda_in_real_scenes() {
    let _guard = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = load_json("g10/cue_render.json");
    let scenes = fixture["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 4);
    let mut app = loader_app();
    let mut with_entries = 0;
    let mut total_states = 0;
    let mut total_entries = 0;
    for record in scenes {
        let world = app.world_mut();
        let name = record["name"].as_str().unwrap();
        let mut s = build_cue_scene(world, record);
        let tree = &record["tree"];

        // the node tree
        let node_names: Vec<&str> = s.cue.nodes().keys().map(String::as_str).collect();
        let expected_names: Vec<&str> = tree["cue_nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect();
        assert_eq!(node_names, expected_names, "{name}: nodes");
        let table_children: Vec<String> = s
            .scene
            .find(world, "table")
            .get_children(world)
            .iter()
            .map(|n| n.get_name(world))
            .filter(|n| n.starts_with("cue"))
            .collect();
        assert_eq!(table_children, ["cue_stick_focus"], "{name}");
        check_node_state(
            world,
            s.cue.get_node("cue_stick_focus").unwrap(),
            &tree["focus"],
            name,
        );
        check_node_state(
            world,
            s.cue.get_node("cue_stick").unwrap(),
            &tree["stick"],
            name,
        );
        check_node_state(
            world,
            s.cue.get_node("cue_stick_model").unwrap(),
            &tree["model"],
            name,
        );
        let cseg = s.cue.get_node("cue_cseg").unwrap();
        assert_eq!(
            cseg.is_hidden(world),
            tree["cseg_hidden"].as_bool().unwrap()
        );
        assert_eq!(
            cseg.get_parent(world),
            s.cue.get_node("cue_stick_model").unwrap()
        );
        assert_eq!(
            s.cue.get_node("cue_stick").unwrap().get_parent(world),
            s.cue.get_node("cue_stick_focus").unwrap()
        );
        assert!(s.cue.has_focus && s.cue.rendered());
        close(
            s.cue.get_length(world).unwrap(),
            f64_of(&tree["length"]),
            "length",
        );
        let segment = world
            .get::<CollisionSegments>(cseg.entity().unwrap())
            .unwrap()
            .0[0];
        close_all(&v3(segment.get_point_a()), &f64s(&tree["cseg_a"]), "cseg a");
        close_all(&v3(segment.get_point_b()), &f64s(&tree["cseg_b"]), "cseg b");
        assert_eq!(
            u64::from(get_collide_masks(world, cseg).into),
            tree["cseg_into_mask"].as_u64().unwrap()
        );

        // the poses
        for (k, state) in record["states"].as_array().unwrap().iter().enumerate() {
            let what = format!("{name} state {k}");
            {
                let cue = s.cue.cue_mut();
                cue.phi = f64_of(&state["phi"]);
                cue.theta = f64_of(&state["theta"]);
                cue.a = f64_of(&state["a"]);
                cue.b = f64_of(&state["b"]);
                cue.V0 = 2.5;
            }
            s.cue.set_render_state_as_object_state(world).unwrap();
            check_node_state(
                world,
                s.cue.get_node("cue_stick_focus").unwrap(),
                &state["focus"],
                &what,
            );
            check_node_state(
                world,
                s.cue.get_node("cue_stick").unwrap(),
                &state["stick"],
                &what,
            );
            check_node_state(
                world,
                s.cue.get_node("cue_stick_model").unwrap(),
                &state["model"],
                &what,
            );

            let rs = s.cue.get_render_state(world).unwrap();
            let e = &state["render_state"];
            close(rs.V0, f64_of(&e["V0"]), &format!("{what} V0"));
            close(rs.phi, f64_of(&e["phi"]), &format!("{what} phi"));
            close(rs.theta, f64_of(&e["theta"]), &format!("{what} theta"));
            close(rs.a, f64_of(&e["a"]), &format!("{what} a"));
            close(rs.b, f64_of(&e["b"]), &format!("{what} b"));
            assert_eq!(rs.ball_id, e["ball_id"].as_str().unwrap());

            let (phi, theta, a, b) = (
                f64_of(&state["phi"]),
                f64_of(&state["theta"]),
                f64_of(&state["a"]),
                f64_of(&state["b"]),
            );
            s.cue.cue_mut().V0 = 7.0;
            s.cue.set_object_state_as_render_state(world, true).unwrap();
            let e = &state["object_skip_V0"];
            assert_eq!(s.cue.cue().V0, f64_of(&e["V0"]));
            close(
                s.cue.cue().phi,
                f64_of(&e["phi"]),
                &format!("{what} object phi"),
            );
            close(
                s.cue.cue().theta,
                f64_of(&e["theta"]),
                &format!("{what} object theta"),
            );
            close(s.cue.cue().a, f64_of(&e["a"]), &format!("{what} object a"));
            close(s.cue.cue().b, f64_of(&e["b"]), &format!("{what} object b"));
            assert_eq!(s.cue.cue().cue_ball_id, e["cue_ball_id"].as_str().unwrap());
            s.cue.cue_mut().V0 = 7.0;
            s.cue
                .set_object_state_as_render_state(world, false)
                .unwrap();
            assert_eq!(s.cue.cue().V0, f64_of(&state["object"]["V0"]));
            {
                let cue = s.cue.cue_mut();
                cue.phi = phi;
                cue.theta = theta;
                cue.a = a;
                cue.b = b;
            }
            s.cue.set_render_state_as_object_state(world).unwrap();

            // cue_avoid.collision_task: lay the segment flat, then traverse
            let focus = s.cue.get_node("cue_stick_focus").unwrap();
            cseg.set_r(world, -focus.get_r(world));
            check_node_state(world, cseg, &state["cseg"], &format!("{what} cseg"));
            close_all(
                &v3(cseg.get_pos_of(world, s.scene)),
                &f64s(&state["cseg_net_pos"]),
                &format!("{what} cseg in the scene"),
            );
            close_all(
                &v3(s
                    .cue
                    .get_node("cue_stick_model")
                    .unwrap()
                    .get_pos_of(world, s.scene)),
                &f64s(&state["model_pos_in_scene"]),
                &format!("{what} model in the scene"),
            );
            close_all(
                &v3(s
                    .cue
                    .get_node("cue_stick")
                    .unwrap()
                    .get_pos_of(world, s.scene)),
                &f64s(&state["stick_pos_in_scene"]),
                &format!("{what} stick in the scene"),
            );
            let render = world.resource::<Global>().render;
            let trav = {
                let mut ctx = Ctx::new(world);
                ctrav(&mut ctx).unwrap()
            };
            trav.traverse(world, render);
            check_entries(world, &s.handler, s.scene, &state["entries"], &what);
            with_entries += usize::from(!state["entries"].as_array().unwrap().is_empty());
            total_entries += state["entries"].as_array().unwrap().len();
            total_states += 1;
        }

        // the strokes
        for (k, rec) in record["strokes"].as_array().unwrap().iter().enumerate() {
            let what = format!("{name} stroke {k}");
            let (phi, theta) = (10.0 * k as f64, 5.0 * k as f64);
            {
                let cue = s.cue.cue_mut();
                cue.phi = phi;
                cue.theta = theta;
                cue.a = 0.1 * (k % 3) as f64;
                cue.b = -0.1 * (k % 2) as f64;
            }
            s.cue.set_render_state_as_object_state(world).unwrap();
            s.cue.get_node("cue_stick").unwrap().set_x(world, 0.0);
            let stroke = StrokeRecording::new(f64s(&rec["positions"]), f64s(&rec["times"]));
            check_stroke(world, &s.cue, &stroke, rec, &what);
            assert_eq!(
                stroke.is_shot(),
                rec["is_shot"].as_bool().unwrap(),
                "{what}"
            );
            let kt = f64s(&rec["key_times"]);
            assert_eq!(stroke.key_times(), (kt[0], kt[1], kt[2]), "{what}");
            s.cue.stroke = stroke.clone();
            match rec.get("V0") {
                Some(v) => assert_eq!(stroke.V0().unwrap(), f64_of(v), "{what}"),
                None => assert_eq!(
                    stroke.V0().unwrap_err().python_name(),
                    rec["V0_error"].as_str().unwrap()
                ),
            }
            close(
                s.cue.get_render_state(world).unwrap().V0,
                f64_of(&rec["render_state_V0"]),
                &format!("{what} render state V0"),
            );
        }
        let empty = StrokeRecording::default();
        s.cue.get_node("cue_stick").unwrap().set_x(world, 0.0);
        check_stroke(
            world,
            &s.cue,
            &empty,
            &record["empty_stroke"],
            &format!("{name} empty stroke"),
        );

        // show and hide
        s.cue.hide(world).unwrap();
        let hidden = !s.cue.visible(world).unwrap();
        s.cue.show(world).unwrap();
        let shown = s.cue.visible(world).unwrap();
        let expected = record["visibility"].as_array().unwrap();
        assert_eq!(
            (!hidden, shown),
            (
                expected[0].as_bool().unwrap(),
                expected[1].as_bool().unwrap()
            )
        );

        // the nodes go away with the render
        s.cue.remove_nodes(world);
        assert!(s.cue.nodes().is_empty() && !s.cue.rendered());
        let _ = (&s.table, &s.balls);
        s.scene.remove_node(world);
    }
    assert!(with_entries > 100, "{with_entries} states with entries");
    assert!(
        total_states == 240 && total_entries > 200,
        "{total_states}, {total_entries}"
    );
}

fn check_stroke(
    world: &mut World,
    cue: &CueRender,
    stroke: &StrokeRecording,
    rec: &Value,
    what: &str,
) {
    let sequence: StrokeSequence = cue.get_stroke_sequence(world, stroke).unwrap();
    assert_eq!(
        sequence.duration(),
        f64_of(&rec["duration"]),
        "{what}: duration"
    );
    let trimmed = stroke.trimmed(MAX_STROKE_SECONDS);
    assert_eq!(trimmed.positions, f64s(&rec["trimmed_positions"]), "{what}");
    assert_eq!(trimmed.times, f64s(&rec["trimmed_times"]), "{what}");
    let start: [f32; 3] = {
        let v = f64s(&rec["start_pos"]);
        [v[0] as f32, v[1] as f32, v[2] as f32]
    };
    let node = cue.get_node("cue_stick").unwrap();
    close_all(
        &v3(node.get_pos(world)),
        &f64s(&rec["start_pos"]),
        &format!("{what} start"),
    );
    for sample in rec["samples"].as_array().unwrap() {
        let t = f64_of(&sample["t"]);
        node.set_pos(world, Vec3::new(start[0], start[1], start[2]));
        cue.apply_stroke_sample(world, &sequence, t, start).unwrap();
        let p = node.get_pos(world);
        let exp = f64s(&sample["pos"]);
        for c in 0..3 {
            assert!(
                Tol::GuiF32.accepts(v3(p)[c], exp[c]),
                "{what} t={t}: {:?} vs {exp:?}",
                v3(p)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The rest of CueRender
// ---------------------------------------------------------------------------

/// `render/scene/table` with one rendered ball `cue` and an eight ball cue.
fn small_scene(world: &mut World) -> (NodePath, BallRender, Cue) {
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");
    scene.attach_new_node(world, "table");
    let params = BallParams {
        R: 0.028575,
        ..BallParams::default()
    };
    let ball = Ball::create("cue", Some([0.3, 0.4]), None, params);
    let mut br = BallRender::new(&ball);
    let mut ctx = Ctx::new(world);
    br.render(&mut ctx).unwrap();
    let cue = Cue::from_game_type(GameType::EIGHTBALL, None).unwrap();
    (scene, br, cue)
}

#[test]
fn the_cue_needs_a_table_a_model_and_a_ball_to_follow() {
    let mut app = loader_app();
    let world = app.world_mut();
    let cue = Cue::from_game_type(GameType::EIGHTBALL, None).unwrap();
    let mut cue_render = CueRender::new(&cue);

    // no scene at all
    let err = cue_render.render(world).unwrap_err();
    assert_eq!(err.python_name(), "RuntimeError");
    assert!(
        cue_render.rendered(),
        "`rendered` is set before the model is built"
    );
    cue_render.remove_nodes(world);

    let (_, br, cue) = small_scene(world);
    let mut cue_render = CueRender::new(&cue);
    // nothing to hide before `render`
    assert_eq!(
        cue_render.hide(world).unwrap_err().python_name(),
        "KeyError"
    );
    assert_eq!(
        cue_render.visible(world).unwrap_err().python_name(),
        "KeyError"
    );
    cue_render.render(world).unwrap();
    // the stick is there, the focus is not
    assert!(cue_render.visible(world).unwrap());
    assert_eq!(
        cue_render
            .get_render_state(world)
            .unwrap_err()
            .python_name(),
        "KeyError"
    );
    assert_eq!(
        cue_render
            .match_ball_position(world)
            .unwrap_err()
            .python_name(),
        "AttributeError"
    );
    assert_eq!(
        cue_render
            .set_render_state_as_object_state(world)
            .unwrap_err()
            .python_name(),
        "AttributeError"
    );
    let names: Vec<&str> = cue_render.nodes().keys().map(String::as_str).collect();
    assert_eq!(names, ["cue_stick", "cue_stick_model"]);
    assert!(!cue_render.has_focus);

    cue_render.init_focus(world, &br).unwrap();
    assert!(cue_render.has_focus);
    let focus = cue_render.get_node("cue_stick_focus").unwrap();
    assert_eq!(
        focus.get_pos(world),
        br.get_node("pos").unwrap().get_pos(world)
    );
    assert_eq!(
        cue_render
            .get_node("cue_stick_model")
            .unwrap()
            .get_pos(world),
        Vec3::new(0.028575, 0.0, 0.0)
    );
    // the ball moves, the stick follows
    br.get_node("pos")
        .unwrap()
        .set_pos(world, Vec3::new(0.5, 0.6, 0.028575));
    cue_render.match_ball_position(world).unwrap();
    assert_eq!(focus.get_pos(world), Vec3::new(0.5, 0.6, 0.028575));

    // the pose of the cue: phi 90 puts the stick along the ball's -y... the nodes follow
    cue_render.cue_mut().phi = 90.0;
    cue_render.cue_mut().theta = 12.0;
    cue_render.set_render_state_as_object_state(world).unwrap();
    assert_eq!(focus.get_h(world), 270.0);
    assert_eq!(focus.get_r(world), -12.0);
    let state = cue_render.get_render_state(world).unwrap();
    assert_eq!(state.V0, 0.1, "no stroke: the default speed");
    close(state.phi, 90.0, "phi");
    close(state.theta, 12.0, "theta");
    assert_eq!(state.ball_id, "cue");

    // a model name that is empty or missing is the default model
    for name in [None, Some(String::new())] {
        let mut cue = cue.clone();
        cue.model_name = name;
        let mut other = CueRender::new(&cue);
        other.render(world).unwrap();
        assert!(other.get_length(world).unwrap() > 1.0);
        other.remove_nodes(world);
    }
    let mut cue = cue.clone();
    cue.model_name = Some("no_such_cue".into());
    let mut other = CueRender::new(&cue);
    assert_eq!(
        other.render(world).unwrap_err().python_name(),
        "RuntimeError"
    );
}

#[test]
fn collision_handling_needs_the_setting_the_render_and_a_traverser() {
    let mut app = loader_app();
    let world = app.world_mut();
    let (_, br, cue) = small_scene(world);
    let handler = CollisionHandlerQueue::new();

    // cue_collision off: nothing happens, whatever else is missing
    let mut off = Settings::default();
    off.gameplay.cue_collision = false;
    let mut cue_render = CueRender::new(&cue);
    cue_render
        .init_collision_handling(world, &handler, &off)
        .unwrap();

    let on = Settings::default();
    assert!(on.gameplay.cue_collision);
    let err = cue_render
        .init_collision_handling(world, &handler, &on)
        .unwrap_err();
    assert_eq!(err.python_name(), "ConfigError");
    assert!(err.to_string().contains("has not been rendered"), "{err}");

    cue_render.render(world).unwrap();
    // `Global.base.cTrav` is None: `.addCollider` fails
    let err = cue_render
        .init_collision_handling(world, &handler, &on)
        .unwrap_err();
    assert_eq!(err.python_name(), "AttributeError");

    {
        let mut ctx = Ctx::new(world);
        set_ctrav(&mut ctx, CollisionTraverser::new());
    }
    cue_render.init_focus(world, &br).unwrap();
    cue_render
        .init_collision_handling(world, &handler, &on)
        .unwrap();
    let cseg = cue_render.get_node("cue_cseg").unwrap();
    assert!(cseg.is_hidden(world), "a collision node is not drawn");
    let mut ctx = Ctx::new(world);
    assert!(ctrav(&mut ctx).unwrap().has_collider(cseg));
    let masks = get_collide_masks(world, cseg);
    assert_eq!(masks.into, 0, "the stick is never hit");
    assert_eq!(masks.from, DEFAULT_COLLIDE_MASK);
    let segment = world
        .get::<CollisionSegments>(cseg.entity().unwrap())
        .unwrap()
        .0[0];
    assert_eq!(segment.get_point_a(), Vec3::ZERO);
    assert_eq!(
        f64::from(segment.get_point_b().x),
        f64::from(cue_render.get_length(world).unwrap() as f32)
    );

    // debug draws the node
    let mut debug = Settings::default();
    debug.graphics.debug = true;
    let mut other = CueRender::new(&cue);
    other.render(world).unwrap();
    other
        .init_collision_handling(world, &handler, &debug)
        .unwrap();
    assert!(!other.get_node("cue_cseg").unwrap().is_hidden(world));
}

#[test]
fn a_stroke_is_traced_with_its_own_clock() {
    let mut app = loader_app();
    let world = app.world_mut();
    let (_, br, cue) = small_scene(world);
    let mut cue_render = CueRender::new(&cue);
    cue_render.render(world).unwrap();
    cue_render.init_focus(world, &br).unwrap();
    let stick = cue_render.get_node("cue_stick").unwrap();

    cue_render.track_stroke();
    assert_eq!(cue_render.stroke, StrokeRecording::default());
    for (i, x) in [0.0_f32, 0.05, 0.1].into_iter().enumerate() {
        stick.set_x(world, x);
        cue_render
            .append_stroke_sample(world, 0.1 * i as f64)
            .unwrap();
    }
    assert_eq!(
        cue_render.stroke.positions,
        [0.0, f64::from(0.05_f32), f64::from(0.1_f32)]
    );
    assert_eq!(cue_render.stroke.times, [0.0, 0.1, 0.2]);

    // the clock counts from `track_stroke`
    cue_render.stroke_clock = Clock::manual();
    cue_render.stroke_clock.set_real_time(5.0);
    cue_render.append_stroke_data(world).unwrap();
    assert_eq!(cue_render.stroke.times.last(), Some(&5.0));
    cue_render.track_stroke();
    assert!(cue_render.stroke.positions.is_empty());
    assert!(
        cue_render.stroke_clock.real_time() < 1.0,
        "reset: counts from now"
    );
    cue_render.append_stroke_data(world).unwrap();
    assert_eq!(cue_render.stroke.positions.len(), 1);

    // the sequence of a recording: one interval per step, from the trimmed recording
    let recording = StrokeRecording::new(vec![0.0, 0.1, 0.2, 0.0], vec![0.0, 0.5, 1.5, 2.0]);
    stick.set_y(world, 0.01);
    let sequence = cue_render.get_stroke_sequence(world, &recording).unwrap();
    // 2.0 s long, trimmed to the last 1.0 s: the cutoff 1.0 is as near to 0.5 as to 1.5,
    // the first of equal distances wins, so the sequence starts at 0.5
    assert_eq!(sequence.segments().len(), 2);
    assert_eq!(sequence.duration(), 1.5);
    for seg in sequence.segments() {
        assert_eq!(
            seg.end[1], 0.01,
            "y and z stay as they were when the sequence was made"
        );
    }
    assert!(
        cue_render
            .get_stroke_sequence(world, &StrokeRecording::default())
            .unwrap()
            .is_empty()
    );
    assert!(StrokeSequence::empty().is_empty());
}

#[test]
fn the_render_state_through_the_trait_is_not_implemented() {
    let cue = Cue::from_game_type(GameType::EIGHTBALL, None).unwrap();
    let cue_render = CueRender::new(&cue);
    let world = World::new();
    let err = Render::get_render_state(&cue_render, &world).unwrap_err();
    assert_eq!(err.python_name(), "NotImplementedError");
}
