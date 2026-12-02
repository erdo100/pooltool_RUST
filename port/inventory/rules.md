<!-- Copied from the wave-0 inventory; corrections are in CONTRACT.md section 0.3 and win over this text. -->

# Inventory: pooltool/ruleset/ and pooltool/ai/ (upstream 05297116, pooltool 0.6.0)

Source root: `<upstream>/pooltool/`. Line numbers below are file-local (checked with `awk FNR`). Line counts from `wc -l`.

Global facts for the whole scope:
- No `@jit`/`@njit` anywhere in `ruleset/` or `ai/`. They CALL jitted `ptmath` functions (listed per module). Jit options of those (all `@jit(nopython=True, cache=const.use_numba_cache)`): `unit_vector`, `angle`, `norm2d`, `norm3d`, `squared_norm2d/3d`, `point_on_line_closest_to_point`, `cross`.
- No file I/O, no msgpack/json/yaml/h5py, no images in scope. (Only `Log` uses wall-clock time.)
- Randomness in scope: only indirectly, `eight_ball.rerack()` -> `layouts.get_rack` -> `generate_layout` (unseeded global `random` + `np.random`, see Quirks Q-E1). Nothing else.
- No numpy RNG, no scipy in scope. numpy functions used: see per module.
- All rulesets are **stateful objects** mutated by `process_shot`/`advance`; they mutate the `System` (respot writes `ball.state.rvw[0]`, `ball.state.s`; `advance` writes `shot.cue.cue_ball_id`).
- Everything keys on ball id strings and on `System.events` (list of `Event`, chronological) plus `ball.history[0|-1]` (BallState snapshots) and `ball.state` (current).

Pooltool types the scope depends on (needed by the port; not part of this inventory but their exact semantics matter):
- `EventType` (StrEnum): used members `BALL_BALL`, `BALL_POCKET`, `BALL_OFF_TABLE`, `BALL_LINEAR_CUSHION`, `BALL_CIRCULAR_CUSHION`. `Event{event_type, agents: tuple[Agent], time}`; `event.ids` = tuple of agent ids; `agent.agent_type == AgentType.BALL`.
- `events/filter.py`: `by_type(types)` (single str or list; `isinstance(types,str)` -> wrapped), `by_ball(ids, keep_nonevent=False)` (event kept if ANY agent with `agent_type==BALL` and `id in ids`; cushion/pocket agents are not balls), `by_time(t, after=True)` (strict `>`/`<`; raises `ValueError("Event lists must be chronological")` if the input is not sorted by time; sort check `events == sorted(events,key=time)`), `filter_events(events,*funcs)` chains left to right, `filter_type`.
- `const`: `stationary=0`, `pocketed=4`, `on_table={stationary,spinning,sliding,rolling}`, `out_of_play={pocketed,off_table}`.
- `System.simulated` = has any events. `System.balls: dict[str,Ball]` (insertion ordered), `System.cue.cue_ball_id`, `System.table.{w,l,pockets,cushion_segments}`, `System.events`.
- `Ball.history[i]` = `BallHistory.__getitem__` -> `BallState(rvw, s, t)`; negative index allowed (`range(len)[idx]`). `Ball.xyz` = `state.rvw[0]`. `Ball.dummy(id)`.

---

## 1. `ruleset/__init__.py` (102 lines)

Re-exports + registry.
- `_ruleset_classes: dict[GameType, type[Ruleset]]` = `{NINEBALL:_NineBall, EIGHTBALL:_EightBall, THREECUSHION:_ThreeCushion, SNOOKER:_Snooker, SUMTOTHREE:_SumToThree}` (line 44).
- `get_ruleset(game: GameType, enforce_rules: bool = True) -> type[Ruleset]`: `_RulelessMode` if not enforce_rules else the class. Returns the *class*; callers instantiate with no args (`animate.py:503`: `get_ruleset(game_type, enforce_rules=...)()`), then assign `game.players = [...]` (animate.py:504). So `three_foul_rule` and `win_condition` constructor options are unreachable from the GUI.
- `__all__` exports (the public API to mirror): `AIPlayer, BallInHandOptions, Player, Ruleset, ShotConstraints, ShotInfo, balls_that_hit_cushion, center_spot, foot_spot, get_ball_ids_on_table, get_highest_ball, get_id_of_first_ball_hit, get_lowest_ball, get_off_table_ball_ids_during_shot, get_out_of_play_ball_ids, get_pocketed_ball_ids, get_pocketed_ball_ids_during_shot, get_ruleset, head_spot, is_ball_hit, is_ball_occupying, is_ball_off_table, is_ball_pocketed, is_ball_pocketed_in_pocket, is_lowest_hit_first, is_numbered_ball_pocketed, is_shot_called_if_required, is_target_group_hit_first, respot, spot_ball`.
  NOT in `__all__` but imported/public in utils: `head_string`, `is_beyond_head_string_at_start`, `StateProbe`. Top-level `pooltool/__init__.py:53` re-exports `Player`, `get_ruleset` only; `pooltool/__init__.py:24-26` exposes `ai`, `aim`, `pot` modules.
- Imports: `pooltool.game.datatypes.GameType`, `ruleset.datatypes`, `ruleset.{eight_ball,nine_ball,sandbox,snooker,sum_to_three,three_cushion,utils}`.
- `GameType` is a StrEnum with values like `"Eight Ball"`, `"Nine Ball"` (member names EIGHTBALL, NINEBALL, THREECUSHION, SNOOKER, SUMTOTHREE) — the registry key.

## 2. `ruleset/datatypes.py` (325 lines)

Imports: `copy`, `abc.{ABC,abstractmethod}`, `collections.Counter`, `typing.{Any,Protocol}`, `attrs`; `pooltool.ai.action.Action`, `pooltool.system.datatypes.System`, `pooltool.utils.Timer`, `pooltool.utils.strenum.{StrEnum,auto}`.

### `AIPlayer` (Protocol, line 20)
- `decide(self, system: System, game: Ruleset, callback: Callable[[Action], None] | None = None) -> Action`
- `apply(self, system: System, action: Action) -> None`
No implementation exists anywhere in the repo (grep: only referenced in `ruleset/datatypes.py` and `ruleset/__init__.py`). Rust: trait with the same two methods.

### `Player` (`@attrs.define`, line 32)
| field | type | default |
|---|---|---|
| `name` | `str` | required |
| `ai` | `AIPlayer \| None` | `None` |
- property `is_ai -> bool` = `ai is not None`.

### `Log` (`@attrs.define`, line 51)
| field | type | default |
|---|---|---|
| `msgs` | `list[dict[str, Any]]` | `factory=list` |
| `timer` | `Timer` | `factory=Timer.factory` |
| `update` | `bool` | `False` |
- `add_msg(msg, sentiment="neutral", quiet=False) -> None`: appends dict with exactly the keys `time` (=`timer.timestamp()`, tz-aware local `datetime`), `elapsed` (=`timer.time_elapsed()`, string `"HH:MM:SS"`), `msg`, `quiet`, `sentiment`, `broadcast` (always `False`); if not `quiet` sets `update = True`.
- `copy() -> Log`: `attrs.evolve` with deep-copied `timer` and `msgs`.
- Sentiment strings used in scope: `"neutral"`, `"good"`, `"bad"`. HUD consumes `msgs`, `update` (`ani/hud.py:127-145`).
- `Timer` (`utils/__init__.py:45`): `timer_start = timestamp()`; `timestamp() = datetime.now(utc).astimezone()`; `time_elapsed()` -> `"{h:02d}:{m:02d}:{s:02d}"` of `int(total_seconds)`. Wall-clock => non-deterministic; tests/oracle must ignore `time`/`elapsed`.

### `BallInHandOptions` (StrEnum, line 79)
`NONE="none"`, `ANYWHERE="anywhere"`, `BEHIND_LINE="behind_line"`, `SEMICIRCLE="semicircle"` (`auto()` = lowercase member name). Serialized as these strings if ever written.

### `ShotConstraints` (`@attrs.define`, line 87)
| field | type | default |
|---|---|---|
| `ball_in_hand` | `BallInHandOptions` | required |
| `movable` | `list[str] \| None` | required (None = all balls movable) |
| `cueable` | `list[str] \| None` | required (None = any ball) |
| `hittable` | `tuple[str, ...]` | required |
| `call_shot` | `bool` | required |
| `ball_call` | `str \| None` | `None` |
| `pocket_call` | `str \| None` | `None` |
- `cueball(balls: dict[str, Any]) -> str`: if `cueable is None`: `assert len(balls)`; first of `("cue","white","yellow")` present in `balls`, else `next(iter(balls))` (first inserted key); else `cueable[0]`.
- `can_shoot() -> bool`: `call_shot and ball_call is not None and pocket_call is not None or not call_shot` (and/or precedence as written: `(call_shot and ball and pocket) or (not call_shot)`).
- Mutated in place by GUI: `ball_call`, `pocket_call` (`ani/modes/call_shot.py:135,166`). Must be a mutable struct in Rust.

### `ShotInfo` (`@attrs.define(frozen=True)`, line 144)
| field | type | default |
|---|---|---|
| `player` | `Player` | required |
| `legal` | `bool` | required |
| `reason` | `str` | required (rulesets pass a `Reason` StrEnum, `""` for none) |
| `turn_over` | `bool` | required |
| `game_over` | `bool` | required |
| `winner` | `Player \| None` | required |
| `score` | `Counter[str]` | required |
| `rerack` | `bool` | `False` |
Frozen, but `score` is a mutable Counter that is usually the SAME object as `Ruleset.score` (aliasing, Q-D2).

### `Ruleset` (ABC, line 179) — instance attributes (set in `__init__`, line 188)
| attr | type | initial |
|---|---|---|
| `players` | `list[Player]` | `[]` if arg None (note: given list is stored by reference, not copied) |
| `active_idx` | `int` | 0 |
| `score` | `Counter[str]` | `Counter()` |
| `shot_number` | `int` | 0 |
| `turn_number` | `int` | 0 |
| `shot_constraints` | `ShotConstraints` | `self.initial_shot_constraints()` (called inside `__init__`, so subclass attrs used by it must be set BEFORE `Ruleset.__init__`) |
| `shot_info` | `ShotInfo` | annotated only, NOT assigned (AttributeError until the first `process_shot`) |
| `log` | `Log` | `Log()` |

Methods/properties:
- `active_player -> Player` = `players[active_idx]`.
- `last_player -> Player` = `players[(active_idx-1) % len(players)]` (docstring admits it is wrong before any turn; with >2 players it is the previous seat, not "the player who just shot" after turn change — see Q-D3). `%` with python semantics (non-negative).
- `set_next_player()`: `active_idx = turn_number % len(players)`.
- `player_order() -> Generator[Player]`: yields `players[(turn_number + i) % n]` for i in 0..n (unused in scope).
- `process_shot(shot)`: `shot_info = build_shot_info(shot)`; `score = shot_info.score`; `respot_balls(shot)`. (Order matters: respot after build_shot_info, before advance.)
- `advance(shot)`: if `shot_info.game_over`: log `"Game over! {winner.name} wins!"` (sentiment `good`) or `"Game over! Tie game!"` (`good`) and RETURN (no counters/constraints/cue-ball change). Else: `if turn_over: turn_number += 1`; `shot_number += 1`; `shot_constraints = next_shot_constraints(shot)`; `shot.cue.cue_ball_id = shot_constraints.cueball(shot.balls)`; `set_next_player()`.
- `process_and_advance(shot)`: `process_shot` then `advance` (GUI call: `ani/modes/shot.py:145`, on `multisystem[-1]`).
- abstract: `build_shot_info(shot)->ShotInfo`, `next_shot_constraints(shot)->ShotConstraints`, `initial_shot_constraints()->ShotConstraints`, `respot_balls(shot)->None`, `copy()->Ruleset`.
- Dynamic attributes set by GUI that are not declared: `game.update_player_stats` (`hud.py:124`).

Quirks (datatypes):
- Q-D1 `ani/modes/pick_ball.py:116` reads `Global.game.active_player.can_cue` — `Player` has no such field (stale code; AttributeError if reached).
- Q-D2 `Counter` aliasing: `process_shot` does `self.score = shot_info.score`; ThreeCushion/SumToThree/Snooker mutate `self.score` in place and return it, so old `ShotInfo.score` objects change later.
- Q-D3 `last_player` is "previous seat in order", used as "opponent"/"previous shooter" (winner on foul, foul points, eight-ball "is up" message). Only correct for two players.
- Q-D4 `Ruleset.copy` is abstract; only `_NineBall.copy` is implemented, all others `raise NotImplementedError`.

---

## 3. `ruleset/utils.py` (338 lines)

Imports: `numpy as np`; `pooltool.constants as const`, `pooltool.ptmath as ptmath`; `pooltool.events.datatypes.EventType`; `pooltool.events.filter.{by_ball,by_type,filter_events,filter_type}`; `pooltool.objects.ball.datatypes.{Ball,BallState}`; `ruleset.datatypes.ShotConstraints`; `pooltool.system.datatypes.System`; `utils.strenum.{StrEnum,auto}`.
numpy used: `np.array`, `np.arange` (+ `.tolist()`). ptmath used: `ptmath.is_overlapping` (non-jitted wrapper over jitted `norm3d`): `norm3d(rvw1[0]-rvw2[0]) < R1+R2+min_spacer(0.0)`.
Randomness: none. I/O: none.

| function (line) | signature | purpose |
|---|---|---|
| `get_pocketed_ball_ids_during_shot` (13) | `(shot, exclude: set[str]\|None=None) -> list[str]` | agent[0].id of every `BALL_POCKET` event in event order, minus `exclude`; duplicates possible if a ball is pocketed twice |
| `get_pocketed_ball_ids` (30) | `(shot) -> list[str]` | ids whose CURRENT `ball.state.s == const.pocketed` (dict order) |
| `get_off_table_ball_ids_during_shot` (38) | `(shot, exclude=None) -> list[str]` | same for `BALL_OFF_TABLE` events |
| `get_out_of_play_ball_ids` (56) | `(shot) -> list[str]` | ids whose CURRENT state in `const.out_of_play` (pocketed OR off_table) |
| `get_id_of_first_ball_hit` (63) | `(shot, cue="cue") -> str\|None` | first `BALL_BALL` event involving `cue`; returns the other id (`id1 if id1 != cue else id2`); None if none |
| `is_ball_pocketed` (77) | `(shot, ball_id) -> bool` | any `BALL_POCKET` event with agent[0].id == ball_id |
| `is_ball_off_table` (84) | `(shot, ball_id) -> bool` | same for `BALL_OFF_TABLE` |
| `is_ball_pocketed_in_pocket` (91) | `(shot, ball_id, pocket_id) -> bool` | any `BALL_POCKET` event with `event.ids == (ball_id, pocket_id)` |
| `is_target_group_hit_first` (99) | `(shot, target_balls: tuple[str,...], cue) -> bool` | `get_id_of_first_ball_hit(shot, cue) in target_balls` (None -> False, since None not in tuple of str) |
| `respot` (105) | `(shot, ball_id, x, y, z: float\|None=None) -> None` | `z` defaults to `R`; if `z > R` raises `NotImplementedError("No airborne state exists")`; sets `ball.state.rvw[0] = [x,y,z]` and `ball.state.s = const.stationary` (0). Does NOT touch rvw[1] (v), rvw[2] (w), `t`, or history |
| `head_string` (133) | `(shot) -> float` | `table.l / 4` |
| `is_beyond_head_string_at_start` (143) | `(shot, ball_id) -> bool` | `ball.history[0].rvw[0,1] >= head_string` (on the string counts as beyond) |
| `foot_spot` (151) | `(shot) -> (w/2, l*3/4)` | note `l * 3 / 4` = `(l*3)/4` (operation order) |
| `head_spot` (156) | `(shot) -> (w/2, l/4)` | |
| `center_spot` (161) | `(shot) -> (w/2, l/2)` | |
| `is_ball_occupying` (166) | `(shot, ball_id, x, y) -> str\|None` | first ball (dict order), not `ball_id`, not in `out_of_play` (CURRENT state), with `norm3d(candidate_rvw[0]-ball.rvw[0]) < R_cand + R_ball`; candidate = `[[x,y,R]]`. Compares against the other ball's current z too |
| `spot_ball` (182) | `(shot, ball_id, spot: (x,y), toward_foot_rail: bool) -> None` | search along the line `x = spot.x`: `up = np.arange(y_spot, l-R, 1e-3)`, `down = np.arange(y_spot, R, -1e-3)` (as python lists; includes `y_spot` itself as first element of both); order `(up,down)` if toward_foot_rail else `(down,up)`; first `y` for which no other in-play ball overlaps (`is_overlapping` on `[x,y,R]`) -> `respot(shot, ball_id, x, y)`; none -> `ValueError("No room on the long string to spot ball '<id>'")`. Step is a fixed `1e-3` m (1 mm); `np.arange` values are `start + i*step` (computed by multiplication, not accumulation) |
| `get_ball_ids_on_table` (219) | `(shot, at_start: bool, exclude=None) -> set[str]` | ids whose `history[0 or -1].s in const.on_table` |
| `StateProbe` (231) | StrEnum `CURRENT="current"`, `START="start"`, `END="end"` | |
| `_probe_ball_state` (237) | `(ball, when, simulated) -> BallState` | if `not simulated`: always `ball.state`; else CURRENT->`ball.state`, START->`history[0]`, else `history[-1]` |
| `get_lowest_ball` (249) | `(shot, when: StateProbe) -> Ball` | lowest `int(id)` among non-"cue" balls whose probed state is on_table; `assert lowest.id != "10000"` ("No numbered balls on table"); non-numeric ids (e.g. "white") would raise `ValueError` from `int()`. Docstring still describes an old `at_start` arg |
| `get_highest_ball` (274) | `(shot, at_start: bool) -> Ball` | highest `int(id)` among non-"cue" on-table balls at history[0] or [-1]; assert on empty. (Unused inside scope.) |
| `is_lowest_hit_first` (300) | `(shot) -> bool` | first-hit id (cue="cue") equals `get_lowest_ball(shot, START).id`; False if no hit |
| `balls_that_hit_cushion` (307) | `(shot, exclude=None) -> set[str]` | agent[0].id of every linear/circular cushion event for balls not in exclude |
| `is_ball_hit` (324) | `(shot) -> bool` | any `BALL_BALL` event (any ball pair, not only cue) |
| `is_numbered_ball_pocketed` (328) | `(shot) -> bool` | any pocket event whose ball != "cue" |
| `is_shot_called_if_required` (332) | `(constraints) -> bool` | True if not `call_shot`, else both `ball_call` and `pocket_call` not None |

Quirks (utils):
- Q-U1 `respot` leaves velocity/spin (rvw[1], rvw[2]) and `t` untouched; only position and state. For pocketed balls the stored velocity stays whatever the pocket event left (state only set to stationary). Also `history` not appended.
- Q-U2 `_probe_ball_state` (237-246) ignores `when` for systems without events (`simulated == False`), so `get_lowest_ball(START)` on an unsimulated system uses current state. Tests (`tests/ruleset/_helpers.py:make_shot`) build shots by hand with events + `history.add`.
- Q-U3 `get_lowest_ball`'s `_dummy = "10000"` compare via `int(ball.id) < int(lowest.id)`: balls with id >= 10000 never selected.
- Q-U4 `is_ball_occupying`/`spot_ball` use CURRENT `ball.state.s`, not history, so balls pocketed earlier in the same `respot_balls` pass are treated by their post-shot state (and an off-table ball that was already respotted counts as on the table afterwards).
- Q-U5 `spot_ball`'s `np.arange(y_spot, l - R, step)` and `down` search are O(l/1mm) with overlap tests; the port must reproduce the exact element values (`y_spot + i*1e-3`, number of elements = `ceil((stop-start)/step)`), because the chosen y is quantized. `arange` length = `ceil((stop - start)/step)` in numpy; for `down`, step negative.
- Q-U6 `get_pocketed_ball_ids_during_shot` returns duplicates for repeated events and keeps event order (used in log messages `", ".join(ids)`).

---

## 4. `ruleset/sandbox.py` (62 lines) — `_RulelessMode`

Imports: `Counter`, `pooltool.constants as const`, `ruleset.datatypes.{BallInHandOptions,Ruleset,ShotConstraints,ShotInfo}`, `ruleset.utils.{get_pocketed_ball_ids_during_shot,respot}`, `System`.
Class `_RulelessMode(Ruleset)` (plain class, no extra fields). `get_ruleset(..., enforce_rules=False)` returns it.

Decision logic per shot:
| aspect | rule |
|---|---|
| legality | always legal, `reason=""` |
| turn change | never (`turn_over=False`) |
| scoring | `score = Counter()` (empty; resets `self.score` to empty each shot) |
| game over / winner | never / `None` |
| next constraints (and initial) | `ball_in_hand=ANYWHERE`, `movable=None`, `cueable=None`, `hittable=()`, `call_shot=False` |
| respot | for each ball: if `ball_id == shot.cue.cue_ball_id` and state in `out_of_play` -> `respot(cue, w/2, l*1/4)` (no overlap check; `l*1/4`) |
| log | `process_shot` override: `super().process_shot`, then if any `BALL_POCKET` events (incl. cue): `"Ball(s) potted: " + ", ".join(ids)` sentiment `neutral` |
| copy | `NotImplementedError("RulelessMode copy needs to be implemented")` (line 61) |
`cueball()` with `cueable=None`: first of "cue","white","yellow" present else first key -> shot.cue.cue_ball_id set each `advance`.
Quirk Q-S1: respot only looks at `out_of_play` CURRENT state of the cue ball; an off-table ball other than cue stays off table forever.

---

## 5. `ruleset/eight_ball.py` (582 lines) — UPA 2026 8-ball

Imports: `Counter`; `events.datatypes.EventType`; `events.filter.{by_ball,by_time,by_type,filter_events}`; `game.datatypes.GameType`; `layouts.get_rack`; `ruleset.datatypes.*`; `ruleset.utils.{balls_that_hit_cushion,get_id_of_first_ball_hit,get_off_table_ball_ids_during_shot,get_out_of_play_ball_ids,get_pocketed_ball_ids_during_shot,head_spot,is_ball_hit,is_ball_off_table,is_ball_pocketed,is_ball_pocketed_in_pocket,is_beyond_head_string_at_start,is_numbered_ball_pocketed,is_shot_called_if_required,is_target_group_hit_first,respot,spot_ball}`; `System`; `StrEnum,auto`.
numpy/math: none directly. Randomness: via `rerack` (Q-E1). I/O: none.

### `Reason(StrEnum)` (line 54) — values are the user-visible strings
| member | string |
|---|---|
| NONE | `""` |
| ILLEGAL_BREAK | `"Illegal break: no ball pocketed and fewer than 4 balls to a rail"` |
| SCRATCH | `"Cue ball scratched!"` |
| NO_BALL_HIT | `"No ball contacted"` |
| BAD_HIT | `"First contact wasn't made with target balls"` |
| BALL_IN_KITCHEN | `"Object ball behind the head string after a break foul"` |
| NO_RAIL | `"Cushion not contacted after first contact"` |
| BALL_OFF_TABLE | `"Ball driven off the table"` |
| NOT_CALLED | `"Shot not called, but it was required!"` |
| EIGHT_BALL_FOUL | `"8-ball sunk illegally (out of turn, wrong pocket or on a foul)!"` |
| EIGHT_BALL_OFF_TABLE | `"8-ball driven off the table!"` |
| THREE_FOULS | `"Three consecutive fouls!"` |

### `BallGroup(StrEnum)` (line 481): `SOLIDS="solids"`, `STRIPES="stripes"`, `UNDECIDED="undecided"`, `EIGHT="eight"`
Module dicts (573-582): `SOLIDS -> ("1".."7")`, `STRIPES -> ("9".."15")`, `UNDECIDED -> ("1".."7","9".."15")` (14 ids in numeric order, no 8), `EIGHT -> ("8",)`; reverse dict maps tuple -> group.
- property `balls -> tuple[str,...]`.
- `next(shot) -> BallGroup` ("opponent's group after this shot"): UNDECIDED->UNDECIDED. `stripes_done`/`solids_done` = exactly 7 of that group in `get_out_of_play_ball_ids(shot)` (current state, pocketed or off table). STRIPES -> SOLIDS if not solids_done else EIGHT; SOLIDS -> STRIPES if not stripes_done else EIGHT; EIGHT -> EIGHT if both done, SOLIDS if only stripes done, STRIPES if only solids done, else `ValueError("Currently BallGroup.EIGHT, but neither solids nor stripes are done")`; fallthrough `NotImplementedError`.
- `cont(shot, ball_call) -> BallGroup` ("same player's group next shot"): `ball_call is None` -> `assert self is UNDECIDED`, return self. EIGHT -> self. UNDECIDED -> group by `ball_call` in stripes/solids else `ValueError("Cannot call anything but STRIPES or SOLIDS when UNDECIDED")`; else keep group; then if all 7 of that group out of play -> EIGHT.
- classmethod `get(balls: tuple) -> BallGroup`: dict lookup, `KeyError` if the tuple is not exactly one of the four (so `ShotConstraints.hittable` for 8-ball must always be one of the four exact tuples).

### Module functions
| function (line) | signature | purpose |
|---|---|---|
| `is_break_requirement_met` (69) | `(shot) -> bool` | any non-cue ball pocketed during shot OR `len(balls_that_hit_cushion(shot, exclude={"cue"})) >= 4` (distinct balls, cue excluded) |
| `_is_scratch` (76) | `(shot)->bool` | cue pocketed OR off table (events) |
| `_is_legal_break` (81) | `(shot)->(bool,str)` | requirement unmet -> ILLEGAL_BREAK; scratch -> SCRATCH; non-cue ball off table -> BALL_OFF_TABLE; else legal |
| `_is_cushion_hit_after_first_contact` (97) | `(shot)->bool` | first cue `BALL_BALL` event time t; any cushion event with time strictly `> t` (any ball); False if no contact |
| `_is_first_contact_in_kitchen` (118) | `(shot, constraints)->bool` | only if `ball_in_hand is BEHIND_LINE`; first-hit ball not beyond head string at start (`history[0].rvw[0,1] >= l/4` is "beyond") |
| `_is_8_ball_pocketed_incorrectly` (134) | `(shot, constraints)->bool` | "8" pocketed AND ("8" not in hittable OR first "8" pocket event's pocket id != `constraints.pocket_call`) |
| `get_next_hittable_balls` (153) | `(shot, constraints, info)->tuple[str,...]` | turn_over -> `BallGroup.get(hittable).next(shot).balls` else `.cont(shot, constraints.ball_call).balls` |
| `is_legal` (166) | `(shot, constraints, break_shot)->(bool,str)` | see decision table |
| `is_turn_over` (217) | `(shot, constraints, legal)->bool` | not legal -> True; asserts cue not pocketed; if not `call_shot` -> no pocketed ball id (any incl. non-hittable) in `hittable`; else asserts calls set, `not is_ball_pocketed_in_pocket(ball_call, pocket_call)` |
| `is_game_over` (235) | `(shot)->bool` | "8" pocketed or off table |
| `decide_winner` (240) | `(game_over, legal, active, other)->Player\|None` | None if not over; `active if legal else other` |
| `rerack` (472) | `(shot)->None` | `rack = get_rack(GameType.EIGHTBALL, shot.table)`; asserts `set(rack)==set(shot.balls)`; `respot(shot, id, racked.state.rvw[0,0], rvw[0,1])` for every ball incl. cue |

`is_legal` decision order (non-break), first match wins; BEFORE it, `is_ball_off_table(shot,"8")` -> `(False, EIGHT_BALL_OFF_TABLE)` for ALL shots incl. break:
1. break_shot -> `_is_legal_break` (return immediately; the 8-ball-pocketed-incorrectly check is NOT applied on the break, so an 8 pocketed on a legal break = legal; with `is_game_over` it wins for the breaker; see Q-E5).
2. `_is_scratch` -> SCRATCH
3. no `BALL_BALL` event at all -> NO_BALL_HIT
4. first cue contact not in `constraints.hittable` -> BAD_HIT
5. `_is_first_contact_in_kitchen` -> BALL_IN_KITCHEN
6. no cushion after first contact AND no numbered ball pocketed -> NO_RAIL
7. any non-cue ball off table -> BALL_OFF_TABLE
8. `not is_shot_called_if_required` -> NOT_CALLED
9. then (overrides everything above, including an earlier reason): `_is_8_ball_pocketed_incorrectly` -> `(False, EIGHT_BALL_FOUL)`.

### `_EightBall(Ruleset)` (line 249)
Constructor: `__init__(self, players=None, three_foul_rule: bool = True)`; sets BEFORE `Ruleset.__init__`: `breaking = True`, `three_foul_rule`, `consecutive_fouls: Counter[str] = Counter()`.
- property `active_group -> BallGroup` = `BallGroup.get(shot_constraints.hittable)`.
- `initial_shot_constraints`: `ball_in_hand=BEHIND_LINE, movable=["cue"], cueable=["cue"], hittable=UNDECIDED.balls, call_shot=False`.
- `build_shot_info(shot)`:
  1. `legal, reason = is_legal(shot, self.shot_constraints, self.breaking)`
  2. `rerack = breaking and not is_break_requirement_met(shot)`
  3. `game_over = is_game_over(shot)`
  4. if `not rerack and not game_over and _is_third_foul(legal)`: `game_over=True; reason=THREE_FOULS`. `_is_third_foul` = `three_foul_rule and not legal and consecutive_fouls[active.name] == 2` (counts BEFORE this shot is added).
  5. `turn_over = is_turn_over(...)`; `winner = decide_winner(game_over, legal, active_player, last_player)`; `score = get_score(shot)`.
  6. `ShotInfo(player=active, legal, reason, turn_over, game_over, winner, score, rerack = rerack and not game_over)`.
  Note: on a rerack break (`rerack` true) `legal` is False (ILLEGAL_BREAK), `turn_over` True.
- `next_shot_constraints(shot)`:
  - if `shot_info.rerack` -> `initial_shot_constraints()` (breaking stays True; NO turn_number change for... see advance: `turn_over` is True so turn_number += 1 -> opponent breaks; log says "{last_player} breaks" — last_player computed before advance, hence after process_shot the active player is still the old breaker; wait: message is generated in `process_shot` where `last_player` = previous seat = the opponent, who will break next (2 players)).
  - else `was_break = breaking; breaking = False` (side effect in a "next constraints" method). `ball_in_hand`: legal -> NONE, movable `[]`; not legal and was_break -> BEHIND_LINE, `["cue"]`; not legal otherwise -> ANYWHERE, `["cue"]`. `hittable = get_next_hittable_balls(...)`. `cueable=["cue"]`, `call_shot=True`, ball_call/pocket_call None.
- `get_score(shot) -> Counter`: `other_group = active_group.next(shot)`; if active_group UNDECIDED -> `assert other == UNDECIDED`, return `Counter()` (empty). Else count out-of-play (current state) stripes/solids (`num_*`). SOLIDS: `{active: num_solids, last: num_stripes}`; STRIPES: `{active: num_stripes, last: num_solids}`; EIGHT: `num_solids == 7` ? (active=num_solids, other=num_stripes) : (active=num_stripes, other=num_solids); asserts `ball_call=="8"`, `pocket_call is not None`; `+1` for active if 8 pocketed in the called pocket AND `self.shot_info.legal` (Q-E2). Else `NotImplementedError`.
- `respot_balls(shot)`: rerack -> `rerack(shot)`; elif not legal -> `spot_ball(shot, "cue", head_spot, toward_foot_rail=False)`. No object ball is respotted. (Legal -> nothing; a legally pocketed cue cannot happen.)
- `process_shot(shot)` override: `super()`; if `rerack`: log `"{reason}. Re-rack, {last_player.name} breaks."` (bad) and RETURN (no foul count); else `_count_foul()`; log `"Ball(s) potted: a, b"` for pocketed non-cue (sentiment `neutral` if turn_over else `good`); `"Ball(s) off the table: ..."` for non-cue off-table (bad); if not legal `"Illegal shot! {reason}"` (bad); if `turn_over and not game_over`: `"{last_player.name} is up! Aiming at: {shooting}"` (good) where `shooting = active_group.next(shot)` formatted via StrEnum `str` (lowercase value, e.g. `solids`).
- `_count_foul()`: legal -> `consecutive_fouls[name]=0`; else `+=1`, and if `three_foul_rule and ==2` log `"Warning: {name} is on two fouls. A third loses the game."` (bad). Runs AFTER build_shot_info.
- `copy` -> `NotImplementedError` (469).

Per-shot summary table (8-ball):
| aspect | rule |
|---|---|
| ball in hand | break foul (legal break with foul): BEHIND_LINE, opponent; later fouls: ANYWHERE; illegal break (requirement unmet) = rerack, no ball in hand |
| turn change | foul -> over; else if not call_shot (break): over unless a pocketed id is in `hittable`; else over unless called ball in called pocket |
| scoring | balls of each group out of play (pocket or off table); points only once groups decided; EIGHT group +1 for legal 8 in called pocket |
| game over | 8 pocketed or off table (incl. on break), or 3rd consecutive foul (if enabled and not a rerack) |
| winner | `active` if legal else `last_player` |
| respot | cue to head spot (search toward head rail) on any foul; rerack on illegal break |
| call | `call_shot=True` for every shot after `initial` (initial and rerack: `False`) |

Quirks (eight ball):
- Q-E1 `rerack` -> `get_rack` -> `generate_layout(..., seed=None)`: ids are assigned with `random.choice` over remaining and positions jittered with `np.random.rand` (unseeded global state) => racks are non-deterministic; port needs an injectable RNG, tests for rerack can only check set membership/geometry. Also `rerack` does not reset velocity/spin (Q-U1) or `history`.
- Q-E2 `get_score` (444-445) reads `self.shot_info.legal` = the PREVIOUS shot's ShotInfo (new one is not assigned yet while `build_shot_info` runs). First shot is safe (UNDECIDED returns before), but the EIGHT branch evaluates stale legality. (And `self.shot_info` does not exist on the very first call; never reached then.)
- Q-E3 `BallGroup.get(constraints.hittable)` requires hittable to be exactly one of 4 tuples; any custom hittable -> KeyError.
- Q-E4 `breaking` mutated inside `next_shot_constraints` (called from `advance`, skipped when `game_over`).
- Q-E5 8 pocketed on the break: `is_legal` -> `_is_legal_break` returns legal (unless scratch) -> `is_game_over` True -> winner = breaker. 8 off table on the break is `EIGHT_BALL_OFF_TABLE` (loss). Check against UPA before changing; port as is.
- Q-E6 `decide_winner(... other=self.last_player)`: wrong for != 2 players.
- Q-E7 `_is_8_ball_pocketed_incorrectly` indexes `filter_events(...)[0].ids` -> pocket id of the FIRST 8-ball pocket event; `assert ball_id == "8"`.
- Q-E8 In `is_turn_over` non-call branch uses `ids = get_pocketed_ball_ids_during_shot(shot)` and asserts `"cue" not in ids` -> `AssertionError` if a legal shot has cue pocketed (cannot happen: scratch is illegal, except on... break path returns scratch as illegal as well).
- Q-E9 `Reason` values are used as `ShotInfo.reason` strings and the rerack log; `"Re-rack"` message text uses `reason` verbatim.
- Q-E10 Docstring mismatches: module doc says the 3-foul rule is "marked pro-only" but default True.
- Q-E11 `EIGHT` score heuristic `num_solids == 7` assumes the active player holds solids if solids are all gone; if both groups are done it counts as solids active.

---

## 6. `ruleset/nine_ball.py` (289 lines) — WPA 9-ball

Imports: `copy`, `Counter`, `attrs`, `EventType`, `by_ball,by_time,by_type,filter_events`, `ruleset.datatypes.*`, `ruleset.utils.{StateProbe,balls_that_hit_cushion,foot_spot,get_lowest_ball,get_off_table_ball_ids_during_shot,get_pocketed_ball_ids_during_shot,head_spot,is_ball_hit,is_ball_off_table,is_ball_pocketed,is_lowest_hit_first,is_numbered_ball_pocketed,spot_ball}`, `System`, `StrEnum` (NOT `auto`: explicit values).
numpy: none. Randomness: none. I/O: none.

`Reason(StrEnum)`: `NONE=""`, `SCRATCH="Cue ball scratched!"`, `NO_BALL_HIT="No ball contacted"`, `WRONG_BALL_FIRST="Lowest ball not hit first"`, `ILLEGAL_BREAK="No ball pocketed and fewer than 4 balls driven to a rail"`, `NO_RAIL="Cushion not contacted after first contact"`, `BALL_OFF_TABLE="Ball driven off the table"`, `THREE_FOULS="Three consecutive fouls!"`.

Functions:
- `_is_scratch(shot)` (61): cue pocketed or off table.
- `is_break_requirement_met(shot)` (66): non-cue ball pocketed or `>=4` distinct non-cue balls hit a cushion (anywhere in the shot).
- `_is_cushion_hit_after_first_contact(shot)` (73): identical code to eight-ball version (duplicate).
- `is_legal(shot, break_shot) -> (bool,str)` (94), first match: scratch -> SCRATCH; `not is_ball_hit` -> NO_BALL_HIT; `not is_lowest_hit_first` -> WRONG_BALL_FIRST; `break_shot and not requirement` -> ILLEGAL_BREAK; `not break_shot and not cushion_after_contact and not numbered_pocketed` -> NO_RAIL; non-cue ball off table -> BALL_OFF_TABLE; else legal.
- `is_turn_over(shot, legal)` (122): not legal, or no non-cue ball pocketed.
- `is_game_over(shot, legal)` (132): legal and "9" pocketed (break included).
- `needs_spotting(shot, legal)` (140): `(9 pocketed and not legal) or 9 off table`.

`_NineBall(Ruleset)` (145):
- ctor `__init__(players=None)`: `consecutive_fouls = Counter()` before `Ruleset.__init__`.
- `initial_shot_constraints`: `BEHIND_LINE, movable=["cue"], cueable=["cue"], hittable=("1",), call_shot=False`.
- `build_shot_info`: `legal,reason = is_legal(shot, break_shot = shot_number == 0)`; `game_over = is_game_over`; if `_is_third_foul(legal)` (`not legal and consecutive_fouls[active]==2`, always enabled) -> `game_over=True, reason=THREE_FOULS`; `turn_over`; `winner = active if legal else last_player` when game over (note: a legal 3rd... third foul is by definition illegal -> opponent wins); `score = get_score(shot, legal)`; `rerack` default False.
- `next_shot_constraints`: legal -> `ball_in_hand=NONE, movable=[]`; else `ANYWHERE, ["cue"]`; `cueable=["cue"]`; `hittable=(get_lowest_ball(shot, StateProbe.CURRENT).id,)` (after respot); `call_shot=False`.
- `get_score(shot, legal)`: illegal -> returns `self.score` unchanged (same object); legal -> `points = sum(2 if id=="9" else 1)` over ALL pocketed ids during shot (asserts no "cue"), returns `self.score + Counter({active: points})` (new Counter).
- `respot_balls`: not legal -> `spot_ball(cue, head_spot, False)`; `needs_spotting` -> `spot_ball("9", foot_spot, True)` (spots 9 on foot spot or nearest free toward foot rail). Order: cue first, then 9.
- `process_shot`: `super()`, `_count_foul()`, then logs: potted non-cue (neutral if turn_over else good), off-table non-cue (bad), `"Illegal shot! {reason}"` (bad), `if turn_over and not game_over`: `"{last_player.name} is up!"` (good).
- `_count_foul`: legal -> reset to 0; else `+=1` and at ==2 log `"Warning: {name} is on two fouls. A third loses the rack."` (bad).
- `copy() -> _NineBall` (277): new `_NineBall()`; deep-copies `score`, `consecutive_fouls`; copies `shot_number`, `turn_number`; `attrs.evolve` of `shot_constraints`; `players` SHARED reference; `active_idx`; `log.copy()`. `shot_info` copy intended but see Q-N2.

Per-shot summary table (9-ball): ball in hand ANYWHERE after every foul (no push-out, no break kitchen rule); break = `shot_number == 0`; points 1/ball, 2 for 9 (APA-style, not used for winner); game over: legal 9 pocketed, or 3rd consecutive foul; winner: active if legal else last_player.

Quirks (nine ball):
- Q-N1 `Counter.__add__` drops non-positive entries: after a legal shot with 0 points, `self.score + Counter({name: 0})` removes the key (and `score[name]` still reads 0 for missing). Score dict equality in tests depends on this (port: do not keep zero entries after `+`; but illegal shots return the previous Counter untouched, which may contain keys).
- Q-N2 `copy()` line 284: `hasattr(game, "shot_info")` checks the NEW game (always False), so `shot_info` is never copied; copy has no `shot_info`. Also `breaking`-like state not applicable. Port decision needed (bug-for-bug vs fix).
- Q-N3 No `three_foul_rule` switch; `consecutive_fouls` never reset on rack end (a single game = one rack).
- Q-N4 Third foul counts only that player's own consecutive shots (reset on their legal shot); the opponent's shots do not reset it.
- Q-N5 `is_legal` order: `is_lowest_hit_first` uses `StateProbe.START` which falls back to current state for unsimulated systems (Q-U2); on a real shot `history[0]`.
- Q-N6 `_is_cushion_hit_after_first_contact` counts ANY cushion event after first cue contact (including by the cue ball before it... it is time `>` first contact only).
- Q-N7 Unused imports: `Player`, `by_ball` etc are used; `StrEnum` explicit values avoid `auto`.

---

## 7. `ruleset/three_cushion.py` (247 lines) — UMB carom

Imports: `Counter`; `events.datatypes.{Event,EventType}`; `events.filter.{by_ball,by_time,by_type,filter_events}`; `ruleset.datatypes.{BallInHandOptions,Player,Ruleset,ShotConstraints,ShotInfo}`; `ruleset.utils.{center_spot,foot_spot,get_id_of_first_ball_hit,get_off_table_ball_ids_during_shot,head_spot,is_ball_occupying,respot}`; `System`; `StrEnum`.
Constants: `RED = "red"`. Ball ids: `"white"`, `"yellow"`, `"red"`.
`Reason(StrEnum)`: `NONE=""`, `BALLS_OUTSIDE="Ball(s) off the table"`, `RED_NOT_FIRST="The opening stroke must be played directly on the red"`.

Functions:
- `_other(cue, event) -> str` (47): first id in `event.ids` != cue; `ValueError(f"Event {event} does not involve a ball other than '{cue}'")`.
- `is_point(shot) -> bool` (55): `cue_id = shot.cue.cue_ball_id`; iterate `BALL_BALL` events involving cue in order, collecting distinct other ids; at the moment the set reaches 2 take that event as `second_ob_collision` (loop `for/else`: not both hit -> False); count events of type linear|circular cushion, involving `cue_id`, with time strictly `< second_ob_collision.time` (`by_time(t, after=False)`); `>= 3`. Imported by tests.
- `is_legal(shot, opening) -> (bool, str)` (98): any ball off table -> `(False, BALLS_OUTSIDE)`; `opening and first_ball_hit(cue=cue_ball_id) != "red"` -> `(False, RED_NOT_FIRST)`; else legal. (No-hit first stroke => id None != red -> foul on opening.)
- `is_turn_over(shot, legal)` (113): `not legal or not is_point`.
- `is_game_over(score, active, turn_over, win_condition)` (118): False if turn_over; else `score[active.name] == win_condition` (equality, not `>=`).
- `next_cue(current_cue, num_players)` (127): asserts cue in (white,yellow,red) and `num_players in (2,3)`; 3 players: white->yellow->red->white; 2 players: yellow->white, anything else (white/red)->yellow.
- `spots(shot) -> dict[str,(x,y)]` (137): `shooter = shot.cue.cue_ball_id`; `(opponent,) = [ids not in (red, shooter)]` (ValueError unless exactly 3 balls); returns ordered dict `{red: foot_spot, shooter: head_spot, opponent: center_spot}`.
- `spot_jumped_balls(shot, ball_ids)` (152): for each jumped id sorted by position in `list(ball_spots)` (red, shooter, opponent): `target=ball_id`, loop: `occupant = is_ball_occupying(shot, ball_id, *spot[target])`; None -> `respot` there and stop; else `assert occupant not in tried` (message "Every spot is occupied"), add, `target = occupant`.

`_ThreeCushion(Ruleset)` (173): ctor `__init__(*args, win_condition: int = 10, **kwargs)` sets `win_condition` then `Ruleset.__init__(*args, **kwargs)`.
- `initial_shot_constraints`: `NONE, movable=[], cueable=["white"], hittable=("red",), call_shot=False`.
- `build_shot_info`: `legal,reason = is_legal(shot, opening = shot_number == 0)`; `turn_over`; `score = get_score(self.score, turn_over)`; `game_over = is_game_over(score, active, turn_over, win_condition)`; `winner = active if game_over else None`.
- `get_score(score, turn_over)`: turn_over -> returns same Counter; else `score[active.name] += 1` IN PLACE and return it.
- `next_shot_constraints`: `cueable = current cueable` (assert not None); if `shot_info.turn_over`: `[next_cue(cueable[0], len(players))]`; returns `NONE, movable=[], cueable, hittable=(), call_shot=False`. (Shooter's ball id rotates; `advance` then sets `shot.cue.cue_ball_id = cueable[0]`.)
- `respot_balls`: if any ball left the table -> `spot_jumped_balls(shot, jumped_ids)`. Uses `shot.cue.cue_ball_id` of the shot just played (before the cue changes in `advance`).
- `process_shot`: `super()`, if not legal log `"Foul! {reason}"` (bad); if turn_over log `"{last_player.name} is up!"` (good). Note: logged even on game over? No: `turn_over` is False when game_over.
- `copy` -> `NotImplementedError`.

Summary (3-cushion): legality only: nothing off table and, on the opening stroke, red first. Point = cue touches both other balls with >= 3 cue-ball cushion contacts before the second ball contact; legal+point keeps turn and scores +1; anything else quits turn; foul gives no ball in hand, jumped balls respotted; game over at exactly `win_condition` (default 10), winner = shooter, ties impossible.

Quirks (three cushion):
- Q-T1 `is_game_over` uses `==`; `get_score` increments by 1 per shot so exact. Mutation in place of `self.score` (Q-D2).
- Q-T2 `is_point` ignores legality; legality combined only in `is_turn_over`. A foul (ball off table) with a valid cannon: turn over, no point.
- Q-T3 `next_cue` for 2 players maps "red" -> "yellow" (never happens).
- Q-T4 `spots()` raises if ball count != 3; `spot_jumped_balls` `assert` message "Every spot is occupied".
- Q-T5 Unused import `Player` is used only by `is_game_over` signature; `by_ball`, `by_time` used.
- Q-T6 `is_point` counts cushion events by `cue_id` only for cues which are `BALL` agents; also counts both linear and circular cushion events (pocket jaw tips included, for pocketless carom tables not relevant).

---

## 8. `ruleset/sum_to_three.py` (160 lines) — pooltool's own carom game

Imports: `Counter`; `EventType`; `events.filter.{by_ball,by_type,filter_events,filter_type}`; `ruleset.datatypes.*`; `ruleset.utils.{foot_spot,get_off_table_ball_ids_during_shot,head_spot,is_ball_occupying,respot}`; `System`; `StrEnum`.
Constants: `CUE="cue"`, `OBJECT="object"`, `CUSHIONS=[BALL_LINEAR_CUSHION, BALL_CIRCULAR_CUSHION]`.
`Reason`: `NONE=""`, `BALLS_OUTSIDE="Ball(s) off the table"`.

- `is_point(shot)` (47): any `BALL_BALL` event exists (no check of which balls; only 2 balls) AND `len(filter_events(events, by_type(CUSHIONS), by_ball([CUE, OBJECT]))) == 3` — total cushion events over the WHOLE shot for either ball, exact equality (3, not >=).
- `is_legal(shot)` (58): any ball off table -> `(False, BALLS_OUTSIDE)`.
- `is_turn_over(shot, legal)` (66): `not legal or not is_point`.
- `is_game_over(score, active, turn_over, win_condition)` (70): same as three cushion.
- `spots(shot)` (79): `{cue: head_spot, object: foot_spot}`.
- `spot_jumped_balls(shot, ball_ids)` (84): for each jumped id (in event order): `(x,y)` = its own spot; if `is_ball_occupying` returns an occupant -> use the occupant's spot (single swap, no loop); `respot`.

`_SumToThree(Ruleset)` (98): ctor `(*args, win_condition=10, **kwargs)`.
- `initial_shot_constraints`: `NONE, movable=[], cueable=["cue"], hittable=("object",), call_shot=False`.
- `build_shot_info`: identical flow to three cushion (legal, turn_over, `get_score(self.score, turn_over)` in-place +1 when turn continues, game_over via `==`, winner = active if game_over else None).
- `next_shot_constraints`: returns `self.shot_constraints` (same object, unchanged).
- `respot_balls`: jumped (off table) balls -> `spot_jumped_balls`.
- `process_shot`: foul log `"Foul! {reason}"` (bad); turn_over log `"{last_player.name} is up!"` (good).
- `copy` -> `NotImplementedError`.

Quirks:
- Q-3a `is_point` counts cushions of both balls over the entire shot (also those after the balls part from each other); a shot with a ball-ball hit and 3 cushion events total, regardless of order (cushion before the first ball contact counts).
- Q-3b `spot_jumped_balls` has a single swap step (no loop, unlike three cushion): balls are processed in event order; `is_ball_occupying` ignores balls still in `off_table`/`pocketed` state, so with both balls off the table each goes to its own spot (the first respotted ball is then seen as occupant for the second only if their spots overlap, which they do not on a normal table).
- Q-3c Ball ids `"cue"`/`"object"` hard-coded; `shot.cue.cue_ball_id` ignored.

---

## 9. `ruleset/snooker/__init__.py` (5 lines)
Re-exports `_Snooker` from `core`.

## 10. `ruleset/snooker/balls.py` (85 lines)

Imports: `collections.abc.Iterable`, `attrs`, `pooltool.layouts.snooker_color_locs`, `StrEnum,auto`.

- `BallGroup(StrEnum)`: `REDS="reds"`, `COLORS="colors"`.
  - `balls -> tuple[str,...]` from `_group_to_balls_dict`: `REDS -> ("red_01".."red_15")`, `COLORS -> ("yellow","green","brown","blue","pink","black")`.
  - classmethod `get(balls) -> BallGroup`: line 22 `if balls in _group_to_balls_dict:` tests membership in dict KEYS (BallGroup), a tuple is never a key => dead branch (intended `_balls_to_group_dict`). Effective behaviour: `all(b in COLORS for b in balls)` -> COLORS (also for empty tuple `()` and single colours like `("blue",)`); `all(b in REDS ...)` -> REDS; else `ValueError(f"Cannot match {balls} to a BallGroup")` (e.g. mixed).
- `BallInfo` (`@attrs.define`): fields `id: str`, `color: bool`, `order: int`, `points: int`, `respot: tuple[float,float]|None = field(default=None, init=False)`. `__attrs_post_init__`: id `"red"` -> leaves None; else `respot = snooker_color_locs[id].relative_to` (asserts tuple). Fractions are table-relative: `white (7/12, 0.2045)`, `yellow (0.666, 0.2045)`, `green (0.333, 0.2045)`, `brown (0.5, 0.2045)`, `blue (0.5, 0.5)`, `pink (0.5, 0.75)`, `black (0.5, 10/11)` (from `layouts.py:423-431`).
- `ball_infos_dict` (id, color, order, points): `white(F,-1,4)`, `red(F,-1,1)`, `yellow(T,0,2)`, `green(T,1,3)`, `brown(T,2,4)`, `blue(T,3,5)`, `pink(T,4,6)`, `black(T,5,7)`. (`white` points=4 is used only for the minimum foul value.)
- `_match_ball_id_to_key(ball_id)`: `startswith("red_")` -> `"red"`.
- `ball_info(ball_id) -> BallInfo`: `KeyError` for unknown ids.
- `ball_infos(ball_ids=None) -> dict[str, BallInfo]`: None -> shallow copy of dict (keyed by `white`,`red`,...); else `{ball_id: ball_info(ball_id)}` keyed by the REAL ids (e.g. `red_03`).
numpy: none. Randomness: none.

## 11. `ruleset/snooker/utils.py` (234 lines)

Imports: `Iterable`; `ruleset.datatypes.ShotConstraints`; `snooker.balls.{BallGroup,ball_info,ball_infos,ball_infos_dict}`; `ruleset.utils.{get_ball_ids_on_table,get_out_of_play_ball_ids,get_pocketed_ball_ids_during_shot,is_ball_occupying,is_ball_off_table,is_ball_pocketed,is_target_group_hit_first,respot,spot_ball}`; `System`; `StrEnum,auto`.
`Reason(StrEnum)`: `NONE=""`, `CUE_POCKETED="Cue ball in pocket!"`, `CUE_OFF_TABLE="Cue ball forced off the table!"`, `NO_BALL_HIT="No ball contacted!"`, `OFF_BALL_HIT_FIRST="First contact made with a ball that's not on!"`, `OFF_BALL_POCKETED="Pocketed a ball that's not on!"`, `BALL_OFF_TABLE="Forced a ball off the table!"`.
`GamePhase(StrEnum)`: `SEQUENTIAL="sequential"`, `ALTERNATING="alternating"`.

| function (line) | purpose |
|---|---|
| `is_cue_ball_out_of_play(shot)` (37) | "white" pocketed or off table (events) |
| `spot_of(shot, ball_id) -> (x,y)` (42) | `(relative[0]*w, relative[1]*l)`; asserts `respot` not None (reds have none) |
| `spot_colour(shot, ball_id)` (49) | own spot if `is_ball_occupying` is None -> `respot`; else the colours sorted by `-points` (black 7 ... yellow 2) -> first whose spot is free; else `spot_ball(shot, ball_id, own, toward_foot_rail=True)` (up the long string to the top/foot cushion, then back). (7(h) "centre line below" is realized by the `spot_ball` fallback to the second search direction) |
| `spot_colours(shot, ball_ids)` (71) | `sorted(ball_ids, key=-points)` (stable; highest value first), `spot_colour` each |
| `spot_cue_ball(shot)` (77) | `spot_ball(shot, "white", spot_of("white"), toward_foot_rail=False)` (search from the D spot toward head rail) |
| `get_next_player_ball_group(shot)` (82) | reds done -> COLORS else REDS |
| `get_continued_player_ball_group(shot, constraints)` (90) | reds done -> COLORS; else toggle: `COLORS if BallGroup.get(constraints.hittable) is REDS else REDS` |
| `are_reds_done(shot)` (101) | no red id in `get_ball_ids_on_table(shot, at_start=False)` (history[-1] states) |
| `game_phase(shot, legal)` (128) | reds remain -> ALTERNATING; else ALTERNATING if `is_transition_to_sequential_mode` else SEQUENTIAL |
| `is_transition_to_sequential_mode(shot, legal)` (139) | `are_reds_done and any "red_*" pocketed during shot and legal` |
| `on_final_black(shot)` (157) | balls on table at START (history[0]) == exactly 2 and contains white and black |
| `get_on_balls(constraints)` (166) | if group of `hittable` is COLORS and `len(hittable) > 1`: asserts `call_shot` and `ball_call is not None` ("Call shot must be true in this instance", "Ball must be called by this point") and returns `(ball_call,)`; else `hittable` |
| `is_off_ball_pocketed(shot, constraints)` (190) | any ball pocketed during shot not in `set(on_balls) | {"white"}` |
| `is_off_ball_hit_first(shot, constraints)` (195) | `not is_target_group_hit_first(shot, on_balls, cue="white")` (no hit -> True) |
| `get_lowest_pottable(shot)` (199) | among balls not out of play (CURRENT states, after respot) take `ball_infos(ids)` with `color` True; `min(key=points).id` -> the lowest colour id (ValueError on empty) |
| `get_color_balls_to_be_potted(shot, legal, ball_call)` (213) | all colours with `points >= points(get_lowest_pottable(shot))` (iterating `ball_infos_dict`: yellow,green,brown,blue,pink,black order); plus `ball_call` appended if not legal and the called ball was pocketed or off table |
| `get_foul_points(offending_balls)` (232) | `max(4, max(points))` (value of the highest-value ball involved, min 4) |

Quirks (snooker utils): Q-K1 `balls.py:22` dead branch. Q-K2 `get_color_balls_to_be_potted` can list a colour twice (`ball_call` appended even if already counted as >= lowest) — harmless because `spot_colours` filters by "not on table" first but a duplicate id would be spotted twice (second call finds its own spot occupied by itself? `is_ball_occupying` excludes `ball_id` itself, so second spot is the same place; idempotent). Q-K3 `get_lowest_pottable` uses CURRENT states (post-respot) whereas `are_reds_done`/`on_final_black` use history; `shot.balls` iteration includes the cue "white" (color False so filtered).

## 12. `ruleset/snooker/core.py` (310 lines) — WPBSA snooker

Imports: `Counter`; datatypes; `snooker.balls.{BallGroup,ball_info}`; `snooker.utils.*` (above); `ruleset.utils.{get_ball_ids_on_table,get_id_of_first_ball_hit,get_off_table_ball_ids_during_shot,get_pocketed_ball_ids_during_shot,is_ball_hit,is_ball_off_table,is_ball_pocketed}`; `System`.
Ball ids: `"white"` cue, `red_01..red_15`, six colours. Pocket call: constant `"lb"`.

Module functions:
- `is_legal(shot, constraints) -> (bool, Reason)` (54), first match: white pocketed -> CUE_POCKETED; white off table -> CUE_OFF_TABLE; no `BALL_BALL` event -> NO_BALL_HIT; first white contact not in `get_on_balls` -> OFF_BALL_HIT_FIRST; any pocketed ball not on (and not white) -> OFF_BALL_POCKETED; any ball off table (including non-white) -> BALL_OFF_TABLE; else legal.
- `is_turn_over(shot, constraints, legal)` (86): not legal -> True; no balls pocketed -> True; else asserts (white not pocketed; no off-ball pocketed; if hittable group is COLORS `num_pocketed == 1`) and returns False.
- `is_game_over(shot, legal)` (116): `on_final_black` required; foul -> True; legal -> `"black" in pocketed ids (excluding white)`.
- `decide_winner(players, points, game_over) -> Player|None` (141): None if not over; `max_points = max(points.values())`; players with max; tie (>1) -> None; return the matching `Player` by name; else `ValueError(f"points key '{name}' doesn't match passed Player names")`. (`points` iteration order = Counter insertion order.)

`_Snooker(Ruleset)` (162):
- ctor `(*args, **kwargs)`: `Ruleset.__init__`, THEN `self.phase = GamePhase.ALTERNATING` (set after the base ctor).
- property `active_group = BallGroup.get(shot_constraints.hittable)`.
- `initial_shot_constraints`: `SEMICIRCLE, movable=["white"], cueable=["white"], hittable=REDS.balls, call_shot=False` (no ball_call/pocket_call).
- `build_shot_info`: `legal,reason = is_legal`; `turn_over`; `game_over`; `score = get_score(shot, turn_over, legal)`; `winner = decide_winner(players, score, game_over)`.
- `get_score(shot, turn_over, legal)` (259): legal and turn_over -> `self.score` unchanged. legal and not turn_over: asserts no white pocketed; REDS group: for each pocketed id assert it is red, `score[active] += points (1)`; COLORS group: asserts exactly one pocketed ball and in COLORS, `score[active] += points`. NOT legal: `offending = set(pocketed ids during shot) ∪ set(off table ids) ∪ {"white"} ∪ {first ball hit by white, if any} ∪ ({ball_call} if `constraints.call_shot`)` (asserts `ball_call` not None when call_shot); `score[last_player] += get_foul_points(offending)`. Returns `self.score` (mutated in place).
- `next_shot_constraints(shot)` (197) (note: runs in `advance`, i.e. AFTER `respot_balls`):
  1. `self.phase = game_phase(shot, shot_info.legal)` (side effect).
  2. `gets_ball_in_hand = is_cue_ball_out_of_play(shot)` (events, white pocketed or off table).
  3. `ball_group = get_next_player_ball_group(shot)` if turn_over else `get_continued_player_ball_group(shot, self.shot_constraints)`.
  4. ALTERNATING phase: `hittable = ball_group.balls`, `call_shot = ball_group is COLORS`, `ball_call=None`. SEQUENTIAL: `lowest = get_lowest_pottable(shot)`; `hittable=(lowest,)`, `call_shot=True`, `ball_call=lowest`.
  5. `pocket_call = "lb"` ALWAYS (FIXME line 217, GUI needs a pocket).
  6. Returns `ShotConstraints(ball_in_hand = SEMICIRCLE if gets_ball_in_hand else NONE, movable = ["white"] if gets_ball_in_hand else [], cueable=["white"], hittable, call_shot, ball_call, pocket_call)`. Note: every shot after the first has `pocket_call="lb"` even for reds (`call_shot=False`).
- `respot_balls(shot)` (236): uses `self.phase` (value left by the PREVIOUS `next_shot_constraints`, Q-K4). ALTERNATING: candidate colours = all six colours; else `ball_call = self.shot_constraints.ball_call` (assert not None) and `colours = get_color_balls_to_be_potted(shot, legal, ball_call)`. `on_table = get_ball_ids_on_table(shot, at_start=False)` (history[-1]); `spot_colours(shot, [c for c in colours if c not in on_table])`; then `if "white" not in on_table: spot_cue_ball(shot)`. Reds never respotted. NB: uses end-of-shot HISTORY to decide what is "on table", but `spot_*` use CURRENT states.
- `process_shot`: `super()`, log potted non-white (neutral if turn_over else good), `"Illegal shot! {reason}"` (bad), `"{last_player.name} is up!"` (good) if turn_over (logged even on game over since turn_over may be True).
- `copy` -> `NotImplementedError`.

Summary (snooker): legality by `on`-balls (reds, or the called colour/lowest colour); foul penalty to opponent = max(4, value of highest ball involved: pocketed, off table, first hit, called ball, cue=4); turn continues only after a legal pot; reds then colour alternate; after the last red phase = ALTERNATING for the transition shot (player may pick any colour), then SEQUENTIAL; colours respotted (ALTERNATING phase: all missing colours; SEQUENTIAL: those >= lowest pottable and the called ball if potted illegally); cue ball off table/pocketed -> ball in hand in the D (`SEMICIRCLE`) and cue placed at the D spot; game over only on the final black (white+black only at start): any foul or black pocketed; winner highest score, tie -> None.

Quirks (snooker core):
- Q-K4 Ordering bug-like dependency: `process_shot` (respot) runs before `advance`/`next_shot_constraints`, so `respot_balls` uses the phase of the previous shot, and on game over `phase` is never updated. Port with the identical call order.
- Q-K5 `is_turn_over`/`get_score` assertions are reachable (AssertionError) e.g. multiple reds then a colour in the same shot (colour pocketed on a reds shot is illegal first, so unreachable for legal), `get_on_balls` asserts when playing colours in alternating phase without a called ball (GUI must call; headless callers must set `ball_call`). In the port, assertions should be `panic!`/`Result::Err` consistently (decide in contract).
- Q-K6 `decide_winner` fails with `ValueError` on empty `points` (`max()` of empty) — unreachable in practice (final black needs prior fouls/pots... not strictly: a frame decided at the first foul on the final black with nobody having scored AND foul awards >=4 => someone always has points).
- Q-K7 `get_score` foul branch: `first_hit` may be a red id -> `ball_info` maps to "red" (1 point); `offending_balls` includes `"white"` so the minimum is 4; `get_foul_points` iterates a `set` (order irrelevant for max).
- Q-K8 Doc says concessions, free ball, miss rule, re-spotted black on a tie not implemented.
- Q-K9 `last_player` used as the penalty recipient/is-up player (two players).
- Q-K10 `pocket_call` `"lb"` literal; consumed by `ShotConstraints.can_shoot()` for colours.

---

## 13. `ai/__init__.py` (0 lines) — empty. `pooltool/__init__.py` imports `pooltool.ai`, `ai.aim` (as `pt.aim`), `ai.pot` (as `pt.pot`).

## 14. `ai/action.py` (31 lines)

Imports: `attrs`, `objects.cue.datatypes.Cue`.
`Action` (`@attrs.define`, fields all required `float`): `V0`, `phi`, `theta`, `a`, `b`.
- `apply(cue: Cue) -> None`: assigns `cue.V0, phi, theta, a, b` directly (bypasses `Cue.set_state`; `Cue` fields have plain defaults, no validators — checked: `grep validator` in `objects/cue/datatypes.py` finds none).
- classmethod `from_cue(cue) -> Action`: positional `cls(cue.V0, cue.phi, cue.theta, cue.a, cue.b)`.
No numpy, no randomness, no I/O.

## 15. `ai/aim/__init__.py` (6 lines): re-exports `at_ball`, `at_pos` from `ai.aim.core`.

## 16. `ai/aim/core.py` (152 lines)

Imports: `functools.partial`, `typing.overload`, `numpy as np`, `NDArray`, `pooltool.ptmath`, `objects.ball.datatypes.Ball`, `System`.
numpy/ptmath used: `np.array`, `np.abs`, `np.pi`, `np.arccos`, `np.sin`, `np.cos`, `np.arctan`; `ptmath.unit_vector` (jitted, 3D only), `ptmath.angle` (jitted), `ptmath.norm3d` (jitted), `ptmath.solve_transcendental` (python bisection). Randomness: none. I/O: none.

| function | signature | purpose |
|---|---|---|
| `at_pos` (overloads 12-17, impl 20) | `at_pos(system, pos)` or `at_pos(cue_ball, pos) -> float` | degrees phi to aim cue ball at `pos`; `assert len(args)==2`; dispatch by `isinstance(args[0], System)` (uses `system.balls[system.cue.cue_ball_id]`) or `Ball`, else `TypeError("Invalid arguments for at_pos")` |
| `_at_pos` (31) | `(cue_ball, pos) -> float` | `v = unit_vector(np.array(pos) - cue_ball.state.rvw[0])` (3D), `direction = ptmath.angle(v)` = `arctan2(vy,vx) - arctan2(0,1)`, wrapped by `+2π` if negative -> [0, 2π); returns `direction * 180 / np.pi` (multiply then divide, not `* (180/π)`) |
| `at_ball` (overloads 38-43, impl 46) | `at_ball(system, ball_id, *, cut=0.0)` or `at_ball(cue_ball, object_ball, *, cut=0.0) -> float` | hand-rolled overload resolver: positional args by type (System; Ball (1st=cue, 2nd=object, 3rd -> `TypeError("Too many Ball instances provided")`); str=ball_id; else `TypeError("Unexpected positional argument of type ...")`), keyword overrides (`cue_ball`, `object_ball`, `system`, `ball_id`, `cut`); validation: `system and ball_id` (truthiness!) and no Ball given, else `cue_ball and object_ball`, else `TypeError`; leftover kwargs -> `TypeError("Unexpected keyword arguments: ...")`; then `_at_ball` |
| `_at_ball` (123) | `(cue_ball, object_ball, cut=0.0) -> float` | `phi = at_pos(cue_ball, object_ball.rvw[0])`; if `cut == 0.0` return phi; `assert -89.0 <= cut <= 89.0` ("Cut must be less than 89 and more than -89"); `left = cut < 0`; `cut = abs(cut)*π/180`; `R = object_ball.params.R`; `d = norm3d(obj.rvw[0] - cue.rvw[0])`; `d = max(d, 2R)`; bisection root `dphi` of `_transcendental` on `[0, π/2 - arccos(2R/d)]` (`tol=1e-5`, `max_iter=100`, defaults of `solve_transcendental`); `phi = (phi + 180/π * (dphi if left else -dphi)) % 360` (python float modulo => result in [0,360)) |
| `_transcendental` (149) | `(dphi, cut, R, d) -> float` | `a = 2R sin(cut-dphi)`, `b = d - 2R cos(cut-dphi)`, returns `arctan(a/b) - dphi` |

`ptmath.solve_transcendental` semantics (used here; ptmath scope belongs to another inventory): `if f(a)*f(b) >= 0: ValueError("Function must have opposite signs at the interval endpoints")`; loop `c=(a+b)/2`; return c if `f(c)==0 or (b-a)/2 < tol`; `if f(c)*f(a) < 0: b=c else: a=c`; after `max_iter` returns last c (the docstring's RuntimeError is not raised).
Quirks (aim):
- Q-A1 `cut` accepted only as keyword in the new-style API; `at_ball(system, "1", cut=0)` (int 0 equals 0.0 -> straight shot) used by tests (`tests/evolution/event_based/test_simulate.py:608,676`).
- Q-A2 Truthiness tests (`if system and ball_id`, `elif cue_ball and object_ball`) mean empty-string ball id raises the generic TypeError.
- Q-A3 `_at_pos` on identical positions yields NaN (division by zero norm without `handle_zero`); no error.
- Q-A4 Only the XY direction matters (z ignored by `angle`) but the 3D unit vector is normalized including z; the result is unaffected.
- Q-A5 Cut sign convention: `cut < 0` ("left") adds `+dphi`, positive cut subtracts.
- Q-A6 Range differs from `pot.calc_potting_angle` (atan2 in (-180,180]) vs `at_pos` ([0,360)).

## 17. `ai/pot/__init__.py` (22 lines)

Imports: `Callable`, `attrs.define`, `ai.pot.core.{calc_potting_angle,pick_easiest_pot}`, `objects.{Ball,Pocket,Table}`, `System`.
`PottingConfig` (`@define`, mutable): `calculate_angle: Callable[[Ball, Ball, Table, Pocket], float]`, `choose_pocket: Callable[[System, Ball], Pocket | None]` (both required); staticmethod `default() -> PottingConfig` = `(calc_potting_angle, pick_easiest_pot)`. Rust: struct with two boxed `Fn` or fn pointers.

## 18. `ai/pot/core.py` (493 lines)

Docstring: simple aiming; cut/spin throw ignored; no bank shots; interfering balls "not detected" (but `viable_pockets` does occlusion tests).
Imports: `math`, `math.degrees`, `Iterable`, `attrs`, `numpy as np`, `NDArray`, `pooltool.constants as const`, `objects.{Ball,BallState,Pocket,Table}`, `ptmath.{are_points_on_same_side,find_intersection_2D,norm2d,norm3d,point_on_line_closest_to_point,unit_vector,unit_vector_slow}`, `System`.
Type alias `Coordinate = NDArray[np.float64]`.
numpy used (distinct): `np.atan2` (numpy>=2 alias of arctan2), `np.linalg.det` (list of two 2-vectors -> 2x2 LAPACK det via LU with partial pivoting; not exactly `ad-bc`), `np.dot`, `np.inf`, `np.empty`, `np.abs`, `np.sin`, `np.pi`, `np.array`. math: `math.atan2`, `math.degrees`, `degrees`. Randomness: none. I/O: none.
Required table data: `table.cushion_segments.linear[str] -> LinearCushionSegment{p1,p2 (3D arrays), lx, ly, l0 (line coefficients lx*x+ly*y+l0=0)}`, `.circular[str] -> CircularCushionSegment{center (3D), radius}`, `table.pockets: dict[str, Pocket{id, center (3D)}]`, `table.w`, `table.l`.

`Jaw` (`@attrs.define(frozen=True)`): `left_edge, left_rail, left_tip, right_edge, right_rail, right_tip: str`; `corner: bool` (all required).
`pocket_jaw_map: dict[str, Jaw]` (line 57) — exact data:
| pocket | left_edge | left_rail | left_tip | right_edge | right_rail | right_tip | corner |
|---|---|---|---|---|---|---|---|
| lb | "1" | "18" | "1t" | "2" | "3" | "2t" | True |
| lc | "4" | "3" | "4t" | "5" | "6" | "5t" | False |
| lt | "7" | "6" | "7t" | "8" | "9" | "8t" | True |
| rb | "16" | "15" | "16t" | "17" | "18" | "17t" | True |
| rc | "13" | "12" | "13t" | "14" | "15" | "14t" | False |
| rt | "10" | "9" | "10t" | "11" | "12" | "11t" | True |
(Keys are the 6 pocket ids of the standard 6-pocket table `objects/table/layout.py`; other tables with other ids => `KeyError`.)

Functions (all plain Python, no jit):
| function (line) | signature | behaviour |
|---|---|---|
| `angle_between_vectors` (35) | `(v1, v2) -> float` | `degrees(np.atan2(np.linalg.det([v1, v2]), np.dot(v1, v2)))`, signed, (-180,180]. Different from `ptmath.angle_between_vectors` (3D radians) |
| `potting_point_side` (67) | `(_: Ball, table, pocket) -> Coordinate(2)` | `lrail=linear[left_rail]`, `rrail=linear[right_rail]`; for each of the 4 endpoint pairs `(l.p1,r.p1),(l.p1,r.p2),(l.p2,r.p1),(l.p2,r.p2)` in this order: `dist = norm3d(pl-pr)`; strict `<` update of min and `MBJ = (pl + (pr-pl)/2)[:2]` (midpoint) |
| `potting_point_corner` (93) | `(ball, table, pocket) -> Coordinate(2)` | first `potting_point_jaw_treatment`; if not None return it (pocket center xy). Else `ACI = find_intersection_2D(lrail, rrail)` (tuple, used in numpy arithmetic: `ACI - ball.xyz[:2]` -> ndarray); `ball_to_ACI`; `lrail_unit = unit_vector(lrail.p2-lrail.p1)[:2]`, same for r; flip sign of each if `dot(ball_to_ACI, unit) < 0` (in place `*= -1`); `theta_l = |angle_between_vectors(ball_to_ACI, lrail_unit)|` (deg), same r; `assert theta_l <= 90 and theta_r <= 90`; if `theta_l < theta_r`: `theta = 45 - theta_l`, `offset_dir = -rrail_unit` else `theta = 45 - theta_r`, `offset_dir = -lrail_unit`; `assert 45 >= theta >= 0`; `offset_mag = sin(π/90 * theta) * R`; return `ACI + offset_dir*offset_mag` |
| `potting_point_jaw_treatment` (148) | `(ball, table, pocket) -> Coordinate\|None` | `lpoint = find_intersection_2D(lrail, ledge)`, `rpoint = (rrail, redge)`; `in_jaws = are_points_on_same_side(lpoint, rpoint, ball.xyz, pocket.center)` (cross products using only x,y; same side if product `>= 0`); returns `pocket.center[:2]` if in jaws else None |
| `get_potting_point` (188) | `(ball, table, pocket) -> Coordinate` | corner pocket -> `potting_point_corner` else `potting_point_side` |
| `calc_cut_angle` (197) | `(cueball, ghost_ball, potting_point) -> float` | `aim = ghost - cue`, `pocket = potting - ghost` (first two coords each, tuples -> arrays); `angle_between_vectors(aim, pocket)` degrees signed |
| `ball_ids_occluding_ballpath` (205) | `(ball, aim_spot, balls) -> set[str]` | `p1 = ball.xyz[:2]`, `p2 = aim_spot`; for each `_ball` != `ball.id`: **`if ball.state.s not in on_table: continue`** (checks `ball`, not `_ball`, Q-P1); `closest = point_on_line_closest_to_point(p1,p2,p0)`; `s = -dot(p1-closest, p2-p1)/dot(p2-p1,p2-p1)`; skip if `s<0 or s>1`; occluding if `norm2d(closest-p0) < 2*_ball.R` |
| `is_object_ball_occluded` (238) | `(cue, ball, table, pocket, balls) -> bool` | `aim_spot = calc_shadow_ball_center`; occluders of the CUE path to it, minus cue id and object ball id |
| `is_pocket_occluded` (251) | `(ball, table, pocket, balls) -> bool` | occluders of the OBJECT ball's path to the potting point (cue ball included as a possible blocker), minus `ball.id` |
| `is_room_for_cue_ball` (263) | `(ball, table, pocket, balls) -> bool` | shadow ball center must satisfy `R <= x <= w-R` and `R <= y <= l-R`; no other ball (any state incl. pocketed, incl. the cue) with `norm2d(_ball.xyz[:2] - shadow) < 2*_ball.R` (skips only `ball.id`) |
| `is_jaw_in_way` (287) | `(ball, table, pocket) -> bool` | corner pockets -> False; picks the jaw tip (circular segment) closer to the ball by `norm3d(tip.center - ball.xyz)` (left on tie? `left if d_l < d_r else right`); `closest = point_on_line_closest_to_point(ball.xyz[:2], potting_point, tip.center[:2])` (infinite line, no clamp); True if `norm2d(closest - tip.center[:2]) < tip.radius + ball.params.R` |
| `open_pockets` (326) | `(ball, table, balls) -> set[str]` | pockets with not occluded, room for cue ball, jaw not in way (no cue-path check; unused elsewhere) |
| `required_precision` (343) | `(cue_state, ball_state, table, pocket) -> float` | tips = `find_intersection_2D(rail, edge)` for left and right; `phi_left = |calc_cut_angle(cue.rvw[0][:2], ball.rvw[0][:2], ltip)|`, same right; returns `|phi_left - phi_right|` (docstring "FIXME this is tolerance") |
| `viable_pockets` (399) | `(cue, ball, table, balls, max_cut=80) -> list[(str,float)]` | iterate `table.pockets.values()` in dict order; `cut_angle = |calc_cut_angle(cue.xyz[:2], ball.xyz[:2], get_potting_point(ball,table,pocket))|` (computed for every pocket, before filters; note it uses the OBJECT BALL position as ghost, not the shadow ball); keep if not pocket-occluded and room and no jaw in way and not object-ball-occluded and `cut_angle <= max_cut`; append `(pocket.id, required_precision(cue.state, ball.state, table, pocket))`; return sorted ascending by precision (stable) |
| `calc_shadow_ball_center` (446) | `(ball, table, pocket) -> Coordinate` | `v = unit_vector_slow(potting_point - ball.xyz[:2])` (np.linalg.norm based); `ball.xyz[:2] - v * (2R)` |
| `calc_potting_angle` (461) | `(cueball, ball, table, pocket) -> float` | `math.degrees(math.atan2(dy, dx))` from cue xy to shadow ball center; range (-180, 180] |
| `pick_easiest_pot` (474) | `(system, ball) -> Pocket\|None` | `viable_pockets(cue_ball, ball, table, list(system.balls.values()))` with default `max_cut=80`; None if empty else `table.pockets[options[0][0]]` |

Quirks (pot):
- Q-P1 core.py:221 `ball.state.s` should be `_ball.state.s`: the check tests the moving ball's own state (always true for a live ball) so pocketed/off-table balls (whose xyz is parked) still count as occluders if they lie on the path. Port as is.
- Q-P2 `ball_ids_occluding_ballpath`'s `balls` iterable includes the cue ball and pocketed balls; `is_pocket_occluded` does not discard the cue id, so the cue ball can occlude the object ball's path to the pocket.
- Q-P3 `pick_easiest_pot` docstring says "smallest cut angle" but `viable_pockets` sorts ascending by `required_precision` = |phi_left - phi_right|, the angular window between jaw tips (a larger window means an easier pot). So it picks the SMALLEST window, arguably the hardest viable pocket (suspect bug, docs at 399-415 call it "ordered with lowest precision first"). Behaviour must be preserved.
- Q-P4 `potting_point_corner`'s comment says "linear interpolation" but the code is `sin(π/90 * theta) * R` (theta 0 -> 0, 45 -> R).
- Q-P5 `find_intersection_2D` docstring says it returns None when parallel; code raises `ValueError`. `viable_pockets` evaluates `get_potting_point` for ALL pockets first, so a degenerate pocket raises for the whole call.
- Q-P6 `assert theta <= 90.0` (127-128, 139) can fail when the ball is behind/beside the pocket corner; AssertionError surfaces to caller.
- Q-P7 `np.atan2` requires numpy >= 2.0 (alias). `np.linalg.det` = LAPACK `getrf`: for a 2x2, pivoting on the larger |first column| entry; bit results can differ in the last ulp from `a*d-b*c`. If bit-exactness vs. oracle matters, implement LU with partial pivoting (det = ±(pivot * (d - l*u)) as LAPACK does) or loosen the tolerance for `angle_between_vectors`.
- Q-P8 `math.degrees(x)` = `x * (180.0/π)` while `aim._at_pos` uses `x * 180 / π`; keep the two distinct expressions.
- Q-P9 `is_jaw_in_way` projects onto the infinite line through the ball and potting point (no segment clamp), so a jaw tip BEHIND the ball also counts.
- Q-P10 `potting_point_side` ignores `ball` and the jaw-treatment; `unused` param `_`.
- Q-P11 `Coordinate` mixing: `find_intersection_2D` returns a Python tuple; `ACI - ball.xyz[:2]` broadcasts to ndarray; `np.array([*ltip])` in `required_precision`.
- Q-P12 `viable_pockets` signature type says `balls: Iterable[Ball]` but is iterated several times (a generator would break) — callers pass lists.

---

## 19. Upstream tests relevant as oracle targets (tests/ruleset, 1338 lines)
`_helpers.py` (71; hand-built `make_shot`, `hit`, `rail`, `pocket`, `off_table`, `four_to_a_rail`), `test_eight_ball.py` (373), `test_nine_ball.py` (261), `test_snooker.py` (223), `test_sum_to_three.py` (142), `test_three_cushion.py` (203), `test_utils.py` (65). Tests import internals: `_EightBall`, `_NineBall`, `_Snooker`, `_SumToThree`, `_ThreeCushion`, `Reason` (per module), `BallGroup` (eight_ball and snooker.balls), `is_point` (three_cushion), `GamePhase`, `spot_of` (snooker.utils), `foot_spot/head_spot/center_spot/spot_ball`. The Rust port should expose the same internals (pub(crate) is not enough if integration tests live in `tests/`). No upstream test for `ai/pot` or `ai/aim` besides `aim.at_ball(system, "1", cut=0)` in `tests/evolution/event_based/test_simulate.py:608,676`. `docs/include_exclude.py` lists `pooltool.ai` and `pooltool.ruleset.snooker` as documented API.

## 20. Dependency order (porting)

Out-of-scope prerequisites (must exist first): `constants`, `ptmath` (`norm2d`, `norm3d`, `unit_vector`, `unit_vector_slow`, `angle`, `is_overlapping`, `point_on_line_closest_to_point`, `are_points_on_same_side`, `find_intersection_2D`, `solve_transcendental`), `utils.strenum`/`Timer`, `events.{datatypes,filter}`, `objects.{ball,cue,table}` incl. `cushion_segments`/`pockets`, `system.datatypes.System`, `game.datatypes.GameType`, `layouts` (`get_rack`, `snooker_color_locs`; for 8-ball rerack the RNG must exist).

Cycle note: `ruleset.datatypes` imports `ai.action`, and `ai.action` imports only `objects.cue`; there is no cycle.

Order:
1. `ai/action.py` (needs `objects.cue` only).
2. `ruleset/datatypes.py` (needs `ai/action`, `System`, `Timer`, strenum).
3. `ruleset/utils.py` (needs datatypes' `ShotConstraints`, events filters, ptmath::is_overlapping, `Ball`/`BallState`).
4. In parallel after 3 (each needs only datatypes + utils; all independent of each other):
   - `ruleset/sandbox.py`
   - `ruleset/nine_ball.py`
   - `ruleset/three_cushion.py`
   - `ruleset/sum_to_three.py`
   - `ruleset/eight_ball.py` (additionally needs `layouts::get_rack` + `GameType`)
   - snooker chain: `snooker/balls.py` (needs `layouts::snooker_color_locs`) -> `snooker/utils.py` -> `snooker/core.py` -> `snooker/__init__.py`
5. `ruleset/__init__.py` (registry `get_ruleset`; needs all of 4 plus `GameType`).
6. Independent of 1-5 (can start immediately after ptmath/objects exist; they do not import ruleset):
   - `ai/aim/core.py` + `ai/aim/__init__.py` (needs ptmath, `Ball`, `System`)
   - `ai/pot/core.py` -> `ai/pot/__init__.py` (needs ptmath, objects::{Ball,BallState,Pocket,Table}, `System`)
   - `ai/__init__.py` (empty).
Parallel groups: {aim}, {pot}, {sandbox, nine_ball, three_cushion, sum_to_three}, {eight_ball}, {snooker chain} — all mutually independent once `ruleset::{datatypes, utils}` exist.

## 21. Items the architect should decide (cross-cutting)
- Event/ball-history API shape needed by this scope: iterate events (filtered by type/ball/time), `Event::ids()`, `Event::agents()[0].id`, `ball.history[0]/[-1]`, `System.simulated`.
- How to model the `StrEnum` reason strings (`Reason` values are shown to the user and compared to strings in tests): enums with `as_str()` and a Display; `ShotInfo.reason` is a `String`.
- Whether to port bugs Q-E2, Q-N1, Q-N2, Q-K1, Q-K4, Q-P1, Q-P3 verbatim (CLAUDE.md says: port bugs, document under "Known upstream quirks").
- RNG for `rerack` (Q-E1): inject an RNG through the ruleset (no oracle comparison possible unless seeded Python `random`/`np.random` is replicated; consider testing only invariants).
- `Counter<String>` semantics: need `+` that drops non-positive entries (Q-N1), missing-key read = 0, insertion order preserved (snooker `decide_winner`).
- `Ruleset` as trait object (`Box<dyn Ruleset>`) with shared default methods (`process_shot`, `advance`, ...) overridden by subclasses calling `super()`; `process_shot` overrides in all rulesets call the base then add logs.
- `Log.timer` uses wall clock; tests must ignore `time`/`elapsed`.
