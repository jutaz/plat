# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VIEWPORT entities as zoom content (test_516 / bbox of VIEWPORT)."""
from __future__ import annotations

from ._bridge import run_rust_runner
from .test_zoom_parity import PT, expected


def vp(status, center=(40, 40), w=40, h=20):
    return {"type": "VIEWPORT", "attribs": {"status": status, "center": [*center, 0], "width": w, "height": h}}


LISTS = {
    "on": [vp(1)],
    "off": [vp(0)],
    "on_pts": [vp(2, (5, 6), 10, 30), PT(100, 100)],
    "off_pts": [vp(0, (500, 6), 10, 30), PT(-5, 3), PT(10, 10)],
    "id1": [{"type": "VIEWPORT", "attribs": {"id": 1, "status": 2, "center": [3, 3, 0], "width": 8, "height": 8}}, PT(20, 20)],
    "default_status": [{"type": "VIEWPORT", "attribs": {"center": [1, 2, 0]}}],
}


def test_zoom_viewport_parity(tmp_path):
    cs = []
    for layout in ("modelspace", "paperspace"):
        for k, ents in LISTS.items():
            base = {"lane": "zoom", "layout": layout, "entities": ents}
            for ty in ("extents", "objects"):
                for f in (1, 2):
                    cs.append({**base, "id": f"{ty}{f}:{layout}:{k}", "ty": ty, "factor": f})
    actual = run_rust_runner(cs, tmp_path, "dxf-select", "select_runner")
    bad = [(c["id"], expected(c), actual[c["id"]]) for c in cs if expected(c) != actual[c["id"]]]
    assert not bad, bad
