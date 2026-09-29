# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LEADER behavior evaluated against Rust.

Mirrors `test_235_leader.py`: load/export (AcDbLeader subclass, vertex
side storage with the 76 count, min-2-vertex export gate), style/flag
attributes, transform (WCS vertices, normal/horizontal direction
remap). Python `Leader` is the oracle. Override/XDATA machinery needs
document objects and is out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.leader import Leader, acdb_leader, acdb_leader_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION, DXFStructureError
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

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


merged_leader_codes = _merge_codes(acdb_entity_group_codes, acdb_leader_group_codes)

LEADER_R2000 = """0
LEADER
5
0
330
0
100
AcDbEntity
8
0
100
AcDbLeader
3
Standard
76
3
10
0.0
20
0.0
30
0.0
10
1.0
20
1.0
30
0.0
10
2.0
20
0.0
30
0.0
"""

LEADER_NO_SUBCLASS = """0
LEADER
5
0
330
0
100
AcDbEntity
8
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


LEADER_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "dimstyle", "has_arrowhead",
    "path_type", "annotation_type", "hookline_direction", "has_hookline",
    "text_height", "text_width", "block_color", "annotation_handle",
    "normal_vector", "horizontal_direction", "leader_offset_block_ref",
    "leader_offset_annotation_placement",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBLEADER_ATTRS = [
    "dimstyle", "has_arrowhead", "path_type", "annotation_type",
    "hookline_direction", "has_hookline", "text_height", "text_width",
    "block_color", "annotation_handle", "normal_vector",
    "horizontal_direction", "leader_offset_block_ref",
    "leader_offset_annotation_placement",
]


def leader_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_leader)
    schema = {}
    for name in LEADER_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
            "fix_one_line_text": "fix_text",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {"annotation_type": "valign:0:4"}.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def leader_session(text, dxfattribs, vertices, steps) -> list:
    if text is not None:
        try:
            entity = Leader.from_text(text)
        except DXFStructureError as e:
            return [{"error": type(e).__name__} for _ in steps]
    else:
        entity = Leader.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if vertices is not None:
            entity.set_vertices(vertices)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "dimstyle": freeze(entity.dxf.dimstyle),
                            "has_arrowhead": freeze(entity.dxf.has_arrowhead),
                            "path_type": freeze(entity.dxf.path_type),
                            "annotation_type": freeze(entity.dxf.annotation_type),
                            "n_vertices": len(entity.vertices),
                        }
                    }
                )
            elif op == "vertices":
                results.append(
                    {"ok": [[float(v) for v in p] for p in entity.vertices]}
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "vertices": [[float(v) for v in p] for p in entity.vertices],
                            "normal_vector": freeze(entity.dxf.normal_vector),
                            "horizontal_direction": freeze(entity.dxf.horizontal_direction),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


LEADER_CASES = [
    {
        "id": "load-r2000",
        "ty": "leader",
        "text": LEADER_R2000,
        "dxfattribs": None,
        "vertices": None,
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "missing-subclass",
        "ty": "leader",
        "text": LEADER_NO_SUBCLASS,
        "dxfattribs": None,
        "vertices": None,
        "steps": [{"op": "attrs"}, {"op": "vertices"}],
    },
    {
        "id": "new-empty-skips-export",
        "ty": "leader",
        "text": None,
        "dxfattribs": {},
        "vertices": [],
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-single-vertex-skips-export",
        "ty": "leader",
        "text": None,
        "dxfattribs": {},
        "vertices": [[0, 0, 0]],
        "steps": [{"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-spline-path",
        "ty": "leader",
        "text": None,
        "dxfattribs": {"path_type": 1, "dimstyle": "DOT"},
        "vertices": [[0, 0, 0], [1, 1, 0], [2, 0, 0]],
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-scale",
        "ty": "leader",
        "text": None,
        "dxfattribs": {},
        "vertices": [[0, 0, 0], [1, 1, 0]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def leader_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "leader",
        "dxftype": "LEADER",
        "schema": leader_schema(),
        "mapping": {str(k): v for k, v in merged_leader_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbLeader", "attrs": ACDBLEADER_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "vertices": case["vertices"],
        "steps": case["steps"],
    }


def test_rust_leader_matches_python_oracle(tmp_path):
    for case in LEADER_CASES:
        assert_parity(
            [leader_payload(case)],
            lambda c: leader_session(case["text"], case["dxfattribs"], case["vertices"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
