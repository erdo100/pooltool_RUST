//! Port of pooltool/ani/menu/menus/main_menu.py
//!
//! The main menu: a title and the buttons "New Game", "Settings" and "Quit".

use std::sync::Arc;

use bevy::prelude::*;

use crate::menu::_datatypes::{
    BUTTON_FONT, BaseMenu, Menu, MenuButton, MenuCommand, MenuTitle, TITLE_FONT,
};
use crate::menu::_registry::MenuNavigator;

/// `MainMenu.name`.
pub const NAME: &str = "main_menu";

/// `MainMenu(BaseMenu)`.
pub struct MainMenu {
    base: BaseMenu,
    pub title: MenuTitle,
    pub new_game_button: MenuButton,
    pub settings_button: MenuButton,
    pub quit_button: MenuButton,
}

impl MainMenu {
    /// `MainMenu()`: builds the backdrop, the scrolled area and the elements.
    pub fn new(world: &mut World) -> Self {
        let base = BaseMenu::new(world, NAME).expect("`name` is declared");
        let title = MenuTitle::create(world, "Main Menu", TITLE_FONT);
        let new_game_button = MenuButton::create(
            world,
            "New Game",
            MenuNavigator::go_to_menu("game_setup"),
            "Play some pool. Shortcut: n",
            BUTTON_FONT,
        );
        let settings_button = MenuButton::create(
            world,
            "Settings",
            MenuNavigator::go_to_menu("settings"),
            "View and edit available settings.",
            BUTTON_FONT,
        );
        let quit: MenuCommand = Arc::new(MenuNavigator::quit_application);
        let quit_button = MenuButton::create(
            world,
            "Quit",
            quit,
            "Closes pooltool. Shortcut: esc",
            BUTTON_FONT,
        );
        Self {
            base,
            title,
            new_game_button,
            settings_button,
            quit_button,
        }
    }
}

impl Menu for MainMenu {
    fn base(&self) -> &BaseMenu {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseMenu {
        &mut self.base
    }

    fn populate(&mut self, world: &mut World) {
        self.base.add_title(world, &self.title);
        self.base.add_button(world, &self.new_game_button);
        self.base.add_button(world, &self.settings_button);
        self.base.add_button(world, &self.quit_button);
    }
}
