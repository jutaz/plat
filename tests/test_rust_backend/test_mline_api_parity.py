# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MLINE API additions of upstream test 237 (clear, get_locations,
caps, `set_style` element-count reset, error propagation of the geometry
regeneration) as scripted sessions against the Python oracle.
"""

from __future__ import annotations

import math

from ezdxf.math import Matrix44

from ._bridge import assert_parity
from .test_gfx_mleader_mline_parity import (
    STD_STYLE,
    _dump_mline,
    _ext,
    _py_mline,
    _vec,
    mlist,
)

PKG = "dxf-mleader"
BIN = "mline_runner"

FOUR = {"offsets": [1.0, 0.5, -0.5, -1.0], "start_angle": 90.0, "end_angle": 90.0}
EMPTY = {"offsets": [], "start_angle": 90.0, "end_angle": 90.0}
PATH = [(0, 0), (10, 0), (10, 10)]


def _new_style(mline, style, name):
    doc = mline.doc
    st = doc.mline_styles.new(name)
    for off in style["offsets"]:
        st.elements.append(off)
    st.dxf.start_angle = style["start_angle"]
    st.dxf.end_angle = style["end_angle"]


def _py_step(mline, step, case_id, n):
    op = step["op"]
    if op == "extend":
        mline.extend(step["vertices"])
    elif op == "set_justification":
        mline.set_justification(step["value"])
    elif op == "set_scale_factor":
        mline.set_scale_factor(step["value"])
    elif op == "close":
        mline.close(step["state"])
    elif op == "transform":
        mline.transform(Matrix44(step["m"]))
    elif op == "set_style":
        name = f"X_{case_id}_{n}"
        _new_style(mline, step["style"], name)
        mline.set_style(name)
    elif op == "clear":
        mline.clear()
    elif op == "get_locations":
        return [_vec(v) for v in mline.get_locations()]
    elif op == "start_location":
        return _vec(mline.start_location())
    elif op == "start_caps":
        return mline.start_caps
    elif op == "end_caps":
        return mline.end_caps
    elif op == "set_start_caps":
        mline.start_caps = step["value"]
    elif op == "set_end_caps":
        mline.end_caps = step["value"]
    elif op == "is_closed":
        return mline.is_closed
    elif op == "dump":
        return _dump_mline(mline)
    else:
        raise AssertionError(op)
    return None


def expected(case):
    try:
        mline = _py_mline(case)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    out = []
    for n, step in enumerate(case["ops"]):
        try:
            out.append({"ok": _py_step(mline, step, case["id"], n)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


def _case(id_, ops, style=None, **kw):
    return {
        "id": id_, "kind": "mline_api", "style": style or STD_STYLE,
        "extrusion": kw.pop("extrusion", [0, 0, 1]),
        "scale_factor": kw.pop("scale_factor", 1.0),
        "justification": kw.pop("justification", 0),
        "ops": ops, **kw,
    }


D = {"op": "dump"}
CASES = [
    _case("clear", [_ext(*PATH), {"op": "clear"}, D, {"op": "start_location"}, {"op": "get_locations"}, _ext((1, 1), (2, 2)), D]),
    _case("clear-empty", [{"op": "clear"}, D]),
    _case("get-locations", [_ext(*PATH), {"op": "get_locations"}, {"op": "start_location"}]),
    _case("get-locations-filtered", [_ext((0, 0), (0, 0), (5, 0)), {"op": "get_locations"}]),
    _case("caps-default", [{"op": "start_caps"}, {"op": "end_caps"}, D]),
    _case("caps-toggle", [
        {"op": "set_start_caps", "value": False}, {"op": "start_caps"}, {"op": "end_caps"}, D,
        {"op": "set_end_caps", "value": False}, {"op": "end_caps"}, D,
        {"op": "set_start_caps", "value": True}, {"op": "set_end_caps", "value": True}, D,
    ]),
    _case("caps-with-close", [_ext(*PATH), {"op": "close", "state": True}, {"op": "set_end_caps", "value": False}, D, {"op": "close", "state": False}, D]),
    _case("closed-at-create", [_ext(*PATH), {"op": "is_closed"}, D], close=True),
    _case("set-style-reset", [_ext(*PATH), {"op": "set_style", "style": FOUR}, D, {"op": "set_style", "style": STD_STYLE}, D]),
    _case("set-style-same-count", [_ext(*PATH), {"op": "set_style", "style": {"offsets": [2.0, -2.0], "start_angle": 45.0, "end_angle": 45.0}}, D]),
    _case("set-style-empty-elements", [_ext(*PATH), {"op": "set_style", "style": EMPTY}, D]),
    _case("set-style-no-vertices", [{"op": "set_style", "style": FOUR}, D, _ext(*PATH), D]),
    _case("set-style-single-vertex", [_ext((1, 1)), {"op": "set_style", "style": FOUR}, D]),
    _case("extend-after-style", [_ext((0, 0), (4, 0)), {"op": "set_style", "style": FOUR}, _ext((4, 4)), D]),
    _case("transform-regenerates", [_ext(*PATH), {"op": "transform", "m": mlist(Matrix44.z_rotate(math.pi / 3) @ Matrix44.translate(1, 2, 0))}, D]),
    _case("transform-scale-justified", [_ext(*PATH), {"op": "transform", "m": mlist(Matrix44.scale(3, 3, 3))}, D], justification=2),
    _case("transform-closed", [_ext(*PATH), {"op": "transform", "m": mlist(Matrix44.translate(5, 5, 5))}, D], close=True),
    _case("transform-singular", [_ext(*PATH), {"op": "transform", "m": mlist(Matrix44.scale(0, 0, 0))}, D]),
    _case("transform-empty", [{"op": "transform", "m": mlist(Matrix44.translate(1, 1, 1))}, D]),
    _case("extend-error-then-state", [_ext((0, 0), (10, 0)), {"op": "set_style", "style": EMPTY}, _ext((10, 5)), D]),
    _case("scale-factor-sequence", [_ext(*PATH), {"op": "set_scale_factor", "value": 2.0}, D, {"op": "set_scale_factor", "value": 0.0}, D]),
    _case("justification-sequence", [_ext(*PATH), {"op": "set_justification", "value": 2}, D, {"op": "set_justification", "value": 5}, D]),
]


def test_rust_mline_api_matches_python_oracle(tmp_path):
    by_id = {c["id"]: c for c in CASES}
    assert_parity(CASES, lambda c: expected(by_id[c["id"]]), tmp_path, PKG, BIN)
