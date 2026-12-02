//! The rack screens 3D-9 (package G09): the table and the balls of one game as
//! `TableRender` and `BallRender` build them (seed 0, as the oracle's scene dumps),
//! in pooltool's room, lit by pooltool's lights, from the stored overhead camera
//! state (the same camera the oracle screenshots use) or the default off-center one.
//!
//! ```text
//! cargo run -p pooltool_gui --example g09_rack_screens --release -- \
//!     --game eightball --camera overhead --screenshot out.png
//! ```
//!
//! Games: `eightball`, `nineball`, `threecushion`, `snooker`, `sumtothree`;
//! cameras: `overhead`, `offcenter`. `--null-table` draws the null plane with its
//! cushion lines, the table the oracle draws for the billiard games (without it the
//! billiard games use the carom model of deviation D1).

use std::path::PathBuf;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::game::datatypes::GameType;
use pooltool::layouts::get_rack;
use pooltool::objects::table::collection::{TableName, prebuilt_specs};
use pooltool::objects::table::datatypes::Table;
use pooltool::ptmath::compat::random;
use pooltool_gui::assets::asset_dir;
use pooltool_gui::camera::{SpikeRigState as CameraState, spawn_rig};
use pooltool_gui::environment::{Environment, TableDims};
use pooltool_gui::globals::Global;
use pooltool_gui::objects::ball::render::BallRender;
use pooltool_gui::objects::datatypes::Render;
use pooltool_gui::objects::table::render::TableRender;
use pooltool_gui::panda::{Ctx, PandaRuntimePlugin};
use pooltool_gui::screenshot::{ScreenshotPlugin, render_target, target_image};
use pooltool_gui::settings::Settings as GuiSettings;
use pooltool_gui::simplepbr::{SimplePbrPlugin, SimplePbrSettings};

struct Args {
    game: GameType,
    table: TableName,
    camera: String,
    null_table: bool,
    screenshot: PathBuf,
    size: (u32, u32),
}

fn parse() -> Result<Args, String> {
    let mut out = Args {
        game: GameType::EIGHTBALL,
        table: TableName::SEVEN_FOOT_SHOWOOD,
        camera: "overhead".into(),
        null_table: false,
        screenshot: PathBuf::from("rack.png"),
        size: (1400, 875),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
        match arg.as_str() {
            "--game" => {
                let name = value("a game")?;
                (out.game, out.table) = match name.as_str() {
                    "eightball" => (GameType::EIGHTBALL, TableName::SEVEN_FOOT_SHOWOOD),
                    "nineball" => (GameType::NINEBALL, TableName::SEVEN_FOOT_SHOWOOD),
                    "threecushion" => (GameType::THREECUSHION, TableName::BILLIARD_WIP),
                    "snooker" => (GameType::SNOOKER, TableName::SNOOKER_GENERIC),
                    "sumtothree" => (GameType::SUMTOTHREE, TableName::SUMTOTHREE_WIP),
                    other => return Err(format!("unknown game {other:?}")),
                };
            }
            "--camera" => out.camera = value("overhead or offcenter")?,
            "--null-table" => out.null_table = true,
            "--screenshot" => out.screenshot = PathBuf::from(value("a path")?),
            "--size" => {
                let text = value("WIDTHxHEIGHT")?;
                let (w, h) = text.split_once('x').ok_or("bad size")?;
                out.size = (
                    w.parse().map_err(|_| "bad width")?,
                    h.parse().map_err(|_| "bad height")?,
                );
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(out)
}

/// The stored camera states `7_foot_overhead` and `7_foot_offcenter`, scaled to the
/// table (`scale` is the table's length over the 7 ft table's).
fn camera(name: &str, scale: f32) -> Option<CameraState> {
    Some(match name {
        "overhead" => CameraState {
            cam_hpr: Vec3::new(90.0, 0.0, 0.0),
            cam_pos: Vec3::new(2.702_152_5 * scale, 0.0, 0.0),
            fixation_hpr: Vec3::new(360.0, 0.0, -90.0),
            fixation_pos: Vec3::new(0.4953 * scale, 0.9906 * scale, 0.028_575),
        },
        "offcenter" => CameraState {
            cam_hpr: Vec3::new(90.0, 0.0, 0.0),
            cam_pos: Vec3::new(2.303_744_6 * scale, 0.0, 0.0),
            fixation_hpr: Vec3::new(236.4764, 0.0, -33.249_542),
            fixation_pos: Vec3::new(0.384_081_96 * scale, 0.445_207_8 * scale, 0.028_575),
        },
        _ => return None,
    })
}

#[derive(Resource)]
struct Setup {
    game: GameType,
    table: TableName,
    camera: String,
    null_table: bool,
    target: bevy::camera::RenderTarget,
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(m) => {
            eprintln!("g09_rack_screens: {m}");
            std::process::exit(2);
        }
    };
    if camera(&args.camera, 1.0).is_none() {
        eprintln!("g09_rack_screens: unknown camera {:?}", args.camera);
        std::process::exit(2);
    }
    let settings = GuiSettings::default();
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_dir().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(ImagePlugin::default())
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>(),
    );
    app.add_plugins((PandaRuntimePlugin, SimplePbrPlugin))
        .insert_resource(SimplePbrSettings {
            shader_off: !settings.graphics.shader,
            max_lights: settings.graphics.max_lights as usize,
        })
        .insert_resource(settings.clone());
    let handle = {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        target_image(&mut images, args.size.0, args.size.1)
    };
    app.add_plugins(ScreenshotPlugin {
        path: args.screenshot.clone(),
        target: Some(handle.clone()),
    });
    app.insert_resource(Setup {
        game: args.game,
        table: args.table,
        camera: args.camera.clone(),
        null_table: args.null_table,
        target: render_target(&handle),
    })
    .add_systems(Startup, setup);
    app.run();
}

fn setup(world: &mut World) {
    let (game, table_name, camera_name, null_table, target) = {
        let s = world.resource::<Setup>();
        (
            s.game,
            s.table,
            s.camera.clone(),
            s.null_table,
            s.target.clone(),
        )
    };
    let gui_settings = world.resource::<GuiSettings>().clone();
    let mut settings = pooltool::config::Settings::default();
    // The oracle's billiard tables are the null plane with white cushion lines.
    settings.graphics.table = !null_table;

    let table = Table::from_table_specs(&prebuilt_specs(table_name)).expect("table");
    let (w, l) = (table.w().unwrap(), table.l().unwrap());
    random::seed(0);
    pooltool::compat::py_random::seed(0);
    let balls = get_rack(game, &table, None, None, 1e-3).expect("rack");

    let render = world.resource::<Global>().render;
    render.attach_new_node(world, "scene");
    let mut table_render = TableRender::new(&table);
    table_render.render(world, &settings).expect("table render");
    for ball in balls.values() {
        let mut br = BallRender::new(ball);
        let mut ctx = Ctx::new(world);
        br.render(&mut ctx).expect("ball render");
        br.reset_angular_integration(world).unwrap();
    }

    let mut environment = Environment::new(&gui_settings.graphics);
    environment
        .init(
            world,
            TableDims {
                w,
                l,
                height: table.height,
                lights_height: table.lights_height,
            },
            &gui_settings.graphics,
        )
        .expect("room and floor");
    world.insert_resource(environment);

    let scale = (l / 1.9812) as f32;
    let state = camera(&camera_name, scale).expect("camera");
    let parent = table_render.get_node("table").unwrap().entity().unwrap();
    spawn_rig(&mut world.commands(), parent, &state, Some(target));
    world.flush();
    // the renders must outlive the setup system
    world.insert_resource(Keep(table_render));
}

#[derive(Resource)]
struct Keep(#[allow(dead_code)] TableRender);
