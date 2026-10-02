# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Path.user_data (708a) against Rust.

`user_data` is JSON data attached to a path; it must survive clone-like
operations (reversed, transform, sub_paths) exactly like the oracle. Python's
by-reference sharing (`clone().user_data is data`) has no JSON equivalent and
is covered by the value equality of the same cases.

Not ported (oracle evidence only): BoundaryPathState attachment by
`from_hatch_boundary_path` lives in dxf-doc/dxf-entity (hatch geometry), which
other lanes own; HATCH polyline/edge-path -> Path conversions are exercised by
test_addons_geo_parity and the explode/extents parity tests.
"""

from __future__ import annotations

from ezdxf.math import Matrix44
from ezdxf.path import Path

from ._bridge import assert_parity
from .test_path_core_parity import enc

SCRIPTS = {
    "default": [["user_data"]],
    "set_get": [["set_user_data", [1, 2, 3]], ["user_data"]],
    "set_str": [["set_user_data", "data"], ["line_to", [1, 2, 3]], ["user_data"]],
    "reversed": [["set_user_data", "data"], ["line_to", [1, 2, 3]], ["reversed"], ["user_data"]],
    "transform": [
        ["set_user_data", "data"],
        ["line_to", [1, 2, 3]],
        ["transform", [float(x) for x in Matrix44()]],
        ["user_data"],
    ],
    "sub_paths": [
        ["set_user_data", {"a": [1, 2]}],
        ["line_to", [1, 2, 3]],
        ["move_to", [7, 8, 9]],
        ["line_to", [7, 8, 9]],
        ["sub_paths_user_data"],
    ],
}
CASES = [{"id": k, "fn": "path", "args": [[0, 0, 0], ops]} for k, ops in SCRIPTS.items()]


def expected(c):
    path = Path(c["args"][0])
    out = []
    for op in c["args"][1]:
        name = op[0]
        if name == "set_user_data":
            path.user_data = op[1]
        elif name == "user_data":
            out.append(path.user_data)
        elif name == "line_to":
            path.line_to(op[1])
        elif name == "move_to":
            path.move_to(op[1])
        elif name == "reversed":
            path = path.reversed()
        elif name == "transform":
            path = path.transform(Matrix44(op[1]))
        elif name == "sub_paths_user_data":
            out.append([p.user_data for p in path.sub_paths()])
    return out


def run_case(c):
    return expected(c)


def test_user_data_parity(tmp_path):
    from ._bridge import run_rust_runner

    got = run_rust_runner(CASES, tmp_path, pkg="dxf-path", bin="path_runner")
    for c in CASES:
        assert got[c["id"]]["out"] == expected(c), c["id"]
