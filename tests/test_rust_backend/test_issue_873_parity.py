# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: proxy graphic -> virtual entities -> EntityQuery scenarios of
test_issue_873 (circle with inverted normal) and test_812
(`DXFGraphicProxy(TAG_STORAGE)` virtual entities), Rust
`dxf_drawing::gfxproxy::DxfGraphicProxy::virtual_entities_from_proxy_graphic`
(runner `frontend_runner`, fn `proxy_virtual`).

The oracle result is the full canonical entity dump of every virtual entity, the
type list, the entity count and the first CIRCLE (query("CIRCLE").first).
"""

from __future__ import annotations

import pytest

pytest.importorskip("PIL")

from ezdxf.addons.drawing.gfxproxy import DXFGraphicProxy  # noqa: E402
from ezdxf.entities import factory  # noqa: E402
from ezdxf.lldxf.extendedtags import ExtendedTags  # noqa: E402
from ezdxf.lldxf.tags import Tags  # noqa: E402
from ezdxf.protocols import query_virtual_entities  # noqa: E402
from ezdxf.proxygraphic import ProxyGraphic  # noqa: E402
from ezdxf.query import EntityQuery  # noqa: E402

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import attribs_of
from .test_explode_transform_parity import dump_entity
from .test_proxygraphic_parity import T812, T873, const_of, storage_data

PKG, BIN = "dxf-drawing", "frontend_runner"


def data_873() -> bytes:
    return b"".join(t.value for t in Tags.from_text(const_of(T873, "TAGS")))


CASES = [
    {"id": "873", "fn": "proxy_virtual", "data": data_873().hex(), "dxfversion": "AC1015"},
    {"id": "812", "fn": "proxy_virtual", "data": storage_data().hex(), "dxfversion": "AC1015"},
    {"id": "empty", "fn": "proxy_virtual", "data": "", "dxfversion": "AC1015"},
]


def dump(entities):
    out = []
    for e in entities:
        d = dump_entity(e)
        if e.dxftype() == "POLYLINE":
            d["seqend"] = None if e.seqend is None else attribs_of(e.seqend)
        out.append(d)
    return out


def expected(c):
    if c["id"] == "812":
        tag_storage = factory.load(ExtendedTags.from_text(const_of(T812, "DXF_STORAGE")))
        proxy = DXFGraphicProxy(tag_storage)
        entities = list(query_virtual_entities(proxy))
    elif c["id"] == "873":
        entities = list(EntityQuery(ProxyGraphic(data_873()).virtual_entities()))
    else:
        entities = []
    return {"entities": dump(entities)}


def test_issue_873_and_812_proxy_virtual_entities(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)


def test_oracle_scenarios():
    entities = EntityQuery(ProxyGraphic(data_873()).virtual_entities())
    assert len(entities) == 22
    assert entities.query("CIRCLE").first.dxf.extrusion.isclose((0, 0, -1))
