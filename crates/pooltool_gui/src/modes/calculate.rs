//! Port of pooltool/ani/modes/calculate.py
//!
//! Calculate mode. Package G15; this part is the logic that needs neither the scene
//! (G11) nor the mode manager (G12). The simulation thread, the overlay and the
//! `CalculateMode` struct are plumbing.
//!
//! PREWORK(G15): needs G11/G12: `CalculateMode` (`enter`/`exit`, `run_simulation` on a
//! `std::thread` over a clone of the active `System`, `shot_sim_overlay` text overlay
//! "Calculating shot...", `Global.mode_mgr.change_mode(Mode.shot, build_animations)`).

use crate::action::Action;
use crate::constants::ROTATE_DOWNTIME;

/// `CalculateMode.default_keymap`.
pub const DEFAULT_KEYMAP: [(Action, bool); 4] = [
    (Action::move_, false),
    (Action::quit, false),
    (Action::zoom, false),
    (Action::show_help, false),
];

/// Title of the overlay shown after a quarter second.
pub const OVERLAY_TITLE: &str = "Calculating shot...";

/// Seconds after which the overlay appears (`task.time > 0.25`).
pub const OVERLAY_DELAY: f64 = 0.25;

/// Keymap events `CalculateMode.enter` registers, in order.
pub const KEYMAP_EVENTS: [(&str, Action, bool); 7] = [
    ("escape", Action::quit, true),
    ("mouse1", Action::zoom, true),
    ("mouse1-up", Action::zoom, false),
    ("a", Action::aim, true),
    ("v", Action::move_, true),
    ("v-up", Action::move_, false),
    ("h", Action::show_help, true),
];

/// The branch `calculate_view_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalculateStep {
    pub kind: CalculateStepKind,
    /// The overlay is shown this frame (only in the rotate branch, after 0.25 s).
    pub show_overlay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalculateStepKind {
    /// The `run_simulation` task is gone: change to shot mode with `build_animations`.
    ChangeToShot,
    ZoomViaMouse,
    MoveFixationViaMouse,
    /// Within the downtime: `mouse.touch()` instead of rotating.
    TouchMouse,
    RotateViaMouse,
}

/// `CalculateMode.calculate_view_task`.
pub fn calculate_view_step(
    simulation_running: bool,
    zoom: bool,
    move_: bool,
    task_time: f64,
) -> CalculateStep {
    let (kind, show_overlay) = if !simulation_running {
        (CalculateStepKind::ChangeToShot, false)
    } else if zoom {
        (CalculateStepKind::ZoomViaMouse, false)
    } else if move_ {
        (CalculateStepKind::MoveFixationViaMouse, false)
    } else {
        let kind = if task_time < ROTATE_DOWNTIME {
            CalculateStepKind::TouchMouse
        } else {
            CalculateStepKind::RotateViaMouse
        };
        (kind, task_time > OVERLAY_DELAY)
    };
    CalculateStep { kind, show_overlay }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CalculateStepKind::*;

    #[test]
    fn finished_simulation_wins() {
        assert_eq!(
            calculate_view_step(false, true, true, 0.0).kind,
            ChangeToShot
        );
    }

    #[test]
    fn zoom_before_move_and_no_overlay_there() {
        let s = calculate_view_step(true, true, true, 1.0);
        assert_eq!((s.kind, s.show_overlay), (ZoomViaMouse, false));
        let s = calculate_view_step(true, false, true, 1.0);
        assert_eq!((s.kind, s.show_overlay), (MoveFixationViaMouse, false));
    }

    #[test]
    fn downtime_touches_and_overlay_after_a_quarter_second() {
        let s = calculate_view_step(true, false, false, 0.1);
        assert_eq!((s.kind, s.show_overlay), (TouchMouse, false));
        // 0.25 < t < 0.3 touches the mouse but already shows the overlay.
        let s = calculate_view_step(true, false, false, 0.28);
        assert_eq!((s.kind, s.show_overlay), (TouchMouse, true));
        let s = calculate_view_step(true, false, false, 0.3);
        assert_eq!((s.kind, s.show_overlay), (RotateViaMouse, true));
    }

    #[test]
    fn keymap_registration() {
        assert_eq!(KEYMAP_EVENTS[0], ("escape", Action::quit, true));
        assert_eq!(DEFAULT_KEYMAP.len(), 4);
    }
}
