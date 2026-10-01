# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `k_means` clustering against Rust (mirrors 656).

The oracle draws initial centroids (and refills) from the global
`random` module and stops via `hash()`-xor signatures, so the port
replicates CPython MT19937 seeding/`sample`, float/tuple hashing and
the Cython `(x, y)` sort exactly (unit-probed in `pyrandom`). The
test pins `random.seed(s)` per case and sends the seed across; only
non-negative int seeds are supported. Clusters compare
order-insensitively; the two `average_*` helpers compare at
rel_tol=1e-12 (oracle uses exact rational `statistics.mean`).
Python is the oracle, errors by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec3
from ezdxf.math.clustering import (
    average_cluster_radius,
    average_intra_cluster_distance,
    k_means,
)

from ._bridge import run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(656)
POINTS = [[round(rnd.uniform(-100, 100), 3) for _ in range(3)] for _ in range(100)]
SMALL = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [9.0, 9.0, 9.0],
         [10.0, 9.0, 9.0], [9.0, 10.0, 9.0]]

for seed in (0, 1, 1234):
    for k in (4, 5, 6):
        case("kmeans", POINTS, k, 5, seed, "clusters")
    case("kmeans", SMALL, 2, 5, seed, "clusters")
    case("kmeans", SMALL, 2, 1, seed, "clusters")
    case("kmeans", POINTS, 3, 10, seed, "clusters")
case("kmeans", POINTS, 1, 5, 0, "clusters")
case("kmeans", POINTS, 100, 5, 0, "clusters")
case("kmeans", POINTS, 101, 5, 0, "clusters")
case("kmeans", SMALL, 6, 5, 0, "clusters")


def norm(clusters):
    return sorted(sorted(map(tuple, c)) for c in clusters)


def run_oracle(pts, k, max_iter, seed):
    random.seed(seed)
    return k_means([Vec3(p) for p in pts], k, max_iter=max_iter)


def python_expected(c: dict):
    pts, k, max_iter, seed, query = c["args"]
    try:
        clusters = run_oracle(pts, k, max_iter, seed)
    except ValueError:
        return {"error": "ValueError"}
    if query == "avg_radius":
        return average_cluster_radius(clusters)
    if query == "avg_intra":
        return average_intra_cluster_distance(clusters)
    return norm([[p.x, p.y, p.z] for p in cl] for cl in clusters)


for c in [dict(d) for d in CASES]:
    assert c["args"][-1] == "clusters"
    for q in ("avg_radius", "avg_intra"):
        d2 = dict(c)
        d2["id"] = f"{c['id']}:{q}"
        d2["args"] = c["args"][:-1] + [q]
        CASES.append(d2)


def test_kmeans_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        if isinstance(want, dict):
            if got != want:
                mismatches.append((c["id"], want, got))
        elif isinstance(want, float):
            if not math.isclose(got, want, rel_tol=1e-12, abs_tol=1e-15):
                mismatches.append((c["id"], want, got))
        elif norm(got) != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
