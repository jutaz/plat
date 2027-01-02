# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: render.hatching upstream (5e3dc6c95) against Rust."""

from __future__ import annotations

import math
import random
import sys

import pytest

from ezdxf.math import Bezier4P, Matrix44, OCS, Vec2, Vec3
from ezdxf.path import Path
from ezdxf.render import hatching
from ezdxf.entities import Hatch

from ._bridge import assert_parity

PKG = "dxf-render"
BIN = "render_runner"
CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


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


def _num(x):
    if isinstance(x, str):
        if x == "nan":
            return float("nan")
        if x == "inf":
            return float("inf")
        if x == "-inf":
            return float("-inf")
    return x


def _nums(x):
    if isinstance(x, list):
        return [_nums(v) for v in x]
    if isinstance(x, tuple):
        return tuple(_nums(v) for v in x)
    return _num(x)


def _v2(v):
    a = _nums(v)
    return Vec2(a[0], a[1])


def _v3(v):
    a = _nums(v)
    return Vec3(a[0], a[1], a[2])


def _v2j(v: Vec2):
    return [_norm(v.x), _norm(v.y)]


def _v3j(v: Vec3):
    return [_norm(v.x), _norm(v.y), _norm(v.z)]


def _line_j(line: hatching.Line):
    return [_v2j(line.start), _v2j(line.end), _norm(line.distance)]


def _seg_j(seg):
    s, e = seg
    return [_v2j(s), _v2j(e)]


def _ip_j(ip: hatching.Intersection):
    # type value + p0 + p1
    return [int(ip.type), _v2j(ip.p0), _v2j(ip.p1)]


def _baseline(args):
    # args: [origin, direction, offset, pattern, min_dist]
    origin, direction, offset, pattern, mind = args
    return hatching.HatchBaseLine(
        _v2(origin), _v2(direction), _v2(offset), list(_nums(pattern)), _num(mind)
    )


def _baseline_json(origin, direction, offset, pattern=(), mind=hatching.MIN_HATCH_LINE_DISTANCE):
    return [list(origin), list(direction), list(offset), list(pattern), mind]


def _path_from_json(pj):
    # pj = [start_xyz, [cmds...]] cmd: ["move", end] / ["line", end] / ["c3", end, ctrl] / ["c4", end, c1, c2]
    from ezdxf.path.commands import LineTo, MoveTo, Curve3To, Curve4To, Command

    start = _v3(pj[0])
    # try normal path construction first
    try:
        p = Path(start)
        for cmd in pj[1]:
            kind = cmd[0]
            if kind == "move":
                p.move_to(_v3(cmd[1]))
            elif kind == "line":
                p.line_to(_v3(cmd[1]))
            elif kind == "c3":
                p.curve3_to(_v3(cmd[1]), _v3(cmd[2]))
            elif kind == "c4":
                p.curve4_to(_v3(cmd[1]), _v3(cmd[2]), _v3(cmd[3]))
            else:
                raise ValueError(kind)
        # force command parsing to catch lazy structure issues
        list(p.commands())
        return p
    except Exception:
        pass
    # fallback: build path without validation (nan/inf cases)
    vertices = [start]
    codes = []
    for cmd in pj[1]:
        kind = cmd[0]
        if kind == "move":
            codes.append(Command.MOVE_TO)
            vertices.append(_v3(cmd[1]))
        elif kind == "line":
            codes.append(Command.LINE_TO)
            vertices.append(_v3(cmd[1]))
        elif kind == "c3":
            codes.append(Command.CURVE3_TO)
            vertices.append(_v3(cmd[2]))  # ctrl
            vertices.append(_v3(cmd[1]))  # end
        elif kind == "c4":
            codes.append(Command.CURVE4_TO)
            vertices.append(_v3(cmd[2]))  # ctrl1
            vertices.append(_v3(cmd[3]))  # ctrl2
            vertices.append(_v3(cmd[1]))  # end
        else:
            raise ValueError(kind)
    return Path.from_vertices_and_commands(vertices, codes)


def _path_json(start, cmds):
    return [list(start), cmds]


def _collect_lines(gen):
    out = []
    try:
        for item in gen:
            out.append(item)
    except Exception as ex:  # noqa: BLE001
        return {"out": out, "error": type(ex).__name__}
    return {"out": out}

def _collect_intersections(gen):
    out = []
    try:
        for ip, dist in gen:
            out.append([_ip_j(ip), _norm(dist)])
    except Exception as ex:  # noqa: BLE001
        return {"out": out, "error": type(ex).__name__}
    return {"out": out}


def _collect_segments(gen):
    out = []
    try:
        for s, e in gen:
            out.append([_v2j(s), _v2j(e)])
    except Exception as ex:  # noqa: BLE001
        return {"out": out, "error": type(ex).__name__}
    return {"out": out}


def _collect_hatch_lines(gen):
    out = []
    try:
        for line in gen:
            out.append(_line_j(line))
    except Exception as ex:  # noqa: BLE001
        return {"out": out, "error": type(ex).__name__}
    return {"out": out}


def _make_terminate(n):
    if n is None:
        return None
    state = {"n": n}
    def t():
        if state["n"] <= 0:
            return True
        state["n"] -= 1
        return False
    return t


def _pattern_line_json(angle=0.0, base=(0.0, 0.0), offset=(0.0, 1.0), dashes=(1.0, -1.0)):
    return [angle, list(base), list(offset), list(dashes)]


def _make_hatch(args):
    # args: {handle, solid_fill, elevation_z, extrusion, offset_vector, pattern_lines, paths_json, jiggle_origin}
    # Represented as a dict in JSON.
    d = args
    hatch = Hatch.new(handle=d.get("handle"))
    hatch.dxf.solid_fill = int(d.get("solid_fill", 0))
    hatch.dxf.elevation = Vec3(0.0, 0.0, _num(d.get("elevation_z", 0.0)))
    ext = d.get("extrusion", [0.0, 0.0, 1.0])
    hatch.dxf.extrusion = _v3(ext)
    if "offset_vector" in d:
        hatch.dxf.offset_vector = _v3(d["offset_vector"])
    plines = d.get("pattern_lines", [])
    if plines:
        pat = hatch.pattern
        # ensure pattern exists
        from ezdxf.entities.pattern import Pattern as HatchPatternDefinition, PatternLine as DPatternLine
        if pat is None:
            pat = HatchPatternDefinition()
            hatch.pattern = pat
        pat.lines.clear()
        for pl in plines:
            line = DPatternLine()
            line.angle = _num(pl[0])
            line.base_point = _v2(pl[1])
            line.offset = _v2(pl[2])
            line.dash_length_items = list(_nums(pl[3]))
            pat.lines.append(line)
    # attach boundary paths as rendering paths by using paths_json via hatch.paths is complex;
    # instead we will call hatch_entity on a real hatch with paths built through API.
    return hatch


def _poly_path_json(points, closed=True):
    # simple polyline path
    pts = [list(p) for p in points]
    if not pts:
        return _path_json([0.0, 0.0, 0.0], [])
    cmds = []
    for p in pts[1:]:
        cmds.append(["line", [p[0], p[1], 0.0]])
    if closed and len(pts) > 1:
        cmds.append(["line", [pts[0][0], pts[0][1], 0.0]])
    return _path_json([pts[0][0], pts[0][1], 0.0], cmds)


def _build_hatch_for_entity(d):
    handle = d.get("handle", None)
    if handle is None:
        hatch = Hatch.new()
    else:
        hatch = Hatch.new(handle=handle)
    hatch.dxf.solid_fill = int(d.get("solid_fill", 0))
    hatch.dxf.elevation = Vec3(0.0, 0.0, _num(d.get("elevation_z", 0.0)))
    ext = d.get("extrusion", [0.0, 0.0, 1.0])
    hatch.dxf.extrusion = _v3(ext)
    if "offset_vector" in d:
        hatch.dxf.offset_vector = _v3(d["offset_vector"])
    plines = d.get("pattern_lines", [])
    if plines or d.get("has_pattern", True):
        from ezdxf.entities.pattern import Pattern as HatchPatternDefinition, PatternLine as DPatternLine
        pat = HatchPatternDefinition()
        pat.lines = []
        for pl in plines:
            line = DPatternLine()
            line.angle = _num(pl[0])
            line.base_point = _v2(pl[1])
            line.offset = _v2(pl[2])
            line.dash_length_items = list(_nums(pl[3]))
            pat.lines.append(line)
        hatch.pattern = pat
    # boundary paths
    hatch.paths.clear()
    for bp in d.get("boundary_paths", []):
        kind = bp.get("kind", "poly")
        if kind == "poly":
            pts = bp["points"]
            # polyline boundary path
            vertices = [(float(_num(p[0])), float(_num(p[1])), 0.0) for p in pts]
            hatch.paths.add_polyline_path(vertices, is_closed=bool(bp.get("closed", True)))
        elif kind == "edge":
            edge_path = hatch.paths.add_edge_path()
            for e in bp.get("edges", []):
                et = e[0]
                if et == "line":
                    edge_path.add_line(_nums(e[1])[:2], _nums(e[2])[:2])
                elif et == "arc":
                    edge_path.add_arc(center=_nums(e[1])[:2], radius=_num(e[2]), start_angle=_num(e[3]), end_angle=_num(e[4]), ccw=bool(e[5]) if len(e) > 5 else True)
                elif et == "ellipse":
                    edge_path.add_ellipse(center=_nums(e[1])[:2], major_axis=_nums(e[2])[:2], ratio=_num(e[3]), start_angle=_num(e[4]), end_angle=_num(e[5]), ccw=bool(e[6]) if len(e) > 6 else True)
                elif et == "spline":
                    # minimal spline edge: control points + degree + knots
                    cp = [_nums(p)[:2] for p in e[1]]
                    degree = int(e[2])
                    knots = list(_nums(e[3]))
                    edge_path.add_spline(control_points=cp, degree=degree, knot_values=knots)
    return hatch

def expected(case: dict):
    fn = case["fn"]
    a = case.get("args", [])
    try:
        if fn == "hatch_baseline":
            b = _baseline(a[0])
            return [_norm(b.normal_distance), _v2j(b.direction)]
        if fn == "signed_distance":
            b = _baseline(a[0])
            return _norm(b.signed_distance(_v2(a[1])))
        if fn == "hatch_line_distances":
            dists = list(_nums(a[0]))
            nd = _num(a[1])
            return [_norm(d) for d in hatching.hatch_line_distances(dists, nd)]
        if fn == "intersect_line":
            b = _baseline(a[0])
            hl = b.hatch_line(_num(a[1]))
            pa, pb = _v2(a[2]), _v2(a[3])
            da = b.signed_distance(pa) if a[4] is None else _num(a[4])
            db = b.signed_distance(pb) if a[5] is None else _num(a[5])
            return _ip_j(hl.intersect_line(pa, pb, da, db))
        if fn == "intersect_cubic_bezier_curve":
            b = _baseline(a[0])
            hl = b.hatch_line(_num(a[1]))
            cp = [_v3(p) for p in a[2]]
            curve = Bezier4P(cp)
            ips = hl.intersect_cubic_bezier_curve(curve)
            return [_ip_j(ip) for ip in ips]
        if fn == "pattern_render":
            b = _baseline(a[0])
            r = b.pattern_renderer(_num(a[1]))
            segs = list(r.render(_v2(a[2]), _v2(a[3])))
            return [_norm(r.pattern_length), [_seg_j(s) for s in segs]]
        if fn == "pattern_render_full":
            b = _baseline(a[0])
            r = b.pattern_renderer(_num(a[1]))
            segs = list(r.render_full_pattern(_num(a[2])))
            return [_seg_j(s) for s in segs]
        if fn == "pattern_render_offset":
            b = _baseline(a[0])
            r = b.pattern_renderer(_num(a[1]))
            segs = list(r.render_offset_to_offset(_num(a[2]), _num(a[3]), _num(a[4])))
            return [_seg_j(s) for s in segs]
        if fn == "intersect_polygon":
            b = _baseline(a[0])
            poly = [_v2(p) for p in a[1]]
            return _collect_intersections(hatching.intersect_polygon(b, poly))
        if fn == "intersect_path":
            b = _baseline(a[0])
            path = _path_from_json(a[1])
            return _collect_intersections(hatching.intersect_path(b, path))
        if fn == "hatch_polygons":
            b = _baseline(a[0])
            polys = [[_v2(p) for p in poly] for poly in a[1]]
            max_i = int(a[2]) if len(a) > 2 and a[2] is not None else sys.maxsize
            term = _make_terminate(a[3]) if len(a) > 3 else None
            gen = hatching.hatch_polygons(b, polys, term, max_intersections=max_i)
            r = _collect_hatch_lines(gen)
            if len(a) <= 2:
                # old-style: just lines or error
                if "error" in r:
                    return {"error": r["error"]}
                return r["out"]
            return r
        if fn == "hatch_paths":
            b = _baseline(a[0])
            paths = [_path_from_json(p) for p in a[1]]
            max_i = int(a[2]) if len(a) > 2 and a[2] is not None else sys.maxsize
            term = _make_terminate(a[3]) if len(a) > 3 else None
            gen = hatching.hatch_paths(b, paths, term, max_intersections=max_i)
            r = _collect_hatch_lines(gen)
            if len(a) <= 2:
                if "error" in r:
                    return {"error": r["error"]}
                return r["out"]
            return r
        if fn == "hatch_pattern_lines":
            baselines = [_baseline(b) for b in a[0]]
            paths = [_path_from_json(p) for p in a[1]]
            max_i = int(a[2]) if len(a) > 2 and a[2] is not None else sys.maxsize
            term = _make_terminate(a[3]) if len(a) > 3 else None
            gen = hatching.hatch_pattern_lines(baselines, paths, term, max_intersections=max_i)
            return _collect_segments(gen)
        if fn == "pattern_baselines":
            # args: [pattern_lines, min_hatch_line_distance, jiggle_origin, handle]
            d = a[0]
            min_dist = _num(d.get("min_hatch_line_distance", hatching.MIN_HATCH_LINE_DISTANCE))
            jiggle = bool(d.get("jiggle_origin", False))
            handle = d.get("handle", None)
            hatch = Hatch.new() if handle is None else Hatch.new(handle=handle)
            from ezdxf.entities.pattern import Pattern as HatchPatternDefinition, PatternLine as DPatternLine
            pat = HatchPatternDefinition()
            pat.lines = []
            for pl in d.get("pattern_lines", []):
                line = DPatternLine()
                line.angle = _num(pl[0])
                line.base_point = _v2(pl[1])
                line.offset = _v2(pl[2])
                line.dash_length_items = list(_nums(pl[3]))
                pat.lines.append(line)
            hatch.pattern = pat
            out = []
            try:
                for bl in hatching.pattern_baselines(hatch, min_dist, jiggle_origin=jiggle):
                    out.append({
                        "origin": _v2j(bl.origin),
                        "direction": _v2j(bl.direction),
                        "offset": _v2j(bl.offset),
                        "normal_distance": _norm(bl.normal_distance),
                        "line_pattern": [_norm(x) for x in bl.line_pattern],
                    })
            except Exception as ex:  # noqa: BLE001
                return {"out": out, "error": type(ex).__name__}
            return {"out": out}
        if fn == "hatch_entity":
            d = a[0]
            max_i = int(d["max_intersections"]) if "max_intersections" in d and d["max_intersections"] is not None else sys.maxsize
            hatch = _build_hatch_for_entity(d)
            gen = hatching.hatch_entity(
                hatch,
                filter_text_boxes=bool(d.get("filter_text_boxes", True)),
                jiggle_origin=bool(d.get("jiggle_origin", True)),
                max_intersections=max_i,
            )
            out = []
            try:
                for s, e in gen:
                    out.append([_v3j(s), _v3j(e)])
            except Exception as ex:  # noqa: BLE001
                return {"out": out, "error": type(ex).__name__}
            return {"out": out}
        raise ValueError(f"unknown fn: {fn}")
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}

# ---- helpers for cases

def bl(origin=(0, 0), direction=(1, 0), offset=(0, 1), pattern=(), mind=hatching.MIN_HATCH_LINE_DISTANCE):
    return _baseline_json(origin, direction, offset, pattern, mind)


def poly_rect(x0, y0, x1, y1, closed=True, reverse=False):
    pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    if reverse:
        pts = list(reversed(pts))
    if closed:
        pts = pts + [pts[0]]
    return pts


def poly_triangle(cx=0, cy=0, r=1, reverse=False):
    pts = []
    for i in range(3):
        a = math.radians(90 + i * 120)
        pts.append([cx + r * math.cos(a), cy + r * math.sin(a)])
    if reverse:
        pts = list(reversed(pts))
    pts.append(pts[0])
    return pts


rng = random.Random(42)

# ---- hatch_baseline (40+)
for origin, direction, offset, pattern, mind in [
    ((0, 0), (1, 0), (0, 1), (), 1e-4),
    ((1, 2), (2, 0), (2, 2), (), 1e-4),
    ((1, 2), (2, 0), (2, -2), (), 1e-4),
    ((0, 0), (0, 1), (1, 0), (), 1e-4),
    ((0, 0), (1, 1), (-1, 1), (), 1e-4),
    ((0, 0), (3, 4), (-1, 2), (), 1e-4),
    ((0, 0), (1, 0), (0, 2), [1.0, -1.0], 1e-4),
    ((5, 5), (1, 0), (0.5, 0.5), [0.5, -0.25, 0.0], 1e-4),
    ((0, 0), (1, 0), (1, 0), (), 1e-4),  # parallel-ish offset (normal_distance 0?) maybe error
    ((0, 0), (0, 0), (1, 0), (), 1e-4),  # no direction
    ((0, 0), (1, 0), (0, 0), (), 1e-4),  # zero normal distance
    ((0, 0), (1, 0), (0, 1e-5), (), 1e-4),  # just below min
    ((0, 0), (1, 0), (0, 1e-4), (), 1e-4),  # exactly min
    ((0, 0), (1, 0), (0, 0.0001000001), (), 1e-4),  # just above min
    ((0, 0), (1, 0), (0, -1), (), 1e-4),  # negative offset
    ((0, 0), (-1, 0), (0, 1), (), 1e-4),
    ((0, 0), (1, 0), (0, 1), [0.0], 1e-4),
    ((0, 0), (1, 0), (0, 1), [2.0], 1e-4),
    ((0, 0), (1, 0), (0, 1), [1.0, -0.5, 0.0, 0.25], 1e-4),
    ((10, -3), (0.6, 0.8), (0.2, -0.4), [0.3, -0.1], 1e-4),
    ((0, 0), (1e-9, 0), (0, 1), (), 1e-4),  # tiny direction
    ((0, 0), (1, 0), (0, 1e9), (), 1e-4),
    ((1e6, 1e6), (1, 0), (0, 1), (), 1e-4),
    ((1e9, 0), (1, 0), (0, 10), (), 1e-4),
    ((0, 0), (1, 0), (0, "nan"), (), 1e-4),
    ((0, 0), (1, 0), (0, "inf"), (), 1e-4),
    ((0, 0), (1, 0), (0, "-inf"), (), 1e-4),
    ((0, 0), ("nan", 0), (0, 1), (), 1e-4),
    (("inf", 0), (1, 0), (0, 1), (), 1e-4),
    ((0, 0), (1, 0), ("nan", 1), (), 1e-4),
]:
    case("hatch_baseline", bl(origin, direction, offset, pattern, mind))

# random baselines
for _ in range(15):
    ang = rng.uniform(-math.pi, math.pi)
    d = [math.cos(ang) * rng.uniform(0.1, 10), math.sin(ang) * rng.uniform(0.1, 10)]
    off_ang = ang + rng.uniform(-1.2, 1.2)
    off = [math.cos(off_ang) * rng.uniform(0.2, 5), math.sin(off_ang) * rng.uniform(0.2, 5)]
    case("hatch_baseline", bl([rng.uniform(-10, 10), rng.uniform(-10, 10)], d, off, [0.5, -0.25], 1e-4))

# ---- signed_distance (40+)
base_bls = [
    bl((0, 0), (1, 0), (0, 1)),
    bl((0, 0), (0, 1), (-1, 0)),
    bl((1, 1), (1, 0), (0, 2)),
    bl((0, 0), (1, 1), (-1, 1)),
    bl((2, 3), (-1, 2), (0.5, 0.2)),
]
pts = [
    [0, 0], [1, 0], [0, 1], [0, -1], [5, 5], [-3, 2], [1e6, 0], [0, 1e9], [1e9, 1e9],
    [0.1, 0.2], [-0.5, -0.5], [2, 3], ["nan", 0], [0, "inf"], ["-inf", 1],
]
for b in base_bls:
    for p in pts[:6]:
        case("signed_distance", b, p)
# specials / nan/inf
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), ["nan", 0])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [0, "nan"])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), ["inf", 0])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [0, "-inf"])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [1e6, 1e6])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [1e9, -1e9])
case("signed_distance", bl((1e6, 0), (1, 0), (0, 1)), [1e6, 1])
case("signed_distance", bl((0, 0), (1, 0), (0, -1)), [0, 1])
case("signed_distance", bl((0, 0), (-1, 0), (0, 1)), [0, 1])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [0, 0.0001])
case("signed_distance", bl((0, 0), (1, 0), (0, 1)), [0, -0.0001])
for _ in range(10):
    case("signed_distance", bl((rng.uniform(-5,5), rng.uniform(-5,5)), (1, rng.uniform(-1,1)), (rng.uniform(-1,1), rng.uniform(0.2,2))), [rng.uniform(-10,10), rng.uniform(-10,10)])

# ---- hatch_line_distances (40+)
for dists, nd in [
    ([0.0, 1.0], 1.0),
    ([0.0, 2.0], 1.0),
    ([0.1, 0.9], 1.0),
    ([-1.0, 1.0], 1.0),
    ([-2.5, 2.5], 0.5),
    ([0.0, 0.0], 1.0),
    ([1.0, 1.0], 1.0),
    ([-1.0, -0.1], 1.0),
    ([0.0, 10.0], 2.0),
    ([0.0, 10.0], -2.0),
    ([5.0, -5.0], 2.0),
    ([0.3, 0.7], 0.2),
    ([1e6, 1e6 + 5], 1.0),
    ([-1e6, -1e6 + 3], 1.0),
    ([0.0, 3.0], 0.5),
    ([0.0001, 0.0003], 0.0001),
    ([1.0, 2.0], 0.3),
    ([-0.5, 0.5], 0.25),
    ([2.0, 5.0], 1.5),
    ([0.0, 1.0], 0.1),
    ([0.0, 1.0], 3.0),
    ([7.0, 9.0], 2.0),
    ([-10.0, -8.0], 2.0),
    ([0.0, 100.0], 10.0),
    ([1e9, 1e9 + 10], 5.0),
    ([0.0, 0.0004], 0.0001),
    ([0.0, 0.00009], 0.0001),
    ([5.0, 5.5], 1.0),
    ([5.0, 5.0], 1.0),
    ([0.0, -1.0], 1.0),
    ([ -3.0, -1.0], -1.0),
    (["nan", 1.0], 1.0),
    ([0.0, "inf"], 1.0),
    ([0.0, "-inf"], 1.0),
    ([0.0, 1.0], "nan"),
    ([0.0, 1.0], "inf"),
    ([0.0, 1.0], "-inf"),
]:
    case("hatch_line_distances", dists, nd)
for _ in range(10):
    a = rng.uniform(-10, 10)
    b = a + rng.uniform(0, 5)
    nd = rng.choice([0.2, 0.5, 1.0, 2.0, -1.0])
    case("hatch_line_distances", [a, b], nd)

# ---- intersect_line (40+)
hb = bl((0, 0), (1, 0), (0, 1))
for dist, a, b, da, db in [
    (0, [3, 0], [10, 0], 0, 0),
    (0, [0, 0], [0, 10], 0, 10),
    (10, [0, 0], [0, 10], 0, 10),
    (-2, [4, -3], [4, 7], None, None),
    (0, [4, -3], [4, 7], None, None),
    (6, [4, -3], [4, 7], None, None),
    (20, [4, -3], [4, 7], None, None),
    (0, [-1, 0], [1, 0], 0, 0),  # collinear on baseline
    (1, [0, 1], [2, 1], 1, 1),    # collinear on line
    (0.5, [0, 0], [0, 1], 0, 1),  # regular
    (0.5, [0, 1], [0, 0], 1, 0),  # reversed
    (0, [0, 0], [1, 1], 0, 1),    # start
    (1, [0, 0], [1, 1], 0, 1),    # end
    (0, [0, 0], [1, -1], 0, -1),  # start
    (-1, [0, 0], [1, -1], 0, -1), # end
    (2, [0, 0], [1, 1], 0, 1),    # no
    (-1, [0, 0], [1, 1], 0, 1),   # no
    (0, [1e6, 0], [1e6, 10], None, None),
    (5, [1e6, 0], [1e6, 10], None, None),
    (0, [0, "nan"], [1, 1], None, None),
    (0, [0, "inf"], [1, 1], None, None),
    (0, [0, "-inf"], [1, 1], None, None),
    ("nan", [0, 0], [1, 1], 0, 1),
    ("inf", [0, 0], [1, 1], 0, 1),
    ("-inf", [0, 0], [1, 1], 0, 1),
]:
    case("intersect_line", hb, dist, a, b, da, db)

# slanted baseline
hb2 = bl((1, 1), (1, 2), (-1, 1))
case("intersect_line", hb2, 1.5, [-3, 2], [4, 7.5], None, None)
case("intersect_line", hb2, 0.0, [-3, 2], [4, 7.5], None, None)
case("intersect_line", hb2, -1.0, [-3, 2], [4, 7.5], None, None)

# negative offset baseline
hb3 = bl((0, 0), (1, 0), (0, -1))
for dist, a, b in [(0, [0,0],[1,0]), (-1, [0,0],[0,-2]), (1, [0,0],[0,2]), (-0.5, [0,0],[0,-1])]:
    case("intersect_line", hb3, dist, a, b, None, None)

# random cases
for _ in range(12):
    y = rng.uniform(-2, 2)
    d = rng.uniform(-2, 2)
    case("intersect_line", hb, d, [rng.uniform(-5,5), y-1], [rng.uniform(-5,5), y+1], None, None)

# ---- intersect_cubic_bezier_curve (40+)
CUBICS = [
    [[0, -2, 0], [2, 6, 0], [4, -6, 0], [6, 2, 0]],
    [[0, 0, 0], [1, 2, 0], [2, -2, 0], [3, 0, 0]],
    [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
    [[0, 0, 0], [1, 1, 0], [2, 1, 0], [3, 0, 0]],
    [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]],  # line-like
    [[1, 1, 0], [1, 1, 0], [1, 1, 0], [1, 1, 0]],  # degenerate point
    [[0, 0, 0], [3, 0, 0], [0, 3, 0], [3, 3, 0]],
    [[-1, -1, 0], [2, 5, 0], [5, -2, 0], [2, 2, 0]],
]
hb0 = bl((0, 0), (1, 0), (0, 1))
for cp in CUBICS:
    for dist in (0, 0.5, 1, -1, 2, 30):
        case("intersect_cubic_bezier_curve", hb0, dist, cp)
# slanted baseline
hb_sl = bl((0, 0), (1, 1), (-1, 1))
case("intersect_cubic_bezier_curve", hb_sl, 0.0, CUBICS[0])
case("intersect_cubic_bezier_curve", hb_sl, 1.0, CUBICS[1])
# nan/inf
case("intersect_cubic_bezier_curve", hb0, "nan", CUBICS[0])
case("intersect_cubic_bezier_curve", hb0, "inf", CUBICS[0])
case("intersect_cubic_bezier_curve", hb0, 0, [["nan", 0, 0], [1, 1, 0], [2, -1, 0], [3, 0, 0]])
case("intersect_cubic_bezier_curve", hb0, 0, [["inf", 0, 0], [1, 1, 0], [2, -1, 0], [3, 0, 0]])
case("intersect_cubic_bezier_curve", hb0, 0, [["-inf", 0, 0], [1, 1, 0], [2, -1, 0], [3, 0, 0]])
# random
for _ in range(10):
    cp = [[rng.uniform(-3, 3), rng.uniform(-3, 3), 0.0] for _ in range(4)]
    case("intersect_cubic_bezier_curve", hb0, rng.uniform(-1, 2), cp)

# ---- pattern_render (40+)
def pr_case(origin, direction, offset, pattern, dist, start, end):
    case("pattern_render", bl(origin, direction, offset, pattern), dist, start, end)

# basic
pr_case((0,0),(1,0),(0,1), [1.0, -1.0], 0, [0,0], [5,0])
pr_case((0,0),(1,0),(0,1), [2.0, -1.0], 0, [0,0], [6,0])
pr_case((0,0),(1,0),(0,1), [1.0], 0, [0,0], [3,0])  # no gaps
pr_case((0,0),(1,0),(0,1), [0.0], 0, [0,0], [1,0])  # dot only
pr_case((0,0),(1,0),(0,1), [1.0, 0.0, -1.0], 0, [0,0], [4,0])
pr_case((0,0),(1,0),(0,1), [0.5, -0.25, 0.0, 0.25], 0, [0,0], [3,0])
pr_case((0,0),(1,0),(0,1), [], 0, [0,0], [3,0])  # empty pattern -> solid line
pr_case((0,0),(1,0),(0,1), [1.0, -1.0], 0, [0,0], [0,0])  # start==end
pr_case((0,0),(1,0),(0,1), [1.0, -1.0], 0, [5,0], [0,0])  # reversed
pr_case((0,0),(1,0),(0,1), [1.0, -1.0], 1.0, [0,1], [5,1])  # different distance
pr_case((1,2),(1,0),(0,1), [1.0, -0.5], 0, [1,2], [6,2])
pr_case((0,0),(1,0),(0,1), [0.0, 0.0], 0, [0,0], [1,0])  # multiple dots
pr_case((0,0),(1,0),(0,1), [-1.0, 1.0], 0, [0,0], [4,0])  # starts with gap
pr_case((0,0),(1,0),(0,1), [2.0, -2.0], 0, [1,0], [7,0])  # offset start
pr_case((0,0),(1,0),(0,1), [2.0, -2.0], 0, [0.5,0], [1.5,0])  # within one dash
pr_case((0,0),(1,0),(0,1), [2.0, -2.0], 0, [0.5,0], [2.5,0])  # crosses border
pr_case((0,0),(1,0),(0,1), [1.0, -1.0], 0, [0.25,0], [0.75,0])
pr_case((0,0),(1,0),(0,2), [1.0, -1.0], 2.0, [0,2], [4,2])
pr_case((0,0),(0,1), (-1,0), [1.0, -1.0], 0, [0,0], [0,4])
pr_case((0,0),(1,0),(0,1), [0.3, -0.1], 0, [0,0], [2,0])
# negative/slanted
pr_case((0,0),(1,0),(0,-1), [1.0, -1.0], -1.0, [0,1], [4,1])
pr_case((0,0),(1,1),(-1,1), [1.0, -1.0], 0, [0,0], [3,3])
# nan in pattern
pr_case((0,0),(1,0),(0,1), ["nan", -1.0], 0, [0,0], [2,0])
pr_case((0,0),(1,0),(0,1), [1.0, "nan"], 0, [0,0], [2,0])
# large coords
pr_case((1e6,0),(1,0),(0,1), [1.0, -1.0], 0, [1e6,0], [1e6+5,0])
pr_case((1e9,0),(1,0),(0,10), [5.0, -5.0], 0, [1e9,0], [1e9+20,0])
# more random
for _ in range(15):
    pat = [round(rng.uniform(0.1,2.0),3), round(-rng.uniform(0.1,2.0),3)]
    s = rng.uniform(0,3)
    e = s + rng.uniform(0.5,6)
    pr_case((0,0),(1,0),(0,1), pat, 0, [s,0], [e,0])

# ---- pattern_render_full (40+)
def prf_case(origin, direction, offset, pattern, dist, index):
    case("pattern_render_full", bl(origin, direction, offset, pattern), dist, index)

for pat in [
    [1.0, -1.0],
    [2.0, -1.0],
    [0.5, -0.25, 0.0, 0.25],
    [0.0],
    [1.0],
    [-1.0, 1.0],
    [1.0, 0.0, -1.0],
    [3.0, -2.0, 1.0],
]:
    for idx in (0, 1, -1, 2):
        prf_case((0,0),(1,0),(0,1), pat, 0, idx)
# distance / origin variations
prf_case((1,2),(1,0),(0,1), [1.0,-1.0], 0, 0)
prf_case((1,2),(1,0),(0,1), [1.0,-1.0], 1.0, 0)
prf_case((0,0),(0,1),(-1,0), [1.0,-1.0], 0, 0)
prf_case((0,0),(1,0),(0,-1), [1.0,-1.0], -1.0, 0)
prf_case((0,0),(1,1),(-1,1), [0.5,-0.5], 0, 0)
prf_case((0,0),(1,0),(0,1), ["nan", -1.0], 0, 0)
prf_case((0,0),(1,0),(0,1), [1.0, "inf"], 0, 0)
prf_case((1e6,0),(1,0),(0,1), [1.0,-1.0], 0, 0)
prf_case((1e9,0),(1,0),(0,10), [5.0,-5.0], 0, 1)
# random
for _ in range(10):
    pat = [round(rng.uniform(0.1,2.0),3), round(-rng.uniform(0.1,2.0),3), 0.0]
    prf_case((0,0),(1,0),(0,1), pat, 0, rng.choice([0,1,2,-1,-2]))

# ---- pattern_render_offset (40+)
def pro_case(origin, direction, offset, pattern, dist, index, s_off, e_off):
    case("pattern_render_offset", bl(origin, direction, offset, pattern), dist, index, s_off, e_off)

for pat in [[1.0,-1.0], [2.0,-1.0], [0.5,-0.25,0.0,0.25], [1.0], [0.0,1.0,-1.0]]:
    for s,e in [(0.0,2.0),(0.5,1.5),(0.0,0.5),(1.0,2.0),(0.2,0.8)]:
        pro_case((0,0),(1,0),(0,1), pat, 0, 0, s, e)
# edge cases
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 0, 0, 0.0, 0.0)
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 0, 1, 0.0, 2.0)
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 0, -1, 0.0, 2.0)
pro_case((0,0),(1,0),(0,1), [0.0], 0, 0, 0.0, 1.0)
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 1.0, 0, 0.0, 2.0)
pro_case((0,0),(0,1),(-1,0), [1.0,-1.0], 0, 0, 0.0, 2.0)
pro_case((1,2),(1,0),(0,1), [1.0,-0.5], 0, 0, 0.0, 1.5)
pro_case((0,0),(1,0),(0,1), ["nan",-1.0], 0, 0, 0.0, 2.0)
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 0, 0, "nan", 2.0)
pro_case((0,0),(1,0),(0,1), [1.0,-1.0], 0, 0, 0.0, "inf")
# random
for _ in range(10):
    pat = [round(rng.uniform(0.2,1.5),3), round(-rng.uniform(0.2,1.5),3)]
    s = rng.uniform(0,1.0)
    e = s + rng.uniform(0.1,2.0)
    pro_case((0,0),(1,0),(0,1), pat, 0, rng.choice([0,1,-1]), s, e)

# ---- intersect_polygon (40+)
hb1 = bl((0,0),(1,0),(0,1))
square = [[0,0],[2,0],[2,2],[0,2],[0,0]]
square_open = [[0,0],[2,0],[2,2],[0,2]]
square_rev = list(reversed(square))
tri = [[0,0],[2,0],[1,2],[0,0]]
tri_rev = list(reversed(tri))

case("intersect_polygon", hb1, square)
case("intersect_polygon", hb1, square_open)
case("intersect_polygon", hb1, square_rev)
case("intersect_polygon", hb1, tri)
case("intersect_polygon", hb1, tri_rev)
case("intersect_polygon", hb1, [[0,0],[1,0]])  # fewer than 3
case("intersect_polygon", hb1, [[0,0],[1,0],[0,0]])  # fewer than 3 after close
case("intersect_polygon", hb1, [])  # empty
case("intersect_polygon", hb1, [[0,0]])  # 1 point
# collinear edge on hatch line
case("intersect_polygon", hb1, [[0,0],[2,0],[2,2],[0,2],[0,0]])  # bottom edge on y=0 line
case("intersect_polygon", bl((0,0),(1,0),(0,1)), [[0,1],[2,1],[2,2],[0,2],[0,1]])  # edge on y=1
# hatch line through corners
case("intersect_polygon", hb1, [[0,0],[1,1],[2,0],[0,0]])
case("intersect_polygon", hb1, [[0,1],[1,0],[2,1],[1,2],[0,1]])  # diamond, corners on integer lines
# concave
concave = [[0,0],[4,0],[4,4],[2,2],[0,4],[0,0]]
case("intersect_polygon", hb1, concave)
case("intersect_polygon", hb1, list(reversed(concave)))
# slanted baseline
hb_sl = bl((0,0),(1,1),(-1,1))
case("intersect_polygon", hb_sl, square)
case("intersect_polygon", hb_sl, tri)
# negative offset
hb_neg = bl((0,0),(1,0),(0,-1))
case("intersect_polygon", hb_neg, square)
case("intersect_polygon", hb_neg, square_rev)
# large coords
case("intersect_polygon", bl((0,0),(1,0),(0,1000)), [[0,0],[1e6,0],[1e6,1e6],[0,1e6],[0,0]])
case("intersect_polygon", bl((0,0),(1,0),(0,1000000)), [[0,0],[1e9,0],[1e9,1e9],[0,1e9],[0,0]])
# nan/inf
case("intersect_polygon", hb1, [[0,0],[2,0],["nan",2],[0,0]])
case("intersect_polygon", hb1, [[0,0],[2,0],["inf",2],[0,0]])
case("intersect_polygon", hb1, [[0,0],[2,0],["-inf",2],[0,0]])
case("intersect_polygon", bl((0,0),(1,0),(0,"nan")), square)
# self-touching / collinear-ish
case("intersect_polygon", hb1, [[0,0],[2,0],[2,1],[1,1],[1,2],[0,2],[0,0]])  # step
case("intersect_polygon", hb1, [[0,0],[1,0],[2,0],[2,1],[0,1],[0,0]])  # collinear edges on boundary
# more
case("intersect_polygon", bl((0.5,0.5),(1,0),(0,1)), square)
case("intersect_polygon", bl((0,0),(0,1),(1,0)), square)
case("intersect_polygon", bl((0,0),(1,0),(0,0.5)), poly_rect(0,0,3,3))
case("intersect_polygon", bl((0,0),(1,0),(0,0.3)), poly_triangle())
case("intersect_polygon", bl((0,0),(1,0),(0,0.7)), list(reversed(poly_triangle())))
# random
for _ in range(10):
    cx, cy = rng.uniform(-5,5), rng.uniform(-5,5)
    r = rng.uniform(1,4)
    n = rng.choice([3,4,5,6])
    pts = []
    for i in range(n):
        ang = 2*math.pi*i/n + rng.uniform(-0.2,0.2)
        pts.append([cx + r*math.cos(ang), cy + r*math.sin(ang)])
    pts.append(pts[0])
    case("intersect_polygon", bl((0,0),(1,0),(0,rng.uniform(0.2,1.5))), pts)

# ---- intersect_path (40+)
# simple line square path
sq_path = _path_json([0,0,0], [["line",[2,0,0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])
sq_path_open = _path_json([0,0,0], [["line",[2,0,0]],["line",[2,2,0]],["line",[0,2,0]]])  # not closed
case("intersect_path", hb1, sq_path)
case("intersect_path", hb1, sq_path_open)
case("intersect_path", bl((0,0),(1,0),(0,0.5)), sq_path)
case("intersect_path", bl((0,0),(1,1),(-1,1)), sq_path)
case("intersect_path", hb_neg, sq_path)

# quadratic curve (c3)
quad = _path_json([0,0,0], [["c3",[2,0,0],[1,2,0]], ["line",[0,0,0]]])
case("intersect_path", hb1, quad)
case("intersect_path", bl((0,0),(1,0),(0,0.5)), quad)
case("intersect_path", bl((0,0),(1,0),(0,1.0)), quad)

# cubic curve (c4)
cubic = _path_json([0,0,0], [["c4",[3,0,0],[1,2,0],[2,-2,0]], ["line",[0,0,0]]])
case("intersect_path", hb1, cubic)
case("intersect_path", bl((0,0),(1,0),(0,0.5)), cubic)
case("intersect_path", bl((0,0),(1,0),(0,-0.5)), cubic)

# mixed path
mixed = _path_json([0,0,0], [["line",[3,0,0]],["c4",[3,2,0],[4,0.5,0],[4,1.5,0]],["line",[0,2,0]],["c3",[0,0,0],[ -1,1,0]]])
case("intersect_path", bl((0,0),(1,0),(0,0.5)), mixed)
case("intersect_path", bl((0,0),(1,0),(0,1.5)), mixed)
case("intersect_path", bl((0,0),(0,1),(1,0)), mixed)

# several sub-paths (move)
two_sub = _path_json([0,0,0], [["line",[1,0,0]],["line",[1,1,0]],["line",[0,1,0]],["line",[0,0,0]],["move",[2,0,0]],["line",[3,0,0]],["line",[3,1,0]],["line",[2,1,0]],["line",[2,0,0]]])
case("intersect_path", bl((0,0),(1,0),(0,0.5)), two_sub)
case("intersect_path", bl((0,0),(1,0),(0,0.2)), two_sub)

# empty
case("intersect_path", hb1, _path_json([0,0,0], []))

# collinear-ish line on hatch line
case("intersect_path", hb1, _path_json([0,0,0], [["line",[2,0,0]],["line",[2,1,0]],["line",[0,1,0]],["line",[0,0,0]]]))

# nan/inf in path points
case("intersect_path", hb1, _path_json([0,0,0], [["line",["nan",0,0]],["line",[1,1,0]],["line",[0,0,0]]]))
case("intersect_path", hb1, _path_json([0,0,0], [["line",["inf",0,0]],["line",[1,1,0]],["line",[0,0,0]]]))
case("intersect_path", hb1, _path_json([0,0,0], [["line",["-inf",0,0]],["line",[1,1,0]],["line",[0,0,0]]]))
case("intersect_path", hb1, _path_json([0,0,0], [["c4",[2,0,0],[1,"nan",0],[2,1,0]],["line",[0,0,0]]]))
case("intersect_path", bl((0,0),(1,0),(0,"nan")), sq_path)

# large coords
case("intersect_path", bl((0,0),(1,0),(0,1000)), _path_json([0,0,0], [["line",[1e6,0,0]],["line",[1e6,1e6,0]],["line",[0,1e6,0]],["line",[0,0,0]]]))
case("intersect_path", bl((0,0),(1,0),(0,1000000)), _path_json([0,0,0], [["line",[1e9,0,0]],["line",[1e9,2e9,0]],["line",[0,2e9,0]],["line",[0,0,0]]]))

# curve through corners / touching
case("intersect_path", bl((0,0),(1,0),(0,0)), _path_json([0,-1,0], [["c4",[2,-1,0],[0.5,1,0],[1.5,1,0]],["line",[2,-1,0]],["line",[0,-1,0]]]))

# random paths
for _ in range(15):
    r = rng.uniform(1, 3)
    cmds = []
    # make a simple closed cubic-ish shape
    cmds.append(["c4", [r,0,0], [0.2*r, r,0], [0.8*r, r,0]])
    cmds.append(["c4", [0,0,0], [0.8*r, -r,0], [0.2*r, -r,0]])
    case("intersect_path", bl((0,0),(1,0),(0,rng.uniform(-0.5,0.5))), _path_json([0,0,0], cmds))

# ---- hatch_polygons (40+)
b10 = bl((0,0),(1,0),(0,1))
square2 = [[0,0],[2,0],[2,2],[0,2],[0,0]]
hole = [[0.5,0.5],[1.5,0.5],[1.5,1.5],[0.5,1.5],[0.5,0.5]]
# no polygons
case("hatch_polygons", b10, [])
# one polygon
case("hatch_polygons", b10, [square2])
case("hatch_polygons", b10, [square2[:-1]])  # open
case("hatch_polygons", b10, [list(reversed(square2))])  # cw
# many polygons / holes / overlapping
case("hatch_polygons", b10, [square2, hole])  # hole
case("hatch_polygons", b10, [square2, list(reversed(hole))])  # hole reversed
case("hatch_polygons", b10, [[[0,0],[1,0],[1,1],[0,1],[0,0]], [[2,0],[3,0],[3,1],[2,1],[2,0]]])  # disjoint
case("hatch_polygons", b10, [[[0,0],[2,0],[2,2],[0,2],[0,0]], [[1,0],[3,0],[3,2],[1,2],[1,0]]])  # overlapping
# fewer than 3
case("hatch_polygons", b10, [[[0,0],[1,1]]])
case("hatch_polygons", b10, [[[0,0],[1,1],[0,0]]])
# collinear edge on hatch line
case("hatch_polygons", b10, [[[0,0],[2,0],[2,1],[0,1],[0,0]]])
# corners on hatch lines
case("hatch_polygons", b10, [[[0,0],[1,1],[2,0],[1,-1],[0,0]]])
# negative / slanted offsets
case("hatch_polygons", bl((0,0),(1,0),(0,-1)), [square2])
case("hatch_polygons", bl((0,0),(1,1),(-1,1)), [square2])
case("hatch_polygons", bl((0,0),(1,0),(0,0.5)), [square2])
# limits
# "A square with 10 lines has 20 intersections, so 20 passes and 19 fails; 0 and -1 fail at the first one."
# baseline direction (1,0), offset (0,1) => normal_distance -1? Wait need to be careful.
# Use a baseline that gives 10 horizontal hatch lines across a 10-high square.
sq10 = [[0,0],[10,0],[10,10],[0,10],[0,0]]
b_v1 = bl((0,0),(1,0),(0,1))  # horizontal lines, spacing 1
# intersections for sq10: 10 lines * 2 intersections = 20
case("hatch_polygons", b_v1, [sq10], 20)
case("hatch_polygons", b_v1, [sq10], 19)
case("hatch_polygons", b_v1, [sq10], 0)
case("hatch_polygons", b_v1, [sq10], -1)
case("hatch_polygons", b_v1, [sq10], 1)
case("hatch_polygons", b_v1, [sq10], 21)
# dense hatch with limit (do not compute without limit!)
b_dense = bl((0,0),(1,0),(0,0.001))  # 1e4 lines over height 10 => 20000 intersections
case("hatch_polygons", b_dense, [sq10], 100)
case("hatch_polygons", b_dense, [sq10], 0)
case("hatch_polygons", b_dense, [sq10], 1)
# terminate
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 0)
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 1)
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 2)
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 3)
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 4)
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [sq10], sys.maxsize, 10)
# nan/inf
case("hatch_polygons", b10, [[[0,0],[2,0],["nan",2],[0,2],[0,0]]])
case("hatch_polygons", b10, [[[0,0],[2,0],["inf",2],[0,2],[0,0]]])
case("hatch_polygons", b10, [[[0,0],[2,0],["-inf",2],[0,2],[0,0]]])
case("hatch_polygons", bl((0,0),(1,0),(0,"nan")), [square2])
# large coords
case("hatch_polygons", bl((0,0),(1,0),(0,1000)), [[[0,0],[1e6,0],[1e6,2000],[0,2000],[0,0]]])
case("hatch_polygons", bl((0,0),(1,0),(0,500000)), [[[0,0],[1e9,0],[1e9,1e9],[0,1e9],[0,0]]])
# random
for _ in range(8):
    cx, cy = rng.uniform(-2,2), rng.uniform(-2,2)
    r = rng.uniform(1.5,3.0)
    pts = [[cx+r*math.cos(2*math.pi*i/5), cy+r*math.sin(2*math.pi*i/5)] for i in range(5)]
    pts.append(pts[0])
    case("hatch_polygons", bl((0,0),(1,0),(0,0.7)), [pts])

# ---- hatch_paths (40+)
b10 = bl((0,0),(1,0),(0,1))
sq_path2 = _path_json([0,0,0], [["line",[2,0,0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])
sq10_path = _path_json([0,0,0], [["line",[10,0,0]],["line",[10,10,0]],["line",[0,10,0]],["line",[0,0,0]]])
hole_path = _path_json([0.5,0.5,0], [["line",[1.5,0.5,0]],["line",[1.5,1.5,0]],["line",[0.5,1.5,0]],["line",[0.5,0.5,0]]])

case("hatch_paths", b10, [])
case("hatch_paths", b10, [sq_path2])
case("hatch_paths", b10, [sq_path2, hole_path])
case("hatch_paths", b10, [sq10_path], 20)
case("hatch_paths", b10, [sq10_path], 19)
case("hatch_paths", b10, [sq10_path], 0)
case("hatch_paths", b10, [sq10_path], -1)
case("hatch_paths", b10, [sq10_path], 1)
case("hatch_paths", b10, [sq10_path], 21)
# dense
b_dense = bl((0,0),(1,0),(0,0.001))
case("hatch_paths", b_dense, [sq10_path], 100)
case("hatch_paths", b_dense, [sq10_path], 0)
# terminate
case("hatch_paths", b10, [sq10_path], sys.maxsize, 0)
case("hatch_paths", b10, [sq10_path], sys.maxsize, 1)
case("hatch_paths", b10, [sq10_path], sys.maxsize, 2)
case("hatch_paths", b10, [sq10_path], sys.maxsize, 3)
case("hatch_paths", b10, [sq10_path], sys.maxsize, 4)
case("hatch_paths", b10, [sq10_path], sys.maxsize, 10)
# quadratic
quad = _path_json([0,0,0], [["c3",[2,0,0],[1,2,0]], ["line",[0,0,0]]])
case("hatch_paths", b10, [quad])
case("hatch_paths", bl((0,0),(1,0),(0,0.5)), [quad])
# cubic
cubic = _path_json([0,0,0], [["c4",[3,0,0],[1,2,0],[2,-2,0]], ["line",[0,0,0]]])
case("hatch_paths", bl((0,0),(1,0),(0,0.2)), [cubic])
case("hatch_paths", bl((0,0),(1,0),(0,-0.2)), [cubic])
# mixed / several sub-paths
mixed = _path_json([0,0,0], [["line",[3,0,0]],["c4",[3,2,0],[4,0.5,0],[4,1.5,0]],["line",[0,2,0]],["c3",[0,0,0],[ -1,1,0]]])
case("hatch_paths", bl((0,0),(1,0),(0,0.5)), [mixed])
two_sub = _path_json([0,0,0], [["line",[1,0,0]],["line",[1,1,0]],["line",[0,1,0]],["line",[0,0,0]],["move",[2,0,0]],["line",[3,0,0]],["line",[3,1,0]],["line",[2,1,0]],["line",[2,0,0]]])
case("hatch_paths", bl((0,0),(1,0),(0,0.5)), [two_sub])
# open path
case("hatch_paths", b10, [_path_json([0,0,0], [["line",[2,0,0]],["line",[2,2,0]],["line",[0,2,0]]])])
# nan/inf
case("hatch_paths", b10, [_path_json([0,0,0], [["line",["nan",0,0]],["line",[1,1,0]],["line",[0,0,0]]])])
case("hatch_paths", b10, [_path_json([0,0,0], [["line",["inf",0,0]],["line",[1,1,0]],["line",[0,0,0]]])])
case("hatch_paths", b10, [_path_json([0,0,0], [["line",[2,"-inf",0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])])
# slanted / negative
case("hatch_paths", bl((0,0),(1,1),(-1,1)), [sq_path2])
case("hatch_paths", bl((0,0),(1,0),(0,-1)), [sq_path2])
# large coords
case("hatch_paths", bl((0,0),(1,0),(0,1000)), [_path_json([0,0,0], [["line",[1e6,0,0]],["line",[1e6,2000,0]],["line",[0,2000,0]],["line",[0,0,0]]])])
case("hatch_paths", bl((0,0),(1,0),(0,500000)), [_path_json([0,0,0], [["line",[1e9,0,0]],["line",[1e9,1e9,0]],["line",[0,1e9,0]],["line",[0,0,0]]])])
# overlapping
case("hatch_paths", b10, [sq_path2, _path_json([1,0,0], [["line",[3,0,0]],["line",[3,2,0]],["line",[1,2,0]],["line",[1,0,0]]])])
# random
for _ in range(8):
    r = rng.uniform(1.5, 3.0)
    p = _path_json([0,-r,0], [["c4",[r,0,0],[0,-r,0],[r,-r,0]],["c4",[0,r,0],[r,r,0],[r,0,0]],["c4",[-r,0,0],[0,r,0],[-r,r,0]],["c4",[0,-r,0],[-r,-r,0],[-r,0,0]]])
    case("hatch_paths", bl((0,0),(1,0),(0,0.5)), [p])

# ---- hatch_pattern_lines (40+)
sq_path2 = _path_json([0,0,0], [["line",[2,0,0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])
sq10_path = _path_json([0,0,0], [["line",[10,0,0]],["line",[10,10,0]],["line",[0,10,0]],["line",[0,0,0]]])
b1 = bl((0,0),(1,0),(0,1), [1.0, -1.0])
b2 = bl((0,0),(0,1),(1,0), [1.0, -1.0])

case("hatch_pattern_lines", [b1], [sq_path2])
case("hatch_pattern_lines", [b2], [sq_path2])
case("hatch_pattern_lines", [b1, b2], [sq_path2])
case("hatch_pattern_lines", [], [sq_path2])
case("hatch_pattern_lines", [b1], [])
case("hatch_pattern_lines", [b1], [sq_path2], 20)
case("hatch_pattern_lines", [b1], [sq_path2], 19)
case("hatch_pattern_lines", [b1], [sq_path2], 0)
case("hatch_pattern_lines", [b1], [sq_path2], -1)
case("hatch_pattern_lines", [b1], [sq_path2], 1)
# multiple baselines share limit
case("hatch_pattern_lines", [b1, b2], [sq_path2], 100)
case("hatch_pattern_lines", [b1, b2], [sq_path2], 5)
case("hatch_pattern_lines", [b1, b2], [sq_path2], 1)
case("hatch_pattern_lines", [b1, b2], [sq_path2], 0)
# first baseline produces lines before second fails (needs limit tight)
# each baseline on 2x2 square with spacing 1 gives 2 lines *2 intersections=4
case("hatch_pattern_lines", [b1, b2], [sq_path2], 4)  # exactly enough for first
case("hatch_pattern_lines", [b1, b2], [sq_path2], 3)  # first fails late
case("hatch_pattern_lines", [b1, b2], [sq_path2], 5)  # second fails
# terminate
case("hatch_pattern_lines", [b1], [sq10_path], sys.maxsize, 0)
case("hatch_pattern_lines", [b1], [sq10_path], sys.maxsize, 1)
case("hatch_pattern_lines", [b1], [sq10_path], sys.maxsize, 2)
case("hatch_pattern_lines", [b1], [sq10_path], sys.maxsize, 3)
case("hatch_pattern_lines", [b1], [sq10_path], sys.maxsize, 10)
# solid pattern (empty pattern -> solid line)
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,1), [])], [sq_path2])
# dot pattern
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,1), [0.0])], [sq_path2])
# gap pattern
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,1), [-1.0, 1.0])], [sq_path2])
# nan in pattern
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,1), ["nan", -1.0])], [sq_path2])
# dense with limit
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,0.001), [0.5,-0.5])], [sq10_path], 100)
# slanted
case("hatch_pattern_lines", [bl((0,0),(1,1),(-1,1), [1.0,-1.0])], [sq_path2])
# negative offset
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,-1), [1.0,-1.0])], [sq_path2])
# multiple patterns (3 baselines)
b3 = bl((0,0),(1,1),(-1,1), [0.5,-0.5])
case("hatch_pattern_lines", [b1,b2,b3], [sq_path2])
case("hatch_pattern_lines", [b1,b2,b3], [sq_path2], 10)
# large coords
case("hatch_pattern_lines", [bl((0,0),(1,0),(0,1000), [500.0,-500.0])], [_path_json([0,0,0], [["line",[1e6,0,0]],["line",[1e6,2000,0]],["line",[0,2000,0]],["line",[0,0,0]]])])
# nan/inf in path
case("hatch_pattern_lines", [b1], [_path_json([0,0,0], [["line",["nan",0,0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])])
# random
for _ in range(8):
    ang = rng.choice([0,45,90,30])
    spacing = rng.uniform(0.3,1.2)
    pat = [rng.uniform(0.2,1.0), -rng.uniform(0.2,1.0)]
    case("hatch_pattern_lines", [bl((0,0),(math.cos(math.radians(ang)),math.sin(math.radians(ang))),( -spacing*math.sin(math.radians(ang)), spacing*math.cos(math.radians(ang))), pat)], [sq_path2])

# ---- pattern_baselines (40+)
def pb_case(lines, min_dist=hatching.MIN_HATCH_LINE_DISTANCE, jiggle=False, handle="A1"):
    case("pattern_baselines", {"pattern_lines": lines, "min_hatch_line_distance": min_dist, "jiggle_origin": jiggle, "handle": handle})

def pb_nohandle(lines, min_dist=hatching.MIN_HATCH_LINE_DISTANCE, jiggle=False):
    case("pattern_baselines", {"pattern_lines": lines, "min_hatch_line_distance": min_dist, "jiggle_origin": jiggle, "handle": None})

# basic
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))])
pb_case([_pattern_line_json(45,(0,0),(0,1),(1,-1))])
pb_case([_pattern_line_json(90,(0,0),(1,0),(1,-1))])
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1)), _pattern_line_json(90,(0,0),(1,0),(1,-1))])
pb_case([])  # no lines
# jiggle on/off with handle
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True, handle="A1")
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True, handle="BEEF")
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True, handle="0")
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True, handle="12345678")
pb_nohandle([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True)  # no handle => "42"
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=False, handle=None)
# multiple lines with jiggle
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1)), _pattern_line_json(90,(0,0),(2,0),(0.5,-0.5))], jiggle=True, handle="ABC")
pb_case([_pattern_line_json(30,(1,2),(0.1,0.3),(0.2,-0.1,0.0))], jiggle=True, handle="7F")
# different offsets
pb_case([_pattern_line_json(0,(0,0),(0,0.5),(1,-1))], jiggle=True, handle="10")
pb_case([_pattern_line_json(0,(0,0),(0,2.0),(1,-1))], jiggle=True, handle="10")
pb_case([_pattern_line_json(0,(0,0),(1,1),(1,-1))], jiggle=True, handle="10")
pb_case([_pattern_line_json(0,(0,0),(-1,0.5),(1,-1))], jiggle=True, handle="10")
# no direction
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1),)], jiggle=False, handle="1")
case("pattern_baselines", {"pattern_lines": [[0,[0,0],[0,0],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})  # zero offset => dense
# min dist
pb_case([_pattern_line_json(0,(0,0),(0,1e-5),(1,-1))], min_dist=1e-4)
pb_case([_pattern_line_json(0,(0,0),(0,0.001),(1,-1))], min_dist=1e-4)
pb_case([_pattern_line_json(0,(0,0),(0,0.001),(1,-1))], min_dist=0.01)
# nan/inf values
case("pattern_baselines", {"pattern_lines": [["nan",[0,0],[0,1],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,["nan",0],[0,1],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,[0,"inf"],[0,1],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,[0,0],["nan",1],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,[0,0],[0,"inf"],[1,-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,[0,0],[0,1],["nan",-1]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
case("pattern_baselines", {"pattern_lines": [[0,[0,0],[0,1],[1,"-inf"]]], "min_hatch_line_distance": 1e-4, "jiggle_origin": False, "handle": "1"})
# large coords
pb_case([_pattern_line_json(0,(1e6,1e6),(0,1000),(100,-100))], jiggle=True, handle="AA")
pb_case([_pattern_line_json(0,(0,0),(0,1),(1,-1))], jiggle=True, handle="")  # empty handle?
# many lines
pb_case([_pattern_line_json(ang,(0,0),(0,1),(1,-1)) for ang in [0,30,60,90,120,150]], jiggle=True, handle="FACE")
pb_case([_pattern_line_json(0,(i*0.1,0),(0,1),(1,-1)) for i in range(5)], jiggle=False, handle="1")
# random
for i in range(10):
    h = format(rng.randint(0, 0xFFFF), "X")
    pb_case([_pattern_line_json(rng.uniform(0,180),(rng.uniform(-5,5),rng.uniform(-5,5)),(rng.uniform(-2,2),rng.uniform(0.2,2)),(rng.uniform(0.1,2), -rng.uniform(0.1,2)))], jiggle=rng.choice([True,False]), handle=h)

# ---- hatch_entity (40+)
def he_case(d):
    case("hatch_entity", d)

base_poly = [[0,0],[2,0],[2,2],[0,2]]
base_pattern = [_pattern_line_json(0,(0,0),(0,1),(0.5,-0.5))]

# basic
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":None,"solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":"BEEF","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
# solid fill / no pattern
he_case({"handle":"A1","solid_fill":1,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True,"has_pattern":True})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True,"has_pattern":False})
# elevation
he_case({"handle":"A1","solid_fill":0,"elevation_z":5.0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":-2.5,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
# non-z extrusion
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,-1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":1,"extrusion":[0,1,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[1,0,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
# null extrusion
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
# offset_vector (MPOLYGON)
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"offset_vector":[10,20,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":2,"extrusion":[0,0,1],"offset_vector":[1,2,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True, "max_intersections":100})
# max_intersections
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.1),(0.05,-0.05))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False, "max_intersections":5})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.1),(0.05,-0.05))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False, "max_intersections":0})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.1),(0.05,-0.05))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False, "max_intersections":-1})
# multiple boundary paths (hole)
hole = [[0.5,0.5],[1.5,0.5],[1.5,1.5],[0.5,1.5]]
he_case({"handle":"C1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True},{"kind":"poly","points":hole,"closed":True}],"jiggle_origin":False})
# open boundary (should be closed by hatch_boundary_paths)
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":False}],"jiggle_origin":False})
# edge boundary
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"edge","edges":[["line",[0,0],[2,0]],["line",[2,0],[2,2]],["line",[2,2],[0,2]],["line",[0,2],[0,0]]]}],"jiggle_origin":False})
# arc edge
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["arc",[0,0],2,0,90,True],["line",[0,2],[0,0]]]}],"jiggle_origin":False})
# ellipse edge
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["ellipse",[0,0],[2,0],0.5,0,360,True]]}],"jiggle_origin":False})
# spline edge
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["spline",[[0,0],[1,2],[2,0],[0,0]],3,[0,0,0,0,1,1,1,1]]]}],"jiggle_origin":False})
# spline edge invalid knots (regressions)
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["spline",[[0,0],[1,2],[2,0],[0,0]],3,[0,0,1,1]]]}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["spline",[[0,0],[1,2],[2,0],[0,0]],3,[0,0,0,0,1,0.5,1,1]]]}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.2,-0.2))],"boundary_paths":[{"kind":"edge","edges":[["spline",[[0,0],[1,2],[2,0],[0,0]],3,[0,0,0,"nan",1,1,1,1]]]}],"jiggle_origin":False})
# large coords
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,1000),(500,-500))],"boundary_paths":[{"kind":"poly","points":[[0,0],[1e6,0],[1e6,2000],[0,2000]],"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,500000),(250000,-250000))],"boundary_paths":[{"kind":"poly","points":[[0,0],[1e9,0],[1e9,1000000],[0,1000000]],"closed":True}],"jiggle_origin":False})
# nan/inf
he_case({"handle":"A1","solid_fill":0,"elevation_z":"nan","extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":"inf","extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":"-inf","extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":["nan",0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"offset_vector":["nan",0,0],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,1),("nan",-0.5))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":[[0,0],["nan",0],[2,2],[0,2]],"closed":True}],"jiggle_origin":False})
# jiggle with no handle
he_case({"handle":None,"solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
# different handle seeds
he_case({"handle":"0","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":"42","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":"F","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
he_case({"handle":"ABCDEF","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":base_pattern,"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":True})
# pattern with dots and gaps
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,0.5),(0.0,0.5,-0.5))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
he_case({"handle":"A1","solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(0,(0,0),(0,1),(1.0,))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":False})
# random
for i in range(8):
    h = format(rng.randint(1,0xFFFF),"X")
    ang = rng.choice([0,45,90])
    he_case({"handle":h,"solid_fill":0,"elevation_z":rng.choice([0,1.5]),"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(ang,(0,0),(0,rng.uniform(0.3,1.0)),(rng.uniform(0.2,1.0),-rng.uniform(0.2,1.0)))],"boundary_paths":[{"kind":"poly","points":base_poly,"closed":True}],"jiggle_origin":rng.choice([True,False])})

# ---- extra seeded random cases to reach counts
rng2 = random.Random(1234)

def _rand_point(rng, scale=5.0):
    return [rng.uniform(-scale, scale), rng.uniform(-scale, scale)]


def _rand_poly(rng, n=4, scale=3.0, closed=True):
    cx, cy = rng.uniform(-scale, scale), rng.uniform(-scale, scale)
    r = rng.uniform(0.5, scale)
    pts = []
    for i in range(n):
        ang = 2 * math.pi * i / n + rng.uniform(-0.2, 0.2)
        pts.append([cx + r * math.cos(ang), cy + r * math.sin(ang)])
    if closed:
        pts.append(pts[0])
    return pts


for _ in range(20):
    o = _rand_point(rng2)
    ang = rng2.uniform(0, math.pi * 2)
    d = [math.cos(ang), math.sin(ang)]
    off_ang = ang + rng2.uniform(0.2, 1.4)
    off = [math.cos(off_ang) * rng2.uniform(0.2, 2.0), math.sin(off_ang) * rng2.uniform(0.2, 2.0)]
    case("hatch_baseline", bl(o, d, off, [rng2.uniform(0.1,2.0), -rng2.uniform(0.1,2.0)], 1e-4))

for _ in range(25):
    b = bl(_rand_point(rng2,2), [1, rng2.uniform(-1,1)], [rng2.uniform(-1,1), rng2.uniform(0.3,2)], [0.5,-0.5])
    case("signed_distance", b, _rand_point(rng2, 10))

for _ in range(25):
    a = rng2.uniform(-20, 20)
    b = a + rng2.uniform(0, 10)
    nd = rng2.choice([0.1,0.2,0.5,1.0,2.0,-0.5,-1.0])
    case("hatch_line_distances", [a,b], nd)

for _ in range(25):
    b = bl((0,0),(1,0),(0,1))
    y = rng2.uniform(-2,3)
    case("intersect_line", b, rng2.uniform(-1,3), [rng2.uniform(-3,3), y-rng2.uniform(0.1,2)], [rng2.uniform(-3,3), y+rng2.uniform(0.1,2)], None, None)

for _ in range(20):
    cp = [[rng2.uniform(-3,3), rng2.uniform(-3,3), 0.0] for _ in range(4)]
    case("intersect_cubic_bezier_curve", bl((0,0),(1,0),(0,1)), rng2.uniform(-1,2), cp)

for _ in range(20):
    pat = [rng2.uniform(0.1,1.5), -rng2.uniform(0.1,1.5)]
    s = rng2.uniform(-1,2)
    e = s + rng2.uniform(0.5,5)
    case("pattern_render", bl((0,0),(1,0),(0,1), pat), 0, [s,0], [e,0])

for _ in range(20):
    pat = [rng2.uniform(0.1,1.5), -rng2.uniform(0.1,1.5), 0.0]
    case("pattern_render_full", bl((0,0),(1,0),(0,1), pat), 0, rng2.choice([0,1,2,-1,3]))

for _ in range(20):
    pat = [rng2.uniform(0.2,1.5), -rng2.uniform(0.2,1.5)]
    s = rng2.uniform(0,1)
    e = s + rng2.uniform(0.2,2)
    case("pattern_render_offset", bl((0,0),(1,0),(0,1), pat), 0, rng2.choice([0,1]), s, e)

for _ in range(25):
    poly = _rand_poly(rng2, n=rng2.choice([3,4,5,6]), scale=3.0)
    b = bl((0,0),(1,0),(0,rng2.uniform(0.3,1.5)))
    case("intersect_polygon", b, poly)

for _ in range(25):
    # random curved path
    r = rng2.uniform(1.0, 3.0)
    cx, cy = rng2.uniform(-1,1), rng2.uniform(-1,1)
    p = _path_json([cx-r,cy,0], [["c4",[cx+r,cy,0],[cx-r,cy+r,0],[cx+r,cy+r,0]],["c4",[cx-r,cy,0],[cx+r,cy-r,0],[cx-r,cy-r,0]]])
    case("intersect_path", bl((0,0),(1,0),(0,rng2.uniform(-1,1))), p)

for _ in range(20):
    poly = _rand_poly(rng2, n=rng2.choice([3,4,5]), scale=3.0)
    b = bl((0,0),(1,0),(0,rng2.uniform(0.3,1.5)))
    case("hatch_polygons", b, [poly])

for _ in range(20):
    r = rng2.uniform(1.0, 2.5)
    p = _path_json([-r,0,0], [["line",[r,0,0]],["line",[r,r*2,0]],["line",[-r,r*2,0]],["line",[-r,0,0]]])
    case("hatch_paths", bl((0,0),(1,0),(0,rng2.uniform(0.2,1.0))), [p])

for _ in range(20):
    pat = [rng2.uniform(0.2,1.0), -rng2.uniform(0.2,1.0)]
    b = bl((0,0),(1,0),(0,rng2.uniform(0.3,1.0)), pat)
    case("hatch_pattern_lines", [b], [_path_json([0,0,0],[["line",[3,0,0]],["line",[3,3,0]],["line",[0,3,0]],["line",[0,0,0]]])])

for _ in range(20):
    h = format(rng2.randint(1,0xFFFF),"X")
    ang = rng2.uniform(0,180)
    case("pattern_baselines", {"pattern_lines":[[ang,[rng2.uniform(-2,2),rng2.uniform(-2,2)],[rng2.uniform(-1,1),rng2.uniform(0.2,2)],[rng2.uniform(0.1,1.5),-rng2.uniform(0.1,1.5)]]], "min_hatch_line_distance":1e-4, "jiggle_origin":rng2.choice([True,False]), "handle":h})

for _ in range(20):
    h = format(rng2.randint(1,0xFFFF),"X")
    ang = rng2.choice([0,45,90,135])
    case("hatch_entity", {"handle":h,"solid_fill":0,"elevation_z":0,"extrusion":[0,0,1],"pattern_lines":[_pattern_line_json(ang,(0,0),(0,rng2.uniform(0.3,1.0)),(rng2.uniform(0.2,1.0),-rng2.uniform(0.2,1.0)))],"boundary_paths":[{"kind":"poly","points":[[0,0],[3,0],[3,3],[0,3]],"closed":True}],"jiggle_origin":rng2.choice([True,False])})

# A few more explicit error cases
case("hatch_baseline", bl((0,0),(0,0),(0,1)))  # no direction
case("hatch_baseline", bl((0,0),(1,0),(0,0)))  # dense
case("pattern_render", bl((0,0),(1,0),(0,1), ["nan", -1.0]), 0, [0,0], [2,0])
case("hatch_polygons", bl((0,0),(1,0),(0,1)), [[[0,0],[2,0],[2,"inf"],[0,2],[0,0]]])
case("hatch_paths", bl((0,0),(1,0),(0,1)), [_path_json([0,0,0], [["line",[2,"inf",0]],["line",[2,2,0]],["line",[0,2,0]],["line",[0,0,0]]])])


def test_hatching_upstream(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
