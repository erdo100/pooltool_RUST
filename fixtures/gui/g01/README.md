# `gui/g01/`: the Panda3D runtime (package G01)

Written by `oracle/gen_g01.py` from **Panda3D itself** (the pinned `panda3d`
1.11 of the oracle environment, headless, `ClockObject.MNonRealTime`, `dt = 0.1`),
not from pooltool. The Rust tests are `crates/pooltool_gui/tests/g01.rs`. Same
file layout as the unit tables (`{"meta": ..., "cases": [...]}`, one case per
line); the case schemas are below. Angles are degrees, numbers that passed
through Panda's `f32` are written as Python floats (the shortest repr of the
f32 widened to f64), tolerance class `GuiF32`.

Regenerate with `oracle\run.ps1 oracle\gen_g01.py` (needs only `panda3d` and
`direct`, no pooltool).

| file | cases | `in` | `out` |
|---|---|---|---|
| `hpr.json` | 148 HPR triples (grid of angles on every axis, the stored camera states, gimbal lock, 60 random) | `hpr` | `get_hpr` after `set_hpr` (the angles as set), `quat` `[r,i,j,k]` and `mat` (rows = images of x, y, z) of that orientation, `hpr_from_quat` = `get_hpr` after `set_quat(quat)` |
| `vectors.json` | `tree`, `wrt_reparent_to`, `reparent_to`, `look_at`, `f32`, `components`, `hpr_kept`, `find` | `case` | relative points and vectors, matrices, positions in other frames, HPR of `look_at`, getters after f32 rounding, `find` results |
| `blend.json` | `noBlend`, `easeIn`, `easeOut`, `easeInOut` | `blend` | `[[t, blend(t)]]` for t in steps of 1/64 |
| `tasks.json` | 14 scenarios | `name`, `setup` and `between` (operation lists), `steps`, `dt` | `trace` (one entry per run of a task: step, task, run index, `task.time`, `task.frame`; and per `has` query) and `left` (names of the tasks that remain) |
| `messenger.json` | 8 scenarios | `ops` (accept, ignore, send, events, accepting, baseline, remove_mode_events) | `log` of handler calls (handler id, `extraArgs + sentArgs`), `getEvents()` results |
| `intervals.json` | 8 scenarios | `name`, `script` (start/pause/resume/finish/loop per step), `steps`, `dt` | log of function calls (value), the verbs and `isPlaying()` after every step |
| `keys.json` | button registry | `what` | names and aliases of the keyboard and mouse buttons pooltool uses; the ASCII key names |

## Task scenario language

A task spec is `{"name", "sort"?, "priority"?, "delay"?, "on_run"?, "ret"?}`.
`on_run` maps a run index (`"0"`, `"1"`, ...) or `"*"` to operations that the
task performs when it runs; `ret` maps the same keys to `"cont"`, `"done"`,
`"none"` or `"again:<delay>"`. Operations: `add` (`taskMgr.add`), `add_if_absent`
(`ani/tasks.add`), `later` (`doMethodLater`, with `delay`), `remove`, `has`.
`setup` runs before the first step, `between["<i>"]` before step `i`.

## What the traces established

(Rules that `crates/pooltool_gui/src/panda/task.rs` and `lerp.rs` document.)

* A task function that returns nothing (`None`) is finished.
* The clock ticks at the **end** of a step; tasks added between steps start with
  `time = 0` in the next step.
* Delayed tasks wake when the new frame time reaches `add time + delay` and run
  in the following step with `task.time = frame time - wake time`; a delay of 0
  therefore runs one step later with `time = dt`.
* Tasks of equal sort run ordered by priority (lower first), then by start time,
  then by creation; a woken task counts as started at its wake time.
* A task added while a step runs joins that step if its sort is not lower than the
  sort being serviced.
* `NodePath.find` returns the matches of one node in reverse attachment order and
  visits `**` breadth first.
* `Interval.start()` does not call the functions; the next `ivalLoop` step does.
