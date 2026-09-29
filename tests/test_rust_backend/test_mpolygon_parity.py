# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MPOLYGON behavior evaluated against Rust.

Mirrors `test_248_mpolygon.py` (scoped): load/export of solid-fill
MPOLYGON with polyline paths (91 count, 92 path markers, MPOLYGON
73/72 order), version/elevation/extrusion/pattern/solid-fill scalars,
offset_vector/degenerated_loops tail, transform of OCS paths.
Python `MPolygon` is the oracle. Edge paths hit the
`preprocess_export` gate, pattern/gradient export, and seeds are out
of scope (MPOLYGON has no seeds).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.mpolygon import MPolygon, acdb_mpolygon
from ezdxf.entities.mpolygon import acdb_mpolygon_group_code
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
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


merged_mpolygon_codes = _merge_codes(acdb_entity_group_codes, acdb_mpolygon_group_code)

MPOLYGON_POLYLINE = """0
MPOLYGON
5
0
330
0
100
AcDbEntity
8
0
100
AcDbMPolygon
70
1
10
0.0
20
0.0
30
1.0
210
0.0
220
0.0
230
1.0
2
SOLID
71
1
91
1
92
7
73
1
72
0
93
4
10
0.0
20
0.0
10
4.0
20
0.0
10
4.0
20
3.0
10
0.0
20
3.0
76
1
11
0.0
21
0.0
99
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


MPOLYGON_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "version", "elevation", "extrusion",
    "pattern_name", "solid_fill", "pattern_type", "offset_vector",
    "degenerated_loops",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBMPOLYGON_ATTRS = [
    "version", "elevation", "extrusion", "pattern_name", "solid_fill",
    "pattern_type", "offset_vector", "degenerated_loops",
]


def mpolygon_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_mpolygon)
    schema = {}
    for name in MPOLYGON_NAMES:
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
            validator_name = {
                "pattern_type": "valign:0:4",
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


def path_json(path) -> dict:
    from ezdxf.entities.boundary_paths import BoundaryPathType
    assert path.type == BoundaryPathType.POLYLINE
    return {
        "kind": "polyline",
        "flags": path.path_type_flags,
        "closed": bool(path.is_closed),
        "vertices": [[float(x), float(y), float(b)] for x, y, b in path.vertices],
    }


def mpolygon_session(text, dxfattribs, paths, steps) -> list:
    if text is not None:
        entity = MPolygon.from_text(text)
    else:
        entity = MPolygon.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if paths is not None:
            for p in paths:
                assert p["kind"] == "polyline"
                entity.paths.add_polyline_path(
                    [tuple(v) for v in p["vertices"]],
                    is_closed=p.get("closed", True),
                    flags=p.get("flags", 1),
                )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "version": freeze(entity.dxf.version),
                            "pattern_name": freeze(entity.dxf.pattern_name),
                            "solid_fill": freeze(entity.dxf.solid_fill),
                            "n_paths": len(entity.paths),
                        }
                    }
                )
            elif op == "paths":
                results.append({"ok": [path_json(p) for p in entity.paths]})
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
                            "paths": [path_json(p) for p in entity.paths],
                            "elevation": freeze(entity.dxf.elevation),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


MPOLYGON_CASES = [
    {
        "id": "load-polyline",
        "ty": "mpolygon",
        "text": MPOLYGON_POLYLINE,
        "dxfattribs": None,
        "paths": None,
        "steps": [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-polyline",
        "ty": "mpolygon",
        "text": None,
        "dxfattribs": {"pattern_name": "SOLID", "solid_fill": 1},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3, 0.5], [0, 3]]},
        ],
        "steps": [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "mpolygon",
        "text": None,
        "dxfattribs": {"pattern_name": "SOLID", "solid_fill": 1},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]},
        ],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-scale",
        "ty": "mpolygon",
        "text": None,
        "dxfattribs": {"pattern_name": "SOLID", "solid_fill": 1},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]},
        ],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def mpolygon_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "mpolygon",
        "dxftype": "MPOLYGON",
        "schema": mpolygon_schema(),
        "mapping": {str(k): v for k, v in merged_mpolygon_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbMPolygon", "attrs": ACDBMPOLYGON_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "paths": case["paths"],
        "steps": case["steps"],
    }


def test_rust_mpolygon_matches_python_oracle(tmp_path):
    for case in MPOLYGON_CASES:
        assert_parity(
            [mpolygon_payload(case)],
            lambda c: mpolygon_session(
                case["text"], case["dxfattribs"], case["paths"], case["steps"]
            ),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
