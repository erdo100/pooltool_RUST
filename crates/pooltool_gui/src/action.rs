//! Port of pooltool/ani/action.py
//!
//! `Action` is a `StrEnum` with `auto()` values, so every value is the lower-case
//! name of its member. The keymaps of the modes are dictionaries keyed by it.

use pooltool::str_enum;

str_enum! {
    /// `Action`: what a key or a mouse button asks a mode to do.
    pub enum Action {
        aim = "aim",
        rotate_cue_left = "rotate_cue_left",
        rotate_cue_right = "rotate_cue_right",
        exit = "exit",
        power = "power",
        elevation = "elevation",
        english = "english",
        fine_control = "fine_control",
        exec_shot = "exec_shot",
        call_shot = "call_shot",
        ball_in_hand = "ball_in_hand",
        adjust_head = "adjust_head",
        move_ = "move",
        prev_shot = "prev_shot",
        next_shot = "next_shot",
        show_help = "show_help",
        click = "click",
        new_game = "new_game",
        toggle_pause = "toggle_pause",
        restart_ani = "restart_ani",
        undo_shot = "undo_shot",
        cam_save = "cam_save",
        cam_load = "cam_load",
        slow_down = "slow_down",
        speed_up = "speed_up",
        rewind = "rewind",
        regain_control = "regain_control",
        fast_forward = "fast_forward",
        stroke = "stroke",
        pick_ball = "pick_ball",
        quit = "quit",
        close_scene = "close_scene",
        view = "view",
        zoom = "zoom",
        introspect = "introspect",
        hide_cue = "hide_cue",
        parallel = "parallel",
        scroll_up = "scroll_up",
        scroll_down = "scroll_down",
        done = "done",
        next = "next",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_the_lower_case_names() {
        // `move` is a Python name that Rust does not mind but `move_` reads better here;
        // its value stays "move".
        assert_eq!(Action::move_.value(), "move");
        assert_eq!(Action::from_value("move").unwrap(), Action::move_);
        for action in Action::ALL {
            if *action != Action::move_ {
                assert_eq!(action.value(), action.name());
            }
        }
        assert_eq!(Action::ALL.len(), 41);
        assert_eq!(Action::ALL[0], Action::aim);
        assert_eq!(Action::ALL[40], Action::next);
    }
}
