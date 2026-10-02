# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_124 `dimblk`-absent / R12 no-105 / group-code assertions.

- `test_dont_write_handles_for_R12`: R12 export with `write_handles=False`
  writes no 105 handle tag (and none with handles on is 105 FFFF).
- `test_dimstyle_group_codes`: 105 and 2 are not in CODE_TO_DXF_ATTRIB.
- `test_handle_export`: `dimblk == ""` / `dimblk1 == ""` stay as given (attrs
  view) and R12 export carries no handle tags. The R2000 handle export needs a
  document (blocks) and is covered by test_entity_doc_binding_parity.py.
"""

from __future__ import annotations

from ezdxf.entities.dimstyle import DimStyle
from ezdxf.lldxf.const import DXF12, DXF2000
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags
from .test_dimstyle_parity import (
    DIMSTYLE_R2007,
    ENTITY_BIN,
    ENTITY_PKG,
    dimstyle_payload,
    dimstyle_session,
)

NEW = {"name": "DIMSTYLE1"}

CASES = {
    "r12_no_handles": {
        "text": None,
        "dxfattribs": NEW,
        "steps": [
            {"op": "export", "writer_version": DXF12, "write_handles": False},
            {"op": "export", "writer_version": DXF12, "write_handles": True},
            {"op": "export", "writer_version": DXF2000, "write_handles": False},
        ],
    },
    "r12_loaded_no_handles": {
        "text": DIMSTYLE_R2007,
        "dxfattribs": None,
        "steps": [
            {"op": "export", "writer_version": DXF12, "write_handles": False},
            {"op": "export", "writer_version": DXF12, "write_handles": True},
        ],
    },
    "dimblk_absent": {
        "text": None,
        "dxfattribs": {"name": "T", "dimblk": "", "dimblk1": "left_arrow", "dimblk2": "right_arrow"},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF12},
        ],
    },
    "dimblk_both": {
        "text": None,
        "dxfattribs": {"name": "T", "dimblk": "arrow", "dimblk1": "", "dimblk2": ""},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF12},
        ],
    },
    "group_codes": {
        "text": None,
        "dxfattribs": NEW,
        "steps": [{"op": "has_code", "code": c} for c in (105, 2, 3, 70, 340, 342, 343, 344, 5)],
    },
}


def session(case):
    results = []
    for step in case["steps"]:
        if step["op"] == "has_code":
            results.append({"ok": step["code"] in DimStyle.CODE_TO_DXF_ATTRIB})
            continue
        if step["op"] == "export" and "write_handles" in step:
            results.append(_export_no_handles(case, step))
            continue
        results.extend(dimstyle_session(case["text"], case["dxfattribs"], [step]))
    return results


def _export_no_handles(case, step):
    import ezdxf

    doc = ezdxf.new("R2007")
    if case["text"] is not None:
        entity = DimStyle.from_text(case["text"])
        entity.doc = doc
    else:
        entity = DimStyle.new(handle="ABBA", owner="0", dxfattribs=dict(case["dxfattribs"]), doc=doc)
    collector = TagCollector(dxfversion=step["writer_version"], optional=True, write_handles=step["write_handles"])
    entity.export_dxf(collector)
    return {"ok": freeze_tags(collector.tags)}


def test_dimstyle_more_parity(tmp_path):
    for name, case in CASES.items():
        payload = dimstyle_payload({**case, "id": name, "dxftype": "DIMSTYLE"})
        if name == "group_codes":
            # the oracle's dim_filter-ed CODE_TO_DXF_ATTRIB is the mapping under test
            payload["mapping"] = {str(k): v for k, v in DimStyle.CODE_TO_DXF_ATTRIB.items()}
        assert_parity([payload], lambda c, case=case: session(case), tmp_path, ENTITY_PKG, ENTITY_BIN)
