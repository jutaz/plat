"""Generate inspectable Vec3 fixtures (debug aid).

The parity test `tests/test_rust_backend/test_vec3_parity.py` builds these
cases in-memory and compares live Python vs Rust results, so no golden file
can go stale. This script dumps the same cases to
`rust/fixtures/vec3.json` for manual inspection.
"""

from __future__ import annotations

import json
from pathlib import Path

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
    {"id": "rsub", "op": "sub", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "mul", "op": "mul", "a": [1, 2, 3], "scalar": 3},
    {"id": "div", "op": "div", "a": [3, 6, 9], "scalar": 3},
    {"id": "neg", "op": "neg", "a": [1, 2, 3]},
    {"id": "eq-true", "op": "eq", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "eq-false", "op": "eq", "a": [1, 2, 3], "b": [2, 2, 2]},
    {"id": "null-true", "op": "is_null", "a": [0, 0, 0]},
    {"id": "null-false", "op": "is_null", "a": [1, 2, 3]},
]

CASES_VEC2 = [
    {"id": "new", "ty": "vec2", "op": "new"},
    {"id": "tuple2", "ty": "vec2", "op": "seq", "seq": [2, 3]},
    {"id": "tuple3", "ty": "vec2", "op": "seq", "seq": [1, 2, 3]},
    {"id": "add", "ty": "vec2", "op": "add", "a": [2, 3], "b": [7, 7]},
    {"id": "sub", "ty": "vec2", "op": "sub", "a": [2, 3], "b": [7, 7]},
    {"id": "vec3", "ty": "vec2", "op": "vec3", "a": [1, 2]},
]


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    fixtures = root / "rust" / "fixtures"
    fixtures.mkdir(parents=True, exist_ok=True)
    (fixtures / "vec3.json").write_text(json.dumps({"cases": CASES}, indent=2) + "\n")
    (fixtures / "vec2.json").write_text(json.dumps({"cases": CASES_VEC2}, indent=2) + "\n")
    print(f"wrote {fixtures / 'vec3.json'} and {fixtures / 'vec2.json'}")


if __name__ == "__main__":
    main()
