# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.MTextExplode (mtxpl) against Rust, with the ``*monospace`` font.

Both sides measure words with ``MonospaceFont`` (the oracle by patching
``fonts.find_font_file_name``/``fonts.make_font``/``mtxpl.get_font_face``, the
Rust side natively), so the whole pipeline is compared bit-for-bit: MTEXT
parser -> AbstractMTextRenderer.layout_engine -> tools.text_layout ->
renderers -> TEXT/LINE/LWPOLYLINE/SOLID entities (attributes after
``transform(mtext.ucs().matrix)``, in creation order) plus the required
text styles.

Not covered: TrueType/SHX/LFF glyph metrics (the Rust workspace has no
TrueType cmap/hmtx reader or font cache, so ``MTextExplode`` with real fonts,
e.g. test_issue_749's "DejaVuSansCondensed.ttf" wrap, depends on the machine's
font set) and ``finalize()`` (writes Textstyle table entries, a document
operation; the required style names/faces are compared instead).
"""

from __future__ import annotations

import ezdxf
import pytest
from ezdxf.addons import MTextExplode
from ezdxf.addons import mtxpl
from ezdxf.entities.mtext import MTextColumns
from ezdxf.fonts import fonts
from ezdxf.tools import text as text_tools

from ._bridge import assert_parity

PKG = "dxf-addons4"
BIN = "addons4_runner"
DEFAULT_FACE = fonts.FontFace(family="Test", style="Regular", weight=400)


@pytest.fixture(autouse=True)
def monospace(monkeypatch):
    monkeypatch.setattr(fonts, "find_font_file_name", lambda face: fonts.MONOSPACE)
    monkeypatch.setattr(
        fonts,
        "make_font",
        lambda name, cap_height, width_factor=1.0: fonts.MonospaceFont(cap_height, width_factor),
    )
    monkeypatch.setattr(
        mtxpl,
        "get_font_face",
        lambda mtext, doc=None: DEFAULT_FACE,
    )


def vec(v):
    return [float(x) for x in v]


def entity_record(e):
    dxf = {}
    for k, v in e.dxf.all_existing_dxf_attribs().items():
        if k in ("handle", "owner"):
            continue
        dxf[k] = vec(v) if hasattr(v, "x") else v
    if e.dxftype() == "LWPOLYLINE":
        dxf["points"] = [list(map(float, p)) for p in e.get_points("xyseb")]
    return {"type": e.dxftype(), "dxf": dxf}


def oracle(spec):
    doc = ezdxf.new("R2000")
    st = doc.styles.get("Standard")
    st.dxf.width = spec.get("style_width", 1.0)
    st.dxf.oblique = spec.get("style_oblique", 0.0)
    msp = doc.modelspace()
    attribs = {
        "char_height": spec["char_height"],
        "layer": spec.get("layer", "0"),
        "color": spec.get("color", 256),
    }
    for k in (
        "attachment_point", "width", "insert", "rotation", "extrusion", "true_color",
        "line_spacing_factor", "bg_fill", "bg_fill_color", "bg_fill_true_color", "box_fill_scale",
    ):
        if k in spec:
            attribs[k] = spec[k]
    mtext = msp.add_mtext(spec["content"], dxfattribs=attribs)
    if "columns" in spec:
        c = spec["columns"]
        cols = MTextColumns()
        cols.count = c["count"]
        cols.width = c["width"]
        cols.gutter_width = c["gutter_width"]
        cols.defined_height = c.get("defined_height", 0.0)
        cols.heights = list(c.get("heights", []))
        cols.auto_height = False
        mtext.setup_columns(cols)
    ex = MTextExplode(msp)
    ex.explode(mtext)
    ents = [entity_record(e) for e in msp]
    styles = {
        n: [f.family, f.is_italic, f.is_bold] for n, f in ex._required_text_styles.items()
    }
    return {"entities": ents, "styles": styles}


def norm_expected(c):
    try:
        return oracle(c["args"][0])
    except Exception as e:  # the exception type name is the contract
        return {"error": type(e).__name__}


CASES: list[dict] = []


def case(content, **kw):
    spec = {"content": content, "char_height": 2.5, "font_face": {"family": "Test", "style": "Regular", "weight": 400}}
    spec.update(kw)
    CASES.append({"id": f"x:{len(CASES)}", "fn": "mtxpl_explode", "args": [spec]})


case("Hello World")
case("one two three four five six seven eight nine ten", width=20)
case("A\\PB\\P\\PC")
case("a b c", attachment_point=5, insert=[3, 4, 0], rotation=30)
for ap in range(1, 10):
    case("alpha beta\\Pgamma delta epsilon", attachment_point=ap, width=18, insert=[1, 2, 0])
case("{\\Ufoo}\\Lunder\\lline \\Ostrike\\o \\Koverline\\k plain")
case("\\Lunder{\\Cc1;red}\\l", color=3)
case("x\\S1/2;y \\S1^2; \\S3#4;")
case("tab\\Pa^Ib^Ic", width=40)
case("\\pxt3,c6,r9;t1^It2^It3^It4", width=60)
case("\\pi2,l4,r2,qj;justified text that wraps around a few times in this column ok", width=30)
case("\\pqc;centered\\P\\pqr;right\\P\\pql;left", width=30)
case("\\H2x;big \\H0.5;small \\W2;wide \\Q15;oblique", width=50)
case("\\fArial|b1|i1;bold italic \\fCourier|b0|i0;plain", width=50)
case("\\C1;red \\c255;true", layer="MYL", color=5)
case("nbsp~test one two", width=10)
case("c1\\Nc2\\Nc3", columns={"count": 3, "width": 10, "gutter_width": 2, "defined_height": 6})
case("a b c d e f g h i j k l m n o p", columns={"count": 2, "width": 8, "gutter_width": 1, "defined_height": 5})
case("a b c d e f", columns={"count": 2, "width": 8, "gutter_width": 1, "heights": [4.0, 5.0]})
case("bg", bg_fill=1, bg_fill_color=3, width=10)
case("bg", bg_fill=1, bg_fill_true_color=0x123456, box_fill_scale=2.0, width=10)
case("frame", bg_fill=16, width=10)
case("both", bg_fill=17, bg_fill_color=2, width=10, extrusion=[0, 0, 1])
case("canvas", bg_fill=3, width=10)
case("scaled", char_height=1.0, line_spacing_factor=2.0, style_width=0.8, style_oblique=12.0)
case("mirror y", extrusion=[0, 0, -1], insert=[1, 2, 3])
case("tilted", extrusion=[1, 1, 1], insert=[1, 2, 3], rotation=20)
case("", width=5)
case("\\P\\P")
case("true", true_color=0xFF8800)
case("bad", attachment_point=0)
case("zero height", char_height=0.0)
case("ünïcode wörds", width=12)


def test_mtxpl_explode_matches_python(tmp_path):
    assert_parity(CASES, norm_expected, tmp_path, PKG, BIN)
