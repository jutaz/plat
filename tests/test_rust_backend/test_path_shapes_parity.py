# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.path.shapes + converter.from_vertices against Rust (708e).

`ngon`, `star` and `gear` are deferred: their base geometry comes from
`ezdxf.render.forms`, which is being ported into dxf-render. Matrices cross
as flat lists of 16 floats, paths as {start, commands}. Python (Cython) is
the oracle, exceptions compared by type name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Matrix44, basic_transformation
from ezdxf.path import from_vertices, shapes

from ._bridge import assert_parity
from .test_path_core_parity import enc, mat

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def M(m):
    return None if m is None else mat(m)


def mx(a):
    return None if a is None else Matrix44(a)


def expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "from_vertices":
            return enc(from_vertices(a[0], close=a[1]))
        if fn == "unit_circle":
            return enc(shapes.unit_circle(a[0], a[1], a[2], mx(a[3])))
        if fn == "wedge":
            return enc(shapes.wedge(a[0], a[1], a[2], mx(a[3])))
        if fn == "elliptic_transformation":
            return mat(shapes.elliptic_transformation(a[0], a[1], a[2], a[3]))
        if fn == "basic_transformation":
            return mat(basic_transformation(a[0], a[1], a[2]))
        if fn == "rect":
            return enc(shapes.rect(a[0], a[1], mx(a[2])))
        if fn == "helix":
            return enc(shapes.helix(a[0], a[1], a[2], a[3], a[4]))
    except Exception as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


TAU = math.tau
# from_vertices
for verts in [[], [[1, 2]], [[0, 0], [1, 0]], [[0, 0], [1, 0], [1, 1], [0, 1]],
              [[0, 0], [0, 0], [1, 0], [1, 0, 0], [1, 1e-13]], [[0, 0, 0], [0, 0, 1e-13]],
              [[1, 2, 3], [4, 5, 6], [1, 2, 3]]]:
    for close in (False, True):
        case("from_vertices", verts, close)

# unit_circle / wedge
SPANS = [(0, TAU), (0, math.pi / 2), (1.0, 2.5), (-1, 1), (0, 1e-3), (0, 8 * math.pi), (2, 2), (3, 1)]
for s, e in SPANS:
    for seg in (1, 2, 8):
        for fn in ("unit_circle", "wedge"):
            case(fn, s, e, seg, None)
            case(fn, s, e, seg, M(Matrix44.scale(3)))
case("unit_circle", 0, TAU, 0, None)
case("unit_circle", 0, TAU, -2, None)
case("wedge", 0, TAU, 0, None)

# elliptic_transformation / basic_transformation
for args in [([0, 0, 0], 1, 1, 0), ([1, 2, 3], 2, 0.5, math.pi / 2), ([-1, 0, 0], 1, 1, 0),
             ([0, 0, 1e-13], 3, 0.25, 0.3), ([0, 0], 1e-6, 1, 0), ([0, 0], 1e-7, 1, 0),
             ([0, 0], 1, 1e-7, 0), ([0, 0], 1, 1e-6, 0), ([0, 0], -1, 1, 0), ([0, 0], 1, -1, 0)]:
    case("elliptic_transformation", *args)
case("basic_transformation", [0, 0, 0], [1, 1, 1], 0)
case("basic_transformation", [1, 2, 3], [2, 3, 4], 0.5)
case("basic_transformation", [0, 0, 1e-13], [2, 2, 1], math.pi)
case("basic_transformation", [0, 0, 0], [-1, 2, 1], -0.0)

# rect
for w, h in [(1, 1), (3, 2), (0, 0), (1, 0), (0, 1), (-1, 1), (1, -1), (1e-9, 1), (1e-10, 1), (1, 1e-10), (0.1, 7.3)]:
    case("rect", w, h, None)
    case("rect", w, h, M(basic_transformation(z_rotation=math.pi / 2)))

# helix
for r, p, t, ccw, seg in [(2.0, 1.0, 10, True, 4), (2.0, 1.0, 10, False, 4), (2.0, -1.0, 3, True, 4),
                          (1, 0.5, 0.0, True, 4), (1, 0.5, 0.3, True, 4), (1, 0.5, 2.25, False, 3),
                          (1, 0.5, 1, True, 0), (1, 0.5, 0, True, 0), (1, 0.5, 2, True, -1),
                          (1, 0.5, 1e-7, True, 4), (1, 0.5, -1.5, True, 4), (1, 0.0, 2.5, True, 4),
                          (1, 1, 1, True, 1), (1, 1, 1, True, 2)]:
    case("helix", r, p, t, ccw, seg)

rng = random.Random(708)
for _ in range(120):
    s = rng.uniform(-7, 7)
    e = s + rng.uniform(-0.5, 9)
    seg = rng.randint(1, 9)
    m = M(Matrix44.scale(rng.uniform(-3, 3)) @ Matrix44.z_rotate(rng.uniform(-3, 3)) @ Matrix44.translate(*[rng.uniform(-9, 9) for _ in range(3)]))
    case(rng.choice(["unit_circle", "wedge"]), s, e, seg, rng.choice([None, m]))
for _ in range(60):
    case("elliptic_transformation", [rng.uniform(-9, 9) for _ in range(3)], rng.uniform(1e-5, 20), rng.uniform(1e-5, 2), rng.uniform(-7, 7))
    case("basic_transformation", [rng.uniform(-9, 9) for _ in range(3)], [rng.uniform(-4, 4) for _ in range(3)], rng.uniform(-7, 7))
    case("rect", rng.uniform(0, 20), rng.uniform(0, 20), rng.choice([None, M(Matrix44.z_rotate(rng.uniform(-3, 3)))]))
for _ in range(120):
    case("helix", rng.uniform(0.1, 9), rng.uniform(-5, 5), rng.choice([rng.uniform(0, 6), float(rng.randint(0, 5))]),
         rng.random() < 0.5, rng.randint(1, 8))
for _ in range(60):
    n = rng.randint(0, 7)
    case("from_vertices", [[rng.choice([0, 1, rng.uniform(-5, 5)]) for _ in range(rng.choice([2, 3]))] for _ in range(n)], rng.random() < 0.5)


def test_path_shapes_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
