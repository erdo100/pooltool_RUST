# Appendix B: key and mouse bindings

Copied from `port/inventory/gui_ui.md` section 5 (verified against
`pooltool/ani/modes/*.py`). Section numbers like "4.11" refer to that inventory.
Event names are Panda3D event names; `port/gui.md` 3.3 maps them to Bevy input.
Corrections and decisions that override this table:

* `q` (pick ball): the mode is entered; its task prints
  `NotImplementedError: Woops, this is in a broken state, don't press that` once to
  stderr and returns to the previous mode (decision D4, CONTRACT.md 12.2) instead of
  crashing the program.
* `i` (introspect): `pdb.set_trace()` has no counterpart; the flag is consumed and
  `introspect requested` is logged (D5).
* Everything else is ported exactly, including the quirks (escape in game over,
  no escape in stroke, `n` from any menu).

## B.1 Bindings per mode

Legend: **held** = down sets True, up sets False; **pressed** = down sets True only; **release** = only `-up` sets True; **event** = direct handler (not keymap). "consumed" = the task resets the flag. Priorities in 4.x. `shared_task` actions (quit, introspect, show_help, cam_load, cam_save) apply to every mode that adds it (all except `menu`, `game_over`).

| Mode | Input | Action / effect | Type |
|---|---|---|---|
| menu | `escape` / `escape-up` | `exit` (unfocus + reset focused input, else `sys.exit()`) | held |
| menu | `n` / `n-up` | `new_game` -> send `enter-game` | held |
| menu | `wheel_up` | `scroll_up` (scroll value -0.05, consumed) | pressed |
| menu | `wheel_down` | `scroll_down` (scroll value +0.05, consumed) | pressed |
| menu | `mouse1-up` | `"click"` (never read; clicks are handled by DirectGui) | release |
| menu | mouse hover/click | DirectGui: button enter/exit highlight, info buttons, dropdowns, checkboxes, entries, scroll bar | - |
| aim | `escape` | `quit` -> `close-scene` + menu | pressed |
| aim | `f` | `fine_control` | held |
| aim | `t` | `adjust_head` (mouse y changes camera theta only) | held |
| aim | `mouse1` | `zoom` (mouse dy zooms) | held |
| aim | `j` | `rotate_cue_left` (phi += 2 per frame, 0.1 fine) | held |
| aim | `k` | `rotate_cue_right` | held |
| aim | `s` | `stroke` -> mode stroke | pressed |
| aim | `v` | `view` -> mode view with `move_active=True` | pressed |
| aim | `1` | `cam_save` -> mode cam_save | pressed |
| aim | `2` | `cam_load` -> mode cam_load | pressed |
| aim | `h` | `show_help` -> `toggle-help` | pressed |
| aim | `q` | `pick_ball` -> mode pick_ball (broken) | pressed |
| aim | `c` | `call_shot` -> mode call_shot | pressed |
| aim | `g` | `ball_in_hand` -> mode ball_in_hand | pressed |
| aim | `b` | `elevation` (mouse dy changes cue elevation) | held |
| aim | `e` | `english` (mouse dx,dy changes tip offset) | held |
| aim | `x` | `power` (mouse dy changes V0) | held |
| aim | `space` | `exec_shot` -> take shot with current power, consumed | held |
| aim | `p-up` | `prev_shot` -> previous shot (needs >1 systems), consumed | release |
| aim | `i` / `i-up` | `introspect` (pdb) | held |
| aim | mouse move (default) | camera rotation about the cue ball + cue follows camera | - |
| view | `escape`, `mouse1`/up, `h`, `1`, `2`, `q`, `g`, `c`, `i`/`i-up`, `p-up`, `space`/up | as in aim (`space` held; `p-up` release; `mouse1` held; others pressed) | |
| view | `a` | `aim` -> mode aim with `load_prev_cam=True` | pressed |
| view | `s` | `stroke` -> mode stroke | pressed |
| view | `v` / `v-up` | `move` (mouse moves the fixation point) | held |
| view | `b` / `b-up` | `elevation` True on down; `hide_cue` True on up | pressed + release |
| view | `e` / `e-up` | `english` True on down; `hide_cue` on up | pressed + release |
| view | `x` / `x-up` | `power` True on down; `hide_cue` on up | pressed + release |
| view | mouse move (default) | `cam.rotate_via_mouse()` | - |
| stroke | `f` / `f-up` | `fine_control` | held |
| stroke | `s` / `s-up` | `stroke`; release returns to previous mode | held |
| stroke | mouse dy | cue stick backstroke/forward (see 4.10) | - |
| calculate | `escape` | `quit` | pressed |
| calculate | `mouse1` / up | `zoom` | held |
| calculate | `a` | `aim` (flag set, never used) | pressed |
| calculate | `v` / `v-up` | `move` | held |
| calculate | `h` | `show_help` | pressed |
| shot | `space` | pause/resume playback (direct handler `toggle_pause`) | event |
| shot | `arrow_up` | `scene.change_speed(2.0)` | event |
| shot | `arrow_down` | `scene.change_speed(0.5)` | event |
| shot (normal) | `escape` | `quit` | pressed |
| shot (view_only) | `escape` / `escape-up` | `close_scene` -> store `last_scene` camera, `close-scene`, end mode, `stop` | held |
| shot (normal) | `a` | `aim` -> next shot (exit key `advance`) | pressed |
| shot (normal) | `z` / `z-up` | `undo_shot` -> back to `mode_stroked_from` (exit `reset`, `load_prev_cam`) | held |
| shot | `mouse1` / up | `zoom` | held |
| shot | `v` / `v-up` | `move` | held |
| shot | `r` / `r-up` | `restart_ani` (loop on, restart) | held |
| shot | `arrow_left` / up | `rewind` (-0.03 s*speed per frame; 0.008 fine) | held |
| shot | `arrow_right` / up | `fast_forward` | held |
| shot | `f` / `f-up` | `fine_control` | held |
| shot | `1`, `2`, `h`, `i`/`i-up` | cam_save, cam_load, show_help, introspect | pressed |
| shot | `n-up` | `next_shot` | release |
| shot | `p-up` | `prev_shot` | release |
| shot (view_only) | `enter-up` | `parallel` toggle | release |
| shot | mouse move | `cam.rotate_via_mouse()` after 0.3 s since entry | - |
| pick_ball | `escape` quit; `q` / `q-up` pick_ball; `mouse1-up` -> `"done"` | (task raises) | |
| call_shot | `escape` quit; `c` / `c-up` call_shot; `mouse1-up` -> `"next"` | | pressed; held; release |
| ball_in_hand | `escape` quit; `g` / `g-up` ball_in_hand; `mouse1-up` -> `"next"` | | pressed; held; release |
| cam_save | `escape` quit; `1` / `1-up` cam_save | + DirectGui hover on the 9 slot buttons | pressed; held |
| cam_load | `escape` quit; `2` / `2-up` cam_load | | pressed; held |
| purgatory | `mouse1-up` regain True; `mouse1-down` regain False | click to resume the previous mode | release/down |
| game_over | `escape` | `quit` (flag set but no task consumes it) | pressed |
| every mode with `shared_task` | `quit` flag | send `close-scene`, `change_mode(menu)` | |
Mouse buttons 2 and 3 are not bound. `wheel_*` only in menus. Global (all modes, baseline) events: `window-event`, `close-scene`, `toggle-help`, `enter-game`, `stop` (ShotViewer).
Default keymap contents per mode are the `default_keymap` dicts listed in 4.x (all False unless stated: cam_load `cam_load=True`, cam_save `cam_save=True`, call_shot `call_shot=True`, ball_in_hand `ball_in_hand=True`, pick_ball `pick_ball=True`, stroke `stroke=True`).

## B.2 Mode transition table
| From | Trigger | To (kwargs) |
|---|---|---|
| (start) | `Game.__init__` | menu |
| menu | `enter-game` message (Start Game button or `n`) | aim (via `Game._enter_game`) |
| menu | Quit button / escape | process exit |
| aim | `v` | view `{move_active: True}` |
| aim | `s` | stroke |
| aim | `q` / `c` / `g` | pick_ball / call_shot / ball_in_hand |
| aim | `space` (if `can_shoot`) | calculate (sets `mode_stroked_from = aim`) |
| aim | `p-up` (>1 systems) | shot |
| aim, view, shot, stroke(no esc), calculate, pick/call/hip, cam_*, purgatory-no | `1` / `2` | cam_save / cam_load |
| view | `a` | aim `{load_prev_cam: True}` |
| view | `s` / `q` / `c` / `g` | stroke / pick_ball / call_shot / ball_in_hand |
| view | `space` (if `can_shoot`) | calculate |
| view | `p-up` | shot `{build_animations: False}` |
| stroke | `s` released | last_mode |
| stroke | cue hits ball | calculate |
| calculate | simulation finished | shot `{build_animations: True}` |
| shot | `a` pressed or playback finished (exit `{key: advance}`) | aim |
| shot | `z` | `mode_stroked_from` (exit `{key: reset}`, enter `{load_prev_cam: True}`) |
| shot (view_only) | escape | scene closed, mode ended, `stop` message |
| shot | game over detected inside exit | game_over (nested, see 4.11) |
| pick_ball / call_shot / ball_in_hand | key released / selection done | aim / last_mode / last_mode `{load_prev_cam: False}` |
| cam_save | slot key released | last_mode (`load_prev_cam=True` if it was aim) |
| cam_load | slot key released | last_mode (aim is rewritten to view on entry) |
| any mode with shared_task | escape (quit) | menu after `close-scene` |
| any non-menu, non-purgatory mode | window loses focus (`window_task`) | purgatory |
| purgatory | click | last_mode |

---
