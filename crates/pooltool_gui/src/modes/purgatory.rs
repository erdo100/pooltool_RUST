//! Port of pooltool/ani/modes/purgatory.py
//!
//! A transitionary mode when the window has become inactive: entered when the
//! window loses the foreground, left by a click on the window (alt-tabbing back
//! is not enough, so a mouse that a relative mode froze cannot get stuck). While
//! the window is inactive a low frame rate (`graphics.fps_inactive`) is asked
//! for, while it is active the standard one (`graphics.fps`).

use std::any::Any;
use std::sync::{Arc, Mutex};

use super::datatypes::{
    BaseMode, Mode, ModeArgs, ModeBase, Overlay, change_mode, last_mode, shared_task,
};
use crate::action::Action;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::tasks;

/// `PurgatoryMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[(Action::regain_control, false)];

/// `(settings.graphics.fps, settings.graphics.fps_inactive)`.
///
/// Reads the settings of the core crate (the menu writes them there). A file
/// that cannot be read gives the defaults, 45 and 5.
pub fn graphics_fps() -> (f64, f64) {
    match pooltool::config::settings().graphics() {
        Ok(g) => (g.fps as f64, g.fps_inactive as f64),
        Err(_) => (45.0, 5.0),
    }
}

/// `PurgatoryMode`.
pub struct PurgatoryMode {
    base: ModeBase,
    /// `self.is_window_active`: `None` until the first look at the window; it
    /// survives leaving and entering the mode, as the attribute does.
    is_window_active: Arc<Mutex<Option<bool>>>,
    /// `self.dim_overlay`.
    pub dim_overlay: Overlay,
}

impl PurgatoryMode {
    /// `PurgatoryMode(scene)`: builds the "Click to continue..." overlay, hidden.
    pub fn new(ctx: &mut Ctx) -> Self {
        let mut dim_overlay = Overlay::new(
            ctx,
            "Click to continue...",
            [0.0, 0.0, 0.0, 0.4],
            [0.0, 0.0, -0.2],
        );
        dim_overlay.hide(ctx);
        Self {
            base: ModeBase::new(Mode::purgatory, DEFAULT_KEYMAP).expect("non-empty keymap"),
            is_window_active: Arc::new(Mutex::new(None)),
            dim_overlay,
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.is_window_active`.
    pub fn is_window_active(&self) -> Option<bool> {
        *self
            .is_window_active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }
}

/// `purgatory_task`.
fn purgatory_task(
    ctx: &mut Ctx,
    keymap: &super::datatypes::KeymapHandle,
    is_window_active: &Mutex<Option<bool>>,
) -> TaskStatus {
    if keymap.index(Action::regain_control).expect("KeyError") {
        // `change_mode(None)` is an `AssertionError` in Python.
        let last = last_mode(ctx).expect("AssertionError: assert mode in Mode");
        change_mode(ctx, last, ModeArgs::none(), ModeArgs::none());
    }

    let active = ctx.global().win.foreground;

    let mut known = is_window_active.lock().unwrap_or_else(|p| p.into_inner());
    if *known != Some(active) {
        // The state of the window has changed. Time to update the FPS
        let (fps, fps_inactive) = graphics_fps();
        ctx.clock()
            .set_frame_rate(if active { fps } else { fps_inactive });

        // Update status
        *known = Some(active);
    }

    TaskStatus::Cont
}

impl BaseMode for PurgatoryMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::ABSOLUTE);
        self.dim_overlay.show(ctx);

        self.base
            .register_keymap_event(ctx, "mouse1-up", Action::regain_control, true);
        self.base
            .register_keymap_event(ctx, "mouse1-down", Action::regain_control, false);

        let keymap = self.base.keymap();
        let active = Arc::clone(&self.is_window_active);
        tasks::add(ctx, "purgatory_task", move |ctx, _task| {
            purgatory_task(ctx, &keymap, &active)
        });
        let keymap = self.base.keymap();
        tasks::add(ctx, "shared_task", move |ctx, _task| {
            shared_task(ctx, &keymap)
        });
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        tasks::remove(ctx, "shared_task");
        tasks::remove(ctx, "purgatory_task");

        // Set the framerate to pre-purgatory levels
        ctx.clock().set_frame_rate(graphics_fps().0);

        self.dim_overlay.hide(ctx);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
