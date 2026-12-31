import json
import math

import pytest

from ezdxf.entities import Arc, Circle, Line, LWPolyline, MText, Shape, Text, Hatch, MPolygon
from ezdxf.entities.gradient import Gradient
from ezdxf.entities.pattern import Pattern, PatternLine
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from .test_explode_transform_parity import (
    build_entity as _build_entity,
    dump_entity as _dump_entity,
    f_transform,
    mat,
)
from .test_entity_ops_upright_parity import build_edge_path, err

CLASSES = {
    "SHAPE": Shape,
    "TEXT": Text,
    "MTEXT": MText,
    "LINE": Line,
    "CIRCLE": Circle,
    "ARC": Arc,
    "LWPOLYLINE": LWPolyline,
}

EXTRUSIONS = [(0, 0, 1), (0, 0, -1), (1, 2, 3), (0, 0, 0)]

def make_matrix(name):
    if name == "identity":
        return Matrix44()
    if name == "translation":
        return Matrix44.translate(1.5, -2.0, 3.25)
    if name == "rot_z":
        return Matrix44.z_rotate(0.7)
    if name == "rot_axis":
        return Matrix44.axis_rotate((1, 2, 3), 0.5)
    if name == "uniform":
        return Matrix44.scale(2.5, 2.5, 2.5)
    if name == "near_uniform":
        return Matrix44.scale(2.5, 2.51, 2.49)
    if name == "nonuniform":
        return Matrix44.scale(2, 3, 1)
    if name == "mirrored":
        return Matrix44.scale(-1, 1, 1)
    if name == "x_zero":
        return Matrix44.scale(0, 1, 1)
    if name == "y_zero":
        return Matrix44.scale(1, 0, 1)
    if name == "all_zero":
        return Matrix44.scale(0, 0, 0)
    raise ValueError(name)

MATRIX_NAMES = ["identity", "translation", "rot_z", "rot_axis", "uniform",
                "near_uniform", "nonuniform", "mirrored", "x_zero", "y_zero", "all_zero"]

MTEXT_CONTENTS = [
    "\\H2.5;", "\\H2.5x", "\\\\H2.5", "\\H-1e3", "\\H.5", "\\H5.",
    "\\H1e", "\\Habc", "\\H1e400",
    "\\H2.5;\\H3.0",
    "\\H\u0663;", "\\H\u0663x", "\\H\u06f3.\u0665",
]

def base_attribs(ty, extrusion, oblique=None):
    e = list(extrusion)
    if ty == "LINE":
        return {"start": [0.0, 0.0, 0.0], "end": [1.0, 2.0, 3.0], "extrusion": e}
    if ty == "CIRCLE":
        return {"center": [0.0, 0.0, 0.0], "radius": 1.5, "extrusion": e}
    if ty == "ARC":
        return {"center": [0.0, 0.0, 0.0], "radius": 1.5, "start_angle": 10.0,
                "end_angle": 60.0, "extrusion": e}
    if ty == "LWPOLYLINE":
        return {"extrusion": e}
    if ty == "TEXT":
        a = {"insert": [0.0, 0.0, 0.0], "text": "hello", "height": 1.0, "extrusion": e}
        if oblique is not None:
            a["oblique"] = oblique
        return a
    if ty == "ATTRIB":
        a = {"insert": [0.0, 0.0, 0.0], "text": "hello", "height": 1.0, "extrusion": e, "tag": "TAG"}
        if oblique is not None:
            a["oblique"] = oblique
        return a
    if ty == "SHAPE":
        a = {"insert": [0.0, 0.0, 0.0], "name": "BOX", "size": 1.0, "extrusion": e}
        if oblique is not None:
            a["oblique"] = oblique
        return a
    if ty == "MTEXT":
        return {"insert": [0.0, 0.0, 0.0], "char_height": 1.0, "extrusion": e}
    raise ValueError(ty)

# Values which are neither zero nor a default, so that every attribute has to go
# through the transformation.
RICH = {
    "LINE": {"start": [1.0, -2.0, 0.5], "end": [4.0, 2.0, 3.0], "thickness": 0.7},
    "CIRCLE": {"center": [1.0, -2.0, 0.5], "thickness": 0.7},
    "ARC": {"center": [1.0, -2.0, 0.5], "start_angle": 350.0, "end_angle": 20.0, "thickness": -0.7},
    "LWPOLYLINE": {"elevation": 1.5, "thickness": 0.7, "const_width": 0.2},
    "TEXT": {"insert": [1.0, -2.0, 0.5], "align_point": [3.0, 1.0, 0.5], "halign": 1,
             "rotation": 33.0, "oblique": 15.0, "width": 0.8, "height": 2.5, "thickness": 0.7},
    "ATTRIB": {"insert": [1.0, -2.0, 0.5], "align_point": [3.0, 1.0, 0.5], "halign": 1,
             "rotation": 33.0, "oblique": 15.0, "width": 0.8, "height": 2.5, "thickness": 0.7},
    "SHAPE": {"insert": [1.0, -2.0, 0.5], "rotation": 33.0, "oblique": 15.0, "xscale": 0.8,
              "size": 2.5, "thickness": 0.7},
    "MTEXT": {"insert": [1.0, -2.0, 0.5], "rotation": 33.0, "char_height": 2.5, "width": 7.0},
}


def build_for(ty, extrusion, matrix_name, oblique=None, content=None, rich=False):
    attribs = base_attribs(ty, extrusion, oblique)
    if rich:
        attribs.update(RICH[ty])
    if ty == "LWPOLYLINE":
        entity = {"type": ty, "attribs": attribs, "points": [[0.0, 0.0], [1.0, 2.0], [2.0, 0.0]]}
    elif ty == "MTEXT":
        entity = {"type": ty, "attribs": attribs, "text": content or ""}
    else:
        entity = {"type": ty, "attribs": attribs}
    dump = dump_entity(build_entity(entity))
    m = make_matrix(matrix_name)
    return {"ty": "transform", "entity": dump, "matrix": mat(m), "name": matrix_name}

def _str_to_float(x):
    if isinstance(x, str):
        s = x.strip().lower()
        if s in ("nan", "inf", "+inf", "-inf"):
            import math
            return {"nan": float("nan"), "inf": float("inf"), "+inf": float("inf"), "-inf": float("-inf")}[s]
        return float(x)
    return x

def conv(v):
    if isinstance(v, (list, tuple)):
        return [conv(x) for x in v]
    if isinstance(v, float):
        return float(v)
    return v

def build_entity(d):
    ty = d["type"]
    if ty == "HATCH":
        attribs = dict(d["attribs"])
        if isinstance(attribs.get("elevation"), list):
            attribs["elevation"] = [_str_to_float(x) for x in attribs["elevation"]]
        e = Hatch.new(dxfattribs=attribs)
        for p in d["paths"]:
            if p["type"] == "polyline":
                e.paths.add_polyline_path([tuple(v[:2]) for v in p["vertices"]], is_closed=p.get("closed", True))
            else:
                for edge in p["edges"]:
                    pass
        if d.get("pattern") is not None:
            e.pattern = Pattern([PatternLine(*line) for line in d["pattern"]])
        if d.get("gradient") is not None:
            g = d["gradient"]
            gr = Gradient()
            for k, v in g.items():
                setattr(gr, k, v)
            e.gradient = gr
        if d.get("seeds") is not None:
            e.seeds = [tuple(s) for s in d["seeds"]]
        if d.get("proxy_graphic") is not None:
            e.proxy_graphic = bytes(int(d["proxy_graphic"]))
        if d.get("xdata") is not None:
            tags = [(int(c), v) for c, v in d["xdata"]]
            e.set_xdata("APP", tags)
        return e
    if ty == "MPOLYGON":
        attribs = dict(d["attribs"])
        if isinstance(attribs.get("elevation"), list):
            attribs["elevation"] = [_str_to_float(x) for x in attribs["elevation"]]
        e = MPolygon.new(dxfattribs=attribs)
        for p in d["paths"]:
            if p["type"] == "polyline":
                e.paths.add_polyline_path([tuple(v[:2]) for v in p["vertices"]], is_closed=p.get("closed", True))
        if d.get("pattern") is not None:
            e.pattern = Pattern([PatternLine(*line) for line in d["pattern"]])
        if d.get("proxy_graphic") is not None:
            e.proxy_graphic = bytes(int(d["proxy_graphic"]))
        if d.get("xdata") is not None:
            tags = [(int(c), v) for c, v in d["xdata"]]
            e.set_xdata("APP", tags)
        return e
    return _build_entity(d)

def dump_entity(e):
    out = _dump_entity(e)
    if e.dxftype() in ("HATCH", "MPOLYGON"):
        if e.dxftype() == "MPOLYGON":
            out["paths"] = [{"type": "polyline", "vertices": [[float(v[0]), float(v[1]), float(v[2]) if len(v) > 2 else 0.0] for v in p.vertices], "closed": bool(p.is_closed)} for p in e.paths]
        out["gradient"] = None if getattr(e, "gradient", None) is None else {
            "kind": e.gradient.kind,
            "number_of_colors": e.gradient.number_of_colors,
            "color1": [x for x in e.gradient.color1],
            "aci1": e.gradient.aci1,
            "color2": [x for x in e.gradient.color2],
            "aci2": e.gradient.aci2,
            "one_color": e.gradient.one_color,
            "rotation": e.gradient.rotation,
            "centered": e.gradient.centered,
            "tint": e.gradient.tint,
            "name": e.gradient.name,
        }
        out["seeds"] = [[float(x), float(y)] for x, y in getattr(e, "seeds", [])]
        out["proxy_graphic"] = None if e.proxy_graphic is None else len(e.proxy_graphic)
        out["xdata"] = [[int(t.code), t.value] for tags in e.xdata.data.values() for t in tags] if e.xdata is not None else None
        # Wire convention: non-finite elevation components are string-encoded.
        ev = out.get("attribs", {}).get("elevation")
        if isinstance(ev, list):
            new_ev = []
            for x in ev:
                if isinstance(x, float) and (x != x or x == float("inf") or x == float("-inf")):
                    if x != x:
                        new_ev.append("nan")
                    elif x == float("inf"):
                        new_ev.append("inf")
                    else:
                        new_ev.append("-inf")
                else:
                    new_ev.append(x)
            out["attribs"]["elevation"] = new_ev
    return out

def transform_cases():
    out = []
    for ty in ["SHAPE", "TEXT", "ATTRIB", "MTEXT", "LINE", "CIRCLE", "ARC", "LWPOLYLINE"]:
        for ext in EXTRUSIONS:
            for mn in MATRIX_NAMES:
                out.append(build_for(ty, ext, mn))
                out.append(build_for(ty, ext, mn, content="\\H2.5;a\\H.5x;b", rich=True))
            if ty in ("SHAPE", "TEXT", "ATTRIB"):
                for oblique in (0.0, 180.0, -180.0):
                    for mn in MATRIX_NAMES:
                        out.append(build_for(ty, ext, mn, oblique=oblique))
        # MTEXT contents
        if ty == "MTEXT":
            for content in MTEXT_CONTENTS:
                for ext in EXTRUSIONS:
                    for mn in MATRIX_NAMES:
                        out.append(build_for(ty, ext, mn, content=content))
    # HATCH/MPOLYGON cases
    hatch_paths = [{"type": "polyline", "vertices": [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 3.0, 0.0], [0.0, 3.0, 0.0]], "closed": True}]
    selected_matrices = ["identity", "translation", "rot_z", "uniform", "nonuniform", "mirrored"]
    for mn in selected_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0], "pattern_scale": 2.0, "pattern_angle": 10.0, "solid_fill": 0, "pattern_name": "ANSI31"},
            "paths": hatch_paths,
            "pattern": [[45, [0.5, 0.25], [-0.25, 0.1767766953], [0.5, -0.25, 0.0]]],
            "gradient": {"kind": 1, "number_of_colors": 2, "color1": [0, 0, 0], "aci1": 7, "color2": [255, 255, 255], "aci2": 1, "one_color": 0, "rotation": 15.0, "centered": 0.0, "tint": 0.0, "name": "LINEAR"},
            "seeds": [[0.5, 0.5], [1.5, 1.5]],
            "proxy_graphic": 3,
            "xdata": [[1000, "x"]],
        })), "matrix": mat(make_matrix(mn)), "name": mn})
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "MPOLYGON",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0], "offset_vector": [1.0, 2.0]},
            "paths": hatch_paths,
            "proxy_graphic": 3,
            "xdata": [[1000, "x"]],
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # Isolated durable one-call cases for HATCH/MPOLYGON metadata transport.
    isolated_matrices = ["identity", "translation", "rot_z", "uniform", "nonuniform", "mirrored"]
    # HATCH with pattern only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0], "pattern_scale": 2.0, "pattern_angle": 10.0, "solid_fill": 0, "pattern_name": "ANSI31"},
            "paths": hatch_paths,
            "pattern": [[45, [0.5, 0.25], [-0.25, 0.1767766953], [0.5, -0.25, 0.0]]],
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # HATCH with gradient only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0]},
            "paths": hatch_paths,
            "gradient": {"kind": 1, "number_of_colors": 2, "color1": [0, 0, 0], "aci1": 7, "color2": [255, 255, 255], "aci2": 1, "one_color": 0, "rotation": 15.0, "centered": 0.0, "tint": 0.0, "name": "LINEAR"},
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # HATCH with seeds only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0]},
            "paths": hatch_paths,
            "seeds": [[0.5, 0.5], [1.5, 1.5]],
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # MPOLYGON with offset_vector only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "MPOLYGON",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0], "offset_vector": [1.0, 2.0]},
            "paths": hatch_paths,
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # entity with proxy_graphic only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0]},
            "paths": hatch_paths,
            "proxy_graphic": 3,
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # entity with xdata only.
    for mn in isolated_matrices:
        out.append({"ty": "transform", "entity": dump_entity(build_entity({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0]},
            "paths": hatch_paths,
            "xdata": [[1000, "x"]],
        })), "matrix": mat(make_matrix(mn)), "name": mn})
    # HATCH/MPOLYGON numeric XDATA transform.
    for ty in ("HATCH", "MPOLYGON"):
        for mn in isolated_matrices:
            attribs = {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0]}
            if ty == "MPOLYGON":
                attribs["offset_vector"] = [1.0, 2.0]
            out.append({"ty": "transform", "entity": dump_entity(build_entity({
                "type": ty,
                "attribs": attribs,
                "paths": hatch_paths,
                "xdata": [[1011, [1.0, 2.0, 3.0]], [1012, [1.0, 2.0, 3.0]], [1013, [1.0, 2.0, 3.0]], [1041, 5.0], [1042, 2.0], [1000, "x"]],
            })), "matrix": mat(make_matrix(mn)), "name": mn})

    # Elevation edge cases for HATCH/MPOLYGON transform.
    elevation_variants = [
        None,  # absent
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 2.5],
        [0.0, 0.0, float("nan")],
        [0.0, 0.0, float("inf")],
        [0.0, 0.0, float("-inf")],
        ["nan", 0.0, 0.0],
        ["inf", 0.0, 0.0],
        ["-inf", 0.0, 0.0],
    ]
    for ev in elevation_variants:
        for ty in ("HATCH", "MPOLYGON"):
            attribs = {"extrusion": [1.0, 2.0, 3.0]}
            if ev is not None:
                attribs["elevation"] = list(ev)
            if ty == "MPOLYGON":
                attribs["offset_vector"] = [1.0, 2.0]
            d = {"type": ty, "attribs": attribs, "paths": hatch_paths}
            if ty == "HATCH":
                d["gradient"] = {"kind": 1, "number_of_colors": 2, "color1": [0, 0, 0], "aci1": 7, "color2": [255, 255, 255], "aci2": 1, "one_color": 0, "rotation": 15.0, "centered": 0.0, "tint": 0.0, "name": "LINEAR"}
                d["seeds"] = [[0.5, 0.5]]
            for mn in ["identity", "translation", "uniform"]:
                out.append({"ty": "transform", "entity": dump_entity(build_entity(d)), "matrix": mat(make_matrix(mn)), "name": mn})
    return out

def f_transform(case):
    try:
        e = build_entity(case["entity"])
        e.transform(Matrix44(case["matrix"]))
        return {"ok": dump_entity(e)}
    except Exception as ex:
        from .test_explode_transform_parity import err
        return err(ex)

def expected(case):
    return json.loads(json.dumps(f_transform(case)))

@pytest.mark.parametrize("chunk", range(4))
def test_entity_transform_upstream_parity(chunk, tmp_path):
    allc = transform_cases()
    cases = [dict(c, id=f"t{i}") for i, c in enumerate(allc) if i % 4 == chunk]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="explode_runner")
