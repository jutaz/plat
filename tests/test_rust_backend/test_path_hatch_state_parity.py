# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.path.from_hatch_boundary_path` with the BoundaryPathState
attached to `Path.user_data` (708a), through the hatch_doc_runner.

Covers polyline- and edge-path boundaries, path type flags, OCS/elevation and
the MPOLYGON-style offset.
"""

from __future__ import annotations

import ezdxf
from ezdxf.entities import Hatch
from ezdxf.math import OCS, Vec3
from ezdxf.path import from_hatch_boundary_path

from ._bridge import assert_parity
from .test_hatch_doc_parity import do_step, new, step
from .test_path_core_parity import enc

SQ = [[0, 0], [10, 0], [10, 10], [0, 10]]


def bp(**kw):
    return step("boundary_path", path=0, **kw)


CASES = {
    "polyline_default": [new(), step("polyline_path", vertices=SQ), bp()],
    "polyline_open": [new(), step("polyline_path", vertices=SQ, closed=False), bp()],
    "polyline_bulge": [new(), step("polyline_path", vertices=[[0, 0, 0.5], [4, 0], [4, 4, -0.3]]), bp()],
    "polyline_flags_external": [new(), step("polyline_path", vertices=SQ, flags=1), bp()],
    "polyline_flags_textbox": [new(), step("polyline_path", vertices=SQ, flags=8), bp()],
    "polyline_flags_outermost": [new(), step("polyline_path", vertices=SQ, flags=17), bp()],
    "polyline_flags_derived": [new(), step("polyline_path", vertices=SQ, flags=0), bp()],
    "polyline_elevation_ocs": [new(), step("polyline_path", vertices=SQ), bp(elevation=3.0, extrusion=[0, 0, -1])],
    "polyline_offset": [
        new(), step("polyline_path", vertices=SQ),
        bp(elevation=2.0, extrusion=[0, 0, 1], offset=[1, 2, 5]),
    ],
    "polyline_offset_no_ocs": [new(), step("polyline_path", vertices=SQ), bp(offset=[1, 2, 5])],
    "edge_lines": [
        new(), step("edge_path"),
        step("edge_line", path=0, start=[0, 0], end=[10, 0]),
        step("edge_line", path=0, start=[10, 0], end=[10, 10]),
        step("edge_line", path=0, start=[10, 10], end=[0, 0]),
        bp(),
    ],
    "edge_arc_flags": [
        new(), step("edge_path", flags=16),
        step("edge_line", path=0, start=[0, 0], end=[10, 0]),
        step("edge_arc", path=0, center=[5, 0], radius=5.0, start_angle=0.0, end_angle=180.0),
        bp(elevation=4.0, extrusion=[0, 0, -1]),
    ],
    "edge_empty": [new(), step("edge_path"), bp()],
    "bad_index": [new(), step("polyline_path", vertices=SQ), step("boundary_path", path=3)],
}


def oracle_case(case):
    doc = ezdxf.new("AC1027")
    names = {}
    out = []
    for s in case["steps"]:
        try:
            if s["op"] != "boundary_path":
                out.append({"ok": do_step(doc, names, s)})
                continue
            boundary = names[s["ref"]].paths[s["path"]]
            ocs = OCS(Vec3(s["extrusion"])) if "extrusion" in s else None
            offset = Vec3(s["offset"]) if "offset" in s else Vec3()
            path = from_hatch_boundary_path(boundary, ocs, s.get("elevation", 0.0), offset)
            data = enc(path)
            st = path.user_data
            data["user_data"] = {
                "external": st.external, "derived": st.derived, "textbox": st.textbox,
                "outermost": st.outermost, "default": st.default,
            }
            out.append({"ok": data})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_hatch_boundary_state_parity(tmp_path):
    cases = [{"id": k, "version": "AC1027", "steps": steps} for k, steps in CASES.items()]
    assert_parity(cases, oracle_case, tmp_path, pkg="dxf-doc", bin="hatch_doc_runner")
