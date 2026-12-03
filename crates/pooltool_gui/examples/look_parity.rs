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
//! 3D-1 to 3D-9 and C-1 to C-12 are built from the parts (table, balls, room, one
//! camera) into an offscreen image. M-*, H-*, O-*, V-1 and S-1 are the real game and
//! the real viewer of G16 in an on-screen window of 1400x875, driven by a script of
//! steps per screen (the module `game` below, the steps of the oracle's index) and
//! captured from the window.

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
    CameraSpec, GraphicsSpec, OracleShot, Outcome, SCREEN_SIZE, SceneBallSpec, SceneSpec,
    ScreenKind, ScreenResult, ScreenSpec, compare, diff_image, read_rgb, render_report,
    side_by_side,
};
use pooltool_gui::screenshot::{ScreenshotPlugin, render_target, target_image};
use pooltool_gui::settings::{GraphicsConfig, Settings as GuiSettings};
use pooltool_gui::simplepbr::{ShadowSettings, SimplePbrPlugin, SimplePbrSettings};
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

/// The oracle's system of an index entry (`scene.balls`), `None` when there is none.
fn scene_spec(v: &Value) -> Option<SceneSpec> {
    let balls = v["balls"].as_object()?;
    let mut out = SceneSpec::default();
    for (id, b) in balls {
        let rows = b["rvw"].as_array()?;
        let mut rvw = [[0.0f64; 3]; 3];
        for (r, row) in rvw.iter_mut().zip(rows) {
            for (c, x) in r.iter_mut().zip(row.as_array()?) {
                *c = x.as_f64()?;
            }
        }
        let quat = |v: &Value| -> Option<[f64; 4]> {
            let a = v.as_array()?;
            let mut q = [0.0f64; 4];
            if a.len() != 4 {
                return None;
            }
            for (o, x) in q.iter_mut().zip(a) {
                *o = x.as_f64()?;
            }
            Some(q)
        };
        out.balls.push(SceneBallSpec {
            id: id.clone(),
            rvw,
            s: b["s"].as_i64()?,
            radius: b["R"].as_f64()?,
            ballset: b["ballset"].as_str().map(str::to_string),
            orientation_pos: quat(&b["initial_orientation"]["pos"])?,
            orientation_sphere: quat(&b["initial_orientation"]["sphere"])?,
        });
    }
    Some(out)
}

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
                shadows: flag("shadows"),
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
        let scene = scene_spec(&s["scene"]);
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
            scene,
            mode: text_of(&s["mode"]),
            shots: s["shots"]
                .as_array()
                .map(|shots| {
                    shots
                        .iter()
                        .filter_map(|x| {
                            Some(OracleShot {
                                target: x["target"].as_str()?.to_string(),
                                v0: x["V0"].as_f64()?,
                                cue: ["phi", "theta", "a", "b", "V0"]
                                    .iter()
                                    .map(|k| x["cue"][*k].as_f64())
                                    .collect::<Option<Vec<f64>>>()
                                    .and_then(|v| <[f64; 5]>::try_from(v).ok()),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            // what the game had before it played shots, when the entry has shots
            rack: scene_spec(&s["scene_before_shots"]),
        });
    }
    // The game screens start from the rack the oracle's game had: the `scene` of H-1
    // (aim mode right after `Start Game`, nothing played yet).
    let rack = out
        .iter()
        .find(|s| s.id == "H-1")
        .and_then(|s| s.scene.clone());
    for s in out.iter_mut().filter(|s| s.kind() == ScreenKind::NeedsGame) {
        if s.rack.is_none() {
            s.rack = rack.clone();
        }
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
    let port_file = format!("{}.png", spec.id);
    let deviation = spec.documented_deviation();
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
    let deviation_outcome =
        |metrics: String| deviation.map(|why| Outcome::Deviation(format!("{why}{metrics}")));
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
            result.outcome = deviation_outcome(format!(
                " (for the record: mean {:.3}, p99 {}, worst tile {:.3})",
                m.mean_abs_diff, m.p99_max_channel_diff, m.worst_tile_mean
            ))
            .unwrap_or_else(|| match spec.documented_residual(&m) {
                Some(why) => Outcome::Residual(m, why.to_string()),
                None => Outcome::Measured(m),
            });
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
        Outcome::Deviation(_) | Outcome::Residual(..) => false,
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
        /// The oracle's system: the balls photographed, with their numbers.
        scene: Option<SceneSpec>,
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
                scene: spec.scene.clone(),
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
        shadows: g.shadows,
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
    if spec.kind() == ScreenKind::NeedsGame {
        return game::render_game(&spec, png);
    }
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
        .insert_resource(ShadowSettings {
            enable_shadows: settings.graphics.shadows,
            ..ShadowSettings::default()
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
            scene: oracle_scene,
        } => {
            let mut settings = pooltool::config::Settings::default();
            settings.graphics.table = graphics.table;
            settings.graphics.physical_based_rendering = graphics.physical_based_rendering;
            let table = Table::from_table_specs(&prebuilt_specs(table_name)).expect("table");
            let (w, l) = (table.w().unwrap(), table.l().unwrap());
            // The oracle seeds numpy before `get_rack`.
            random::seed(seed);
            pooltool::compat::py_random::seed(i128::from(seed));
            let mut balls = get_rack(game, &table, None, None, 1e-3).expect("rack");
            if let Some(scene) = &oracle_scene {
                apply_oracle_scene(balls.values_mut().collect(), scene)
                    .expect("the oracle's scene");
            }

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

/// Puts the balls of the oracle's screenshot into the port's rack: the same numbered
/// ball at the same place with the same orientation and ballset. The port's rack
/// (sorted order, D7) and Python's (string hashing) differ in which number sits where,
/// so without this the comparison measures the rack, not the rendering.
fn apply_oracle_scene(
    mut balls: Vec<&mut pooltool::objects::ball::datatypes::Ball>,
    scene: &SceneSpec,
) -> Result<(), String> {
    use pooltool::objects::ball::datatypes::BallOrientation;
    use pooltool::objects::ball::sets::BallSet;
    if balls.len() != scene.balls.len() {
        return Err(format!(
            "the rack has {} balls, the oracle's scene {}",
            balls.len(),
            scene.balls.len()
        ));
    }
    for spec in &scene.balls {
        let ball = balls
            .iter_mut()
            .find(|b| b.id == spec.id)
            .ok_or_else(|| format!("no ball {:?} in the rack", spec.id))?;
        if (ball.params.R - spec.radius).abs() > 1e-12 {
            return Err(format!("ball {}: radius differs", spec.id));
        }
        ball.state.rvw = spec.rvw;
        ball.state.s = spec.s as _;
        ball.initial_orientation = BallOrientation {
            pos: spec.orientation_pos,
            sphere: spec.orientation_sphere,
        };
        if let Some(name) = &spec.ballset {
            ball.ballset = Some(BallSet::new(name).map_err(|e| e.to_string())?);
        }
    }
    Ok(())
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

// ---------------------------------------------------------------------------
// the game screens: M-*, H-*, O-*, V-1, S-1
// ---------------------------------------------------------------------------

/// The real game (or the real viewer) of G16 in a window of 1400x875, driven by the
/// steps the oracle took (`oracle/gen_screenshots.py`, `run_game` and `run_viewer`),
/// and captured from the window.
///
/// Differences from the oracle that cannot be removed, each listed in the report
/// of the tool:
///
/// * The oracle renders offscreen with a clock of `MNonRealTime` at 1/60 s and no
///   mouse. Here the clock is fixed the same way for the steps ("3 frames" are three
///   frames of 1/60 s) and then nearly stopped (1e-6 s per frame) while the
///   pipelines compile and the capture is taken, so animations stay where the steps
///   put them. A mouse cursor that rests over the window can still highlight a
///   button.
/// * A window that does not have the focus makes the game enter purgatory
///   (`window_task`); the driver keeps `Global.win.foreground` set.
mod game {
    use std::path::{Path, PathBuf};

    use bevy::prelude::*;
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
    use bevy::winit::WinitSettings;
    use pooltool::compat::py_random;
    use pooltool::config::settings;
    use pooltool::ptmath::compat::random;
    use pooltool::ruleset::datatypes::BallInHandOptions;
    use pooltool::system::System;
    use pooltool_gui::action::Action;
    use pooltool_gui::animate::{
        DEFAULT_TITLE, Game, ShotViewer, ShowBaseConfig, build_app, start_game, with_game,
    };
    use pooltool_gui::camera::{Camera as PandaCamera, camera_states};
    use pooltool_gui::menu::_datatypes::MenuElement;
    use pooltool_gui::menu::MenuRegistry;
    use pooltool_gui::modes::calculate::{OVERLAY_TITLE, SIMULATION_TASK};
    use pooltool_gui::modes::datatypes::{Mode, ModeArgs, Overlay, change_mode, current_mode};
    use pooltool_gui::panda::Ctx;
    use pooltool_gui::panda::clock::ClockMode;
    use pooltool_gui::panda::messenger;
    use pooltool_gui::scene::SceneController;
    use pooltool_gui::tasks;

    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, SystemTime};

    use pooltool_gui::animate::with_multisystem;

    use super::{OracleShot, SceneSpec, ScreenSpec, apply_oracle_scene};

    /// The frame of the steps: 1/60 s (the oracle's `CLOCK_DT`).
    const STEP_DT: f64 = 1.0 / 60.0;
    /// While the capture waits, the clock hardly moves.
    const FROZEN_DT: f64 = 1e-6;
    /// Wall-clock seconds before the first step (the window, the fonts, the menus).
    const WARM_UP_SECONDS: f32 = 3.0;
    /// Wall-clock seconds the frozen scene is given to compile its pipelines.
    const FREEZE_SECONDS: f32 = 6.0;
    /// Frames of the frozen scene before the capture.
    const FREEZE_FRAMES: u32 = 60;
    /// The script gives up after this long.
    const GIVE_UP_SECONDS: f32 = 240.0;
    /// `V0` and the like are chosen like the oracle's `take_shot`.
    const SEED: u32 = 7;

    #[derive(Clone, Copy)]
    enum Op {
        /// This many frames with the tasks running (`ctx.settle(n)`).
        Settle(u32),
        Do(fn(&mut Ctx)),
        /// Frames until the condition holds (at most `WAIT_LIMIT`).
        WaitUntil(fn(&mut Ctx) -> bool),
        /// Freeze the clock, let the pipelines compile, capture, exit.
        Capture,
    }

    const WAIT_LIMIT: u32 = 6000;

    #[derive(Clone, Copy, PartialEq)]
    enum Subject {
        Game,
        Viewer,
    }

    enum State {
        WarmUp,
        Running,
        Settling(u32),
        Waiting(fn(&mut Ctx) -> bool, u32),
        Freezing { since: f32, frames: u32 },
        Requested,
    }

    #[derive(Resource)]
    struct Drive {
        ops: Vec<Op>,
        next: usize,
        state: State,
        frames: u32,
        png: PathBuf,
    }

    #[derive(Resource)]
    struct ViewerRequest(u32);

    /// The rack the oracle's game started with (`ScreenSpec::rack`), for [`install_rack`].
    static RACK: OnceLock<SceneSpec> = OnceLock::new();
    /// The system the oracle's game held at the screen (`ScreenSpec::scene`), for
    /// [`patch_system`].
    static SYSTEM_AT_SCREEN: OnceLock<SceneSpec> = OnceLock::new();
    /// The shots the oracle took (`ScreenSpec::shots`), for [`prepare_first_shot`] and
    /// [`prepare_second_shot`].
    static SHOTS: OnceLock<Vec<OracleShot>> = OnceLock::new();
    /// Which shot the game log's clock is pinned for (0: not pinned), see [`pin_log_clock`].
    static LOG_CLOCK: AtomicU32 = AtomicU32::new(0);
    /// The oracle's log clock: `Timer.time_elapsed` is replaced there by a counter that
    /// answers 13 s, 26 s, ... for its first, second, ... call.
    const LOG_CLOCK_STEP_SECONDS: f64 = 13.0;

    // ------------------------------------------------------------------ steps

    fn seed_all(_ctx: &mut Ctx) {
        random::seed(SEED);
        py_random::seed(i128::from(SEED));
    }

    /// `Game._create_system()` and then the oracle's rack in place of the port's own:
    /// the same numbered ball at the same place with the same orientation. The port racks
    /// in sorted order (D7), Python's order depends on string hashing, so without this the
    /// comparison measures the rack. `Game._enter_game` finds the game and the system and
    /// does not make a new one.
    fn install_rack(ctx: &mut Ctx) {
        Game::create_system(ctx).expect("Game._create_system");
        let Some(rack) = RACK.get() else {
            return;
        };
        with_multisystem(ctx, |multisystem| {
            let system = multisystem.active_mut().expect("the active system");
            apply_oracle_scene(system.balls.values_mut().collect(), rack)
                .expect("the oracle's rack");
        });
    }

    /// The balls of the scene as the oracle's game held them when it took the screen,
    /// after the aim mode started (the scene's own copy of the balls, which the modes
    /// read; in Python it is the system's ball itself): the nodes of the balls stay where
    /// `Game._enter_game` put them, only the balls' state changes. The oracle's calculate mode (O-1) left a
    /// simulation running on the active system, which finished in its thread: from then on
    /// the cue ball of the system is at its resting place after the shot while the
    /// nodes show it at the start. Ball in hand (O-7) picks the ball closest to the
    /// fixation by the state, so it picks another ball than the port's untouched one.
    fn patch_system(ctx: &mut Ctx) {
        let Some(scene) = SYSTEM_AT_SCREEN.get() else {
            return;
        };
        let _ = ctx.slot_scope::<SceneController, _>(|_, controller| {
            let balls = controller
                .system_mut()
                .balls
                .values_mut()
                .map(|render| render.ball_mut())
                .collect();
            apply_oracle_scene(balls, scene).expect("the oracle's system at the screen");
        });
    }

    fn enter_game(ctx: &mut Ctx) {
        Game::enter_game(ctx).expect("Game._enter_game");
    }

    /// The oracle's log shows `(00:00:13)` and `(00:00:26)`: it replaces the wall clock of
    /// `Timer.time_elapsed` by a counter (`tick_game_log_clock`). The port's `Log` reads
    /// the real time, so from the first shot on the driver sets the start of the log's timer
    /// every frame to half a second before the stamp the next message is to carry
    /// (13.5 s before now for the first shot, 26.5 s for the second): whatever the frame
    /// time within a window of half a second, the message gets the second the oracle gave it.
    fn pin_log_clock() {
        let shot = LOG_CLOCK.load(Ordering::Relaxed);
        if shot == 0 {
            return;
        }
        let ago = LOG_CLOCK_STEP_SECONDS * f64::from(shot) + 0.5;
        let start = SystemTime::now() - Duration::from_secs_f64(ago);
        with_game(|game| {
            if let Some(game) = game {
                game.base_mut().log.timer.timer_start = start;
            }
        });
    }

    /// With `LOOK_PARITY_DEBUG` set: what the game knows after a shot (log, pocketed
    /// balls, the cue of the aim mode).
    fn debug_report(ctx: &mut Ctx) {
        if std::env::var_os("LOOK_PARITY_DEBUG").is_none() {
            return;
        }
        with_game(|game| {
            if let Some(game) = game {
                let log: Vec<String> = game
                    .base()
                    .log
                    .msgs
                    .iter()
                    .map(|m| format!("({}) {}", m.elapsed, m.msg))
                    .collect();
                eprintln!("look_parity debug: log {log:?}");
            }
        });
        let _ = ctx.slot_scope::<SceneController, _>(|_, scene| {
            let system = scene.multisystem.active().expect("active system");
            let potted: Vec<&String> = system
                .balls
                .iter()
                .filter(|(_, b)| b.state.s == pooltool::constants::POCKETED)
                .map(|(id, _)| id)
                .collect();
            let cue = &system.cue;
            eprintln!(
                "look_parity debug: pocketed {potted:?}, cue V0 {} phi {} theta {} a {} b {}",
                cue.V0, cue.phi, cue.theta, cue.a, cue.b
            );
        });
    }

    fn log_clock_for_first_shot(_ctx: &mut Ctx) {
        LOG_CLOCK.store(1, Ordering::Relaxed);
    }

    fn log_clock_for_second_shot(_ctx: &mut Ctx) {
        LOG_CLOCK.store(2, Ordering::Relaxed);
    }

    fn show_settings(ctx: &mut Ctx) {
        MenuRegistry::show_menu(ctx, "settings").expect("settings menu");
    }

    fn show_game_setup(ctx: &mut Ctx) {
        MenuRegistry::show_menu(ctx, "game_setup").expect("game setup menu");
    }

    /// `menu._display_button_info(description of the first element, mouse on its info
    /// button)`.
    fn settings_tooltip(ctx: &mut Ctx) {
        let world = ctx.world();
        let render2d = world.resource::<pooltool_gui::globals::Global>().render2d;
        let menu = MenuRegistry::get_current_menu(world).expect("a menu on show");
        let elements = menu.base().elements.elements.clone();
        let hover = menu.base().hover();
        let (info, description) = elements
            .iter()
            .find_map(|e| match e {
                MenuElement::Button(b) => b.info_button.map(|i| (i, b.description.clone())),
                MenuElement::Dropdown(b) => b.info_button.map(|i| (i, b.description.clone())),
                MenuElement::Checkbox(b) => b.info_button.map(|i| (i, b.description.clone())),
                MenuElement::Input(b) => b.info_button.map(|i| (i, b.description.clone())),
                _ => None,
            })
            .expect("an element with an info button");
        let pos = render2d.get_relative_point(world, info.0, Vec3::ZERO);
        hover.display_button_info(world, &description, Vec2::new(pos.x, pos.z));
    }

    /// The first `MenuDropdown` (the game type) opens its popup, what a click does.
    fn open_game_type_dropdown(ctx: &mut Ctx) {
        let world = ctx.world();
        let menu = MenuRegistry::get_current_menu(world).expect("a menu on show");
        let dropdown = menu
            .base()
            .elements
            .elements
            .iter()
            .find_map(|e| match e {
                MenuElement::Dropdown(d) => Some(d.clone()),
                _ => None,
            })
            .expect("a dropdown");
        dropdown.dropdown.show_popup_menu(world);
    }

    fn toggle_help(ctx: &mut Ctx) {
        messenger::send(ctx, "toggle-help", &[]);
    }

    fn ball_in_hand_anywhere(_ctx: &mut Ctx) {
        with_game(|game| {
            game.expect("a game")
                .base_mut()
                .shot_constraints
                .ball_in_hand = BallInHandOptions::ANYWHERE;
        });
    }

    fn go_calculate(ctx: &mut Ctx) {
        change_mode(ctx, Mode::calculate, ModeArgs::none(), ModeArgs::none());
        // `shot_sim_overlay.show()` by hand, and the simulation and the view task of the
        // mode out of the way, as the oracle removes `run_simulation`: the mode would
        // go on to the shot mode in the next frame.
        tasks::remove(ctx, SIMULATION_TASK);
        tasks::remove(ctx, "calculate_view_task");
        let mut overlay = Overlay::new(ctx, OVERLAY_TITLE, [0.0, 0.0, 0.0, 0.4], [0.0, 0.0, -0.2]);
        overlay.show(ctx);
        // keep it alive: the overlay lives in the world, the value is not needed
        std::mem::forget(overlay);
    }

    fn go_purgatory(ctx: &mut Ctx) {
        change_mode(ctx, Mode::purgatory, ModeArgs::none(), ModeArgs::none());
    }

    /// `cam.states[save_1/2/5] = camera_states[...]`.
    fn fill_camera_slots(ctx: &mut Ctx) {
        for (slot, name) in [(1, "7_foot_overhead"), (2, "7_foot_offcenter"), (5, "rack")] {
            let state = camera_states()[name];
            ctx.slot_scope::<PandaCamera, _>(|_, cam| {
                cam.states.insert(format!("save_{slot}"), state);
            })
            .expect("the camera");
        }
    }

    fn go_cam_save(ctx: &mut Ctx) {
        fill_camera_slots(ctx);
        change_mode(ctx, Mode::cam_save, ModeArgs::none(), ModeArgs::none());
    }

    fn go_cam_load(ctx: &mut Ctx) {
        fill_camera_slots(ctx);
        change_mode(ctx, Mode::cam_load, ModeArgs::none(), ModeArgs::none());
    }

    fn go_call_shot(ctx: &mut Ctx) {
        with_game(|game| game.expect("a game").base_mut().shot_constraints.call_shot = true);
        change_mode(ctx, Mode::call_shot, ModeArgs::none(), ModeArgs::none());
    }

    fn go_ball_in_hand(ctx: &mut Ctx) {
        change_mode(ctx, Mode::ball_in_hand, ModeArgs::none(), ModeArgs::none());
    }

    fn go_stroke(ctx: &mut Ctx) {
        with_game(|game| game.expect("a game").base_mut().shot_constraints.call_shot = true);
        change_mode(ctx, Mode::stroke, ModeArgs::none(), ModeArgs::none());
        let keymap = pooltool_gui::modes::datatypes::get_keymap(ctx);
        keymap.set(Action::stroke, true);
    }

    /// The viewer: `playback.pause(); playback.seek(t)`.
    fn pause_and_seek_0(ctx: &mut Ctx) {
        pause_and_seek(ctx, 0.0);
    }

    fn pause_and_seek_half(ctx: &mut Ctx) {
        pause_and_seek(ctx, 0.5);
    }

    fn pause_and_seek(ctx: &mut Ctx, t: f64) {
        let now = ctx.clock().frame_time();
        ctx.slot_scope::<SceneController, _>(|_, scene| {
            let playback = scene.playback.as_mut().expect("a playback");
            playback.pause();
            playback.seek(now, t);
        })
        .expect("the scene");
    }

    /// The first `(target, V0)` whose trial shot on a copy pockets an object ball and
    /// not the cue ball, as the oracle's `choose_shot`; the camera is turned towards
    /// the target and `cue.V0` set, like the oracle's `take_shot`.
    fn prepare_shot(ctx: &mut Ctx, targets: &[&str], speeds: &[f64], recorded: bool) {
        use pooltool::objects::cue::datatypes::CueState;
        let aim_at = |active: &System, target: &str| -> f64 {
            let cb = active.balls[&active.cue.cue_ball_id].xyz();
            let tb = active.balls[target].xyz();
            (tb[1] - cb[1]).atan2(tb[0] - cb[0]).to_degrees()
        };
        let active = ctx
            .slot_scope::<SceneController, _>(|_, scene| {
                scene
                    .multisystem
                    .active()
                    .expect("active system")
                    .copy()
                    .expect("copy")
            })
            .expect("the scene");
        let mut choice = None;
        if recorded {
            // the oracle's own choice: no search, the shot is played as it was
            choice = Some((aim_at(&active, targets[0]), speeds[0]));
        }
        'search: for target in targets {
            if choice.is_some() {
                break;
            }
            let Some(ball) = active.balls.get(*target) else {
                continue;
            };
            if ball.state.s == pooltool::constants::POCKETED {
                continue;
            }
            for v0 in speeds {
                let mut trial = active.copy().expect("copy");
                let phi = aim_at(&active, target).rem_euclid(360.0);
                trial.cue.set_state(CueState {
                    phi: Some(phi),
                    V0: Some(*v0),
                    ..Default::default()
                });
                pooltool::evolution::event_based::simulate::simulate_in_place(
                    &mut trial,
                    &Default::default(),
                )
                .expect("simulate");
                let potted =
                    pooltool::ruleset::utils::get_pocketed_ball_ids_during_shot(&trial, None)
                        .expect("pocketed");
                if !potted.is_empty() && !potted.iter().any(|b| b == "cue") {
                    choice = Some((aim_at(&active, target), *v0));
                    break 'search;
                }
            }
        }
        let (phi, v0) = choice.expect("no shot pockets a ball");
        ctx.slot_scope::<PandaCamera, _>(|ctx, cam| {
            cam.rotate(ctx.world(), Some(phi), None).expect("rotate");
        })
        .expect("the camera");
        ctx.slot_scope::<SceneController, _>(|_, scene| {
            scene
                .multisystem
                .active_mut()
                .expect("active")
                .cue
                .set_state(CueState {
                    V0: Some(v0),
                    ..Default::default()
                });
        })
        .expect("the scene");
    }

    /// The `index`-th shot of the oracle when the index names it, else the oracle's own
    /// search over the candidates.
    fn prepare_nth_shot(ctx: &mut Ctx, index: usize, targets: &[&str], speeds: &[f64]) {
        match SHOTS.get().and_then(|shots| shots.get(index)) {
            Some(shot) => {
                if std::env::var_os("LOOK_PARITY_DEBUG").is_some() {
                    eprintln!("look_parity debug: the oracle struck with {:?}", shot.cue);
                }
                prepare_shot(ctx, &[shot.target.as_str()], &[shot.v0], true)
            }
            None => prepare_shot(ctx, targets, speeds, false),
        }
    }

    fn prepare_first_shot(ctx: &mut Ctx) {
        prepare_nth_shot(ctx, 0, &["1"], &[6.0, 4.0, 8.0]);
    }

    fn prepare_second_shot(ctx: &mut Ctx) {
        prepare_nth_shot(
            ctx,
            1,
            &["2", "3", "5", "6", "7", "8", "9"],
            &[2.0, 3.0, 4.0],
        );
    }

    /// `modes[aim].keymap[exec_shot] = True`.
    /// The cue as the oracle had it when it pressed the key (`phi`, `theta`, `a`, `b`),
    /// put into the system's cue and the cue's nodes (the aim mode reads the nodes: `set_
    /// object_state_as_render_state` in the frame of the key). The cue's elevation is the
    /// one the cue avoidance found (`cue_avoid.min_theta`, from the collision solids of the
    /// cue against the table and the balls), which differs from the port's by up to 0.1
    /// degree at the cushion; a shot that pockets a ball with the oracle's value need not
    /// with another, so the shot is played with the oracle's.
    fn pin_cue(ctx: &mut Ctx, index: usize) {
        use pooltool::objects::cue::datatypes::CueState;
        let Some(c) = SHOTS.get().and_then(|s| s.get(index)).and_then(|s| s.cue) else {
            return;
        };
        let _ = ctx.slot_scope::<SceneController, _>(|ctx, scene| {
            let active = scene.multisystem.active_mut().expect("active system");
            active.cue.set_state(CueState {
                phi: Some(c[0]),
                theta: Some(c[1]),
                a: Some(c[2]),
                b: Some(c[3]),
                ..Default::default()
            });
            let cue = active.cue.clone();
            scene.system_mut().cue.set_cue(&cue);
            scene
                .system()
                .cue
                .set_render_state_as_object_state(ctx.world())
                .expect("the cue's nodes");
        });
    }

    fn pin_first_cue(ctx: &mut Ctx) {
        pin_cue(ctx, 0);
    }

    fn pin_second_cue(ctx: &mut Ctx) {
        pin_cue(ctx, 1);
    }

    fn press_exec_shot(ctx: &mut Ctx) {
        if std::env::var_os("LOOK_PARITY_DEBUG").is_some() {
            let _ = ctx.slot_scope::<SceneController, _>(|_, scene| {
                let cue = &scene.multisystem.active().expect("active").cue;
                eprintln!(
                    "look_parity debug: strike with phi {} theta {} a {} b {} V0 {}",
                    cue.phi, cue.theta, cue.a, cue.b, cue.V0
                );
            });
        }
        let keymap = pooltool_gui::modes::datatypes::get_keymap(ctx);
        keymap.set(Action::exec_shot, true);
    }

    fn in_shot_mode(ctx: &mut Ctx) -> bool {
        current_mode(ctx) == Some(Mode::shot)
    }

    /// `modes[shot].keymap[aim] = True` (key `a`).
    fn press_aim(ctx: &mut Ctx) {
        let keymap = pooltool_gui::modes::datatypes::get_keymap(ctx);
        keymap.set(Action::aim, true);
    }

    fn in_aim_mode(ctx: &mut Ctx) -> bool {
        current_mode(ctx) == Some(Mode::aim)
    }

    /// `shot_info.game_over = True, winner = Player 1`, score 3 : 1, `change_mode(game_over)`.
    fn go_game_over(ctx: &mut Ctx) {
        with_game(|game| {
            let base = game.expect("a game").base_mut();
            let winner = base.players[0].clone();
            if let Some(info) = base.shot_info.as_mut() {
                info.game_over = true;
                info.winner = Some(winner);
            }
            let (a, b) = (base.players[0].name.clone(), base.players[1].name.clone());
            base.score = pooltool::compat::python::Counter::from_pairs([(a, 3), (b, 1)]);
        });
        change_mode(ctx, Mode::game_over, ModeArgs::none(), ModeArgs::none());
    }

    // ------------------------------------------------------------ the scripts

    /// How many frames with the tasks running the oracle's game had behind it at each
    /// screen, counted from the aim mode (`ctx.settle` steps the tasks, `render_only` does
    /// not): the text "BALL IN HAND" pulses with `task.time` of its task
    /// (`BallInHand.animate_glow`, one cycle a second), so the phase is part of the picture.
    /// H-1 5; H-2 5+3; H-4 5+5+8; then 2 more after H-4; the overlays O-1 to O-4 are
    /// rendered without tasks and left by `back_to_aim` (2 frames) each; O-6, O-7: 3 frames
    /// and 2 back; O-8: 2 frames.
    fn oracle_task_frames(id: &str) -> u32 {
        match id {
            "H-1" => 5,
            "H-2" => 8,
            "H-4" => 18,
            "O-1" => 20,
            "O-2" => 22,
            "O-3" => 24,
            "O-4" => 26,
            "O-6" => 31,
            "O-7" => 36,
            "O-8" => 40,
            _ => 5,
        }
    }

    /// Frames to run after the aim mode's own 5 so that `task.time` of the glow is the
    /// oracle's.
    fn glow(frames_in_all: u32) -> u32 {
        frames_in_all - 5
    }

    /// [`glow`] for an overlay screen, less the frames the script runs in the mode
    /// itself.
    fn glow_before(id: &str) -> u32 {
        let after = match id {
            "O-6" | "O-7" => 3,
            _ => 2,
        };
        oracle_task_frames(id) - 5 - after
    }

    fn script(id: &str) -> Result<(Subject, Vec<Op>), String> {
        use Op::*;
        let aim = || {
            vec![
                Settle(3),
                Do(seed_all),
                Do(install_rack),
                Do(enter_game),
                Settle(5),
                Do(patch_system),
            ]
        };
        let take_shot = |prepare: fn(&mut Ctx), pin: fn(&mut Ctx)| {
            vec![
                Settle(3),
                Do(prepare),
                Settle(3),
                Do(pin),
                Do(press_exec_shot),
                WaitUntil(in_shot_mode),
                Settle(2),
                Do(press_aim),
                WaitUntil(in_aim_mode),
                Settle(2),
            ]
        };
        let two_shots = || {
            let mut v = vec![Do(log_clock_for_first_shot)];
            v.extend(take_shot(prepare_first_shot, pin_first_cue));
            v.push(Do(debug_report));
            v.push(Do(log_clock_for_second_shot));
            v.extend(take_shot(prepare_second_shot, pin_second_cue));
            v.push(Do(debug_report));
            // the log fades last 0.6 s: 40 frames of 1/60 s finish them
            v.extend([Settle(40), Settle(2)]);
            v
        };
        let with = |mut v: Vec<Op>, rest: &[Op]| {
            v.extend_from_slice(rest);
            v.push(Capture);
            v
        };
        let ops = match id {
            "M-1" => vec![Settle(3), Capture],
            "M-3" => vec![Settle(3), Do(show_settings), Settle(3), Capture],
            "M-4" => vec![
                Settle(3),
                Do(show_settings),
                Settle(3),
                Do(settings_tooltip),
                Settle(3),
                Capture,
            ],
            "M-2" => vec![Settle(3), Do(show_game_setup), Settle(3), Capture],
            "M-5" => vec![
                Settle(3),
                Do(show_game_setup),
                Settle(3),
                Do(open_game_type_dropdown),
                Settle(3),
                Capture,
            ],
            "O-9" => vec![
                Settle(3),
                Do(seed_all),
                Do(install_rack),
                Do(enter_game),
                Capture,
            ],
            "H-1" => with(aim(), &[]),
            "H-2" => with(aim(), &[Do(toggle_help), Settle(3)]),
            "H-4" => with(aim(), &[Do(ball_in_hand_anywhere), Settle(glow(18))]),
            "H-3" => with(aim(), &two_shots()),
            "O-5" => with(
                aim(),
                &[&two_shots()[..], &[Do(go_game_over), Settle(3)]].concat(),
            ),
            "O-1" => with(
                aim(),
                &[Settle(glow_before("O-1")), Do(go_calculate), Settle(2)],
            ),
            "O-2" => with(
                aim(),
                &[Settle(glow_before("O-2")), Do(go_purgatory), Settle(2)],
            ),
            "O-3" => with(
                aim(),
                &[Settle(glow_before("O-3")), Do(go_cam_save), Settle(2)],
            ),
            "O-4" => with(
                aim(),
                &[Settle(glow_before("O-4")), Do(go_cam_load), Settle(2)],
            ),
            "O-6" => with(
                aim(),
                &[Settle(glow_before("O-6")), Do(go_call_shot), Settle(3)],
            ),
            "O-7" => with(
                aim(),
                &[Settle(glow_before("O-7")), Do(go_ball_in_hand), Settle(3)],
            ),
            "O-8" => with(
                aim(),
                &[Settle(glow_before("O-8")), Do(go_stroke), Settle(2)],
            ),
            "V-1" => {
                return Ok((
                    Subject::Viewer,
                    vec![Do(pause_and_seek_0), Settle(3), Capture],
                ));
            }
            "S-1" => {
                return Ok((
                    Subject::Viewer,
                    vec![Do(pause_and_seek_half), Settle(3), Capture],
                ));
            }
            other => return Err(format!("no steps for {other} yet")),
        };
        Ok((Subject::Game, ops))
    }

    // ----------------------------------------------------------------- driver

    fn drive(world: &mut World) {
        let Some(mut d) = world.remove_resource::<Drive>() else {
            return;
        };
        d.frames += 1;
        let now = world.resource::<Time<Real>>().elapsed_secs();
        pin_log_clock();
        {
            let mut ctx = Ctx::new(world);
            // a window without the focus would send the game to purgatory
            ctx.global().win.foreground = true;
        }
        if now > GIVE_UP_SECONDS {
            error!("look_parity: the script did not finish; no capture");
            world.write_message(AppExit::error());
            world.insert_resource(d);
            return;
        }
        loop {
            match &mut d.state {
                State::WarmUp => {
                    if d.frames == 1 {
                        let mut ctx = Ctx::new(world);
                        let mut clock = ctx.clock();
                        clock.set_mode(ClockMode::NonRealTime);
                        clock.set_dt(STEP_DT);
                    }
                    if now >= WARM_UP_SECONDS && d.frames >= 30 {
                        d.state = State::Running;
                        continue;
                    }
                }
                State::Running => {
                    let Some(op) = d.ops.get(d.next).copied() else {
                        d.state = State::Requested;
                        continue;
                    };
                    d.next += 1;
                    match op {
                        Op::Settle(n) => {
                            d.state = State::Settling(n);
                            continue;
                        }
                        Op::Do(f) => {
                            f(&mut Ctx::new(world));
                            continue;
                        }
                        Op::WaitUntil(f) => {
                            d.state = State::Waiting(f, 0);
                            continue;
                        }
                        Op::Capture => {
                            if std::env::var_os("LOOK_PARITY_DEBUG").is_some() {
                                let mut q = world.query::<(
                                    &Camera,
                                    Option<&Name>,
                                    Option<&Msaa>,
                                    Has<bevy::camera::Hdr>,
                                    Option<&bevy::camera::RenderTarget>,
                                )>();
                                for (c, n, m, hdr, t) in q.iter(world) {
                                    eprintln!(
                                        "look_parity debug: camera {:?} order {} active {} hdr {hdr} msaa {m:?} target {t:?} clear {:?}",
                                        n, c.order, c.is_active, c.clear_color
                                    );
                                }
                            }
                            if std::env::var_os("LOOK_PARITY_DEBUG").is_some() {
                                let mut ctx = Ctx::new(world);
                                debug_report(&mut ctx);
                                eprintln!("look_parity debug: mode {:?}", current_mode(&mut ctx));
                                let _ = ctx.slot_scope::<PandaCamera, _>(|ctx, cam| {
                                    eprintln!(
                                        "look_parity debug: camera phi {} theta {}",
                                        cam.phi(ctx.world()),
                                        cam.theta(ctx.world())
                                    );
                                });
                            }
                            let mut ctx = Ctx::new(world);
                            let dt = std::env::var("LOOK_PARITY_FROZEN_DT")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(FROZEN_DT);
                            ctx.clock().set_dt(dt);
                            d.state = State::Freezing {
                                since: now,
                                frames: 0,
                            };
                        }
                    }
                }
                State::Settling(n) => {
                    // this frame (the one the Panda frame system just ran) counts
                    if *n <= 1 {
                        d.state = State::Running;
                        continue;
                    }
                    *n -= 1;
                }
                State::Waiting(f, frames) => {
                    let f = *f;
                    *frames += 1;
                    if *frames > WAIT_LIMIT {
                        error!("look_parity: a wait did not end");
                        world.write_message(AppExit::error());
                    } else if f(&mut Ctx::new(world)) {
                        d.state = State::Running;
                        continue;
                    }
                }
                State::Freezing { since, frames } => {
                    *frames += 1;
                    if now - *since >= FREEZE_SECONDS && *frames >= FREEZE_FRAMES {
                        world
                            .commands()
                            .spawn(Screenshot::primary_window())
                            .observe(save_to_disk(d.png.clone()))
                            .observe(exit_when_saved);
                        world.flush();
                        d.state = State::Requested;
                    }
                }
                State::Requested => {}
            }
            break;
        }
        world.insert_resource(d);
    }

    fn exit_when_saved(_captured: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>) {
        exit.write(AppExit::Success);
    }

    fn start_viewer(world: &mut World) {
        let seed = world.resource::<ViewerRequest>().0;
        random::seed(seed);
        py_random::seed(i128::from(seed));
        let mut system = System::example().expect("System::example");
        pooltool::evolution::event_based::simulate::simulate_in_place(
            &mut system,
            &Default::default(),
        )
        .expect("simulate");
        let mut ctx = Ctx::new(world);
        let result = ShotViewer::new(&mut ctx, None).and_then(|mut viewer| {
            viewer.show(&mut ctx, (&system).into(), DEFAULT_TITLE, None)?;
            Ok(viewer)
        });
        match result {
            Ok(viewer) => world.insert_resource(viewer),
            Err(error) => panic!("the viewer did not start: {error}"),
        }
    }

    /// `--render ID --png PATH` for a game screen: one process per screen, because
    /// the window loop of Bevy starts once per process. Returns the exit code.
    pub fn render_game(spec: &ScreenSpec, png: &Path) -> i32 {
        let (subject, ops) = match script(&spec.id) {
            Ok(s) => s,
            Err(m) => {
                eprintln!("look_parity: {}: {m}", spec.id);
                return 2;
            }
        };
        if let Some(rack) = &spec.rack {
            let _ = RACK.set(rack.clone());
        }
        let _ = SHOTS.set(spec.shots.clone());
        if spec.shots.is_empty()
            && let Some(scene) = &spec.scene
        {
            let _ = SYSTEM_AT_SCREEN.set(scene.clone());
        }
        // Never the user's settings: an isolated config directory with the defaults.
        pooltool::testkit::isolate_config();
        settings()
            .write(|s| s.system.show_frame_rate = false)
            .expect("settings");
        let mut app = build_app(ShowBaseConfig::default());
        app.insert_resource(WinitSettings::continuous())
            .insert_resource(Drive {
                ops,
                next: 0,
                state: State::WarmUp,
                frames: 0,
                png: png.to_path_buf(),
            })
            .add_systems(Update, drive.after(pooltool_gui::panda::frame));
        match subject {
            Subject::Game => {
                app.add_systems(Startup, start_game);
            }
            Subject::Viewer => {
                app.insert_resource(ViewerRequest(spec.seed.unwrap_or(SEED)))
                    .add_systems(Startup, start_viewer);
            }
        }
        i32::from(!matches!(app.run(), AppExit::Success))
    }
}
