# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: OCS/UCS/PassTroughUCS upstream (5e3dc6c95) against Rust."""

from __future__ import annotations

import math
import random

import numpy as np

from ezdxf.math import OCS, UCS, Matrix44, PassTroughUCS, Vec3, Z_AXIS
from ezdxf.math.ucs import _1_OVER_64, _Z_AXIS_ABS_TOL, _Z_AXIS_REL_TOL

from ._bridge import assert_parity

rnd = random.Random(42)

CASES: list[dict] = []


def case(op: str, *args) -> None:
    CASES.append({"id": f"{op}:{len(CASES)}", "fn": "ucs_upstream", "args": [op, *args]})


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


def _v(value):
    if isinstance(value, Vec3):
        return _norm([value.x, value.y, value.z])
    if isinstance(value, (list, tuple)):
        return [_norm(x) for x in value]
    return _norm(value)


def _v3(v):
    v = _nums(v)
    return Vec3(v[0], v[1], v[2])


def _pts(v):
    return [_v3(p) for p in _nums(v)]


def rv(scale=5.0):
    return [_s(rnd.uniform(-scale, scale)) for _ in range(3)]


SPECIAL = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, -1.0],
    [-1.0, 0.0, 0.0],
    [1.0, 1.0, 1.0],
    [0.01, 0.01, 1.0],
    [0.1, 0.2, 0.3],
    [-0.5, 2.0, -3.0],
    [1e-12, 0.0, 0.0],
    [1e308, 0.0, 0.0],
    [1e-300, 1e-300, 1.0],
    [3.0, 4.0, 12.0],
    [_1_OVER_64 - 1e-15, 0.0, 1.0],
    [_1_OVER_64, 0.0, 1.0],
    [0.0, _1_OVER_64 - 1e-15, 1.0],
    [0.0, _1_OVER_64, 1.0],
    [1e-9, 2e-9, 1.0],
    [1e-12, 0.0, 1.0],
    ["nan", 0.0, 1.0],
    ["inf", 0.0, 1.0],
    ["-inf", 0.0, 1.0],
    [0.0, "nan", 1.0],
    [0.0, "inf", 1.0],
    [0.0, 0.0, "nan"],
    [0.0, 0.0, "inf"],
    ["nan", "nan", "nan"],
]

# --- OCS ---
OCS_EXTRUSIONS = [
    [0.0, 0.0, 1.0],
    [0.0, 0.0, -1.0],
    [0.0, 0.0, 2.0],
    [0.0, 0.0, -5.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, -1.0, 0.0],
    [1.0, 1.0, 1.0],
    [0.1, 0.2, 0.3],
    [0.01, 0.01, 1.0],
    [0.0, 0.0, 0.0],  # null
    [1e-13, 0.0, 1.0],  # near z axis
    [0.0, 1e-13, 1.0],
    [1e-13, 1e-13, 1.0],
    [1e-9, 0.0, 1.0],
    [0.0, 1e-9, 1.0],
    [1e-8, 0.0, 1.0],
    [0.0, 1e-8, 1.0],
    [0.015624, 0.0, 1.0],  # just below 1/64
    [0.015625, 0.0, 1.0],  # exactly 1/64
    [0.015626, 0.0, 1.0],  # just above
    [0.0, 0.015624, 1.0],
    [0.0, 0.015625, 1.0],
    [0.0, 0.015626, 1.0],
    [0.015624, 0.015624, 1.0],
    [0.015625, 0.015624, 1.0],
    [0.015624, 0.015625, 1.0],
    [1e300, 0.0, 1.0],
    [0.0, 1e300, 1.0],
    [1e-300, 0.0, 1.0],
    [0.0, 1e-300, 1.0],
    [1e-300, 1e-300, 1.0],
    ["nan", 0.0, 1.0],
    [0.0, "nan", 1.0],
    [0.0, 0.0, "nan"],
    ["inf", 0.0, 1.0],
    ["-inf", 0.0, 1.0],
    [0.0, "inf", 1.0],
    [0.0, 0.0, "inf"],
    [0.0, 0.0, "-inf"],
    ["nan", "nan", "nan"],
    ["inf", "inf", 1.0],
]
for _ in range(20):
    OCS_EXTRUSIONS.append(rv())

OCS_POINTS = [
    [0.0, 0.0, 0.0],
    [1.0, 2.0, 3.0],
    [-1.5, 2.25, -3.75],
    [1e-12, 1e-12, 1e-12],
    [1e20, -1e20, 5.0],
    ["nan", 0.0, 0.0],
    ["inf", 0.0, 0.0],
    ["-inf", 0.0, 0.0],
    [0.0, "nan", 0.0],
    [0.0, 0.0, "inf"],
]
for _ in range(10):
    OCS_POINTS.append(rv())

for e in OCS_EXTRUSIONS:
    case("ocs_axes", e)
    for p in OCS_POINTS[:8]:
        case("ocs_from_wcs", e, p)
        case("ocs_to_wcs", e, p)
    case("ocs_points_from_wcs", e, OCS_POINTS[:5])
    case("ocs_points_to_wcs", e, OCS_POINTS[:5])
    case("ocs_points_from_wcs", e, [])  # empty
    case("ocs_points_to_wcs", e, [])
    case("ocs_points_from_wcs", e, [[1, 2, 3], ["nan", 0, 0], [4, 5, 6]])
    case("ocs_points_to_wcs", e, [[1, 2, 3], [0, "inf", 0]])

# --- UCS constructors ---
UCS_SPECS = [
    # origin, ux, uy, uz
    [[0, 0, 0], None, None, None],
    [[1, 2, 3], None, None, None],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1, 0, 0], None, [0, 0, 1]],
    [[0, 0, 0], None, [0, 1, 0], [0, 0, 1]],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]],
    [[0, 0, 0], [2, 0, 0], [0, 3, 0], [0, 0, 4]],  # non-unit axes
    [[1, 2, 3], [1, 1, 0], [0, 1, 0], None],
    [[1, 2, 3], [1, 0, 0], [0, 1, 1], None],
    [[0, 0, 0], [0, 0, 1], [1, 0, 0], None],
    [[0, 0, 0], [1, 0, 0], [0, 0, 1], None],
    [[5, -2, 3], [0, 1, 0], [0, 0, 1], None],
    # invalid: one axis only
    [[0, 0, 0], [1, 0, 0], None, None],
    [[0, 0, 0], None, [0, 1, 0], None],
    [[0, 0, 0], None, None, [0, 0, 1]],
    # invalid: null axis
    [[0, 0, 0], [0, 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1, 0, 0], [0, 0, 0], None],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 0]],
    # invalid: non-finite
    [[0, 0, 0], ["nan", 0, 0], [0, 1, 0], None],
    [[0, 0, 0], ["inf", 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1, 0, 0], [0, "-inf", 0], None],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, "nan"]],
    [["nan", 0, 0], None, None, None],
    [[0, "inf", 0], [1, 0, 0], [0, 1, 0], None],
    # parallel / same direction
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], None],
    [[0, 0, 0], [1, 0, 0], [-1, 0, 0], None],
    [[0, 0, 0], [0, 0, 1], [0, 0, 2], None],
    # left-handed / not orthogonal but 3 given (accepted, normalized)
    [[0, 0, 0], [1, 0, 0], [0, -1, 0], [0, 0, 1]],
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 0, 1]],
    # very small / large
    [[0, 0, 0], [1e-300, 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1e300, 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1e-308, 0, 0], [0, 1e-308, 0], None],
]
for _ in range(20):
    UCS_SPECS.append([rv(), rv(), rv(), None])
    UCS_SPECS.append([rv(), rv(), None, rv()])
    UCS_SPECS.append([rv(), None, rv(), rv()])
    UCS_SPECS.append([rv(), rv(), rv(), rv()])

OPS = [
    [],
    [["rotate", [0, 0, 1], 0.5]],
    [["rotate", [1, 1, 1], -1.2]],
    [["rotate", [0, 0, 0], 1.0]],  # null axis
    [["rotate", ["nan", 0, 1], 1.0]],
    [["rotate", [1, 0, 0], "nan"]],
    [["rotate", [1, 0, 0], "inf"]],
    [["rotate_local_x", 0.3]],
    [["rotate_local_y", -0.7]],
    [["rotate_local_z", 2.1]],
    [["rotate_local_x", "nan"]],
    [["rotate_local_y", "inf"]],
    [["rotate_local_z", "-inf"]],
    [["shift", [1, -2, 3]]],
    [["shift", ["nan", 0, 0]]],
    [["shift", ["inf", 0, 0]]],
    [["moveto", [5, 6, 7]]],
    [["moveto", ["nan", 0, 0]]],
    [["moveto", ["inf", -1, 0]]],
    [["rotate_local_x", 0.4], ["rotate_local_z", 0.9], ["shift", [0.5, 0.5, 0.5]]],
    [["moveto", [1, 2, 3]], ["rotate", [0, 0, 1], 1.5707963267948966]],
]

QUERIES = [
    ("axes", None),
    ("is_cartesian", None),
    ("to_wcs", [1, 2, 3]),
    ("from_wcs", [1, 2, 3]),
    ("direction_to_wcs", [1, 2, 3]),
    ("direction_from_wcs", [1, 2, 3]),
    ("to_ocs", [1, 2, 3]),
    ("direction_to_ocs", [1, 2, 3]),
    ("to_ocs_angle_deg", 30.0),
    ("to_ocs_angle_rad", 0.5),
    ("to_ocs_angle_deg", "nan"),
    ("to_ocs_angle_deg", "inf"),
    ("to_ocs_angle_rad", "nan"),
    ("to_wcs", ["nan", 2, 3]),
    ("from_wcs", [1, "inf", 3]),
    ("direction_to_wcs", ["-inf", 0, 0]),
    ("direction_from_wcs", [0, 0, "nan"]),
    ("to_ocs", [1, 2, "inf"]),
    ("points_to_wcs", [[1, 2, 3], [4, 5, 6]]),
    ("points_from_wcs", [[1, 2, 3], [4, 5, 6]]),
    ("points_to_ocs", [[1, 2, 3], [4, 5, 6]]),
    ("points_to_wcs", []),
    ("points_from_wcs", []),
    ("points_to_ocs", []),
    ("points_to_wcs", [[1, 2, 3], ["nan", 0, 0]]),
    ("points_from_wcs", [["inf", 0, 0]]),
    ("points_to_ocs", [[0, 0, 0], [1, "nan", 2]]),
    ("copy_axes", None),
]

for spec in UCS_SPECS:
    for ops in OPS[:10]:  # keep count reasonable
        case("ucs", spec, ops, "axes")
        case("ucs", spec, ops, "is_cartesian")
        for q, arg in QUERIES[2:10]:
            case("ucs", spec, ops, q, arg)
    # a few extra queries on a subset
    for q, arg in QUERIES[10:]:
        case("ucs", spec, OPS[0], q, arg)

# targeted transform cases
TRANSFORM_CASES = [
    ("identity", [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]),
    ("translate", [1,0,0,0, 0,1,0,0, 0,0,1,0, 10,20,30,1]),
    ("scale", [2,0,0,0, 0,3,0,0, 0,0,4,0, 0,0,0,1]),
    ("nan", [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,"nan",1]),
    ("inf", ["inf",0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]),
    ("singular", [1,0,0,0, 0,0,0,0, 0,0,1,0, 0,0,0,1]),
]
for name, m in TRANSFORM_CASES:
    case("ucs_transform", [[0,0,0], [1,0,0], [0,1,0], None], m)
    case("ucs_transform", [[1,2,3], [0,0,1], [1,0,0], None], m)

# from_* constructors
FROM_CTORS = [
    "from_x_axis_and_point_in_xy",
    "from_x_axis_and_point_in_xz",
    "from_y_axis_and_point_in_xy",
    "from_y_axis_and_point_in_yz",
    "from_z_axis_and_point_in_xz",
    "from_z_axis_and_point_in_yz",
]
CTOR_INPUTS = [
    ([0,0,0], [1,0,0], [0,1,0]),
    ([0,0,0], [2,0,0], [0,5,0]),
    ([1,2,3], [1,0,0], [5,6,3]),
    ([0,0,0], [0,0,1], [1,0,5]),
    ([0,0,0], [0,1,0], [0,2,3]),
    ([0,0,0], [0,0,0], [0,1,0]),  # null axis
    ([0,0,0], [1,0,0], [0,0,0]),  # point == origin
    ([0,0,0], [1,0,0], [2,0,0]),  # collinear
    ([0,0,0], ["nan",0,0], [0,1,0]),
    ([0,0,0], [1,0,0], ["inf",0,0]),
    (["nan",0,0], [1,0,0], [0,1,0]),
    ([0,0,0], [1e300,0,0], [0,1e300,0]),
    ([0,0,0], [1e-300,0,0], [0,1e-300,0]),
    ([3,4,5], [1,1,0], [3,4,8]),
    ([0,0,0], [0,0,2], [1,0,0]),
    ([0,0,0], [0,2,0], [0,0,1]),
]
for ctor in FROM_CTORS:
    for origin, axis, point in CTOR_INPUTS:
        case("ucs_from", ctor, origin, axis, point, "axes")
        case("ucs_from", ctor, origin, axis, point, "to_wcs", [1,2,3])
        case("ucs_from", ctor, origin, axis, point, "to_ocs", [1,2,3])
        case("ucs_from", ctor, origin, axis, point, "is_cartesian")
for _ in range(20):
    o, a, p = rv(), rv(), rv()
    for ctor in FROM_CTORS:
        case("ucs_from", ctor, o, a, p, "axes")

# --- PassTroughUCS ---
for p in OCS_POINTS:
    case("passthrough", "to_wcs", p)
    case("passthrough", "from_wcs", p)
    case("passthrough", "to_ocs", p)
    case("passthrough", "direction_to_wcs", p)
    case("passthrough", "direction_from_wcs", p)
    case("passthrough", "ucs_direction_to_ocs_direction", p)
for pts in [[], [[1,2,3],[4,5,6]], [[0,0,0]]]:
    case("passthrough", "points_to_wcs", pts)
    case("passthrough", "points_from_wcs", pts)
    case("passthrough", "points_to_ocs", pts)
for ang in [0.0, 30.0, -45.0, 180.0, "nan", "inf", "-inf"]:
    case("passthrough", "to_ocs_angle_deg", ang)
    case("passthrough", "to_ocs_angle_rad", ang)
case("passthrough", "axes")
case("passthrough", "is_cartesian")
case("passthrough", "origin")
# mutating methods raise
case("passthrough", "shift", [1,2,3])
case("passthrough", "moveto", [1,2,3])
case("passthrough", "transform", [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1])
case("passthrough", "origin_set", [1,2,3])

# extra passthrough non-finite passthrough cases
for p in [["nan", 0, 0], ["inf", 1, 2], [0, "-inf", 0]]:
    case("passthrough", "to_wcs", p)
    case("passthrough", "from_wcs", p)
case("passthrough", "points_to_wcs", [[1,2,3], ["nan",0,0]])


def _err(exc: Exception) -> dict:
    return {"error": type(exc).__name__}


def _ucs_from_spec(spec):
    origin, ux, uy, uz = spec
    return UCS(
        _v3(origin),
        None if ux is None else _v3(ux),
        None if uy is None else _v3(uy),
        None if uz is None else _v3(uz),
    )


def _apply_ops(u: UCS, ops):
    for op in ops:
        name = op[0]
        if name == "rotate":
            u = u.rotate(_v3(op[1]), _num(op[2]))
        elif name == "rotate_local_x":
            u = u.rotate_local_x(_num(op[1]))
        elif name == "rotate_local_y":
            u = u.rotate_local_y(_num(op[1]))
        elif name == "rotate_local_z":
            u = u.rotate_local_z(_num(op[1]))
        elif name == "shift":
            u = u.shift(_v3(op[1]))
        elif name == "moveto":
            u = u.moveto(_v3(op[1]))
        else:
            raise AssertionError(name)
    return u


def _matrix44(values):
    vals = _nums(values)
    return Matrix44(vals)


def _run(op, args):
    if op == "ocs_axes":
        o = OCS(_v3(args[0]))
        return [_v(o.ux), _v(o.uy), _v(o.uz), bool(o.transform)]
    if op == "ocs_from_wcs":
        return _v(OCS(_v3(args[0])).from_wcs(_v3(args[1])))
    if op == "ocs_to_wcs":
        return _v(OCS(_v3(args[0])).to_wcs(_v3(args[1])))
    if op == "ocs_points_from_wcs":
        return [_v(p) for p in OCS(_v3(args[0])).points_from_wcs(_pts(args[1]))]
    if op == "ocs_points_to_wcs":
        return [_v(p) for p in OCS(_v3(args[0])).points_to_wcs(_pts(args[1]))]

    if op == "ucs":
        spec, ops, query = args[0], args[1], args[2]
        u = _apply_ops(_ucs_from_spec(spec), ops)
        arg = args[3] if len(args) > 3 else None
        if query == "axes":
            return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
        if query == "copy_axes":
            c = u.copy()
            return [_v(c.origin), _v(c.ux), _v(c.uy), _v(c.uz), c is not u, c.matrix is not u.matrix]
        if query == "is_cartesian":
            return bool(u.is_cartesian)
        if query == "to_wcs":
            return _v(u.to_wcs(_v3(arg)))
        if query == "from_wcs":
            return _v(u.from_wcs(_v3(arg)))
        if query == "direction_to_wcs":
            return _v(u.direction_to_wcs(_v3(arg)))
        if query == "direction_from_wcs":
            return _v(u.direction_from_wcs(_v3(arg)))
        if query == "to_ocs":
            return _v(u.to_ocs(_v3(arg)))
        if query == "direction_to_ocs":
            return _v(u.ucs_direction_to_ocs_direction(_v3(arg)))
        if query == "to_ocs_angle_deg":
            return _norm(u.to_ocs_angle_deg(_num(arg)))
        if query == "to_ocs_angle_rad":
            return _norm(u.to_ocs_angle_rad(_num(arg)))
        if query == "points_to_wcs":
            return [_v(p) for p in u.points_to_wcs(_pts(arg))]
        if query == "points_from_wcs":
            return [_v(p) for p in u.points_from_wcs(_pts(arg))]
        if query == "points_to_ocs":
            return [_v(p) for p in u.points_to_ocs(_pts(arg))]
        raise AssertionError(query)

    if op == "ucs_transform":
        u = _ucs_from_spec(args[0])
        m = _matrix44(args[1])
        u.transform(m)
        return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]

    if op == "ucs_from":
        ctor, origin, axis, point, query = args[0], args[1], args[2], args[3], args[4]
        fn = getattr(UCS, ctor)
        u = fn(_v3(origin), _v3(axis), _v3(point))
        if query == "axes":
            return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
        if query == "is_cartesian":
            return bool(u.is_cartesian)
        if query == "to_wcs":
            return _v(u.to_wcs(_v3(args[5])))
        if query == "to_ocs":
            return _v(u.to_ocs(_v3(args[5])))
        raise AssertionError(query)

    if op == "passthrough":
        u = PassTroughUCS()
        q = args[0]
        if q == "axes":
            return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
        if q == "origin":
            return _v(u.origin)
        if q == "is_cartesian":
            return bool(u.is_cartesian)
        if q == "to_wcs":
            return _v(u.to_wcs(_v3(args[1])))
        if q == "from_wcs":
            return _v(u.from_wcs(_v3(args[1])))
        if q == "to_ocs":
            return _v(u.to_ocs(_v3(args[1])))
        if q == "direction_to_wcs":
            return _v(u.direction_to_wcs(_v3(args[1])))
        if q == "direction_from_wcs":
            return _v(u.direction_from_wcs(_v3(args[1])))
        if q == "ucs_direction_to_ocs_direction":
            return _v(u.ucs_direction_to_ocs_direction(_v3(args[1])))
        if q == "points_to_wcs":
            return [_v(p) for p in u.points_to_wcs(_pts(args[1]))]
        if q == "points_from_wcs":
            return [_v(p) for p in u.points_from_wcs(_pts(args[1]))]
        if q == "points_to_ocs":
            return [_v(p) for p in u.points_to_ocs(_pts(args[1]))]
        if q == "to_ocs_angle_deg":
            return _norm(u.to_ocs_angle_deg(_num(args[1])))
        if q == "to_ocs_angle_rad":
            return _norm(u.to_ocs_angle_rad(_num(args[1])))
        if q == "shift":
            u.shift(_v3(args[1]))
            return True
        if q == "moveto":
            u.moveto(_v3(args[1]))
            return True
        if q == "transform":
            u.transform(_matrix44(args[1]))
            return True
        if q == "origin_set":
            u.origin = _v3(args[1])
            return True
        raise AssertionError(q)

    raise AssertionError(op)


def python_expected(case: dict):
    op, *args = case["args"]
    try:
        return _run(op, args)
    except Exception as exc:  # noqa: BLE001 - parity oracle
        return _err(exc)


def test_ucs_upstream_matches_rust(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")


# Python-only checks that cannot be sent to the Rust runner.

def test_passthrough_raises_not_implemented():
    u = PassTroughUCS()
    for fn, arg in [
        ("shift", (1, 0, 0)),
        ("moveto", (1, 0, 0)),
        ("transform", Matrix44()),
    ]:
        try:
            getattr(u, fn)(arg)
        except NotImplementedError:
            pass
        else:
            raise AssertionError(fn)
    try:
        u.origin = (1, 0, 0)
    except NotImplementedError:
        pass
    else:
        raise AssertionError("origin_set")


def test_render_axis_validation():
    # OCS.render_axis validates length and color count.
    o = OCS()
    from ezdxf.layouts import Modelspace
    import ezdxf

    doc = ezdxf.new()
    msp = doc.modelspace()
    try:
        o.render_axis(msp, length="bad")
    except TypeError:
        pass
    else:
        raise AssertionError("length type")
    try:
        o.render_axis(msp, length=float("nan"))
    except ValueError:
        pass
    else:
        raise AssertionError("length nan")
    try:
        o.render_axis(msp, colors=[1, 2])
    except ValueError:
        pass
    else:
        raise AssertionError("colors len")

    u = UCS()
    try:
        u.render_axis(msp, length=float("inf"))
    except ValueError:
        pass
    else:
        raise AssertionError("ucs length inf")
    try:
        u.render_axis(msp, colors=[1, 2, 3, 4])
    except ValueError:
        pass
    else:
        raise AssertionError("ucs colors")
