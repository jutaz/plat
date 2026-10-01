# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity of ezdxf.proxygraphic.ProxyGraphic (Rust: dxf-entity proxy_runner).

Python is the oracle. Data crosses as hex strings; a Drawing crosses as a dump
{dxfversion, encoding, layers, linetypes, styles:[[name, font, bigfont]]}.
Entities cross in the canonical dump shape of test_explode_transform_parity.
"""

from __future__ import annotations

import ast
import struct
from pathlib import Path

import ezdxf
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tags import Tags
from ezdxf.lldxf.types import DXFTag
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.entities import factory
from ezdxf.proxygraphic import (
    ProxyGraphic,
    export_proxy_graphic,
    load_proxy_graphic,
)

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import attribs_of, err
from .test_explode_transform_parity import dump_entity

TESTS = Path(__file__).resolve().parent.parent

RELEASES = {"AC1015": "R2000", "AC1021": "R2007", "AC1024": "R2010", "AC1032": "R2018"}


def const_of(path: str, name: str) -> str:
    tree = ast.parse((TESTS / path).read_text(encoding="utf8"))
    for node in tree.body:
        if isinstance(node, ast.Assign) and node.targets[0].id == name:  # type: ignore
            return ast.literal_eval(node.value)
    raise KeyError(name)


T239 = "test_02_dxf_graphics/test_239_proxy_graphic.py"
T873 = "test_10_issues/test_issue_873_circle_inverted_normal.py"
T812 = "test_08_addons/test_812_drawing_graphic_proxy.py"


def stored(text: str) -> bytes:
    return load_proxy_graphic(Tags.from_text(text))


def storage_data() -> bytes:
    tag_storage = factory.load(ExtendedTags.from_text(const_of(T812, "DXF_STORAGE")))
    assert tag_storage.dxftype() == "TAG_STORAGE"
    return tag_storage.proxy_graphic


def chunk(t: int, payload: bytes = b"") -> bytes:
    return struct.pack("<2L", 8 + len(payload), t) + payload


def v(*a: float) -> bytes:
    return struct.pack("<3d", *a)


def L(*a: int) -> bytes:
    return struct.pack(f"<{len(a)}L", *a)


def D(*a: float) -> bytes:
    return struct.pack(f"<{len(a)}d", *a)


def pstr(s: str, enc: str = "cp1252") -> bytes:
    raw = s.encode(enc) + b"\0"
    return raw + b"\0" * (-len(raw) % 4)


def pustr(s: str) -> bytes:
    raw = s.encode("utf_16_le") + b"\0\0"
    return raw + b"\0" * (-len(raw) % 4)


def doc_dump(release: str = "R2000", encoding: str = "cp1252", layers=(), linetypes=(), styles=()):
    d = ezdxf.new(release)
    d.encoding = encoding
    for n in layers:
        d.layers.add(n)
    for n in linetypes:
        d.linetypes.add(n, pattern=[0.0])
    for n, f in styles:
        d.styles.new(n, dxfattribs={"font": f})
    return dump_of(d)


def dump_of(d) -> dict:
    return {
        "dxfversion": d.dxfversion,
        "encoding": d.encoding,
        "layers": [x.dxf.name for x in d.layers],
        "linetypes": [x.dxf.name for x in d.linetypes],
        "styles": [[s.dxf.name, s.dxf.font, s.dxf.get("bigfont", "")] for s in d.styles],
    }


def build_doc(dump: dict):
    d = ezdxf.new(RELEASES[dump["dxfversion"]])
    d.encoding = dump["encoding"]
    for n in dump["layers"]:
        if n not in d.layers:
            d.layers.add(n)
    for n in dump["linetypes"]:
        if n not in d.linetypes:
            d.linetypes.add(n, pattern=[0.0])
    for n, f, _ in dump["styles"]:
        if not d.styles.has_entry(n):
            d.styles.new(n, dxfattribs={"font": f})
    return d


def lwpoly_bits(*items) -> bytes:
    """items: ('b', nbits, value) fields packed MSB first."""
    bits = ""
    for nbits, value in items:
        bits += format(value, f"0{nbits}b")
    bits += "0" * (-len(bits) % 8)
    return bytes(int(bits[i : i + 8], 2) for i in range(0, len(bits), 8))


def lwpoly(flag: int, pts, bulges=None, closed=False) -> bytes:
    # flag as BS "all 16 bits" (code 0b00 = raw short), points as raw doubles via
    # BD code 0b00 (full double); bit stream is not byte aligned, build bitwise.
    bits = ""

    def put(nbits, value):
        nonlocal bits
        bits += format(value, f"0{nbits}b")

    def put_double(x):
        put(2, 0)
        raw = struct.pack("<d", x)
        for b in raw:
            put(8, b)

    def put_raw_double(x):
        raw = struct.pack("<d", x)
        for b in raw:
            put(8, b)

    def put_bs(x):  # bit short, code 0 = full short
        put(2, 0)
        put(8, x & 0xFF)
        put(8, (x >> 8) & 0xFF)

    def put_bl(x):  # bit long, code 0 = full long
        put(2, 0)
        for b in struct.pack("<l", x):
            put(8, b)

    put_bs(flag)
    if flag & 4:
        put_double(1.5)
    if flag & 8:
        put_double(2.0)
    if flag & 2:
        put_double(0.25)
    if flag & 1:
        for c in (0.0, 0.0, -1.0):
            put_double(c)
    put_bl(len(pts))
    if flag & 16:
        put_bl(len(bulges))
    put_raw_double(pts[0][0])
    put_raw_double(pts[0][1])
    for x, y in pts[1:]:
        put(2, 3)
        put_raw_double(x)
        put(2, 3)
        put_raw_double(y)
    if flag & 16:
        for b in bulges:
            put_double(b)
    bits += "0" * (-len(bits) % 8)
    body = bytes(int(bits[i : i + 8], 2) for i in range(0, len(bits), 8))
    return struct.pack("<L", len(body)) + body


def lwpoly_tail_dummy() -> bytes:
    return b""


SQUARE = L(4) + v(0, 0, 0) + v(4, 0, 0) + v(4, 3, 0) + v(0, 3, 0)
TRI3D = L(3) + v(0, 0, 0) + v(1, 0, 0) + v(1, 1, 2)
MATRIX_T = D(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1)  # translate (transposed)
MATRIX_S = D(2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)
ACI_BLUE = 0xC3000005
RGB = 0xC2112233
SHELL4 = (
    L(4) + v(0, 0, 0) + v(1, 0, 0) + v(1, 1, 0) + v(0, 1, 0)
    + L(8) + struct.pack("<l", 4) + L(0, 1, 2, 3) + struct.pack("<l", -3) + L(0, 1, 2)
)
SHELL_DUP = (
    L(4) + v(0, 0, 0) + v(1, 0, 0) + v(1, 0, 0.0000001) + v(0, 1, 0)
    + L(8) + struct.pack("<l", 3) + L(0, 1, 3) + struct.pack("<l", 3) + L(1, 2, 3)
)
SHELL_5 = L(5) + b"".join(v(i, 0, 0) for i in range(5)) + L(6) + struct.pack("<l", 5) + L(0, 1, 2, 3, 4)
EDGE_COLORS = L(1) + L(*[7] * 6)  # edge_flags=colors, 6 colors for SHELL4 edges (4+3-ish)

BODIES = {
    "circle_z": chunk(2, v(1, 2, 3) + D(2.5) + v(0, 0, 1)),
    "circle_tilted": chunk(2, v(1, 2, 3) + D(2.5) + v(0, 1, 1)),
    "circle_inverted": chunk(2, v(1, 2, 3) + D(2.5) + v(0, 0, -1)),
    "circle_null_normal": chunk(2, v(1, 2, 3) + D(2.5) + v(0, 0, 0)),
    "circle_short": chunk(2, v(1, 2, 3) + D(2.5)),
    "circle_3p": chunk(3, v(0, 0, 0) + v(1, 1, 0) + v(2, 0, 0)),
    "circle_3p_line": chunk(3, v(0, 0, 0) + v(1, 0, 0) + v(2, 0, 0)),
    "arc_z": chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, 1) + v(1, 1, 0) + D(1.2)),
    "arc_tilted": chunk(4, v(1, 2, 3) + D(2.0) + v(0, 1, 1) + v(1, 0, 0) + D(1.2)),
    "arc_inverted": chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, -1) + v(1, 0, 0) + D(0.7)),
    "arc_null_normal": chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, 0) + v(1, 0, 0) + D(0.7)),
    "arc_3p": chunk(5, v(0, 0, 0) + v(1, 1, 0) + v(2, 0, 0)),
    "arc_3p_same": chunk(5, v(0, 0, 0) + v(0, 0, 0) + v(2, 0, 0)),
    "ellipse_arc": chunk(44, v(1, 2, 3) + v(0, 0, 1) + D(4.0, 2.0, 0.1, 3.0, 0.5)),
    "ellipse_arc_tilted": chunk(44, v(1, 2, 3) + v(0, 1, 1) + D(4.0, 2.0, 0.1, 3.0, 0.5)),
    "ellipse_arc_zero_major": chunk(44, v(1, 2, 3) + v(0, 0, 1) + D(0.0, 2.0, 0.1, 3.0, 0.5)),
    "ellipse_arc_ratio_clamp": chunk(44, v(0, 0, 0) + v(0, 0, 1) + D(1.0, 3.0, 0.1, 3.0, 0.5)),
    "ellipse_arc_null_axis": chunk(44, v(0, 0, 0) + v(0, 0, 1) + D(1e-13, 1e-13, 0.1, 3.0, 0.5)),
    "polyline": chunk(6, SQUARE),
    "polyline_3d": chunk(6, TRI3D),
    "polyline_z2d": chunk(6, L(3) + v(0, 0, 5) + v(1, 0, 5) + v(1, 1, 5)),
    "polyline_point": chunk(6, L(1) + v(1, 2, 3)),
    "polyline_point2": chunk(6, L(2) + v(1, 2, 3) + v(1, 2, 3)),
    "polyline_two": chunk(6, L(2) + v(1, 2, 3) + v(1, 2, 4)),
    "polyline_empty": chunk(6, L(0)),
    "polyline_short": chunk(6, L(3) + v(0, 0, 0)),
    "polygon": chunk(7, SQUARE),
    "polygon_3d": chunk(7, TRI3D),
    "polygon_filled": chunk(20, L(1)) + chunk(7, SQUARE),
    "polygon_filled_z": chunk(20, L(1)) + chunk(7, L(3) + v(0, 0, -2) + v(1, 0, -2) + v(1, 1, -2)),
    "polygon_filled_twice": chunk(20, L(1)) + chunk(7, SQUARE) + chunk(7, SQUARE),
    "polygon_fill_off": chunk(20, L(1)) + chunk(20, L(0)) + chunk(7, SQUARE),
    "polygon_filled_empty": chunk(20, L(1)) + chunk(7, L(0)) + chunk(7, SQUARE),
    "polygon_empty": chunk(7, L(0)),
    "polygon_point": chunk(7, L(1) + v(1, 1, 1)),
    "polyline_normals": chunk(32, L(2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 0, 1)),
    "polyline_normals_point": chunk(32, L(1) + v(5, 5, 5) + v(0, 0, 1)),
    "mesh": chunk(8, L(2, 2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 1, 0) + v(1, 1, 1) + L(0, 0)),
    "mesh_traits": chunk(8, L(2, 2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 1, 0) + v(1, 1, 1) + L(1) + L(*[3] * 4) + L(0)),
    "mesh_no_traits": chunk(8, L(2, 2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 1, 0) + v(1, 1, 1)),
    "mesh_short_traits": chunk(8, L(2, 2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 1, 0) + v(1, 1, 1) + L(1, 2)),
    "mesh_empty": chunk(8, L(0, 0) + L(0, 0)),
    "shell": chunk(9, SHELL4 + L(0, 0)),
    "shell_colored": chunk(14, L(5)) + chunk(9, SHELL4 + L(0) + L(1) + L(7, 300)),
    "shell_edge_layers": chunk(9, SHELL4 + L(2) + L(*[1] * 7) + L(0)),
    "shell_normals": chunk(9, SHELL4 + L(0) + L(0x80 | 1) + L(5, 6) + v(0, 0, 1) + v(0, 0, 1)),
    "shell_dedup": chunk(9, SHELL_DUP + L(0, 0)),
    "shell_five": chunk(9, SHELL_5 + L(0, 0)),
    "shell_no_faces": chunk(9, L(2) + v(0, 0, 0) + v(1, 0, 0) + L(0) + L(0, 0)),
    "shell_bad_index": chunk(9, L(1) + v(0, 0, 0) + L(4) + struct.pack("<l", 3) + L(0, 0, 5) + L(0, 0)),
    "shell_no_traits": chunk(9, SHELL4),
    "shell_short_traits": chunk(9, SHELL4 + L(1)),
    "text": chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + D(2.5, 0.8, 0.3) + pstr("Hello\u00e4")),
    "text_unicode_fail": chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 0, 0) + D(2.5, 1.0, 0.0) + b"\x81\x00\x00\x00"),
    "text_unterminated": chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 0, 0) + D(2.5, 1.0, 0.0) + b"abcd"),
    "text_bad_height": chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 0, 0) + D(-1.0, 0.0, 0.0) + pstr("a^")),
    "text_newline": chunk(10, v(1, 2, 3) + v(0, 0, 0) + v(1, 0, 0) + D(1.0, 1.0, 0.0) + pstr("a\nb\r^^")),
    "unicode_text": chunk(36, v(1, 2, 3) + v(0, 0, 1) + v(0, 1, 0) + D(2.5, 1.0, 0.0) + pustr("Mont\u00f6")),
    "text2": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("Text2") + struct.pack("<2l", 5, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(1, 0, 0, 0, 0) + pstr("arial.ttf") + pstr("big.shx"),
    ),
    "text2_both": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(1, 1, 0, 0, 0) + pstr("txt") + pstr(""),
    ),
    "text2_flags3": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(3, 0, 0, 0, 0) + pstr("txt") + pstr(""),
    ),
    "text2_font_decode_fail": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 0, 0, 0, 0) + pstr("good") + b"\x81\x00\x00\x00",
    ),
    "text2_font_decode_fail1": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 0, 0, 0, 0) + b"\x81\x00\x00\x00" + pstr("x"),
    ),
    "text2_bad_style_name": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 0, 0, 0, 0) + pstr("a/b") + pstr(""),
    ),
    "text2_twice": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pstr("T") + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 0, 0, 0, 0) + pstr("my.shx") + pstr("bg"),
    ) * 2,
    "text2_decode_text_fail": chunk(
        11,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + b"\x81\x00\x00\x00" + struct.pack("<2l", 1, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 0, 0, 0, 0) + pstr("f.shx") + pstr(""),
    ),
    "unicode_text2": chunk(
        38,
        v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + pustr("\u00dcber") + struct.pack("<2l", 4, 0)
        + D(3.0, 0.9, 0.2, 0.0) + L(0, 1, 0, 0, 0) + L(1, 0, 0, 0)
        + pustr("Arial") + pustr("arial.ttf") + pustr("bf"),
    ),
    "xline": chunk(12, v(1, 1, 1) + v(2, 1, 1)),
    "ray": chunk(13, v(1, 1, 1) + v(1, 3, 1)),
    "ray_zero": chunk(13, v(1, 1, 1) + v(1, 1, 1)),
    "attr_color": chunk(14, L(3)) + chunk(6, SQUARE),
    "attr_color_big": chunk(14, L(300)) + chunk(6, SQUARE),
    "attr_color_bad_size": chunk(14, L(3, 4)),
    "attr_true_color_rgb": chunk(22, L(RGB)) + chunk(6, SQUARE),
    "attr_true_color_aci": chunk(22, L(ACI_BLUE)) + chunk(6, SQUARE),
    "attr_true_color_layer": chunk(14, L(3)) + chunk(22, L(0xC0000000)) + chunk(6, SQUARE),
    "attr_true_color_block": chunk(22, L(0xC1000000)) + chunk(6, SQUARE),
    "attr_true_color_bg": chunk(22, L(0xC8000000)) + chunk(6, SQUARE),
    "attr_true_color_bad": chunk(22, L(0x55000000)) + chunk(6, SQUARE),
    "attr_color_resets_rgb": chunk(22, L(RGB)) + chunk(14, L(2)) + chunk(6, SQUARE),
    "attr_lineweight": chunk(23, L(7)) + chunk(6, SQUARE),
    "attr_lineweight_valid": chunk(23, L(50)) + chunk(6, SQUARE),
    "attr_lineweight_high": chunk(23, L(210)) + chunk(6, SQUARE),
    "attr_lineweight_over": chunk(23, L(500)) + chunk(6, SQUARE),
    "attr_lineweight_byblock": chunk(23, L(0xFFFFFFFE)) + chunk(6, SQUARE),
    "attr_lineweight_bylayer": chunk(23, L(0xFFFFFFFF)) + chunk(6, SQUARE),
    "attr_lineweight_default": chunk(23, L(0xFFFFFFFD)) + chunk(6, SQUARE),
    "attr_lineweight_far_neg": chunk(23, L(0x80000000)) + chunk(6, SQUARE),
    "attr_lineweight_one": chunk(23, L(1)) + chunk(6, SQUARE),
    "attr_ltscale": chunk(24, D(2.5)) + chunk(6, SQUARE),
    "attr_ltscale_neg": chunk(24, D(-2.5)) + chunk(6, SQUARE),
    "attr_ltscale_zero": chunk(24, D(0.0)) + chunk(6, SQUARE),
    "attr_ltscale_bad_size": chunk(24, L(1)),
    "attr_thickness": chunk(25, D(3.0)) + chunk(6, SQUARE),
    "attr_thickness_bad_size": chunk(25, L(3)),
    "attr_marker": chunk(19, L(9)) + chunk(6, SQUARE),
    "attr_marker_bad_size": chunk(19, b"\x01"),
    "attr_fill_bad_size": chunk(20, b""),
    "attr_layer": chunk(16, L(2)) + chunk(6, SQUARE),
    "attr_layer_out_of_range": chunk(16, L(99)) + chunk(6, SQUARE),
    "attr_layer_bad_size": chunk(16, b"\x01"),
    "attr_linetype": chunk(18, L(0)) + chunk(6, SQUARE),
    "attr_linetype_1": chunk(18, L(1)) + chunk(6, SQUARE),
    "attr_linetype_byblock": chunk(18, L(32766)) + chunk(6, SQUARE),
    "attr_linetype_bylayer": chunk(18, L(32767)) + chunk(6, SQUARE),
    "attr_linetype_invalid": chunk(18, L(77)) + chunk(6, SQUARE),
    "attr_linetype_on_everything": chunk(18, L(1))
    + chunk(2, v(0, 0, 0) + D(1.0) + v(0, 0, 1))
    + chunk(9, SHELL4 + L(0, 0))
    + chunk(8, L(1, 2) + v(0, 0, 0) + v(1, 0, 0) + L(0, 0))
    + chunk(7, SQUARE),
    "attrs_everywhere": chunk(14, L(5)) + chunk(16, L(2)) + chunk(18, L(1)) + chunk(23, L(50))
    + chunk(24, D(2.0)) + chunk(2, v(0, 0, 0) + D(1.0) + v(0, 0, 1))
    + chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, 1) + v(1, 1, 0) + D(1.2))
    + chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + D(2.5, 0.8, 0.3) + pstr("x"))
    + chunk(12, v(1, 1, 1) + v(2, 1, 1)),
    "push_pop": chunk(29, MATRIX_T) + chunk(6, SQUARE) + chunk(31) + chunk(6, SQUARE),
    "push_scale": chunk(29, MATRIX_S) + chunk(2, v(1, 2, 3) + D(2.5) + v(0, 0, 1)),
    "push_scale_arc": chunk(29, MATRIX_S) + chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, 1) + v(1, 1, 0) + D(1.2)),
    "push_nested": chunk(29, MATRIX_T) + chunk(29, MATRIX_S) + chunk(6, SQUARE) + chunk(31) + chunk(6, SQUARE),
    "push_all_types": chunk(29, MATRIX_T)
    + chunk(2, v(1, 2, 3) + D(2.5) + v(0, 0, 1))
    + chunk(4, v(1, 2, 3) + D(2.0) + v(0, 0, 1) + v(1, 1, 0) + D(1.2))
    + chunk(44, v(1, 2, 3) + v(0, 0, 1) + D(4.0, 2.0, 0.1, 3.0, 0.5))
    + chunk(6, TRI3D) + chunk(6, SQUARE) + chunk(7, SQUARE) + chunk(7, TRI3D)
    + chunk(20, L(1)) + chunk(7, SQUARE)
    + chunk(9, SHELL4 + L(0, 0))
    + chunk(8, L(2, 2) + v(0, 0, 0) + v(1, 0, 0) + v(0, 1, 0) + v(1, 1, 1) + L(0, 0))
    + chunk(10, v(1, 2, 3) + v(0, 0, 1) + v(1, 1, 0) + D(2.5, 0.8, 0.3) + pstr("x"))
    + chunk(12, v(1, 1, 1) + v(2, 1, 1)) + chunk(13, v(1, 1, 1) + v(1, 3, 1))
    + chunk(6, L(1) + v(1, 2, 3)),
    "push_bad_size": chunk(29, MATRIX_T[:120]),
    "pop_empty": chunk(31) + chunk(6, SQUARE),
    "push2_ignored": chunk(30, MATRIX_T) + chunk(6, SQUARE),
    "unknown_types": chunk(1, b"\0" * 8) + chunk(15) + chunk(27, b"\0" * 4) + chunk(28) + chunk(34, L(1))
    + chunk(51, b"\0" * 4) + chunk(999) + chunk(6, SQUARE) + chunk(26, b"abcd") + chunk(35, L(0)) + chunk(37),
    "size_lt_8": b"\x04\x00\x00\x00\x06\x00\x00\x00",
    "size_zero": b"\x00" * 8,
    "size_beyond_end": struct.pack("<2L", 1000, 6) + SQUARE,
    "size_overflow_slice": chunk(6, SQUARE) + struct.pack("<2L", 20, 6) + L(1),
    "short_header": b"\x01\x00\x00",
    "short_header7": b"\x10\x00\x00\x00\x06\x00\x00",
    "empty": b"",
    "lwpoly_plain": chunk(33, lwpoly(0, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)])),
    "lwpoly_closed": chunk(33, lwpoly(512, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)])),
    "lwpoly_attribs": chunk(33, lwpoly(4 | 8 | 2 | 1, [(0.0, 0.0), (4.0, 1.0)])),
    "lwpoly_bulges": chunk(33, lwpoly(16, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)], bulges=[0.5, 0.25, 1.0])),
    "lwpoly_few_bulges": chunk(33, lwpoly(16, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)], bulges=[0.5])),
    "lwpoly_truncated": chunk(33, lwpoly(0, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)])[:-3]),
    "lwpoly_no_points": chunk(33, lwpoly(0, [(0.0, 0.0)])[:2] + b"\x00\x00\x00\x00\x00\x00\x00\x00") + chunk(6, SQUARE),
    "lwpoly_in_matrix": chunk(29, MATRIX_T) + chunk(33, lwpoly(8 | 1, [(0.0, 0.0), (4.0, 1.0)])),
}

VERSIONS = ["AC1015", "AC1032"]


def mkcases() -> list[dict]:
    cases: list[dict] = []

    def add(id_, fn, data: bytes, version="AC1015", doc=None):
        cases.append({"id": id_, "fn": fn, "args": [data.hex(), version, doc]})

    for name, body in BODIES.items():
        data = b"\0" * 8 + body
        for fn in ("virtual_entities", "unsafe_virtual_entities"):
            for ver in VERSIONS:
                add(f"{name}:{fn}:{ver}", fn, data, ver)
        if name != "size_zero":
            add(f"{name}:info", "info", data)

    doc = doc_dump(layers=["L1", "L2"], linetypes=["DASHED"], styles=[("S1", "arial.ttf")])
    doc_u = doc_dump("R2018", "utf-8", layers=["L1", "L2"], linetypes=["DASHED"])
    doc_c = doc_dump("R2007", "cp1251", layers=["L1", "L2"], linetypes=["DASHED"])
    for name, body in BODIES.items():
        if name == "size_zero":
            continue
        data = b"\0" * 8 + body
        for fn in ("virtual_entities", "unsafe_virtual_entities"):
            add(f"{name}:{fn}:doc", fn, data, "AC1015", doc)
        if name.startswith(("text", "unicode", "attr", "push_all")):
            add(f"{name}:unsafe:doc_utf8", "unsafe_virtual_entities", data, "AC1015", doc_u)
            add(f"{name}:unsafe:doc_cp1251", "unsafe_virtual_entities", data, "AC1015", doc_c)

    # upstream test data
    for const, ver in [
        ("DATA", "AC1015"),
        ("MULITILEADER", "AC1015"),
        ("IMAGE", "AC1015"),
        ("ARC_AEC_DOOR", "AC1015"),
        ("LWPOLYLINE_DATA_R2000", "AC1015"),
        ("POLYGON_IN_MULTILEADER", "AC1015"),
        ("LWPOLYLINE_IN_MLEADER_R2018", "AC1032"),
        ("POLYGON_IN_MULTILEADER", "AC1032"),
    ]:
        data = stored(const_of(T239, const))
        for fn in ("virtual_entities", "unsafe_virtual_entities", "info"):
            add(f"t239:{const}:{fn}:{ver}", fn, data, ver)
        add(f"t239:{const}:doc", "virtual_entities", data, ver, doc)
    # issue 873: circle with inverted normal
    d873 = b"".join(t.value for t in Tags.from_text(const_of(T873, "TAGS")))
    for fn in ("virtual_entities", "info"):
        add(f"issue873:{fn}", fn, d873)
    # test_812: DXFTagStorage proxy graphic
    s812 = storage_data()
    for fn in ("virtual_entities", "info"):
        add(f"t812:{fn}", fn, s812)

    # load/export helpers
    tags = Tags.from_text(const_of(T239, "DATA"))
    cases.append(
        {
            "id": "load:DATA",
            "fn": "load_proxy_graphic",
            "args": [[[t.code, t.value.hex() if isinstance(t.value, bytes) else t.value] for t in tags]],
        }
    )
    cases.append({"id": "load:empty", "fn": "load_proxy_graphic", "args": [[[160, 0]]]})
    cases.append({"id": "load:none", "fn": "load_proxy_graphic", "args": [[]]})
    for name, data in {
        "DATA": stored(const_of(T239, "DATA")),
        "empty": b"",
        "one": b"\x01",
        "exact127": bytes(range(127)),
        "over127": bytes(range(128)) + b"\xff",
    }.items():
        cases.append({"id": f"export:{name}", "fn": "export_proxy_graphic", "args": [data.hex()]})
    return cases


def expected(case: dict):
    fn = case["fn"]
    try:
        if fn == "load_proxy_graphic":
            tags = Tags(
                DXFTag(code, bytes.fromhex(val) if code == 310 else val)
                for code, val in case["args"][0]
            )
            data = load_proxy_graphic(tags)
            return {"ok": None if data is None else data.hex().upper()}
        if fn == "export_proxy_graphic":
            tw = TagCollector()
            export_proxy_graphic(bytes.fromhex(case["args"][0]), tw)
            return {"ok": [[t.code, t.value] for t in tw.tags]}
        hexdata, version, doc_json = case["args"]
        data = bytes.fromhex(hexdata)
        doc = build_doc(doc_json) if doc_json else None
        pg = ProxyGraphic(data, doc, dxfversion=version)
        if fn == "info":
            return {"ok": [list(t) for t in pg.info()]}
        gen = pg.virtual_entities() if fn == "virtual_entities" else pg.unsafe_virtual_entities()
        entities = []
        for e in gen:
            ent = dump_entity(e)
            if e.dxftype() == "POLYLINE":
                ent["seqend"] = None if e.seqend is None else attribs_of(e.seqend)
            entities.append(ent)
        styles = None
        if doc is not None:
            styles = dump_of(doc)["styles"]
        return {"ok": {"entities": entities, "styles": styles}}
    except Exception as exc:  # noqa: BLE001 - parity of exception class names
        return err(exc)


def test_proxygraphic_parity(tmp_path):
    cases = mkcases()
    assert len(cases) > 400
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="proxy_runner")
