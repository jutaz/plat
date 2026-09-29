# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MESH behavior evaluated against Rust.

Scoped to the MESH entity: load/export (AcDbSubDMesh subclass,
packed side storage: 92/10-vertex array, 93/90-face list,
94/90-edge array, 95/140-crease array, empty-mesh export gate,
trailing 90 override count), transform (vertices through matrix).
Python `Mesh` is the oracle. edit_data/audit paths are out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.mesh import Mesh, acdb_mesh, acdb_mesh_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbSubDMesh"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_mesh_codes = _merge_codes(acdb_entity_group_codes, acdb_mesh_group_codes)

MESH_R2000 = """0
MESH
5
0
330
0
100
AcDbEntity
8
0
100
AcDbSubDMesh
71
2
72
0
91
0
92
4
10
0.0
20
0.0
30
0.0
10
1.0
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
0.0
20
1.0
30
0.0
93
5
90
4
90
0
90
1
90
2
90
3
94
4
90
0
90
1
90
1
90
2
90
2
90
3
90
3
90
0
95
4
140
0.0
140
0.0
140
0.0
140
0.0
90
0
"""


def freeze(value):
    return value


MESH_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "version", "blend_crease",
    "subdivision_levels",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBMESH_ATTRS = ["version", "blend_crease", "subdivision_levels"]


def mesh_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_mesh)
    schema = {}
    for name in MESH_NAMES:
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
                "subdivision_levels": "not_negative",
            }.get(name, validator_name)
        if validator_name == "is_not_negative":
            validator_name = "not_negative"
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


def mesh_session(text, dxfattribs, meshdata, steps) -> list:
    if text is not None:
        entity = Mesh.from_text(text)
    else:
        entity = Mesh.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if meshdata is not None:
            entity.vertices = [tuple(v) for v in meshdata.get("vertices", [])]
            entity.faces = [list(f) for f in meshdata.get("faces", [])]
            entity.edges = [tuple(e) for e in meshdata.get("edges", [])]
            entity.creases = list(meshdata.get("creases", []))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "version": entity.dxf.version,
                            "blend_crease": entity.dxf.blend_crease,
                            "subdivision_levels": entity.dxf.subdivision_levels,
                            "n_vertices": len(entity.vertices),
                            "vertices": [[float(c) for c in v] for v in entity.vertices],
                            "faces": [list(f) for f in entity.faces],
                            "edges": [list(e) for e in entity.edges],
                            "creases": [float(c) for c in entity.creases],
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
                            "vertices": [[float(c) for c in v] for v in entity.vertices],
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


MESH_CASES = [
    {
        "id": "load-r2000",
        "ty": "mesh",
        "dxftype": "MESH",
        "marker": SUBCLASS_MARKER,
        "text": MESH_R2000,
        "dxfattribs": None,
        "meshdata": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-empty-gate",
        "ty": "mesh",
        "dxftype": "MESH",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {},
        "meshdata": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "mesh",
        "dxftype": "MESH",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {},
        "meshdata": {
            "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
            "faces": [[0, 1, 2, 3]],
            "edges": [[0, 1], [1, 2], [2, 3], [3, 0]],
            "creases": [0, 0, 0, 0],
        },
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
]


def mesh_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "mesh",
        "dxftype": case["dxftype"],
        "marker": case["marker"],
        "schema": mesh_schema(),
        "mapping": {str(k): v for k, v in merged_mesh_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBMESH_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "meshdata": case["meshdata"],
        "steps": case["steps"],
    }


def test_rust_mesh_matches_python_oracle(tmp_path):
    for case in MESH_CASES:
        assert_parity(
            [mesh_payload(case)],
            lambda c: mesh_session(case["text"], case["dxfattribs"], case["meshdata"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
