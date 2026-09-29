# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACAD_PROXY_ENTITY behavior evaluated against Rust.

Scoped to ACAD_PROXY_ENTITY: the AcDbProxyEntity subclass (index 2,
marker literally "AcDbProxyEntity") rides through as opaque side
storage (verbatim triples incl. binary 310/311 tags), proxy_graphic
extracts the 92/160-length + 310 graphic run, export re-emits the
stored subclass verbatim after AcDbEntity with XDATA last, fresh
entities carry no subclass, R2000 minimum version gate. Python
`ACADProxyEntity` is the oracle. No transform, no
virtual_entities/explode (need documents).
"""

from __future__ import annotations

import pytest

from ezdxf.entities import ACADProxyEntity
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.lldxf.const import (
    DXF2000,
    DXF2013,
    DXF12,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbProxyEntity"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_proxy_codes = _merge_codes(acdb_entity_group_codes)

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

PROXY_NAMES = ["handle", "owner"] + ENTITY_ATTRS


def proxy_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity)
    schema = {}
    for name in PROXY_NAMES:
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
        default = dxfattrib.default
        if hasattr(default, "x"):
            default = [default.x, default.y] + (
                [default.z] if hasattr(default, "z") else []
            )
        schema[name] = {
            "code": dxfattrib.code,
            "default": default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def proxy_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = ACADProxyEntity.from_text(text)
    else:
        entity = ACADProxyEntity.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                raw = entity.acdb_proxy_entity
                graphic = entity.proxy_graphic
                results.append(
                    {
                        "ok": {
                            "has_proxy_graphic": graphic is not None,
                            "proxy_graphic_len": len(graphic) if graphic else 0,
                            "n_raw": len(raw) if raw is not None else 0,
                            "raw": [] if raw is None else freeze_tags(raw),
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
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


# Full AEC_DOOR fixture from test_252_acad_proxy_entity.py (graphic run
# 160/310 intact).
PROXY_WITH_GRAPHIC = """0
ACAD_PROXY_ENTITY
  5
59D
330
1F
100
AcDbEntity
  8
fire door - 60 mins
100
AcDbProxyEntity
 90
498
 91
518
 71
33
 97
155
 70
0
160
728
310
D80200000D0000000C00000010000000050000000C0000000E000000000100000C00000012000000FF7F0000100000002200000000000000000000000C00000010000000050000000C00000012000000000000000C0000000E000000010000006C00000007000000040000008705D40EB308C2404F852AD01EBFC340000000
310
0000000000188DCA03B308C240BF872AD01EA6C34000000000000000003988CA03B33AC240E19617BA1EA6C3400000000000000000A800D40EB33AC240719417BA1EBFC34000000000000000006C000000070000000400000043041686B408C2407A322AD01E11C7400000000000000000B27C1F91B408C2400A302AD01E2A
310
C7400000000000000000D3771F91B43AC2402C3F17BA1E2AC740000000000000000064FF1586B43AC2409C4117BA1E11C74000000000000000006400000004000000A800D40EB33AC240719417BA1EBFC34000000000000000000000000000908A4000000000000000000000000000000000010000000000F0BFD0A43C4F34
310
41DC3EADE1FCFFFFFFEF3F0000000000000000182D4454FB21F93F00000000640000000400000064FF1586B43AC2409C4117BA1E11C74000000000000000000000000000908A4000000000000000000000000000000000010000000000F03FD0A43C4F3441DCBEADE1FCFFFFFFEFBF0000000000000000182D4454FB21F93F
310
000000006C0000000700000004000000A800D40EB33AC240719417BA1EBFC3400000000000000000A36A8A18B33AC2404D9217BA1ED5C340000000000000000038418A18B3E3C340EE9276FE1DD5C34000000000000000003DD7D30EB3E3C340139576FE1DBFC34000000000000000006C000000070000000400000064FF15
310
86B43AC2409C4117BA1E11C740000000000000000069955F7CB43AC240C14317BA1EFBC6400000000000000000FE6B5F7CB4E3C340634476FE1DFBC6400000000000000000F9D51586B4E3C3403E4276FE1D11C7400000000000000000
162
626
311
9267B00330036003200330045003400450032002D0043003200360044002D0034004500300041002D0041004400370042002D003500340033004500420032003400360046003000450035007D00A80
161
1103
310
5430B80950542012A00C46E501D984612017F0E55A03D4D86811A148789E6883B87C56F0FE7FFFFFF79FC56F0FE7FFFFFF79F9A148789E6883B97D52A8000000000004138800000000000204FA000000000001810480A8000000000000092800000000000603920202A8696AA0A8205B88A82A0A82059E206A82A0A8400000
310
000002047A04A82A0A82A0
360
5A1
340
457
 94
0
1001
ACAD
1000
AcRTDxfName
1000
AEC_DOOR
1000
AcRTDxfName
1000
AEC_DOOR
1000
AcRTDxfName
1000
AEC_DOOR
"""


def _strip_graphic_run(text: str) -> str:
    """Drop the 160 length tag plus its six following 310 tags."""
    lines = text.splitlines()
    start = lines.index("160")  # group-code line; drop code+value and 6x(310+hex)
    return "\n".join(lines[:start] + lines[start + 2 * 7 :]) + "\n"


PROXY_WITHOUT_GRAPHIC = _strip_graphic_run(PROXY_WITH_GRAPHIC)

ACAD_PROXY_CASES = [
    {
        "id": "load-graphic",
        "ty": "acad_proxy",
        "dxftype": "ACAD_PROXY_ENTITY",
        "text": PROXY_WITH_GRAPHIC,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2013},
            {"op": "export", "writer_version": DXF2000},
            {"op": "export", "writer_version": DXF12},
        ],
    },
    {
        "id": "load-no-graphic",
        "ty": "acad_proxy",
        "dxftype": "ACAD_PROXY_ENTITY",
        "text": PROXY_WITHOUT_GRAPHIC,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2013},
        ],
    },
    {
        "id": "new-fresh",
        "ty": "acad_proxy",
        "dxftype": "ACAD_PROXY_ENTITY",
        "text": None,
        "dxfattribs": {},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2013},
        ],
    },
]


def proxy_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "acad_proxy",
        "dxftype": case["dxftype"],
        "marker": SUBCLASS_MARKER,
        "schema": proxy_schema(),
        "mapping": {str(k): v for k, v in merged_proxy_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_acad_proxy_matches_python_oracle(tmp_path):
    for case in ACAD_PROXY_CASES:
        assert_parity(
            [proxy_payload(case)],
            lambda c: proxy_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
