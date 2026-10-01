# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.render.forms (pure geometry) against Rust. Python is the oracle.

Vertex lists cross as [[x, y, z], ...]; meshes as {vertices, faces}.
Errors cross as {"error": <PythonExceptionTypeName>}.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec2, Vec3
from ezdxf.render import forms

from ._bridge import assert_parity, run_rust_runner

CASES: list[dict] = []
RNG = random.Random(1234)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v3(v) -> list[float]:
    v = Vec3(v)
    return [v.x, v.y, v.z]


def vlist(vs) -> list[list[float]]:
    return [v3(v) for v in vs]


def mesh(m) -> dict:
    return {"vertices": vlist(m.vertices), "faces": [list(f) for f in m.faces]}


# --- simple forms (upstream 702: TestCircle/Ellipse/NGon/Star/Gear/Turtle/...)
for count in (1, 2, 3, 8, 17):
    case("circle", count, 1, 0, False)
    case("circle", count, 2.5, 3, True)
for _ in range(40):
    case("circle", RNG.randint(1, 60), RNG.uniform(-5, 5), RNG.uniform(-5, 5), RNG.random() < 0.5)
for _ in range(40):
    case("ellipse", RNG.randint(2, 60), RNG.uniform(0, 5), RNG.uniform(0, 5),
         RNG.uniform(0, 3), RNG.uniform(3, 7), RNG.uniform(-3, 3))
case("ellipse", 1, 1, 1, 0, math.tau, 0)
case("ellipse", 5, 1, 1, 0, math.tau, 0)
for _ in range(20):
    case("euler_spiral", RNG.randint(2, 40), RNG.uniform(0.1, 5), RNG.uniform(0.1, 3), RNG.uniform(-2, 2))
case("euler_spiral", 1, 1, 1, 0)
for size in (1.0, 2.5, 0.1):
    case("square", size, False)
    case("square", size, True)
case("box", 1.0, 2.0, False)
case("box", 3.0, 0.5, True)
for _ in range(20):
    case("open_arrow", RNG.uniform(0.1, 5), RNG.uniform(1, 170))
    case("arrow2", RNG.uniform(0.1, 5), RNG.uniform(1, 170), RNG.uniform(-80, 80))
case("open_arrow", 1.0, 30.0)
case("arrow2", 1.0, 30.0, 45.0)

# ngon / star / gear incl. error paths
case("ngon", 2, None, 1.0, 0.0, 0.0, False)
case("ngon", 3, None, None, 0.0, 0.0, False)
case("ngon", 4, 0.0, None, 0.0, 0.0, False)
case("ngon", 4, None, -1.0, 0.0, 0.0, False)
case("ngon", 4, None, 0.0, 0.0, 0.0, False)
case("ngon", 4, 2.0, 5.0, 0.0, 0.0, True)
for _ in range(40):
    case("ngon", RNG.randint(3, 30), RNG.choice([None, RNG.uniform(0.1, 5)]),
         RNG.uniform(0.1, 5), RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.random() < 0.5)
case("star", 2, 1.0, 2.0, 0.0, 0.0, False)
case("star", 5, 0.0, 2.0, 0.0, 0.0, False)
case("star", 5, 1.0, 0.0, 0.0, 0.0, False)
case("star", 5, 3.0, 1.0, 0.0, 0.0, True)
for _ in range(30):
    case("star", RNG.randint(3, 20), RNG.uniform(0.1, 5), RNG.uniform(0.1, 5),
         RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.random() < 0.5)
case("gear", 2, 1, 1, 1, 10, 0, False)
case("gear", 8, 0, 1, 1, 10, 0, False)
case("gear", 8, 1, 0, 1, 10, 0, False)
case("gear", 8, 1, 1, 0, 10, 0, False)
case("gear", 8, 1, 1, 1, 0, 0, False)
case("gear", 8, 1, 1, 10, 10, 0, False)
case("gear", 8, 1, 1, 11, 10, 0, False)
case("gear", 8, 1.0, 2.0, 1.0, 10.0, 0.0, True)
for _ in range(30):
    r = RNG.uniform(5, 20)
    case("gear", RNG.randint(3, 20), RNG.uniform(0.1, 1), RNG.uniform(0.1, 1),
         RNG.uniform(0.1, 3), r, RNG.uniform(-2, 2), RNG.random() < 0.5)

# turtle
for cmds in ("10 l 10 l 10", "10 r 10 r5 10", "10 l45 10", "@1,2 10 @-3.5,4", "1.5 l 2.5 r30 3",
             "", "l", "x", "@1", "@1,2,3", "@a,b", "10 l  10", " 10", "10 l22.5 3 r 4 @0,0 5"):
    case("turtle", cmds, [0.0, 0.0], 0.0)
case("turtle", "5 l 5", [1.5, -2.0], 33.0)

# translate / rotate / scale / close_polygon
for _ in range(30):
    vs = [[RNG.uniform(-9, 9) for _ in range(3)] for _ in range(RNG.randint(1, 6))]
    case("translate", vs, [RNG.uniform(-5, 5) for _ in range(3)])
    case("rotate", vs, RNG.uniform(-720, 720), True)
    case("rotate", vs, RNG.uniform(-9, 9), False)
    case("scale", vs, [RNG.uniform(-3, 3) for _ in range(3)])
case("translate", [[1, 2, 3]], [0, 0, 0])
case("rotate", [[0, 0, 0], [1, 0, 0], [0, 1, 5]], 90, True)
case("scale", [[1, 2, 3]], [1, 1, 1])
case("close_polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 0, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 1e-13, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 1e-8, 0]], 1e-9, 1e-12)
case("close_polygon", [], 1e-9, 1e-12)

# helix
for r, p, t, res, ccw in ((1, 1, 1, 16, True), (2, -3, 2.5, 8, False), (1, 1, 0.1, 0, True),
                          (1.5, 2.5, 3, 1, True), (1, 1, 0, 4, True), (1, 1, -1, 4, True)):
    case("helix", r, p, t, res, ccw)
for _ in range(25):
    case("helix", RNG.uniform(0.1, 4), RNG.uniform(-3, 3), RNG.uniform(0, 5),
         RNG.randint(1, 40), RNG.random() < 0.5)


# --- mesh forms (upstream 702: TestCube/Extrude/Cylinder/Cone/Sphere/Torus/Sweep ...)
def rv(lo=-5.0, hi=5.0):
    return [RNG.uniform(lo, hi) for _ in range(3)]


def rpoly(n):
    return [[math.cos(i * math.tau / n) * RNG.uniform(0.5, 2), math.sin(i * math.tau / n) * RNG.uniform(0.5, 2), 0.0]
            for i in range(n)]


SQ = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
PATH = [[0, 0, 0], [0, 0, 1], [1, 0, 2], [1, 1, 3]]

case("cube", True)
case("cube", False)
for close in (True, False):
    for caps in (True, False):
        case("extrude", SQ, [[0, 0, 0], [0, 0, 1]], close, caps)
        case("extrude", SQ, PATH, close, caps)
        for _ in range(4):
            case("extrude", rpoly(RNG.randint(3, 8)), [rv() for _ in range(RNG.randint(2, 5))], close, caps)
case("extrude", SQ, [[0, 0, 0]], True, True)
case("extrude", SQ, [], True, True)
case("extrude", [], [[0, 0, 0], [1, 1, 1]], True, False)

for _ in range(30):
    pts = [rv() for _ in range(RNG.randint(2, 6))]
    case("partial_path_factors", pts)
    case("divide_path", pts, RNG.uniform(0.3, 4))
case("partial_path_factors", [[0, 0, 0], [0, 0, 0]])
case("partial_path_factors", [[0, 0, 0]])
case("divide_path", [[0, 0, 0], [3, 0, 0]], -0.5)
case("divide_path", [[0, 0, 0], [3, 0, 0]], 1.0)
case("divide_path", [[0, 0, 0], [0.1, 0, 0], [3, 0, 0]], 0.7)

for quads in (True, False):
    for caps in (True, False):
        case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 5]], 1.0, 0.5, 1.0, True, caps, quads)
        case("extrude_twist_scale", SQ, PATH, math.pi, 2.0, 0.0, True, caps, quads)
        for _ in range(4):
            case("extrude_twist_scale", rpoly(RNG.randint(3, 7)), [rv() for _ in range(RNG.randint(2, 4))],
                 RNG.uniform(-3, 3), RNG.uniform(0.2, 3), RNG.uniform(0.0, 3), RNG.random() < 0.5, caps, quads)
case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 0]], 1.0, 1.0, 0.0, True, False, True)

for _ in range(6):
    case("cylinder", RNG.randint(3, 20), RNG.uniform(0.2, 3), RNG.choice([None, RNG.uniform(0.2, 3), 0.0]),
         rv(), RNG.random() < 0.5)
case("cylinder", 16, 1.0, None, [0, 0, 1], True)
case("cylinder", 16, 1.0, 0.0, [0, 0, 1], False)
for _ in range(6):
    case("cone", RNG.randint(3, 20), RNG.uniform(0.2, 3), rv(), RNG.random() < 0.5)
case("cone", 16, 1.0, [0, 0, 1], True)
for fn in ("cylinder_2p", "cone_2p"):
    case(fn, 8, 1.0, [0, 0, 0], [0, 0, 1], True)
    case(fn, 8, 1.0, [0, 0, 0], [0, 0, -2], False)
    case(fn, 8, 1.0, [1, 2, 3], [1, 2, 3], True)
    case(fn, 8, 1.0, [0, 0, 0], [1, 1, 1], True)
    case(fn, 5, 2.0, [0, 0, 0], [3, 0, 0], True)
    for _ in range(6):
        case(fn, RNG.randint(3, 12), RNG.uniform(0.3, 2), rv(), rv(), RNG.random() < 0.5)

for _ in range(10):
    n = RNG.randint(3, 6)
    profs = [[[x + RNG.uniform(-1, 1), y + RNG.uniform(-1, 1), z0 + RNG.uniform(-.2, .2)] for x, y, _ in rpoly(n)]
             for z0 in range(RNG.randint(2, 4))]
    case("from_profiles_linear", profs, RNG.random() < 0.5, RNG.random() < 0.5, RNG.random() < 0.5)
case("from_profiles_linear", [], False, True, False)
case("from_profiles_linear", [SQ], True, True, True)

for _ in range(8):
    pts = [[RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.uniform(-3, 3)] for _ in range(RNG.randint(4, 8))]
    for method in ("chord", "uniform", "centripetal"):
        case("spline_interpolation", pts, 3, method, RNG.randint(1, 5))
case("spline_interpolation", [[0, 0, 0], [1, 1, 1]], 3, "chord", 4)
case("spline_interpolation", [[0, 0, 0], [1, 1, 1], [2, 0, 1], [3, 3, 3]], 2, "arc", 3)
profs4 = [[[x, y, z * 1.5 + 0.1 * x * z] for x, y, _ in rpoly(4)] for z in range(5)]
case("spline_interpolated_profiles", profs4, 2)
case("spline_interpolated_profiles", [SQ, SQ[:3]], 2)
case("spline_interpolated_profiles", [], 2)
for q in (True, False):
    case("from_profiles_spline", profs4, 3, True, q, True)
    case("from_profiles_spline", profs4[:3], 3, True, q, False)
    case("from_profiles_spline", profs4[:4], 2, False, q, False)

for caps in (True, False):
    case("rotation_form", 8, [[1, 0, 0], [1.5, 0, 1], [1, 0, 2]], math.tau, [0, 0, 1], caps)
    case("rotation_form", 6, [[0, 1, 0], [0, 2, 1]], math.pi, [1, 0, 0], caps)
    for _ in range(4):
        case("rotation_form", RNG.randint(3, 12), [rv() for _ in range(RNG.randint(2, 4))],
             RNG.uniform(0.5, 6.3), rv(), caps)
case("rotation_form", 2, SQ, math.tau, [1, 0, 0], False)
case("rotation_form", 4, SQ, math.tau, [0, 0, 0], False)

for q in (True, False):
    case("sphere", 16, 8, 1, q)
    case("sphere", 4, 4, 1.0, q)
    case("sphere", 7, 5, 2.5, q)
    for _ in range(3):
        case("sphere", RNG.randint(3, 14), RNG.randint(3, 12), RNG.uniform(0.2, 4), q)
case("sphere", 0, 8, 1, True)

case("torus", 16, 8, 1.0, 0.1, 0.0, math.tau, True)
case("torus", 4, 3, 1.0, 0.1, 0.0, math.tau, False)
case("torus", 8, 6, 2.0, 0.5, 0.0, math.pi, True)
case("torus", 8, 6, 2.0, 0.5, 0.0, math.pi, False)
case("torus", 8, 6, 2.0, 0.5, 1.0, 4.0, True)
case("torus", 8, 6, 2.0, 0.5, 4.0, 1.0, True)
case("torus", 0, 6, 2.0, 0.5, 0.0, math.tau, True)
case("torus", 4, 2, 2.0, 0.5, 0.0, math.tau, True)
case("torus", 4, 6, 0.0, 0.5, 0.0, math.tau, True)
case("torus", 4, 6, 2.0, 0.0, 0.0, math.tau, True)
case("torus", 4, 6, 1.0, 1.0, 0.0, math.tau, True)
case("torus", 4, 6, -2.0, -0.5, 0.0, math.tau, True)
for _ in range(6):
    case("torus", RNG.randint(1, 12), RNG.randint(3, 10), RNG.uniform(1, 3), RNG.uniform(0.1, 0.9),
         RNG.uniform(-7, 7), RNG.uniform(-7, 7), RNG.random() < 0.5)

# reference frames, sweep
FRAME0 = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
for h in ([1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, -1], [1, 1, 1], [0, 0, 0], [1e-3, 0, 5.0]):
    case("reference_frame_z", h, [1, 2, 3])
    case("make_next_reference_frame", FRAME0, h, [1, 2, 3])
    case("reference_frame_ext", FRAME0, [1, 2, 3])
case("reference_frame_ext", [[0, 1, 0], [1, 0, 0], [0, 0, 1], [0, 0, 0]], [0, 0, 0])
case("reference_frame_ext", [[0, 0, 1], [0, 1, 0], [1, 0, 0], [0, 0, 0]], [0, 0, 0])
case("reference_frame_ext", [[1, 0, 0], [0, 0, 1], [0, 1, 0], [0, 0, 0]], [0, 0, 0])
for _ in range(15):
    case("reference_frame_z", rv(), rv())
    h = rv()
    frame = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
    case("make_next_reference_frame", frame, h, rv())

SWEEP_PROFILE = [[0.5, 0, 0], [0.5, 0.5, 0], [-0.5, 0.5, 0], [-0.5, 0, 0]]
for path in ([[0, 0, 0], [0, 0, 5]], [[0, 0, 0], [3, 0, 0], [3, 3, 0]], [[0, 0, 0], [0, 0, 3], [0, 3, 3], [3, 3, 3]],
             [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[0, 0, 0], [0, 0, 1], [0, 0, -1]], [[0, 0, 0]], [], [[0, 0, 0], [0, 0, 0]],
             [[0, 0, 0], [1, 1, 1], [2, 3, 5], [4, 4, 4]]):
    case("sweep_profile", SWEEP_PROFILE, path)
    case("debug_sweep_profiles", SWEEP_PROFILE, path, True)
    for q, caps in ((True, True), (False, False)):
        case("sweep", SWEEP_PROFILE, path, True, q, caps)
for _ in range(8):
    case("sweep", rpoly(RNG.randint(3, 6)), [rv() for _ in range(RNG.randint(2, 5))], RNG.random() < 0.5,
         RNG.random() < 0.5, RNG.random() < 0.5)
case("connection_faces", SQ, [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], True)
case("connection_faces", SQ, [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], False)
case("connection_faces", SQ, SQ[:3], True)


def ucs_json(u):
    return [v3(u.ux), v3(u.uy), v3(u.uz), v3(u.origin)]


def mk_ucs(f):
    from ezdxf.math import UCS
    return UCS(origin=Vec3(f[3]), ux=Vec3(f[0]), uy=Vec3(f[1]), uz=Vec3(f[2]))


def vl(vs):
    return Vec3.list(vs)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return _dispatch(fn, a)
    except NotImplementedError:
        raise
    except Exception as e:  # noqa: BLE001 - the exception type name is the contract
        return {"error": type(e).__name__}


def _dispatch(fn, a):
    if fn == "circle":
        return vlist(forms.circle(*a))
    if fn == "ellipse":
        return vlist(forms.ellipse(*a))
    if fn == "euler_spiral":
        return vlist(forms.euler_spiral(*a))
    if fn in ("square", "box", "open_arrow", "arrow2"):
        return vlist(getattr(forms, fn)(*a))
    if fn in ("ngon", "star", "gear"):
        return vlist(getattr(forms, fn)(*a))
    if fn == "turtle":
        cmds, start, angle = a
        return [[v.x, v.y] for v in forms.turtle(cmds, Vec2(*start), angle)]
    if fn == "translate":
        return vlist(forms.translate(a[0], a[1]))
    if fn == "rotate":
        return vlist(forms.rotate(a[0], a[1], a[2]))
    if fn == "scale":
        return vlist(forms.scale(a[0], a[1]))
    if fn == "close_polygon":
        return vlist(forms.close_polygon([Vec3(v) for v in a[0]], a[1], a[2]))
    if fn == "helix":
        return vlist(forms.helix(*a))
    return _dispatch_mesh(fn, a)


def _dispatch_mesh(fn, a):
    if fn == "cube":
        return mesh(forms.cube(*a))
    if fn == "extrude":
        return mesh(forms.extrude(vl(a[0]), vl(a[1]), a[2], a[3]))
    if fn == "partial_path_factors":
        return forms._partial_path_factors(vl(a[0]))
    if fn == "divide_path":
        return vlist(forms._divide_path_into_steps(vl(a[0]), a[1]))
    if fn == "extrude_twist_scale":
        p, path, twist, scale, step, close, caps, quads = a
        return mesh(forms.extrude_twist_scale(vl(p), vl(path), twist=twist, scale=scale, step_size=step,
                                              close=close, caps=caps, quads=quads))
    if fn == "cylinder":
        count, radius, top_radius, top_center, caps = a
        return mesh(forms.cylinder(count, radius, top_radius, top_center, caps=caps))
    if fn == "cone":
        return mesh(forms.cone(a[0], a[1], a[2], caps=a[3]))
    if fn in ("cylinder_2p", "cone_2p"):
        return mesh(getattr(forms, fn)(a[0], a[1], a[2], a[3], caps=a[4]))
    if fn == "from_profiles_linear":
        return mesh(forms.from_profiles_linear([vl(p) for p in a[0]], close=a[1], quads=a[2], caps=a[3]))
    if fn == "spline_interpolation":
        return vlist(forms.spline_interpolation(vl(a[0]), a[1], a[2], a[3]))
    if fn == "spline_interpolated_profiles":
        return [vlist(p) for p in forms.spline_interpolated_profiles([vl(p) for p in a[0]], a[1])]
    if fn == "from_profiles_spline":
        return mesh(forms.from_profiles_spline([vl(p) for p in a[0]], a[1], close=a[2], quads=a[3], caps=a[4]))
    if fn == "rotation_form":
        return mesh(forms.rotation_form(a[0], vl(a[1]), a[2], a[3], caps=a[4]))
    if fn == "sphere":
        return mesh(forms.sphere(a[0], a[1], a[2], quads=a[3]))
    if fn == "torus":
        return mesh(forms.torus(*a[:6], caps=a[6]))
    if fn == "reference_frame_z":
        return ucs_json(forms.reference_frame_z(Vec3(a[0]), Vec3(a[1])))
    if fn == "reference_frame_ext":
        return ucs_json(forms.reference_frame_ext(mk_ucs(a[0]), Vec3(a[1])))
    if fn == "make_next_reference_frame":
        return ucs_json(forms.make_next_reference_frame(mk_ucs(a[0]), Vec3(a[1]), Vec3(a[2])))
    if fn == "sweep_profile":
        return [vlist(p) for p in forms.sweep_profile(a[0], a[1])]
    if fn == "debug_sweep_profiles":
        return [vlist(p) for p in forms.debug_sweep_profiles(vl(a[0]), vl(a[1]), a[2])]
    if fn == "sweep":
        return mesh(forms.sweep(a[0], a[1], close=a[2], quads=a[3], caps=a[4]))
    if fn == "connection_faces":
        return [vlist(f) for f in forms.connection_faces(vl(a[0]), vl(a[1]), a[2])]
    raise NotImplementedError(fn)


# The spline forms go through the dxf-math global interpolation (dense linear
# solve); Rust and the numpy/Python solver differ at 1e-16 level, so exact
# bit parity is unattainable there. Structure (faces/lengths/errors) stays exact.
APPROX = {"spline_interpolation", "spline_interpolated_profiles", "from_profiles_spline"}


def _close(a, b) -> bool:
    if isinstance(a, dict) and isinstance(b, dict):
        if a.keys() != b.keys():
            return False
        return all(k == "faces" and a[k] == b[k] or k != "faces" and _close(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(_close(x, y) for x, y in zip(a, b))
    if isinstance(a, float) and isinstance(b, float):
        return math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-9)
    return a == b


def test_forms_parity(tmp_path):
    exact = [c for c in CASES if c["fn"] not in APPROX]
    approx = [c for c in CASES if c["fn"] in APPROX]
    assert_parity(exact, python_expected, tmp_path, "dxf-render", "render_runner")
    actual = run_rust_runner(approx, tmp_path, "dxf-render", "render_runner")
    bad = [c["id"] for c in approx if not _close(python_expected(c), actual[c["id"]])]
    assert not bad, bad
