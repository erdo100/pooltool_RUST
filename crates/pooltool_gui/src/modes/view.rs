//! Port of pooltool/ani/modes/view.py
//!
//! View mode. Like `aim.rs`, this file holds what `ViewMode` needs neither the mode
//! machinery (G12) nor the scene (G11) for: the default keymap and the key
//! registrations. `view_apply_power`, `view_elevate_cue` and `view_apply_english`
//! repeat the aim mode's code line for line (the aim version adds camera
//! adjustments the view version lacks), so the arithmetic is shared:
//! [`power_step`], [`elevate_step`], [`english_step`] and [`english_follow_up`]
//! of [`crate::modes::aim`].
//!
//! PREWORK(G13): needs G11, G12: `ViewMode` (struct with `magnet_theta` and
//! `magnet_threshold`, `enter(move_active, load_prev_cam)`, `exit`, `view_task`,
//! `view_apply_power`, `view_elevate_cue`, `view_apply_english`, `_update_hud`)
//! against `BaseMode`/`ModeManager` and `SceneController`.

use crate::action::Action;

pub use super::aim::{
    ElevateStep, EnglishStep, MAGNET_THRESHOLD, elevate_step, english_follow_up, english_step,
    power_step,
};

/// `ViewMode.default_keymap`, in the order of the Python dict.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[
    (Action::aim, false),
    (Action::call_shot, false),
    (Action::fine_control, false),
    (Action::move_, false),
    (Action::stroke, false),
    (Action::quit, false),
    (Action::zoom, false),
    (Action::cam_save, false),
    (Action::cam_load, false),
    (Action::show_help, false),
    (Action::pick_ball, false),
    (Action::ball_in_hand, false),
    (Action::power, false),
    (Action::elevation, false),
    (Action::english, false),
    (Action::prev_shot, false),
    (Action::introspect, false),
    (Action::hide_cue, false),
    (Action::exec_shot, false),
];

/// The `register_keymap_event(event, action, value)` calls of `ViewMode.enter`, in
/// order.
pub const KEY_EVENTS: &[(&str, Action, bool)] = &[
    ("escape", Action::quit, true),
    ("mouse1", Action::zoom, true),
    ("mouse1-up", Action::zoom, false),
    ("a", Action::aim, true),
    ("s", Action::stroke, true),
    ("v", Action::move_, true),
    ("v-up", Action::move_, false),
    ("1", Action::cam_save, true),
    ("2", Action::cam_load, true),
    ("h", Action::show_help, true),
    ("q", Action::pick_ball, true),
    ("g", Action::ball_in_hand, true),
    ("c", Action::call_shot, true),
    ("i", Action::introspect, true),
    ("i-up", Action::introspect, false),
    ("b", Action::elevation, true),
    ("b-up", Action::hide_cue, true),
    ("e", Action::english, true),
    ("e-up", Action::hide_cue, true),
    ("x", Action::power, true),
    ("x-up", Action::hide_cue, true),
    ("p-up", Action::prev_shot, true),
    ("space", Action::exec_shot, true),
    ("space-up", Action::exec_shot, false),
];

/// What the `hide_cue` branch of `view_task` resets: the keys that are released
/// (`b-up`, `e-up`, `x-up` set `hide_cue`, which clears these three and hides the
/// cue).
pub const HIDE_CUE_CLEARS: [Action; 3] = [Action::english, Action::elevation, Action::power];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_keymap_has_the_hide_cue_and_move_actions() {
        assert_eq!(DEFAULT_KEYMAP.len(), 19);
        assert!(DEFAULT_KEYMAP.contains(&(Action::hide_cue, false)));
        assert!(DEFAULT_KEYMAP.contains(&(Action::move_, false)));
        assert_eq!(KEY_EVENTS.len(), 24);
    }
}
