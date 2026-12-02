"""Reference data of work package C01 (error, CPython semantics, utils) -> fixtures/c01/.

Run it on its own (``.\\oracle\\run.ps1 oracle\\gen_c01.py [--out DIR]``); ``generate(out)`` has the
signature of the other generators, so that ``gen_all.py`` can list it as ``"c01": "gen_c01"``.

Tables (all ``{"meta", "cases": [{"in", "out" | "error"}]}`` as in ``fixtures/README.md``):

* ``float_repr``, ``format_f``: ``repr(x)`` and ``f"{x:.{prec}f}"``
* ``float_mod``, ``float_floordiv``, ``float_divmod``, ``int_floordiv``, ``int_mod``, ``int_divmod``:
  ``%``, ``//`` and ``divmod`` on floats and ints (Python semantics, ``ZeroDivisionError``)
* ``round_int``, ``round_ndigits``, ``int_trunc``, ``math_floor``, ``math_ceil``: ``round(x)``,
  ``round(x, n)``, ``int(x)``, ``math.floor``, ``math.ceil``
* ``counter_*``: ``collections.Counter`` (``+``, ``-``, unary ``+``, ``==``, ``update``, ``subtract``,
  ``c[k] += n``, ``total``)
* ``textwrap_wrap``, ``textwrap_fill_80``: ``textwrap.wrap`` with every option, ``textwrap.fill(width=80)``
* ``error_str``: ``str(PoolToolError(...))`` of the four classes, with and without the red colour
* ``human_readable_file_size``
* ``timedelta``: ``Timer.format_time`` and ``str(timedelta)`` of ``timedelta(seconds=x)``
* ``timecode_message``: what ``TimeCode.__exit__`` prints
* ``run_info``, ``run_table``: what ``Run.info`` and ``Run.table`` print (rich, no colour, no terminal)
* ``misc.json``: the worked examples of ``port/inventory/objects.md`` (objects 2 and 4)
"""

from __future__ import annotations

import io
import math
import struct
import sys
import textwrap
from collections import Counter
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import common as c  # noqa: F401  (isolation check first)
import numpy as np

SUB = "c01"


def table(out: Path, name: str, fn: str, cases, call, note: str = "") -> None:
    c.case_table(out, SUB, name, fn, cases, call, note)


# --------------------------------------------------------------------------------------
# Number generators
# --------------------------------------------------------------------------------------

SPECIAL_FLOATS = [
    0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 1.5, 2.5, 3.5, -1.5, -2.5, 0.1, 0.2, 0.3, 0.30000000000000004,
    1e-5, 1e-4, 0.0001, 0.00012345, 0.001, 1e-6, 1e-7, 123456.789, 1e15, 1e16, 1e17, 9999999999999998.0,
    1e22, 1e23, 1e21, 123456789012345680.0, 1.7976931348623157e308, 5e-324, 2.2250738585072014e-308,
    4.9e-324, 2.675, 1.005, 0.125, 0.375, 1234.5, 12345.6789, 2.0**53, 2.0**53 + 2, 2.0**63, 2.0**64,
    -2.0**63, 1e18, 123.456, 99.995, 0.045, 1023.995, 1024.0, 1536.0,
    float("nan"), float("inf"), float("-inf"),
]


def random_floats(rng: np.random.Generator, n: int, *, finite: bool = True) -> list[float]:
    vals: list[float] = []
    while len(vals) < n:
        kind = int(rng.integers(0, 4))
        if kind == 0:  # arbitrary bit pattern
            bits = int(rng.integers(0, 1 << 63, dtype=np.uint64)) | (int(rng.integers(0, 2)) << 63)
            x = struct.unpack("<d", struct.pack("<Q", bits))[0]
        elif kind == 1:  # log-uniform magnitude
            x = float(10.0 ** rng.uniform(-8, 12)) * (1 if rng.integers(0, 2) else -1)
        elif kind == 2:  # short decimals
            x = round(float(rng.uniform(-1000, 1000)), int(rng.integers(0, 6)))
        else:  # halves and near halves
            x = float(rng.integers(-2000, 2000)) / 2.0 + float(rng.choice([0.0, 1e-9, -1e-9, 0.25]))
        if finite and not math.isfinite(x):
            continue
        vals.append(x)
    return vals


def random_ints(rng: np.random.Generator, n: int) -> list[int]:
    vals = [0, 1, -1, 2, -2, 3, -3, 7, -7, 10, -10, 1024, -1024, 2**31, -(2**31), 2**62, -(2**62)]
    while len(vals) < n:
        mag = int(10 ** rng.uniform(0, 15))
        vals.append(mag if rng.integers(0, 2) else -mag)
    return vals


# --------------------------------------------------------------------------------------
# Text
# --------------------------------------------------------------------------------------

WORDS = [
    "a", "bb", "hello", "world", "goof-ball", "x-y", "well-known-fact", "--", "—", "-b", "end.",
    "Hi!", "pneumonoultramicroscopicsilicovolcanoconiosis", "-----", "a--b", "foo--bar", "re-read",
    "1-2-3", "ab-cd-ef", "über", "naïve", "日本語", "x" * 100, "hy-phen-ated-long-compound-word-thing",
    "'quoted'", "(paren)", "e.g.", "co-op", "-", "--x", "x--", "a-", "-a", "a-b-", "mid—dash",
    "Config", "invalid", "value", "must", "be", "between", "0", "and", "1", "(got", "2.5)", "snake_case_name",
    "a-1-b", "1-a-2", "x-1", "ab-1c", "word-", "-word", "fo--", "$5-$6", "α-β-γ", "٣-٤", "x²-y²",
    "é-a", "z" * 30, "ab-" + "c" * 60,
]
SEPARATORS = [" ", " ", " ", "  ", "   ", "\t", "\n", " \n ", "\r\n", "\x0b", "\x0c", "\xa0", "　", "\n\n", " \t "]


def random_text(rng: np.random.Generator) -> str:
    n = int(rng.integers(0, 40))
    parts: list[str] = []
    if rng.integers(0, 6) == 0:
        parts.append(str(rng.choice(SEPARATORS)))
    for i in range(n):
        parts.append(str(rng.choice(WORDS)))
        if i + 1 < n:
            parts.append(str(rng.choice(SEPARATORS)))
    if rng.integers(0, 6) == 0:
        parts.append(str(rng.choice(SEPARATORS)))
    return "".join(parts)


HAND_TEXTS = [
    "",
    " ",
    "   \n  ",
    "hello",
    "hello world",
    "Look, goof-ball -- use the -b option!",
    "Hello there -- you goof-ball, use the -b option!",
    "This is a long message that has to be wrapped over several lines because it is longer than eighty characters, honestly.",
    "hello  world " + "hello world " * 3 + "x-y        ",
    "a" * 200,
    "a-" * 60,
    "well-known-state-of-the-art-and-so-on-and-so-forth-and-more-and-more-and-more-hyphenated-words",
    "tab\tseparated\ttext\twith\ttabs and\nnew\nlines\r\nand\rreturns",
    "1234567\tx\tyz\tabcdefgh\tq",
    "word with nbsp and　ideographic space",
    "Dr. Smith went home.  He slept.  Then he woke!  \"Really?\"  Yes.",
    "end of sentence. next one? another! 'quoted.' \"done?\" fine.",
    "-" * 100,
    "--" + "x" * 90,
    "x" * 79 + " y",
    "x" * 80 + " y",
    "x" * 81 + " y",
    "short " + "x" * 90 + " tail",
    "hello-" + "x" * 90,
    "a b c d e f g h i j k l m n o p q r s t u v w x y z " * 5,
    "em—dash and en–dash and non-breaking‑hyphen",
    "snake_case_names_stay_together and CamelCase also does",
    "mixed 1-2-3 numbers 10-20 and a1-b2-c3 codes ab-cd-ef-gh",
]

DEFAULT_OPTS: dict[str, Any] = dict(
    initial_indent="",
    subsequent_indent="",
    expand_tabs=True,
    replace_whitespace=True,
    fix_sentence_endings=False,
    break_long_words=True,
    drop_whitespace=True,
    break_on_hyphens=True,
    tabsize=8,
    max_lines=None,
    placeholder=" [...]",
)

OPTION_VARIANTS: list[dict[str, Any]] = [
    {},
    {"break_long_words": False},
    {"break_on_hyphens": False},
    {"break_long_words": False, "break_on_hyphens": False},
    {"drop_whitespace": False},
    {"initial_indent": "> ", "subsequent_indent": "  "},
    {"initial_indent": "      ", "subsequent_indent": "...."},
    {"expand_tabs": False},
    {"replace_whitespace": False},
    {"expand_tabs": False, "replace_whitespace": False},
    {"tabsize": 4},
    {"tabsize": 0},
    {"tabsize": 3, "drop_whitespace": False},
    {"fix_sentence_endings": True},
    {"max_lines": 1},
    {"max_lines": 2},
    {"max_lines": 3, "placeholder": "..."},
    {"max_lines": 2, "placeholder": " [truncated, see the log for the full text]"},
    {"max_lines": 5, "initial_indent": "* ", "subsequent_indent": "  "},
]


def wrap_call(i: dict[str, Any]) -> list[str]:
    opts = {**DEFAULT_OPTS, **i["options"]}
    w = _GuardedWrapper(width=i["width"], **opts)
    return w.wrap(i["text"])


class InfiniteLoop(Exception):
    pass


class _GuardedWrapper(textwrap.TextWrapper):
    """CPython's TextWrapper never terminates for a few option combinations (a line
    that makes no progress); the guard turns that into the error ``InfiniteLoop``."""

    def _handle_long_word(self, reversed_chunks, cur_line, cur_len, width):
        self._calls = getattr(self, "_calls", 0) + 1
        if self._calls > 20000:
            raise InfiniteLoop()
        super()._handle_long_word(reversed_chunks, cur_line, cur_len, width)


# --------------------------------------------------------------------------------------
# Capturing rich output
# --------------------------------------------------------------------------------------


def captured_console(width: int = 200):
    from rich.console import Console

    buf = io.StringIO()
    console = Console(file=buf, width=width, force_terminal=False, color_system=None, legacy_windows=False)
    return console, buf


class _FakeStdout(io.StringIO):
    def __init__(self, tty: bool) -> None:
        super().__init__()
        self._tty = tty

    def isatty(self) -> bool:
        return self._tty


def error_str(i: dict[str, Any]) -> str:
    import pooltool.error as pe

    cls = getattr(pe, i["cls"])
    old = sys.stdout
    sys.stdout = _FakeStdout(i["tty"])
    try:
        return str(cls(i["message"]))
    finally:
        sys.stdout = old


ERROR_MESSAGES = [
    "",
    " ",
    "hello",
    "Something went wrong.",
    "hello  world " + "hello world " * 3 + "x-y",
    "Invalid value for the setting 'cue_power': expected a number between 0 and 1, got 'banana'. Check your general.yaml.",
    "line one\nline two\n\n\tline three",
    "A very long unbreakable token: " + "x" * 120 + " and then some words after it.",
    "hyphen-ated words like well-known-fact and goof-ball -- stay wrapped right--here",
    "umlaut äöü and CJK 日本語 text, a bit longer than eighty columns so that wrapping kicks in for sure",
    "x" * 80,
    "x" * 81,
    "word " * 40,
    "Cannot find ball set 'generic_snooker': directory /some/path/models/balls/generic_snooker does not exist (tried 3 locations).",
    "tabs\tand\x0bvertical\x0cform feed\rreturn",
    "nbsp inside and ideographic　space",
]


# --------------------------------------------------------------------------------------
# generate
# --------------------------------------------------------------------------------------


def generate(out: Path) -> None:
    rng = c.rng_for("c01")
    from pooltool import utils

    # ---- float repr, format
    floats = SPECIAL_FLOATS + random_floats(rng, 1500, finite=False)
    table(out, "float_repr", "repr(float)", [{"x": x} for x in floats], lambda i: repr(i["x"]),
          "str(x) is the same in Python 3; non-finite inputs are the strings NaN/Infinity/-Infinity")
    ffloats = SPECIAL_FLOATS + random_floats(rng, 600, finite=False)
    fcases = []
    for x in ffloats:
        for p in (2,) if abs(x) > 1e30 or not math.isfinite(x) else (0, 1, 2, 3, 6):
            fcases.append({"x": x, "prec": p})
        fcases.append({"x": x, "prec": 2})
    table(out, "format_f", 'f"{x:.{prec}f}"', fcases, lambda i: f"{i['x']:.{i['prec']}f}")

    # ---- % // divmod on floats
    pair_pool = SPECIAL_FLOATS[:]
    fpairs: list[tuple[float, float]] = []
    for a in pair_pool:
        for b in (0.0, -0.0, 1.0, -1.0, 0.3, -0.3, 2.0, float("inf"), float("-inf"), float("nan"), 5e-324, 1e300):
            fpairs.append((a, b))
    rf = random_floats(rng, 1200)
    for k in range(0, len(rf) - 1, 2):
        fpairs.append((rf[k], rf[k + 1]))
    for k in range(300):  # same-scale operands exercise the rounding of the quotient
        a = float(rng.uniform(-100, 100))
        b = float(rng.uniform(-10, 10)) or 1.0
        fpairs.append((a, b))
        fpairs.append((float(rng.integers(-50, 50)) * abs(b), b))
        fpairs.append((float(rng.integers(-50, 50)) * 0.1, 0.1))
    fcases = [{"a": a, "b": b} for a, b in fpairs]
    table(out, "float_mod", "float % float", fcases, lambda i: i["a"] % i["b"])
    table(out, "float_floordiv", "float // float", fcases, lambda i: i["a"] // i["b"])
    table(out, "float_divmod", "divmod(float, float)", fcases, lambda i: list(divmod(i["a"], i["b"])))

    # ---- % // divmod on ints
    ints = random_ints(rng, 120)
    icases = [{"a": a, "b": b} for a in ints for b in (0, 1, -1, 2, -2, 3, -3, 7, -7, 10, -10, 1024)]
    icases += [{"a": a, "b": b} for a, b in zip(ints, reversed(ints))]
    table(out, "int_floordiv", "int // int", icases, lambda i: i["a"] // i["b"])
    table(out, "int_mod", "int % int", icases, lambda i: i["a"] % i["b"])
    table(out, "int_divmod", "divmod(int, int)", icases, lambda i: list(divmod(i["a"], i["b"])))

    # ---- round, int, floor, ceil
    conv = [x for x in SPECIAL_FLOATS if not (math.isfinite(x) and abs(x) >= 2.0**63)]
    conv += [x for x in random_floats(rng, 700, finite=False) if not (math.isfinite(x) and abs(x) >= 2.0**63)]
    conv += [float(k) / 2.0 for k in range(-12, 13)] + [2.5000000000000004, 2.4999999999999996, 4503599627370495.5]
    ccases = [{"x": x} for x in conv]
    note_big = "inputs with |x| >= 2**63 are left out (the Python result is a big int); nan raises ValueError, inf OverflowError"
    table(out, "round_int", "round(x)", ccases, lambda i: round(i["x"]), note_big)
    table(out, "int_trunc", "int(x)", ccases, lambda i: int(i["x"]), note_big)
    table(out, "math_floor", "math.floor(x)", ccases, lambda i: math.floor(i["x"]), note_big)
    table(out, "math_ceil", "math.ceil(x)", ccases, lambda i: math.ceil(i["x"]), note_big)
    ncases = []
    for x in SPECIAL_FLOATS + random_floats(rng, 500, finite=False):
        for n in (0, 1, 2, 3, 5, 10, -1, -2, 300, 400, -400) if x in SPECIAL_FLOATS else (int(rng.integers(-6, 12)),):
            ncases.append({"x": x, "ndigits": n})
    ncases += [{"x": 1e308, "ndigits": -1}, {"x": 1.7976931348623157e308, "ndigits": -308}, {"x": 5e-324, "ndigits": 323},
               {"x": 5e-324, "ndigits": 324}, {"x": 2.675, "ndigits": 2}, {"x": 15.0, "ndigits": -1}, {"x": 25.0, "ndigits": -1},
               {"x": 14.9999, "ndigits": -1}, {"x": 1e22, "ndigits": -22}, {"x": 5e21, "ndigits": -22}, {"x": 0.5, "ndigits": 0},
               {"x": -0.4, "ndigits": 0}, {"x": 1e-5, "ndigits": 5}, {"x": 8.5e-6, "ndigits": 5}]
    table(out, "round_ndigits", "round(x, ndigits)", ncases, lambda i: round(i["x"], i["ndigits"]))

    # ---- Counter
    keys = ["a", "b", "c", "d", "Alice", "Bob", "", "x y"]

    def rand_counter() -> dict[str, int]:
        n = int(rng.integers(0, 6))
        ks = [str(k) for k in rng.choice(keys, size=n, replace=False)] if n else []
        return {k: int(rng.integers(-4, 6)) for k in ks}

    cc = [{"a": {}, "b": {}}, {"a": {"x": 1}, "b": {"x": -1}}, {"a": {"x": 0}, "b": {"y": 0}},
          {"a": {"Alice": 3, "Bob": 1}, "b": {"Bob": 2, "Alice": -1, "Carol": 5}}]
    cc += [{"a": rand_counter(), "b": rand_counter()} for _ in range(200)]

    def counter_of(d: dict[str, int]) -> Counter:
        cnt: Counter = Counter()
        for k, v in d.items():
            cnt[k] = v
        return cnt

    table(out, "counter_add", "Counter + Counter", cc, lambda i: counter_of(i["a"]) + counter_of(i["b"]),
          "dicts keep insertion order; the result drops non-positive counts")
    table(out, "counter_sub", "Counter - Counter", cc, lambda i: counter_of(i["a"]) - counter_of(i["b"]))
    table(out, "counter_pos", "+Counter", cc, lambda i: +counter_of(i["a"]))
    table(out, "counter_neg", "-Counter", cc, lambda i: -counter_of(i["a"]))
    table(out, "counter_eq", "Counter == Counter", cc + [{"a": d["a"], "b": dict(d["a"])} for d in cc[:40]]
          + [{"a": {"x": 0}, "b": {}}, {"a": {}, "b": {"y": 0}}, {"a": {"x": 1, "y": 0}, "b": {"y": 0, "x": 1}}],
          lambda i: counter_of(i["a"]) == counter_of(i["b"]), "zero counts equal missing keys")

    def upd(i: dict[str, Any]) -> dict[str, int]:
        cnt = counter_of(i["a"])
        cnt.update(counter_of(i["b"]))
        return cnt

    def sub_in_place(i: dict[str, Any]) -> dict[str, int]:
        cnt = counter_of(i["a"])
        cnt.subtract(counter_of(i["b"]))
        return cnt

    table(out, "counter_update", "Counter.update(Counter)", cc, upd, "keeps zero and negative counts")
    table(out, "counter_subtract", "Counter.subtract(Counter)", cc, sub_in_place)
    table(out, "counter_total", "Counter.total()", cc, lambda i: counter_of(i["a"]).total())

    incr = []
    for _ in range(120):
        ops = [[str(rng.choice(keys)), int(rng.integers(-3, 5))] for _ in range(int(rng.integers(0, 8)))]
        incr.append({"initial": rand_counter(), "ops": ops, "probe": str(rng.choice(keys + ["missing"]))})

    def incr_call(i: dict[str, Any]) -> dict[str, Any]:
        cnt = counter_of(i["initial"])
        for k, n in i["ops"]:
            cnt[k] += n
        got = cnt[i["probe"]]  # reading a missing key gives 0 and does not insert it
        return {"counter": cnt, "probe": got, "len": len(cnt)}

    table(out, "counter_increment", "c[k] += n; c[probe]", incr, incr_call)

    def elems_call(i: dict[str, Any]) -> dict[str, int]:
        return Counter(i["elements"])

    table(out, "counter_from_elements", "Counter(iterable)",
          [{"elements": [str(rng.choice(keys)) for _ in range(int(rng.integers(0, 10)))]} for _ in range(40)], elems_call)

    # ---- textwrap
    wcases = []
    texts = HAND_TEXTS + [random_text(rng) for _ in range(500)]
    for t in texts:
        for w in (80, 40, 20, 10, 5, 2, 1, 70, 33):
            wcases.append({"text": t, "width": w, "options": {}})
    for _ in range(900):
        t = random_text(rng) if rng.integers(0, 3) else str(rng.choice(HAND_TEXTS))
        wcases.append({"text": t, "width": int(rng.choice([1, 2, 3, 4, 6, 8, 12, 17, 25, 40, 60, 80, 100])),
                       "options": dict(OPTION_VARIANTS[int(rng.integers(0, len(OPTION_VARIANTS)))])})
    wcases += [{"text": "hello world", "width": w, "options": {}} for w in (0, -1, -80)]
    wcases += [{"text": "hello world", "width": 5, "options": {"max_lines": 1, "placeholder": " [truncated]"}},
               {"text": "hello world", "width": 10, "options": {"initial_indent": "x" * 9}},
               {"text": "hello world and more", "width": 4, "options": {"initial_indent": "xxxx", "subsequent_indent": "yyyyyy"}},
               {"text": "a b c", "width": 3, "options": {"initial_indent": "abc", "subsequent_indent": "abcd", "break_long_words": False}}]
    table(out, "textwrap_wrap", "textwrap.TextWrapper(width, **options).wrap(text)", wcases, wrap_call,
          "options holds only the keyword arguments that differ from the defaults of TextWrapper")
    fill_cases = [{"text": t} for t in texts]
    table(out, "textwrap_fill_80", "textwrap.fill(text, width=80)", fill_cases, lambda i: textwrap.fill(i["text"], width=80))

    # ---- errors
    ecases = []
    for cls in ("PoolToolError", "ConfigError", "StrokeError", "SimulateError"):
        for msg in ERROR_MESSAGES:
            for tty in (False, True):
                ecases.append({"cls": cls, "message": msg, "tty": tty})
    for _ in range(200):
        ecases.append({"cls": str(rng.choice(["PoolToolError", "ConfigError", "StrokeError", "SimulateError"])),
                       "message": random_text(rng), "tty": bool(rng.integers(0, 2))})
    table(out, "error_str", "str(PoolToolError subclass(message))", ecases, error_str,
          "tty=true runs with sys.stdout.isatty() == True (the error type is wrapped in the red escape codes)")

    # ---- human_readable_file_size
    hcases = [{"nbytes": v} for v in (
        0, 0.0, -0.0, 1, 100, 1023, 1024, 1025, 1536, 1024**2, 1024**2 * 1.5, 1024**3, 1024**4, 1024**5, 1024**6, 1024**7,
        1023.995, 1023.994, 1048575, 1048575.9, 0.001, 0.5, 0.004, 0.005, 0.006, 1e-300, -1, -1024, -1536.25,
        float("nan"), float("inf"), float("-inf"), 1e300, 12345678901234567890, 100.0, 10.0, 1.0, 99.995, 0.995)]
    for _ in range(300):
        hcases.append({"nbytes": float(10.0 ** rng.uniform(-1, 17))})
    for _ in range(60):
        hcases.append({"nbytes": int(10.0 ** rng.uniform(0, 17))})
    table(out, "human_readable_file_size", "pooltool.utils.human_readable_file_size", hcases,
          lambda i: utils.human_readable_file_size(i["nbytes"]))

    # ---- timedelta
    import datetime

    secs = [0, 1, 59, 60, 61, 3599, 3600, 3661, 86399, 86400, 86401, 90061, 1e6, -1, -59, -3600, -3661, -86400, -90061,
            0.5, 0.25, 1.5, 59.999999, 0.0000005, 0.0000015, 0.0000025, 1e-7, 3.0000004, 3.0000005, 3.0000006, -0.5,
            -0.0000005, -1.0000015, 1234567.891011, 10**9 - 0.5]
    secs += [float(10.0 ** rng.uniform(-6, 8)) * (1 if rng.integers(0, 2) else -1) for _ in range(300)]
    secs += [int(rng.integers(-10**7, 10**7)) for _ in range(100)]
    tcases = [{"seconds": s} for s in secs]
    timer = utils.Timer()
    table(out, "timedelta_str", "str(datetime.timedelta(seconds=x))", tcases,
          lambda i: str(datetime.timedelta(seconds=i["seconds"])))
    table(out, "timedelta_micros", "timedelta(seconds=x) as total microseconds", tcases,
          lambda i: (lambda d: (d.days * 86400 + d.seconds) * 1_000_000 + d.microseconds)(datetime.timedelta(seconds=i["seconds"])))
    table(out, "timer_format_time", "Timer.format_time(timedelta(seconds=x))", tcases,
          lambda i: timer.format_time(datetime.timedelta(seconds=i["seconds"])))

    # ---- TimeCode.__exit__
    def timecode_call(i: dict[str, Any]) -> str:
        console, buf = captured_console(300)
        fake = SimpleNamespace(time=lambda: i["seconds"])
        real_time = utils.time
        utils.time = SimpleNamespace(time=lambda: 0.0)
        try:
            t = utils.TimeCode(quiet=False, message=i["message"])
            t._console = console
            t.__enter__()
            utils.time = fake
            t.__exit__(ValueError if i["error"] else None, None, None)
        finally:
            utils.time = real_time
        return buf.getvalue()

    tc = []
    for s in (0, 0.5, 1, 61.25, 3661.000001, 86400 * 2 + 5.5, 0.0000015, 100000.123456):
        for msg in (None, "Operation completed in", ""):
            for err in (False, True):
                tc.append({"seconds": s, "message": msg, "error": err})
    table(out, "timecode_message", "TimeCode(quiet=False, message).__exit__ (rich output, no colour)", tc, timecode_call)

    # ---- Run.info / Run.table
    def info_call(i: dict[str, Any]) -> str:
        console, buf = captured_console(i["width"])
        run = utils.Run()
        run.console = console
        run.info(i["message"], i["style"])
        return buf.getvalue()

    table(out, "run_info", "Run.info(message, style) (rich output, no colour)",
          [{"message": m, "style": s, "width": w} for m in ("hello", "", "Using config in /home/x/.config/pooltool", "a" * 100, "two  spaces and\ttab")
           for s in ("cyan", "red") for w in (200, 80)], info_call)

    def table_call(i: dict[str, Any]) -> str:
        console, buf = captured_console(120)
        run = utils.Run()
        run.console = console
        data = {k: v for k, v in i["data"]}
        run.table(data, i["title"], i["border_style"])
        return buf.getvalue()

    tdata = [
        [["a", "b"]],
        [],
        [["Config file", "/home/user/.config/pooltool/general.yaml"], ["Version", "0.6.0"]],
        [["count", 1234567], ["negative", -9876543], ["zero", 0], ["small", 12], ["float", 0.1], ["big float", 1e22], ["flag", True]],
        [["key with spaces", "value"], ["k", "v " * 60]],
        [["long", "x" * 200], ["after", "ok"]],
        [["k" * 30, "short"], ["k", "v"]],
        [["multi", "line one\nline two"], ["tab", "a\tb"]],
        [["unicode", "äöü café — done"], ["über", 5]],
        [["words", "the quick brown fox jumps over the lazy dog " * 4]],
        [["exact", "y" * 70], ["exact2", "z" * 69], ["exact3", "w" * 71]],
    ]
    tr = []
    for d in tdata:
        for title in ("Info", "A much longer title for the panel"):
            tr.append({"data": d, "title": title, "border_style": "cyan"})
    table(out, "run_table", "Run.table(data, title, border_style) (rich output, no colour)", tr, table_call,
          "values are str(value) except ints, which use the thousands separator; rich markup in strings is NOT covered")

    # ---- misc worked examples of port/inventory/objects.md
    import pooltool.error as pe
    msg = "hello  world " + "hello world " * 3 + "x-y"
    c.write_json(out / SUB / "misc.json", {
        "config_error_example": {"message": msg, "str": error_str({"cls": "ConfigError", "message": msg, "tty": False})},
        "human_readable": {str(v): utils.human_readable_file_size(v) for v in (0, 100, 1024, 1536)},
        "error_types": {n: getattr(pe, n).error_type for n in ("PoolToolError", "ConfigError", "StrokeError", "SimulateError")},
    })
    c.say("c01 done")


if __name__ == "__main__":
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out.resolve())
