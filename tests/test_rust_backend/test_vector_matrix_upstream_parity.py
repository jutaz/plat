# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Vec2/Vec3 and Matrix44 (compiled) vs upstream Rust."""

from __future__ import annotations

import math

from ezdxf.math import Vec2, Vec3, Matrix44
from ezdxf.math.construct2d import has_matrix_2d_stretching
from ezdxf.math.construct3d import has_matrix_3d_stretching

from ._bridge import assert_parity

V = [[0., 0., 0.], [1e-300, 2e-300, 3e-300], [1e300, 2e300, 3e300], [1., 1e-9, 0.], [1., 0., 0.], [-1., 0., 0.], [0., 0., 5.], [1., 1., 1.], [3., 4., 12.], [-0., 0., -0.], [1e-13, 0., 0.], [.1, .2, .3], [-7.3, 2.9, -1.1]]


def _norm(value):
    if isinstance(value, float):
        if math.isnan(value):
            return "nan"
        if math.isinf(value):
            return "inf" if value > 0 else "-inf"
        return value
    if isinstance(value, list):
        return [_norm(x) for x in value]
    if isinstance(value, tuple):
        return [_norm(x) for x in value]
    return value


def _m4list(m):
    return [m[i, j] for i in range(4) for j in range(4)]


def _gen_vectors():
    cases = []
    def add(**k):
        cases.append(dict(id=f"v{len(cases)}", **k))
    for ty, n in (("vec3", 3), ("vec2", 2)):
        for a in V:
            a = a[:n]
            un = ["neg", "is_null", "angle", "angle_deg", "magnitude", "orthogonal", "normalize"] + (["abs", "magnitude_square", "spatial_angle", "spatial_angle_deg"] if n == 3 else ["vec3"])
            for o in un:
                add(ty=ty, op=o, a=list(a))
            for s in (0., 1., -2.5, 33.3, 1e300):
                add(ty=ty, op="rotate", a=list(a), b=s)
                add(ty=ty, op="rotate_deg", a=list(a), b=s)
                add(ty=ty, op="truediv", a=list(a), b=s)
                add(ty=ty, op="mul", a=list(a), scalar=s)
            for b in V:
                b = b[:n]
                for o in ["add", "sub", "eq", "project", "angle_between", "lt"] + (["dot", "cross", "distance", "isclose"] if n == 3 else ["det", "is_close"]):
                    add(ty=ty, op=o, a=list(a), b=list(b))
                for f in (0., .3, 1., 2.):
                    add(ty=ty, op="lerp", a=list(a), b=list(b), factor=f)
                if n == 3:
                    for c in V[4:9]:
                        add(ty=ty, op="angle_about", a=list(a), b=list(b), c=list(c[:3]))
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "new"})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "seq", "seq": [1, 2, 3]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "seq", "seq": [1]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "seq", "seq": [1, 2, 3, 4]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "normalize", "a": [0, 0, 0]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "project", "a": [1, 0, 0], "b": [0, 0, 0]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": 3})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": -1})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec3", "op": "ctor", "args": [1]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "new"})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "seq", "seq": []})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "scalar_err"})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "seq", "seq": [1, 2, 3]})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "get", "a": [1, 2], "index": 2})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "get", "a": [1, 2], "index": -1})
    cases.append({"id": f"vx{len(cases)}", "ty": "vec2", "op": "ctor", "args": [1]})
    return cases


CASES = _gen_vectors()

# Matrix list
MATRICES = []
def _mat(name, m):
    MATRICES.append((name, list(m)))


_identity = Matrix44()
_mat("identity", _m4list(_identity))
_mat("trans", _m4list(Matrix44.translate(1, 2, 3)))
_mat("rot_x", _m4list(Matrix44.x_rotate(0.7)))
_mat("rot_y", _m4list(Matrix44.y_rotate(0.7)))
_mat("rot_z", _m4list(Matrix44.z_rotate(0.7)))
_axis = Vec3(1, 2, 3)
_mat("rot_skew", _m4list(Matrix44.axis_rotate(_axis, 0.7)))
_mat("scale_u", _m4list(Matrix44.scale(2, 2, 2)))
_mat("scale_nu", _m4list(Matrix44.scale(2, 3, 4)))
_mat("scale_neg", _m4list(Matrix44.scale(-2, 3, -4)))
_mat("shear", _m4list(Matrix44.shear_xy(0.3, 0.5)))
_prod = Matrix44.translate(1, 2, 3) * Matrix44.scale(2, 2, 2) * Matrix44.z_rotate(0.5)
_mat("product", _m4list(_prod))
_mat("singular", [1, 2, 3, 4, 2, 4, 6, 8, 0, 0, 0, 0, 0, 0, 0, 1])
_mat("zero_row", [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])
_mat("tiny", [1e-300, 0, 0, 0, 0, 2e-300, 0, 0, 0, 0, 3e-300, 0, 0, 0, 0, 1])
_mat("huge", [1e300, 0, 0, 0, 0, 2e300, 0, 0, 0, 0, 3e300, 0, 0, 0, 0, 1])

# Add matrix cases
mc = []
def madd(**k):
    mc.append(dict(id=f"m{len(mc)}", ty="mat4", **k))

for name, m in MATRICES:
    madd(op="from16", a=list(m))
    # get/set/get_row
    madd(op="get", a=list(m), row=0, col=0)
    madd(op="get", a=list(m), row=3, col=3)
    madd(op="get_row", a=list(m), row=1)
    madd(op="transform", a=list(m), v=[1.0, 2.0, 3.0])
    madd(op="direction", a=list(m), v=[1.0, 0.0, 0.0])
    madd(op="is_finite", a=list(m))
    madd(op="transpose", a=list(m))
    madd(op="determinant", a=list(m))
    madd(op="inverse", a=list(m))
    madd(op="is_cartesian", a=list(m))
    madd(op="is_orthogonal", a=list(m))
    madd(op="has_2d_stretching", a=list(m))
    madd(op="has_3d_stretching", a=list(m))

# binary ops: all pairs
for _, m1 in MATRICES:
    for _, m2 in MATRICES:
        madd(op="mul", a=list(m1), b=list(m2))
        madd(op="chain", a=list(m1), b=list(m2))

# transformations: all matrices and all vectors
for _, m in MATRICES:
    for v in V:
        madd(op="transform", a=list(m), v=list(v))
        madd(op="direction", a=list(m), v=list(v))

# constructors
ANGLES = [0.0, 0.7, -0.7, math.pi / 2, math.pi, math.tau, 33.3, 1e300]
SCALES = [0.0, 1.0, -2.5, 1e-300, 1e300]
madd(op="new")
for v in V:
    madd(op="translate", v=list(v))
    for angle in ANGLES:
        madd(op="axis_rotate", axis=list(v), angle=angle)
for sx in SCALES:
    madd(op="scale", v=[sx, sx, sx])
    for sy in SCALES:
        for sz in SCALES:
            madd(op="scale", v=[sx, sy, sz], sy=sy, sz=sz)
for angle in ANGLES:
    madd(op="x_rotate", angle=angle)
    madd(op="y_rotate", angle=angle)
    madd(op="z_rotate", angle=angle)
    for angle_y in ANGLES:
        madd(op="shear_xy", angle_x=angle, angle_y=angle_y)
for components in ([1.0, 0.0, 0.0, 1.0, 5.0, 6.0], [0.3, -2.0, 1e300, 1e-300, -5.0, 0.0], [1.0, 2.0], []):
    madd(op="from_2d_transformation", c=components)

CASES = CASES + mc


def python_expected(case):
    op = case["op"]
    ty = case.get("ty", "vec3")
    if ty == "vec3":
        if op == "new":
            v = Vec3()
            return _norm([v.x, v.y, v.z])
        if op == "seq":
            try:
                v = Vec3(case["seq"])
            except (TypeError, IndexError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm([v.x, v.y, v.z])
        if op == "xyz":
            v = Vec3(case["a"])
            return _norm([v.x, v.y, v.z])
        if op == "add":
            return _norm(list(Vec3(case["a"]) + Vec3(case["b"])))
        if op == "sub":
            return _norm(list(Vec3(case["a"]) - Vec3(case["b"])))
        if op == "mul":
            return _norm(list(Vec3(case["a"]) * case["scalar"]))
        if op == "div":
            return _norm(list(Vec3(case["a"]) / case["scalar"]))
        if op == "neg":
            return _norm(list(-Vec3(case["a"])))
        if op == "eq":
            return bool(Vec3(case["a"]) == Vec3(case["b"]))
        if op == "is_null":
            return not bool(Vec3(case["a"]))
        if op == "abs":
            return _norm(abs(Vec3(case["a"])))
        if op == "magnitude_square":
            return _norm(Vec3(case["a"]).magnitude_square)
        if op == "dot":
            return _norm(Vec3(case["a"]).dot(Vec3(case["b"])))
        if op == "cross":
            return _norm(list(Vec3(case["a"]).cross(Vec3(case["b"]))))
        if op == "normalize":
            try:
                return _norm(list(Vec3(case["a"]).normalize()))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "distance":
            return _norm(Vec3(case["a"]).distance(Vec3(case["b"])))
        if op == "isclose":
            return bool(Vec3(case["a"]).isclose(Vec3(case["b"])))
        if op == "lerp":
            return _norm(list(Vec3(case["a"]).lerp(Vec3(case["b"]), case["factor"])))
        if op == "project":
            try:
                return _norm(list(Vec3(case["a"]).project(Vec3(case["b"]))))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "orthogonal":
            return _norm(list(Vec3(case["a"]).orthogonal(True)))
        if op == "rotate":
            return _norm(list(Vec3(case["a"]).rotate(case["b"])))
        if op == "rotate_deg":
            return _norm(list(Vec3(case["a"]).rotate_deg(case["b"])))
        if op == "spatial_angle":
            try:
                return _norm(Vec3(case["a"]).spatial_angle)
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "spatial_angle_deg":
            try:
                return _norm(Vec3(case["a"]).spatial_angle_deg)
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "angle_between":
            try:
                return _norm(Vec3(case["a"]).angle_between(Vec3(case["b"])))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "angle_about":
            try:
                return _norm(Vec3(case["a"]).angle_about(Vec3(case["b"]), Vec3(case["c"])))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "angle":
            return _norm(Vec3(case["a"]).angle)
        if op == "angle_deg":
            return _norm(Vec3(case["a"]).angle_deg)
        if op == "magnitude":
            return _norm(Vec3(case["a"]).magnitude)
        if op == "truediv":
            try:
                return _norm(list(Vec3(case["a"]).__truediv__(case["b"])))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "sum":
            return _norm(list(Vec3.sum(case["a"])))
        if op == "lt":
            return bool(Vec3(case["a"]) < Vec3(case["b"]))
        if op == "get":
            try:
                return _norm(Vec3(case["a"])[case["index"]])
            except (IndexError, TypeError) as e:
                return {"error": type(e).__name__}
        if op == "ctor":
            try:
                v = Vec3(*case.get("args", []))
                return _norm([v.x, v.y, v.z])
            except TypeError as e:
                return {"error": type(e).__name__}
        raise AssertionError(f"unknown vec3 op: {op}")
    elif ty == "vec2":
        if op == "new":
            v = Vec2()
            return _norm([v.x, v.y])
        if op == "seq":
            try:
                v = Vec2(case["seq"])
            except (TypeError, IndexError) as e:
                return {"error": type(e).__name__}
            return _norm([v.x, v.y])
        if op == "scalar_err":
            try:
                Vec2(0)
            except TypeError as e:
                return {"error": type(e).__name__}
            raise AssertionError("Vec2(0) should raise TypeError")
        if op == "xy":
            v = Vec2(case["a"][0], case["a"][1])
            return _norm([v.x, v.y])
        if op == "add":
            return _norm(list(Vec2(case["a"]) + Vec2(case["b"])))
        if op == "sub":
            return _norm(list(Vec2(case["a"]) - Vec2(case["b"])))
        if op == "mul":
            return _norm(list(Vec2(case["a"]) * case["scalar"]))
        if op == "div":
            return _norm(list(Vec2(case["a"]) / case["scalar"]))
        if op == "neg":
            return _norm(list(-Vec2(case["a"])))
        if op == "eq":
            return bool(Vec2(case["a"]) == Vec2(case["b"]))
        if op == "is_null":
            return not bool(Vec2(case["a"]))
        if op == "vec3":
            v3 = Vec2(case["a"]).vec3
            return _norm([v3.x, v3.y, v3.z])
        if op == "get":
            try:
                return _norm(Vec2(case["a"])[case["index"]])
            except (IndexError, TypeError) as e:
                return {"error": type(e).__name__}
        if op == "angle":
            return _norm(Vec2(case["a"]).angle)
        if op == "angle_deg":
            return _norm(Vec2(case["a"]).angle_deg)
        if op == "from_angle":
            v = Vec2.from_angle(case["a"], case["b"])
            return _norm([v.x, v.y])
        if op == "from_deg_angle":
            v = Vec2.from_deg_angle(case["a"], case["b"])
            return _norm([v.x, v.y])
        if op == "det":
            return _norm(Vec2(case["a"]).det(Vec2(case["b"])))
        if op == "angle_between":
            try:
                return _norm(Vec2(case["a"]).angle_between(Vec2(case["b"])))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "orthogonal":
            v = Vec2(case["a"]).orthogonal(case.get("ccw", True))
            return _norm([v.x, v.y])
        if op == "rotate":
            v = Vec2(case["a"]).rotate(case["b"])
            return _norm([v.x, v.y])
        if op == "rotate_deg":
            v = Vec2(case["a"]).rotate_deg(case["b"])
            return _norm([v.x, v.y])
        if op == "lerp":
            v = Vec2(case["a"]).lerp(Vec2(case["b"]), case.get("factor", 0.5))
            return _norm([v.x, v.y])
        if op == "project":
            try:
                v = Vec2(case["a"]).project(Vec2(case["b"]))
                return _norm([v.x, v.y])
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "normalize":
            try:
                v = Vec2(case["a"]).normalize(case.get("b", 1.0))
                return _norm([v.x, v.y])
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "truediv":
            try:
                v = Vec2(case["a"]).__truediv__(case["b"])
                return _norm([v.x, v.y])
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "magnitude":
            return _norm(Vec2(case["a"]).magnitude)
        if op == "is_close":
            return bool(Vec2(case["a"]).isclose(Vec2(case["b"])))
        if op == "lt":
            return bool(Vec2(case["a"]) < Vec2(case["b"]))
        if op == "ctor":
            try:
                v = Vec2(*case.get("args", []))
                return _norm([v.x, v.y])
            except TypeError as e:
                return {"error": type(e).__name__}
        raise AssertionError(f"unknown vec2 op: {op}")
    else:
        # mat4
        if op == "new":
            return _norm(_m4list(Matrix44()))
        if op == "from16" or op == "bad_count":
            try:
                m = Matrix44(case["a"])
            except (TypeError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm(_m4list(m))
        if op == "from_rows":
            rows = case["rows"]
            fixed = [[0.0]*4 for _ in range(4)]
            for i in range(min(4, len(rows))):
                for j in range(min(4, len(rows[i]))):
                    fixed[i][j] = rows[i][j]
            m = Matrix44(fixed)
            return _norm(_m4list(m))
        if op == "bad_args2":
            return {"error": "ValueError"}
        if op == "get":
            m = Matrix44(case["a"])
            try:
                return _norm(m[case["row"], case["col"]])
            except (IndexError, TypeError, ValueError) as e:
                return {"error": type(e).__name__}
        if op == "set":
            m = Matrix44(case["a"])
            try:
                m[case["row"], case["col"]] = case["value"]
            except (IndexError, TypeError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm(_m4list(m))
        if op == "get_row":
            m = Matrix44(case["a"])
            try:
                return _norm(list(m.get_row(case["row"])))
            except (IndexError, TypeError, ValueError) as e:
                return {"error": type(e).__name__}
        if op == "mul":
            a = Matrix44(case["a"]); b = Matrix44(case["b"])
            return _norm(_m4list(a * b))
        if op == "transform":
            m = Matrix44(case["a"]); v = case["v"]
            r = m.transform(v)
            return _norm(list(r))
        if op == "direction":
            m = Matrix44(case["a"]); v = case["v"]
            r = m.transform_direction(v)
            return _norm(list(r))
        if op == "translate":
            v = case["v"]
            sy = case.get("sy"); sz = case.get("sz")
            # translate ignores sy/sz
            m = Matrix44.translate(v[0], v[1], v[2])
            return _norm(_m4list(m))
        if op == "scale":
            v = case["v"]
            sy = case.get("sy", None)
            sz = case.get("sz", None) if "sz" in case else None
            if sz is None and "sz" not in case:
                sz = None
            m = Matrix44.scale(v[0], sy, sz)
            return _norm(_m4list(m))
        if op == "z_rotate":
            m = Matrix44.z_rotate(case["angle"])
            return _norm(_m4list(m))
        if op == "x_rotate":
            m = Matrix44.x_rotate(case["angle"])
            return _norm(_m4list(m))
        if op == "y_rotate":
            m = Matrix44.y_rotate(case["angle"])
            return _norm(_m4list(m))
        if op == "shear_xy":
            m = Matrix44.shear_xy(case.get("angle_x", 0.0), case.get("angle_y", 0.0))
            return _norm(_m4list(m))
        if op == "from_2d_transformation":
            try:
                m = Matrix44.from_2d_transformation(case["c"])
            except (TypeError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm(_m4list(m))
        if op == "transpose":
            m = Matrix44(case["a"])
            m = m.copy()
            m.transpose()
            return _norm(_m4list(m))
        if op == "determinant":
            m = Matrix44(case["a"])
            return _norm(m.determinant())
        if op == "inverse":
            m = Matrix44(case["a"])
            try:
                m = m.copy()
                m.inverse()
                inv = m
            except (ZeroDivisionError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm(_m4list(inv))
        if op == "is_cartesian":
            m = Matrix44(case["a"])
            try:
                return bool(m.is_cartesian)
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "is_orthogonal":
            m = Matrix44(case["a"])
            try:
                return bool(m.is_orthogonal)
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "has_2d_stretching":
            m = Matrix44(case["a"])
            return bool(has_matrix_2d_stretching(m))
        if op == "has_3d_stretching":
            m = Matrix44(case["a"])
            return bool(has_matrix_3d_stretching(m))
        if op == "axis_rotate":
            try:
                m = Matrix44.axis_rotate(case["axis"], case["angle"])
            except (ZeroDivisionError, ValueError) as e:
                return {"error": type(e).__name__}
            return _norm(_m4list(m))
        if op == "is_finite":
            m = Matrix44(case["a"])
            return bool(m.is_finite)
        if op == "chain":
            a = Matrix44(case["a"]); b = Matrix44(case["b"])
            return _norm(_m4list(Matrix44.chain(a, b)))
        raise AssertionError(f"unknown mat4 op: {op}")


def test_vector_matrix_upstream_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path)
