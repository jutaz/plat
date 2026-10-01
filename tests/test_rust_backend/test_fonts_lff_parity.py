# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LibreCAD font (.lff) parser, glyph rendering and GlyphCache vs Rust.

Mirrors test_540_lff_parser.py (EXAMPLE is imported from it) and parses the real
fixtures in ``fonts/strokefonts``. Python is the live oracle; text crosses as
JSON strings, paths as command lists (type + points), exceptions by type name.
``LCFont`` and ``GlyphCache`` are driven by op-scripts, an op that raises yields
``{"error": name}`` and the script goes on.
"""

from __future__ import annotations

import importlib.util

from ezdxf.fonts import lff

from ._bridge import REPO_ROOT, assert_parity

_spec = importlib.util.spec_from_file_location(
    "_upstream_540", REPO_ROOT / "tests" / "test_05_tools" / "test_540_lff_parser.py"
)
_up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_up)  # type: ignore[union-attr]

STROKE = REPO_ROOT / "fonts" / "strokefonts"
CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def fl(x):
    """Non-finite floats cannot cross JSON, both sides use strings."""
    if x != x:
        return "nan"
    if x in (float("inf"), float("-inf")):
        return "inf" if x > 0 else "-inf"
    return x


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


def glyph_json(g):
    return [g.code, [[[fl(x) for x in v] for v in pl] for pl in g.polylines]]


def summary(font):
    return {
        "name": font.name,
        "letter_spacing": fl(font.letter_spacing),
        "word_spacing": fl(font.word_spacing),
        "len": len(font),
        "glyphs": [[k, g.code, glyph_json(g)[1]] for k, g in font._glyphs.items()],
    }


def font_op(font, op):
    name = op[0]
    if name == "summary":
        return summary(font)
    if name == "get":
        g = font.get(op[1])
        return None if g is None else glyph_json(g)
    if name == "item":
        return glyph_json(font[op[1]])
    if name == "path":
        return path_json(font.get(op[1]).to_path())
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
    raise AssertionError(name)


def run_ops(obj, ops, fn):
    out = []
    for op in ops:
        try:
            out.append(fn(obj, op))
        except Exception as e:  # noqa: BLE001 - oracle error names
            out.append({"error": type(e).__name__})
    return out


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "lff_props":
            n, ls, ws = lff.parse_properties(a[0].split("\n"))
            return [n, fl(ls), fl(ws)]
        if fn == "lff_scan_int":
            return lff.scan_int_ex(a[0])
        if fn == "lff_loads":
            return summary(lff.loads(a[0]))
        if fn == "lff_font":
            return run_ops(lff.loads(a[0]), a[1], font_op)
        if fn == "lff_cache":
            return run_ops(lff.GlyphCache(lff.loads(a[0])), a[1], cache_op)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    raise AssertionError(fn)


# ---- scan_int_ex / properties ----------------------------------------------

for s in [
    "", "[", "[]", "[a]", "[a", "[0000]", "[000a]", "[000A]", "[000A", "[#000A]",
    "[#000A X", "[# 0 0 0 A] X", "[# 0. 0 0 A X", "[# 0. 0 0 A a", "[xyz]", "[ff] \u00c4",
    "[00c2] \u00c2", "]", "[ffffffffffff]", "A[1]", "[\u0660\u0661]", "[1]2]",
]:
    case("lff_scan_int", s)

for s in [
    "# Name: Foo\n# LetterSpacing: 1.5\n# WordSpacing: 2",
    "#Name:Foo",
    "# Name: Foo: Bar\n",
    "# Name : Foo\n",
    "  # Name: Foo  \n# Name: Second",
    "# LetterSpacing: abc\n# WordSpacing: 1e3",
    "# LetterSpacing: 1_0\n# WordSpacing: 1__0",
    "# LetterSpacing: inf\n# WordSpacing: nan",
    "# LetterSpacing: -.5\n# WordSpacing: +3.",
    "# LetterSpacing:\n# WordSpacing:  ",
    "# LetterSpacing: 0x10\n# WordSpacing: 1,5",
    "# LetterSpacing: \u0663\n# WordSpacing: 4",
    "# letterspacing: 3",
    "Name: Foo",
    "",
    "# Name: \u00c4\u00d6\n",
    "# Name:\u3000x\u3000\n",
    "#: x",
    "# LetterSpacing: 1e400\n# WordSpacing: -1e400",
    "# LetterSpacing: 1e-400",
    "# LetterSpacing: Infinity\n# WordSpacing: -iNf",
    "# LetterSpacing: 1.\n# WordSpacing: .1",
    "# LetterSpacing: 1 2\n",
    "# LetterSpacing: _1\n# WordSpacing: 1_",
]:
    case("lff_props", s)

# ---- loads -----------------------------------------------------------------

LOADS = [
    _up.EXAMPLE,
    "",
    "[0041] A\n0,0;1,1\n",
    "[0041] A\n0,0;1,1\n[0041] A\n5,5;6,6\n",
    "[41] A\n0,0;1,1",
    "[0041 A\n0,0;1,1",
    "[zz] A\n0,0;1,1",
    "[0000] zero\n0,0;1,1\n",
    "[0041] A\n",
    "[0041] A\nC0042\n0,0;1,1\n",
    "[0041] A\n0,0;1,1\n[0042] B\nC0041\n2,2;3,3\n[0043] C\nC0042\n4,4;5,5\n",
    "[0042] B\nC0041\n2,2;3,3\n[0041] A\n0,0;1,1\n",
    "[0042] B\nCzz\n2,2;3,3\n",
    "[0042] B\nC\n2,2;3,3\n",
    "[0041] A\nC0041\n2,2;3,3\n",
    "[0041] A\n1;2\n3,x;A4,5,A0.5,9\n,;,\n0,0,0,0\n",
    "[0041] A\n1,2,A0.5;3,4;5,6,A-1\n",
    "[0041] A\r\n0,0;1,1\r\n[0042] B\r\n1,1;2,2\r\n",
    "[0041] A\n  0,0;1,1  \n\n\n   \n2,2;3,3\n",
    "[0041] A\n# comment\n0,0;1,1\n   # indented comment\n",
    "#only\n#comments\n",
    "junk\n[0041] A\n0,0;1,1\n",
    "[0041]\n0,0;1,1\n",
    "[\n0,0;1,1\n",
    "[]\n0,0;1,1\n",
    "[0041] A\nA1,2;A3,4\n",
    "[0041] A\n1.5e2,2e-1;nan,inf\n",
    "[0041] A\n0x10,2;1_0,3\n",
    "[0041] A\n\u0661,2;3,4\n",
    "[0041] A\n1,2;3\n",
    "[20ac] \u20ac\n0,0;3,4\n[1F600] x\n1,1;2,2\n",
    "[0041] A\n0,0;1,1\nC0042\n",
    "[0041] A\n0,0;1,1\n[0042] B\nC0041\n",
    "[0041]\nC0042\n",
    "[ 41 ] A\n0,0;1,1\n",
    "[-41] A\n0,0;1,1\n",
    "[+41] A\n0,0;1,1\n",
    "[4_1] A\n0,0;1,1\n",
    "[0x41] A\n0,0;1,1\n",
    "[#41] A\n0,0;1,1\n",
]
for s in LOADS:
    case("lff_loads", s)

# ---- glyph to_path ---------------------------------------------------------

PATH_FONT = (
    "# Name: P\n# LetterSpacing: 1\n# WordSpacing: 4\n"
    "[0041] A\n0,0;3,9;6,0\n0.8333,2.5;5.1666,2.5\n"
    "[0042] B\n0,0;4,0,A1;4,4;0,4,A-1;0,0\n"
    "[0043] C\n0,0;4,0,A0.5;4,4,A-0.5;0,4\n"
    "[0044] D\n0,0;4,0,A1e-7;4,4\n"
    "[0045] E\n0,0;0,0,A1;0,0\n"
    "[0046] F\n0,0;4,0,A1000;4,4\n"
    "[0047] G\n0,0\n"
    "[0048] H\n0,0;0,0\n"
    "[0049] I\n0,0;4,0,A-0.0000011;4,4\n"
    "[004a] J\n0,0;4,0,A0.0000011;4,4\n"
    "[004b] K\n0,0;2,0,A2;4,0,A-2;6,0\n"
    "[004c] L\n0,0;4,4,A1\n"
    "[004d] M\n0,0;4,0,A-1\n"
    "[004e] N\n3,3;3,3;3,3\n"
    "[004f] O\n0,0;1,0,A0.4142;1,1,A-0.4142;0,1,A0.4142;0,0\n"
    "[0050] P\n0,0;0,4,A1\n"
    "[0051] Q\n0,0;4,0,A1\n0,0;4,0,A-1\n"
    "[0052] R\n1,1;1,1.00000000001,A1;5,5\n"
    "[0053] S\n0,0;4,0\n1,1;5,1,A0.7\n"
    "[0054] T\n0,0;4,0,A5;4,4\n"
    "[0055] U\n0,0;4,0,A0.0000011;4,4,A1\n"
    "[0056] V\n0,0;100000,0,A1;100000,100000\n"
    "[0070] p\n0,-3;0,6;2.5,6;4,4.5,A-0.4142;4,1.5;2.5,0,A-0.4142;0,0\n"
    "[0078] x\n0,0;4,6\n0,6;4,0\n"
)
PATH_OPS: list = [["summary"]]
for code in [0x41 + i for i in range(0x16)] + [0x70, 0x78, 0x4000]:
    PATH_OPS.append(["path", code])
    PATH_OPS.append(["get", code])
PATH_OPS += [["item", 0x41], ["item", 0x9999]]
case("lff_font", PATH_FONT, PATH_OPS)
case("lff_font", _up.EXAMPLE, [["summary"], ["get", 36], ["get", 194], ["get", 1], ["path", 112], ["path", 36],
                               ["path", 65], ["path", 194], ["path", 120], ["item", 65], ["item", 66]])

# ---- GlyphCache ------------------------------------------------------------

TEXTS = ["Hello World", "A", "", " ", "xpA", "\n", "A\tB", "\u00c2A", "A\u20acx", "p x A", "\x01A", "AA  AA"]


def cache_ops(codes, texts=TEXTS):
    ops: list = [["space_width"], ["measure"], ["empty_box"]]
    for n in codes:
        ops.append(["shape", n])
        ops.append(["advance", n])
        ops.append(["advance", n])
    for cap in (1, 2.5, 0, 0.0, -1):
        ops.append(["scaling", cap])
    for t in texts:
        for cap, wf in ((1.0, 1.0), (2.5, 0.8), (6, 1), (0, 1)):
            ops.append(["length", t, cap, wf])
            ops.append(["glyph_paths", t, cap, wf])
            ops.append(["text_path", t, cap, wf])
    return ops


COMMON = [0, 10, 31, 32, 33, 65, 65, 66, 0x70, 0x78, 0xC2, 0x1234, 4711, -1]
case("lff_cache", _up.EXAMPLE, cache_ops(COMMON))
case("lff_cache", PATH_FONT, cache_ops(COMMON + [0x42, 0x43, 0x44, 0x45, 0x47, 0x48, 0x4B, 0x4F, 0x51, 0x53]))

# fonts that cannot build a cache
case("lff_cache", "", [["space_width"]])
case("lff_cache", "[0041] A\n0,0;1,1\n", [["space_width"]])
case("lff_cache", "[0041] A\n0,0;1,1\n[0078] x\n0,0;1,1\n", [["space_width"]])
case("lff_cache", "[0041] A\n0,0;1,1\n[0078] x\n0,0;1,1\n[0070] p\n0,0;1,1\n", [["measure"], ["scaling", 2]])
# glyph "A" without any vertex -> empty path -> bbox of nothing
case("lff_cache", "[0041] A\n#\n[0078] x\n0,0;1,1\n[0070] p\n0,0;1,1\n", [["measure"]])
# flat "A": zero cap height -> scaling factor 1.0
case("lff_cache", "[0041] A\n0,5;3,5\n[0078] x\n0,5;1,5\n[0070] p\n0,0;1,1\n",
     [["measure"], ["scaling", 7], ["length", "Ap", 7, 2], ["glyph_paths", "Ap", 7, 0.5]])
# negative letter/word spacing
case("lff_cache", "# LetterSpacing: -1\n# WordSpacing: -2\n[0041] A\n0,0;3,9\n[0078] x\n0,0;1,5\n[0070] p\n0,-2;1,1\n",
     [["space_width"], ["advance", 65], ["advance", 32], ["length", "A A", 3, 1], ["text_path", "xAp", 9, 1]])

# ---- real font fixtures ----------------------------------------------------

FIXTURE_TEXT = ["Hello, World 0123456789", "&%$@#!?{}[]|\\~", "gjpqy Ag", "\u00e4\u00f6\u00fc\u00df\u00c4",
                "\u00c0\u00c1\u20ac", "AAA", " A A "]
for stem in ("iso3098", "iso3098_i", "kst32b"):
    text = (STROKE / f"{stem}.lff").read_text(encoding="utf8")
    font_ops: list = [["summary"]]
    for n in (0x41, 0x42, 0x67, 0x26, 0xC4, 0xC0, 0x7C, 0x7E00, 0x20AC, 0x39):
        font_ops.append(["path", n])
    case("lff_font", text, font_ops)
    case("lff_cache", text, cache_ops((65, 66, 0x26, 0x39, 0xC4, 0x20AC, 0x7E00, 32, 126), FIXTURE_TEXT))

# azomix is 5 MB: load only, cache ops on a few glyphs
azomix = (STROKE / "azomix.lff").read_text(encoding="utf8")
case("lff_font", azomix, [["get", 65], ["path", 65], ["path", 0x26], ["path", 0xC4], ["path", 0x7E00]])
case("lff_cache", azomix, [["space_width"], ["measure"], ["empty_box"], ["length", "Hello World", 3.5, 1.0],
                           ["text_path", "Hello &9", 2.5, 0.8]])


def test_fonts_lff_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-fonts", "fonts_runner")
