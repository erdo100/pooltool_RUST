//! Package G09: ball and table render (`objects/ball/render.py`,
//! `objects/table/render.py`, `Render` of `objects/datatypes.py`).
//!
//! * **Panda quirks** (`fixtures/g09/panda_quirks.json`): the quantized color scale,
//!   `Quat * Quat`, and the interval lerps the playback sequence is built on.
//! * **Table boxes** (`fixtures/g09/table_boxes.json`) and the upstream test
//!   `test_bounding_box_is_measured_without_a_window`.
//! * **The node tree of a racked table per game** against the O01 dumps
//!   (`fixtures/gui/layout/scene_<game>.json`): names, local transforms, hidden
//!   flags, render attributes and bounds of the table, the balls, their shadow layers
//!   and the collision nodes; the carom table of deviation D1.
//! * **Ball playback** (`fixtures/g09/ball_playback.json`): `set_history` (quaternions
//!   and shadow heights) and the sampled sequence of `get_playback_sequence` against the
//!   node states Panda leaves after `Sequence.setT(t)`.
//! * The remaining behavior of `BallRender` (shadow task, orientation, fade, patch).
//!
//! The look of the racks (screens 3D-9) needs a GPU: `examples/g09_rack_screens.rs`.

use std::sync::Mutex;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::{Settings, TableStyle};
use pooltool::game::datatypes::GameType;
use pooltool::layouts::get_rack;
use pooltool::objects::ball::datatypes::{Ball, BallHistory, BallOrientation};
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::objects::table::collection::{TableName, prebuilt_specs};
use pooltool::objects::table::datatypes::Table;
use pooltool::ptmath::compat::random;
use pooltool::testkit::fixtures::{Value, f64_of, f64s, load_json, vec3};
use pooltool::testkit::tol::Tol;
use pooltool_gui::globals::Global;
use pooltool_gui::objects::ball::render::{
    BallRender, FADE_START, TAIL_DURATION, get_quat, lerp_pos, lerp_quat, quat_mul, set_quat,
    shadow_update_task,
};
use pooltool_gui::objects::datatypes::{
    CollisionSolid, CollisionSolids, Render, RenderError, quantize_color_scale,
};
use pooltool_gui::objects::table::render::TableRender;
use pooltool_gui::panda::loader::LoaderPlugin;
use pooltool_gui::panda::nodepath::{NodeAttribs, Transparency};
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};
use pooltool_gui::table_box::TableBox;
use pooltool_gui::tasks;

/// The numpy generator is process global: the tests that draw from it take turns.
static RNG: Mutex<()> = Mutex::new(());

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

fn f32s(v: &Value) -> Vec<f32> {
    f64s(v).into_iter().map(|x| x as f32).collect()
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

// ---------------------------------------------------------------------------
// Panda quirks
// ---------------------------------------------------------------------------

fn quirk_cases(kind: &str) -> Vec<Value> {
    let table = load_json("g09/panda_quirks.json");
    let cases: Vec<Value> = table["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == kind)
        .cloned()
        .collect();
    assert!(!cases.is_empty(), "no {kind} cases in the fixture");
    cases
}

#[test]
fn alpha_scale_is_quantized_like_panda() {
    let cases = quirk_cases("alpha_scale");
    assert!(cases.len() > 80);
    for case in &cases {
        let x = f64_of(&case["in"]["x"]);
        let expected = f64_of(&case["out"]) as f32;
        assert_eq!(quantize_color_scale(x), expected, "x = {x}");
    }
}

#[test]
fn quat_product_is_pandas() {
    for (k, case) in quirk_cases("quat_mul").iter().enumerate() {
        let a: [f32; 4] = f32s(&case["in"]["a"]).try_into().unwrap();
        let b: [f32; 4] = f32s(&case["in"]["b"]).try_into().unwrap();
        let expected = f64s(&case["out"]);
        let product = quat_mul(a, b).map(f64::from);
        close_all(&product, &expected, &format!("case {k}"));
    }
}

#[test]
fn lerp_of_positions_is_bit_exact() {
    for (k, case) in quirk_cases("lerp_pos").iter().enumerate() {
        let i = &case["in"];
        let p0: [f32; 3] = f32s(&i["pos0"]).try_into().unwrap();
        let p1: [f32; 3] = f32s(&i["pos1"]).try_into().unwrap();
        let (t, duration) = (f64_of(&i["t"]), f64_of(&i["duration"]));
        let d = if t >= duration { 1.0 } else { t / duration } as f32;
        let expected: [f32; 3] = f32s(&case["out"]).try_into().unwrap();
        assert_eq!(lerp_pos(p0, p1, d), expected, "case {k}");
    }
}

/// The forward axis (+Y) of a quaternion `(r, i, j, k)`.
fn forward(q: [f64; 4]) -> [f64; 3] {
    let [r, i, j, k] = q;
    [
        2.0 * (i * j - r * k),
        1.0 - 2.0 * (i * i + k * k),
        2.0 * (j * k + r * i),
    ]
}

#[test]
fn lerp_of_orientations_follows_the_forward_axes() {
    let mut checked = 0;
    let mut skipped = 0;
    for (k, case) in quirk_cases("lerp").iter().enumerate() {
        let i = &case["in"];
        let q0: [f32; 4] = f32s(&i["quat0"]).try_into().unwrap();
        let q1: [f32; 4] = f32s(&i["quat1"]).try_into().unwrap();
        let (t, duration) = (f64_of(&i["t"]), f64_of(&i["duration"]));
        let d = if t >= duration { 1.0 } else { t / duration } as f32;

        // Forward axes opposite: Panda3D does something else there (documented
        // in `lerp_quat`; a half turn in one step cannot happen in a shot).
        let (fa, fb) = (forward(q0.map(f64::from)), forward(q1.map(f64::from)));
        let cos_w: f64 = (0..3).map(|c| fa[c] * fb[c]).sum();
        if 1.0 + cos_w < 1e-5 {
            skipped += 1;
            continue;
        }

        let expected = f64s(&case["out"]["quat"]);
        let got = lerp_quat(q0, q1, f64::from(d)).map(f64::from);
        // The weights grow without bound as the forward axes approach opposite
        // directions and amplify the single precision noise of Panda's result:
        // compare relative to the length of the result.
        let scale = expected.iter().map(|x| x * x).sum::<f64>().sqrt().max(1.0);
        for c in 0..4 {
            assert!(
                (got[c] - expected[c]).abs() <= 1e-5 * scale,
                "case {k} component {c}: {} != {} (d = {d})",
                got[c],
                expected[c]
            );
        }
        checked += 1;
    }
    assert!(checked > 300, "{checked} checked, {skipped} skipped");
    assert!(skipped <= 12, "{skipped} cases skipped");
}

#[test]
fn lerp_of_identical_or_roll_only_orientations_is_linear() {
    // Same forward axis (a rotation about +Y): the weights are (1 - d, d) and the
    // result is shorter than 1, as in Panda3D.
    let a = [1.0, 0.0, 0.0, 0.0];
    let half: f32 = 0.5_f32.sqrt();
    let b = [half, 0.0, half, 0.0];
    let mid = lerp_quat(a, b, 0.5);
    let expected = [(1.0 + half) / 2.0, 0.0, half / 2.0, 0.0];
    for c in 0..4 {
        assert!((mid[c] - expected[c]).abs() < 1e-6, "{mid:?}");
    }
    let norm: f32 = mid.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!(norm < 0.99);
    // The ends are the ends.
    assert_eq!(lerp_quat(a, b, 0.0), a);
    for c in 0..4 {
        assert!((lerp_quat(a, b, 1.0)[c] - b[c]).abs() < 1e-7);
    }
}

// ---------------------------------------------------------------------------
// Tables and racks
// ---------------------------------------------------------------------------

const GAMES: [(GameType, &str, TableName); 5] = [
    (
        GameType::EIGHTBALL,
        "eightball",
        TableName::SEVEN_FOOT_SHOWOOD,
    ),
    (
        GameType::NINEBALL,
        "nineball",
        TableName::SEVEN_FOOT_SHOWOOD,
    ),
    (
        GameType::THREECUSHION,
        "threecushion",
        TableName::BILLIARD_WIP,
    ),
    (GameType::SNOOKER, "snooker", TableName::SNOOKER_GENERIC),
    (
        GameType::SUMTOTHREE,
        "sumtothree",
        TableName::SUMTOTHREE_WIP,
    ),
];

fn table_of(name: TableName) -> Table {
    Table::from_table_specs(&prebuilt_specs(name)).unwrap()
}

fn settings(graphics_table: bool) -> Settings {
    let mut settings = Settings::default();
    settings.graphics.table = graphics_table;
    settings
}

fn scene_node(world: &mut World) -> NodePath {
    let render = world.resource::<Global>().render;
    render.attach_new_node(world, "scene")
}

#[test]
fn bounding_box_is_measured_without_a_window() {
    // tests/ani/test_table_box.py::test_bounding_box_is_measured_without_a_window
    let mut app = loader_app();
    let world = app.world_mut();
    let settings = settings(true);
    let table = Table::default(pooltool::objects::table::datatypes::TableType::POCKET).unwrap();
    let b = TableRender::new(&table)
        .bounding_box(world, &settings)
        .unwrap();

    assert_eq!(b.w, table.w().unwrap());
    assert_eq!(b.l, table.l().unwrap());
    assert!(b.x_min < 0.0 && 0.0 < table.w().unwrap() && table.w().unwrap() < b.x_max);
    assert!(b.y_min < 0.0 && 0.0 < table.l().unwrap() && table.l().unwrap() < b.y_max);
    assert!(0.0 < b.top && b.top < 0.1);
    assert_eq!(b.floor, -table.height);
}

#[test]
fn table_boxes_match_the_oracle() {
    let fixture = load_json("g09/table_boxes.json");
    let mut app = loader_app();
    let world = app.world_mut();
    let mut compared = 0;
    let mut carom = 0;
    for case in fixture["cases"].as_array().unwrap() {
        let input = &case["in"];
        let name = input["table"].as_str().unwrap();
        let graphics_table = input["graphics_table"].as_bool().unwrap();
        let (_, _, table_name) = GAMES
            .iter()
            .find(|(g, _, _)| g.value() == input["game"].as_str().unwrap())
            .unwrap();
        assert_eq!(table_name.value(), name);
        let table = table_of(*table_name);
        let expected = &case["out"];
        let render = TableRender::new(&table);
        let got = render
            .bounding_box(world, &settings(graphics_table))
            .unwrap();

        close(got.w, f64_of(&expected["w"]), "w");
        close(got.l, f64_of(&expected["l"]), "l");
        assert_eq!(got.floor, f64_of(&expected["floor"]), "floor");
        if render.uses_carom(&settings(graphics_table)) {
            // Deviation D1: the carom model, not the null plane. Its extent is that of
            // the model without the lamp (G18 checks it against the file's extras);
            // here it must be larger than the playing surface on every side.
            assert!(got.x_min < 0.0 && got.x_max > got.w, "{got:?}");
            assert!(got.y_min < 0.0 && got.y_max > got.l, "{got:?}");
            assert!(got.top > 0.0 && got.top < 0.2, "{got:?}");
            carom += 1;
            continue;
        }
        for (field, value) in [
            ("x_min", got.x_min),
            ("x_max", got.x_max),
            ("y_min", got.y_min),
            ("y_max", got.y_max),
            ("top", got.top),
        ] {
            close(value, f64_of(&expected[field]), &format!("{name} {field}"));
        }
        compared += 1;
    }
    assert_eq!(compared + carom, 10);
    assert_eq!(carom, 2);
}

/// A plain `render/scene/table` for the ball tests.
fn world_with_table(world: &mut World) -> NodePath {
    let scene = scene_node(world);
    scene.attach_new_node(world, "table")
}

fn pocket_ball(id: &str, xy: [f64; 2], radius: f64) -> Ball {
    let params = BallParams {
        R: radius,
        ..BallParams::default()
    };
    Ball::create(id, Some(xy), None, params)
}

// ---------------------------------------------------------------------------
// The node tree of a racked table against the O01 dumps
// ---------------------------------------------------------------------------

struct Dump {
    nodes: Vec<Value>,
}

impl Dump {
    fn load(slug: &str) -> Self {
        let v = load_json(&format!("gui/layout/scene_{slug}.json"));
        Dump {
            nodes: v["nodes"].as_array().unwrap().clone(),
        }
    }

    fn children(&self, parent: usize) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|i| self.nodes[*i]["parent"].as_i64() == Some(parent as i64))
            .collect()
    }

    fn named(&self, parent: usize, name: &str) -> Vec<usize> {
        self.children(parent)
            .into_iter()
            .filter(|i| self.nodes[*i]["name"] == name)
            .collect()
    }
}

/// The transform and the render attributes of a dumped node against ours.
#[track_caller]
fn check_node(world: &World, node: NodePath, dump: &Dump, index: usize, what: &str) {
    let d = &dump.nodes[index];
    let pos = d.get("pos").map_or([0.0; 3], vec3);
    let scale = d.get("scale").map_or([1.0; 3], vec3);
    let quat = d.get("quat").map_or([1.0, 0.0, 0.0, 0.0], |q| {
        let v = f64s(q);
        [v[0], v[1], v[2], v[3]]
    });
    let p = node.get_pos(world);
    close_all(
        &[p.x, p.y, p.z].map(f64::from),
        &pos,
        &format!("{what} pos"),
    );
    let s = node.get_scale(world);
    close_all(
        &[s.x, s.y, s.z].map(f64::from),
        &scale,
        &format!("{what} scale"),
    );
    let q = get_quat(world, node).map(f64::from);
    // q and -q are the same orientation
    let dot: f64 = (0..4).map(|k| q[k] * quat[k]).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    close_all(
        &q.map(|x| x * sign),
        &quat,
        &format!("{what} quat (dump {quat:?})"),
    );

    let own_hidden = matches!(
        world.get::<Visibility>(node.entity().unwrap()),
        Some(Visibility::Hidden)
    );
    assert_eq!(
        own_hidden,
        d.get("hidden").and_then(Value::as_bool).unwrap_or(false),
        "{what}: hidden"
    );

    let attribs = world.get::<NodeAttribs>(node.entity().unwrap()).unwrap();
    if let Some(sa) = d.get("state_attribs") {
        if let Some(t) = sa.get("transparency") {
            let expected = if t.as_i64() == Some(1) {
                Transparency::Alpha
            } else {
                Transparency::None
            };
            assert_eq!(attribs.transparency, expected, "{what}: transparency");
        }
        if let Some(w) = sa.get("depth_write") {
            assert_eq!(
                attribs.depth_write,
                Some(w.as_i64() != Some(0)),
                "{what}: depth_write"
            );
        }
        if let Some(cs) = sa.get("color_scale") {
            let expected = f64s(cs);
            close(
                f64::from(attribs.color_scale.w),
                expected[3],
                &format!("{what} alpha scale"),
            );
        }
    } else {
        assert_eq!(
            attribs.transparency,
            Transparency::None,
            "{what}: transparency"
        );
        assert_eq!(attribs.depth_write, None, "{what}: depth_write");
    }
}

/// The box around the meshes of a subtree in the frame of `render`.
fn bounds_in_render(world: &World, node: NodePath) -> Option<(Vec3, Vec3)> {
    let meshes = world.get_resource::<Assets<Mesh>>()?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut stack = vec![node.entity()?];
    while let Some(e) = stack.pop() {
        if let Some(handle) = world.get::<Mesh3d>(e)
            && let Some(mesh) = meshes.get(&handle.0)
            && let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        {
            let m = NodePath::from_entity(e).net_mat(world);
            for p in positions {
                let q = m.transform_point3(Vec3::from(*p));
                min = min.min(q);
                max = max.max(q);
            }
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    (min.x <= max.x).then_some((min, max))
}

struct Rack {
    table: TableRender,
    balls: Vec<BallRender>,
    scene: NodePath,
}

/// What `Interface.create_scene` + `Game._enter_game` leave for the table, the
/// balls and the cue-avoidance planes: the rack, the renders,
/// `reset_angular_integration`, `init_collision` of every ball.
///
/// With a `dump`, the balls are the dump's: the same ids in the same order, at the
/// dumped positions, with the initial orientation that leads to the dumped one. (The
/// rack of Python depends on the order of a `set` of strings, which the port does not
/// reproduce, so the ids of the seeded rack are not the dump's.)
fn build_rack(
    world: &mut World,
    game: GameType,
    table_name: TableName,
    graphics_table: bool,
    dump: Option<&Dump>,
) -> Rack {
    let settings = settings(graphics_table);
    let table = table_of(table_name);
    // `c.seed_globals(0)`: the numpy generator and Python's `random`
    random::seed(0);
    pooltool::compat::py_random::seed(0);
    let mut balls = get_rack(game, &table, None, None, 1e-3).unwrap();
    let cue = Cue::from_game_type(game, None).unwrap();
    if let Some(dump) = dump {
        balls = dumped_balls(&balls, dump);
    }

    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");

    let mut table_render = TableRender::new(&table);
    table_render.render(world, &settings).unwrap();

    let mut ball_renders = Vec::new();
    for ball in balls.values() {
        let mut br = BallRender::new(ball);
        {
            let mut ctx = Ctx::new(world);
            br.render(&mut ctx).unwrap();
        }
        br.reset_angular_integration(world).unwrap();
        ball_renders.push(br);
    }
    for br in &mut ball_renders {
        br.init_collision(world, &cue).unwrap();
    }
    Rack {
        table: table_render,
        balls: ball_renders,
        scene,
    }
}

/// The balls of a scene dump, made from the balls of a rack of the same game.
fn dumped_balls(
    rack: &pooltool::compat::IndexMap<String, Ball>,
    dump: &Dump,
) -> pooltool::compat::IndexMap<String, Ball> {
    let table = dump.named(0, "table")[0];
    let mut out = pooltool::compat::IndexMap::new();
    for child in dump.children(table) {
        let name = dump.nodes[child]["name"].as_str().unwrap();
        let Some(id) = name
            .strip_prefix("ball_")
            .and_then(|n| n.strip_suffix("_position"))
        else {
            continue;
        };
        let mut ball = rack
            .get(id)
            .unwrap_or_else(|| panic!("the rack has no ball {id}"))
            .clone();
        let pos = vec3(&dump.nodes[child]["pos"]);
        ball.state.rvw[0] = pos;

        // the model root below the position node: sphere = initial * pos, so
        // initial = sphere * conj(pos) with `pos` the normalized (1, 1, 1, 1)
        let sphere = dump
            .children(child)
            .into_iter()
            .find(|i| dump.nodes[*i]["type"] == "ModelRoot")
            .unwrap();
        let q = f32s(&dump.nodes[sphere]["quat"]);
        let q: [f32; 4] = q.try_into().unwrap();
        let conj = [0.5, -0.5, -0.5, -0.5];
        let initial = quat_mul(q, conj).map(f64::from);
        ball.initial_orientation = BallOrientation {
            pos: [1.0, 1.0, 1.0, 1.0],
            sphere: initial,
        };
        out.insert(id.to_string(), ball);
    }
    assert!(!out.is_empty());
    out
}

#[test]
fn the_rack_of_every_game_has_the_node_tree_of_python() {
    let _rng = RNG.lock().unwrap_or_else(|e| e.into_inner());
    for (game, slug, table_name) in GAMES {
        let mut app = loader_app();
        let world = app.world_mut();
        // The oracle's tables are drawn without the carom model (deviation D1).
        let dump = Dump::load(slug);
        let rack = build_rack(world, game, table_name, game_has_model(game), Some(&dump));

        let scene_index = 0;
        assert_eq!(dump.nodes[scene_index]["name"], "scene");
        let table_index = dump.named(scene_index, "table")[0];
        let table = rack.scene.find(world, "table");
        assert!(!table.is_empty(), "{slug}: no table");
        assert_eq!(table, rack.table.get_node("table").unwrap());

        // The table node: a real table is the model root (named after its glb
        // file by the loader, "table" by `render()`), a null table an empty node.
        let table_type = dump.nodes[table_index]["type"].as_str().unwrap();
        if table_type == "PandaNode" {
            // null model: one child with the plane scaled to (w, l, 1)
            let model = dump.children(table_index)[0];
            let ours = table.get_children(world)[0];
            check_node(world, ours, &dump, model, &format!("{slug} null plane"));
        }

        // Children of the table that the renders create, in the dump's order.
        let ours: Vec<NodePath> = table.get_children(world);
        let mut matched = 0;
        for child in dump.children(table_index) {
            let name = dump.nodes[child]["name"].as_str().unwrap();
            let kind = dump.nodes[child]["type"].as_str().unwrap();
            let ours_by_name: Vec<NodePath> = ours
                .iter()
                .copied()
                .filter(|n| n.get_name(world) == name)
                .collect();
            let dumped_by_name = dump.named(table_index, name);
            let is_ours = name.starts_with("ball_")
                || name.starts_with("shadow_")
                || name.starts_with("cushion_cplane_")
                || (name == "lines" && kind == "GeomNode");
            if !is_ours {
                continue;
            }
            let k = dumped_by_name.iter().position(|i| *i == child).unwrap();
            assert_eq!(
                ours_by_name.len(),
                dumped_by_name.len(),
                "{slug}: number of {name} nodes"
            );
            let node = ours_by_name[k];
            check_node(world, node, &dump, child, &format!("{slug} {name}"));
            matched += 1;

            if name.starts_with("ball_") && name.ends_with("_position") {
                check_ball_subtree(world, node, &dump, child, slug, name);
            }
            if name.starts_with("shadow_") {
                check_shadow_subtree(world, node, &dump, child, slug, name);
            }
            if kind == "CollisionNode" {
                let solids = world
                    .get::<CollisionSolids>(node.entity().unwrap())
                    .unwrap_or_else(|| panic!("{slug} {name}: no solids"));
                assert_eq!(solids.0.len(), 1);
            }
        }
        // 4 collision planes + 4 cushion lines (null model) + balls + shadows
        let expected = dump
            .children(table_index)
            .iter()
            .filter(|i| {
                let n = dump.nodes[**i]["name"].as_str().unwrap();
                n.starts_with("ball_")
                    || n.starts_with("shadow_")
                    || n.starts_with("cushion_cplane_")
                    || (n == "lines" && dump.nodes[**i]["type"] == "GeomNode")
            })
            .count();
        assert_eq!(matched, expected, "{slug}");
        assert!(matched >= 4 + 2 * rack.balls.len(), "{slug}: {matched}");
    }
}

/// Which games have a table model in the oracle (the others are the null plane).
fn game_has_model(game: GameType) -> bool {
    !matches!(game, GameType::THREECUSHION | GameType::SUMTOTHREE)
}

fn check_ball_subtree(
    world: &World,
    position: NodePath,
    dump: &Dump,
    index: usize,
    slug: &str,
    name: &str,
) {
    let id = name
        .strip_prefix("ball_")
        .unwrap()
        .strip_suffix("_position")
        .unwrap();
    let kids = dump.children(index);
    let ours = position.get_children(world);
    // `ball_<id>` first, then the model root
    let ball_dump = kids
        .iter()
        .copied()
        .find(|i| dump.nodes[*i]["name"] == format!("ball_{id}"))
        .unwrap();
    let ball_node = ours
        .iter()
        .copied()
        .find(|n| n.get_name(world) == format!("ball_{id}"))
        .unwrap();
    check_node(
        world,
        ball_node,
        dump,
        ball_dump,
        &format!("{slug} {name}/ball"),
    );
    // the capsule below
    let csphere = dump.children(ball_dump);
    let node_children = ball_node.get_children(world);
    assert_eq!(csphere.len(), 1, "{slug} {name}");
    assert_eq!(node_children.len(), 1, "{slug} {name}");
    check_node(
        world,
        node_children[0],
        dump,
        csphere[0],
        &format!("{slug} {name}/csphere"),
    );
    assert_eq!(
        node_children[0].get_name(world),
        format!("ball_csphere_{id}")
    );

    // the model root: scale (R / model radius) and the orientation
    let model_dump = kids
        .iter()
        .copied()
        .find(|i| dump.nodes[*i]["type"] == "ModelRoot")
        .unwrap();
    let model = ours
        .iter()
        .copied()
        .find(|n| *n != ball_node)
        .expect("the ball model");
    check_node(
        world,
        model,
        dump,
        model_dump,
        &format!("{slug} {name}/sphere"),
    );

    // The pose on the screen: the extent of the ball in render's frame.
    if let Some(b) = dump.nodes[index].get("bounds").filter(|b| !b.is_null()) {
        let expected_min = vec3(&b[0]);
        let expected_max = vec3(&b[1]);
        let (min, max) = bounds_in_render(world, position).unwrap();
        // The dump's box includes the collision capsule? No: it holds no geometry.
        // Offset by the scene node: the dump's `render` frame is ours.
        close_all(
            &[min.x, min.y, min.z].map(f64::from),
            &expected_min,
            &format!("{slug} {name} bounds min"),
        );
        close_all(
            &[max.x, max.y, max.z].map(f64::from),
            &expected_max,
            &format!("{slug} {name} bounds max"),
        );
    }
}

fn check_shadow_subtree(
    world: &World,
    shadow: NodePath,
    dump: &Dump,
    index: usize,
    slug: &str,
    name: &str,
) {
    let kids = dump.children(index);
    let ours = shadow.get_children(world);
    assert_eq!(kids.len(), 20, "{slug} {name}: shadow layers in the dump");
    assert_eq!(ours.len(), 20, "{slug} {name}: shadow layers");
    for (k, (d, o)) in kids.iter().zip(&ours).enumerate() {
        check_node(world, *o, dump, *d, &format!("{slug} {name} layer {k}"));
    }
}

#[test]
fn the_carom_table_is_the_model_root_without_lines() {
    let _rng = RNG.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = loader_app();
    let world = app.world_mut();
    let rack = build_rack(
        world,
        GameType::THREECUSHION,
        TableName::BILLIARD_WIP,
        true,
        None,
    );
    let table = rack.scene.find(world, "table");
    assert_eq!(table, rack.table.get_node("table").unwrap());
    assert!(rack.table.carom().is_some());
    let names: Vec<String> = table
        .get_children(world)
        .iter()
        .map(|n| n.get_name(world))
        .collect();
    assert!(!names.iter().any(|n| n == "lines"), "{names:?}");
    assert!(names.iter().any(|n| n == "cloth"), "{names:?}");
    assert_eq!(
        names
            .iter()
            .filter(|n| n.starts_with("cushion_cplane_"))
            .count(),
        4
    );
    assert_eq!(
        rack.table.table().table_type,
        pooltool::objects::table::datatypes::TableType::BILLIARD
    );

    // The playing surface is where the balls are: the models are in the table frame.
    let (w, l) = (
        rack.table.table().w().unwrap(),
        rack.table.table().l().unwrap(),
    );
    let (x0, x1, y0, y1) = rack.table.carom().unwrap().playing_surface(world).unwrap();
    close(f64::from(x1 - x0), w, "playing surface width");
    close(f64::from(y1 - y0), l, "playing surface length");

    // Another style and cloth come from the settings.
    let mut settings = Settings::default();
    settings.graphics.table_style = TableStyle::BLACK_ASH_FLUTED;
    let mut other = TableRender::new(rack.table.table());
    let b = other.bounding_box(world, &settings).unwrap();
    assert!(b.x_min < 0.0);
    other.remove_nodes(world);
}

#[test]
fn table_state_calls_raise_not_implemented() {
    let table = table_of(TableName::SEVEN_FOOT_SHOWOOD);
    let render = TableRender::new(&table);
    let world = World::new();
    for err in [
        render.get_render_state(&world).unwrap_err(),
        render.set_object_state_as_render_state().unwrap_err(),
        render.set_render_state_as_object_state().unwrap_err(),
    ] {
        assert_eq!(err.python_name(), "NotImplementedError");
    }
}

#[test]
fn cue_collision_setting_and_table_types_decide_the_planes() {
    let mut app = loader_app();
    let world = app.world_mut();
    scene_node(world);
    let table = table_of(TableName::SEVEN_FOOT_SHOWOOD);

    let mut off = settings(true);
    off.gameplay.cue_collision = false;
    let mut render = TableRender::new(&table);
    render.init_table(world, &off).unwrap();
    assert!(render.init_collisions(world, &off).unwrap().is_none());
    assert!(render.collision_nodes.is_empty());

    let on = settings(true);
    let last = render.init_collisions(world, &on).unwrap().unwrap();
    assert_eq!(last.get_name(world), "cushion_cplane_18");
    let keys: Vec<&String> = render.collision_nodes.keys().collect();
    assert_eq!(
        keys,
        [
            "cushion_ccapsule_3",
            "cushion_ccapsule_9",
            "cushion_ccapsule_12",
            "cushion_ccapsule_18"
        ]
    );
    // Each plane's normal faces into the table: its point is on the cushion and the
    // table center is on the positive side.
    let (cx, cy) = table.center().unwrap();
    for node in render.collision_nodes.values() {
        let solids = &world
            .get::<CollisionSolids>(node.entity().unwrap())
            .unwrap()
            .0;
        let CollisionSolid::Plane { normal, point } = solids[0] else {
            panic!("not a plane");
        };
        let side = normal.dot(Vec3::new(cx as f32, cy as f32, 0.0) - point);
        assert!(side > 0.0, "the plane faces away from the table: {side}");
        assert!(node.is_hidden(world));
    }

    // debug shows them
    let mut debug = settings(true);
    debug.graphics.debug = true;
    let mut render = TableRender::new(&table);
    render.init_table(world, &debug).unwrap();
    render.init_collisions(world, &debug).unwrap();
    assert!(render.collision_nodes.values().all(|n| !n.is_hidden(world)));
}

#[test]
fn debug_draws_the_bounding_box_in_orange() {
    let mut app = loader_app();
    let world = app.world_mut();
    scene_node(world);
    let table = table_of(TableName::SEVEN_FOOT_SHOWOOD);
    let mut debug = settings(true);
    debug.graphics.debug = true;
    let mut render = TableRender::new(&table);
    render.render(world, &debug).unwrap();
    let node = render.get_node("bounding_box").unwrap();
    let attribs = world.get::<NodeAttribs>(node.entity().unwrap()).unwrap();
    assert!(attribs.light_off);
    assert_eq!(attribs.depth_test, Some(false));
    assert_eq!(attribs.bin, Some(("fixed".to_string(), 0)));
    // its extent is the box
    let b = render.bounding_box(world, &debug).unwrap();
    let (min, max) = node.get_tight_bounds(world).unwrap();
    close(f64::from(min.x), b.x_min, "box x_min");
    close(f64::from(max.z), b.top, "box top");
    close(f64::from(min.z), b.floor, "box floor");
    // twelve edges
    let mesh = world.get::<Mesh3d>(node.entity().unwrap()).unwrap();
    let meshes = world.resource::<Assets<Mesh>>();
    assert_eq!(meshes.get(&mesh.0).unwrap().indices().unwrap().len(), 24);
}

#[test]
fn table_render_removes_its_nodes() {
    let mut app = loader_app();
    let world = app.world_mut();
    let scene = scene_node(world);
    let table = table_of(TableName::SUMTOTHREE_WIP);
    let mut render = TableRender::new(&table);
    render.render(world, &settings(false)).unwrap();
    assert!(render.rendered());
    assert!(!scene.find(world, "table").is_empty());
    render.remove_nodes(world);
    assert!(!render.rendered());
    assert!(scene.find(world, "table").is_empty());
    assert!(render.nodes().is_empty());
}

// ---------------------------------------------------------------------------
// Ball playback
// ---------------------------------------------------------------------------

fn history_of(v: &Value) -> BallHistory {
    let rvws: Vec<[[f64; 3]; 3]> = v["rvws"]
        .as_array()
        .unwrap()
        .iter()
        .map(pooltool::testkit::fixtures::mat3)
        .collect();
    let ss = f64s(&v["ss"]);
    let ts = f64s(&v["ts"]);
    BallHistory::from_vectorization(Some((&rvws, &ss, &ts))).unwrap()
}

fn box_of(v: &Value) -> TableBox {
    TableBox::new(
        f64_of(&v["w"]),
        f64_of(&v["l"]),
        f64_of(&v["x_min"]),
        f64_of(&v["x_max"]),
        f64_of(&v["y_min"]),
        f64_of(&v["y_max"]),
        f64_of(&v["top"]),
        f64_of(&v["floor"]),
    )
}

#[test]
fn set_history_and_the_playback_sequence_match_panda() {
    let fixture = load_json("g09/ball_playback.json");
    let mut app = loader_app();
    let world = app.world_mut();
    let table_node = world_with_table(world);
    let mut samples_checked = 0;
    let mut sequences = 0;
    let mut fades = 0;
    let mut holds = 0;

    for scene in fixture["scenes"].as_array().unwrap() {
        let name = scene["name"].as_str().unwrap();
        let box_ = box_of(&scene["box"]);
        for record in scene["balls"].as_array().unwrap() {
            let id = record["ball_id"].as_str().unwrap();
            let what = format!("{name}/{id}");
            let radius = f64_of(&record["R"]);
            let ball = pocket_ball(id, [0.5, 0.5], radius);
            let mut br = BallRender::new(&ball);
            {
                let mut ctx = Ctx::new(world);
                br.render(&mut ctx).unwrap();
            }
            let left = record["left_table_at"].as_f64();
            br.set_history(history_of(&record["history"]), &box_, left)
                .unwrap();

            // quats and shadow_zs as `set_history` derived them
            let quats = record["quats"].as_array().unwrap();
            assert_eq!(br.quats.len(), quats.len(), "{what}");
            for (k, (q, e)) in br.quats.iter().zip(quats).enumerate() {
                close_all(q, &f64s(e), &format!("{what} quat {k}"));
            }
            close_all(
                &br.shadow_zs,
                &f64s(&record["shadow_zs"]),
                &format!("{what} shadow_zs"),
            );

            for run in record["runs"].as_array().unwrap() {
                let (speed, hold) = (f64_of(&run["speed"]), f64_of(&run["hold"]));
                let what = format!("{what} speed {speed} hold {hold}");
                let seq = br.get_playback_sequence(world, speed, hold).unwrap();
                let duration = f64_of(&run["duration"]);
                assert!(
                    (seq.duration() - duration).abs() < 1e-9,
                    "{what}: duration {} != {duration}",
                    seq.duration()
                );
                let samples = run["samples"].as_array().unwrap();
                if seq.is_empty() {
                    // `Sequence()`: nothing plays, the nodes keep their state.
                    assert_eq!(duration, 0.0, "{what}");
                    assert!(seq.sample(0.0).is_none());
                    continue;
                }
                sequences += 1;
                if left.is_some() {
                    fades += 1;
                }
                if hold > 0.0 {
                    holds += 1;
                }
                // The state the nodes were put in.
                let first = &samples[0];
                assert_eq!(f64_of(&first["t"]), 0.0);

                for s in samples {
                    let t = f64_of(&s["t"]);
                    let got = seq.sample(t).unwrap();
                    let at = format!("{what} t = {t}");
                    close_all(
                        &got.pos.map(f64::from),
                        &f64s(&s["pos"]),
                        &format!("{at} pos"),
                    );
                    let expected_quat = f64s(&s["quat"]);
                    let scale = expected_quat
                        .iter()
                        .map(|x| x * x)
                        .sum::<f64>()
                        .sqrt()
                        .max(1.0);
                    let quat = got.quat.map(f64::from);
                    for c in 0..4 {
                        assert!(
                            (quat[c] - expected_quat[c]).abs() <= 1e-5 * scale,
                            "{at} quat[{c}]: {} != {} ({quat:?} vs {expected_quat:?})",
                            quat[c],
                            expected_quat[c]
                        );
                    }
                    close_all(
                        &got.shadow.map(f64::from),
                        &f64s(&s["shadow"]),
                        &format!("{at} shadow"),
                    );
                    // the opacity `_set_fade` leaves on the pos node
                    let alpha = f64_of(&s["alpha"]);
                    match got.fade {
                        Some(fraction) => {
                            br.set_fade(world, fraction).unwrap();
                            let node = br.get_node("pos").unwrap();
                            let a = f64::from(node.get_color_scale(world).w);
                            assert!(
                                (a - alpha).abs() < 1.5e-3,
                                "{at}: alpha {a} != {alpha} (fraction {fraction})"
                            );
                            assert_eq!(s["transparent"].as_i64(), Some(1), "{at}");
                        }
                        None => {
                            assert_eq!(alpha, 1.0, "{at}");
                            assert_eq!(s["transparent"].as_i64(), Some(0), "{at}");
                        }
                    }
                    samples_checked += 1;
                }
            }
            let mut ctx = Ctx::new(world);
            br.remove_nodes(&mut ctx);
        }
    }
    assert!(table_node.get_num_children(world) == 0);
    assert!(sequences >= 10, "{sequences} sequences");
    assert!(fades >= 4, "{fades} fades");
    assert!(holds >= 4, "{holds} holds");
    assert!(samples_checked > 300, "{samples_checked} samples");
    // the constants copied from `ani/off_table.py`
    assert_eq!((FADE_START, TAIL_DURATION), (0.5, 1.0));
}

// ---------------------------------------------------------------------------
// The rest of BallRender
// ---------------------------------------------------------------------------

fn rendered_ball(world: &mut World, id: &str, xy: [f64; 2]) -> BallRender {
    let ball = pocket_ball(id, xy, 0.028575);
    let mut br = BallRender::new(&ball);
    let mut ctx = Ctx::new(world);
    br.render(&mut ctx).unwrap();
    br
}

#[test]
fn render_builds_the_nodes_and_the_task() {
    let mut app = loader_app();
    let world = app.world_mut();
    let table = world_with_table(world);
    let mut br = rendered_ball(world, "7", [0.3, 0.4]);

    assert!(br.rendered());
    let names: Vec<&str> = br.nodes().keys().map(String::as_str).collect();
    assert_eq!(names, ["sphere", "ball", "pos", "shadow"]);
    let kids: Vec<String> = table
        .get_children(world)
        .iter()
        .map(|n| n.get_name(world))
        .collect();
    assert_eq!(kids, ["ball_7_position", "shadow_7"]);
    assert_eq!(
        br.get_node("pos").unwrap().get_pos(world),
        Vec3::new(0.3, 0.4, 0.028575)
    );
    assert_eq!(
        br.get_node("shadow").unwrap().get_pos(world),
        Vec3::new(0.3, 0.4, 0.0)
    );

    // the sphere model is scaled so that its radius is the ball's
    let sphere = br.get_node("sphere").unwrap();
    let (min, max) = sphere.get_tight_bounds(world).unwrap();
    close(f64::from((max - min).x) / 2.0, 0.028575, "sphere radius");
    // twenty shadow layers
    assert_eq!(br.get_node("shadow").unwrap().get_num_children(world), 20);

    let mut ctx = Ctx::new(world);
    assert!(tasks::has(&mut ctx, "update_shadow_7"));
    // the task is added once
    br.remove_nodes(&mut ctx);
    assert!(!tasks::has(&mut ctx, "update_shadow_7"));
    assert!(!br.rendered());
    assert!(br.nodes().is_empty());
    assert!(table.get_children(world).is_empty());
}

#[test]
fn a_ball_that_starts_off_the_table_is_hidden() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let mut ball = pocket_ball("1", [0.3, 0.4], 0.028575);
    ball.state.s = pooltool::constants::OFF_TABLE;
    let mut br = BallRender::new(&ball);
    br.render(&mut Ctx::new(world)).unwrap();
    assert!(br.get_node("pos").unwrap().is_hidden(world));
    assert!(br.get_node("shadow").unwrap().is_hidden(world));

    // with a history, its first state counts
    let mut ball = pocket_ball("2", [0.3, 0.4], 0.028575);
    ball.state.s = pooltool::constants::OFF_TABLE;
    ball.history = BallHistory::from_states(&[ball.state.copy()]).unwrap();
    ball.history.get(0).unwrap();
    let mut first = ball.state.copy();
    first.s = pooltool::constants::ROLLING;
    ball.history = BallHistory::from_states(&[first]).unwrap();
    let mut br = BallRender::new(&ball);
    br.render(&mut Ctx::new(world)).unwrap();
    assert!(!br.get_node("pos").unwrap().is_hidden(world));
}

#[test]
fn the_shadow_follows_the_height_of_the_ball() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let br = rendered_ball(world, "1", [0.3, 0.4]);
    let (pos, shadow) = (br.get_node("pos").unwrap(), br.get_node("shadow").unwrap());
    let r = 0.028575;

    // on the table: full alpha, scale 1
    shadow_update_task(world, pos, shadow, r);
    assert!(!shadow.is_hidden(world));
    assert_eq!(shadow.get_scale(world), Vec3::ONE);
    assert_eq!(shadow.get_color_scale(world).w, 1.0);

    // 6.5 cm above the cloth: half of the maximum height of 0.13
    pos.set_z(world, (r + 0.065) as f32);
    shadow_update_task(world, pos, shadow, r);
    close(f64::from(shadow.get_scale(world).x), 2.0, "scale");
    // (the node stores the scale quantized to 1/1024)
    assert_eq!(
        shadow.get_color_scale(world).w,
        quantize_color_scale((-2.5f64).exp())
    );

    // the opacity of the ball scales the shadow's
    pos.set_alpha_scale(world, 0.5);
    shadow_update_task(world, pos, shadow, r);
    assert_eq!(
        shadow.get_color_scale(world).w,
        quantize_color_scale((-2.5f64).exp() * 0.5)
    );

    // 13 cm and higher: no shadow
    pos.set_z(world, (r + 0.14) as f32);
    shadow_update_task(world, pos, shadow, r);
    assert!(shadow.is_hidden(world));
    // coming back shows it again
    pos.set_z(world, r as f32);
    shadow_update_task(world, pos, shadow, r);
    assert!(!shadow.is_hidden(world));

    // a shadow on a surface lower than the cloth (the ball over a pocket)
    shadow.set_z(world, -0.05);
    pos.set_z(world, (r - 0.02) as f32);
    shadow_update_task(world, pos, shadow, r);
    close(
        f64::from(shadow.get_scale(world).x),
        1.0 + 2.0 * (0.03 / 0.13),
        "scale over a lower surface",
    );

    // a hidden ball hides its shadow
    pos.hide(world);
    shadow.show(world);
    shadow_update_task(world, pos, shadow, r);
    assert!(shadow.is_hidden(world));
}

#[test]
fn set_render_state_moves_the_shadow_to_the_cloth_or_below() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let br = rendered_ball(world, "1", [0.3, 0.4]);
    let r = 0.028575;
    let shadow = br.get_node("shadow").unwrap();

    br.set_render_state(world, [0.1, 0.2, r], None).unwrap();
    assert_eq!(shadow.get_pos(world), Vec3::new(0.1, 0.2, 0.0));
    // airborne: the shadow stays on the cloth (min(0, z - R))
    br.set_render_state(world, [0.1, 0.2, r + 0.5], None)
        .unwrap();
    assert_eq!(shadow.get_pos(world).z, 0.0);
    // dropping into a pocket: the shadow follows the ball's bottom
    br.set_render_state(world, [0.1, 0.2, r - 0.03], None)
        .unwrap();
    close(
        f64::from(shadow.get_pos(world).z),
        -0.03,
        "shadow z in a pocket",
    );

    // with an orientation
    br.set_render_state(world, [0.1, 0.2, r], Some([0.0, 1.0, 0.0, 0.0]))
        .unwrap();
    let q = get_quat(world, br.get_node("pos").unwrap());
    assert_eq!(q, [0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn the_object_state_follows_the_rendered_state() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let mut br = rendered_ball(world, "1", [0.3, 0.4]);
    let r = 0.028575;

    // `patch`: the z component is the radius, whatever the node says
    br.get_node("pos")
        .unwrap()
        .set_pos(world, Vec3::new(0.5, 0.6, 0.0286));
    br.set_object_state_as_render_state(world, true).unwrap();
    assert_eq!(br.ball().state.rvw[0], [0.5, f64::from(0.6_f32), r]);
    assert_eq!(
        br.ball().state.rvw[0][0],
        f64::from(0.5_f32),
        "x is the f32 of the node"
    );
    // without it, z is what the node has (as an f32)
    br.set_object_state_as_render_state(world, false).unwrap();
    assert_eq!(br.ball().state.rvw[0][2], f64::from(0.0286_f32));

    // and back
    br.ball_mut().state.rvw[0] = [0.7, 0.2, r];
    br.set_render_state_as_object_state(world).unwrap();
    assert_eq!(br.get_render_state(world).unwrap(), (0.7, 0.2, r as f32));
}

#[test]
fn orientation_round_trips_through_the_nodes() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let mut ball = pocket_ball("1", [0.3, 0.4], 0.028575);
    ball.initial_orientation = BallOrientation {
        pos: [1.0, 1.0, 1.0, 1.0],
        sphere: [0.2, -0.5, 0.7, 0.4],
    };
    let mut br = BallRender::new(&ball);
    let mut ctx = Ctx::new(world);
    br.render(&mut ctx).unwrap();

    // `render()` set both normalized (`get_quat_from_vector`)
    let o = br.get_orientation(world).unwrap();
    close_all(&o.pos, &[0.5, 0.5, 0.5, 0.5], "pos quat");
    let norm = (0.2f64 * 0.2 + 0.5 * 0.5 + 0.7 * 0.7 + 0.4 * 0.4).sqrt();
    close_all(
        &o.sphere,
        &[0.2 / norm, -0.5 / norm, 0.7 / norm, 0.4 / norm],
        "sphere quat",
    );

    // reset_angular_integration: sphere = sphere * pos, pos = identity
    let sphere = br.get_node("sphere").unwrap();
    let pos = br.get_node("pos").unwrap();
    let before = get_quat(world, sphere);
    let rotation = get_quat(world, pos);
    br.reset_angular_integration(world).unwrap();
    let expected = quat_mul(before, rotation);
    let after = get_quat(world, sphere);
    for c in 0..4 {
        assert!(
            (after[c] - expected[c]).abs() < 1e-6,
            "{after:?} {expected:?}"
        );
    }
    close_all(
        &get_quat(world, pos).map(f64::from),
        &[1.0, 0.0, 0.0, 0.0],
        "pos after the reset",
    );

    // set_orientation puts the dict back
    br.set_orientation(world, &o).unwrap();
    let again = br.get_orientation(world).unwrap();
    close_all(&again.pos, &o.pos, "pos");
    close_all(&again.sphere, &o.sphere, "sphere");

    // the final orientation of an empty history does not exist (IndexError); with a
    // history it is the last integrated quaternion and the sphere's
    assert_eq!(
        br.get_final_orientation(world).unwrap_err().python_name(),
        "IndexError"
    );
    br.quats = vec![[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]];
    let fin = br.get_final_orientation(world).unwrap();
    assert_eq!(fin.pos, [0.0, 1.0, 0.0, 0.0]);
    close_all(&fin.sphere, &again.sphere, "final sphere");
}

#[test]
fn randomize_orientation_draws_three_uniform_angles() {
    let _rng = RNG.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let br = rendered_ball(world, "1", [0.3, 0.4]);

    random::seed(5);
    let expected: Vec<f64> = (0..3).map(|_| -180.0 + 360.0 * random::rand()).collect();
    random::seed(5);
    br.randomize_orientation(world).unwrap();
    // `np.random.uniform(-180, 180, size=3)` as HPR on the sphere node
    let hpr = br.get_node("sphere").unwrap().get_hpr(world);
    close_all(
        &[hpr.x, hpr.y, hpr.z].map(f64::from),
        &expected,
        "hpr of the sphere",
    );
}

#[test]
fn alpha_and_fade() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let mut br = rendered_ball(world, "1", [0.3, 0.4]);
    let (pos, shadow) = (br.get_node("pos").unwrap(), br.get_node("shadow").unwrap());

    br.set_alpha(world, 0.3).unwrap();
    assert_eq!(br.base_alpha, 0.3);
    assert_eq!(pos.get_color_scale(world).w, quantize_color_scale(0.3));
    assert_eq!(shadow.get_color_scale(world).w, quantize_color_scale(0.3));
    let attribs = world.get::<NodeAttribs>(pos.entity().unwrap()).unwrap();
    assert_eq!(attribs.transparency, Transparency::Alpha);

    // the fade works on the base alpha; the shadow follows through its task
    br.set_fade(world, 0.5).unwrap();
    assert_eq!(pos.get_color_scale(world).w, quantize_color_scale(0.15));
    assert_eq!(shadow.get_color_scale(world).w, quantize_color_scale(0.3));
    br.set_fade(world, 1.0).unwrap();
    assert_eq!(pos.get_color_scale(world).w, 0.0);
}

#[test]
fn collision_capsule_is_inflated_by_the_shaft() {
    let mut app = loader_app();
    let world = app.world_mut();
    world_with_table(world);
    let mut br = rendered_ball(world, "1", [0.3, 0.4]);
    let cue = Cue::from_game_type(GameType::EIGHTBALL, None).unwrap();
    br.init_collision(world, &cue).unwrap();

    let node = br.get_node("ball_csphere_1").unwrap();
    assert_eq!(node.get_parent(world), br.get_node("ball").unwrap());
    assert!(node.is_hidden(world), "collision nodes are not drawn");
    let solids = &world
        .get::<CollisionSolids>(node.entity().unwrap())
        .unwrap()
        .0;
    let r = 0.028575_f64;
    assert_eq!(
        solids[..],
        [CollisionSolid::Capsule {
            a: Vec3::new(0.0, 0.0, -r as f32),
            b: Vec3::new(0.0, 0.0, r as f32),
            radius: (cue.specs.shaft_radius_at_tip + r) as f32,
        }]
    );
}

#[test]
fn model_paths_and_errors() {
    let ball = pocket_ball("cue", [0.3, 0.4], 0.028575);
    let br = BallRender::new(&ball);
    // without a ballset: the cue ball of pooltool_pocket
    let path = br.model_path().unwrap();
    assert!(
        path.ends_with("pooltool_pocket/cue.glb"),
        "{}",
        path.display()
    );

    // with one: the id's model, and a ValueError for an id it has none for
    let mut ball = pocket_ball("3", [0.3, 0.4], 0.028575);
    ball.set_ballset(pooltool::objects::ball::sets::get_ballset("pooltool_pocket").unwrap());
    let br = BallRender::new(&ball);
    assert!(br.model_path().unwrap().ends_with("pooltool_pocket/3.glb"));
    let mut ball = pocket_ball("nonsense", [0.3, 0.4], 0.028575);
    ball.set_ballset(pooltool::objects::ball::sets::get_ballset("pooltool_pocket").unwrap());
    let br = BallRender::new(&ball);
    assert_eq!(
        br.model_path().map_err(|e| e.python_name()).unwrap_err(),
        "ValueError"
    );

    // a missing scene is a runtime error, not a panic
    let mut app = loader_app();
    let world = app.world_mut();
    let mut br = BallRender::new(&pocket_ball("1", [0.3, 0.4], 0.028575));
    let err: RenderError = br.init_sphere(world).unwrap_err();
    assert_eq!(err.python_name(), "RuntimeError");
}

#[test]
fn quaternion_nodes_hold_unit_quaternions() {
    // Panda keeps a lerped quaternion as it is and normalizes in the matrix; Bevy
    // needs unit quaternions, so the node gets the normalized one (same pose).
    let mut app = loader_app();
    let world = app.world_mut();
    let n = scene_node(world);
    let q = [1.5_f32, 0.0, 0.5, 0.0];
    set_quat(world, n, q);
    let got = get_quat(world, n);
    let len = (q.iter().map(|x| x * x).sum::<f32>()).sqrt();
    for c in 0..4 {
        assert!((got[c] - q[c] / len).abs() < 1e-6);
    }
}
