# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: HATCH behavior evaluated against Rust.

Mirrors `test_229a_hatch_dxf_interface.py` (scoped): load/export of
solid-fill HATCH with polyline + line/arc edge paths (91 count, 92
path markers, 72/73 edge types), elevation/extrusion, seeds,
transform of OCS paths. Python `Hatch` is the oracle. Pattern fill,
gradient, ellipse/spline edges, and associativity need heavier
machinery and are out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.hatch import Hatch, acdb_hatch, acdb_hatch_group_code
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


merged_hatch_codes = _merge_codes(acdb_entity_group_codes, acdb_hatch_group_code)

HATCH_POLYLINE = """0
HATCH
5
0
330
0
100
AcDbEntity
8
0
100
AcDbHatch
10
0.0
20
0.0
30
0.0
2
SOLID
70
1
71
0
91
1
92
7
72
0
73
1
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
75
0
76
1
98
0
"""

HATCH_EDGES = """0
HATCH
5
0
330
0
100
AcDbEntity
8
0
100
AcDbHatch
10
0.0
20
0.0
30
0.0
2
SOLID
70
1
71
0
91
1
92
1
72
1
10
0.0
20
0.0
72
2
10
4.0
20
0.0
40
2.0
50
180.0
51
360.0
73
1
75
0
76
1
98
1
10
1.0
20
1.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


HATCH_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "elevation", "extrusion",
    "pattern_name", "solid_fill", "associative", "hatch_style",
    "pattern_type", "pattern_angle", "pattern_scale", "pattern_double",
    "n_seed_points",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBHATCH_ATTRS = [
    "elevation", "extrusion", "pattern_name", "solid_fill", "associative",
    "hatch_style", "pattern_type",
]


def hatch_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_hatch)
    schema = {}
    for name in HATCH_NAMES:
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
            validator_name = {
                "hatch_style": "valign:0:4",
                "pattern_type": "valign:0:4",
            }.get(name, validator_name)
        elif validator_name in ("is_not_negative", "is_greater_or_equal_zero"):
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


def path_json(path) -> dict:
    from ezdxf.entities.boundary_paths import BoundaryPathType, EdgeType
    if path.type == BoundaryPathType.POLYLINE:
        return {
            "kind": "polyline",
            "flags": path.path_type_flags,
            "closed": bool(path.is_closed),
            "vertices": [[float(x), float(y), float(b)] for x, y, b in path.vertices],
        }
    edges = []
    for e in path.edges:
        if e.type == EdgeType.LINE:
            edges.append({
                "kind": "line",
                "start": [float(v) for v in e.start],
                "end": [float(v) for v in e.end],
            })
        elif e.type == EdgeType.ARC:
            edges.append({
                "kind": "arc",
                "center": [float(v) for v in e.center],
                "radius": float(e.radius),
                "start": float(e.start_angle),
                "end": float(e.end_angle),
                "ccw": bool(e.ccw),
            })
        else:
            edges.append({"kind": f"unsupported:{e.type}"})
    return {"kind": "edge", "flags": path.path_type_flags, "edges": edges}


def hatch_session(text, dxfattribs, paths, seeds, steps) -> list:
    if text is not None:
        entity = Hatch.from_text(text)
    else:
        entity = Hatch.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if paths is not None:
            for p in paths:
                if p["kind"] == "polyline":
                    entity.paths.add_polyline_path(
                        [tuple(v) for v in p["vertices"]],
                        is_closed=p.get("closed", True),
                        flags=p.get("flags", 1),
                    )
                else:
                    raise AssertionError("edge paths must load from text")
        if seeds is not None:
            entity.set_seed_points([tuple(s) for s in seeds])
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "pattern_name": freeze(entity.dxf.pattern_name),
                            "solid_fill": freeze(entity.dxf.solid_fill),
                            "hatch_style": freeze(entity.dxf.hatch_style),
                            "n_paths": len(entity.paths),
                            "n_seeds": len(entity.seeds),
                            "seeds": [[float(v) for v in s] for s in entity.seeds],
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


HATCH_CASES = [
    {
        "id": "load-polyline",
        "ty": "hatch",
        "text": HATCH_POLYLINE,
        "dxfattribs": None,
        "paths": None,
        "seeds": None,
        "steps": [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-edges-seeds",
        "ty": "hatch",
        "text": HATCH_EDGES,
        "dxfattribs": None,
        "paths": None,
        "seeds": None,
        "steps": [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-polyline",
        "ty": "hatch",
        "text": None,
        "dxfattribs": {},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3, 0.5], [0, 3]]},
        ],
        "seeds": [[1, 1]],
        "steps": [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "hatch",
        "text": None,
        "dxfattribs": {},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]},
        ],
        "seeds": None,
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-scale",
        "ty": "hatch",
        "text": None,
        "dxfattribs": {},
        "paths": [
            {"kind": "polyline", "flags": 1, "closed": True,
             "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]},
        ],
        "seeds": None,
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def hatch_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "hatch",
        "dxftype": "HATCH",
        "schema": hatch_schema(),
        "mapping": {str(k): v for k, v in merged_hatch_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbHatch", "attrs": ACDBHATCH_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "paths": case["paths"],
        "seeds": case["seeds"],
        "steps": case["steps"],
    }


def test_rust_hatch_matches_python_oracle(tmp_path):
    for case in HATCH_CASES:
        assert_parity(
            [hatch_payload(case)],
            lambda c: hatch_session(
                case["text"], case["dxfattribs"], case["paths"], case["seeds"], case["steps"]
            ),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
