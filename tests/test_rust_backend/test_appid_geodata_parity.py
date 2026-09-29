# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: APPID table entry + GEODATA object evaluated against Rust.

Mirrors the table lanes (APPID is a name/flags table entry through
`run_line_case`) plus GEODATA (AcDbGeoData scalars with XML definition
chunks 301/303, mesh vertices/faces, R2010 export gate). Python
`AppID`/`GeoData` are the oracles. Version-1 mesh codes and CRS helpers
are out of scope. No transform on either oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.appid import AppID, acdb_appid, acdb_appid_group_codes
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.geodata import (
    GeoData,
    acdb_geo_data,
    acdb_geo_data_group_codes,
)
from ezdxf.entities.layer import acdb_symbol_table_record
from ezdxf.lldxf.const import (
    DXF2000,
    DXF2010,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

CATCH = (ValueError, TypeError, AttributeError, DXFValueError)

APPID_R2000 = """0
APPID
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbRegAppTableRecord
2
TestApp
70
0
"""

GEODATA_R2010 = """0
GEODATA
5
0
330
DEAD
100
AcDbGeoData
90
2
330
70
70
2
10
0.0
20
0.0
30
0.0
11
0.0
21
0.0
31
0.0
40
1.0
91
1
41
1.0
92
1
210
0.0
220
0.0
230
1.0
12
0
22
1
95
3
141
1.0
294
0
142
0.0
143
0.0
301
COORDINATE_SYSTEM_DEFINITION
93
2
13
1.0
23
2.0
14
4.0
24
5.0
13
7.0
23
8.0
14
9.0
24
10.0
96
1
97
0
98
1
99
0
"""


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_appid_codes = _merge_codes(acdb_appid_group_codes)
merged_geodata_codes = _merge_codes(acdb_geo_data_group_codes)

APPID_NAMES = ["handle", "owner", "name", "flags"]
APPID_ATTRS = ["name", "flags"]

GEODATA_ATTRS = [
    "version", "block_record_handle", "coordinate_type", "design_point",
    "reference_point", "horizontal_unit_scale", "horizontal_units",
    "vertical_unit_scale", "vertical_units", "up_direction",
    "north_direction", "scale_estimation_method", "user_scale_factor",
    "sea_level_correction", "sea_level_elevation",
    "coordinate_projection_radius", "geo_rss_tag", "observation_from_tag",
    "observation_to_tag", "observation_coverage_tag",
]
GEODATA_NAMES = ["handle", "owner"] + GEODATA_ATTRS


def _build_schema(subclasses, names, remap=None) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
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
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = (remap or {}).get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def appid_schema() -> dict:
    return _build_schema([acdb_symbol_table_record, acdb_appid], APPID_NAMES)


def geodata_schema() -> dict:
    return _build_schema(
        [acdb_geo_data],
        GEODATA_NAMES,
        {"coordinate_type": "intrange:0:4", "scale_estimation_method": "intrange:0:5"},
    )


def appid_session(text, dxfattribs, steps) -> list:
    entity = (
        AppID.from_text(text)
        if text is not None
        else AppID.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {"ok": {"name": entity.dxf.name, "flags": entity.dxf.flags}}
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


def geodata_session(text, dxfattribs, meshdata, steps) -> list:
    if text is not None:
        entity = GeoData.from_text(text)
    else:
        entity = GeoData.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if meshdata is not None:
            entity.coordinate_system_definition = meshdata.get("csd", "")
            entity.source_vertices = [tuple(v) for v in meshdata.get("source", [])]
            entity.target_vertices = [tuple(v) for v in meshdata.get("target", [])]
            entity.faces = [tuple(f) for f in meshdata.get("faces", [])]
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "version": entity.dxf.version,
                            "coordinate_type": entity.dxf.coordinate_type,
                            "design_point": _freeze(entity.dxf.design_point),
                            "csd": entity.coordinate_system_definition,
                            "source": [[float(c) for c in v] for v in entity.source_vertices],
                            "target": [[float(c) for c in v] for v in entity.target_vertices],
                            "faces": [list(f) for f in entity.faces],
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
            else:
                raise AssertionError(f"unknown op: {op}")
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


APPID_GEODATA_CASES = [
    {
        "id": "appid-load-r2000",
        "ty": "appid",
        "dxftype": "APPID",
        "text": APPID_R2000,
        "dxfattribs": None,
        "meshdata": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "appid-new",
        "ty": "appid",
        "dxftype": "APPID",
        "text": None,
        "dxfattribs": {"name": "TestApp"},
        "meshdata": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "geodata-load-r2010",
        "ty": "geodata",
        "dxftype": "GEODATA",
        "text": GEODATA_R2010,
        "dxfattribs": None,
        "meshdata": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2010}],
    },
    {
        "id": "geodata-new-mesh",
        "ty": "geodata",
        "dxftype": "GEODATA",
        "text": None,
        "dxfattribs": {},
        "meshdata": {
            "csd": "COORD_SYS",
            "source": [[1, 2], [4, 5], [7, 8]],
            "target": [[1, 2], [4, 5], [7, 8]],
            "faces": [[0, 1, 0]],
        },
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2010}],
    },
]


def appid_geodata_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "appid":
        schema, mapping, attr_list, subs = (
            appid_schema(),
            merged_appid_codes,
            APPID_ATTRS,
            [
                {"marker": None, "attrs": []},
                {"marker": "AcDbSymbolTableRecord", "attrs": []},
                {"marker": "AcDbRegAppTableRecord", "attrs": APPID_ATTRS},
            ],
        )
    else:
        schema, mapping, attr_list, subs = (
            geodata_schema(),
            merged_geodata_codes,
            GEODATA_ATTRS,
            [
                {"marker": None, "attrs": []},
                {"marker": "AcDbGeoData", "attrs": GEODATA_ATTRS},
            ],
        )
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "marker": subs[-1]["marker"],
        "schema": schema,
        "mapping": {str(k): v for k, v in mapping.items()},
        "subclasses": subs,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "meshdata": case["meshdata"],
        "steps": case["steps"],
    }


def appid_geodata_session(case: dict) -> list:
    if case["ty"] == "appid":
        return appid_session(case["text"], case["dxfattribs"], case["steps"])
    return geodata_session(case["text"], case["dxfattribs"], case["meshdata"], case["steps"])


def test_rust_appid_geodata_match_python_oracle(tmp_path):
    for case in APPID_GEODATA_CASES:
        assert_parity(
            [appid_geodata_payload(case)],
            lambda c: appid_geodata_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
