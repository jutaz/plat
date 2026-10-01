# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `dbscan` clustering against Rust (mirrors 655).

Clusters compare as sorted coordinate lists (formation order follows
set-pop order on the Python side and index order in Rust, so order is
not portable). Every fixture carries a shuffle-stability check proving
the partition itself does not depend on pop order — without that, an
exact partition match would be meaningless. The prebuilt-`rtree`
argument is an optimization pass-through and is out of scope (the
port always builds its own tree). Python is the oracle, errors by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec3
from ezdxf.math.clustering import dbscan

from ._bridge import run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def cube(size, dx, dy, dz):
    from ezdxf.render import forms

    return [[p.x, p.y, p.z] for p in forms.cube().scale_uniform(size).translate(dx, dy, dz).vertices]


C1 = cube(1, 0, 0, 0)
C2 = cube(1.5, 5, 0, 0)
NOISE = cube(10, 0, 0, 0)

rnd = random.Random(655)
BLOB_A = [[round(rnd.uniform(-1, 1), 3), round(rnd.uniform(-1, 1), 3), round(rnd.uniform(-1, 1), 3)]
          for _ in range(12)]
BLOB_B = [[round(rnd.uniform(49, 51), 3), round(rnd.uniform(-1, 1), 3), round(rnd.uniform(-1, 1), 3)]
          for _ in range(12)]

FIXTURES = [
    (C1 + C2, 2.0, 4, 5),
    (NOISE, 2.0, 4, 5),
    (C1, 2.0, 4, 5),
    (C1 + C2, 0.5, 4, 5),
    (C1 + C2, 2.0, 2, 5),
    (C1 + C2, 2.0, 8, 5),
    (C1 + C2, 2.0, 4, 3),
    (BLOB_A + BLOB_B, 2.0, 4, 5),
    (BLOB_A + BLOB_B, 1.0, 3, 5),
    ([[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]], 2.0, 2, 5),
    ([[float(i), 0.0, 0.0] for i in range(6)], 1.5, 2, 5),
]
for pts, radius, min_points, mns in FIXTURES:
    case("dbscan", pts, radius, min_points, mns)
case("dbscan", C1, 2.0, 1, 5)
case("dbscan", [], 2.0, 4, 5)


def norm(clusters):
    return sorted(sorted(map(tuple, c)) for c in clusters)


def python_expected(c: dict):
    pts, radius, min_points, mns = c["args"]
    try:
        return norm([[p.x, p.y, p.z] for p in cl] for cl in dbscan(
            [Vec3(p) for p in pts], radius=radius, min_points=min_points,
            max_node_size=mns,
        ))
    except ValueError:
        return {"error": "ValueError"}


def test_dbscan_fixtures_order_independent():
    # The partition must not depend on set-pop order, else comparing
    # against an index-ordered Rust port proves nothing.
    shuff = random.Random(99)
    for pts, radius, min_points, mns in FIXTURES:
        ref = norm([[p.x, p.y, p.z] for p in cl] for cl in dbscan(
            [Vec3(p) for p in pts], radius=radius, min_points=min_points,
            max_node_size=mns,
        ))
        order = list(range(len(pts)))
        shuff.shuffle(order)
        got = norm([[p.x, p.y, p.z] for p in cl] for cl in dbscan(
            [Vec3(pts[i]) for i in order], radius=radius,
            min_points=min_points, max_node_size=mns,
        ))
        assert got == ref, (radius, min_points, mns)


def test_dbscan_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        if isinstance(want, dict):
            if got != want:
                mismatches.append((c["id"], want, got))
        elif norm(got) != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
