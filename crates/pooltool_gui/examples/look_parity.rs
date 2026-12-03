//! The look-parity tool (package G19, CONTRACT.md 10.3): renders the screens of
//! the list from the oracle's camera state, compares them with the oracle's
//! screenshots with the `Image` class of CONTRACT.md 5.6, and writes side-by-side
//! PNGs and a Markdown report.
//!
//! ```text
//! # the oracle's PNGs first (reference machine, Python through the oracle):
//! #   oracle/run.ps1 oracle/gen_screenshots.py     -> target/oracle-screens/
//! cargo run -p pooltool_gui --example look_parity --release -- [--only 3D-1 3D-2 C-1] \
//!     [--index fixtures/gui/screens/index.json] [--oracle-dir target/oracle-screens] \
//!     [--out target/look-parity] [--list] [--strict]
//! ```
//!
//! The tool runs itself once per screen (`--render ID --png PATH`, one Bevy app
//! per image, the way `g09_rack_screens` does) and then compares. Output in
//! `--out`: `<id>.png` (the port), `<id>-side.png` (oracle | port | difference x4),
//! `<id>-diff.png`, and `report.md`. Exit code 1 when a screen fails the class or
//! cannot be rendered; with `--strict` also when a screen is pending or has no
//! oracle PNG.
//!
//! Done now: 3D-1 to 3D-9 (scene, table, rack, room, lights, stored camera) and
//! C-1 to C-12 (carom tables, no oracle, rendered only).
//! PREWORK(G19): needs G16: M-1 to M-5, H-1 to H-4, O-1 to O-9, V-1, S-1 are
//! reported as pending until the game, menus, HUD, modes and viewer exist.

use std::path::{Path, PathBuf};
use std::process::Command;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool::config::{Cloth, TableStyle};
use pooltool::game::datatypes::GameType;
use pooltool::layouts::get_rack;
use pooltool::objects::table::collection::{TableName, prebuilt_specs};
use pooltool::objects::table::datatypes::Table;
use pooltool::ptmath::compat::random;
use pooltool_gui::assets::asset_dir;
use pooltool_gui::camera::{SpikeRigState as CameraState, spawn_rig};
use pooltool_gui::carom::{lamp_visible, load_carom_table};
use pooltool_gui::environment::{Environment, TableDims};
use pooltool_gui::globals::Global;
use pooltool_gui::objects::ball::render::BallRender;
use pooltool_gui::objects::datatypes::Render;
use pooltool_gui::objects::table::render::TableRender;
use pooltool_gui::panda::{Ctx, NodePath, PandaRuntimePlugin};
use pooltool_gui::parity::{
    CameraSpec, GraphicsSpec, Outcome, SCREEN_SIZE, ScreenKind, ScreenResult, ScreenSpec, compare,
    diff_image, read_rgb, render_report, side_by_side,
};
use pooltool_gui::screenshot::{ScreenshotPlugin, render_target, target_image};
use pooltool_gui::settings::{GraphicsConfig, Settings as GuiSettings};
use pooltool_gui::simplepbr::{SimplePbrPlugin, SimplePbrSettings};
use serde_json::Value;

/// The carom screens' table (the 3D-9c table of the oracle; deviation D1).
const CAROM_W: f64 = 1.42;
const CAROM_L: f64 = 2.84;
const CAROM_HEIGHT: f64 = 0.708;
const CAROM_LIGHTS_HEIGHT: f64 = 1.99;
/// `scale_factor` of 3D-9c: the carom table's length over the 7 ft table's.
const CAROM_SCALE: f32 = 1.433_474_7;

struct Args {
    index: PathBuf,
    oracle_dir: PathBuf,
    out: PathBuf,
    only: Vec<String>,
    list: bool,
    strict: bool,
    render: Option<String>,
    png: Option<PathBuf>,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .components()
        .collect()
}

fn parse() -> Result<Args, String> {
    let root = workspace_root();
    let mut out = Args {
        index: root.join("fixtures/gui/screens/index.json"),
        oracle_dir: std::env::var_os("ORACLE_SCREENS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("target/oracle-screens")),
        out: root.join("target/look-parity"),
        only: Vec::new(),
        list: false,
        strict: false,
        render: None,
        png: None,
    };
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--index" => out.index = args.next().ok_or("--index needs a path")?.into(),
            "--oracle-dir" => {
                out.oracle_dir = args.next().ok_or("--oracle-dir needs a path")?.into()
            }
            "--out" => out.out = args.next().ok_or("--out needs a path")?.into(),
            "--only" => {
                while let Some(next) = args.peek() {
                    if next.starts_with("--") {
                        break;
                    }
                    out.only.push(args.next().unwrap());
                }
            }
            "--list" => out.list = true,
            "--strict" => out.strict = true,
            "--render" => out.render = Some(args.next().ok_or("--render needs a screen id")?),
            "--png" => out.png = Some(args.next().ok_or("--png needs a path")?.into()),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// index.json
// ---------------------------------------------------------------------------

fn floats<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let a = v.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.0f32; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64()? as f32;
    }
    Some(out)
}

fn read_index(path: &Path) -> Result<Vec<ScreenSpec>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let root: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let screens = root["screens"]
        .as_array()
        .ok_or("index.json has no `screens` list")?;
    let text_of = |v: &Value| v.as_str().map(str::to_string);
    let mut out = Vec::new();
    for s in screens {
        let graphics = s["settings"]["graphics"].as_object().map(|g| {
            let flag = |k: &str| g.get(k).and_then(Value::as_bool).unwrap_or(false);
            GraphicsSpec {
                room: flag("room"),
                floor: flag("floor"),
                table: flag("table"),
                shader: flag("shader"),
                lights: flag("lights"),
                max_lights: g.get("max_lights").and_then(Value::as_u64).unwrap_or(13) as u32,
                physical_based_rendering: flag("physical_based_rendering"),
            }
        });
        let camera = s.get("camera").and_then(|c| {
            Some(CameraSpec {
                cam_hpr: floats(&c["cam_hpr"])?,
                cam_pos: floats(&c["cam_pos"])?,
                fixation_hpr: floats(&c["fixation_hpr"])?,
                fixation_pos: floats(&c["fixation_pos"])?,
            })
        });
        out.push(ScreenSpec {
            id: text_of(&s["id"]).ok_or("a screen without id")?,
            title: text_of(&s["title"]).unwrap_or_default(),
            group: text_of(&s["group"]).unwrap_or_default(),
            python: s["python"].as_bool().unwrap_or(false),
            png: text_of(&s["png"]),
            game_type: text_of(&s["game_type"]),
            table_name: text_of(&s["table_name"]),
            seed: s["seed"].as_u64().map(|v| v as u32),
            graphics,
            camera,
            mode: text_of(&s["mode"]),
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// the driver
// ---------------------------------------------------------------------------

fn write_png(path: &Path, image: &image::RgbImage) -> Result<(), String> {
    image
        .save(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn run_screen(spec: &ScreenSpec, args: &Args) -> ScreenResult {
    let mut result = ScreenResult {
        id: spec.id.clone(),
        title: spec.title.clone(),
        outcome: Outcome::Pending(String::new()),
        side_by_side: None,
        port_png: None,
    };
    if spec.kind() == ScreenKind::NeedsGame {
        // PREWORK(G19): needs G16: the game (menus, HUD, modes, viewer, playback) is
        // what these screens show; once it exists, render it from `spec.mode`,
        // the oracle's recorded steps and the same camera.
        result.outcome = Outcome::Pending("needs G16 (game, menus, HUD, modes)".into());
        return result;
    }
    let port_file = format!("{}.png", spec.id);
    let port_path = args.out.join(&port_file);
    let status = Command::new(std::env::current_exe().expect("current exe"))
        .arg("--index")
        .arg(&args.index)
        .arg("--render")
        .arg(&spec.id)
        .arg("--png")
        .arg(&port_path)
        .status();
    match status {
        Ok(s) if s.success() && port_path.exists() => {}
        Ok(s) => {
            result.outcome = Outcome::Failed(format!("render exited with {s}"));
            return result;
        }
        Err(e) => {
            result.outcome = Outcome::Failed(format!("cannot start the render: {e}"));
            return result;
        }
    }
    result.port_png = Some(port_file);
    if spec.kind() == ScreenKind::Carom || !spec.python {
        result.outcome = Outcome::RenderedOnly;
        return result;
    }
    let Some(png) = &spec.png else {
        result.outcome =
            Outcome::Failed("the index names no oracle PNG for a Python screen".into());
        return result;
    };
    let oracle_path = args.oracle_dir.join(png);
    if !oracle_path.exists() {
        result.outcome = Outcome::OracleMissing;
        return result;
    }
    let compared = (|| -> Result<_, String> {
        let oracle = read_rgb(&oracle_path).map_err(|e| e.to_string())?;
        let rust = read_rgb(&port_path).map_err(|e| e.to_string())?;
        let metrics = compare(&oracle, &rust).map_err(|e| e.to_string())?;
        let side = side_by_side(&oracle, &rust).map_err(|e| e.to_string())?;
        write_png(&args.out.join(format!("{}-side.png", spec.id)), &side)?;
        let diff = diff_image(&oracle, &rust, 4).map_err(|e| e.to_string())?;
        write_png(&args.out.join(format!("{}-diff.png", spec.id)), &diff)?;
        Ok(metrics)
    })();
    match compared {
        Ok(m) => {
            result.outcome = Outcome::Measured(m);
            result.side_by_side = Some(format!("{}-side.png", spec.id));
        }
        Err(e) => result.outcome = Outcome::Failed(e),
    }
    result
}

fn driver(args: Args) -> i32 {
    let specs = match read_index(&args.index) {
        Ok(s) => s,
        Err(m) => {
            eprintln!("look_parity: {m}");
            return 2;
        }
    };
    let chosen: Vec<&ScreenSpec> = specs
        .iter()
        .filter(|s| args.only.is_empty() || args.only.contains(&s.id))
        .collect();
    if let Some(unknown) = args
        .only
        .iter()
        .find(|id| !specs.iter().any(|s| &s.id == *id))
    {
        eprintln!("look_parity: no screen {unknown:?} in the index");
        return 2;
    }
    if args.list {
        for s in &chosen {
            println!("{:6} {:?}  {}", s.id, s.kind(), s.title);
        }
        return 0;
    }
    if let Err(e) = std::fs::create_dir_all(&args.out) {
        eprintln!("look_parity: {}: {e}", args.out.display());
        return 2;
    }
    let mut results = Vec::new();
    for spec in chosen {
        eprintln!("look_parity: {} ...", spec.id);
        let r = run_screen(spec, &args);
        eprintln!("look_parity: {} -> {:?}", spec.id, r.outcome);
        results.push(r);
    }
    let report = render_report(&results, cfg!(windows));
    let report_path = args.out.join("report.md");
    if let Err(e) = std::fs::write(&report_path, &report) {
        eprintln!("look_parity: {}: {e}", report_path.display());
        return 2;
    }
    println!("{report}");
    println!("report: {}", report_path.display());
    let bad = results.iter().any(|r| match &r.outcome {
        Outcome::Measured(m) => !m.passes(),
        Outcome::Failed(_) => true,
        Outcome::Pending(_) | Outcome::OracleMissing => args.strict,
        Outcome::RenderedOnly => false,
    });
    i32::from(bad)
}

// ---------------------------------------------------------------------------
// rendering one screen
// ---------------------------------------------------------------------------

enum Job {
    Scene {
        game: GameType,
        table: TableName,
        seed: u32,
        graphics: GraphicsSpec,
        camera: CameraState,
    },
    Carom {
        style: TableStyle,
        cloth: Cloth,
        camera: CameraState,
        camera_height: f64,
    },
}

fn camera_state(c: &CameraSpec) -> CameraState {
    CameraState {
        cam_hpr: Vec3::from(c.cam_hpr),
        cam_pos: Vec3::from(c.cam_pos),
        fixation_hpr: Vec3::from(c.fixation_hpr),
        fixation_pos: Vec3::from(c.fixation_pos),
    }
}

fn job_for(spec: &ScreenSpec) -> Result<Job, String> {
    match spec.kind() {
        ScreenKind::Scene3D => {
            let game = GameType::from_value(spec.game_type.as_deref().ok_or("no game_type")?)
                .map_err(|e| e.to_string())?;
            let table = TableName::from_value(spec.table_name.as_deref().ok_or("no table_name")?)
                .map_err(|e| e.to_string())?;
            Ok(Job::Scene {
                game,
                table,
                seed: spec.seed.ok_or("no seed")?,
                graphics: spec.graphics.ok_or("no graphics settings")?,
                camera: camera_state(spec.camera.as_ref().ok_or("no camera")?),
            })
        }
        ScreenKind::Carom => {
            let (s, c) = spec.carom_indices().ok_or("not a C-1..C-12 screen")?;
            // The angled view of g18_carom_screens: the stored `7_foot_offcenter`
            // state scaled to the carom table.
            let camera = CameraState {
                cam_hpr: Vec3::new(90.0, 0.0, 0.0),
                cam_pos: Vec3::new(2.303_744_6 * CAROM_SCALE, 0.0, 0.0),
                fixation_hpr: Vec3::new(236.4764, 0.0, -33.249_542),
                fixation_pos: Vec3::new(
                    0.384_081_96 * CAROM_SCALE,
                    0.445_207_8 * CAROM_SCALE,
                    0.028_575,
                ),
            };
            Ok(Job::Carom {
                style: TableStyle::ALL[s],
                cloth: Cloth::ALL[c],
                camera,
                camera_height: 1.8,
            })
        }
        ScreenKind::NeedsGame => Err("needs G16".into()),
    }
}

fn gui_graphics(g: &GraphicsSpec) -> GraphicsConfig {
    GraphicsConfig {
        room: g.room,
        floor: g.floor,
        table: g.table,
        shader: g.shader,
        lights: g.lights,
        max_lights: g.max_lights,
        physical_based_rendering: g.physical_based_rendering,
        ..GraphicsConfig::default()
    }
}

#[derive(Resource)]
struct Setup {
    job: Job,
    target: bevy::camera::RenderTarget,
}

fn render_one(id: &str, index: &Path, png: &Path) -> i32 {
    let spec = match read_index(index) {
        Ok(specs) => match specs.into_iter().find(|s| s.id == id) {
            Some(s) => s,
            None => {
                eprintln!("look_parity: no screen {id:?} in the index");
                return 2;
            }
        },
        Err(m) => {
            eprintln!("look_parity: {m}");
            return 2;
        }
    };
    let job = match job_for(&spec) {
        Ok(j) => j,
        Err(m) => {
            eprintln!("look_parity: {id}: {m}");
            return 2;
        }
    };
    let mut settings = GuiSettings::default();
    if let Job::Scene { graphics, .. } = &job {
        settings.graphics = gui_graphics(graphics);
    }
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
        .insert_resource(settings);
    let handle = {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        target_image(&mut images, SCREEN_SIZE.0, SCREEN_SIZE.1)
    };
    app.add_plugins(ScreenshotPlugin {
        path: png.to_path_buf(),
        target: Some(handle.clone()),
    });
    app.insert_resource(Setup {
        job,
        target: render_target(&handle),
    })
    .add_systems(Startup, setup);
    let exit = app.run();
    i32::from(!matches!(exit, AppExit::Success))
}

fn setup(world: &mut World) {
    let setup = world.remove_resource::<Setup>().expect("setup");
    let gui_settings = world.resource::<GuiSettings>().clone();
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");
    match setup.job {
        Job::Scene {
            game,
            table: table_name,
            seed,
            graphics,
            camera,
        } => {
            let mut settings = pooltool::config::Settings::default();
            settings.graphics.table = graphics.table;
            settings.graphics.physical_based_rendering = graphics.physical_based_rendering;
            let table = Table::from_table_specs(&prebuilt_specs(table_name)).expect("table");
            let (w, l) = (table.w().unwrap(), table.l().unwrap());
            // The oracle seeds numpy before `get_rack`.
            random::seed(seed);
            pooltool::compat::py_random::seed(i128::from(seed));
            let balls = get_rack(game, &table, None, None, 1e-3).expect("rack");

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
            let parent = table_render.get_node("table").unwrap().entity().unwrap();
            spawn_rig(&mut world.commands(), parent, &camera, Some(setup.target));
            world.flush();
            // the renders must outlive the setup system
            world.insert_resource(Keep(table_render));
        }
        Job::Carom {
            style,
            cloth,
            camera,
            camera_height,
        } => {
            let carom = load_carom_table(world, style, cloth).expect("carom table");
            carom.model.reparent_to(world, scene);
            carom.model.set_name(world, "table");
            carom.set_lamp_visible(world, lamp_visible(camera_height, CAROM_LIGHTS_HEIGHT));
            let table: NodePath = carom.model;
            let mut environment = Environment::new(&gui_settings.graphics);
            environment
                .init(
                    world,
                    TableDims {
                        w: CAROM_W,
                        l: CAROM_L,
                        height: CAROM_HEIGHT,
                        lights_height: CAROM_LIGHTS_HEIGHT,
                    },
                    &gui_settings.graphics,
                )
                .expect("room and floor");
            world.insert_resource(environment);
            let parent = table.entity().expect("table node");
            spawn_rig(&mut world.commands(), parent, &camera, Some(setup.target));
            world.flush();
        }
    }
}

#[derive(Resource)]
struct Keep(#[allow(dead_code)] TableRender);

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(m) => {
            eprintln!("look_parity: {m}");
            std::process::exit(2);
        }
    };
    let code = match (&args.render, &args.png) {
        (Some(id), Some(png)) => render_one(id, &args.index, png),
        (Some(_), None) => {
            eprintln!("look_parity: --render needs --png");
            2
        }
        _ => driver(args),
    };
    std::process::exit(code);
}
