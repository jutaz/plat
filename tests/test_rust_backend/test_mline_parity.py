# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MLINE behavior evaluated against Rust.

Scoped to load/export/attrs: AcDbMline subclass, vertex side storage
(location + line/miter directions + line/fill params), callback count
72, 2-vertex export gate. Python `MLine` is the oracle. Transform
regenerates geometry from the document style and is out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.mline import MLine, acdb_mline, acdb_mline_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_mline_codes = _merge_codes(acdb_entity_group_codes, acdb_mline_group_codes)

MLINE_R2000 = """0
MLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbMline
2
Standard
340
0
40
1.0
70
0
71
1
72
2
73
2
10
0.0
20
0.0
30
0.0
11
0.0
20
0.0
30
0.0
12
1.0
22
0.0
32
0.0
13
0.0
23
1.0
33
0.0
74
2
41
0.5
41
0.0
75
0
11
4.0
20
0.0
30
0.0
12
1.0
22
0.0
32
0.0
13
0.0
23
1.0
33
0.0
74
2
41
0.5
41
0.0
75
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


MLINE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "style_name", "style_handle",
    "scale_factor", "justification", "flags", "style_element_count",
    "extrusion",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBMLINE_ATTRS = [
    "style_name", "style_handle", "scale_factor", "justification",
    "flags", "style_element_count", "extrusion",
]


def mline_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_mline)
    schema = {}
    for name in MLINE_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {"justification": "valign:0:4"}.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    for cb in ("count", "start_location"):
        schema.pop(cb, None)
    return schema


def vertex_json(v) -> dict:
    return {
        "location": freeze(v.location),
        "line_direction": freeze(v.line_direction),
        "miter_direction": freeze(v.miter_direction),
        "line_params": [[float(x) for x in grp] for grp in v.line_params],
        "fill_params": [[float(x) for x in grp] for grp in v.fill_params],
    }


def mline_session(text, dxfattribs, vertices, steps) -> list:
    if text is not None:
        entity = MLine.from_text(text)
    else:
        entity = MLine.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if vertices is not None:
            from ezdxf.entities.mline import MLineVertex
            for v in vertices:
                entity.vertices.append(MLineVertex.new(
                    tuple(v["location"]), tuple(v["line_direction"]), tuple(v["miter_direction"]),
                    line_params=[tuple(g) for g in v.get("line_params", [])],
                    fill_params=[tuple(g) for g in v.get("fill_params", [])],
                ))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "style_name": freeze(entity.dxf.style_name),
                            "scale_factor": freeze(entity.dxf.scale_factor),
                            "justification": freeze(entity.dxf.justification),
                            "flags": freeze(entity.dxf.flags),
                            "closed": bool(entity.is_closed),
                            "n_vertices": len(entity.vertices),
                            "start_location": freeze(entity.start_location()),
                        }
                    }
                )
            elif op == "vertices":
                results.append({"ok": [vertex_json(v) for v in entity.vertices]})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


VTX_A = {
    "location": [0, 0, 0], "line_direction": [1, 0, 0], "miter_direction": [0, 1, 0],
    "line_params": [[0.5, 0.0]], "fill_params": [[]],
}
VTX_B = {
    "location": [4, 0, 0], "line_direction": [1, 0, 0], "miter_direction": [0, 1, 0],
    "line_params": [[0.5, 0.0]], "fill_params": [[]],
}

MLINE_CASES = [
    {
        "id": "load-r2000",
        "ty": "mline",
        "text": MLINE_R2000,
        "dxfattribs": None,
        "vertices": None,
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-empty-skips-export",
        "ty": "mline",
        "text": None,
        "dxfattribs": {},
        "vertices": [],
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-two-vertices",
        "ty": "mline",
        "text": None,
        "dxfattribs": {"justification": 1},
        "vertices": [VTX_A, VTX_B],
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
]


def mline_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "mline",
        "dxftype": "MLINE",
        "schema": mline_schema(),
        "mapping": {str(k): v for k, v in merged_mline_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbMline", "attrs": ACDBMLINE_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "vertices": case["vertices"],
        "steps": case["steps"],
    }


def test_rust_mline_matches_python_oracle(tmp_path):
    for case in MLINE_CASES:
        assert_parity(
            [mline_payload(case)],
            lambda c: mline_session(case["text"], case["dxfattribs"], case["vertices"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
