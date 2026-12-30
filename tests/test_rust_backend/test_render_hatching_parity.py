# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.hatching` (test_715) against Rust.

HatchBaseLine / HatchLine intersections / PatternRenderer / hatch_polygons /
hatch_paths (paths cross as explicit command lists) and the `hatch_entity`
pipeline (pattern lines + closed polyline boundary, no jiggle) are compared.
Not ported: the random `jiggle_origin` offset (non-deterministic by design) and
the `terminate` callback.
"""

from __future__ import annotations

import random

from ezdxf import path
from ezdxf.entities import Hatch
from ezdxf.math import Vec2, Vec3, Bezier4P
from ezdxf.render import hatching, forms

from ._bridge import assert_parity

CASES: list[dict] = []
PKG = {"pkg": "dxf-render", "bin": "render_runner"}


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def bl(origin=(0, 0), direction=(1, 0), offset=(0, 1), pattern=(), mind=hatching.MIN_HATCH_LINE_DISTANCE):
    return [list(origin), list(direction), list(offset), list(pattern), mind]


def mk(b):
    return hatching.HatchBaseLine(
        Vec2(b[0]), Vec2(b[1]), Vec2(b[2]), list(b[3]) or None, b[4]
    )


def vl(v):
    return [v.x, v.y]


def ip_j(ip):
    # JSON has no NaN: the Rust side emits null for the NONE sentinel
    return [int(ip.type), None if ip.type == 0 else vl(ip.p0)]


# ---- baseline construction / errors
for o, d, off in [
    ((1, 2), (2, 0), (2, 2)),
    ((1, 2), (2, 0), (2, -2)),
    ((0, 0), (0, 0), (1, 0)),
    ((0, 0), (1, 0), (1, 0)),
    ((0, 0), (1, 0), (-1, 0)),
    ((0, 0), (1, 0), (0, 0)),
    ((0, 0), (1, 0), (0, 1e-6)),
    ((0, 0), (3, 4), (-1, 2)),
]:
    case("hatch_baseline", bl(o, d, off))

# ---- intersect_line
hb = bl()
case("hatch_intersect_line", hb, 0, [3, 0], [10, 0], 0, 0)
case("hatch_intersect_line", hb, 0, [0, 0], [0, 10], 0, 10)
case("hatch_intersect_line", hb, 10, [0, 0], [0, 10], 0, 10)
for d in (-2, 0, 6):
    case("hatch_intersect_line", hb, d, [4, -3], [4, 7], None, None)
case("hatch_intersect_line", hb, 20, [4, -3], [4, 7], None, None)
case("hatch_intersect_line", bl((1, 1), (1, 2), (-1, 1)), 1.5, [-3, 2], [4, 7.5], None, None)

# ---- cubic bezier
case("hatch_intersect_bezier", hb, 0, [[0, -2, 0], [2, 6, 0], [4, -6, 0], [6, 2, 0]])
case("hatch_intersect_bezier", hb, 1, [[0, -2, 0], [2, 6, 0], [4, -6, 0], [6, 2, 0]])
case("hatch_intersect_bezier", hb, 30, [[0, -2, 0], [2, 6, 0], [4, -6, 0], [6, 2, 0]])

# ---- hatch_polygons
gear = [
    [-5.099019513592784, 6.164414002968977],
    [-6.892024376045109, 7.245688373094721],
    [-7.245688373094716, 6.892024376045114],
    [-6.164414002968974, 5.099019513592788],
]
case("hatch_polygons", bl((0, 0), (1, 1), (-1, 1)), [gear])

DATA = [
    "10 l 10 l 10",
    "2 l 2 r 2 r 2 l 6 l 10 l 2 l 2 r 2 r 2 l 6",
    "2 l 2 r 2 l 2 r 2 r 4 l 4 l 10 l 2 l 2 r 2 l 2 r 2 r 4 l 4",
    "2 r 2 l 2 r 2 l 2 l 4 r 4 l 10 l 2 r 2 l 2 r 2 l 2 l 4 r 4",
    "2 l 2 r 2 r 2 l 2 l 4 r 2 r 4 l 2 l 10 l 2 r 2 l 2 l 2 r 2 r 4 l 2 l 4 r 2",
    "3 @2,2 @2,-2 3 l 10 l @-2,-2 @-2,2 2 @-2,-2 @-2,2",
    "3 @1,1 @1,1 @1,-1 @1,-1 3 l 10 l @-1,-1 @-1,-1 @-1,1 @-1,1 2 @-1,-1 @-1,-1 @-1,1 @-1,1",
]


def poly_of(vs):
    return [[v.x, v.y] for v in vs]


def path_json(p):
    cmds = []
    for c in p.commands():
        name = {1: "line", 2: "c3", 3: "c4", 4: "move"}[int(c.type)]
        if name in ("line", "move"):
            cmds.append([name, list(c.end.xyz)])
        elif name == "c3":
            cmds.append([name, list(c.end.xyz), list(c.ctrl.xyz)])
        else:
            cmds.append([name, list(c.end.xyz), list(c.ctrl1.xyz), list(c.ctrl2.xyz)])
    return [list(p.start.xyz), cmds]


for d in DATA:
    pts = list(forms.turtle(d))
    case("hatch_polygons", hb, [poly_of(pts)])
    case("hatch_paths", hb, [path_json(path.from_vertices(pts, close=True))])
    case("hatch_polygons", bl((0.3, 0.2), (1, 0.5), (0, 0.7)), [poly_of(pts)])

p = path.Path((0, 0))
p.line_to((10, 0))
p.curve3_to((10, 10), (14, 5))
p.line_to((0, 10))
case("hatch_paths", hb, [path_json(p)])
case("hatch_paths", bl((0, 0), (1, 1), (0, 0.5)), [path_json(p)])

polys = [
    poly_of(list(forms.square(10))),
    poly_of(list(forms.translate(forms.square(6), (2, 2)))),
]
case("hatch_polygons", hb, polys)
p2 = path.Path((0, 0))
p2.line_to((10, 0))
p2.curve3_to((10, 10), (14, 5))
p2.line_to((0, 10))
p2.close_sub_path()
p2.move_to((2, 2))
p2.line_to((8, 2))
p2.line_to((8, 8))
p2.line_to((2, 8))
case("hatch_paths", hb, [path_json(p2)])

size = 10
dr = Vec2.from_deg_angle(90)
holes = [
    poly_of(list(forms.square(size))),
    poly_of(list(forms.translate(forms.square(size - 2), (1, 1)))),
    poly_of(list(forms.translate(forms.square(3), (2, 2)))),
    poly_of(list(forms.translate(forms.square(3), (4, 3)))),
]
off = dr.orthogonal() * 0.1
case("hatch_polygons", bl((0, 0), vl(dr), vl(off)), holes)

# cubic path
cp = path.Path((0, 0))
cp.curve4_to((6, 2), (2, 6), (4, -6))
cp.line_to((0, 5))
case("hatch_paths", bl((0, 0), (1, 0), (0, 0.5)), [path_json(cp)])

# ---- pattern renderer
PAT = [1.0, -0.5, 1.5, -1.0]
pb = bl(pattern=PAT)
case("hatch_render_full", pb, 0, 0)
case("hatch_render_full", pb, 0, 2)
case("hatch_render_o2o", pb, 0, 0, 0.0, 2.0)
case("hatch_render_o2o", pb, 0, 0, 0.5, 4.0)
case("hatch_render_o2o", pb, 0, 0, 0.5, 2.0)
case("hatch_render", pb, 0, [0, 0], [12, 0])
case("hatch_render", pb, 0, [1, 0], [10, 0])
case("hatch_render", pb, 0, [10, 0], [1, 0])
case("hatch_render", pb, 0, [3, 0], [3, 0])
case("hatch_render", pb, 1, [-3.3, 1], [7.7, 1])
case("hatch_render", bl(pattern=[0.0, -1.0, 0.0, -2.0]), 0, [0, 0], [9, 0])
case("hatch_render", bl(pattern=[]), 0, [0, 0], [9, 0])
rng = random.Random(7)
for _ in range(60):
    pat = [rng.choice([-1, 1, 1, 0]) * rng.choice([0.25, 0.5, 1.0, 1.7, 0.1]) for _ in range(rng.randint(1, 5))]
    ang = rng.uniform(0, 360)
    d = Vec2.from_deg_angle(ang)
    o = Vec2(rng.uniform(-3, 3), rng.uniform(-3, 3))
    b = bl(vl(o), vl(d), vl(d.orthogonal() * rng.uniform(0.2, 2)), pat)
    dist = rng.choice([0, 1, 2.5, -1])
    s = rng.uniform(-5, 5)
    e = rng.uniform(-5, 15)
    case("hatch_render", b, dist, vl(o + d * s), vl(o + d * e))

# ---- random polygon hatching
for _ in range(25):
    n = rng.randint(3, 9)
    poly = [[rng.uniform(-5, 5), rng.uniform(-5, 5)] for _ in range(n)]
    ang = rng.uniform(0, 180)
    d = Vec2.from_deg_angle(ang)
    case("hatch_polygons", bl(vl(Vec2(rng.uniform(-1, 1), rng.uniform(-1, 1))), vl(d), vl(d.orthogonal() * rng.uniform(0.3, 1.5))), [poly])

# ---- hatch_entity
EARTH = [
    [0.0, (0.0, 0.0), (1.5875, 1.5875), [1.5875, -1.5875]],
    [0.0, (0.0, 0.5953125), (1.5875, 1.5875), [1.5875, -1.5875]],
    [0.0, (0.0, 1.190625), (1.5875, 1.5875), [1.5875, -1.5875]],
    [90.0, (0.1984375, 1.3890625), (-1.5875, 1.5875), [1.5875, -1.5875]],
    [90.0, (0.79375, 1.3890625), (-1.5875, 1.5875), [1.5875, -1.5875]],
    [90.0, (1.3890625, 1.3890625), (-1.5875, 1.5875), [1.5875, -1.5875]],
]
SQ = [(0.0, 223.0), (10.0, 223.0), (10.0, 233.0), (0.0, 233.0)]
case("hatch_entity", [[a, list(b), list(c), d] for a, b, c, d in EARTH], SQ, 0.0, [0, 0, 1])
case("hatch_entity", [[a, list(b), list(c), d] for a, b, c, d in EARTH], SQ, 1.5, [0, 0, 1])
case("hatch_entity", [[a, list(b), list(c), d] for a, b, c, d in EARTH], SQ, 2.0, [1, 1, 1])
case("hatch_entity", [[45.0, [0.1, 0.2], [0, 0.5], [1.0, -0.25, 0.0, -0.25]]],
     [(0, 0), (4, 0), (5, 3), (1, 4)], 0.0, [0, 1, 0])
case("hatch_entity", [[0.0, [0, 0], [0, 0], []]], SQ, 0.0, [0, 0, 1])


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "hatch_baseline":
            b = mk(a[0])
            return [b.normal_distance, vl(b.direction)]
        if fn == "hatch_intersect_line":
            b = mk(a[0])
            hl = b.hatch_line(a[1])
            pa, pb_ = Vec2(a[2]), Vec2(a[3])
            if a[4] is None:
                da, db = b.signed_distance(pa), b.signed_distance(pb_)
            else:
                da, db = a[4], a[5]
            return ip_j(hl.intersect_line(pa, pb_, da, db))
        if fn == "hatch_intersect_bezier":
            b = mk(a[0])
            curve = Bezier4P([Vec3(p) for p in a[2]])
            return [ip_j(i) for i in b.hatch_line(a[1]).intersect_cubic_bezier_curve(curve)]
        if fn == "hatch_polygons":
            b = mk(a[0])
            polys = [[Vec2(p) for p in poly] for poly in a[1]]
            return [[vl(l.start), vl(l.end), l.distance] for l in hatching.hatch_polygons(b, polys)]
        if fn == "hatch_paths":
            b = mk(a[0])
            paths = []
            for start, cmds in a[1]:
                pp = path.Path(Vec3(start))
                for cmd in cmds:
                    k = cmd[0]
                    if k == "line":
                        pp.line_to(cmd[1])
                    elif k == "move":
                        pp.move_to(cmd[1])
                    elif k == "c3":
                        pp.curve3_to(cmd[1], cmd[2])
                    else:
                        pp.curve4_to(cmd[1], cmd[2], cmd[3])
                paths.append(pp)
            return [[vl(l.start), vl(l.end), l.distance] for l in hatching.hatch_paths(b, paths)]
        if fn == "hatch_render":
            r = mk(a[0]).pattern_renderer(a[1])
            segs = [[vl(s), vl(e)] for s, e in r.render(Vec2(a[2]), Vec2(a[3]))]
            return [r.pattern_length, segs]
        if fn == "hatch_render_full":
            r = mk(a[0]).pattern_renderer(a[1])
            return [[vl(s), vl(e)] for s, e in r.render_full_pattern(a[2])]
        if fn == "hatch_render_o2o":
            r = mk(a[0]).pattern_renderer(a[1])
            return [[vl(s), vl(e)] for s, e in r.render_offset_to_offset(a[2], a[3], a[4])]
        if fn == "hatch_entity":
            h = Hatch.new()
            h.set_pattern_definition([[ang, tuple(bp), tuple(of), list(dl)] for ang, bp, of, dl in a[0]])
            h.dxf.solid_fill = 0
            h.dxf.elevation = Vec3(0, 0, a[2])
            h.dxf.extrusion = Vec3(a[3])
            h.paths.add_polyline_path(a[1], is_closed=1, flags=3)
            return [[list(s.xyz), list(e.xyz)] for s, e in hatching.hatch_entity(h, jiggle_origin=False)]
    except hatching.HatchingError as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def test_hatching_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, **PKG)


def _run_render_case(tmp_path, name, args, *, timeout=10):
    import json
    import resource
    import shutil
    import subprocess
    from pathlib import Path

    import pytest

    cargo = shutil.which("cargo")
    if cargo is None:
        pytest.skip("cargo not on PATH")
    repo_root = Path(__file__).resolve().parent.parent.parent
    case = {"id": name, "fn": "hatch_render", "args": args}
    inp = tmp_path / f"{name}.json"
    outp = tmp_path / f"{name}.out.json"
    inp.write_text(json.dumps({"cases": [case]}))

    # Build once (warm target), then run the binary with resource bounds.
    build = subprocess.run(
        [cargo, "build", "--quiet", "-p", "dxf-render", "--bin", "render_runner"],
        cwd=repo_root / "rust",
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert build.returncode == 0, build.stderr[-500:]
    binary = repo_root / "rust" / "target" / "debug" / "render_runner"

    def _limit():
        resource.setrlimit(resource.RLIMIT_AS, (512 * 1024 * 1024, 512 * 1024 * 1024))
        resource.setrlimit(resource.RLIMIT_CPU, (10, 10))

    proc = subprocess.run(
        [str(binary), str(inp), str(outp)],
        cwd=repo_root / "rust",
        capture_output=True,
        text=True,
        timeout=timeout,
        preexec_fn=_limit,
    )
    assert proc.returncode == 0, proc.stderr[-500:]
    payload = json.loads(outp.read_text())["results"][0]
    return payload


def test_pattern_render_nonprogress_large_offset_positive(tmp_path):
    """Tiny span at +2^53 with perpendicular separation must fail safely, not emit bogus geometry."""
    payload = _run_render_case(
        tmp_path,
        "np_pos",
        [
            [[0, 0], [1, 0], [0, 1], [1.0], 1e-4],
            0.0,
            [9007199254740992.0, 0.0],
            [9007199254740994.0, 10000000.0],
        ],
    )
    # Upstream Python never returns (index increment stalls at 2^53).
    # Deliberate termination safeguard: explicit safe failure, no fabricated geometry.
    assert "error" in payload["value"]
    assert payload["value"]["error"] in ("OverflowError", "ValueError")


def test_pattern_render_nonprogress_large_offset_negative(tmp_path):
    """Tiny span at a true negative stall index must fail safely, not emit bogus geometry."""
    payload = _run_render_case(
        tmp_path,
        "np_neg_stall",
        [
            [[0, 0], [1, 0], [0, 1], [1.0], 1e-4],
            0.0,
            [-9007199254740996.0, 0.0],
            [-9007199254740994.0, 10000000.0],
        ],
    )
    # Upstream Python never returns (index increment stalls at -2^53-4).
    # Deliberate termination safeguard: explicit safe failure, no fabricated geometry.
    assert "error" in payload["value"]
    assert payload["value"]["error"] in ("OverflowError", "ValueError")


def test_pattern_render_advance_of_two_positive(tmp_path):
    """Representable +2 advance at 2^53 magnitude: upstream terminates with one segment."""
    payload = _run_render_case(
        tmp_path,
        "adv2_pos",
        [
            [[0, 0], [1, 0], [0, 1], [1.0], 1e-4],
            0.0,
            [9007199254740994.0, 0.0],
            [9007199254740996.0, 10000000.0],
        ],
    )
    value = payload["value"]
    assert value == [1.0, [[[9007199254740994.0, 0.0], [9007199254740996.0, 0.0]]]]


def test_pattern_render_advance_of_two_negative(tmp_path):
    """Representable +2 advance at -2^53 magnitude: upstream terminates with one segment."""
    payload = _run_render_case(
        tmp_path,
        "adv2_neg",
        [
            [[0, 0], [1, 0], [0, 1], [1.0], 1e-4],
            0.0,
            [-9007199254740994.0, 0.0],
            [-9007199254740992.0, 10000000.0],
        ],
    )
    value = payload["value"]
    assert value == [1.0, [[[-9007199254740994.0, 0.0], [-9007199254740992.0, 0.0]]]]


def test_pattern_render_ordinary_neighbors(tmp_path):
    """Ordinary small offsets must render normally."""
    payload = _run_render_case(
        tmp_path,
        "ordinary",
        [[[0, 0], [1, 0], [0, 1], [1.0], 1e-4], 0.0, [0.0, 0.0], [3.5, 0.0]],
    )
    value = payload["value"]
    assert value[0] == 1.0
    segs = value[1]
    assert len(segs) == 4
    assert segs[0][0] == [0.0, 0.0]
    assert segs[-1][1][0] == 3.5


def test_pattern_render_nan_indices_terminate_empty(tmp_path):
    """NaN indices terminate in upstream (comparisons false) with no output."""
    payload = _run_render_case(
        tmp_path,
        "nan_idx",
        [
            [[0, 0], [1, 0], [0, 1], [1.0], 1e-4],
            0.0,
            ["nan", 0.0],
            [1.0, 0.0],
        ],
    )
    value = payload["value"]
    # Upstream Python returns no segments for NaN indices (comparisons are false).
    assert value == [1.0, []]


def test_pattern_render_infinite_index_fails_safely(tmp_path):
    """Infinite index would cause unbounded iteration upstream; fail safely."""
    payload = _run_render_case(
        tmp_path,
        "inf_idx",
        [[[0, 0], [1, 0], [0, 1], [1e-9], 1e-4], 0.0, [0.0, 0.0], [1e308, 0.0]],
    )
    # Upstream Python never returns (e_index is inf, loop unbounded).
    # Deliberate termination safeguard: explicit safe failure, no fabricated geometry.
    assert "error" in payload["value"]
    assert payload["value"]["error"] in ("OverflowError", "ValueError")
