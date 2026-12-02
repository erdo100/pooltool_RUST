//! Port of pooltool/ani/modes/shot.py
//!
//! Shot mode. Package G15; this first part is the logic that needs neither the scene
//! (G11) nor the mode manager (G12): the default keymap, the enter/exit arguments, the
//! previous/next valid shot search, the scrub step, the pause toggle, the decision made
//! when the mode is exited with `advance`, and the one-frame action priority of
//! `shot_view_task` and `shot_animation_task`.
//!
//! PREWORK(G15): needs G11/G12: the `ShotMode` struct itself (`enter`, `exit`, the two
//! tasks with their `Global` access, HUD update, `cue_avoid`, `scene.switch_to_shot`)
//! is plumbing around these functions and is written once `Scene`, `ShotPlayback` and
//! `ModeManager` exist.

use crate::action::Action;
use crate::constants::ROTATE_DOWNTIME;

/// `ShotMode.default_keymap`: every action starts released.
pub const DEFAULT_KEYMAP: [Action; 18] = [
    Action::aim,
    Action::move_,
    Action::toggle_pause,
    Action::undo_shot,
    Action::restart_ani,
    Action::quit,
    Action::zoom,
    Action::rewind,
    Action::fast_forward,
    Action::fine_control,
    Action::cam_save,
    Action::cam_load,
    Action::show_help,
    Action::close_scene,
    Action::introspect,
    Action::next_shot,
    Action::prev_shot,
    Action::parallel,
];

/// Arguments of `ShotMode.enter(build_animations, loop)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotEnter {
    pub build_animations: bool,
    pub loop_: bool,
}

/// The `key` argument of `ShotMode.exit`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShotExitKey {
    Advance,
    Reset,
    #[default]
    Soft,
}

impl ShotExitKey {
    /// The Python string (`assert key in {"advance", "reset", "soft"}`).
    pub fn value(self) -> &'static str {
        match self {
            ShotExitKey::Advance => "advance",
            ShotExitKey::Reset => "reset",
            ShotExitKey::Soft => "soft",
        }
    }
}

/// Arguments of `ShotMode.exit`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotExit {
    pub key: ShotExitKey,
}

/// `PlaybackState` as far as `toggle_pause` looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStateKind {
    Playing,
    Other,
}

/// What `toggle_pause` does to the playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Pause,
    Play,
}

/// `ShotMode.toggle_pause`: pause when playing, otherwise play.
pub fn toggle_pause(state: PlaybackStateKind) -> PauseAction {
    if state == PlaybackStateKind::Playing {
        PauseAction::Pause
    } else {
        PauseAction::Play
    }
}

/// `ShotMode._scrub_seconds`: simulation seconds one frame of rewind or fast forward
/// moves (0.008 playback seconds with fine control, else 0.03, times the speed).
pub fn scrub_seconds(fine_control: bool, speed: f64) -> f64 {
    let playback_seconds = if fine_control { 0.008 } else { 0.03 };
    playback_seconds * speed
}

/// `ShotMode._is_valid_shot`: the last system of the multisystem is only a shot to
/// navigate to when it has been simulated (otherwise it is the unplayed next shot).
/// `simulated[i]` is `multisystem[i].simulated`.
pub fn is_valid_shot(simulated: &[bool], shot_index: usize) -> bool {
    simulated[shot_index] || shot_index != simulated.len() - 1
}

/// `ShotMode._find_previous_valid_shot`: search backwards from the shot before the
/// active one, wrapping to the end; the active index when nothing is valid.
pub fn find_previous_valid_shot(simulated: &[bool], active_index: usize) -> usize {
    let len = simulated.len() as isize;
    let mut shot_index = active_index as isize - 1;
    for _ in 0..len {
        if shot_index < 0 {
            shot_index = len - 1;
        }
        if is_valid_shot(simulated, shot_index as usize) {
            return shot_index as usize;
        }
        shot_index -= 1;
    }
    active_index
}

/// `ShotMode._find_next_valid_shot`: search forwards from the shot after the active
/// one, wrapping to the start; the active index when nothing is valid.
pub fn find_next_valid_shot(simulated: &[bool], active_index: usize) -> usize {
    let len = simulated.len();
    let mut shot_index = active_index + 1;
    for _ in 0..len {
        if shot_index >= len {
            shot_index = 0;
        }
        if is_valid_shot(simulated, shot_index) {
            return shot_index;
        }
        shot_index += 1;
    }
    active_index
}

/// What `ShotMode.exit("advance")` does, decided from the state when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancePlan {
    /// `new_system_exists = multisystem[-1].simulated`: the shot is processed and a new
    /// system is appended. Otherwise the last system already is the new one.
    pub process_and_append: bool,
    /// Q-GU12: `Global.game.shot_info.game_over` after `process_and_advance` makes the
    /// exit call `change_mode(Mode.game_over)` while the caller is already inside a
    /// `change_mode(aim)`. Only decidable once the game processed the shot.
    pub rendered_is_not_latest: bool,
}

/// The branch structure of `ShotMode.exit("advance")` before the game is asked.
pub fn plan_advance(
    last_system_simulated: bool,
    active_index: usize,
    max_index: usize,
) -> AdvancePlan {
    AdvancePlan {
        process_and_append: last_system_simulated,
        rendered_is_not_latest: last_system_simulated && active_index != max_index,
    }
}

/// Q-GU12: after `process_and_advance`, the mode to change into (nested inside the
/// exit) when the game is over. `None` when the game goes on.
pub fn game_over_mode_change(game_over: bool) -> bool {
    game_over
}

/// What `ShotMode.exit("reset")` does with the rendered system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetPlan {
    /// Replaying a shot that is not the most recent: switch to the last system.
    SwitchToLatest,
    /// The most recent shot: `scene.reset_animation()`.
    ResetAnimation,
}

pub fn plan_reset(active_index: usize, len: usize) -> ResetPlan {
    if active_index != len - 1 {
        ResetPlan::SwitchToLatest
    } else {
        ResetPlan::ResetAnimation
    }
}

/// The branch `shot_view_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTaskStep {
    /// `close_scene` held: store `last_scene`, send `close-scene`, end mode, send `stop`.
    CloseScene,
    /// `aim` held or the playback finished: change to aim with exit key `advance`.
    Advance,
    ZoomViaMouse,
    MoveFixationViaMouse,
    RotateViaMouse,
    /// Nothing this frame: `mouse.touch()`.
    TouchMouse,
}

/// `ShotMode.shot_view_task` priority; `task_time` is seconds since the task was added.
pub fn view_task_step(
    close_scene: bool,
    aim: bool,
    playback_finished: bool,
    zoom: bool,
    move_: bool,
    task_time: f64,
) -> ViewTaskStep {
    if close_scene {
        ViewTaskStep::CloseScene
    } else if aim || playback_finished {
        ViewTaskStep::Advance
    } else if zoom {
        ViewTaskStep::ZoomViaMouse
    } else if move_ {
        ViewTaskStep::MoveFixationViaMouse
    } else if task_time > ROTATE_DOWNTIME {
        ViewTaskStep::RotateViaMouse
    } else {
        ViewTaskStep::TouchMouse
    }
}

/// The branch `shot_animation_task` takes in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationTaskStep {
    /// `loop = True`, `restart()`.
    Restart,
    Rewind,
    FastForward,
    /// Change to `mode_stroked_from` with exit `reset` and enter `load_prev_cam`.
    UndoShot,
    /// Clears the `parallel` flag, then toggles parallel mode.
    ToggleParallel,
    /// Clears the `prev_shot` flag, then switches shot.
    PrevShot,
    /// Clears the `next_shot` flag, then switches shot.
    NextShot,
    Nothing,
}

/// `ShotMode.shot_animation_task` priority (an `elif` chain, one branch per frame).
pub fn animation_task_step(
    restart_ani: bool,
    rewind: bool,
    fast_forward: bool,
    undo_shot: bool,
    parallel: bool,
    view_only: bool,
    prev_shot: bool,
    next_shot: bool,
) -> AnimationTaskStep {
    if restart_ani {
        AnimationTaskStep::Restart
    } else if rewind {
        AnimationTaskStep::Rewind
    } else if fast_forward {
        AnimationTaskStep::FastForward
    } else if undo_shot {
        AnimationTaskStep::UndoShot
    } else if parallel && view_only {
        AnimationTaskStep::ToggleParallel
    } else if prev_shot {
        AnimationTaskStep::PrevShot
    } else if next_shot {
        AnimationTaskStep::NextShot
    } else {
        AnimationTaskStep::Nothing
    }
}

/// Keymap events `ShotMode.enter` registers, `(event, action, value)` in order.
pub fn keymap_events(view_only: bool) -> Vec<(&'static str, Action, bool)> {
    let mut events = Vec::new();
    if view_only {
        events.push(("escape", Action::close_scene, true));
        events.push(("escape-up", Action::close_scene, false));
    } else {
        events.push(("escape", Action::quit, true));
        events.push(("a", Action::aim, true));
        events.push(("z", Action::undo_shot, true));
        events.push(("z-up", Action::undo_shot, false));
    }
    events.extend([
        ("mouse1", Action::zoom, true),
        ("mouse1-up", Action::zoom, false),
        ("v", Action::move_, true),
        ("v-up", Action::move_, false),
        ("r", Action::restart_ani, true),
        ("r-up", Action::restart_ani, false),
        ("arrow_left", Action::rewind, true),
        ("arrow_left-up", Action::rewind, false),
        ("arrow_right", Action::fast_forward, true),
        ("arrow_right-up", Action::fast_forward, false),
        ("f", Action::fine_control, true),
        ("f-up", Action::fine_control, false),
        ("1", Action::cam_save, true),
        ("2", Action::cam_load, true),
        ("h", Action::show_help, true),
        ("i", Action::introspect, true),
        ("i-up", Action::introspect, false),
        ("n-up", Action::next_shot, true),
        ("p-up", Action::prev_shot, true),
    ]);
    if view_only {
        events.push(("enter-up", Action::parallel, true));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_and_previous_skip_the_unplayed_last_system() {
        // Three played shots and the fresh, unsimulated one.
        let s = [true, true, true, false];
        assert_eq!(find_next_valid_shot(&s, 2), 0);
        assert_eq!(find_next_valid_shot(&s, 0), 1);
        assert_eq!(find_previous_valid_shot(&s, 0), 2);
        assert_eq!(find_previous_valid_shot(&s, 2), 1);
        // The last system counts when it has been simulated.
        let s = [true, true];
        assert_eq!(find_next_valid_shot(&s, 1), 0);
        assert_eq!(find_previous_valid_shot(&s, 0), 1);
    }

    #[test]
    fn single_unsimulated_system_stays_on_itself() {
        let s = [false];
        assert_eq!(find_next_valid_shot(&s, 0), 0);
        assert_eq!(find_previous_valid_shot(&s, 0), 0);
        // One simulated system: wraps onto itself.
        assert_eq!(find_next_valid_shot(&[true], 0), 0);
    }

    #[test]
    fn scrub_scales_with_speed() {
        assert_eq!(scrub_seconds(false, 1.0), 0.03);
        assert_eq!(scrub_seconds(true, 2.0), 0.016);
    }

    #[test]
    fn view_task_priority() {
        use ViewTaskStep::*;
        assert_eq!(
            view_task_step(true, true, true, true, true, 9.0),
            CloseScene
        );
        assert_eq!(view_task_step(false, true, false, true, true, 9.0), Advance);
        assert_eq!(view_task_step(false, false, true, true, true, 9.0), Advance);
        assert_eq!(
            view_task_step(false, false, false, true, true, 9.0),
            ZoomViaMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, true, 9.0),
            MoveFixationViaMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, false, 0.3),
            TouchMouse
        );
        assert_eq!(
            view_task_step(false, false, false, false, false, 0.31),
            RotateViaMouse
        );
    }

    #[test]
    fn animation_task_priority_and_parallel_needs_view_only() {
        use AnimationTaskStep::*;
        assert_eq!(
            animation_task_step(true, true, true, true, true, true, true, true),
            Restart
        );
        assert_eq!(
            animation_task_step(false, false, false, false, true, false, true, false),
            PrevShot
        );
        assert_eq!(
            animation_task_step(false, false, false, false, true, true, true, true),
            ToggleParallel
        );
        assert_eq!(
            animation_task_step(false, false, false, false, false, false, false, true),
            NextShot
        );
        assert_eq!(
            animation_task_step(false, false, false, false, false, false, false, false),
            Nothing
        );
    }

    #[test]
    fn advance_and_reset_plans() {
        let p = plan_advance(true, 0, 2);
        assert!(p.process_and_append && p.rendered_is_not_latest);
        let p = plan_advance(false, 0, 2);
        assert!(!p.process_and_append && !p.rendered_is_not_latest);
        assert_eq!(plan_reset(0, 3), ResetPlan::SwitchToLatest);
        assert_eq!(plan_reset(2, 3), ResetPlan::ResetAnimation);
        assert!(game_over_mode_change(true) && !game_over_mode_change(false));
    }

    #[test]
    fn pause_toggle_and_keymap_events() {
        assert_eq!(toggle_pause(PlaybackStateKind::Playing), PauseAction::Pause);
        assert_eq!(toggle_pause(PlaybackStateKind::Other), PauseAction::Play);
        let normal = keymap_events(false);
        let viewer = keymap_events(true);
        assert_eq!(normal[0], ("escape", Action::quit, true));
        assert_eq!(viewer[0], ("escape", Action::close_scene, true));
        assert!(normal.iter().all(|e| e.0 != "enter-up"));
        assert_eq!(viewer.last().unwrap().0, "enter-up");
        assert_eq!(ShotExitKey::default().value(), "soft");
    }
}
