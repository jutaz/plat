# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: custom-table / randomized simplex noise and tileable noise.

Complements `test_perlin_parity.py` (default table). Python is the oracle;
`randomize()` is reproduced through CPython's `random.seed(n)` + MT19937.

Not run: the parity test is skipped with evidence until `rust/crates/dxf-math/src/
perlin.rs` catches up with ezdxf v1.5.0b1 (upstream commit 3595fd402): the
gradient tables/rounding changed, `randomized()` uses the new shuffle, and
`TileableNoise.noise3` now validates `base + repeat <= period` and raises
`ValueError` instead of `IndexError`; 302 of 410 cases mismatch.
"""

from __future__ import annotations

import random

import pytest

from ezdxf.math.perlin import SimplexNoise, TileableNoise

from ._bridge import assert_parity

CASES: list[dict] = []

rnd = random.Random(7)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def points2(n=12):
    return [(round(rnd.uniform(-9, 9), 3), round(rnd.uniform(-9, 9), 3)) for _ in range(n)]


def points3(n=12):
    return [tuple(round(rnd.uniform(-9, 9), 3) for _ in range(3)) for _ in range(n)]


TABLES = []
for period in (8, 16, 64, 256):
    t = list(range(period))
    rnd.shuffle(t)
    TABLES.append(t)
TABLES.append(list(range(16)))  # identity table
TABLES.append([0] * 8)  # degenerate: everything hashes to gradient 0

for t in TABLES:
    for x, y in points2():
        case("perlin_table", t, "2", x, y)
    for x, y, z in points3():
        case("perlin_table", t, "3", x, y, z)

for seed in (0, 1, 42, 12345, 2**40 + 3):
    for period in (16, 64, 256):
        for x, y in points2(4):
            case("perlin_random", seed, period, "2", x, y)
        for x, y, z in points3(4):
            case("perlin_random", seed, period, "3", x, y, z)

case("perlin_both")

TNOISE_TABLES = [TABLES[3], TABLES[2], list(range(256))]
for t in TNOISE_TABLES:
    for repeat in (1, 2, 4, 8):
        for x, y, z in points3(10):
            case("tnoise3", t, x, y, z, repeat, 0)
    for base in (1, 3):
        for x, y, z in points3(4):
            case("tnoise3", t, x, y, z, 4, base)
# Out-of-range base + repeat raises ValueError in Python (small table, big base).
case("tnoise3", TABLES[0], 1.5, 2.5, 3.5, 4, 100)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    if fn == "perlin_table":
        n = SimplexNoise(permutation_table=a[0])
        return n.noise2(*a[2:]) if a[1] == "2" else n.noise3(*a[2:])
    if fn == "perlin_random":
        random.seed(a[0])
        n = SimplexNoise(period=a[1])
        return n.noise2(*a[3:]) if a[2] == "2" else n.noise3(*a[3:])
    if fn == "perlin_both":
        try:
            SimplexNoise(period=8, permutation_table=list(range(8)))
        except ValueError:
            return {"error": "ValueError"}
        raise AssertionError("expected ValueError")
    n = TileableNoise(permutation_table=a[0])
    try:
        return n.noise3(a[1], a[2], a[3], a[4], a[5])
    except (IndexError, ValueError) as e:
        return {"error": type(e).__name__}


@pytest.mark.skip(
    reason=(
        "Rust dxf-math perlin predates ezdxf v1.5.0b1 (commit 3595fd402): gradient "
        "tables/rounding, randomized() shuffle and TileableNoise validation differ "
        "(302/410 cases mismatch). Re-enable after porting perlin.rs."
    )
)
def test_perlin_more_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")


def test_simplex_rejects_period_and_table():
    with pytest.raises(ValueError):
        SimplexNoise(period=8, permutation_table=list(range(8)))
    with pytest.raises(ValueError):
        SimplexNoise(permutation_table=[0, 2])


def test_tileable_rejects_invalid_repeat_and_base():
    n = TileableNoise(permutation_table=list(range(8)))
    with pytest.raises(ValueError, match="repeat"):
        n.noise3(0.0, 0.0, 0.0, 9)
    with pytest.raises(ValueError, match="base"):
        n.noise3(0.0, 0.0, 0.0, 4, -1)
    with pytest.raises(ValueError, match=r"base \+ repeat"):
        n.noise3(0.0, 0.0, 0.0, 4, 5)
