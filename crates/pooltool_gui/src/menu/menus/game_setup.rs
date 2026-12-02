//! Port of pooltool/ani/menu/menus/game_setup.py
//!
//! The "New Game" menu: a button that starts the game and the gameplay options.

use std::sync::Arc;

use bevy::prelude::*;
use pooltool::config::{GameplayConfig, settings};

use crate::menu::_datatypes::{
    BUTTON_FONT, BaseMenu, Menu, MenuBackButton, MenuButton, MenuCommand, MenuElement, MenuHeader,
    MenuTitle, TITLE_FONT, raise,
};
use crate::menu::_factory::create_elements_from_dataclass;
use crate::menu::_registry::MenuNavigator;
use crate::panda::Ctx;

/// `GameSetupMenu.name`.
pub const NAME: &str = "game_setup";

/// `GameSetupMenu(BaseMenu)`.
pub struct GameSetupMenu {
    base: BaseMenu,
    pub title: MenuTitle,
    pub back_button: MenuBackButton,
    pub play_now_button: MenuButton,
}

impl GameSetupMenu {
    /// `GameSetupMenu()`: builds the backdrop, the scrolled area, the title, the
    /// back button and the "Start Game" button.
    pub fn new(world: &mut World) -> Self {
        let base = BaseMenu::new(world, NAME).expect("`name` is declared");
        let title = MenuTitle::create(world, "New Game", TITLE_FONT);
        let back_button = MenuBackButton::create(world, MenuNavigator::go_to_menu("main_menu"));
        let enter_game: MenuCommand = Arc::new(MenuNavigator::enter_game);
        let play_now_button = MenuButton::create(
            world,
            "Start Game",
            enter_game,
            "Enter the game with the currently selected settings",
            BUTTON_FONT,
        );
        Self {
            base,
            title,
            back_button,
            play_now_button,
        }
    }
}

impl Menu for GameSetupMenu {
    fn base(&self) -> &BaseMenu {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseMenu {
        &mut self.base
    }

    fn populate(&mut self, world: &mut World) {
        self.base.add_back_button(world, &self.back_button);

        self.base.add_title(world, &self.title);
        let header = MenuHeader::create(world, "Play", TITLE_FONT);
        self.base.add_header(world, &header);
        self.base.add_button(world, &self.play_now_button);

        let header = MenuHeader::create(world, "Game Options", TITLE_FONT);
        self.base.add_header(world, &header);
        let gameplay = settings().gameplay().unwrap_or_else(|e| raise(&e));
        let mut ctx = Ctx::new(world);
        let base = &mut self.base;
        create_elements_from_dataclass(
            &mut ctx,
            &gameplay,
            GameplayConfig::fields(),
            &[],
            |ctx, element, _field| add_element(base, ctx, &element),
        );
    }
}

fn add_element(base: &mut BaseMenu, ctx: &mut Ctx, element: &MenuElement) {
    base.add_element(ctx.world(), element)
        .unwrap_or_else(|e| raise(&e));
}
