//! Port of pooltool/ani/modes/menu.py
//!
//! The menu mode: absolute mouse, the menu registry shows the current menu,
//! `escape` quits (or, with a focused input, unfocuses and resets it), `n`
//! starts a game (`enter-game`), the mouse wheel scrolls the menu by one page.
//!
//! The menus themselves are package G07. Everything the mode needs from them is
//! the trait [`MenuBackend`]; [`PreworkMenuBackend`] stands in until G07 is
//! merged.

use std::any::Any;
use std::sync::Arc;

use bevy::app::AppExit;

use super::datatypes::{BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, shared_task};
use crate::action::Action;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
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
///
/// PREWORK(G12): needs G07 (`menu::MenuRegistry`, `MenuInput`): the real agent
/// implements this trait over the registry (a one-to-one forwarding) and makes
/// it the default of [`MenuMode::factory`].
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

/// The stand-in for the menus of G07: no menu exists.
pub struct PreworkMenuBackend;

impl MenuBackend for PreworkMenuBackend {
    fn current_menu(&self, _ctx: &mut Ctx) -> Option<String> {
        None
    }

    fn show_menu(&self, _ctx: &mut Ctx, _name: &str) {}

    fn hide_all(&self, _ctx: &mut Ctx) {}

    fn unfocus_input(&self, _ctx: &mut Ctx) -> bool {
        false
    }

    fn scroll_pages(&self, _ctx: &mut Ctx, _pages: i32) {}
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
    /// PREWORK(G12): needs G07: pass the registry backend instead of the stand-in.
    pub fn factory(_ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(Arc::new(PreworkMenuBackend)))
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
        tasks::add(ctx, "shared_task", move |ctx, _task| {
            shared_task(ctx, &keymap)
        });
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
