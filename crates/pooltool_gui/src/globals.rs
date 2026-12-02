//! Port of pooltool/ani/globals.py
//!
//! Python's `Global` is a namespace of shared variables: the `ShowBase`
//! globals (`clock`, `aspect2d`, `render2d`, `base`, `render`, `task_mgr`,
//! `loader`) and the variables pooltool shares between modules (`game`,
//! `mode_mgr`). In Rust the namespace is the Bevy resource [`Global`], reached
//! through [`Ctx::global`]; the runtime pieces live in
//! [`PandaRuntime`](crate::panda::PandaRuntime).
//!
//! | Python | Rust |
//! |---|---|
//! | `Global.render`, `Global.render2d`, `Global.aspect2d` | fields of [`Global`] (the `NodePath`s of the three roots) |
//! | `Global.clock` | `ctx.clock()` |
//! | `Global.task_mgr` | `ctx.runtime().task_mgr`, or `tasks::add` and friends |
//! | `Global.base.messenger`, `Global.base.accept` | `panda::messenger`, `tasks::register_event` |
//! | `Global.loader` | `panda::loader` (G03) |
//! | `Global.base.win` | [`Global::win`] |
//! | `Global.game`, `Global.mode_mgr` and the module singletons `visual`, `cam`, `mouse`, `hud`, `cue_avoid`, `multisystem` | `mouse` is a field; the others are **slots**: one typed value each, registered by the module that owns the type (`global.register(ModeManager::new(..))`) and read with `global.get::<ModeManager>()` (CONTRACT 2.11) |
//! | `Global.register_game`, `Global.register_mode_mgr` | `Global::register` |
//! | `is_showbase_initialized`, `@require_showbase` | [`is_showbase_initialized`], [`require_showbase`] |
//!
//! Slots hold one value per type, so `Global::game` is "the slot of the ruleset
//! type"; a module that needs two slots of one type wraps them in newtypes.
//! A task that needs a slot and the context at the same time takes the slot out
//! for the call ([`Global::take`], [`Global::register`]) or uses
//! [`Ctx::slot_scope`].

use std::any::{Any, TypeId};
use std::collections::HashMap;

use bevy::prelude::*;
use pooltool::error::{Error, Result};

use crate::mouse::Mouse;
use crate::panda::window::PandaWindow;
use crate::panda::{Ctx, NodePath};
use crate::settings::SystemConfig;

/// The shared state of the GUI (Python `Global` plus the module singletons
/// that are not types of other packages).
#[derive(Resource)]
pub struct Global {
    /// `Global.render`: the 3D scene root.
    pub render: NodePath,
    /// `Global.render2d`: x and z in [-1, 1].
    pub render2d: NodePath,
    /// `Global.aspect2d`: x in [-aspect, aspect] (child of `render2d`).
    pub aspect2d: NodePath,
    /// `mouse` of `ani/mouse.py`.
    pub mouse: Mouse,
    /// `Global.base.win`.
    pub win: PandaWindow,
    slots: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Global {
    /// Creates the three roots in `world`. `aspect2d` starts at the locked
    /// aspect ratio of the window (1.6).
    pub fn new(world: &mut World) -> Self {
        let render = NodePath::new_root(world, "render");
        let render2d = NodePath::new_root(world, "render2d");
        let aspect2d = render2d.attach_new_node(world, "aspect2d");
        let config = SystemConfig::default();
        let win = PandaWindow::new(config.window_width, config.window_height());
        aspect2d.set_scale(world, aspect2d_scale(win.size()));
        Self {
            render,
            render2d,
            aspect2d,
            mouse: Mouse::new(),
            win,
            slots: HashMap::new(),
        }
    }

    /// `Global.register_game(game)`, `Global.register_mode_mgr(mode_mgr)`, and
    /// the singleton assignments: stores `value` in the slot of its type.
    pub fn register<T: Any + Send + Sync>(&mut self, value: T) {
        self.slots.insert(TypeId::of::<T>(), Box::new(value));
    }

    /// The slot of type `T` (Python: the attribute is `None` before registration).
    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.slots
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref())
    }

    pub fn get_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.slots
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut())
    }

    /// Takes the value out of its slot (for a call that also needs the context).
    pub fn take<T: Any + Send + Sync>(&mut self) -> Option<T> {
        self.slots
            .remove(&TypeId::of::<T>())
            .and_then(|b| b.downcast().ok())
            .map(|b| *b)
    }

    /// Hands the window requests of the mouse to the window now (they are also
    /// handed over at the end of every frame).
    pub fn flush_mouse_requests(&mut self) {
        for request in self.mouse.requests.drain(..) {
            self.win.request_properties(request);
        }
    }
}

impl Ctx<'_> {
    /// Runs `f` with the slot of type `T` taken out and put back afterwards
    /// (unless `f` registered a new value meanwhile). Returns `None` when the
    /// slot is empty.
    pub fn slot_scope<T: Any + Send + Sync, R>(
        &mut self,
        f: impl FnOnce(&mut Ctx, &mut T) -> R,
    ) -> Option<R> {
        let mut value = self.global().take::<T>()?;
        let result = f(self, &mut value);
        let mut global = self.global();
        if global.get::<T>().is_none() {
            global.register(value);
        }
        Some(result)
    }
}

/// The scale of `aspect2d` for a window of `size` pixels, as Panda's
/// `ShowBase.adjustWindowAspectRatio` sets it: `(1 / aspect, 1, 1)` for a window
/// wider than tall, `(1, aspect, aspect)` otherwise.
pub fn aspect2d_scale(size: (u32, u32)) -> Vec3 {
    let aspect = size.0 as f32 / size.1 as f32;
    if aspect < 1.0 {
        Vec3::new(1.0, aspect, aspect)
    } else {
        Vec3::new(1.0 / aspect, 1.0, 1.0)
    }
}

/// Re-applies [`aspect2d_scale`] after the window changed size.
pub fn update_aspect2d(ctx: &mut Ctx) {
    let (aspect2d, size) = {
        let g = ctx.global();
        (g.aspect2d, g.win.size())
    };
    aspect2d.set_scale(ctx.world(), aspect2d_scale(size));
}

/// `is_showbase_initialized()`: the runtime exists in this world.
pub fn is_showbase_initialized(world: &World) -> bool {
    world.contains_resource::<Global>()
}

/// `@require_showbase`: the `ConfigError` of the original when no runtime exists.
pub fn require_showbase(world: &World, function: &str) -> Result<()> {
    if is_showbase_initialized(world) {
        return Ok(());
    }
    Err(Error::Config(format!(
        "ShowBase instance has not been initialized, but a function has been called that \
         requires it: '{function}'."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect2d_has_the_locked_aspect() {
        let mut world = World::new();
        let g = Global::new(&mut world);
        assert_eq!(g.aspect2d.get_scale(&world), Vec3::new(1.0 / 1.6, 1.0, 1.0));
        assert_eq!(aspect2d_scale((800, 1000)), Vec3::new(1.0, 0.8, 0.8));
    }

    #[test]
    fn slots_hold_one_value_per_type() {
        struct Mode(u8);
        let mut world = World::new();
        let mut g = Global::new(&mut world);
        assert!(g.get::<Mode>().is_none());
        g.register(Mode(1));
        g.register(Mode(2));
        assert_eq!(g.get::<Mode>().unwrap().0, 2);
        assert_eq!(g.take::<Mode>().unwrap().0, 2);
        assert!(g.take::<Mode>().is_none());
    }

    #[test]
    fn require_showbase_names_the_function() {
        let world = World::new();
        let err = require_showbase(&world, "has").unwrap_err();
        assert_eq!(err.python_name(), "ConfigError");
        assert!(err.to_string().contains("'has'"));
    }
}
