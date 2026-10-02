# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_111 wrapped MTEXT (`DXFTagStorage`) defaults, predicates,
`graphic_properties()`, virtual entities and verbatim export vs Rust.
The exact upstream THE_KNOWN_UNKNOWN fixture is imported from test_111."""

from __future__ import annotations

import importlib.util
from pathlib import Path

from ezdxf.entities import DXFTagStorage, is_dxf_object, is_graphic_entity
from ezdxf.entities.dxfgfx import acdb_entity_group_codes
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tag, freeze_tags

_SRC = Path(__file__).resolve().parent.parent / "test_01_dxf_entities" / "test_111_unknown_dxf_entity.py"
_spec = importlib.util.spec_from_file_location("_upstream_test_111", _SRC)
_up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_up)

MAPPING = {str(k): v for k, v in acdb_entity_group_codes.items() if isinstance(v, str)}

NO_ENTITY = "0\nACAD_THING\n5\nAB\n330\n1F\n100\nAcDbThing\n70\n3\n"
PROXY = (
    "0\nMTEXT\n5\nAB\n330\n1F\n100\nAcDbEntity\n8\nL\n92\n4\n310\nABCD\n100\nAcDbMText\n1\nx\n"
)
LAYERS = "0\nMTEXT\n5\nAB\n330\n1F\n100\nAcDbEntity\n8\nL\n62\n3\n6\nDASHED\n100\nAcDbMText\n1\nx\n"

CASES = [
    {"id": "known_unknown", "ty": "storage", "text": _up.THE_KNOWN_UNKNOWN, "mapping": MAPPING},
    {"id": "no_entity", "ty": "storage", "text": NO_ENTITY, "mapping": MAPPING},
    {"id": "layers", "ty": "storage", "text": LAYERS, "mapping": MAPPING},
    {"id": "empty", "ty": "storage", "mapping": MAPPING},
]


def expected(c: dict):
    if "text" not in c:
        e = DXFTagStorage()
        return {
            "dxftype": None, "handle": None, "owner": None, "base0": None, "base1": None,
            "graphic": bool(is_graphic_entity(e)), "object": bool(is_dxf_object(e)),
            "graphic_properties": e.graphic_properties(),
            "virtual": len(list(e.virtual_entities())), "export": [],
        }
    e = DXFTagStorage.from_text(c["text"])
    collector = TagCollector()
    e.export_dxf(collector)
    try:
        virtual = len(list(e.virtual_entities()))
    except Exception:
        virtual = {"error": "Unsupported"}
    return {
        "dxftype": e.dxftype(),
        "handle": e.dxf.handle,
        "owner": e.dxf.owner,
        "base0": freeze_tag(e.base_class[0]),
        "base1": freeze_tag(e.base_class[1]),
        "graphic": bool(is_graphic_entity(e)),
        "object": bool(is_dxf_object(e)),
        "graphic_properties": e.graphic_properties(),
        "virtual": virtual,
        "export": freeze_tags(collector.tags),
    }


def test_wrapped_mtext_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-entity", "gfx_api_runner")
