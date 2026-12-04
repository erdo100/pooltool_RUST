//! Package G03: simplepbr, the model loader, the lights and the environment.
//!
//! * the light table of `port/gui.md` section 10 against the oracle's scene
//!   dumps (`fixtures/gui/layout/scene_*.json`): every light with its position,
//!   direction, colors, attenuation, lens and shadow caster, and which nodes each
//!   light illuminates;
//! * the loader's conventions against the same dumps (`scene_environment.json`
//!   and `scene_eightball.json`): axis conversion, node names, the extent of the
//!   room, the floor and the table, the model cache;
//! * the composition of render attributes into materials;
//! * the quirks of `Environment` that have a visible effect.
//!
//! The look-parity screens 3D-1 to 3D-8 need a GPU and the oracle's PNGs; they are
//! rendered with `examples/scene_spike.rs` and compared by the G19 tool.

use std::collections::HashSet;

use bevy::asset::AssetMetaCheck;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::testkit::fixtures::{Value, load_json};
use pooltool::testkit::tol::Tol;
use pooltool_gui::environment::{Environment, TableDims};
use pooltool_gui::globals::Global;
use pooltool_gui::panda::light::{
    LightKind, LightNodePath, PandaLight, effective_lights, light_direction,
};
use pooltool_gui::panda::loader::{
    LoaderPlugin, ModelCache, PandaGeom, load_model_relative, set_min_filter_linear,
};
use pooltool_gui::panda::nodepath::Transparency;
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};
use pooltool_gui::settings::GraphicsConfig;
use pooltool_gui::simplepbr::{
    MaterialCache, SimplePbrMaterial, SimplePbrSettings, node_state, update_materials,
};

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec3");
    Vec3::new(f(&a[0]) as f32, f(&a[1]) as f32, f(&a[2]) as f32)
}

#[track_caller]
fn close(actual: f32, expected: f64, what: &str) {
    assert!(
        Tol::GuiF32.accepts(f64::from(actual), expected),
        "{what}: {actual} != {expected}"
    );
}

#[track_caller]
fn close_vec(actual: Vec3, expected: Vec3, what: &str) {
    for i in 0..3 {
        close(actual[i], f64::from(expected[i]), &format!("{what}[{i}]"));
    }
}

// ---------------------------------------------------------------------------
// The light table
// ---------------------------------------------------------------------------

struct LightScene {
    world: World,
    env: Environment,
    scene: NodePath,
    table: NodePath,
}

/// `render/scene` with the empty nodes `table`, `room` and `floor`, and the
/// lights of `Environment.load_lights` for a table of the given size.
fn light_scene(table: &Value) -> LightScene {
    let mut world = World::new();
    let global = Global::new(&mut world);
    let render = global.render;
    world.insert_resource(global);
    let scene = render.attach_new_node(&mut world, "scene");
    let table_node = scene.attach_new_node(&mut world, "table");
    let room = scene.attach_new_node(&mut world, "room");
    let floor = scene.attach_new_node(&mut world, "floor");

    let mut env = Environment::new(&GraphicsConfig::default());
    env.set_table_offset(TableDims {
        w: f(&table["table_w"]),
        l: f(&table["table_l"]),
        height: f(&table["table_height"]),
        lights_height: 0.0,
    });
    env.room = room;
    env.floor = floor;
    env.load_lights(&mut world);
    LightScene {
        world,
        env,
        scene,
        table: table_node,
    }
}

fn light_node(s: &LightScene, name: &str) -> NodePath {
    s.world.resource::<Global>().render.find(&s.world, name)
}

/// The names of the light nodes a node has switched on, sorted (as the oracle
/// writes them).
fn lights_on(world: &World, node: NodePath) -> Vec<String> {
    let mut names: Vec<String> = node
        .get_light_attrib(world)
        .on
        .iter()
        .map(|e| NodePath::from_entity(*e).get_name(world))
        .collect();
    names.sort();
    names
}

fn check_light(s: &LightScene, dump: &Value, game: &str) {
    let name = dump["name"].as_str().unwrap();
    let what = format!("{game}: {name}");
    let node = light_node(s, name);
    assert!(!node.is_empty(), "{what}: no light node");
    let light = s
        .world
        .get::<PandaLight>(node.entity().unwrap())
        .unwrap_or_else(|| panic!("{what}: not a light"));
    assert_eq!(
        light.kind.type_name(),
        dump["type"].as_str().unwrap(),
        "{what}: type"
    );
    assert_eq!(
        node.get_parent(&s.world),
        s.world.resource::<Global>().render,
        "{what}: attached to render"
    );

    let pos = dump.get("pos").map_or(Vec3::ZERO, vec3);
    close_vec(node.get_pos(&s.world), pos, &format!("{what}: pos"));
    if let Some(hpr) = dump.get("hpr") {
        close_vec(node.get_hpr(&s.world), vec3(hpr), &format!("{what}: hpr"));
    }

    let l = &dump["light"];
    let color = l["color"].as_array().unwrap();
    for (i, e) in color.iter().enumerate() {
        close(light.color[i], f(e), &format!("{what}: color[{i}]"));
    }
    let specular = l["specular_color"].as_array().unwrap();
    for (i, e) in specular.iter().enumerate() {
        close(
            light.specular_color[i],
            f(e),
            &format!("{what}: specular[{i}]"),
        );
    }
    assert_eq!(light.priority as f64, f(&l["priority"]), "{what}: priority");
    close_vec(
        light.attenuation,
        vec3(&l["attenuation"]),
        &format!("{what}: attenuation"),
    );
    close(
        light.exponent,
        f(&l["exponent"]),
        &format!("{what}: exponent"),
    );

    match light.kind {
        LightKind::Ambient => {}
        _ => {
            let lens = &l["lens"];
            let fov = lens["fov"].as_array().unwrap();
            close(light.lens.fov[0], f(&fov[0]), &format!("{what}: fov h"));
            close(light.lens.fov[1], f(&fov[1]), &format!("{what}: fov v"));
            close(light.lens.near, f(&lens["near"]), &format!("{what}: near"));
            close(light.lens.far, f(&lens["far"]), &format!("{what}: far"));
            close(
                light.lens.focal_length,
                f(&lens["focal_length"]),
                &format!("{what}: focal length"),
            );
            let caster = l["shadow_caster"].as_bool().unwrap();
            assert_eq!(light.shadow_caster.is_some(), caster, "{what}: caster");
            if caster {
                let size = l["shadow_buffer_size"].as_array().unwrap();
                assert_eq!(
                    light.shadow_caster,
                    Some((f(&size[0]) as u32, f(&size[1]) as u32)),
                    "{what}: shadow buffer"
                );
            }
        }
    }
    if light.kind == LightKind::Directional || light.kind == LightKind::Spot {
        // The oracle's quaternion is (w, x, y, z); the light looks along its +y.
        let q = dump["quat"].as_array().unwrap();
        let quat = Quat::from_xyzw(
            f(&q[1]) as f32,
            f(&q[2]) as f32,
            f(&q[3]) as f32,
            f(&q[0]) as f32,
        );
        close_vec(
            light_direction(&s.world, node),
            quat * Vec3::Y,
            &format!("{what}: direction"),
        );
    }
}

#[test]
fn light_table_matches_the_oracle() {
    let mut lights_checked = 0;
    for game in ["eightball", "nineball", "snooker", "sumtothree"] {
        let dump = load_json(&format!("gui/layout/scene_{game}.json"));
        let s = light_scene(&dump["meta"]);
        for node in dump["nodes"].as_array().unwrap() {
            let name = node["name"].as_str().unwrap();
            if node.get("light").is_some() {
                check_light(&s, node, game);
                lights_checked += 1;
            }
            // Which nodes the lights are switched on for.
            if let Some(lights) = node.get("lights") {
                let target = match name {
                    "scene" => s.scene,
                    "table" => s.table,
                    "room" => s.env.room,
                    "floor" => s.env.floor,
                    other => panic!("{game}: unexpected node {other} with lights"),
                };
                let expected: Vec<String> = lights["on"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(
                    lights_on(&s.world, target),
                    expected,
                    "{game}: lights on {name}"
                );
                assert!(!lights["all_off"].as_bool().unwrap());
                assert!(lights["off"].as_array().unwrap().is_empty());
            }
        }
        // The ambient light is switched on at `render`.
        let render = s.world.resource::<Global>().render;
        assert_eq!(lights_on(&s.world, render), vec!["alight".to_owned()]);
    }
    // 12 lights per scene (1 ambient, 6 spot, 4 point, 1 directional), 4 scenes.
    assert_eq!(lights_checked, 4 * 12);
}

#[test]
fn every_light_reaches_the_models_the_table_says() {
    let dump = load_json("gui/layout/scene_eightball.json");
    let mut s = light_scene(&dump["meta"]);
    let render = s.world.resource::<Global>().render;
    // A ball hangs below the table node, a shadow below that.
    let ball = s.table.attach_new_node(&mut s.world, "ball_1_position");
    let shadow = s.table.attach_new_node(&mut s.world, "shadow_1");
    let w = &s.world;
    let count = |node: NodePath, kind: LightKind| {
        effective_lights(w, node)
            .on
            .iter()
            .filter(|e| w.get::<PandaLight>(**e).unwrap().kind == kind)
            .count()
    };
    // room and floor: ambient + 6 spots + 4 points; the table subtree (balls, cue,
    // shadows hang below it): ambient + 4 points + 1 directional.
    for node in [s.env.room, s.env.floor] {
        assert_eq!(count(node, LightKind::Ambient), 1);
        assert_eq!(count(node, LightKind::Spot), 6);
        assert_eq!(count(node, LightKind::Point), 4);
        assert_eq!(count(node, LightKind::Directional), 0);
    }
    for node in [s.table, ball, shadow] {
        assert_eq!(count(node, LightKind::Ambient), 1);
        assert_eq!(count(node, LightKind::Spot), 0);
        assert_eq!(count(node, LightKind::Point), 4);
        assert_eq!(count(node, LightKind::Directional), 1);
    }
    assert_eq!(count(render, LightKind::Ambient), 1);
    assert_eq!(count(render, LightKind::Point), 0);
}

#[test]
fn environment_lifecycle_and_quirks() {
    let dump = load_json("gui/layout/scene_eightball.json");
    let mut s = light_scene(&dump["meta"]);
    // The keys of the dictionaries (dict keys 8, 5, 6, 7 for the point lights).
    let keys: Vec<i32> = s.env.plights.iter().map(|(k, _)| *k).collect();
    assert_eq!(keys, vec![8, 5, 6, 7]);
    let names: Vec<&str> = s.env.slights.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        names,
        [
            "under_bar_1_1",
            "under_bar_1_2",
            "under_bar_1_3",
            "under_bar_2_1",
            "under_bar_2_2",
            "cues"
        ]
    );
    // `shadow = True` is hard-coded: the six spotlights are shadow casters.
    for (_, node) in &s.env.slights {
        let light = s.world.get::<PandaLight>(node.entity().unwrap()).unwrap();
        assert_eq!(light.shadow_caster, Some((512, 512)));
    }
    // ... and nothing else is.
    for (_, node) in s.env.plights.iter().chain(s.env.dlights.iter()) {
        let light = s.world.get::<PandaLight>(node.entity().unwrap()).unwrap();
        assert_eq!(light.shadow_caster, None);
    }
    assert!(s.env.lights_loaded);

    // `unload_lights` clears the lights of render first, then removes the nodes.
    let render = s.world.resource::<Global>().render;
    s.env.unload_lights(&mut s.world);
    assert!(!s.env.lights_loaded);
    assert!(render.get_light_attrib(&s.world).on.is_empty());
    assert!(light_node(&s, "slight_0").is_empty());
    assert!(light_node(&s, "alight").is_empty());
    // Calling it again is harmless (render.clearLight() runs before the guard).
    s.env.unload_lights(&mut s.world);
}

#[test]
fn directional_strength_without_shader() {
    // `dlight_str = 1 if (lights and not shader) else 3`, fixed at construction.
    let graphics = GraphicsConfig {
        shader: false,
        ..GraphicsConfig::default()
    };
    let dump = load_json("gui/layout/scene_eightball.json");
    let mut world = World::new();
    let global = Global::new(&mut world);
    let render = global.render;
    world.insert_resource(global);
    let scene = render.attach_new_node(&mut world, "scene");
    scene.attach_new_node(&mut world, "table");
    let mut env = Environment::new(&graphics);
    env.set_table_offset(TableDims {
        w: f(&dump["meta"]["table_w"]),
        l: f(&dump["meta"]["table_l"]),
        height: f(&dump["meta"]["table_height"]),
        lights_height: 0.0,
    });
    env.load_lights(&mut world);
    let (_, dlight) = env.dlights[0];
    let light = world.get::<PandaLight>(dlight.entity().unwrap()).unwrap();
    // 1 * (0.8, 0.8, 0.7)
    close_vec(
        light.color.truncate(),
        Vec3::new(0.8, 0.8, 0.7),
        "dlight color",
    );
}

// ---------------------------------------------------------------------------
// Composition of render attributes
// ---------------------------------------------------------------------------

#[test]
fn node_state_composes_like_panda() {
    let mut world = World::new();
    let render = NodePath::new_root(&mut world, "render");
    let a = render.attach_new_node(&mut world, "a");
    let b = a.attach_new_node(&mut world, "b");
    let c = b.attach_new_node(&mut world, "c");
    let loose = NodePath::from_entity(world.spawn_empty().id());

    a.set_color_scale(&mut world, Vec4::new(0.5, 1.0, 1.0, 0.5));
    b.set_alpha_scale(&mut world, 0.5);
    b.set_transparency(&mut world, Transparency::Alpha);
    b.set_depth_write(&mut world, false);
    c.set_depth_test(&mut world, false);
    c.set_two_sided(&mut world, true);

    let state = node_state(&world, c).unwrap();
    // Color scales multiply (the alpha of `b` is set with set_alpha_scale, which
    // replaces the alpha of its own scale: 0.5).
    assert_eq!(
        state.color_scale,
        Vec4::new(1.0, 1.0, 1.0, 1.0) * Vec4::new(0.5, 1.0, 1.0, 0.25)
    );
    assert!(state.transparent);
    assert!(!state.depth_write);
    assert!(!state.depth_test);
    assert!(state.two_sided);
    // The siblings above are untouched.
    let above = node_state(&world, a).unwrap();
    assert!(!above.transparent);
    assert!(above.depth_write);
    // A node outside the scene graph has no state: it is not drawn.
    assert!(node_state(&world, loose).is_none());
}

#[test]
fn set_color_folds_into_the_color_scale() {
    let mut world = World::new();
    let render = NodePath::new_root(&mut world, "render");
    let a = render.attach_new_node(&mut world, "a");
    a.set_color(&mut world, Vec4::new(1.0, 0.5, 0.0, 1.0));
    a.set_alpha_scale(&mut world, 0.4);
    let state = node_state(&world, a).unwrap();
    assert_eq!(state.color_scale, Vec4::new(1.0, 0.5, 0.0, 0.4));
}

// ---------------------------------------------------------------------------
// The loader
// ---------------------------------------------------------------------------

/// An `App` that loads assets like the real one but has no window and no GPU
/// (`WgpuSettings::backends = None`).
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

/// The corner points of the oracle's bounds of one node, in the frame of `render`.
fn dump_bounds(dump: &Value, name: &str) -> (Vec3, Vec3) {
    let node = dump["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == name)
        .unwrap_or_else(|| panic!("no node {name} in the dump"));
    let b = node["bounds"].as_array().unwrap();
    (vec3(&b[0]), vec3(&b[1]))
}

fn child_names(world: &World, node: NodePath) -> HashSet<String> {
    node.get_children(world)
        .iter()
        .map(|c| c.get_name(world))
        .collect()
}

fn mesh_handles(world: &World, node: NodePath) -> Vec<AssetId<Mesh>> {
    let mut out = Vec::new();
    let mut stack = vec![node.entity().unwrap()];
    while let Some(e) = stack.pop() {
        if let Some(mesh) = world.get::<Mesh3d>(e) {
            out.push(mesh.0.id());
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    out.sort();
    out
}

#[test]
fn loaded_models_have_pandas_frame_names_and_extent() {
    let mut app = loader_app();
    let world = app.world_mut();

    // loadModel returns a model root with the identity transform, not attached.
    let room = load_model_relative(world, "models/room/room.glb").unwrap();
    assert!(room.get_parent(world).is_empty());
    assert_eq!(room.get_name(world), "room.glb");
    assert_eq!(room.get_pos(world), Vec3::ZERO);
    assert_eq!(room.get_scale(world), Vec3::ONE);

    // Z up: the room is wider than tall, and its extent is what Panda measures
    // (the oracle's bounds of `room` are in render, with the room at the table
    // offset).
    let dump = load_json("gui/layout/scene_environment.json");
    let (omin, omax) = dump_bounds(&dump, "room");
    let offset = vec3(&dump["nodes"][0]["pos"]);
    let (min, max) = room.get_tight_bounds(world).unwrap();
    close_vec(min, omin - offset, "room min");
    close_vec(max, omax - offset, "room max");

    let floor = load_model_relative(world, "models/room/floor.glb").unwrap();
    let eight = load_json("gui/layout/scene_eightball.json");
    let (omin, omax) = dump_bounds(&eight, "floor");
    let (min, max) = floor.get_tight_bounds(world).unwrap();
    close_vec(min, omin - offset, "floor min");
    close_vec(max, omax - offset, "floor max");

    // The nodes of the glTF scene keep their names below the root.
    let room_dump_names: HashSet<String> = dump["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["parent"] == 0)
        .map(|n| n["name"].as_str().unwrap().to_owned())
        .collect();
    let room_names = child_names(world, room);
    let missing: Vec<&String> = room_dump_names
        .iter()
        .filter(|n| !room_names.contains(*n))
        .collect();
    let mut have: Vec<&String> = room_names.iter().collect();
    have.sort();
    assert!(
        missing.is_empty(),
        "room nodes missing: {missing:?}; have {have:?}"
    );

    // The table: its nodes and their union of bounds (the table sits at the
    // origin of render/scene, so the dump's bounds are in its own frame).
    let table = load_model_relative(
        world,
        "models/table/seven_foot_showood/seven_foot_showood.glb",
    )
    .unwrap();
    let names = child_names(world, table);
    let mut omin = Vec3::splat(f32::INFINITY);
    let mut omax = Vec3::splat(f32::NEG_INFINITY);
    let mut found = 0;
    for name in &names {
        let node = eight["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == name.as_str() && n["parent"] == 1);
        if let Some(node) = node
            && let Some(b) = node["bounds"].as_array()
        {
            omin = omin.min(vec3(&b[0]));
            omax = omax.max(vec3(&b[1]));
            found += 1;
        }
    }
    assert!(found >= 8, "only {found} table nodes found in the dump");
    let (min, max) = table.get_tight_bounds(world).unwrap();
    close_vec(min, omin, "table min");
    close_vec(max, omax, "table max");
}

#[test]
fn the_model_cache_shares_assets() {
    let mut app = loader_app();
    let world = app.world_mut();
    let first = load_model_relative(world, "models/balls/pooltool_pocket/1.glb").unwrap();
    let second = load_model_relative(world, "models/balls/pooltool_pocket/1.glb").unwrap();
    assert_ne!(first, second, "every load is a new node");
    let cache = world.resource::<ModelCache>();
    assert_eq!(cache.misses, 1);
    assert_eq!(cache.hits, 1);
    assert_eq!(mesh_handles(world, first), mesh_handles(world, second));
    assert!(!mesh_handles(world, first).is_empty());

    // The ball is a sphere: the scale factor of `BallRender.get_scale_factor`.
    let (min, max) = first.get_tight_bounds(world).unwrap();
    let radius = (max - min).x / 2.0;
    assert!((radius - 0.028575).abs() < 1e-3, "radius {radius}");

    // A file that does not exist is an error, not a panic.
    assert!(load_model_relative(world, "models/nothing/here.glb").is_err());
    // A path outside the asset root is refused.
    let outside = std::env::temp_dir().join("x.glb");
    assert!(pooltool_gui::panda::loader::load_model(world, &outside).is_err());
}

#[test]
fn glb_materials_follow_the_node_attributes() {
    let mut app = loader_app();
    let world = app.world_mut();
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");

    // Two copies of the ball shadow model, one with transparency and a color
    // scale like `BallRender.init_shadow`.
    let a = load_model_relative(world, "models/balls/pooltool_pocket/shadow.glb").unwrap();
    let b = load_model_relative(world, "models/balls/pooltool_pocket/shadow.glb").unwrap();
    a.reparent_to(world, scene);
    b.reparent_to(world, scene);
    b.set_transparency(world, Transparency::Alpha);
    b.set_depth_write(world, false);
    b.set_alpha_scale(world, 0.5);
    // A node that is not attached anywhere is not drawn.
    let detached = load_model_relative(world, "models/balls/pooltool_pocket/shadow.glb").unwrap();

    update_materials(world);

    let material_of = |world: &World, node: NodePath| -> Handle<SimplePbrMaterial> {
        let mut stack = vec![node.entity().unwrap()];
        while let Some(e) = stack.pop() {
            if let Some(m) = world.get::<MeshMaterial3d<SimplePbrMaterial>>(e) {
                return m.0.clone();
            }
            if let Some(c) = world.get::<Children>(e) {
                stack.extend(c.iter());
            }
        }
        panic!("no material below {node:?}");
    };
    let ma = material_of(world, a);
    let mb = material_of(world, b);
    assert_ne!(ma.id(), mb.id());
    let materials = world.resource::<Assets<SimplePbrMaterial>>();
    let (xa, xb) = (materials.get(&ma).unwrap(), materials.get(&mb).unwrap());
    assert_eq!(xa.color_scale, LinearRgba::WHITE);
    assert_eq!(xb.color_scale, LinearRgba::new(1.0, 1.0, 1.0, 0.5));
    assert!(xa.depth_write && !xb.depth_write);
    // The shadow material is alpha blended in the glTF file already.
    assert_eq!(xa.alpha_mode, AlphaMode::Blend);
    assert_eq!(xb.alpha_mode, AlphaMode::Blend);

    let has_material = |world: &World, node: NodePath| {
        let mut stack = vec![node.entity().unwrap()];
        while let Some(e) = stack.pop() {
            if world.get::<MeshMaterial3d<SimplePbrMaterial>>(e).is_some() {
                return true;
            }
            if let Some(c) = world.get::<Children>(e) {
                stack.extend(c.iter());
            }
        }
        false
    };
    assert!(!has_material(world, detached));
    // The glTF materials were taken off the meshes.
    assert!(
        world
            .query::<&MeshMaterial3d<StandardMaterial>>()
            .iter(world)
            .next()
            .is_none()
    );
    let geoms = world.query::<&PandaGeom>().iter(world).count();
    assert!(
        geoms >= 3 && geoms.is_multiple_of(3),
        "{geoms} meshes in three copies"
    );

    // A second run changes nothing; a changed attribute is picked up.
    update_materials(world);
    assert_eq!(material_of(world, b).id(), mb.id());
    b.set_alpha_scale(world, 0.25);
    update_materials(world);
    let mb2 = material_of(world, b);
    assert_ne!(mb2.id(), mb.id());
    let materials = world.resource::<Assets<SimplePbrMaterial>>();
    assert_eq!(
        materials.get(&mb2).unwrap().color_scale,
        LinearRgba::new(1.0, 1.0, 1.0, 0.25)
    );

    // `render.set_shader_off()`.
    world.resource_mut::<SimplePbrSettings>().shader_off = true;
    update_materials(world);
    let materials = world.resource::<Assets<SimplePbrMaterial>>();
    assert!(materials.get(&material_of(world, a)).unwrap().shader_off);
}

#[test]
fn ball_textures_keep_their_minification_filter() {
    let mut app = loader_app();
    let world = app.world_mut();
    let render = world.resource::<Global>().render;
    let ball = load_model_relative(world, "models/balls/pooltool_pocket/3.glb").unwrap();
    ball.reparent_to(world, render);
    set_min_filter_linear(world, ball);
    let wall = load_model_relative(world, "models/room/floor.glb").unwrap();
    wall.reparent_to(world, render);
    update_materials(world);

    let texture = pooltool_gui::panda::loader::find_texture(world, ball).expect("ball texture");
    let images = world.resource::<Assets<Image>>();
    let ball_image = images.get(&texture).unwrap();
    // Plain linear minification: no mip chain was built for the ball.
    assert_eq!(ball_image.texture_descriptor.mip_level_count, 1);
    let floor_texture =
        pooltool_gui::panda::loader::find_texture(world, wall).expect("floor texture");
    let floor_image = images.get(&floor_texture).unwrap();
    assert!(floor_image.texture_descriptor.mip_level_count > 1);
}

/// A mesh without texture coordinates gets (0, 0) at every vertex, the value
/// Panda3D gives a vertex input that the geometry does not have. Without them the
/// simplepbr shader, which reads `in.uv`, cannot be built for the mesh and the
/// mesh is not drawn: the snooker cue showed only its shaft. Its tip, ferrule,
/// ring and handle have no texture coordinates; the textured shaft keeps its own.
#[test]
fn meshes_without_texture_coordinates_get_zeros() {
    let mut app = loader_app();
    let world = app.world_mut();
    let cue = load_model_relative(world, "models/cue/cue_snooker/cue.glb").unwrap();
    let handles = mesh_handles(world, cue);
    assert_eq!(handles.len(), 5, "tip, ferrule, shaft, ring and handle");

    let meshes = world.resource::<Assets<Mesh>>();
    let mut zeros = 0;
    for id in &handles {
        let mesh = meshes.get(*id).unwrap();
        let count = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().len();
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uvs)) => uvs,
            _ => panic!("a mesh of the snooker cue has no 2D texture coordinates"),
        };
        assert_eq!(uvs.len(), count, "one texture coordinate per vertex");
        if uvs.iter().all(|uv| *uv == [0.0, 0.0]) {
            zeros += 1;
        }
    }
    assert_eq!(zeros, 4, "the four parts without a texture read (0, 0)");

    // A second load shares the meshes of the first.
    let again = load_model_relative(world, "models/cue/cue_snooker/cue.glb").unwrap();
    assert_eq!(mesh_handles(world, again), handles);
}

// ---------------------------------------------------------------------------
// Environment.init on the real loader
// ---------------------------------------------------------------------------

const TABLE: TableDims = TableDims {
    w: 0.9906,
    l: 1.9812,
    height: 0.708,
    lights_height: 1.5,
};

/// `render/scene/table` in a world with the loader.
fn scene_with_table(world: &mut World) -> NodePath {
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");
    scene.attach_new_node(world, "table");
    scene
}

#[test]
fn init_follows_the_graphics_settings() {
    let mut app = loader_app();
    let world = app.world_mut();
    scene_with_table(world);

    // Nothing asked for: nothing loaded, no light node.
    let nothing = GraphicsConfig {
        room: false,
        floor: false,
        lights: false,
        ..GraphicsConfig::default()
    };
    let mut env = Environment::new(&nothing);
    env.init(world, TABLE, &nothing).unwrap();
    assert!(!env.room_loaded && !env.floor_loaded && !env.lights_loaded);
    assert!(env.room.is_empty() && env.floor.is_empty());
    assert!(env.slights.is_empty() && env.plights.is_empty() && env.dlights.is_empty());

    // Lights without room and floor: the spotlights illuminate nothing (an empty
    // path is skipped, as `if illuminated is not None` does).
    let lights_only = GraphicsConfig {
        room: false,
        floor: false,
        ..GraphicsConfig::default()
    };
    let mut env = Environment::new(&lights_only);
    env.init(world, TABLE, &lights_only).unwrap();
    assert!(env.lights_loaded);
    assert_eq!(env.slights.len(), 6);
    let scene = world.resource::<Global>().render.find(world, "scene");
    assert_eq!(lights_on(world, scene).len(), 4);
    env.teardown(world);
    assert!(!env.lights_loaded);
}

#[test]
fn init_loads_room_and_floor_around_the_table() {
    for pbr in [false, true] {
        let mut app = loader_app();
        let world = app.world_mut();
        let scene = scene_with_table(world);
        let graphics = GraphicsConfig {
            physical_based_rendering: pbr,
            ..GraphicsConfig::default()
        };
        let mut env = Environment::new(&graphics);
        env.init(world, TABLE, &graphics).unwrap();

        // The room and the floor are children of `scene` at the table offset,
        // named "room" and "floor".
        let offset = Vec3::new(0.9906 / 2.0, 1.9812 / 2.0, -0.708);
        for (name, node) in [("room", env.room), ("floor", env.floor)] {
            assert_eq!(node.get_name(world), name);
            assert_eq!(node.get_parent(world), scene);
            close_vec(node.get_pos(world), offset, &format!("{name} pos"));
            assert_eq!(lights_on(world, node).len(), 6, "{name}: six spotlights");
        }
        assert_eq!(env.lights_height, 1.5 + 0.708);

        // The shader sees ambient + 4 point lights + 6 spotlights on the room.
        update_materials(world);
        let mut stack = vec![env.room.entity().unwrap()];
        let mut checked = 0;
        while let Some(e) = stack.pop() {
            if let Some(m) = world.get::<MeshMaterial3d<SimplePbrMaterial>>(e) {
                let material = world
                    .resource::<Assets<SimplePbrMaterial>>()
                    .get(&m.0)
                    .unwrap();
                assert_eq!(material.rig.lights.len(), 10);
                close_vec(material.rig.ambient, Vec3::splat(0.1), "ambient");
                checked += 1;
            }
            if let Some(c) = world.get::<Children>(e) {
                stack.extend(c.iter());
            }
        }
        assert!(checked > 100, "{checked} room meshes with a material");

        // Teardown removes the models and the lights.
        let room = env.room;
        env.teardown(world);
        assert!(!env.room_loaded && !env.floor_loaded && !env.lights_loaded);
        assert!(room.get_parent(world).is_empty());
        assert!(world.get_entity(room.entity().unwrap()).is_err());
    }
}
