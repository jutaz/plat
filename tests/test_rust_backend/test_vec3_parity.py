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
    raise AssertionError(f"unknown op: {op}")


def test_rust_vec3_matches_python_oracle(tmp_path):
    """Every PoC case: Rust output == live Python Vec3 result."""
    assert_parity(CASES, python_expected, tmp_path)
