# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: SHX/SHP shape file parser, renderer and GlyphCache against Rust.

Mirrors test_533_shapefiles.py (inline fixtures are imported from it) and
additionally parses the real fixtures in ``fonts/strokefonts``. Python is the
live oracle; bytes cross as hex, paths as command lists (type + points),
exceptions by type name. ``ShapeFile`` and ``GlyphCache`` are driven by
op-scripts, an op that raises yields ``{"error": name}`` and the script goes on.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

from ezdxf.fonts import shapefile

from ._bridge import REPO_ROOT, assert_parity

_spec = importlib.util.spec_from_file_location(
    "_upstream_533", REPO_ROOT / "tests" / "test_05_tools" / "test_533_shapefiles.py"
)
_up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_up)  # type: ignore[union-attr]

STROKE = REPO_ROOT / "fonts" / "strokefonts"
CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def hx(b: bytes) -> str:
    return b.hex()


def vj(v):
    return [v.x, v.y]


def path_json(p):
    try:
        start = vj(p.start)
        end = vj(p.end)
    except IndexError:
        start = end = None
    cmds = [[int(c.type)] + [vj(v) for v in c] for c in p.commands()]
    return {"start": start, "end": end, "cmds": cmds}


def symbol_json(s):
    return [s.number, s.byte_count, bytes(s.name).hex(), list(s.data)]


def summary(sf):
    return {
        "name": bytes(sf.name).hex(),
        "above": sf.above,
        "below": sf.below,
        "mode": int(sf.mode),
        "encoding": int(sf.encoding),
        "embed": int(sf.embed),
        "is_font": sf.is_font,
        "is_shape_file": sf.is_shape_file,
        "cap_height": sf.cap_height,
        "descender": sf.descender,
        "len": len(sf),
        "shapes": [symbol_json(s) for s in sf.shapes.values()],
    }


def digest(sf):
    h = 0
    for k, s in sf.shapes.items():
        for v in (k, s.number, s.byte_count, *s.name, *s.data):
            h = (h * 1000003 + v) % (1 << 61)
    return {
        "name": bytes(sf.name).hex(),
        "above": sf.above,
        "below": sf.below,
        "mode": int(sf.mode),
        "encoding": int(sf.encoding),
        "embed": int(sf.embed),
        "len": len(sf),
        "digest": h,
    }


def load(kind, data):
    if kind == "shp":
        return shapefile.shp_load(data)
    return shapefile.shx_load(data)


def sf_op(sf, op):
    name = op[0]
    if name == "summary":
        return summary(sf)
    if name == "shape":
        return path_json(sf.render_shape(op[1], stacked=op[2]))
    if name == "shapes":
        return path_json(sf.render_shapes(op[1], stacked=op[2]))
    if name == "text":
        return path_json(sf.render_text(op[1], stacked=op[2]))
    if name == "codes":
        return list(sf.get_codes(op[1]))
    if name == "find":
        s = sf.find(bytes.fromhex(op[1]))
        return None if s is None else s.number
    if name == "item":
        return symbol_json(sf[op[1]])
    if name == "shape_string":
        return [b.hex() for b in sf.shape_string(op[1], op[2])]
    raise AssertionError(name)


def cache_op(cache, op):
    name = op[0]
    if name == "shape":
        return path_json(cache.get_shape(op[1]))
    if name == "advance":
        return cache.get_advance_width(op[1])
    if name == "measure":
        return list(cache.font_measurements)
    if name == "space_width":
        return cache.space_width
    if name == "empty_box":
        return path_json(cache.empty_box)
    if name == "scaling":
        return cache.get_scaling_factor(op[1])
    if name == "length":
        return cache.get_text_length(op[1], op[2], op[3])
    if name == "glyph_paths":
        return [path_json(p) for p in cache.get_text_glyph_paths(op[1], op[2], op[3])]
    if name == "text_path":
        return path_json(cache.get_text_path(op[1], op[2], op[3]))
    if name == "same_box":
        box = cache.get_shape(op[1])
        return [box is cache.empty_box, box.command_codes() == cache.empty_box.command_codes()]
    raise AssertionError(name)


def run_ops(obj, ops, fn):
    out = []
    for op in ops:
        try:
            out.append(fn(obj, op))
        except Exception as e:  # noqa: BLE001 - oracle error names
            out.append({"error": type(e).__name__})
    return out


def render_codes(shapes, numbers, stacked, start, reset):
    tbl = {int(k): v for k, v in shapes.items()}

    def get_codes(n):
        try:
            return tbl[n]
        except KeyError:
            raise shapefile.UnsupportedShapeNumber(n)

    return path_json(
        shapefile.render_shapes(
            numbers, get_codes, stacked, start=tuple(start), reset_to_baseline=reset
        )
    )


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "filter_noise":
            return [b.hex() for b in shapefile.filter_noise(bytes.fromhex(a[0]).split(b"\n"))]
        if fn == "merge_lines":
            lines = shapefile.filter_noise(bytes.fromhex(a[0]).split(b"\n"))
            return [b.hex() for b in shapefile.merge_lines(lines)]
        if fn == "string_records":
            lines = shapefile.merge_lines(
                shapefile.filter_noise(bytes.fromhex(a[0]).split(b"\n"))
            )
            recs = shapefile.parse_string_records(lines)
            return [[k.hex(), [x.hex() for x in v]] for k, v in recs.items()]
        if fn == "parse_codes":
            return list(shapefile.parse_codes([bytes.fromhex(x) for x in a[0]]))
        if fn == "parse_shape_codes":
            reader = shapefile.DataReader(bytes.fromhex(a[0]))
            return list(shapefile.parse_shape_codes(reader, unifont=a[1]))
        if fn == "load":
            sf = load(a[0], bytes.fromhex(a[1]))
            return summary(sf) if a[2] == "full" else digest(sf)
        if fn == "readfile":
            return digest(shapefile.readfile(a[0]))
        if fn == "shape_file":
            return run_ops(load(a[0], bytes.fromhex(a[1])), a[2], sf_op)
        if fn == "cache":
            sf = load(a[0], bytes.fromhex(a[1]))
            return run_ops(shapefile.GlyphCache(sf), a[2], cache_op)
        if fn == "render_codes":
            return render_codes(*a)
        if fn == "export_str":
            sym = shapefile.Symbol(a[0], a[1], bytes.fromhex(a[2]), tuple(a[3]))
            return [b.hex() for b in sym.export_str(a[4])]
        if fn == "format_data":
            return [b.hex() for b in shapefile.format_shape_data_string(a[0])]
        if fn == "octant":
            return list(shapefile.decode_octant_specs(a[0]))
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    raise AssertionError(fn)


# ---- line pipeline ---------------------------------------------------------

LINE_SAMPLES = [
    b"\n    ;; comment\n    \n    *BIGFONT xxx, 234\n    \n    \n    ",
    b"*000BB\n,25,NAME\n2,8,(6,4),1,8,(6,10),8,(-6,10),2,0C0,1,8,(6,-10),8,(-6,-10),2,\n8,(12,-4),0\n    ",
    b"*00025,29,\n2,8,(6,2),1,8,(32,36),2,8,(-20,-6),1,10,(6,000),2,8,(8,-24),1,\n10,(6,040),2,8,(18,-8),0\n    ",
    b"*0,5,A\r\n6,2,0 ; trailing\r\n\t*0041,3,B\r\n\t2,8,(1,2),\r\n,0\r\n",
    b"*A,1,x\n1,0\n*A,1,y\n2,0\n*B,1,z\n3,0\n",
    b"junk first\n*A,1,x\n1,0\n",
    b"",
    b";only comment\n   \n",
    b"*A,1,x\n1,\n2,0\n3\n,4,0",
    b"*BIGFONT 1\n*A,1,x\n",
    b"*A,1,x\n1,0\n*BIGFONT 1\n",
]
for s in LINE_SAMPLES:
    case("filter_noise", hx(s))
    case("merge_lines", hx(s))
    case("string_records", hx(s))
for s in (_up.FILE_1, _up.TXT):
    case("filter_noise", hx(s))
    case("merge_lines", hx(s))
    case("string_records", hx(s))

# ---- code parsing ----------------------------------------------------------

case("parse_codes", [hx(b"2"), hx(b"8"), hx(b"(6"), hx(b"-040)"), hx(b"0C0"), hx(b""), hx(b"()")])
case("parse_codes", [hx(b"-"), ])
case("parse_codes", [hx(b"-5"), hx(b"+3"), hx(b" 7 ")])
case("parse_codes", [hx(b"abc")])
case("parse_codes", [hx(b"0xG")])
case("parse_codes", [hx(b"((10))"), hx(b"(-0A)")])
case("parse_codes", [])

SC = lambda *v: hx(bytes(v))  # noqa: E731
for unifont in (False, True):
    case("parse_shape_codes", SC(0), unifont)
    case("parse_shape_codes", SC(1, 2, 5, 6, 14, 0x20, 0x30, 0), unifont)
    case("parse_shape_codes", SC(3, 5, 4, 2, 0), unifont)
    case("parse_shape_codes", SC(7, 0x41, 0x01, 0), unifont)
    case("parse_shape_codes", SC(8, 0xFF, 0x80, 0), unifont)
    case("parse_shape_codes", SC(9, 1, 2, 3, 4, 0, 0, 0), unifont)
    case("parse_shape_codes", SC(10, 8, 0x81, 0), unifont)
    case("parse_shape_codes", SC(10, 8, 0x12, 0), unifont)
    case("parse_shape_codes", SC(11, 1, 2, 0, 9, 0x91, 0), unifont)
    case("parse_shape_codes", SC(12, 5, 0xFB, 0x7F, 0), unifont)
    case("parse_shape_codes", SC(13, 1, 2, 3, 4, 5, 0xFA, 0, 0, 0), unifont)
    case("parse_shape_codes", SC(13, 1, 2), unifont)
    case("parse_shape_codes", SC(3), unifont)
    case("parse_shape_codes", SC(2, 2), unifont)
    case("parse_shape_codes", b"".hex(), unifont)

# ---- export ----------------------------------------------------------------

case("export_str", 0x26, 41, hx(b"&"), [2, 8, 30, 14, 1, 0], 0)
case("export_str", 0x26, 41, hx(b"&"), [2, 8, 30, 14, 1, 0], 0x7F)
case("export_str", 5, 3, hx(b""), [], 0)
case("export_str", -5, 3, hx(b"n"), [-1, 0], 0)
case("export_str", 0x12345, 3, hx(b"n"), [1, 0], 0)
case("export_str", 1, 3, hx(b"n"), list(range(1, 60)) + [0], 0)
case("format_data", [])
case("format_data", [1])
case("format_data", list(range(-30, 120)))
case("format_data", [100000] * 30)

# ---- loading ---------------------------------------------------------------

UNIFONT_HDR = b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n"
SHP_SAMPLES = [
    _up.TXT,
    _up.FILE_1,
    UNIFONT_HDR + b"*0000A,7,lf\n2,0AC,14,8,(9,10),0\n",
    b"*0,5,Name\n7,3,0\n*00041,3,A\n2,0\n",  # *0 header with only 3 params
    b"*0,5,Name\n7,3,0,0\n*00041,3,A\n2,0\n",
    b"*0,5,Name\n7,3,0,1\n*00041,3,A\n2,0\n",
    b"*0,5,Name\n7,3,0,0,0,0,0\n*00041,3,A\n2,0\n",
    b"*0,5,Name\n7,3\n*00041,3,A\n2,0\n",
    b"*0,5\n7,3,0,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,1\n",
    b"*UNIFONT,6,TXT\n6,2,1,0,0,0\n*00041,3,A\n2,0\n",  # invalid mode
    b"*UNIFONT,6,TXT\n6,2,2,5,0,0\n*00041,3,A\n2,0\n",  # invalid encoding
    b"*UNIFONT,6,TXT\n6,2,2,0,7,0\n*00041,3,A\n2,0\n",  # invalid embed
    b"*UNIFONT,6,TXT\n6,x,2,0,0,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,1,1,0\n*00041,3,A\n2,0\n",
    b"*UNIFONT,6,TXT\n6,2,0,2,2,0\n*00041,3,A\n2,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*00041,3,A\n2,1\n",  # no trailing 0
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*00041,3,A\n",  # record < 2 lines
    b"*UNIFONT,6\n6,2,2,0,0,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*4,3,A\n2,0\n",  # decimal numbers
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*0041,3,A\n2,0\n*0041,4,B\n3,0\n",  # duplicate
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*0041,3,A\n2,0\n,\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*0041,x,A\n2,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*0041,3\n2,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*,3,A\n2,0\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*,3,A\n2,-\n",
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n*00041,3,A\n(),\n",
    b"*00041,3,A\n2,0\n*00042,3,B\n3,0\n*0,1,A\n9,0\n",
    b"*BIGFONT 1\n",
    b"",
    b"2,0\n",
    b"*A,3,B\n2,0\n",
    b"*00041,3, A \n 2 , 8 , ( 1 , 2 ) , 0 \n",
    UNIFONT_HDR + b"*00041,3,A\n2,0\n*0\n",
    # three-line font definition -> oracle returns None -> AttributeError
    b"*UNIFONT,6,TXT\n6,2,2,0,0,0\n7\n*00041,3,A\n2,0\n",
    b"*UNIFONT,6,TXT\n",
]
for s in SHP_SAMPLES:
    case("load", "shp", hx(s), "full")

SHX_SAMPLES = [_up.SHX0, _up.SHX1, _up.SHX2]
b0 = bytes(_up.SHX0)
b1 = bytes(_up.SHX1)
b2 = bytes(_up.SHX2)
SHX_SAMPLES += [
    b0[:10],
    b0[:23],
    b0[:24],
    b0[:60],
    b0[:-3],
    b0[:-3] + b"EOX",
    b0[:23] + b"\x1b" + b0[24:],  # no signature byte
    b0[:24] + b"\x83" + b0[25:],  # first number mismatch
    b0[:26] + b"\x86" + b0[27:],  # last number mismatch
    b0[:28] + b"\x00" + b0[29:],  # zero shape count -> IndexError
    b0.replace(b"AutoCAD-86 shapes 1.0", b"AutoCAD-86 shapes 1.1"),
    b1[:2000],
    b1[:-3] + b"EOF!",
    b1[:-4],
    b2[:-3],
    b2[:-1],
    b2[:30],
    b2[:70],
    b2[:24],
    b2[:26],
    b2[:60] if False else b2[:100],
    b"AutoCAD-86 bigfont 1.0\r\n\x1a",
    b"AutoCAD-86 unknown 1.0",
    b"",
    b"AutoCAD-86 unifont 1.0\r\n\x1a" + bytes([1, 0, 0, 0, 3, 0]) + b"N\x00" + bytes([1, 2, 3, 0, 0, 0]),  # invalid mode
    b"AutoCAD-86 unifont 1.0\r\n\x1a" + bytes([1, 0, 0, 0, 3, 0]) + b"N\x00" + bytes([1, 2, 0, 0, 0, 0]),  # no shapes
    b"AutoCAD-86 unifont 1.0\r\n\x1a" + bytes([1, 0, 0, 0, 3, 0]) + b"N\x00" + bytes([1, 2, 0, 0, 0, 0])
    + bytes([0x41, 0, 4, 0]) + b"a\x00" + bytes([2, 0, 0]),  # one glyph
    b"AutoCAD-86 unifont 1.0\r\n\x1a" + bytes([1, 0, 0, 0, 3, 0]) + b"N\x00" + bytes([1, 2, 0, 0, 0, 0])
    + bytes([0x41, 0, 1, 0]) + b"a\x00" + bytes([2, 0, 0]),  # byte count underflow
    b"AutoCAD-86 unifont 1.0\r\n\x1b",
    # shapes 1.0 with a font definition record (shape 0)
    b"AutoCAD-86 shapes 1.0\r\n\x1a" + bytes([0, 0, 0x41, 0, 2, 0, 0, 0, 5, 0, 0x41, 0, 4, 0])
    + b"\x00" + bytes([6, 2, 2, 0]) + b"A\x00" + bytes([2, 0x10, 0]) + b"EOF",
    b"AutoCAD-86 shapes 1.0\r\n\x1a" + bytes([0, 0, 0x41, 0, 2, 0, 0, 0, 4, 0, 0x41, 0, 4, 0])
    + b"\x00" + bytes([6, 2, 1, 0]) + b"A\x00" + bytes([2, 0x10, 0]) + b"EOF",  # invalid mode
    b"AutoCAD-86 shapes 1.0\r\n\x1a" + bytes([0, 0, 0x41, 0, 2, 0, 0, 0, 2, 0, 0x41, 0, 4, 0])
    + b"\x00" + bytes([6, 0]) + b"A\x00" + bytes([2, 0x10, 0]) + b"EOF",  # short definition
]
for s in SHX_SAMPLES:
    case("load", "shx", hx(s), "full")

# ---- ShapeFile op-scripts --------------------------------------------------

NUMBERS_FILE_1 = [0x26, 0x38, 0x39, 0x41, 0x43, 0x53]
SF_COMMON = [["summary"], ["codes", 0x41], ["codes", 4711], ["item", 0x41], ["item", 4711],
             ["find", hx(b"S")], ["find", hx(b"undefined")], ["find", hx(b"")]]
sf_ops = list(SF_COMMON)
for n in NUMBERS_FILE_1 + [4711, 0]:
    sf_ops.append(["shape", n, False])
    sf_ops.append(["shape", n, True])
    sf_ops.append(["shape_string", n, 0])
sf_ops += [
    ["shapes", NUMBERS_FILE_1, False],
    ["shapes", [0x41, 4711, 0x53], False],
    ["shapes", [], False],
    ["shape_string", 0x41, 77],
]
for t in ["9", "&", "C", "A", "AS8", "A&9C S", "", " ", "\u00e4", "Z", "A\u20ac8"]:
    sf_ops.append(["text", t, False])
sf_ops.append(["text", "A9&C", True])
case("shape_file", "shp", hx(_up.FILE_1), sf_ops)

txt_ops = [["summary"], ["item", 32], ["find", hx(b"spc")], ["find", hx(b"uca")]]
for n in (0x0A, 0x20, 0x41, 0x42, 0x43, 99):
    txt_ops.append(["shape", n, False])
    txt_ops.append(["shape", n, True])
for t in ["A", "ABC", "AB C", "CBA", "\n", "AAA ", ""]:
    txt_ops.append(["text", t, False])
    txt_ops.append(["text", t, True])
case("shape_file", "shp", hx(_up.TXT), txt_ops)

shx2_ops = [["summary"], ["shapes", [0x26, 0x20, 0x21], False], ["text", "&", False],
            ["text", "&!\"#$%", False], ["text", "&!\"#$%", True]]
for n in (0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26):
    shx2_ops.append(["shape", n, False])
case("shape_file", "shx", hx(_up.SHX2), shx2_ops)

shx0_ops = [["summary"]]
for n in (130, 131, 132, 133, 134, 135, 136):
    shx0_ops.append(["shape", n, False])
shx0_ops += [["shapes", [130, 131, 132, 133, 134, 135], False], ["text", "\u0082\u0083\u0084", False]]
case("shape_file", "shx", hx(_up.SHX0), shx0_ops)

shx1_ops = [["summary"], ["codes", 38], ["find", hx(b"")]]
for n in (0x26, 0x41, 0x53, 0x61, 0x7C, 0x20, 0x80, 0xD7, 0xE4):
    shx1_ops.append(["shape", n, False])
    shx1_ops.append(["shape", n, True])
for t in ["Hello World", "isocp 0123456789", "&%$@#!?{}[]|\\", "\u00e4\u00f6\u00fc\u00df", "x" * 3]:
    shx1_ops.append(["text", t, False])
    shx1_ops.append(["text", t, True])
case("shape_file", "shx", hx(_up.SHX1), shx1_ops)

# ---- GlyphCache ------------------------------------------------------------

TEXTS = ["Hello World", "A", "", " ", "9&C", "\n", "AB C\x01D", "\u00e4x\u20ac", "xpA"]
CACHE_OPS: list = [["space_width"], ["measure"], ["empty_box"]]
for n in (1234, 10, 10, 10, 32, 65, 65, 0x38, 0x26, 0x43, 4711, 0, 31):
    CACHE_OPS.append(["shape", n])
    CACHE_OPS.append(["advance", n])
CACHE_OPS += [["same_box", 1234], ["same_box", 65], ["advance", 1234], ["advance", 65]]
for cap in (1, 2.5, 0, 0.0, -1):
    CACHE_OPS.append(["scaling", cap])
for t in TEXTS:
    for cap, wf in ((1.0, 1.0), (2.5, 0.8), (6, 1), (0, 1)):
        CACHE_OPS.append(["length", t, cap, wf])
        CACHE_OPS.append(["glyph_paths", t, cap, wf])
        CACHE_OPS.append(["text_path", t, cap, wf])
for kind, data in (
    ("shp", _up.FILE_1),
    ("shp", _up.TXT),
    ("shx", _up.SHX0),
    ("shx", _up.SHX1),
    ("shx", _up.SHX2),
):
    case("cache", kind, hx(data), CACHE_OPS)

# font whose sub-shape is missing: UnsupportedShapeNumber escapes GlyphCache
SUB_MISSING = (
    b"*UNIFONT,6,TXT\n6,2,0,0,0,0\n*00020,3,spc\n7,99,0\n*00041,3,A\n2,8,(3,4),1,8,(5,6),0\n"
)
case("cache", "shp", hx(SUB_MISSING), [["space_width"], ["shape", 65], ["advance", 66]])
SUB_MISSING_A = (
    b"*UNIFONT,6,TXT\n6,2,0,0,0,0\n*00041,3,A\n7,99,0\n*00020,3,spc\n2,8,(3,4),1,8,(5,6),0\n"
)
case("cache", "shp", hx(SUB_MISSING_A), [["space_width"]])
SUB_X = (
    b"*UNIFONT,6,TXT\n6,2,0,0,0,0\n*00020,3,spc\n2,8,(3,4),0\n*00078,3,x\n7,99,0\n"
)
case("cache", "shp", hx(SUB_X), [["measure"]])
NO_ABOVE = b"*UNIFONT,6,TXT\n0,0,0,0,0,0\n*00041,3,A\n2,8,(1,2),1,8,(6,9),0\n*00078,3,x\n2,8,(1,2),1,8,(6,5),0\n*00070,3,p\n2,8,(1,2),1,8,(6,-4),0\n"
case("cache", "shp", hx(NO_ABOVE), [["measure"], ["space_width"], ["length", "Ax p", 3, 1], ["glyph_paths", "Ax p", 3, 0.5]])
STACK_UNDERFLOW = b"*UNIFONT,6,TXT\n6,2,0,0,0,0\n*00041,3,A\n6,0\n*00020,3,spc\n2,8,(3,4),0\n"
case("cache", "shp", hx(STACK_UNDERFLOW), [["shape", 65], ["measure"]])
case("shape_file", "shp", hx(STACK_UNDERFLOW), [["shape", 65, False], ["text", "A", False]])

# ---- direct render_codes ---------------------------------------------------

def rc(shapes, numbers, stacked=False, start=(0, 0), reset=False):
    case("render_codes", {str(k): v for k, v in shapes.items()}, numbers, stacked, list(start), reset)


rc({1: [0]}, [1])
rc({1: [0x10, 0x20, 0x30, 0]}, [1])
rc({1: [0x1F, 0x2E, 0x3D, 0xFC, 0]}, [1])
rc({1: [2, 0x10, 1, 0x10, 0]}, [1])
rc({1: [2, 0x10, 0]}, [1])
rc({1: [3, 2, 0x10, 0]}, [1])
rc({1: [4, 3, 0x10, 0]}, [1])
rc({1: [3, 0, 0x10, 0]}, [1])
rc({1: [3]}, [1])
rc({1: [5, 0x10, 0x20, 6, 0x30, 6, 0]}, [1])
rc({1: [6, 0]}, [1])
rc({1: [5, 5, 0x10, 6, 0x20, 6, 0x30, 0]}, [1])
rc({1: [7, 2, 0x10, 0], 2: [0x20, 0x30, 0]}, [1])
rc({1: [2, 7, 2, 0x10, 0], 2: [0x20, 0x30, 0]}, [1])
rc({1: [7, 2, 0x10, 0], 2: [7, 1, 0]}, [1])
rc({1: [7, 3, 0x10, 0], 2: [0]}, [1])
rc({1: [7, 1, 0]}, [1])
rc({1: [7]}, [1])
rc({1: [8, 3, 4, 8, -3, -4, 0]}, [1])
rc({1: [2, 8, 3, 4, 1, 8, 5, 6, 0]}, [1])
rc({1: [8, 3]}, [1])
rc({1: [9, 1, 2, 3, 4, 0, 0, 0x10, 0]}, [1])
rc({1: [2, 9, 1, 2, 0, 0, 0]}, [1])
rc({1: [9, 1, 2]}, [1])
rc({1: [14, 8, 5, 5, 0x10, 0]}, [1], False)
rc({1: [14, 8, 5, 5, 0x10, 0]}, [1], True)
rc({1: [14, 1, 0x10, 0]}, [1], False)
rc({1: [14, 3, 2, 0x10, 0]}, [1], False)
rc({1: [14, 7, 2, 0x10, 0], 2: [0x20, 0]}, [1], False)
rc({1: [14, 14, 0x10, 0x20, 0]}, [1], False)
rc({1: [14, 9, 1, 1, 0, 0, 0x10, 0]}, [1], False)
rc({1: [14, 10, 5, 0x12, 0x10, 0]}, [1], False)
rc({1: [14, 11, 1, 2, 0, 5, 0x12, 0x10, 0]}, [1], False)
rc({1: [14, 12, 1, 2, 3, 0x10, 0]}, [1], False)
rc({1: [14, 13, 1, 2, 3, 0, 0, 0x10, 0]}, [1], False)
rc({1: [14, 5, 0x10, 6, 0]}, [1], False)
rc({1: [14, 14]}, [1], False)
rc({1: [14, 6]}, [1], False)
rc({1: [14, 3]}, [1], False)
for stacked in (False, True):
    rc({1: [10, 8, 0x01, 0]}, [1], stacked)
rc({1: [10, 8, 0x00, 0]}, [1])
rc({1: [10, 8, 0x02, 0]}, [1])
rc({1: [10, 8, 0x12, 0]}, [1])
rc({1: [10, 8, -0x12, 0]}, [1])
rc({1: [10, 8, -0x03, 0]}, [1])
rc({1: [10, 8, 0x74, 0]}, [1])
rc({1: [10, 8, -0x74, 0]}, [1])
rc({1: [10, 5, 0x0F, 0]}, [1])
rc({1: [10, 0, 0x02, 0]}, [1])
rc({1: [10, 8]}, [1])
rc({1: [10]}, [1])
rc({1: [2, 10, 8, 0x02, 1, 0x10, 0]}, [1])
rc({1: [3, 2, 10, 8, 0x02, 0]}, [1])
rc({1: [4, 3, 10, 8, 0x04, 0]}, [1])
rc({1: [10, 8, 0x04, 10, 8, 0x40, 0]}, [1], start=(5, 7))
rc({1: [11, 0, 125, 0, 30, 0x44, 0]}, [1])
rc({1: [11, 0, 125, 0, 30, -0x44, 0]}, [1])
rc({1: [11, 10, 0, 0, 18, 0x62, 0]}, [1])
rc({1: [11, 0, 0, 0, 18, 0x62, 0]}, [1])
rc({1: [11, 0, 0, 0, 0, 0x62, 0]}, [1])
rc({1: [11, 0, 0, 1, 0, 0x62, 0]}, [1])
rc({1: [11, 255, 255, 1, 255, 0x62, 0]}, [1])
rc({1: [11, 255, 1, 1, 255, -0x62, 0]}, [1])
rc({1: [11, 0, 1, 0, 9]}, [1])
rc({1: [2, 11, 0, 125, 0, 30, 0x44, 1, 0x10, 0]}, [1])
rc({1: [11, 0, 125, 0, 30, 0x44, 0]}, [1], reset=True)
rc({1: [11, 0, 125, 0, 30, 0x44, 0]}, [1], start=(0, 5), reset=True)
rc({1: [11, 0, 125, 0, 30, 0x44, 8, 3, 3, 0]}, [1, 1], reset=True)
rc({1: [0x10, 0]}, [1, 1, 1], reset=True)
rc({1: [0x10, 0]}, [1, 2, 1], reset=True)
rc({1: [8, 0, 3, 0]}, [1], reset=True)
rc({1: [12, 10, 0, 64, 0]}, [1])
rc({1: [12, 10, 0, -64, 0]}, [1])
rc({1: [12, 10, 0, 127, 0]}, [1])
rc({1: [12, 10, 0, -127, 0]}, [1])
rc({1: [12, 10, 0, 0, 0]}, [1])
rc({1: [12, 0, 0, 5, 0]}, [1])
rc({1: [12, 0, 0, 0, 0]}, [1])
rc({1: [12, 10, 5, 1, 0]}, [1])
rc({1: [2, 12, 10, 0, 64, 0]}, [1])
rc({1: [12, 10, 0]}, [1])
rc({1: [13, 10, 0, 64, 10, 0, -64, 0, 0, 0]}, [1])
rc({1: [13, 10, 0, 64, 0, 0, 0x10, 0]}, [1])
rc({1: [13, 0, 5, 0, 1, 1, 0, 0, 0]}, [1])
rc({1: [2, 13, 10, 0, 64, 0, 0, 0]}, [1])
rc({1: [13, 10, 0]}, [1])
rc({1: [13, 10, 0, 64]}, [1])
rc({1: [13, 10, 0, 64, 0]}, [1])
rc({1: [0x10, 0x20, 0], 2: [0x31, 0]}, [1, 2, 3], start=(1.5, -2.25))
rc({1: [1, 1, 2, 2, 5, 5, 0x10, 0]}, [1])
rc({1: [7, 1, 0]}, [1])
rc({1: [7, 1, 0], 2: [7, 2, 0]}, [2])

# ---- real font fixtures ----------------------------------------------------

FIXTURE_TEXT = ["Hello, World 0123456789", "&%$@#!?{}[]|\\~", "gjpqy Ag", "\u00e4\u00f6\u00fc\u00df\u00c4"]
for stem in ("iso3098",):
    for kind in ("shp", "shx"):
        data = (STROKE / f"{stem}.{kind}").read_bytes()
        case("load", kind, hx(data), "full")
        ops: list = [["summary"]]
        for t in FIXTURE_TEXT:
            ops.append(["text", t, False])
            ops.append(["text", t, True])
        for n in (0x26, 0x39, 0x43, 0x53, 0x41, 0x67, 0x38, 0x25, 0x40, 0xE4, 0x20):
            ops.append(["shape", n, False])
        case("shape_file", kind, hx(data), ops)
        cops: list = [["space_width"], ["measure"], ["empty_box"], ["shape", 0x7E00], ["advance", 0x7E00]]
        for t in FIXTURE_TEXT:
            cops.append(["length", t, 3.5, 1.0])
            cops.append(["glyph_paths", t, 2.5, 0.8])
            cops.append(["text_path", t, 2.5, 0.8])
        case("cache", kind, hx(data), cops)

for stem, kinds in (("kst32b", ("shx", "shp")), ("azomix", ("shx", "shp"))):
    for kind in kinds:
        data = (STROKE / f"{stem}.{kind}").read_bytes()
        case("load", kind, hx(data), "digest")

case("readfile", str(STROKE / "iso3098.shx"))
case("readfile", str(STROKE / "iso3098.SHP"))
case("readfile", str(STROKE / "README.md"))
case("readfile", str(STROKE / "does-not-exist.shx"))

for v in (0, 1, -1, 0x12, 0x74, -0x74, 0x0F, 127, -128, 0xAB):
    case("octant", v)


def test_fonts_shapefile_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-fonts", "fonts_runner")
