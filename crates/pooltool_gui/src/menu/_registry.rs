//! Port of pooltool/ani/menu/_registry.py
//!
//! `MenuRegistry` (the registered menus and the menu on show) and
//! `MenuNavigator` (the commands of the buttons).
//!
//! Python keeps both in class variables. Here the registry is the Bevy resource
//! [`MenuRegistry`]; every function takes the [`Ctx`] (or the `World`) that the
//! menus build their widgets in. A class becomes a constructor function:
//! `register(menu_class)` is [`MenuRegistry::register`] with the name and a
//! `fn(&mut World) -> Box<dyn Menu>`.
//!
//! `MenuNavigator.quit_application()` is `sys.exit()`: nothing else of the
//! program runs after it. The port inserts the resource [`QuitRequested`] (what
//! the mode machinery and the tests look at) and, when the app has the message
//! queue of `AppExit`, writes `AppExit::Success`.

use bevy::app::AppExit;
use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::error::{Error, Result};

use super::_datatypes::{Menu, MenuCommand, raise};
use super::menus::game_setup::GameSetupMenu;
use super::menus::main_menu::MainMenu;
use super::menus::settings::SettingsMenu;
use crate::panda::messenger;
use crate::panda::{Ctx, PandaRuntime};

/// Creates the menu of a registered name (the menu class of Python).
pub type MenuConstructor = fn(&mut World) -> Box<dyn Menu>;

/// `sys.exit()` was called by a menu.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct QuitRequested;

/// `MenuRegistry`: `_menus` and `_current_menu`. A new registry holds the three
/// menus that `menu/__init__.py` registers when it is imported.
#[derive(Resource)]
pub struct MenuRegistry {
    menus: IndexMap<String, MenuConstructor>,
    current_menu: Option<Box<dyn Menu>>,
}

impl Default for MenuRegistry {
    fn default() -> Self {
        let mut registry = Self {
            menus: IndexMap::new(),
            current_menu: None,
        };
        registry.menus.insert("game_setup".to_string(), |w| {
            Box::new(GameSetupMenu::new(w))
        });
        registry
            .menus
            .insert("main_menu".to_string(), |w| Box::new(MainMenu::new(w)));
        registry
            .menus
            .insert("settings".to_string(), |w| Box::new(SettingsMenu::new(w)));
        registry
    }
}

fn registry_mut(world: &mut World) -> Mut<'_, MenuRegistry> {
    world.get_resource_or_insert_with(MenuRegistry::default)
}

impl MenuRegistry {
    /// `register(menu_class)`: `_menus[menu_class.name] = menu_class`.
    pub fn register(world: &mut World, name: &str, constructor: MenuConstructor) {
        registry_mut(world)
            .menus
            .insert(name.to_string(), constructor);
    }

    /// `get_menu_class(name)`.
    ///
    /// # Errors
    ///
    /// `KeyError` for a name that is not registered.
    pub fn get_menu_class(world: &mut World, name: &str) -> Result<MenuConstructor> {
        registry_mut(world)
            .menus
            .get(name)
            .copied()
            .ok_or_else(|| Error::Key(format!("Menu '{name}' not registered")))
    }

    /// `create_menu(name)`: a new instance, which builds its backdrop and its
    /// scrolled area.
    pub fn create_menu(world: &mut World, name: &str) -> Result<Box<dyn Menu>> {
        let constructor = Self::get_menu_class(world, name)?;
        Ok(constructor(world))
    }

    /// `show_menu(name)`: hides the menu on show, creates a fresh instance of the
    /// named one and shows it.
    ///
    /// # Errors
    ///
    /// `KeyError` for a name that is not registered; the menu on show has been
    /// hidden by then, as in Python.
    pub fn show_menu(ctx: &mut Ctx, name: &str) -> Result<()> {
        let world = ctx.world();
        let current = registry_mut(world).current_menu.take();
        if let Some(mut menu) = current {
            menu.hide(world);
            registry_mut(world).current_menu = Some(menu);
        }
        let menu = Self::create_menu(world, name)?;
        Self::show(ctx, menu);
        Ok(())
    }

    /// `_current_menu = menu; menu.show()` for a menu that was built by hand.
    pub fn show(ctx: &mut Ctx, menu: Box<dyn Menu>) {
        let world = ctx.world();
        registry_mut(world).current_menu = None;
        let mut menu = menu;
        menu.show(world);
        registry_mut(world).current_menu = Some(menu);
    }

    /// `hide_all()`.
    pub fn hide_all(ctx: &mut Ctx) {
        let world = ctx.world();
        let current = registry_mut(world).current_menu.take();
        if let Some(mut menu) = current {
            menu.hide(world);
        }
    }

    /// `get_current_menu()`.
    pub fn get_current_menu(world: &World) -> Option<&dyn Menu> {
        world
            .get_resource::<MenuRegistry>()
            .and_then(|r| r.current_menu.as_deref())
    }

    /// The same, for a caller that changes the menu on show.
    pub fn get_current_menu_mut(world: &mut World) -> Option<&mut (dyn Menu + 'static)> {
        world
            .get_resource_mut::<MenuRegistry>()
            .and_then(|r| r.into_inner().current_menu.as_deref_mut())
    }

    /// The names that are registered, in the order of registration.
    pub fn names(world: &mut World) -> Vec<String> {
        registry_mut(world).menus.keys().cloned().collect()
    }
}

/// `MenuNavigator`: the commands of the buttons.
pub struct MenuNavigator;

impl MenuNavigator {
    /// `go_to_menu(menu_name)`: a command that shows that menu. A name that is not
    /// registered is a `KeyError` that leaves the event handler.
    pub fn go_to_menu(menu_name: &str) -> MenuCommand {
        let menu_name = menu_name.to_string();
        std::sync::Arc::new(move |ctx: &mut Ctx| {
            if let Err(e) = MenuRegistry::show_menu(ctx, &menu_name) {
                raise(&e)
            }
        })
    }

    /// `quit_application()`: `sys.exit()`.
    pub fn quit_application(ctx: &mut Ctx) {
        let world = ctx.world();
        world.insert_resource(QuitRequested);
        if let Some(mut exits) = world.get_resource_mut::<Messages<AppExit>>() {
            exits.write(AppExit::Success);
        }
    }

    /// `enter_game()`: `Global.base.messenger.send("enter-game")`.
    pub fn enter_game(ctx: &mut Ctx) {
        let _ = ctx.world().resource::<PandaRuntime>();
        messenger::send(ctx, "enter-game", &[]);
    }
}
