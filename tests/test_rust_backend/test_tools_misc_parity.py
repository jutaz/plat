# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: small pure tools against Rust (mirrors 500/501/502/504/525/542).

One `dxf-tools` crate behind a `tools_runner` bridge with a `fn` arm
per source module: `color` (RGB/RGBA conversions, raw-color codec,
transparency, ACI table, luminance), `units` (DrawingUnits,
PaperSpaceUnits, conversion_factor, unit_name/decode), `iters`
(take2/pairwise), `suppress` (suppress_zeros). All exact: int
bit-ops, f64 op order, stable sorts; decimal rounding via
format/parse (probed), int banker's rounding via the `py_round`
replica. Known scoped gaps, each documented: `pairwise(close=True)`
with an identical first/last object (identity check, emits the
closing pair iff the list has 2+ items); `int(s, 16)`-lenient hex
(whitespace/sign/underscores handled, other exotica not);
`float(s)`-lenient parsing in suppress_zeros (plain decimals only).
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf import colors as clr
from ezdxf.colors import RGB, RGBA, aci2rgb, int2rgb, luminance, rgb2int
from ezdxf.tools import pairwise, suppress_zeros, take2
from ezdxf.units import (
    DrawingUnits,
    PaperSpaceUnits,
    conversion_factor,
    decode,
    unit_name,
)

from ._bridge import run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# --- color ---
for v in (0xA0B0C0, 0, 0xFFFFFF, 0x010203):
    case("color", "int2rgb", v)
    case("color", "rgb2int", list(int2rgb(v)))
for i in (1, 7, 9, 255):
    case("color", "aci2rgb", i)
for bad in (0, 256, -1):
    case("color", "aci2rgb", bad)
for c in ([0, 0, 0], [255, 255, 255], [0, 0, 255], [10, 20, 30], [1, 2, 3]):
    case("color", "luminance", c)
for h in ("#aabbcc", "#aabbccdd", "aabbcc", "#AABBCC", "#ff0000", "#11223344"):
    case("color", "rgb_from_hex", h)
    case("color", "rgba_from_hex", h)
for h in ("", "#", "#1", "##aabbcc", "#gggggg"):
    case("color", "rgb_from_hex", h)
for f in ([1, 0.5, 0], [0, 0, 0], [1, 1, 1], [0.1, 0.2, 0.3], [2.0, -1.0, 0.5]):
    case("color", "rgb_from_floats", f)
    case("color", "rgba_from_floats", f + [0.25])
    case("color", "rgb_to_floats", [int(round(x * 255)) for x in f])
case("color", "to_hex", [170, 187, 204])
case("color", "to_hex_a", [170, 187, 204, 221])
for v in (-1056964608, -1073741824, -1023410164, -1039526882):
    case("color", "decode", v)
case("color", "decode", 0xC0000000)
case("color", "decode", 0xC4000000)
for tag in (["int", 0], ["int", 256], ["int", 12], ["int", 1], ["int", 257],
            ["int", -5], ["rgb", [10, 20, 30]], ["rgb", [0, 0, 0]]):
    case("color", "encode", tag)
for v in (0x02000000, 0x0200007F, 0x020000FF, 0, 127, 255, 0x02000019):
    case("color", "transparency2float", v)
for f in (1.0, 0.5, 0.0, 0.25, 0.1):
    case("color", "float2transparency", f)

# --- units ---
for base, unit in ((1, "m"), (2, "m"), (1, "ft"), (1, "in"), (1, "mm"), (2.5, "yd")):
    for other in ("m", "cm", "mm", "km", "ft", "in", "yd", "mi", "dm"):
        case("units", "factor", base, unit, other)
case("units", "factor", 1, "m", "parsec")
case("units", "factor", 1, "parsec", "m")
for args in ((1, "m", "mm", 1.0), (1, "m", "mm", 100.0), (1, "yd", "in", 1.0),
             (10, "cm", "mm", 1.0), (500, "cm", "mm", 100.0)):
    case("units", "from_msp", *args)
    case("units", "to_msp", *args)
for s, t in ((6, 4), (4, 6), (6, 5), (5, 4), (1, 6), (6, 1), (18, 6), (6, 19)):
    case("units", "conversion", s, t)
for bad in ((0, 6), (6, 0), (0, 0), (8, 6), (21, 6)):
    case("units", "conversion", *bad)
case("units", "conversion", 25, 6)
case("units", "conversion", -1, 6)
case("units", "conversion", 6, 25)
for e in (0, 1, 6, 10, 24, -1, 25, 18):
    case("units", "unit_name", e)
    case("units", "decode", e)
case("units", "decode", 30)
case("units", "decode", -30)

# --- iters (JSON values; close=True only where first != last by value) ---
rnd = random.Random(542)
LISTS = [[], [1], [1, 2], [1, 2, 3], [1, 2, 3, 4],
         [1.5, 2.5, 3.5], ["a", "b", "c"], [1, "a", 2.5, None, True],
         [rnd.randint(0, 9) for _ in range(10)]]
for lst in LISTS:
    case("iters", "take2", lst)
    case("iters", "pairwise", lst, False)
    if len(lst) >= 2 and lst[0] != lst[-1]:
        case("iters", "pairwise", lst, True)

# --- suppress_zeros ---
for s, kw in (("0", {}), ("0.", {"leading": True}), ("0.0", {"leading": True}),
              (".0", {"leading": True}), ("-.0", {"leading": True}),
              ("+.0", {"leading": True}), ("0.1", {}), ("1.0", {}),
              ("1.0000", {}), ("-1.", {}), ("0.10", {"leading": True, "trailing": False}),
              ("-0.10", {"leading": True, "trailing": False}),
              ("+000.10", {"leading": True, "trailing": False}),
              ("0", {"trailing": True}), ("1", {"trailing": True}),
              ("-1", {"trailing": True}), ("10", {"trailing": True}),
              ("-10", {"trailing": True}), ("100.100", {}),
              ("007.50", {"leading": True}), ("1,5", {}), ("abc", {}), ("", {})):
    case("suppress", "go", s, kw.get("leading", False), kw.get("trailing", True))


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "color":
            return _color(a)
        if fn == "units":
            return _units(a)
        if fn == "iters":
            op = a[0]
            if op == "take2":
                return [list(p) for p in take2(a[1])]
            return [list(p) for p in pairwise(a[1], close=a[2])]
        if fn == "suppress":
            return suppress_zeros(a[1], leading=a[2], trailing=a[3])
    except (ValueError, TypeError, IndexError, KeyError) as e:
        return {"error": type(e).__name__}
    raise AssertionError((fn, a))


def _color(a):
    op = a[0]
    if op == "int2rgb":
        return list(int2rgb(a[1]))
    if op == "rgb2int":
        return rgb2int(tuple(a[1]))
    if op == "aci2rgb":
        return list(aci2rgb(a[1]))
    if op == "luminance":
        return luminance(a[1])
    if op == "rgb_from_hex":
        return list(RGB.from_hex(a[1]))
    if op == "rgba_from_hex":
        return list(RGBA.from_hex(a[1]))
    if op == "rgb_from_floats":
        return list(RGB.from_floats(tuple(a[1])))
    if op == "rgba_from_floats":
        return list(RGBA.from_floats(a[1]))
    if op == "rgb_to_floats":
        return list(RGB(*a[1]).to_floats())
    if op == "to_hex":
        return RGB(*a[1]).to_hex()
    if op == "to_hex_a":
        return RGBA(*a[1]).to_hex()
    if op == "decode":
        t, v = clr.decode_raw_color(a[1])
        return [t, list(v) if isinstance(v, tuple) else v]
    if op == "encode":
        kind, v = a[1]
        return clr.encode_raw_color(v if kind == "int" else tuple(v))
    if op == "transparency2float":
        return clr.transparency2float(a[1])
    if op == "float2transparency":
        return clr.float2transparency(a[1])
    raise AssertionError(a)


def _units(a):
    op = a[0]
    if op == "factor":
        return DrawingUnits(a[1], a[2])(a[3])
    if op in ("from_msp", "to_msp"):
        psu = PaperSpaceUnits(DrawingUnits(1, "m"), unit=a[3], scale=a[4])
        return psu.from_msp(a[1], a[2]) if op == "from_msp" else psu.to_msp(a[1], a[2])
    if op == "conversion":
        return conversion_factor(a[1], a[2])
    if op == "unit_name":
        return unit_name(a[1])
    if op == "decode":
        return decode(a[1])
    raise AssertionError(a)


def test_pairwise_close_identity_scope():
    # The closing pair is skipped iff first and last are the IDENTICAL
    # object (`item is not first`). Small ints are cached singletons,
    # so [1, 1] yields no closing pair while [1000, 1, 1000] (distinct
    # objects) does. Identity does not cross the JSON bridge, hence
    # out of parity scope — this pins the oracle behavior instead.
    assert list(pairwise([1, 1], close=True)) == [(1, 1)]
    assert list(pairwise([7, 7, 7], close=True)) == [(7, 7), (7, 7)]
    # Same-literal ints are constant-folded to one object: no closing pair.
    assert list(pairwise([1000, 1, 1000], close=True)) == [(1000, 1), (1, 1000)]
    # Distinct objects with equal values DO get a closing pair.
    distinct = [int("1000"), 1, int("1000")]
    assert distinct[0] is not distinct[2]
    assert list(pairwise(distinct, close=True)) == [(1000, 1), (1, 1000), (1000, 1000)]


def test_tools_misc_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-tools", "tools_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        if got != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
