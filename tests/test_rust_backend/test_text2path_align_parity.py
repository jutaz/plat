# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_814 ``TestMakePathsFromEntity`` alignment tests (``get_bbox``
fixture: path / paths / hatches) and ``TestExplode`` for stroke fonts and
``*monospace`` vs Rust (``dxf-addons5``).

The upstream tests use LiberationSans (TrueType, fontTools: not portable); the
same entities are measured here with the portable stroke fonts. ``explode`` is
``virtual_entities`` plus Python object lifecycle (``destroy``, ``add_entity``),
so the oracle asserts the lifecycle and the Rust count is compared with
``len(entities)`` (== ``len(layout)`` for a target layout, 4 without target).
"""

from __future__ import annotations

import pytest
from ezdxf import bbox as ezbbox
from ezdxf import path
from ezdxf.addons import text2path
from ezdxf.entities import Text
from ezdxf.enums import TextEntityAlignment
from ezdxf.fonts import fonts
from ezdxf.layouts import VirtualLayout

from ._bridge import assert_parity
from .test_text2path_entities_parity import TEST_FONTS, _CURRENT, make_entity, spec

PKG, BIN = "dxf-addons5", "addons5_runner"
KINDS = ("path", "paths", "hatches")


@pytest.fixture(autouse=True)
def _patch(monkeypatch):
    from .test_addons_text2path_parity import _font

    monkeypatch.setattr(text2path, "get_font", lambda name: _font(name))
    monkeypatch.setattr(fonts, "get_font_face", lambda name: name)
    monkeypatch.setattr(Text, "font_name", lambda self: _CURRENT["font"])


def _vec(v):
    return [float(v.x), float(v.y), float(v.z)]


def py_bbox(e, kind):
    if kind == "path":
        b = path.bbox([text2path.make_path_from_entity(e)], fast=True)
    elif kind == "paths":
        b = path.bbox(text2path.make_paths_from_entity(e), fast=True)
    else:
        b = ezbbox.extents(text2path.make_hatches_from_entity(e), fast=True)
    if not b.has_data:
        return {"has_data": False}
    return {"has_data": True, "min": _vec(b.extmin), "max": _vec(b.extmax)}


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        _CURRENT["font"] = a[0]["font"]
        e = make_entity(a[0])
        if fn == "align_bbox":
            return py_bbox(e, a[1])
        entities = text2path.explode(e, kind=a[1], target=VirtualLayout() if c["layout"] else None)
        assert e.is_alive is False
        return len(entities)
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}


def build_cases():
    cases = []

    def add(fn, *args, layout=False):
        cases.append({"id": f"{fn}:{len(cases)}", "fn": fn, "args": list(args), "layout": layout})

    for font in TEST_FONTS:
        base = {"font": font}
        entities = [
            spec("TEXT", "LEFT", height=1.5, **base),
            spec("TEXT", "LEFT", **base),
            spec("TEXT", "CENTER", align_point=[7, 7, 0], **base),
            spec("TEXT", "RIGHT", align_point=[7, 7, 0], **base),
            spec("j", "BOTTOM_CENTER", align_point=[7, 7, 0], **base),
            spec("X", "MIDDLE_CENTER", align_point=[7, 7, 0], **base),
            spec("X", "TOP_CENTER", align_point=[7, 7, 0], **base),
            spec("TEXT", "FIT", insert=[1, 0, 0], align_point=[3, 0, 0], height=1, **base),
            spec("TEXT", "ALIGNED", insert=[1, 0, 0], align_point=[3, 0, 0], height=1, **base),
            spec("TEXT", "MIDDLE_CENTER", align_point=[7, 7, 0], **base),
            spec("TEXT", "MIDDLE_CENTER", align_point=[7, 7, 0], rotation=90, **base),
        ]
        for e in entities:
            for kind in KINDS:
                add("align_bbox", e, kind)
        # test_explode_*: LWPOLYLINES (4) into a layout / into the void, and all kinds
        t = spec("TEXT", "LEFT", insert=[0, 0, 0], **base)
        for layout in (True, False):
            for kind in (4, 1, 2, 7, 0):
                add("explode_count", t, kind, layout=layout)
    return cases


def test_text2path_align_parity(tmp_path):
    cases = build_cases()
    by_id = {c["id"]: c for c in cases}
    assert_parity(cases, lambda c: expected(by_id[c["id"]]), tmp_path, PKG, BIN)


def test_explode_lifecycle_matches_upstream():
    # the upstream assertions, on a stroke font: layout membership and entity count
    _CURRENT["font"] = TEST_FONTS[0]
    e = make_entity(spec("TEST", "LEFT", insert=[0, 0, 0], font=TEST_FONTS[0]))
    layout = VirtualLayout()
    entities = text2path.explode(e, kind=text2path.Kind.LWPOLYLINES, target=layout)
    assert len(entities) == len(layout)
    assert e.is_alive is False
    e = make_entity(spec("TEST", "LEFT", insert=[0, 0, 0], font=TEST_FONTS[0]))
    assert e.get_layout() is None
    # upstream's 4 is the TrueType contour count of "TEST"; a stroke font has one per stroke
    want = len(text2path.virtual_entities(e, kind=text2path.Kind.LWPOLYLINES))
    assert len(text2path.explode(e, kind=text2path.Kind.LWPOLYLINES, target=None)) == want
