# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: attribute load/export pipeline evaluated against Rust.

Mirrors `SubclassProcessor.fast_load_dxfattribs` and
`DXFNamespace.export_dxf_attribs` (`test_101_*`). Python is the oracle,
the `dxf-entity` pipeline module recomputes through the JSON bridge.

Load returns `{values, unprocessed}`; export returns tag triples with
points expanded to components, like `TagCollector` does.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, DXFNamespace, SubclassProcessor, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.line import acdb_line, merged_line_group_codes
from ezdxf.lldxf.attributes import DefSubclass, DXFAttr, XType, group_code_mapping
from ezdxf.lldxf.const import DXF12, DXFAttributeError, LATEST_DXF_VERSION
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.lldxf.tags import Tags
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tag, freeze_tags, thaw_all, write_all

PKG = "dxf-entity"
BIN = "entity_runner"


class MockLine:
    DXFTYPE = "LINE"
    DXFATTRIBS = DXFAttributes(base_class, acdb_entity, acdb_line)


LINE_ENTITY = (
    "  0\nLINE\n  5\nAB\n100\nAcDbEntity\n  8\nWalls\n"
    "100\nAcDbLine\n 10\n1.0\n 20\n2.0\n 30\n3.0\n"
    " 11\n4.0\n 21\n5.0\n 31\n6.0\n 39\n2.0\n 70\n1\n"
)

LINE_ACDBLINE = [
    ["tag", 100, "AcDbLine"],
    ["vertex", 10, [1.0, 2.0, 3.0]],
    ["vertex", 11, [4.0, 5.0, 6.0]],
    ["tag", 39, 2.0],
    ["tag", 70, 1],
]

DUP_SUBCLASS = DefSubclass(
    "AcDbTest",
    {
        "test1": DXFAttr(1),
        "test2": DXFAttr(2),
        "test3": DXFAttr(1),
        "callback": DXFAttr(3, xtype=XType.callback),
        "none_callback": DXFAttr(3),
    },
)


class MockTest:
    DXFTYPE = "TEST"
    DXFATTRIBS = DXFAttributes(DUP_SUBCLASS)


def freeze_values(ns: DXFNamespace) -> dict:
    values = dict(ns.__dict__)
    values.pop("_entity", None)
    out = {}
    for key, value in values.items():
        out[key] = [value.x, value.y, value.z] if isinstance(value, Vec3) else value
    return out


def load_oracle(mapping: dict, triples: list, r12: bool, selector=0):
    proc = SubclassProcessor(
        ExtendedTags(tags=Tags(thaw_all(triples))),
        dxfversion=DXF12 if r12 else None,
    )
    ns = DXFNamespace(entity=MockLine())
    unprocessed = proc.fast_load_dxfattribs(ns, mapping, selector, log=False)
    return {"values": freeze_values(ns), "unprocessed": freeze_tags(unprocessed)}


EXPORT_NAMES = ["handle", "owner", "layer", "color", "linetype", "ltscale", "true_color", "start", "thickness"]


def export_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_line)
    schema = {}
    for name in EXPORT_NAMES:
        dxfattrib = defs.get(name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": [dxfattrib.default.x, dxfattrib.default.y, dxfattrib.default.z]
            if isinstance(dxfattrib.default, Vec3)
            else dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def export_oracle(values: dict, names: list, writer_version: str, force_optional: bool):
    ns = DXFNamespace(entity=MockLine())
    for key, value in values.items():
        ns.unprotected_set(key, Vec3(value) if isinstance(value, list) else value)
    collector = TagCollector(dxfversion=writer_version, optional=force_optional)
    try:
        ns.export_dxf_attribs(collector, names)
    except DXFAttributeError as e:
        return {"error": type(e).__name__}
    return freeze_tags(collector.tags)


LOAD_CASES = [
    {
        "id": "line-subclass",
        "ty": "load",
        "op": "load",
        "mapping": {str(k): v for k, v in merged_line_group_codes.items()},
        "text": LINE_ENTITY,
        "subclass": LINE_ACDBLINE,
        "selector": 2,
        "r12": False,
    },
    {
        "id": "duplicates",
        "ty": "load",
        "op": "load",
        "mapping": {str(k): v for k, v in group_code_mapping(DUP_SUBCLASS).items()},
        "subclass": [
            ["tag", 0, "ENTITY"],
            ["tag", 1, "1"],
            ["tag", 2, "2"],
            ["tag", 1, "3"],
            ["tag", 7, "unprocessed tag"],
        ],
        "selector": 0,
        "r12": False,
    },
    {
        "id": "callbacks",
        "ty": "load",
        "op": "load",
        "mapping": {str(k): v for k, v in group_code_mapping(DUP_SUBCLASS).items()},
        "subclass": [
            ["tag", 0, "ENTITY"],
            ["tag", 3, "X"],
            ["tag", 3, "Y"],
        ],
        "selector": 0,
        "r12": False,
    },
    {
        "id": "dup-overflow",
        "ty": "load",
        "op": "load",
        "mapping": {str(k): v for k, v in group_code_mapping(DUP_SUBCLASS).items()},
        "subclass": [
            ["tag", 0, "ENTITY"],
            ["tag", 1, "1"],
            ["tag", 1, "3"],
            ["tag", 1, "5"],
        ],
        "selector": 0,
        "r12": False,
    },
    {
        "id": "r12-ignores-selector",
        "ty": "load",
        "op": "load",
        "mapping": {str(k): v for k, v in merged_line_group_codes.items()},
        "subclass": [
            ["tag", 0, "LINE"],
            ["tag", 8, "Walls"],
        ],
        "selector": 5,
        "r12": True,
    },
]

IS_R12_CASES = [
    {
        "id": "single-subclass",
        "ty": "is_r12",
        "op": "is_r12",
        "subclasses": [[["tag", 0, "X"], ["tag", 5, "A"]]],
        "dxfversion": None,
    },
    {
        "id": "two-subclass-modern",
        "ty": "is_r12",
        "op": "is_r12",
        "subclasses": [
            [["tag", 0, "X"]],
            [["tag", 100, "AcDbEntity"], ["tag", 8, "L"]],
        ],
        "dxfversion": "AC1015",
    },
    {
        "id": "two-subclass-r12",
        "ty": "is_r12",
        "op": "is_r12",
        "subclasses": [
            [["tag", 0, "X"]],
            [["tag", 100, "AcDbEntity"], ["tag", 8, "L"]],
        ],
        "dxfversion": DXF12,
    },
    {
        "id": "empty",
        "ty": "is_r12",
        "op": "is_r12",
        "subclasses": [],
        "dxfversion": None,
    },
]

EXPORT_CASES = [
    {
        "id": "required",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB", "owner": "CD", "layer": "Walls"},
        "names": ["handle", "owner", "layer"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
    {
        "id": "optional-default-skipped",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB", "layer": "Walls"},
        "names": ["handle", "layer", "color", "linetype"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
    {
        "id": "optional-set-or-equal",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB", "layer": "Walls", "color": 7, "linetype": "BYLAYER"},
        "names": ["handle", "layer", "color", "linetype"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
    {
        "id": "forced-layer-default",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB"},
        "names": ["handle", "layer"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
    {
        "id": "version-gate",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB", "layer": "W", "true_color": 16711680},
        "names": ["handle", "true_color"],
        "writer_version": DXF12,
        "force_optional": False,
    },
    {
        "id": "point-expands",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB", "layer": "W", "start": [1.0, 2.0, 3.0]},
        "names": ["start"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
    {
        "id": "unknown-name",
        "ty": "export",
        "op": "export",
        "values": {"handle": "AB"},
        "names": ["mozman"],
        "writer_version": LATEST_DXF_VERSION,
        "force_optional": False,
    },
]


def load_expected(case: dict) -> object:
    return load_groups_expected(case)[0]


def load_groups_expected(case: dict):
    """Oracle load plus the subclass groups the Rust side selects from."""
    mapping = {int(k): v for k, v in case["mapping"].items()}
    mock = MockTest() if case["id"] in ("duplicates", "callbacks", "dup-overflow") else MockLine()
    text = case.get("text")
    if text is None:
        # Recompile the bare subclass triples into entity text; casts are
        # stable across the write/parse round-trip for these inputs.
        text = write_all(thaw_all(case["subclass"]))
    xtags = ExtendedTags.from_text(text)
    proc = SubclassProcessor(xtags, dxfversion=DXF12 if case.get("r12") else None)
    ns = DXFNamespace(entity=mock)
    unprocessed = proc.fast_load_dxfattribs(ns, mapping, case["selector"], log=False)
    groups = [[freeze_tag(t) for t in s] for s in proc.subclasses]
    return {"values": freeze_values(ns), "unprocessed": freeze_tags(unprocessed)}, groups


def is_r12_expected(case: dict) -> object:
    groups = case["subclasses"]
    if groups:
        tags = []
        for group in groups:
            tags.extend(thaw_all(group))
        xtags = ExtendedTags(tags=Tags(tags))
    else:
        # No tags at all: SubclassProcessor raises ValueError("Invalid tags.").
        xtags = ExtendedTags()
    try:
        proc = SubclassProcessor(xtags, dxfversion=case["dxfversion"])
    except ValueError as e:
        return {"error": type(e).__name__}
    return proc.r12


def export_expected(case: dict) -> object:
    return export_oracle(case["values"], case["names"], case["writer_version"], case["force_optional"])


def test_rust_load_matches_python_oracle(tmp_path):
    for case in LOAD_CASES:
        expected, groups = load_groups_expected(case)
        payload = {
            "id": case["id"],
            "ty": "load",
            "op": "load",
            "mapping": case["mapping"],
            "subclasses": groups,
            "selector": case["selector"],
            "r12": case["r12"],
        }
        assert_parity([payload], lambda c: expected, tmp_path, PKG, BIN)


def test_rust_is_r12_matches_python_oracle(tmp_path):
    for case in IS_R12_CASES:
        assert_parity([case], lambda c: is_r12_expected(case), tmp_path, PKG, BIN)


def test_rust_export_matches_python_oracle(tmp_path):
    schema = export_schema()
    for case in EXPORT_CASES:
        payload = dict(case)
        payload["schema"] = schema
        assert_parity([payload], lambda c: export_expected(case), tmp_path, PKG, BIN)


def test_rust_export_schema_matches_real_definitions():
    schema = export_schema()
    assert schema["handle"]["code"] == 5
    assert schema["true_color"]["dxfversion"] == "AC1018"
    assert schema["start"]["xtype"] == "point3d"
    assert schema["color"]["optional"] is True
    assert schema["layer"]["optional"] is False
