# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MULTILEADER builders (test_713_mleader_builder) and
`RenderEngine.add_mtext_content` (test_714_mleader_render_engine) vs Rust.

Python `MultiLeaderMTextBuilder` / `MultiLeaderBlockBuilder` / `RenderEngine`
are the oracle, the Rust side is `dxf-mleader/mleader_build_runner`. The
MLEADERSTYLE "Standard" values and the text style table are read from a
real `ezdxf.new()` document and passed to the runner as plain data.

Ported: builder construction (MTEXT and BLOCK content), `set_content`
(color, char height, alignment, text style, line ending escaping),
`set_overall_scaling`, `set_connection_types`, `build()` for left
connected, left aligned MTEXT (insert, rotation), and the MTEXT entity made
by `RenderEngine.add_mtext_content` (attribs, ACI / RGB color, scaling).

Ported: block extents (`bbox.extents` of the block layout, ATTDEF ignored,
`center_extents` / `insertion_point` alignment, scaling, rotation) through the
dxf-entity extents port, and `estimate_mtext_extents` for all alignments and
connection types with the `*monospace` text style (`ezdxf.fonts.MonospaceFont`).

Ported (TrueType): the default text style "Standard" (font "txt") and explicit
TrueType styles resolve to a TrueType font. Both sides use the SAME pinned font file
``rust/crates/dxf-fonts/data/DejaVuSans.ttf``: the oracle's ``find_font_file_name`` /
``make_font`` / ``font_manager.get_ttf_font`` are patched to it (no system font scan, which
stays unported), the runner receives it as ``font_files``. Covers measured MTEXT builds
(`estimate_mtext_extents` with `TrueTypeFont` metrics) and inline-code MTEXT
(`text_size.mtext_size` layout engine with TrueType word widths). Inline ``\\f`` font changes
resolve to the same pinned file on the oracle side and to the style font in Rust.

Not ported: a non-monospace style without any registered font file (a real user must pass
font bytes/paths explicitly) answers `Unsupported`. MTEXT inline codes with a
`*monospace` style pin `MonospaceFont` in the oracle, since
`find_font_file_name("*monospace")` resolves to a TrueType file.
`add_leader_line` / leader geometry (`_build_leader`) is not exercised by
either upstream test and is not ported.
"""

from __future__ import annotations

from unittest import mock

import pytest

import ezdxf
from ezdxf.entities import MultiLeader
from ezdxf.fonts import fonts
from ezdxf.math import Vec2, Vec3
from ezdxf.render import mleader

from ._bridge import REPO_ROOT, assert_parity

FONT = REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "data" / "DejaVuSans.ttf"
PKG = "dxf-mleader"
BIN = "mleader_build_runner"

_DOC = ezdxf.new()
_STYLE = _DOC.mleader_styles.get("Standard")
_DOC.styles.new("Mono", dxfattribs={"font": "*monospace"})
_DOC.styles.new("MonoWide", dxfattribs={"font": "*monospace", "width": 0.5})
_DOC.styles.new("Ttf", dxfattribs={"font": "DejaVuSans.ttf"})
_DOC.styles.new("TtfWide", dxfattribs={"font": "DejaVuSans.ttf", "width": 0.8})
_TEXT_STYLES = [[s.dxf.handle, s.dxf.name] for s in _DOC.styles]
_STYLE_FONTS = [[s.dxf.handle, s.dxf.name, s.dxf.font, s.dxf.height, s.dxf.width] for s in _DOC.styles]

_BLOCK_SPECS = {
    "Box": ([0, 0, 0], [("LINE", {"start": (0, 0), "end": (4, 0)}), ("LINE", {"start": (4, 0), "end": (4, 2)})]),
    "Based": ([1, 1, 0], [("CIRCLE", {"center": (3, 2), "radius": 1.5})]),
    "Empty": ([0, 0, 0], []),
    "WithAttdef": ([0, 0, 0], [("LINE", {"start": (-1, -1), "end": (1, 3)}), ("ATTDEF", {})]),
}
_BLOCKS = []
for _name, (_bp, _ents) in _BLOCK_SPECS.items():
    _blk = _DOC.blocks.new(_name, base_point=_bp)
    _specs = []
    for _t, _a in _ents:
        if _t == "LINE":
            _blk.add_line(_a["start"], _a["end"])
        elif _t == "CIRCLE":
            _blk.add_circle(_a["center"], _a["radius"])
        else:
            _blk.add_attdef("TAG", (10, 10))
        _specs.append({"type": _t, "attribs": {k: list(v) if isinstance(v, tuple) else v for k, v in _a.items()}})
    _BLOCKS.append({"name": _name, "handle": _blk.block_record_handle, "base_point": _bp, "entities": _specs})

_STYLE_KEYS = (
    "char_height", "landing_gap_size", "default_text_content", "text_style_handle",
    "text_color", "text_left_attachment_type", "text_right_attachment_type",
    "text_top_attachment_type", "text_bottom_attachment_type", "scale",
    "dogleg_length", "block_rotation", "block_color", "block_connection_type",
    "block_record_handle",
)


def _style_dict() -> dict:
    d = {k: _STYLE.dxf.get_default(k) for k in _STYLE_KEYS}
    for k in ("char_height", "landing_gap_size", "scale", "dogleg_length", "block_rotation"):
        d[k] = float(d[k])
    d["block_scale_vector"] = [
        float(_STYLE.dxf.get_default("block_scale_x")),
        float(_STYLE.dxf.get_default("block_scale_y")),
        float(_STYLE.dxf.get_default("block_scale_z")),
    ]
    return d


def _vec(v) -> list:
    return list(Vec3(v).xyz)


def _make_ml() -> MultiLeader:
    ml = MultiLeader.new(doc=_DOC)
    ml.dxf.style_handle = _STYLE.dxf.handle
    return ml


def _dump(builder, ml, entity) -> dict:
    c = ml.context
    m = c.mtext
    k = c.block
    return {
        "content_type": ml.dxf.content_type,
        "scale": c.scale,
        "char_height": c.char_height,
        "landing_gap_size": c.landing_gap_size,
        "base_point": _vec(c.base_point),
        "left_attachment": c.left_attachment,
        "right_attachment": c.right_attachment,
        "top_attachment": c.top_attachment,
        "bottom_attachment": c.bottom_attachment,
        "leaders": len(c.leaders),
        "dogleg_length": ml.dxf.dogleg_length,
        "mtext": None if m is None else {
            "default_content": m.default_content,
            "style_handle": m.style_handle,
            "color": m.color,
            "alignment": m.alignment,
            "insert": _vec(m.insert),
            "text_direction": _vec(m.text_direction),
            "extrusion": _vec(m.extrusion),
            "rotation": m.rotation,
            "width": m.width,
        },
        "block": None if k is None else {
            "block_record_handle": k.block_record_handle,
            "scale": _vec(k.scale),
            "rotation": k.rotation,
            "color": k.color,
            "insert": _vec(k.insert),
            "extrusion": _vec(k.extrusion),
        },
        "entity": entity,
    }


def _entity_attribs(e) -> dict:
    out = {}
    for key, value in e.dxfattribs().items():
        if key in ("handle", "owner"):
            continue
        out[key] = _vec(value) if isinstance(value, Vec3) else value
    out["text"] = e.text
    return out


def _rgb(c):
    return tuple(c) if isinstance(c, list) else c


def py_case(case: dict):
    if case.get("font_files"):
        return _py_case_ttf(case)
    # the layout engine measures words with the font found by the font manager;
    # "*monospace" resolves to a TrueType file here, so pin the MonospaceFont
    # (same approach as test_mtxpl_parity).
    with mock.patch.object(fonts, "find_font_file_name", lambda face: fonts.MONOSPACE), mock.patch.object(
        fonts, "make_font", lambda name, cap_height, width_factor=1.0: fonts.MonospaceFont(cap_height, width_factor)
    ):
        return _py_case(case)


def _py_case_ttf(case: dict):
    from fontTools.ttLib import TTFont

    real_make_font = fonts.make_font

    def make_font(name, cap_height, width_factor=1.0):
        if name == fonts.MONOSPACE:
            return fonts.MonospaceFont(cap_height, width_factor)
        return real_make_font("DejaVuSans.ttf", cap_height, width_factor)

    # every TrueType request resolves to the pinned file, see module docstring
    with mock.patch.object(fonts, "find_font_file_name", lambda face: "DejaVuSans.ttf"), mock.patch.object(
        fonts, "make_font", make_font
    ), mock.patch.object(fonts.font_manager, "get_ttf_font", lambda name: TTFont(str(FONT), fontNumber=0)), mock.patch.dict(
        fonts.TrueTypeFont._glyph_caches, clear=True
    ):
        return _py_case(case)


def _py_case(case: dict):
    try:
        ml = _make_ml()
        cls = mleader.MultiLeaderMTextBuilder if case["kind"] == "mtext" else mleader.MultiLeaderBlockBuilder
        builder = cls(ml)
        entity = None
        for op in case["ops"]:
            kind = op["op"]
            if kind == "set_content":
                kwargs = dict(alignment=mleader.TextAlignment(op.get("alignment", 1)))
                if op.get("color") is not None:
                    kwargs["color"] = _rgb(op["color"])
                if op.get("char_height"):
                    kwargs["char_height"] = op["char_height"]
                if op.get("style_name"):
                    kwargs["style"] = op["style_name"]
                builder.set_content(op["content"], **kwargs)
            elif kind == "set_block_content":
                kwargs = dict(scale=op.get("scale", 1.0), alignment=mleader.BlockAlignment(op.get("alignment", 0)))
                if op.get("color") is not None:
                    kwargs["color"] = _rgb(op["color"])
                builder.set_content(op["name"], **kwargs)
            elif kind == "scaling":
                builder.set_overall_scaling(op["value"])
            elif kind == "connection_types":
                builder.set_connection_types(
                    left=mleader.HorizontalConnection(op["left"]),
                    right=mleader.HorizontalConnection(op["right"]),
                    top=mleader.VerticalConnection(op["top"]),
                    bottom=mleader.VerticalConnection(op["bottom"]),
                )
            elif kind == "build":
                builder.build(insert=Vec2(*op["insert"]), rotation=op.get("rotation", 0.0))
            elif kind == "add_mtext_content":
                engine = mleader.RenderEngine(ml, _DOC)
                engine.add_mtext_content()
                entity = _entity_attribs(engine.entities[0])
        return _dump(builder, ml, entity)
    except Exception as e:
        return {"error": type(e).__name__}


def _case(cid, ops, kind="mtext", ttf=False) -> dict:
    d = {
        "id": cid, "kind": kind, "style": _style_dict(), "text_styles": _TEXT_STYLES,
        "style_fonts": _STYLE_FONTS, "blocks": _BLOCKS, "ops": ops,
    }
    if ttf:
        d["font_files"] = [str(FONT)]
    return d


def _content(content="line1", **kw) -> dict:
    return {"op": "set_content", "content": content, **kw}


_BUILD0 = {"op": "build", "insert": [0.0, 0.0]}
_RENDER = {"op": "add_mtext_content"}

CASES = [
    # test_713 TestMultiLeaderMTextBuilder.test_set_content
    _case("mtext_set_content", [_content(), _BUILD0]),
    # test_713 TestMultiLeaderBlockBuilder.test_set_content (construction only)
    _case("block_builder_new", [], kind="block"),
    _case("mtext_builder_new", []),
    _case("mtext_default_build", [_BUILD0]),
    _case("mtext_content_line_endings", [_content("a\nb\r\nc"), _BUILD0]),
    _case("mtext_aci_color", [_content(color=1), _BUILD0]),
    _case("mtext_bylayer_color", [_content(color=256), _BUILD0]),
    _case("mtext_byblock_color", [_content(color=0), _BUILD0]),
    _case("mtext_rgb_color", [_content(color=[10, 20, 30]), _BUILD0]),
    _case("mtext_invalid_color", [_content(color=257)]),
    _case("mtext_char_height", [_content(char_height=2.5), _BUILD0]),
    _case("mtext_center_alignment_no_build", [_content(alignment=2)]),
    _case("mtext_text_style", [_content(style_name="Standard"), _BUILD0]),
    _case("mtext_unknown_text_style", [_content(style_name="NoSuchStyle")]),
    _case("mtext_scaling_2", [_content(), {"op": "scaling", "value": 2.0}, _BUILD0]),
    _case("mtext_scaling_half", [_content(), {"op": "scaling", "value": 0.5}, _BUILD0]),
    _case("mtext_scaling_zero", [{"op": "scaling", "value": 0.0}]),
    _case("mtext_scaling_negative", [{"op": "scaling", "value": -1.0}]),
    _case("mtext_scaling_then_content", [{"op": "scaling", "value": 2.0}, _content(char_height=3.0), _BUILD0]),
    _case("mtext_build_insert", [_content(), {"op": "build", "insert": [5.0, -3.0]}]),
    _case("mtext_build_rotation_90", [_content(), {"op": "build", "insert": [5.0, 3.0], "rotation": 90.0}]),
    _case("mtext_build_rotation_45", [_content(), {"op": "build", "insert": [1.0, 2.0], "rotation": 45.0}]),
    *[
        _case(
            f"mtext_connection_{n}",
            [
                _content(),
                {"op": "connection_types", "left": n, "right": -1, "top": 0, "bottom": 0},
                _BUILD0,
            ],
        )
        for n in (-1, 0, 1, 6, 7, 8)
    ],
    _case(
        "mtext_connection_top_bottom",
        [_content(), {"op": "connection_types", "left": -1, "right": 3, "top": 10, "bottom": 9}, _BUILD0],
    ),
    # test_714 TestRenderEngine.test_add_mtext_content
    _case("render_add_mtext_content", [_content("line"), _BUILD0, _RENDER]),
    _case("render_mtext_aci_color", [_content("x", color=3), _BUILD0, _RENDER]),
    _case("render_mtext_rgb_color", [_content("x", color=[1, 2, 3]), _BUILD0, _RENDER]),
    _case("render_mtext_scaled", [_content("x"), {"op": "scaling", "value": 2.0}, _BUILD0, _RENDER]),
    _case("render_mtext_rotated", [_content("x"), {"op": "build", "insert": [2.0, 1.0], "rotation": 30.0}, _RENDER]),
    _case("render_mtext_center_alignment", [_content("x", alignment=3), _RENDER]),
    _case("render_mtext_char_height", [_content("x", char_height=1.5), _BUILD0, _RENDER]),
    _case("render_block_content_no_mtext", [_RENDER], kind="block"),
]

_CONN_ALL = (-1, 0, 1, 2, 3, 4, 5, 6, 7, 8)
_MONO_TEXTS = ("line1", "a longer line\\Pshort", "", "x\\P\\Pyy", "   ", "w" * 30)
CASES += [
    _case(
        f"mono_{ti}_al{al}_conn{cn}",
        [
            _content(text, alignment=al, style_name="Mono"),
            {"op": "connection_types", "left": cn, "right": -1, "top": 0, "bottom": 0},
            {"op": "build", "insert": [1.0, 2.0], "rotation": 30.0},
        ],
    )
    for ti, text in enumerate(_MONO_TEXTS)
    for al in (1, 2, 3)
    for cn in _CONN_ALL
]
CASES += [
    _case("mono_wide_style", [_content("hello\\Pworld!", alignment=3, style_name="MonoWide"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
    _case("mono_scaled", [_content("hello", alignment=2, style_name="Mono", char_height=2.0), {"op": "scaling", "value": 2.5}, {"op": "connection_types", "left": 3, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
    _case("mono_bad_connection", [_content("a", style_name="Mono"), {"op": "connection_types", "left": 9, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
]
for _bn in ("Box", "Based", "Empty", "WithAttdef"):
    for _al in (0, 1):
        for _sc in (1.0, 2.0):
            CASES.append(
                _case(
                    f"block_{_bn}_al{_al}_sc{_sc}",
                    [{"op": "set_block_content", "name": _bn, "scale": _sc, "alignment": _al}, {"op": "build", "insert": [3.0, -1.0], "rotation": 40.0}],
                    kind="block",
                )
            )
CASES += [
    _case("block_scaling", [{"op": "set_block_content", "name": "Box", "alignment": 0}, {"op": "scaling", "value": 2.0}, _BUILD0], kind="block"),
    _case("block_color_rgb", [{"op": "set_block_content", "name": "Box", "color": [1, 2, 3]}, _BUILD0], kind="block"),
    _case("block_unknown", [{"op": "set_block_content", "name": "Nope"}], kind="block"),
    _case("block_build_without_content", [_BUILD0], kind="block"),
]

_INLINE_TEXTS = (
    "{\\C1;red}text",
    "a\\Pb {\\fArial;bold} c",
    "\\Hx2;big small",
    "\\S1/2; and 3^4",
    "\\Lunder\\l line\\Pnext",
    "tab\\Ttext words wrap around here when long",
    "\\pxqc;centered\\Pparagraph",
    "\\C1;",
)
for _ti, _text in enumerate(_INLINE_TEXTS):
    for _al in (1, 2, 3):
        for _cn in (1, 2, 3, 4, 6):
            CASES.append(
                _case(
                    f"inline_{_ti}_al{_al}_conn{_cn}",
                    [
                        _content(_text, alignment=_al, style_name="Mono", char_height=2.0),
                        {"op": "connection_types", "left": _cn, "right": -1, "top": 0, "bottom": 0},
                        {"op": "build", "insert": [1.0, 2.0], "rotation": 30.0},
                    ],
                )
            )
CASES += [
    _case("inline_wide_style", [_content("\\Cx;a b\\Pc", alignment=3, style_name="MonoWide"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
    _case("inline_scaled", [_content("{\\C2;hi} there", alignment=2, style_name="Mono", char_height=2.0), {"op": "scaling", "value": 2.5}, {"op": "connection_types", "left": 3, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
    _case("inline_bad_tab_stop", [_content("\\pxtcx;a\\Pb", style_name="Mono"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0]),
    _case("inline_ttf_unsupported_free", [_content("{\\C1;a}", style_name="Mono"), _BUILD0]),
]

# TrueType: the default "Standard" style (font "txt") and explicit TrueType styles
_TTF_TEXTS = ("line1", "a longer line\\Pshort", "WAVE iii", "x\\P\\Pyy", "   ", "w" * 30)
for _ti, _text in enumerate(_TTF_TEXTS):
    for _al in (1, 2, 3):
        for _cn in (1, 2, 3, 4, 6):
            for _sty in ("Standard", "Ttf"):
                CASES.append(
                    _case(
                        f"ttf_{_sty}_{_ti}_al{_al}_conn{_cn}",
                        [
                            _content(_text, alignment=_al, style_name=_sty),
                            {"op": "connection_types", "left": _cn, "right": -1, "top": 0, "bottom": 0},
                            {"op": "build", "insert": [1.0, 2.0], "rotation": 30.0},
                        ],
                        ttf=True,
                    )
                )
for _ti, _text in enumerate(_INLINE_TEXTS):
    for _al in (1, 3):
        for _cn in (1, 2, 4):
            CASES.append(
                _case(
                    f"ttf_inline_{_ti}_al{_al}_conn{_cn}",
                    [
                        _content(_text, alignment=_al, style_name="Ttf", char_height=2.0),
                        {"op": "connection_types", "left": _cn, "right": -1, "top": 0, "bottom": 0},
                        {"op": "build", "insert": [1.0, 2.0], "rotation": 30.0},
                    ],
                    ttf=True,
                )
            )
CASES += [
    # test_713 test_set_content / test_714 test_add_mtext_content with the default (TrueType) style
    _case("ttf_default_set_content", [_content(), _BUILD0], ttf=True),
    _case("ttf_default_render", [_content("line"), _BUILD0, _RENDER], ttf=True),
    _case("ttf_wide_style", [_content("hello\\Pworld!", alignment=3, style_name="TtfWide"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0], ttf=True),
    _case("ttf_inline_wide_style", [_content("\\Cx;a b\\Pc", alignment=3, style_name="TtfWide"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0], ttf=True),
    _case("ttf_scaled", [_content("hello", alignment=2, style_name="Ttf", char_height=2.0), {"op": "scaling", "value": 2.5}, {"op": "connection_types", "left": 3, "right": -1, "top": 0, "bottom": 0}, _BUILD0], ttf=True),
    _case("ttf_inline_scaled", [_content("{\\C2;hi} there", alignment=2, style_name="Ttf", char_height=2.0), {"op": "scaling", "value": 2.5}, {"op": "connection_types", "left": 3, "right": -1, "top": 0, "bottom": 0}, _BUILD0], ttf=True),
    _case("ttf_unicode", [_content("Äöü€ \u4e2d", alignment=3, style_name="Ttf"), {"op": "connection_types", "left": 2, "right": -1, "top": 0, "bottom": 0}, _BUILD0], ttf=True),
]


@pytest.mark.parametrize("case", CASES, ids=[c["id"] for c in CASES])
def test_render_mleader_parity(case, tmp_path):
    assert_parity([case], py_case, tmp_path, PKG, BIN)
