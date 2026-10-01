# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.zoom (center / extents / objects / window) for modelspace
(`*Active` VPORT center+height) and paperspace (main viewport center, width,
height). Python runs the real zoom against a fresh Drawing with the entity
list; Rust (`select_runner`, lane "zoom") returns the viewport state that
would be written, or null when nothing changes (no extents).

Not covered: VIEWPORT entities as zoom content (bbox of VIEWPORT is not in
dxf_entity::extents), stateful sequences of zoom calls.
"""
from __future__ import annotations

import ezdxf
from ezdxf import zoom

from ._bridge import assert_parity

PT = lambda x, y: {"type": "POINT", "attribs": {"location": [x, y, 0]}}  # noqa: E731
CIRCLE = {"type": "CIRCLE", "attribs": {"center": [10, 20, 0], "radius": 7}}
LINE = {"type": "LINE", "attribs": {"start": [-3, -4, 0], "end": [50, 9, 0]}}
POINTS = [PT(-25, -25), PT(25, 25), PT(-100, -50), PT(100, 50)]
PAPER = [PT(5, 5), PT(405, 305)]
LISTS = {
    "points": POINTS,
    "paper": PAPER,
    "mixed": [CIRCLE, LINE, PT(1, 1)],
    "empty": [],
}


def populate(layout, specs):
    out = []
    for s in specs:
        e = ezdxf.entities.factory.new(s["type"], dxfattribs=s["attribs"], doc=layout.doc)
        layout.add_entity(e)
        out.append(e)
    return out


def state(layout):
    doc = layout.doc
    if layout.is_modelspace:
        vp = doc.viewports.get("*Active")[0]
        return {"center": [vp.dxf.center.x, vp.dxf.center.y], "height": vp.dxf.height}
    vp = layout.main_viewport()
    if vp is None:
        return None
    return {
        "center": [vp.dxf.center.x, vp.dxf.center.y],
        "width": vp.dxf.width,
        "height": vp.dxf.height,
    }


def expected(case):
    try:
        doc = ezdxf.new()
        paper = case["layout"] == "paperspace"
        layout = doc.layout("Layout1") if paper else doc.modelspace()
        other = doc.modelspace() if paper else doc.layout("Layout1")
        ents = populate(layout, case["entities"])
        foreign = populate(other, case.get("foreign", []))
        before = state(layout)
        ty = case["ty"]
        factor = case.get("factor", 1)
        if ty == "center":
            zoom.center(layout, case["point"], case["size"])
        elif ty == "window":
            zoom.window(layout, case["p1"], case["p2"])
        elif ty == "extents":
            zoom.extents(layout, factor)
        else:
            zoom.objects(layout, ents + foreign, factor)
        got = state(layout)
        return {"ok": None if got == before else got}
    except Exception as exc:
        return {"error": type(exc).__name__}


def cases():
    out = []
    for layout in ("modelspace", "paperspace"):
        for lk, ents in LISTS.items():
            base = {"lane": "zoom", "layout": layout, "entities": ents}
            out.append({**base, "id": f"center:{layout}:{lk}", "ty": "center", "point": [10, 10], "size": [20, 15]})
            out.append({**base, "id": f"center_wide:{layout}:{lk}", "ty": "center", "point": [-3, 4], "size": [80, 15]})
            out.append({**base, "id": f"window:{layout}:{lk}", "ty": "window", "p1": [-30, -10], "p2": [0, 20]})
            out.append({**base, "id": f"window_rev:{layout}:{lk}", "ty": "window", "p1": [5, 7], "p2": [-9, -2]})
            for f in (1, 2, 0.5):
                out.append({**base, "id": f"extents{f}:{layout}:{lk}", "ty": "extents", "factor": f})
                out.append({**base, "id": f"objects{f}:{layout}:{lk}", "ty": "objects", "factor": f})
    out.append(
        {
            "id": "objects:foreign",
            "lane": "zoom",
            "layout": "modelspace",
            "ty": "objects",
            "entities": [PT(0, 0)],
            "foreign": [PT(500, 500)],
        }
    )
    return out


def test_zoom_parity(tmp_path):
    cs = cases()
    # Rust must see which entities belong to the layout: foreign ones are
    # appended with in_layout=false.
    rust_cases = []
    for c in cs:
        r = dict(c)
        r["entities"] = list(c["entities"]) + [
            {**f, "in_layout": False} for f in c.get("foreign", [])
        ]
        rust_cases.append(r)
    actual_cases = rust_cases
    from ._bridge import run_rust_runner

    actual = run_rust_runner(actual_cases, tmp_path, "dxf-select", "select_runner")
    bad = []
    for c in cs:
        want = expected(c)
        got = actual[c["id"]]
        if want != got:
            bad.append((c["id"], want, got))
    assert not bad, bad
