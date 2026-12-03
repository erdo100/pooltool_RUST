//! P04: a scene with an occluder in a caster spotlight's frustum, to see the shadow
//! maps work (the screens of the oracle have none in range: `far = 1` of the
//! spotlights of `environment.py` stops short of the floor).
//!
//! `cargo run -p pooltool_gui --example p04_shadow_demo --release -- <out.png> <0|1>`
//! renders the 7 ft table above the floor, lit by one caster spotlight 3 m up
//! (near 1 m, far 10 m: with the lens of environment.py the bias of 0.005 is metres long), with shadows off (0) or on (1).

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use pooltool_gui::assets::asset_dir;
use pooltool_gui::camera::{SpikeRigState, spawn_rig};
use pooltool_gui::constants::model_dir;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::light::{Lens, LightNodePath, PandaLight, attach_light};
use pooltool_gui::panda::loader::load_model;
use pooltool_gui::panda::{NodePath, PandaRuntimePlugin};
use pooltool_gui::screenshot::{ScreenshotPlugin, render_target, target_image};
use pooltool_gui::settings::Settings as GuiSettings;
use pooltool_gui::simplepbr::{ShadowSettings, SimplePbrPlugin, SimplePbrSettings};

#[derive(Resource)]
struct Setup {
    target: bevy::camera::RenderTarget,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let png = args.next().expect("output png");
    let shadows = args.next().is_some_and(|a| a == "1");
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_dir().to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>(),
    );
    app.add_plugins((PandaRuntimePlugin, SimplePbrPlugin))
        .insert_resource(SimplePbrSettings::default())
        .insert_resource(ShadowSettings {
            enable_shadows: shadows,
            ..default()
        })
        .insert_resource(GuiSettings::default());
    let handle = {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        target_image(&mut images, 700, 700)
    };
    app.add_plugins(ScreenshotPlugin {
        path: png.into(),
        target: Some(handle.clone()),
    });
    app.insert_resource(Setup {
        target: render_target(&handle),
    })
    .add_systems(Startup, setup);
    let exit = app.run();
    std::process::exit(i32::from(!matches!(exit, AppExit::Success)));
}

fn setup(world: &mut World) {
    let setup = world.remove_resource::<Setup>().expect("setup");
    let render = world.resource::<Global>().render;
    let scene = render.attach_new_node(world, "scene");
    let floor = load_model(world, &model_dir().join("room/floor.glb")).expect("floor");
    floor.reparent_to(world, scene);
    floor.set_pos(world, Vec3::new(0.0, 0.0, -0.8));
    let table = load_model(
        world,
        &model_dir().join("table/seven_foot_showood/seven_foot_showood.glb"),
    )
    .expect("table");
    table.reparent_to(world, scene);
    table.set_name(world, "table");

    let mut light = PandaLight::spotlight();
    light.set_color(Vec4::new(3.2, 3.2, 2.4, 1.0));
    light.set_attenuation(Vec3::new(1.0, 0.0, 0.0));
    let mut lens = Lens::perspective();
    lens.set_fov(70.0);
    lens.set_near(1.0);
    lens.set_far(10.0);
    light.set_lens(lens);
    light.set_shadow_caster(512, 512);
    let spot = attach_light(render, world, "slight", light);
    spot.set_pos(world, Vec3::new(0.5, 1.0, 3.0));
    spot.set_hpr(world, Vec3::new(0.0, -90.0, 0.0));
    floor.set_light(world, spot);
    table.set_light(world, spot);

    let state = SpikeRigState {
        cam_hpr: Vec3::new(90.0, 0.0, 0.0),
        cam_pos: Vec3::new(5.5, 0.0, 0.0),
        fixation_hpr: Vec3::new(360.0, 0.0, -90.0),
        fixation_pos: Vec3::new(0.5, 1.0, -0.8),
    };
    let parent: NodePath = scene;
    spawn_rig(
        &mut world.commands(),
        parent.entity().unwrap(),
        &state,
        Some(setup.target),
    );
    world.flush();
}
