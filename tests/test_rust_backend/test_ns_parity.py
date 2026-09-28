# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DXF attribute schema + namespace evaluated against Rust.

Mirrors `DXFNamespace` get/set/del/defaults/update (`test_101_*`) over the
real `base_class + acdb_entity + acdb_line` schema. Python is the oracle,
the `dxf-entity` crate recomputes through the JSON bridge.

The bridge is stateless, the namespace is not: each case is a scripted
session of steps run against one namespace, results come back as
`{ok: value} | {error: ExcTypeName}` per step. Callbacks and setter events
need a live entity and are out of scope for this module.
"""

from __future__ import annotations

from ezdxf.entities.dxfentity import DXFAttributes, DXFNamespace, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.line import acdb_line
from ezdxf.lldxf.const import DXFAttributeError
from ezdxf.math import Vec3

from ._bridge import assert_parity

NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "lineweight", "ltscale", "true_color", "color_name", "transparency",
    "start", "end", "thickness", "extrusion",
]


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def build_schema() -> dict:
    """Derive the bridge schema from the real DXFAttributes."""
    defs = DXFAttributes(base_class, acdb_entity, acdb_line)
    schema = {}
    for name in NAMES:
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
        }
    return schema


class MockEntity:
    DXFTYPE = "DXFENTITY"
    DXFATTRIBS = DXFAttributes(base_class, acdb_entity, acdb_line)

    def dxftype(self) -> str:
        return self.DXFTYPE


def run_step(dxf: DXFNamespace, step: dict):
    op = step["op"]
    if op == "attr":
        return freeze(getattr(dxf, step["key"]))
    if op == "get":
        return freeze(dxf.get(step["key"], step["default"]))
    if op == "set":
        value = step["value"]
        if isinstance(value, list) and step.get("as_point"):
            value = Vec3(value)
        setattr(dxf, step["key"], value)
        return None
    if op == "del":
        delattr(dxf, step["key"])
        return None
    if op == "discard":
        dxf.discard(step["key"])
        return None
    if op == "has":
        return bool(dxf.hasattr(step["key"]))
    if op == "supported":
        return bool(dxf.is_supported(step["key"]))
    if op == "get_default":
        return freeze(dxf.get_default(step["key"]))
    if op == "update":
        kwargs = {"ignore_errors": step.get("ignore_errors", False)}
        if step.get("exclude", None) != "__default__":
            kwargs["exclude"] = set(step["exclude"])
        dxf.update(step["values"], **kwargs)
        return None
    raise AssertionError(f"unknown step: {op}")


def session(init: dict, steps: list) -> list:
    dxf = DXFNamespace(None, MockEntity())
    for key, value in init.items():
        dxf.unprotected_set(key, value)
    results = []
    for step in steps:
        try:
            results.append({"ok": freeze(run_step(dxf, step))})
        except (DXFAttributeError, ValueError, TypeError) as e:
            results.append({"error": type(e).__name__})
    return results


CASES = [
    {
        "id": "defaults",
        "ty": "ns",
        "init": {"handle": "FFFF", "owner": "ABBA"},
        "steps": [
            {"op": "attr", "key": "layer"},
            {"op": "attr", "key": "color"},
            {"op": "attr", "key": "color_name"},
            {"op": "has", "key": "layer"},
            {"op": "has", "key": "handle"},
            {"op": "get", "key": "handle", "default": "0"},
            {"op": "get", "key": "layer", "default": "mozman"},
            {"op": "get", "key": "hallo", "default": 0},
            {"op": "supported", "key": "linetype"},
            {"op": "supported", "key": "xxx_mozman_xxx"},
            {"op": "get_default", "key": "color"},
            {"op": "get_default", "key": "layer"},
        ],
    },
    {
        "id": "set-get",
        "ty": "ns",
        "init": {"handle": "FFFF", "owner": "ABBA"},
        "steps": [
            {"op": "set", "key": "handle", "value": "CDEF"},
            {"op": "attr", "key": "handle"},
            {"op": "set", "key": "owner", "value": "DADA"},
            {"op": "set", "key": "color", "value": 7},
            {"op": "attr", "key": "color"},
            {"op": "set", "key": "linetype", "value": "DOT"},
            {"op": "set", "key": "hallo", "value": 0},
            {"op": "set", "key": "handle", "value": None},
            {"op": "attr", "key": "handle"},
            {"op": "set", "key": "handle", "value": 123},
            {"op": "attr", "key": "handle"},
            {"op": "set", "key": "color", "value": "xxx"},
            {"op": "set", "key": "color", "value": 999},
            {"op": "attr", "key": "color"},
            {"op": "get_default", "key": "color"},
        ],
    },
    {
        "id": "points",
        "ty": "ns",
        "init": {"handle": "FFFF", "owner": "ABBA"},
        "steps": [
            {"op": "attr", "key": "start"},
            {"op": "set", "key": "start", "value": [1, 2, 3], "as_point": True},
            {"op": "attr", "key": "start"},
            {"op": "set", "key": "end", "value": [4, 5], "as_point": True},
            {"op": "attr", "key": "end"},
            {"op": "set", "key": "extrusion", "value": [0, 0, 0], "as_point": True},
            {"op": "attr", "key": "extrusion"},
            {"op": "set", "key": "start", "value": 5},
        ],
    },
    {
        "id": "delete",
        "ty": "ns",
        "init": {"handle": "FFFF", "owner": "ABBA"},
        "steps": [
            {"op": "set", "key": "layer", "value": "mozman"},
            {"op": "del", "key": "layer"},
            {"op": "attr", "key": "layer"},
            {"op": "del", "key": "color"},
            {"op": "discard", "key": "color"},
            {"op": "del", "key": "unsupported_attribute"},
            {"op": "has", "key": "layer"},
        ],
    },
    {
        "id": "update",
        "ty": "ns",
        "init": {"handle": "ABBA", "owner": "FEFE", "color": 7},
        "steps": [
            {"op": "update", "values": {"color": 1}, "exclude": "__default__"},
            {"op": "attr", "key": "color"},
            {"op": "update", "values": {"handle": "BAAB", "owner": "DEDE"}, "exclude": "__default__"},
            {"op": "attr", "key": "handle"},
            {"op": "update", "values": {"color": 2}, "exclude": ["color"]},
            {"op": "attr", "key": "color"},
            {"op": "update", "values": {"handle": "BAAB", "owner": "DEDE"}, "exclude": []},
            {"op": "attr", "key": "handle"},
            {"op": "update", "values": {"xxx": "yyy"}, "exclude": "__default__"},
            {"op": "update", "values": {"color": "yyy"}, "exclude": "__default__"},
            {
                "op": "update",
                "values": {"xxx": "yyy", "color": "zzz"},
                "exclude": "__default__",
                "ignore_errors": True,
            },
            {"op": "has", "key": "xxx"},
            {"op": "attr", "key": "color"},
        ],
    },
]

PKG = "dxf-entity"
BIN = "entity_runner"


def python_expected(case: dict) -> object:
    return session(case["init"], case["steps"])


def test_rust_ns_matches_python_oracle(tmp_path):
    """Every session: Rust results == live Python DXFNamespace results."""
    for case in CASES:
        payload = {
            "id": case["id"],
            "ty": "ns",
            "schema": build_schema(),
            "init": case["init"],
            "steps": case["steps"],
        }
        assert_parity([payload], lambda c: python_expected(case), tmp_path, PKG, BIN)


def test_rust_ns_schema_matches_real_definitions():
    """The bridged schema carries every exercised name with its real code."""
    schema = build_schema()
    assert set(schema) == set(NAMES)
    assert schema["handle"]["code"] == 5
    assert schema["color"]["default"] == 256
    assert schema["start"]["xtype"] == "point3d"
    assert schema["color"]["validator"] == "is_valid_aci_color"
    assert schema["color"]["fixer"] == "default"
    assert schema["lineweight"]["fixer"] == "lineweight"
