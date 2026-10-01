# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BoundaryPaths conversions and EdgePath.close_gaps / real_*_point
(249_boundary_paths). Python is the live oracle; Rust side is
`entity_ops_runner`.
"""
from __future__ import annotations

import json

import pytest

from ezdxf.entities import BoundaryPaths
from ezdxf.entities.boundary_paths import PolylinePath

from ._bridge import assert_parity


def err(exc):
    return {"error": type(exc).__name__}


def v2(v):
    return [float(v[0]), float(v[1])]


def build(paths_in):
    bp = BoundaryPaths()
    for p in paths_in:
        if p["type"] == "polyline":
            bp.add_polyline_path(
                [tuple(v) for v in p["vertices"]], is_closed=p.get("closed", True)
            )
            continue
        path = bp.add_edge_path()
        for e in p["edges"]:
            if e["type"] == "line":
                path.add_line(e["start"], e["end"])
            elif e["type"] == "arc":
                path.add_arc(
                    e["center"], e["radius"], e["start_angle"], e["end_angle"], e["ccw"]
                )
            else:
                path.add_ellipse(
                    e["center"], e["major_axis"], e["ratio"],
                    e["start_angle"], e["end_angle"], e["ccw"],
                )
    return bp


def dump(bp):
    out = []
    for p in bp:
        if isinstance(p, PolylinePath):
            out.append(
                {
                    "type": "polyline",
                    "vertices": [[float(x) for x in v] for v in p.vertices],
                    "closed": bool(p.is_closed),
                }
            )
            continue
        edges = []
        for e in p.edges:
            n = e.type.name
            if n == "LINE":
                edges.append({"type": "line", "start": v2(e.start), "end": v2(e.end)})
            elif n == "ARC":
                edges.append(
                    {
                        "type": "arc", "center": v2(e.center), "radius": e.radius,
                        "start_angle": e.start_angle, "end_angle": e.end_angle,
                        "ccw": bool(e.ccw),
                    }
                )
            else:
                edges.append(
                    {
                        "type": "ellipse", "center": v2(e.center),
                        "major_axis": v2(e.major_axis), "ratio": e.ratio,
                        "start_angle": e.start_angle, "end_angle": e.end_angle,
                        "ccw": bool(e.ccw),
                    }
                )
        out.append({"type": "edge", "edges": edges})
    return out


def expected(case):
    try:
        bp = build(case["paths"])
        for op in case["ops"]:
            name = op["op"]
            if name == "polyline_to_edge_paths":
                bp.polyline_to_edge_paths(op.get("just_with_bulge", True))
            elif name == "arc_edges_to_ellipse_edges":
                bp.arc_edges_to_ellipse_edges()
            elif name == "close_gaps":
                for p in bp:
                    if not isinstance(p, PolylinePath):
                        p.close_gaps(op["tol"])
        real = []
        for p in bp:
            if isinstance(p, PolylinePath):
                continue
            for e in p.edges:
                real.append([v2(e.real_start_point), v2(e.real_end_point)])
        res = {"ok": {"paths": dump(bp), "real_points": real}}
    except Exception as ex:
        res = {"ok": None} if False else err(ex)
    return json.loads(json.dumps(res))


def arc(c, r, s, e, ccw=True):
    return {"type": "arc", "center": c, "radius": r, "start_angle": s, "end_angle": e, "ccw": ccw}


def ell(c, m, ratio, s, e, ccw=True):
    return {"type": "ellipse", "center": c, "major_axis": m, "ratio": ratio,
            "start_angle": s, "end_angle": e, "ccw": ccw}


def line(s, e):
    return {"type": "line", "start": s, "end": e}


def edge_path(*edges):
    return {"type": "edge", "edges": list(edges)}


BULGY = {"type": "polyline", "vertices": [[0, 0, 0], [10, 0, 1], [10, 4, 0], [0, 4, -1], [0, 0, 0]], "closed": False}
BULGY2 = {"type": "polyline", "vertices": [[0, 0, 1], [10, 0, 0], [10, 10, -0.5], [0, 10, 0]], "closed": True}
PLAIN = {"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]], "closed": True}
FULL = {"type": "polyline", "vertices": [[0, 0, 1], [0, 0, 0]], "closed": False}

CASES = [
    {"paths": [BULGY], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [BULGY2], "ops": [{"op": "polyline_to_edge_paths"}, {"op": "arc_edges_to_ellipse_edges"}]},
    {"paths": [PLAIN], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [PLAIN], "ops": [{"op": "polyline_to_edge_paths", "just_with_bulge": False}]},
    {"paths": [BULGY, PLAIN, edge_path(line([0, 0], [1, 1]))], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [{"type": "polyline", "vertices": [[0, 0, -1], [2, 0, 0], [2, 2, 0.3]], "closed": True}], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [{"type": "polyline", "vertices": [[1, 1, 0.5], [3, 1, 0]], "closed": True}], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [{"type": "polyline", "vertices": [[0, 0, 1e-12], [3, 1, 0]], "closed": False}], "ops": [{"op": "polyline_to_edge_paths"}]},
    {"paths": [edge_path(arc([1, 0], 1, 0, 180, True), arc([1, 0], 1, 0, 180, False))], "ops": []},
    {"paths": [edge_path(ell([1, 0], [1, 0], 1, 0, 180, True), ell([1, 0], [1, 0], 1, 0, 180, False))], "ops": []},
    {"paths": [edge_path(ell([1, 2], [3, 1], 0.4, 20, 250, True), ell([1, 2], [3, 1], 0.4, 20, 250, False))], "ops": []},
    {"paths": [edge_path(arc([1, 0], 1, 0, 180), arc([2, 2], 3, 30, 330, False))], "ops": [{"op": "arc_edges_to_ellipse_edges"}]},
    {"paths": [edge_path(line([0, 0], [1, 0]), line([1.1, 0], [1, 1]), line([1, 1], [0, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(line([0, 0], [1, 0]), line([1, 0], [1, 1]), line([1, 1], [0, 0.1]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(arc([1, 0], 1, 0, 180), line([0, 0], [1.9, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(arc([1, 0], 1, 0, 180, False), line([1.9, 0], [0, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(ell([1, 0], [1, 0], 1, 0, 180), line([0, 0], [1.9, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(ell([1, 0], [1, 0], 1, 0, 180, False), line([1.9, 0], [0, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(line([0, 0], [1, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path()], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(line([0, 0], [1, 0]), line([5, 5], [6, 6]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [edge_path(line([0, 0], [1, 0]), line([1, 0], [0, 0]))], "ops": [{"op": "close_gaps", "tol": 0.01}]},
    {"paths": [BULGY2], "ops": [{"op": "polyline_to_edge_paths"}, {"op": "close_gaps", "tol": 1e-3}]},
]


@pytest.mark.parametrize("i", range(len(CASES)))
def test_entity_ops_boundary_paths(i, tmp_path):
    case = dict(CASES[i], id=f"bo{i}", ty="boundary_ops")
    assert_parity([case], expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")
