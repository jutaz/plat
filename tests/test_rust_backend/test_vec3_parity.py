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

import json
import shutil
import subprocess
from pathlib import Path

import pytest

from ezdxf.math._vector import Vec3

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
RUNNER_PKG = "dxf-math"
RUNNER_BIN = "vec3_fixture_runner"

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
        except TypeError:
            return {"error": "InvalidSequenceLength"}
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


def run_rust_runner(cases: list[dict], tmp_path: Path) -> dict[str, object]:
    cargo = shutil.which("cargo")
    if cargo is None:
        pytest.skip("cargo not on PATH")
    src = tmp_path / "in.json"
    dst = tmp_path / "out.json"
    src.write_text(json.dumps({"cases": cases}))
    cmd = [
        cargo,
        "run",
        "--quiet",
        "-p",
        RUNNER_PKG,
        "--bin",
        RUNNER_BIN,
        "--",
        str(src),
        str(dst),
    ]
    subprocess.run(cmd, cwd=REPO_ROOT / "rust", check=True, capture_output=True)
    out = json.loads(dst.read_text())
    return {r["id"]: r["value"] for r in out["results"]}


def test_rust_vec3_matches_python_oracle(tmp_path):
    """Every PoC case: Rust output == live Python Vec3 result."""
    actual = run_rust_runner(CASES, tmp_path)
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        norm_want = list(want) if isinstance(want, list) else want
        norm_got = list(got) if isinstance(got, list) else got
        # Rust error shape {"error": ...} vs oracle {"error": ...}: compare keys.
        if isinstance(norm_want, dict) and isinstance(norm_got, dict):
            if set(norm_want) != set(norm_got):
                mismatches.append((case["id"], want, got))
        elif norm_got != norm_want:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
