# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons.drawing.hpgl2 against Rust (mirrors test_825).

`_RenderBackend` crosses as op-scripts (first error aborts): configure, point,
line, solid_lines, path, filled_paths, polygon, pen_width, bytes. Inputs are
built identically on both sides (see test_backends_json_parity for the path
spec). Also the module level functions `pe_encode`, `polyline_encoder`,
`path_encoder`, `alpha_to_opacity`, `resolve_pen_color`, `make_pc`,
`map_lineweight_to_stroke_width`, `compile_hpgl2` and `layout.Page` size in mm.
Bytes cross as hex.
Not covered: `PlotterBackend.get_bytes/compatible/low|normal|high_quality`
(Recorder/Player, layout placement matrix and cropping; upstream test_825 uses
them, e.g. `test_empty_page`, the PE7 line and BR curve asserts are reproduced
here through `_RenderBackend` with the same settings), `draw_image`,
NaN/inf (cannot cross JSON).
Oracle quirks mirrored: `resolve_pen_width` caches under the *processed* width
in ABSOLUTE mode, so a later raw width equal to an earlier processed one hits the
cache; `configure` never clears that cache.
"""

from __future__ import annotations

from ezdxf import colors
from ezdxf.addons.drawing import hpgl2, layout
from ezdxf.addons.drawing.backend import BkPoints2d
from ezdxf.addons.drawing.config import Configuration, LineweightPolicy
from ezdxf.addons.drawing.properties import BackendProperties
from ezdxf.math import Vec2

from ._bridge import assert_parity
from .test_backends_json_parity import CURVY, CURVY_CLOSED, MOVE_FIRST, NESTED, OPEN_TRI, TRI, rect, multi, to_path

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


RED = ["#ff0000", 0.25, 1]
BLUE = ["#0000ff80", 0.5, 2]
WHITE = ["#ffffff", 0.13, 3]
RED_PEN2 = ["#ff0000", 0.25, 2]
THIN = ["#00ff00", 0.0, 1]
HEAVY = ["#123456", 3.0, 7]
LINES2 = [[[0, 0], [10, 0]], [[0, 5], [10, 5.55]]]
DEFAULT_SETTINGS = [0.001, 0.05, 0.15]


def script(page, *ops, settings=DEFAULT_SETTINGS, curves=True, decimals=1, base=64):
    spec = {"page": page, "settings": settings, "curves": curves, "decimals": decimals, "base": base}
    case("plt_script", spec, *ops)


def bp(v):
    return BackendProperties(color=v[0], lineweight=v[1], pen=v[2])


def v2(p):
    return Vec2(p[0], p[1])


def py_script(spec, *ops):
    w, h, units = spec["page"]
    page = layout.Page(w, h, layout.Units(units))
    s = spec["settings"]
    settings = layout.Settings(max_stroke_width=s[0], min_stroke_width=s[1], fixed_stroke_width=s[2])
    b = hpgl2._RenderBackend(
        page, settings=settings, curves=spec["curves"], decimal_places=spec["decimals"], base=spec["base"]
    )
    out = []
    for op in ops:
        name, a = op[0], op[1:]
        if name == "configure":
            policy, minlw, scaling = a[0]
            b.configure(
                Configuration(
                    lineweight_policy=LineweightPolicy[policy], min_lineweight=minlw, lineweight_scaling=scaling
                )
            )
        elif name == "point":
            b.draw_point(v2(a[0]), bp(a[1]))
        elif name == "line":
            b.draw_line(v2(a[0]), v2(a[1]), bp(a[2]))
        elif name == "solid_lines":
            b.draw_solid_lines([(v2(x), v2(y)) for x, y in a[0]], bp(a[1]))
        elif name == "path":
            b.draw_path(to_path(a[0]), bp(a[1]))
        elif name == "filled_paths":
            b.draw_filled_paths([to_path(p) for p in a[0]], bp(a[1]))
        elif name == "polygon":
            b.draw_filled_polygon(BkPoints2d([v2(p) for p in a[0]]), bp(a[1]))
        elif name == "pen_width":
            out.append(b.resolve_pen_width(a[0]))
        elif name == "bytes":
            out.append(b.get_bytes().hex())
        else:
            raise AssertionError(name)
    return out


BYTES = ["bytes"]

# --- TestPlotterBackend (test_825) through _RenderBackend: Page(0, 0) ---
ZERO = [0, 0, 4]
script(ZERO, ["line", [0, 0], [100, 100], RED], BYTES, curves=False, decimals=0, base=32)  # compatible()
script(ZERO, ["path", {"start": [0, 0], "ops": [["C", [25, 0], [75, 100], [100, 100]]]}, RED], BYTES, decimals=2)  # high_quality()
script(ZERO, ["point", [0, 0], ["#000000", 0.25, 1]], BYTES)
script(ZERO, BYTES)

# --- pages, units, settings ---
for page in ([297, 210, 4], [29.7, 21.0, 5], [11, 8.5, 1], [800, 600, 2], [595, 842, 3], [10.04, 0.06, 4], [123.456, 99.99, 4]):
    script(page, ["line", [0, 0], [100, 100], RED], BYTES)
    case("plt_page_mm", *page)
case("plt_page_mm", 1, 1, 9)
script([1, 1, 9], BYTES)
for st in ([0.001, 0.05, 0.15], [0.01, 0.2, 0.5], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0033, 0.17, 0.777]):
    for pol in ("ABSOLUTE", "RELATIVE", "RELATIVE_FIXED"):
        script(
            [297, 210, 4], ["configure", [pol, None, 1.0]], ["pen_width", 0.25], ["pen_width", 2.11], ["pen_width", 0.01],
            ["pen_width", 5.0], ["pen_width", 1.0], ["pen_width", 0.7], BYTES, settings=st,
        )

# --- decimals, bases, curves on/off ---
for decimals in (0, 1, 2, 3):
    for base in (32, 64):
        for curves in (True, False):
            script(
                [420, 297, 4],
                ["point", [3.14159, 2.71828], RED],
                ["line", [0, 0], [10.55, -20.45], BLUE],
                ["solid_lines", LINES2, RED],
                ["path", CURVY, RED],
                ["path", CURVY_CLOSED, BLUE],
                ["path", OPEN_TRI, RED_PEN2],
                ["path", MOVE_FIRST, WHITE],
                ["polygon", TRI, HEAVY],
                ["filled_paths", [rect(0, 0, 10, 10), CURVY_CLOSED], RED],
                BYTES,
                decimals=decimals, base=base, curves=curves,
            )

# --- pen handling: pen table, colour switch to pen 0, white -> black, width cache ---
script([297, 210, 4], ["point", [1, 1], RED], ["point", [2, 2], RED], ["point", [3, 3], RED_PEN2],
       ["point", [4, 4], BLUE], ["point", [5, 5], RED], ["point", [6, 6], WHITE], ["point", [7, 7], THIN], BYTES)
script([297, 210, 4], ["line", [0, 0], [1, 1], RED], ["line", [0, 0], [1, 1], ["#ff0001", 0.25, 1]],
       ["line", [0, 0], [1, 1], ["#ff0000", 0.25, 1]], ["line", [0, 0], [1, 1], ["#ff0000", 0.35, 1]], BYTES)
script([297, 210, 4], ["point", [0, 0], ["ff0000", 0.25, 1]], ["point", [0, 0], ["#f00", 0.25, 2]], BYTES)  # no '#', short
script([297, 210, 4], ["point", [0, 0], ["#zz0000", 0.25, 1]])  # ValueError
script([297, 210, 4], ["point", [0, 0], ["", 0.25, 1]])  # ValueError
script([297, 210, 4], ["point", [0, 0], ["#ff0000", 0.25, 1]], ["point", [0, 0], ["#xx", 0.25, 1]], BYTES)  # error aborts
script([297, 210, 4], ["point", [0, 0], ["#ff 000", 0.25, 1]])
script([297, 210, 4], ["point", [0, 0], ["#+f-f00", 0.25, 1]])
script([297, 210, 4], ["point", [0, 0], ["#0x1020", 0.25, 1]], BYTES)
script([297, 210, 4], ["point", [0, 0], ["# 10 2030", 0.25, 1]], BYTES)

# --- lineweight configuration and the width cache quirks ---
for cfg in (
    ["ABSOLUTE", None, 1.0], ["ABSOLUTE", 0, 1.0], ["ABSOLUTE", 6, 1.0], ["ABSOLUTE", 6, 2.5], ["ABSOLUTE", 6, 0.0],
    ["ABSOLUTE", None, 0.0], ["ABSOLUTE", 30, 0.0], ["ABSOLUTE", 0.4, 4.0], ["RELATIVE", 6, 1.0], ["RELATIVE_FIXED", 6, 1.0],
):
    widths = [["pen_width", w] for w in (0.25, 0.0, 0.01, 0.05, 0.13, 0.5, 0.7, 1.4, 2.11, 3.0, 0.25, 0.7, 0.35)]
    script([297, 210, 4], ["configure", cfg], *widths, BYTES)
    script([297, 210, 4], ["pen_width", 0.25], ["configure", cfg], ["pen_width", 0.25], ["pen_width", 0.5], ["pen_width", 0.0], BYTES)
# cache hit by processed value: raw 0.05 and 0.04 both map to min_lineweight 0.05, then raw 0.05 = key 0.05
script([297, 210, 4], ["pen_width", 0.04], ["pen_width", 0.05], ["pen_width", 0.03], ["pen_width", 0.04])
script([297, 210, 4], ["configure", ["ABSOLUTE", None, 2.0]], ["pen_width", 0.1], ["pen_width", 0.2], ["pen_width", 0.1])
script([297, 210, 4], ["pen_width", -0.0], ["pen_width", 0.0], ["pen_width", 0.25])
script([297, 210, 4], ["pen_width", 0.125], ["pen_width", 0.135], ["pen_width", 0.145], ["pen_width", 0.285], ["pen_width", 0.995])

# --- empties and zero page ---
script([297, 210, 4], ["solid_lines", [], RED], ["filled_paths", [], RED], ["polygon", [], RED], BYTES)
script([297, 210, 4], ["path", {"start": [0, 0], "ops": []}, RED], ["path", {"start": [1, 2], "ops": [["M", [3, 4]]]}, RED], BYTES)
script([297, 210, 4], ["filled_paths", [{"start": [0, 0], "ops": []}], RED], BYTES)
script([297, 210, 4], ["path", multi(*NESTED), RED], BYTES)
script([297, 210, 4], ["filled_paths", [multi(*NESTED)], RED], BYTES)
script([297, 210, 4], ["filled_paths", NESTED, BLUE], BYTES, decimals=0)
script([297, 210, 4], ["polygon", [[5, 5]], RED], BYTES)
script([297, 210, 4], ["polygon", [[1e6, -1e6], [2e6, 3e-3]], RED], BYTES, decimals=3)
script([297, 210, 4], ["line", [1e22, 0], [0, 0], RED])  # int(round(1e22 * 2**n)) overflow of i128? stays in range for decimals=1
script([297, 210, 4], ["path", {"start": [0.5, 1.5], "ops": [["L", [2.5, 3.5]], ["L", [-0.5, -1.5]], ["Q", [1e3, 1e3], [5, 5]]]}, RED], BYTES, decimals=0)

# --- module level functions ---
for v in (0, 1, -1, 31, 32, 63, 64, -64, 1000, -1000, 123456, 0.5, 1.5, 2.5, -0.5, -2.5, 1e6, 3.3333, 2 ** 40):
    for fb in (0, 1, 3, 7, 10):
        for base in (32, 64):
            case("plt_pe_encode", v, fb, base)
case("plt_pe_encode", 5, -1, 64)
case("plt_pe_encode", 5, 0, 0)  # bases 1 and negative never terminate in the oracle: not tested
case("plt_pe_encode", 5, 0, 300)
case("plt_pe_encode", 1000, 0, 300)
case("plt_pe_encode", 1000, 0, 100)
for verts in ([[0, 0]], [[0, 0], [100, 100]], [[1.5, 2.5], [3.5, -4.5], [3.5, -4.5]], [[0.123, 0.456], [7.891, 0.012]], []):
    for fb in (0, 3, 7):
        for base in (32, 64):
            case("plt_polyline", verts, fb, base)
for spec in (CURVY, CURVY_CLOSED, OPEN_TRI, MOVE_FIRST, rect(0, 0, 3.3, 3.3), {"start": [0, 0], "ops": []}, {"start": [1.005, 2.675], "ops": [["L", [2.005, 3.675]]]}):
    for dp in (None, 0, 1, 2, 3):
        case("plt_path", spec, dp)
for a in ("ff", "00", "80", "", "zz", "f", "FF", "0x10", " 1", "1 ", "-1", "+1", "1_0", "_1", "100", "ffff"):
    case("plt_alpha", a)
for c in ("#ffffff", "#FFFFFF", "#000000", "#fffffe", "ffffff", "#ffffffaa", "#12345678", "#", "#12", "#gg0000", "#00ff00"):
    case("plt_color", c)
for pen in (0, 1, 255):
    case("plt_pc", pen, [1, 2, 3])
for a in ((0.25, 0.05, 1.0, 0.05, 2.11), (2.11, 0.05, 1.0, 0.05, 2.11), (5.0, 0.05, 1.0, 0.05, 2.11), (0.0, 0.2, 2.0, 0.05, 2.11),
          (1.0, 0.2, 2.0, 0.05, 2.11), (1.0, 0.2, 2.0, 1.0, 1.0), (1.0, 0.2, 2.0, 0.05, 0.05), (0.7, 0.0, 0.0, 0.05, 2.11),
          (1.05, 0.2, 2.0, 0.05, 2.11), (0.075, 0.1, 3.0, 0.05, 2.11)):
    case("plt_map_lw", *a)
case("plt_compile", [], [])
case("plt_compile", [b"PS1,1;".hex(), b"FT1;PA;".hex()], [b"SP1;".hex(), b"PW0.25;".hex()])


def py_path_encoder(spec, dp):
    return hpgl2.path_encoder(to_path(spec), dp).hex()


def expected(c: dict):
    fn, a = c["fn"], c["args"]

    def run():
        if fn == "plt_script":
            return py_script(*a)
        if fn == "plt_pe_encode":
            return hpgl2.pe_encode(a[0], a[1], a[2]).hex()
        if fn == "plt_polyline":
            return hpgl2.polyline_encoder([v2(p) for p in a[0]], a[1], a[2]).hex()
        if fn == "plt_path":
            return py_path_encoder(a[0], a[1])
        if fn == "plt_alpha":
            return hpgl2.alpha_to_opacity(a[0])
        if fn == "plt_color":
            rgb, _ = hpgl2.PlotterBackend.__dict__["resolve_pen_color"] if False else hpgl2._RenderBackend.resolve_pen_color(a[0])
            return [rgb.r, rgb.g, rgb.b]
        if fn == "plt_pc":
            return hpgl2.make_pc(a[0], colors.RGB(*a[1])).hex()
        if fn == "plt_map_lw":
            return hpgl2.map_lineweight_to_stroke_width(*a)
        if fn == "plt_compile":
            return hpgl2.compile_hpgl2([bytes.fromhex(x) for x in a[0]], [bytes.fromhex(x) for x in a[1]]).hex()
        if fn == "plt_page_mm":
            p = layout.Page(a[0], a[1], layout.Units(a[2]))
            return [p.width_in_mm, p.height_in_mm]
        raise AssertionError(fn)

    try:
        return run()
    except Exception as e:  # noqa: BLE001 - oracle exception name crosses the bridge
        return {"error": type(e).__name__}


def test_hpgl2_drawing_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-backends", "backends_runner")
