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
use crate::camera::{spawn_rig, CameraState};
use crate::constants::{SHADOW_LAYERS, SHADOW_SCALE_START, SHADOW_SCALE_STOP};
use crate::environment::{Environment, LightSet, TableDims};
use crate::gltf_scene::{spawn_model, GltfScenePlugin};
use crate::panda::spawn_root;
use crate::screenshot::{render_target, target_image, ScreenshotPlugin};
use crate::settings::Settings;
use crate::simplepbr::SimplePbrPlugin;
use crate::spike_data::{
    SpikeCameraState, BALLS, CAMERA_STATES, CUE_POS, CUE_QUAT, TABLE_HEIGHT, TABLE_L, TABLE_W,
};

const BALL_SET: &str = "pooltool_pocket";
const TABLE_MODEL: &str = "table/seven_foot_showood/seven_foot_showood.glb";
const ROOM_MODEL: &str = "room/room.glb";
const FLOOR_MODEL: &str = "room/floor.glb";
const CUE_MODEL: &str = "cue/cue/cue.glb";

/// What the spike should do.
#[derive(Debug, Clone)]
pub struct SpikeArgs {
    /// Render one frame to this PNG and exit; otherwise open a window.
    pub screenshot: Option<PathBuf>,
    /// Name of one of [`CAMERA_STATES`].
    pub camera: String,
    pub size: (u32, u32),
}

impl Default for SpikeArgs {
    fn default() -> Self {
        let system = crate::settings::SystemConfig::default();
        Self {
            screenshot: None,
            camera: "offcenter".into(),
            size: (system.window_width, system.window_height()),
        }
    }
}

impl SpikeArgs {
    /// `--screenshot <path>`, `--camera <name>`, `--size <w>x<h>`.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
            match arg.as_str() {
                "--screenshot" => out.screenshot = Some(PathBuf::from(value("a path")?)),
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
        format!("unknown camera state {:?}; known: {}", args.camera, names.join(", "))
    })?;
    let settings = Settings::default();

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
                resolution: WindowResolution::new(args.size.0, args.size.1)
                    .with_scale_factor_override(1.0),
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
            target: handle.clone(),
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
    setup: Res<SpikeSetup>,
) {
    let assets = &*assets;
    let environment = &*environment;
    let state = &setup.state;
    let target = setup.target.clone();
    let render = spawn_root(&mut commands);
    let scene = commands
        .spawn((Name::new("scene"), Transform::default(), Visibility::default()))
        .id();
    commands.entity(render).add_child(scene);

    // The table node and what hangs under it.
    let table = spawn_model(
        &mut commands,
        assets,
        scene,
        "table",
        TABLE_MODEL,
        Transform::default(),
        LightSet::Table,
        LinearRgba::WHITE,
        false,
    );
    // Balls, shadows and the cue are parented to the table node in Python; the
    // table model is a leaf here, so they hang under a plain frame entity.
    let table_frame = commands
        .spawn((Name::new("table_frame"), Transform::default(), Visibility::default()))
        .id();
    commands.entity(scene).add_child(table_frame);
    let _ = table;

    // Room and floor.
    let offset = Transform::from_translation(environment.offset);
    spawn_model(&mut commands, assets, scene, "room", ROOM_MODEL, offset, LightSet::Room, LinearRgba::WHITE, false);
    spawn_model(&mut commands, assets, scene, "floor", FLOOR_MODEL, offset, LightSet::Room, LinearRgba::WHITE, false);

    // Balls and their shadows (`BallRender.init_sphere`, `init_shadow`).
    for ball in BALLS {
        let ball_path = format!("balls/{BALL_SET}/{}.glb", ball.id);
        spawn_model(
            &mut commands,
            assets,
            table_frame,
            &format!("ball_{}", ball.id),
            &ball_path,
            Transform {
                translation: Vec3::from(ball.pos),
                rotation: Quat::from_array(ball.quat),
                scale: Vec3::ONE,
            },
            LightSet::Table,
            LinearRgba::WHITE,
            true,
        );
        let shadow_path = format!("balls/{BALL_SET}/shadow.glb");
        for i in 0..SHADOW_LAYERS {
            let n = SHADOW_LAYERS as f32;
            let scale = SHADOW_SCALE_START
                + (SHADOW_SCALE_STOP - SHADOW_SCALE_START) * i as f32 / (n - 1.0);
            spawn_model(
                &mut commands,
                assets,
                table_frame,
                &format!("shadow_{}_{i}", ball.id),
                &shadow_path,
                Transform {
                    translation: Vec3::new(ball.pos[0], ball.pos[1], 0.0005 * (1.0 - i as f32 / n)),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::splat(scale),
                },
                LightSet::Table,
                LinearRgba::new(1.0, 1.0, 1.0, (-(i as f32) / n).exp()),
                false,
            );
        }
    }

    // The cue (`CueRender.init_model`), posed by `pose_cue`.
    spawn_model(
        &mut commands,
        assets,
        table_frame,
        "cue_stick_model",
        CUE_MODEL,
        Transform {
            translation: Vec3::from(CUE_POS),
            rotation: Quat::from_array(CUE_QUAT),
            scale: Vec3::ONE,
        },
        LightSet::Table,
        LinearRgba::WHITE,
        false,
    );

    spawn_rig(&mut commands, table_frame, state, target);
}
