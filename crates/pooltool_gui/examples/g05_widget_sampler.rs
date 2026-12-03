//! Package G05 acceptance on the reference machine: the "widget sampler" screen.
//!
//! No Python original. Opens the window of `PooltoolGuiPlugin` (1400x875) and puts
//! the DirectGui widgets as pooltool's menus configure them on aspect2d: frames of
//! every relief, labels, buttons, an option menu, a check button, an entry, a
//! scrolled frame and a text overlay; renders and writes the window to the PNG
//! named by the first argument (default `widget_sampler.png`).
//!
//!     cargo run -p pooltool_gui --example g05_widget_sampler -- out.png

#![allow(clippy::field_reassign_with_default)]

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowPlugin;
use pooltool_gui::PooltoolGuiPlugin;
use pooltool_gui::fonts::load_font;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::directgui::check_button::{BoxPlacement, CheckButtonOptions};
use pooltool_gui::panda::directgui::entry::EntryOptions;
use pooltool_gui::panda::directgui::mouse;
use pooltool_gui::panda::directgui::option_menu::OptionMenuOptions;
use pooltool_gui::panda::directgui::scroll::ScrolledFrameOptions;
use pooltool_gui::panda::directgui::widget::{Relief, TextOptions, Widget, WidgetOptions};
use pooltool_gui::panda::gui2d::Gui2dPlugin;
use pooltool_gui::panda::text::Alignment;
use pooltool_gui::panda::window::primary_window;

#[derive(Resource)]
struct Out(PathBuf);

#[derive(Resource, Default)]
struct Frames(u32);

fn main() {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("widget_sampler.png"), PathBuf::from);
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

fn build_scene(world: &mut World) {
    mouse::install(world);
    let a2d = world.resource::<Global>().aspect2d;
    let labtsecw = load_font(world, Some("LABTSECW")).expect("a font");
    // frames of every relief
    for (i, relief) in [
        Relief::Flat,
        Relief::Raised,
        Relief::Sunken,
        Relief::Groove,
        Relief::Ridge,
    ]
    .into_iter()
    .enumerate()
    {
        let mut o = WidgetOptions::frame().with_text("relief");
        o.parent = Some(a2d);
        o.frame_size = Some([-0.2, 0.2, -0.12, 0.12]);
        o.relief = relief;
        o.border_width = (0.02, 0.02);
        o.pos = Some(Vec3::new(-1.3 + 0.5 * i as f32, 0.0, 0.8));
        o.text_options.scale = Some((0.07, 0.07));
        Widget::new_frame(world, o);
    }
    // a label and buttons
    let mut o = WidgetOptions::label().with_text("Menu label:");
    o.parent = Some(a2d);
    o.scale = Some(Vec3::splat(0.07));
    o.relief = Relief::None;
    o.text_options = TextOptions {
        fg: Some([1.0; 4]),
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.pos = Some(Vec3::new(-1.4, 0.0, 0.55));
    Widget::new_label(world, o);
    let mut o = WidgetOptions::button().with_text("Button");
    o.parent = Some(a2d);
    o.scale = Some(Vec3::splat(0.07));
    o.pos = Some(Vec3::new(-0.2, 0.0, 0.55));
    Widget::new_button(world, o);
    // an option menu
    let mut o = OptionMenuOptions::default();
    o.items = ["Eight Ball", "Nine Ball", "Snooker"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    o.base.parent = Some(a2d);
    o.base.scale = Some(Vec3::splat(0.056));
    o.base.relief = Relief::Ridge;
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.3]];
    o.base.text_options = TextOptions {
        fg: Some([1.0; 4]),
        align: Some(Alignment::Left),
        font: Some(labtsecw),
        ..Default::default()
    };
    o.item.pad = (0.2, 0.2);
    o.base.pos = Some(Vec3::new(-1.0, 0.0, 0.3));
    Widget::new_option_menu(world, o);
    // a check button
    let mut o = CheckButtonOptions::default();
    o.base.parent = Some(a2d);
    o.base.scale = Some(Vec3::splat(0.056));
    o.box_border = 0.05;
    o.box_placement = BoxPlacement::Left;
    o.base.relief = Relief::Ridge;
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.3]];
    o.base.pos = Some(Vec3::new(-0.2, 0.0, 0.3));
    let cb = Widget::new_check_button(world, o);
    cb.set_indicator_value(world, 1);
    // an entry
    let mut o = EntryOptions::default();
    o.base.parent = Some(a2d);
    o.base.scale = Some(Vec3::splat(0.042));
    o.base.relief = Relief::Sunken;
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.7]];
    o.base.pos = Some(Vec3::new(0.4, 0.0, 0.3));
    o.initial_text = "45".into();
    o.overflow = true;
    Widget::new_entry(world, o);
    // a scrolled frame
    let mut o = ScrolledFrameOptions::default();
    o.base.parent = Some(a2d);
    o.base.frame_color = vec![[1.0, 1.0, 1.0, 0.2]];
    o.base.frame_size = Some([-1.0, 1.0, -0.9, 0.3]);
    o.canvas_size = [-1.0, 1.0, -3.0, 1.0];
    o.scroll_bar_width = 0.04;
    o.horizontal_scroll_frame_size = Some([0.0, 0.0, 0.0, 0.0]);
    o.base.pos = Some(Vec3::new(-0.3, 0.0, -0.1));
    let sf = Widget::new_scrolled_frame(world, o);
    let canvas = sf.get_canvas(world);
    for (text, z) in [("top of canvas", 0.8_f32), ("bottom of canvas", -2.8)] {
        let mut l = WidgetOptions::label().with_text(text);
        l.parent = Some(canvas);
        l.pos = Some(Vec3::new(-0.5, 0.0, z));
        l.scale = Some(Vec3::splat(0.1));
        Widget::new_label(world, l);
    }
    // two translucent frames, to see the blending
    for (i, relief) in [Relief::Flat, Relief::Raised].into_iter().enumerate() {
        let mut o = WidgetOptions::frame();
        o.parent = Some(a2d);
        o.frame_size = Some([-0.2, 0.2, -0.12, 0.12]);
        o.relief = relief;
        o.frame_color = vec![[1.0, 0.0, 0.0, 0.5]];
        o.pos = Some(Vec3::new(0.9 + 0.5 * i as f32, 0.0, -0.5));
        Widget::new_frame(world, o);
    }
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
                .unwrap_or("widget_sampler")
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
