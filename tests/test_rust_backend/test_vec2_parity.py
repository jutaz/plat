# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: existing Vec2 assertions evaluated against Rust.

Mirrors the `test_603_vec2.py` constructor + arithmetic surface. Python
`Vec2` is the oracle, Rust recomputes through the JSON bridge.
"""

from __future__ import annotations

from ezdxf.math._vector import Vec2

from ._bridge import assert_parity

CASES = [
    {"id": "new", "ty": "vec2", "op": "new"},
    {"id": "tuple2", "ty": "vec2", "op": "seq", "seq": [2, 3]},
    # Vec2 ignores extra components, unlike Vec3:
    {"id": "tuple3", "ty": "vec2", "op": "seq", "seq": [1, 2, 3]},
    {"id": "empty-seq-err", "ty": "vec2", "op": "seq", "seq": []},
    {"id": "scalar-err", "ty": "vec2", "op": "scalar_err"},
    {"id": "xy", "ty": "vec2", "op": "xy", "a": [1, 2]},
    {"id": "add", "ty": "vec2", "op": "add", "a": [2, 3], "b": [7, 7]},
    {"id": "sub", "ty": "vec2", "op": "sub", "a": [2, 3], "b": [7, 7]},
    {"id": "rsub", "ty": "vec2", "op": "sub", "a": [7, 7], "b": [2, 3]},
    {"id": "mul", "ty": "vec2", "op": "mul", "a": [1, 2], "scalar": 3},
    {"id": "div", "ty": "vec2", "op": "div", "a": [3, 6], "scalar": 3},
    {"id": "neg", "ty": "vec2", "op": "neg", "a": [1, 2]},
    {"id": "eq-true", "ty": "vec2", "op": "eq", "a": [1, 2], "b": [1, 2]},
    {"id": "eq-false", "ty": "vec2", "op": "eq", "a": [1, 2], "b": [2, 2]},
    {"id": "null-true", "ty": "vec2", "op": "is_null", "a": [0, 0]},
    {"id": "null-false", "ty": "vec2", "op": "is_null", "a": [1, 2]},
    {"id": "vec3", "ty": "vec2", "op": "vec3", "a": [1, 2]},
    {"id": "get0", "ty": "vec2", "op": "get", "a": [1, 2], "index": 0},
    {"id": "get1", "ty": "vec2", "op": "get", "a": [1, 2], "index": 1},
    {"id": "get2-err", "ty": "vec2", "op": "get", "a": [1, 2], "index": 2},
    {"id": "getneg-err", "ty": "vec2", "op": "get", "a": [1, 2], "index": -1},
]


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_603_vec2)."""
    op = case["op"]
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
        except IndexError as e:
            return {"error": type(e).__name__}
    raise AssertionError(f"unknown op: {op}")


def test_rust_vec2_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python Vec2 result."""
    assert_parity(CASES, python_expected, tmp_path)
