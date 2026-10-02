# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `DXFGraphic` API evaluated against Rust.

Mirrors `test_112a_dxfgfx.py` (rgb / transparency / true_color / attribute
fixers and validators / clone / basic transformation interface / unlink /
recover_graphic_attributes) and `test_112b_dxfobj.py` (`is_dxf_object`,
`is_graphic_entity` predicates). Python `DXFGraphic` is the oracle, the
`dxf-entity` runner `gfx_api_runner` and the `dxf-doc` runner
`gfx_api_doc_runner` recompute through the JSON bridge.

Not covered: `x is y` identity asserts (`clone.dxf is not entity.dxf`, the
transformation interface returning `self`): Rust values cannot alias; the
independence of the copy is asserted through mutation of both sides and the
returned matrices pin the forwarded `transform()` argument.
"""

from __future__ import annotations

import pytest

import ezdxf
from ezdxf import colors
from ezdxf.entities import DXFObject, DXFTagStorage, is_dxf_object, is_graphic_entity
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import DXFGraphic, acdb_entity, acdb_entity_group_codes
from ezdxf.entities.dxfns import recover_graphic_attributes
from ezdxf.lldxf.tags import DXFTag, Tags
from ezdxf.math import Matrix44

from ._bridge import assert_parity
from ._tags import freeze_tags, thaw_all
from .test_entity_parity import ACDBENTITY_ATTRS, freeze

PKG = "dxf-entity"
BIN = "gfx_api_runner"

LINE = """0
LINE
5
0
330
0
100
AcDbEntity
8
Layer
6
Linetype
62
77
370
25
100
AcDbLine
10
0.0
20
0.0
30
0.0
11
1.0
21
1.0
31
1.0
"""

XRECORD = """  0
XRECORD
5
0
330
0
100
AcDbXrecord
280
1
"""

GFX_NAMES = ["handle", "owner"] + ACDBENTITY_ATTRS


def gfx_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity)
    schema = {}
    for name in GFX_NAMES:
        attr = defs.get(name)
        fixer = None if attr.fixer is None else getattr(attr.fixer, "__name__", None)
        fixer = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer, fixer
        )
        schema[name] = {
            "code": attr.code,
            "default": freeze(attr.default),
            "optional": bool(attr.optional),
            "xtype": None if attr.xtype is None else attr.xtype.name,
            "validator": None if attr.validator is None else attr.validator.__name__,
            "fixer": fixer,
            "dxfversion": attr.dxfversion,
        }
    return schema


def payload(text=None, dxfattribs=None) -> dict:
    case = {
        "ty": "session",
        "dxftype": "DXFGFX",
        "schema": gfx_schema(),
        "mapping": {str(k): v for k, v in acdb_entity_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ACDBENTITY_ATTRS},
        ],
    }
    if text is not None:
        case["text"] = text
    if dxfattribs:
        case["dxfattribs"] = dxfattribs
    return case


def _call(fn):
    try:
        return {"ok": fn()}
    except Exception as e:
        return {"error": type(e).__name__}


def run_step(entities: dict, step: dict):
    op = step["op"]
    e = entities[step.get("e", "main")]
    if op == "copy":
        entities[step["into"]] = e.copy()
        return None
    if op == "attr":
        return freeze(getattr(e.dxf, step["key"]))
    if op == "set":
        setattr(e.dxf, step["key"], step["value"])
        return None
    if op == "has":
        return e.dxf.hasattr(step["key"])
    if op == "rgb_get":
        rgb = e.rgb
        return None if rgb is None else list(rgb)
    if op == "rgb_set":
        value = step["value"]
        if isinstance(value, dict):
            value = colors.RGB(*value["rgb"])
        elif isinstance(value, list):
            value = tuple(value)
        e.rgb = value
        return None
    if op == "rgb_del":
        del e.rgb
        return None
    if op == "transparency_get":
        return e.transparency
    if op == "transparency_set":
        e.transparency = step["value"]
        return None
    if op == "by_layer":
        return e.is_transparency_by_layer
    if op == "by_block":
        return e.is_transparency_by_block
    if op == "graphic_properties":
        return freeze(e.graphic_properties())
    if op == "set_reactors":
        e.set_reactors(step["handles"])
        return None
    if op == "get_reactors":
        return e.get_reactors()
    if op == "set_xdata":
        e.set_xdata(step["appid"], thaw_all(step["tags"]))
        return None
    if op == "get_xdata":
        return freeze_tags(e.get_xdata(step["appid"]))
    if op == "unlink_no_doc":
        e.unlink_from_layout()
        return None
    if op == "destroy":
        e.destroy()
        return None
    if op == "recover":
        tags = Tags([DXFTag(code, value) for _, code, value in step["tags"]])
        return freeze_tags(recover_graphic_attributes(tags, e.dxf))
    raise AssertionError(op)


def session_expected(case: dict):
    if "text" in case:
        entity = DXFGraphic.from_text(case["text"])
    elif case.get("new"):
        entity = DXFGraphic.new()
    else:
        entity = DXFGraphic()
    for key, value in case.get("dxfattribs", {}).items():
        setattr(entity.dxf, key, value)
    entities = {"main": entity}
    return [_call(lambda s=s: run_step(entities, s)) for s in case["steps"]]


def session(cid, steps, text=None, dxfattribs=None, new=False) -> dict:
    case = payload(text, dxfattribs)
    case["id"] = cid
    case["steps"] = steps
    if new:
        case["new"] = True
        case["dxfattribs"] = {"layer": "0"}
        # `DXFGraphic.new()` merges DEFAULT_ATTRIBS: the layer is a real attribute
    return case


def attr(key):
    return {"op": "attr", "key": key}


def setv(key, value):
    return {"op": "set", "key": key, "value": value}


def has(key):
    return {"op": "has", "key": key}


SESSIONS = [
    session("init_from_tags", [attr("layer")], text=LINE),
    session(
        "true_color",
        [
            setv("true_color", 0x0F0F0F),
            attr("true_color"),
            {"op": "rgb_get"},
            {"op": "rgb_set", "value": [255, 255, 255]},
            attr("true_color"),
        ],
        text=LINE,
    ),
    session("color_name", [setv("color_name", "Rot"), attr("color_name")], text=LINE),
    session(
        "transparency",
        [
            setv("transparency", 0x020000FF),
            attr("transparency"),
            {"op": "transparency_get"},
            {"op": "transparency_set", "value": 1.0},
            attr("transparency"),
            {"op": "transparency_get"},
            {"op": "by_layer"},
            {"op": "by_block"},
        ],
        text=LINE,
    ),
    session(
        "transparency_modes",
        [
            {"op": "by_layer"},
            {"op": "by_block"},
            {"op": "transparency_get"},
            setv("transparency", 0x01000000),
            {"op": "by_block"},
            {"op": "transparency_get"},
            {"op": "transparency_set", "value": 0.5},
            {"op": "transparency_get"},
            {"op": "transparency_set", "value": None},
            {"op": "transparency_set", "value": 0},
            {"op": "transparency_get"},
            {"op": "by_layer"},
            setv("transparency", 5),
        ],
        text=LINE,
    ),
    session(
        "default_attributes",
        [
            attr("layer"),
            has("layer"),
            attr("color"),
            has("color"),
            attr("linetype"),
            has("linetype"),
            {"op": "graphic_properties"},
        ],
        new=True,
    ),
    session(
        "aci_color_index_fixer",
        [setv("color", -1), attr("color"), setv("color", 258), attr("color")],
        text=LINE,
    ),
    session(
        "lineweight_fixer",
        [
            setv("lineweight", -5),
            attr("lineweight"),
            setv("lineweight", 17),
            attr("lineweight"),
            setv("lineweight", 255),
            attr("lineweight"),
        ],
        text=LINE,
    ),
    session("linetype_validator", [setv("linetype", "*Invalid")], text=LINE),
    session("layer_name_validator", [setv("layer", "Invalid*")], text=LINE),
    session(
        "clone_graphical_entity",
        [
            setv("handle", "EFEF"),
            setv("owner", "ABBA"),
            setv("layer", "Layer1"),
            setv("color", 13),
            {"op": "set_reactors", "handles": ["A", "F"]},
            {"op": "set_xdata", "appid": "MOZMAN", "tags": [["tag", 1000, "extended data"]]},
            {"op": "copy", "into": "clone"},
            {"op": "attr", "e": "clone", "key": "handle"},
            {"op": "attr", "e": "clone", "key": "owner"},
            {"op": "attr", "e": "clone", "key": "layer"},
            {"op": "attr", "e": "clone", "key": "color"},
            {"op": "get_reactors", "e": "clone"},
            {"op": "get_xdata", "e": "clone", "appid": "MOZMAN"},
            {"op": "set", "e": "clone", "key": "handle", "value": "CDCD"},
            {"op": "set", "e": "clone", "key": "owner", "value": "FEFE"},
            {"op": "set", "e": "clone", "key": "layer", "value": "Layer2"},
            {"op": "set", "e": "clone", "key": "color", "value": 77},
            {"op": "set_reactors", "e": "clone", "handles": []},
            {"op": "set_xdata", "e": "clone", "appid": "MOZMAN", "tags": [["tag", 1000, "extended data1"]]},
            attr("handle"),
            attr("owner"),
            attr("layer"),
            attr("color"),
            {"op": "get_reactors"},
            {"op": "get_xdata", "appid": "MOZMAN"},
            {"op": "get_xdata", "e": "clone", "appid": "MOZMAN"},
        ],
        text=LINE,
    ),
    session("unlink_without_doc", [setv("owner", "ABBA"), {"op": "unlink_no_doc"}, attr("owner")], text=LINE),
    session("unlink_destroyed", [{"op": "destroy"}, {"op": "unlink_no_doc"}], text=LINE),
    session(
        "rgb_from_tuple",
        [{"op": "rgb_set", "value": [1, 2, 3]}, attr("true_color")],
        text=LINE,
    ),
    session(
        "rgb_from_rgb",
        [{"op": "rgb_set", "value": {"rgb": [1, 2, 3]}}, {"op": "rgb_get"}],
        text=LINE,
    ),
    session(
        "rgb_none_type_error",
        [{"op": "rgb_set", "value": None}, has("true_color")],
        text=LINE,
    ),
    session(
        "rgb_masks_components",
        [{"op": "rgb_set", "value": [256, -1, 0x1FF]}, attr("true_color"), {"op": "rgb_get"}],
        text=LINE,
    ),
    session(
        "rgb_bad_arity",
        [{"op": "rgb_set", "value": [1, 2]}, {"op": "rgb_set", "value": [1, 2, 3, 4]}],
        text=LINE,
    ),
    session("get_rgb_unset", [{"op": "rgb_get"}], text=LINE),
    session(
        "delete_rgb",
        [{"op": "rgb_set", "value": [1, 2, 3]}, {"op": "rgb_del"}, has("true_color")],
        text=LINE,
    ),
    session("delete_unset_rgb", [{"op": "rgb_del"}, has("true_color")], text=LINE),
    session(
        "recover_tags",
        [
            {
                "op": "recover",
                "tags": [["tag", 62, 1], ["tag", 8, "Layer"], ["tag", 6, "Linetype"]],
            },
            attr("color"),
            attr("layer"),
            attr("linetype"),
        ],
    ),
    session(
        "recover_keeps_existing",
        [
            {
                "op": "recover",
                "tags": [["tag", 62, 1], ["tag", 8, "Layer"], ["tag", 6, "Linetype"]],
            },
            attr("color"),
            attr("layer"),
            attr("linetype"),
        ],
        dxfattribs={"color": 7, "layer": "HasLayer", "linetype": "HasLinetype"},
    ),
    session(
        "recover_ignores_unknown",
        [
            {
                "op": "recover",
                "tags": [["tag", 62, 1], ["tag", 8, "Layer"], ["tag", 99, "Unknown"]],
            }
        ],
    ),
    session(
        "recover_all_codes",
        [
            {
                "op": "recover",
                "tags": [
                    ["tag", 67, 1],
                    ["tag", 370, 25],
                    ["tag", 48, 2.0],
                    ["tag", 60, 1],
                    ["tag", 420, 255],
                    ["tag", 430, "Rot"],
                    ["tag", 440, 0x020000FF],
                    ["tag", 284, 1],
                    ["tag", 347, "AB"],
                    ["tag", 348, "CD"],
                    ["tag", 380, 2],
                    ["tag", 390, "EF"],
                    ["tag", 62, 3],
                    ["tag", 62, 4],
                ],
            },
            {"op": "graphic_properties"},
            attr("paperspace"),
            attr("invisible"),
            attr("shadow_mode"),
            attr("material_handle"),
            attr("visualstyle_handle"),
            attr("plotstyle_enum"),
            attr("plotstyle_handle"),
        ],
    ),
]


def test_sessions(tmp_path):
    assert_parity(SESSIONS, session_expected, tmp_path, PKG, BIN)


def test_graphic_properties_of_loaded_entity(tmp_path):
    cases = [
        session(
            "loaded",
            [{"op": "graphic_properties"}, setv("true_color", 5), {"op": "graphic_properties"}],
            text=LINE,
        )
    ]
    assert_parity(cases, session_expected, tmp_path, PKG, BIN)


# --- class predicates (test_112a is_graphic_entity, test_112b) ---


def class_expected(case: dict):
    kind = case["class"]
    if kind == "graphic":
        entity = DXFGraphic()
    elif kind == "object":
        entity = DXFObject()
    else:
        entity = DXFTagStorage.from_text(case["text"])
    return {"graphic": bool(is_graphic_entity(entity)), "object": bool(is_dxf_object(entity))}


def test_class_predicates(tmp_path):
    cases = [
        {"id": "graphic", "ty": "class", "class": "graphic"},
        {"id": "object", "ty": "class", "class": "object"},
        {"id": "wrapped_xrecord", "ty": "class", "class": "storage", "text": XRECORD},
        {"id": "wrapped_line", "ty": "class", "class": "storage", "text": LINE},
    ]
    assert_parity(cases, class_expected, tmp_path, PKG, BIN)


# --- basic transformation interface (test_basic_transformation_interfaces) ---


class _Recorder(DXFGraphic):
    matrix = None

    def transform(self, m: Matrix44) -> DXFGraphic:
        self.matrix = m
        return self


def matrix_expected(case: dict):
    entity = _Recorder.new()
    args = case["args"]
    if case["op"] == "rotate_axis":
        args = [tuple(args[:3]), args[3]]
    result = getattr(entity, case["op"])(*args)
    assert result is entity
    return list(entity.matrix)


def test_basic_transformation_interfaces(tmp_path):
    cases = [
        {"id": "translate", "ty": "matrix", "op": "translate", "args": [1.0, 2.0, 3.0]},
        {"id": "scale", "ty": "matrix", "op": "scale", "args": [1.0, 2.0, 3.0]},
        {"id": "scale_uniform", "ty": "matrix", "op": "scale_uniform", "args": [1.0]},
        {"id": "scale_uniform2", "ty": "matrix", "op": "scale_uniform", "args": [2.5]},
        {"id": "rotate_axis", "ty": "matrix", "op": "rotate_axis", "args": [1.0, 2.0, 3.0, 1.0]},
        {"id": "rotate_x", "ty": "matrix", "op": "rotate_x", "args": [1.0]},
        {"id": "rotate_y", "ty": "matrix", "op": "rotate_y", "args": [1.0]},
        {"id": "rotate_z", "ty": "matrix", "op": "rotate_z", "args": [1.0]},
        {"id": "rotate_x2", "ty": "matrix", "op": "rotate_x", "args": [-0.3]},
        {"id": "rotate_y2", "ty": "matrix", "op": "rotate_y", "args": [2.2]},
    ]
    assert_parity(cases, matrix_expected, tmp_path, PKG, BIN)


def test_rotate_axis_null_axis_raises(tmp_path):
    case = {"id": "null_axis", "ty": "matrix", "op": "rotate_axis", "args": [0.0, 0.0, 0.0, 1.0]}

    def expected(c):
        try:
            return matrix_expected(c)
        except Exception as e:
            return {"error": type(e).__name__}

    assert_parity([case], expected, tmp_path, PKG, BIN)


# --- document bound entity (test_unlink_from_layout) ---


def doc_expected(case: dict):
    doc = ezdxf.new(case["version"])
    msp = doc.modelspace()
    point = msp.add_point((0, 0))
    owner_set = point.dxf.owner is not None
    handle = point.dxf.handle
    point.unlink_from_layout()
    owner_after = point.dxf.owner
    in_entitydb = handle in doc.entitydb
    point.unlink_from_layout()
    return {"owner_set": owner_set, "owner_after": owner_after, "in_entitydb": in_entitydb}


@pytest.mark.parametrize("version", ["R12", "R2000", "R2013"])
def test_unlink_from_layout_in_document(tmp_path, version):
    cases = [{"id": version, "version": version}]
    assert_parity(cases, doc_expected, tmp_path, "dxf-doc", "gfx_api_doc_runner")
