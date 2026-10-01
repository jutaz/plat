# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.path.nesting against Rust (mirrors 708f, without `forms`).

Paths cross as {start, commands}; nested polygon structures cross as JSON
lists whose leaves are path objects. Python (Cython) is the oracle.
"""

from __future__ import annotations

import random

from ezdxf.path import Path, from_vertices, nesting

from ._bridge import assert_parity
from .test_path_core_parity import dec, enc

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def square(size, dx=0.0, dy=0.0):
    pts = [(0, 0), (size, 0), (size, size), (0, size)]
    return enc(from_vertices([(x + dx, y + dy) for x, y in pts], close=True))


def to_py(node):
    if isinstance(node, dict):
        return dec(node)
    return [to_py(n) for n in node]


def to_json(node):
    if isinstance(node, Path):
        return enc(node)
    return [to_json(n) for n in node]


def expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "make_polygon_structure":
            return to_json(nesting.make_polygon_structure([dec(p) for p in a[0]]))
        if fn == "group_paths":
            return to_json(nesting.group_paths([dec(p) for p in a[0]]))
        if fn == "flatten_polygons":
            return to_json(list(nesting.flatten_polygons(to_py(a[0]))))
        if fn == "winding_deconstruction":
            ccw, cw = nesting.winding_deconstruction(to_py(a[0]))
            return [to_json(ccw), to_json(cw)]
    except Exception as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


EXT1 = square(10, -5, -5)
EXT2 = square(10, 6, -5)
CH1 = square(8, -4, -4)
CH2 = square(6, -3, -3)
LH = square(2.1, -3, -1)
RH = square(2.0, 3, -1)
EMPTY = {"start": [1, 1, 1], "commands": []}
LINE = enc(from_vertices([(0, 0), (20, 0)]))
CURVE = {"start": [0, 0, 0], "commands": [[3, [4, 0, 0], [1, 5, 0], [3, 5, 0]]]}

for paths in [
    [], [EXT1], [EXT1, EXT2], [CH1, EXT1], [CH1, EXT1, CH2], [RH, LH, EXT1],
    [EMPTY], [EMPTY, EXT1], [LINE, EXT1], [CURVE, EXT1, CH2], [EXT1, EXT1, EXT1],
    [CH2, CH1, EXT1, EXT2, LH, RH],
]:
    case("make_polygon_structure", paths)
    case("group_paths", paths)

POLYS = [
    [[EXT1]], [[EXT1], [EXT1]], [[EXT1, [CH1]]], [[EXT1, [CH1, [CH1]]]],
    [[EXT1, [CH1], [CH1]]], [[EXT1, [CH1, [CH2]], [CH1, [CH2]]]], [], [[]],
    [[EXT1, [CH1, [CH2, [LH, [RH]]]]], [EXT2, [CH2]]],
]
for polys in POLYS:
    case("flatten_polygons", polys)
    case("winding_deconstruction", polys)

rng = random.Random(708)
for _ in range(250):
    n = rng.randint(0, 9)
    paths = []
    for _ in range(n):
        k = rng.random()
        if k < 0.1:
            paths.append(EMPTY)
        else:
            s = rng.choice([1, 2, 2.5, 4, 8, 10, rng.uniform(0.5, 12)])
            paths.append(square(s, rng.choice([-5, 0, 3, rng.uniform(-6, 6)]), rng.choice([-5, 0, 3, rng.uniform(-6, 6)])))
    case("make_polygon_structure", paths)
    case("group_paths", paths)
    structure = to_json(nesting.make_polygon_structure([dec(p) for p in paths]))
    case("flatten_polygons", structure)
    case("winding_deconstruction", structure)


def test_path_nesting_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
