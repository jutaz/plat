# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: entity level functions of ``ezdxf.addons.text2path`` (test_814)
for stroke fonts and ``*monospace`` vs Rust (``dxf-addons5``).

Covers ``check_entity_type``, ``make_path_from_entity``,
``make_paths_from_entity``, ``make_hatches_from_entity`` (unlike the string
variant, it builds hatches from the paths for stroke fonts too) and
``virtual_entities`` (which ``explode`` wraps; its destroy/add-to-layout
bookkeeping is Python object lifecycle only) for TEXT and ATTRIB. Created entities are compared as attribute dumps.

The font name of the text style is replaced by a stroke font file name
(``Text.font_name`` and ``fonts.get_font_face`` are patched, as in
``test_addons_text2path_parity``). Only TrueType based test_814 cases are not
portable (fontTools).
"""

from __future__ import annotations

import pytest
from ezdxf.addons import text2path
from ezdxf.entities import Attrib, Hatch, Text
from ezdxf.enums import TextEntityAlignment
from ezdxf.fonts import fonts

from ._bridge import assert_parity
from .test_addons_text2path_parity import FONTS, _font
from .test_path_entity_convert_parity import entity_dump
from .test_addons_text2path_parity import path_json

PKG, BIN = "dxf-addons5", "addons5_runner"
TEST_FONTS = [f for f in FONTS if f.endswith(".lff") or f == fonts.MONOSPACE][:2] + [f for f in FONTS if f.endswith(".shx")][:1]
ALIGNS = [a.name for a in TextEntityAlignment]
_CURRENT = {"font": ""}


@pytest.fixture(autouse=True)
def _patch(monkeypatch):
    monkeypatch.setattr(text2path, "get_font", lambda name: _font(name))
    monkeypatch.setattr(fonts, "get_font_face", lambda name: name)
    monkeypatch.setattr(Text, "font_name", lambda self: _CURRENT["font"])


def make_entity(spec: dict):
    cls = Attrib if spec["type"] == "ATTRIB" else Text
    attribs = {k: spec[k] for k in ("text", "height", "rotation", "width", "oblique", "extrusion", "insert") if k in spec}
    e = cls.new(dxfattribs=attribs)
    if "halign" in spec:
        e.dxf.halign = spec["halign"]
    if "valign" in spec:
        e.dxf.valign = spec["valign"]
    if "align_point" in spec:
        e.dxf.align_point = spec["align_point"]
    if "flags" in spec:
        e.dxf.text_generation_flag = spec["flags"]
    for k, val in spec.get("graphic", {}).items():
        e.dxf.set(k, val)
    return e


def spec(text="TEXT", align="LEFT", type="TEXT", **kw):
    h, v = text2path.MAP_TEXT_ENUM_TO_ALIGN_FLAGS[TextEntityAlignment[align]]
    d = {"type": type, "text": text, "halign": h, "valign": v, "insert": [7, 7, 0]}
    d.update(kw)
    return d


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "check_entity_type":
            text2path.check_entity_type(None if a[0] is None else Hatch() if a[0] == "HATCH" else Text())
            return None
        _CURRENT["font"] = a[0]["font"]
        e = make_entity(a[0])
        if fn == "make_path_from_entity":
            return path_json(text2path.make_path_from_entity(e))
        if fn == "make_paths_from_entity":
            return [path_json(p) for p in text2path.make_paths_from_entity(e)]
        if fn == "make_hatches_from_entity":
            return [entity_dump(h) for h in text2path.make_hatches_from_entity(e)]
        return [entity_dump(x) for x in text2path.virtual_entities(e, kind=a[1])]
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}


def build_cases():
    cases = []

    def add(fn, *args):
        cases.append({"id": f"{fn}:{len(cases)}", "fn": fn, "args": list(args)})

    add("check_entity_type", None)
    add("check_entity_type", "HATCH")
    add("check_entity_type", "TEXT")
    for font in TEST_FONTS:
        base = {"font": font}
        for align in ALIGNS:
            p = spec("TEXT", align, height=1.5, **base)
            if align in ("FIT", "ALIGNED"):
                p["align_point"] = [9, 7, 0]
            elif align != "LEFT":
                p["align_point"] = [7, 7, 0]
            for fn in ("make_path_from_entity", "make_paths_from_entity"):
                add(fn, p)
            add("virtual_entities", p, 1 + 2 + 4)
        variants = [
            spec("j", "BOTTOM_CENTER", align_point=[7, 7, 0], **base),
            spec("X", "TOP_CENTER", align_point=[7, 7, 0], **base),
            spec("TEXT", "LEFT", rotation=90, **base),
            spec("TEXT", "LEFT", rotation=33.0, width=0.7, oblique=15.0, **base),
            spec("TEXT", "LEFT", flags=2, **base),
            spec("TEXT", "LEFT", flags=4, **base),
            spec("TEXT", "LEFT", flags=6, **base),
            spec("TEXT", "LEFT", extrusion=[0, 1, 0], **base),
            spec("TEXT", "LEFT", extrusion=[1, 1, 1], insert=[1, 2, 3], **base),
            spec("TEXT", "LEFT", extrusion=[0, 0, -1], **base),
            spec("TEXT", "LEFT", extrusion=[0, 0, 0], **base),
            spec("ATTRIB", "LEFT", type="ATTRIB", **base),
            spec("%%uHello%%d", "LEFT", **base),
            spec("^Jx", "LEFT", **base),
            spec("", "LEFT", **base),
            spec("TEXT", "LEFT", graphic={"layer": "L1", "color": 3, "linetype": "DASHED", "lineweight": 25, "ltscale": 2.0}, **base),
            spec("TEXT", "LEFT", graphic={"true_color": 0xFF0000, "transparency": 0x2000040}, **base),
        ]
        for v in variants:
            for fn in ("make_path_from_entity", "make_paths_from_entity", "make_hatches_from_entity"):
                add(fn, v)
            for kind in (0, 1, 2, 4, 3, 5, 6, 7):
                add("virtual_entities", v, kind)
        add("make_hatches_from_entity", spec("TEXT", "CENTER", align_point=[7, 7, 0], **base))
        add("virtual_entities", spec("TEXT", "ALIGNED", align_point=[7, 7, 0], **base), 7)
    return cases


def test_text2path_entities_parity(tmp_path):
    cases = build_cases()
    by_id = {c["id"]: c for c in cases}
    assert_parity(cases, lambda c: expected(by_id[c["id"]]), tmp_path, PKG, BIN)
