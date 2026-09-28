# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: CIRCLE graphic-entity behavior evaluated against Rust.

Mirrors `test_202_circle.py` load/export plus the OCS machinery CIRCLE
needs: OCS construction, `vertices()`, `transform` (uniform + error
paths), `translate`, `flattening` count. Python `Circle` is the oracle,
Rust recomputes through the JSON bridge.

New ops land in the math runner (`ocs_from_extrusion`, `ocs_to_wcs`,
`ocs_from_wcs`, `from_deg_angle`, `arc_segment_count`, `circle_vertices`,
`circle_transform`) plus the entity runner (`circle` ty reusing the LINE
shell with CIRCLE schema/mapping/subclasses).
"""

from __future__ import annotations

import math

import pytest

from ezdxf.entities.circle import Circle, acdb_circle, merged_circle_group_codes
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.lldxf.const import DXF12, DXF2000, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3
from ezdxf.math.transformtools import NonUniformScalingError

from ._bridge import assert_parity
from ._tags import freeze_tags

MATH_PKG = "dxf-math"
MATH_BIN = "vec3_fixture_runner"

ENTITY_R12 = """0
CIRCLE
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
40
1.0
"""

ENTITY_R2000 = """0
CIRCLE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbCircle
10
0.0
20
0.0
30
0.0
40
1.0
"""

MATH_CASES = [
    {"id": "ocs-z", "ty": "ocs", "op": "describe", "extrusion": [0, 0, 1]},
    {"id": "ocs-neg-z", "ty": "ocs", "op": "describe", "extrusion": [0, 0, -1]},
    {"id": "ocs-y", "ty": "ocs", "op": "describe", "extrusion": [0, 1, 0]},
    {
        "id": "ocs-roundtrip",
        "ty": "ocs",
        "op": "roundtrip",
        "extrusion": [0, 1, 0],
        "point": [1, 2, 3],
    },
    {"id": "deg-angle", "ty": "vec3", "op": "from_deg_angle", "angle": 90, "length": 2.5},
    {"id": "seg-count", "ty": "arc", "op": "segment_count", "radius": 1, "sagitta": 0.1},
    {"id": "seg-zero", "ty": "arc", "op": "segment_count", "radius": 0, "sagitta": 0.1},
    {
        "id": "circle-vertex",
        "ty": "circle",
        "op": "vertices",
        "center": [1, 2, 3],
        "radius": 2.5,
        "extrusion": [0, 0, 1],
        "angles": [90],
    },
    {
        "id": "circle-vertex-ocs",
        "ty": "circle",
        "op": "vertices",
        "center": [1, 2, 3],
        "radius": 2.5,
        "extrusion": [0, 0, -1],
        "angles": [90, 180],
    },
    {
        "id": "circle-xform",
        "ty": "circle",
        "op": "transform",
        "center": [2, 3, 4],
        "radius": 1,
        "extrusion": [0, 0, 1],
        "thickness": 2,
        "matrix": [float(v) for v in Matrix44.chain(Matrix44.scale(2, 2, 3), Matrix44.translate(1, 1, 1))],
    },
    {
        "id": "circle-xform-nonuniform",
        "ty": "circle",
        "op": "transform",
        "center": [2, 3, 4],
        "radius": 1,
        "extrusion": [0, 1, 0],
        "thickness": 2,
        "matrix": [float(v) for v in Matrix44.scale(2, 2, 3)],
    },
]


def math_expected(case: dict) -> object:
    from ezdxf.math import OCS
    from ezdxf.math.arc import arc_segment_count

    op = case["op"]
    if op == "describe":
        ocs = OCS(case["extrusion"])
        return {
            "transform": bool(ocs.transform),
            "ux": list(ocs.ux),
            "uy": list(ocs.uy),
            "uz": list(ocs.uz),
        }
    if op == "roundtrip":
        ocs = OCS(case["extrusion"])
        there = ocs.to_wcs(case["point"])
        back = ocs.from_wcs(list(there))
        return {"wcs": list(there), "back": list(back)}
    if op == "from_deg_angle":
        return list(Vec3.from_deg_angle(case["angle"], case["length"]))
    if op == "segment_count":
        return arc_segment_count(case["radius"], math.tau, case["sagitta"])
    if op == "vertices":
        circle = Circle.new(
            dxfattribs={
                "center": tuple(case["center"]),
                "radius": case["radius"],
                "extrusion": tuple(case["extrusion"]),
            }
        )
        return [list(v) for v in circle.vertices(case["angles"])]
    if op == "transform":
        circle = Circle.new(
            dxfattribs={
                "center": tuple(case["center"]),
                "radius": case["radius"],
                "extrusion": tuple(case["extrusion"]),
                "thickness": case["thickness"],
            }
        )
        try:
            circle.transform(Matrix44(case["matrix"]))
        except NonUniformScalingError as e:
            return {"error": type(e).__name__}
        return {
            "center": list(circle.dxf.center),
            "radius": circle.dxf.radius,
            "extrusion": list(circle.dxf.extrusion),
            "thickness": circle.dxf.thickness if circle.dxf.hasattr("thickness") else None,
        }
    raise AssertionError(f"unknown op: {op}")


def test_rust_circle_math_matches_python_oracle(tmp_path):
    """OCS + circle geometry: Rust output == live Python result."""
    assert_parity(MATH_CASES, math_expected, tmp_path, MATH_PKG, MATH_BIN)


EXPORT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "center", "radius", "thickness",
    "extrusion",
]

ACDBENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBCIRCLE_ATTRS = ["center", "radius", "thickness", "extrusion"]


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def circle_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_circle)
    schema = {}
    for name in EXPORT_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer_kind, fixer_kind
        )
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if dxfattrib.validator is None else dxfattrib.validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


MALFORMED_CIRCLE = """0
CIRCLE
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
AcDbCircle
10
1.0
20
2.0
30
3.0
100
AcDbEntity
40
2.0
"""

ENTITY_CASES = [
    {
        "id": "load-r2000",
        "text": ENTITY_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "text": ENTITY_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "negative-radius",
        "text": None,
        "dxfattribs": {"radius": -1},
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "null-extrusion-fixed",
        "text": None,
        "dxfattribs": {"extrusion": (0, 0, 0)},
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "malformed",
        "text": MALFORMED_CIRCLE,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]


def circle_session(text, dxfattribs, steps) -> list:
    if text is not None:
        circle = Circle.from_text(text)
    else:
        circle = Circle.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "layer": freeze(circle.dxf.layer),
                            "color": freeze(circle.dxf.color),
                            "center": freeze(circle.dxf.center),
                            "radius": freeze(circle.dxf.radius),
                            "thickness": freeze(circle.dxf.thickness)
                            if circle.dxf.hasattr("thickness")
                            else None,
                            "extrusion": freeze(circle.dxf.extrusion),
                            "has_extrusion": circle.dxf.hasattr("extrusion"),
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                circle.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


def circle_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "circle",
        "dxftype": "CIRCLE",
        "schema": circle_schema(),
        "mapping": {str(k): v for k, v in merged_circle_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ACDBENTITY_ATTRS},
            {"marker": "AcDbCircle", "attrs": ACDBCIRCLE_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def circle_expected(case: dict) -> object:
    return circle_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_circle_matches_python_oracle(tmp_path):
    """CIRCLE load/export: Rust output == live Python result."""
    for case in ENTITY_CASES:
        assert_parity(
            [circle_payload(case)], lambda c: circle_expected(case), tmp_path,
            "dxf-entity", "entity_runner",
        )
