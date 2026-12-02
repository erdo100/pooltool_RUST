//! Port of the scene setup of `pooltool/ani/scene.py` and the `render.py`
//! modules of the table, balls and cue, for the rendering spike: the default
//! game view with a nine-ball rack, hardcoded from a Python `System`
//! (see [`crate::spike_data`]). G11 replaces it.
//!
//! The scene is built on the Panda runtime ([`crate::panda`]): models come from
//! `loader.loadModel` ([`crate::panda::loader::load_model`]), the room, the floor
//! and the lights from [`Environment`], and every node attribute the original
//! sets (`setTransparency`, `setDepthWrite`, `setAlphaScale`) is set the same way.
//!
//! ```text
//! render
//! `- scene
//!    |- room, floor            (offset by the table, lit by the six spotlights)
//!    `- table                  (the table model; balls, shadows, cue and the
//!                               camera rig hang under it)
//! ```

use std::path::PathBuf;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::{ExitCondition, WindowResolution};
use bevy::winit::WinitPlugin;

use crate::assets::asset_dir;
use crate::camera::{SpikeRigState as CameraState, spawn_rig};
use crate::constants::{SHADOW_LAYERS, SHADOW_SCALE_START, SHADOW_SCALE_STOP, model_dir};
use crate::environment::{Environment, TableDims};
use crate::globals::Global;
use crate::panda::loader::{load_model, set_min_filter_linear};
use crate::panda::nodepath::Transparency;
use crate::panda::{NodePath, PandaRuntimePlugin};
use crate::screenshot::{ScreenshotPlugin, render_target, target_image};
use crate::settings::Settings;
use crate::simplepbr::{SimplePbrPlugin, SimplePbrSettings};
use crate::spike_data::{
    BALLS, CAMERA_STATES, CUE_POS, CUE_QUAT, SpikeCameraState, TABLE_HEIGHT, TABLE_L, TABLE_W,
};

const BALL_SET: &str = "pooltool_pocket";
const TABLE_MODEL: &str = "table/seven_foot_showood/seven_foot_showood";
const CUE_MODEL: &str = "cue/cue/cue.glb";

/// `TableModelDescr.get_path`: the `_pbr` variant when
/// `physical_based_rendering` is on.
fn model_file(stem: &str, pbr: bool) -> PathBuf {
    model_dir().join(if pbr {
        format!("{stem}_pbr.glb")
    } else {
        format!("{stem}.glb")
    })
}

/// What the spike should do.
#[derive(Debug, Clone)]
pub struct SpikeArgs {
    /// Render one frame to this PNG and exit; otherwise open a window.
    pub screenshot: Option<PathBuf>,
    /// With `--window-screenshot <path>`: open a window, save what it shows, exit
    /// (checks that the window path stores the same bytes as the image path).
    pub window_screenshot: Option<PathBuf>,
    /// `--pbr`: `settings.graphics.physical_based_rendering`, which selects the
    /// `*_pbr.glb` models of the table, room and floor.
    pub pbr: bool,
    /// `--no-shader`: `settings.graphics.shader = false`, `render.set_shader_off()`.
    pub no_shader: bool,
    /// `--cue`: show the cue stick (the look-parity screens have it hidden).
    pub cue: bool,
    /// Name of one of [`CAMERA_STATES`].
    pub camera: String,
    pub size: (u32, u32),
}

impl Default for SpikeArgs {
    fn default() -> Self {
        let system = crate::settings::SystemConfig::default();
        Self {
            screenshot: None,
            window_screenshot: None,
            pbr: false,
            no_shader: false,
            cue: false,
            camera: "offcenter".into(),
            size: (system.window_width, system.window_height()),
        }
    }
}

impl SpikeArgs {
    /// `--screenshot <path>`, `--window-screenshot <path>`, `--camera <name>`, `--size <w>x<h>`.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
            match arg.as_str() {
                "--screenshot" => out.screenshot = Some(PathBuf::from(value("a path")?)),
                "--window-screenshot" => {
                    out.window_screenshot = Some(PathBuf::from(value("a path")?))
                }
                "--pbr" => out.pbr = true,
                "--no-shader" => out.no_shader = true,
                "--cue" => out.cue = true,
                "--camera" => out.camera = value("a camera state name")?,
                "--size" => {
                    let text = value("WIDTHxHEIGHT")?;
                    let (w, h) = text
                        .split_once('x')
                        .ok_or_else(|| format!("bad size {text:?}, expected WIDTHxHEIGHT"))?;
                    out.size = (
                        w.parse().map_err(|_| format!("bad width in {text:?}"))?,
                        h.parse().map_err(|_| format!("bad height in {text:?}"))?,
                    );
                }
                other => return Err(format!("unknown argument {other:?}")),
            }
        }
        Ok(out)
    }
}

fn camera_state(name: &str) -> Option<CameraState> {
    let s: &SpikeCameraState = CAMERA_STATES.iter().find(|s| s.name == name)?;
    Some(CameraState {
        cam_hpr: Vec3::from(s.cam_hpr),
        cam_pos: Vec3::from(s.cam_pos),
        fixation_hpr: Vec3::from(s.fixation_hpr),
        fixation_pos: Vec3::from(s.fixation_pos),
    })
}

/// Opens the spike scene in a window, or renders it to a PNG.
pub fn run_spike(args: SpikeArgs) -> Result<(), String> {
    let state = camera_state(&args.camera).ok_or_else(|| {
        let names: Vec<_> = CAMERA_STATES.iter().map(|s| s.name).collect();
        format!(
            "unknown camera state {:?}; known: {}",
            args.camera,
            names.join(", ")
        )
    })?;
    let mut settings = Settings::default();
    settings.graphics.physical_based_rendering = args.pbr;
    settings.graphics.shader = !args.no_shader;

    let mut app = App::new();
    let plugins = DefaultPlugins
        .set(AssetPlugin {
            file_path: asset_dir().to_string_lossy().into_owned(),
            meta_check: AssetMetaCheck::Never,
            ..default()
        })
        .set(ImagePlugin::default());
    if args.screenshot.is_some() {
        // No window: the camera renders into an image.
        app.add_plugins(
            plugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>(),
        );
    } else {
        app.add_plugins(plugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "pooltool".into(),
                resolution:
                    WindowResolution::new(args.size.0, args.size.1).with_scale_factor_override(1.0),
                ..default()
            }),
            ..default()
        }));
    }
    app.add_plugins((PandaRuntimePlugin, SimplePbrPlugin))
        .insert_resource(SimplePbrSettings {
            // `if not settings.graphics.shader: render.set_shader_off()`
            shader_off: !settings.graphics.shader,
            max_lights: settings.graphics.max_lights as usize,
        })
        .insert_resource(settings.clone());

    let target = args.screenshot.as_ref().map(|path| {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let handle = target_image(&mut images, args.size.0, args.size.1);
        (path.clone(), handle)
    });
    if let Some((path, handle)) = &target {
        app.add_plugins(ScreenshotPlugin {
            path: path.clone(),
            target: Some(handle.clone()),
        });
    } else if let Some(path) = &args.window_screenshot {
        app.add_plugins(ScreenshotPlugin {
            path: path.clone(),
            target: None,
        });
    }

    let render_target = target.as_ref().map(|(_, handle)| render_target(handle));
    app.insert_resource(SpikeSetup {
        state,
        target: render_target,
        cue: args.cue,
    })
    .add_systems(Startup, setup_spike);
    app.run();
    Ok(())
}

#[derive(Resource)]
struct SpikeSetup {
    state: CameraState,
    target: Option<bevy::camera::RenderTarget>,
    cue: bool,
}

/// `BallRender.get_scale_factor`: the factor that gives the model the ball's
/// radius (`m, M = node.getTightBounds(); model_R = (M - m)[0] / 2`).
fn get_scale_factor(world: &World, node: NodePath, radius: f32) -> f32 {
    let (min, max) = node
        .get_tight_bounds(world)
        .expect("a ball model has geometry");
    let model_r = (max - min).x / 2.0;
    radius / model_r
}

/// `SceneController.buildup` + `Environment.init` for the spike scene.
fn setup_spike(world: &mut World) {
    let (state, target, cue) = {
        let setup = world.resource::<SpikeSetup>();
        (setup.state, setup.target.clone(), setup.cue)
    };
    let settings = world.resource::<Settings>().clone();
    let pbr = settings.graphics.physical_based_rendering;
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");

    // The table model is the `table` node; balls, shadows, the cue and the camera
    // rig are parented to it.
    let table = load_model(world, &model_file(TABLE_MODEL, pbr)).expect("table model");
    table.reparent_to(world, scene);
    table.set_name(world, "table");

    // Room, floor and lights.
    let mut environment = Environment::new(&settings.graphics);
    environment
        .init(
            world,
            TableDims {
                w: f64::from(TABLE_W),
                l: f64::from(TABLE_L),
                height: f64::from(TABLE_HEIGHT),
                lights_height: 0.0,
            },
            &settings.graphics,
        )
        .expect("room and floor");
    world.insert_resource(environment);

    // Balls and their shadows (`BallRender.init_sphere`, `init_shadow`).
    let radius = 0.028575;
    let shadow_path = model_dir().join(format!("balls/{BALL_SET}/shadow.glb"));
    for ball in BALLS {
        let position = table.attach_new_node(world, &format!("ball_{}_position", ball.id));
        let sphere = load_model(
            world,
            &model_dir().join(format!("balls/{BALL_SET}/{}.glb", ball.id)),
        )
        .expect("ball model");
        sphere.reparent_to(world, position);
        // https://discourse.panda3d.org/t/visual-artifact-at-poles-of-uv-sphere-gltf-format/27975/8
        set_min_filter_linear(world, sphere);
        let scale = get_scale_factor(world, sphere, radius);
        sphere.set_scale_all(world, scale);
        sphere.set_quat(world, Quat::from_array(ball.quat));
        position.set_pos(world, Vec3::from(ball.pos));

        let shadow = table.attach_new_node(world, &format!("shadow_{}", ball.id));
        shadow.set_pos(world, Vec3::new(ball.pos[0], ball.pos[1], 0.0));
        // allow transparency of shadow to change
        shadow.set_transparency(world, Transparency::Alpha);
        // Shadows of different balls are coplanar on the table: no depth writes.
        shadow.set_depth_write(world, false);
        let n = SHADOW_LAYERS as f32;
        for i in 0..SHADOW_LAYERS {
            let layer_scale = SHADOW_SCALE_START
                + (SHADOW_SCALE_STOP - SHADOW_SCALE_START) * i as f32 / (n - 1.0);
            let layer = load_model(world, &shadow_path).expect("shadow model");
            layer.reparent_to(world, shadow);
            let factor = get_scale_factor(world, layer, radius);
            layer.set_scale_all(world, factor * layer_scale);
            layer.set_z(world, 0.0005 * (1.0 - i as f32 / n));
            layer.set_alpha_scale(world, (-(i as f32) / n).exp());
        }
    }

    // The cue (`CueRender.init_model`), posed by `pose_cue`.
    if cue {
        let stick = load_model(world, &model_dir().join(CUE_MODEL)).expect("cue model");
        stick.reparent_to(world, table);
        stick.set_pos(world, Vec3::from(CUE_POS));
        stick.set_quat(world, Quat::from_array(CUE_QUAT));
    }

    let parent = table.entity().expect("table node");
    spawn_rig(&mut world.commands(), parent, &state, target);
    world.flush();
}
