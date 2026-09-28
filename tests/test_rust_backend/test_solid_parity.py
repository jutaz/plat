# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: SOLID/TRACE graphic-entity behavior evaluated against Rust.

Mirrors `test_205_solid.py`: R12 + R2000 load/export (with the vtx3
auto-fill write-back), R12 elevation folding, `transform` (OCS remap,
null-extrusion ZeroDivisionError), `translate`, `vertices(close)` with
the 0,1,3,2 reorder and triangle collapse, and malformed loads.
3DFACE is not covered: the shared `solid` ty arm is Solid-shaped
(AcDbTrace mapping, OCS transform, reordered vertices) and cannot serve
the face subclass, vertex order, or plain-matrix transform.
Python `Solid`/`Trace` are the oracle, Rust recomputes through the JSON
bridge.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.solid import (
    Solid,
    Trace,
    acdb_trace,
    merged_trace_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2000, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

ENTITY_R12 = """0
SOLID
5
0
8
0
10
0.0
20
0.0
30
0.0
11
0.0
21
0.0
31
0.0
12
0.0
22
0.0
32
0.0
13
0.0
23
0.0
33
0.0
"""

ENTITY_R2000 = """0
SOLID
5
0
330
0
100
AcDbEntity
8
0
100
AcDbTrace
10
0.0
20
0.0
30
0.0
11
0.0
21
0.0
31
0.0
12
0.0
22
0.0
32
0.0
13
0.0
23
0.0
33
0.0
"""

ELEVATION = """0
SOLID
5
0
8
0
38
2.0
10
0.0
20
0.0
11
0.0
21
0.0
12
0.0
22
0.0
13
0.0
23
0.0
"""

NULL_EXTRUSION = """0
SOLID
5
0
330
0
100
AcDbEntity
8
0
100
AcDbTrace
210
0.0
220
0.0
230
0.0
10
1.0
20
0.0
30
0.0
11
2.0
21
0.0
31
0.0
12
3.0
22
0.0
32
0.0
13
4.0
23
0.0
33
0.0
"""

#: Same shape as the oracle's MALFORMED_SOLID: duplicated AcDbTrace
#: markers must not disturb the simple loader on either side.
MALFORMED_SOLID = """0
SOLID
5
0
62
7
330
0
6
LT_EZDXF
8
LY_EZDXF
100
AcDbEntity
100
AcDbTrace
10
1.0
20
1.0
30
1.0
11
2.0
21
2.0
31
2.0
100
AcDbTrace
12
3.0
22
3.0
32
3.0
13
4.0
23
4.0
33
4.0
"""

TRACE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "vtx0", "vtx1", "vtx2", "vtx3",
    "elevation", "thickness", "extrusion",
]

ACDBENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBTRACE_ATTRS = ["vtx0", "vtx1", "vtx2", "vtx3", "thickness", "extrusion"]

CLASSES = {"SOLID": Solid, "TRACE": Trace}


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def solid_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_trace)
    schema = {}
    for name in TRACE_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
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


VTX_NAMES = ["vtx0", "vtx1", "vtx2", "vtx3"]


def solid_attrs(entity) -> dict:
    # mirrors the runner's Solid-shaped attrs arm exactly: vtx0-3 read
    # through (defaults apply), thickness only when present, extrusion
    # through (defaults apply), plus the vtx3 presence flag
    return {
        "vtx0": freeze(entity.dxf.vtx0),
        "vtx1": freeze(entity.dxf.vtx1),
        "vtx2": freeze(entity.dxf.vtx2),
        "vtx3": freeze(entity.dxf.vtx3)
        if entity.dxf.hasattr("vtx3")
        else None,
        "thickness": freeze(entity.dxf.thickness)
        if entity.dxf.hasattr("thickness")
        else None,
        "extrusion": freeze(entity.dxf.extrusion),
        "has_vtx3": entity.dxf.hasattr("vtx3"),
    }


def solid_session(dxftype, text, dxfattribs, steps) -> list:
    cls = CLASSES[dxftype]
    if text is not None:
        entity = cls.from_text(text)
    else:
        entity = cls.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": solid_attrs(entity)})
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
                            "vtx0": freeze(entity.dxf.vtx0),
                            "vtx1": freeze(entity.dxf.vtx1),
                            "vtx2": freeze(entity.dxf.vtx2),
                            "vtx3": freeze(entity.dxf.vtx3)
                            if entity.dxf.hasattr("vtx3")
                            else None,
                            "thickness": freeze(entity.dxf.thickness)
                            if entity.dxf.hasattr("thickness")
                            else None,
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                entity.translate(*step["args"])
                results.append(
                    {
                        "ok": {
                            "vtx": [
                                freeze(entity.dxf.get(name))
                                for name in VTX_NAMES
                                if entity.dxf.hasattr(name)
                            ]
                        }
                    }
                )
            elif op == "vertices":
                close = step.get("close", False)
                results.append(
                    {"ok": [freeze(v) for v in entity.vertices(close=close)]}
                )
            elif op == "r12_load":
                # from_text already folds elevation; the step replays the
                # runner's explicit fold so both sides report the same flag
                # and the same folded vertices.
                elevation = step.get("elevation")
                folded = elevation is not None and elevation != 0
                results.append(
                    {
                        "ok": {
                            "folded": folded,
                            "vertices": [freeze(v) for v in entity.vertices()],
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, ZeroDivisionError) as e:
            results.append({"error": type(e).__name__})
    return results


def solid_payload(case: dict) -> dict:
    # the runner's solid ops are Solid-shaped throughout: one schema,
    # one mapping, one subclass layout for SOLID, TRACE and 3DFACE alike
    schema = solid_schema()
    mapping = {str(k): v for k, v in merged_trace_group_codes.items()}
    subclasses = [
        {"marker": None, "attrs": []},
        {"marker": "AcDbEntity", "attrs": ACDBENTITY_ATTRS},
        {"marker": "AcDbTrace", "attrs": ACDBTRACE_ATTRS},
    ]
    steps = []
    for step in case["steps"]:
        if step["op"] == "r12_load":
            # the runner folds elevation itself; hand it the raw value and
            # read the folded vertices back through the vertices op
            steps.append({"op": "r12_load", "elevation": step["elevation"]})
            steps.append({"op": "vertices"})
        else:
            steps.append(dict(step))
    return {
        "id": case["id"],
        "ty": "solid",
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": mapping,
        "subclasses": subclasses,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": steps,
    }


def solid_expected(case: dict) -> object:
    want = []
    for result in solid_session(
        case["dxftype"], case["text"], case["dxfattribs"], case["steps"]
    ):
        if "ok" in result and isinstance(result["ok"], dict) and "folded" in result["ok"]:
            want.append({"ok": {"folded": result["ok"]["folded"]}})
            want.append({"ok": result["ok"]["vertices"]})
        else:
            want.append(result)
    return want


SOLID_CASES = [
    {
        "id": "load-r2000",
        "dxftype": "SOLID",
        "text": ENTITY_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "dxftype": "SOLID",
        "text": ENTITY_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        # the trace variant exercises the same arm with a new dxftype
        "id": "trace-r2000",
        "dxftype": "TRACE",
        "text": ENTITY_R2000.replace("SOLID", "TRACE"),
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        # export auto-fills a missing vtx3 from vtx2 and writes it back
        "id": "vtx3-autofill",
        "dxftype": "TRACE",
        "text": None,
        "dxfattribs": {"vtx0": (1, 2, 3)},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2000},
            {"op": "attrs"},
        ],
    },
    {
        # thickness/extrusion round-trip through attrs and export
        "id": "thickness-extrusion",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {"thickness": 1.5, "extrusion": (0, 1, 0)},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        # R12 elevation folds into the vertex z-axis at load time
        "id": "elevation-r12",
        "dxftype": "SOLID",
        "text": ELEVATION,
        "dxfattribs": None,
        "steps": [
            {"op": "r12_load", "elevation": 2.0},
            {"op": "export", "writer_version": DXF12},
        ],
    },
    {
        # translation on the default OCS is plain vertex addition
        "id": "translate",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {"vtx1": (3, 3, 0)},
        "steps": [{"op": "translate", "args": [1, 1, 0]}],
    },
    {
        # uniform scale remaps OCS vertices, thickness and extrusion
        "id": "transform-scale",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {"vtx1": (3, 3, 0), "thickness": 1.0},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
    {
        # non-uniform scale without thickness is a plain OCS remap
        "id": "transform-nonuniform",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {"vtx1": (3, 3, 0)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 3, 4)]},
        ],
    },
    {
        # a null extrusion cannot build an OCS: ZeroDivisionError
        "id": "transform-null-extrusion",
        "dxftype": "SOLID",
        "text": NULL_EXTRUSION,
        "dxfattribs": None,
        "steps": [
            {
                "op": "transform",
                "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)],
            },
        ],
    },
    {
        # weird storage order 0,1,2,3 reads back as 0,1,3,2
        "id": "vertices-quad",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {
            "vtx0": (0, 0, 0),
            "vtx1": (1, 0, 0),
            "vtx2": (0, 1, 0),
            "vtx3": (1, 1, 0),
        },
        "steps": [{"op": "vertices"}, {"op": "vertices", "close": True}],
    },
    {
        # vtx3 == vtx2 collapses to a triangle
        "id": "vertices-triangle",
        "dxftype": "SOLID",
        "text": None,
        "dxfattribs": {
            "vtx0": (0, 0, 0),
            "vtx1": (1, 0, 0),
            "vtx2": (0, 1, 0),
            "vtx3": (0, 1, 0),
        },
        "steps": [{"op": "vertices"}, {"op": "vertices", "close": True}],
    },
    {
        "id": "malformed-solid",
        "dxftype": "SOLID",
        "text": MALFORMED_SOLID,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "malformed-trace",
        "dxftype": "TRACE",
        "text": MALFORMED_SOLID.replace("SOLID", "TRACE"),
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]


def test_rust_solid_matches_python_oracle(tmp_path):
    """SOLID/TRACE load/export/transform/translate/vertices parity.

    3DFACE is not covered: the shared `solid` ty arm is Solid-shaped
    (AcDbTrace mapping, OCS transform, reordered vertices) and cannot
    serve the face subclass, vertex order, or plain-matrix transform.
    """
    for case in SOLID_CASES:
        assert_parity(
            [solid_payload(case)], lambda c: solid_expected(case), tmp_path,
            ENTITY_PKG, ENTITY_BIN,
        )


def test_solid_schema_covers_trace_attrs():
    assert set(solid_schema()) == set(TRACE_NAMES)
