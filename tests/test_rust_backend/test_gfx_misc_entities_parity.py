# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: remaining entity-level behaviour of test_02_dxf_graphics.

Mirrors the unported parts of:
  - test_228_mesh:   MeshData.add_face/add_vertex/add_edge_crease/optimize,
                     Mesh.edit_data/set_data, raw crease count on export
  - test_226_spline: set_open/uniform/closed(+rational), from_arc for
                     CIRCLE/ARC/ELLIPSE, tangent validation, packed setters
  - test_225_mtext:  rotation/text direction, convert rotation, set_bg_color,
                     bg_fill fixer, append, 250 char chunking, ucs()
  - test_206_text:   is_backward/is_upside_down, get_placement without
                     align_point, malformed TEXT (entity data in AcDbEntity)

Python is the oracle.

Not ported here (document level, see test_gfx_misc_doc2_parity.py):
ATTRIB/ATTDEF embedded MTEXT, add_mesh/add_leader defaults, LEADER
virtual_entities, HELIX/TOLERANCE/LIGHT new_entity defaults, WIPEOUT.
"""

from __future__ import annotations

from ezdxf.entities import Arc, Circle, Ellipse, Line, Mesh, MText, Spline, Text
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.mtext import acdb_mtext
from ezdxf.enums import TextEntityAlignment  # noqa: F401
from ezdxf.lldxf.const import (
    DXF2000,
    DXFIndexError,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags
from .test_mesh_parity import (
    ACDBMESH_ATTRS,
    ENTITY_ATTRS as MESH_ENTITY_ATTRS,
    SUBCLASS_MARKER as MESH_MARKER,
    merged_mesh_codes,
    mesh_schema,
)
from .test_mtext_parity import (
    ACDBMTEXT_ATTRS,
    ENTITY_ATTRS as MTEXT_ENTITY_ATTRS,
    MTEXT_NAMES,
    merged_mtext_codes,
    mtext_schema,
)
from .test_spline_parity import (
    ACDBSPLINE_ATTRS,
    ENTITY_ATTRS as SPLINE_ENTITY_ATTRS,
    merged_spline_codes,
    spline_schema,
)
from .test_text_entity_parity import (
    ACDBTEXT_ATTRS,
    ENTITY_ATTRS as TEXT_ENTITY_ATTRS,
    text_schema,
)
from ezdxf.entities.text import merged_text_group_codes

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "gfx_misc_runner"

CATCH = (ValueError, TypeError, AttributeError, KeyError, IndexError, DXFValueError, DXFIndexError)


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [freeze(v) for v in value]
    return value


def default_attribs(cls) -> dict:
    return {k: freeze(v) for k, v in getattr(cls, "DEFAULT_ATTRIBS", {}).items()}


def tag_export(entity, version=LATEST_DXF_VERSION):
    collector = TagCollector(dxfversion=version, optional=True)
    entity.export_dxf(collector)
    return freeze_tags(collector.tags)


def generic_step(entity, step):
    """Ops shared by all entity types."""
    op = step["op"]
    if op == "get":
        return freeze(entity.dxf.get(step["key"], None))
    if op == "set":
        setattr(entity.dxf, step["key"], step["value"])
        return freeze(entity.dxf.get(step["key"], None))
    if op == "del":
        entity.dxf.discard(step["key"])
        return entity.dxf.hasattr(step["key"])
    raise AssertionError(f"unknown op: {op}")


# --------------------------------------------------------------------- MESH

MESH_NAMES_ALL = None  # schema comes from test_mesh_parity


def mesh_state(entity) -> dict:
    return {
        "n_vertices": len(entity.vertices),
        "vertices": [[float(c) for c in v] for v in entity.vertices],
        "faces": [list(f) for f in entity.faces],
        "edges": [list(e) for e in entity.edges],
        "creases": [float(c) for c in entity.creases],
    }


def mesh_session(case) -> list:
    entity = Mesh.new(handle="ABBA", owner="0", dxfattribs=dict(case.get("dxfattribs") or {}))
    md = case.get("meshdata")
    if md is not None:
        entity.vertices = [tuple(v) for v in md.get("vertices", [])]
        entity.faces = [list(f) for f in md.get("faces", [])]
        entity.edges = [tuple(e) for e in md.get("edges", [])]
        entity.creases = list(md.get("creases", []))
    results = []
    for step in case["steps"]:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": mesh_state(entity)})
            elif op == "export":
                results.append({"ok": tag_export(entity, step.get("writer_version", LATEST_DXF_VERSION))})
            elif op == "edit":
                with entity.edit_data() as data:
                    for action in step["actions"]:
                        name = action[0]
                        if name == "add_vertex":
                            data.add_vertex(tuple(action[1]))
                        elif name == "add_face":
                            data.add_face([tuple(v) for v in action[1]])
                        elif name == "add_edge_crease":
                            data.add_edge_crease(action[1], action[2], action[3])
                        elif name == "optimize":
                            data.optimize()
                        else:
                            raise AssertionError(name)
                results.append({"ok": True})
            else:
                raise AssertionError(f"unknown op: {op}")
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


QUAD_FACES = [
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
    [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
    [[1, 1, 0], [0, 1, 0], [0, 1, 1], [1, 1, 1]],
    [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
]

MESH_CASES = [
    {
        "id": "mesh-edit-face-crease",
        "dxfattribs": {},
        "meshdata": None,
        "steps": [
            {"op": "edit", "actions": [
                ["add_face", [[0, 0, 0], [1, 0, 0], [1, 1, 0]]],
                ["add_edge_crease", 0, 1, 2.5],
            ]},
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "mesh-add-vertex-len2",
        "dxfattribs": {},
        "meshdata": None,
        "steps": [
            {"op": "edit", "actions": [["add_vertex", [1, 2, 3]], ["add_vertex", [1, 2]]]},
            {"op": "attrs"},
        ],
    },
    {
        "id": "mesh-crease-index-errors",
        "dxfattribs": {},
        "meshdata": {"vertices": [[0, 0, 0], [1, 0, 0]]},
        "steps": [
            {"op": "edit", "actions": [["add_edge_crease", 0, 3, 1.0]]},
            {"op": "edit", "actions": [["add_edge_crease", -1, 0, 1.0]]},
            {"op": "edit", "actions": [["add_edge_crease", 2, 2, 1.0]]},
            {"op": "attrs"},
        ],
    },
    {
        "id": "mesh-set-data-crease-mismatch",
        "dxfattribs": {},
        "meshdata": {
            "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]],
            "faces": [[0, 1, 2]],
            "edges": [[0, 1]],
            "creases": [],
        },
        "steps": [{"op": "edit", "actions": []}, {"op": "attrs"}],
    },
    {
        "id": "mesh-optimize-cube",
        "dxfattribs": {},
        "meshdata": None,
        "steps": [
            {"op": "edit", "actions": [["add_face", f] for f in QUAD_FACES]},
            {"op": "attrs"},
            {"op": "edit", "actions": [["optimize"]]},
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "mesh-optimize-edges-and-near-duplicates",
        "dxfattribs": {},
        "meshdata": None,
        "steps": [
            {"op": "edit", "actions": [
                ["add_vertex", [1, 1, 1]],
                ["add_vertex", [0, 0, 0]],
                ["add_vertex", [1, 1, 1.0000000000001]],
                ["add_vertex", [0, 0, 0]],
                ["add_edge_crease", 0, 2, 1.0],
                ["add_edge_crease", 1, 3, 2.0],
                ["optimize"],
            ]},
            {"op": "attrs"},
        ],
    },
    {
        "id": "mesh-export-raw-crease-count",
        "dxfattribs": {},
        "meshdata": {
            "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]],
            "faces": [[0, 1, 2]],
            "edges": [[0, 1]],
            "creases": [1, 1],
        },
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "mesh-crease-padding-and-f32",
        "dxfattribs": {"subdivision_levels": 2},
        "meshdata": {
            "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]],
            "faces": [[0, 1, 2]],
            "edges": [[0, 1], [1, 2]],
            "creases": [0.1],
        },
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
]


def mesh_payload(case) -> dict:
    return {
        "id": case["id"],
        "ty": "gmesh",
        "dxftype": "MESH",
        "schema": mesh_schema(),
        "mapping": {str(k): v for k, v in merged_mesh_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": MESH_ENTITY_ATTRS},
            {"marker": MESH_MARKER, "attrs": ACDBMESH_ATTRS},
        ],
        "default_attribs": default_attribs(Mesh),
        "dxfattribs": case["dxfattribs"],
        "meshdata": case["meshdata"],
        "steps": case["steps"],
    }


def test_rust_gfx_misc_mesh_matches_python_oracle(tmp_path):
    for case in MESH_CASES:
        assert_parity(
            [mesh_payload(case)],
            lambda c, case=case: mesh_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )


# --------------------------------------------------------------------- TEXT

MALFORMED_TEXT = """0
TEXT
5
0
6
LT_EZDXF
8
LY_EZDXF
330
0
100
AcDbEntity
10
1.0
20
2.0
30
3.0
40
1.0
1
TEXTCONTENT
50
0.0
51
0.0
7
STY_EZDXF
41
1.0
71
0
72
3
11
3.0
21
4.0
31
5.0
100
AcDbText
73
1
62
7
"""


def text_session(case) -> list:
    if case.get("text") is not None:
        entity = Text.from_text(case["text"])
    else:
        entity = Text.new(handle="ABBA", owner="0", dxfattribs=dict(case.get("dxfattribs") or {}))
    results = []
    for step in case["steps"]:
        op = step["op"]
        try:
            if op == "flags":
                results.append({"ok": {
                    "backward": entity.is_backward,
                    "upside_down": entity.is_upside_down,
                    "flag": entity.dxf.text_generation_flag,
                }})
            elif op == "set_backward":
                entity.is_backward = step["state"]
                results.append({"ok": entity.dxf.text_generation_flag})
            elif op == "set_upside_down":
                entity.is_upside_down = step["state"]
                results.append({"ok": entity.dxf.text_generation_flag})
            elif op == "get_placement":
                align, p1, p2 = entity.get_placement()
                results.append({"ok": {
                    "align": align.name,
                    "p1": freeze(p1),
                    "p2": freeze(p2) if p2 is not None else None,
                }})
            elif op == "dump":
                results.append({"ok": {
                    k: freeze(entity.dxf.get(k, None))
                    for k in ("layer", "linetype", "style", "color", "text",
                              "insert", "align_point", "halign", "valign")
                }})
            else:
                results.append({"ok": generic_step(entity, step)})
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


TEXT_CASES = [
    {
        "id": "text-backward-upside-down",
        "text": None,
        "dxfattribs": {},
        "steps": [
            {"op": "flags"},
            {"op": "set_backward", "state": True},
            {"op": "flags"},
            {"op": "set_upside_down", "state": True},
            {"op": "flags"},
            {"op": "set_backward", "state": False},
            {"op": "flags"},
            {"op": "set_upside_down", "state": False},
            {"op": "flags"},
            {"op": "set", "key": "text_generation_flag", "value": 3},
            {"op": "set", "key": "text_generation_flag", "value": 6},
            {"op": "flags"},
        ],
    },
    {
        "id": "text-get-placement-missing-align-point",
        "text": None,
        "dxfattribs": {"halign": 1, "valign": 1, "insert": (1, 2), "align_point": (3, 4)},
        "steps": [
            {"op": "get_placement"},
            {"op": "del", "key": "align_point"},
            {"op": "get_placement"},
        ],
    },
    {
        "id": "text-fit-missing-align-point",
        "text": None,
        "dxfattribs": {"halign": 5, "insert": (1, 2)},
        "steps": [{"op": "get_placement"}],
    },
    {
        "id": "text-malformed",
        "text": MALFORMED_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "dump"}],
    },
]


def text_payload(case) -> dict:
    return {
        "id": case["id"],
        "ty": "gtext",
        "dxftype": "TEXT",
        "schema": text_schema(),
        "mapping": {str(k): v for k, v in merged_text_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": TEXT_ENTITY_ATTRS},
            {"marker": "AcDbText", "attrs": ACDBTEXT_ATTRS},
            {"marker": "AcDbText", "attrs": ["valign"]},
        ],
        "default_attribs": default_attribs(Text),
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_gfx_misc_text_matches_python_oracle(tmp_path):
    for case in TEXT_CASES:
        assert_parity(
            [text_payload(case)],
            lambda c, case=case: text_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )


# --------------------------------------------------------------------- MTEXT

BG_NAMES = [
    "box_fill_scale", "bg_fill", "bg_fill_color", "bg_fill_true_color",
    "bg_fill_color_name", "bg_fill_transparency",
]
BG_ATTRS = list(BG_NAMES)


def mtext_ext_schema() -> dict:
    schema = mtext_schema()
    defs = DXFAttributes(base_class, acdb_entity, acdb_mtext)
    for name in BG_NAMES:
        a = defs.get(name)
        assert a is not None, name
        validator = a.validator
        vname = None if validator is None else getattr(validator, "__name__", None)
        if name == "bg_fill":
            vname = "bitmask:19"
        fixer = a.fixer
        fname = None if fixer is None else getattr(fixer, "__name__", None)
        if name == "bg_fill":
            fname = "bitmask:19"
        schema[name] = {
            "code": a.code,
            "default": freeze(a.default),
            "optional": bool(a.optional),
            "xtype": None if a.xtype is None else a.xtype.name,
            "validator": vname,
            "fixer": fname,
            "dxfversion": a.dxfversion,
        }
    return schema


def decode_color(spec):
    kind = spec[0]
    if kind == "none":
        return None
    if kind == "canvas":
        return "canvas"
    if kind == "rgb":
        return tuple(spec[1])
    return spec[1]


def mtext_session(case) -> list:
    entity = MText.new(handle="ABBA", owner="0", dxfattribs=dict(case.get("dxfattribs") or {}))
    if case.get("content") is not None:
        entity.text = case["content"]
    results = []
    for step in case["steps"]:
        op = step["op"]
        try:
            if op == "rotation":
                results.append({"ok": freeze(entity.get_rotation())})
            elif op == "set_rotation":
                entity.set_rotation(step["angle"])
                results.append({"ok": {
                    "rotation": freeze(entity.get_rotation()),
                    "has_text_direction": entity.dxf.hasattr("text_direction"),
                    "raw_rotation": freeze(entity.dxf.get("rotation", None)),
                }})
            elif op == "text_direction":
                results.append({"ok": freeze(entity.get_text_direction())})
            elif op == "convert_rotation":
                entity.convert_rotation_to_text_direction()
                results.append({"ok": {
                    "has_rotation": entity.dxf.hasattr("rotation"),
                    "text_direction": freeze(entity.dxf.get("text_direction", None)),
                }})
            elif op == "ucs":
                ucs = entity.ucs()
                results.append({"ok": {
                    "origin": freeze(ucs.origin),
                    "ux": freeze(ucs.ux),
                    "uy": freeze(ucs.uy),
                    "uz": freeze(ucs.uz),
                }})
            elif op == "bg":
                entity.set_bg_color(
                    decode_color(step["color"]),
                    scale=step.get("scale", 1.5),
                    text_frame=step.get("frame", False),
                )
                results.append({"ok": True})
            elif op == "bgattrs":
                results.append({"ok": {k: freeze(entity.dxf.get(k, None)) for k in BG_NAMES}})
            elif op == "append":
                entity.append(step["text"])
                results.append({"ok": entity.text})
            elif op == "iadd":
                entity += step["text"]
                results.append({"ok": entity.text})
            elif op == "set_text":
                entity.text = step["value"]
                results.append({"ok": entity.text})
            elif op == "text":
                results.append({"ok": entity.text})
            elif op == "export":
                results.append({"ok": tag_export(entity, step.get("writer_version", LATEST_DXF_VERSION))})
            else:
                results.append({"ok": generic_step(entity, step)})
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


LONG_TEXT = "a" * 249 + "^" + "b" * 10 + "\r\nline2\n" + "c" * 300

MTEXT_CASES = [
    {
        "id": "mtext-rotation",
        "dxfattribs": {"rotation": 30},
        "content": "x",
        "steps": [
            {"op": "rotation"}, {"op": "text_direction"},
            {"op": "set_rotation", "angle": 45},
            {"op": "rotation"}, {"op": "text_direction"},
        ],
    },
    {
        "id": "mtext-text-direction-priority",
        "dxfattribs": {"text_direction": (0, 1, 0), "rotation": 20},
        "content": "x",
        "steps": [
            {"op": "rotation"}, {"op": "text_direction"},
            {"op": "set_rotation", "angle": 10},
            {"op": "rotation"}, {"op": "text_direction"},
        ],
    },
    {
        "id": "mtext-default-direction",
        "dxfattribs": {},
        "content": "x",
        "steps": [{"op": "rotation"}, {"op": "text_direction"}],
    },
    {
        "id": "mtext-rotation-ocs-extrusion",
        "dxfattribs": {"rotation": 45, "extrusion": (0, 1, 0)},
        "content": "x",
        "steps": [{"op": "text_direction"}, {"op": "ucs"}],
    },
    {
        "id": "mtext-convert-rotation",
        "dxfattribs": {"rotation": 90},
        "content": "x",
        "steps": [
            {"op": "convert_rotation"},
            {"op": "rotation"},
            {"op": "convert_rotation"},
        ],
    },
    {
        "id": "mtext-ucs",
        "dxfattribs": {"insert": (1, 2, 3), "rotation": 90},
        "content": "x",
        "steps": [{"op": "ucs"}],
    },
    {
        "id": "mtext-ucs-text-direction",
        "dxfattribs": {"insert": (1, 2, 3), "text_direction": (1, 1, 0), "extrusion": (0, 0, -1)},
        "content": "x",
        "steps": [{"op": "ucs"}],
    },
    {
        "id": "mtext-bg-colors",
        "dxfattribs": {},
        "content": "x",
        "steps": [
            {"op": "bg", "color": ["int", 5]}, {"op": "bgattrs"},
            {"op": "bg", "color": ["str", "red"], "scale": 2.5}, {"op": "bgattrs"},
            {"op": "bg", "color": ["rgb", [255, 128, 1]], "frame": True}, {"op": "bgattrs"},
            {"op": "bg", "color": ["canvas"]}, {"op": "bgattrs"},
            {"op": "bg", "color": ["canvas"], "frame": True}, {"op": "bgattrs"},
            {"op": "export", "writer_version": "AC1021"},
            {"op": "bg", "color": ["none"]}, {"op": "bgattrs"},
            {"op": "bg", "color": ["none"], "frame": True}, {"op": "bgattrs"},
            {"op": "export", "writer_version": "AC1021"},
        ],
    },
    {
        "id": "mtext-bg-errors",
        "dxfattribs": {},
        "content": "x",
        "steps": [
            {"op": "bg", "color": ["int", 5], "scale": 0.5}, {"op": "bgattrs"},
            {"op": "bg", "color": ["int", 5], "scale": 5.5}, {"op": "bgattrs"},
            {"op": "bg", "color": ["int", 300]}, {"op": "bgattrs"},
        ],
    },
    {
        "id": "mtext-bg-fill-fixer",
        "dxfattribs": {},
        "content": "x",
        "steps": [
            {"op": "set", "key": "bg_fill", "value": 4},
            {"op": "set", "key": "bg_fill", "value": 32},
            {"op": "set", "key": "bg_fill", "value": 3},
            {"op": "set", "key": "bg_fill", "value": 16},
        ],
    },
    {
        "id": "mtext-append",
        "dxfattribs": {},
        "content": "abc",
        "steps": [
            {"op": "append", "text": "def"},
            {"op": "iadd", "text": "\nghi"},
            {"op": "text"},
            {"op": "set_text", "value": "new\r\ntext"},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "mtext-chunking",
        "dxfattribs": {},
        "content": LONG_TEXT,
        "steps": [{"op": "text"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "mtext-empty-export",
        "dxfattribs": {},
        "content": "",
        "steps": [{"op": "export", "writer_version": DXF2000}],
    },
]


def mtext_payload(case) -> dict:
    return {
        "id": case["id"],
        "ty": "gmtext",
        "dxftype": "MTEXT",
        "schema": mtext_ext_schema(),
        "mapping": {str(k): v for k, v in merged_mtext_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": MTEXT_ENTITY_ATTRS},
            {"marker": "AcDbMText", "attrs": ACDBMTEXT_ATTRS + BG_ATTRS},
        ],
        "default_attribs": default_attribs(MText),
        "dxfattribs": case["dxfattribs"],
        "content": case["content"],
        "steps": case["steps"],
    }


def test_rust_gfx_misc_mtext_matches_python_oracle(tmp_path):
    for case in MTEXT_CASES:
        assert_parity(
            [mtext_payload(case)],
            lambda c, case=case: mtext_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )


# -------------------------------------------------------------------- SPLINE

PTS4 = [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]]
PTS5 = [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0], [5, 1, 0]]


def spline_state(entity) -> dict:
    return {
        "flags": entity.dxf.flags,
        "degree": entity.dxf.degree,
        "control": [[float(v) for v in p] for p in entity.control_points],
        "fit": [[float(v) for v in p] for p in entity.fit_points],
        "knots": [float(v) for v in entity.knots],
        "weights": [float(v) for v in entity.weights],
        "n_knots": entity.knot_count(),
        "n_control": entity.control_point_count(),
        "n_fit": entity.fit_point_count(),
    }


def new_source(kind, attrs):
    cls = {"CIRCLE": Circle, "ARC": Arc, "ELLIPSE": Ellipse, "LINE": Line}[kind]
    return cls.new(dxfattribs=dict(attrs))


def spline_session(case) -> list:
    entity = Spline.new(handle="ABBA", owner="0", dxfattribs=dict(case.get("dxfattribs") or {}))
    results = []
    for step in case["steps"]:
        op = step["op"]
        try:
            if op == "state":
                results.append({"ok": spline_state(entity)})
            elif op == "setm":
                pts = [tuple(p) for p in step["points"]]
                kw = {"degree": step["degree"]} if "degree" in step else {}
                if "weights" in step:
                    getattr(entity, step["method"])(pts, step["weights"], **kw)
                else:
                    getattr(entity, step["method"])(pts, **kw)
                results.append({"ok": spline_state(entity)})
            elif op == "assign":
                value = step["values"]
                if step["what"] in ("control_points", "fit_points"):
                    value = [tuple(p) for p in value]
                setattr(entity, step["what"], value)
                results.append({"ok": spline_state(entity)})
            elif op == "from_arc":
                src = new_source(step["kind"], step["attrs"])
                s = Spline.from_arc(src)
                results.append({"ok": {
                    "flags": s.dxf.flags,
                    "degree": s.dxf.degree,
                    "control": [[float(v) for v in p] for p in s.control_points],
                    "knots": [float(v) for v in s.knots],
                    "weights": [float(v) for v in s.weights],
                    "layer": s.dxf.get("layer", None),
                    "color": s.dxf.get("color", None),
                }})
            else:
                results.append({"ok": generic_step(entity, step)})
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


SPLINE_CASES = [
    {
        "id": "spline-set-open-uniform",
        "dxfattribs": {},
        "steps": [
            {"op": "setm", "method": "set_open_uniform", "points": PTS4},
            {"op": "setm", "method": "set_open_uniform", "points": PTS5, "degree": 2},
            {"op": "setm", "method": "set_open_uniform", "points": PTS4, "degree": 0},
            {"op": "state"},
        ],
    },
    {
        "id": "spline-set-uniform",
        "dxfattribs": {},
        "steps": [
            {"op": "setm", "method": "set_uniform", "points": PTS4},
            {"op": "setm", "method": "set_uniform", "points": PTS5, "degree": 2},
        ],
    },
    {
        "id": "spline-set-closed",
        "dxfattribs": {},
        "steps": [
            {"op": "setm", "method": "set_closed", "points": PTS4},
            {"op": "setm", "method": "set_closed", "points": PTS5, "degree": 2},
            {"op": "setm", "method": "set_closed", "points": PTS4[:2], "degree": 3},
        ],
    },
    {
        "id": "spline-set-rational",
        "dxfattribs": {},
        "steps": [
            {"op": "setm", "method": "set_open_rational", "points": PTS4, "weights": [1, 2, 3, 4]},
            {"op": "setm", "method": "set_uniform_rational", "points": PTS5, "weights": [1, 2, 3, 4, 5], "degree": 2},
            {"op": "setm", "method": "set_closed_rational", "points": PTS4, "weights": [1, 2, 3, 4]},
            {"op": "setm", "method": "set_closed_rational", "points": PTS5, "weights": [1, 2, 3, 4, 5], "degree": 2},
        ],
    },
    {
        "id": "spline-set-rational-count-mismatch",
        "dxfattribs": {},
        "steps": [
            {"op": "setm", "method": "set_open_rational", "points": PTS4, "weights": [1, 2, 3]},
            {"op": "state"},
            {"op": "setm", "method": "set_uniform_rational", "points": PTS4, "weights": [1, 2, 3, 4, 5]},
            {"op": "state"},
            {"op": "setm", "method": "set_closed_rational", "points": PTS4, "weights": [1, 2, 3, 4, 5, 6, 7]},
            {"op": "state"},
        ],
    },
    {
        "id": "spline-from-circle",
        "dxfattribs": {},
        "steps": [
            {"op": "from_arc", "kind": "CIRCLE", "attrs": {"center": (1, 2, 3), "radius": 2.5, "layer": "L1", "color": 3}},
            {"op": "from_arc", "kind": "CIRCLE", "attrs": {}},
            {"op": "from_arc", "kind": "CIRCLE", "attrs": {"radius": 1.5, "extrusion": (0, 0, -1)}},
        ],
    },
    {
        "id": "spline-from-arc",
        "dxfattribs": {},
        "steps": [
            {"op": "from_arc", "kind": "ARC", "attrs": {"center": (1, 2, 0), "radius": 3, "start_angle": 30, "end_angle": 120, "layer": "ARCS"}},
            {"op": "from_arc", "kind": "ARC", "attrs": {"radius": -2, "start_angle": 270, "end_angle": 90}},
            {"op": "from_arc", "kind": "ARC", "attrs": {}},
            {"op": "from_arc", "kind": "ARC", "attrs": {"center": (1, 1, 1), "radius": 2, "start_angle": 0, "end_angle": 200, "extrusion": (0, 1, 0)}},
        ],
    },
    {
        "id": "spline-from-ellipse",
        "dxfattribs": {},
        "steps": [
            {"op": "from_arc", "kind": "ELLIPSE", "attrs": {
                "center": (1, 2, 0), "major_axis": (3, 0, 0), "ratio": 0.5,
                "start_param": 0.0, "end_param": 3.0, "extrusion": (0, 0, 1), "color": 1}},
            {"op": "from_arc", "kind": "ELLIPSE", "attrs": {
                "center": (0, 0, 0), "major_axis": (1, 1, 0), "ratio": 0.25,
                "start_param": 1.0, "end_param": 6.0, "extrusion": (0, 0, 1)}},
        ],
    },
    {
        "id": "spline-from-line-type-error",
        "dxfattribs": {},
        "steps": [{"op": "from_arc", "kind": "LINE", "attrs": {"start": (0, 0, 0), "end": (1, 0, 0)}}],
    },
    {
        "id": "spline-tangents",
        "dxfattribs": {},
        "steps": [
            {"op": "set", "key": "start_tangent", "value": [0, 0, 0]},
            {"op": "get", "key": "start_tangent"},
            {"op": "set", "key": "start_tangent", "value": [1, 0, 0]},
            {"op": "set", "key": "end_tangent", "value": [0, 0, 0]},
            {"op": "set", "key": "degree", "value": 0},
            {"op": "set", "key": "degree", "value": 2},
            {"op": "del", "key": "start_tangent"},
            {"op": "state"},
        ],
    },
    {
        "id": "spline-assign",
        "dxfattribs": {},
        "steps": [
            {"op": "assign", "what": "control_points", "values": PTS4},
            {"op": "assign", "what": "fit_points", "values": PTS5},
            {"op": "assign", "what": "knots", "values": [0, 0, 0, 0, 1, 1, 1, 1]},
            {"op": "assign", "what": "weights", "values": [1, 1, 1, 1]},
            {"op": "assign", "what": "weights", "values": []},
        ],
    },
]


def spline_payload(case) -> dict:
    return {
        "id": case["id"],
        "ty": "gspline",
        "dxftype": "SPLINE",
        "schema": spline_schema(),
        "mapping": {str(k): v for k, v in merged_spline_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": SPLINE_ENTITY_ATTRS},
            {"marker": "AcDbSpline", "attrs": ACDBSPLINE_ATTRS},
        ],
        "default_attribs": default_attribs(Spline),
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_gfx_misc_spline_matches_python_oracle(tmp_path):
    for case in SPLINE_CASES:
        assert_parity(
            [spline_payload(case)],
            lambda c, case=case: spline_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
