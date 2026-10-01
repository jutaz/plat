# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_issue_557_reload_dimension_text_style.py.

Op-script on `new("R2010", setup=False)`; `dimstyle_340` is group 340 of
`dimstyle.export_dxf` and must equal the text style handle.
"""

from __future__ import annotations

import ezdxf
from ezdxf.lldxf.tagwriter import TagCollector, Tags

from ._bridge import assert_parity

TEXTSTYLE_NAME = "TextStyle"
DIMSTYLE_NAME = "DimensionStyle"
FONT_NAME = "any_font.shx"

SETUP = [
    {"op": "table_new", "table": "styles", "name": TEXTSTYLE_NAME, "attribs": {"font": FONT_NAME}},
    {
        "op": "table_new",
        "table": "dimstyles",
        "name": DIMSTYLE_NAME,
        "attribs": {"dimtxsty": TEXTSTYLE_NAME},
    },
]

CASES = [
    {
        "id": "export_dimtxsty",
        "init": {"new": "AC1024"},
        "steps": SETUP
        + [
            {"op": "dimstyle_340", "name": DIMSTYLE_NAME},
            {"op": "entry_handle", "table": "styles", "name": TEXTSTYLE_NAME},
        ],
    },
    {
        "id": "reload_dimtxsty",
        "init": {"new": "AC1024"},
        "steps": SETUP
        + [
            {"op": "saveas_reload"},
            {"op": "entry_attr", "table": "styles", "name": TEXTSTYLE_NAME, "attr": "font"},
            {"op": "entry_attr", "table": "dimstyles", "name": DIMSTYLE_NAME, "attr": "dimtxsty"},
        ],
    },
]


def run_step(doc, step, tmp_path):
    op = step["op"]
    table = getattr(doc, step["table"]) if "table" in step else None
    if op == "table_new":
        return table.new(step["name"], dxfattribs=step["attribs"]).dxf.name
    if op == "dimstyle_340":
        t = TagCollector()
        doc.dimstyles.get(step["name"]).export_dxf(t)
        return Tags(t.tags).get_first_value(340)
    if op == "entry_handle":
        return table.get(step["name"]).dxf.handle
    if op == "entry_attr":
        return table.get(step["name"]).dxf.get(step["attr"])
    raise AssertionError(op)


def oracle(tmp_path):
    def expected(case):
        doc = ezdxf.new("R2010", setup=False)
        out = []
        for step in case["steps"]:
            try:
                if step["op"] == "saveas_reload":
                    doc.saveas(tmp_path / "dim.dxf")
                    doc = ezdxf.readfile(tmp_path / "dim.dxf")
                    out.append({"ok": None})
                else:
                    out.append({"ok": run_step(doc, step, tmp_path)})
            except Exception as e:  # noqa: BLE001
                out.append({"error": type(e).__name__})
        return {"ok": out}

    return expected


def test_issue_557(tmp_path):
    exp = oracle(tmp_path)
    export = exp(CASES[0])["ok"]
    assert export[2]["ok"] == export[3]["ok"]
    assert_parity(CASES, exp, tmp_path, pkg="dxf-doc", bin="drawing_obj_runner")
