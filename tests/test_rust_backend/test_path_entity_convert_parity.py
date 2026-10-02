# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.path.converter path -> entity converters (708b) against Rust.

Covers to_lwpolylines, to_polylines2d, to_polylines3d, to_lines, to_hatches
(poly and edge boundary paths), to_mpolygons, to_bsplines_and_vertices and
to_splines_and_polylines. `dxf-path` cannot depend on `dxf-entity`, so the
Rust side returns entity dumps (type, set attribs, geometry payload) which are
compared to the same dump built from the live Python entities.
"""

from __future__ import annotations

import math

import pytest
from ezdxf.math import BSpline, Matrix44, Vec3
from ezdxf.path import (
    Path,
    to_bsplines_and_vertices,
    to_hatches,
    to_lines,
    to_lwpolylines,
    to_mpolygons,
    to_polylines2d,
    to_polylines3d,
    to_splines_and_polylines,
)

from ._bridge import assert_parity
from .test_path_core_parity import enc

CASES: list[dict] = []


def v(p) -> list[float]:
    return [float(c) for c in p]


def mk_path() -> Path:
    p = Path()
    p.line_to((4, 0, 0))
    p.curve4_to((0, 0, 0), (3, 1, 1), (1, 1, 1))
    return p


def mk_path1() -> Path:
    p = Path((0, 0, 1))
    p.curve4_to((4, 0, 1), (1, 1, 1), (3, 1, 1))
    return p


def mk_multi() -> Path:
    p = Path()
    p.line_to((1, 0, 0))
    p.move_to((2, 0, 0))
    p.line_to((3, 0, 0))
    return p


def mk_curve3() -> Path:
    p = Path()
    p.curve3_to((2, 0), (1, 1))
    p.curve3_to((4, 0), (3, -1))
    p.line_to((5, 0))
    p.line_to((6, 1))
    p.curve4_to((8, 0), (7, 2), (8, 2))
    return p


def mk_g1_break() -> Path:
    p = Path()
    p.curve4_to((2, 0), (0, 1), (2, 1))
    p.curve4_to((4, 0), (2, -1), (4, -1))
    return p


def mk_nested() -> Path:
    p = Path()
    for pt in [(10, 0), (10, 10), (0, 10), (0, 0)]:
        p.line_to(pt)
    p.move_to((2, 2))
    for pt in [(2, 4), (4, 4), (4, 2), (2, 2)]:
        p.line_to(pt)
    p.move_to((20, 0))
    p.curve3_to((22, 0), (21, 2))
    return p


def mk_rot_extrusion():
    m = Matrix44.x_rotate(math.pi / 4)
    return m, m.transform((0, 0, 1))


FACTORIES = {
    "path": mk_path,
    "path1": mk_path1,
    "multi": mk_multi,
    "curve3": mk_curve3,
    "g1": mk_g1_break,
    "nested": mk_nested,
    "empty": Path,
}


def case(fn, names, **opts):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "names": names, "opts": opts})


def build_paths(c) -> list[Path]:
    paths = []
    for n in c["names"]:
        if n.endswith("@rot"):
            m, _ = mk_rot_extrusion()
            paths.append(FACTORIES[n[:-4]]().transform(m))
        else:
            paths.append(FACTORIES[n]())
    return paths


for names in (["path"], ["path1"], ["multi"], ["curve3"], ["empty"], [], ["path", "multi"]):
    for fn in ("to_lwpolylines", "to_polylines2d", "to_polylines3d", "to_lines", "to_splines_and_polylines"):
        case(fn, names)
for fn in ("to_lwpolylines", "to_polylines2d", "to_hatches", "to_mpolygons"):
    case(fn, ["path1@rot"], extrusion=list(mk_rot_extrusion()[1]))
    case(fn, ["path"], distance=0.5, segments=2)
    case(fn, ["empty"], extrusion=[0, 1, 0])
    case(fn, ["path"], extrusion=[0, 0, 0])
for edge in (True, False):
    for n in ("path", "path1", "multi", "curve3", "g1", "nested", "empty"):
        case("to_hatches", [n], edge_path=edge)
    case("to_hatches", ["nested"], edge_path=edge, extrusion=[0, 0, -1])
    case("to_hatches", ["nested", "path"], edge_path=edge)
for n in ("path", "nested", "curve3"):
    case("to_mpolygons", [n], dxfattribs={"color": 6, "fill_color": 1})
    case("to_mpolygons", [n])
for n in ("path", "curve3", "g1", "multi", "empty"):
    case("to_bsplines_and_vertices", [n])
    case("to_bsplines_and_vertices", [n], g1_tol=1.0)
    case("to_splines_and_polylines", [n], g1_tol=1.0)


def attribs(e) -> dict:
    out = {}
    for k, val in e.dxf.all_existing_dxf_attribs().items():
        if k in ("handle", "owner"):
            continue
        out[k] = v(val) if isinstance(val, Vec3) else val
    return out


def vertex_dump(vtx):
    return {"location": v(vtx.dxf.location), "flags": vtx.dxf.get("flags", 0)}


def bspline_dump(s) -> dict:
    return {
        "control_points": [v(p) for p in s.control_points],
        "degree": s.degree,
        "knots": list(s.knots()),
        "weights": list(s.weights()),
    }


def boundary_dump(b) -> dict:
    if b.type.name == "POLYLINE":
        return {
            "type": "polyline",
            "flags": int(b.path_type_flags),
            "closed": bool(b.is_closed),
            "vertices": [[float(x) for x in t] + [0.0] * (3 - len(t)) for t in b.vertices],
        }
    edges = []
    for e in b.edges:
        if e.type.name == "LINE":
            edges.append({"line": [[float(e.start[0]), float(e.start[1])], [float(e.end[0]), float(e.end[1])]]})
        else:
            edges.append(
                {
                    "spline": {
                        "control_points": [[float(p[0]), float(p[1])] for p in e.control_points],
                        "degree": e.degree,
                        "knots": list(e.knot_values),
                    }
                }
            )
    return {"type": "edge", "flags": int(b.path_type_flags), "edges": edges}


def entity_dump(e) -> dict:
    t = e.dxftype()
    d = {"type": t, "attribs": attribs(e)}
    if t == "LWPOLYLINE":
        d["points"] = [[float(x) for x in p] for p in e.lwpoints.values]
    elif t == "POLYLINE":
        d["vertices"] = [vertex_dump(x) for x in e.vertices]
        d["seqend"] = e.seqend is not None
    elif t == "SPLINE":
        d["control_points"] = [v(p) for p in e.control_points]
        d["knots"] = list(e.knots)
        d["weights"] = list(e.weights)
    elif t in ("HATCH", "MPOLYGON"):
        d["paths"] = [boundary_dump(b) for b in e.paths]
    return d


def expected(c):
    paths = build_paths(c)
    o = dict(c["opts"])
    ext = o.pop("extrusion", None)
    kw = {k: o[k] for k in ("distance", "segments", "g1_tol") if k in o}
    try:
        if c["fn"] == "to_bsplines_and_vertices":
            out = []
            for part in to_bsplines_and_vertices(paths[0], **({"g1_tol": o["g1_tol"]} if "g1_tol" in o else {})) if paths else []:
                if isinstance(part, BSpline):
                    out.append({"spline": bspline_dump(part)})
                else:
                    out.append({"vertices": [v(p) for p in part]})
            return out
        fn = {
            "to_lwpolylines": to_lwpolylines,
            "to_polylines2d": to_polylines2d,
            "to_polylines3d": to_polylines3d,
            "to_lines": to_lines,
            "to_hatches": to_hatches,
            "to_mpolygons": to_mpolygons,
            "to_splines_and_polylines": to_splines_and_polylines,
        }[c["fn"]]
        if ext is not None and c["fn"] in ("to_lwpolylines", "to_polylines2d", "to_hatches", "to_mpolygons"):
            kw["extrusion"] = ext
        if "edge_path" in o:
            kw["edge_path"] = o["edge_path"]
        if "dxfattribs" in o:
            kw["dxfattribs"] = o["dxfattribs"]
        return [entity_dump(e) for e in fn(paths, **kw)]
    except Exception as exc:
        return {"error": type(exc).__name__}


def wire(c) -> dict:
    o = dict(c["opts"])
    return {"id": c["id"], "fn": c["fn"], "args": [[enc(p) for p in build_paths(c)], o]}


def test_entity_convert_parity(tmp_path):
    cases = [wire(c) for c in CASES]
    by_id = {c["id"]: c for c in CASES}
    assert_parity(cases, lambda w: expected(by_id[w["id"]]), tmp_path, pkg="dxf-path", bin="path_runner")
