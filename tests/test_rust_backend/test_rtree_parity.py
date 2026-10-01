# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `RTree` spatial search against Rust (mirrors 654).

Queries return coordinates (never object identity), tree order is
compared exactly for `iter`, sphere/bbox hits compare as sorted
coordinate lists. The three `avg_*` statistics compare at
rel_tol=1e-9: the oracle routes through `statistics.mean/stdev`,
which use exact rational arithmetic that a float port cannot
reproduce bit-for-bit. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import BoundingBox, Vec2, Vec3
from ezdxf.math import rtree
from ezdxf.math.rtree import RTree

from ._bridge import run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v3(p) -> list:
    return [p[0], p[1], p[2]] if len(p) == 3 else [p[0], p[1], 0.0]


LINE100 = [[float(x), 0.0, 0.0] for x in range(100)]
rnd = random.Random(654)
RAND40 = [[round(rnd.uniform(-50, 50), 3) for _ in range(3)] for _ in range(40)]
LINE2D = [[float(x), 0.0] for x in range(100)]

TREES = {
    "one": ([[1.0, 2.0, 3.0]], 5),
    "two": ([[1.0, 2.0, 3.0], [3.0, 2.0, 1.0]], 5),
    "dup": ([[1.0, 2.0, 3.0], [1.0, 2.0, 3.0]], 5),
    "line": (LINE100, 5),
    "line3": (LINE100, 3),
    "rand": (RAND40, 5),
    "vec2": (LINE2D, 5),
}

TARGETS = [[0.1, 0.0, 0.0], [1.0, 0.1, 0.0], [99.0, 0.0, 0.1], [50.0, 0.0, 0.0]]
for name, (pts, mns) in TREES.items():
    case("rtree", pts, mns, "len", None)
    case("rtree", pts, mns, "iter", None)
    case("rtree", pts, mns, "box_split", None)
    case("rtree", pts, mns, "collect_leafs", None)
    case("rtree", pts, mns, "avg_leaf_size", None)
    case("rtree", pts, mns, "avg_envelope_radius", None)
    case("rtree", pts, mns, "avg_nn", None)
    for t in TARGETS:
        case("rtree", pts, mns, "contains", v3(t))
        case("rtree", pts, mns, "nearest", v3(t))
    case("rtree", pts, mns, "sphere", [[50.0, 0.0, 0.0], 5.0])
    case("rtree", pts, mns, "sphere", [[0.0, 0.0, 0.0], 0.0])
    case("rtree", pts, mns, "bbox", [[45.0, 0.0, 0.0], [55.0, 0.0, 0.0]])

case("rtree", [], 5, "len", None)
case("rtree", [[[1.0, 2.0, 3.0]]][0], 1, "len", None)

AVG_QUERIES = {"avg_leaf_size", "avg_envelope_radius", "avg_nn"}


def _coords(points):
    out = []
    for p in points:
        out.append([p.x, p.y, p.z] if isinstance(p, Vec3) else [p.x, p.y, 0.0])
    return out


def _structure(node):
    if isinstance(node, rtree.LeafNode):
        return len(node)
    return [_structure(c) for c in node.children]


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    assert fn == "rtree"
    pts, mns, query, arg = a
    try:
        items = [Vec2(p) if len(p) == 2 else Vec3(p) for p in pts]
        tree = RTree(items, mns)
    except ValueError:
        return {"error": "ValueError"}
    if query == "len":
        return len(tree)
    if query == "iter":
        return _coords(tree)
    if query == "contains":
        return tree.contains(Vec3(arg))
    if query == "nearest":
        p, d = tree.nearest_neighbor(Vec3(arg))
        q = _coords([p])[0]
        return [q, d]
    if query == "sphere":
        got = _coords(tree.points_in_sphere(Vec3(arg[0]), arg[1]))
        return sorted(got, key=tuple)
    if query == "bbox":
        got = _coords(tree.points_in_bbox(BoundingBox(arg)))
        return sorted(got, key=tuple)
    if query == "avg_leaf_size":
        return tree.avg_leaf_size()
    if query == "avg_envelope_radius":
        return tree.avg_spherical_envelope_radius()
    if query == "avg_nn":
        return tree.avg_nn_distance()
    if query == "box_split":
        return [_structure(n) for n in rtree.box_split(list(items), mns)]
    if query == "collect_leafs":
        return sorted(len(leaf) for leaf in rtree.collect_leafs(tree._root))
    raise AssertionError(query)


def test_rtree_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        query = c["args"][2]
        if query in AVG_QUERIES and isinstance(want, float):
            if not math.isclose(got, want, rel_tol=1e-9, abs_tol=1e-12):
                mismatches.append((c["id"], want, got))
        elif query in ("sphere", "bbox"):
            if sorted(map(repr, got)) != sorted(map(repr, want)):
                mismatches.append((c["id"], want, got))
        elif got != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
