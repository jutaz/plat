# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: hatch patterns + index helpers against Rust (mirrors 503/512).

`pattern` (full ISO table load at both scalings, scale_pattern incl.
rotated offsets through the atan2-path `rotate_deg`, .pat parsing,
is_solid/round_angle_15_deg, PatternAnalyser queries) and `index`
(Index.index/slicing incl. error paths). Dicts compare sorted by key;
floats are exact (decimal rounding via format/parse, banker's int
rounding replicated). 506 (`version`) is behavior-free consts and has
no parity surface; `comments` needs the tag layer and stays queued.
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.tools import pattern
from ezdxf.tools.indexing import Index
from ezdxf.tools.pattern import PatternAnalyser

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


ANSI31 = pattern.load()["ANSI31"]
case("pattern", "load", 1, None)
case("pattern", "load", 0, None)
case("pattern", "load", 1, 2.0)
case("pattern", "load", 1, 1.0)
case("pattern", "load", 2, None)
for factor, angle in ((2, 90), (2, 0), (0.5, -45), (1, 0), (3, 30), (2, 45)):
    case("pattern", "scale", ANSI31, factor, angle)
case("pattern", "scale", [], 2, 0)
TEST_PAT = """; comment line

*SOLID, Solid fill
45, 0,0, 0,.125
*ANSI33, ANSI Bronze
45, 0,0, 0,6.35
45, 4.490128053,0, 0,6.35, 3.175,-1.5875
"""
case("pattern", "parse", TEST_PAT)
case("pattern", "parse", "")
case("pattern", "parse", ";;; only comments\n; more\n")
case("pattern", "parse", "garbage line without comma\n45, 0,0\n")
case("pattern", "parse", "*LONELY\n")
case("pattern", "parse", "*A, desc\n45, 0\n")
for dashes in ([], [1.0], [0.0], [1.0, -0.5]):
    case("pattern", "is_solid", dashes)
for a in (0, 7.5, -7.5, 15, 22.5, 90, 179, 180, 181, 359, 372.5, -0.5):
    case("pattern", "round15", a)
for name in ("ANSI31", "DASH", "SOLID", "ISO02W100", "CLAY", "FLEXIBLE"):
    lines = pattern.ISO_PATTERN.get(name, [])
    for q in (["has_angle", 45], ["has_angle", 0], ["all_angles", 45],
              ["has_line", 45, True], ["has_line", 45, False],
              ["all_lines", 0, True], ["has_solid"], ["has_dashed"],
              ["all_solid"], ["all_dashed"]):
        case("pattern", "analyse", lines, q)
for q in (["has_angle", 0], ["all_angles", 0], ["has_solid"], ["all_solid"],
          ["has_dashed"], ["all_dashed"], ["has_line", 0, True]):
    case("pattern", "analyse", [], q)

# --- index ---
for length in (0, 1, 5, 100):
    for i in (0, 1, -1, -5, 2, 7, 100, -101, length, -length - 1):
        case("index", "index", length, i, None)
        case("index", "index", length, i, "IndexError")
rnd = random.Random(503)
for _ in range(40):
    length = rnd.choice([0, 1, 5, 20, 100])
    def pick():
        r = rnd.random()
        if r < 0.3:
            return None
        return rnd.randint(-length - 5, length + 5)
    case("index", "slicing", length, pick(), pick(), pick())
case("index", "slicing", 100, 10, 50, 0)
case("index", "slicing", 100, None, None, 0)


def _pat_lines(lines):
    return [[l[0], list(l[1]), list(l[2]), list(l[3])] for l in lines]


def _pat_dict(d):
    return sorted(
        [[name, [[l[0], list(l[1]), list(l[2]), list(l[3])] for l in lines]]
         for name, lines in d.items()],
        key=lambda e: e[0],
    )


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "pattern":
            return _pattern(a)
        if fn == "index":
            idx = Index(a[1])
            if a[0] == "index":
                err = IndexError if a[3] == "IndexError" else None
                return idx.index(a[2], error=err)
            s = slice(a[2], a[3], a[4])
            return list(idx.slicing(s))
    except (ValueError, TypeError, IndexError, KeyError) as e:
        return {"error": type(e).__name__}
    raise AssertionError((fn, a))


def _pattern(a):
    op = a[0]
    if op == "load":
        _, measurement, factor = a
        return _pat_dict(pattern.load(measurement, factor))
    if op == "scale":
        return _pat_lines(pattern.scale_pattern(
            [[l[0], tuple(l[1]), tuple(l[2]), l[3]] for l in a[1]], a[2], a[3]))
    if op == "parse":
        return _pat_dict(pattern.parse(a[1]))
    if op == "is_solid":
        return pattern.is_solid(a[1])
    if op == "round15":
        return pattern.round_angle_15_deg(a[1])
    if op == "analyse":
        an = PatternAnalyser(
            [[l[0], tuple(l[1]), tuple(l[2]), l[3]] for l in a[1]])
        q = a[2]
        if q[0] == "has_angle":
            return an.has_angle(q[1])
        if q[0] == "all_angles":
            return an.all_angles(q[1])
        if q[0] == "has_line":
            return an.has_line(q[1], q[2])
        if q[0] == "all_lines":
            return an.all_lines(q[1], q[2])
        if q[0] == "has_solid":
            return an.has_solid_line()
        if q[0] == "has_dashed":
            return an.has_dashed_line()
        if q[0] == "all_solid":
            return an.all_solid_lines()
        if q[0] == "all_dashed":
            return an.all_dashed_lines()
    raise AssertionError(a)


def test_pattern_index_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
