//! Port of pooltool/ani/modes/cam_save.py
//!
//! Key `1` held: nine slot buttons; the slot under the pointer when the key is
//! released receives the current camera state, then the previous mode comes back.

use std::any::Any;
use std::sync::{Arc, Mutex};

use super::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, Overlay, change_mode, last_mode,
    shared_task, slot_button_specs,
};
use crate::action::Action;
use crate::camera::Camera;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::tasks;

/// `CamSaveMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[(Action::quit, false), (Action::cam_save, true)];

/// The title of the overlay.
pub const TITLE: &str = "Release key with moused hovered over desired save slot";

/// `CamSaveMode`.
pub struct CamSaveMode {
    base: ModeBase,
    /// `self.selection` (Python deletes it in `exit`; here it is reset by `enter`).
    selection: Arc<Mutex<Option<u32>>>,
    /// `self.cam_save_slots`: built on every `enter`.
    pub cam_save_slots: Option<Overlay>,
}

impl CamSaveMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::cam_save, DEFAULT_KEYMAP).expect("non-empty keymap"),
            selection: Arc::new(Mutex::new(None)),
            cam_save_slots: None,
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `self.selection`.
    pub fn selection(&self) -> Option<u32> {
        *self.selection.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `update_save_selection(state, coords)`: what the hover bindings of the
    /// buttons do.
    pub fn update_save_selection(&self, state: Option<u32>) {
        *self.selection.lock().unwrap_or_else(|p| p.into_inner()) = state;
    }

    /// `render_camera_save_buttons()`.
    fn render_camera_save_buttons(&mut self, ctx: &mut Ctx) {
        let mut overlay = Overlay::new(ctx, TITLE, [0.0, 0.0, 0.0, 0.2], [0.0, 0.0, 0.45]);
        let existing: Vec<String> = ctx
            .global()
            .get::<Camera>()
            .map(|cam| cam.states.keys().cloned().collect())
            .unwrap_or_default();
        let specs = slot_button_specs(
            |slot| existing.contains(&format!("save_{slot}")),
            "replace",
            "write",
        );
        overlay.add_slot_buttons(ctx, specs, Arc::clone(&self.selection));
        overlay.show(ctx);
        self.cam_save_slots = Some(overlay);
    }
}

/// `cam_save_task`.
fn cam_save_task(ctx: &mut Ctx, keymap: &KeymapHandle) -> TaskStatus {
    if !keymap.index(Action::cam_save).expect("KeyError") {
        let last = last_mode(ctx).expect("AssertionError: assert mode in Mode");
        let enter_args = if last == Mode::aim {
            ModeArgs::new(AimEnter {
                load_prev_cam: true,
            })
        } else {
            ModeArgs::none()
        };
        change_mode(ctx, last, ModeArgs::none(), enter_args);
    }

    TaskStatus::Cont
}

impl BaseMode for CamSaveMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::ABSOLUTE);
        self.update_save_selection(None);

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.base
            .register_keymap_event(ctx, "1", Action::cam_save, true);
        self.base
            .register_keymap_event(ctx, "1-up", Action::cam_save, false);

        self.render_camera_save_buttons(ctx);
        let keymap = self.base.keymap();
        tasks::add(ctx, "cam_save_task", move |ctx, _task| {
            cam_save_task(ctx, &keymap)
        });
        let keymap = self.base.keymap();
        tasks::add(ctx, "shared_task", move |ctx, _task| {
            shared_task(ctx, &keymap)
        });
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        if let Some(selection) = self.selection() {
            let name = format!("save_{selection}");
            ctx.slot_scope::<Camera, _>(|ctx, cam| {
                cam.store_state(ctx.world(), &name, true)
                    .unwrap_or_else(|e| panic!("{e}"));
            })
            .expect("the camera is registered");
        }

        tasks::remove(ctx, "cam_save_task");
        tasks::remove(ctx, "shared_task");

        ctx.global().mouse.touch();
        if let Some(overlay) = self.cam_save_slots.as_mut() {
            overlay.hide(ctx);
        }
        self.update_save_selection(None);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
