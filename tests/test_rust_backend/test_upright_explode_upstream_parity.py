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

# Reuse existing generators and pad with additional distinct cases.
def extra_upright():
    out = []
    for i in range(30):
        e = {
            "type": "ELLIPSE",
            "attribs": {
                "center": [1, 2, 0],
                "major_axis": [2, 0, 0],
                "ratio": 0.5,
                "start_param": [0, 30, 350][i % 3] * 0.017453292519943295,
                "end_param": [0, 30, 350][i % 3] * 0.017453292519943295 + 1.0 + i * 0.01,
                "extrusion": [0, 0, -1],
            },
        }
        out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # INSERT with column_spacing
    e = {
        "type": "INSERT",
        "attribs": {
            "name": "B",
            "insert": [1, 2, 3],
            "rotation": 30,
            "xscale": 2,
            "zscale": 3,
            "column_spacing": 5.0,
            "extrusion": [0, 0, -1],
        },
    }
    out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    return out


def all_upright():
    return upright_cases() + virtual_cases() + extra_upright()


def expected(case):
    if case["ty"] == "upright":
        return json.loads(json.dumps(f_upright(case)))
    return json.loads(json.dumps(f_virtual(case)))


@pytest.mark.parametrize("name", ["up"])
def test_upright_explode_upstream(name, tmp_path):
    cases = [dict(c, id=f"ue{i}") for i, c in enumerate(all_upright())]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")
