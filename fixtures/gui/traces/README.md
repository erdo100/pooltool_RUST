# Mode traces (package O03)

Reference data for the GUI packages G06, G12 to G16: what the real pooltool `Game` and `ShotViewer`
do, frame by frame, when scripted input is fed to them. Written by `oracle/gen_mode_traces.py`;
never edit by hand. Regenerate (about 15 minutes, three scenario processes at a time):

    .\oracle\run.ps1 oracle\gen_mode_traces.py              # all scenarios, writes fixtures/gui/traces/
    .\oracle\run.ps1 oracle\gen_mode_traces.py --scenario shot_cycle --out <dir>   # one scenario
    .\oracle\run.ps1 oracle\gen_mode_traces.py --list

Files: `index.json` (scenarios, timing constants, coverage of `port/keys.md`), one `<scenario>.json`
per scenario, this README. The tests of the format and of the settled quirks are
`crates/pooltool/tests/o03.rs` (it also holds a reference decoder, `Replay`).

## What a trace is

    {
    "meta": {...},            // one line
    "input": [ {...}, ... ],  // the script, one line per frame that has input
    "frames": [ {...}, ... ]  // one line per frame
    }

`meta`: `name`, `kind` (`game` = `Game`, `viewer` = `ShotViewer.show()`), `description`, `dt`,
`frames_run`, `frames_planned`, `settings` (overrides of the default settings), `setup` (see below),
`setup_info`, `sim_delay_frames`, `ended_by` (`frames`, `exit` = SystemExit, `exception`, `stop` = the
viewer stopped), `tags`, `observed` (the pairs `<mode> <event>` that were fed).

### Input (`input`)

One object per frame `f` that has input; frame `f` is the `f`-th call of `taskMgr.step()` (0 based).
Everything of frame `f` is applied before that step, in this order: `mouse`, `focus`, `resize`,
`gui`, then `events`.

* `events`: Panda event names as the ButtonThrower throws them (`n`, `n-up`, `escape`, `space`,
  `arrow_left`, `mouse1`, `mouse1-up`, `wheel_up`, `enter-up`, `window-event`, ...), put on the event
  queue. They are handled by Panda's `eventManager` task at the start of the step, before the
  tasks of pooltool (registration order, `port/gui.md` 1). A key that is held is `key` at the frame it
  goes down and `key-up` at the frame it goes up; there are no `-repeat` events in the scripts. A
  press and a release in the same frame cancel each other before a task sees the flag.
* `mouse`: `[x, y]`, the pointer in Panda's units (x, y in [-1, 1], y up). It stays until the next
  `mouse`. The game reads it through `hasMouse/getMouseX/getMouseY` (`ani/mouse.py`) and works on the
  difference to the position at the last `mouse.touch()`. In relative mouse mode (aim, view, stroke, shot,
  calculate, call shot, ball in hand) a few scripts use values outside [-1, 1]: the pointer
  accumulates, like Panda's relative mode. The first frame of a mode starts from the position of
  the frame before.
* `focus`: `false` or `true`, the foreground state of the window; always together with the event
  `window-event` (thrown with the window as its parameter).
* `resize`: `[w, h]`, the size the window system reports; with `window-event`. When pooltool
  asks for another size (`window_task`), the new size is applied after the step and reported
  by a `window-event` at the start of the next step (also in `window_requests`).
* `gui`: widget interactions on menu widgets and on the nine camera slot buttons, see below.

### Frames (`frames`)

Each frame is `{"f": n, "set": {...}, "del": [...], ...}`. The state after the step is a flat
map from paths to values. `set` gives the paths whose value changed since the frame before (frame 0:
all paths), `del` the paths that disappeared. Paths are dotted names; the part behind `ui2d.` is an
opaque key (texts contain dots). Values are JSON; a path whose value is a dict is split into its
entries, lists and scalars are leaves. Extra fields of a frame that are not state:
`exit` (`"SystemExit"`), `exception` (`"<Class>: <message>"`, the frame in which a task raised; the
trace ends there), `gui` (what was done), `window_requests` (what pooltool asked of the window).

State paths (floats are Python's repr, f32 values from Panda are widened to f64 as is):

| path | content |
|---|---|
| `t` | `globalClock.getFrameTime()` after the step; frame 0 is already 3 ticks (`Game`) or 4 ticks (`ShotViewer`) of 1/45 s: start-up ticks the clock before the first scripted step |
| `clock_request.mode`, `.frame_rate` | what pooltool last asked of `Global.clock` (`setMode`, `setFrameRate`); the real clock stays fixed |
| `mode`, `last_mode`, `stroked_from` | `ModeManager.mode`, `.last_mode`, `.mode_stroked_from` (`none` between modes) |
| `keymap.<action>` | the keymap of the current mode, all actions |
| `tasks` | sorted names of all tasks |
| `events` | sorted key, mouse and pooltool message events that are registered |
| `mouse.x`, `.y`, `.mode`, `.cursor_hidden` | pointer and what `ani/mouse.py` asked of the window |
| `window.foreground`, `.size` | what the scripts set |
| `camera.pos/hpr/fix_pos/fix_hpr/phi/theta/saved/last_saved` | camera node, fixation node, derived angles, stored state names |
| `scene.*` | `rendered`, `systems`, `active_index`, `simulated`, `parallel`, `playback_speed`; `cue_system.*` (the `Cue` of the active system), `cue_render.*` (`CueRender.get_render_state`), `cue_visible`, `cue_nodes.*`, `min_theta`, `magnet.aim/view`, `cue_ball_pos`, `balls.<id>` (position and scale, except during `shot`), `playback.*` (`state`, `t`, `speed`, `loop`, `start`, `duration`, `finished`) |
| `game.*` | ruleset class, players, active index, score, shot constraints (`can_shoot` included), shot info, log |
| `hud.*` | texts and positions of the HUD elements (the same texts are also in `ui2d`) |
| `ui2d.t/<text>/<n>` | every visible `TextNode` under `render2d`: `[x, z, sx, sz, [r,g,b,a], alpha_scale]`, position and scale in `render2d` coordinates (aspect2d x is render2d x times 1.6) |
| `ui2d.g/<name>/<n>` | visible `PGItem` (DirectGui widget): `[type, name, state, frame, x, z]`; the widget's text is the `ui2d.t` entries that follow it |
| `ui2d.i/<name>/<n>` | visible geometry: `[node name, texture file, flat colour, x, z, sx, sz, alpha_scale]` |
| `shot_view_only`, `introspect_calls` | `ShotMode.view_only`; how often key `i` called the (replaced) `pdb.set_trace` |

`<n>` numbers entries with the same label in scene-graph order.

## How the real program was driven (and where it differs from a run on a screen)

The package runs the real `pooltool.ani.animate.Game` and `ShotViewer` (pinned commit) in an offscreen
buffer of 1400 x 875 pixels. A buffer has no keyboard, mouse or MouseWatcher, so:

1. Key and mouse button events are thrown into Panda's event queue (what the ButtonThrower does).
2. The pointer is a scripted object behind `Mouse.mouse` (`hasMouse`, `getMouseX/Y`). `base.win` is a
   thin proxy that answers `get_properties()` (foreground, size, open), `getXSize/getYSize` and records
   `requestProperties` (cursor hidden, mouse mode, size).
3. DirectGui widgets: the C++ part of the pointer handling (the MouseWatcher regions) is replayed in the
   script step `gui`: the PGItem state is set (`rollover` = 2, `depressed` = 1, `ready` = 0) and the events
   the item would throw are sent (`enter-`, `exit-`, `within-`, `without-`, `press-mouse1-`,
   `release-mouse1-`, `click-mouse1-<id>`, entry accept). The Python handlers of DirectGui and pooltool
   run unchanged. The parameter that travels with the events reports the pointer at the scripted
   position (hover bubbles use it). Dropdown selection is `DirectOptionMenu.set(index)`, checkboxes are
   a click, `set_text` is `DirectEntry.set`. Key `n` typed into an entry (Q-GU15) is the event `n`;
   that Panda throws it follows from the Panda3D sources: `PGMouseWatcherBackground` has no suppress
   flags, `DirectEntry` has `suppressKeys = 0`, and `PGEntry::keystroke` passes the key on, so the
   MouseWatcher gives the button event to the ButtonThrower while an entry has focus.
4. The clock is `ClockObject.MNonRealTime` with `dt = 1/45 s` (the game's frame rate), reset to 0
   before the game is created. pooltool's own `setMode(MLimited)` and `setFrameRate` calls are recorded
   (`clock_request`) instead of applied. `Task.time`, intervals, `doMethodLater` and the playback are
   therefore a function of the frame number.
5. Three wall clocks of pooltool are bound to the frame clock: the helper clock of `ani/mouse.py`
   (reading it returns frame time plus 10 microseconds per reading since the frame began; without
   that the first stroke frame would divide by zero, because tasks that are added during a frame run
   in the same frame), the stroke recording clock of the cue, and the game log's timer (log lines read
   `(hh:mm:ss)` of frame time).
6. The "simulation" task chain has no thread: the simulation runs in the first poll after the shot is
   struck, so `calculate` lasts one frame. Scenarios with `sim_delay_frames` hold `run_simulation` back
   for that many frames (the real game's duration depends on the machine).
7. Key `i` calls `pdb.set_trace`, which is replaced by a counter (`introspect_calls`). Frames are not
   drawn (`setActive(False)` on every buffer); `O03_RENDER=1` draws them, with the same result.
8. Seeds: `random.seed(20260101)` and `np.random.seed(20260101)` before the game is built. Every scenario
   starts from the default settings (written through `settings.write()` into the isolated home) plus its
   own `settings` overrides.
9. `setup`: `game_over` attaches a prepared system and ruleset with `Game.attach_system` /
   `attach_ruleset` before `enter-game` (nine ball with rules, only the cue ball and the 9 ball; positions
   in `setup_info`). `single` and `multi` are the systems shown by `ShotViewer` (`System.example()` at
   V0 2.0, or at 1.5, 3.0 and 2.2 in a `MultiSystem`).

Not covered, because a buffer cannot produce it: Panda's real hit testing of widgets, pointer capture and
the cursor warp of relative mouse mode, key repeat, modifier keys, the window close button.

## Findings the traces settle

* Q-GU12 (`game_over` scenario): `ShotMode.exit` calls `change_mode(game_over)` while `change_mode(aim)` is in
  progress. No frame has the mode `game_over`; the game over overlay ("Game over! Player 1 wins!", the
  points table) is shown over the aim mode, `last_mode` is `shot`, and the overlay is never hidden, not even
  when escape returns to the main menu (it stays behind the menu).
* Q-GU15 (`menu_n_in_entry`): the key `n` starts the game although a menu entry has focus.
* Escape does nothing in the camera slot modes `cam_save` and `cam_load` (`cam_slots`): they are entered from
  the `shared_task` of the previous mode, `tasks.add` finds the old task still registered and adds none.
  The same happens in the menu after leaving a game: the menu has no `shared_task`.
* Escape in call-shot or ball-in-hand mode raises (`call_shot_escape`, `ball_in_hand_nine`): `close-scene`
  removes the scene, then leaving the mode touches removed nodes (`cam.fixation` is `None`, `KeyError: 'pos'`).
* `q` enters pick-ball mode and its task raises `NotImplementedError` in the very frame the mode is entered (a task added
  during a frame runs in that frame), so no key can reach the mode; D4 replaces the crash.
* `cam_load` rewrites `last_mode` from aim to view, so a load from aim ends in view mode (`cam_slots`).
* A non-numeric frame rate raises out of the entry's accept handler (`menu_fps_error`, inventory quirk 2).
* Focus lost during `calculate` goes to purgatory and the click re-enters `calculate`, which queues the
  simulation again (`purgatory_calculate`, inventory quirk 16).
* An illegal eight-ball break is a rerack, so the next shot does not need a call; the call-shot
  scenario uses a hard break (V0 5.6) that is legal.

## Scenarios

* `menu_gui` (game, 90 frames, ended by frames): Main menu, settings menu and game setup menu through widget events; the settings the menu writes (frame rate, checkboxes, dropdowns); Start Game button into aim mode.
* `menu_escape_quit` (game, 23 frames, ended by exit): n into a game and escape back to the main menu; a click in the menu; escape in the menu quits the program (SystemExit inside a task).
* `aim_controls` (game, 130 frames, ended by frames): Aim mode: mouse and key rotation (j, k, fine control f), raise head t, zoom mouse1, english e, elevation b, power x, help h, introspect i; HUD texts follow.
* `shot_cycle` (game, 206 frames, ended by frames): A shot at low power: aim, calculate, shot; pause, scrub, fine scrub, speeds, restart, move, zoom, rotate, help, introspect, next/previous shot, advance, previous shot from aim, undo with z, escape.
* `stroke` (game, 347 frames, ended by frames): Stroke mode: s held and released without a stroke, then a full stroke with the mouse (backstroke, forward, strike -> calculate -> shot -> aim).
* `calculate_keys` (game, 57 frames, ended by frames): Calculate mode held open for 30 frames: zoom, move, a, h, rotation after the 0.3 s downtime, the 'Calculating shot...' overlay after 0.25 s, then the shot.
* `calculate_escape` (game, 63 frames, ended by frames): Escape in calculate mode while the simulation task is still queued.
* `view_mode` (game, 92 frames, ended by exception): View mode: move, rotate, zoom, elevation/english/power with hide_cue on release, help, introspect, stroke and back, a to aim, g and c from view, q into the broken pick-ball mode (the task raises NotImplementedError; D4 of CONTRACT.md 12.2 replaces the crash).
* `view_shots` (game, 203 frames, ended by frames): Shots taken from view mode (space), the playback ending into aim, then p-up in view (previous shot, no rebuild) and escape in view.
* `pick_ball_aim` (game, 9 frames, ended by exception): q in aim mode: pick-ball mode is entered and its task raises NotImplementedError.
* `cam_slots` (game, 64 frames, ended by frames): Camera slots: 1 saves and 2 loads with the pointer over a slot button when the key is released; cam_load rewrites aim to view; empty slot; escape inside cam_save does nothing.
* `cam_slots_shot` (game, 46 frames, ended by frames): Camera slots from shot mode.
* `cam_load_escape` (game, 25 frames, ended by frames): Escape inside cam_load mode does nothing; releasing 2 leaves the mode (aim becomes view).
* `menu_fps_error` (game, 8 frames, ended by exception): Frame rate entry with a non-numeric value: the wrapper in settings.py raises before the entry's own error handling (inventory quirk 2); the exception leaves the event handler.
* `menu_n_in_entry` (game, 18 frames, ended by frames): Q-GU15: the key n typed into a focused entry. Panda's MouseWatcher does not suppress key events while a PGEntry has focus (PGMouseWatcherBackground has no suppress flags, DirectEntry suppressKeys is 0), so the event n is thrown and the menu starts the game. The trace delivers the event; whether Panda throws it is established from the Panda3D sources (README).
* `ball_in_hand_free` (game, 52 frames, ended by frames): Ball in hand in free play (nobody enforces rules, any ball movable): select, place invalid (overlap message and its 1.5 s reset task), place valid, release g.
* `ball_in_hand_nine` (game, 24 frames, ended by exception): Nine ball with rules: the cue ball is the only movable ball, so g goes straight to placement; one click places it and leaves the mode; escape inside the mode.
* `call_shot_eight` (game, 332 frames, ended by frames): Eight ball with rules: c on the break (not required), a first shot, then the shot must be called: space refused, stroke message, ball call, pocket call, then the shot is allowed.
* `purgatory` (game, 39 frames, ended by frames): Window events: focus loss in the menu (ignored), resize that window_task corrects, focus loss in aim (purgatory), regaining focus without a click, the click that resumes.
* `purgatory_calculate` (game, 69 frames, ended by frames): Focus loss while the simulation runs; the click re-enters calculate mode without arguments, which queues the simulation again (inventory quirk 16).
* `quit_flows` (game, 75 frames, ended by frames): Escape in aim, view, shot and stroke mode; after each, n starts a new game (the old multisystem was reset by close-scene).
* `call_shot_escape` (game, 15 frames, ended by exception): Escape inside call-shot mode (free play: calling not required).
* `game_over` (game, 329 frames, ended by frames): Q-GU12: nine ball with rules, only the cue ball and the 9 ball left; the 9 goes into the corner pocket, the shot ends and ShotMode.exit changes into game_over inside the change to aim. Setup: Game.attach_system / attach_ruleset before enter-game.
* `viewer_single` (viewer, 102 frames, ended by stop): ShotViewer.show() with one simulated shot (the library's example): looping playback, pause, scrub, speed, restart, move, zoom, rotate, keys that are not bound in view_only, escape closes the scene and stops the viewer.
* `viewer_multi` (viewer, 82 frames, ended by stop): ShotViewer.show() with a MultiSystem of three shots: n and p, parallel mode with enter, playback keys in parallel mode, escape.

Frame counts are in `index.json`. Coverage of every binding row of `port/keys.md` B.1 is computed from what
was fed in each mode (`coverage` in `index.json`); the generator fails if a row has no scenario.
