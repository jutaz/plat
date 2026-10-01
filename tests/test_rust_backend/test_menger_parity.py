# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons MengerSponge / SierpinskyPyramid geometry (819, 703) against Rust.

Layout rendering (`render`) is out of scope; `vertices`, `faces`, `cubes`,
`pyramids` and `mesh` are compared. Errors cross as exception type names.
"""

from __future__ import annotations

import random

from ezdxf.addons import MengerSponge, SierpinskyPyramid

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v3(v):
    return [float(v[0]), float(v[1]), float(v[2])]


def mj(m):
    return {"vertices": [v3(v) for v in m.vertices], "faces": [list(f) for f in m.faces]}


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "menger":
            s = MengerSponge(a[0], a[1], a[2], a[3])
            return {
                "defs": [[v3(loc), float(n)] for loc, n in s.cube_definitions],
                "vertices": [[v3(v) for v in vs] for vs in s.vertices()],
                "cubes": [mj(m) for m in s.cubes()],
                "mesh": mj(s.mesh()),
            }
        if fn == "sierpinski":
            s = SierpinskyPyramid(a[0], a[1], a[2], a[3])
            return {
                "defs": [[v3(loc), float(n)] for loc, n in s.pyramid_definitions],
                "vertices": [[v3(v) for v in vs] for vs in s.vertices()],
                "faces": [list(f) for f in s.faces()],
                "pyramids": [mj(m) for m in s.pyramids()],
                "mesh": mj(s.mesh()),
            }
    except Exception as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


# 819: default sponge (72 faces / 64 vertices upstream) and all kinds / levels
case("menger", [0, 0, 0], 1.0, 1, 0)
for kind in range(4):
    for level in (1, 2):
        case("menger", [0, 0, 0], 1.0, level, kind)
        case("menger", [1.5, -2, 3], 2.7, level, kind)
case("menger", [0, 0, 0], 1.0, 3, 0)
for args in [([0, 0, 0], 1, 0, 0), ([0, 0, 0], 1, -1, 0), ([0, 0, 0], 1, 1, 4), ([0, 0, 0], 1, 1, -1)]:
    case("menger", *args)

# 703: SierpinskyPyramid(level=4, sides=3) -> 514 vertices / 1024 faces, 256 pyramids
case("sierpinski", [0, 0, 0], 1.0, 4, 3)
for sides in (3, 4):
    for level in (1, 2, 3):
        case("sierpinski", [0, 0, 0], 1.0, level, sides)
        case("sierpinski", [1, -2, 0.5], 3.3, level, sides)
for args in [([0, 0, 0], 1, 0, 4), ([0, 0, 0], 1, 1, 5), ([0, 0, 0], 1, 1, 2), ([0, 0, 0], 1, 2, 0)]:
    case("sierpinski", *args)

rng = random.Random(819)
for _ in range(15):
    loc = [rng.uniform(-9, 9) for _ in range(3)]
    case("menger", loc, rng.uniform(0.1, 9), rng.randint(1, 2), rng.randint(0, 3))
    case("sierpinski", loc, rng.uniform(0.1, 9), rng.randint(1, 3), rng.choice([3, 4]))


def test_upstream_counts():
    m = expected({"fn": "menger", "args": [[0, 0, 0], 1.0, 1, 0]})["mesh"]
    assert (len(m["faces"]), len(m["vertices"])) == (72, 64)
    s = expected({"fn": "sierpinski", "args": [[0, 0, 0], 1.0, 4, 3]})["mesh"]
    assert (len(s["vertices"]), len(s["faces"])) == (514, 1024)


def test_menger_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-render", "render_runner")
