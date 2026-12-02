//! Package G02 acceptance on the reference machine: the "HUD text sample" screen.
//!
//! No Python original. Opens the window of `PooltoolGuiPlugin` (1400x875), puts text
//! as pooltool builds it on aspect2d (the three fonts, the three alignments, a card, a
//! frame, a shadow, word wrap, an invalid glyph, the default font), an image and the
//! frame-rate meter on it, renders 30 frames and writes the window to the PNG named
//! by the first argument (default `text_sample.png`).
//!
//!     cargo run -p pooltool_gui --example g02_text_sample -- out.png

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowPlugin;
use pooltool_gui::PooltoolGuiPlugin;
use pooltool_gui::fonts::load_font;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::frame_rate_meter::set_frame_rate_meter;
use pooltool_gui::panda::gui2d::{
    Gui2dPlugin, ImageSource, OnscreenImage, OnscreenImageOptions, OnscreenText,
    OnscreenTextOptions,
};
use pooltool_gui::panda::text::Alignment;
use pooltool_gui::panda::window::primary_window;

#[derive(Resource)]
struct Out(PathBuf);

#[derive(Resource, Default)]
struct Frames(u32);

fn main() {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("text_sample.png"), PathBuf::from);
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(primary_window()),
        ..default()
    }))
    .add_plugins((PooltoolGuiPlugin, Gui2dPlugin))
    .insert_resource(Out(out))
    .init_resource::<Frames>()
    .add_systems(Startup, build_scene)
    .add_systems(Update, shoot);
    app.run();
}

fn text(world: &mut World, font: Option<&str>, o: OnscreenTextOptions) -> OnscreenText {
    let font = load_font(world, font).expect("a known font");
    OnscreenText::new(
        world,
        OnscreenTextOptions {
            font: Some(font),
            ..o
        },
    )
}

fn build_scene(world: &mut World) {
    let w = |s: f32| Some((s, s));
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "Hello, World".into(),
            scale: w(0.07),
            fg: Some([1.0; 4]),
            pos: (-1.5, 0.85),
            align: Some(Alignment::Left),
            ..default()
        },
    );
    text(
        world,
        Some("HackNerdFontMono-Regular"),
        OnscreenTextOptions {
            text: "BALL IN HAND".into(),
            scale: w(0.05),
            fg: Some([0.5, 1.0, 0.5, 1.0]),
            pos: (0.0, 0.85),
            align: Some(Alignment::Center),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECW"),
        OnscreenTextOptions {
            text: "Player 1: 12".into(),
            scale: w(0.06),
            fg: Some([1.0; 4]),
            pos: (1.5, 0.75),
            align: Some(Alignment::Right),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "Cards".into(),
            scale: w(0.07),
            fg: Some([0.0, 0.0, 0.0, 1.0]),
            bg: Some([1.0, 1.0, 1.0, 0.7]),
            pos: (-1.3, 0.55),
            align: Some(Alignment::Left),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "Framed".into(),
            scale: w(0.07),
            fg: Some([1.0; 4]),
            frame: Some([1.0, 0.0, 0.0, 1.0]),
            pos: (-0.7, 0.55),
            align: Some(Alignment::Left),
            ..default()
        },
    );
    text(
        world,
        Some("HackNerdFontMono-Regular"),
        OnscreenTextOptions {
            text: "Points\n".into(),
            scale: w(0.04),
            fg: Some([1.0; 4]),
            shadow: Some([0.0, 0.0, 0.0, 0.5]),
            pos: (-0.1, 0.55),
            align: Some(Alignment::Left),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "Wrap probe: aaa bbb ccc ddd eee fff ggg hhh iii jjj".into(),
            scale: w(0.05),
            fg: Some([1.0; 4]),
            wordwrap: Some(12.0),
            pos: (-1.5, 0.3),
            align: Some(Alignment::Left),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "line one\nlonger line two\nl3".into(),
            scale: w(0.05),
            fg: Some([1.0; 4]),
            pos: (0.0, 0.3),
            align: Some(Alignment::Center),
            ..default()
        },
    );
    text(
        world,
        Some("LABTSECS"),
        OnscreenTextOptions {
            text: "line one\nlonger line two\nl3".into(),
            scale: w(0.05),
            fg: Some([1.0, 1.0, 0.0, 1.0]),
            pos: (1.5, 0.3),
            align: Some(Alignment::Right),
            ..default()
        },
    );
    // Panda's default font, with the characters it lacks
    let default_font = pooltool_gui::panda::text::TextNode::get_default_font(world);
    OnscreenText::new(
        world,
        OnscreenTextOptions {
            text: "Default Font fi fl x\u{a4}y \u{dd}".into(),
            scale: w(0.07),
            fg: Some([1.0; 4]),
            pos: (-1.5, -0.1),
            align: Some(Alignment::Left),
            font: Some(default_font),
            ..default()
        },
    );
    let logo = pooltool::assets::logo_dir().join("logo.png");
    OnscreenImage::new(
        world,
        ImageSource::File(logo),
        OnscreenImageOptions {
            pos: Some(Vec3::new(0.0, 0.0, -0.6)),
            scale: Some(Vec3::new(0.35, 1.0, 0.308)),
            ..default()
        },
    )
    .expect("the logo");
    set_frame_rate_meter(world, true);
    // a backdrop for the translucent cards
    world.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        Camera {
            order: 0,
            clear_color: bevy::camera::ClearColorConfig::Custom(Color::srgb(0.2, 0.3, 0.45)),
            ..default()
        },
    ));
    let _ = world.resource::<Global>();
}

fn shoot(
    mut commands: Commands,
    mut frames: ResMut<Frames>,
    out: Res<Out>,
    mut exit: MessageWriter<AppExit>,
) {
    frames.0 += 1;
    // the first frames of a new window can come out black: take the picture late, twice
    for (frame, suffix) in [(90, "a"), (150, "b")] {
        if frames.0 == frame {
            let mut path = out.0.clone();
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("text_sample")
                .to_string();
            path.set_file_name(format!("{stem}_{suffix}.png"));
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
    }
    if frames.0 == 190 {
        exit.write(AppExit::Success);
    }
}
