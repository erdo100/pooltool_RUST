//! Port of pooltool/ani/menu/menus/settings.py
//!
//! The settings menu: one element for every graphics setting that has a display
//! type.

use std::sync::Arc;

use bevy::prelude::*;
use pooltool::config::{GraphicsConfig, settings};
use pooltool::error::Result;

use crate::menu::_datatypes::{
    BaseMenu, Menu, MenuBackButton, MenuElement, MenuHeader, MenuTitle, TITLE_FONT, raise,
};
use crate::menu::_factory::{create_elements_from_dataclass, python_int_of_float};
use crate::menu::_registry::MenuNavigator;
use crate::panda::Ctx;
use crate::panda::directgui::widget::{Command, Extra, widget};
use crate::panda::messenger::EventParam;

/// `SettingsMenu.name`.
pub const NAME: &str = "settings";

/// The part of `_fps_wrap` that runs before the wrapped command: values below 5
/// become `"5"`.
///
/// Upstream quirk (`settings.py:11-17`): `int(float(value))` runs before the
/// field's own error handling, so text that is not a number raises out of the
/// entry callback instead of showing "Error. Not an integer."
///
/// # Errors
///
/// The `ValueError` (or `OverflowError`) of `int(float(value))`.
pub fn clamp_fps_value(value: &str) -> Result<String> {
    if python_int_of_float(value)? < 5 {
        return Ok("5".to_string());
    }
    Ok(value.to_string())
}

/// `_fps_wrap(func)`: clamps the value, runs the command, and sets the frame
/// rate of the clock to the setting that the command wrote.
fn fps_wrap(func: Command) -> Command {
    Arc::new(move |ctx, args| {
        let value = match args.first() {
            Some(EventParam::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let value = clamp_fps_value(&value).unwrap_or_else(|e| raise(&e));
        func(ctx, &[EventParam::Str(value)]);
        let fps = settings().graphics().unwrap_or_else(|e| raise(&e)).fps;
        ctx.clock().set_frame_rate(fps as f64);
    })
}

/// `SettingsMenu(BaseMenu)`.
pub struct SettingsMenu {
    base: BaseMenu,
    pub title: MenuTitle,
    pub back_button: MenuBackButton,
    skip_fields: Vec<&'static str>,
}

impl SettingsMenu {
    /// `SettingsMenu()`: builds the backdrop, the scrolled area, the title and the
    /// back button.
    pub fn new(world: &mut World) -> Self {
        Self::without_fields(world, &[])
    }

    /// A settings menu that leaves out the named fields. Python has no such thing;
    /// the tests use it to leave out the two carom fields of deviation D1 and so
    /// to compare the layout with Python's.
    pub fn without_fields(world: &mut World, skip: &[&'static str]) -> Self {
        let base = BaseMenu::new(world, NAME).expect("`name` is declared");
        let title = MenuTitle::create(world, "Settings", TITLE_FONT);
        let back_button = MenuBackButton::create(world, MenuNavigator::go_to_menu("main_menu"));
        Self {
            base,
            title,
            back_button,
            skip_fields: skip.to_vec(),
        }
    }
}

impl Menu for SettingsMenu {
    fn base(&self) -> &BaseMenu {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseMenu {
        &mut self.base
    }

    fn populate(&mut self, world: &mut World) {
        self.base.add_back_button(world, &self.back_button);
        self.base.add_title(world, &self.title);

        let header = MenuHeader::create(world, "Graphics", TITLE_FONT);
        self.base.add_header(world, &header);
        let graphics = settings().graphics().unwrap_or_else(|e| raise(&e));
        let mut ctx = Ctx::new(world);
        let base = &mut self.base;
        create_elements_from_dataclass(
            &mut ctx,
            &graphics,
            GraphicsConfig::fields(),
            &self.skip_fields,
            |ctx, element, field| {
                if field.name == "fps" {
                    // Patch the FPS function
                    if let MenuElement::Input(input) = &element {
                        patch_fps(ctx, input.direct_entry);
                    }
                }
                base.add_element(ctx.world(), &element)
                    .unwrap_or_else(|e| raise(&e));
            },
        );
    }
}

/// `entry["command"] = _fps_wrap(entry["command"])`.
fn patch_fps(ctx: &mut Ctx, entry: crate::panda::directgui::widget::Widget) {
    let world = ctx.world();
    let command = match &widget(world, entry.0).extra {
        Extra::Entry(c) => c.command.clone(),
        _ => None,
    };
    if let Some(command) = command {
        entry.set_entry_command(world, Some(fps_wrap(command)));
    }
}
