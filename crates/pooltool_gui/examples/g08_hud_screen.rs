//! Package G08 acceptance on the reference machine: screen H-1, the HUD as it looks
//! in aim mode after "Start Game" (no table behind it: modes and scene belong to
//! later packages).
//!
//! No Python original. Opens the window of `PooltoolGuiPlugin` (1400x875), starts a
//! nine ball game without rules for two players, initializes the HUD, sets a cue
//! (a = 0.3, b = -0.2, theta = 12.5, V0 = 3.456), lets the game log two messages and
//! turns "ball in hand" on; the task `update_hud` does the rest in the frames that
//! follow. Writes two screenshots of the window to the PNG named by the first
//! argument (default `hud.png`, files `hud_a.png` and `hud_b.png`).
//!
//!     cargo run -p pooltool_gui --example g08_hud_screen -- out.png

#![allow(clippy::field_reassign_with_default)]

use std::cell::RefCell;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowPlugin;
use pooltool::game::datatypes::GameType;
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::cue::datatypes::Cue;
use pooltool::ruleset::datatypes::{BallInHandOptions, Player, Ruleset};
use pooltool::ruleset::get_ruleset;
use pooltool_gui::PooltoolGuiPlugin;
use pooltool_gui::hud::{Hud, set_game_access};
use pooltool_gui::panda::Ctx;
use pooltool_gui::panda::gui2d::Gui2dPlugin;
use pooltool_gui::panda::window::primary_window;

thread_local! {
    static GAME: RefCell<Option<Box<dyn Ruleset>>> = const { RefCell::new(None) };
}

fn access(f: &mut dyn FnMut(Option<&mut (dyn Ruleset + 'static)>)) {
    GAME.with(|g| f(g.borrow_mut().as_deref_mut()));
}

#[derive(Resource)]
struct Out(PathBuf);

#[derive(Resource, Default)]
struct Frames(u32);

fn main() {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("hud.png"), PathBuf::from);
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
    let mut game = get_ruleset(GameType::NINEBALL, false)(None);
    game.base_mut().players = vec![Player::new("Player 1"), Player::new("Player 2")];
    game.base_mut().score.set("Player 1", 3);
    game.base_mut().score.set("Player 2", 12);
    game.base_mut().active_idx = 1;
    game.base_mut()
        .log
        .add_msg("Player 1 breaks", "neutral", false);
    game.base_mut()
        .log
        .add_msg("Foul: cue ball scratched", "bad", false);
    game.base_mut()
        .log
        .add_msg("Ball 1 pocketed", "good", false);
    game.base_mut().shot_constraints.ball_in_hand = BallInHandOptions::ANYWHERE;
    GAME.with(|g| *g.borrow_mut() = Some(game));
    set_game_access(access);

    let mut ctx = Ctx::new(world);
    Hud::install(&mut ctx);
    ctx.slot_scope::<Hud, _>(|ctx, hud| {
        hud.init(ctx, None).expect("the HUD assets");
        let mut cue = Cue::default();
        cue.a = 0.3;
        cue.b = -0.2;
        cue.theta = 12.5;
        cue.V0 = 3.456;
        hud.update_cue(ctx, &cue, Some(&Ball::dummy("cue")))
            .expect("update_cue");
        // the help body open, as after the key `h`
        hud.toggle_help(ctx);
    });

    world.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        Camera {
            order: 0,
            clear_color: bevy::camera::ClearColorConfig::Custom(Color::srgb(0.04, 0.04, 0.04)),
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
                .unwrap_or("hud")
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
