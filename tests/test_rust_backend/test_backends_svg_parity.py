# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons.drawing.svg against Rust (mirrors test_824).

`SVGRenderBackend` crosses as op-scripts (first error aborts): configure, point,
line, solid_lines, path, filled_paths, polygon, background, stroke_width, xml
(serialised with `ET.tostring(encoding="unicode")`). `Styles` crosses as an op
script too (get_class, len, child, xml; mirrors TestStyles). Also the module
level `make_view_box`, `scale_page_to_view_box`, `alpha_to_opacity`,
`map_lineweight_to_stroke_width` and the `make_*_str` helpers.
Not covered: `SVGBackend.get_xml_root_element/get_string` (Recorder/Player,
placement matrix, cropping; the upstream empty page / viewBox asserts are
reproduced through `SVGRenderBackend`), `draw_image`, custom properties makers,
NaN/inf (cannot cross JSON).
"""

from __future__ import annotations

from xml.etree import ElementTree as ET

from ezdxf.addons.drawing import layout, svg
from ezdxf.addons.drawing.backend import BkPoints2d
from ezdxf.addons.drawing.config import Configuration, LineweightPolicy
from ezdxf.addons.drawing.properties import BackendProperties
from ezdxf.math import Vec2

from ._bridge import assert_parity
from .test_backends_json_parity import CURVY, CURVY_CLOSED, MOVE_FIRST, NESTED, OPEN_TRI, TRI, rect, multi, to_path

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


RED = ["#ff0000", 0.25]
BLUE = ["#0000ff80", 0.5]
THIN = ["#00ff00", 0.0]
HEAVY = ["#123456", 3.0]
LINES2 = [[[0, 0], [10, 0]], [[0, 5], [10, 5.55]]]
MM = 4
DEFAULT_SETTINGS = [1_000_000, 0.001, 0.05, 0.15]
PTS = [[0, 0], [10.5, 0.5], [20.49, 7.51], [-3.5, -2.5]]


def script(page, *ops, settings=DEFAULT_SETTINGS):
    case("svg_script", {"page": page, "settings": settings}, *ops)


def bp(v):
    return BackendProperties(color=v[0], lineweight=v[1])


def v2(p):
    return Vec2(p[0], p[1])


def py_script(spec, *ops):
    w, h, units = spec["page"]
    page = layout.Page(w, h, layout.Units(units))
    s = spec["settings"]
    settings = layout.Settings(
        output_coordinate_space=s[0], max_stroke_width=s[1], min_stroke_width=s[2], fixed_stroke_width=s[3]
    )
    b = svg.SVGRenderBackend(page, settings)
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
        elif name == "background":
            b.set_background(a[0])
        elif name == "stroke_width":
            out.append(b.resolve_stroke_width(a[0]))
        elif name == "xml":
            out.append(ET.tostring(b.get_xml_root_element(), encoding="unicode"))
        else:
            raise AssertionError(name)
    return out


def py_styles(*ops):
    defs = ET.Element("defs")
    st = svg.Styles(defs)
    out = []
    for op in ops:
        name = op[0]
        if name == "get_class":
            out.append(st.get_class(**op[1]))
        elif name == "len":
            out.append(len(defs))
        elif name == "child":
            out.append(ET.tostring(defs[op[1]], encoding="unicode"))
        elif name == "xml":
            out.append(ET.tostring(defs, encoding="unicode"))
        else:
            raise AssertionError(name)
    return out


XML = ["xml"]

# --- TestSVGRenderBackend / empty page / viewBox (test_824) ---
script([400, 300, MM], XML)
script([0, 0, MM], XML)
script([0, 5, MM], XML)
script([5, 0, MM], XML)
for page in ([297, 210, 4], [29.7, 21.0, 5], [11, 8.5, 1], [800, 600, 2], [595, 842, 3], [10.04, 0.06, 4], [123.456, 99.99, 4], [1, 1, 9], [100, 100, 4]):
    script(page, ["line", [0, 0], [100, 100], RED], XML)
for ocs in (1, 100, 1000.5, 4096, 1e7, 0):
    script([200, 100, MM], ["line", [0, 0], [10, 10], RED], XML, settings=[ocs, 0.001, 0.05, 0.15])
for st in ([1e6, 0.001, 0.05, 0.15], [1e6, 0.01, 0.2, 0.5], [1e6, 0.0, 0.0, 0.0], [1000, 1.0, 1.0, 1.0], [1e6, 0.0033, 0.17, 0.777]):
    for pol in ("ABSOLUTE", "RELATIVE", "RELATIVE_FIXED"):
        for minlw, sc in ((0.05, 1.0), (0.25, 2.0), (0.0, 0.0), (None, 1.0)):
            script(
                [297, 210, MM],
                ["configure", [pol, minlw, sc]],
                ["line", [0, 0], [100, 50], RED],
                ["line", [0, 0], [100, 50], THIN],
                ["line", [0, 0], [100, 50], HEAVY],
                ["stroke_width", 0.0],
                ["stroke_width", 0.25],
                ["stroke_width", 0.13],
                ["stroke_width", 5.0],
                ["stroke_width", 0.25],
                XML,
                settings=st,
            )

# --- drawing ops ---
script([297, 210, MM], ["point", [10.5, 20.5], RED], ["point", [-0.5, 0.5], BLUE], ["point", [1.5, 2.5], THIN], XML)
script([297, 210, MM], ["line", [0.5, 1.5], [2.5, 3.5], RED], ["line", [5, 5], [5, 5], BLUE], XML)
script([297, 210, MM], ["solid_lines", LINES2, RED], ["solid_lines", [], BLUE], ["solid_lines", LINES2[:1], BLUE], XML)
for p in (CURVY, CURVY_CLOSED, OPEN_TRI, MOVE_FIRST, NESTED[0]):
    script([297, 210, MM], ["path", p, RED], ["path", p, BLUE], XML)
    script([297, 210, MM], ["filled_paths", [p], RED], ["filled_paths", [p, p], BLUE], XML)
script([297, 210, MM], ["filled_paths", NESTED, RED], XML)
script([297, 210, MM], ["polygon", TRI, RED], XML)
script([297, 210, MM], ["filled_paths", [], RED], XML)
script([297, 210, MM], ["path", {"start": [0, 0], "ops": []}, RED], XML)
script([297, 210, MM], ["polygon", PTS, RED], ["polygon", PTS[:2], BLUE], ["polygon", [], BLUE], XML)
script([297, 210, MM], ["background", "#112233"], XML)
script([297, 210, MM], ["background", "#11223344"], XML)
script([297, 210, MM], ["background", "#ff"], ["background", ""], XML)
script([297, 210, MM], ["line", [0, 0], [1, 1], ["#0000ffzz", 0.5]], XML)
script([297, 210, MM], ["line", [0, 0], [1, 1], ["#0000ff", 0.5]], ["line", [0, 0], [1, 1], ["#0000ff", 0.5]], XML)
script([297, 210, MM], ["line", [0, 0], [1, 1], ["red", 0.5]], ["point", [0, 0], ["#12", 0.5]], XML)
script([297, 210, MM], ["line", [0, 0], [1, 1], ["#fff&<>\"", 0.5]], XML)
script([297, 210, MM], ["background", "a&b<c>\"d"], XML)
for lw in (0.0, 0.05, 0.1, 0.13, 0.25, 0.5, 1.0, 2.11, 3.0, -1.0):
    script([297, 210, MM], ["stroke_width", lw], ["stroke_width", lw])
    script([297, 210, MM], ["configure", ["RELATIVE", 0.05, 1.0]], ["stroke_width", lw], ["stroke_width", lw])
    script([297, 210, MM], ["configure", ["RELATIVE_FIXED", 0.05, 1.0]], ["stroke_width", lw])
    script([297, 210, MM], ["configure", ["ABSOLUTE", 0.25, 0.0]], ["stroke_width", lw])
    script([297, 210, MM], ["configure", ["ABSOLUTE", 0.25, 3.0]], ["stroke_width", lw])
script([0, 0, MM], ["stroke_width", 0.25])
script([0, 0, MM], ["line", [0, 0], [1, 1], RED])

# --- Styles (TestStyles) ---
GC = "get_class"
styles_cases = [
    [[GC, {}], ["len"]],
    [[GC, {}], [GC, {}], ["len"], ["xml"]],
    [[GC, {"stroke": "#ff0000"}], [GC, {"stroke": "#ff0000"}], [GC, {"stroke": "#00ff00"}], ["len"], ["child", 1], ["xml"]],
    [[GC, {"stroke": "#ff0000", "stroke_width": 5}], [GC, {"stroke": "#ff0000", "stroke_width": "5"}], ["len"], ["xml"]],
    [[GC, {"stroke_width": 12, "stroke_opacity": 0.5}], [GC, {"stroke_width": 12, "stroke_opacity": 0.5004}], [GC, {"stroke_width": 12, "stroke_opacity": 0.5006}], ["xml"]],
    [[GC, {"fill": "#123456", "fill_opacity": 0.0}], [GC, {"fill": "#123456", "fill_opacity": 1.0}], [GC, {"fill": "#123456", "fill_opacity": 0.0005}], [GC, {"fill": "#123456", "fill_opacity": 0.0015}], ["xml"]],
    [[GC, {"stroke": "#fff", "stroke_width": 1, "stroke_opacity": 2 / 3, "fill": "none", "fill_opacity": 1 / 3}], ["child", 0]],
    [[GC, {"stroke": "<&>"}], ["xml"]],
    [[GC, {"stroke_width": 0}], [GC, {"stroke_width": -4}], [GC, {"stroke_width": "none"}], ["xml"]],
    [["xml"]],
    [["child", 0]],
]
styles_cases.append([[GC, {"stroke": f"#{i:06x}"}] for i in range(20)] + [["len"], ["xml"]])
for ops in styles_cases:
    case("svg_styles", *ops)

# --- module level helpers ---
for pts in ([], [[0, 0]], PTS, PTS[:2], [[0.5, 0.5], [1.5, 1.5], [2.5, 2.5]], [[-0.4, 0.4], [-0.6, 0.6]]):
    case("svg_polyline", pts, False)
    case("svg_polyline", pts, True)
case("svg_multi", [])
case("svg_multi", LINES2)
case("svg_multi", LINES2[:1])
case("svg_multi", [[[0.5, 1.5], [2.5, 3.5]], [[4.5, 5.5], [-6.5, -7.5]]])
for p in (CURVY, CURVY_CLOSED, OPEN_TRI, MOVE_FIRST, NESTED[0], {"start": [0, 0], "ops": []}):
    case("svg_path_str", p, False)
    case("svg_path_str", p, True)
for a in ("", "00", "ff", "FF", "80", "7f", "0", "f", "100", "zz", "-1", " 1", "+1", "0x1", "1_0", "ffff", "1.5"):
    case("svg_alpha", a)
for lw in (0.0, 0.05, 0.13, 0.25, 0.5, 1.0, 2.11, 5.0, -1.0, 1.0525, 0.3):
    for mn, mx in ((0, 100), (1, 10), (5, 5), (0, 0), (10, 1), (3, 1000)):
        case("svg_map_lw", lw, mn, mx, 0.05, 2.11)
    case("svg_map_lw", lw, 1, 10, 0.1, 0.1)
    case("svg_map_lw", lw, 1, 10, 0.0, 1.0)
for w, h, ocs in ((400, 300, 1e6), (300, 400, 1e6), (100, 100, 1e6), (0, 0, 1e6), (0, 5, 1e6), (5, 0, 1e6), (297, 210, 4096), (1, 3, 1000.5), (1, 3, 0.5), (1, 3, 1.5), (1, 3, 2.5), (7, 3, 1e3)):
    case("svg_view_box", w, h, ocs)
    case("svg_scale_view_box", w, h, ocs)


def expected(c: dict):
    fn, a = c["fn"], c["args"]

    def run():
        if fn == "svg_script":
            return py_script(*a)
        if fn == "svg_styles":
            return py_styles(*a)
        if fn == "svg_polyline":
            return svg.SVGRenderBackend.make_polyline_str([v2(p) for p in a[0]], a[1])
        if fn == "svg_multi":
            return svg.SVGRenderBackend.make_multi_line_str([(v2(x), v2(y)) for x, y in a[0]])
        if fn == "svg_path_str":
            return svg.SVGRenderBackend.make_path_str(to_path(a[0]), a[1])
        if fn == "svg_alpha":
            return svg.alpha_to_opacity(a[0])
        if fn == "svg_map_lw":
            return svg.map_lineweight_to_stroke_width(*a)
        if fn == "svg_view_box":
            return list(svg.make_view_box(layout.Page(a[0], a[1], layout.Units.mm), a[2]))
        if fn == "svg_scale_view_box":
            return svg.scale_page_to_view_box(layout.Page(a[0], a[1], layout.Units.mm), a[2])
        raise AssertionError(fn)

    try:
        return run()
    except Exception as e:  # noqa: BLE001 - oracle exception name crosses the bridge
        return {"error": type(e).__name__}


def test_svg_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-backends", "backends_runner")
