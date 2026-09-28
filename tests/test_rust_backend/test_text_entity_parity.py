# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TEXT graphic-entity behavior evaluated against Rust.

Mirrors `test_206_text.py`: load/export (R12 + R2000 with the split
AcDbText/AcDbText2 subclasses), content fixer, placement/alignment
(set/get, FIT/ALIGNED rules), transform (uniform + oblique path),
translate, fit_length. Python `Text` is the oracle.
"""

from __future__ import annotations

import math

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.text import Text, acdb_text, acdb_text2, merged_text_group_codes
from ezdxf.enums import TextEntityAlignment
from ezdxf.lldxf.const import DXF12, DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

MATH_PKG = "dxf-math"
MATH_BIN = "vec3_fixture_runner"
ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

ENTITY_R12 = """0
TEXT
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
1
TEXTCONTENT
50
0.0
51
0.0
7
Standard
41
1.0
71
0
72
0
11
0.0
21
0.0
31
0.0
73
0
"""

ENTITY_R2000 = """0
TEXT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbText
10
0.0
20
0.0
30
0.0
40
1.0
1
TEXTCONTENT
50
0.0
51
0.0
7
Standard
41
1.0
71
0
72
0
11
0.0
21
0.0
31
0.0
100
AcDbText
73
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def as_floats(m: Matrix44) -> list[float]:
    return [float(v) for v in m]


MATH_CASES = [
    {"id": "one-line-ok", "ty": "text", "op": "check_text", "text": "hello"},
    {"id": "one-line-nl", "ty": "text", "op": "check_text", "text": "a\nb"},
    {"id": "one-line-caret", "ty": "text", "op": "check_text", "text": "abc^"},
    {"id": "one-line-fix", "ty": "text", "op": "fix_text", "text": "a\nb\rc^"},
    {"id": "align-enum", "ty": "text", "op": "align_enum", "halign": 1, "valign": 3},
    {"id": "align-enum-fit", "ty": "text", "op": "align_enum", "halign": 5, "valign": 0},
    {"id": "align-flags", "ty": "text", "op": "align_flags", "align": "TOP_CENTER"},
    {"id": "align-flags-left", "ty": "text", "op": "align_flags", "align": "LEFT"},
]


def math_expected(case: dict) -> object:
    from ezdxf.enums import MAP_TEXT_ALIGN_FLAGS_TO_ENUM, MAP_TEXT_ENUM_TO_ALIGN_FLAGS
    from ezdxf.lldxf.validator import fix_one_line_text, is_valid_one_line_text

    op = case["op"]
    if op == "check_text":
        return bool(is_valid_one_line_text(case["text"]))
    if op == "fix_text":
        return fix_one_line_text(case["text"])
    if op == "align_enum":
        halign, valign = case["halign"], case["valign"]
        if halign > 2:
            valign = 0
        return MAP_TEXT_ALIGN_FLAGS_TO_ENUM.get((halign, valign), TextEntityAlignment.LEFT).name
    if op == "align_flags":
        halign, valign = MAP_TEXT_ENUM_TO_ALIGN_FLAGS[TextEntityAlignment[case["align"]]]
        return [halign, valign]
    raise AssertionError(f"unknown op: {op}")


def test_rust_text_math_matches_python_oracle(tmp_path):
    assert_parity(MATH_CASES, math_expected, tmp_path, MATH_PKG, MATH_BIN)


TEXT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "insert", "height", "text",
    "rotation", "oblique", "style", "width", "text_generation_flag",
    "halign", "align_point", "thickness", "extrusion", "valign",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBTEXT_ATTRS = [
    "insert", "height", "text", "thickness", "rotation", "oblique",
    "style", "width", "text_generation_flag", "halign", "align_point",
    "extrusion",
]


def text_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_text, acdb_text2)
    schema = {}
    for name in TEXT_NAMES:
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
        # Closures (is_one_of / is_in_integer_range) carry no name:
        # identify them by code + attribute name.
        if validator_name == "_validator":
            if name == "halign":
                validator_name = "halign:0:6"
            elif name == "text_generation_flag":
                validator_name = "textgen:0,2,4,6"
            elif name == "valign":
                validator_name = "valign:0:4"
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


def text_session(text, dxfattribs, steps) -> list:
    entity = Text.from_text(text) if text is not None else Text.new(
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
                            "insert": freeze(entity.dxf.insert),
                            "height": freeze(entity.dxf.height),
                            "text": freeze(entity.dxf.text),
                            "rotation": freeze(entity.dxf.rotation),
                            "halign": freeze(entity.dxf.halign),
                            "valign": freeze(entity.dxf.valign),
                            "has_align": entity.dxf.hasattr("align_point"),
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
            elif op == "set_text":
                entity.dxf.text = step["value"]
                results.append({"ok": freeze(entity.dxf.text)})
            elif op == "placement":
                align = TextEntityAlignment[step["align"]] if step.get("align") else None
                p1 = tuple(step["p1"])
                p2 = tuple(step["p2"]) if step.get("p2") else None
                entity.set_placement(p1, p2, align)
                results.append(
                    {
                        "ok": {
                            "halign": freeze(entity.dxf.halign),
                            "valign": freeze(entity.dxf.valign),
                            "insert": freeze(entity.dxf.insert),
                            "align_point": freeze(entity.dxf.align_point),
                        }
                    }
                )
            elif op == "get_placement":
                align, p1, p2 = entity.get_placement()
                results.append(
                    {
                        "ok": {
                            "align": align.name,
                            "p1": freeze(p1),
                            "p2": freeze(p2) if p2 is not None else None,
                        }
                    }
                )
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "align_point": freeze(entity.dxf.align_point)
                            if entity.dxf.hasattr("align_point")
                            else None,
                            "rotation": freeze(entity.dxf.rotation),
                            "oblique": freeze(entity.dxf.oblique),
                            "width": freeze(entity.dxf.width),
                            "height": freeze(entity.dxf.height),
                            "extrusion": freeze(entity.dxf.extrusion),
                            "thickness": freeze(entity.dxf.thickness)
                            if entity.dxf.hasattr("thickness")
                            else None,
                        }
                    }
                )
            elif op == "translate":
                entity.translate(*step["args"])
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "align_point": freeze(entity.dxf.align_point)
                            if entity.dxf.hasattr("align_point")
                            else None,
                        }
                    }
                )
            elif op == "fit_length":
                results.append({"ok": freeze(entity.fit_length())})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, AssertionError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


TEXT_CASES = [
    {
        "id": "load-r2000",
        "ty": "textent",
        "text": ENTITY_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "ty": "textent",
        "text": ENTITY_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "fix-content",
        "ty": "textent",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "set_text", "value": "test\ntext^\r"}],
    },
    {
        "id": "placement-top-center",
        "ty": "textent",
        "text": None,
        "dxfattribs": {},
        "steps": [
            {"op": "placement", "p1": [2, 2], "align": "TOP_CENTER"},
            {"op": "get_placement"},
        ],
    },
    {
        "id": "placement-fit",
        "ty": "textent",
        "text": None,
        "dxfattribs": {},
        "steps": [
            {"op": "placement", "p1": [2, 2], "p2": [4, 2], "align": "FIT"},
            {"op": "get_placement"},
            {"op": "fit_length"},
        ],
    },
    {
        "id": "placement-fit-missing-p2",
        "ty": "textent",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "placement", "p1": [3, 3], "align": "FIT"}],
    },
    {
        "id": "transform-translate",
        "ty": "textent",
        "text": None,
        "dxfattribs": {"insert": (1, 0, 0)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-scale",
        "ty": "textent",
        "text": None,
        "dxfattribs": {"insert": (0, 0, 0), "height": 2.5, "width": 1.0},
        "steps": [
            {
                "op": "transform",
                "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)],
            },
        ],
    },
    {
        "id": "translate-align",
        "ty": "textent",
        "text": None,
        "dxfattribs": {"insert": (1, 0, 0)},
        "steps": [
            {"op": "placement", "p1": [3, 2], "p2": [3, 2], "align": "TOP_CENTER"},
            {"op": "translate", "args": [1, 2, 3]},
        ],
    },
]


def test_rust_text_matches_python_oracle(tmp_path):
    for case in TEXT_CASES:
        payload = {
            "id": case["id"],
            "ty": "textent",
            "dxftype": "TEXT",
            "schema": text_schema(),
            "mapping": {str(k): v for k, v in merged_text_group_codes.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
                {"marker": "AcDbText", "attrs": ACDBTEXT_ATTRS},
                {"marker": "AcDbText", "attrs": ["valign"]},
            ],
            "text": case["text"],
            "dxfattribs": case["dxfattribs"],
            "steps": case["steps"],
        }
        assert_parity(
            [payload],
            lambda c: text_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
