# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: parametrize.py upstream (5e3dc6c95) against Rust."""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec3
from ezdxf.math.parametrize import (
    arc_distances,
    arc_t_vector,
    centripetal_t_vector,
    chord_length,
    create_t_vector,
    distance_t_vector,
    estimate_end_tangent_magnitude,
    estimate_tangents,
    finite_difference_interpolation,
    linear_distances,
    tangents_3_point_interpolation,
    tangents_5_point_interpolation,
    uniform_t_vector,
)
from ezdxf.math.parametrize import cardinal_interpolation

from ._bridge import assert_parity

rnd = random.Random(20260329)
CASES: list[dict] = []


def case(fn_name: str, fn: str, *args) -> None:
    CASES.append({"id": f"{fn_name}:{len(CASES)}", "fn_name": fn_name, "fn": fn, "args": list(args)})


def _s(x):
    if isinstance(x, float):
        if math.isnan(x):
            return "nan"
        if math.isinf(x):
            return "inf" if x > 0 else "-inf"
    return x


def _norm(o):
    if isinstance(o, float):
        if math.isnan(o):
            return "nan"
        if math.isinf(o):
            return "inf" if o > 0 else "-inf"
        if o == 0.0:
            return 0.0
        return o
    if isinstance(o, (list, tuple)):
        return [_norm(x) for x in o]
    if isinstance(o, dict):
        return {k: _norm(v) for k, v in o.items()}
    return o


def _pts(seq):
    return [list(p) for p in seq]


# point sets
COORDS = [5e-324, 1e-300, 1e-9, 1.0, 1e8, 1e154, 1e300, 1.7e308]
BAD = ["nan", "inf", "-inf"]
P0 = [0.0, 0.0, 0.0]
P1 = [1.0, 0.0, 0.0]
P2 = [0.0, 1.0, 0.0]
P3 = [1.0, 1.0, 0.0]
P4 = [2.0, 0.0, 0.0]

BASE_LISTS = [
    [],
    [[0, 0, 0]],
    [[0, 0, 0], [1, 0, 0]],
    [[0, 0, 0], [1, 0, 0], [2, 0, 0]],
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]],
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]],
    [[i, float((i % 3) - 1), 0.0] for i in range(100)],
    [[1, 1, 1], [1, 1, 1], [1, 1, 1]],  # all equal
    [[0, 0, 0], [1, 1, 1], [2, 2, 2], [3, 3, 3]],  # collinear
    [[0, 0, 0], [1, 0, 0], [0, 0, 0], [1, 0, 0]],  # going back on itself
    [[0, 0, 0], [1, 1e-12, 0], [2, 2e-12, 0], [3, 0, 0]],  # almost collinear
    [[0, 0, 0], [0, 0, 0], [1, 0, 0], [2, 0, 0]],  # repeated adjacent
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 0, 0]],  # repeated apart
    [[0, 0, 0], [1, 0, 0], [1, 0, 0], [2, 0, 0]],  # repeated adjacent middle
]

# add coordinate magnitude cases
for c in COORDS:
    BASE_LISTS.append([[0, 0, 0], [c, 0, 0], [2 * c if math.isfinite(2 * c) else c, c, 0]])
    BASE_LISTS.append([[c, c, c], [c, c, c + (1e-9 if abs(c) < 1e100 else 0)], [c, c + (1e-9 if abs(c) < 1e100 else 0), c]])

# random cases
for i in range(20):
    n = rnd.randint(0, 8)
    pts = []
    for _ in range(n):
        pts.append([rnd.uniform(-10, 10), rnd.uniform(-10, 10), rnd.uniform(-10, 10)])
    BASE_LISTS.append(pts)

# ensure we have up to 100 points case already present and some 3-5 specific
BASE_LISTS.append([[float(i), 0.0, 0.0] for i in range(5)])
BASE_LISTS.append([[float(i), float(i % 2), 0.0] for i in range(6)])

METHODS_CREATE = ["uniform", "distance", "chord", "centripetal", "sqrt_chord", "arc",
                  "UNIFORM", "DISTANCE", "CHORD", "CENTRIPETAL", "SQRT_CHORD", "ARC",
                  "unknown", "", "bogus"]
METHODS_TANGENT = ["5-points", "3-points", "bezier", "diff",
                   "5-POINTS", "3-POINTS", "BEZIER", "DIFF",
                   "unknown", ""]
METHODS_MAG = ["chord", "arc", "bezier-4", "bezier-0", "bezier-1", "bezier-1000001",
               "bezier-", "bezier-1a", "bezier-٣", "CHORD", "ARC", "unknown", ""]


def add_nan_inf_variants(fn_name, fn, builder):
    # builder takes (pts, extra...) and adds case
    base = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [3.0, 0.0, 0.0]]
    for bad in BAD:
        for pi in range(len(base)):
            for ci in range(3):
                pts = [list(p) for p in base]
                pts[pi][ci] = bad
                builder(pts)


# ---- create_t_vector ----
def add_create(pts, method):
    case("create_t_vector", "tvector", "create", _pts(pts), method)

for pts in BASE_LISTS:
    for method in ["uniform", "distance", "chord", "centripetal", "sqrt_chord", "arc"]:
        add_create(pts, method)
# method names/cases
for method in METHODS_CREATE:
    add_create([[0,0,0],[1,0,0],[2,0,0]], method)
add_nan_inf_variants("create_t_vector", "tvector", lambda pts: add_create(pts, "chord"))
add_nan_inf_variants("create_t_vector", "tvector", lambda pts: add_create(pts, "arc"))
# seeded random
for i in range(10):
    n = rnd.randint(0, 10)
    pts = [[rnd.uniform(-100,100), rnd.uniform(-100,100), rnd.uniform(-100,100)] for _ in range(n)]
    add_create(pts, rnd.choice(["uniform","distance","chord","centripetal","sqrt_chord","arc"]))

# ---- uniform_t_vector ----
def add_uniform(n):
    case("uniform_t_vector", "tvector", "uniform_n", n)

for n in [0,1,2,3,4,5,10,100,-1,-5]:
    add_uniform(n)
for n in [0,1,2,3,4,5,6,7,8,9,20,50,99,100]:
    add_uniform(n)
# bad types are hard in this runner shape; use numeric edge values
for n in [0,2,3]:
    add_uniform(n)
for i in range(20):
    add_uniform(rnd.randint(-2, 30))

# more uniform_t_vector cases for checker
for n in list(range(-2, 21)) + [25,30,40,60,80,100,150,200]:
    add_uniform(n)
# bad type-like edge (runner receives int; but still distinct cases)
for n in [10**6]:  # large but valid? we cap by MAX_SEGMENTS? uniform doesn't use MAX_SEGMENTS
    pass
# add more distinct
for i in range(20):
    add_uniform(200 + i)

# ---- distance_t_vector ----
def add_distance(pts):
    case("distance_t_vector", "tvector", "distance", _pts(pts))

for pts in BASE_LISTS:
    add_distance(pts)
add_nan_inf_variants("distance_t_vector", "tvector", lambda pts: add_distance(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_distance([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- centripetal_t_vector ----
def add_centripetal(pts):
    case("centripetal_t_vector", "tvector", "centripetal", _pts(pts))

for pts in BASE_LISTS:
    add_centripetal(pts)
add_nan_inf_variants("centripetal_t_vector", "tvector", lambda pts: add_centripetal(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_centripetal([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- linear_distances ----
def add_linear(pts):
    case("linear_distances", "tvector", "linear_distances", _pts(pts))

for pts in BASE_LISTS:
    add_linear(pts)
add_nan_inf_variants("linear_distances", "tvector", lambda pts: add_linear(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_linear([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- chord_length ----
def add_chord(pts):
    case("chord_length", "tvector", "chord_length", _pts(pts))

for pts in BASE_LISTS:
    add_chord(pts)
add_nan_inf_variants("chord_length", "tvector", lambda pts: add_chord(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_chord([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- arc_t_vector ----
def add_arc_t(pts):
    case("arc_t_vector", "tvector", "arc", _pts(pts))

for pts in BASE_LISTS:
    add_arc_t(pts)
add_nan_inf_variants("arc_t_vector", "tvector", lambda pts: add_arc_t(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_arc_t([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- arc_distances ----
def add_arc_d(pts):
    case("arc_distances", "tvector", "arc_distances", _pts(pts))

for pts in BASE_LISTS:
    add_arc_d(pts)
add_nan_inf_variants("arc_distances", "tvector", lambda pts: add_arc_d(pts))
for i in range(10):
    n = rnd.randint(0, 10)
    add_arc_d([[rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3),rnd.uniform(-1e3,1e3)] for _ in range(n)])

# ---- estimate_tangents ----
def add_est(pts, method, normalize):
    case("estimate_tangents", "tangents", "estimate", _pts(pts), method, normalize)

for pts in BASE_LISTS:
    for method in ["5-points", "3-points", "bezier", "diff"]:
        for norm in (True, False):
            add_est(pts, method, norm)
for method in METHODS_TANGENT:
    add_est([[0,0,0],[1,0,0],[2,1,0],[3,0,0]], method, True)
add_nan_inf_variants("estimate_tangents", "tangents", lambda pts: add_est(pts, "5-points", True))
add_nan_inf_variants("estimate_tangents", "tangents", lambda pts: add_est(pts, "3-points", True))
add_nan_inf_variants("estimate_tangents", "tangents", lambda pts: add_est(pts, "bezier", True))
add_nan_inf_variants("estimate_tangents", "tangents", lambda pts: add_est(pts, "diff", True))
for i in range(10):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_est(pts, rnd.choice(["5-points","3-points","bezier","diff"]), rnd.choice([True,False]))

# ---- estimate_end_tangent_magnitude ----
def add_mag(pts, method):
    case("estimate_end_tangent_magnitude", "tangents", "endmag", _pts(pts), method)

for pts in BASE_LISTS:
    for method in ["chord", "arc", "bezier-4"]:
        add_mag(pts, method)
for method in METHODS_MAG:
    add_mag([[0,0,0],[1,0,0],[2,1,0],[3,0,0]], method)
add_nan_inf_variants("estimate_end_tangent_magnitude", "tangents", lambda pts: add_mag(pts, "chord"))
add_nan_inf_variants("estimate_end_tangent_magnitude", "tangents", lambda pts: add_mag(pts, "arc"))
add_nan_inf_variants("estimate_end_tangent_magnitude", "tangents", lambda pts: add_mag(pts, "bezier-4"))
for i in range(10):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_mag(pts, rnd.choice(["chord","arc","bezier-1","bezier-4"]))

# ---- tangents_3_point_interpolation ----
def add_t3(pts, method, normalize):
    case("tangents_3_point_interpolation", "tangents", "t3", _pts(pts), method, normalize)

for pts in BASE_LISTS:
    for method in ["chord", "uniform", "arc"]:
        for norm in (True, False):
            add_t3(pts, method, norm)
for method in ["chord","uniform","arc","CHORD","UNIFORM","ARC","unknown",""]:
    add_t3([[0,0,0],[1,0,0],[2,1,0],[3,0,0]], method, True)
add_nan_inf_variants("tangents_3_point_interpolation", "tangents", lambda pts: add_t3(pts, "chord", True))
for i in range(10):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_t3(pts, rnd.choice(["chord","uniform","arc"]), rnd.choice([True,False]))

# ---- tangents_5_point_interpolation ----
def add_t5(pts, normalize):
    case("tangents_5_point_interpolation", "tangents", "t5", _pts(pts), normalize)

for pts in BASE_LISTS:
    for norm in (True, False):
        add_t5(pts, norm)
add_nan_inf_variants("tangents_5_point_interpolation", "tangents", lambda pts: add_t5(pts, True))
for i in range(20):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_t5(pts, rnd.choice([True,False]))

# ---- finite_difference_interpolation ----
def add_fd(pts, normalize):
    case("finite_difference_interpolation", "tangents", "diff", _pts(pts), normalize)

for pts in BASE_LISTS:
    for norm in (True, False):
        add_fd(pts, norm)
add_nan_inf_variants("finite_difference_interpolation", "tangents", lambda pts: add_fd(pts, True))
for i in range(20):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_fd(pts, rnd.choice([True,False]))

# ---- cardinal_interpolation ----
def add_card(pts, tension):
    case("cardinal_interpolation", "tangents", "cardinal", _pts(pts), tension)

for pts in BASE_LISTS:
    for tension in [0.0, 1.0, -1.0, 0.5]:
        add_card(pts, tension)
for tension in [0.0, 1.0, -1.0, 2.0, -0.5, "nan", "inf", "-inf"]:
    add_card([[0,0,0],[1,0,0],[2,1,0],[3,0,0]], tension)
add_nan_inf_variants("cardinal_interpolation", "tangents", lambda pts: add_card(pts, 0.5))
for i in range(20):
    n = rnd.randint(0, 8)
    pts = [[rnd.uniform(-5,5),rnd.uniform(-5,5),rnd.uniform(-5,5)] for _ in range(n)]
    add_card(pts, rnd.choice([0.0,1.0,-1.0,0.25,2.0]))


# ---- sums and squares at the edge of the float range (seeded) ----
EDGE = [0.0, 5e-324, 1e-154, 1.0, 1e154, 1.7e308, -1.7e308]
for _ in range(60):
    pts = [[rnd.choice(EDGE) for _ in range(3)] for _ in range(rnd.randint(3, 8))]
    add_create(pts, rnd.choice(["distance", "centripetal", "arc"]))
    case("arc_t_vector", "tvector", "arc", pts)
    case("chord_length", "tvector", "chord_length", pts)
    case("estimate_tangents", "tangents", "estimate", pts, "bezier", False)
    case("estimate_end_tangent_magnitude", "tangents", "endmag", pts, rnd.choice(["chord", "arc", "bezier-4"]))


# ---- dispatch ----

def _v3(p):
    return Vec3(float(p[0]), float(p[1]), float(p[2]))


def _num(v):
    if v == "nan":
        return float("nan")
    if v == "inf":
        return float("inf")
    if v == "-inf":
        return float("-inf")
    return v


def _vecs(pts):
    return [_v3([_num(x) for x in p]) for p in pts]


def _dispatch(name, args):
    if name == "create_t_vector":
        return list(create_t_vector(_vecs(args[1]), args[2]))
    if name == "uniform_t_vector":
        return list(uniform_t_vector(args[1]))
    if name == "distance_t_vector":
        return list(distance_t_vector(_vecs(args[1])))
    if name == "centripetal_t_vector":
        return list(centripetal_t_vector(_vecs(args[1])))
    if name == "linear_distances":
        return list(linear_distances(_vecs(args[1])))
    if name == "chord_length":
        return chord_length(_vecs(args[1]))
    if name == "arc_t_vector":
        return list(arc_t_vector(_vecs(args[1])))
    if name == "arc_distances":
        return list(arc_distances(_vecs(args[1])))
    if name == "estimate_tangents":
        return [list(v) for v in estimate_tangents(_vecs(args[1]), args[2], bool(args[3]))]
    if name == "estimate_end_tangent_magnitude":
        return list(estimate_end_tangent_magnitude(_vecs(args[1]), args[2]))
    if name == "tangents_3_point_interpolation":
        return [list(v) for v in tangents_3_point_interpolation(_vecs(args[1]), args[2], bool(args[3]))]
    if name == "tangents_5_point_interpolation":
        return [list(v) for v in tangents_5_point_interpolation(_vecs(args[1]), bool(args[2]))]
    if name == "finite_difference_interpolation":
        return [list(v) for v in finite_difference_interpolation(_vecs(args[1]), bool(args[2]))]
    if name == "cardinal_interpolation":
        t = args[2]
        if isinstance(t, str):
            t = _num(t)
        return [list(v) for v in cardinal_interpolation(_vecs(args[1]), t)]
    raise AssertionError(name)


def python_expected(c: dict):
    try:
        return _norm(_dispatch(c["fn_name"], c["args"]))
    except Exception as e:
        return {"error": type(e).__name__}


def test_parametrize_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
