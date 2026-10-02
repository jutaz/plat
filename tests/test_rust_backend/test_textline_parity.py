# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TextLine, text_wrap, unified_alignment, is_text_vertical_stacked and
estimate_mtext_content_extents (test_514) against Rust.

Only the `MonospaceFont` path is covered; TrueType metrics depend on system
fonts and are not portable. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import pytest

import ezdxf
from ezdxf.entities import Attrib
from ezdxf.enums import TextEntityAlignment
from ezdxf.fonts import fonts
from ezdxf.math import Vec3
from ezdxf.tools import text as t

from ._bridge import assert_parity

PKG, BIN = "dxf-entity", "text_bbox_runner"
CASES: list[dict] = []


def case(fn: str, **kw) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, **kw})


ALIGN_NAMES = {a.name: a for a in TextEntityAlignment}

for text in ("", "abc", "Hello World", "x" * 17):
    for cap, wf in ((2.5, 1.0), (1.0, 0.5), (3.0, 2.0)):
        base = {"text": text, "cap": cap, "wf": wf}
        case("tl_dims", **base)
        for al in ("LEFT", "FIT", "ALIGNED", "CENTER"):
            case("tl_dims", **base, align=al, p1=[1, 1, 0], p2=[11, 6, 0])
        for ha in (0, 1, 2):
            for va in (0, 1, 2, 3, 4):
                case("tl_baseline", **base, insert=[3, 4, 1], halign=ha, valign=va,
                     angle=0.7, scale=[1.5, -2])
                case("tl_corner", **base, insert=[3, 4, 1], halign=ha, valign=va,
                     angle=0.0, scale=[1, 1], oblique=0.3)
        case("tl_corner", **base, insert=[0, 0, 0], halign=1, valign=2, angle=1.2,
             scale=[1, 1], oblique=0, align="ALIGNED", p1=[0, 0, 0], p2=[5, 5, 0])
        case("tl_corner", **base, insert=[0, 0, 0], halign=2, valign=3, angle=0,
             scale=[2, 2], oblique=-0.4, align="FIT", p1=[0, 0, 0], p2=[7, 0, 0])

case("tl_transform", vertices=[[0, 0], [1, 0], [1, 1]], insert=[0, 0, 0],
     shift=[0, 0], rotation=0, scale=[1, 1], oblique=0)
case("tl_transform", vertices=[[0, 0], [1, 0], [1, 1]], insert=[1, 2, 3],
     shift=[-1, -2], rotation=0.5, scale=[2, 3], oblique=0.2)
case("tl_transform", vertices=[[1, 2, 5]], insert=[0, 0, 0], shift=[0, 0],
     rotation=3.0, scale=[1, 1], oblique=0)
case("tl_transform", vertices=[], insert=[0, 0, 0], shift=[0, 0], rotation=0,
     scale=[1, 1], oblique=0)

WRAP_TEXTS = [
    "",
    "   ",
    "one",
    "one two three four five",
    "one\ntwo\n\nthree",
    "  leading spaces and trailing  ",
    "averyveryverylongwordthatdoesnotfit short",
    "a b c d e f g h i j k l",
    "line one is long enough to wrap\nshort\nanother quite long line here",
    "tab\tseparated\twords here",
    "\n\nstart with newlines",
]
for s in WRAP_TEXTS:
    for bw in (None, 0.0, 5.0, 10.0, 25.0, 100.0):
        case("text_wrap", text=s, box_width=bw, cap=1.0, wf=1.0)

for dxftype in ("TEXT", "ATTRIB", "ATTDEF"):
    for ha in range(0, 6):
        for va in range(0, 4):
            case("unified", dxftype=dxftype, halign=ha, valign=va)
for ap in range(0, 11):
    case("unified", dxftype="MTEXT", attachment_point=ap)
for dxftype in ("LINE", "CIRCLE", "INSERT"):
    case("unified", dxftype=dxftype)

for dxftype in ("TEXT", "MTEXT", "ATTRIB", "ATTDEF", "LINE", "CIRCLE", "INSERT"):
    for stacked in (False, True):
        for doc in (True, False):
            case("vstack", dxftype=dxftype, stacked=stacked, doc=doc, style="Standard")
case("vstack", dxftype="TEXT", stacked=True, doc=True, style="MISSING")

EST = [
    "", "abc", "abc\\Pdef", "short\\Pa much longer second line", "{\\H2;grouped} x",
    "word " * 20, "\\P\\P", "tab\\tx", "\\N column break",
]
for s in EST:
    for col in (0.0, 5.0, 12.5):
        for ls in (1.0, 1.5):
            for safety in (1.0, 1.01, 1.5):
                case("estimate", content=s, cap=2.5, wf=1.0, column_width=col,
                     line_spacing=ls, safety=safety)


def _font(c: dict):
    return fonts.MonospaceFont(c["cap"], c["wf"])


def _v(v):
    return [v.x, v.y, v.z]


def _line(c: dict) -> t.TextLine:
    tl = t.TextLine(c["text"], _font(c))
    if "align" in c:
        tl.stretch(ALIGN_NAMES[c["align"]], Vec3(c["p1"]), Vec3(c["p2"]))
    return tl


def _fm(m):
    return [m.baseline, m.cap_height, m.x_height, m.descender_height]


class _E:
    def __init__(self, dxftype, **dxf):
        self._t = dxftype
        self.dxf = type("D", (), dxf)()

    def dxftype(self):
        return self._t


def _vstack(c: dict):
    doc = ezdxf.new()
    style = doc.styles.get("Standard")
    style.is_vertical_stacked = c["stacked"]
    layout = doc.modelspace()
    kw = {
        "TEXT": lambda: layout.add_text("x", dxfattribs={"style": c.get("style", "Standard")}),
        "MTEXT": lambda: layout.add_mtext("x", dxfattribs={"style": c.get("style", "Standard")}),
        "ATTRIB": lambda: Attrib.new(doc=doc),
        "ATTDEF": lambda: layout.add_attdef("T", (0, 0)),
        "LINE": lambda: layout.add_line((0, 0), (1, 0)),
        "CIRCLE": lambda: layout.add_circle((0, 0), 1),
        "INSERT": lambda: layout.add_blockref("none", (0, 0)),
    }
    e = kw[c["dxftype"]]()
    if c["dxftype"] in ("ATTRIB", "ATTDEF"):
        e.dxf.style = c.get("style", "Standard")
    if not c["doc"]:
        e.doc = None
    return t.is_text_vertical_stacked(e)


def _vstack_case(c: dict):
    return _vstack(c)


def expected(c: dict):
    fn = c["fn"]
    try:
        if fn == "tl_dims":
            tl = _line(c)
            return [tl.width, tl.height]
        if fn == "tl_baseline":
            tl = _line(c)
            return [_v(v) for v in tl.baseline_vertices(
                c["insert"], c["halign"], c["valign"], c["angle"], tuple(c["scale"]))]
        if fn == "tl_corner":
            tl = _line(c)
            return [_v(v) for v in tl.corner_vertices(
                c["insert"], c["halign"], c["valign"], c["angle"], tuple(c["scale"]),
                c["oblique"])]
        if fn == "tl_transform":
            return [_v(v) for v in t.TextLine.transform_2d(
                c["vertices"], c["insert"], tuple(c["shift"]), c["rotation"],
                tuple(c["scale"]), c["oblique"])]
        if fn == "text_wrap":
            f = _font(c)
            return t.text_wrap(c["text"], c["box_width"], f.text_width)
        if fn == "unified":
            e = _E(c["dxftype"], **{k: c[k] for k in ("halign", "valign", "attachment_point") if k in c})
            return list(t.unified_alignment(e))
        if fn == "vstack":
            return _vstack(c)
        if fn == "estimate":
            t.set_estimation_safety_factor(c["safety"])
            try:
                return list(t.estimate_mtext_content_extents(
                    c["content"], _font(c), c["column_width"], c["line_spacing"]))
            finally:
                t.reset_estimation_safety_factor()
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def test_textline_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
