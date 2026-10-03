# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TrueType TEXT/MTEXT of `ezdxf.addons.drawing.frontend.Frontend` (fontTools glyph
outlines and metrics) against Rust `dxf_drawing::frontend` (runner `frontend_runner`,
glyphs from `dxf_fonts::ttf`).

Both sides use the SAME pinned font file (``rust/crates/dxf-fonts/data/DejaVuSans.ttf``),
never the system font scan: the oracle runs against a fresh ``FontManager`` that only knows
the pinned file plus the stroke fonts, its ``dumps()`` is handed to Rust as the scene key
``font_cache`` (Rust does not scan TrueType faces).  Python is the live oracle; records of
the basic backend (flattened filled polygons) and the path backend (filled paths) compare.

Un-gated from the earlier "Not ported" note of test_drawing_frontend_draw_parity.py:
- 811a ``test_2d_text`` / ``test_mtext`` (style "DEJAVU" -> DejaVuSans.ttf),
- 811b ``test_2d_text_as_filled_paths`` (the Recorder only replays what the frontend draws, so
  the frontend records compared here are the same data),
- complex MTEXT (inline codes, columns, style width/oblique), alignments, mirrored text,
  fit/aligned text, ATTRIB with a TrueType style and the default face (``get_font_face("")``
  = the fallback TrueType font of the manager).

Not compared: nothing from 811a/811b is skipped; the upstream tests only differ from these
cases by the system font lookup, which is replaced by the pinned file here.
"""

from __future__ import annotations

import json
from unittest import mock

import pytest

pytest.importorskip("PIL")  # ezdxf.addons.drawing imports PIL
pytest.importorskip("fontTools")

from ezdxf.addons.drawing.config import Configuration  # noqa: E402
from ezdxf.addons.drawing.frontend import Frontend  # noqa: E402
from ezdxf.addons.drawing.properties import RenderContext  # noqa: E402
from ezdxf.fonts import fonts  # noqa: E402
from ezdxf.fonts.font_manager import FontManager  # noqa: E402

from ._bridge import REPO_ROOT, assert_parity  # noqa: E402
from .test_drawing_frontend_draw_parity import (  # noqa: E402
    BIN,
    PKG,
    STROKE_DIR,
    BasicRec,
    PathRec,
    V,
    build_doc,
    dump_blocks,
    ent,
)
from .test_explode_transform_parity import build_entity, dump_entity  # noqa: E402

DATA_DIR = REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "data"
STYLES = {
    "DEJAVU": ("DejaVuSans.ttf", 1.0, 0.0),
    "DEJAVU_WIDE": ("DejaVuSans.ttf", 0.8, 0.0),
    "DEJAVU_OBL": ("DejaVuSans.ttf", 1.0, 15.0),
    "ISO": ("iso3098.lff", 1.0, 0.0),
}

CASES: list[dict] = []
PREP: dict[str, tuple] = {}
_MANAGER: list[FontManager] = []


def pinned_manager() -> FontManager:
    if not _MANAGER:
        m = FontManager()
        m.scan_folder(DATA_DIR)
        m.scan_folder(STROKE_DIR)
        _MANAGER.append(m)
    return _MANAGER[0]


def oracle_env():
    """Fresh font manager + glyph caches: nothing from the system font scan is used."""
    stack = [
        mock.patch.object(fonts, "font_manager", pinned_manager()),
        mock.patch.object(fonts._CachedFont, "_glyph_caches", {}),
    ]
    return stack


class Env:
    def __enter__(self):
        self.patches = oracle_env()
        for p in self.patches:
            p.start()
        return self

    def __exit__(self, *exc):
        for p in reversed(self.patches):
            p.stop()


def prepare(name, r, path_backend):
    with Env():
        doc = build_doc(r)
        for sname, (font, width, oblique) in STYLES.items():
            st = doc.styles.add(sname, font=font)
            st.dxf.width = width
            st.dxf.oblique = oblique
        layout = doc.layout("Model")
        specs = []
        for s in r["entities"]:
            e = build_entity(s)
            layout.add_entity(e)
            spec = dump_entity(e)
            spec["handle"] = e.dxf.handle
            specs.append(spec)
        ctx = RenderContext(doc)
        ctx.set_current_layout(layout)
        layers = {
            k: {
                "color": lp.color,
                "pen": lp.pen,
                "lineweight": lp.lineweight,
                "visible": lp.is_visible,
                "linetype_name": lp.linetype_name,
                "linetype_pattern": list(lp.linetype_pattern),
                "aci7": lp.has_aci_color_7,
            }
            for k, lp in ctx.layers.items()
        }
        lay = ctx.current_layout_properties
        scene = {
            "layout": True,
            "path_backend": path_backend,
            "config": {"pdmode": 0, "pdsize": 1.0, "show_defpoints": False},
            "layers": layers,
            "patterns": {k: list(v) for k, v in ctx.line_pattern.items()},
            "ltscale": ctx.linetype_scale,
            "fg": lay.default_color,
            "bg": lay.background_color,
            "xclipframe": 2,
            "blocks": dump_blocks(doc, []),
            "overrides": [],
            "exclude": [],
            "font_cache": pinned_manager().dumps(),
            "styles": {k: {"font": v[0], "width": v[1], "oblique": v[2]} for k, v in STYLES.items()},
            "default_font": "DejaVuSans.ttf",
        }
    cid = f"{name}:{'path' if path_backend else 'basic'}:{len(CASES)}"
    CASES.append({"id": cid, "scene": scene, "entities": specs})
    PREP[cid] = (doc, layout, path_backend)


def case(name, **r):
    for path_backend in (False, True):
        prepare(name, r, path_backend)


def expected(c):
    doc, layout, path_backend = PREP[c["id"]]
    out = PathRec() if path_backend else BasicRec()
    with Env():
        fe = Frontend(RenderContext(doc), out, Configuration())
        fe.draw_layout(layout)
    return json.loads(json.dumps({"records": out.out, "depth": fe.pipeline.clipping_portal.stack_depth}))


def text(t, style="DEJAVU", **kw):
    a = {"text": t, "insert": V(0, 0), "height": 2.5, "style": style}
    a.update(kw)
    return ent("TEXT", **a)


def mtext(t, style="DEJAVU", **kw):
    a = {"insert": V(0, 0), "char_height": 2.5, "style": style}
    a.update(kw)
    return {"type": "MTEXT", "attribs": a, "text": t}


# upstream 811a test_2d_text / test_mtext, 811b test_2d_text_as_filled_paths
case("upstream_2d_text", entities=[ent("TEXT", text="test\ntest", insert=V(0, 0), height=2.5, style="DEJAVU")])
case("upstream_mtext", entities=[mtext("line1\\Pline2")])
case("upstream_mtext_nl", entities=[mtext("line1\nline2")])

TEXTS = [
    text("Hello World"),
    text("Rot 30 AV To", rotation=30.0),
    text("Wid", width=0.7),
    text("Mirror", text_generation_flag=2),
    text("Back", text_generation_flag=4),
    text("Spatial", extrusion=V(1, 1, 1)),
    text("tiny", height=0.0001),
    text("a\tb\x01c"),
    text("   "),
    text("Obl \u00c4\u00f6\u00fc\u20ac", style="DEJAVU_OBL"),
    text("Wide", style="DEJAVU_WIDE"),
    text("Missing \u4e2d\u6587 glyph"),
    text("Mixed ISO stroke", style="ISO"),
]
for h in (0, 1, 2):
    for v in (0, 1, 2, 3):
        TEXTS.append(text("Align gy", insert=V(0, 0), align_point=V(3, 4), height=2, halign=h, valign=v))
for h in (3, 4, 5):
    TEXTS.append(text("Fit Text", align_point=V(12, 3), height=2, halign=h, valign=0))
case("text_ttf", entities=TEXTS)

MTEXTS = [mtext("line one\\Pline two", attachment_point=ap) for ap in range(1, 10)]
MTEXTS += [
    mtext("a long text that must wrap at the width", width=12),
    mtext("one\\Ptwo\\Pthree", rotation=30.0, line_spacing_factor=1.5),
    mtext("dir", text_direction=[0, 1, 0]),
    mtext("spatial", extrusion=[1, 1, 1]),
]
case("mtext_ttf", entities=MTEXTS)

CMTEXTS = [
    mtext("plain text", "DEJAVU_WIDE"),
    mtext("one\\Ptwo", "DEJAVU_OBL", width=20, attachment_point=5),
    mtext("red \\C1;word\\C0; back"),
    mtext("big \\H2x;word\\H1x; small"),
    mtext("frac \\S1/2; end"),
    mtext("bg \\C2;fill", bg_fill=1, bg_fill_color=3, box_fill_scale=1.2),
    mtext("wrap this long text in a width \\C3;now", width=12),
    mtext("under \\Lline\\l and \\Ostrike\\o and \\Kk\\k"),
    mtext("kern AV WA To"),
    mtext("rot", rotation=30.0, attachment_point=9),
]
case("mtext_complex_ttf", entities=CMTEXTS)

ATTRIBS = [
    {"type": "ATTRIB", "attribs": {"text": "attrib", "tag": "T", "insert": V(1, 2), "height": 2.5, "style": "DEJAVU"}},
    {"type": "ATTDEF", "attribs": {"text": "def", "tag": "T", "prompt": "p", "insert": V(1, 2), "height": 2.5, "style": "DEJAVU"}},
]
case("attrib_ttf", entities=ATTRIBS)


def test_frontend_ttf(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
