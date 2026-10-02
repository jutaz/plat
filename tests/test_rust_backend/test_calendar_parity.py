# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: calendar tools against Rust (mirrors 013 + handle/guid surface).

`julian` (juliandate/calendardate round-trips incl. the upstream
second-preservation sweep, datetimes cross as components),
`handle` (HandleGenerator/UnderlayKeyGenerator op scripts plus the
document-free `safe_handle` branch; the `doc` branch needs an
entity database and is out of scope), `guid` (shape only: values are
OS-random by design, so both sides assert the AutoCAD pattern — the
only specified property). Float ops keep oracle order; `round()` to
int seconds is banker's like CPython. Python is the oracle,
exceptions by name.
"""

from __future__ import annotations

import random
import re
from datetime import datetime, timedelta

from ezdxf.tools import guid
from ezdxf.tools.handle import HandleGenerator, UnderlayKeyGenerator, safe_handle
from ezdxf.tools.juliandate import calendardate, juliandate

from ._bridge import assert_parity, run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# --- julian ---
DATES = [
    [1582, 10, 15, 0, 0, 0],
    [1990, 1, 1, 0, 0, 0],
    [2000, 1, 1, 0, 0, 0],
    [2011, 3, 21, 18, 0, 0],
    [1999, 12, 31, 21, 58, 35],
    [2020, 1, 1, 0, 0, 1],
    [2030, 2, 28, 6, 15, 7],
    [1999, 12, 31, 23, 59, 59],
    [2000, 2, 29, 12, 0, 0],
    [2020, 6, 1, 0, 0, 0],
    [2020, 6, 1, 23, 59, 59],
    [2021, 12, 31, 12, 30, 30],
]
for d in DATES:
    case("julian", "to_jd", d)
case("julian", "to_jd", [2020, 13, 1, 0, 0, 0])
case("julian", "to_jd", [2020, 1, 0, 0, 0, 0])
for jd in (2299161.0, 2447893.0, 2451545.0, 2455642.75, 2451544.91568288,
           2451544.91568287, 2451545.0 + 0.99999999, 2460000.5, 2400000.123456):
    case("julian", "to_cal", jd)
start = datetime(2020, 6, 1, 0, 0, 0)
for i in range(0, 200000, 211):
    d = start + timedelta(seconds=i)
    case("julian", "roundtrip", [d.year, d.month, d.day, d.hour, d.minute, d.second])

# --- handle (op scripts over a fresh generator) ---
case("handle", "1", False, ["next", "next", "next", "str"])
case("handle", "A0", False, ["next", "next", "str"])
case("handle", "0", False, ["next", "str"])
case("handle", "ff", False, ["next", "str"])
case("handle", "1", True, ["next", "next", "str"])
case("handle", "zz", False, ["next"])
case("handle", "", False, ["next"])
case("handle", "1", False, ["str"])
# 018: reset / copy / independent copies / invalid ints
case("handle", "200", False, [["reset", "300"], "str"])
case("handle", "200", False, ["next", ["reset", "0"], "str"])
case("handle", "200", False, [["reset", "xyz"], "str"])
case("handle", "XXXX", False, ["str"])
case("handle", "1", False, ["copy", "next", "other_next", "other_next", "str", "other_str"])
case("handle", "1", False, ["copy", "other_next", "str", "other_str"])
case("handle", "5", True, ["next", ["reset", "7"], "str", "copy", "other_str"])
case("handle", "5", True, ["copy", "other_str"])
for h in (None, "1A", "1a", "zz", "", "0", 123, "FFFFFF"):
    case("handle", "safe", h)


def _dt(c):
    return datetime(*c)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "julian":
            op = a[0]
            if op == "to_jd":
                return juliandate(_dt(a[1]))
            if op == "to_cal":
                d = calendardate(a[1])
                return [d.year, d.month, d.day, d.hour, d.minute, d.second]
            if op == "roundtrip":
                d = _dt(a[1])
                back = calendardate(juliandate(d))
                return [back.year, back.month, back.day, back.hour, back.minute, back.second]
        if fn == "handle":
            if a[0] == "safe":
                return safe_handle(a[1])
            gen = (UnderlayKeyGenerator if a[1] else HandleGenerator)(a[0])
            out = []
            other = None
            for op in a[2]:
                if isinstance(op, list):
                    gen.reset(op[1])
                elif op == "next":
                    out.append(gen.next())
                elif op == "str":
                    out.append(str(gen))
                elif op == "copy":
                    other = gen.copy()
                    out.append(None)
                elif op == "other_next":
                    out.append(other.next())
                elif op == "other_str":
                    out.append(str(other))
            return out
    except (ValueError, TypeError, IndexError, KeyError, AssertionError) as e:
        return {"error": type(e).__name__}
    raise AssertionError((fn, a))


HEX4 = "[0-9A-F]{4}"
HEX8 = "[0-9A-F]{8}"
HEX12 = "[0-9A-F]{12}"
AUTOCAD_PATTERN = f"{{{HEX8}-{HEX4}-{HEX4}-{HEX4}-{HEX12}}}"


def test_guid_shape_both_sides(tmp_path):
    actual = run_rust_runner(
        [{"id": "g0", "fn": "guid", "args": []}], tmp_path, "dxf-tools", "tools_runner")
    assert re.fullmatch(AUTOCAD_PATTERN, guid()) is not None
    assert re.fullmatch(AUTOCAD_PATTERN, actual["g0"]) is not None


def test_calendar_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
