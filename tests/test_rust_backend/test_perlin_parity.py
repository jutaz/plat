# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: simplex noise against Rust (mirrors `test_607_perlin_noise`).

Only the default-table `snoise2`/`snoise3` are covered: custom tables and
`randomize()` need RNG parity and are out of scope. Python is the oracle.
"""

from __future__ import annotations

import random

from ezdxf.math.perlin import snoise2, snoise3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# The upstream range grids (exact equality here, stronger than upstream).
for i in range(-100, 100, 10):
    case("perlin2", i * 0.49, -i * 0.67)
    case("perlin3", i * 0.31, -i * 0.7, i * 0.19)
    for o in range(10):
        case("perlin2", -i * 0.49, i * 0.67)
        case("perlin3", -i * 0.12, i * 0.55, i * 0.34)

# Lattice points, fractions, negatives and octaves (branch edges).
rnd = random.Random(61)
for _ in range(60):
    case("perlin2", round(rnd.uniform(-10, 10), 3), round(rnd.uniform(-10, 10), 3))
    case("perlin3", round(rnd.uniform(-10, 10), 3), round(rnd.uniform(-10, 10), 3),
         round(rnd.uniform(-10, 10), 3))
for x, y in ((0, 0), (1, 0), (0, 1), (5, 5), (-3, 7), (0.5, 0.5)):
    case("perlin2", x, y)
for x, y, z in ((0, 0, 0), (1, 2, 3), (-1, -2, -3), (4, 4, 4)):
    case("perlin3", x, y, z)


def python_expected(c: dict):
    if c["fn"] == "perlin2":
        return snoise2(*c["args"])
    return snoise3(*c["args"])


def test_perlin_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
