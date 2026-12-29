# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: construct3d upstream (5e3dc6c95) against Rust."""

from __future__ import annotations

import math
import random

from ezdxf.math import (
    BarycentricCoordinates,
    Matrix44,
    Plane,
    PlaneLocationState,
    Vec3,
    X_AXIS,
    Y_AXIS,
    Z_AXIS,
    bending_angle,
    best_fit_normal,
    basic_transformation,
    distance_point_line_3d,
    has_matrix_3d_stretching,
    inscribe_circle_tangent_length,
    intersection_line_line_3d,
    intersection_line_polygon_3d,
    intersection_ray_polygon_3d,
    is_face_normal_pointing_outwards,
    is_planar_face,
    is_vertex_order_ccw_3d,
    linear_vertex_spacing,
    normal_vector_3p,
    safe_normal_vector,
    spherical_envelope,
    split_polygon_by_plane,
    subdivide_face,
    subdivide_ngons,
)
from ezdxf.math.construct3d import (
    any_vertex_inside_face,
    front_faces_intersect_face_normal,
)

from ._bridge import assert_parity

rnd = random.Random(1234)

CASES: list[dict] = []


def case(op: str, *args) -> None:
    CASES.append({"id": f"{op}:{len(CASES)}", "fn": "construct3d_upstream", "args": [op, *args]})


def _s(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return x


def _num(x):
    if isinstance(x, str):
        if x == "nan":
            return float("nan")
        if x == "inf":
            return float("inf")
        if x == "-inf":
            return float("-inf")
    return x


def _nums(v):
    if isinstance(v, list):
        return [_nums(x) for x in v]
    if isinstance(v, tuple):
        return tuple(_nums(x) for x in v)
    return _num(v)


def _norm(o):
    if isinstance(o, float):
        if math.isnan(o):
            return "nan"
        if math.isinf(o):
            return "inf" if o > 0 else "-inf"
        return o
    if isinstance(o, (list, tuple)):
        return [_norm(x) for x in o]
    return o


def _v3(v):
    v = _nums(v)
    return Vec3(float(v[0]), float(v[1]), float(v[2]))


def _vec(v):
    return _norm([v.x, v.y, v.z])


def _pts(v):
    return [_v3(p) for p in _nums(v)]


def _mat(v):
    return Matrix44(_nums(v))


def rv(scale=5.0):
    return [_s(rnd.uniform(-scale, scale)) for _ in range(3)]


SPECIAL = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [-1.0, 0.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, -1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 2.0, -3.0],
    [1e-12, 0.0, 0.0],
    [0.0, 1e-12, 0.0],
    [0.0, 0.0, 1e-12],
    [1e308, 0.0, 0.0],
    [0.0, 1e308, 0.0],
    [0.0, 0.0, 1e308],
    [1e-300, 1e-300, 1.0],
    [3.0, 4.0, 12.0],
    [0.5, 0.5, 0.5],
    [1e9, 2e9, 3e9],
    [1e-9, 2e-9, 3e-9],
    ["nan", 0.0, 0.0],
    [0.0, "nan", 0.0],
    [0.0, 0.0, "nan"],
    ["inf", 0.0, 0.0],
    [0.0, "inf", 0.0],
    [0.0, 0.0, "inf"],
    ["-inf", 0.0, 0.0],
    [0.0, "-inf", 0.0],
    [0.0, 0.0, "-inf"],
    ["nan", "nan", "nan"],
    ["inf", "-inf", "nan"],
]


# --- is_planar_face ---
FACES = [
    [],
    [[0, 0, 0]],
    [[0, 0, 0], [1, 0, 0]],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0]],
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 0]],  # closed
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]],  # collinear
    [[0, 0, 0], [0, 0, 0], [1, 1, 1], [2, 0, 0]],  # coincident
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 1]],  # not planar
    [[0, 0, 0], [1, 0, 0], [1, 1, 0.000000001], [0, 1, 0]],  # near planar
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [1, 1, 0]],  # collinear edge then turn
    [[0, 0, 0], [1, 0, 0], [2, 0, 0]],  # collinear 3
    [[1, 2, 3], [1, 2, 3], [1, 2, 3]],  # all same
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0.5, 0.5, 0]],  # concave-ish in plane
]
for f in FACES:
    case("is_planar_face", f, 1e-9)
    case("is_planar_face", f, 0.0)
    case("is_planar_face", f, 1e-6)
# random faces
for _ in range(20):
    n = rnd.randint(3, 7)
    face = [rv() for _ in range(n)]
    case("is_planar_face", face, 1e-9)
# nan/inf in vertices
for bad in [["nan", 0.0, 0.0], ["inf", 0.0, 0.0], ["-inf", 0.0, 0.0], [0.0, "nan", 1.0], [0.0, "inf", 1.0]]:
    case("is_planar_face", [[0,0,0],[1,0,0],bad], 1e-9)
    case("is_planar_face", [bad,[1,0,0],[0,1,0]], 1e-9)
# bad abs_tol
case("is_planar_face", [[0,0,0],[1,0,0],[0,1,0]], "nan")
case("is_planar_face", [[0,0,0],[1,0,0],[0,1,0]], "inf")
case("is_planar_face", [[0,0,0],[1,0,0],[0,1,0]], -1.0)

# --- subdivide_face ---
SUB_FACES = [
    [[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
    [[0,0,0],[1,0,0],[0,1,0]],
    [[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,0]], # closed
    [[0,0,0],[2,0,0],[2,2,0],[0,2,0]],
    [[1,2,3],[4,2,3],[4,5,3],[1,5,3]],
]
for f in SUB_FACES:
    case("subdivide_face", f, True)
    case("subdivide_face", f, False)
case("subdivide_face", [], True)
case("subdivide_face", [[0,0,0],[1,0,0]], True)
case("subdivide_face", [[0,0,0],[0,0,0],[0,0,0]], True)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("subdivide_face", [[0,0,0],[1,0,0],bad,[0,1,0]], True)

# --- subdivide_ngons ---
NGONS = [
    [[[0,0,0],[1,0,0],[1,1,0],[0,1,0]]],
    [[[0,0,0],[1,0,0],[0,1,0]]],
    [[[0,0,0],[2,0,0],[2,1,0],[1,2,0],[0,1,0]]], # convex pentagon
    [[[0,0,0],[3,0,0],[3,1,0],[1,1,0],[1,2,0],[0,2,0]]], # concave
    [[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,0]]], # closed
    [[[0,0,0],[1,0,0],[1,1,0],[0,1,0]], [[0,0,0],[1,0,0],[0,1,0]]],
]
for faces in NGONS:
    case("subdivide_ngons", faces, 4)
    case("subdivide_ngons", faces, 3)
case("subdivide_ngons", [[[0,0,0],[1,0,0],[1,1,0],[0,1,0]]], 2) # error
case("subdivide_ngons", [[[0,0,0],[1,0,0]]], 4) # small face passes through
case("subdivide_ngons", [], 4)
# degenerate face > max_vertex_count
case("subdivide_ngons", [[[0,0,0],[1,0,0],[2,0,0],[3,0,0]]], 3)
for bad in [["nan",0,0],["inf",0,0]]:
    case("subdivide_ngons", [[[0,0,0],[1,0,0],bad,[0,1,0]]], 3)

# --- normal_vector_3p ---
TRI_PTS = [
    ([0,0,0],[1,0,0],[0,1,0]),
    ([0,0,0],[0,1,0],[1,0,0]),
    ([1,2,3],[4,6,3],[1,7,3]),
    ([0,0,0],[1,0,0],[2,0,0]), # collinear
    ([0,0,0],[0,0,0],[0,0,0]), # coincident
    ([0,0,0],[1,0,0],[1,0,0]), # coincident edge
    ([1e308,0,0],[0,1e308,0],[0,0,1e308]),
]
for a,b,c in TRI_PTS:
    case("normal_vector_3p", a,b,c)
for _ in range(15):
    case("normal_vector_3p", rv(), rv(), rv())
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("normal_vector_3p", bad,[1,0,0],[0,1,0])
    case("normal_vector_3p", [0,0,0],bad,[0,1,0])
    case("normal_vector_3p", [0,0,0],[1,0,0],bad)

# --- safe_normal_vector ---
SAFE_FACES = [
    [[0,0,0],[1,0,0],[0,1,0]],
    [[0,0,0],[1,0,0],[2,0,0],[1,1,0]], # first 3 collinear, whole not
    [[0,0,0],[1,0,0],[2,0,0],[3,0,0]], # all collinear
    [[0,0,0],[0,0,0],[0,0,0]],
    [[0,0,0],[1,0,0]], # too few
    [],
    [[0,0,0],[1,0,0],[0,1,0],[0,0,1]],
]
for f in SAFE_FACES:
    case("safe_normal_vector", f)
for _ in range(10):
    case("safe_normal_vector", [rv() for _ in range(rnd.randint(3,6))])
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("safe_normal_vector", [bad,[1,0,0],[0,1,0]])
    case("safe_normal_vector", [[0,0,0],[1,0,0],[2,0,0],bad])

# --- best_fit_normal ---
BFN_FACES = [
    [[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
    [[0,0,0],[1,0,0],[0,1,0]],
    [[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,0]], # closed
    [[0,0,0],[1,0,0],[2,0,0]], # collinear
    [[0,0,0],[0,0,0],[0,0,0]],
    [[0,0,0],[1,0,0]], # too few
    [],
    [[0,0,0],[1,0,0],[0.5,0.5,0.1],[0,1,0]], # not perfectly planar
    [[1e6,1e6,0],[1e6+1,1e6,0],[1e6+1,1e6+1,0],[1e6,1e6+1,0]], # large coords
    [[1e-9,0,0],[0,1e-9,0],[0,0,1e-9]],
]
for f in BFN_FACES:
    case("best_fit_normal", f)
for _ in range(15):
    n = rnd.randint(3, 8)
    case("best_fit_normal", [rv() for _ in range(n)])
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("best_fit_normal", [[0,0,0],[1,0,0],bad])
    case("best_fit_normal", [bad,[1,0,0],[0,1,0]])

# --- distance_point_line_3d ---
DPL = [
    ([1,1,0],[0,0,0],[2,0,0]),
    ([1,0,0],[0,0,0],[2,0,0]), # on line
    ([0,0,0],[0,0,0],[0,0,0]), # zero length
    ([1,2,3],[5,5,5],[5,5,5]), # zero length
    ([0,0,1],[0,0,0],[1,0,0]),
    ([1e6,1e6+1,0],[1e6,1e6,0],[1e6+2,1e6,0]),
]
for p,s,e in DPL:
    case("distance_point_line_3d", p,s,e)
for _ in range(10):
    case("distance_point_line_3d", rv(), rv(), rv())
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("distance_point_line_3d", bad,[0,0,0],[1,0,0])
    case("distance_point_line_3d", [1,1,0],bad,[1,0,0])
    case("distance_point_line_3d", [1,1,0],[0,0,0],bad)
# near-equal endpoints (Python raises only when length==0)
case("distance_point_line_3d", [1,1,0],[0,0,0],[1e-16,0,0])
case("distance_point_line_3d", [1,1,0],[0,0,0],[1e-300,0,0])

# --- intersection_line_line_3d ---
LL = [
    ([[0,0,0],[2,2,0]], [[0,2,0],[2,0,0]]), # cross
    ([[0,0,0],[1,1,0]], [[0,2,0],[2,0,0]]), # virtual only
    ([[0,0,0],[1,0,0]], [[0,1,0],[1,1,0]]), # parallel
    ([[0,0,0],[1,0,0]], [[0,1,1],[1,1,1]]), # skew/parallel in z
    ([[0,0,0],[2,0,0]], [[1,-1,0],[1,1,0]]), # T
    ([[0,0,0],[0,0,0]], [[1,1,0],[2,2,0]]), # zero length
    ([[0,0,0],[1,1,1]], [[0,1,0],[1,0,1]]), # 3d
    ([[0,0,0],[1,0,0]], [[2,0,0],[3,0,0]]), # collinear disjoint
    ([[0,0,0],[2,0,0]], [[1,0,0],[3,0,0]]), # collinear overlap
]
for l1,l2 in LL:
    case("intersection_line_line_3d", l1, l2, True, 1e-10)
    case("intersection_line_line_3d", l1, l2, False, 1e-10)
# bad line sizes
case("intersection_line_line_3d", [[0,0,0]], [[0,0,0],[1,1,1]], True, 1e-10)
case("intersection_line_line_3d", [[0,0,0],[1,1,1]], [[0,0,0]], True, 1e-10)
case("intersection_line_line_3d", [[0,0,0],[1,1,1],[2,2,2]], [[0,0,0],[1,1,1]], True, 1e-10)
# bad abs_tol
case("intersection_line_line_3d", [[0,0,0],[1,0,0]], [[0,1,0],[1,0,0]], True, -1.0)
case("intersection_line_line_3d", [[0,0,0],[1,0,0]], [[0,1,0],[1,0,0]], True, "nan")
case("intersection_line_line_3d", [[0,0,0],[1,0,0]], [[0,1,0],[1,0,0]], True, "inf")
# nan/inf
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("intersection_line_line_3d", [[0,0,0],bad], [[0,1,0],[1,0,0]], True, 1e-10)
    case("intersection_line_line_3d", [[0,0,0],[1,0,0]], [bad,[1,0,0]], True, 1e-10)

# --- basic_transformation ---
BT = [
    ([0,0,0],[1,1,1],0.0),
    ([1,2,3],[1,1,1],0.0),
    ([0,0,0],[2,3,4],0.0),
    ([0,0,0],[1,1,1],math.pi/2),
    ([5,6,7],[2,2,1],math.pi/4),
    ([-1,-2,-3],[-1,1,2],-1.0),
    ([0,0,0],[0,0,0],0.0),
    ([1e6,0,0],[1,1,1],0.0),
]
for m,s,z in BT:
    case("basic_transformation", m, s, _s(z))
for _ in range(10):
    case("basic_transformation", rv(), [abs(x)+0.1 for x in rv()], _s(rnd.uniform(-math.pi, math.pi)))
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("basic_transformation", bad,[1,1,1],0.0)
    case("basic_transformation", [0,0,0],bad,0.0)
case("basic_transformation", [0,0,0],[1,1,1],"nan")
case("basic_transformation", [0,0,0],[1,1,1],"inf")
case("basic_transformation", [0,0,0],[1,1,1],"-inf")

# --- Plane ---
# constructor
for n,d in [([0,0,1],0.0),([0,0,1],5.0),([0,0,-1],-2.0),([2,0,0],3.0),([1,1,1],1.0)]:
    case("plane_new", n, _s(d))
# bad constructor
case("plane_new", [0,0,0], 0.0)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0],[0,"nan",1],[0,"inf",1],[0,0,"nan"]]:
    case("plane_new", bad, 0.0)
case("plane_new", [0,0,1], "nan")
case("plane_new", [0,0,1], "inf")
case("plane_new", [0,0,1], "-inf")

# from_3p
PLANE3P = [
    ([0,0,0],[1,0,0],[0,1,0]),
    ([0,0,1],[1,0,1],[0,1,1]),
    ([0,0,0],[1,0,0],[2,0,0]), # collinear
    ([0,0,0],[0,0,0],[0,0,0]), # coincident
    ([1,2,3],[4,5,6],[7,8,9]), # collinear-ish
    ([0,0,0],[1,0,0],[0,0,1]),
]
for a,b,c in PLANE3P:
    case("plane_from_3p", a,b,c)
for _ in range(10):
    case("plane_from_3p", rv(), rv(), rv())
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_from_3p", bad,[1,0,0],[0,1,0])
    case("plane_from_3p", [0,0,0],bad,[0,1,0])
    case("plane_from_3p", [0,0,0],[1,0,0],bad)

# from_vector
for v in [[0,0,1],[0,0,5],[1,2,3],[-1,0,0],[0,0,0],[1e-12,0,0]]:
    case("plane_from_vector", v)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_from_vector", bad)

# copy / eq / properties
case("plane_copy", [0,0,1], 5.0)
case("plane_eq", [0,0,1], 5.0, [0,0,1], 5.0)
case("plane_eq", [0,0,1], 5.0, [0,0,-1], -5.0)
case("plane_eq", [0,0,1], 5.0, [0,0,1], 4.0)
case("plane_props", [0,0,2], 3.0)

# signed_distance_to / distance_to / is_coplanar_vertex
PLANES = [([0,0,1],0.0), ([0,0,1],5.0), ([1,0,0],-2.0), ([1,1,1],1.0)]
PTS = [[0,0,0],[0,0,5],[0,0,-1],[1,2,3],[1e6,0,0]]
for n,d in PLANES:
    for p in PTS:
        case("plane_signed_distance_to", n,d, p)
        case("plane_distance_to", n,d, p)
        case("plane_is_coplanar_vertex", n,d, p, 1e-9)
        case("plane_is_coplanar_vertex", n,d, p, 0.0)
        case("plane_is_coplanar_vertex", n,d, p, 1e-6)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_signed_distance_to", [0,0,1],0.0, bad)
    case("plane_distance_to", [0,0,1],0.0, bad)
    case("plane_is_coplanar_vertex", [0,0,1],0.0, bad, 1e-9)
case("plane_is_coplanar_vertex", [0,0,1],0.0, [0,0,0], "nan")
case("plane_is_coplanar_vertex", [0,0,1],0.0, [0,0,0], "inf")
case("plane_is_coplanar_vertex", [0,0,1],0.0, [0,0,0], -1.0)

# is_coplanar_plane
case("plane_is_coplanar_plane", [0,0,1],0.0, [0,0,1],0.0, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],5.0, [0,0,1],5.0, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],5.0, [0,0,-1],-5.0, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],5.0, [0,0,-1],5.0, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],0.0, [0,1,0],0.0, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],0.0, [0,0,1],1e-10, 1e-9)
case("plane_is_coplanar_plane", [0,0,1],0.0, [0,0,1],1e-10, 1e-12)
for bad in ["nan","inf",-1.0]:
    case("plane_is_coplanar_plane", [0,0,1],0.0, [0,0,1],0.0, bad)

# intersect_line
IL = [
    ([0,0,1],0.0, [0,0,-1],[0,0,1], True, 1e-9),
    ([0,0,1],0.0, [0,0,1],[0,0,2], True, 1e-9),
    ([0,0,1],0.0, [1,0,0],[0,1,0], True, 1e-9), # coplanar
    ([0,0,1],0.0, [1,0,0],[0,1,0], False, 1e-9), # coplanar rejected
    ([0,0,1],0.0, [0,0,0],[1,0,1], True, 1e-9), # start on plane
    ([0,0,1],0.0, [0,0,0],[1,0,1], False, 1e-9), # start on plane rejected
    ([0,0,1],0.0, [1,0,1],[0,0,0], False, 1e-9), # end on plane rejected
    ([0,0,1],1.0, [0,0,0],[0,0,2], True, 1e-9),
    ([0,0,1],0.0, [0,0,-1],[0,0,-2], True, 1e-9), # same side
    ([1,0,0],0.0, [-1,0,0],[1,0,0], True, 1e-9),
]
for args in IL:
    case("plane_intersect_line", *args)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_intersect_line", [0,0,1],0.0, bad,[0,0,1], True, 1e-9)
    case("plane_intersect_line", [0,0,1],0.0, [0,0,-1],bad, True, 1e-9)
case("plane_intersect_line", [0,0,1],0.0, [0,0,-1],[0,0,1], True, "nan")
case("plane_intersect_line", [0,0,1],0.0, [0,0,-1],[0,0,1], True, "inf")
case("plane_intersect_line", [0,0,1],0.0, [0,0,-1],[0,0,1], True, -1.0)

# intersect_ray
IR = [
    ([0,0,1],0.0, [0,0,-1],[0,0,1]),
    ([0,0,1],0.0, [0,0,1],[0,0,1]),
    ([0,0,1],0.0, [1,0,0],[1,0,0]), # parallel
    ([0,0,1],0.0, [0,0,0],[1,0,0]), # coplanar origin
    ([0,0,1],5.0, [0,0,0],[0,0,1]),
    ([0,0,1],5.0, [0,0,0],[0,0,-1]),
]
for args in IR:
    case("plane_intersect_ray", *args)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_intersect_ray", [0,0,1],0.0, bad,[0,0,1])
    case("plane_intersect_ray", [0,0,1],0.0, [0,0,-1],bad)

# vertex_location_state
for p in [[0,0,0],[0,0,1],[0,0,-1],[0,0,1e-10],[0,0,-1e-10]]:
    case("plane_vertex_location_state", [0,0,1],0.0, p, 1e-9)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("plane_vertex_location_state", [0,0,1],0.0, bad, 1e-9)
case("plane_vertex_location_state", [0,0,1],0.0, [0,0,0], "nan")
case("plane_vertex_location_state", [0,0,1],0.0, [0,0,0], -1.0)

# --- split_polygon_by_plane ---
SPLIT_POLYS = [
    [[0,0,0],[2,0,0],[2,2,0],[0,2,0]], # spans
    [[0,0,1],[2,0,1],[2,2,1]], # front
    [[0,0,-1],[2,0,-1],[2,2,-1]], # back
    [[0,0,0],[2,0,0],[1,2,0]], # coplanar
    [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], # coplanar quad
    [[0,0,-1],[1,0,-1],[0.5,1,1]], # spans through vertex/edge
    [[0,0,-1],[2,0,-1],[1,2,1]], # spans
]
for poly in SPLIT_POLYS:
    case("split_polygon_by_plane", poly, [0,0,1], 0.0, True, 1e-9)
    case("split_polygon_by_plane", poly, [0,0,1], 0.0, False, 1e-9)
    case("split_polygon_by_plane", poly, [0,0,-1], 0.0, True, 1e-9)
# bad plane / bad poly
case("split_polygon_by_plane", [[0,0,0],[1,0,0]], [0,0,1], 0.0, True, 1e-9) # too few
case("split_polygon_by_plane", [], [0,0,1], 0.0, True, 1e-9)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("split_polygon_by_plane", [[0,0,0],[1,0,0],bad], [0,0,1], 0.0, True, 1e-9)
case("split_polygon_by_plane", [[0,0,0],[1,0,0],[0,1,0]], [0,0,1], 0.0, True, "nan")
case("split_polygon_by_plane", [[0,0,0],[1,0,0],[0,1,0]], [0,0,1], 0.0, True, "inf")
case("split_polygon_by_plane", [[0,0,0],[1,0,0],[0,1,0]], [0,0,1], 0.0, True, -1.0)
# plane through edge / vertex
case("split_polygon_by_plane", [[0,0,-1],[1,0,0],[0,1,1]], [0,0,1], 0.0, True, 1e-9)
case("split_polygon_by_plane", [[0,0,0],[1,0,0],[0,1,1]], [0,0,1], 0.0, True, 1e-9)

# --- intersection_line_polygon_3d ---
POLY = [[0,0,0],[2,0,0],[2,2,0],[0,2,0]]
ILP = [
    ([1,1,-1],[1,1,1], POLY, True, True, 1e-9),
    ([1,1,1],[1,1,2], POLY, True, True, 1e-9), # miss
    ([0,0,-1],[0,0,1], POLY, True, True, 1e-9), # boundary
    ([0,0,-1],[0,0,1], POLY, True, False, 1e-9), # boundary rejected
    ([1,0,-1],[1,0,1], POLY, True, True, 1e-9), # edge
    ([1,0,-1],[1,0,1], POLY, True, False, 1e-9),
    ([3,3,-1],[3,3,1], POLY, True, True, 1e-9), # outside
    ([1,1,0],[2,2,0], POLY, True, True, 1e-9), # coplanar
    ([1,1,0],[2,2,0], POLY, False, True, 1e-9),
    ([0,0,0],[1,0,0],[2,0,0]), # degenerate polygon? use as polygon below
]
for a in ILP[:9]:
    case("intersection_line_polygon_3d", *a)
# degenerate polygon
case("intersection_line_polygon_3d", [0,0,-1],[0,0,1], [[0,0,0],[1,0,0],[2,0,0]], True, True, 1e-9)
case("intersection_line_polygon_3d", [0,0,-1],[0,0,1], [[0,0,0],[1,0,0]], True, True, 1e-9)
case("intersection_line_polygon_3d", [0,0,-1],[0,0,1], [], True, True, 1e-9)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("intersection_line_polygon_3d", bad,[1,1,1], POLY, True, True, 1e-9)
    case("intersection_line_polygon_3d", [1,1,-1],bad, POLY, True, True, 1e-9)
    case("intersection_line_polygon_3d", [1,1,-1],[1,1,1], [[0,0,0],[1,0,0],bad], True, True, 1e-9)
case("intersection_line_polygon_3d", [1,1,-1],[1,1,1], POLY, True, True, "nan")
case("intersection_line_polygon_3d", [1,1,-1],[1,1,1], POLY, True, True, "inf")
case("intersection_line_polygon_3d", [1,1,-1],[1,1,1], POLY, True, True, -1.0)

# --- intersection_ray_polygon_3d ---
IRP = [
    ([1,1,-1],[0,0,1], POLY, True, 1e-9),
    ([1,1,1],[0,0,1], POLY, True, 1e-9), # away
    ([0,0,-1],[0,0,1], POLY, True, 1e-9), # boundary
    ([0,0,-1],[0,0,1], POLY, False, 1e-9),
    ([3,3,-1],[0,0,1], POLY, True, 1e-9),
    ([1,1,0],[1,0,0], POLY, True, 1e-9), # coplanar ray
    ([1,1,-1],[0,0,0], POLY, True, 1e-9), # zero direction
]
for a in IRP:
    case("intersection_ray_polygon_3d", *a)
case("intersection_ray_polygon_3d", [0,0,-1],[0,0,1], [[0,0,0],[1,0,0],[2,0,0]], True, 1e-9)
case("intersection_ray_polygon_3d", [0,0,-1],[0,0,1], [[0,0,0],[1,0,0]], True, 1e-9)
case("intersection_ray_polygon_3d", [0,0,-1],[0,0,1], [], True, 1e-9)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("intersection_ray_polygon_3d", bad,[0,0,1], POLY, True, 1e-9)
    case("intersection_ray_polygon_3d", [1,1,-1],bad, POLY, True, 1e-9)
    case("intersection_ray_polygon_3d", [1,1,-1],[0,0,1], [[0,0,0],[1,0,0],bad], True, 1e-9)
case("intersection_ray_polygon_3d", [1,1,-1],[0,0,1], POLY, True, "nan")
case("intersection_ray_polygon_3d", [1,1,-1],[0,0,1], POLY, True, "inf")
case("intersection_ray_polygon_3d", [1,1,-1],[0,0,1], POLY, True, -1.0)

# --- BarycentricCoordinates ---
TRIS = [
    ([0,0,0],[5,0,0],[0,5,0]),
    ([0,0,0],[1,0,0],[0,1,0]),
    ([0,0,0],[1,0,0],[2,0,0]), # degenerate
    ([1,1,1],[1,1,1],[2,2,2]), # degenerate
    ([0,0,0],[0,0,0],[0,0,0]), # degenerate
    ([1,2,3],[4,6,3],[1,7,3]),
    ([0,0,0],[1e-12,0,0],[0,1e-12,0]), # very small
    ([0,0,0],[1e6,0,0],[0,1e6,0]), # large
]
BPTS = [[0,0,0],[5,0,0],[0,5,0],[1,1,0],[2,2,0],[-1,-1,0],[0.5,0.5,0],[1,2,3],[10,-5,0]]
for a,b,c in TRIS:
    for p in BPTS[:5]:
        case("barycentric_from_cartesian", a,b,c, p)
    for bary in [[1,0,0],[0,1,0],[0,0,1],[1/3,1/3,1/3],[0.5,0.25,0.25],[-0.5,1.0,0.5],[2,-1,0]]:
        case("barycentric_to_cartesian", a,b,c, bary)
# nan/inf
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("barycentric_from_cartesian", bad,[1,0,0],[0,1,0],[0,0,0])
    case("barycentric_from_cartesian", [0,0,0],bad,[0,1,0],[0,0,0])
    case("barycentric_from_cartesian", [0,0,0],[1,0,0],bad,[0,0,0])
    case("barycentric_from_cartesian", [0,0,0],[1,0,0],[0,1,0],bad)
    case("barycentric_to_cartesian", bad,[1,0,0],[0,1,0],[1,0,0])
    case("barycentric_to_cartesian", [0,0,0],[1,0,0],[0,1,0],bad)

# --- linear_vertex_spacing ---
for start,end,count in [
    ([0,0,0],[4,0,0],5),
    ([0,0,0],[4,0,0],2),
    ([0,0,0],[4,0,0],1),
    ([0,0,0],[4,0,0],0),
    ([0,0,0],[4,0,0],-1),
    ([1,1,1],[1,1,1],5),
    ([0,0,0],[1,2,3],7),
    ([0,0,0],[1,0,0],3),
    ([5,0,0],[-5,0,0],4),
]:
    case("linear_vertex_spacing", start, end, count)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("linear_vertex_spacing", bad,[1,0,0],5)
    case("linear_vertex_spacing", [0,0,0],bad,5)

# --- has_matrix_3d_stretching ---
def mat16(m):
    return list(m)

case("has_matrix_3d_stretching", mat16(Matrix44()))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(2, 2, 2)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(2, 1, 1)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(1, 2, 1)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(1, 1, 2)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(1e6, 1e6, 1e6)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(1, 1, 1) @ Matrix44.z_rotate(0.7)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(2, 3, 4)))
case("has_matrix_3d_stretching", mat16(Matrix44.scale(-1, -1, -1)))
# non-finite directions
case("has_matrix_3d_stretching", ["nan"] * 16)
case("has_matrix_3d_stretching", ["inf"] * 16)
case("has_matrix_3d_stretching", ["-inf"] * 16)

# --- spherical_envelope ---
SEPTS = [
    [[0,0,0]],
    [[1,2,3]],
    [[0,0,0],[2,0,0]],
    [[0,0,0],[2,0,0],[0,2,0],[0,0,2]],
    [[1,1,1],[1,1,1],[1,1,1]],
    [[-1,-1,-1],[1,1,1]],
]
for pts in SEPTS:
    case("spherical_envelope", pts)
case("spherical_envelope", [])
for _ in range(10):
    n = rnd.randint(1, 8)
    case("spherical_envelope", [rv() for _ in range(n)])
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("spherical_envelope", [bad])
    case("spherical_envelope", [[0,0,0],bad])

# --- inscribe_circle_tangent_length ---
for d1,d2,r in [
    ([1,0,0],[0,1,0],1.0),
    ([1,0,0],[1,0,0],1.0),
    ([1,0,0],[-1,0,0],1.0),
    ([1,0,0],[1,1,0],2.5),
    ([0,0,1],[0,1,1],3.0),
    ([1,0,0],[0,1,0],0.0),
    ([1,0,0],[0,1,0],-2.0),
]:
    case("inscribe_circle_tangent_length", d1,d2,_s(r))
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("inscribe_circle_tangent_length", bad,[0,1,0],1.0)
    case("inscribe_circle_tangent_length", [1,0,0],bad,1.0)
case("inscribe_circle_tangent_length", [1,0,0],[0,1,0],"nan")
case("inscribe_circle_tangent_length", [1,0,0],[0,1,0],"inf")
case("inscribe_circle_tangent_length", [1,0,0],[0,1,0],"-inf")
case("inscribe_circle_tangent_length", [0,0,0],[0,1,0],1.0)
case("inscribe_circle_tangent_length", [1,0,0],[0,0,0],1.0)

# --- bending_angle ---
BA = [
    ([1,0,0],[0,1,0],[0,0,1]),
    ([1,0,0],[0,1,0],[0,0,-1]),
    ([1,0,0],[1,0,0],[0,0,1]),
    ([1,0,0],[-1,0,0],[0,0,1]),
    ([1,0,0],[1,1,0],[0,0,1]),
    ([1,0,0],[0,1,0],[1,0,0]), # normal not parallel to cross
]
for d1,d2,n in BA:
    case("bending_angle", d1,d2,n)
# default normal (Z_AXIS)
for d1,d2 in [([1,0,0],[0,1,0]),([1,0,0],[-1,0,0]),([1,0,0],[1,0,0])]:
    case("bending_angle_default", d1,d2)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("bending_angle", bad,[0,1,0],[0,0,1])
    case("bending_angle", [1,0,0],bad,[0,0,1])
    case("bending_angle", [1,0,0],[0,1,0],bad)
case("bending_angle", [0,0,0],[0,1,0],[0,0,1])
case("bending_angle", [1,0,0],[0,0,0],[0,0,1])
case("bending_angle", [1,0,0],[0,1,0],[0,0,0])

# --- is_face_normal_pointing_outwards / front_faces_intersect_face_normal ---
# simple tetrahedron-like faces: normals pointing outwards
tetra = [
    [[0,0,0],[1,0,0],[0,1,0]], # base (normal -z)
    [[0,0,0],[0,0,1],[1,0,0]],
    [[0,0,0],[0,1,0],[0,0,1]],
    [[1,0,0],[0,0,1],[0,1,0]],
]
# inverted base
tetra_inv = [
    [[0,0,0],[0,1,0],[1,0,0]], # base inverted
    [[0,0,0],[0,0,1],[1,0,0]],
    [[0,0,0],[0,1,0],[0,0,1]],
    [[1,0,0],[0,0,1],[0,1,0]],
]
for i, face in enumerate(tetra):
    case("is_face_normal_pointing_outwards", tetra, face, 1e-9)
    case("front_faces_intersect_face_normal", tetra, face, 1e-9)
for i, face in enumerate(tetra_inv):
    case("is_face_normal_pointing_outwards", tetra_inv, face, 1e-9)
# bad cases
case("is_face_normal_pointing_outwards", tetra, [[0,0,0],[1,0,0]], 1e-9)
case("front_faces_intersect_face_normal", tetra, [[0,0,0],[1,0,0]], 1e-9)
case("is_face_normal_pointing_outwards", [], [[0,0,0],[1,0,0],[0,1,0]], 1e-9)
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("is_face_normal_pointing_outwards", tetra, [bad,[1,0,0],[0,1,0]], 1e-9)
    case("is_face_normal_pointing_outwards", [[bad,[1,0,0],[0,0,1]]], [[0,0,0],[1,0,0],[0,1,0]], 1e-9)
case("is_face_normal_pointing_outwards", tetra, tetra[0], "nan")
case("is_face_normal_pointing_outwards", tetra, tetra[0], "inf")
case("is_face_normal_pointing_outwards", tetra, tetra[0], -1.0)

# --- is_vertex_order_ccw_3d ---
CCW = [
    ([[0,0,0],[1,0,0],[1,1,0],[0,1,0]], [0,0,1]),
    ([[0,0,0],[0,1,0],[1,1,0],[1,0,0]], [0,0,1]), # cw
    ([[0,0,0],[1,0,0],[1,1,0],[0,1,0]], [0,0,-1]), # reversed normal
    ([[0,0,0],[1,0,0],[0,0,1]], [0,-1,0]),
    ([[0,0,0],[0,0,1],[1,0,0]], [0,-1,0]),
]
for verts, normal in CCW:
    case("is_vertex_order_ccw_3d", verts, normal)
case("is_vertex_order_ccw_3d", [[0,0,0],[1,0,0]], [0,0,1]) # too few
case("is_vertex_order_ccw_3d", [[0,0,0],[1,0,0],[0,1,0]], [0,0,0]) # bad normal
for bad in [["nan",0,0],["inf",0,0],["-inf",0,0]]:
    case("is_vertex_order_ccw_3d", [[0,0,0],[1,0,0],bad], [0,0,1])
    case("is_vertex_order_ccw_3d", [[0,0,0],[1,0,0],[0,1,0]], bad)
# random
for _ in range(10):
    pts = [[rnd.uniform(-5,5), rnd.uniform(-5,5), 0.0] for _ in range(rnd.randint(3,7))]
    case("is_vertex_order_ccw_3d", pts, [0,0,1])
    case("is_vertex_order_ccw_3d", pts, [0,0,-1])

# --- any_vertex_inside_face ---
case("any_vertex_inside_face", [[0,0,0],[1,0,0],[0,1,0]])
case("any_vertex_inside_face", [[0,0,0],[2,0,0],[2,2,0],[0,2,0]])
for bad in [["nan",0,0],["inf",0,0]]:
    case("any_vertex_inside_face", [[0,0,0],[1,0,0],bad])


def _plane(n, d):
    return Plane(_v3(n), _num(d))


def _maybe_vec(v):
    if v is None:
        return None
    return _vec(v)


def _random_vector(scale: float) -> list[float]:
    return [rnd.uniform(-1, 1) * scale for _ in range(3)]


for _ in range(40):
    scale = rnd.choice([1e-3, 1.0, 1e3, 1e6])
    n1, d1, d2 = _random_vector(scale), _random_vector(scale), _random_vector(1.0)
    distance = rnd.uniform(-1, 1) * scale
    # The copy normalizes the normal vector again.
    case("plane_copy", n1, distance)
    # Only the absolute tolerance counts for the distance of coplanar planes.
    case("plane_is_coplanar_plane", n1, distance, n1, distance * (1 + 1e-10), 1e-9)
    case("plane_is_coplanar_plane", n1, distance, [-x for x in n1], -distance * (1 + 1e-10), 1e-9)
    # Without tolerance the last digit of the unit normals decides.
    z = rnd.uniform(-1, 1) * scale
    case("is_planar_face", [[*_random_vector(scale)[:2], z] for _ in range(6)], 0.0)
    # Angles are calculated from normalized vectors.
    case("bending_angle_default", [d1[0], d1[1], 0.0], [d2[0], d2[1], 0.0])
    case("inscribe_circle_tangent_length", d1, d2, distance)
    case("inscribe_circle_tangent_length", d1, [-x for x in d1], distance)


def python_expected(c: dict):
    op, a = c["args"][0], c["args"][1:]
    try:
        if op == "is_planar_face":
            return is_planar_face(_pts(a[0]), abs_tol=_num(a[1]))
        if op == "subdivide_face":
            return [[_vec(v) for v in face] for face in subdivide_face(_pts(a[0]), quads=bool(a[1]))]
        if op == "subdivide_ngons":
            faces = [_pts(f) for f in _nums(a[0])]
            return [[_vec(v) for v in face] for face in subdivide_ngons(faces, max_vertex_count=int(a[1]))]
        if op == "normal_vector_3p":
            return _vec(normal_vector_3p(_v3(a[0]), _v3(a[1]), _v3(a[2])))
        if op == "safe_normal_vector":
            return _vec(safe_normal_vector(_pts(a[0])))
        if op == "best_fit_normal":
            return _vec(best_fit_normal(_pts(a[0])))
        if op == "distance_point_line_3d":
            return _norm(distance_point_line_3d(_v3(a[0]), _v3(a[1]), _v3(a[2])))
        if op == "intersection_line_line_3d":
            r = intersection_line_line_3d(_pts(a[0]), _pts(a[1]), virtual=bool(a[2]), abs_tol=_num(a[3]))
            return _maybe_vec(r)
        if op == "basic_transformation":
            m = basic_transformation(move=_v3(a[0]), scale=_v3(a[1]), z_rotation=_num(a[2]))
            return _norm(list(m))
        if op == "plane_new":
            p = Plane(_v3(a[0]), _num(a[1]))
            return {"normal": _vec(p.normal), "distance": _norm(p.distance_from_origin)}
        if op == "plane_from_3p":
            p = Plane.from_3p(_v3(a[0]), _v3(a[1]), _v3(a[2]))
            return {"normal": _vec(p.normal), "distance": _norm(p.distance_from_origin)}
        if op == "plane_from_vector":
            p = Plane.from_vector(_v3(a[0]))
            return {"normal": _vec(p.normal), "distance": _norm(p.distance_from_origin)}
        if op == "plane_copy":
            p = _plane(a[0], a[1]).copy()
            return {"normal": _vec(p.normal), "distance": _norm(p.distance_from_origin)}
        if op == "plane_eq":
            return _plane(a[0], a[1]) == _plane(a[2], a[3])
        if op == "plane_props":
            p = _plane(a[0], a[1])
            return {"normal": _vec(p.normal), "distance": _norm(p.distance_from_origin), "vector": _vec(p.vector)}
        if op == "plane_signed_distance_to":
            return _norm(_plane(a[0], a[1]).signed_distance_to(_v3(a[2])))
        if op == "plane_distance_to":
            return _norm(_plane(a[0], a[1]).distance_to(_v3(a[2])))
        if op == "plane_is_coplanar_vertex":
            return _plane(a[0], a[1]).is_coplanar_vertex(_v3(a[2]), abs_tol=_num(a[3]))
        if op == "plane_is_coplanar_plane":
            return _plane(a[0], a[1]).is_coplanar_plane(_plane(a[2], a[3]), abs_tol=_num(a[4]))
        if op == "plane_intersect_line":
            r = _plane(a[0], a[1]).intersect_line(_v3(a[2]), _v3(a[3]), coplanar=bool(a[4]), abs_tol=_num(a[5]))
            return _maybe_vec(r)
        if op == "plane_intersect_ray":
            r = _plane(a[0], a[1]).intersect_ray(_v3(a[2]), _v3(a[3]))
            return _maybe_vec(r)
        if op == "plane_vertex_location_state":
            s = _plane(a[0], a[1]).vertex_location_state(_v3(a[2]), abs_tol=_num(a[3]))
            return int(s)
        if op == "split_polygon_by_plane":
            front, back = split_polygon_by_plane(_pts(a[0]), _plane(a[1], a[2]), coplanar=bool(a[3]), abs_tol=_num(a[4]))
            return {"front": [_vec(v) for v in front], "back": [_vec(v) for v in back]}
        if op == "intersection_line_polygon_3d":
            r = intersection_line_polygon_3d(_v3(a[0]), _v3(a[1]), _pts(a[2]), coplanar=bool(a[3]), boundary=bool(a[4]), abs_tol=_num(a[5]))
            return _maybe_vec(r)
        if op == "intersection_ray_polygon_3d":
            r = intersection_ray_polygon_3d(_v3(a[0]), _v3(a[1]), _pts(a[2]), boundary=bool(a[3]), abs_tol=_num(a[4]))
            return _maybe_vec(r)
        if op == "barycentric_from_cartesian":
            b = BarycentricCoordinates(_v3(a[0]), _v3(a[1]), _v3(a[2]))
            return _vec(b.from_cartesian(_v3(a[3])))
        if op == "barycentric_to_cartesian":
            b = BarycentricCoordinates(_v3(a[0]), _v3(a[1]), _v3(a[2]))
            return _vec(b.to_cartesian(_v3(a[3])))
        if op == "linear_vertex_spacing":
            return [_vec(v) for v in linear_vertex_spacing(_v3(a[0]), _v3(a[1]), int(a[2]))]
        if op == "has_matrix_3d_stretching":
            return has_matrix_3d_stretching(_mat(a[0]))
        if op == "spherical_envelope":
            center, radius = spherical_envelope(_pts(a[0]))
            return {"center": _vec(center), "radius": _norm(radius)}
        if op == "inscribe_circle_tangent_length":
            return _norm(inscribe_circle_tangent_length(_v3(a[0]), _v3(a[1]), _num(a[2])))
        if op == "bending_angle":
            return _norm(bending_angle(_v3(a[0]), _v3(a[1]), normal=_v3(a[2])))
        if op == "bending_angle_default":
            return _norm(bending_angle(_v3(a[0]), _v3(a[1])))
        if op == "any_vertex_inside_face":
            return _vec(any_vertex_inside_face(_pts(a[0])))
        if op == "front_faces_intersect_face_normal":
            faces = [_pts(f) for f in _nums(a[0])]
            return front_faces_intersect_face_normal(faces, _pts(a[1]), abs_tol=_num(a[2]))
        if op == "is_face_normal_pointing_outwards":
            faces = [_pts(f) for f in _nums(a[0])]
            return is_face_normal_pointing_outwards(faces, _pts(a[1]), abs_tol=_num(a[2]))
        if op == "is_vertex_order_ccw_3d":
            return is_vertex_order_ccw_3d(_pts(a[0]), _v3(a[1]))
        raise ValueError(op)
    except Exception as exc:
        return {"error": type(exc).__name__}


def test_construct3d_upstream_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
