# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Vec2/Vec3 (and module distance/lerp) vs upstream Rust."""

from __future__ import annotations

import math

from ezdxf.math._vector import Vec2, Vec3, distance as py_distance, lerp as py_lerp

from ._bridge import assert_parity

SPECIAL = [
    [1.0, 2.0, 3.0],
    [0.0, 0.0, 0.0],
    [1e-300, 2e-300, 3e-300],
    [1e300, 2e300, 3e300],
    [1.0, 1e-9, 0.0],
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 1.0],
]


def _v3(x):
    return Vec3(x)


CASES = []

# Vec3 constructor (ctor via common arm is not exposed in runner; use seq/xyz)
for i, s in enumerate(SPECIAL):
    CASES.append({"id": f"v3-seq-{i}", "ty": "vec3", "op": "seq", "seq": list(s)})
    CASES.append({"id": f"v3-xyz-{i}", "ty": "vec3", "op": "xyz", "a": list(s)})
CASES.append({"id": "v3-new", "ty": "vec3", "op": "new"})
CASES.append({"id": "v3-seq2-err", "ty": "vec3", "op": "seq", "seq": [1]})
CASES.append({"id": "v3-seq4-err", "ty": "vec3", "op": "seq", "seq": [1, 2, 3, 4]})

# arithmetic
for i, s in enumerate(SPECIAL):
    for j, t in enumerate(SPECIAL[:3]):
        CASES.append({"id": f"v3-add-{i}-{j}", "ty": "vec3", "op": "add", "a": list(s), "b": list(t)})
        CASES.append({"id": f"v3-sub-{i}-{j}", "ty": "vec3", "op": "sub", "a": list(s), "b": list(t)})
CASES.append({"id": "v3-mul", "ty": "vec3", "op": "mul", "a": [1, 2, 3], "scalar": 3})
CASES.append({"id": "v3-div", "ty": "vec3", "op": "div", "a": [3, 6, 9], "scalar": 3})
CASES.append({"id": "v3-neg", "ty": "vec3", "op": "neg", "a": [1, 2, 3]})
CASES.append({"id": "v3-eq-t", "ty": "vec3", "op": "eq", "a": [1, 2, 3], "b": [1, 2, 3]})
CASES.append({"id": "v3-eq-f", "ty": "vec3", "op": "eq", "a": [1, 2, 3], "b": [2, 2, 2]})
CASES.append({"id": "v3-null-t", "ty": "vec3", "op": "is_null", "a": [0, 0, 0]})
CASES.append({"id": "v3-null-f", "ty": "vec3", "op": "is_null", "a": [1, 2, 3]})
CASES.append({"id": "v3-abs", "ty": "vec3", "op": "abs", "a": [1, 2, 2]})
CASES.append({"id": "v3-mag2", "ty": "vec3", "op": "magnitude_square", "a": [1, 2, 2]})
CASES.append({"id": "v3-dot", "ty": "vec3", "op": "dot", "a": [1, 2, 2], "b": [4, 5, 6]})
CASES.append({"id": "v3-cross", "ty": "vec3", "op": "cross", "a": [1, 0, 0], "b": [0, 1, 0]})
CASES.append({"id": "v3-norm", "ty": "vec3", "op": "normalize", "a": [0, 3, 4]})
CASES.append({"id": "v3-norm-zero", "ty": "vec3", "op": "normalize", "a": [0, 0, 0]})
CASES.append({"id": "v3-dist", "ty": "vec3", "op": "distance", "a": [1, 2, 3], "b": [4, 6, 3]})
CASES.append({"id": "v3-isclose-t", "ty": "vec3", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 3]})
CASES.append({"id": "v3-isclose-f", "ty": "vec3", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 4]})
CASES.append({"id": "v3-lerp", "ty": "vec3", "op": "lerp", "a": [0, 0, 0], "b": [2, 4, 6], "factor": 0.5})
CASES.append({"id": "v3-proj", "ty": "vec3", "op": "project", "a": [1, 0, 0], "b": [3, 4, 0]})
# runner-specific ops
CASES.append({"id": "v3-ortho", "ty": "vec3", "op": "orthogonal", "a": [1, 2, 3]})
CASES.append({"id": "v3-rotate", "ty": "vec3", "op": "rotate", "a": [1, 0, 0], "b": 1.0})
CASES.append({"id": "v3-rotate-deg", "ty": "vec3", "op": "rotate_deg", "a": [1, 0, 0], "b": 90.0})
CASES.append({"id": "v3-sa", "ty": "vec3", "op": "spatial_angle", "a": [1, 2, 3]})
CASES.append({"id": "v3-sad", "ty": "vec3", "op": "spatial_angle_deg", "a": [1, 2, 3]})
CASES.append({"id": "v3-ab", "ty": "vec3", "op": "angle_between", "a": [1, 0, 0], "b": [0, 1, 0]})
CASES.append({"id": "v3-aa", "ty": "vec3", "op": "angle_about", "a": [1, 0, 0], "b": [0, 0, 1], "c": [0, 1, 0]})
CASES.append({"id": "v3-angle", "ty": "vec3", "op": "angle", "a": [1, 2, 3]})
CASES.append({"id": "v3-angled", "ty": "vec3", "op": "angle_deg", "a": [1, 2, 3]})
CASES.append({"id": "v3-mag", "ty": "vec3", "op": "magnitude", "a": [1, 2, 2]})
CASES.append({"id": "v3-truediv", "ty": "vec3", "op": "truediv", "a": [3, 6, 9], "b": 3.0})
CASES.append({"id": "v3-sum", "ty": "vec3", "op": "sum", "a": [[1, 2, 3], [4, 5, 6]]})
CASES.append({"id": "v3-lt", "ty": "vec3", "op": "lt", "a": [1, 2, 3], "b": [1, 2, 4]})
CASES.append({"id": "v3-get0", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": 0})
CASES.append({"id": "v3-get1", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": 1})
CASES.append({"id": "v3-get2", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": 2})
CASES.append({"id": "v3-get3-err", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": 3})
CASES.append({"id": "v3-getneg-err", "ty": "vec3", "op": "get", "a": [1, 2, 3], "index": -1})
CASES.append({"id": "v3-ctor-err", "ty": "vec3", "op": "ctor", "args": [1]})

# Vec2
for i, s in enumerate([[1.0, 2.0], [0.0, 0.0], [1e-300, 2e-300], [1e300, 2e300], [1.0, 1e-9]]):
    CASES.append({"id": f"v2-seq-{i}", "ty": "vec2", "op": "seq", "seq": list(s)})
CASES.append({"id": "v2-new", "ty": "vec2", "op": "new"})
CASES.append({"id": "v2-tuple3", "ty": "vec2", "op": "seq", "seq": [1, 2, 3]})
CASES.append({"id": "v2-empty-err", "ty": "vec2", "op": "seq", "seq": []})
CASES.append({"id": "v2-scalar-err", "ty": "vec2", "op": "scalar_err"})
for op in ["add", "sub"]:
    CASES.append({"id": f"v2-{op}", "ty": "vec2", "op": op, "a": [2, 3], "b": [7, 7]})
CASES.append({"id": "v2-mul", "ty": "vec2", "op": "mul", "a": [1, 2], "scalar": 3})
CASES.append({"id": "v2-div", "ty": "vec2", "op": "div", "a": [3, 6], "scalar": 3})
CASES.append({"id": "v2-neg", "ty": "vec2", "op": "neg", "a": [1, 2]})
CASES.append({"id": "v2-eq-t", "ty": "vec2", "op": "eq", "a": [1, 2], "b": [1, 2]})
CASES.append({"id": "v2-eq-f", "ty": "vec2", "op": "eq", "a": [1, 2], "b": [2, 2]})
CASES.append({"id": "v2-null-t", "ty": "vec2", "op": "is_null", "a": [0, 0]})
CASES.append({"id": "v2-null-f", "ty": "vec2", "op": "is_null", "a": [1, 2]})
CASES.append({"id": "v2-vec3", "ty": "vec2", "op": "vec3", "a": [1, 2]})
CASES.append({"id": "v2-get0", "ty": "vec2", "op": "get", "a": [1, 2], "index": 0})
CASES.append({"id": "v2-get1", "ty": "vec2", "op": "get", "a": [1, 2], "index": 1})
CASES.append({"id": "v2-get2-err", "ty": "vec2", "op": "get", "a": [1, 2], "index": 2})
CASES.append({"id": "v2-getneg-err", "ty": "vec2", "op": "get", "a": [1, 2], "index": -1})
# runner vec2 ops
CASES.append({"id": "v2-angle", "ty": "vec2", "op": "angle", "a": [1, 2]})
CASES.append({"id": "v2-angled", "ty": "vec2", "op": "angle_deg", "a": [1, 2]})
CASES.append({"id": "v2-fromangle", "ty": "vec2", "op": "from_angle", "a": 1.0, "b": 2.0})
CASES.append({"id": "v2-fromdeg", "ty": "vec2", "op": "from_deg_angle", "a": 90.0, "b": 2.0})
CASES.append({"id": "v2-det", "ty": "vec2", "op": "det", "a": [1, 2], "b": [3, 4]})
CASES.append({"id": "v2-ab", "ty": "vec2", "op": "angle_between", "a": [1, 0], "b": [0, 1]})
CASES.append({"id": "v2-ortho", "ty": "vec2", "op": "orthogonal", "a": [1, 2]})
CASES.append({"id": "v2-rotate", "ty": "vec2", "op": "rotate", "a": [1, 0], "b": 1.0})
CASES.append({"id": "v2-rotated", "ty": "vec2", "op": "rotate_deg", "a": [1, 0], "b": 90.0})
CASES.append({"id": "v2-lerp", "ty": "vec2", "op": "lerp", "a": [0, 0], "b": [2, 4], "factor": 0.5})
CASES.append({"id": "v2-proj", "ty": "vec2", "op": "project", "a": [1, 0], "b": [3, 4]})
CASES.append({"id": "v2-norm", "ty": "vec2", "op": "normalize", "a": [0, 3], "b": 1.0})
CASES.append({"id": "v2-truediv", "ty": "vec2", "op": "truediv", "a": [3, 6], "b": 3.0})
CASES.append({"id": "v2-mag", "ty": "vec2", "op": "magnitude", "a": [1, 2]})
CASES.append({"id": "v2-isclose", "ty": "vec2", "op": "is_close", "a": [1, 2], "b": [1, 2]})
CASES.append({"id": "v2-lt", "ty": "vec2", "op": "lt", "a": [1, 2], "b": [1, 2]})
CASES.append({"id": "v2-ctor-err", "ty": "vec2", "op": "ctor", "args": [1]})


def python_expected(case):
    op = case["op"]
    ty = case.get("ty", "vec3")
    if ty == "vec3":
        if op == "new":
            v = Vec3()
            return [v.x, v.y, v.z]
        if op == "seq":
            try:
                v = Vec3(case["seq"])
            except (TypeError, IndexError, ValueError) as e:
                return {"error": type(e).__name__}
            return [v.x, v.y, v.z]
        if op == "xyz":
            v = Vec3(case["a"])
            return [v.x, v.y, v.z]
        if op == "xy":
            v = Vec3(case["a"][0], case["a"][1])
            return [v.x, v.y, v.z]
        if op == "add":
            return list(Vec3(case["a"]) + Vec3(case["b"]))
        if op == "sub":
            return list(Vec3(case["a"]) - Vec3(case["b"]))
        if op == "mul":
            return list(Vec3(case["a"]) * case["scalar"])
        if op == "div":
            return list(Vec3(case["a"]) / case["scalar"])
        if op == "neg":
            return list(-Vec3(case["a"]))
        if op == "eq":
            return bool(Vec3(case["a"]) == Vec3(case["b"]))
        if op == "is_null":
            return not bool(Vec3(case["a"]))
        if op == "abs":
            return abs(Vec3(case["a"]))
        if op == "magnitude_square":
            return Vec3(case["a"]).magnitude_square
        if op == "dot":
            return Vec3(case["a"]).dot(Vec3(case["b"]))
        if op == "cross":
            return list(Vec3(case["a"]).cross(Vec3(case["b"])))
        if op == "normalize":
            try:
                return list(Vec3(case["a"]).normalize())
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "distance":
            return Vec3(case["a"]).distance(Vec3(case["b"]))
        if op == "isclose":
            return bool(Vec3(case["a"]).isclose(Vec3(case["b"])))
        if op == "lerp":
            return list(Vec3(case["a"]).lerp(Vec3(case["b"]), case["factor"]))
        if op == "project":
            try:
                return list(Vec3(case["a"]).project(Vec3(case["b"])))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "orthogonal":
            return list(Vec3(case["a"]).orthogonal(case.get("ccw", True) if False else True))
        if op == "rotate":
            return list(Vec3(case["a"]).rotate(case["b"]))
        if op == "rotate_deg":
            return list(Vec3(case["a"]).rotate_deg(case["b"]))
        if op == "spatial_angle":
            try:
                return Vec3(case["a"]).spatial_angle
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "spatial_angle_deg":
            try:
                return Vec3(case["a"]).spatial_angle_deg
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "angle_between":
            try:
                return Vec3(case["a"]).angle_between(Vec3(case["b"]))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "angle_about":
            return Vec3(case["a"]).angle_about(Vec3(case["b"]), Vec3(case["c"]))
        if op == "angle":
            return Vec3(case["a"]).angle
        if op == "angle_deg":
            return Vec3(case["a"]).angle_deg
        if op == "magnitude":
            return Vec3(case["a"]).magnitude
        if op == "truediv":
            try:
                return list(Vec3(case["a"]).__truediv__(case["b"]))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "sum":
            return list(Vec3.sum(case["a"]))
        if op == "lt":
            return bool(Vec3(case["a"]) < Vec3(case["b"]))
        if op == "get":
            try:
                return Vec3(case["a"])[case["index"]]
            except (IndexError, TypeError) as e:
                return {"error": type(e).__name__}
        if op == "ctor":
            # runner returns TypeError for bad count; python raises
            try:
                v = Vec3(*case.get("args", []))
                return [v.x, v.y, v.z]
            except TypeError as e:
                return {"error": type(e).__name__}
        raise AssertionError(f"unknown vec3 op: {op}")
    else:
        if op == "new":
            v = Vec2()
            return [v.x, v.y]
        if op == "seq":
            try:
                v = Vec2(case["seq"])
            except (TypeError, IndexError) as e:
                return {"error": type(e).__name__}
            return [v.x, v.y]
        if op == "scalar_err":
            try:
                Vec2(0)
            except TypeError as e:
                return {"error": type(e).__name__}
            raise AssertionError("Vec2(0) should raise TypeError")
        if op == "xy":
            v = Vec2(case["a"][0], case["a"][1])
            return [v.x, v.y]
        if op == "add":
            return list(Vec2(case["a"]) + Vec2(case["b"]))
        if op == "sub":
            return list(Vec2(case["a"]) - Vec2(case["b"]))
        if op == "mul":
            return list(Vec2(case["a"]) * case["scalar"])
        if op == "div":
            return list(Vec2(case["a"]) / case["scalar"])
        if op == "neg":
            return list(-Vec2(case["a"]))
        if op == "eq":
            return bool(Vec2(case["a"]) == Vec2(case["b"]))
        if op == "is_null":
            return not bool(Vec2(case["a"]))
        if op == "vec3":
            v3 = Vec2(case["a"]).vec3
            return [v3.x, v3.y, v3.z]
        if op == "get":
            try:
                return Vec2(case["a"])[case["index"]]
            except (IndexError, TypeError) as e:
                return {"error": type(e).__name__}
        if op == "angle":
            return Vec2(case["a"]).angle
        if op == "angle_deg":
            return Vec2(case["a"]).angle_deg
        if op == "from_angle":
            v = Vec2.from_angle(case["a"], case["b"])
            return [v.x, v.y]
        if op == "from_deg_angle":
            v = Vec2.from_deg_angle(case["a"], case["b"])
            return [v.x, v.y]
        if op == "det":
            return Vec2(case["a"]).det(Vec2(case["b"]))
        if op == "angle_between":
            try:
                return Vec2(case["a"]).angle_between(Vec2(case["b"]))
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "orthogonal":
            v = Vec2(case["a"]).orthogonal(case.get("ccw", True))
            return [v.x, v.y]
        if op == "rotate":
            v = Vec2(case["a"]).rotate(case["b"])
            return [v.x, v.y]
        if op == "rotate_deg":
            v = Vec2(case["a"]).rotate_deg(case["b"])
            return [v.x, v.y]
        if op == "lerp":
            # runner uses a,b,c? Actually runner lerp uses p, point(a[2]), num(a[3])
            # our case: a, b, c? We set a,b,c? Need map. We'll handle below.
            v = Vec2(case["a"]).lerp(Vec2(case["b"]), case.get("factor", case.get("c", 0.5)))
            return [v.x, v.y]
        if op == "project":
            try:
                v = Vec2(case["a"]).project(Vec2(case["b"]))
                return [v.x, v.y]
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "normalize":
            try:
                v = Vec2(case["a"]).normalize(case.get("b", 1.0))
                return [v.x, v.y]
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "truediv":
            try:
                v = Vec2(case["a"]).__truediv__(case["b"])
                return [v.x, v.y]
            except ZeroDivisionError as e:
                return {"error": type(e).__name__}
        if op == "magnitude":
            return Vec2(case["a"]).magnitude
        if op == "is_close":
            return bool(Vec2(case["a"]).isclose(Vec2(case["b"])))
        if op == "lt":
            return bool(Vec2(case["a"]) < Vec2(case["b"]))
        if op == "ctor":
            try:
                v = Vec2(*case.get("args", []))
                return [v.x, v.y]
            except TypeError as e:
                return {"error": type(e).__name__}
        raise AssertionError(f"unknown vec2 op: {op}")


def test_vector_matrix_upstream_parity(tmp_path):
    # fix lerp case field name
    for c in CASES:
        if c.get("op") == "lerp" and "c" in c and "factor" not in c:
            c["factor"] = c.pop("c")
    assert_parity(CASES, python_expected, tmp_path)
