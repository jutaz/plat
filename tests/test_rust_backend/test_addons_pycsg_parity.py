# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.pycsg against Rust (mirrors 805), driven by explicit polygons.

The upstream cube/sphere/cylinder/bolt tests (`CSG(mesh)`, `CSG.mesh()`) run as
"csg_mesh" cases: a mesh-expression tree built with render.forms (dxf-render) and
combined by CSG ops, compared as raw polygons plus the merged `CSG.mesh()` result.
Other cases use hand-built polygon lists. Polygons cross as [vertices, meshid].
"""

from __future__ import annotations

import math
import random

from ezdxf.addons.pycsg import CSG, BSPNode, Plane, Polygon, Vec3
from ezdxf.render import forms

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def cube(ox=0.0, oy=0.0, oz=0.0, s=1.0, meshid=0):
    """Outward facing quads of an axis aligned cube."""
    p = lambda x, y, z: [ox + x * s, oy + y * s, oz + z * s]
    faces = [
        [p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)],
        [p(1, 0, 0), p(1, 1, 0), p(1, 1, 1), p(1, 0, 1)],
        [p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)],
        [p(0, 1, 0), p(0, 1, 1), p(1, 1, 1), p(1, 1, 0)],
        [p(0, 0, 0), p(0, 1, 0), p(1, 1, 0), p(1, 0, 0)],
        [p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)],
    ]
    return [[f, meshid] for f in faces]


def prism(n, radius, x0, x1, cy=0.0, cz=0.0, meshid=0):
    """n-sided prism along x (a cylinder_2p lookalike)."""
    ring = [(cy + radius * math.cos(2 * math.pi * i / n), cz + radius * math.sin(2 * math.pi * i / n)) for i in range(n)]
    polys = [[[[x0, y, z] for y, z in reversed(ring)], meshid], [[[x1, y, z] for y, z in ring], meshid]]
    for i in range(n):
        (ya, za), (yb, zb) = ring[i], ring[(i + 1) % n]
        polys.append([[[x0, ya, za], [x1, ya, za], [x1, yb, zb], [x0, yb, zb]], meshid])
    return polys


def sphere(count, stacks, radius, c):
    def pt(i, j):
        th = 2 * math.pi * (i % count) / count
        ph = math.pi * j / stacks
        return [c[0] + radius * math.sin(ph) * math.cos(th), c[1] + radius * math.sin(ph) * math.sin(th),
                c[2] + radius * math.cos(ph)]
    polys = []
    for j in range(stacks):
        for i in range(count):
            quad = [pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1)]
            if j == 0:
                quad = [quad[0], quad[2], quad[3]]
            elif j == stacks - 1:
                quad = [quad[0], quad[1], quad[2]]
            polys.append([quad, 0])
    return polys


CUBE_A = cube()
CUBE_B = cube(0.5, 0.5, 0.0)

# --- upstream test_805_pycsg.py (polygon-driven) ---------------------------
_tri = [[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]], 0]
case("polygon", *_tri)
case("bsp", [_tri])
_nonplanar = [[[0.12, -0.24, 1.50], [0.01, 0.00, 1.75], [-0.03, 0.05, 1.79], [-0.13, -0.08, 1.5]], 0]
case("polygon", *_nonplanar)
case("bsp", [_nonplanar])
for _op in ("union", "subtract", "intersect"):
    case(f"csg_{_op}", CUBE_A, CUBE_B)
    case(f"csg_{_op}", CUBE_B, CUBE_A)
    case(f"csg_{_op}", CUBE_A, cube(0.25, 0.25, 0.25, 0.5))
    case(f"csg_{_op}", CUBE_A, cube(5, 5, 5))
    case(f"csg_{_op}", CUBE_A, CUBE_A)
    case(f"csg_{_op}", CUBE_A, cube(0, 0, 1))  # touching, coplanar faces
    case(f"csg_{_op}", cube(meshid=1), cube(0.5, 0.5, 0.0, meshid=2))
    case(f"csg_{_op}", sphere(8, 4, 0.5, [0.5, 0.5, 0.5]), prism(16, 0.3, 0.0, 1.0))
    case(f"csg_{_op}", prism(32, 0.1, 0.0, 1.0), prism(32, 0.25, -0.12, 0.1))
    case(f"csg_{_op}", CUBE_A, [])
    case(f"csg_{_op}", [], CUBE_A)
    case(f"csg_{_op}", [], [])
case("csg_inverse", CUBE_A)
case("csg_inverse", sphere(8, 4, 0.5, [0.5, 0.5, 0.5]))
case("csg_inverse", [])

# bolt: shaft + head - notch1 - notch2 (cone replaced by a prism)
case("csg_union", prism(32, 0.1, 0.0, 1.0), prism(12, 0.25, -0.12, 0.1))

# --- node level -----------------------------------------------------------
case("bsp", CUBE_A)
case("bsp", CUBE_A + CUBE_B)
case("bsp", sphere(8, 4, 0.5, [0, 0, 0]))
case("bsp", [])
case("bsp_clone", CUBE_A + CUBE_B)
case("bsp_invert", CUBE_A)
case("bsp_invert", CUBE_A + CUBE_B)
case("bsp_invert", [])
case("bsp_all", CUBE_A + CUBE_B)
case("bsp_clip_polygons", CUBE_A, CUBE_B)
case("bsp_clip_polygons", CUBE_A, cube(5, 5, 5))
case("bsp_clip_polygons", [], CUBE_B)
case("bsp_clip_to", CUBE_B, CUBE_A)
case("bsp_build_more", CUBE_A, CUBE_B)
case("bsp_build_more", CUBE_A, [])
case("bsp_build_more", [], CUBE_B)

# --- plane / split / polygon edge cases -------------------------------------
case("plane_from_points", [0, 0, 0], [1, 0, 0], [0, 1, 0])
case("plane_from_points", [1, 2, 3], [-4, 5, 0.5], [7, 7, 7])
case("plane_from_points", [0, 0, 0], [1, 1, 1], [2, 2, 2])  # collinear -> ZeroDivisionError
case("plane_from_points", [0, 0, 0], [0, 0, 0], [1, 0, 0])
case("polygon", [[0, 0, 0], [1, 1, 1], [2, 2, 2], [3, 3, 4]], 0)  # collinear start -> best_fit_normal
case("polygon", [[0, 0, 0], [1, 1, 1], [2, 2, 2]], 0)  # fully collinear
case("polygon", [[0, 0, 0], [1, 0, 0]], 0)  # IndexError
case("polygon", [], 0)
case("polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], 7)
_sq = [[0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]]
for _n, _w in (([1, 0, 0], 1.0), ([0, 1, 0], 1.0), ([0, 0, 1], 0.0), ([0, 0, -1], 0.0), ([0, 0, 1], 1e-6),
               ([0, 0, 1], 2e-5), ([1, 1, 0], 2.0), ([1, 0, 0], 0.0), ([1, 0, 0], 2.0), ([0, 0, 1], -1.0),
               ([0, 0, 0], 0.0), ([1, 0, 0], 1e-5), ([1, 0, 0], 2 + 1e-5), ([0.6, 0.8, 0], 1.1)):
    case("split", _n, _w, _sq, 3)
case("split", [1, 0, 0], 1.0, [[0, 0, 0], [2, 0, 0], [2, 2, 0], [1, 3, 0], [0, 2, 0]], 5)
case("split", [1, 0, 0], 1.0, [[0, 0, 0], [1, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]], 1)  # vertex on plane

_rng = random.Random(805)


def rand_poly(n=None):
    n = n or _rng.randint(3, 6)
    cx, cy, cz = (_rng.uniform(-2, 2) for _ in range(3))
    # planar convex polygon in a random plane
    ax = [_rng.uniform(-1, 1) for _ in range(3)]
    bx = [_rng.uniform(-1, 1) for _ in range(3)]
    r = _rng.uniform(0.3, 2)
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        pts.append([cx + r * (math.cos(a) * ax[0] + math.sin(a) * bx[0]), cy + r * (math.cos(a) * ax[1] + math.sin(a) * bx[1]),
                    cz + r * (math.cos(a) * ax[2] + math.sin(a) * bx[2])])
    return [pts, _rng.randint(0, 2)]


for _ in range(60):
    case("split", [_rng.uniform(-1, 1) for _ in range(3)], _rng.uniform(-1, 1), *rand_poly())
for _ in range(25):
    _a = [rand_poly() for _ in range(_rng.randint(1, 7))]
    _b = [rand_poly() for _ in range(_rng.randint(1, 7))]
    case("bsp", _a)
    case("bsp_clip_polygons", _a, _b)
    case("bsp_clip_to", _a, _b)
    case("csg_" + _rng.choice(["union", "subtract", "intersect"]), _a, _b)
for _ in range(8):
    _s = _rng.uniform(0.3, 1.5)
    _o = [_rng.uniform(-0.8, 0.8) for _ in range(3)]
    for _op in ("union", "subtract", "intersect"):
        case(f"csg_{_op}", CUBE_A, cube(*_o, _s))


# --- upstream 805 mesh tests via render.forms -------------------------------
def X(op, *args):
    return [op, *args]


def tr(m, *t):
    return X("translate", m, list(t) + [0.0] * (3 - len(t)))


def sc(m, *s):
    return X("scale", m, list(s))


def csg(op, a, b):
    return X(op, a, b)


def case_mesh(expr):
    case("csg_mesh", expr)


_cube = X("cube", True)
_cube2 = tr(X("cube", True), 0.5, 0.5)
for _op in ("union", "subtract", "intersect"):
    case_mesh(csg(_op, _cube, _cube2))  # test_cube_intersect/union/subtract
    _sph = tr(X("sphere", 8, 4, 0.5), 0.5, 0.5, 0.5)
    _cyl = X("cylinder_2p", 16, 0.3, [0, 0, 0], [1, 0, 0])
    case_mesh(csg(_op, _sph, _cyl))  # test_sphere_cylinder_*
case_mesh(_cube)
case_mesh(X("cube", False))
case_mesh(X("sphere", 8, 4, 0.5))
case_mesh(X("cylinder_2p", 16, 0.3, [0, 0, 0], [1, 0, 0]))
case_mesh(X("cone_2p", 16, 0.25, [-0.12, 0, 0], [0.1, 0, 0]))
case_mesh(X("cone_2p", 0, 0.25, [-0.12, 0, 0], [0.1, 0, 0]))  # error path
_shaft = X("cylinder_2p", 32, 0.1, [0, 0, 0], [1, 0, 0])
_head = X("cone_2p", 16, 0.25, [-0.12, 0, 0], [0.1, 0, 0])
_n1 = sc(tr(X("cube", True), -0.1, 0, 0), 0.02, 0.20, 0.02)
_n2 = sc(tr(X("cube", True), -0.1, 0, 0), 0.02, 0.02, 0.20)
case_mesh(csg("subtract", csg("subtract", csg("union", _shaft, _head), _n1), _n2))  # test_bolt

_mrng = random.Random(8051)
for _ in range(6):
    _a = tr(X("sphere", _mrng.randint(3, 8), _mrng.randint(2, 5), _mrng.uniform(0.3, 1)), *[_mrng.uniform(-0.5, 0.5) for _ in range(3)])
    _b = X("cylinder_2p", _mrng.randint(3, 12), _mrng.uniform(0.1, 0.6), [0, 0, 0], [_mrng.uniform(-1, 1), 1, 0.2])
    case_mesh(csg(_mrng.choice(["union", "subtract", "intersect"]), _a, _b))


def mesh_expected(e):
    op = e[0]
    if op == "cube":
        return forms.cube(e[1])
    if op == "sphere":
        return forms.sphere(count=e[1], stacks=e[2], radius=e[3])
    if op == "cylinder_2p":
        return forms.cylinder_2p(count=e[1], radius=e[2], base_center=e[3], top_center=e[4])
    if op == "cone_2p":
        return forms.cone_2p(count=e[1], radius=e[2], base_center=e[3], apex=e[4])
    if op == "translate":
        return mesh_expected(e[1]).translate(*e[2])
    if op == "scale":
        return mesh_expected(e[1]).scale(*e[2])
    x, y = csg_expected(e[1]), csg_expected(e[2])
    return {"union": x.union, "subtract": x.subtract, "intersect": x.intersect}[op](y)


def csg_expected(e):
    m = mesh_expected(e)
    return m if isinstance(m, CSG) else CSG(mesh=m)


def csg_mesh_expected(e):
    try:
        c = csg_expected(e)
    except (ValueError, ZeroDivisionError, TypeError, IndexError, AssertionError) as ex:
        return {"error": type(ex).__name__}
    mesh = c.mesh()
    return {"polygons": psj(c.polygons), "mesh": {"vertices": [vj(v) for v in mesh.vertices], "faces": [list(f) for f in mesh.faces]}}


# --- oracle driver -----------------------------------------------------------
def V(p) -> Vec3:
    return Vec3(*p)


def P(spec) -> Polygon:
    return Polygon([V(v) for v in spec[0]], meshid=spec[1])


def PS(specs) -> list[Polygon]:
    return [P(s) for s in specs]


def vj(v: Vec3):
    return [v.x, v.y, v.z]


def pj(p: Polygon):
    return [[vj(v) for v in p.vertices], vj(p.plane.normal), p.plane.w, p.meshid]


def psj(ps):
    return [pj(p) for p in ps]


def tj(n: BSPNode | None):
    if n is None:
        return None
    plane = None if n.plane is None else [vj(n.plane.normal), n.plane.w]
    return [plane, psj(n.polygons), tj(n.front), tj(n.back)]


def python_expected(c: dict):
    name, a = c["fn"], c["args"]
    try:
        if name == "csg_mesh":
            return csg_mesh_expected(a[0])
        if name == "polygon":
            return pj(Polygon([V(v) for v in a[0]], meshid=a[1]))
        if name == "plane_from_points":
            p = Plane.from_points(V(a[0]), V(a[1]), V(a[2]))
            return [vj(p.normal), p.w]
        if name == "split":
            plane = Plane(V(a[0]), a[1])
            lists = ([], [], [], [])
            plane.split_polygon(P([a[2], a[3]]), *lists)
            return [psj(x) for x in lists]
        if name == "bsp":
            return tj(BSPNode(PS(a[0])))
        if name == "bsp_clone":
            return tj(BSPNode(PS(a[0])).clone())
        if name == "bsp_invert":
            n = BSPNode(PS(a[0]))
            n.invert()
            return tj(n)
        if name == "bsp_all":
            return psj(BSPNode(PS(a[0])).all_polygons())
        if name == "bsp_clip_polygons":
            return psj(BSPNode(PS(a[0])).clip_polygons(PS(a[1])))
        if name == "bsp_clip_to":
            n = BSPNode(PS(a[0]))
            n.clip_to(BSPNode(PS(a[1])))
            return tj(n)
        if name == "bsp_build_more":
            n = BSPNode(PS(a[0]))
            n.build(PS(a[1]))
            return tj(n)
        if name == "csg_inverse":
            return psj(CSG.from_polygons(PS(a[0])).inverse().polygons)
        x, y = CSG.from_polygons(PS(a[0])), CSG.from_polygons(PS(a[1]))
        return psj({"csg_union": x.union, "csg_subtract": x.subtract, "csg_intersect": x.intersect}[name](y).polygons)
    except (ValueError, ZeroDivisionError, TypeError, IndexError, AssertionError) as e:
        return {"error": type(e).__name__}


def test_pycsg_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
