# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `drawing.gfxproxy.DXFGraphicProxy` (812) against Rust `dxf-drawing`.

Ported: dxftype passthrough, default layer "0", the proxy namespace being a
copy (layer changes do not touch the wrapped entity), `copy()` raising
CopyNotSupported, virtual entities via the wrapped entity's method / protocol
or empty.

NOT ported:
- the TAG_STORAGE proxy-graphic case of test_812 (virtual entities decoded from
  proxy graphic data): needs `ezdxf.proxygraphic.ProxyGraphic`, which has no
  Rust implementation anywhere in the workspace (grep of rust/crates finds none).
- Frontend (811a) and RenderContext (810) are not covered by this file; they
  need entity-to-path rendering, layer tables and the render pipeline in Rust,
  which do not exist yet.
Python is the oracle.
"""

from __future__ import annotations

import pytest

pytest.importorskip("PIL")

from ezdxf.addons.drawing.gfxproxy import DXFGraphicProxy  # noqa: E402
from ezdxf.entities import DXFObject  # noqa: E402
from ezdxf.entities.copy import CopyNotSupported  # noqa: E402
from ezdxf.protocols import query_virtual_entities  # noqa: E402

from ._bridge import assert_parity

PKG, BIN = "dxf-drawing", "drawing_runner"

ENTITIES = [0, 2, 3]


class FakeObject(DXFObject):
    DXFTYPE = "FAKE_OBJECT"


class VirtualEntitiesMethod(DXFObject):
    DXFTYPE = "VE_METHOD"

    def virtual_entities(self):
        return ENTITIES


class VirtualEntitiesProtocol(DXFObject):
    DXFTYPE = "VE_PROTOCOL"

    def __virtual_entities__(self):
        return ENTITIES


KINDS = {"none": FakeObject, "method": VirtualEntitiesMethod, "protocol": VirtualEntitiesProtocol}
CASES: list[dict] = []


def case(kind, new_layer=None):
    CASES.append({
        "id": f"proxy:{len(CASES)}",
        "fn": "proxy",
        "args": [kind, KINDS[kind].DXFTYPE, None, new_layer, ENTITIES if kind != "none" else []],
    })


case("none")
case("none", "TEST")
case("method")
case("method", "L")
case("protocol")
case("protocol", "L")


def expected(c):
    kind, _, _, new_layer, _ = c["args"]
    entity = KINDS[kind]()
    proxy = DXFGraphicProxy(entity)
    before = proxy.dxf.layer
    if new_layer is not None:
        proxy.dxf.layer = new_layer
    try:
        proxy.copy()
        err = ""
    except CopyNotSupported:
        err = "CopyNotSupported"
    wrapped = entity.dxf.layer if entity.dxf.hasattr("layer") else None
    return [proxy.dxftype(), before, proxy.dxf.layer, wrapped, err,
            list(query_virtual_entities(proxy))]


def test_graphic_proxy_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
