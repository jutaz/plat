# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.edgesmith (is_closed_entity, make_edge_2d for LINE/ARC/
LWPOLYLINE, chain_vertices, lwpolyline_from_chain bulge points,
bounding_box_2d, intersecting_edges_2d, is_inside_polygon_2d, loop_area).
Python is the live oracle; Rust is `select_runner` (lane "edgesmith").
Edges are described by entity specs or {"type": "EDGE"} specs; the optional
"reversed" key reverses the edge.
"""
from __future__ import annotations

import math

from ezdxf import edgeminer as em
from ezdxf import edgesmith as es
from ezdxf.entities import factory

from ._bridge import assert_parity


def build(spec):
    e = factory.new(spec["type"], dxfattribs=spec.get("attribs", {}))
    if spec["type"] == "LWPOLYLINE":
        e.set_points(spec["points"])
    return e


def make_edges(specs, gap_tol=em.GAP_TOL):
    out = []
    for spec in specs:
        if spec["type"] == "EDGE":
            edge = em.make_edge(spec["attribs"]["start"], spec["attribs"]["end"])
        else:
            edge = es.make_edge_2d(build(spec), gap_tol=gap_tol)
        if edge is None:
            continue
        out.append(edge.reversed() if spec.get("reversed") else edge)
    return out


def expected(case):
    try:
        ty = case["ty"]
        specs = case["entities"]
        gap_tol = case.get("gap_tol", em.GAP_TOL)
        if ty == "closed":
            return {"ok": [es.is_closed_entity(build(s)) for s in specs]}
        edges = make_edges(specs, gap_tol)
        if ty == "edges":
            return {"ok": [[e.start.x, e.start.y, e.end.x, e.end.y, e.length, e.is_reverse] for e in edges]}
        if ty == "lw_points":
            pl = es.lwpolyline_from_chain(edges)
            return {"ok": [[p[0], p[1], p[4]] for p in pl.lwpoints]}
        if ty == "chain_vertices":
            return {"ok": [[v.x, v.y] for v in es.chain_vertices(edges, gap_tol=gap_tol)]}
        if ty == "bbox":
            bb = es.bounding_box_2d(edges)
            if not bb.has_data:
                return {"ok": None}
            return {"ok": [[bb.extmin.x, bb.extmin.y], [bb.extmax.x, bb.extmax.y]]}
        if ty == "inside":
            return {"ok": es.is_inside_polygon_2d(edges, case["point"], gap_tol=gap_tol)}
        if ty == "area":
            return {"ok": es.loop_area(edges, gap_tol=gap_tol)}
        if ty == "intersect":
            res = es.intersecting_edges_2d(edges, case["p1"], case.get("p2"))
            index = {e.id: i for i, e in enumerate(edges)}
            return {"ok": [[index[r.edge.id], r.distance] for r in res]}
        raise AssertionError(ty)
    except Exception as exc:
        return {"error": type(exc).__name__}


def line(s, e, **kw):
    return {"type": "LINE", "attribs": {"start": s, "end": e}, **kw}


def arc(c, r, sa, ea, **kw):
    return {"type": "ARC", "attribs": {"center": c, "radius": r, "start_angle": sa, "end_angle": ea}, **kw}


def lw(points, closed=False):
    return {"type": "LWPOLYLINE", "attribs": {"flags": 1 if closed else 0},
            "points": [[x, y, 0, 0, b] for x, y, b in points]}


def edge(s, e, **kw):
    return {"type": "EDGE", "attribs": {"start": s, "end": e}, **kw}


CLOSED = (
    [{"type": "CIRCLE", "attribs": {"radius": r}} for r in (1, 0)]
    + [arc([0, 0], 1, s, e) for s, e in [(0, 180), (0, 0), (180, 180), (360, 360), (0, 360), (360, 0), (180, -180)]]
    + [{"type": "ELLIPSE", "attribs": {"major_axis": [1, 0, 0], "ratio": 1, "start_param": s, "end_param": e}}
       for s, e in [(0, math.pi), (0, 0), (math.pi, math.pi), (math.tau, math.tau),
                    (0, math.tau), (math.tau, 0), (math.pi, -math.pi)]]
    + [lw([(0, 0, 0), (10, 0, 0), (10, 10, 0)], closed=True),
       lw([(0, 0, 0), (10, 0, 0), (10, 10, 0)]),
       lw([(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 0, 0)]),
       lw([]),
       line([0, 0], [1, 1]),
       {"type": "SOLID", "attribs": {}},
       {"type": "POINT", "attribs": {}}]
)

BOX = [
    line([0, 0], [6, 0]),
    arc([6, 3], 3, 270, 90),
    line([6, 6], [0, 6]),
    line([0, 6], [0, 0]),
]
SQUARE = [edge([0, 0], [1, 0]), edge([1, 0], [1, 1]), edge([1, 1], [0, 1]), edge([0, 1], [0, 0])]
VBARS = [edge([x, -1], [x, 1]) for x in range(4)]

CHAINS = {
    "box": BOX,
    "box_rev": [dict(s, reversed=True) for s in reversed(BOX)],
    "arc_rev": [line([0, 0], [6, 0]), dict(arc([6, 3], 3, 270, 90), reversed=False), arc([0, 3], 3, 90, 270)],
    "lw_chain": [lw([(0, 0, 0.5), (4, 0, 0), (4, 4, -0.25)]), line([4, 4], [0, 4])],
    "lw_rev": [dict(lw([(0, 0, 0.5), (4, 0, 0), (4, 4, 0.25)]), reversed=True), line([0, 0], [-4, 0])],
    "gap": [line([0, 0], [1, 0]), line([2, 0], [3, 0])],
    "skip_degenerate": [line([0, 0], [0, 0]), line([0, 0], [1, 0]), lw([(0, 0, 0), (0, 0, 0)]),
                        lw([(0, 0, 0), (1, 0, 0), (0, 0, 0)]), arc([0, 0], 0, 0, 90), arc([0, 0], 1, 0, 360)],
    "empty": [],
    "square": SQUARE,
    "square_open": SQUARE[:-1],
    "vbars": VBARS,
    "one": SQUARE[:1],
    "neg": [edge([0, 0], [3, 4]), edge([-1, -2], [0, 0])],
}


def cases():
    out = [{"id": "closed:all", "ty": "closed", "entities": CLOSED}]
    for i, c in enumerate(CLOSED):
        out.append({"id": f"closed:{i}", "ty": "closed", "entities": [c]})
    for k, ents in CHAINS.items():
        for ty in ("edges", "lw_points", "chain_vertices", "bbox", "area"):
            out.append({"id": f"{ty}:{k}", "ty": ty, "entities": ents})
        for pt in ([0.5, 0.5], [0.5, 1.0], [0.5, 1.5], [3, 3], [0, 0]):
            out.append({"id": f"inside:{k}:{pt}", "ty": "inside", "point": pt, "entities": ents})
    out.append({"id": "chain_vertices:gap_tol", "ty": "chain_vertices", "gap_tol": 1.5, "entities": CHAINS["gap"]})
    for p1, p2 in [([-1, 0.5], None), ([-2, 0], [-1, 0]), ([-2, 0], [0.5, 0]), ([-2, 0], [4, 0]),
                   ([-2, 0], None), ([4, 0], None), ([4, 0], [-2, 0])]:
        for k in ("vbars", "empty", "square", "box"):
            out.append({"id": f"intersect:{k}:{p1}:{p2}", "ty": "intersect", "p1": p1, "p2": p2, "entities": CHAINS[k]})
    for c in out:
        c["lane"] = "edgesmith"
    return out


def test_edgesmith_parity(tmp_path):
    assert_parity(cases(), expected, tmp_path, pkg="dxf-select", bin="select_runner")
