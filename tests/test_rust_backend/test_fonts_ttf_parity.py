# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TrueType rendering (`ezdxf.fonts.ttfonts.TTFontRenderer`, fontTools) vs Rust (ttf-parser).

Both sides load the SAME pinned font file (``rust/crates/dxf-fonts/data/DejaVuSans.ttf``),
never the system font scan. Covers the TrueType parts of upstream
``test_515a_fonts_truetype.py`` (space/text width, ex-variants, text path, measurements,
font name, cmap misses -> .notdef) and ``test_523_text_size.py::test_estimate_mtext_extents``
with a TrueType font. Python is the live oracle, errors compare by exception type name.

Un-marked from test_nonportable_evidence (fontTools needed by the oracle, Rust matches):
TestTrueTypeFont.test_space_width / test_text_width / test_text_width_ex / test_text_path /
test_text_path_ex, test_get_font_measurement (TrueType part), test_estimate_mtext_extents.
"""

from __future__ import annotations

import math
import pathlib
import tempfile

import pytest

pytest.importorskip("fontTools")

from ezdxf.fonts import fonts  # noqa: E402
from ezdxf.fonts.ttfonts import TTFontRenderer  # noqa: E402
from ezdxf.math import BoundingBox2d  # noqa: E402
from ezdxf.tools.text import estimate_mtext_content_extents  # noqa: E402
from fontTools.ttLib import TTFont  # noqa: E402

from ._bridge import REPO_ROOT, assert_parity  # noqa: E402

FONT = REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "data" / "DejaVuSans.ttf"
PKG = "dxf-fonts"
BIN = "fonts_runner"

CASES: list[dict] = []

TEXTS = ["1234", "Hello World", "AV To WA", "Äöü€ß", " ", "", "a b", "\u4e2d\u6587 miss", "\U0001f600x"]
CHARS = ["A", "x", "p", " ", "1", "g", "Ä", "€", "\u4e2d", "\U0001f600", "\u0000", "W"]


def case(*ops_args) -> None:
    CASES.append({"id": f"ttf:{len(CASES)}", "fn": "ttf", "args": list(ops_args)})


def fl(x):
    if x != x:
        return "nan"
    if x in (float("inf"), float("-inf")):
        return "inf" if x > 0 else "-inf"
    return x


def vj(v):
    return [fl(v.x), fl(v.y)]


def path_json(p):
    try:
        start, end = vj(p.start), vj(p.end)
    except IndexError:
        start = end = None
    cmds = [[int(c.type)] + [vj(v) for v in c] for c in p.commands()]
    return {"start": start, "end": end, "cmds": cmds}


def guarded(fn):
    try:
        return fn()
    except Exception as e:  # noqa: BLE001 - the exception type name is the result
        return {"error": type(e).__name__}


def renderer(kerning: bool, path: str = str(FONT)) -> TTFontRenderer:
    return TTFontRenderer(TTFont(path, fontNumber=0), kerning=kerning)


def gid(r, c):
    name = r.cmap.get(ord(c))
    return None if name is None else r.font.getGlyphID(name)


def ttf_op(r: TTFontRenderer, op):
    n = op[0]
    if n == "width":
        return fl(r.get_glyph_width(op[1]))
    if n == "gid":
        return gid(r, op[1])
    if n == "kern":
        return fl(r.kerning.get(op[1], op[2])) if op[1] else 0.0
    if n == "name":
        return r.font_name
    if n == "space":
        return fl(r.space_width)
    if n == "measure":
        return [fl(x) for x in r.font_measurements]
    if n == "scale":
        return fl(r.get_scaling_factor(op[1]))
    if n == "has_kern":
        return type(r.kerning).__name__ == "KerningTable"
    if n == "glyph":
        return path_json(r.get_glyph_path(op[1]))
    if n == "length":
        return fl(r.get_text_length(op[1], op[2], op[3]))
    if n == "glyph_paths":
        return [path_json(p) for p in r.get_text_glyph_paths(op[1], op[2], op[3])]
    if n == "path":
        return path_json(r.get_text_path(op[1], op[2], op[3]))
    if n == "font":
        f = fonts._UnmanagedTrueTypeFont(str(FONT), op[1], op[2])
        sub = [guarded(lambda o=o: font_op(f, o)) for o in op[3]]
        return [fl(f.space_width()), [fl(x) for x in f.measurements], sub]
    raise AssertionError(n)


def font_op(f, op):
    n = op[0]
    if n == "space":
        return fl(f.space_width())
    if n == "measure":
        return [fl(x) for x in f.measurements]
    if n == "width":
        return fl(f.text_width(op[1]))
    if n == "width_ex":
        return fl(f.text_width_ex(op[1], op[2], op[3]))
    if n == "path":
        return path_json(f.text_path(op[1]))
    if n == "path_ex":
        return path_json(f.text_path_ex(op[1], op[2], op[3]))
    if n == "glyph_paths":
        return [path_json(p) for p in f.text_glyph_paths(op[1], op[2], op[3])]
    raise AssertionError(n)


def expected(c):
    path, kerning, ops = c["args"]
    try:
        r = renderer(kerning, path)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    return [guarded(lambda o=o: ttf_op(r, o)) for o in ops]


FONT_SUBOPS = [
    ["space"],
    ["measure"],
    ["width", "1234"],
    ["width", "   "],
    ["width", ""],
    ["width_ex", "1234", 3.0, 2.0],
    ["width_ex", "Hello", 1.0, 0.5],
    ["path", "1234"],
    ["path", ""],
    ["path_ex", "1234", 3.0, 2.0],
    ["path_ex", "Äg€", 2.5, 1.0],
    ["glyph_paths", "A B", 1.0, 1.0],
    ["glyph_paths", "\u4e2d", 2.0, 0.75],
]

# Upstream TestTrueTypeFont: DejaVuSans.ttf, cap height 2.5.
for _cap, _wf in [(2.5, 1.0), (3.0, 2.0), (1.0, 0.5), (0.0, 1.0)]:
    case(str(FONT), False, [["font", _cap, _wf, FONT_SUBOPS]])

# glyph widths incl. .notdef fallback, cmap misses, name, measurements
case(str(FONT), False, [["name"], ["space"], ["measure"], ["has_kern"]] + [["width", c] for c in CHARS])
case(str(FONT), False, [["gid", c] for c in CHARS])
case(str(FONT), False, [["glyph", c] for c in CHARS])

# kerning with/without
for _kern in (False, True):
    ops = [["has_kern"]]
    ops += [["kern", a, b] for a, b in [("A", "V"), ("T", "o"), ("W", "A"), ("A", "A"), ("\u4e2d", "A"), ("", "A")]]
    for t in TEXTS:
        ops += [["length", t, 1.0, 1.0], ["length", t, 2.5, 1.0], ["length", t, 3.0, 2.0]]
        ops += [["glyph_paths", t, 1.0, 1.0], ["glyph_paths", t, 3.0, 2.0], ["path", t, 2.5, 0.75]]
    ops += [["scale", 1.0], ["scale", 2.5], ["scale", 0.0]]
    case(str(FONT), _kern, ops)

# Synthetic fonts derived from the pinned DejaVuSans: cubic glyf points and a gvar variable font.
SYN_DIR = pathlib.Path(tempfile.mkdtemp(prefix="ttf_parity_"))


def _synthetic_cubic() -> str:
    from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphCoordinates, flagCubic, flagOnCurve

    font = TTFont(str(FONT))
    glyf = font["glyf"]
    on, off = flagOnCurve, flagCubic
    # "A": mixed contour (on, cubic pair, on, cubic pair, line back), all-cubic contour, quad+cubic.
    pts = [(0, 0), (100, 300), (400, 300), (500, 0), (600, 100), (700, 200), (800, 0), (400, -100)]
    flags = [on, off, off, on, off, off, on, on]
    pts2 = [(100, 500), (200, 900), (400, 900), (500, 500), (400, 400), (200, 400)]
    flags2 = [off] * 6
    pts3 = [(0, 1000), (50, 1100), (150, 1100), (200, 1000), (100, 950)]
    flags3 = [on, on, on, on, on]
    for char, (p, f, ends) in {
        "A": (pts + pts2 + pts3, flags + flags2 + flags3, [7, 13, 18]),
        "x": (pts, flags, [7]),
        "p": (pts2 + pts3, flags2 + flags3, [5, 10]),
    }.items():
        g = Glyph()
        g.numberOfContours = len(ends)
        g.coordinates = GlyphCoordinates(p)
        g.flags = bytearray(f)
        g.endPtsOfContours = ends
        g.program = __import__("fontTools.ttLib.tables.ttProgram", fromlist=["Program"]).Program()
        g.program.fromBytecode(b"")
        glyf[font.getBestCmap()[ord(char)]] = g
    font["glyf"].extended = True
    path = SYN_DIR / "cubic.ttf"
    font.save(str(path))
    return str(path)


def _synthetic_variable() -> str:
    from fontTools.ttLib import newTable
    from fontTools.ttLib.tables._g_l_y_f import GlyphCoordinates
    from fontTools.ttLib.tables._f_v_a_r import Axis, NamedInstance
    from fontTools.ttLib.tables.TupleVariation import TupleVariation

    font = TTFont(str(FONT))
    fvar = newTable("fvar")
    axis = Axis()
    axis.axisTag, axis.minValue, axis.defaultValue, axis.maxValue, axis.axisNameID = "wght", 100, 400, 900, 256
    fvar.axes = [axis]
    fvar.instances = []
    font["fvar"] = fvar
    gvar = newTable("gvar")
    gvar.version, gvar.reserved = 1, 0
    gvar.variations = {n: [] for n in font.getGlyphOrder()}
    for char in "xAp":
        name = font.getBestCmap()[ord(char)]
        n = len(font["glyf"][name].coordinates) + 4
        gvar.variations[name] = [TupleVariation({"wght": (0.0, 1.0, 1.0)}, [(50, 70)] * n)]
    font["gvar"] = gvar
    path = SYN_DIR / "variable.ttf"
    font.save(str(path))
    return str(path)


SYNTHETIC = {"cubic": _synthetic_cubic(), "variable": _synthetic_variable()}
for _path in SYNTHETIC.values():
    ops = [["name"], ["measure"], ["has_kern"]] + [["glyph", c] for c in "xAp1gÄ"]
    ops += [["width", c] for c in "xAp1"]
    ops += [["glyph_paths", "xAp", 2.0, 1.0], ["path", "A x", 2.5, 0.75], ["length", "xAp", 2.0, 1.0]]
    case(_path, False, ops)

# missing file
case(str(FONT) + ".missing", False, [["name"]])


def test_pinned_font_exists():
    assert FONT.is_file()
    assert (FONT.parent / "LICENSE-DejaVu.txt").is_file()


def test_synthetic_fonts_exercise_the_gaps():
    from fontTools.ttLib.tables._g_l_y_f import flagCubic

    cubic = TTFont(SYNTHETIC["cubic"])
    a = cubic["glyf"][cubic.getBestCmap()[ord("A")]]
    assert any(f & flagCubic for f in a.flags)
    r = renderer(False, SYNTHETIC["cubic"])
    assert any(c.type.name == "CURVE4_TO" for c in r.get_glyph_path("A").commands())
    var = TTFont(SYNTHETIC["variable"])
    assert "fvar" in var and "gvar" in var
    # Oracle draws the default instance: gvar deltas do not change the outline.
    assert path_json(renderer(False, SYNTHETIC["variable"]).get_glyph_path("A")) == path_json(
        renderer(False).get_glyph_path("A")
    )


def test_ttf_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)


# --- upstream test_515a TestTrueTypeFont shape (plausibility on the oracle itself) ------


def test_upstream_plausibility_on_pinned_font():
    f = fonts._UnmanagedTrueTypeFont(str(FONT), 2.5)
    assert f.space_width() > 1
    assert f.text_width("1234") > 7.5
    assert f.text_width_ex("1234", cap_height=3, width_factor=2) > 19
    box = BoundingBox2d(f.text_path("1234").control_vertices())
    assert box.size.x > 7.5 and box.size.y > 2.5
    assert len(f.measurements) == 4


# --- test_523 test_estimate_mtext_extents with a TrueType font ---------------------------

ESTIMATE = [
    # content, cap_height, column width, line spacing
    ("XXXXXXXXXXXX\\PYYYY\\PZ", 2.0, 8.0, 1.0),
    ("XXXXXXXXXXXX\\PYYYY\\PZ", 2.0, 0.0, 1.0),
    ("Hello World\\P\\Pläuft", 3.0, 0.0, 1.5),
    ("   ", 2.0, 0.0, 1.0),
    ("", 2.0, 0.0, 1.0),
    ("AV To WA\\Pg", 2.5, 10.0, 1.0),
]


def estimate(content, cap, width, spacing):
    font = fonts._UnmanagedTrueTypeFont(str(FONT), cap)
    return list(estimate_mtext_content_extents(content, font, width, spacing))


def test_estimate_mtext_extents_ttf_oracle_vs_rust_widths(tmp_path):
    """Rust has no TrueType `estimate_mtext_content_extents` driver yet, so the TrueType
    inputs of the estimate (text widths per line, space width, cap height) are compared and
    the estimate is evaluated from the Rust values with the oracle's algorithm."""
    from ezdxf.tools.text import _SAFETY_FACTOR, fast_plain_mtext, leading

    cases = []
    for i, (content, cap, width, spacing) in enumerate(ESTIMATE):
        lines = fast_plain_mtext(content, split=True)
        sub = [["width", ln] for ln in lines] + [["space"], ["measure"]]
        cases.append(
            {"id": f"est:{i}", "fn": "ttf", "args": [str(FONT), False, [["font", cap, 1.0, sub]]]}
        )
    from ._bridge import run_rust_runner

    got = run_rust_runner(cases, tmp_path, PKG, BIN)
    for i, (content, cap, width, spacing) in enumerate(ESTIMATE):
        space, measures, widths = got[f"est:{i}"][0]
        lines = fast_plain_mtext(content, split=True)
        max_width, height = 0.0, 0.0
        cap_height = measures[1]
        if any(lines):
            count = 0
            for ln, w in zip(lines, widths):
                if w == 0 and ln:
                    w = len(ln) * space
                if width > 0.0:
                    count += math.ceil(w / width)
                    w = min(w, width)
                else:
                    count += 1
                max_width = max(max_width, w)
            sp = leading(cap_height, spacing) - cap_height
            height = cap_height * count + sp * (count - 1)
        assert [max_width * _SAFETY_FACTOR, height] == estimate(content, cap, width, spacing)
