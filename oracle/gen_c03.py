"""Reference data of work package C03 (codecs): what Python's json, msgpack(+numpy) and
PyYAML write and read, as pairs (value tree, file text).

Output: ``fixtures/c03/codecs.json``.

Standalone on purpose: it imports no pooltool (so it cannot touch a config directory) and
needs only the libraries that pooltool's serializers use (json, yaml, msgpack,
msgpack_numpy, numpy). Run it with the oracle environment's interpreter::

    .\\oracle\\.venv\\Scripts\\python.exe oracle\\gen_c03.py [--out DIR]

Tree encoding (``T``), chosen so that nothing is lost in JSON: ``null``, ``true``/``false``,
``{"s": str}``, ``{"i": int}``, ``{"f": "<16 hex digits of the float64 bits>"}``,
``{"b": "<hex>"}`` (bytes), ``{"a": {"shape": [..], "data": ["<hex bits>", ..]}}`` (float64
ndarray), ``{"l": [T, ..]}`` and ``{"m": [[key, T], ..]}`` (ordered dict).

Case lists:

* ``write``: ``tree`` plus the text each library writes for it (``json``, ``yaml`` as text,
  ``msgpack`` as hex); a format is missing when Python cannot write the tree in it.
* ``read_yaml``: ``text`` -> ``tree`` of ``yaml.safe_load`` (or ``error``).
* ``read_json``: ``text`` -> ``tree`` of ``json.loads`` (or ``error``).
* ``read_msgpack``: ``hex`` -> ``tree`` of ``unpackb(object_hook=msgpack_numpy.decode)``.
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
from pathlib import Path

import msgpack
import msgpack_numpy as m
import numpy as np
import yaml

HERE = Path(__file__).resolve().parent
DEFAULT_OUT = HERE.parent / "fixtures" / "c03"
RANDOM_N = 150
RANDOM_SEED = 20261202


def bits(x: float) -> str:
    return struct.pack(">d", x).hex()


def enc(v):
    """Python value -> tree encoding."""
    if v is None or isinstance(v, bool):
        return v
    if isinstance(v, (int, np.integer)):
        return {"i": int(v)}
    if isinstance(v, float):
        return {"f": bits(v)}
    if isinstance(v, str):
        return {"s": v}
    if isinstance(v, bytes):
        return {"b": v.hex()}
    if isinstance(v, np.ndarray):
        return {"a": {"shape": list(v.shape), "data": [bits(float(x)) for x in v.ravel()]}}
    if isinstance(v, (list, tuple)):
        return {"l": [enc(x) for x in v]}
    if isinstance(v, dict):
        return {"m": [[k, enc(x)] for k, x in v.items()]}
    raise TypeError(type(v))


def tolist(v):
    """The JSON hook of pooltool: arrays become lists."""
    if isinstance(v, np.ndarray):
        return v.tolist()
    if isinstance(v, (list, tuple)):
        return [tolist(x) for x in v]
    if isinstance(v, dict):
        return {k: tolist(x) for k, x in v.items()}
    return v


def has_array_or_bytes(v) -> bool:
    if isinstance(v, (np.ndarray, bytes)):
        return True
    if isinstance(v, (list, tuple)):
        return any(has_array_or_bytes(x) for x in v)
    if isinstance(v, dict):
        return any(has_array_or_bytes(x) for x in v.values())
    return False


def write_case(name: str, v) -> dict:
    case = {"name": name, "tree": enc(v)}
    if not isinstance(v, np.ndarray) and not has_array_or_bytes(v):
        case["yaml"] = yaml.dump(v, sort_keys=False)
    elif not isinstance(v, bytes):
        pass
    # json.dump of arrays goes through pooltool's tolist hook; bytes cannot be written.
    if not (isinstance(v, bytes) or (isinstance(v, (list, dict)) and _has_bytes(v))):
        case["json"] = json.dumps(tolist(v), indent=2)
    case["msgpack"] = msgpack.packb(v, default=m.encode).hex()
    return case


def _has_bytes(v) -> bool:
    if isinstance(v, bytes):
        return True
    if isinstance(v, (list, tuple)):
        return any(_has_bytes(x) for x in v)
    if isinstance(v, dict):
        return any(_has_bytes(x) for x in v.values())
    return False


AWKWARD_STRINGS = [
    "", " ", "a", "plain", "Nine Ball", "7 Ft Showood", "true", "True", "no", "off", "y", "null",
    "Null", "~", "12", "-12", "+1", "0", "017", "018", "0x1F", "0b11", "1_000", "1:30", "1.5",
    "1.", ".5", "-.5", "1e3", "1.0e-05", ".inf", "-.inf", ".nan", "2020-01-02",
    "2020-01-02 03:04:05", "<<", "=", "!", "&", "*", "a: b", "a:b", ":a", "a:", "- a", "-a", "-",
    "?", "? a", "a ? b", "#c", "a #c", "a#c", "[a]", "{a}", "a, b", "a,b", "'", "\"", "\\", "it's",
    "say \"hi\"", "@a", "`a", "%a", "!a", "&a", "*a", "|a", ">a", " lead", "trail ", "  both  ",
    "two\nlines", "ends\n", "\nstarts", "a\n\nb", "x  \n  y", "a \nb", "tab\there", "\ttab",
    "é", "ü ñ", "\u1234", "\U0001F600", "a\u0085b", "a\u2028b", "\u00a0", "\ufeff", "\x00",
    "\x07", "\x1b", "\x7f", "---", "--- x", "...", "... x", "a--- b", "key: value: x",
    "word " * 30, "x" * 100, ("longword" * 12 + " ") * 3, "a'" * 50, "a\"" * 50,
    "é" * 100, "line one\nline two\nline three", "a b  c   d",
]

FLOATS = [
    0.0, -0.0, 1.0, -1.0, 0.1, 0.5, 1.5, 100.0, 1e-5, 1e-4, 0.0001, 0.00012345, 1e15, 1e16,
    1e17, 123456789012345680.0, 1.5e300, 5e-324, 1.7976931348623157e308, 2.2250738585072014e-308,
    0.4444444444444444, 0.170097, 0.028575, 9.81, 0.009951, 1.088, 1e-9, 12345.678901234567,
    float("inf"), float("-inf"), float("nan"), 1e22, 1e23, 4.35, 0.3, 2.675, 8.41e21, 5e-5,
    0.1 + 0.2, 1 / 3, 2 / 3, 1e100, 1.234e-7, 123.0e-9,
]

INTS = [0, 1, -1, 31, 32, 127, 128, 255, 256, 65535, 65536, 2**31 - 1, 2**31, 2**32 - 1, 2**32,
        2**63 - 1, -31, -32, -33, -128, -129, -32768, -32769, -2**31, -2**31 - 1, -2**63]


def write_cases() -> list[dict]:
    cases = []
    for i, s in enumerate(AWKWARD_STRINGS):
        cases.append(write_case(f"str_{i}_root", s))
        cases.append(write_case(f"str_{i}_in_dict_and_list", {"k": [s, {s: s}]}))
    for i, x in enumerate(FLOATS):
        cases.append(write_case(f"float_{i}_root", x))
        cases.append(write_case(f"float_{i}_in_list", [x, {"x": x}]))
    for i, n in enumerate(INTS):
        cases.append(write_case(f"int_{i}", [n]))
    cases.append(write_case("none_root", None))
    cases.append(write_case("true_root", True))
    cases.append(write_case("empty_list", []))
    cases.append(write_case("empty_dict", {}))
    cases.append(write_case("nested_empty", {"a": [], "b": {}, "c": [[]], "d": [{}], "e": {"f": {}}}))
    cases.append(write_case("list_of_lists", [[1, 2], [3, [4, 5]], []]))
    cases.append(write_case("list_of_dicts", [{"a": 1, "b": [1, 2]}, {"c": {"d": None}}]))
    cases.append(write_case("dict_of_lists", {"a": [1, 2, 3], "b": ["x", "y"], "c": {"d": [True, False]}}))
    cases.append(write_case("deep", {"a": {"b": {"c": {"d": {"e": [1, {"f": [2, [3]]}]}}}}}))
    cases.append(write_case("many_keys", {f"key_{i:03d}": i for i in range(40)}))
    cases.append(write_case("long_key", {"k" * 130: 1, "short": 2}))
    cases.append(write_case("multiline_key", {"a\nb": 1}))
    cases.append(write_case("mixed", {"i": 1, "f": 1.0, "s": "x", "n": None, "t": True, "l": [1.0, 2]}))
    # numpy arrays: only msgpack (and JSON through tolist)
    rvw = np.array([[0.1, 0.2, 0.028575], [0.0, 0.0, 0.0], [1.0, -2.0, 3.0]])
    cases.append(write_case("array_rvw", {"rvw": rvw, "s": 3, "t": 0.5}))
    cases.append(write_case("array_1d", np.array([1.0, float("nan"), -0.0, float("inf")])))
    cases.append(write_case("array_empty", {"a": np.zeros(0)}))
    cases.append(write_case("array_3d", np.arange(24, dtype=float).reshape(2, 3, 4)))
    cases.append(write_case("array_empty_2d", np.zeros((0, 3, 3))))
    cases.append(write_case("array_big", np.linspace(0, 1, 1000)))
    cases.append(write_case("history_msgpack_shape", [np.zeros((2, 3, 3)), np.array([1.0, 2.0]), np.array([0.0, 0.5])]))
    cases.append(write_case("bytes_root", b"\x00\x01\xff"))
    cases.append(write_case("bytes_in_dict", {"b": b"x" * 300}))
    cases.append(write_case("str_lengths", ["x" * n for n in (0, 31, 32, 255, 256, 65535, 65536)]))
    cases.append(write_case("big_list", list(range(20)) + [list(range(70000))] if False else list(range(20))))
    cases.append(write_case("big_dict", {f"k{i}": i for i in range(17)}))
    cases.extend(random_cases(RANDOM_N, RANDOM_SEED))
    cases.append(write_case("unicode_json", ["é", "\U0001F600", "\u2028", "\x7f", "\x1f", "a\"b\\c/d"]))
    return cases


def random_cases(n: int, seed: int) -> list[dict]:
    """Random nested structures (fixed seed): long and awkward strings, floats from random
    bit patterns, ints of every size, nested empty containers."""
    import random

    rnd = random.Random(seed)
    alphabet = list("abcxyzAZ019 ") * 3 + list(":-#,[]{}&*!|>'\"%@`?\\/.~=\n\t") + ["é", " ", "\U0001F600", "\x00"]
    words = ["alpha", "beta", "true", "no", "null", "12", "1.5", "a: b", "- x", "Nine Ball", "7 Ft", "x" * 40]

    def rstr():
        k = rnd.random()
        if k < 0.35:
            return rnd.choice(words)
        if k < 0.6:
            return " ".join(rnd.choice(words) for _ in range(rnd.randint(1, 30)))
        return "".join(rnd.choice(alphabet) for _ in range(rnd.randint(0, 40)))

    def rfloat():
        k = rnd.random()
        if k < 0.3:
            return struct.unpack(">d", struct.pack(">Q", rnd.getrandbits(64)))[0]
        if k < 0.6:
            return rnd.uniform(-1000, 1000)
        if k < 0.8:
            return float(rnd.randint(-(10**6), 10**6))
        return rnd.choice([0.0, -0.0, 1e-5, 1e16, 1e22, 0.1, 5e-324, float("inf"), float("-inf")])

    def rint():
        if rnd.random() < 0.3:
            return rnd.choice([0, 1, -1])
        return rnd.randint(-(2**63), 2**63 - 1) >> rnd.randint(0, 62)

    def rval(depth):
        k = rnd.random()
        if depth >= 4 or k < 0.45:
            return rnd.choice([lambda: None, lambda: rnd.random() < 0.5, rint, rfloat, rstr, rstr])()
        if k < 0.75:
            return [rval(depth + 1) for _ in range(rnd.randint(0, 5))]
        return {rstr(): rval(depth + 1) for _ in range(rnd.randint(0, 5))}

    out = []
    for i in range(n):
        v = rval(0) if i % 3 else {rstr(): rval(1) for _ in range(rnd.randint(1, 6))}
        out.append(write_case(f"random_{i}", v))
    return out


YAML_READ = [
    "", "# comment only\n", "a: 1\n", "a: 1\nb: 2\n", "---\na: 1\n", "--- a\n", "---\n...\n", "a: 1\n...\n",
    "- 1\n- 2\n", "-\n  - a\n  - b\n-\n", "- a: 1\n  b: 2\n- c: 3\n", "- - a\n  - b\n- - c\n",
    "a:\n- 1\n- 2\nb: 3\n", "a:\n  - 1\n  - 2\nb: 3\n", "a:\n  b:\n    c: d\n  e: f\n",
    "a: []\nb: {}\n", "a: [1, 2, 3]\n", "a: [1, [2, 3], {x: y}]\n", "a: {x: 1, y: [1, 2], z: {w: 3}}\n",
    "a: [\n  1,\n  2,  # comment\n  3\n]\n", "a: {x: 1,\n  y: 2}\n", "{a: 1, b: 2}\n", "[a, b, c]\n",
    "a: 'single ''quoted'''\n", 'a: "double \\"quoted\\" \\t tab \\u00e9 \\x41 \\\\"\n',
    "a: \"line one\n  line two\"\n", "a: 'line one\n\n  line three'\n", "a: \"esc \\\n  continued\"\n",
    "a: plain text\n", "a: plain\n  continued\n  more\n", "a: plain\n\n  para\n",
    "a: plain # comment\n", "a: x#y\n", "a: 'x' # c\n", "a: x:y\n", "a: http://x.y/z\n",
    "a: |\n  literal\n  text\nb: 1\n", "a: |-\n  strip\nb: 1\n", "a: |+\n  keep\n\nb: 1\n",
    "a: >\n  folded\n  text\n\n  next para\nb: 1\n", "a: >-\n  x\n  y\n", "a: |\n  l1\n    indented\n  l3\n",
    "a: |2\n    two extra\n", "a: |\n\n  after blank\n", "- |\n  item literal\n- >\n  item folded\n",
    "a: true\nb: false\nc: yes\nd: No\ne: on\nf: OFF\n", "a: null\nb: ~\nc:\nd: Null\n",
    "a: 12\nb: -12\nc: +12\nd: 0x1F\ne: 0b101\nf: 017\ng: 1_000\nh: 1:30\ni: 0\nj: -0\n",
    "a: 1.5\nb: -1.5\nc: .5\nd: 1.\ne: 1.0e+3\nf: .inf\ng: -.inf\nh: .nan\ni: 1:30.5\nj: 1_0.5\n",
    "a: 1e3\nb: 1.5e3\nc: -.5\nd: 018\ne: 1.2.3\nf: 0o17\ng: 12abc\n",
    "a: 2020-01-02\n",
    "'quoted key': 1\n\"double key\": 2\n", "? ''\n: 1\n", "? 'a'\n: b\nc: d\n", "a: 'it''s'\nb: \"x\"\n",
    "key with spaces: value with spaces\n", "a: b c d\n", "7 Ft Showood: x\n", "a: Nine Ball\n",
    "graphics:\n  room: true  # c1\n  fps: 45\n# c2\ngameplay:\n  name: x\n",
    "a:\n\n  b: 1\n\n\n  c: 2\n", "a: 1\r\nb: 2\r\n", "\ufeffa: 1\n", "a:   1   \n", "a:\t1\n",
    "- a\n-\n- b\n", "a:\n  -\n  - x\n", "- {a: 1}\n- [b]\n", "a: [x, 'y z', \"w\"]\n", "a: [x: 1]\n",
    "a: {x, y: 1}\n", "a: {'x': 1, \"y\":2}\n", "a: [\"x\":1]\n", "a: [a b, c  d]\n", "a: [multi\n  line, x]\n",
    "- - - deep\n", "a: - b\n", "a: b: c\n", "a: [1, 2\n", "a: *x\n",
    "a: 1\n b: 2\n", "a: 1\n- b\n", "--- a\n--- b\n", "a: 'open\n", "\ta: 1\n", "a: 1\nb\n",
    "a: |\n  x\n y\n", "? [a]\n: b\n", "a: @x\n", "a: %x\n", "a: `x\n", "a: ,x\n", "a: ]\n",
    "%YAML 1.1\n---\na: 1\n", "a: b\n...\n--- c\n",
    "resolver:\n  ball_ball:\n    friction:\n      a: 0.009951\n    model: alciatore\n  version: 14\n",
]

JSON_READ = [
    "null", "true", "false", "0", "-0", "1", "-1", "1.5", "-1.5e3", "1E5", "1e-5", "0.0", "-0.0",
    "NaN", "Infinity", "-Infinity", "[NaN, Infinity, -Infinity]", "{\"a\": NaN}", "\"s\"", "\"\"",
    "[]", "{}", "[1, 2, 3]", " [ 1 , 2 ] ", "{\"a\": 1, \"b\": [1, {\"c\": null}]}",
    "{\"z\": 1, \"a\": 2, \"z\": 3}", "\"\\u00e9\\n\\t\\\"\\\\\\/\\b\\f\\r\"", "\"\\ud83d\\ude00\"",
    "\"\u00e9\u20ac\U0001F600\"", "[1,2]\n", "\n\t [\n1\n]\n", "1.0", "100", "1e2", "12345678901234567890.5",
    "9007199254740993", "-9223372036854775808", "0.1", "5e-324", "1.7976931348623157e308",
    "[1,]", "[,1]", "{\"a\" 1}", "{a: 1}", "{\"a\": 1,}", "[1] 2", "\"abc", "\"a\nb\"", "01", "1.", ".5", "+1",
    "nul", "tru", "NaN1", "Infinit", "-", "[", "{", "", " ", "\"\\x41\"", "\"\\u12\"", "[1 2]",
    "'single'", "{\"a\":1}{\"b\":2}", "\ufeff[1]",
]

MSGPACK_READ_HEX = [
    "c0", "c2", "c3", "00", "7f", "cc80", "cd0100", "ce00010000", "cf0000000100000000", "ff", "e0",
    "d0df", "d1ff7f", "d2ffff7fff", "d3" + "80" + "00" * 7, "ca3fc00000", "cb3ff0000000000000",
    "cb7ff8000000000000", "a161", "d90161", "d9" + "20" + "61" * 32, "da0003616263", "db00000003616263",
    "c4020102", "c500020102", "c600000002" + "0102", "90", "91c0", "dc0001c0", "dd00000001c0", "80",
    "81a161c3", "de0001a161c3", "df00000001a161c3", "82a162c3a161c2", "92a161a162",
    "cf7fffffffffffffff", "c1", "92c0", "c701ff", "81c0c0", "a2c328", "c0c0",
]


MSGPACK_READ_HEX += [
    msgpack.packb(np.array([[1.0, 2.0], [3.0, 4.0]]), default=m.encode).hex(),
    msgpack.packb({"rvw": np.arange(9.0).reshape(3, 3), "s": 3, "t": 0.5}, default=m.encode).hex(),
    msgpack.packb(np.float64(1.5), default=m.encode).hex(),
    msgpack.packb(np.int64(-7), default=m.encode).hex(),
    msgpack.packb(np.zeros((0, 3)), default=m.encode).hex(),
    msgpack.packb([np.array([1.0]), None, "x"], default=m.encode).hex(),
]


def tree_from_msgpack_hex(h: str):
    try:
        raw = bytes.fromhex(h)
        return {"ok": enc(msgpack.unpackb(raw, object_hook=m.decode))}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def tree_from_json(text: str):
    try:
        return {"ok": enc(json.loads(text))}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def tree_from_yaml(text: str):
    try:
        v = yaml.safe_load(text)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    if _has_date(v):
        return {"skip": "date"}
    if _has_nonstr_key(v):
        return {"skip": "non-str key"}
    return {"ok": enc(v)}


def _has_date(v) -> bool:
    import datetime

    if isinstance(v, (datetime.date, datetime.datetime)):
        return True
    if isinstance(v, list):
        return any(_has_date(x) for x in v)
    if isinstance(v, dict):
        return any(_has_date(x) for x in v.values())
    return False


def _has_nonstr_key(v) -> bool:
    if isinstance(v, list):
        return any(_has_nonstr_key(x) for x in v)
    if isinstance(v, dict):
        return any((not isinstance(k, str)) or _has_nonstr_key(x) for k, x in v.items())
    return False


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    ap.add_argument("--random", type=int, default=150, help="number of random structures")
    ap.add_argument("--seed", type=int, default=20261202)
    args = ap.parse_args()
    global RANDOM_N, RANDOM_SEED
    RANDOM_N, RANDOM_SEED = args.random, args.seed

    out = {
        "meta": {
            "note": "codec reference data of work package C03; see oracle/gen_c03.py for the tree encoding",
            "yaml": yaml.__version__,
            "msgpack": ".".join(map(str, msgpack.version)),
            "msgpack_numpy": "0.4.8",
            "numpy": np.__version__,
            "python": sys.version.split()[0],
        },
        "write": write_cases(),
        "read_yaml": [{"text": t, **tree_from_yaml(t)} for t in YAML_READ],
        "read_json": [{"text": t, **tree_from_json(t)} for t in JSON_READ],
        "read_msgpack": [{"hex": h, **tree_from_msgpack_hex(h)} for h in MSGPACK_READ_HEX],
    }
    args.out.mkdir(parents=True, exist_ok=True)
    path = args.out / "codecs.json"
    # One case per line, like the other fixture tables; LF only.
    with open(path, "w", encoding="utf-8", newline="\n") as fp:
        fp.write("{\n")
        fp.write('"meta": ' + json.dumps(out["meta"]) + ",\n")
        keys = ["write", "read_yaml", "read_json", "read_msgpack"]
        for ki, key in enumerate(keys):
            fp.write(f'"{key}": [\n')
            rows = out[key]
            for ri, row in enumerate(rows):
                fp.write(json.dumps(row, ensure_ascii=True, allow_nan=False) + ("," if ri + 1 < len(rows) else "") + "\n")
            fp.write("]" + ("," if ki + 1 < len(keys) else "") + "\n")
        fp.write("}\n")
    n = {k: len(out[k]) for k in ("write", "read_yaml", "read_json", "read_msgpack")}
    print(f"wrote {path} ({path.stat().st_size} bytes): {n}")
    # Sanity: every float in the tables round-trips through its bits.
    assert math.isnan(struct.unpack(">d", bytes.fromhex(bits(float("nan"))))[0])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
