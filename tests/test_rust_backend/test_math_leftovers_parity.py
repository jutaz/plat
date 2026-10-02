# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: curvetools / construct3d leftovers (test_630b, test_614) against Rust."""

from __future__ import annotations

import math
import random

from ezdxf.math import (
    Bezier3P,
    Bezier4P,
    Matrix44,
    UCS,
    Vec2,
    Vec3,
    arc_chord_length,
    has_matrix_2d_stretching,
    has_matrix_3d_stretching,
    bezier_to_bspline,
    cubic_bezier_from_3p,
    cubic_bezier_interpolation,
    have_bezier_curves_g1_continuity,
    intersection_ray_cubic_bezier_2d,
    is_vertex_order_ccw_3d,
    quadratic_bezier_from_3p,
    quadratic_to_cubic_bezier,
    split_bezier,
    subdivide_face,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"m7_curve:{len(CASES)}", "fn": "m7_curve", "args": list(args)})


rnd = random.Random(77)


def rv():
    return [rnd.uniform(-5, 5) for _ in range(3)]


CUBICS = [
    [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]],
    [[4, 0, 0], [5, -2, 0], [6, -2, 0], [8, 0, 0]],
    [[4, 0, 0], [5, 2, 0], [6, 2, 0], [8, 0, 0]],
    [[4, 0, 0], [4, 0, 0], [6, 2, 0], [8, 0, 0]],
] + [[rv() for _ in range(4)] for _ in range(4)]
QUADS = [[[0, 0, 0], [1, 2, 0], [3, 0, 0]], [[3, 0, 0], [4, -2, 0], [6, 0, 0]]] + [
    [rv() for _ in range(3)] for _ in range(3)
]

for q in QUADS:
    case("quadratic_to_cubic", q)
for a in CUBICS + QUADS:
    for b in CUBICS + QUADS:
        case("g1", a, b, 1e-4)
case("g1", CUBICS[0], CUBICS[1], 0.5)
for pts in CUBICS + QUADS + [[[0, 0, 0], [1, 1, 1]], [[1, 1, 1]], []]:
    for t in (0, 0.3, 0.5, 1, 1.2, -0.1):
        case("split", pts, t)
for p in (
    ([0, 0, 0], [1, 2, 0], [3, 0, 0]),
    ([0, 0, 0], [1, 1, 1], [5, 5, 5]),
    ([0, 0, 0], [0, 0, 0], [0, 0, 0]),
    ([0, 0, 0], [3, 3, 0], [0, 0, 0]),
    ([1, 2, 3], [4, 8, 1], [9, 1, 2]),
    (rv(), rv(), rv()),
    (rv(), rv(), rv()),
):
    case("quad_3p", *p)
    case("cubic_3p", *p)
for cp in CUBICS[:3] + CUBICS[4:]:
    for ray in (([-1, 1], [9, 1]), ([2, -5], [2, 5]), ([0, 0], [8, 0]), ([0, -3], [4, 3]), ([1, 1], [1, 1])):
        case("ray_cubic", ray[0], ray[1], cp)
case("interpolation", [[0, 0, 0], [1, 2, 0], [3, 2, 1], [4, 0, 0], [6, 1, 1]])
case("interpolation", [[0, 0, 0], [1, 2, 0], [3, 2, 1]])
case("interpolation", [[0, 0, 0], [1, 2, 0]])
case("interpolation", [rv() for _ in range(7)])
case("to_bspline", CUBICS[:2])
case("to_bspline", [CUBICS[0], QUADS[1]])
case("to_bspline", [QUADS[0], QUADS[1]])
case("to_bspline", [])

SQ = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]]
for verts, n in (
    (SQ, [0, 0, 1]),
    (SQ, [0, 0, -1]),
    (list(reversed(SQ)), [0, 0, 1]),
    ([[0, 0, 0], [0, 4, 0], [0, 4, 4], [0, 0, 4]], [1, 0, 0]),
    ([[0, 0, 0], [0, 4, 0], [0, 4, 4], [0, 0, 4]], [-1, 0, 0]),
    ([[0, 0, 0], [4, 0, 0], [4, 0, 4], [0, 0, 4]], [0, 1, 0]),
    ([[0, 0, 0], [4, 0, 0], [4, 0, 4], [0, 0, 4]], [0, -1, 0]),
    ([[0, 0, 0], [4, 0, 0], [1, 1, 0], [4, 4, 0], [0, 4, 0]], [0, 0, 1]),
    ([[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]], [1, 1, 1]),
    ([[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]], [1, 1, 1]),
    ([[0, 0, 0], [4, 0, 0]], [0, 0, 1]),
    ([[0, 0, 0], [4, 0, 0], [8, 0, 0]], [0, 0, 1]),
):
    CASES.append({"id": f"ccw:{len(CASES)}", "fn": "m7_curve", "args": ["ccw3d", verts, n]})
for face in (SQ, SQ[:3], [[0, 0, 0], [2, 0, 0]], [[0, 0, 0], [3, 0, 0], [4, 2, 1], [1, 3, 2], [-1, 1, 0]]):
    for quads in (True, False):
        case("subdivide_face", face, quads)

# --- Matrix44 (test_605) ---------------------------------------------------
M = Matrix44
ROT = list(M.chain(M.z_rotate(0.7), M.translate(1, 2, 3), M.scale(2, 1, 3)))
SINGULAR = list(M.scale(1, 0, 1))
SKEW = list(M.shear_xy(0.3, 0.1))
LEFT = [1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1]
ZEROROW = [0] * 4 + list(M())[4:]
MATS = [list(M()), ROT, SKEW, LEFT, list(M.x_rotate(0.4)), list(M.axis_rotate((1, 1, 0), 0.9)), list(M.scale(2, 3, 4)), list(M.scale(2, 2, 2))]


def mcase(*a):
    CASES.append({"id": f"mat:{len(CASES)}", "fn": "m7_curve", "args": ["mat", *a]})


for ang in (0, 0.5, -1.2, math.pi, 7.0):
    mcase("x_rotate", ang)
    mcase("y_rotate", ang)
for ax, ay in ((0, 0), (0.3, 0.1), (-0.5, 1.2), (math.pi / 2, 0)):
    mcase("shear_xy", ax, ay)
for ax, ang in (((1, 0, 0), 0.5), ((1, 2, 3), 1.1), ((0, 0, 5), -0.3), ((0, 0, 0), 1.0)):
    mcase("axis_rotate", ax, ang)
for comp in ([1, 2, 3, 4, 5, 6], [1, 2, 3], [1] * 7, []):
    mcase("from_2d", comp)
for m in MATS + [SINGULAR, ZEROROW]:
    for op in ("transpose", "determinant", "inverse", "is_cartesian", "is_orthogonal", "has_2d", "has_3d"):
        mcase(op, m)
mcase("fast_2d", ROT, [[1, 2], [3, 4], [-5, 0.5]])
mcase("chain", [ROT, SKEW, MATS[4]])
mcase("chain", [])

# --- Vec2 / Vec3 (test_602 / test_603 / test_901 / test_902, Cython) -----------
V2S = [[1, 0], [0, 1], [-3, 4], [0, 0], [1e-300, 1e-300], [2.5, -7.25], [-1, -1]]
V3S = [[1, 0, 0], [0, 1, 0], [-3, 4, 5], [0, 0, 0], [2.5, -7.25, 1], [1, 1, 1], [0, 0, 2]]


def vcase(kind, *a):
    CASES.append({"id": f"{kind}:{len(CASES)}", "fn": "m7_curve", "args": [kind, *a]})


for v in V2S:
    for op in ("angle", "angle_deg", "magnitude"):
        vcase("vec2", op, v)
    vcase("vec2", "orthogonal", v, True)
    vcase("vec2", "orthogonal", v, False)
    vcase("vec2", "normalize", v, 1.0)
    vcase("vec2", "normalize", v, 2.5)
    vcase("vec2", "truediv", v, 3.0)
    vcase("vec2", "truediv", v, 0.0)
    for ang in (0.5, -2.0, 90.0):
        vcase("vec2", "rotate", v, ang)
        vcase("vec2", "rotate_deg", v, ang)
    for w in V2S:
        for op in ("det", "angle_between", "project", "is_close"):
            vcase("vec2", op, v, w)
        vcase("vec2", "lerp", v, w, 0.3)
for ang, ln in ((0.5, 1), (math.pi, 2), (-1, 0.5)):
    vcase("vec2", "from_angle", ang, ln)
    vcase("vec2", "from_deg_angle", ang * 100, ln)
vcase("vec2", "is_close", [1, 1], [1 + 1e-10, 1])
vcase("vec2", "is_close", [1, 1], [1.1, 1])

for v in V3S:
    for op in ("angle", "angle_deg", "magnitude", "spatial_angle"):
        vcase("vec3", op, v)
    vcase("vec3", "orthogonal", v, True)
    vcase("vec3", "orthogonal", v, False)
    vcase("vec3", "truediv", v, 3.0)
    vcase("vec3", "truediv", v, 0.0)
    for ang in (0.5, -2.0, 90.0):
        vcase("vec3", "rotate", v, ang)
        vcase("vec3", "rotate_deg", v, ang)
    for w in V3S:
        vcase("vec3", "angle_between", v, w)
        vcase("vec3", "lerp", v, w, 0.3)
        for t in V3S[:3]:
            vcase("vec3", "angle_about", v, w, t)
vcase("vec3", "sum", V3S)
vcase("vec3", "sum", [])

for a in (0, 90, 359.9, 360, 361, -1, -360, -720.5, 1e6, -1e-20, 720):
    vcase("norm_deg", a)
for a in (0, 1, math.tau, -math.tau, -0.1, 7, -7, 100.5, -1e-20):
    vcase("norm_rad", a)
for r, s in ((5, 1), (5, 0), (5, 5), (5, 10), (5, 11), (5, -1), (1, 3), (0, 0), (-5, 1)):
    vcase("arc_chord_length", r, s)

# --- UCS constructors (test_611) -------------------------------------------
UCS_CTORS = ("x_xy", "x_xz", "y_xy", "y_yz", "z_xz", "z_yz")
for ctor in UCS_CTORS:
    for o, ax, pnt in (
        ([0, 0, 0], [1, 0, 0], [0, 1, 0]),
        ([1, 2, 3], [1, 1, 0], [2, 5, 3]),
        ([0, 0, 0], [0, 0, 1], [1, 0, 1]),
        ([1, 1, 1], [0, 2, 0], [1, 1, 5]),
        ([0, 0, 0], [1, 0, 0], [2, 0, 0]),
        ([0, 0, 0], [0, 0, 0], [1, 1, 1]),
    ):
        for q, arg in (("axes", None), ("is_cartesian", None), ("to_ocs_angle_deg", 30), ("to_ocs_angle_deg", -120),
                       ("direction_to_ocs", [1, 2, 3])):
            CASES.append({"id": f"ucs:{len(CASES)}", "fn": "m7_curve", "args": ["ucs_ctor", ctor, o, ax, pnt, q, arg]})


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if hasattr(value, "x") and hasattr(value, "y"):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _curve(pts):
    return (Bezier3P if len(pts) == 3 else Bezier4P)(Vec3.list(pts))


def _dispatch(a):
    op = a[0]
    if op == "quadratic_to_cubic":
        return _v(quadratic_to_cubic_bezier(_curve(a[1])).control_points)
    if op == "g1":
        return have_bezier_curves_g1_continuity(_curve(a[1]), _curve(a[2]), a[3])
    if op == "split":
        return _v(split_bezier(Vec3.list(a[1]), a[2]))
    if op == "quad_3p":
        return _v(quadratic_bezier_from_3p(*a[1:]).control_points)
    if op == "cubic_3p":
        return _v(cubic_bezier_from_3p(*a[1:]).control_points)
    if op == "ray_cubic":
        return _v(intersection_ray_cubic_bezier_2d(a[1], a[2], _curve(a[3])))
    if op == "interpolation":
        return _v([c.control_points for c in cubic_bezier_interpolation(Vec3.list(a[1]))])
    if op == "to_bspline":
        s = bezier_to_bspline([_curve(c) for c in a[1]])
        return [_v(list(s.control_points)), s.order, [float(k) for k in s.knots()]]
    if op == "ccw3d":
        return is_vertex_order_ccw_3d(Vec3.list(a[1]), Vec3(a[2]))
    if op == "subdivide_face":
        return _v([list(f) for f in subdivide_face(Vec3.list(a[1]), a[2])])
    if op == "mat":
        return _mat(a[1:])
    if op == "vec2":
        return _vec2(a[1:])
    if op == "vec3":
        return _vec3(a[1:])
    if op == "arc_chord_length":
        return arc_chord_length(a[1], a[2])
    if op == "norm_deg":
        return _acc_vector()._normalize_deg_angle(a[1])
    if op == "norm_rad":
        return _acc_vector()._normalize_rad_angle(a[1])
    if op == "ucs_ctor":
        return _ucs(a[1:])
    raise AssertionError(a)


def _acc_vector():
    import pytest

    return pytest.importorskip("ezdxf.acc.vector")


def _mat(a):
    op = a[0]
    if op in ("x_rotate", "y_rotate"):
        return list(getattr(Matrix44, op)(a[1]))
    if op == "shear_xy":
        return list(Matrix44.shear_xy(a[1], a[2]))
    if op == "axis_rotate":
        return list(Matrix44.axis_rotate(a[1], a[2]))
    if op == "from_2d":
        return list(Matrix44.from_2d_transformation(a[1]))
    if op == "chain":
        return list(Matrix44.chain(*[Matrix44(m) for m in a[1]]))
    m = Matrix44(a[1])
    if op == "transpose":
        m.transpose()
        return list(m)
    if op == "determinant":
        return m.determinant()
    if op == "inverse":
        m.inverse()
        return list(m)
    if op == "is_cartesian":
        return m.is_cartesian
    if op == "is_orthogonal":
        return m.is_orthogonal
    if op == "has_2d":
        return has_matrix_2d_stretching(m)
    if op == "has_3d":
        return has_matrix_3d_stretching(m)
    if op == "fast_2d":
        return _v(list(m.fast_2d_transform(a[2])))
    raise AssertionError(a)


def _vec2(a):
    op = a[0]
    if op == "from_angle":
        return _v(Vec2.from_angle(a[1], a[2]))
    if op == "from_deg_angle":
        return _v(Vec2.from_deg_angle(a[1], a[2]))
    v = Vec2(a[1])
    if op in ("angle", "angle_deg", "magnitude"):
        return getattr(v, op)
    if op == "orthogonal":
        return _v(v.orthogonal(a[2]))
    if op == "normalize":
        return _v(v.normalize(a[2]))
    if op == "truediv":
        return _v(v / a[2])
    if op in ("rotate", "rotate_deg"):
        return _v(getattr(v, op)(a[2]))
    if op == "lerp":
        return _v(v.lerp(Vec2(a[2]), a[3]))
    if op in ("det", "angle_between"):
        return getattr(v, op)(Vec2(a[2]))
    if op == "project":
        return _v(v.project(Vec2(a[2])))
    if op == "is_close":
        return v.isclose(Vec2(a[2]))
    raise AssertionError(a)


def _vec3(a):
    op = a[0]
    if op == "sum":
        return _v(Vec3.sum(Vec3.list(a[1])))
    v = Vec3(a[1])
    if op in ("angle", "angle_deg", "magnitude", "spatial_angle"):
        return getattr(v, op)
    if op == "orthogonal":
        return _v(v.orthogonal(a[2]))
    if op == "truediv":
        return _v(v / a[2])
    if op in ("rotate", "rotate_deg"):
        return _v(getattr(v, op)(a[2]))
    if op == "lerp":
        return _v(v.lerp(Vec3(a[2]), a[3]))
    if op == "angle_between":
        return v.angle_between(Vec3(a[2]))
    if op == "angle_about":
        return v.angle_about(Vec3(a[2]), Vec3(a[3]))
    raise AssertionError(a)


def _ucs(a):
    ctor, o, ax, pnt, q, arg = a
    u = getattr(UCS, {
        "x_xy": "from_x_axis_and_point_in_xy", "x_xz": "from_x_axis_and_point_in_xz",
        "y_xy": "from_y_axis_and_point_in_xy", "y_yz": "from_y_axis_and_point_in_yz",
        "z_xz": "from_z_axis_and_point_in_xz", "z_yz": "from_z_axis_and_point_in_yz",
    }[ctor])(o, ax, pnt)
    if q == "axes":
        return _v([u.origin, u.ux, u.uy, u.uz])
    if q == "is_cartesian":
        return u.is_cartesian
    if q == "to_ocs_angle_deg":
        return u.to_ocs_angle_deg(arg)
    return _v(u.ucs_direction_to_ocs_direction(Vec3(arg)))


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_math_leftovers_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
