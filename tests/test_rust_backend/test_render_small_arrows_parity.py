# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.arrows` (test_701) against Rust.

Arrow shapes are rendered through `ARROWS.virtual_entities` (VirtualLayout, no
Drawing) and the resulting primitives compared. BLOCK creation / insert_arrow
(needs a Drawing) is not ported.
"""

from __future__ import annotations

import random

from ezdxf.render.arrows import ARROWS, arrow_length, connection_point

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


NAMES = ["", "DOT", "DOTSMALL", "DOTBLANK", "ORIGIN", "ORIGIN2", "OPEN", "OPEN90", "OPEN30",
         "CLOSED", "SMALL", "NONE", "OBLIQUE", "BOXFILLED", "BOXBLANK", "CLOSEDBLANK",
         "DATUMFILLED", "DATUMBLANK", "INTEGRAL", "ARCHTICK", "EZ_ARROW", "EZ_ARROW_BLANK",
         "EZ_ARROW_FILLED"]
EXTRA = ["dot", "_boxBlank", "_CLOSEDFILLED", "_DOTSMALL", "abcdef", "ez_arrow", "_", "_EZ_ARROW",
         "_NOPE", "_closedfilled", "Dotsmall"]

for n in NAMES + EXTRA:
    case("arrow_names", n, [0, 0], 1, 0)
    case("arrow_names", n, [1.5, -2], 2.5, 30)
    case("arrow_names", n, [1.5, -2], 0.625, -77.7)
for n in NAMES + ["dot", "boxfilled", "unknown"]:
    case("arrow_entities", n, [0, 0], 1, 0)
    case("arrow_entities", n, [1, 2], 2, 30)
    case("arrow_entities", n, [-3, 4.5], 0.625, 90)
    case("arrow_entities", n, [1, 2], 1, -135)
rng = random.Random(21)
for _ in range(120):
    case("arrow_entities", rng.choice(NAMES), [rng.uniform(-9, 9), rng.uniform(-9, 9)],
         rng.uniform(0.1, 5), rng.uniform(-360, 360))


def L3(v):
    return [v.x, v.y, v.z]


def _ent(e):
    t = e.dxftype()
    d = e.dxf
    if t == "LINE":
        return [t, L3(d.start), L3(d.end)]
    if t == "LWPOLYLINE":
        pts = [[x, y, b] for x, y, b in e.get_points("xyb")]
        return [t, pts, bool(e.closed), d.const_width if d.hasattr("const_width") else None]
    if t == "SOLID":
        return [t, [L3(d.vtx0), L3(d.vtx1), L3(d.vtx2), L3(d.vtx3)]]
    if t == "CIRCLE":
        return [t, L3(d.center), d.radius]
    if t == "ARC":
        return [t, L3(d.center), d.radius, d.start_angle, d.end_angle]
    raise AssertionError(t)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    if fn == "arrow_entities":
        return [_ent(e) for e in ARROWS.virtual_entities(a[0], insert=tuple(a[1]), size=a[2],
                                                         rotation=a[3])]
    n = a[0]
    cp = connection_point(n, tuple(a[1]), a[2], a[3])
    return {
        "contains": n in ARROWS,
        "acad": ARROWS.is_acad_arrow(n),
        "ezdxf": ARROWS.is_ezdxf_arrow(n),
        "ext": ARROWS.has_extension_line(n),
        "block_name": ARROWS.block_name(n),
        "arrow_name": ARROWS.arrow_name(n),
        "conn": [cp.x, cp.y],
        "length": arrow_length(n, a[2]),
    }


def test_render_small_arrows_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
