//! Package G01 acceptance on the reference machine: a window of 1400x875 opens.
//!
//! No Python original. Opens the window of `PooltoolGuiPlugin` (title `pooltool`,
//! 1400x875 pixels, no operating-system scaling), lets 30 frames of the Panda
//! runtime run at the 45 fps limit and checks the window size, the title and the
//! frame rate. Exit code 0 means everything matched; 1 prints what did not.
//!
//!     cargo run -p pooltool_gui --example g01_window

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowPlugin};
use pooltool_gui::PooltoolGuiPlugin;
use pooltool_gui::globals::Global;
use pooltool_gui::panda::PandaRuntime;
use pooltool_gui::panda::clock::ClockMode;
use pooltool_gui::panda::window::primary_window;

#[derive(Resource, Default)]
struct Check {
    frames: u32,
    started: Option<std::time::Instant>,
}

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(primary_window()),
        ..default()
    }))
    .add_plugins(PooltoolGuiPlugin)
    .init_resource::<Check>()
    .add_systems(Startup, |mut rt: ResMut<PandaRuntime>| {
        let clock = rt.task_mgr.clock_mut();
        clock.set_mode(ClockMode::Limited);
        clock.set_frame_rate(45.0);
    })
    .add_systems(Update, check);
    app.run();
}

fn check(
    mut state: ResMut<Check>,
    windows: Query<&Window, With<PrimaryWindow>>,
    global: Res<Global>,
    mut exit: MessageWriter<AppExit>,
) {
    state.frames += 1;
    if state.frames == 10 {
        state.started = Some(std::time::Instant::now());
    }
    if state.frames < 40 {
        return;
    }
    let window = windows.single().expect("a primary window");
    let (w, h) = (window.physical_width(), window.physical_height());
    let fps = 30.0 / state.started.expect("started").elapsed().as_secs_f64();
    println!(
        "window {w}x{h}, title {:?}, panda size {:?}, {fps:.1} fps",
        window.title,
        global.win.size()
    );
    let mut problems = Vec::new();
    if (w, h) != (1400, 875) {
        problems.push(format!("size {w}x{h}, wanted 1400x875"));
    }
    if window.title != "pooltool" {
        problems.push(format!("title {:?}", window.title));
    }
    if global.win.size() != (1400, 875) {
        problems.push(format!("Panda size {:?}", global.win.size()));
    }
    if (fps - 45.0).abs() > 4.5 {
        problems.push(format!("{fps:.1} fps, wanted 45 +-10 %"));
    }
    if problems.is_empty() {
        println!("g01_window: ok");
        exit.write(AppExit::Success);
    } else {
        eprintln!("g01_window: {}", problems.join("; "));
        exit.write(AppExit::error());
    }
}
