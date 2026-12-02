//! Port of the scene setup of `pooltool/ani/scene.py` and the `render.py`
//! modules of the table, balls and cue, for the rendering spike: the default
//! game view with a nine-ball rack, hardcoded from a Python `System`
//! (see [`crate::spike_data`]).
//!
//! Scene graph, as in Python (`render/scene/...`):
//!
//! ```text
//! render
//! `- scene
//!    |- room, floor            (offset by the table, lit by the room rig)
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
use crate::constants::{SHADOW_LAYERS, SHADOW_SCALE_START, SHADOW_SCALE_STOP};
use crate::environment::{Environment, LightSet, TableDims};
use crate::gltf_scene::{GltfScenePlugin, ModelSpec, spawn_model};
use crate::panda::spawn_root;
use crate::screenshot::{ScreenshotPlugin, render_target, target_image};
use crate::settings::Settings;
use crate::simplepbr::SimplePbrPlugin;
use crate::spike_data::{
    BALLS, CAMERA_STATES, CUE_POS, CUE_QUAT, SpikeCameraState, TABLE_HEIGHT, TABLE_L, TABLE_W,
};

const BALL_SET: &str = "pooltool_pocket";
const TABLE_MODEL: &str = "table/seven_foot_showood/seven_foot_showood";
const ROOM_MODEL: &str = "room/room";
const FLOOR_MODEL: &str = "room/floor";

/// `Environment.init` and `TableModelDescr.get_path`: the `_pbr` variant when
/// `physical_based_rendering` is on.
fn model_file(stem: &str, pbr: bool) -> String {
    if pbr {
        format!("{stem}_pbr.glb")
    } else {
        format!("{stem}.glb")
    }
}
const CUE_MODEL: &str = "cue/cue/cue.glb";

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
    app.add_plugins((SimplePbrPlugin, GltfScenePlugin))
        .insert_resource(settings.clone());

    let environment = Environment::new(
        TableDims {
            w: TABLE_W,
            l: TABLE_L,
            height: TABLE_HEIGHT,
        },
        settings.graphics.lights,
        settings.graphics.shader,
    );
    app.insert_resource(environment.rigs(settings.graphics.max_lights))
        .insert_resource(environment);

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
    })
    .add_systems(Startup, setup_spike);
    app.run();
    Ok(())
}

fn model<'a>(
    name: &'a str,
    path: &'a str,
    transform: Transform,
    light_set: LightSet,
    color_scale: LinearRgba,
    linear_min_filter: bool,
) -> ModelSpec<'a> {
    ModelSpec {
        name,
        path,
        transform,
        light_set,
        color_scale,
        linear_min_filter,
    }
}

#[derive(Resource)]
struct SpikeSetup {
    state: CameraState,
    target: Option<bevy::camera::RenderTarget>,
}

/// `SceneController.buildup` + `Environment.init` for the spike scene.
fn setup_spike(
    mut commands: Commands,
    assets: Res<AssetServer>,
    environment: Res<Environment>,
    settings: Res<Settings>,
    setup: Res<SpikeSetup>,
) {
    let assets = &*assets;
    let environment = &*environment;
    let state = &setup.state;
    let target = setup.target.clone();
    let pbr = settings.graphics.physical_based_rendering;
    let render = spawn_root(&mut commands);
    let scene = commands
        .spawn((
            Name::new("scene"),
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    commands.entity(render).add_child(scene);

    // Balls, shadows, the cue and the camera rig are parented to the table node
    // in Python. The table model is a leaf here, so they hang under a plain
    // frame entity beside it.
    let table_frame = commands
        .spawn((
            Name::new("table_frame"),
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    commands.entity(scene).add_child(table_frame);

    spawn_model(
        &mut commands,
        assets,
        scene,
        model(
            "table",
            &model_file(TABLE_MODEL, pbr),
            Transform::default(),
            LightSet::Table,
            LinearRgba::WHITE,
            false,
        ),
    );

    // Room and floor.
    let offset = Transform::from_translation(environment.offset);
    for (name, path) in [("room", ROOM_MODEL), ("floor", FLOOR_MODEL)] {
        spawn_model(
            &mut commands,
            assets,
            scene,
            model(
                name,
                &model_file(path, pbr),
                offset,
                LightSet::Room,
                LinearRgba::WHITE,
                false,
            ),
        );
    }

    // Balls and their shadows (`BallRender.init_sphere`, `init_shadow`).
    let shadow_path = format!("balls/{BALL_SET}/shadow.glb");
    for ball in BALLS {
        let ball_path = format!("balls/{BALL_SET}/{}.glb", ball.id);
        let ball_tf = Transform {
            translation: Vec3::from(ball.pos),
            rotation: Quat::from_array(ball.quat),
            scale: Vec3::ONE,
        };
        spawn_model(
            &mut commands,
            assets,
            table_frame,
            model(
                &format!("ball_{}", ball.id),
                &ball_path,
                ball_tf,
                LightSet::Table,
                LinearRgba::WHITE,
                true,
            ),
        );
        let n = SHADOW_LAYERS as f32;
        for i in 0..SHADOW_LAYERS {
            let scale = SHADOW_SCALE_START
                + (SHADOW_SCALE_STOP - SHADOW_SCALE_START) * i as f32 / (n - 1.0);
            let layer_tf = Transform {
                translation: Vec3::new(ball.pos[0], ball.pos[1], 0.0005 * (1.0 - i as f32 / n)),
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(scale),
            };
            spawn_model(
                &mut commands,
                assets,
                table_frame,
                model(
                    &format!("shadow_{}_{i}", ball.id),
                    &shadow_path,
                    layer_tf,
                    LightSet::Table,
                    LinearRgba::new(1.0, 1.0, 1.0, (-(i as f32) / n).exp()),
                    false,
                ),
            );
        }
    }

    // The cue (`CueRender.init_model`), posed by `pose_cue`.
    let cue_tf = Transform {
        translation: Vec3::from(CUE_POS),
        rotation: Quat::from_array(CUE_QUAT),
        scale: Vec3::ONE,
    };
    spawn_model(
        &mut commands,
        assets,
        table_frame,
        model(
            "cue_stick_model",
            CUE_MODEL,
            cue_tf,
            LightSet::Table,
            LinearRgba::WHITE,
            false,
        ),
    );

    spawn_rig(&mut commands, table_frame, state, target);
}
