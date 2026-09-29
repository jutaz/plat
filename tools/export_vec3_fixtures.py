"""Generate inspectable Vec3 fixtures (debug aid).

The parity test `tests/test_rust_backend/test_vec3_parity.py` builds these
cases in-memory and compares live Python vs Rust results, so no golden file
can go stale. This script dumps the same cases to
`rust/fixtures/vec3.json` for manual inspection.
"""

from __future__ import annotations

import json
from pathlib import Path

CASES = [
    {"id": "new", "op": "new"},
    {"id": "seq2", "op": "seq", "seq": [2, 3]},
    {"id": "seq3", "op": "seq", "seq": [2, 3, 4]},
    {"id": "seq1-err", "op": "seq", "seq": [0]},
    {"id": "seq4-err", "op": "seq", "seq": [1, 2, 3, 4]},
    {"id": "xy", "op": "xy", "a": [1, 2]},
    {"id": "xyz", "op": "xyz", "a": [1, 2, 3]},
    {"id": "add", "op": "add", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "sub", "op": "sub", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "rsub", "op": "sub", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "mul", "op": "mul", "a": [1, 2, 3], "scalar": 3},
    {"id": "div", "op": "div", "a": [3, 6, 9], "scalar": 3},
    {"id": "neg", "op": "neg", "a": [1, 2, 3]},
    {"id": "eq-true", "op": "eq", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "eq-false", "op": "eq", "a": [1, 2, 3], "b": [2, 2, 2]},
    {"id": "null-true", "op": "is_null", "a": [0, 0, 0]},
    {"id": "null-false", "op": "is_null", "a": [1, 2, 3]},
    {"id": "abs", "op": "abs", "a": [1, 2, 2]},
    {"id": "mag2", "op": "magnitude_square", "a": [1, 2, 2]},
    {"id": "dot", "op": "dot", "a": [1, 2, 2], "b": [4, 5, 6]},
    {"id": "cross", "op": "cross", "a": [1, 0, 0], "b": [0, 1, 0]},
    {"id": "normalize", "op": "normalize", "a": [0, 3, 4]},
    {"id": "normalize-zero", "op": "normalize", "a": [0, 0, 0]},
    {"id": "distance", "op": "distance", "a": [1, 2, 3], "b": [4, 6, 3]},
    {"id": "isclose-true", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 3]},
    {"id": "isclose-false", "op": "isclose", "a": [1, 2, 3], "b": [1, 2, 4]},
    {"id": "lerp", "op": "lerp", "a": [0, 0, 0], "b": [2, 4, 6], "factor": 0.5},
    {"id": "project", "op": "project", "a": [1, 0, 0], "b": [3, 4, 0]},
]

CASES_VEC2 = [
    {"id": "new", "ty": "vec2", "op": "new"},
    {"id": "tuple2", "ty": "vec2", "op": "seq", "seq": [2, 3]},
    {"id": "tuple3", "ty": "vec2", "op": "seq", "seq": [1, 2, 3]},
    {"id": "add", "ty": "vec2", "op": "add", "a": [2, 3], "b": [7, 7]},
    {"id": "sub", "ty": "vec2", "op": "sub", "a": [2, 3], "b": [7, 7]},
    {"id": "vec3", "ty": "vec2", "op": "vec3", "a": [1, 2]},
]

T1 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 2.0, 3.0, 1.0]
T2 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 4.0, 5.0, 6.0, 1.0]

CASES_MAT4 = [
    {"id": "new", "ty": "mat4", "op": "new"},
    {"id": "from16", "ty": "mat4", "op": "from16", "a": T1},
    {"id": "mul", "ty": "mat4", "op": "mul", "a": T1, "b": T2},
    {"id": "transform", "ty": "mat4", "op": "transform", "a": T1, "v": [10, 20, 30]},
    {"id": "chain", "ty": "mat4", "op": "chain", "a": T1, "b": T2},
]

CASES_TAG = [
    {"id": "make-str", "ty": "tag", "op": "make", "code": 1, "value": "text"},
    {"id": "dxfstr-str", "ty": "tag", "op": "dxfstr", "code": 1, "value": "text"},
    {"id": "cast-int", "ty": "tag", "op": "cast", "code": 70, "raw": "5"},
    {"id": "vertex", "ty": "tag", "op": "vertex", "code": 10, "seq": [1, 2, 3]},
    {"id": "binary", "ty": "tag", "op": "binary", "code": 310, "hex": "0a0b"},
]

SECTION = "  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1018\n  0\nENDSEC\n  0\nEOF\n"

CASES_TEXT = [
    {"id": "section", "ty": "text", "op": "compile", "text": SECTION},
    {"id": "roundtrip-section", "ty": "text", "op": "roundtrip", "text": SECTION},
]

XTAGS_ENTITY = (
    "  0\nLINE\n  5\nAB\n102\n{A\n330\n1A\n102\n}\n"
    "100\nAcDbLine\n 10\n1.0\n 20\n2.0\n 30\n3.0\n"
    "1001\nTESTAPP\n1000\nhello\n"
)

CASES_XTAGS = [
    {"id": "split", "ty": "xtags", "op": "split", "text": XTAGS_ENTITY},
    {"id": "roundtrip", "ty": "xtags", "op": "roundtrip", "text": XTAGS_ENTITY},
]

VALIDATE_ENTITY = "0\nLINE\n102\n{APP\n40\n1\n102\n}\n1001\nTEST\n1000\nSTRING\n"

CASES_VALIDATE = [
    {"id": "valid", "ty": "validate", "op": "check", "text": VALIDATE_ENTITY},
]

NS_SCHEMA_SAMPLE = {
    "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "validator": None, "fixer": None},
    "color": {"code": 62, "default": 256, "optional": True, "xtype": None, "validator": "is_valid_aci_color", "fixer": "default"},
}

CASES_NS = [
    {
        "id": "defaults",
        "ty": "ns",
        "schema": NS_SCHEMA_SAMPLE,
        "init": {"handle": "FFFF"},
        "steps": [
            {"op": "attr", "key": "color"},
            {"op": "set", "key": "color", "value": 7},
            {"op": "attr", "key": "color"},
        ],
    },
]

CASES_PIPELINE = [
    {
        "id": "load",
        "ty": "load",
        "op": "load",
        "mapping": {"0": "dxftype", "8": "layer"},
        "subclasses": [[["tag", 0, "LINE"], ["tag", 8, "Walls"]]],
        "selector": 0,
        "r12": False,
    },
    {
        "id": "export",
        "ty": "export",
        "op": "export",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "values": {"handle": "AB", "layer": "Walls"},
        "names": ["handle", "layer"],
        "writer_version": "AC1032",
        "force_optional": False,
    },
]


CASES_ENTITY = [
    {
        "id": "line",
        "ty": "entity",
        "op": "entity",
        "dxftype": "LINE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "color": {"code": 62, "default": 256, "optional": True, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"0": "dxftype", "8": "layer", "62": "color"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer", "color"]},
        ],
        "text": "  0\nLINE\n  5\nAB\n330\nCD\n100\nAcDbEntity\n  8\nWalls\n 62\n7\n",
        "steps": [
            {"op": "attr", "key": "layer"},
            {"op": "export", "writer_version": "AC1032"},
        ],
    },
]


CASES_ELLIPSE_XLINE_MATH = [
    {"id": "ratio-valid", "ty": "ellipse", "op": "ratio_check", "ratio": 0.5},
    {"id": "ratio-clamp-hi", "ty": "ellipse", "op": "ratio_fix", "ratio": 2.0},
    {
        "id": "ellipse-vertex",
        "ty": "ellipse",
        "op": "vertices",
        "center": [1, 2, 3],
        "major_axis": [4, 3, 0],
        "extrusion": [0, 0, -1],
        "ratio": 0.7,
        "params": [1.5707963267948966, 3.141592653589793],
    },
    {
        "id": "xline-transform",
        "ty": "xline",
        "op": "transform",
        "start": [2, 3, 4],
        "unit_vector": [1, 0, 0],
        "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 3, 0, 1, 1, 1, 1],
    },
]

CASES_ELLIPSE = [
    {
        "id": "load",
        "ty": "ellipse",
        "dxftype": "ELLIPSE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "center": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "major_axis": {"code": 11, "default": [1.0, 0.0, 0.0], "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "ratio": {"code": 40, "default": 1.0, "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"10": "center", "11": "major_axis", "40": "ratio"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEllipse", "attrs": ["center", "major_axis", "ratio"]},
        ],
        "text": "  0\nELLIPSE\n  5\n0\n100\nAcDbEllipse\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n1.0\n 21\n0.0\n 31\n0.0\n 40\n1.0\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    },
]

CASES_XLINE = [
    {
        "id": "load",
        "ty": "xline",
        "dxftype": "XLINE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "start": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "unit_vector": {"code": 11, "default": [0.0, 0.0, 1.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
        },
        "mapping": {"10": "start", "11": "unit_vector"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbXline", "attrs": ["start", "unit_vector"]},
        ],
        "text": "  0\nXLINE\n  5\n0\n100\nAcDbXline\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n1.0\n 21\n0.0\n 31\n0.0\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]

CASES_POINT = [
    {
        "id": "load-r2000",
        "ty": "point",
        "dxftype": "POINT",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "location": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
        },
        "mapping": {"8": "layer", "10": "location"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer"]},
            {"marker": "AcDbPoint", "attrs": ["location"]},
        ],
        "text": "  0\nPOINT\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbPoint\n 10\n1.0\n 20\n2.0\n 30\n3.0\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]

CASES_ARC = [
    {
        "id": "load-r2000",
        "ty": "arc",
        "dxftype": "ARC",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "center": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "radius": {"code": 40, "default": 1, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "start_angle": {"code": 50, "default": 0, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "end_angle": {"code": 51, "default": 360, "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"10": "center", "40": "radius", "50": "start_angle", "51": "end_angle"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbCircle", "attrs": ["center", "radius"]},
            {"marker": "AcDbArc", "attrs": ["start_angle", "end_angle"]},
        ],
        "text": "  0\nARC\n  5\n0\n100\nAcDbCircle\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 40\n1.0\n100\nAcDbArc\n 50\n0\n 51\n360\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]

CASES_LINE = [
    {
        "id": "load-r2000",
        "ty": "line",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "start": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "end": {"code": 11, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
        },
        "mapping": {"10": "start", "11": "end", "8": "layer"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer"]},
            {"marker": "AcDbLine", "attrs": ["start", "end"]},
        ],
        "text": "  0\nLINE\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbLine\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n1.0\n 21\n1.0\n 31\n1.0\n",
        "steps": [
            {"op": "attrs"},
            {"op": "transform", "matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1, 2, 3, 1]},
        ],
    },
]


CASES_CIRCLE_MATH = [
    {"id": "ocs-z", "ty": "ocs", "op": "describe", "extrusion": [0, 0, 1]},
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
        "id": "circle-xform",
        "ty": "circle",
        "op": "transform",
        "center": [2, 3, 4],
        "radius": 1,
        "extrusion": [0, 0, 1],
        "thickness": 2,
        "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 3, 0, 1, 1, 1, 1],
    },
]

CASES_CIRCLE = [
    {
        "id": "load-r2000",
        "ty": "circle",
        "dxftype": "CIRCLE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "center": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "radius": {"code": 40, "default": 1, "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"8": "layer", "10": "center", "40": "radius"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer"]},
            {"marker": "AcDbCircle", "attrs": ["center", "radius"]},
        ],
        "text": "  0\nCIRCLE\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbCircle\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 40\n1.0\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    },
]




CASES_SHAPE = [
    {
        "id": "load-r2000",
        "ty": "shape",
        "dxftype": "SHAPE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "insert": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "size": {"code": 40, "default": 1, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "name": {"code": 2, "default": "", "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"10": "insert", "40": "size", "2": "name"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbShape", "attrs": ["insert", "size", "name"]},
        ],
        "text": "  0\nSHAPE\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbShape\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 40\n1.0\n  2\nNAME\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]




CASES_TEXT_MATH = [
    {"id": "one-line-ok", "ty": "text", "op": "check_text", "text": "hello"},
    {"id": "one-line-nl", "ty": "text", "op": "check_text", "text": "a\nb"},
    {"id": "one-line-caret", "ty": "text", "op": "check_text", "text": "abc^"},
    {"id": "one-line-fix", "ty": "text", "op": "fix_text", "text": "a\nb\rc^"},
    {"id": "align-enum", "ty": "text", "op": "align_enum", "halign": 1, "valign": 3},
    {"id": "align-enum-fit", "ty": "text", "op": "align_enum", "halign": 5, "valign": 0},
    {"id": "align-flags", "ty": "text", "op": "align_flags", "align": "TOP_CENTER"},
    {"id": "align-flags-left", "ty": "text", "op": "align_flags", "align": "LEFT"},
]

CASES_TEXTENT = [
    {
        "id": "load-r2000",
        "ty": "textent",
        "dxftype": "TEXT",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "insert": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": False, "xtype": "point3d", "dxfversion": "AC1009"},
            "height": {"code": 40, "default": 2.5, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "text": {"code": 1, "default": "", "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"10": "insert", "40": "height", "1": "text"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbText", "attrs": ["insert", "height", "text"]},
        ],
        "text": "  0\nTEXT\n  5\n0\n100\nAcDbText\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 40\n1.0\n  1\nTEXTCONTENT\n",
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
]


def _solid_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.solid import acdb_trace, merged_trace_group_codes

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "vtx0", "vtx1", "vtx2", "vtx3",
        "elevation", "thickness", "extrusion",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    trace_attrs = ["vtx0", "vtx1", "vtx2", "vtx3", "thickness", "extrusion"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_trace)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema, dict(merged_trace_group_codes), entity_attrs, trace_attrs


_SOLID_SCHEMA, _SOLID_MAPPING, _SOLID_ENTITY_ATTRS, _SOLID_TRACE_ATTRS = _solid_schema()


def _insert_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.insert import acdb_block_reference, merged_insert_group_codes

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "attribs_follow", "name", "insert",
        "elevation", "xscale", "yscale", "zscale", "rotation", "column_count",
        "row_count", "column_spacing", "row_spacing", "extrusion",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    ref_attrs = [
        "name", "insert", "xscale", "yscale",
        "zscale", "rotation", "column_count", "row_count", "column_spacing",
        "row_spacing", "extrusion",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_block_reference)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema, dict(merged_insert_group_codes), entity_attrs, ref_attrs


_INSERT_SCHEMA, _INSERT_MAPPING, _INSERT_ENTITY_ATTRS, _INSERT_REF_ATTRS = _insert_schema()


def _insert_case(id, text, dxfattribs, steps):
    return {
        "id": id,
        "ty": "insert",
        "dxftype": "INSERT",
        "schema": _INSERT_SCHEMA,
        "mapping": {str(k): v for k, v in _INSERT_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _INSERT_ENTITY_ATTRS},
            {"marker": "AcDbBlockReference", "attrs": _INSERT_REF_ATTRS},
        ],
        "text": text,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_INSERT = [
    _insert_case(
        "load-r2000", None, {"name": "BLK", "insert": [1, 2, 3]},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _insert_case(
        "transform-scale", None, {"name": "BLK", "insert": [1, 2, 3]},
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _attrib_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.text import acdb_text
    from ezdxf.entities.attrib import acdb_attrib

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "insert", "height", "text",
        "rotation", "oblique", "style", "width", "text_generation_flag",
        "halign", "align_point", "thickness", "extrusion", "valign",
        "tag", "flags", "field_length", "lock_position", "attribute_type",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    text_attrs = [
        "insert", "height", "text", "thickness", "rotation", "oblique",
        "style", "width", "halign", "align_point", "text_generation_flag",
        "extrusion",
    ]
    attrib_attrs = ["tag", "flags", "field_length", "valign", "lock_position"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_text, acdb_attrib)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "fix_attrib_tag": "fix_text",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.text import acdb_text_group_codes
    from ezdxf.entities.attrib import acdb_attrib_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_text_group_codes, acdb_attrib_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, text_attrs, attrib_attrs


_ATTRIB_SCHEMA, _ATTRIB_MAPPING, _ATTRIB_ENTITY_ATTRS, _ATTRIB_TEXT_ATTRS, _ATTRIB_ATTR_ATTRS = _attrib_schema()


def _attrib_case(id, text, dxfattribs, steps):
    return {
        "id": id,
        "ty": "attrib",
        "dxftype": "ATTRIB",
        "schema": _ATTRIB_SCHEMA,
        "mapping": {str(k): v for k, v in _ATTRIB_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _ATTRIB_ENTITY_ATTRS},
            {"marker": "AcDbText", "attrs": _ATTRIB_TEXT_ATTRS},
            {"marker": "AcDbAttribute", "attrs": _ATTRIB_ATTR_ATTRS},
        ],
        "text": text,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_ATTRIB = [
    _attrib_case(
        "load-r2000", None, {"tag": "T1", "text": "hello"},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _attrib_case(
        "transform-scale", None, {"tag": "T1", "insert": [1, 0, 0], "height": 2.5},
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _mtext_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.mtext import acdb_mtext

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "insert", "char_height", "width",
        "defined_height", "attachment_point", "flow_direction", "style",
        "extrusion", "text_direction", "rect_width", "rect_height", "rotation",
        "line_spacing_style", "line_spacing_factor",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    mtext_attrs = [
        "insert", "char_height", "width", "defined_height", "attachment_point",
        "flow_direction", "style", "extrusion", "text_direction", "rect_width",
        "rect_height", "rotation", "line_spacing_style", "line_spacing_factor",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_mtext)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.mtext import acdb_mtext_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_mtext_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, mtext_attrs


_MTEXT_SCHEMA, _MTEXT_MAPPING, _MTEXT_ENTITY_ATTRS, _MTEXT_ATTRS = _mtext_schema()


def _mtext_case(id, text, dxfattribs, content, steps):
    return {
        "id": id,
        "ty": "mtext",
        "dxftype": "MTEXT",
        "schema": _MTEXT_SCHEMA,
        "mapping": {str(k): v for k, v in _MTEXT_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _MTEXT_ENTITY_ATTRS},
            {"marker": "AcDbMText", "attrs": _MTEXT_ATTRS},
        ],
        "text": text,
        "dxfattribs": dxfattribs,
        "content": content,
        "steps": steps,
    }


CASES_MTEXT = [
    _mtext_case(
        "load-r2000", None, {"char_height": 2.5}, "Hello",
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _mtext_case(
        "transform-scale", None, {"char_height": 2.5}, "scaled",
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _spline_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.spline import acdb_spline

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "flags", "degree",
        "knot_tolerance", "control_point_tolerance", "fit_tolerance",
        "start_tangent", "end_tangent", "extrusion",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    spline_attrs = [
        "flags", "degree", "knot_tolerance", "control_point_tolerance",
        "fit_tolerance", "start_tangent", "end_tangent", "extrusion",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_spline)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.spline import acdb_spline_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_spline_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, spline_attrs


_SPLINE_SCHEMA, _SPLINE_MAPPING, _SPLINE_ENTITY_ATTRS, _SPLINE_ATTRS = _spline_schema()


def _spline_case(id, dxfattribs, data, steps):
    return {
        "id": id,
        "ty": "spline",
        "dxftype": "SPLINE",
        "schema": _SPLINE_SCHEMA,
        "mapping": {str(k): v for k, v in _SPLINE_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _SPLINE_ENTITY_ATTRS},
            {"marker": "AcDbSpline", "attrs": _SPLINE_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "data": data,
        "steps": steps,
    }


CASES_SPLINE = [
    _spline_case(
        "load-weighted", {"degree": 3},
        {"control_points": [[0, 0, 0], [1, 1, 0]], "knots": [0, 0, 1, 1], "weights": [1, 2]},
        [{"op": "attrs"}, {"op": "data"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _spline_case(
        "transform-scale", {},
        {"control_points": [[0, 0, 0], [1, 1, 0]]},
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _leader_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.leader import acdb_leader

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "dimstyle", "has_arrowhead",
        "path_type", "annotation_type", "hookline_direction", "has_hookline",
        "text_height", "text_width", "block_color", "annotation_handle",
        "normal_vector", "horizontal_direction", "leader_offset_block_ref",
        "leader_offset_annotation_placement",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    leader_attrs = [
        "dimstyle", "has_arrowhead", "path_type", "annotation_type",
        "hookline_direction", "has_hookline", "text_height", "text_width",
        "block_color", "annotation_handle", "normal_vector",
        "horizontal_direction", "leader_offset_block_ref",
        "leader_offset_annotation_placement",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_leader)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.leader import acdb_leader_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_leader_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, leader_attrs


_LEADER_SCHEMA, _LEADER_MAPPING, _LEADER_ENTITY_ATTRS, _LEADER_ATTRS = _leader_schema()


def _leader_case(id, dxfattribs, vertices, steps):
    return {
        "id": id,
        "ty": "leader",
        "dxftype": "LEADER",
        "schema": _LEADER_SCHEMA,
        "mapping": {str(k): v for k, v in _LEADER_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _LEADER_ENTITY_ATTRS},
            {"marker": "AcDbLeader", "attrs": _LEADER_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "vertices": vertices,
        "steps": steps,
    }


CASES_LEADER = [
    _leader_case(
        "load-vertices", {},
        [[0, 0, 0], [1, 1, 0]],
        [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _leader_case(
        "transform-scale", {},
        [[0, 0, 0], [1, 1, 0]],
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _hatch_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.hatch import acdb_hatch

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "elevation", "extrusion",
        "pattern_name", "solid_fill", "associative", "hatch_style",
        "pattern_type", "pattern_angle", "pattern_scale", "pattern_double",
        "n_seed_points",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    hatch_attrs = [
        "elevation", "extrusion", "pattern_name", "solid_fill", "associative",
        "hatch_style", "pattern_type",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_hatch)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.hatch import acdb_hatch_group_code
    merged = {}
    for m in (acdb_entity_group_codes, acdb_hatch_group_code):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, hatch_attrs


_HATCH_SCHEMA, _HATCH_MAPPING, _HATCH_ENTITY_ATTRS, _HATCH_ATTRS = _hatch_schema()


def _hatch_case(id, dxfattribs, paths, seeds, steps):
    return {
        "id": id,
        "ty": "hatch",
        "dxftype": "HATCH",
        "schema": _HATCH_SCHEMA,
        "mapping": {str(k): v for k, v in _HATCH_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _HATCH_ENTITY_ATTRS},
            {"marker": "AcDbHatch", "attrs": _HATCH_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "paths": paths,
        "seeds": seeds,
        "steps": steps,
    }


CASES_HATCH = [
    _hatch_case(
        "load-polyline", {},
        [{"kind": "polyline", "flags": 1, "closed": True,
          "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]}],
        None,
        [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _hatch_case(
        "transform-scale", {},
        [{"kind": "polyline", "flags": 1, "closed": True,
          "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]}],
        None,
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _mpolygon_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.mpolygon import acdb_mpolygon

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "version", "elevation",
        "extrusion", "pattern_name", "solid_fill", "pattern_type",
        "offset_vector", "degenerated_loops",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    mpolygon_attrs = [
        "version", "elevation", "extrusion", "pattern_name", "solid_fill",
        "pattern_type", "offset_vector", "degenerated_loops",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_mpolygon)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.mpolygon import acdb_mpolygon_group_code
    merged = {}
    for m in (acdb_entity_group_codes, acdb_mpolygon_group_code):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, mpolygon_attrs


_MPOLYGON_SCHEMA, _MPOLYGON_MAPPING, _MPOLYGON_ENTITY_ATTRS, _MPOLYGON_ATTRS = _mpolygon_schema()


def _mpolygon_case(id, dxfattribs, paths, steps):
    return {
        "id": id,
        "ty": "mpolygon",
        "dxftype": "MPOLYGON",
        "schema": _MPOLYGON_SCHEMA,
        "mapping": {str(k): v for k, v in _MPOLYGON_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _MPOLYGON_ENTITY_ATTRS},
            {"marker": "AcDbMPolygon", "attrs": _MPOLYGON_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "paths": paths,
        "steps": steps,
    }


CASES_MPOLYGON = [
    _mpolygon_case(
        "load-polyline", {"pattern_name": "SOLID", "solid_fill": 1},
        [{"kind": "polyline", "flags": 1, "closed": True,
          "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]}],
        [{"op": "attrs"}, {"op": "paths"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _mpolygon_case(
        "transform-scale", {"pattern_name": "SOLID", "solid_fill": 1},
        [{"kind": "polyline", "flags": 1, "closed": True,
          "vertices": [[0, 0], [4, 0], [4, 3], [0, 3]]}],
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _dimension_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.dimension import acdb_dimension, acdb_dimension_dummy

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "version", "geometry", "dimstyle",
        "defpoint", "text_midpoint", "insert", "dimtype", "attachment_point",
        "line_spacing_style", "line_spacing_factor", "actual_measurement",
        "unknown1", "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
        "text_rotation", "horizontal_direction", "extrusion", "defpoint2",
        "defpoint3", "angle",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    dim_attrs = [
        "version", "geometry", "dimstyle", "defpoint", "text_midpoint",
        "insert", "dimtype", "attachment_point", "line_spacing_style",
        "line_spacing_factor", "actual_measurement", "unknown1",
        "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
        "text_rotation", "horizontal_direction", "extrusion",
    ]
    aligned_attrs = ["defpoint2", "defpoint3", "angle"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_dimension, acdb_dimension_dummy)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "fix_integer_bool": "int_bool",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.dimension import acdb_dimension_group_codes, acdb_dimension_dummy_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_dimension_group_codes, acdb_dimension_dummy_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, dim_attrs, aligned_attrs


_DIM_SCHEMA, _DIM_MAPPING, _DIM_ENTITY_ATTRS, _DIM_ATTRS, _DIM_ALIGNED_ATTRS = _dimension_schema()


def _dimension_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "dimension",
        "dxftype": "DIMENSION",
        "schema": _DIM_SCHEMA,
        "mapping": {str(k): v for k, v in _DIM_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _DIM_ENTITY_ATTRS},
            {"marker": "AcDbDimension", "attrs": _DIM_ATTRS},
            {"marker": "AcDbAlignedDimension", "attrs": _DIM_ALIGNED_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_DIMENSION = [
    _dimension_case(
        "load-aligned",
        {"geometry": "*D1", "dimtype": 1, "defpoint2": [0, 5, 0], "defpoint3": [10, 5, 0]},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _dimension_case(
        "transform-scale",
        {"geometry": "*D2", "dimtype": 0, "defpoint": [1, 1, 0], "defpoint2": [0, 5, 0]},
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _polyline_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.polyline import acdb_polyline, acdb_vertex

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "elevation", "flags",
        "default_start_width", "default_end_width", "m_count", "n_count",
        "m_smooth_density", "n_smooth_density", "smooth_type", "thickness",
        "extrusion",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    polyline_attrs = [
        "elevation", "flags", "default_start_width", "default_end_width",
        "m_count", "n_count", "m_smooth_density", "n_smooth_density",
        "smooth_type", "thickness", "extrusion",
    ]
    vertex_attrs = ["location", "start_width", "end_width", "bulge", "flags", "tangent"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_polyline)
    vdefs = DXFAttributes(base_class, acdb_entity, acdb_vertex)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    vschema = {}
    for name in (entity_attrs + vertex_attrs):
        if name in entity_attrs:
            dxfattrib = DXFAttributes(base_class, acdb_entity).get(name)
        else:
            dxfattrib = vdefs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        vschema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.polyline import acdb_polyline_group_codes, acdb_vertex_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_polyline_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    vmerged = {}
    for m in (acdb_entity_group_codes, acdb_vertex_group_codes):
        for code, name in m.items():
            vmerged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, polyline_attrs, vschema, dict(vmerged), vertex_attrs


_POLY_SCHEMA, _POLY_MAPPING, _POLY_ENTITY_ATTRS, _POLY_ATTRS, _POLY_VSCHEMA, _POLY_VMAPPING, _POLY_VATTRS = _polyline_schema()


def _polyline_case(id, dxfattribs, vertices, steps):
    return {
        "id": id,
        "ty": "polyline",
        "dxftype": "POLYLINE",
        "schema": _POLY_SCHEMA,
        "vertex_schema": _POLY_VSCHEMA,
        "mapping": {str(k): v for k, v in _POLY_MAPPING.items()},
        "vertex_mapping": {str(k): v for k, v in _POLY_VMAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _POLY_ENTITY_ATTRS},
            {"marker": "AcDb2dPolyline", "attrs": _POLY_ATTRS},
        ],
        "vertex_subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _POLY_ENTITY_ATTRS},
            {"marker": "AcDbVertex", "attrs": _POLY_VATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "vertices": vertices,
        "steps": steps,
    }


CASES_POLYLINE = [
    _polyline_case(
        "load-2d", {"flags": 1}, [[0, 0, 0, 0.1, 0.2, 0.5], [4, 0, 0]],
        [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _polyline_case(
        "transform-scale", {"flags": 8}, [[1, 2, 3], [4, 5, 6]],
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _tolerance_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.tolerance import acdb_tolerance

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "dimstyle", "insert", "content",
        "extrusion", "x_axis_vector",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    fcf_attrs = ["dimstyle", "insert", "content", "extrusion", "x_axis_vector"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_tolerance)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.tolerance import acdb_tolerance_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_tolerance_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, fcf_attrs


_TOL_SCHEMA, _TOL_MAPPING, _TOL_ENTITY_ATTRS, _TOL_ATTRS = _tolerance_schema()


def _tolerance_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "tolerance",
        "dxftype": "TOLERANCE",
        "schema": _TOL_SCHEMA,
        "mapping": {str(k): v for k, v in _TOL_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _TOL_ENTITY_ATTRS},
            {"marker": "AcDbFcf", "attrs": _TOL_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_TOLERANCE = [
    _tolerance_case(
        "load-defaults", {"content": "hello"},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _tolerance_case(
        "transform-rotate", {"insert": [1, 0, 0]},
        [{"op": "transform", "matrix": [0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]}],
    ),
]


def _mline_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.mline import acdb_mline

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "style_name", "style_handle",
        "scale_factor", "justification", "flags", "style_element_count",
        "extrusion",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    mline_attrs = [
        "style_name", "style_handle", "scale_factor", "justification",
        "flags", "style_element_count", "extrusion",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_mline)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.mline import acdb_mline_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_mline_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, mline_attrs


_MLINE_SCHEMA, _MLINE_MAPPING, _MLINE_ENTITY_ATTRS, _MLINE_ATTRS = _mline_schema()


def _mline_case(id, dxfattribs, vertices, steps):
    return {
        "id": id,
        "ty": "mline",
        "dxftype": "MLINE",
        "schema": _MLINE_SCHEMA,
        "mapping": {str(k): v for k, v in _MLINE_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _MLINE_ENTITY_ATTRS},
            {"marker": "AcDbMline", "attrs": _MLINE_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "vertices": vertices,
        "steps": steps,
    }


CASES_MLINE = [
    _mline_case(
        "load-vertices",
        {},
        [{"location": [0, 0, 0], "line_direction": [1, 0, 0], "miter_direction": [0, 1, 0],
          "line_params": [[0.5, 0.0]], "fill_params": [[]]},
         {"location": [4, 0, 0], "line_direction": [1, 0, 0], "miter_direction": [0, 1, 0],
          "line_params": [[0.5, 0.0]], "fill_params": [[]]}],
        [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _helix_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.spline import acdb_spline
    from ezdxf.entities.helix import acdb_helix

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "flags", "degree",
        "knot_tolerance", "control_point_tolerance", "fit_tolerance",
        "start_tangent", "end_tangent", "extrusion",
        "major_release_number", "maintenance_release_number", "axis_base_point",
        "start_point", "axis_vector", "radius", "turns", "turn_height",
        "handedness", "constrain",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    spline_attrs = [
        "flags", "degree", "knot_tolerance", "control_point_tolerance",
        "fit_tolerance", "start_tangent", "end_tangent", "extrusion",
    ]
    helix_attrs = [
        "major_release_number", "maintenance_release_number", "axis_base_point",
        "start_point", "axis_vector", "radius", "turns", "turn_height",
        "handedness", "constrain",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_spline, acdb_helix)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.spline import acdb_spline_group_codes
    from ezdxf.entities.helix import acdb_helix_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_spline_group_codes, acdb_helix_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, spline_attrs, helix_attrs


_HELIX_SCHEMA, _HELIX_MAPPING, _HELIX_ENTITY_ATTRS, _HELIX_SPLINE_ATTRS, _HELIX_ATTRS = _helix_schema()


def _helix_case(id, dxfattribs, data, steps):
    return {
        "id": id,
        "ty": "helix",
        "dxftype": "HELIX",
        "schema": _HELIX_SCHEMA,
        "mapping": {str(k): v for k, v in _HELIX_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _HELIX_ENTITY_ATTRS},
            {"marker": "AcDbSpline", "attrs": _HELIX_SPLINE_ATTRS},
            {"marker": "AcDbHelix", "attrs": _HELIX_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "data": data,
        "steps": steps,
    }


CASES_HELIX = [
    _helix_case(
        "load-axis", {"radius": 2.0},
        {"control_points": [[2, 0, 0], [0, 2, 4]], "knots": [0, 0, 1, 1]},
        [{"op": "attrs"}, {"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
]


def _light_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.light import acdb_light

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "version", "name", "type",
        "status", "plot_glyph", "intensity", "location", "target",
        "attenuation_type", "use_attenuation_limits", "attenuation_start_limits",
        "attenuation_end_limits", "hotspot_angle", "falloff_angle",
        "cast_shadows", "shadow_type", "shadow_map_size", "shadow_map_softness",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    light_attrs = [
        "version", "name", "type", "status", "plot_glyph", "intensity",
        "location", "target", "attenuation_type", "use_attenuation_limits",
        "attenuation_start_limits", "attenuation_end_limits", "hotspot_angle",
        "falloff_angle", "cast_shadows", "shadow_type", "shadow_map_size",
        "shadow_map_softness",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_light)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.light import acdb_light_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_light_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, light_attrs


_LIGHT_SCHEMA, _LIGHT_MAPPING, _LIGHT_ENTITY_ATTRS, _LIGHT_ATTRS = _light_schema()


def _light_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "light",
        "dxftype": "LIGHT",
        "schema": _LIGHT_SCHEMA,
        "mapping": {str(k): v for k, v in _LIGHT_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _LIGHT_ENTITY_ATTRS},
            {"marker": "AcDbLight", "attrs": _LIGHT_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_LIGHT = [
    _light_case(
        "load-spot", {"name": "Spot1", "type": 3, "location": [1, 2, 3]},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
    ),
]


def _sun_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.sun import acdb_sun

    names = [
        "handle", "owner", "version", "status", "color", "true_color",
        "intensity", "shadows", "julian_day", "time",
        "daylight_savings_time", "shadow_type", "shadow_map_size",
        "shadow_softness",
    ]
    sun_attrs = [
        "version", "status", "color", "true_color", "intensity",
        "shadows", "julian_day", "time", "daylight_savings_time",
        "shadow_type", "shadow_map_size", "shadow_softness",
    ]
    defs = DXFAttributes(base_class, acdb_sun)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.sun import acdb_sun_group_codes
    merged = {}
    for m in (acdb_sun_group_codes,):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), sun_attrs


_SUN_SCHEMA, _SUN_MAPPING, _SUN_ATTRS = _sun_schema()


def _sun_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "sun",
        "dxftype": "SUN",
        "schema": _SUN_SCHEMA,
        "mapping": {str(k): v for k, v in _SUN_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSun", "attrs": _SUN_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_SUN = [
    _sun_case(
        "new-defaults", {},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
    ),
    _sun_case(
        "below-gate", {},
        [{"op": "export", "writer_version": "AC1015"}],
    ),
]


def _tables_schema(module, record, names, record_attrs):
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.layer import acdb_symbol_table_record

    defs = DXFAttributes(base_class, acdb_symbol_table_record, record)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for m in (module,):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), record_attrs


def _tables_case(ty, dxftype, marker, schema, mapping, attrs, extra, steps):
    case = {
        "id": f"{ty}-new",
        "ty": ty,
        "dxftype": dxftype,
        "schema": schema,
        "mapping": {str(k): v for k, v in mapping.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSymbolTableRecord", "attrs": []},
            {"marker": marker, "attrs": attrs},
        ],
        "text": None,
        "steps": steps,
    }
    case.update(extra)
    return case


def _layer_tables_cases():
    from ezdxf.entities.layer import (
        Layer,
        acdb_layer_table_record,
        acdb_layer_table_record_group_codes,
    )

    names = [
        "handle", "owner", "name", "flags", "color", "true_color",
        "linetype", "plot", "lineweight", "plotstyle_handle",
        "material_handle", "unknown1",
    ]
    attrs = [
        "name", "flags", "color", "true_color", "linetype", "plot",
        "lineweight", "plotstyle_handle", "material_handle", "unknown1",
    ]
    schema, mapping, _ = _tables_schema(
        acdb_layer_table_record_group_codes, acdb_layer_table_record,
        names, attrs,
    )
    return [
        _tables_case(
            "layer", "LAYER", "AcDbLayerTableRecord", schema, mapping, attrs,
            {"default_attribs": dict(Layer.DEFAULT_ATTRIBS),
             "dxfattribs": {"name": "Walls", "color": 3}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _ltype_tables_cases():
    from ezdxf.entities.ltype import acdb_linetype, acdb_linetype_group_codes

    names = ["handle", "owner", "name", "description", "flags"]
    attrs = ["name", "flags", "description"]
    schema, mapping, _ = _tables_schema(
        acdb_linetype_group_codes, acdb_linetype, names, attrs,
    )
    return [
        _tables_case(
            "ltype", "LTYPE", "AcDbLinetypeTableRecord", schema, mapping, attrs,
            {"dxfattribs": {"name": "DASHED", "description": "Dashed"},
             "pattern": {"length": 0.75, "elements": [0.5, -0.25]}},
            [{"op": "attrs"}, {"op": "pattern"},
             {"op": "export", "writer_version": "AC1015"}],
        ),
    ]


def _style_tables_cases():
    from ezdxf.entities.textstyle import acdb_style, acdb_style_group_codes

    names = [
        "handle", "owner", "name", "flags", "height", "width",
        "oblique", "generation_flags", "last_height", "font", "bigfont",
    ]
    attrs = [
        "name", "flags", "height", "width", "oblique",
        "generation_flags", "last_height", "font", "bigfont",
    ]
    schema, mapping, _ = _tables_schema(
        acdb_style_group_codes, acdb_style, names, attrs,
    )
    return [
        _tables_case(
            "textstyle", "STYLE", "AcDbTextStyleTableRecord", schema, mapping,
            attrs,
            {"dxfattribs": {"name": "Test", "font": "arial.ttf"}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _freeze_tables_default(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    return value


def _blockrecord_tables_cases():
    from ezdxf.entities.blockrecord import (
        acdb_blockrec,
        acdb_blockrec_group_codes,
    )

    names = [
        "handle", "owner", "name", "layout", "explode", "scale", "units",
    ]
    # Oracle export order: name, layout, units, explode, scale.
    attrs = ["name", "layout", "units", "explode", "scale"]
    schema, mapping, _ = _tables_schema(
        acdb_blockrec_group_codes, acdb_blockrec, names, attrs,
    )
    schema["units"]["validator"] = "intrange:0:25"
    return [
        _tables_case(
            "blockrecord", "BLOCK_RECORD", "AcDbBlockTableRecord",
            schema, mapping, attrs,
            {"dxfattribs": {"name": "MyBlock", "units": 4}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _ucs_tables_cases():
    from ezdxf.entities.ucs import acdb_ucs, acdb_ucs_group_codes

    names = ["handle", "owner", "name", "flags", "origin", "xaxis", "yaxis"]
    attrs = ["name", "flags", "origin", "xaxis", "yaxis"]
    schema, mapping, _ = _tables_schema(
        acdb_ucs_group_codes, acdb_ucs, names, attrs,
    )
    for key in ("origin", "xaxis", "yaxis"):
        schema[key]["default"] = _freeze_tables_default(schema[key]["default"])
    return [
        _tables_case(
            "ucs", "UCS", "AcDbUCSTableRecord", schema, mapping, attrs,
            {"dxfattribs": {"name": "Test", "origin": [1, 2, 3]}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _view_tables_cases():
    from ezdxf.entities.view import acdb_view, acdb_view_group_codes

    names = [
        "handle", "owner", "name", "flags", "height", "width", "center",
        "direction", "target", "focal_length", "front_clipping",
        "back_clipping", "view_twist", "view_mode", "render_mode", "ucs",
        "ucs_origin", "ucs_xaxis", "ucs_yaxis", "ucs_ortho_type",
        "elevation", "ucs_handle", "base_ucs_handle", "camera_plottable",
        "background_handle", "live_selection_handle", "visual_style_handle",
        "sun_handle",
    ]
    attrs = [n for n in names if n not in ("handle", "owner")]
    schema, mapping, _ = _tables_schema(
        acdb_view_group_codes, acdb_view, names, attrs,
    )
    schema["render_mode"]["validator"] = "intrange:0:7"
    schema["ucs_ortho_type"]["validator"] = "intrange:0:7"
    schema["ucs_ortho_type"]["fixer"] = "zero"
    for key in ("center", "direction", "target"):
        schema[key]["default"] = _freeze_tables_default(schema[key]["default"])
    return [
        _tables_case(
            "view", "VIEW", "AcDbViewTableRecord", schema, mapping, attrs,
            {"dxfattribs": {"name": "Test", "height": 10.0}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _dict_objects_cases():
    from ezdxf.entities.dictionary import acdb_dictionary, acdb_dictionary_group_codes
    from ezdxf.entities.dxfentity import DXFAttributes, base_class

    names = ["handle", "owner", "hard_owned", "cloning"]
    defs = DXFAttributes(base_class, acdb_dictionary)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else validator.__name__
        if validator_name == "_validator" and name == "cloning":
            validator_name = "intrange:0:6"
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for code, name in acdb_dictionary_group_codes.items():
        merged.setdefault(code, name)
    return [
        {
            "id": "dictionary-new",
            "ty": "dictionary",
            "dxftype": "DICTIONARY",
            "marker": "AcDbDictionary",
            "schema": schema,
            "mapping": {str(k): v for k, v in merged.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbDictionary", "attrs": ["hard_owned", "cloning"]},
            ],
            "text": None,
            "dxfattribs": {"hard_owned": 1},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
        },
    ]


def _appid_tables_cases():
    from ezdxf.entities.appid import acdb_appid, acdb_appid_group_codes

    names = ["handle", "owner", "name", "flags"]
    attrs = ["name", "flags"]
    schema, mapping, _ = _tables_schema(
        acdb_appid_group_codes, acdb_appid, names, attrs,
    )
    return [
        _tables_case(
            "appid", "APPID", "AcDbRegAppTableRecord", schema, mapping,
            attrs,
            {"dxfattribs": {"name": "TestApp"}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
        ),
    ]


def _geodata_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.geodata import acdb_geo_data, acdb_geo_data_group_codes

    names = [
        "handle", "owner", "version", "block_record_handle",
        "coordinate_type", "design_point", "reference_point",
        "horizontal_unit_scale", "horizontal_units", "vertical_unit_scale",
        "vertical_units", "up_direction", "north_direction",
        "scale_estimation_method", "user_scale_factor",
        "sea_level_correction", "sea_level_elevation",
        "coordinate_projection_radius", "geo_rss_tag",
        "observation_from_tag", "observation_to_tag",
        "observation_coverage_tag",
    ]
    attrs = [n for n in names if n not in ("handle", "owner")]
    defs = DXFAttributes(base_class, acdb_geo_data)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else validator.__name__
        if validator_name == "_validator":
            validator_name = {
                "coordinate_type": "intrange:0:4",
                "scale_estimation_method": "intrange:0:5",
            }.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for code, name in acdb_geo_data_group_codes.items():
        merged.setdefault(code, name)
    return [
        {
            "id": "geodata-new",
            "ty": "geodata",
            "dxftype": "GEODATA",
            "marker": "AcDbGeoData",
            "schema": schema,
            "mapping": {str(k): v for k, v in merged.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbGeoData", "attrs": attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "meshdata": {
                "csd": "COORD_SYS",
                "source": [[1, 2], [4, 5]],
                "target": [[1, 2], [4, 5]],
                "faces": [],
            },
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1024"}],
        },
    ]


def _acad_table_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes

    # AcadTableBlockContent is a DXFTagStorage graphic: subclasses 2+
    # ride through as opaque verbatim triples; only base + AcDbEntity
    # load into the namespace. Fresh entities export the head alone.
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    names = ["handle", "owner"] + entity_attrs
    defs = DXFAttributes(base_class, acdb_entity)
    schema = {}
    for name in names:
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
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for code, name in acdb_entity_group_codes.items():
        merged.setdefault(code, name)
    return [
        {
            "id": "acad-table-new",
            "ty": "acad_table",
            "dxftype": "ACAD_TABLE",
            "schema": schema,
            "mapping": {str(k): v for k, v in merged.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _xrecord_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfobj import (
        acdb_sort_ents_table,
        acdb_sort_ents_table_group_codes,
        acdb_xrecord,
    )
    from ezdxf.lldxf.attributes import group_code_mapping

    acdb_xrecord_group_codes = group_code_mapping(acdb_xrecord)

    def schema_for(defs, names, remap=None):
        defs = DXFAttributes(base_class, defs)
        schema = {}
        for name in names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            if validator_name == "_validator":
                validator_name = (remap or {}).get(name, validator_name)
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    xr_names = ["handle", "owner", "cloning"]
    se_names = ["handle", "owner", "block_record_handle"]
    return [
        {
            "id": "xrecord-new",
            "ty": "xrecord",
            "dxftype": "XRECORD",
            "schema": schema_for(acdb_xrecord, xr_names, {"cloning": "intrange:0:6"}),
            "mapping": {str(k): v for k, v in acdb_xrecord_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbXrecord", "attrs": ["cloning"]},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "sortents-new",
            "ty": "sortents",
            "dxftype": "SORTENTSTABLE",
            "schema": schema_for(acdb_sort_ents_table, se_names),
            "mapping": {
                str(k): v for k, v in acdb_sort_ents_table_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbSortentsTable", "attrs": ["block_record_handle"]},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _idbuffer_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dictionary import acdb_dict_var, acdb_dict_var_group_codes
    from ezdxf.entities.dxfgroups import acdb_group, acdb_group_group_codes

    def schema_for(mod_defs, names):
        defs = DXFAttributes(base_class, mod_defs)
        schema = {}
        for name in names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    dv_names = ["handle", "owner", "schema", "value"]
    g_names = ["handle", "owner", "description", "unnamed", "selectable"]
    return [
        {
            "id": "idbuffer-new",
            "ty": "idbuffer",
            "dxftype": "IDBUFFER",
            "schema": {},
            "mapping": {},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbIdBuffer", "attrs": []},
            ],
            "text": (
                "0\nIDBUFFER\n5\n0\n330\n0\n100\nAcDbIdBuffer\n"
                "330\nAA\n330\nBB\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "dictvar-new",
            "ty": "dictvar",
            "dxftype": "DICTIONARYVAR",
            "schema": schema_for(acdb_dict_var, dv_names),
            "mapping": {str(k): v for k, v in acdb_dict_var_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "DictionaryVariables", "attrs": ["schema", "value"]},
            ],
            "text": None,
            "dxfattribs": {"value": "SORTENTS"},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "group-new",
            "ty": "group",
            "dxftype": "GROUP",
            "schema": schema_for(acdb_group, g_names),
            "mapping": {str(k): v for k, v in acdb_group_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {
                    "marker": "AcDbGroup",
                    "attrs": ["description", "unnamed", "selectable"],
                },
            ],
            "text": (
                "0\nGROUP\n5\n0\n330\n0\n100\nAcDbGroup\n300\nG1\n70\n0\n"
                "71\n1\n340\nAA\n340\nBB\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _field_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.image import acdb_raster_variables, acdb_raster_variables_group_codes

    defs = DXFAttributes(base_class, acdb_raster_variables)
    names = ["handle", "owner", "class_version", "frame", "quality", "units"]
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
        if validator_name == "_validator":
            validator_name = {"units": "intrange:0:9"}.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return [
        {
            # FIELD is unregistered: generic DXFTagStorage verbatim.
            "id": "field-new",
            "ty": "field",
            "dxftype": "FIELD",
            "schema": {},
            "mapping": {},
            "subclasses": [{"marker": None, "attrs": []}],
            "text": (
                "0\nFIELD\n5\n0\n330\n0\n100\nAcDbField\n1\nAcObj\n"
                "2\n%<Test>% \n90\n0\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "rastervars-new",
            "ty": "rastervars",
            "dxftype": "RASTERVARIABLES",
            "schema": schema,
            "mapping": {
                str(k): v for k, v in acdb_raster_variables_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {
                    "marker": "AcDbRasterVariables",
                    "attrs": ["class_version", "frame", "quality", "units"],
                },
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _visualstyle_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.visualstyle import (
        acdb_visualstyle,
        acdb_visualstyle_group_codes,
    )

    attrs = [
        "description", "style_type", "face_lighting_model",
        "face_lighting_quality", "face_color_mode", "face_modifiers",
        "face_opacity_level", "face_specular_level", "color1", "color2",
        "face_style_mono_color", "edge_style_model", "edge_style",
        "edge_intersection_color", "edge_obscured_color",
        "edge_obscured_linetype", "edge_intersection_linetype",
        "edge_crease_angle", "edge_modifiers", "edge_color",
        "edge_opacity_level", "edge_width", "edge_overhang", "edge_jitter",
        "edge_silhouette_color", "edge_silhouette_width", "edge_halo_gap",
        "edge_isoline_count", "edge_hide_precision", "edge_style_apply",
        "style_display_settings", "brightness", "shadow_type", "unknown1",
        "internal_use_only_flag",
    ]
    remap = {
        "style_type": "intrange:0:28",
        "face_lighting_model": "intrange:0:4",
        "face_lighting_quality": "intrange:0:4",
        "face_color_mode": "intrange:0:6",
        "face_modifiers": "intrange:0:1",
        "edge_style_model": "intrange:0:3",
    }
    defs = DXFAttributes(base_class, acdb_visualstyle)
    schema = {}
    for name in ["handle", "owner"] + attrs:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
        if validator_name == "_validator":
            validator_name = remap.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return [
        {
            "id": "visualstyle-new",
            "ty": "visualstyle",
            "dxftype": "VISUALSTYLE",
            "schema": schema,
            "mapping": {
                str(k): v for k, v in acdb_visualstyle_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbVisualStyle", "attrs": attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _mstyle_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.mleader import (
        acdb_mleader_style,
        acdb_mleader_style_group_codes,
    )
    from ezdxf.entities.mline import acdb_mline_style, acdb_mline_style_group_codes

    mls_attrs = [
        "unknown1", "content_type", "draw_mleader_order_type",
        "draw_leader_order_type", "max_leader_segments_points",
        "first_segment_angle_constraint", "second_segment_angle_constraint",
        "leader_type", "leader_line_color", "leader_linetype_handle",
        "leader_lineweight", "has_landing", "landing_gap_size", "has_dogleg",
        "dogleg_length", "name", "arrow_head_handle", "arrow_head_size",
        "default_text_content", "text_style_handle",
        "text_left_attachment_type", "text_angle_type", "text_alignment_type",
        "text_right_attachment_type", "text_color", "char_height",
        "has_text_frame", "text_align_always_left", "align_space",
        "has_block_scaling", "block_record_handle", "block_color",
        "block_scale_x", "block_scale_y", "block_scale_z",
        "has_block_rotation", "block_rotation", "block_connection_type",
        "scale", "overwrite_property_value", "is_annotative",
        "break_gap_size", "text_attachment_direction",
        "text_bottom_attachment_type", "text_top_attachment_type",
        "unknown2",
    ]
    ms_attrs = [
        "name", "flags", "description", "fill_color", "start_angle",
        "end_angle",
    ]

    def schema_for(mod_defs, names):
        defs = DXFAttributes(base_class, mod_defs)
        schema = {}
        for name in names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    return [
        {
            "id": "mleaderstyle-new",
            "ty": "mleaderstyle",
            "dxftype": "MLEADERSTYLE",
            "schema": schema_for(acdb_mleader_style, ["handle", "owner"] + mls_attrs),
            "mapping": {
                str(k): v for k, v in acdb_mleader_style_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbMLeaderStyle", "attrs": mls_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "mlinestyle-new",
            "ty": "mlinestyle",
            "dxftype": "MLINESTYLE",
            "schema": schema_for(acdb_mline_style, ["handle", "owner"] + ms_attrs),
            "mapping": {
                str(k): v for k, v in acdb_mline_style_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbMlineStyle", "attrs": ms_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _filter_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.idbuffer import acdb_id_set, acdb_id_set_group_codes

    defs = DXFAttributes(base_class, acdb_id_set)
    schema = {}
    for name in ["handle", "owner", "flags"]:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return [
        {
            # FIELDLIST loads handles from subclass 1 (no 330s there):
            # always empty, export writes no handles.
            "id": "fieldlist-new",
            "ty": "fieldlist",
            "dxftype": "FIELDLIST",
            "schema": schema,
            "mapping": {str(k): v for k, v in acdb_id_set_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbIdSet", "attrs": ["flags"]},
                {"marker": "AcDbFieldList", "attrs": []},
            ],
            "text": (
                "0\nFIELDLIST\n5\n0\n330\n0\n100\nAcDbIdSet\n90\n0\n"
                "100\nAcDbFieldList\n330\nAA\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "layerfilter-new",
            "ty": "layerfilter",
            "dxftype": "LAYER_FILTER",
            "schema": {},
            "mapping": {},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbFilter", "attrs": []},
                {"marker": "AcDbLayerFilter", "attrs": []},
            ],
            "text": (
                "0\nLAYER_FILTER\n5\n0\n330\n0\n100\nAcDbFilter\n"
                "100\nAcDbLayerFilter\n330\nAA\n330\nBB\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _imagedef_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.image import (
        acdb_image_def,
        acdb_image_def_group_codes,
    )
    from ezdxf.entities.underlay import (
        acdb_underlay_def,
        acdb_underlay_def_group_codes,
    )

    def schema_for(mod_defs, names, remap=None):
        defs = DXFAttributes(base_class, mod_defs)
        schema = {}
        for name in ["handle", "owner"] + names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            if validator_name == "_validator":
                validator_name = (remap or {}).get(name, validator_name)
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    img_attrs = [
        "class_version", "filename", "image_size", "pixel_size",
        "loaded", "resolution_units",
    ]
    return [
        {
            "id": "imagedef-new",
            "ty": "imagedef",
            "dxftype": "IMAGEDEF",
            "schema": schema_for(
                acdb_image_def, img_attrs,
                {"resolution_units": "resunits:0:2:5"},
            ),
            "mapping": {str(k): v for k, v in acdb_image_def_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbRasterImageDef", "attrs": img_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "pdfdefinition-new",
            "ty": "underlaydef",
            "dxftype": "PDFDEFINITION",
            "schema": schema_for(acdb_underlay_def, ["filename", "name"]),
            "mapping": {
                str(k): v for k, v in acdb_underlay_def_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbUnderlayDefinition", "attrs": ["filename", "name"]},
            ],
            "text": None,
            "dxfattribs": {"filename": "x.pdf", "name": "Model"},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _miscobj_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.image import (
        acdb_wipeout_variables,
        acdb_wipeout_variables_group_codes,
    )
    from ezdxf.entities.layout import (
        acdb_plot_settings,
        acdb_plot_settings_group_codes,
    )
    from ezdxf.entities.solid import (
        acdb_entity,
        acdb_entity_group_codes,
        acdb_face,
        merged_face_group_codes,
    )

    def schema_for(mod_defs, names, remap=None, fixmap=None):
        defs = DXFAttributes(base_class, *mod_defs)
        schema = {}
        for name in ["handle", "owner"] + names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {
                "_return_default": "default",
                "fix_lineweight": "lineweight",
            }.get(fixer_kind, fixer_kind)
            if fixer_kind == "_fixer" and fixmap:
                fixer_kind = fixmap.get(name, fixer_kind)
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            if validator_name == "_validator":
                validator_name = (remap or {}).get(name, validator_name)
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    face_attrs = ["vtx0", "vtx1", "vtx2", "vtx3", "invisible_edges"]
    ps_attrs = [
        "page_setup_name", "plot_configuration_file", "paper_size",
        "plot_view_name", "left_margin", "bottom_margin", "right_margin",
        "top_margin", "paper_width", "paper_height", "plot_origin_x_offset",
        "plot_origin_y_offset", "plot_window_x1", "plot_window_y1",
        "plot_window_x2", "plot_window_y2", "scale_numerator",
        "scale_denominator", "plot_layout_flags", "plot_paper_units",
        "plot_rotation", "plot_type", "current_style_sheet",
        "standard_scale_type", "shade_plot_mode",
        "shade_plot_resolution_level", "shade_plot_custom_dpi", "unit_factor",
        "paper_image_origin_x", "paper_image_origin_y",
    ]
    ps_remap = {
        "plot_paper_units": "intrange:0:3",
        "plot_rotation": "intrange:0:4",
        "plot_type": "intrange:0:6",
        "standard_scale_type": "intrange:0:33",
        "shade_plot_mode": "intrange:0:4",
        "shade_plot_resolution_level": "intrange:0:6",
        "shade_plot_custom_dpi": "intrange:100:32768",
    }
    entity_codes = {str(k): v for k, v in acdb_entity_group_codes.items()}
    face_codes = {str(k): v for k, v in merged_face_group_codes.items()}
    face_codes.update(entity_codes)
    return [
        {
            "id": "face3d-new",
            "ty": "face3d",
            "dxftype": "3DFACE",
            "schema": schema_for([acdb_entity, acdb_face], entity_attrs + face_attrs),
            "mapping": face_codes,
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
                {"marker": "AcDbFace", "attrs": face_attrs},
            ],
            "text": None,
            "dxfattribs": {"vtx0": [1, 2, 3]},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            # frame=2 is fixed back to default 0 by the int-bool fixer.
            "id": "wipeoutvars-new",
            "ty": "wipeoutvars",
            "dxftype": "WIPEOUTVARIABLES",
            "schema": schema_for([acdb_wipeout_variables], ["frame"]),
            "mapping": {
                str(k): v for k, v in acdb_wipeout_variables_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbWipeoutVariables", "attrs": ["frame"]},
            ],
            "text": None,
            "dxfattribs": {"frame": 2},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            # No payload: fresh OLE2FRAME carries no AcDbOle2Frame tags.
            "id": "ole2frame-new",
            "ty": "ole2frame",
            "dxftype": "OLE2FRAME",
            "schema": schema_for([acdb_entity], entity_attrs),
            "mapping": entity_codes,
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
            ],
            "text": None,
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "plotsettings-new",
            "ty": "plotsettings",
            "dxftype": "PLOTSETTINGS",
            "schema": schema_for(
                [acdb_plot_settings],
                ps_attrs + ["shade_plot_handle"],
                remap=ps_remap,
                fixmap={"shade_plot_custom_dpi": "fitint:100:32768"},
            ),
            "mapping": {
                str(k): v for k, v in acdb_plot_settings_group_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbPlotSettings", "attrs": ps_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _acis_objects_cases():
    from ezdxf.entities import acis
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.solid import acdb_entity, acdb_entity_group_codes
    from ezdxf.lldxf.attributes import group_code_mapping
    from ezdxf.tools import crypt

    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    modeler_attrs = ["version", "flags", "uid"]

    def schema_for(mod_defs, names):
        defs = DXFAttributes(base_class, acdb_entity, *mod_defs)
        schema = {}
        for name in ["handle", "owner"] + entity_attrs + names:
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
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    wire = list(crypt.encode(["body $1", "An A-test"]))
    sat_tags = "".join(f"1\n{line}\n" for line in wire)

    def mapping_for(*mods):
        codes = dict(acdb_entity_group_codes)
        for mod in mods:
            for code, name in group_code_mapping(mod).items():
                codes.setdefault(code, name)
        return {str(k): v for k, v in codes.items()}

    mat40 = "".join(f"40\n{float(i)}\n" for i in range(16))
    return [
        {
            "id": "body-new",
            "ty": "acis",
            "dxftype": "BODY",
            "schema": schema_for([acis.acdb_modeler_geometry], modeler_attrs),
            "mapping": mapping_for(acis.acdb_modeler_geometry),
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
                {"marker": "AcDbModelerGeometry", "attrs": modeler_attrs},
            ],
            "text": (
                "0\nBODY\n5\n0\n330\n0\n100\nAcDbEntity\n8\n0\n"
                "100\nAcDbModelerGeometry\n70\n7\n" + sat_tags
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "extruded-new",
            "ty": "acis",
            "dxftype": "EXTRUDEDSURFACE",
            "schema": schema_for(
                [acis.acdb_modeler_geometry, acis.acdb_surface,
                 acis.acdb_extruded_surface],
                modeler_attrs + ["u_count", "v_count"] + [
                    "class_id", "sweep_vector", "draft_angle",
                    "draft_start_distance", "draft_end_distance",
                    "twist_angle", "scale_factor", "align_angle", "solid",
                    "sweep_alignment_flags", "unknown1", "align_start",
                    "bank", "base_point_set",
                    "sweep_entity_transform_computed",
                    "path_entity_transform_computed",
                    "reference_vector_for_controlling_twist",
                ],
            ),
            "mapping": mapping_for(
                acis.acdb_modeler_geometry, acis.acdb_surface,
                acis.acdb_extruded_surface,
            ),
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
                {"marker": "AcDbModelerGeometry", "attrs": modeler_attrs},
                {"marker": "AcDbSurface", "attrs": ["u_count", "v_count"]},
                {"marker": "AcDbExtrudedSurface", "attrs": [
                    "class_id", "sweep_vector", "draft_angle",
                    "draft_start_distance", "draft_end_distance",
                    "twist_angle", "scale_factor", "align_angle", "solid",
                    "sweep_alignment_flags", "unknown1", "align_start",
                    "bank", "base_point_set",
                    "sweep_entity_transform_computed",
                    "path_entity_transform_computed",
                    "reference_vector_for_controlling_twist",
                ]},
            ],
            "text": (
                "0\nEXTRUDEDSURFACE\n5\n0\n330\n0\n100\nAcDbEntity\n8\n0\n"
                "100\nAcDbModelerGeometry\n70\n7\n" + sat_tags
                + "100\nAcDbSurface\n71\n3\n72\n4\n"
                "100\nAcDbExtrudedSurface\n" + mat40
                + "42\n0.5\n70\n5\n71\n6\n290\n1\n"
                + "".join(f"46\n{100 + i}\n" for i in range(16))
                + "".join(f"47\n{200 + i}\n" for i in range(16))
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _tabledim_objects_cases():
    from ezdxf.entities.dimension import (
        acdb_arc_dimension,
        acdb_arc_dimension_group_codes,
        acdb_dimension,
        acdb_dimension_group_codes,
    )
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.solid import acdb_entity, acdb_entity_group_codes

    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    dim_attrs = [
        "version", "geometry", "dimstyle", "defpoint", "text_midpoint",
        "insert", "dimtype", "attachment_point", "line_spacing_style",
        "line_spacing_factor", "actual_measurement", "unknown1",
        "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
        "text_rotation", "horizontal_direction", "extrusion",
    ]
    arc_attrs = [
        "defpoint2", "defpoint3", "defpoint4", "start_angle", "end_angle",
        "is_partial", "has_leader", "leader_point1", "leader_point2",
    ]
    remap = {
        "attachment_point": "valign:0:10",
        "line_spacing_style": "linespace2:1:3",
        "line_spacing_factor": "floatrange:0.25:4.0",
    }

    def schema_for(mod_defs, names):
        defs = DXFAttributes(base_class, *mod_defs)
        schema = {}
        for name in ["handle", "owner"] + names:
            dxfattrib = defs.get(name)
            assert dxfattrib is not None, name
            fixer = dxfattrib.fixer
            fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
            fixer_kind = {
                "_return_default": "default",
                "fix_lineweight": "lineweight",
                "fix_integer_bool": "int_bool",
            }.get(fixer_kind, fixer_kind)
            if fixer_kind == "_fixer":
                fixer_kind = "floatrange:0.25:4.0"
            validator = dxfattrib.validator
            validator_name = (
                None if validator is None else getattr(validator, "__name__", None)
            )
            if validator_name == "_validator":
                validator_name = remap.get(name, validator_name)
            schema[name] = {
                "code": dxfattrib.code,
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    arc_codes = {str(k): v for k, v in acdb_entity_group_codes.items()}
    for mod in (acdb_dimension, acdb_arc_dimension):
        from ezdxf.lldxf.attributes import group_code_mapping

        for code, name in group_code_mapping(mod).items():
            arc_codes.setdefault(str(code), name)
    from ezdxf.entities.table import acdb_symbol_table

    table_schema = schema_for([acdb_symbol_table], ["count"])
    return [
        {
            # name is not a DXFAttr: manual code-2 entry like the
            # parity test builds.
            "id": "tablehead-new",
            "ty": "tablehead",
            "dxftype": "TABLE",
            "schema": {
                **table_schema,
                "name": {
                    "code": 2, "default": None, "optional": False,
                    "xtype": None, "validator": None, "fixer": None,
                    "dxfversion": "AC1009",
                },
            },
            "mapping": {"2": "name", "70": "count"},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbSymbolTable", "attrs": ["count"]},
            ],
            "text": "0\nTABLE\n2\nVPORT\n5\n0\n330\n0\n100\nAcDbSymbolTable\n70\n5\n",
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "arcdim-new",
            "ty": "arcdim",
            "dxftype": "ARC_DIMENSION",
            "schema": schema_for(
                [acdb_entity, acdb_dimension, acdb_arc_dimension],
                entity_attrs + dim_attrs + arc_attrs,
            ),
            "mapping": arc_codes,
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": entity_attrs},
                {"marker": "AcDbDimension", "attrs": dim_attrs},
                {"marker": "AcDbArcDimension", "attrs": arc_attrs},
            ],
            "text": (
                "0\nARC_DIMENSION\n5\n0\n330\n0\n100\nAcDbEntity\n8\n0\n"
                "100\nAcDbDimension\n1\nt\n70\n32\n"
                "100\nAcDbArcDimension\n40\n10.0\n41\n90.0\n70\n1\n71\n0\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _blockseq_objects_cases():
    from ezdxf.entities.block import (
        acdb_block_begin,
        acdb_block_begin_group_codes,
    )
    from ezdxf.entities.block import acdb_entity as block_acdb_entity
    from ezdxf.entities.block import (
        acdb_entity_group_codes as block_entity_codes,
    )
    from ezdxf.entities.dxfentity import DXFAttributes, base_class

    def schema_for(mod_defs, names):
        defs = DXFAttributes(base_class, *mod_defs)
        schema = {}
        for name in ["handle", "owner"] + names:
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
                "default": _freeze_tables_default(dxfattrib.default),
                "optional": bool(dxfattrib.optional),
                "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
                "validator": validator_name,
                "fixer": fixer_kind,
                "dxfversion": dxfattrib.dxfversion,
            }
        return schema

    block_attrs = ["name", "description", "flags", "base_point", "xref_path"]
    block_codes = {str(k): v for k, v in acdb_block_begin_group_codes.items()}
    for k, v in block_entity_codes.items():
        block_codes.setdefault(str(k), v)
    return [
        {
            "id": "block-new",
            "ty": "block",
            "dxftype": "BLOCK",
            "schema": schema_for(
                [block_acdb_entity, acdb_block_begin],
                ["layer", "paperspace"] + block_attrs,
            ),
            "mapping": block_codes,
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": ["layer", "paperspace"]},
                {"marker": "AcDbBlockBegin", "attrs": block_attrs},
            ],
            "text": (
                "0\nBLOCK\n5\n0\n330\n0\n8\n0\n2\nMyBlk\n70\n4\n"
                "10\n1.0\n20\n2.0\n30\n3.0\n3\nMyBlk\n1\nP\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "endblk-new",
            "ty": "endblk",
            "dxftype": "ENDBLK",
            "schema": schema_for([block_acdb_entity], ["layer", "paperspace"]),
            "mapping": {
                str(k): v for k, v in block_entity_codes.items()
            },
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": ["layer", "paperspace"]},
                {"marker": "AcDbBlockEnd", "attrs": []},
            ],
            "text": "0\nENDBLK\n5\n0\n330\n0\n8\nWalls\n",
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _struct_objects_cases():
    from ezdxf.entities.dxfclass import class_def, class_def_group_codes
    from ezdxf.entities.dxfentity import DXFAttributes

    defs = DXFAttributes(class_def)
    schema = {}
    for name in [
        "name", "cpp_class_name", "app_name", "flags", "instance_count",
        "was_a_proxy", "is_an_entity",
    ]:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None,
            "fixer": None,
            "dxfversion": dxfattrib.dxfversion,
        }
    return [
        {
            "id": "class-new",
            "ty": "dxfclass",
            "dxftype": "CLASS",
            "schema": schema,
            "mapping": {str(k): v for k, v in class_def_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": [
                    "name", "cpp_class_name", "app_name", "flags",
                    "instance_count", "was_a_proxy", "is_an_entity",
                ]},
            ],
            "text": (
                "0\nCLASS\n1\nAcDbMLeader\n2\nAcMLeader\n3\nMLeader\n"
                "90\n1153\n91\n0\n280\n0\n281\n0\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
        {
            "id": "vba-new",
            "ty": "vbaproject",
            "dxftype": "VBA_PROJECT",
            "schema": {},
            "mapping": {},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbVbaProject", "attrs": []},
            ],
            "text": (
                "0\nVBA_PROJECT\n5\n0\n330\n0\n100\nAcDbVbaProject\n"
                "90\n3\n310\nAABBCC\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _tablestyle_objects_cases():
    # TABLESTYLE has no registered oracle class: generic DXFTagStorage
    # keeps every subclass as opaque verbatim triples. Empty schema
    # and mapping; only the object head loads into the namespace.
    return [
        {
            "id": "tablestyle-new",
            "ty": "tablestyle",
            "dxftype": "TABLESTYLE",
            "schema": {},
            "mapping": {},
            "subclasses": [{"marker": None, "attrs": []}],
            "text": (
                "0\nTABLESTYLE\n5\n0\n330\n0\n100\nAcDbTableStyle\n"
                "280\n0\n3\nStandard\n7\n0\n7\n0\n40\n0.06\n41\n0.06\n"
                "280\n0\n281\n0\n"
            ),
            "dxfattribs": None,
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _layout_objects_cases():
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.layout import (
        acdb_layout,
        acdb_layout_group_codes,
        acdb_plot_settings,
        acdb_plot_settings_group_codes,
    )

    # Full DXFLayout namespace in oracle export order (shade_plot_handle
    # loads but is never exported). limmin/limmax are 2D points.
    plot_attrs = [
        "page_setup_name", "plot_configuration_file", "paper_size",
        "plot_view_name", "left_margin", "bottom_margin", "right_margin",
        "top_margin", "paper_width", "paper_height", "plot_origin_x_offset",
        "plot_origin_y_offset", "plot_window_x1", "plot_window_y1",
        "plot_window_x2", "plot_window_y2", "scale_numerator",
        "scale_denominator", "plot_layout_flags", "plot_paper_units",
        "plot_rotation", "plot_type", "current_style_sheet",
        "standard_scale_type", "shade_plot_mode",
        "shade_plot_resolution_level", "shade_plot_custom_dpi", "unit_factor",
        "paper_image_origin_x", "paper_image_origin_y",
    ]
    layout_attrs = [
        "name", "layout_flags", "taborder", "limmin", "limmax",
        "insert_base", "extmin", "extmax", "elevation", "ucs_origin",
        "ucs_xaxis", "ucs_yaxis", "ucs_type",
    ]
    names = ["handle", "owner"] + plot_attrs + layout_attrs + ["shade_plot_handle"]
    remap = {
        "plot_paper_units": "intrange:0:3",
        "plot_rotation": "intrange:0:4",
        "plot_type": "intrange:0:6",
        "standard_scale_type": "intrange:0:33",
        "shade_plot_mode": "intrange:0:4",
        "shade_plot_resolution_level": "intrange:0:6",
        "shade_plot_custom_dpi": "intrange:100:32768",
        "ucs_type": "intrange:0:7",
    }
    defs = DXFAttributes(base_class, acdb_plot_settings, acdb_layout)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fit_shade_plot_custom_dpi": "fitint:100:32768",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {
                "shade_plot_custom_dpi": "fitint:100:32768",
            }.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
        if validator_name == "_validator":
            validator_name = remap.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze_tables_default(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for m in (acdb_plot_settings_group_codes, acdb_layout_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return [
        {
            "id": "layout-new",
            "ty": "layout",
            "dxftype": "LAYOUT",
            "marker": "AcDbLayout",
            "schema": schema,
            "mapping": {str(k): v for k, v in merged.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbPlotSettings", "attrs": plot_attrs},
                {"marker": "AcDbLayout", "attrs": layout_attrs},
            ],
            "text": None,
            "dxfattribs": {},
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


def _vport_tables_cases():
    from ezdxf.entities.vport import acdb_vport, acdb_vport_group_codes

    names = [
        "handle", "owner", "name", "flags", "lower_left", "upper_right",
        "center", "snap_base", "snap_spacing", "grid_spacing", "direction",
        "target", "height", "aspect_ratio", "focal_length",
        "front_clipping", "back_clipping", "snap_rotation", "view_twist",
        "view_mode", "circle_sides", "fast_zoom", "ucs_icon", "snap_on",
        "grid_on", "snap_style", "snap_isopair", "plot_style_sheet",
        "render_mode", "ucs_vp", "ucs_origin", "ucs_xaxis", "ucs_yaxis",
        "ucs_handle", "base_ucs_handle", "ucs_ortho_type", "elevation",
        "unknown1", "shade_plot_setting", "major_grid_lines",
        "background_handle", "shade_plot_handle", "visual_style_handle",
        "default_lighting_on", "default_lighting_type", "brightness",
        "contrast", "ambient_color_aci", "ambient_true_color",
        "ambient_color_name", "sun_handle",
    ]
    # Oracle export order: sun_handle loads but is never exported.
    attrs = [name for name in names if name not in ("handle", "owner", "sun_handle")]
    schema, mapping, _ = _tables_schema(
        acdb_vport_group_codes, acdb_vport, names, attrs,
    )
    schema["render_mode"]["validator"] = "intrange:0:7"
    schema["ucs_ortho_type"]["validator"] = "intrange:0:7"
    for key in (
        "lower_left", "upper_right", "center", "snap_base",
        "snap_spacing", "grid_spacing", "direction", "target",
    ):
        schema[key]["default"] = _freeze_tables_default(schema[key]["default"])
    return [
        _tables_case(
            "vport", "VPORT", "AcDbViewportTableRecord", schema, mapping,
            attrs,
            {"dxfattribs": {"name": "Test"}},
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _dimstyle_tables_cases():
    from ezdxf.entities.dimstyle import (
        EXPORT_MAP_R2000,
        EXPORT_MAP_R2007,
        EXPORT_MAP_R12,
        acdb_dimstyle,
        acdb_dimstyle_group_codes,
    )

    names = ["handle", "owner"] + list(
        dict.fromkeys(list(EXPORT_MAP_R2007) + list(EXPORT_MAP_R2000) + list(EXPORT_MAP_R12))
    )
    attrs = list(EXPORT_MAP_R2007)
    schema, mapping, _ = _tables_schema(
        acdb_dimstyle_group_codes, acdb_dimstyle, names, attrs,
    )
    # Closure validator for dimaunit (is_in_integer_range(0, 4)).
    if schema.get("dimaunit", {}).get("validator") == "_validator":
        schema["dimaunit"]["validator"] = "intrange:0:4"
    return [
        _tables_case(
            "dimstyle", "DIMSTYLE", "AcDbDimStyleTableRecord", schema, mapping,
            attrs,
            {
                "dxfattribs": {"name": "Test", "dimscale": 2.0},
                "export_maps": {
                    "AC1009": list(EXPORT_MAP_R12),
                    "AC1015": list(EXPORT_MAP_R2000),
                    "AC1021": list(EXPORT_MAP_R2007),
                },
            },
            [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        ),
    ]


def _material_objects_cases():
    from ezdxf.entities.material import (
        Material,
        acdb_material,
        acdb_material_group_codes,
    )

    defs_schema = {}
    for name, dxfattrib in acdb_material.attribs.items():
        defs_schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None,
            "fixer": None,
            "dxfversion": dxfattrib.dxfversion,
        }
    merged = {}
    for code, name in acdb_material_group_codes.items():
        merged.setdefault(code, name)
    layout = []
    for _part in [
        ["name", "description", "ambient_color_method", "ambient_color_factor",
         "ambient_color_value", "diffuse_color_method", "diffuse_color_factor",
         "diffuse_color_value", "diffuse_map_blend_factor", "diffuse_map_source",
         "diffuse_map_file_name", "diffuse_map_projection_method",
         "diffuse_map_tiling_method", "diffuse_map_auto_transform_method"],
        "@diffuse_mapper_matrix",
        ["specular_gloss_factor", "specular_color_method", "specular_color_factor",
         "specular_color_value", "specular_map_blend_factor", "specular_map_source",
         "specular_map_file_name", "specular_map_projection_method",
         "specular_map_tiling_method", "specular_map_auto_transform_method"],
        "@specular_mapper_matrix",
        ["reflection_map_blend_factor", "reflection_map_source",
         "reflection_map_file_name", "reflection_map_projection_method",
         "reflection_map_tiling_method", "reflection_map_auto_transform_method"],
        "@reflexion_mapper_matrix",
        ["opacity", "opacity_map_blend_factor", "opacity_map_source",
         "opacity_map_file_name", "opacity_map_projection_method",
         "opacity_map_tiling_method", "opacity_map_auto_transform_method"],
        "@opacity_mapper_matrix",
        ["bump_map_blend_factor", "bump_map_source", "bump_map_file_name",
         "bump_map_projection_method", "bump_map_tiling_method",
         "bump_map_auto_transform_method"],
        "@bump_mapper_matrix",
        ["refraction_index", "refraction_map_blend_factor", "refraction_map_source",
         "refraction_map_file_name", "refraction_map_projection_method",
         "refraction_map_tiling_method", "refraction_map_auto_transform_method"],
        "@refraction_mapper_matrix",
        ["normal_map_method", "normal_map_strength", "normal_map_blend_factor",
         "normal_map_source", "normal_map_file_name",
         "normal_map_projection_method", "normal_map_tiling_method",
         "normal_map_auto_transform_method"],
        "@normal_mapper_matrix",
        ["color_bleed_scale", "indirect_dump_scale", "reflectance_scale",
         "transmittance_scale", "two_sided_material", "luminance",
         "luminance_mode", "materials_anonymous", "global_illumination_mode",
         "final_gather_mode", "gen_proc_name", "gen_proc_val_bool",
         "gen_proc_val_int", "gen_proc_val_real", "gen_proc_val_text",
         "gen_proc_table_end", "gen_proc_val_color_index", "gen_proc_val_color_rgb",
         "gen_proc_val_color_name", "map_utile", "translucence",
         "self_illumination", "reflectivity", "illumination_model",
         "channel_flags"],
    ]:
        if isinstance(_part, str):
            layout.append(_part)
        else:
            layout.extend(_part)
    slots = [
        ("diffuse_mapper_matrix", 43), ("specular_mapper_matrix", 47),
        ("reflexion_mapper_matrix", 49), ("opacity_mapper_matrix", 142),
        ("bump_mapper_matrix", 144), ("refraction_mapper_matrix", 147),
        ("normal_mapper_matrix", 43),
    ]
    return [
        {
            "id": "material-new",
            "ty": "material",
            "dxftype": "MATERIAL",
            "marker": "AcDbMaterial",
            "schema": defs_schema,
            "mapping": {str(k): v for k, v in merged.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbMaterial", "attrs": layout},
            ],
            "text": None,
            "default_attribs": dict(Material.DEFAULT_ATTRIBS),
            "dxfattribs": {"name": "Test"},
            "matrices": None,
            "matrix_slots": [
                {"attr": attr, "code": code} for attr, code in slots
            ],
            "steps": [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
        },
    ]


CASES_TABLES = (
    _layer_tables_cases() + _ltype_tables_cases() + _style_tables_cases()
    + _blockrecord_tables_cases() + _ucs_tables_cases()
    + _vport_tables_cases() + _dimstyle_tables_cases()
    + _view_tables_cases() + _dict_objects_cases()
    + _material_objects_cases() + _appid_tables_cases()
    + _geodata_objects_cases() + _layout_objects_cases()
    + _acad_table_objects_cases() + _tablestyle_objects_cases()
    + _xrecord_objects_cases() + _idbuffer_objects_cases()
    + _field_objects_cases() + _visualstyle_objects_cases()
    + _mstyle_objects_cases() + _filter_objects_cases()
    + _imagedef_objects_cases() + _miscobj_objects_cases()
    + _acis_objects_cases() + _tabledim_objects_cases()
    + _blockseq_objects_cases() + _struct_objects_cases()
)


def _image_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.image import acdb_image

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "class_version", "insert",
        "u_pixel", "v_pixel", "image_size", "image_def_handle", "flags",
        "clipping", "brightness", "contrast", "fade",
        "image_def_reactor_handle", "clipping_boundary_type", "clip_mode",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    image_attrs = [
        "class_version", "insert", "u_pixel", "v_pixel", "image_size",
        "image_def_handle", "flags", "clipping", "brightness", "contrast",
        "fade", "image_def_reactor_handle", "clipping_boundary_type",
        "clip_mode",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_image)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.image import acdb_image_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_image_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, image_attrs


_IMAGE_SCHEMA, _IMAGE_MAPPING, _IMAGE_ENTITY_ATTRS, _IMAGE_ATTRS = _image_schema()


def _image_case(id, dxfattribs, boundary, steps):
    return {
        "id": id,
        "ty": "image",
        "dxftype": "IMAGE",
        "schema": _IMAGE_SCHEMA,
        "mapping": {str(k): v for k, v in _IMAGE_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _IMAGE_ENTITY_ATTRS},
            {"marker": "AcDbRasterImage", "attrs": _IMAGE_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "boundary": boundary,
        "steps": steps,
    }


CASES_IMAGE = [
    _image_case(
        "load-placement",
        {"insert": [1, 2, 0], "u_pixel": [0.5, 0, 0], "v_pixel": [0, 0.5, 0],
         "image_size": [640, 480]},
        [[-0.5, -0.5], [639.5, 479.5]],
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _wipeout_case(id, dxfattribs, boundary, steps):
    case = _image_case(id, dxfattribs, boundary, steps)
    case["ty"] = "wipeout"
    case["dxftype"] = "WIPEOUT"
    case["marker"] = "AcDbWipeout"
    case["subclasses"] = [
        {"marker": None, "attrs": []},
        {"marker": "AcDbEntity", "attrs": _IMAGE_ENTITY_ATTRS},
        {"marker": "AcDbWipeout", "attrs": _IMAGE_ATTRS},
    ]
    return case


CASES_WIPEOUT = [
    _wipeout_case(
        "load-placement",
        {"insert": [1, 2, 0], "u_pixel": [4, 0, 0], "v_pixel": [0, 3, 0],
         "image_size": [4, 3]},
        [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _underlay_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.underlay import acdb_underlay

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "underlay_def_handle", "insert",
        "scale_x", "scale_y", "scale_z", "rotation", "extrusion", "flags",
        "contrast", "fade",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    underlay_attrs = [
        "underlay_def_handle", "insert", "scale_x", "scale_y", "scale_z",
        "rotation", "extrusion", "flags", "contrast", "fade",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_underlay)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": (
                [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
                if hasattr(dxfattrib.default, "x")
                else dxfattrib.default
            ),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.underlay import acdb_underlay_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_underlay_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, underlay_attrs


_UNDERLAY_SCHEMA, _UNDERLAY_MAPPING, _UNDERLAY_ENTITY_ATTRS, _UNDERLAY_ATTRS = _underlay_schema()


def _underlay_case(id, dxfattribs, boundary, steps):
    return {
        "id": id,
        "ty": "underlay",
        "dxftype": "PDFUNDERLAY",
        "marker": "AcDbUnderlayReference",
        "schema": _UNDERLAY_SCHEMA,
        "mapping": {str(k): v for k, v in _UNDERLAY_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _UNDERLAY_ENTITY_ATTRS},
            {"marker": "AcDbUnderlayReference", "attrs": _UNDERLAY_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "boundary": boundary,
        "steps": steps,
    }


CASES_UNDERLAY = [
    _underlay_case(
        "load-placement",
        {"insert": [1, 2, 0], "scale_x": 1, "scale_y": 2, "rotation": 30},
        [[0, 0, 0], [10, 0, 0]],
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _mesh_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.mesh import acdb_mesh

    names = [
        "handle", "owner", "layer", "color", "linetype", "paperspace",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "version", "blend_crease",
        "subdivision_levels",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    mesh_attrs = ["version", "blend_crease", "subdivision_levels"]
    defs = DXFAttributes(base_class, acdb_entity, acdb_mesh)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.mesh import acdb_mesh_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_mesh_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, mesh_attrs


_MESH_SCHEMA, _MESH_MAPPING, _MESH_ENTITY_ATTRS, _MESH_ATTRS = _mesh_schema()


def _mesh_case(id, dxfattribs, meshdata, steps):
    return {
        "id": id,
        "ty": "mesh",
        "dxftype": "MESH",
        "marker": "AcDbSubDMesh",
        "schema": _MESH_SCHEMA,
        "mapping": {str(k): v for k, v in _MESH_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _MESH_ENTITY_ATTRS},
            {"marker": "AcDbSubDMesh", "attrs": _MESH_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "meshdata": meshdata,
        "steps": steps,
    }


CASES_MESH = [
    _mesh_case(
        "load-quad",
        {},
        {
            "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
            "faces": [[0, 1, 2, 3]],
            "edges": [[0, 1], [1, 2], [2, 3], [3, 0]],
            "creases": [0, 0, 0, 0],
        },
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _viewport_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.viewport import acdb_viewport

    names = [
        "handle", "owner", "paperspace", "layer", "color", "linetype",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "center", "width", "height",
        "status", "id", "view_center_point", "snap_base_point",
        "snap_spacing", "grid_spacing", "view_direction_vector",
        "view_target_point", "perspective_lens_length",
        "front_clip_plane_z_value", "back_clip_plane_z_value",
        "view_height", "snap_angle", "view_twist_angle", "circle_zoom",
        "flags", "clipping_boundary_handle", "plot_style_name",
        "render_mode", "ucs_per_viewport", "ucs_icon", "ucs_origin",
        "ucs_x_axis", "ucs_y_axis", "ucs_handle", "base_ucs_handle",
        "ucs_ortho_type", "elevation", "shade_plot_mode",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    viewport_attrs = [
        "center", "width", "height", "status", "id", "view_center_point",
        "snap_base_point", "snap_spacing", "grid_spacing",
        "view_direction_vector", "view_target_point",
        "perspective_lens_length", "front_clip_plane_z_value",
        "back_clip_plane_z_value", "view_height", "snap_angle",
        "view_twist_angle", "circle_zoom", "flags",
        "clipping_boundary_handle", "plot_style_name", "render_mode",
        "ucs_per_viewport", "ucs_icon", "ucs_origin", "ucs_x_axis",
        "ucs_y_axis", "ucs_handle", "base_ucs_handle", "ucs_ortho_type",
        "elevation", "shade_plot_mode",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_viewport)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        default = dxfattrib.default
        if hasattr(default, "x"):
            default = [default.x, default.y] + ([default.z] if hasattr(default, "z") else [])
        schema[name] = {
            "code": dxfattrib.code,
            "default": default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.viewport import acdb_viewport_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_viewport_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, viewport_attrs


_VIEWPORT_SCHEMA, _VIEWPORT_MAPPING, _VIEWPORT_ENTITY_ATTRS, _VIEWPORT_ATTRS = _viewport_schema()


def _viewport_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "viewport",
        "dxftype": "VIEWPORT",
        "marker": "AcDbViewport",
        "schema": _VIEWPORT_SCHEMA,
        "mapping": {str(k): v for k, v in _VIEWPORT_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _VIEWPORT_ENTITY_ATTRS},
            {"marker": "AcDbViewport", "attrs": _VIEWPORT_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_VIEWPORT = [
    _viewport_case(
        "load-defaults",
        {"width": 100.0, "height": 50.0},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
]


def _multileader_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.mleader import acdb_mleader

    names = [
        "handle", "owner", "paperspace", "layer", "color", "linetype",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle", "version", "style_handle",
        "property_override_flags", "leader_type", "leader_line_color",
        "leader_linetype_handle", "leader_lineweight", "has_landing",
        "has_dogleg", "dogleg_length", "arrow_head_handle", "arrow_head_size",
        "content_type", "text_style_handle", "text_left_attachment_type",
        "text_right_attachment_type", "text_angle_type", "text_alignment_type",
        "text_color", "has_text_frame", "block_record_handle", "block_color",
        "block_scale_vector", "block_rotation", "block_connection_type",
        "is_annotative", "is_text_direction_negative", "text_IPE_align",
        "text_attachment_point", "scale", "text_attachment_direction",
        "text_bottom_attachment_type", "text_top_attachment_type",
        "leader_extend_to_text",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    mleader_attrs = [
        "version", "style_handle", "property_override_flags", "leader_type",
        "leader_line_color", "leader_linetype_handle", "leader_lineweight",
        "has_landing", "has_dogleg", "dogleg_length", "arrow_head_handle",
        "arrow_head_size", "content_type", "text_style_handle",
        "text_left_attachment_type", "text_right_attachment_type",
        "text_angle_type", "text_alignment_type", "text_color",
        "has_text_frame", "block_record_handle", "block_color",
        "block_scale_vector", "block_rotation", "block_connection_type",
        "is_annotative", "is_text_direction_negative", "text_IPE_align",
        "text_attachment_point", "scale", "text_attachment_direction",
        "text_bottom_attachment_type", "text_top_attachment_type",
        "leader_extend_to_text",
    ]
    defs = DXFAttributes(base_class, acdb_entity, acdb_mleader)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        default = dxfattrib.default
        if hasattr(default, "x"):
            default = [default.x, default.y] + ([default.z] if hasattr(default, "z") else [])
        schema[name] = {
            "code": dxfattrib.code,
            "default": default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.entities.mleader import acdb_mleader_group_codes
    merged = {}
    for m in (acdb_entity_group_codes, acdb_mleader_group_codes):
        for code, name in m.items():
            merged.setdefault(code, name)
    return schema, dict(merged), entity_attrs, mleader_attrs


_MULTILEADER_SCHEMA, _MULTILEADER_MAPPING, _MULTILEADER_ENTITY_ATTRS, _MULTILEADER_ATTRS = _multileader_schema()


def _multileader_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "multileader",
        "dxftype": "MULTILEADER",
        "marker": "AcDbMLeader",
        "schema": _MULTILEADER_SCHEMA,
        "mapping": {str(k): v for k, v in _MULTILEADER_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _MULTILEADER_ENTITY_ATTRS},
            {"marker": "AcDbMLeader", "attrs": _MULTILEADER_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_MULTILEADER = [
    _multileader_case(
        "load-defaults",
        {
            "version": 2, "style_handle": "AB", "property_override_flags": 3,
            "leader_type": 1, "leader_line_color": 256,
            "leader_linetype_handle": "CD", "leader_lineweight": -2,
            "has_landing": 1, "has_dogleg": 1, "dogleg_length": 8.0,
            "arrow_head_size": 4.0, "content_type": 2,
            "text_style_handle": "EF", "text_left_attachment_type": 1,
            "text_right_attachment_type": 1, "text_angle_type": 1,
            "text_alignment_type": 2, "text_color": 256, "has_text_frame": 0,
            "block_color": 256, "block_scale_vector": [1.0, 1.0, 1.0],
            "block_rotation": 0.0, "block_connection_type": 0,
            "is_annotative": 0, "is_text_direction_negative": 0,
            "text_IPE_align": 0, "text_attachment_point": 1, "scale": 1.0,
        },
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1021"}],
    ),
]


def _acad_proxy_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity

    names = [
        "handle", "owner", "paperspace", "layer", "color", "linetype",
        "material_handle", "lineweight", "ltscale", "invisible", "true_color",
        "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
        "shadow_mode", "visualstyle_handle",
    ]
    entity_attrs = [
        "paperspace", "layer", "linetype", "material_handle", "color",
        "lineweight", "ltscale", "invisible", "true_color", "color_name",
        "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
        "visualstyle_handle",
    ]
    defs = DXFAttributes(base_class, acdb_entity)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        default = dxfattrib.default
        if hasattr(default, "x"):
            default = [default.x, default.y] + ([default.z] if hasattr(default, "z") else [])
        schema[name] = {
            "code": dxfattrib.code,
            "default": default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if validator is None else validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    return schema, dict(acdb_entity_group_codes), entity_attrs


_ACAD_PROXY_SCHEMA, _ACAD_PROXY_MAPPING, _ACAD_PROXY_ENTITY_ATTRS = _acad_proxy_schema()


def _acad_proxy_case(id, dxfattribs, steps):
    return {
        "id": id,
        "ty": "acad_proxy",
        "dxftype": "ACAD_PROXY_ENTITY",
        "marker": "AcDbProxyEntity",
        "schema": _ACAD_PROXY_SCHEMA,
        "mapping": {str(k): v for k, v in _ACAD_PROXY_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _ACAD_PROXY_ENTITY_ATTRS},
        ],
        "text": None,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_ACAD_PROXY = [
    _acad_proxy_case(
        "load-defaults",
        {"layer": "Walls", "color": 7},
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1027"}],
    ),
]


def _solid_case(id, dxftype, text, dxfattribs, steps):
    return {
        "id": id,
        "ty": "solid",
        "dxftype": dxftype,
        "schema": _SOLID_SCHEMA,
        "mapping": {str(k): v for k, v in _SOLID_MAPPING.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": _SOLID_ENTITY_ATTRS},
            {"marker": "AcDbTrace", "attrs": _SOLID_TRACE_ATTRS},
        ],
        "text": text,
        "dxfattribs": dxfattribs,
        "steps": steps,
    }


CASES_SOLID = [
    _solid_case(
        "load-r2000", "SOLID",
        "  0\nSOLID\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbTrace\n"
        " 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n0.0\n 21\n0.0\n 31\n0.0\n"
        " 12\n0.0\n 22\n0.0\n 32\n0.0\n 13\n0.0\n 23\n0.0\n 33\n0.0\n",
        None,
        [{"op": "attrs"}, {"op": "export", "writer_version": "AC1015"}],
    ),
    _solid_case(
        "transform-scale", "SOLID", None,
        {"vtx1": [3, 3, 0], "thickness": 1.0},
        [{"op": "transform", "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}],
    ),
    _solid_case(
        "vertices-quad", "SOLID", None,
        {"vtx0": [0, 0, 0], "vtx1": [1, 0, 0], "vtx2": [0, 1, 0], "vtx3": [1, 1, 0]},
        [{"op": "vertices"}, {"op": "vertices", "close": True}],
    ),
]


CASES_LWPOLYLINE = [
    {
        "id": "load-empty",
        "ty": "lwpolyline",
        "dxftype": "LWPOLYLINE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "flags": {"code": 70, "default": 0, "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"8": "layer", "70": "flags"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer"]},
            {"marker": "AcDbPolyline", "attrs": ["flags"]},
        ],
        "text": "  0\nLWPOLYLINE\n  5\n0\n330\n0\n100\nAcDbEntity\n  8\n0\n100\nAcDbPolyline\n 90\n0\n 70\n0\n 43\n0.0\n",
        "dxfattribs": None,
        "points": None,
        "steps": [{"op": "attrs"}, {"op": "points"}],
    },
    {
        "id": "packed-points",
        "ty": "lwpolyline",
        "dxftype": "LWPOLYLINE",
        "schema": {
            "handle": {"code": 5, "default": None, "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": False, "xtype": None, "dxfversion": "AC1009"},
            "flags": {"code": 70, "default": 0, "optional": False, "xtype": None, "dxfversion": "AC1009"},
        },
        "mapping": {"8": "layer", "70": "flags"},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer"]},
            {"marker": "AcDbPolyline", "attrs": ["flags"]},
        ],
        "text": None,
        "dxfattribs": {"flags": 1},
        "points": [[1, 2, 0.1, 0.2, 0.5], [3, 4]],
        "steps": [{"op": "attrs"}, {"op": "points"}, {"op": "export", "writer_version": "AC1015"}],
    },
]


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    fixtures = root / "rust" / "fixtures"
    fixtures.mkdir(parents=True, exist_ok=True)
    (fixtures / "vec3.json").write_text(json.dumps({"cases": CASES}, indent=2) + "\n")
    (fixtures / "vec2.json").write_text(json.dumps({"cases": CASES_VEC2}, indent=2) + "\n")
    (fixtures / "mat4.json").write_text(json.dumps({"cases": CASES_MAT4}, indent=2) + "\n")
    (fixtures / "tag.json").write_text(json.dumps({"cases": CASES_TAG}, indent=2) + "\n")
    (fixtures / "text.json").write_text(json.dumps({"cases": CASES_TEXT}, indent=2) + "\n")
    (fixtures / "xtags.json").write_text(json.dumps({"cases": CASES_XTAGS}, indent=2) + "\n")
    (fixtures / "validate.json").write_text(json.dumps({"cases": CASES_VALIDATE}, indent=2) + "\n")
    (fixtures / "ns.json").write_text(json.dumps({"cases": CASES_NS}, indent=2) + "\n")
    (fixtures / "pipeline.json").write_text(json.dumps({"cases": CASES_PIPELINE}, indent=2) + "\n")
    (fixtures / "entity.json").write_text(json.dumps({"cases": CASES_ENTITY}, indent=2) + "\n")
    (fixtures / "line.json").write_text(json.dumps({"cases": CASES_LINE}, indent=2) + "\n")
    (fixtures / "point.json").write_text(json.dumps({"cases": CASES_POINT}, indent=2) + "\n")
    (fixtures / "arc.json").write_text(json.dumps({"cases": CASES_ARC}, indent=2) + "\n")
    (fixtures / "ellipse_xline_math.json").write_text(json.dumps({"cases": CASES_ELLIPSE_XLINE_MATH}, indent=2) + "\n")
    (fixtures / "ellipse.json").write_text(json.dumps({"cases": CASES_ELLIPSE}, indent=2) + "\n")
    (fixtures / "xline.json").write_text(json.dumps({"cases": CASES_XLINE}, indent=2) + "\n")
    (fixtures / "circle_math.json").write_text(json.dumps({"cases": CASES_CIRCLE_MATH}, indent=2) + "\n")
    (fixtures / "circle.json").write_text(json.dumps({"cases": CASES_CIRCLE}, indent=2) + "\n")
    (fixtures / "lwpolyline.json").write_text(json.dumps({"cases": CASES_LWPOLYLINE}, indent=2) + "\n")
    (fixtures / "text_math.json").write_text(json.dumps({"cases": CASES_TEXT_MATH}, indent=2) + "\n")
    (fixtures / "textent.json").write_text(json.dumps({"cases": CASES_TEXTENT}, indent=2) + "\n")
    (fixtures / "shape.json").write_text(json.dumps({"cases": CASES_SHAPE}, indent=2) + "\n")
    (fixtures / "solid.json").write_text(json.dumps({"cases": CASES_SOLID}, indent=2) + "\n")
    (fixtures / "insert.json").write_text(json.dumps({"cases": CASES_INSERT}, indent=2) + "\n")
    (fixtures / "attrib.json").write_text(json.dumps({"cases": CASES_ATTRIB}, indent=2) + "\n")
    (fixtures / "mtext.json").write_text(json.dumps({"cases": CASES_MTEXT}, indent=2) + "\n")
    (fixtures / "spline.json").write_text(json.dumps({"cases": CASES_SPLINE}, indent=2) + "\n")
    (fixtures / "leader.json").write_text(json.dumps({"cases": CASES_LEADER}, indent=2) + "\n")
    (fixtures / "hatch.json").write_text(json.dumps({"cases": CASES_HATCH}, indent=2) + "\n")
    (fixtures / "mpolygon.json").write_text(json.dumps({"cases": CASES_MPOLYGON}, indent=2) + "\n")
    (fixtures / "dimension.json").write_text(json.dumps({"cases": CASES_DIMENSION}, indent=2) + "\n")
    (fixtures / "polyline.json").write_text(json.dumps({"cases": CASES_POLYLINE}, indent=2) + "\n")
    (fixtures / "tolerance.json").write_text(json.dumps({"cases": CASES_TOLERANCE}, indent=2) + "\n")
    (fixtures / "mline.json").write_text(json.dumps({"cases": CASES_MLINE}, indent=2) + "\n")
    (fixtures / "helix.json").write_text(json.dumps({"cases": CASES_HELIX}, indent=2) + "\n")
    (fixtures / "light.json").write_text(json.dumps({"cases": CASES_LIGHT}, indent=2) + "\n")
    (fixtures / "sun.json").write_text(json.dumps({"cases": CASES_SUN}, indent=2) + "\n")
    (fixtures / "tables.json").write_text(json.dumps({"cases": CASES_TABLES}, indent=2) + "\n")
    (fixtures / "image.json").write_text(json.dumps({"cases": CASES_IMAGE}, indent=2) + "\n")
    (fixtures / "wipeout.json").write_text(json.dumps({"cases": CASES_WIPEOUT}, indent=2) + "\n")
    (fixtures / "underlay.json").write_text(json.dumps({"cases": CASES_UNDERLAY}, indent=2) + "\n")
    (fixtures / "mesh.json").write_text(json.dumps({"cases": CASES_MESH}, indent=2) + "\n")
    (fixtures / "viewport.json").write_text(json.dumps({"cases": CASES_VIEWPORT}, indent=2) + "\n")
    (fixtures / "multileader.json").write_text(json.dumps({"cases": CASES_MULTILEADER}, indent=2) + "\n")
    (fixtures / "acad_proxy.json").write_text(json.dumps({"cases": CASES_ACAD_PROXY}, indent=2) + "\n")
    print("wrote " + ", ".join(sorted(p.name for p in fixtures.glob("*.json"))) + " into", fixtures)


if __name__ == "__main__":
    main()
