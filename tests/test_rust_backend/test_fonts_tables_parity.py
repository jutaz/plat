# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: font name tables, FontFace, FontMeasurements, MonospaceFont, text_size.

Mirrors the pure parts of test_523_text_size.py (MonospaceFont cases with a
plain ``Text``). TrueType metrics (fontTools) and the filesystem font manager
are not portable, see the lane report. ``has_font`` is injected as a set.
"""

from __future__ import annotations

import json

from ezdxf.entities import Text
from ezdxf.fonts import fonts
from ezdxf.fonts.font_face import FontFace, get_weight_str, get_width_str
from ezdxf.fonts.font_measurements import FontMeasurements
from ezdxf.fonts.font_synonyms import FONT_SYNONYMS
from ezdxf.tools.text_size import text_size

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def fl(x):
    if x != x:
        return "nan"
    if x in (float("inf"), float("-inf")):
        return "inf" if x > 0 else "-inf"
    return x


def vj(v):
    return [v.x, v.y]


def path_json(p):
    try:
        start, end = vj(p.start), vj(p.end)
    except IndexError:
        start = end = None
    return {"start": start, "end": end, "cmds": [[int(c.type)] + [vj(v) for v in c] for c in p.commands()]}


def meas(m):
    return [fl(x) for x in m]


class HasFont:
    def __init__(self, names):
        self.names = set(names)

    def __enter__(self):
        self.old = fonts.font_manager.has_font
        fonts.font_manager.has_font = lambda n: n in self.names

    def __exit__(self, *a):
        fonts.font_manager.has_font = self.old


def face_op(face, op):
    n = op[0]
    if n == "props":
        return [face.is_italic, face.is_oblique, face.is_bold, face.weight_str, face.width_str]
    if n == "distance":
        return list(face.distance(FontFace(*op[1])))
    raise AssertionError(n)


def meas_op(m, op):
    n = op[0]
    if n == "scale":
        return meas(m.scale(op[1]))
    if n == "shift":
        return meas(m.shift(op[1]))
    if n == "sfb":
        return meas(m.scale_from_baseline(op[1]))
    if n == "props":
        return [fl(m.cap_top), fl(m.x_top), fl(m.bottom), fl(m.total_height)]
    raise AssertionError(n)


def mono_op(f, op):
    n = op[0]
    if n == "space":
        return f.space_width()
    if n == "measure":
        return meas(f.measurements)
    if n == "width":
        return f.text_width(op[1])
    if n == "width_ex":
        return f.text_width_ex(op[1], op[2], op[3])
    if n == "path":
        return path_json(f.text_path(op[1]))
    if n == "path_ex":
        return path_json(f.text_path_ex(op[1], op[2], op[3]))
    if n == "glyph_paths":
        return [path_json(p) for p in f.text_glyph_paths(op[1], op[2], op[3])]
    raise AssertionError(n)


def norm(x):
    if isinstance(x, float):
        return fl(x)
    if isinstance(x, (list, tuple)):
        return [norm(i) for i in x]
    if isinstance(x, dict):
        return {k: norm(v) for k, v in x.items()}
    return x


def run_ops(obj, ops, fn):
    out = []
    for op in ops:
        try:
            out.append(norm(fn(obj, op)))
        except Exception as e:  # noqa: BLE001 - oracle error names
            out.append({"error": type(e).__name__})
    return out


def expected(c):
    return json.loads(json.dumps(_expected(c)))


def _expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "tables":
            return [
                sorted(fonts.SHX_FONTS.items()),
                sorted(fonts.LFF_FONTS.items()),
                sorted(fonts.TTF_TO_SHX.items()),
                sorted(FONT_SYNONYMS.items()),
                [fonts.DESCENDER_FACTOR, fonts.X_HEIGHT_FACTOR],
            ]
        if fn == "map_ttf":
            return fonts.map_shx_to_ttf(a[0])
        if fn == "map_shx":
            return fonts.map_ttf_to_shx(a[0])
        if fn == "is_shx":
            return fonts.is_shx_font_name(a[0])
        if fn == "map_lff":
            with HasFont(a[1]):
                return fonts.map_shx_to_lff(a[0])
        if fn == "resolve":
            with HasFont(a[2]):
                return fonts.resolve_shx_font_name(a[0], a[1])
        if fn == "weight_str":
            return get_weight_str(a[0])
        if fn == "width_str":
            return get_width_str(a[0])
        if fn == "face":
            return run_ops(FontFace(*a[0]), a[1], face_op)
        if fn == "measurements":
            return run_ops(FontMeasurements(*a[0]), a[1], meas_op)
        if fn == "shx_measurements":
            return meas(fonts.get_font_measurements(a[0], map_shx=False))
        if fn == "mono":
            return run_ops(fonts.MonospaceFont(*a[0]), a[1], mono_op)
        if fn == "text_size":
            t = Text()
            t.dxf.__dict__["height"] = a[0]
            t.dxf.width = a[1]
            t.dxf.text = a[2]
            s = text_size(t)
            return norm([s.width, s.cap_height, s.total_height])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    raise AssertionError(fn)


NAMES = [
    "TXT", "txt", "Txt.shx", "TXT.SHX", "simplex", "SIMPLEX.shx", "isocp", "ISOCP.SHX", "amgdt", "Arial.ttf",
    "arial", "", ".", "txt_____.ttf", "standard.lff", "x.shx", "x.SHX", "a.b.shx", "unknown", "\u00e4.shx",
    "\u00dfa", "romans.ttf", "complex_.ttf", "ITALIC", "gothicg", "SYMETEO.SHX", "scriptc", "SCRIPTS.",
]
case("tables")
for n in NAMES:
    case("map_ttf", n)
    case("map_shx", n)
    case("is_shx", n)
for n in ["txt_____.ttf", "TXT_____.TTF", "isocp.ttf", "simplex_.ttf", "amgdt___.ttf", "nope.ttf", "", "romans__.ttf"]:
    case("map_shx", n)

HAS = [
    [], ["standard.lff"], ["txt_____.ttf"], ["txt.shx"], ["simplex.lff"], ["x.lff", "x.shx"],
    ["TXT.shx"], ["isocp.ttf", "isocp.lff", "isocp.shx"], ["standard.lff", "txt_____.ttf", "txt.shx"],
    ["a.b.lff"], ["x.SHX.lff"], ["\u00e4.lff"],
]
for n in ["TXT", "txt.shx", "simplex", "x", "x.SHX", "isocp", "a.b", "a.b.shx", "", "\u00e4.shx", "\u00e4", "Foo.lff", "ab"]:
    for h in HAS:
        case("map_lff", n, h)
for n in ["TXT", "txt.shx", "simplex", "x", "x.SHX", "isocp.SHX", "a.b", "\u00e4", "", "Foo"]:
    for order in ["", "t", "s", "l", "tsl", "lst", "TSL", "slt", "x", "tt", "sx", "ls", "tl"]:
        for h in HAS:
            case("resolve", n, order, h)

for w in [-1000, -1, 0, 1, 49, 50, 98, 99, 100, 149, 150, 249, 250, 349, 350, 399, 400, 449, 450, 549, 550, 649, 650,
          699, 700, 749, 750, 850, 899, 900, 949, 1000, 1001, 5000, 1000000]:
    case("weight_str", w)
for w in range(-2, 13):
    case("width_str", w)

FACES = [
    ["", "sans-serif", "Regular", 400, 5],
    ["a.ttf", "Arial", "Bold Italic", 700, 3],
    ["", "x", "OBLIQUE", 100, 9],
    ["", "x", "Italic Oblique", 401, 1],
    ["", "x", "", 1000, 0],
    ["", "x", "ital", 0, 12],
    ["", "x", "\u0130talic", 399, 5],
]
for f in FACES:
    case("face", f, [["props"], ["distance", ["", "x", "Regular", 400, 5]], ["distance", f]])

MEAS = [[0, 1, 0.666, 0.333], [-1.5, 2.5, 1.2, 0.7], [0, 0, 0, 0], [3, 1e-300, 1, 1], [0, -2, 1, 1], [1e308, 1e308, 1, 1]]
for m in MEAS:
    case("measurements", m, [["props"], ["scale", 2], ["scale", 0], ["scale", -1.5], ["shift", 3.25], ["shift", -1e308],
                             ["sfb", 5], ["sfb", 0], ["sfb", -2.5], ["sfb", 1e308]])
for n in ["TXT", "txt.shx", "simplex", "x.shx", "", "a", "isocp.SHX"]:
    case("shx_measurements", n)

MONO_TEXTS = ["", "X", "ABC", "   ", "AB\n", "\u00e4\u00f6\u00fc", "\U0001f600x", "A\u0301", "tab\t"]


def mono_ops(texts=MONO_TEXTS):
    ops = [["space"], ["measure"]]
    for t in texts:
        ops += [["width", t], ["path", t], ["width_ex", t, 2, 2], ["path_ex", t, 3, 0.5], ["glyph_paths", t, 1, 1],
                ["path_ex", t, 0, 1], ["path_ex", t, -2, -1.5], ["width_ex", t, 1e200, 1e200]]
    return ops


for args in [
    (3.0, 1.0), (2.0, 2.0), (2.5, -0.5), (1.0,), (0.0, 1.0), (-1.0, 1.0), (1e-9, 1.0), (1.0, 1.0, 5.0, 0.5, 0.25),
    (3.0, 0.0), (1e300, 1e10),
]:
    case("mono", list(args), mono_ops())

# test_523 (Text without document -> MonospaceFont)
for h, w, s in [
    (3.0, 1.0, ""), (0, 1, "Test"), (3.0, 1.0, "X"), (3.0, 1.0, "ABC"), (3.0, 1.0, ".,!"), (3.0, 1.0, "   "),
    (2.0, 2.0, "ABC"), (2.0, 2.0, ".,!"), (2.0, 2.0, "   "), (3.0, 1.0, "ABC\n"), (3.0, 1.0, "ABC\r"),
    (3.0, 1.0, "AB^I"), (3.0, 1.0, "AB%%d"), (1e-10, 1, "ab"), (-5, 2, "ab"), (1e-9, 1, "ab"), (0.0, -2.0, "\u00e4b"),
    (2.5, 0.8, "Hello World"), (1e-8, 3, "x"), (7, 0, "abc"),
]:
    case("text_size", h, w, s)


def test_fonts_tables_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-fonts", "fonts_runner")
