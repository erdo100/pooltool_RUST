//! Port of pooltool/ani/modes/cam_load.py
//!
//! Key `2` held: nine slot buttons; the slot under the pointer when the key is
//! released is loaded into the camera, then the previous mode comes back.

use std::any::Any;
use std::sync::{Arc, Mutex};

use super::datatypes::{
    AimEnter, BaseMode, KeymapHandle, Mode, ModeArgs, ModeBase, Overlay, change_mode, last_mode,
    shared_task, slot_button_specs, with_mgr,
};
use crate::action::Action;
use crate::camera::Camera;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::task::TaskStatus;
use crate::tasks;

/// `CamLoadMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[(Action::quit, false), (Action::cam_load, true)];

/// The title of the overlay.
pub const TITLE: &str = "Release key with moused hovered over desired save slot";

/// `CamLoadMode`.
pub struct CamLoadMode {
    base: ModeBase,
    /// `self.selection`: the slot under the pointer (set by the buttons).
    selection: Arc<Mutex<Option<u32>>>,
    /// `self.cam_load_slots`: built on every `enter`.
    pub cam_load_slots: Option<Overlay>,
}

impl CamLoadMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::cam_load, DEFAULT_KEYMAP).expect("non-empty keymap"),
            selection: Arc::new(Mutex::new(None)),
            cam_load_slots: None,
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

    /// `update_load_selection(state, coords)`: what the hover bindings of the
    /// buttons do.
    pub fn update_load_selection(&self, state: Option<u32>) {
        *self.selection.lock().unwrap_or_else(|p| p.into_inner()) = state;
    }

    /// `render_camera_load_buttons()`.
    fn render_camera_load_buttons(&mut self, ctx: &mut Ctx) {
        let mut overlay = Overlay::new(ctx, TITLE, [0.0, 0.0, 0.0, 0.2], [0.0, 0.0, 0.45]);
        let existing: Vec<String> = ctx
            .global()
            .get::<Camera>()
            .map(|cam| cam.states.keys().cloned().collect())
            .unwrap_or_default();
        let specs = slot_button_specs(
            |slot| existing.contains(&format!("save_{slot}")),
            "load",
            "empty",
        );
        overlay.add_slot_buttons(ctx, specs, Arc::clone(&self.selection));
        overlay.show(ctx);
        self.cam_load_slots = Some(overlay);
    }
}

/// `cam_load_task`.
fn cam_load_task(ctx: &mut Ctx, keymap: &KeymapHandle) -> TaskStatus {
    if !keymap.index(Action::cam_load).expect("KeyError") {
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

impl BaseMode for CamLoadMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        with_mgr(ctx, |m| {
            if m.last_mode == Some(Mode::aim) {
                // FIXME Justification for this lie?
                m.last_mode = Some(Mode::view);
            }
        });

        ctx.global().mouse.mode(MouseMode::ABSOLUTE);
        self.update_load_selection(None);

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.base
            .register_keymap_event(ctx, "2", Action::cam_load, true);
        self.base
            .register_keymap_event(ctx, "2-up", Action::cam_load, false);

        self.render_camera_load_buttons(ctx);
        let keymap = self.base.keymap();
        tasks::add(ctx, "cam_load_task", move |ctx, _task| {
            cam_load_task(ctx, &keymap)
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
                cam.load_saved_state(ctx.world(), &name, true)
                    .unwrap_or_else(|e| panic!("{e}"));
            })
            .expect("the camera is registered");
        }

        tasks::remove(ctx, "cam_load_task");
        tasks::remove(ctx, "shared_task");

        ctx.global().mouse.touch();
        if let Some(overlay) = self.cam_load_slots.as_mut() {
            overlay.hide(ctx);
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
