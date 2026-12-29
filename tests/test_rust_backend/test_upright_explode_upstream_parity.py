import json
import math

import pytest

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import (
    err,
    upright_cases,
    virtual_cases,
    f_upright,
    f_virtual,
    build_entity,
    dump_entity,
)

FLIPPED = [0, 0, -1]


def extra_upright():
    out = []
    # Required: ellipse edges handled in virtual_boundary_paths, not here.
    # Required upright variations for HATCH/MPOLYGON are covered by virtual_cases.
    # INSERT with rows and columns.
    e = {
        "type": "INSERT",
        "attribs": {
            "name": "B",
            "insert": [1, 2, 3],
            "rotation": 30,
            "xscale": 2,
            "zscale": 3,
            "column_spacing": 5.0,
            "row_count": 2,
            "column_count": 2,
            "row_spacing": 1.0,
            "extrusion": FLIPPED,
        },
    }
    out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # Every other type with elevation/z not 0.
    for ext in ([0, 0, -1], [0, 0, 1]):
        for el in (0.0, 2.0):
            e = {
                "type": "CIRCLE",
                "attribs": {"center": [1, 2, 3], "radius": 2, "extrusion": ext, "elevation": el},
            }
            out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # 150 distinct ELLIPSE upright cases.
    for i in range(150):
        ang = (i * 7) % 360
        e = {
            "type": "ELLIPSE",
            "attribs": {
                "center": [1, 2, 0],
                "major_axis": [2, 0, 0],
                "ratio": 0.5,
                "start_param": ang * 0.017453292519943295,
                "end_param": (ang + 10 + i) * 0.017453292519943295,
                "extrusion": FLIPPED,
            },
        }
        out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    return out


def extra_virtual():
    out = []
    for end in (0, 180, 360, 720, -360):
        for extr in ([0, 0, 1], [0, 0, -1], [1, 1, 1]):
            for elev in (0.0, 2.0):
                paths = [{"type": "edge", "edges": [
                    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
                     "start_angle": 0, "end_angle": end, "ccw": True},
                    {"type": "ellipse", "center": [0, 0], "major_axis": [1, 0], "ratio": 0.25,
                     "start_angle": 30, "end_angle": 250, "ccw": False},
                ]}]
                out.append({"ty": "virtual_boundary_paths",
                            "attribs": {"extrusion": extr, "elevation": [0, 0, elev]},
                            "paths": paths})
    # polyline with bulges
    out.append({"ty": "virtual_boundary_paths", "attribs": {}, "paths": [
        {"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0.5], [1, 1, 0]], "closed": True}]})
    return out


def all_upright():
    return upright_cases() + extra_upright() + extra_virtual()


def expected(case):
    if case["ty"] == "upright":
        return json.loads(json.dumps(f_upright(case)))
    return json.loads(json.dumps(f_virtual(case)))


@pytest.mark.parametrize("name", ["up"])
def test_upright_explode_upstream(name, tmp_path):
    cases = [dict(c, id=f"ue{i}") for i, c in enumerate(all_upright())]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")
