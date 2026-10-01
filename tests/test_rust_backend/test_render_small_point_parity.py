# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.point.virtual_entities` (test_711) against Rust.

POINT entities are created with `Point.new` (no Drawing); LINE/CIRCLE results
are compared by geometry (start/end, center/radius/extrusion).
"""

from __future__ import annotations

import random

from ezdxf.entities import Point
from ezdxf.render import point

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


for mode in (0, 1, 2, 3, 4, 5, 32, 33, 34, 35, 36, 64, 65, 66, 67, 68, 96, 97, 98, 99, 100, 7, 15):
    case("point_entities", [0, 0, 0], 0, None, 1, mode)
    case("point_entities", [2, 3, 0], 30, None, 1, mode)
    case("point_entities", [2, 3, 1], 30, [0, 0, 1], 2.5, mode)
    case("point_entities", [-1, 4, 2], -75, [1, 1, 1], 0.7, mode)
    case("point_entities", [1, 2, 3], 12.5, [0, -1, 0], 3, mode)
case("point_entities", [1, 2, 3], 0, [0, 0, -1], 1, 98)
case("point_entities", [1, 2, 3], 0, [3, 0, 0], 1, 98)
case("point_entities", [1, 2, 3], 0, [0, 0, 1], 0, 98)
case("point_entities", [1, 2, 3], 0, [0, 0, 1], -2, 99)
rng = random.Random(3)
for _ in range(40):
    case("point_entities", [rng.uniform(-9, 9) for _ in range(3)], rng.uniform(-360, 360),
         rng.choice([None, [rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1)]]),
         rng.uniform(0.1, 5), rng.choice([0, 2, 3, 4, 34, 35, 66, 99, 100]))


def L3(v):
    return [v.x, v.y, v.z]


def python_expected(c: dict):
    loc, angle, ext, size, mode = c["args"]
    attribs = {"angle": angle, "location": tuple(loc)}
    if ext is not None:
        attribs["extrusion"] = tuple(ext)
    p = Point.new(dxfattribs=attribs)
    out = []
    try:
        ents = point.virtual_entities(p, pdsize=size, pdmode=mode)
    except (ValueError, ArithmeticError, TypeError) as e:
        return {"error": type(e).__name__}
    for e in ents:
        if e.dxftype() == "LINE":
            out.append(["LINE", L3(e.dxf.start), L3(e.dxf.end)])
        else:
            x = L3(e.dxf.extrusion) if e.dxf.hasattr("extrusion") else None
            out.append(["CIRCLE", L3(e.dxf.center), e.dxf.radius, x])
    return out


def test_render_small_point_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
