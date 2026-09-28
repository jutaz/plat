# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: generic entity lifecycle evaluated against Rust.

Mirrors `DXFEntity` load/export/destroy plus appdata/xdata/reactor
accessors (`test_110_*`) for a LINE-shaped entity. Python uses the real
`Line` class as oracle, the `dxf-entity` shell module recomputes through
the JSON bridge. Sessions run load once, then scripted steps.
"""

from __future__ import annotations

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.line import Line, acdb_line, merged_line_group_codes
from ezdxf.lldxf.const import DXF12, DXFAttributeError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

PKG = "dxf-entity"
BIN = "entity_runner"

LINE_FULL = (
    "  0\nLINE\n  5\nAB\n330\nCD\n"
    "102\n{ACAD_REACTORS\n330\nE1\n330\nE2\n102\n}\n"
    "102\n{MOZMAN\n330\nDEAD\n102\n}\n"
    "100\nAcDbEntity\n  8\nWalls\n 62\n7\n"
    "100\nAcDbLine\n 10\n1.0\n 20\n2.0\n 30\n3.0\n"
    " 11\n4.0\n 21\n5.0\n 31\n6.0\n 39\n2.0\n"
    "1001\nTESTAPP\n1000\nhello\n"
    "1001\nOTHER\n1002\n{\n1000\nnested\n1002\n}\n"
)

LINE_BADXDATA = (
    "  0\nLINE\n  5\nAB\n"
    "100\nAcDbEntity\n"
    "100\nAcDbLine\n"
    "1001\nBADAPP\n 70\n5\n1000\nok\n"
)

EXPORT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "start", "end", "thickness",
    "extrusion",
]

ACDBENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBLINE_ATTRS = ["start", "end", "thickness", "extrusion"]


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, dict):
        return {k: freeze(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [freeze(v) for v in value]
    return value


def entity_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_line)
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


def entity_payload(text: str) -> dict:
    return {
        "dxftype": "LINE",
        "schema": entity_schema(),
        "mapping": {str(k): v for k, v in merged_line_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ACDBENTITY_ATTRS},
            {"marker": "AcDbLine", "attrs": ACDBLINE_ATTRS},
        ],
        "text": text,
    }


def run_step(entity, step: dict):
    op = step["op"]
    if op == "dxftype":
        return entity.dxftype()
    if op == "str":
        return str(entity)
    if op == "attr":
        return freeze(getattr(entity.dxf, step["key"]))
    if op == "set":
        setattr(entity.dxf, step["key"], step["value"])
        return None
    if op == "dxfattribs":
        return freeze(entity.dxfattribs(drop=set(step.get("drop", []))))
    if op == "has_app_data":
        return bool(entity.has_app_data(step["appid"]))
    if op == "get_app_data":
        return freeze_tags(entity.get_app_data(step["appid"]))
    if op == "discard_app_data":
        entity.discard_app_data(step["appid"])
        return None
    if op == "has_xdata":
        return bool(entity.has_xdata(step["appid"]))
    if op == "get_xdata":
        return freeze_tags(entity.get_xdata(step["appid"]))
    if op == "set_xdata":
        from ._tags import thaw_all

        entity.set_xdata(step["appid"], thaw_all(step["tags"]))
        return None
    if op == "discard_xdata":
        entity.discard_xdata(step["appid"])
        return None
    if op == "has_reactors":
        return bool(entity.has_reactors())
    if op == "get_reactors":
        return entity.get_reactors()
    if op == "set_reactors":
        entity.set_reactors(step["handles"])
        return None
    if op == "append_reactor":
        entity.append_reactor_handle(step["handle"])
        return None
    if op == "discard_reactor":
        entity.discard_reactor_handle(step["handle"])
        return None
    if op == "export":
        collector = TagCollector(
            dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
            optional=step.get("force_optional", True),
        )
        if "write_handles" in step:
            collector.write_handles = step["write_handles"]
        entity.export_dxf(collector)
        return freeze_tags(collector.tags)
    if op == "destroy":
        entity.destroy()
        return None
    if op == "alive":
        return bool(entity.is_alive)
    raise AssertionError(f"unknown step: {op}")


def session(text: str, steps: list) -> list:
    entity = Line.from_text(text)
    results = []
    for step in steps:
        try:
            results.append({"ok": freeze(run_step(entity, step))})
        except (DXFAttributeError, ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


CASES = [
    {
        "id": "lifecycle",
        "steps": [
            {"op": "dxftype"},
            {"op": "str"},
            {"op": "attr", "key": "layer"},
            {"op": "attr", "key": "color"},
            {"op": "attr", "key": "start"},
            {"op": "has_app_data", "appid": "{ACAD_REACTORS"},
            {"op": "has_app_data", "appid": "{MOZMAN"},
            {"op": "get_app_data", "appid": "{MOZMAN"},
            {"op": "has_xdata", "appid": "TESTAPP"},
            {"op": "get_xdata", "appid": "TESTAPP"},
            {"op": "has_reactors"},
            {"op": "get_reactors"},
            {"op": "dxfattribs"},
            {"op": "export", "writer_version": LATEST_DXF_VERSION},
            {"op": "export", "writer_version": DXF12},
            {"op": "destroy"},
            {"op": "alive"},
            {"op": "attr", "key": "layer"},
            {"op": "destroy"},
            {"op": "alive"},
        ],
    },
    {
        "id": "mutate",
        "steps": [
            {"op": "set", "key": "color", "value": 1},
            {"op": "discard_app_data", "appid": "{MOZMAN"},
            {"op": "has_app_data", "appid": "{MOZMAN"},
            {"op": "discard_xdata", "appid": "OTHER"},
            {"op": "has_xdata", "appid": "OTHER"},
            {"op": "set_xdata", "appid": "NEWAPP", "tags": [["tag", 1000, "new"]]},
            {"op": "get_xdata", "appid": "NEWAPP"},
            {"op": "set_reactors", "handles": ["A000", "B000"]},
            {"op": "append_reactor", "handle": "FF"},
            {"op": "get_reactors"},
            {"op": "discard_reactor", "handle": "A000"},
            {"op": "get_reactors"},
            {"op": "export", "writer_version": LATEST_DXF_VERSION},
        ],
    },
    {
        "id": "badxdata",
        "text": LINE_BADXDATA,
        "steps": [
            {"op": "has_xdata", "appid": "BADAPP"},
            {"op": "get_xdata", "appid": "BADAPP"},
        ],
    },
]


def python_expected(case: dict) -> object:
    return session(case.get("text", LINE_FULL), case["steps"])


def test_rust_entity_matches_python_oracle(tmp_path):
    for case in CASES:
        payload = entity_payload(case.get("text", LINE_FULL))
        payload.update({"id": case["id"], "ty": "entity", "steps": case["steps"]})
        assert_parity([payload], lambda c: python_expected(case), tmp_path, PKG, BIN)


def test_rust_entity_schema_matches_real_definitions():
    schema = entity_schema()
    assert schema["handle"]["code"] == 5
    assert schema["owner"]["code"] == 330
    assert schema["extrusion"]["default"] == [0.0, 0.0, 1.0]
