<!-- Copied from the wave-0 inventory; corrections are in CONTRACT.md section 0.3 and win over this text. -->

# Inventory: objects / system / events / serialize / config / layouts / game / utils / constants / error / interact / main

Pinned upstream: pooltool 0.6.0 @ 05297116 (extracted at `<upstream>/pooltool/`). Paths below are relative to that `pooltool/`.
This fork already has 3D features (`airborne`, `off_table` motion states, `BALL_TABLE`/`BALL_OFF_TABLE` events, `three_dimensional` setting, `CircularCushionSegment.arc_start/arc_span`, `Cue.theta` as cue elevation).
Python in scope: 31 files with code + 3 empty `__init__.py`. Verified-by-running facts are marked **[run]** (ran upstream with a scratch HOME; sample outputs: `<inventory scratch>/{ex,sim,ms}.json`, `ex.msgpack`, `sim.msgpack`).

Legend: attrs = `attrs.define` (slots, `eq=True` unless noted); "frozen" = `frozen=True`. `NDArray` = numpy float64 array. "cattrs" = converter machinery of `serialize/`.

## 0. Module index (lines counted with `wc -l`)

| Path | Lines | Role |
|---|---:|---|
| `__init__.py` | 92 | top-level API re-exports, `__version__` |
| `constants.py` | 79 | motion-state ints, EPS, MIN_DIST |
| `error.py` | 48 | exception hierarchy with boxed formatting |
| `interact.py` | 64 | `show()` singleton, `Game` re-export (GUI) |
| `main.py` | 17 | `run-pooltool` click entry (GUI) |
| `layouts.py` | 563 | rack generation (Dir, Jump, Pos, racks) |
| `game/__init__.py` | 7 | re-export |
| `game/datatypes.py` | 19 | `GameType` |
| `config/__init__.py` | 399 | settings (graphics/gameplay/system), proxy, global `settings` |
| `config/paths.py` | 11 | config dir constants (creates dirs on import) |
| `utils/__init__.py` | 183 | Run, Timer, TimeCode, classproperty, panda_path, memory, filesize |
| `utils/dataclasses.py` | 29 | numpy-safe attrs equality |
| `utils/strenum.py` | 46 | custom `StrEnum`, `auto` |
| `serialize/__init__.py` | 67 | global `conversion` + numpy/StrEnum hooks |
| `serialize/convert.py` | 95 | `Convert` multi-format converter wrapper |
| `serialize/serializers.py` | 67 | json/yaml/msgpack file IO, `SerializeFormat` |
| `events/__init__.py` | 56 | re-exports |
| `events/datatypes.py` | 443 | `EventType`, `AgentType`, `Agent`, `Event`, hooks |
| `events/factory.py` | 176 | event constructors |
| `events/filter.py` | 248 | filter combinators |
| `events/utils.py` | 15 | `event_type_to_ball_indices` |
| `system/__init__.py` | 11 | re-exports |
| `system/datatypes.py` | 749 | `System`, `MultiSystem`, global `multisystem` |
| `system/render.py` | 73 | `SystemRender` (GUI, panda) |
| `objects/__init__.py` | 61 | re-exports |
| `objects/datatypes.py` | 75 | `NullObject`, `Render` ABC (GUI) |
| `objects/ball/__init__.py` | 0 | empty |
| `objects/ball/datatypes.py` | 586 | `BallOrientation`, `BallState`, `BallHistory`, `Ball` |
| `objects/ball/params.py` | 210 | `BallParams`, `PrebuiltBallParams`, presets |
| `objects/ball/sets.py` | 169 | `BallSet`, `ballsets`, `get_ballset(_names)` |
| `objects/ball/render.py` | 495 | `BallRender` (GUI, panda) |
| `objects/cue/__init__.py` | 0 | empty |
| `objects/cue/datatypes.py` | 288 | `CueSpecs`, `PrebuiltCueSpecs`, `Cue` |
| `objects/cue/render.py` | 272 | `StrokeRecording`, `CueRender` (GUI) |
| `objects/table/__init__.py` | 0 | empty |
| `objects/table/specs.py` | 196 | table specs, `TableType`, `TableModelDescr` |
| `objects/table/collection.py` | 114 | `TableName`, `TABLE_SPECS`, default maps |
| `objects/table/components.py` | 448 | cushion segments, `Pocket` |
| `objects/table/layout.py` | 342 | geometry builders for cushions/pockets |
| `objects/table/datatypes.py` | 259 | `Table` |
| `objects/table/render.py` | 283 | `TableRender` (GUI, panda) |

Core vs GUI split of this scope: **core (headless, port to `crates/pooltool`)**: everything except `*/render.py`, `objects/datatypes.py::Render`, `interact.py`, `main.py`, `config` PRC part, `utils.panda_path`. **GUI (`crates/pooltool_gui`)**: the three `render.py`, `system/render.py`, `Render`, `interact`, `main`, `SystemConfig.apply_settings`.

Numba: **no `@jit/@njit` in this scope** (grep clean). `constants.use_numba_cache = True` is only a flag read by other modules (`ptmath`, `physics`). Numba functions used from this scope live in `ptmath/utils.py`: `norm3d` (`@jit(nopython=True, cache=...)`, `sqrt(squared_norm3d)`), `unit_vector(vector, handle_zero=False)` (`@jit(nopython=True, cache=...)`, `vector / norm3d(vector)`), `is_overlapping(rvw1, rvw2, R1, R2, min_spacer=0.0)` (plain python: `norm3d(rvw1[0]-rvw2[0]) < R1+R2+min_spacer`).

---

## 1. `constants.py` (79)

Imports: numpy only. Side effects at import: `np.set_printoptions(precision=16, suppress=True)`.

| Name | Value |
|---|---|
| `use_numba_cache` | `True` |
| `EPS` | `np.finfo(float).eps * 100` = 2.220446049250313e-14 |
| `MIN_DIST` | `1e-6` |
| `stationary` / `spinning` / `sliding` / `rolling` / `pocketed` / `airborne` / `off_table` | ints `0 / 1 / 2 / 3 / 4 / 5 / 6` |
| `state_dict` | `{0:"stationary",1:"spinning",2:"sliding",3:"rolling",4:"pocketed",5:"airborne",6:"off_table"}` |
| `on_table` | `{0,1,2,3}` |
| `nontranslating` | `{0,1,4,6}` (stationary, spinning, pocketed, off_table) |
| `out_of_play` | `{4,6}` |
| `energetic` | `{1,2,3,5}` (spinning, sliding, rolling, airborne) |

Numeric calls: `np.finfo`. Quirk: `airborne` is in neither `on_table` nor `nontranslating`; docstring of `airborne` says z=R moving downward counts as airborne (routing to ball-table detection).

## 2. `error.py` (48)

Imports: sys, textwrap. Plain classes.
- `_red_text(text)`: `"\033[0;31m{text}\033[0m"` iff `sys.stdout.isatty()`.
- `_normalize_whitespace(text)`: `" ".join(text.split())`.
- `PoolToolError(Exception)`: class attr `error_type = "General Error"`. `__str__`: normalize whitespace of `super().__str__()`, `textwrap.fill(msg, width=80)` split on `\n`, pad every line with `ljust(max_len)` (trailing spaces ARE emitted), first line `"{red(error_type)}: {line0}"`, continuation lines indented by `len(error_type)+2` spaces; result `"\n\n" + "\n".join(lines) + "\n\n"`. **[run]** `str(ConfigError("hello  world ..."))` = `'\n\nConfig Error: hello world ... hello\n              world ... x-y        \n\n'`.
- `ConfigError` ("Config Error"), `StrokeError` ("Stroke Error"), `SimulateError` ("Simulate Error").
- Porting note: needs a faithful `textwrap.fill` (break_long_words=True, break_on_hyphens=True, whitespace replaced/dropped); the Rust `textwrap` crate is close but not identical on hyphens: test against oracle strings.

## 3. `game/` (7 + 19)

`game/datatypes.py`: `class GameType(StrEnum)` (custom, see utils): `EIGHTBALL="Eight Ball"`, `NINEBALL="Nine Ball"`, `THREECUSHION="Three Cushion"`, `SNOOKER="Snooker"`, `SUMTOTHREE="Sum to Three"`. Values (with spaces) are what is serialized (settings YAML `game_type: Nine Ball`). Imports: `utils.strenum`.
`game/__init__.py`: re-exports `GameType`.

## 4. `utils/`

### 4.1 `utils/strenum.py` (46)
`class StrEnum(str, Enum)`: members are strs; `__new__(cls, *values)` mirrors `str()` arg checks (<=3 args, str types) and sets `_value_`; `__str__ = str.__str__` (returns the value); `_generate_next_value_(name, ...)` returns `name.lower()` (so `auto()` = lower-case member name). Exports `auto`, `StrEnum`. Used for: `GameType`, `EventType`, `AgentType`, `TableType`, `TableName`, `PrebuiltBallParams`, `PrebuiltCueSpecs`, `SerializeFormat`, `Dir`, config enums, plus ruleset (out of scope).

### 4.2 `utils/dataclasses.py` (29)
- `_array_safe_eq(a, b) -> bool`: `a is b` -> True; both ndarray -> `np.array_equal(a, b, equal_nan=True)`; else `a == b`, `TypeError` -> `NotImplemented`.
- `are_dataclasses_equal(dc1, dc2) -> bool`: identity -> True; different class -> `NotImplemented`; else `all(_array_safe_eq(x,y) for x,y in zip(attrs.astuple(dc1), attrs.astuple(dc2)))`.
- Quirks: (a) `attrs.astuple` recurses into nested attrs and converts sets to lists (default `retain_collection_types=False`), so `Pocket.contains` is compared as an ordered list (line 27-28); (b) a `NotImplemented` from `_array_safe_eq` is truthy inside `all()` (line 14, 29); (c) `astuple` also deep-copies. Used by `BallState`, `LinearCushionSegment`, `CircularCushionSegment`, `Pocket` `__eq__` (NaN equal to NaN for arrays).
- numpy: `np.array_equal`.

### 4.3 `utils/__init__.py` (183)
Imports: datetime, os, time, pathlib, `panda3d.core.Filename`, `rich` (Console, Panel, Table, Text); lazy `psutil`.
- `class Run` (plain): `console = Console(stderr=True)`; `info(message, style="cyan")` prints `"* {message}"`; `table(data, title="Info", border_style="cyan")` prints a rich Panel (width 80, `title_align="left"`) with 2-column Table ("Key" cyan, "Value" white ratio=1), ints formatted `{:,}`.
- `class Timer` (plain): `__init__` stores `timestamp()`; `timestamp() -> datetime` (UTC now `.astimezone()`); `timedelta_to_checkpoint(ts)`; `time_elapsed() -> "HH:MM:SS"`; `format_time(td)` (`int(total_seconds)`, divmod 3600/60, `:02d`); `factory()` classmethod.
- `class TimeCode` (context manager): `__init__(quiet=False, message=None)` (default message "Code finished after"); `__enter__` `time.time()`; `__exit__` sets `.time = timedelta(seconds=elapsed)`, prints to stderr via rich: green `"{message} {timedelta}"` or red `"Code encountered error after {timedelta}"`.
- `class classproperty(property)`: `__get__(owner_self, owner_cls)` returns `fget(owner_cls)`.
- `panda_path(path) -> str`: `Filename.fromOsSpecific(str(path)); makeTrueCase(); str(...)` (on Windows yields `/d/...` style; true-case resolution). In Rust this collapses to "path as string"; but `makeTrueCase` fixes case on case-insensitive FS: not needed for Rust.
- `get_total_memory_usage() -> int`: RSS of process + children (psutil).
- `human_readable_file_size(nbytes: float) -> str`: suffixes B..PB, `"0 B"` for 0, divides by 1024.0 while >=1024, `f"{n:.2f}".rstrip("0").rstrip(".")`. **[run]** `0->"0 B"`, `100->"100 B"`, `1024->"1 KB"`, `1536->"1.5 KB"`.
- Numeric: none. Randomness: none. Debug-only except `panda_path`, `classproperty` (used in `layouts.Dir`), `human_readable_file_size`.

## 5. `serialize/`

### 5.1 `serialize/serializers.py` (67)
- `Pathish = str | Path`.
- `class SerializeFormat(StrEnum)`: `JSON="json"`, `MSGPACK="msgpack"`, `YAML="yaml"`; property `ext` = value.
- `to_json(o, path)`: `json.dump(o, fp, indent=2)` text mode (default `allow_nan=True`: **NaN is written as bare `NaN`**, non-standard JSON; **[run]** `Ball.dummy().state.rvw` -> `[[NaN, NaN, NaN], ...]`). `from_json(path)`.
- `to_yaml(o, path)`: `yaml.dump(o, fp, sort_keys=False)`; `from_yaml`: `yaml.safe_load`.
- `to_msgpack(o, path)`: `msgpack.packb(o, default=msgpack_numpy.encode)`, bytes, binary write; `from_msgpack`: `msgpack.unpackb(bytes, object_hook=msgpack_numpy.decode)`.
- `serializers`, `deserializers`: dicts format -> function.
- File formats: see 5.4.

### 5.2 `serialize/convert.py` (95)
`@define class Convert`: field `converters: dict[SerializeFormat, cattrs Converter]`. Methods: `__getitem__(fmt)`; `register_{structure,unstructure}_hook(cl, func, which=SerializeFormat)`, `register_*_hook_func(check_func, func, which)`, `register_*_hook_factory(check_func, factory, which)` (each loops over `which` and delegates); `unstructure_to(obj, path, fmt=None)` (format = `fmt` or inferred from `Path(path).suffix` ; unknown ext -> `ValueError("Converter object doesn't support extension: '...'")`; then `serializers[fmt](converter.unstructure(obj), path)`); `structure_from(path, cl, fmt=None)` (`assert Path(path).exists()` -> AssertionError for missing file; `converter.structure(deserializers[fmt](path), cl)`); `_infer_ext`.

### 5.3 `serialize/__init__.py` (67)
Builds global `conversion = Convert({JSON: cattrs.preconf.json.make_converter(), MSGPACK: ...msgpack..., YAML: ...pyyaml...})`. Hooks registered here:
1. structure ndarray for JSON: predicate `getattr(t, "__origin__", None) is np.ndarray`; `np.array([t.__args__[1].__args__[0](e) for e in v])` (i.e. `np.float64(e)` per element; for nested lists `np.float64(list)` yields an ndarray, so 2D `rvw` works by accident).
2. structure ndarray for MSGPACK: `np.array(v)` (copy of the msgpack_numpy view).
3. unstructure ndarray for JSON: `array.tolist()`.
4. unstructure `StrEnum` (all formats): `v.value`.
Not registered: ndarray hooks for YAML (so a `System` cannot round-trip through YAML; YAML is only used for settings, which have no arrays). Re-exports `Convert, Pathish, SerializeFormat, conversion, from_*, to_*`.
Imports: `serialize.convert`, `serialize.serializers`, `utils.strenum`.

### 5.4 Serialization behaviour and file formats (observed **[run]**)
- cattrs defaults: attrs classes -> dict keyed by field name in declaration order; **`init=False` fields are skipped** (`SystemConfig.aspect_ratio` absent from `general.yaml`; `MultiSystem.active_index` absent so `active_index` is `None` after load; `*TableSpecs.table_type` n/a). `cached_property`s are not fields. `set` -> list. `tuple[Agent, ...]` -> list. `dict[str, X]` -> dict (insertion order preserved). `float`/`int`/`str`/`None` pass through. `StrEnum` -> value string. `BallSet` -> `{"name": ...}` (re-validated on structure: directory must exist under `models/balls/`).
- **System JSON** (`System.save("x.json")`): top-level keys `cue, table, balls, t, events` (order). `cue`: `id, V0, phi, theta, a, b, cue_ball_id, specs{brand,M,length,tip_radius,shaft_radius_at_tip,shaft_radius_at_butt,end_mass}, model_name`. `table`: `cushion_segments{linear{id->{id,p1[3],p2[3],nose_radius,direction(int)}}, circular{id->{id,center[3],radius,nose_radius,arc_start,arc_span}}}, pockets{id->{id,center[3],radius,depth,contains[list]}}, table_type("pocket"), model_descr{"name"} or null, height, lights_height`. `balls`: `{id -> {id, state{rvw[3][3],s,t}, params{m,R,u_s,u_r,u_sp_proportionality,u_b,e_b,e_t,e_c,f_c,g}, ballset{name}|null, initial_orientation{pos[4],sphere[4]}, history{states:[{rvw,s,t}...]}, history_cts{states:[...]}}}`. `events`: `[{event_type:"ball_ball", agents:[{id, agent_type, initial: Object|null, final: Object|null}], time}]`. Event agent `initial/final` carry full `Ball` (without history: `drop_history=True`), `Cue`, `Pocket`, `LinearCushionSegment`, `CircularCushionSegment`; Null agent has both null. Indentation 2, floats printed as Python `repr` (shortest round-trip), NaN literal.
- Which agents carry `final` (example shot): ball agents yes; pocket agents yes; cue agent, cushion agents no (null) (`events/datatypes.py:278`).
- **System msgpack**: same dict structure but (a) every `ndarray` (`rvw`, `p1`, `p2`, `center`) is a msgpack_numpy map `{b'nd': True, b'type': b'<f8', b'kind': b'', b'shape': [..], b'data': <raw little-endian bytes>}`; (b) `BallHistory` is NOT `{"states":..}` but a 3-list `[rvws (N,3,3) f8, ss (N,) f8, ts (N,) f8]`, or `None` when empty (`ball/datatypes.py:373-382`); (c) `Pocket.contains` is a list; (d) `direction`/`s` are ints; `t` is float. File = one `packb` blob, no framing/version marker. Nothing in the files carries a format/version number.
- **YAML**: only `Settings` (`~/.config/pooltool/general.yaml`), see section 12. BallHistory has YAML hooks (same as JSON) but arrays do not, so systems are not YAML-able.
- `MultiSystem` file: `{"multisystem": [System,...]}`.
- JSON-specific structure hook for `Agent` and MSGPACK-specific one (events/datatypes.py:291-306); none for YAML.
- Loading a System from JSON: `System.__attrs_post_init__` + balls validator run; structure order of `System` fields cue, table, balls, t, events.

## 6. `events/`

### 6.1 `events/datatypes.py` (443)
Imports: `objects.ball.datatypes.Ball`, `objects.cue.datatypes.Cue`, `objects.datatypes.NullObject`, `objects.table.components.{CircularCushionSegment,LinearCushionSegment,Pocket}`, `serialize.{SerializeFormat,conversion}`, `utils.strenum`, attrs, cattrs.
- `class EventType(StrEnum)` (all `auto()` = lowercase name): `NONE, BALL_BALL, BALL_LINEAR_CUSHION, BALL_CIRCULAR_CUSHION, BALL_POCKET, STICK_BALL, BALL_TABLE, BALL_OFF_TABLE, SPINNING_STATIONARY, ROLLING_STATIONARY, ROLLING_SPINNING, SLIDING_ROLLING` (values e.g. `"ball_ball"`, `"none"`). Methods: `is_collision()` (BALL_BALL, BALL_CIRCULAR_CUSHION, BALL_LINEAR_CUSHION, BALL_POCKET, STICK_BALL, BALL_TABLE, BALL_OFF_TABLE), `is_transition()` (the 4 transitions), `has_ball()` (same set as `is_collision()` or any transition; i.e. everything except NONE), `has_cushion()` (linear/circular), `has_pocket()` (BALL_POCKET), `has_stick()` (STICK_BALL).
- `Object = NullObject | Cue | Ball | Pocket | LinearCushionSegment | CircularCushionSegment` (type alias).
- `class AgentType(StrEnum)`: `NULL, CUE, BALL, POCKET, LINEAR_CUSHION_SEGMENT, CIRCULAR_CUSHION_SEGMENT` (values lowercase, e.g. `"linear_cushion_segment"`). `_class_to_type`, `_type_to_class` dicts (module private).
- `@define class Agent`: `id: str`, `agent_type: AgentType`, `initial: Object | None = None`, `final: Object | None = None`. Methods: `set_initial(obj)` / `set_final(obj)` (NULL: no-op; BALL: `obj.copy(drop_history=True)`; else `obj.copy()`), `from_object(obj, set_initial=False)` (static; `id=obj.id`, `agent_type=_class_to_type[type(obj)]`), `copy()` (`evolve(self)`, shallow), `_get_state(initial: bool)` (ValueError if None).
- Structure hook `_disambiguate_agent_structuring(uo, _, con)`: reads `id`, `agent_type`; `initial` None if NULL or JSON-null else `con.structure(uo["initial"], _type_to_class[agent_type])`; `final` only kept for BALL and POCKET (else forced None even if present). Registered via `functools.partial(..., con=conversion[fmt])` for JSON and MSGPACK only.
- `@define class Event`: `event_type: EventType`, `agents: tuple[Agent, ...]`, `time: float`. `__repr__` (box-drawing lines, includes `hex(id(self))`), property `ids -> tuple[str,...]`, `copy()` (`evolve(self)`: shares the agents tuple, shallow), `_find_agent(agent_type, id)` (ValueError), `get_ball(ball_id, initial=True)` (ValueError unless `event_type.has_ball()`), `get_pocket(pocket_id, initial=True)` (needs has_pocket), `get_cushion(cushion_id)` (needs has_cushion; tries linear then circular; returns `agent.initial`), `get_stick(stick_id) -> Pocket`.
- Quirk (bug): `get_stick` (line 435-443) checks `has_pocket()` and looks for a POCKET agent, casting to `Pocket`: copy-paste of `get_pocket`; it can never return a stick (**[run]** raises `ValueError("Event of type stick_ball does not involve a Pocket.")`). Port as is.
- Quirk: `Event.copy` is shallow; `System.copy` therefore shares agent objects between copies (agents' Balls are immutable-by-convention).
- numpy: none. Randomness: none.

### 6.2 `events/factory.py` (176)
Imports: `events.datatypes.{Agent,Event,EventType}`, `Ball`, `Cue`, `NullObject`, cushion/pocket classes. All take `set_initial: bool = False` last.
`null_event(time, set_initial=False)` (1 NullObject agent), `ball_ball_collision(ball1, ball2, time, ...)`, `ball_linear_cushion_collision(ball, cushion, time, ...)`, `ball_circular_cushion_collision(ball, cushion, time, ...)`, `ball_pocket_collision(ball, pocket, time, ...)`, `stick_ball_collision(stick, ball, time, ...)`, `ball_off_table_collision(ball, time, ...)` (1 agent), `ball_table_collision(ball, time, ...)` (1 agent, table not stored), `spinning_stationary_transition(ball, time, ...)`, `rolling_stationary_transition`, `rolling_spinning_transition`, `sliding_rolling_transition` (1 ball agent each). Agent order = naming order.

### 6.3 `events/filter.py` (248)
`FilterFunc = Callable[[list[Event]], list[Event]]`.
- `by_type(types: EventType | list[EventType]) -> FilterFunc` (a single type detected via `isinstance(types, str)`).
- `by_ball(ball_ids: str | list[str], keep_nonevent=False) -> FilterFunc` (keeps events with any BALL-type agent whose id is in the list; with `keep_nonevent` keeps `NONE` events; note: a BALL agent check means STICK_BALL matches on the ball agent only).
- `by_time(t, after=True) -> FilterFunc`: raises `ValueError("Event lists must be chronological")` if `events != sorted(events, key=time)` (uses full Event `==`, so O(n log n) and compares nested arrays on non-identical lists); strict `>` for after, strict `<` for before.
- `_chain(*funcs)`, `filter_events(events, *funcs)`, `filter_type(events, types)`, `filter_ball(events, ball_ids, keep_nonevent=False)`, `filter_time(events, t, after=True)`.
- Imports: `events.datatypes`. numpy: none.

### 6.4 `events/utils.py` (15)
`event_type_to_ball_indices: dict[EventType, set[int]]`: BALL_BALL {0,1}; BALL_LINEAR_CUSHION {0}; BALL_CIRCULAR_CUSHION {0}; BALL_POCKET {0}; STICK_BALL {1}; BALL_TABLE {0}; BALL_OFF_TABLE {0}; the 4 transitions {0}. (No NONE entry.)

### 6.5 `events/__init__.py` (56)
Re-exports `Agent, AgentType, Event, EventType`, all factory functions, all filter functions. Imports: three submodules.

## 7. `objects/` (core part)

### 7.1 `objects/datatypes.py` (75)  [Render part is GUI]
- `@define class NullObject`: `id: str = "dummy"`; `copy()` (`evolve`).
- `class Render(ABC)` (GUI, panda): `nodes: dict = {}`, `rendered = False`; abstract `get_render_state`, `render` (sets `rendered=True`); `remove_node(name)`, `remove_nodes()`, `hide_node`, `hide_nodes(ignore=frozenset())`, `show_node`, `show_nodes(ignore=...)`, `get_node(name)`. Wraps NodePath ops; the Rust GUI replaces nodes with Bevy entities.

### 7.2 `objects/ball/params.py` (210)
Imports: `game.datatypes.GameType`, `utils.strenum`.
- `@attrs.define(frozen=True, slots=False) class BallParams` fields (all `float`, in this positional order): `m=0.170097`, `R=0.028575`, `u_s=0.2`, `u_r=0.01`, `u_sp_proportionality=10*2/5/9` (=0.4444444444444444), `u_b=0.05`, `e_b=0.95`, `e_t=0.5`, `e_c=0.85`, `f_c=0.2`, `g=9.81`. Validator (only on `u_s, u_r, u_sp_proportionality, u_b, f_c`): `ValueError(f"{name} must be positive, got {value}")` if `<= 0`. `m, R, e_*, g` are NOT validated. `cached_property u_sp = u_sp_proportionality * R`. Methods: `copy()` (returns self), classmethods `default(game_type=EIGHTBALL)` (via `_default_map`), `prebuilt(name)`.
- `class PrebuiltBallParams(StrEnum)`: `POOL_GENERIC, SNOOKER_GENERIC, BILLIARD_GENERIC` (`auto()`).
- `BALL_PARAMS` (others default): POOL_GENERIC `m=0.170097, R=0.028575, u_s=0.2, u_r=0.01, e_c=0.85, f_c=0.2, g=9.81`; SNOOKER_GENERIC `m=0.140, R=0.02619375, u_s=0.5, u_r=0.01, e_c=0.85, f_c=0.5`; BILLIARD_GENERIC `m=0.210, R=0.0615/2, u_s=0.2, u_r=0.01, e_c=0.85, f_c=0.15` (all `u_sp_proportionality=10*2/5/9`; `u_b=0.05, e_b=0.95, e_t=0.5` implicit defaults). `_default_map`: EIGHTBALL/NINEBALL->POOL, THREECUSHION/SUMTOTHREE->BILLIARD, SNOOKER->SNOOKER. Functions `_get_default_ball_params(game_type)`, `_prebuilt_ball_params(name)`.
- numpy: none.

### 7.3 `objects/ball/sets.py` (169)
Imports: `pooltool.serialize`, `ani.constants.model_dir` (= `<pkg>/models`; **core depends on the assets dir**). Constant `_expected_conversion_name = "conversion.json"`.
- `@attrs.define(frozen=True, slots=False) class BallSet`: `name: str`; validator `_check_name`: `path = model_dir/"balls"/name`; raises `ValueError(f"Invalid BallSet: '{value}'. {path} must exist as directory")` if `not path.exists() and not path.is_dir()` (a regular file of that name would pass). `path` property; `cached_property _conversion_dict` (reads `conversion.json` with `serialize.conversion.structure_from(path, dict[str,str])`, else `{}`); property `ids` -> `[p.stem for p in path.glob("*glb")]` (unsorted, filesystem order; includes `shadow`); `_ensure_valid(id)` (id in `ids` -> id; in conversion dict -> mapped; else `ValueError(f"Ball ID '{id}' doesn't match to BallSet: {ids}")`); `ball_path(id) -> Path` = `path / f"{model_id}.glb"`.
- Module global `ballsets = {dir.stem: BallSet(name) for dir in (model_dir/"balls").glob("*") if is_dir}` (built at import; order = glob order). `get_ballset(name)` (`assert name in ballsets`), `get_ballset_names() -> list[str]` (**[run]** `['billiard','generic_snooker','pooltool_pocket']`).
- Assets: `models/balls/{billiard: red,white,yellow,shadow; generic_snooker: black,blue,brown,green,pink,red,white,yellow,shadow + conversion.json (red_01..red_15 -> "red"); pooltool_pocket: 1..15, cue, shadow, ...}`.glb. Only the .glb files are read at runtime (embedded textures); `.blend/.png/.svg` are authoring leftovers.
- File IO: reads `conversion.json` via cattrs JSON: `{"red_01": "red", ...}`.

### 7.4 `objects/ball/datatypes.py` (586)
Imports: numpy, attrs (`define, evolve, field, validate`), `pooltool.constants as c`, `pooltool.ptmath`, `ball.params.BallParams`, `ball.sets.BallSet`, `serialize.{SerializeFormat,conversion}`, `utils.dataclasses.are_dataclasses_equal`.

`@define(frozen=True) class BallOrientation`: `pos: tuple[float,float,float,float]`, `sphere: tuple[4 floats]` (two quaternions `(w,x,y,z)` used by the render: `pos` node and `sphere` node). `random()` (static): `quat = (tmp := 2*np.random.rand(4) - 1) / ptmath.norm3d(tmp)`; **[quirk]** `norm3d` ignores the 4th component, so the result is NOT a unit quaternion (line 48); `pos = (1.0,1.0,1.0,1.0)`. Randomness: `np.random.rand(4)` (global legacy MT19937, unseeded unless `layouts.generate_layout(seed=...)`/the caller seeds it). `copy()` returns self. Serialized as `{"pos":[4],"sphere":[4]}`.

`_null_rvw()` -> `[[nan,nan,nan],[0,0,0],[0,0,0]]` float64.

`@define(eq=False) class BallState`: `rvw: NDArray (3x3)`, `s: int = field(converter=int)`, `t: float = field(converter=float, default=0)`. `__eq__` = `are_dataclasses_equal`. `copy()` (`rvw.copy()`), static `default()` (`rvw=_null_rvw(), s=stationary, t=0.0`). `rvw[0]=r, rvw[1]=v, rvw[2]=w`.

`@define(eq=False, repr=False) class BallHistory`: private fields (all `init=False`): `_rvws: ndarray (cap,3,3) = np.empty((0,3,3))`, `_ss: ndarray(cap,) float64`, `_ts: ndarray(cap,)`, `_len: int = 0`. Capacity doubling, minimum 16 (`_grow`). Properties `rvws`/`ss`/`ts` (views `[:_len]`), `capacity`, `empty`. `__getitem__(idx)` (`range(_len)[idx]` for negative/bounds; returns `BallState(self._rvws[i], self._ss[i], self._ts[i])` whose `rvw` is a VIEW into the history: mutating it mutates the history), `__len__`, `__iter__`, `__eq__` (len + `array_equal(equal_nan=True)` on rvws; array_equal on ss, ts), `__repr__` = `"BallHistory(len=N)"`. `add(state)` (`assert state.t >= last t` when non-empty; copies values), `copy()` (via `from_vectorization`), `vectorize()` (3 copies; `ValueError` if empty), static `from_vectorization(vec | None)` (None -> empty; reshape(-1,3,3)/(-1); `ValueError("History times must be nondecreasing")` if `np.diff(ts) < 0` any), static `from_states(seq)`, static `factory()`. `ss` is stored as float64 and cast back to int via `BallState` converter.
numpy used: `np.empty`, `np.array`, `np.array_equal`, `np.diff`, `np.any`, reshape.
Serialization hooks: MSGPACK unstructure `v.vectorize() if not v.empty else None`; MSGPACK structure `from_vectorization(v)`; JSON/YAML unstructure `{"states": [{"rvw": rvw.tolist(), "s": s, "t": t}, ...]}`; JSON/YAML structure `from_states([BallState(np.array(d["rvw"]), d["s"], d["t"]) ...])`.

`@define class Ball`: `id: str`; `state: BallState = factory BallState.default`; `params: BallParams = factory BallParams.default` (EIGHTBALL/pool defaults); `ballset: BallSet | None = None`; `initial_orientation: BallOrientation = factory BallOrientation.random` (consumes 4 `np.random.rand` per constructed ball unless given); `history: BallHistory = factory`; `history_cts: BallHistory = factory`. Properties `xyz` (=`state.rvw[0]`, view), `vel` (`rvw[1]`), `avel` (`rvw[2]`). Methods: `set_ballset(ballset)` (assigns then `attrs.validate(self)`, which is a **no-op** because `Ball` has no validators: the documented `ValueError` for unknown ids never happens here, **[run]** no error for id "zzz"; fails later in `ballset.ball_path` at render time), `copy(drop_history=False)` (`evolve` with `state.copy()`; history copies unless dropped; `params`/`orientation`/`ballset` shared), static `create(id, *, xy=None, ballset=None, **kwargs)` (`BallParams(**kwargs)`; `state.rvw[0] = [*xy, R]`), static `dummy(id="dummy")`.
Ball attrs-generated `__eq__` compares all 7 fields (using custom eq for state/history).

### 7.5 `objects/cue/datatypes.py` (288)
Imports: `GameType`, `utils.strenum`, attrs.
- `@define(frozen=True) class CueSpecs`: `brand: str, M: float, length: float, tip_radius: float, shaft_radius_at_tip: float, shaft_radius_at_butt: float, end_mass: float` (no defaults). Classmethods `default(game_type=EIGHTBALL)`, `prebuilt(name)`.
- `class PrebuiltCueSpecs(StrEnum)`: `POOL_GENERIC, SNOOKER_GENERIC, BILLIARD_GENERIC`.
- `CUE_MODELS`: POOL->"cue", SNOOKER->"cue_snooker", BILLIARD->"cue". `CUE_SPECS`: POOL `("Pooltool", M=0.567, length=1.4732, tip_radius=0.0106045, shaft_radius_at_tip=0.0065, shaft_radius_at_butt=0.02, end_mass=0.170097/30)`; SNOOKER `(M=0.478, length=1.475, tip_radius=0.0106045, tip 0.0049, butt 0.0124, end_mass=0.140/30)`; BILLIARD (copy of pool, TODO) `end_mass=0.210/30`. `_default_map`: EIGHTBALL/NINEBALL->POOL; THREECUSHION/SUMTOTHREE->BILLIARD; SNOOKER->SNOOKER.
- `@define class Cue`: `id="cue_stick"`, `V0=2.0`, `phi=0.0` (deg), `theta=0.0` (deg), `a=0.0`, `b=0.25`, `cue_ball_id="cue"`, `specs: CueSpecs = factory CueSpecs.default`, `model_name: str|None = None`. `__repr__` (box-drawing, prints V0, phi, a, b, theta; with object address). `copy()` (`evolve`), `reset_state()` (sets V0/phi/theta/a/b to field defaults), `set_state(V0=None, phi=None, theta=None, a=None, b=None, cue_ball_id=None)` (None = leave), classmethod `from_game_type(game_type, id=None)` (`NotImplementedError` if the game is not in `_default_map`; sets `specs` and `model_name` after construction), classmethod `default()` -> `Cue()`.
- numpy: none.

### 7.6 `objects/table/specs.py` (196)
Imports: `ani.constants.model_dir`, `error.ConfigError`, `utils.panda_path`, `utils.strenum`.
- `@define(frozen=True) class TableModelDescr`: `name: str`; `get_path(use_pbr=False) -> str`: candidates `models/table/{name}/{name}.glb` and `..._pbr.glb`; pbr if requested and exists; else base if exists; else `ConfigError(f"Couldn't find table model with name: {name}")`; returns `panda_path(...)` string. static `null()` -> name `"null"`. Serialized `{"name": ...}`.
- `class TableType(StrEnum)`: `POCKET, BILLIARD, SNOOKER, OTHER` (`"pocket"`, ...).
- `class TableSpecs(Protocol)`: properties `table_type, height, lights_height, model_descr`.
- `@define(frozen=True) class PocketTableSpecs` defaults: `l=1.9812`, `w=1.9812/2`, `cushion_width=2*2.54/100`, `cushion_height=0.64*2*0.028575`, `cushion_nose_radius=0.001`, `corner_pocket_width=0.118`, `corner_pocket_angle=5.3` (deg), `corner_pocket_depth=0.0417`, `corner_pocket_radius=0.062`, `corner_jaw_radius=0.02095`, `side_pocket_width=0.137`, `side_pocket_angle=7.14` (deg), `side_pocket_depth=0.0685`, `side_pocket_radius=0.0645`, `side_jaw_radius=0.00795`, `height=0.708`, `lights_height=1.99`, `model_descr=TableModelDescr.null()` (factory), `table_type=POCKET` (init=False).
- `BilliardTableSpecs`: `l=2.84, w=1.42, cushion_width=2*2.54/100, cushion_height=0.037, cushion_nose_radius=0.001, height=0.708, lights_height=1.99, model_descr=null, table_type=BILLIARD (init=False)`.
- `SnookerTableSpecs` defaults: `l=3.5445, w=1.7465, cushion_width=1.55*25.4/1000, cushion_height=0.028, cushion_nose_radius=0.001, corner_pocket_width=0.083, corner_pocket_angle=0, corner_pocket_depth=0.036, corner_pocket_radius=4*25.4/1000, corner_jaw_radius=4*25.4/1000, side_pocket_width=0.087, side_pocket_angle=0, side_pocket_depth=0.95*25.4/1000, side_pocket_radius=1.68*25.4/1000, side_jaw_radius=2.5*25.4/1000, height=0.708, lights_height=1.99, model_descr=null, table_type=SNOOKER`.
- numpy: none.

### 7.7 `objects/table/collection.py` (114)
- `class TableName(StrEnum)`: `SEVEN_FOOT_SHOWOOD="7 Ft Showood"`, `SNOOKER_GENERIC="Generic Snooker"`, `BILLIARD_WIP="Billiard (work in progress)"`, `SUMTOTHREE_WIP="Sum to Three (work in progress)"`. These strings go to `general.yaml` (`table_name`) and the GUI dropdown.
- `TABLE_SPECS: dict[TableName, TableSpecs]`: SEVEN_FOOT_SHOWOOD = `PocketTableSpecs(l=1.9812, w=1.9812/2, cushion_width=2*2.54/100, cushion_height=0.64*2*0.028575, corner_pocket_width=0.118, corner_pocket_angle=5.3, corner_pocket_depth=0.0417, corner_pocket_radius=0.062, corner_jaw_radius=0.02095, side_pocket_width=0.137, side_pocket_angle=7.14, side_pocket_depth=0.0685, side_pocket_radius=0.0645, side_jaw_radius=0.00795, height=0.708, lights_height=1.99, model_descr=TableModelDescr("seven_foot_showood"))`; SNOOKER_GENERIC = `SnookerTableSpecs(l=3.569, w=1.778, cushion_width=47.63/1000, cushion_height=0.039, corner_pocket_width=80.14/1000, corner_pocket_angle=0, corner_pocket_depth=67.35/1000, corner_pocket_radius=88.9/1000, corner_jaw_radius=88.90/1000, side_pocket_width=84.57/1000, side_pocket_angle=0, side_pocket_depth=51.59/1000, side_pocket_radius=53.19/1000, side_jaw_radius=66.90/1000, height=0.708, lights_height=1.99, model_descr=TableModelDescr("snooker_generic"))` (NB: differs from `SnookerTableSpecs()` defaults; `cushion_nose_radius` default 0.001); BILLIARD_WIP and SUMTOTHREE_WIP = `BilliardTableSpecs(l=2.84, w=2.84/2, cushion_width=2*2.54/100, cushion_height=0.037, height=0.708, lights_height=1.99, model_descr=null)` (identical).
- `_default_table_type_map`: POCKET->SEVEN_FOOT_SHOWOOD, SNOOKER->SNOOKER_GENERIC, BILLIARD->BILLIARD_WIP (OTHER missing -> KeyError). `_default_game_type_map`: EIGHTBALL/NINEBALL->SEVEN_FOOT_SHOWOOD, SNOOKER->SNOOKER_GENERIC, THREECUSHION->BILLIARD_WIP, SUMTOTHREE->SUMTOTHREE_WIP.
- Functions: `default_specs_from_table_type(table_type)`, `default_specs_from_game_type(game_type)`, `prebuilt_specs(name)`.
- Table model assets: `models/table/{seven_foot_showood,snooker_generic,null}/{name}[_pbr].glb`.

### 7.8 `objects/table/components.py` (448)
Imports: numpy, attrs, `ptmath`, `utils.dataclasses`. All geometry arrays are `NDArray[float64]` and are made read-only (`flags.writeable = False`) in post-init (mutating the caller's array object).
- `class CushionDirection` (plain ints, not an Enum): `SIDE1=0`, `SIDE2=1`, `BOTH=2`.
- `@define(eq=False, frozen=True, slots=False) class LinearCushionSegment`: `id: str`, `p1: NDArray`, `p2: NDArray`, `nose_radius: float`, `direction: int = BOTH`. Post-init: `assert p1[2] == p2[2]`; arrays read-only. `__eq__` via `are_dataclasses_equal`. `cached_property`s: `height` (`p1[2]`), `lx` (`1 if p2x==p1x else -(p2y-p1y)/(p2x-p1x)`), `ly` (`0 if p2x==p1x else 1`), `l0` (`-p1x if p2x==p1x else (p2y-p1y)/(p2x-p1x)*p1x - p1y`), `unit_axis` (`(p2-p1)/norm3d(p2-p1)`). Methods: `get_normal_xy(xyz)` (`unit_vector(array([lx,ly,0]))`, negated when `lx*x+ly*y+l0 < 0`), `get_normal_3d(xyz)` (`r = xyz-p1; unit_vector(r - dot(r, unit_axis)*unit_axis)`), `copy()` (self), static `dummy()` (`id="dummy", p1=[0,0,1], p2=[1,1,1]` int arrays, `nose_radius=0.005`).
- `@define(frozen=True, eq=False, slots=False) class CircularCushionSegment`: `id, center: NDArray(3), radius: float, nose_radius: float, arc_start: float, arc_span: float` (3D-fork fields; all required). Post-init `assert len(center)==3`, read-only. `__eq__` via dataclass-eq. cached `height` (`center[2]`), `a` (`center[0]`), `b` (`center[1]`). Methods: `get_normal_xy(xyz)` (`unit_vector((xyz-center) with z=0)`), `nearest_nose_point(xyz)` (radial in xy, `center + radius*dir`; direction `[1,0,0]` if norm==0), `get_normal_3d(xyz)` (if xy equals center exactly: `[0,0,+1 if z >= center_z else -1]`; else `unit_vector(xyz - nearest_nose_point)`), `copy()` (self), static `dummy()` (`center=[0,0,0], radius=10.0, nose_radius=0.005, arc_start=0.0, arc_span=2*pi`).
- `@define class CushionSegments`: `linear: dict[str, LinearCushionSegment]`, `circular: dict[str, CircularCushionSegment]`; validator asserts key == value.id for both; `copy()` (evolve with per-item `copy()`).
- `@define(eq=False, frozen=True, slots=False) class Pocket`: `id: str`, `center: NDArray(3)`, `radius: float`, `depth: float = 0.08`, `contains: set = factory set` (mutable even though frozen). Post-init `assert len(center)==3 and center[2]==0`, read-only center. `__eq__` dataclass-eq. cached `a` (`center[0]`), `b` (`center[1]`). `add(ball_id)`, `remove(ball_id)` (`KeyError` if absent), `copy()` (`evolve` with `copy.copy(contains)`), static `dummy()` (`center=[0,0,0]` ints, radius 10).
- `Cushion = TypeVar("Cushion", Linear, Circular)`.
- numpy: `np.array, np.dot`; `ptmath.norm3d`, `ptmath.unit_vector` (both numba).
- Quirks: `Pocket.contains` is a Python `set` (iteration order unspecified); `depth` is never fed from the specs (see 7.10). `lx/ly/l0` are Python ints/floats mixed. `get_normal_xy` for linear is independent of `p1.z`.

### 7.9 `objects/table/layout.py` (342)
Imports: numpy; components; specs. Pure geometry; **insertion order of the dicts matters** (iteration order drives collision tie-breaking downstream). **[run]** order: linear keys `3, 6, 15, 12, 18, 9, 5, 4, 13, 14, 1, 2, 8, 7, 11, 10, 16, 17`; circular `1t, 2t, 4t, 5t, 7t, 8t, 10t, 11t, 13t, 14t, 16t, 17t`; pockets `lb, lc, lt, rb, rc, rt`.
- `_arr(*args) -> float64 array`.
- `_jaw_arc(center, radius, linear) -> (start, span)`: azimuths `np.arctan2(py-cy, px-cx)` of every linear-segment endpoint with `abs(np.hypot(px-cx, py-cy) - radius) < 1e-9`; `assert len == 2`; `span = (end-start) % (2*pi)`; if `span > pi`: `start, span = end, 2*pi - span`.
- `create_billiard_table_cushion_segments(specs: BilliardTableSpecs) -> CushionSegments`: 4 linear segments at height `cushion_height`, `nose_radius=cushion_nose_radius`: "3" `(0,0)->(0,l)` SIDE2; "12" `(w,l)->(w,0)` SIDE1; "9" `(0,l)->(w,l)` SIDE1; "18" `(0,0)->(w,0)` SIDE2; `circular={}`.
- `create_pocket_table_cushion_segments(specs: PocketTableSpecs | SnookerTableSpecs) -> CushionSegments`: 18 linear + 12 circular. Intermediates: `cw=cushion_width`, `ca=(corner_pocket_angle+45)*pi/180`, `sa=side_pocket_angle*pi/180`, `pw=corner_pocket_width`, `sw=side_pocket_width`, `h=cushion_height`, `rc=corner_jaw_radius`, `rs=side_jaw_radius`, `dc = rc / tan((pi/2 + ca)/2)`, `ds = rs / tan((pi/2 + sa)/2)`. Segment endpoint formulas (copy from source lines 105-275; use `cos(pi/4)` literally) for ids 3,6,15,12,18,9 (long rails), 5,4,13,14 (side jaws), 1,2,8,7,11,10,16,17 (corner jaws), each with its `CushionDirection`. Circular jaws `1t,2t,4t,5t,7t,8t,10t,11t,13t,14t,16t,17t` with centers `(pw*cos(pi/4)+dc, -rc, h)` etc., radii rc or rs, `arc_start/arc_span` from `_jaw_arc`.
- `create_pocket_table_pockets(specs) -> dict[str, Pocket]`: `cD = corner_pocket_depth / sqrt(2)`, `sD = side_pocket_depth`; `lb (-cD,-cD,0) r=cr`, `lc (-sD, l/2, 0) r=sr`, `lt (-cD, l+cD, 0) r=cr`, `rb (w+cD, -cD, 0) r=cr`, `rc (w+sD, l/2, 0) r=sr`, `rt (w+cD, l+cD, 0) r=cr`. **Quirk:** `Pocket.depth` stays at its default 0.08 regardless of `*_pocket_depth` (the spec value only offsets the center).
- numpy: `np.array, np.pi, np.cos, np.sin, np.tan, np.sqrt, np.arctan2, np.hypot`.

### 7.10 `objects/table/datatypes.py` (259)
Imports: numpy, attrs, `GameType`, `collection`, `components`, `layout`, `specs`.
- `@define class Table`: `cushion_segments: CushionSegments`, `pockets: dict[str, Pocket]`, `table_type: TableType`, `model_descr: TableModelDescr | None = None`, `height: float = 0.708`, `lights_height: float = 1.99`.
- Methods/properties: `set_cushion_height(height)` (rebuilds every linear `p1/p2` and circular `center` with new z via `evolve`, replaces the two dicts in place); property `w` (`linear["12"].p1[0] - linear["3"].p1[0]`, asserts both ids exist), `l` (`linear["9"].p1[1] - linear["18"].p1[1]`), `center` (`(w/2, l/2)`), `has_linear_cushions`, `has_circular_cushions`, `has_pockets`; `copy()` (`evolve` with `cushion_segments.copy()` and per-pocket `copy()`); static `from_table_specs(specs)` (BILLIARD -> billiard segments, no pockets; POCKET and SNOOKER -> pocket-table segments + pockets; else `NotImplementedError`; asserts isinstance per type); classmethods `prebuilt(name: TableName)`, `default(table_type=POCKET)`, `from_game_type(game_type)`.
- numpy: `np.array`.
- Re-exports in `__all__`: specs classes, `TableModelDescr`, `TableSpecs`, `TableType`.

### 7.11 `objects/__init__.py` (61)
Re-exports (public API): `Ball, BallHistory, BallOrientation, BallState, BallParams, PrebuiltBallParams, BallSet, get_ballset, get_ballset_names, Cue, CueSpecs, PrebuiltCueSpecs, TableName, CircularCushionSegment, CushionDirection, CushionSegments, LinearCushionSegment, Pocket, Table, BilliardTableSpecs, PocketTableSpecs, SnookerTableSpecs, TableModelDescr, TableType`.

## 8. `objects/*/render.py`, `system/render.py` (GUI, panda3d -> Bevy)

Described for the GUI architect; all depend on panda3d `NodePath`s, `Global.render/loader`, `pooltool.ani.*`.

### 8.1 `objects/ball/render.py` (495): `class BallRender(Render)`
- Module consts: `FALLBACK_ID = "cue"`, `FALLBACK_BALLSET = get_ballset("pooltool_pocket")`, `FALLBACK_PATH = ball_path("cue")` (evaluated at import).
- State: `_ball`, `history: BallHistory`, `quats: (N,4)`, `shadow_zs: (N,)`, `left_table_at: float|None`, `base_alpha = 1.0`.
- `model_path` (ballset path or fallback), `init_sphere()` (nodes `pos`, `ball`, `sphere` (+ `find_texture(model stem)`, minfilter linear), `shadow`; sphere scaled by `get_scale_factor` = `R / ((M-m)[0]/2)` of tight bounds; position from `state.rvw[0]`), `set_object_state_as_render_state(patch=False)` (reads node pos; with `patch=True` forces `z = R`: patch for float32 drift because panda node pos is single precision), `set_render_state_as_object_state()`, `init_collision(cue)` (CollisionCapsule `(0,0,-R)-(0,0,R)` radius `shaft_radius_at_tip + R`, node `ball_csphere_{id}`), `init_shadow()` (N=20 layers, scale `linspace(0.4, 0.9, 20)` x ball scale, `z = 0.0005*(1 - i/N)`, `alphaScale = exp(-i/N)`, transparency MAlpha, `setDepthWrite(False)`, model `ballset.ball_path("shadow")`), `get_render_state()`, `set_render_state(pos, quat=None)` (shadow at `(x, y, min(0, z-R))`), `set_render_state_from_history(i)`, `set_history(history, box: TableBox, left_table_at)` (quats via `ani.utils.as_quaternion(rvws[:,2,:], ts)`, shadow z via `box.surface_heights(rvws[:,0,:], R)`), `get_playback_sequence(playback_speed, hold) -> MetaInterval` (Sequence of `LerpPosQuatInterval` per history segment; no-motion ball returns empty Sequence; states: skip waiting while not energetic, emit hold interval at transitions stationary<->energetic; energetic set = `c.energetic`; plus shadow `LerpPosInterval`s; if `left_table_at` set, a fade `LerpFunc(_set_fade)` 0 for `hold + (left_table_at + FADE_START - ts[0])/speed` then 0->1 over `(TAIL_DURATION - FADE_START)/speed`), `set_alpha`, `_set_fade(fraction)` (alpha = `base_alpha*(1-fraction)`), `randomize_orientation()` (`setHpr(*np.random.uniform(-180,180,3))`, global RNG), `get_orientation()` (pos & sphere quats from nodes), `get_final_orientation()` (`quats[-1]` + sphere quat), `set_orientation(BallOrientation)` (via `ani.utils.get_quat_from_vector`), `reset_angular_integration()` (`sphere.quat = sphere.quat * pos.quat; pos.hpr = 0`), `_shadow_update_task(task)` per frame (hide when ball node hidden; `bottom_height = max(z - R - shadow_z, 0)`; hide if `>= 0.13`; else `f = h/0.13`, `alpha = exp(-5 f) * colorScale.a`, `scale = 1 + 2f`), `_shadow_task_name()` (`update_shadow_{id}`), `render()` (init nodes, hide if initial state is `off_table`, register task), `_initial_state()`, `remove_nodes()` (unregister task).
- Imports: `ani.tasks`, `ani.utils`, `ani.globals.Global`, `ani.off_table.{FADE_START,TAIL_DURATION}`, `ani.table_box.TableBox`, `ball.datatypes`, `ball.sets.get_ballset`, `cue.datatypes.Cue`, `objects.datatypes.Render`, `utils.panda_path`, `constants`.
- numpy: `np.linspace, np.exp, np.diff, np.empty, np.random.uniform`.

### 8.2 `objects/cue/render.py` (272)
- Consts: `MAX_STROKE_SECONDS = 1.0`, `V0_WINDOW_SECONDS = 0.1`.
- `@define class StrokeRecording`: `positions: list[float]`, `times: list[float]` (stick offset from the cue ball along its axis, positive when drawn back; last sample = strike). `key_times() -> (t_backstroke_start, t_apex, t_strike)` (apex = `positions.index(max(positions))` first occurrence; backstroke start = `positions.index(min(positions[:apex+1]))`; strike = last; zeros if empty), `is_shot()` (`len(times) >= 10`, any position `> 0`, `strike - backstroke >= 0.3`), `V0()` (raises `StrokeError("Unresolved edge case")` if `strike - apex < 0.1`; returns `position / 0.1` of the first sample (scanning from the end) older than 0.1 s before the strike; else StrokeError), `trimmed(seconds)` (index with `|time - (strike - seconds)|` minimal; returns self if `strike <= seconds`).
- `class CueRender(Render)`: fields `follow: BallRender`, `_cue`, `stroke_clock = ClockObject()`, `has_focus`, `stroke`. `set_object_state_as_render_state(skip_V0=False)` (writes `V0, phi, theta, a, b, cue_ball_id` back into the `Cue`), `set_render_state_as_object_state()` (nodes: `cue_stick_focus` at ball pos with `H = phi + 180`, `R = -theta`; `cue_stick` at `Y = -tip_offset_a * R_ball`, `Z = tip_offset_b * R_ball` where `(tip_offset_a, tip_offset_b) = physics.utils.tip_center_offset([a,b], tip_radius, R_ball)`), `init_model()` (loads `models/cue/{model_name or "cue"}/cue.glb`), `init_focus(ball)` (model offset `(R, 0, 0)`), `init_collision_handling(handler)` (no-op unless `settings.gameplay.cue_collision`; `ConfigError` if not rendered; `CollisionSegment(0,0,0 -> X,0,0)` with `X` = bounds length; node `cue_cseg`, `into_collide_mask(0)`), `get_length()`, `track_stroke()`, `append_stroke_data()` (stick X + clock real time), `get_stroke_sequence(stroke)` (trimmed to 1.0 s; per-interval `LerpPosInterval` to `(x[i+1], y, z)` with `dts = diff(times)`), `match_ball_position()`, `get_render_state()` (`phi = (H + 180) % 360`, `V0 = stroke.V0()` or 0.1 on `StrokeError`, `theta = -R`, `(a,b) = physics.utils.tip_contact_offset([-Y, Z] / R_ball, tip_radius, R_ball)`, ball id), `visible`, `show()`, `hide()`, `render()`.
- Imports: `ani.constants.model_dir`, `ani.globals.Global`, `config.settings`, `error`, `ball.render.BallRender`, `cue.datatypes.Cue`, `objects.datatypes.Render`, `physics.utils.{tip_center_offset, tip_contact_offset}`, `utils`.
- numpy: `np.array, np.diff`.

### 8.3 `objects/table/render.py` (283): `class TableRender(Render)`
- `_uses_null_model` (no `model_descr`, or `== TableModelDescr.null()`, or `not settings.graphics.table`), `_model_path()` (null model or table model path with `physical_based_rendering`), `_load_model()` (null model scaled `(w, l, 1)`), `init_table()` (node `table` under `scene`; real model is the node itself), `bounding_box() -> TableBox(w, l, x_min, x_max, y_min, y_max, top=high z, floor=-table.height)` (loads via core loader without ShowBase), `init_bounding_box()` (debug: orange lines, thickness 2, LightOff, depth test off, bin "fixed" 0), `init_collisions()` (when `cue_collision`; for cushions `3, 9, 12, 18`: `CollisionPlane(Plane(normal_toward_table_center, p1))`, nodes `cushion_cplane_{id}` stored under key `cushion_ccapsule_{id}`; `NotImplementedError` for table types outside billiard/pocket/snooker; returns last node), `init_cushion_line(id)` / `init_cushion_circle(id)` (white LineSegs thickness 3; circle drawn by `draw_arc(..., 30 points)`), `init_cushion_edges()`, `init_pocket(id)` / `init_pockets()` (circle, 100 points), `render()` (draws cushion/pocket outlines only when the null model is used), `draw_circle`, `draw_arc(drawer, center, radius, start, span, num_points)` (`thetas = np.linspace(start, start+span, n)`; segment `moveTo prev / drawTo curr`), `get_render_state`/`set_object_state_as_render_state`/`set_render_state_as_object_state` raise `NotImplementedError`.
- Quirk: `_model_path()` annotated `Path` but `get_path` returns `str`.
- Imports: `ani.globals.Global`, `ani.table_box.TableBox`, `config.settings`, `Render`, `table.datatypes`. numpy: `np.array, np.linspace, np.cos, np.sin`.

### 8.4 `system/render.py` (73): `@define class SystemRender`
Fields `system: System`, `balls: dict[str, BallRender]`, `table: TableRender`, `cue: CueRender`. `from_system(system)` (static), `place_balls_initially()`, `pose_cue()` (init focus on cue ball if needed, `set_render_state_as_object_state`), `resample(dt)` (for each ball: if not simulated -> empty history; else `evolution.continuous.continuize_ball(ball, dt)`; `off_table.crossing_event(system, id)`; if a crossing, `off_table.with_tail(history, off_table.exit_state(crossing), ball.params, box, dt)` and `left_table_at = crossing.time`; `set_history(history, box, left_table_at)`).
- Imports: `ani.off_table`, `evolution.continuous.continuize_ball`, ball/cue/table render, `system.datatypes`.

## 9. `system/` (core)

### 9.1 `system/datatypes.py` (749)
Imports: numpy, attrs, `constants as const`, `ptmath`, `events.Event`, `Ball`, `BallHistory`, `BallSet`, `Cue`, `Table`, `serialize.conversion`, `serialize.serializers.Pathish`.
- `_convert_balls(balls) -> dict[str, Ball]`: dict passes through; any sequence -> `{ball.id: ball}`.
- `@define class System`: `cue: Cue`, `table: Table`, `balls: dict[str, Ball] (converter=_convert_balls)`, `t: float = 0.0`, `events: list[Event] = factory list`. Validator on `balls`: `assert key == ball.id`; all balls must have the same `params.m` and `params.R` as the first (`==`). `__attrs_post_init__`: `ValueError` if `cue.cue_ball_id` not in balls.
- Properties: `continuized` (`all(not ball.history_cts.empty)`), `simulated` (`len(events) > 0`).
- Methods: `set_ballset(ballset)` (all balls), `_update_history(event)` (`t = event.time`; for each ball `state.t = event.time; history.add(state)`; append event), `reset_history()` (t=0, events=[], fresh `BallHistory()` for both histories, `state.t = 0`), `reset_balls()` (`ball.state = ball.history[0].copy()` for balls with non-empty history), `stop_balls()` (skips `out_of_play`; sets `s = stationary`, `rvw[1] = rvw[2] = 0`), `strike(**kwargs)` (`cue.set_state(**kwargs)`; then `assert cue.cue_ball_id in balls`), `randomize_positions(ball_ids=None, niter=100) -> bool` (repeat: per ball in order set `rvw[0] = [uniform(R, w-R), uniform(R, l-R), R]` (x draw first, then y); stop when `not is_balls_overlapping()`; returns False after `niter` leaving the last attempt), `is_balls_overlapping()` (all ordered pairs `ball1 is not ball2`; `assert R equal`; `ptmath.is_overlapping(rvw1, rvw2, R1, R2)` i.e. center distance `< R1+R2`), `copy()` (new System with `cue.copy(), table.copy(), {k: ball.copy()}, t, [event.copy()...]`), `save(path, drop_continuized_history=False)` (if dropping, copies the system and sets `history_cts = BallHistory()` before `conversion.unstructure_to`), classmethod `load(path)` (`conversion.structure_from`), classmethod `example()` (`Cue.default()`, `Table.default()`, balls `"cue"` at `(w/2, l/2)` and `"1"` at `(w/2, 3/4*l)` with `Ball.create`, `set_ballset(BallSet("pooltool_pocket"))`, `cue.set_state(V0=1.5, b=-0.3, a=-0.3, phi=94.0)`). **[run]** example cue = V0 1.5, phi 94.0, a -0.3, b -0.3, theta 0.
- `@define class MultiSystem`: `multisystem: list[System] = []`, `active_index: int | None = field(default=None, init=False)` (not serialized). Dunder `__len__`, `__getitem__`, `__iter__`; properties `active` (asserts index not None), `empty`, `max_index` (`len-1`); `reset()`, `append(system)` / `extend(systems)` (if empty before: `active_index = 0`), `set_active(i)` (if an active exists: remember its `table`, set index, then assign that remembered table onto the new active system i.e. **the table object travels to the newly active system**; negative `i` is normalized to `len-1` only afterwards; out-of-range -> IndexError), `save(path)`, classmethod `load(path)`.
- Module global `multisystem = MultiSystem()` (shared singleton).
- numpy: `np.random.uniform`, `np.array([0.,0.,0.], np.float64)`. Randomness: `np.random.uniform` global unseeded (`randomize_positions` only).
- Quirks: `reset_balls` restores `s` and `t` too; after `MultiSystem.load` `active_index` is `None` (**[run]**) so `active` asserts until `set_active`; `System.example` docstring (system/datatypes.py:565-569, `phi 95.07, a 0.0`) is stale vs code (line 585); `strike` asserts after mutating. Balls validator compares floats with `==`.

### 9.2 `system/__init__.py` (11)
Re-exports `MultiSystem, System, multisystem, SystemRender` (imports GUI render: importing `pooltool.system` pulls in panda3d).

## 10. `layouts.py` (563)

Imports: `random`, `typing`, attrs, numpy, `GameType`, `Ball`, `BallParams`, `BallSet`, `get_ballset`, `Table`, `utils.classproperty`, `utils.strenum`.
- Module constants evaluated at import: `DEFAULT_STANDARD_BALLSET = get_ballset("pooltool_pocket")`, `DEFAULT_SNOOKER_BALLSET = get_ballset("generic_snooker")`, `DEFAULT_THREECUSH_BALLSET = get_ballset("billiard")`, `DEFAULT_SUMTOTHREE_BALLSET = None`.
- `class Dir(StrEnum)`: `LEFT, RIGHT, UP, DOWN, UPRIGHT, DOWNRIGHT, DOWNLEFT, UPLEFT`; `classproperty translation_map` -> `{LEFT:(-2,0), RIGHT:(2,0), UP:(0,2), DOWN:(0,-2), UPRIGHT:(1,a), DOWNRIGHT:(1,-a), UPLEFT:(-1,a), DOWNLEFT:(-1,-a)}`, `a = np.sqrt(3)` (rebuilt per access).
- `Translation = Dir | float`. `class Jump` (static methods returning `list[Translation]`): `LEFT/RIGHT/UP/DOWN/UPLEFT/UPRIGHT/DOWNRIGHT/DOWNLEFT(quantity=1)` = `[Dir.X] * quantity`; `ANGLE(degrees, quantity=1)` = `[np.radians(degrees)] * quantity`; `eval(translations, radius) -> (dx, dy)` (accumulates `i*radius`, `j*radius` with `(i,j)` from the map for `Dir`, else `(2*cos(angle), 2*sin(angle))`; starts from `0.0`).
- `@attrs.define class Pos`: `loc: list[Translation]`, `relative_to: Pos | tuple[float, float]`; `@attrs.define class BallPos(Pos)`: + `ids: set[str]`. `JumpSequence = list[tuple[list[Translation], set[str]]]`.
- `ball_cluster_blueprint(seed: BallPos, jump_sequence) -> list[BallPos]` (chain: each new BallPos relative to previous anchor).
- `_get_ball_ids(positions) -> set[str]` (union of ids), `_get_anchor_translation(pos)` (walk parents until a tuple anchor; the returned list is `pos.loc` + parents' `loc` (child first, order irrelevant for the sum except float rounding)).
- `generate_layout(blueprint, table, ballset=None, ball_params=None, spacing_factor=1e-3, seed=None) -> dict[str, Ball]`: `ball_params` default `BallParams.default()` (eight-ball/pool); if `seed is not None`: `random.seed(seed); np.random.seed(seed)`; `radius = R*(1+spacing_factor)`; for each blueprint entry in order: anchor `(x,y)` times `(table.w, table.l)`, plus `Jump.eval(translation, radius)`, then `_wiggle(x, y, R*spacing_factor)`; `remaining = ball_ids ∩ ball.ids` (python `set`), `assert len(remaining)`, **`random.choice(list(remaining))`**, remove from pool; `Ball.create(ball_id, xy=(x,y), ballset=ballset, **attrs.asdict(ball_params))`.
  - RNG call order per entry: `np.random.rand()` (angle) -> `np.random.rand()` (radius) -> `random.choice` -> 4x `np.random.rand` inside `Ball.create` default `BallOrientation.random()`.
  - **[quirk]** `list(set_of_str)` order depends on `PYTHONHASHSEED`, so even with `seed` the assignment of ball ids to positions is not reproducible across processes where more than one id is allowed (9-ball, 8-ball, snooker reds). The Rust port cannot be bit-identical here; it must define its own deterministic order and the tests must only compare invariants (positions set, id sets).
- `_wiggle(x, y, spacer)`: `ang = 2*pi*rand()`, `rad = spacer*rand()`, returns `(x + rad*cos(ang), y + rad*sin(ang))`.
- Racks (all call `generate_layout`): `_get_nine_ball_rack(table, ballset=None, ball_params=None, **kwargs)` (params `default(NINEBALL)`, ballset standard; seed `(0.5, 0.75)` ids `{"1"}`; jumps UPLEFT, RIGHT, UPRIGHT, LEFT ({"9"} center), LEFT, UPRIGHT, RIGHT, UPLEFT with `others = {"2".."8"}`; cue `(0.85, 0.23)` `{"cue"}`), `_get_eight_ball_rack` (seed `(0.5, 0.75)` solids; jump sequence listed in source lines 342-364; "8" at row 3 center; cue `(0.6, 0.23)`; **[quirk]** line 369 does NOT pass its computed `ball_params` to `generate_layout`, so a caller-supplied `ball_params` is ignored), `_get_three_cushion_rack` (white `(0.5 + 0.1825/1.42, 0.25)`, yellow `(0.5, 0.25)`, red `(0.5, 0.75)`; ballset billiard; params THREECUSHION), `_get_sum_to_three_rack` (cue `(0.5,0.25)`, object `(0.5,0.75)`; ballset None), `_get_snooker_rack(table, ballset, ball_params, spacing_factor=1e-3, **kwargs)` (reds `red_01..red_15` ids as set; `first_red_y = 0.75 + 2*(spacing_factor+1)*R/table.l`; 5-row triangle; then the 7 colors from `snooker_color_locs`: white `(7/12, 0.2045)`, yellow `(0.666, 0.2045)`, green `(0.333, 0.2045)`, brown `(0.5, 0.2045)`, blue `(0.5, 0.5)`, black `(0.5, 10/11)`, pink `(0.5, 0.75)`).
- `GetRackProtocol` (Protocol), `_game_rack_map` (GameType -> function), `get_rack(game_type, table, ball_params=None, ballset=None, spacing_factor=1e-3) -> dict[str, Ball]`.
- File IO: none. numpy: `np.sqrt, np.radians, np.cos, np.sin, np.pi, np.random.seed, np.random.rand`. `attrs.asdict(BallParams)` (fields only).
- Randomness summary: global `random` (Mersenne Twister, `random.choice` -> `_randbelow`) + global numpy legacy `np.random` (MT19937, `rand` doubles); seeded only when `seed` is passed.

## 11. `interact.py` (64), `main.py` (17), `__init__.py` (92)  [GUI-facing]

- `interact.py`: imports `pooltool.ani.animate.{Game, ShotViewer}`. Module global `_shot_viewer: ShotViewer | None = None`; `show(*args, **kwargs)` creates the singleton `ShotViewer()` on first call and forwards to `ShotViewer.show(...)` (documented args: `shot_or_shots` (System or MultiSystem), `title=""`, `camera_state`). `__all__ = ["Game", "show"]`.
- `main.py`: `click` command `run` with flag `--monitor` ("Spit out per-frame info about game"); body `config = attrs.evolve(ShowBaseConfig.default(), monitor=monitor); Game(config).start()`. Entry point `run-pooltool = pooltool.main:run` (pyproject). `if __name__ == "__main__": run()`.
- `__init__.py`: `__version__ = importlib.metadata.version("pooltool-billiards")`; imports submodules `ai, ai.aim, ai.pot, ani.image, constants, events, evolution, game, interact, layouts, objects, physics, ptmath, ruleset, serialize, system, utils` and re-exports `EventType, continuize, interpolate_ball_states, simulate, GameType, Game, show, generate_layout, get_rack, Ball, BallParams, Cue, Table, TableType, Player, get_ruleset, MultiSystem, System`. `__all__` has 40 names (see source lines 56-92). Importing the package imports the GUI (panda3d) transitively.

## 12. `config/` (399 + 11)

### 12.1 `config/paths.py` (11)
Import-time side effects: `HOME = Path.home()`; `CONFIG_DIR = HOME/".config/pooltool"` (`mkdir(parents=True, exist_ok=True)`); `PHYSICS_DIR = CONFIG_DIR/"physics"` (`mkdir(exist_ok=True)`); `GENERAL_CONFIG = CONFIG_DIR/"general.yaml"`. Same path on all OSes (`~/.config/pooltool`, i.e. `C:\Users\<u>\.config\pooltool` on Windows) -> Rust must use exactly this (no `dirs::config_dir`) to share files with Python installs (task rule: never write there in tests).

### 12.2 `config/__init__.py` (399)
Imports: shutil, traceback, contextlib, pathlib, attrs, `panda3d.core.loadPrcFileData`, `config.paths`, `GameType`, `objects.table.collection.TableName`, `serialize.conversion`, `utils.Run`, `utils.strenum`. Global `run = Run()`.
- `class SettingsCategory(StrEnum)`: `GRAPHICS="graphics"`, `GAMEPLAY="gameplay"`, `SYSTEM="system"` (must equal `Settings` attribute names). `class DisplayType(StrEnum)`: `NONE, CHECKBOX, DROPDOWN, INTEGER, FLOAT, STRING` (`auto()` lowercase).
- `@attrs.define(kw_only=True, frozen=True) class SettingsMetadata`: `display_name: str`, `description: str = ""`, `category = GRAPHICS`, `display_type = NONE`. `settings_field(*args, **kwargs)`: wraps `attrs.field`; converts `metadata=SettingsMetadata` to a dict via `attrs.asdict` (the GUI menu enumerates fields and reads this metadata: **display names, descriptions and display types below must be ported verbatim**).
- `@attrs.define(kw_only=True) class SystemConfig`: `show_frame_rate=True`, `window_width=1400`, `sync_video=False`, `gl_check_errors=False`, `gl_version_major=3`, `gl_version_minor=2`, `aspect_ratio=1.6` (`init=False`, hard-coded, not serialized). Property `window_height = int(window_width / aspect_ratio)` (truncation). `apply_settings()`: `loadPrcFileData("", ...)`: `show-frame-rate-meter #t|#f`, `win-size W H`, `fullscreen #f` (hard-coded), `sync-video #t|#f`, `gl-check-errors #t|#f`, `gl-version MAJ MIN`.
- `@attrs.define(kw_only=True) class GraphicsConfig` (every field via `settings_field`; category GRAPHICS), in order, with `display_name | default | display_type | description`:
  - `room` "Room" True CHECKBOX "Whether to render the room or not."
  - `floor` "Floor" True CHECKBOX "Whether to render the floor or not."
  - `table` "Table" True CHECKBOX "Whether to render the table or not."
  - `shadows` "Environment Shadows" False CHECKBOX "Whether to render environmental shadows. Ball and cushion shadows are unaffected by this setting."
  - `shader` "Advanced Shader" True CHECKBOX "Whether to use the advanced shader. Uncheck for a cartoony visual effect."
  - `lights` "Lighting" True CHECKBOX "Whether to render scene lighting. When disabled, uses flat shading."
  - `max_lights: int` "Maximum Lights" 13 NONE "Maximum number of dynamic lights that can be rendered simultaneously."
  - `physical_based_rendering` "Physically-Based Rendering" False CHECKBOX "Use PBR materials for more realistic lighting and surface appearance."
  - `debug` "Debug Visualizations" False CHECKBOX "Show collision shapes and debug wireframes for the table and cue."
  - `fps: int` "Frame Rate" 45 INTEGER "Target frames per second when the application window is active."
  - `fps_inactive: int` "Inactive Frame Rate" 5 NONE "Reduced frame rate when the application window loses focus to save resources."
  - `hud` "HUD Elements" True CHECKBOX "Show heads-up display elements like english indicator, power gauge, and stroke jack."
- `@attrs.define(kw_only=True) class GameplayConfig` (category GAMEPLAY):
  - `game_type: GameType` "Game Type" default `NINEBALL` DROPDOWN "Choose the type of pool game to play."
  - `table_name: TableName` "Table" default `SEVEN_FOOT_SHOWOOD` DROPDOWN "Select the table you wish to play on."
  - `enforce_rules` "Enforce Rules" False CHECKBOX "Whether to enforce game rules or allow free play."
  - `three_dimensional` "3D Physics" False CHECKBOX "Simulate balls in three dimensions: elevated strikes launch the ball, airborne balls bounce off the table, and cushion contacts respect the nose height. Uses the resolver_3d.yaml physics file."
  - `cue_collision` "Cue Collision" True NONE "If selected, the cue stick respects cushion and ball geometry, which constrains the cue's possible orientations. If unselected, the cuestick ignores all geometry."
- `@attrs.define class Settings`: `graphics: GraphicsConfig`, `gameplay: GameplayConfig`, `system: SystemConfig` (positional). `save(path)` (`conversion.unstructure_to`), `apply_panda_settings()` (-> `system.apply_settings()`), classmethods `default()`, `load(path)` (`conversion.structure_from(path, Settings)`), static `_attrs()` (field names).
- `class SettingsProxy(Settings)`: `__init__(path)` (`path`, `_valid_cache=True`, `_cache = self.read()`); `__getattribute__(name)`: for `graphics/gameplay/system` re-reads the file only if `_valid_cache` is False (set to False by `write()`), then returns the attribute of the cache; so edits by other processes are NOT picked up despite the docstring ("reads on each access"). `read()`: if the file exists: try `Settings.load`; on any exception: log via `run.info(...)` with traceback, `shutil.move(path, path.parent / f".{name}")` (e.g. `.general.yaml`), write defaults; if missing: write defaults and return them. `write()` context manager: `settings_inst = self.read(); yield; settings_inst.save(path); self._valid_cache = False`. (Not exception-safe: an exception in the body skips the save and the invalidation.)
- Module global: `settings = SettingsProxy(GENERAL_CONFIG)` then `settings.read().apply_panda_settings()` (PRC config at import).
- File format **[run]** `~/.config/pooltool/general.yaml` (YAML 1.1 via `yaml.dump(sort_keys=False)`), exact default content:
```
graphics:
  room: true
  floor: true
  table: true
  shadows: false
  shader: true
  lights: true
  max_lights: 13
  physical_based_rendering: false
  debug: false
  fps: 45
  fps_inactive: 5
  hud: true
gameplay:
  game_type: Nine Ball
  table_name: 7 Ft Showood
  enforce_rules: false
  three_dimensional: false
  cue_collision: true
system:
  show_frame_rate: true
  window_width: 1400
  sync_video: false
  gl_check_errors: false
  gl_version_major: 3
  gl_version_minor: 2
```
  (`aspect_ratio` absent.) Structure is strict: unknown/missing keys and bad enum strings -> cattrs error -> file is moved aside and reset. `~/.config/pooltool/physics/` is also created at import (used by `physics` resolver yaml files, e.g. `resolver_3d.yaml`; out of scope).
- numpy/random: none.

## 13. Randomness summary (scope)

| Where | Generator | Seeded? |
|---|---|---|
| `BallOrientation.random` (also default factory of `Ball.initial_orientation`) | `np.random.rand(4)` (global legacy MT19937) | only via `generate_layout(seed=...)` / caller |
| `layouts._wiggle` | `np.random.rand()` x2 | by `generate_layout(seed)` (`np.random.seed`) |
| `layouts.generate_layout` ball id choice | `random.choice(list(set))` (global Python MT) | by `random.seed(seed)`; but set order is hash-randomized |
| `System.randomize_positions` | `np.random.uniform` x2 per ball per try | never |
| `BallRender.randomize_orientation` | `np.random.uniform(-180, 180, size=3)` | never |
No other randomness in scope.

## 14. File I/O summary

| What | Where | Format |
|---|---|---|
| Settings | `~/.config/pooltool/general.yaml` (+ `.general.yaml` backup) | YAML via cattrs (section 12) |
| Physics dir | `~/.config/pooltool/physics/` (created) | n/a here |
| System / MultiSystem | user path, ext `.json` / `.msgpack` (`.yaml` registered but not usable for arrays) | cattrs JSON (indent 2, NaN allowed) / msgpack + msgpack_numpy (section 5.4) |
| Ball set mapping | `models/balls/<set>/conversion.json` | JSON dict[str,str] |
| Models | `models/balls/<set>/<id>.glb`, `models/table/<name>/<name>[_pbr].glb`, `models/cue/<name>/cue.glb` | glTF binary (assets/ in the Rust repo) |
| No images/h5py/yaml elsewhere in scope. |

## 15. Dependency edges

Within scope (module -> imports), core only:
- `constants` -> numpy
- `error` -> (stdlib)
- `utils.strenum` -> (stdlib); `utils.dataclasses` -> numpy, attrs; `utils/__init__` -> panda3d.Filename (only `panda_path`), rich, psutil
- `game.datatypes` -> `utils.strenum`
- `serialize.serializers` -> `utils.strenum`; `serialize.convert` -> `serialize.serializers`; `serialize/__init__` -> `serialize.convert`, `serialize.serializers`, `utils.strenum`
- `objects.ball.params` -> `game`, `utils.strenum`
- `objects.ball.sets` -> `serialize`, **`ani.constants.model_dir`**
- `objects.ball.datatypes` -> `constants`, `ptmath`, `ball.params`, `ball.sets`, `serialize`, `utils.dataclasses`
- `objects.cue.datatypes` -> `game`, `utils.strenum`
- `objects.table.specs` -> `error`, `utils` (panda_path, strenum), **`ani.constants.model_dir`**
- `objects.table.collection` -> `game`, `table.specs`, `utils.strenum`
- `objects.table.components` -> `ptmath`, `utils.dataclasses`
- `objects.table.layout` -> `table.components`, `table.specs`
- `objects.table.datatypes` -> `game`, `table.collection`, `table.components`, `table.layout`, `table.specs`
- `objects.datatypes` (NullObject) -> attrs; `Render` -> panda3d (GUI)
- `events.datatypes` -> `ball.datatypes`, `cue.datatypes`, `objects.datatypes`, `table.components`, `serialize`, `utils.strenum`
- `events.factory`, `events.filter`, `events.utils` -> `events.datatypes` (+ objects)
- `system.datatypes` -> `constants`, `ptmath`, `events`, `ball.datatypes`, `ball.sets`, `cue.datatypes`, `table.datatypes`, `serialize`
- `layouts` -> `game`, `ball.datatypes`, `ball.params`, `ball.sets`, `table.datatypes`, `utils`, `utils.strenum`
- `config` -> `config.paths`, `game`, `table.collection`, `serialize`, `utils` (Run), `utils.strenum`, **panda3d `loadPrcFileData`** (split into core settings + GUI `apply_settings`)
Out-of-scope modules needed by core: `ptmath` (`norm3d`, `unit_vector`, `is_overlapping`: numba), `ani.constants.model_dir` (just a path: replace by an assets-dir resolver in core).
GUI-only edges: `ball.render`, `cue.render`, `table.render`, `system.render`, `interact`, `main` -> `ani.{globals,tasks,utils,off_table,table_box,animate,constants}`, `evolution.continuous.continuize_ball`, `physics.utils.{tip_center_offset,tip_contact_offset}`, `config.settings`.
Consumers of this scope elsewhere (for the architect): `physics`, `evolution`, `ruleset`, `ai`, `ani` all import `Ball/Table/Cue/System/Event/EventType/constants`.

## 16. Quirk list (file:line)

1. `events/datatypes.py:435-443` `Event.get_stick` is a copy of `get_pocket`: wrong guard (`has_pocket`), wrong agent type, returns `Pocket`; unusable for stick events.
2. `events/datatypes.py:291-306` Agent structure hook only for JSON and MSGPACK, not YAML; `:278` `final` is dropped for every agent type except BALL and POCKET.
3. `events/datatypes.py:362-365` `Event.copy` is shallow (shared agent tuple); `System.copy` shares event agents.
4. `events/filter.py:94-95` `by_time` sorts the whole list to validate order (full `Event.__eq__` fallback).
5. `objects/ball/datatypes.py:48-53` `BallOrientation.random` divides a 4-vector by its **3D** norm (`norm3d`), so the quaternion is not unit length; `pos` is `(1,1,1,1)`.
6. `objects/ball/datatypes.py:183-185` `BallHistory.__getitem__` returns a `BallState` whose `rvw` aliases the history storage; `reset_balls` copies it, other callers may not.
7. `objects/ball/datatypes.py:513-526` `Ball.set_ballset` calls `attrs.validate` but `Ball` has no validators: docstring `ValueError` never raised (**[run]**).
8. `objects/ball/datatypes.py:152-154` `_ss` stored as float64; `s` re-cast through `int()` on read; capacity starts at 16 and doubles.
9. `objects/ball/params.py:85-94` Positivity validated only for `u_s, u_r, u_sp_proportionality, u_b, f_c`.
10. `objects/ball/sets.py:288-292` `not exists and not is_dir` (should be `or`), `:312` `ids` unsorted and includes `shadow`, `:351-354` `ballsets` order is filesystem-glob order.
11. `objects/table/layout.py:330-338` `Pocket.depth` never set from specs (stays 0.08).
12. `objects/table/collection.py:239-283` Snooker named spec differs from `SnookerTableSpecs()` defaults; BILLIARD_WIP == SUMTOTHREE_WIP; `_default_table_type_map` lacks OTHER.
13. `objects/table/components.py:83-87,250,412` constructors flip `WRITEABLE` off on the caller's arrays (side effect on inputs); `Pocket.contains` compared as list through `astuple` (`utils/dataclasses.py:27`).
14. `objects/table/components.py:120-138` `lx/ly/l0` use exact-zero test `p2x - p1x == 0` for vertical cushions; ints mixed with floats.
15. `objects/table/datatypes.py:550-570` `Table.w/l` derive from segment ids `3/12` and `9/18` (assert if missing); `set_cushion_height` rebuilds all segments through `evolve`.
16. `objects/table/render.py:312` `_model_path` annotated `Path`, returns `str`; `:442` `init_collisions` returns only the last node.
17. `objects/cue/render.py:78-80` `StrokeRecording.V0` uses a single sample's position / 0.1 s (not a mean of speeds).
18. `layouts.py:269` `random.choice(list(set))` is hash-seed dependent -> not reproducible with `seed`; `:369` eight-ball rack drops caller `ball_params`; `:425-431` snooker color BallPos objects are shared module globals reused across racks.
19. `layouts.py:55-111` `Dir.translation_map` classproperty rebuilt per access with `np.sqrt(3)`.
20. `system/datatypes.py:565-569` `System.example` docstring stale; `:691-702` `MultiSystem.set_active` moves the old active table onto the new active system; `:749` global mutable singleton `multisystem`; `active_index` not persisted.
21. `system/datatypes.py:297-310` `strike` asserts the cue-ball id after mutating state.
22. `config/__init__.py:62` `aspect_ratio` hard-coded and excluded from the file; `:396-399` import-time side effects (creates `general.yaml`, applies PRC); `SettingsProxy.__getattribute__` caches until `write()`; `write()` not exception-safe.
23. `config/paths.py:5-9` import-time `mkdir` under the user's home.
24. `serialize/serializers.py:27` JSON may contain bare `NaN`; `serialize/__init__.py:29-33` JSON ndarray structure hook relies on `np.float64(list)` returning an array.
25. `error.py:19-23` boxed message pads trailing spaces; ANSI red only when stdout is a tty.
26. `__init__.py:20-22` version string from installed distribution metadata (`pooltool-billiards`); importing the package imports panda3d via `ani`.

## 17. Dependency order and parallel groups (porting plan for this scope)

Layers (each only after what it imports; items inside a layer are independent):
- **L0 (no internal deps):** `constants`; `error`; `utils::strenum` (becomes Rust enum + `as_str`/`from_str` helpers); `utils::dataclasses` (becomes `PartialEq` impls with NaN-equal arrays); `utils` leaf helpers (`Run`, `Timer`, `TimeCode`, `human_readable_file_size`, `get_total_memory_usage`) ; `ptmath` bits used here (`norm3d`, `unit_vector`, `is_overlapping`: outside scope, another inventory).
- **L1:** `game::GameType`; `serialize` (`SerializeFormat`, `serializers`, `Convert`, global hooks: design as serde with custom (de)serializers: JSON + MessagePack in msgpack_numpy layout + YAML for settings).
- **L2 (all independent of each other, depend on L0/L1):** `objects::ball::params` (BallParams, presets); `objects::cue::datatypes` (CueSpecs, Cue); `objects::table::specs`; `objects::table::components` (needs ptmath); `objects::ball::sets` (needs an assets-dir resolver replacing `ani.constants.model_dir` and serialize for `conversion.json`).
- **L3:** `objects::table::collection` (specs, game); `objects::table::layout` (components, specs); `objects::ball::datatypes` (params, sets, serialize, ptmath, constants).
- **L4:** `objects::table::datatypes::Table` (collection, layout, components, specs); `objects::datatypes::NullObject`.
- **L5:** `events::datatypes` + `events::factory` + `events::filter` + `events::utils` (need Ball, Cue, Table components, NullObject, serialize).
- **L6:** `system::datatypes` (System, MultiSystem; needs events, Ball, Cue, Table, ballset, serialize); `layouts` (needs Ball, BallParams, BallSet, Table, GameType); `config` core (Settings structs, metadata, proxy, `~/.config/pooltool` handling: needs GameType, TableName, serialize).
- **GUI side (after the core above and the `ani` inventory):** `objects::datatypes::Render` equivalent, `BallRender`, `CueRender` (+`StrokeRecording`, which is pure logic and can be ported to core early, independent of Bevy; needs `error::StrokeError`), `TableRender`, `SystemRender`, `SystemConfig::apply_settings` (window/GL settings -> Bevy window config), `interact::show`, `main::run` (clap flag `--monitor`).

Parallel groups (independent work packages):
- A: `constants` + `error` + `utils` leaf helpers + `game`.
- B: `serialize` (JSON/msgpack_numpy/YAML + hooks) with its test fixtures (`ex.json`, `sim.json`, `ex.msgpack`, `sim.msgpack`, `ms.json` in `<inventory scratch>/`).
- C: `objects::ball::{params, sets}` + `objects::cue::datatypes`.
- D: `objects::table::{specs, components, collection, layout, datatypes}` (geometry golden test: all cushion/pocket arrays for the three specs; dict order).
- E (after B, C, D): `objects::ball::datatypes` + `events::*` + `system::*`.
- F (after C, D): `layouts` (+ RNG decision, see quirk 18) ; independent of E except `Ball` type.
- G: `config` (Settings structs/metadata/proxy; YAML round trip; exact default file).
- H (GUI): `Render` family, `StrokeRecording` (pure logic, can start any time), `interact`, `main`.
