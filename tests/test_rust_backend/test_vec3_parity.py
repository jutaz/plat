# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: existing Vec3 assertions evaluated against the Rust PoC.

Pattern for the whole suite: Python implementation is the oracle, Rust
recomputes the same cases through a JSON ABI (`vec3_fixture_runner`),
pytest asserts equality. No test logic is forked; adding a new op means
adding one case here plus the matching arm in Rust.

Extension recipe per suite:
- test_06_math (pure functions) -> cases in this style, asserted live.
- test_00/01 (codec/entities) -> DXF round-trip corpus from examples_dxf/,
  same JSON-bridge shape with file payloads.
"""

from __future__ import annotations

from ezdxf.math._vector import Vec3

from ._bridge import assert_parity

CASES = [
    {"id": "new", "op": "new"},
    {"id": "seq2", "op": "seq", "seq": [2, 3]},
    {"id": "seq3", "op": "seq", "seq": [2, 3, 4]},
    {"id": "seq1-err", "op": "seq", "seq": [0]},
    {"id": "seq4-err", "op": "seq", "seq": [1, 2, 3, 4]},
    {"id": "xy", "op": "xy", "a": [1, 2]},
    {"id": "xyz", "op": "xyz", "a": [1, 2, 3]},
    {"id": "add", "op": "add", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "sub", "op": "sub", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "mul", "op": "mul", "a": [1, 2, 3], "scalar": 3},
    {"id": "div", "op": "div", "a": [3, 6, 9], "scalar": 3},
    {"id": "neg", "op": "neg", "a": [1, 2, 3]},
    {"id": "eq-true", "op": "eq", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "eq-false", "op": "eq", "a": [1, 2, 3], "b": [2, 2, 2]},
    {"id": "null-true", "op": "is_null", "a": [0, 0, 0]},
    {"id": "null-false", "op": "is_null", "a": [1, 2, 3]},
    # Extended API needed for entity transforms (Line.transform etc.):
    {"id": "abs", "op": "abs", "a": [1, 2, 2]},
    {"id": "mag2", "op": "magnitude_square", "a": [1, 2, 2]},
    {"id": "dot", "op": "dot", "a": [1, 2, 2], "b": [4, 5, 6]},
    {"id": "cross", "op": "cross", "a": [1, 0, 0], "b": [0, 1, 0]},
    {"id": "normalize", "op": "normalize", "a": [0, 3, 4]},
    {"id": "normalize-zero", "op": "normalize", "a": [0, 0, 0]},
    {"id": "distance", "op": "distance", "a": [1, 2, 3], "b": [4, 6, 3]},
    {"id": "isclose-true", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "isclose-false", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 4]},
    {"id": "lerp", "op": "lerp", "a": [0, 0, 0], "b": [2, 4, 6], "factor": 0.5},
    {"id": "project", "op": "project", "a": [1, 0, 0], "b": [3, 4, 0]},
]


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_602_vec3)."""
    op = case["op"]
    if op == "new":
        v = Vec3()
        return [v.x, v.y, v.z]
    if op == "seq":
        try:
            v = Vec3(case["seq"])
        except TypeError as e:
            return {"error": type(e).__name__}
        return [v.x, v.y, v.z]
    if op == "xy":
        v = Vec3(case["a"][0], case["a"][1])
        return [v.x, v.y, v.z]
    if op == "xyz":
        v = Vec3(case["a"])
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
        return list(Vec3(case["a"]).project(Vec3(case["b"])))
    raise AssertionError(f"unknown op: {op}")


def test_rust_vec3_matches_python_oracle(tmp_path):
    """Every PoC case: Rust output == live Python Vec3 result."""
    assert_parity(CASES, python_expected, tmp_path)
