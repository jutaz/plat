# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Shared JSON-bridge harness for Rust parity tests.

Python is the oracle: each parity test defines cases + a live `expected`
function using the Python implementation, the Rust fixture runner recomputes
the same cases, this module asserts equality. No test logic is forked.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from typing import Callable

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent.parent


def run_rust_runner(
    cases: list[dict],
    tmp_path: Path,
    pkg: str = "dxf-math",
    bin: str = "vec3_fixture_runner",
) -> dict[str, object]:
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
        pkg,
        "--bin",
        bin,
        "--",
        str(src),
        str(dst),
    ]
    subprocess.run(cmd, cwd=REPO_ROOT / "rust", check=True, capture_output=True)
    out = json.loads(dst.read_text())
    return {r["id"]: r["value"] for r in out["results"]}


def assert_parity(
    cases: list[dict],
    expected: Callable[[dict], object],
    tmp_path: Path,
    pkg: str = "dxf-math",
    bin: str = "vec3_fixture_runner",
) -> None:
    """Every case: Rust output == live Python result."""
    actual = run_rust_runner(cases, tmp_path, pkg, bin)
    mismatches = []
    for case in cases:
        want = expected(case)
        got = actual[case["id"]]
        norm_want = list(want) if isinstance(want, list) else want
        norm_got = list(got) if isinstance(got, list) else got
        # Error shapes {"error": <ExcTypeName>} compare by full equality:
        # both sides emit the Python exception type name.
        if isinstance(norm_want, dict) and isinstance(norm_got, dict):
            if norm_want != norm_got:
                mismatches.append((case["id"], want, got))
        elif norm_got != norm_want:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
