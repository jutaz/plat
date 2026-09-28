# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: POINT + ARC graphic-entity behavior evaluated against Rust.

POINT mirrors `test_201_point.py` (load/export, transform, translate).
ARC mirrors `test_203_arc.py` (load/export, start/end vertices with OCS,
`angles()`, default-OCS transform incl. angle remap, non-uniform error,
reflexion span preservation, malformed load). Python classes are the
oracle, Rust recomputes through the JSON bridge.
"""

from __future__ import annotations

import math

from ezdxf.entities.arc import Arc, acdb_arc, merged_arc_group_codes
from ezdxf.entities.circle import acdb_circle
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.point import Point, acdb_point, merged_point_group_codes
from ezdxf.lldxf.const import DXF12, DXF2000, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3, arc_angle_span_deg
from ezdxf.math.transformtools import NonUniformScalingError

from ._bridge import assert_parity
from ._tags import freeze_tags

MATH_PKG = "dxf-math"
MATH_BIN = "vec3_fixture_runner"
ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

POINT_R12 = """0
POINT
5
0
8
0
10
1.0
20
2.0
30
3.0
"""

POINT_R2000 = """0
POINT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbPoint
10
1.0
20
2.0
30
3.0
"""

ARC_R12 = """0
ARC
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
50
0
51
360
"""

ARC_R2000 = """0
ARC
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
100
AcDbArc
50
0
51
360
"""

MALFORMED_POINT = """0
POINT
5
0
330
0
62
7
8
MALFORMED
100
AcDbEntity
10
1.0
20
2.0
30
3.0
100
AcDbPoint
6
DOTTED
"""

MALFORMED_ARC = """0
ARC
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
50
30
51
330
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def as_floats(m: Matrix44) -> list[float]:
    return [float(v) for v in m]


MATH_CASES = [
    {
        "id": "arc-angles",
        "ty": "arc",
        "op": "angles",
        "start": 30,
        "end": 60,
        "num": 3,
    },
    {
        "id": "arc-angles-wrap",
        "ty": "arc",
        "op": "angles",
        "start": -90,
        "end": -180,
        "num": 4,
    },
    {
        "id": "arc-span",
        "ty": "arc",
        "op": "span",
        "pairs": [[30, 60], [0, 360], [0, 0], [270, 90]],
    },
    {
        "id": "arc-transform-angles",
        "ty": "arc",
        "op": "transform_angles",
        "start": 30,
        "end": 60,
        "center": [2, 3, 4],
        "extrusion": [0, 0, 1],
        "matrix": [float(v) for v in Matrix44.z_rotate(math.radians(30))],
    },
    {
        "id": "arc-transform-angles-reflect",
        "ty": "arc",
        "op": "transform_angles",
        "start": 0,
        "end": 30,
        "center": [2, 3, 4],
        "extrusion": [0, 0, 1],
        "matrix": [float(v) for v in Matrix44.scale(-1, 1, 1)],
    },
]


def math_expected(case: dict) -> object:
    op = case["op"]
    if op == "angles":
        arc = Arc.new(
            dxfattribs={
                "radius": 1,
                "start_angle": case["start"],
                "end_angle": case["end"],
            }
        )
        return list(arc.angles(case["num"]))
    if op == "span":
        return [arc_angle_span_deg(s, e) for s, e in case["pairs"]]
    if op == "transform_angles":
        arc = Arc.new(
            dxfattribs={
                "center": (2, 3, 4),
                "radius": 1,
                "start_angle": case["start"],
                "end_angle": case["end"],
                "extrusion": tuple(case["extrusion"]),
            }
        )
        arc.transform(Matrix44(case["matrix"]))
        return {
            "center": list(arc.dxf.center),
            "start_angle": arc.dxf.start_angle,
            "end_angle": arc.dxf.end_angle,
            "extrusion": list(arc.dxf.extrusion),
        }
    raise AssertionError(f"unknown op: {op}")


def test_rust_arc_math_matches_python_oracle(tmp_path):
    assert_parity(MATH_CASES, math_expected, tmp_path, MATH_PKG, MATH_BIN)


POINT_EXPORT = ["location", "thickness", "extrusion", "angle"]
ARC_EXPORT = ["start_angle", "end_angle"]


def schema_for(names, *subclasses):
    defs = DXFAttributes(*subclasses)
    schema = {}
    for name in names:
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


POINT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "location", "thickness",
    "extrusion", "angle",
]

POINT_ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ARC_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "center", "radius", "thickness",
    "extrusion", "start_angle", "end_angle",
]


def point_session(text, dxfattribs, steps) -> list:
    point = Point.from_text(text) if text is not None else Point.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs)
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "layer": freeze(point.dxf.layer),
                            "color": freeze(point.dxf.color),
                            "location": freeze(point.dxf.location),
                            "thickness": freeze(point.dxf.thickness)
                            if point.dxf.hasattr("thickness")
                            else None,
                            "extrusion": freeze(point.dxf.extrusion),
                            "angle": freeze(point.dxf.angle)
                            if point.dxf.hasattr("angle")
                            else None,
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                point.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "transform":
                point.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "location": freeze(point.dxf.location),
                            "thickness": freeze(point.dxf.thickness)
                            if point.dxf.hasattr("thickness")
                            else None,
                            "extrusion": freeze(point.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                point.translate(*step["args"])
                results.append({"ok": {"location": freeze(point.dxf.location)}})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


def arc_session(text, dxfattribs, steps) -> list:
    arc = Arc.from_text(text) if text is not None else Arc.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs)
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "center": freeze(arc.dxf.center),
                            "radius": freeze(arc.dxf.radius),
                            "start_angle": freeze(arc.dxf.start_angle),
                            "end_angle": freeze(arc.dxf.end_angle),
                            "extrusion": freeze(arc.dxf.extrusion),
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                arc.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "vertices":
                results.append(
                    {"ok": [list(v) for v in arc.vertices(step["angles"])]}
                )
            elif op == "transform":
                try:
                    arc.transform(Matrix44(step["matrix"]))
                except NonUniformScalingError as e:
                    results.append({"error": type(e).__name__})
                    continue
                results.append(
                    {
                        "ok": {
                            "center": freeze(arc.dxf.center),
                            "radius": freeze(arc.dxf.radius),
                            "start_angle": freeze(arc.dxf.start_angle),
                            "end_angle": freeze(arc.dxf.end_angle),
                            "extrusion": freeze(arc.dxf.extrusion),
                            "thickness": freeze(arc.dxf.thickness)
                            if arc.dxf.hasattr("thickness")
                            else None,
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


POINT_CASES = [
    {
        "id": "load-r2000",
        "ty": "point",
        "text": POINT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "ty": "point",
        "text": POINT_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "malformed",
        "ty": "point",
        "text": MALFORMED_POINT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "transform",
        "ty": "point",
        "text": None,
        "dxfattribs": {"location": (2, 3, 4), "extrusion": (0, 1, 0), "thickness": 2},
        "steps": [
            {
                "op": "transform",
                "matrix": [
                    float(v)
                    for v in Matrix44.chain(Matrix44.scale(2, 3, 1), Matrix44.translate(1, 1, 1))
                ],
            },
        ],
    },
    {
        "id": "translate",
        "ty": "point",
        "text": None,
        "dxfattribs": {"location": (2, 3, 4), "extrusion": (0, 1, 0), "thickness": 2},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
]

ARC_CASES = [
    {
        "id": "load-r2000",
        "ty": "arc",
        "text": ARC_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "ty": "arc",
        "text": ARC_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "vertices-ocs",
        "ty": "arc",
        "text": None,
        "dxfattribs": {
            "center": (1, 2, 3),
            "radius": 2.5,
            "start_angle": 90,
            "end_angle": 180,
            "extrusion": (0, 0, -1),
        },
        "steps": [{"op": "vertices", "angles": [90, 180]}],
    },
    {
        "id": "transform-default-ocs",
        "ty": "arc",
        "text": None,
        "dxfattribs": {
            "center": (2, 3, 4),
            "thickness": 2,
            "start_angle": 30,
            "end_angle": 60,
        },
        "steps": [
            {
                "op": "transform",
                "matrix": [
                    float(v)
                    for v in Matrix44.chain(Matrix44.scale(2, 2, 3), Matrix44.translate(1, 1, 1))
                ],
            },
        ],
    },
    {
        "id": "transform-nonuniform",
        "ty": "arc",
        "text": None,
        "dxfattribs": {
            "center": (2, 3, 4),
            "extrusion": (0, 1, 0),
            "thickness": 2,
            "start_angle": 30,
            "end_angle": 60,
        },
        "steps": [{"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 3)]}],
    },
    {
        "id": "malformed",
        "ty": "arc",
        "text": MALFORMED_ARC,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]


def point_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "point",
        "dxftype": "POINT",
        "schema": schema_for(POINT_NAMES, base_class, acdb_entity, acdb_point),
        "mapping": {str(k): v for k, v in merged_point_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": POINT_ENTITY_ATTRS},
            {"marker": "AcDbPoint", "attrs": POINT_EXPORT},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def arc_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "arc",
        "dxftype": "ARC",
        "schema": schema_for(ARC_NAMES, base_class, acdb_entity, acdb_circle, acdb_arc),
        "mapping": {str(k): v for k, v in merged_arc_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": POINT_ENTITY_ATTRS},
            {"marker": "AcDbCircle", "attrs": ["center", "radius", "thickness", "extrusion"]},
            {"marker": "AcDbArc", "attrs": ARC_EXPORT},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_point_matches_python_oracle(tmp_path):
    for case in POINT_CASES:
        assert_parity(
            [point_payload(case)],
            lambda c: point_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )


def test_rust_arc_matches_python_oracle(tmp_path):
    for case in ARC_CASES:
        assert_parity(
            [arc_payload(case)],
            lambda c: arc_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
