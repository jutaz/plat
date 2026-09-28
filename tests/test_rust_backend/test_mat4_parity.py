# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: existing Matrix44 assertions evaluated against Rust.

Mirrors the `test_605_matrix44.py` constructor + multiply + transform
surface. Python `Matrix44` is the oracle, Rust recomputes through the
JSON bridge. Cases use integer-valued matrices only, so naive and
BLAS summation orders agree bit-for-bit.
"""

from __future__ import annotations

from ezdxf.math import Matrix44

from ._bridge import assert_parity

T1 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 2.0, 3.0, 1.0]
T2 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 4.0, 5.0, 6.0, 1.0]
S2 = [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0]

CASES = [
    {"id": "new", "ty": "mat4", "op": "new"},
    {"id": "from16", "ty": "mat4", "op": "from16", "a": T1},
    {
        "id": "from_rows",
        "ty": "mat4",
        "op": "from_rows",
        "rows": [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [1.0, 2.0, 3.0, 1.0],
        ],
    },
    {"id": "bad-count", "ty": "mat4", "op": "bad_count", "a": list(range(15))},
    {
        "id": "bad-args",
        "ty": "mat4",
        "op": "bad_args2",
        "rows": [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
        ],
    },
    {"id": "get", "ty": "mat4", "op": "get", "a": T1, "row": 3, "col": 1},
    {"id": "get-oob", "ty": "mat4", "op": "get", "a": T1, "row": 0, "col": 4},
    {"id": "get-neg", "ty": "mat4", "op": "get", "a": T1, "row": -1, "col": -1},
    {"id": "set", "ty": "mat4", "op": "set", "a": T1, "row": 0, "col": 0, "value": 5},
    {"id": "set-oob", "ty": "mat4", "op": "set", "a": T1, "row": 4, "col": 4, "value": 0},
    {"id": "get-row", "ty": "mat4", "op": "get_row", "a": T1, "row": 3},
    {"id": "get-row-oob", "ty": "mat4", "op": "get_row", "a": T1, "row": 4},
    {"id": "mul", "ty": "mat4", "op": "mul", "a": T1, "b": T2},
    {"id": "mul-scale", "ty": "mat4", "op": "mul", "a": S2, "b": T1},
    {"id": "transform", "ty": "mat4", "op": "transform", "a": T1, "v": [10, 20, 30]},
    {"id": "transform-scale", "ty": "mat4", "op": "transform", "a": S2, "v": [1, 2, 3]},
    {"id": "direction", "ty": "mat4", "op": "direction", "a": T1, "v": [1, 0, 0]},
    {"id": "chain", "ty": "mat4", "op": "chain", "a": T1, "b": T2},
    # Constructors used by entity transforms:
    {"id": "translate", "ty": "mat4", "op": "translate", "v": [1, 2, 3]},
    {"id": "scale", "ty": "mat4", "op": "scale", "v": [2, 2], "sy": 2.0},
    {"id": "z-rotate", "ty": "mat4", "op": "z_rotate", "angle": 0.7853981633974483},
]


def as_floats(m: Matrix44) -> list[float]:
    return [float(v) for v in m]


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_605)."""
    op = case["op"]
    if op == "new":
        return as_floats(Matrix44())
    if op == "from16":
        return as_floats(Matrix44(case["a"]))
    if op == "from_rows":
        return as_floats(Matrix44(*case["rows"]))
    if op == "bad_count":
        try:
            Matrix44(case["a"])
        except ValueError as e:
            return {"error": type(e).__name__}
        raise AssertionError("16-count check should raise ValueError")
    if op == "bad_args2":
        try:
            Matrix44(*case["rows"])
        except ValueError as e:
            return {"error": type(e).__name__}
        raise AssertionError("2-arg call should raise ValueError")
    if op == "get":
        try:
            return float(Matrix44(case["a"])[case["row"], case["col"]])
        except IndexError as e:
            return {"error": type(e).__name__}
    if op == "set":
        m = Matrix44(case["a"])
        try:
            m[case["row"], case["col"]] = case["value"]
        except IndexError as e:
            return {"error": type(e).__name__}
        return as_floats(m)
    if op == "get_row":
        try:
            return [float(v) for v in Matrix44(case["a"]).get_row(case["row"])]
        except IndexError as e:
            return {"error": type(e).__name__}
    if op == "mul":
        return as_floats(Matrix44(case["a"]) * Matrix44(case["b"]))
    if op == "transform":
        v = Matrix44(case["a"]).transform(case["v"])
        return [v.x, v.y, v.z]
    if op == "direction":
        v = Matrix44(case["a"]).transform_direction(case["v"])
        return [v.x, v.y, v.z]
    if op == "chain":
        return as_floats(Matrix44.chain(Matrix44(case["a"]), Matrix44(case["b"])))
    if op == "translate":
        return as_floats(Matrix44.translate(*case["v"]))
    if op == "scale":
        sx = case["v"][0]
        sy = case.get("sy")
        sz = case.get("sz")
        return as_floats(Matrix44.scale(sx, sy, sz))
    if op == "z_rotate":
        return as_floats(Matrix44.z_rotate(case["angle"]))
    raise AssertionError(f"unknown op: {op}")


def test_rust_mat4_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python Matrix44 result."""
    assert_parity(CASES, python_expected, tmp_path)
