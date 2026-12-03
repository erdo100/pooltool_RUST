//! Port of pooltool/ani/modes/__init__.py
//!
//! `all_modes`: the modes by name. Python builds it from
//! `BaseMode.__subclasses__()`, which is the order of the imports of the file
//! (alphabetical); here it is the list [`all_modes`].

pub mod aim;
pub mod ball_in_hand;
pub mod calculate;
pub mod call_shot;
pub mod cam_load;
pub mod cam_save;
pub mod datatypes;
pub mod game_over;
pub mod menu;
pub mod pick_ball;
pub mod purgatory;
pub mod shot;
pub mod stroke;
pub mod view;

pub use datatypes::{BaseMode, Mode, ModeArgs, ModeFactory, ModeManager};

/// `all_modes = {cls.name: cls for cls in BaseMode.__subclasses__()}`.
///
/// PREWORK(G12): needs G14, G15: `ball_in_hand`, `calculate`, `call_shot`,
/// `pick_ball` and `shot` are added with their factories (in the alphabetical order
/// of the Python imports) when those packages are merged; the modes of G12 and G13
/// are listed now.
pub fn all_modes() -> Vec<(Mode, ModeFactory)> {
    vec![
        (Mode::aim, aim::AimMode::factory as ModeFactory),
        (Mode::cam_load, cam_load::CamLoadMode::factory),
        (Mode::cam_save, cam_save::CamSaveMode::factory),
        (Mode::game_over, game_over::GameOverMode::factory),
        (Mode::menu, menu::MenuMode::factory),
        (Mode::purgatory, purgatory::PurgatoryMode::factory),
        (Mode::stroke, stroke::StrokeMode::factory),
        (Mode::view, view::ViewMode::factory),
    ]
}
