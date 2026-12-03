//! Port of pooltool/ani/modes/menu.py
//!
//! The menu mode: absolute mouse, the menu registry shows the current menu,
//! `escape` quits (or, with a focused input, unfocuses and resets it), `n`
//! starts a game (`enter-game`), the mouse wheel scrolls the menu by one page.
//!
//! The menus themselves are package G07. Everything the mode needs from them is
//! the trait [`MenuBackend`]; [`RegistryMenuBackend`] forwards to the registry
//! of G07.

use std::any::Any;
use std::sync::Arc;

use bevy::app::AppExit;

use super::datatypes::{BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, add_shared_task};
use crate::action::Action;
use crate::menu::_datatypes::MenuElement;
use crate::menu::MenuRegistry;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::directgui::scroll::slider_get_page_size;
use crate::panda::messenger;
use crate::panda::task::TaskStatus;
use crate::tasks;

/// `MenuMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::exit, false),
    (Action::new_game, false),
    (Action::scroll_up, false),
    (Action::scroll_down, false),
    (Action::click, false),
];

/// What the menu mode uses of `MenuRegistry` and the menu elements.
pub trait MenuBackend: Send + Sync {
    /// `MenuRegistry.get_current_menu()`: the name of the current menu.
    fn current_menu(&self, ctx: &mut Ctx) -> Option<String>;

    /// `MenuRegistry.show_menu(name)`.
    fn show_menu(&self, ctx: &mut Ctx, name: &str);

    /// `MenuRegistry.hide_all()`.
    fn hide_all(&self, ctx: &mut Ctx);

    /// The `escape` handling of the task: the first element of the current menu
    /// that is a `MenuInput` with focus loses it (`direct_entry["focus"] =
    /// False`) and resets its value (`reset_value()`); true if there was one.
    fn unfocus_input(&self, ctx: &mut Ctx) -> bool;

    /// `scroll_bar.setValue(value + pages * scroll_bar["pageSize"])` on the
    /// vertical scroll bar of the current menu's area.
    fn scroll_pages(&self, ctx: &mut Ctx, pages: i32);
}

/// P10: the dropdown of the menu whose popup is open.
fn open_dropdown(
    world: &bevy::prelude::World,
    menu: &dyn crate::menu::_datatypes::Menu,
) -> Option<crate::menu::_datatypes::MenuDropdown> {
    menu.base().elements.elements.iter().find_map(|e| match e {
        MenuElement::Dropdown(d)
            if crate::panda::directgui::option_menu::is_popup_open(world, d.dropdown.0) =>
        {
            Some(d.clone())
        }
        _ => None,
    })
}

/// The backend over the menu registry of G07 (a one-to-one forwarding).
pub struct RegistryMenuBackend;

impl MenuBackend for RegistryMenuBackend {
    fn current_menu(&self, ctx: &mut Ctx) -> Option<String> {
        MenuRegistry::get_current_menu(ctx.world()).map(|m| m.name().to_string())
    }

    fn show_menu(&self, ctx: &mut Ctx, name: &str) {
        MenuRegistry::show_menu(ctx, name).unwrap_or_else(|e| panic!("{e}"));
    }

    fn hide_all(&self, ctx: &mut Ctx) {
        MenuRegistry::hide_all(ctx);
    }

    fn unfocus_input(&self, ctx: &mut Ctx) -> bool {
        let world = ctx.world();
        let Some(menu) = MenuRegistry::get_current_menu(world) else {
            return false;
        };
        // P10: Escape closes an open dropdown popup first
        if let Some(d) = open_dropdown(world, menu) {
            d.dropdown.hide_popup_menu(world);
            return true;
        }
        let input = menu.base().elements.elements.iter().find_map(|e| match e {
            MenuElement::Input(input) if input.has_focus() => Some(input.clone()),
            _ => None,
        });
        match input {
            Some(input) => {
                input.direct_entry.set_entry_focus(world, false);
                input.reset_value(world);
                true
            }
            None => false,
        }
    }

    fn scroll_pages(&self, ctx: &mut Ctx, pages: i32) {
        let world = ctx.world();
        let Some(menu) = MenuRegistry::get_current_menu(world) else {
            return;
        };
        // P10: the wheel scrolls the open dropdown popup, not the page behind it
        if let Some(d) = open_dropdown(world, menu) {
            crate::panda::directgui::option_menu::scroll_popup(world, d.dropdown.0, pages);
            return;
        }
        let scroll_bar = menu.base().area.vertical_scroll(world);
        let page_size = slider_get_page_size(world, scroll_bar.0);
        let value = scroll_bar.get_scroll_value(world);
        scroll_bar.set_scroll_value(world, value + pages as f32 * page_size);
    }
}

/// `MenuMode`.
pub struct MenuMode {
    base: ModeBase,
    backend: Arc<dyn MenuBackend>,
}

impl MenuMode {
    pub fn new(backend: Arc<dyn MenuBackend>) -> Self {
        Self {
            base: ModeBase::new(Mode::menu, DEFAULT_KEYMAP).expect("non-empty keymap"),
            backend,
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(_ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(Arc::new(RegistryMenuBackend)))
    }
}

/// `menu_task`.
fn menu_task(ctx: &mut Ctx, keymap: &KeymapHandle, backend: &dyn MenuBackend) -> TaskStatus {
    let current_menu = backend.current_menu(ctx);
    assert!(current_menu.is_some(), "AssertionError");

    if keymap.index(Action::exit).expect("KeyError") {
        // If an input element is active, have exit unfocus and reset the input
        // state. Otherwise, exit.
        if backend.unfocus_input(ctx) {
            keymap.set(Action::exit, false);
        } else {
            // `sys.exit()`: SystemExit inside the task ends the program.
            ctx.world().write_message(AppExit::Success);
        }
    }

    if keymap.index(Action::new_game).expect("KeyError") {
        messenger::send(ctx, "enter-game", &[]);
        return TaskStatus::Done;
    }

    if keymap.index(Action::scroll_up).expect("KeyError") {
        backend.scroll_pages(ctx, -1);
        keymap.set(Action::scroll_up, false);
    }

    if keymap.index(Action::scroll_down).expect("KeyError") {
        backend.scroll_pages(ctx, 1);
        keymap.set(Action::scroll_down, false);
    }

    TaskStatus::Cont
}

impl BaseMode for MenuMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::ABSOLUTE);

        match self.backend.current_menu(ctx) {
            Some(name) => self.backend.show_menu(ctx, &name),
            None => self.backend.show_menu(ctx, "main_menu"),
        }

        self.base
            .register_keymap_event(ctx, "escape", Action::exit, true);
        self.base
            .register_keymap_event(ctx, "escape-up", Action::exit, false);
        self.base
            .register_keymap_event(ctx, "n", Action::new_game, true);
        self.base
            .register_keymap_event(ctx, "n-up", Action::new_game, false);
        self.base
            .register_keymap_event(ctx, "wheel_up", Action::scroll_up, true);
        self.base
            .register_keymap_event(ctx, "wheel_down", Action::scroll_down, true);
        self.base
            .register_keymap_event(ctx, "mouse1-up", Action::click, true);

        let keymap = self.base.keymap();
        let backend = Arc::clone(&self.backend);
        tasks::add(ctx, "menu_task", move |ctx, _task| {
            menu_task(ctx, &keymap, backend.as_ref())
        });
        let keymap = self.base.keymap();
        add_shared_task(ctx, keymap);
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        self.backend.hide_all(ctx);
        tasks::remove(ctx, "shared_task");
        tasks::remove(ctx, "menu_task");
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
