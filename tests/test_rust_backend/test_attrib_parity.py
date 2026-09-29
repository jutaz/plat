# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ATTRIB + ATTDEF behavior evaluated against Rust.

Mirrors `test_207_attdef.py` / `test_208_attrib.py`: load/export (R12 +
R2000 with the single-AcDbText + AcDbAttribute/AcDbAttributeDefinition
subclass layout), tag/flag/valign attributes, transform/translate via
the TEXT path, tag-fixer behavior. Python `Attrib`/`AttDef` are the
oracle. Embedded MTEXT and XRECORD paths need document objects and are
out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.text import acdb_text
from ezdxf.entities.attrib import Attrib, AttDef, acdb_attrib, acdb_attdef
from ezdxf.entities.dxfgfx import acdb_entity_group_codes
from ezdxf.entities.text import acdb_text_group_codes
from ezdxf.entities.attrib import acdb_attrib_group_codes, acdb_attdef_group_codes


def _merge_attrib_codes(*maps):
    """Merge per-subclass group-code maps the way the loader sees them:
    colliding codes keep the first subclass's name (AcDbText wins over
    AcDbAttribute, mirroring subclass load order)."""
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_attrib_group_codes = _merge_attrib_codes(
    acdb_entity_group_codes, acdb_text_group_codes, acdb_attrib_group_codes
)
merged_attdef_group_codes = _merge_attrib_codes(
    acdb_entity_group_codes, acdb_text_group_codes, acdb_attdef_group_codes
)
from ezdxf.lldxf.const import DXF12, DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

merged_attrib_group_codes = _merge_attrib_codes(
    acdb_entity_group_codes, acdb_text_group_codes, acdb_attrib_group_codes
)
merged_attdef_group_codes = _merge_attrib_codes(
    acdb_entity_group_codes, acdb_text_group_codes, acdb_attdef_group_codes
)

ATTRIB_R2000 = """0
ATTRIB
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
1.0
20
2.0
30
3.0
40
2.5
1
CONTENT
7
Standard
50
30.0
100
AcDbAttribute
2
TAG1
70
0
"""

ATTDEF_R2000 = """0
ATTDEF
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
1.0
20
2.0
30
3.0
40
2.5
1
DEFAULT
7
Standard
100
AcDbAttributeDefinition
3
PROMPT
2
TAG2
70
2
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


ATTRIB_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "insert", "height", "text",
    "rotation", "oblique", "style", "width", "text_generation_flag",
    "halign", "align_point", "thickness", "extrusion", "valign",
    "tag", "flags", "field_length", "attrib_valign", "lock_position",
    "attribute_type",
]

ATTDEF_EXTRA_NAMES = ["prompt"]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

# ATTRIB AcDbText order (differs from TEXT: halign/align_point precede
# text_generation_flag, no second AcDbText/valign-73 part).
ATTRIB_TEXT_ATTRS = [
    "insert", "height", "text", "thickness", "rotation", "oblique",
    "style", "width", "halign", "align_point", "text_generation_flag",
    "extrusion",
]

ATTRIB_ATTR_ATTRS = ["tag", "flags", "field_length", "valign", "lock_position"]
ATTDEF_ATTR_ATTRS = ["prompt", "tag", "flags", "field_length", "valign", "lock_position"]


def attrib_schema(is_attdef: bool) -> dict:
    defs = DXFAttributes(
        base_class, acdb_entity, acdb_text, acdb_attdef if is_attdef else acdb_attrib
    )
    schema = {}
    names = ATTRIB_NAMES + (ATTDEF_EXTRA_NAMES if is_attdef else [])
    for name in names:
        if name == "attrib_valign":
            dxfattrib = defs.get("valign")
            key = "attrib_valign"
        else:
            dxfattrib = defs.get(name)
            key = name
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
            "fix_one_line_text": "fix_text",
            "fix_attrib_tag": "fix_text",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {
                "halign": "halign:0:6",
                "valign": "valign:0:4",
                "attrib_valign": "valign:0:4",
                "text_generation_flag": "textgen:0,2,4,6",
                "attribute_type": "attribtype:1,2,4",
            }.get(key, validator_name)
        elif validator_name == "is_valid_attrib_tag":
            validator_name = "is_valid_one_line_text"
        schema[key] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def attrib_session(cls, text, dxfattribs, steps) -> list:
    entity = cls.from_text(text) if text is not None else cls.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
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
                            "tag": freeze(entity.dxf.tag),
                            "flags": freeze(entity.dxf.flags),
                            "rotation": freeze(entity.dxf.rotation),
                            "halign": freeze(entity.dxf.halign),
                            "valign": freeze(entity.dxf.valign),
                            "is_const": bool(entity.is_const),
                            "is_invisible": bool(entity.is_invisible),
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
            elif op == "set_tag":
                entity.dxf.tag = step["value"]
                results.append({"ok": freeze(entity.dxf.tag)})
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "rotation": freeze(entity.dxf.rotation),
                            "height": freeze(entity.dxf.height),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                entity.translate(*step["args"])
                results.append({"ok": {"insert": freeze(entity.dxf.insert)}})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


ATTRIB_CASES = [
    {
        "id": "attrib-load-r2000",
        "cls": "attrib",
        "text": ATTRIB_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "attdef-load-r2000",
        "cls": "attdef",
        "text": ATTDEF_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "attrib-new-flags",
        "cls": "attrib",
        "text": None,
        "dxfattribs": {"tag": "T1", "text": "hello", "flags": 2},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "attrib-tag-fixer",
        "cls": "attrib",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "set_tag", "value": "bad\ntag^"}],
    },
    {
        "id": "attrib-transform",
        "cls": "attrib",
        "text": None,
        "dxfattribs": {"tag": "T1", "insert": (1, 0, 0), "height": 2.5},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
    {
        "id": "attdef-translate",
        "cls": "attdef",
        "text": None,
        "dxfattribs": {"tag": "T2", "insert": (1, 0, 0)},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
]


def attrib_payload(case: dict) -> dict:
    is_attdef = case["cls"] == "attdef"
    return {
        "id": case["id"],
        "ty": "attrib",
        "dxftype": "ATTDEF" if is_attdef else "ATTRIB",
        "schema": attrib_schema(is_attdef),
        "mapping": {
            str(k): v
            for k, v in (
                merged_attdef_group_codes if is_attdef else merged_attrib_group_codes
            ).items()
        },
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbText", "attrs": ATTRIB_TEXT_ATTRS},
            {
                "marker": "AcDbAttributeDefinition" if is_attdef else "AcDbAttribute",
                "attrs": ATTDEF_ATTR_ATTRS if is_attdef else ATTRIB_ATTR_ATTRS,
            },
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_attrib_matches_python_oracle(tmp_path):
    for case in ATTRIB_CASES:
        cls = AttDef if case["cls"] == "attdef" else Attrib
        assert_parity(
            [attrib_payload(case)],
            lambda c: attrib_session(cls, case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
