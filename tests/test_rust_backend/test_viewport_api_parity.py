# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VIEWPORT API (upstream test 211) against the Python oracle.

Frozen-layer list, visibility, clipping rectangle, scale / view direction /
transformation matrix and modelspace limits (fast and rotated path).
"""

from __future__ import annotations

from ezdxf.entities.viewport import Viewport

from ._bridge import assert_parity
from .test_viewport_parity import (
    ACDBVIEWPORT_ATTRS,
    ENTITY_ATTRS,
    SUBCLASS_MARKER,
    freeze,
    merged_viewport_codes,
    viewport_schema,
)

PKG = "dxf-entity"
BIN = "poly_viewport_runner"

FROZEN_TEXT = """0
VIEWPORT
5
0
330
0
100
AcDbEntity
8
VIEWPORTS
100
AcDbViewport
10
1.0
20
2.0
30
0.0
40
100.0
41
50.0
68
2
69
2
331
AB
331
Cd
331
ZZ
"""


def flat(m):
    return [x for row in m.rows() for x in row]


def vp_json(v):
    if isinstance(v, tuple):
        return [vp_json(x) for x in v]
    if isinstance(v, list):
        return [vp_json(x) for x in v]
    return freeze(v)


def run_py_step(vp, step):
    op = step["op"]
    name = step.get("name", "")
    if op == "freeze":
        vp.freeze(name)
    elif op == "thaw":
        vp.thaw(name)
    elif op == "is_frozen":
        return vp.is_frozen(name)
    elif op == "frozen":
        return list(vp.frozen_layers)
    elif op == "is_visible":
        return vp.is_visible
    elif op == "corners":
        return vp_json(vp.clipping_rect_corners())
    elif op == "rect":
        return vp_json(vp.clipping_rect())
    elif op == "has_extended_clipping_path":
        return vp.has_extended_clipping_path
    elif op == "scale":
        return vp.get_scale()
    elif op == "view_direction":
        return vp_json(vp.get_view_direction())
    elif op == "is_top_view":
        return vp.is_top_view
    elif op == "view_center":
        return vp_json(vp.get_view_center_point())
    elif op == "matrix":
        return flat(vp.get_transformation_matrix())
    elif op == "aspect":
        return vp.get_aspect_ratio()
    elif op == "limits":
        return list(vp.get_modelspace_limits())
    elif op == "post_load":
        class D:
            pass

        class E:
            def __init__(self, n):
                self.dxf = D()
                self.dxf.name = n

        class Doc:
            entitydb = {h: E(n) for h, n in step["names"].items()}

        vp.post_load_hook(Doc())
        return list(vp.frozen_layers)
    else:
        raise AssertionError(op)
    return None


def py_case(case):
    try:
        if case["text"] is not None:
            vp = Viewport.from_text(case["text"])
        else:
            vp = Viewport.new(handle="ABBA", owner="0", dxfattribs=dict(case["dxfattribs"]))
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    out = []
    for step in case["steps"]:
        try:
            out.append({"ok": run_py_step(vp, step)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


ALL = [
    {"op": n}
    for n in (
        "is_visible", "corners", "rect", "has_extended_clipping_path", "scale",
        "view_direction", "is_top_view", "view_center", "matrix", "aspect", "limits",
    )
]


def case(id_, attribs, steps=ALL, text=None):
    return {"id": id_, "ty": "viewport_api", "text": text, "dxfattribs": attribs, "steps": steps}


CASES = [
    case("defaults", {}),
    case("upstream-limits", {"width": 3, "height": 2, "view_center_point": (5, 7), "view_height": 6}),
    case("upstream-rotated", {"width": 2, "height": 1, "center": (2, 2), "view_height": 2, "view_twist_angle": 90}),
    case("target-point", {"width": 4, "height": 2, "center": (1, 1), "view_height": 4, "view_target_point": (3, 4, 0), "view_center_point": (1, 2)}),
    case("rotated-center", {"width": 4, "height": 3, "center": (10, 5), "view_height": 6, "view_twist_angle": 33.5, "view_center_point": (2, 3), "view_target_point": (1, 1, 0)}),
    case("zero-height", {"width": 4, "height": 0, "view_height": 2}),
    case("zero-width", {"width": 0, "height": 2, "view_height": 2}),
    case("zero-view-height", {"width": 4, "height": 2, "view_height": 0}),
    case("zero-height-rotated", {"width": 4, "height": 0, "view_height": 2, "view_twist_angle": 45}),
    case("zero-view-height-rotated", {"width": 4, "height": 2, "view_height": 0, "view_twist_angle": 45}),
    case("status-visible", {"status": 1, "id": 0}),
    case("status-off", {"status": 0, "id": 5}),
    case("status-offscreen", {"status": -1}),
    case("id-only", {"id": 1}),
    case("id-two", {"id": 2}),
    case("direction-zero", {"view_direction_vector": (0, 0, 0)}),
    case("direction-side", {"view_direction_vector": (0, -3, 3)}),
    case("direction-top", {"view_direction_vector": (0, 0, 5)}),
    case("direction-bottom", {"view_direction_vector": (0, 0, -1)}),
    case("extended-clip-flag-only", {"flags": 0x10000}),
    case("extended-clip-handle", {"flags": 0x10000, "clipping_boundary_handle": "2A"}),
    case("extended-handle-no-flag", {"clipping_boundary_handle": "2A"}),
    case("extended-handle-zero", {"flags": 0x10000, "clipping_boundary_handle": "0"}),
    case("freeze", {}, [
        {"op": "freeze", "name": "Walls"}, {"op": "freeze", "name": "WALLS"},
        {"op": "frozen"}, {"op": "is_frozen", "name": "walls"}, {"op": "is_frozen", "name": "x"},
        {"op": "thaw", "name": "WaLLs"}, {"op": "thaw", "name": "nope"}, {"op": "frozen"},
        {"op": "freeze", "name": "A"}, {"op": "freeze", "name": "b"}, {"op": "thaw", "name": "A"}, {"op": "frozen"},
    ]),
    case("post-load", {}, [
        {"op": "post_load", "names": {"AB": "Layer1", "ZZ": "Other"}},
        {"op": "frozen"},
    ], text=FROZEN_TEXT),
    case("loaded-frozen-raw", {}, [{"op": "frozen"}, {"op": "is_frozen", "name": "ab"}, {"op": "corners"}, {"op": "scale"}], text=FROZEN_TEXT),
]


def payload(c):
    return {
        **c,
        "dxftype": "VIEWPORT",
        "marker": SUBCLASS_MARKER,
        "schema": viewport_schema(),
        "mapping": {str(k): v for k, v in merged_viewport_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBVIEWPORT_ATTRS},
        ],
    }


def test_rust_viewport_api_matches_python_oracle(tmp_path):
    by_id = {c["id"]: c for c in CASES}
    assert_parity(
        [payload(c) for c in CASES],
        lambda c: py_case(by_id[c["id"]]),
        tmp_path, PKG, BIN,
    )
