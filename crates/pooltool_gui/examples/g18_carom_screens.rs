//! The carom screens C-1 to C-12 (package G18): one carom table of a style and
//! cloth in pooltool's room, lit by pooltool's lights, from an overhead or an
//! angled camera (the stored `7_foot_overhead` and `offcenter` states, scaled to
//! the billiard table as `scale_factor` 1.4335 of screen 3D-9c does).
//!
//! ```text
//! cargo run -p pooltool_gui --example g18_carom_screens --release -- \
//!     --style tournament --cloth blue --camera angled --screenshot out.png
//! ```
//!
//! Styles: `tournament`, `black_ash_fluted`, `anthracite_curved`,
//! `black_frame_v_legs`; cloths: `blue`, `green`, `grey`; cameras: `overhead`,
//! `angled`, `corner` (a close view of the rail trim, diamonds and corner, for
//! the metal parts).

use std::path::PathBuf;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::{Cloth, TableStyle};
use pooltool_gui::assets::asset_dir;
use pooltool_gui::camera::{CameraState, spawn_rig};
use pooltool_gui::carom::{lamp_visible, load_carom_table};
use pooltool_gui::environment::{Environment, TableDims};
use pooltool_gui::globals::Global;
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};
use pooltool_gui::screenshot::{ScreenshotPlugin, render_target, target_image};
use pooltool_gui::settings::Settings;
use pooltool_gui::simplepbr::{SimplePbrPlugin, SimplePbrSettings};

const W: f64 = 1.42;
const L: f64 = 2.84;
const HEIGHT: f64 = 0.708;
const LIGHTS_HEIGHT: f64 = 1.99;
/// `scale_factor` of screen 3D-9c: the billiard table's length over the 7 ft table's.
const SCALE: f32 = 1.433_474_7;

struct Args {
    style: TableStyle,
    cloth: Cloth,
    camera: String,
    screenshot: PathBuf,
    size: (u32, u32),
}

fn parse() -> Result<Args, String> {
    let mut out = Args {
        style: TableStyle::TOURNAMENT,
        cloth: Cloth::BLUE,
        camera: "angled".into(),
        screenshot: PathBuf::from("carom.png"),
        size: (1400, 875),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
        match arg.as_str() {
            "--style" => {
                let id = value("a style id")?;
                out.style = *TableStyle::ALL
                    .iter()
                    .find(|s| s.asset_id() == id)
                    .ok_or(format!("unknown style {id:?}"))?;
            }
            "--cloth" => {
                let id = value("a cloth id")?;
                out.cloth = *Cloth::ALL
                    .iter()
                    .find(|c| c.id() == id)
                    .ok_or(format!("unknown cloth {id:?}"))?;
            }
            "--camera" => out.camera = value("overhead, angled or corner")?,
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

fn camera(name: &str) -> Option<(CameraState, f64)> {
    // (state, camera height above the cloth for the lamp decision)
    Some(match name {
        "overhead" => (
            CameraState {
                cam_hpr: Vec3::new(90.0, 0.0, 0.0),
                cam_pos: Vec3::new(3.873_467, 0.0, 0.0),
                fixation_hpr: Vec3::new(360.0, 0.0, -90.0),
                fixation_pos: Vec3::new(0.71, 1.42, 0.028_575),
            },
            3.87,
        ),
        "angled" => (
            CameraState {
                cam_hpr: Vec3::new(90.0, 0.0, 0.0),
                cam_pos: Vec3::new(2.303_744_6 * SCALE, 0.0, 0.0),
                fixation_hpr: Vec3::new(236.4764, 0.0, -33.249_542),
                fixation_pos: Vec3::new(
                    0.384_081_96 * SCALE,
                    0.445_207_8 * SCALE,
                    0.028_575,
                ),
            },
            1.8,
        ),
        // Close to the lower-left corner, looking along the short rail.
        "corner" => (
            CameraState {
                cam_hpr: Vec3::new(90.0, 0.0, 0.0),
                cam_pos: Vec3::new(0.55, 0.0, 0.0),
                fixation_hpr: Vec3::new(236.4764, 0.0, -28.0),
                fixation_pos: Vec3::new(0.12, 0.25, 0.03),
            },
            0.5,
        ),
        _ => return None,
    })
}

#[derive(Resource)]
struct Setup {
    state: CameraState,
    camera_height: f64,
    style: TableStyle,
    cloth: Cloth,
    target: bevy::camera::RenderTarget,
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(m) => {
            eprintln!("g18_carom_screens: {m}");
            std::process::exit(2);
        }
    };
    let Some((state, camera_height)) = camera(&args.camera) else {
        eprintln!("g18_carom_screens: unknown camera {:?}", args.camera);
        std::process::exit(2);
    };
    let settings = Settings::default();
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
        state,
        camera_height,
        style: args.style,
        cloth: args.cloth,
        target: render_target(&handle),
    })
    .add_systems(Startup, setup);
    app.run();
}

fn setup(world: &mut World) {
    let (state, camera_height, style, cloth, target) = {
        let s = world.resource::<Setup>();
        (s.state, s.camera_height, s.style, s.cloth, s.target.clone())
    };
    let settings = world.resource::<Settings>().clone();
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");

    let carom = load_carom_table(world, style, cloth).expect("carom table");
    carom.model.reparent_to(world, scene);
    carom.model.set_name(world, "table");
    carom.set_lamp_visible(world, lamp_visible(camera_height, LIGHTS_HEIGHT));
    let table: NodePath = carom.model;

    let mut environment = Environment::new(&settings.graphics);
    environment
        .init(
            world,
            TableDims {
                w: W,
                l: L,
                height: HEIGHT,
                lights_height: LIGHTS_HEIGHT,
            },
            &settings.graphics,
        )
        .expect("room and floor");
    world.insert_resource(environment);

    let parent = table.entity().expect("table node");
    spawn_rig(&mut world.commands(), parent, &state, Some(target));
    world.flush();
}
