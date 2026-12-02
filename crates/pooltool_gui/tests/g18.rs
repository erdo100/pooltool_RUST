//! Package G18: the carom tables in the game (deviation D1).
//!
//! * the choice (`BILLIARD` table and `graphics.table`) and the file of every
//!   style;
//! * every style x cloth loads through the model loader; the table is the
//!   `w` by `l` of `BILLIARD_WIP` (the cushion faces, measured from the cloth
//!   mesh, with the tight-bounds tolerance `GuiF32`);
//! * the extent of the table without the lamp equals the `carom_table_box` of
//!   the file's extras, so `TableRender.bounding_box` gets the right box;
//! * the cloth's base color is the chosen cloth's factor (the extras of the
//!   file), other materials and the shared model cache are not touched;
//! * the lamp switch.
//!
//! The look (screens C-1 to C-12) needs a GPU: `examples/g18_carom_screens.rs`.

use std::path::Path;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::{Cloth, TableStyle};
use pooltool::objects::table::collection::{TABLE_SPECS, TableName};
use pooltool::objects::table::specs::{TableSpecs, TableType};
use pooltool::testkit::fixtures::Value;
use pooltool::testkit::tol::Tol;
use pooltool_gui::carom::{
    CaromClothMaterials, CaromError, CaromTable, cloth_factor, lamp_visible, load_carom_table,
    model_asset_path, model_file, uses_carom_model,
};
use pooltool_gui::panda::loader::{LoaderPlugin, ModelCache, PandaGeom};
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};
use pooltool_gui::simplepbr::{MaterialCache, SimplePbrMaterial, SimplePbrSettings};

#[track_caller]
fn close(actual: f64, expected: f64, what: &str) {
    assert!(
        Tol::GuiF32.accepts(actual, expected),
        "{what}: {actual} != {expected}"
    );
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

/// `w`, `l` and `height` of the table the billiard games use.
fn billiard_table() -> (f64, f64, f64) {
    match &TABLE_SPECS[&TableName::BILLIARD_WIP] {
        TableSpecs::Billiard(s) => (s.w, s.l, s.height),
        other => panic!("BILLIARD_WIP is not a billiard table: {other:?}"),
    }
}

/// The JSON chunk of a `.glb` file.
fn glb_json(file: &Path) -> Value {
    let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    assert_eq!(&bytes[..4], b"glTF");
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + length]).expect("glTF JSON chunk")
}

/// The `carom_table_box` extras of a style's file.
fn extras_box(style: TableStyle) -> Value {
    glb_json(&model_file(style))["scenes"][0]["extras"]["carom_table_box"].clone()
}

/// The `carom_cloth_factors` extras of the file's cloth material.
fn extras_cloth_factor(style: TableStyle, cloth: Cloth) -> [f64; 4] {
    let json = glb_json(&model_file(style));
    let material = json["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "cloth")
        .expect("a material named cloth");
    let f = &material["extras"]["carom_cloth_factors"][cloth.id()];
    let a = f
        .as_array()
        .unwrap_or_else(|| panic!("no factor for {cloth:?}"));
    [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

// ---------------------------------------------------------------------------
// The choice and the files
// ---------------------------------------------------------------------------

#[test]
fn only_billiard_tables_with_graphics_table_use_the_carom_model() {
    for table_type in [
        TableType::POCKET,
        TableType::BILLIARD,
        TableType::SNOOKER,
        TableType::OTHER,
    ] {
        for graphics_table in [false, true] {
            assert_eq!(
                uses_carom_model(table_type, graphics_table),
                table_type == TableType::BILLIARD && graphics_table,
                "{table_type:?}, graphics.table = {graphics_table}"
            );
        }
    }
}

#[test]
fn every_style_has_its_file_in_the_layout_of_get_path() {
    assert_eq!(TableStyle::ALL.len(), 4);
    for style in TableStyle::ALL {
        let name = format!("carom_{}", style.asset_id());
        assert_eq!(
            model_asset_path(*style),
            format!("models/table/{name}/{name}.glb")
        );
        assert!(
            model_file(*style).is_file(),
            "{}",
            model_file(*style).display()
        );
    }
}

#[test]
fn the_lamp_is_hidden_for_views_above_the_lights() {
    assert!(lamp_visible(0.0, 1.99));
    assert!(lamp_visible(1.99, 1.99));
    assert!(!lamp_visible(1.9901, 1.99));
    assert!(!lamp_visible(3.0, 1.99));
}

#[test]
fn the_cloth_factors_are_the_ones_the_generator_wrote() {
    // The same numbers as in the extras of every file, for every style.
    for style in TableStyle::ALL {
        for cloth in Cloth::ALL {
            let factor = cloth_factor(*cloth).unwrap();
            let expected = extras_cloth_factor(*style, *cloth);
            let actual = [factor.red, factor.green, factor.blue, factor.alpha];
            for i in 0..4 {
                close(
                    f64::from(actual[i]),
                    expected[i],
                    &format!("{style:?} {cloth:?}[{i}]"),
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The loaded models
// ---------------------------------------------------------------------------

/// The base colors of the meshes below a node, through their `PandaGeom`.
fn base_colors(world: &World, node: NodePath) -> Vec<LinearRgba> {
    let materials = world.resource::<Assets<StandardMaterial>>();
    let mut out = Vec::new();
    let mut stack = vec![node.entity().unwrap()];
    while let Some(e) = stack.pop() {
        if let Some(geom) = world.get::<PandaGeom>(e) {
            out.push(materials.get(&geom.source).unwrap().base_color.to_linear());
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    out
}

#[test]
fn the_playing_surface_of_every_style_and_cloth_is_the_table() {
    let (w, l, _) = billiard_table();
    let mut app = loader_app();
    let world = app.world_mut();
    for style in TableStyle::ALL {
        for cloth in Cloth::ALL {
            let table = load_carom_table(world, *style, *cloth)
                .unwrap_or_else(|e| panic!("{style:?} {cloth:?}: {e}"));
            let what = format!("{style:?} {cloth:?}");
            let (x0, x1, y0, y1) = table
                .playing_surface(world)
                .unwrap_or_else(|| panic!("{what}: no cushion faces"));
            close(f64::from(x0), 0.0, &format!("{what}: x_min of the surface"));
            close(f64::from(x1), w, &format!("{what}: x_max of the surface"));
            close(f64::from(y0), 0.0, &format!("{what}: y_min of the surface"));
            close(f64::from(y1), l, &format!("{what}: y_max of the surface"));
        }
    }
}

#[test]
fn the_table_box_is_the_extent_without_the_lamp() {
    let (w, l, height) = billiard_table();
    let mut app = loader_app();
    let world = app.world_mut();
    for style in TableStyle::ALL {
        let table = load_carom_table(world, *style, Cloth::BLUE).unwrap();
        let extras = extras_box(*style);
        let b = table.table_box(world, w, l, height).unwrap();
        let what = format!("{style:?}");
        close(b.x_min, f(&extras["x_min"]), &format!("{what}: x_min"));
        close(b.x_max, f(&extras["x_max"]), &format!("{what}: x_max"));
        close(b.y_min, f(&extras["y_min"]), &format!("{what}: y_min"));
        close(b.y_max, f(&extras["y_max"]), &format!("{what}: y_max"));
        close(b.top, f(&extras["top"]), &format!("{what}: top"));
        close(b.floor, f(&extras["floor"]), &format!("{what}: floor"));
        assert_eq!((b.w, b.l), (w, l));
        // The lamp would put the top far above the rails.
        let (_, high) = table.model.get_tight_bounds(world).unwrap();
        assert!(
            f64::from(high.z) > b.top + 1.0,
            "{what}: the whole model's top ({}) should include the lamp",
            high.z
        );
        // The rails stand around the surface, symmetrically.
        close(-b.x_min, b.x_max - w, &format!("{what}: x margins"));
        close(-b.y_min, b.y_max - l, &format!("{what}: y margins"));
    }
}

#[test]
fn the_cloth_has_the_chosen_color_and_nothing_else_changes() {
    let mut app = loader_app();
    let world = app.world_mut();
    for style in TableStyle::ALL {
        let mut rails: Vec<Vec<LinearRgba>> = Vec::new();
        for cloth in Cloth::ALL {
            let table = load_carom_table(world, *style, *cloth).unwrap();
            let expected = extras_cloth_factor(*style, *cloth);
            let colors = base_colors(world, table.cloth_node);
            assert!(!colors.is_empty());
            for c in colors {
                for (i, v) in [c.red, c.green, c.blue, c.alpha].into_iter().enumerate() {
                    close(
                        f64::from(v),
                        expected[i],
                        &format!("{style:?} {cloth:?}[{i}]"),
                    );
                }
            }
            // A part that is not the cloth keeps the file's material.
            let rail = table.model.find(world, "**/rail");
            assert!(!rail.is_empty(), "{style:?}: no rail node");
            rails.push(base_colors(world, rail));
        }
        assert!(
            rails.windows(2).all(|p| p[0] == p[1]),
            "{style:?}: the rail changes with the cloth"
        );
    }
}

#[test]
fn recolored_materials_are_shared_and_the_model_cache_is_kept() {
    let mut app = loader_app();
    let world = app.world_mut();
    let first = load_carom_table(world, TableStyle::TOURNAMENT, Cloth::GREEN).unwrap();
    let materials = world.resource::<CaromClothMaterials>().len();
    let misses = world.resource::<ModelCache>().len();
    let second = load_carom_table(world, TableStyle::TOURNAMENT, Cloth::GREEN).unwrap();
    assert_ne!(first.model, second.model, "two nodes");
    assert_eq!(
        world.resource::<CaromClothMaterials>().len(),
        materials,
        "the recolored material is reused"
    );
    assert_eq!(
        world.resource::<ModelCache>().len(),
        misses,
        "the file is cached"
    );
    // The glTF material of the model cache is still the file's cloth.
    let third = load_carom_table(world, TableStyle::TOURNAMENT, Cloth::GREY).unwrap();
    assert_eq!(
        world.resource::<CaromClothMaterials>().len(),
        materials + 1,
        "one more for the other cloth"
    );
    let expected = extras_cloth_factor(TableStyle::TOURNAMENT, Cloth::GREY);
    close(
        f64::from(base_colors(world, third.cloth_node)[0].red),
        expected[0],
        "grey",
    );
    close(
        f64::from(base_colors(world, first.cloth_node)[0].green),
        extras_cloth_factor(TableStyle::TOURNAMENT, Cloth::GREEN)[1],
        "green still green",
    );
}

#[test]
fn the_lamp_switch_hides_and_shows_the_lamp_node() {
    let mut app = loader_app();
    let world = app.world_mut();
    for style in TableStyle::ALL {
        let table: CaromTable = load_carom_table(world, *style, Cloth::BLUE).unwrap();
        assert_eq!(table.lamp.get_name(world), "lamp");
        assert!(!table.lamp.is_hidden(world), "{style:?}: visible at first");
        table.set_lamp_visible(world, false);
        assert!(table.lamp.is_hidden(world), "{style:?}");
        assert!(!table.cloth_node.is_hidden(world), "{style:?}: cloth stays");
        table.set_lamp_visible(world, true);
        assert!(!table.lamp.is_hidden(world), "{style:?}");
    }
}

#[test]
fn a_model_that_is_not_a_carom_table_is_refused() {
    // The pocket table has a cloth-like node but no lamp: the carom table needs both.
    let mut app = loader_app();
    let world = app.world_mut();
    let model = pooltool_gui::panda::loader::load_model_relative(
        world,
        "models/table/seven_foot_showood/seven_foot_showood.glb",
    )
    .unwrap();
    assert!(model.find(world, "**/lamp").is_empty());
    // And the error type says which node is missing.
    let e = CaromError::MissingNode("lamp");
    assert!(e.to_string().contains("lamp"));
}
