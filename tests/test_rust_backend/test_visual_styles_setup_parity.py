# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.tools.standards.setup_visual_styles`
(upstream test_138_setup_visual_styles.py).

Cases run on `ezdxf.new(version)` (oracle) and the Rust `Drawing::new`; besides
the upstream assertions (VISUALSTYLE creation, 25 styles incl. "Wireframe") the
written OBJECTS section of the whole document is compared exactly for the R2000
and R2013 style tables (written text of a fresh doc is identical up to the
pinned meta data).

Not ported: none.
"""

from __future__ import annotations

import io

import pytest

import ezdxf

from ._bridge import assert_parity
from .test_drawing_parity import sort_classes, sort_group_items

VERSIONS = ["R2000", "R2004", "R2007", "R2010", "R2013", "R2018"]


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def steps_for():
    return [
        {"op": "new_object", "dxftype": "VISUALSTYLE", "as": "vs",
         "dxfattribs": {"description": "Testing", "style_type": 7}},
        {"op": "object_attrs", "ref": "vs", "attrs": ["description", "style_type"]},
        {"op": "setup_visual_styles"},
        {"op": "visualstyle_dict"},
    ]


def oracle_case(case):
    from ezdxf.tools.standards import setup_visual_styles

    doc = ezdxf.new(case["version"])
    out = []
    vs = None
    for s in case["steps"]:
        try:
            value = None
            if s["op"] == "new_object":
                vs = doc.objects.new_entity(s["dxftype"], dxfattribs=dict(s["dxfattribs"]))
            elif s["op"] == "object_attrs":
                value = [vs.dxftype()] + [vs.dxf.get(a) for a in s["attrs"]]
            elif s["op"] == "setup_visual_styles":
                setup_visual_styles(doc)
            elif s["op"] == "visualstyle_dict":
                styles = doc.rootdict["ACAD_VISUALSTYLE"]
                value = {"len": len(styles), "wireframe": "Wireframe" in styles, "keys": list(styles.keys())}
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": v, "version": v, "setup": [], "steps": steps_for()} for v in VERSIONS]


def test_138_setup_visual_styles(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="layer_ovr_runner")


def python_text(version):
    doc = ezdxf.new(version, setup=["visualstyles"])
    out = io.StringIO()
    doc.write(out)
    return sort_classes(sort_group_items(out.getvalue()))


def test_written_document_with_visual_styles(tmp_path):
    from ._bridge import run_rust_runner

    cases = [{"id": v, "version": v, "setup": ["visualstyles"], "steps": [{"op": "write"}]} for v in VERSIONS]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "layer_ovr_runner")
    for v in VERSIONS:
        text = results[v]["ok"][0]["ok"]
        assert sort_classes(sort_group_items(text)) == python_text(v), v
