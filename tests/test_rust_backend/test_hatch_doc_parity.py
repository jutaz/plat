# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: HATCH via `layout.add_hatch` (upstream test_229a_hatch_dxf_interface.py
and test_229b_hatch_extended.py).

Each case is an op-script replayed on `ezdxf.new(version)` (oracle) and on the
Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`. The
upstream text fixtures are read from the upstream test modules, entities are
compared by `entity_view` (DXF attributes, paths, pattern, gradient, seeds) and
by their exported DXF text.

Exports are only compared for entities bound to the document (Python writes a
literal `None` for the handle of an unbound entity). Doc-less fixtures
(`Hatch.new()`, `Hatch.from_text()`) are entities of the Rust
database that are not bound to a layout; the Rust runner treats them as
`doc is None` (no `$MEASUREMENT` lookup, no gradient version check).

Not ported:
- test_hatch_boundary_state / _default_state are pure `const.BoundaryPathState`
  dataclass checks; ported as a tiny op (`boundary_state`).
"""

from __future__ import annotations

import importlib.util
import io
import math
from pathlib import Path

import ezdxf
from ezdxf.entities import Hatch
from ezdxf.lldxf import const
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import assert_parity
from .test_blocks_section_parity import entity_view

GRAPHICS = Path(__file__).resolve().parents[1] / "test_02_dxf_graphics"


def _norm(x):
    if isinstance(x, float):
        if math.isnan(x):
            return "nan"
        if math.isinf(x):
            return "inf" if x > 0 else "-inf"
        return x
    if isinstance(x, (list, tuple)):
        return [_norm(v) for v in x]
    if isinstance(x, dict):
        return {k: _norm(v) for k, v in x.items()}
    return x


def _load(name):
    spec = importlib.util.spec_from_file_location(name, GRAPHICS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_229A = _load("test_229a_hatch_dxf_interface")
_229B = _load("test_229b_hatch_extended")
TEXTS = {
    "hatch": _229A.HATCH,
    "path": _229B.PATH_HATCH,
    "edge": _229B.EDGE_HATCH,
    "spline": _229B.EDGE_HATCH_WITH_SPLINE,
    "pattern": _229B.HATCH_PATTERN,
}

VERSION = "AC1027"
VERTICES = [[0, 0], [1, 0], [1, 1], [0, 1]]
PATTERN = [
    [45, [0, 0], [0, 1], []],
    [45, [0, 0.5], [0, 1], [0.2, -0.1]],
]
SQUARE10 = [[0, 0], [10, 0], [10, 10], [0, 10]]
SPLINE_PTS = [[1, 1], [2, 2], [3, 3], [4, 4]]


def new(as_="h"):
    return {"op": "new", "as": as_}


def add_hatch(as_="h", **kw):
    return {"op": "add_hatch", "layout": "msp", "as": as_, **kw}


def text(key, as_="h"):
    return {"op": "from_text", "as": as_, "text": TEXTS[key]}


def view(ref="h"):
    return {"op": "view", "ref": ref}


def flags(ref="h"):
    return {"op": "flags", "ref": ref}


def export(version, ref="h"):
    return {"op": "export", "ref": ref, "version": version}


def step(op, ref="h", **kw):
    return {"op": op, "ref": ref, **kw}


def pline(as_="p"):
    return {"op": "add_lwpolyline", "layout": "msp", "as": as_}


def solid_path(ref="h"):
    return step("polyline_path", ref, vertices=VERTICES)


ALL_EXPORT = ("AC1009", "AC1015", "AC1018", "AC1024", "AC1027")

CASES = {
    # -- 229a ---------------------------------------------------------------
    "a_default_init_new": [new(), view(), flags()],
    "a_load_from_text": [text("hatch"), view(), flags()],
    "a_write_dxf": [text("hatch")] + [export(v) for v in ALL_EXPORT],
    "a_polyline_path_tag_order": [
        text("hatch"),
        step("polyline_path", vertices=[[0, 0], [1, 0], [1, 1]], closed=True),
        export(VERSION), view(),
    ],
    "a_boundary_state": [
        {"op": "boundary_state", "flags": 1 + 4 + 8 + 16},
        {"op": "boundary_state", "flags": None},
        {"op": "boundary_state", "flags": 0},
        {"op": "boundary_state", "flags": 8},
    ],
    # -- 229b defaults, seeds, paths -----------------------------------------
    "b_default_settings": [new(), view(), flags()],
    "b_seed_points": [
        new(), step("seeds", points=[[1.0, 1.0], [2.0, 2.0]]), view(),
        step("seeds", points=[]), view(),
    ],
    "b_remove_all_paths": [text("path"), step("clear_paths"), view()],
    "b_polyline_path": [text("path"), view(), export("AC1024")],
    "b_edge_path": [text("edge"), view(), export("AC1024"), export("AC1015")],
    "b_spline_edge_hatch": [text("spline"), view(), export("AC1024"), export("AC1021")],
    "b_create_spline_edge": [
        text("spline"),
        step("edge_spline", path=0, fit_points=SPLINE_PTS, degree=3, periodic=1),
        step("edge_set", path=0, edge=-1, control_points=SPLINE_PTS,
             knots=[1, 2, 3, 4, 5, 6], weights=[4, 3, 2, 1],
             start_tangent=[10, 1], end_tangent=[2, 20]),
        view(),
        {"op": "edge_export", "ref": "h", "path": 0, "edge": -1, "version": VERSION},
        {"op": "edge_export", "ref": "h", "path": 0, "edge": -1, "version": "AC1021"},
        export(VERSION),
    ],
    "b_control_frame_tangents": [
        text("spline"),
        step("edge_spline_frame", path=0, fit_points=SPLINE_PTS),
        {"op": "edge_export", "ref": "h", "path": 0, "edge": -1, "version": VERSION},
        view(),
    ],
    "b_control_frame_errors": [
        text("spline"),
        step("edge_spline_frame", path=0, fit_points=[[1, 1]]),
        step("edge_spline_frame", path=5, fit_points=SPLINE_PTS),
        view(),
    ],
    "b_no_fit_points_export": [
        text("spline"),
        step("edge_spline", path=0, control_points=SPLINE_PTS, degree=3, periodic=1),
        step("edge_set", path=0, edge=-1, knots=[1, 2, 3, 4, 5, 6]),
        {"op": "edge_export", "ref": "h", "path": 0, "edge": -1, "version": "AC1021"},
        {"op": "edge_export", "ref": "h", "path": 0, "edge": -1, "version": "AC1024"},
        view(),
    ],
    "b_spline_default_knots": [
        add_hatch(), step("edge_path"),
        step("edge_spline", path=0, control_points=[[0, 0], [1, 1], [2, 0], [3, 1], [4, 0]], degree=3),
        step("edge_spline", path=0, control_points=[[0, 0], [1, 1], [2, 0], [3, 1]], degree=2,
             weights=[1, 2, 1, 2]),
        view(), export(VERSION),
    ],
    "b_edges_build": [
        add_hatch(), step("edge_path", flags=7),
        step("edge_line", path=0, start=[0, 0], end=[10, 0]),
        step("edge_arc", path=0, center=[5, 0], radius=5.0, start_angle=0.0, end_angle=180.0, ccw=False),
        step("edge_ellipse", path=0, center=[1, 1], major_axis=[3, 0], ratio=0.5,
             start_angle=0.0, end_angle=90.0),
        step("edge_ellipse", path=0, center=[1, 1], major_axis=[3, 0], ratio=1.5),
        step("edge_ellipse", path=0, center=[1, 1], major_axis=[3, 0], ratio=1.0, ccw=False),
        view(), export(VERSION), export("AC1015"),
    ],
    "b_edge_on_polyline_path": [
        add_hatch(), solid_path(), step("edge_line", path=0, start=[0, 0], end=[1, 1]),
        step("edge_line", path=3, start=[0, 0], end=[1, 1]), view(),
    ],
    "b_polyline_path_vertices": [
        add_hatch(),
        step("polyline_path", vertices=[[0, 0, 0.5], [1, 0], [1, 1, -0.25]], closed=False, flags=0),
        step("polyline_path", vertices=[[0, 0, 0, 0]]),
        step("polyline_path", vertices=[]),
        view(), export(VERSION),
    ],
    # -- pattern -------------------------------------------------------------
    "b_is_pattern_hatch": [text("pattern"), flags(), view(), export(VERSION)],
    "b_create_new_pattern_hatch": [
        new(), step("set_pattern_fill", name="MOZMAN", definition=PATTERN), flags(), view(),
    ],
    "b_pattern_scale": [
        new(), step("set_pattern_fill", name="MOZMAN", definition=PATTERN),
        step("set_pattern_scale", scale=2), view(),
        step("set_pattern_scale", scale=6), view(),
    ],
    "b_pattern_rotation": [
        new(), step("set_pattern_fill", name="MOZMAN", definition=PATTERN),
        step("set_pattern_angle", angle=45), view(),
        step("set_pattern_angle", angle=90), view(),
        step("set_pattern_angle", angle=-30), view(),
    ],
    "b_pattern_on_solid_is_noop": [
        new(), step("set_pattern_scale", scale=2), step("set_pattern_angle", angle=45), view(),
    ],
    "b_pattern_predefined_docless": [
        new(), step("set_pattern_fill", name="ANSI31", scale=0.5), view(),
        step("set_pattern_fill", name="UNKNOWN", angle=30, scale=2, double=1, style=0, pattern_type=2, color=3),
        view(),
    ],
    "b_pattern_predefined_doc": [
        add_hatch(), step("set_pattern_fill", name="ANSI31", scale=0.5), view(), export(VERSION),
    ],
    "b_pattern_measurement_imperial": [
        {"op": "header", "var": "$MEASUREMENT", "value": 0},
        add_hatch(), step("set_pattern_fill", name="ANSI32", scale=2.0, angle=15), view(),
    ],
    "b_pattern_measurement_iso": [
        {"op": "header", "var": "$MEASUREMENT", "value": 1},
        add_hatch(), step("set_pattern_fill", name="ANSI32", scale=2.0, angle=15), view(),
    ],
    "b_pattern_definition_scaled": [
        new(), step("set_pattern_fill", name="X", definition=PATTERN, scale=3, angle=20), view(),
    ],
    # -- gradient, solid, bgcolor --------------------------------------------
    "b_create_gradient": [
        add_hatch(), step("set_gradient", color1=[10, 10, 10], color2=[250, 250, 250], rotation=180.0),
        flags(), view(), export(VERSION), export("AC1015"),
    ],
    "b_gradient_options": [
        add_hatch(),
        step("set_gradient", color1=[1, 2, 3], color2=[4, 5, 6], rotation=45.5, centered=0.5,
             one_color=1, tint=0.25, name="CYLINDER"),
        view(), export("AC1024"),
        step("set_gradient", name=""), view(),
    ],
    "b_gradient_invalid_name": [add_hatch(), step("set_gradient", name="BOGUS"), view()],
    "b_gradient_doc_version": [
        {"op": "noop"}, add_hatch(), step("set_gradient", rotation=1.0), view(),
    ],
    "b_gradient_replaces_pattern": [
        add_hatch(), step("set_pattern_fill", name="ANSI31"),
        step("set_gradient"), flags(), view(),
    ],
    "b_remove_gradient": [
        new(), step("set_gradient", color1=[10, 10, 10], color2=[250, 250, 250], rotation=180.0),
        step("set_solid_fill", color=4), flags(), view(),
    ],
    "b_solid_fill_rgb": [
        add_hatch(), step("set_pattern_fill", name="ANSI31"),
        step("set_solid_fill", color=3, style=2, rgb=[10, 20, 30]), flags(), view(), export(VERSION),
    ],
    "b_bgcolor": [
        new(), step("bgcolor_get"),
        step("bgcolor_set", rgb=[10, 20, 30]), step("bgcolor_get"), view(),
        step("bgcolor_set", rgb=[30, 20, 10]), step("bgcolor_get"),
        step("bgcolor_del"), step("bgcolor_get"), step("bgcolor_del"), step("bgcolor_get"),
    ],
    "b_bgcolor_doc_export": [
        add_hatch(), step("set_pattern_fill", name="ANSI31"),
        step("bgcolor_set", rgb=[255, 128, 0]), step("bgcolor_get"), export(VERSION), view(),
    ],
    "b_set_attr_elevation": [
        new(), step("set_attr", name="elevation", value=[0, 0, 10]), view(),
        step("set_attr", name="extrusion", value=[0, 0, -1]), view(),
    ],
    # -- add_hatch -----------------------------------------------------------
    "add_hatch_doc": [add_hatch(), solid_path(), view(), export(VERSION)],
    "add_hatch_color": [add_hatch(color=3, dxfattribs={"layer": "L", "pattern_name": "X"}), view()],
    # -- association ---------------------------------------------------------
    "associate_valid": [
        add_hatch(), solid_path(), pline(),
        step("associate", path=0, entities=["p"]), view(), export(VERSION),
        step("remove_association"), view(),
    ],
    "associate_two": [
        add_hatch(), solid_path(), pline("p"), pline("q"),
        step("associate", path=0, entities=["p", "q"]), view(),
        step("associate", path=0, entities=[]), view(),
    ],
    "associate_empty": [add_hatch(), solid_path(), step("associate", path=0, entities=[]), view()],
    "associate_hatch_destroyed": [
        add_hatch(), solid_path(), step("destroy"), step("associate", path=0, entities=[]),
    ],
    "associate_different_document": [
        add_hatch(), solid_path(), pline(), step("detach", "p"),
        step("associate", path=0, entities=["p"]), view(),
    ],
    "associate_docless_hatch": [
        new(), solid_path(), pline(), step("associate", path=0, entities=["p"]), view(),
    ],
    "associate_different_owner": [
        add_hatch(), solid_path(), pline(), step("set_attr", "p", name="owner", value=None),
        step("associate", path=0, entities=["p"]), view(),
    ],
    "associate_destroyed_entity": [
        add_hatch(), solid_path(), pline(), step("destroy", "p"),
        step("associate", path=0, entities=["p"]), view(),
    ],
    "associate_bad_path": [
        add_hatch(), pline(), step("associate", path=0, entities=["p"]), view(),
    ],
    # -- triangulate / render_pattern_lines (test_229b square_hatch) ---------
    "b_triangulate_hatch": [
        new(), step("polyline_path", vertices=SQUARE10), step("set_solid_fill", color=3),
        step("triangulate", sagitta=0.01), step("pattern_lines", lines=True),
    ],
    "b_triangulate_with_elevation": [
        new(), step("polyline_path", vertices=SQUARE10),
        step("set_attr", name="elevation", value=[0, 0, 10]), step("set_solid_fill", color=3),
        step("triangulate", sagitta=0.01),
    ],
    "b_render_pattern_lines": [
        new(), step("polyline_path", vertices=SQUARE10),
        step("set_pattern_fill", name="ANSI31", scale=0.5),
        step("pattern_lines", lines=True), step("triangulate", sagitta=0.01),
    ],
    "b_render_pattern_lines_with_elevation": [
        new(), step("polyline_path", vertices=SQUARE10),
        step("set_pattern_fill", name="ANSI31", scale=0.5),
        step("set_attr", name="elevation", value=[0, 0, 10]), step("pattern_lines", lines=True),
    ],
    "b_render_pattern_extrusion_doc": [
        add_hatch(), step("polyline_path", vertices=SQUARE10),
        step("set_pattern_fill", name="ANSI32", scale=0.5),
        step("set_attr", name="extrusion", value=[0, 0.5, 1]),
        step("set_attr", name="elevation", value=[0, 0, 3]), step("pattern_lines", z=False, lines=True),
    ],
    "b_triangulate_edges": [
        add_hatch(), step("edge_path"),
        step("edge_line", path=0, start=[0, 0], end=[10, 0]),
        step("edge_arc", path=0, center=[5, 0], radius=5.0, start_angle=0.0, end_angle=180.0),
        step("edge_line", path=0, start=[0, 0], end=[0, 0]),
        step("triangulate", sagitta=0.1, min_segments=4),
    ],
    "b_triangulate_ellipse_ccw_false": [
        add_hatch(), step("edge_path"),
        step("edge_ellipse", path=0, center=[0, 0], major_axis=[4, 0], ratio=0.5,
             start_angle=0.0, end_angle=180.0),
        step("edge_ellipse", path=0, center=[0, 0], major_axis=[4, 0], ratio=0.5,
             start_angle=180.0, end_angle=360.0, ccw=False),
        step("triangulate", sagitta=0.05),
    ],
    "b_triangulate_spline_edges": [
        text("spline"), step("triangulate", sagitta=0.05),
    ],
    "b_triangulate_bulge": [
        new(), step("polyline_path", vertices=[[0, 0, 0.5], [4, 0, 0], [4, 4, -0.3], [0, 4]]),
        step("triangulate", sagitta=0.05, min_segments=8),
    ],
    "b_pattern_lines_edges": [
        text("edge"), step("set_pattern_fill", name="ANSI31", scale=0.5), step("pattern_lines", lines=True),
    ],
    "b_pattern_lines_textbox_and_style": [
        add_hatch(), step("polyline_path", vertices=SQUARE10, flags=1),
        step("polyline_path", vertices=[[2, 2], [4, 2], [4, 4], [2, 4]], flags=8),
        step("polyline_path", vertices=[[5, 5], [8, 5], [8, 8], [5, 8]], flags=16),
        step("set_pattern_fill", name="ANSI31", scale=0.5), step("pattern_lines", lines=True),
        step("set_attr", name="hatch_style", value=1), step("pattern_lines", lines=True),
        step("set_attr", name="hatch_style", value=2), step("pattern_lines", lines=True),
    ],
    "b_pattern_lines_empty_pattern": [
        new(), step("polyline_path", vertices=SQUARE10),
        step("set_pattern_fill", name="X", definition=[]), step("pattern_lines", lines=True),
    ],
    "b_pattern_lines_dense_error": [
        new(), step("polyline_path", vertices=SQUARE10),
        step("set_pattern_fill", name="X", definition=[[0, [0, 0], [0, 1e-6], []]]),
        step("pattern_lines", lines=True),
    ],
    "remove_association_none": [add_hatch(), solid_path(), step("remove_association"), view()],
}

# a gradient on a DXF R2000 document is a version error
OLD_VERSION_CASES = {
    "b_gradient_doc_version": "AC1015",
    "b_gradient_options": "AC1018",
    "b_gradient_replaces_pattern": "AC1015",
    "add_hatch_doc": "AC1009",
    "b_pattern_predefined_doc": "AC1015",
    "b_bgcolor_doc_export": "AC1015",
}


def do_step(doc, names, s):
    op = s["op"]
    msp = doc.modelspace()
    ent = names[s["ref"]] if "ref" in s else None

    def path():
        return ent.paths[s["path"]]

    if op == "noop":
        return None
    if op == "header":
        doc.header[s["var"]] = s["value"]
    elif op == "new":
        names[s["as"]] = Hatch.new()
    elif op == "add_hatch":
        kw = {"dxfattribs": s["dxfattribs"]} if "dxfattribs" in s else {}
        if "color" in s:
            kw["color"] = s["color"]
        names[s["as"]] = msp.add_hatch(**kw)
    elif op == "from_text":
        names[s["as"]] = Hatch.from_text(s["text"])
    elif op == "add_lwpolyline":
        names[s["as"]] = msp.add_lwpolyline([tuple(v) for v in VERTICES], close=True)
    elif op == "set_attr":
        setattr(ent.dxf, s["name"], s["value"])
    elif op == "detach":
        ent.doc = None
    elif op == "destroy":
        ent.destroy()
    elif op == "seeds":
        ent.set_seed_points([tuple(p) for p in s["points"]])
    elif op == "clear_paths":
        ent.paths.clear()
    elif op == "polyline_path":
        kw = {}
        if "closed" in s:
            kw["is_closed"] = s["closed"]
        if "flags" in s:
            kw["flags"] = s["flags"]
        ent.paths.add_polyline_path([tuple(v) for v in s["vertices"]], **kw)
    elif op == "edge_path":
        ent.paths.add_edge_path(flags=s.get("flags", 1))
    elif op == "edge_line":
        path().add_line(tuple(s["start"]), tuple(s["end"]))
    elif op == "edge_arc":
        kw = {k: s[k] for k in ("radius", "start_angle", "end_angle", "ccw") if k in s}
        path().add_arc(tuple(s["center"]), **kw)
    elif op == "edge_ellipse":
        kw = {k: s[k] for k in ("ratio", "start_angle", "end_angle", "ccw") if k in s}
        path().add_ellipse(tuple(s["center"]), tuple(s["major_axis"]), **kw)
    elif op == "edge_spline":
        kw = {}
        for key, arg in (("fit_points", "fit_points"), ("control_points", "control_points"),
                         ("start_tangent", "start_tangent"), ("end_tangent", "end_tangent")):
            if key in s:
                kw[arg] = [tuple(p) for p in s[key]] if key.endswith("points") else tuple(s[key])
        for key, arg in (("knots", "knot_values"), ("weights", "weights"), ("degree", "degree"),
                         ("periodic", "periodic")):
            if key in s:
                kw[arg] = s[key]
        path().add_spline(**kw)
    elif op == "edge_spline_frame":
        path().add_spline_control_frame([tuple(p) for p in s["fit_points"]])
    elif op == "edge_set":
        edge = path().edges[s["edge"]]
        for key, attr in (("control_points", "control_points"), ("knots", "knot_values"),
                          ("weights", "weights"), ("start_tangent", "start_tangent"),
                          ("end_tangent", "end_tangent")):
            if key in s:
                value = s[key]
                if key.endswith("points"):
                    value = [tuple(p) for p in value]
                elif key.endswith("tangent"):
                    value = tuple(value)
                setattr(edge, attr, value)
    elif op == "edge_export":
        writer = TagWriter(io.StringIO(), dxfversion=s["version"])
        path().edges[s["edge"]].export_dxf(writer)
        return writer._stream.getvalue()
    elif op == "export":
        writer = TagWriter(io.StringIO(), dxfversion=s["version"])
        ent.export_dxf(writer)
        return writer._stream.getvalue()
    elif op == "view":
        return entity_view(ent)
    elif op == "flags":
        return {"solid": ent.has_solid_fill, "gradient": ent.has_gradient_data, "pattern": ent.has_pattern_fill}
    elif op == "set_pattern_fill":
        kw = {k: s[k] for k in ("color", "angle", "scale", "double", "style", "pattern_type") if k in s}
        ent.set_pattern_fill(s["name"], definition=s.get("definition"), **kw)
    elif op == "set_pattern_scale":
        ent.set_pattern_scale(s["scale"])
    elif op == "set_pattern_angle":
        ent.set_pattern_angle(s["angle"])
    elif op == "set_gradient":
        kw = {k: s[k] for k in ("rotation", "centered", "one_color", "tint", "name") if k in s}
        for k in ("color1", "color2"):
            if k in s:
                kw[k] = tuple(s[k])
        ent.set_gradient(**kw)
    elif op == "set_solid_fill":
        kw = {k: s[k] for k in ("color", "style") if k in s}
        if "rgb" in s:
            kw["rgb"] = tuple(s["rgb"])
        ent.set_solid_fill(**kw)
    elif op == "bgcolor_set":
        ent.bgcolor = tuple(s["rgb"])
    elif op == "bgcolor_get":
        value = ent.bgcolor
        return None if value is None else [int(c) for c in value]
    elif op == "bgcolor_del":
        del ent.bgcolor
    elif op == "associate":
        ent.associate(path(), [names[n] for n in s["entities"]])
    elif op == "remove_association":
        ent.remove_association()
    elif op == "triangulate":
        return [[[float(c) for c in v] for v in t] for t in ent.triangulate(s.get("sagitta", 0.01), s.get("min_segments", 16))]
    elif op == "pattern_lines":
        lines = list(ent.render_pattern_lines())
        z = []
        for a, b in lines:
            for v in (a, b):
                if not z or z[-1] != v.z:
                    z.append(float(v.z))
        out = {"count": len(lines), "z": z if s.get("z", True) else None}
        if s.get("lines", False):
            out["lines"] = [
                [[_norm(a.x), _norm(a.y), _norm(a.z)], [_norm(b.x), _norm(b.y), _norm(b.z)]]
                for a, b in lines
            ]
        return out
    elif op == "boundary_state":
        state = const.BoundaryPathState() if s["flags"] is None else const.BoundaryPathState.from_flags(s["flags"])
        return {"external": state.external, "derived": state.derived, "textbox": state.textbox,
                "outermost": state.outermost, "default": state.default}
    else:
        raise NotImplementedError(op)
    return None


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": do_step(doc, names, s)})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [
        {"id": k, "version": OLD_VERSION_CASES.get(k, VERSION), "steps": steps}
        for k, steps in CASES.items()
    ]


def test_229_hatch_doc(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="hatch_doc_runner")
