# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: UNDERLAY behavior evaluated against Rust.

Scoped to the PDFUNDERLAY entity: load/export (AcDbUnderlayReference
subclass, 11-tag boundary path side storage, <2 points resets to
empty), placement, transform via InsertCoordinateSystem
(insert/scale/rotation/extrusion remap). Python `PdfUnderlay` is the
oracle. UnderlayDefinition binding needs a document and is out of
scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.underlay import (
    DgnUnderlay,
    DwfUnderlay,
    PdfReference,
    PdfUnderlay,
    acdb_underlay,
    acdb_underlay_group_codes,
)
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbUnderlayReference"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_underlay_codes = _merge_codes(acdb_entity_group_codes, acdb_underlay_group_codes)

PDFUNDERLAY_R2000 = """0
PDFUNDERLAY
5
0
330
0
100
AcDbEntity
8
0
100
AcDbUnderlayReference
340
0
10
1.0
20
2.0
30
0.0
41
1.0
42
2.0
43
1.0
50
30.0
280
3
281
80
282
10
11
0.0
21
0.0
31
0.0
11
10.0
21
0.0
31
0.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


UNDERLAY_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "underlay_def_handle", "insert",
    "scale_x", "scale_y", "scale_z", "rotation", "extrusion", "flags",
    "contrast", "fade",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBUNDERLAY_ATTRS = [
    "underlay_def_handle", "insert", "scale_x", "scale_y", "scale_z",
    "rotation", "extrusion", "flags", "contrast", "fade",
]


def underlay_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_underlay)
    schema = {}
    for name in UNDERLAY_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {
                "contrast": "fitint:20:101",
                "fade": "fitint:0:81",
            }.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {
                "scale_x": "not_zero",
                "scale_y": "not_zero",
                "scale_z": "not_zero",
                "contrast": "intrange:20:101",
                "fade": "intrange:0:81",
            }.get(name, validator_name)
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


_UNDERLAY_CLASSES = {
    "PDFUNDERLAY": PdfUnderlay,
    "DWFUNDERLAY": DwfUnderlay,
    "DGNUNDERLAY": DgnUnderlay,
    "PDFREFERENCE": PdfReference,
}


def underlay_session(dxftype, text, dxfattribs, boundary, steps) -> list:
    cls = _UNDERLAY_CLASSES[dxftype]
    if text is not None:
        entity = cls.from_text(text)
    else:
        entity = cls.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if boundary is not None:
            entity.boundary_path = [tuple(p) for p in boundary]
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "scale_x": entity.dxf.scale_x,
                            "scale_y": entity.dxf.scale_y,
                            "rotation": entity.dxf.rotation,
                            "flags": entity.dxf.flags,
                            "contrast": entity.dxf.contrast,
                            "n_boundary": len(entity.boundary_path),
                            "boundary": [[float(v) for v in p] for p in entity.boundary_path],
                        }
                    }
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
                            "insert": freeze(entity.dxf.insert),
                            "scale_x": entity.dxf.scale_x,
                            "scale_y": entity.dxf.scale_y,
                            "rotation": entity.dxf.rotation,
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


UNDERLAY_CASES = [
    {
        "id": "load-r2000",
        "ty": "underlay",
        "dxftype": "PDFUNDERLAY",
        "marker": SUBCLASS_MARKER,
        "text": PDFUNDERLAY_R2000,
        "dxfattribs": None,
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-empty-boundary",
        "ty": "underlay",
        "dxftype": "PDFUNDERLAY",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {},
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-scale",
        "ty": "underlay",
        "dxftype": "PDFUNDERLAY",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {
            "insert": [1, 2, 0], "scale_x": 1, "scale_y": 2, "scale_z": 1,
            "rotation": 30,
        },
        "boundary": [[0, 0, 0], [10, 0, 0]],
        "steps": [
            {"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]},
        ],
    },
    {
        "id": "load-dwfunderlay",
        "ty": "underlay",
        "dxftype": "DWFUNDERLAY",
        "marker": SUBCLASS_MARKER,
        "text": PDFUNDERLAY_R2000.replace("PDFUNDERLAY", "DWFUNDERLAY"),
        "dxfattribs": None,
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-dgnunderlay",
        "ty": "underlay",
        "dxftype": "DGNUNDERLAY",
        "marker": SUBCLASS_MARKER,
        "text": PDFUNDERLAY_R2000.replace("PDFUNDERLAY", "DGNUNDERLAY"),
        "dxfattribs": None,
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-pdfreference",
        "ty": "underlay",
        "dxftype": "PDFREFERENCE",
        "marker": SUBCLASS_MARKER,
        "text": PDFUNDERLAY_R2000.replace("PDFUNDERLAY", "PDFREFERENCE"),
        "dxfattribs": None,
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
]


def underlay_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "underlay",
        "dxftype": case["dxftype"],
        "marker": case["marker"],
        "schema": underlay_schema(),
        "mapping": {str(k): v for k, v in merged_underlay_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBUNDERLAY_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "boundary": case["boundary"],
        "steps": case["steps"],
    }


def test_rust_underlay_matches_python_oracle(tmp_path):
    for case in UNDERLAY_CASES:
        assert_parity(
            [underlay_payload(case)],
            lambda c: underlay_session(case["dxftype"], case["text"], case["dxfattribs"], case["boundary"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
