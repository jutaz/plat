# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_666_wgs84_transform and test_518_header_guid.

WGS84: gps_to_world_mercator / world_mercator_to_gps for every DATA row of the
upstream test, both the pure Python and (when built) the Cython variants are
the oracle; Rust (`math_runner`) must match bit for bit, including the inverse
projection of the projected (unrounded) coordinates and the rounded ones.

GUID: `ezdxf.tools.guid()` is random (uuid4) by design, so only the upstream
invariant is portable: the AutoCAD pattern `{8-4-4-4-12}` upper-case hex, plus
length 38. Both sides are checked against the pattern; values are not compared.
"""
from __future__ import annotations

import re

import pytest

from ezdxf.math import Vec2
from ezdxf.math import _construct as py
from ezdxf.tools import guid

from ._bridge import assert_parity, run_rust_runner

try:
    from ezdxf.acc import construct as cy
except ImportError:  # pragma: no cover
    cy = None

DATA = [
    [(15, 47), (1669792.36, 5910809.62)],
    [(-15, 47), (-1669792.36, 5910809.62)],
    [(15, -47), (1669792.36, -5910809.62)],
    [(-15, -47), (-1669792.36, -5910809.62)],
    [(0, 0), (0, 0)],
]

CASES: list[dict] = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


for deg, coords in DATA:
    case("gps_to_world_mercator", *deg)
    projected = py.gps_to_world_mercator(*deg)
    case("world_mercator_to_gps", projected[0], projected[1])
    case("world_mercator_to_gps", *coords)
    case("world_mercator_to_gps", *coords, 1e-3)


def _norm(t):
    return [float(c) for c in t]


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        return _norm(getattr(py, fn)(*a))
    except Exception as e:
        return {"error": type(e).__name__}


def test_upstream_data_oracle():
    for deg, coords in DATA:
        projected = Vec2(py.gps_to_world_mercator(*deg))
        assert projected.round(2).isclose(Vec2(coords))
        assert Vec2(py.world_mercator_to_gps(projected.x, projected.y)).isclose(Vec2(deg))
        if cy is not None:
            cp = Vec2(cy.gps_to_world_mercator(*deg))
            assert cp.round(2).isclose(Vec2(coords))
            assert Vec2(cy.world_mercator_to_gps(cp.x, cp.y)).isclose(Vec2(deg))


def test_wgs84_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-math", "math_runner")


HEX4, HEX8, HEX12 = "[0-9A-F]{4}", "[0-9A-F]{8}", "[0-9A-F]{12}"
AUTOCAD_PATTERN = f"{{{HEX8}-{HEX4}-{HEX4}-{HEX4}-{HEX12}}}"


def test_guid_string_matches_autocad_pattern(tmp_path):
    assert re.fullmatch(AUTOCAD_PATTERN, guid()) is not None
    out = run_rust_runner(
        [{"id": f"g{i}", "fn": "guid", "args": []} for i in range(5)],
        tmp_path, "dxf-tools", "tools_runner",
    )
    for g in out.values():
        assert re.fullmatch(AUTOCAD_PATTERN, g) is not None
        assert len(g) == len(guid()) == 38
