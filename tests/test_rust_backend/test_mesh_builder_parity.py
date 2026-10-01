# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.render.mesh (pure topology/geometry) against Rust. Python is the oracle.

Builders cross as op-scripts: ``["script", [op, ...]]``. Each op either mutates the
current mesh or appends a result to the output list. The case value is the output
list, or ``{"error": <PythonExceptionTypeName>}`` when any op raises.
Meshes cross as {vertices, faces}. Unordered dict/set results are sorted here.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Matrix44, Vec3, BoundingBox
from ezdxf.render import forms, mesh as M

from ._bridge import assert_parity

CASES: list[dict] = []
RNG = random.Random(703)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def script(*ops) -> None:
    case("script", list(ops))


def v3(v) -> list[float]:
    v = Vec3(v)
    return [v.x, v.y, v.z]


def vl(vs) -> list:
    return [v3(v) for v in vs]


def mesh_json(m) -> dict:
    return {"vertices": vl(m.vertices), "faces": [list(f) for f in m.faces]}


def rv(lo=-5.0, hi=5.0) -> list[float]:
    return [RNG.uniform(lo, hi) for _ in range(3)]


# ---- Python oracle interpreter ------------------------------------------------


def _mk(kind, precision):
    if kind == "merger":
        return M.MeshVertexMerger(precision=precision)
    if kind == "average":
        return M.MeshAverageVertexMerger(precision=precision)
    return M.MeshTransformer()


def _tt(m):
    """Plain copy, like Rust `copy_plain` / MeshTransformer.from_builder."""
    return M.MeshTransformer.from_builder(m)


def _fod_json(fod, mesh, want_out):
    ids = {id(f): i for i, f in enumerate(mesh.faces)}
    d = {
        "count": list(fod.count),
        "manifold": fod.is_manifold,
        "uniform": fod.has_uniform_face_normals,
        "reachable": fod.all_reachable,
        "closed": fod.is_closed_surface,
        "forward": [ids[k] for k in fod.forward],
        "backward": [ids[k] for k in fod.backward],
    }
    if want_out:
        d["outwards"] = fod.is_reference_face_pointing_outwards()
    return d


def _diag_json(m):
    d = m.diagnose()
    return {
        "n_vertices": d.n_vertices,
        "n_faces": d.n_faces,
        "n_edges": d.n_edges,
        "euler": d.euler_characteristic,
        "balance_broken": d.is_edge_balance_broken,
        "manifold": d.is_manifold,
        "closed": d.is_closed_surface,
        "total_edges": d.total_edge_count(),
        "edges": sorted([list(e) for e in d.unique_edges()]),
        "stats": sorted([[a, b, s.count, s.balance] for (a, b), s in d.edge_stats.items()]),
        "estimate": d.estimate_face_normals_direction(),
        "nonplanar": d.has_non_planar_faces(),
        "volume": d.volume(),
        "area": d.surface_area(),
        "centroid": v3(d.centroid()),
        "normals": vl(d.face_normals),
    }


def py_script(ops):
    m = None
    out: list = []
    for op in ops:
        n, a = op[0], op[1:]
        if n == "new":
            m = _mk(a[0], a[1])
        elif n == "form":
            m = getattr(forms, a[0])(*a[1:])
        elif n == "cube":
            m = forms.cube(a[0])
        elif n == "set":
            m = M.MeshTransformer()
            m.vertices = [Vec3(v) for v in a[0]]
            m.faces = [tuple(f) for f in a[1]]
        elif n == "add_face":
            m.add_face(a[0])
        elif n == "add_vertices":
            out.append(list(m.add_vertices(a[0])))
        elif n == "add_mesh":
            m.add_mesh(vertices=[Vec3(v) for v in a[0]] if a[0] is not None else None, faces=a[1])
        elif n == "add_other":
            other = forms.cube(a[0])
            if a[1]:
                other.translate(*a[1])
            m.add_mesh(mesh=other)
        elif n == "from_builder":
            m = _mk(a[0], a[1]).from_builder(m) if a[0] != "plain" else M.MeshTransformer.from_builder(m)
        elif n == "transform":
            m.transform(Matrix44(a[0]))
        elif n == "translate":
            m.translate(*a[0])
        elif n == "scale":
            m.scale(*a[0])
        elif n == "scale_uniform":
            m.scale_uniform(a[0])
        elif n == "rotate_x":
            m.rotate_x(a[0])
        elif n == "rotate_y":
            m.rotate_y(a[0])
        elif n == "rotate_z":
            m.rotate_z(a[0])
        elif n == "rotate_axis":
            m.rotate_axis(a[0], a[1])
        elif n == "flip":
            m.flip_normals()
        elif n == "normalize_faces":
            m.normalize_faces()
        elif n == "optimize":
            m = m.optimize_vertices(a[0])
        elif n == "subdivide":
            m = m.subdivide(a[0], a[1])
        elif n == "merge_coplanar":
            m = m.merge_coplanar_faces(a[0])
        elif n == "mesh_tessellation":
            m = m.mesh_tessellation(a[0])
        elif n == "unify_ref":
            m = m.unify_face_normals_by_reference(a[0], force_outwards=a[1])
        elif n == "unify_majority":
            m = m.unify_face_normals()
        elif n == "normalize_mesh":
            m = M.normalize_mesh(m)
        elif n == "emit":
            out.append(mesh_json(m))
        elif n == "separate":
            out.append([mesh_json(s) for s in m.separate_meshes()])
        elif n == "separate_pick":
            m = m.separate_meshes()[a[0]]
        elif n == "bbox":
            b = m.bbox()
            out.append([v3(b.extmin), v3(b.extmax)] if b.has_data else None)
        elif n == "face_vertices":
            out.append(vl(m.get_face_vertices(a[0])))
        elif n == "face_normal":
            out.append(v3(m.get_face_normal(a[0])))
        elif n == "face_normals":
            out.append(vl(m.face_normals()))
        elif n == "tessellation":
            out.append([vl(f) for f in m.tessellation(a[0])])
        elif n == "subdivide_ngons":
            out.append([vl(f) for f in m.subdivide_ngons(a[0])])
        elif n == "index":
            out.append(m.index(a[0]))
        elif n == "ledger_len":
            out.append(len(m.ledger))
        elif n == "diag":
            out.append(_diag_json(m))
        elif n == "fod":
            out.append(_fod_json(m.face_orientation_detector(a[0]), m, a[1]))
        elif n == "has_nonplanar":
            out.append(m.diagnose().has_non_planar_faces())
        elif n == "after_transform":
            out.append(M.face_normals_after_transformation(Matrix44(a[0])))
        else:
            raise NotImplementedError(n)
    return out


# ---- free-function cases ---------------------------------------------------------


def py_free(fn, a):
    if fn == "script":
        return py_script(a[0])
    if fn == "merge_connected_paths":
        return list(M.merge_connected_paths(a[0], a[1]))
    if fn == "merge_full_patch":
        return list(M.merge_full_patch(a[0], a[1]))
    if fn == "remove_colinear":
        return vl(M.remove_colinear_face_vertices([Vec3(v) for v in a[0]]))
    if fn == "edge_stats":
        st = M.get_edge_stats(a[0])
        return sorted([k[0], k[1], s.count, s.balance] for k, s in st.items())
    if fn == "all_edges":
        return [list(e) for e in M.all_edges(a[0])]
    if fn == "open_faces":
        return [list(f) for f in M.open_faces(a[0])]
    if fn == "normalize_faces":
        return [list(f) for f in M.normalize_faces(a[0], close=a[1])]
    if fn == "volume6":
        return M.volume6(*(Vec3(v) for v in a))
    if fn == "area_3d":
        return M.area_3d([Vec3(v) for v in a[0]])
    if fn == "estimate":
        return M.estimate_face_normals_direction([Vec3(v) for v in a[0]], a[1])
    if fn == "away":
        return M.have_away_pointing_normals([Vec3(v) for v in a[0]], [Vec3(v) for v in a[1]])
    raise NotImplementedError(fn)


# ---- cases --------------------------------------------------------------------------

# test_vertex_merger_* / test_average_vertex_merger_* (upstream 703)
SQ = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
script(["new", "merger", 6], ["add_vertices", SQ], ["add_vertices", [[1, 1, 0], [2, 2, 2]]],
       ["index", [1, 1, 0]], ["ledger_len"], ["emit"])
script(["new", "merger", 6], ["add_vertices", SQ], ["index", [5, 5, 5]])
script(["new", "average", 6], ["add_vertices", SQ], ["add_vertices", [[1, 1, 0.5], [2, 2, 2]]],
       ["index", [1, 1, 0]], ["emit"])
script(["new", "average", 6], ["add_vertices", SQ], ["index", [5, 5, 5]])
for prec in (0, 1, 3, 6, 9):
    for kind in ("merger", "average"):
        for _ in range(8):
            base = [rv(-2, 2) for _ in range(4)]
            pts = base + [[c + RNG.uniform(-1, 1) * 10 ** -prec for c in b] for b in base] + [rv(-2, 2)]
            script(["new", kind, prec], ["add_vertices", pts], ["add_vertices", pts[:3]], ["emit"],
                   ["index", pts[1]])
# exact binary ties (Python round is half-even on the decimal repr)
script(["new", "merger", 0], ["add_vertices", [[0.5, 1.5, 2.5], [3.5, -0.5, -1.5], [0.4, 1.4, 2.4]]], ["emit"])
script(["new", "merger", 2], ["add_vertices", [[0.125, 0.375, 0.625], [0.12, 0.38, 0.62]]], ["emit"])
# -0.0 vs 0.0 key equality, tiny values rounding to zero, halfway rounding
script(["new", "merger", 6], ["add_vertices", [[0.0, 0.0, 0.0], [-0.0, -0.0, -0.0], [1e-9, -1e-9, 0], [2.675, 0, 0],
                                              [2.6750004, 0, 0], [0.0000005, 0, 0], [0.0000015, 0, 0]]], ["emit"])
script(["new", "average", 2], ["add_vertices", [[0.004, 0, 0], [0.0049, 0, 0], [0.0051, 0, 0], [0.006, 0.1, 0.2]]], ["emit"])

# test_mesh_builder / test_vertex_merger (add_mesh, open faces)
script(["new", "plain", 6], ["add_mesh", SQ, [[0, 1, 2, 3, 0], [0, 1], [3, 2, 1]]], ["emit"])
script(["new", "plain", 6], ["add_mesh", None, [[0, 1, 2]]])
script(["new", "plain", 6], ["add_mesh", SQ, [[0, 1, 9]]])
script(["new", "merger", 6], ["add_mesh", SQ, [[0, 1, 2, 3]]], ["add_mesh", SQ, [[0, 1, 2, 3]]], ["emit"])
script(["new", "plain", 6], ["add_face", SQ], ["add_face", SQ[:3]], ["emit"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["emit"])
script(["cube", False], ["new", "merger", 6], ["add_other", False, None], ["add_other", False, [1, 0, 0]], ["emit"])
script(["cube", True], ["from_builder", "merger", 6], ["emit"])
script(["cube", True], ["from_builder", "average", 6], ["emit"])
script(["cube", True], ["from_builder", "plain", 6], ["emit"])

# test_has_none_planar_faces, test_scale_mesh, test_rotate_x, test_mesh_bounding_box
script(["new", "plain", 6], ["add_face", [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 1]]], ["has_nonplanar"])
script(["cube", True], ["has_nonplanar"])
script(["new", "plain", 6], ["bbox"])
script(["cube", False], ["bbox"], ["scale", [2, 3, 4]], ["bbox"], ["emit"])
script(["cube", True], ["rotate_x", math.pi / 2], ["emit"])
script(["cube", True], ["rotate_y", 0.7], ["rotate_z", -1.3], ["emit"])
for _ in range(12):
    script(["cube", RNG.random() < 0.5], ["scale", rv(-2, 2)], ["scale_uniform", RNG.uniform(-2, 2)],
           ["translate", rv()], ["rotate_x", RNG.uniform(-7, 7)],
           ["rotate_y", RNG.uniform(-7, 7)], ["rotate_z", RNG.uniform(-7, 7)],
           ["rotate_axis", rv(0.1, 2), RNG.uniform(-7, 7)], ["bbox"], ["emit"])
script(["cube", True], ["rotate_axis", [0, 0, 0], 1.0])
script(["cube", True], ["transform", [RNG.uniform(-2, 2) for _ in range(16)]], ["emit"])
for _ in range(5):
    script(["cube", True], ["transform", [RNG.uniform(-2, 2) for _ in range(16)]], ["emit"], ["diag"])

# test_get_face_vertices / test_index_error / test_get_face_normal / TestNormals
script(["cube", True], ["face_vertices", 0], ["face_vertices", 5], ["face_normal", 0], ["face_normals"])
script(["cube", True], ["face_vertices", 6])
script(["cube", True], ["face_normal", 6])
script(["new", "plain", 6], ["add_face", [[0, 0, 0], [1, 0, 0], [2, 0, 0]]], ["face_normal", 0], ["face_normals"])
script(["set", [[0, 0, 0], [1, 0, 0]], [[0, 1]]], ["face_normals"], ["face_normal", 0])
script(["set", SQ, [[0, 1, 2, 7]]], ["face_normals"])

# TestMeshDiagnose
script(["new", "plain", 6], ["diag"])
script(["new", "plain", 6], ["add_face", SQ], ["diag"])
script(["cube", True], ["diag"])
script(["cube", False], ["rotate_x", 0.3], ["translate", [5, 4, 3]], ["diag"])
cube_f = [[0, 3, 2, 1], [1, 2, 6, 5], [3, 7, 6, 2], [0, 4, 7, 3], [0, 1, 5, 4], [4, 5, 6, 7]]
CV = [[-.5, -.5, -.5], [.5, -.5, -.5], [.5, .5, -.5], [-.5, .5, -.5], [-.5, -.5, .5], [.5, -.5, .5], [.5, .5, .5], [-.5, .5, .5]]
script(["set", CV, [list(reversed(f)) for f in cube_f[:1]] + cube_f[1:]], ["diag"])   # one reversed face
script(["set", CV, cube_f + [cube_f[0]]], ["diag"])                                  # doubled face
script(["set", CV, [f[:] + [f[0]] for f in cube_f]], ["diag"])                       # closed faces
script(["set", CV, [[0, 3, 2, 1, 1], [1, 2, 6, 5, 5, 1]] + cube_f[2:]], ["diag"])
script(["cube", True], ["flip"], ["diag"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["diag"])
script(["cube", True], ["add_other", True, [0.5, 0.5, 0.5]], ["diag"])
# separated faces cube (not watertight)
sep = M.MeshTransformer()
for f in forms.cube().faces_as_vertices():
    sep.add_face(f)
script(["set", vl(sep.vertices), [list(f) for f in sep.faces]], ["diag"])
# non-manifold cube: extra face on an edge
script(["set", CV + [[0, 0, -1.5]], cube_f + [[0, 1, 8]]], ["diag"])

# volume / surface area / centroid
script(["cube", True], ["scale", [2, 3, 4]], ["translate", [5, -3, 2]], ["diag"])
script(["cube", True], ["flip"], ["scale", [2, 3, 4]], ["diag"])
script(["new", "plain", 6], ["add_face", SQ], ["diag"])
script(["cube", True], ["add_other", True, [4, 0, 0]], ["diag"])
for _ in range(6):
    script(["cube", RNG.random() < 0.5], ["scale", [RNG.uniform(.5, 3) for _ in range(3)]], ["rotate_axis", rv(0.1, 2), RNG.uniform(-4, 4)],
           ["translate", rv(-10, 10)], ["diag"])

# test_volume6 / estimate / area_3d / have_away_pointing_normals
for _ in range(20):
    case("volume6", rv(), rv(), rv())
case("volume6", [1, 0, 0], [0, 1, 0], [0, 0, 1])
for _ in range(20):
    pts = [rv() for _ in range(RNG.randint(3, 7))]
    case("area_3d", pts)
case("area_3d", [[0, 0, 0], [1, 0, 0], [2, 0, 0]])
case("area_3d", [[0, 0, 0], [1, 0, 0]])
case("area_3d", [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 0]])
case("estimate", [], [])
case("estimate", CV, cube_f)
case("estimate", CV, [[0, 1], [0, 1, 99], [0, 0, 0]])
case("estimate", CV, [list(reversed(f)) for f in cube_f])
for _ in range(6):
    case("estimate", [rv() for _ in range(8)], [[RNG.randrange(8) for _ in range(RNG.randint(3, 5))] for _ in range(6)])
for _ in range(10):
    case("away", [rv() for _ in range(4)], [rv() for _ in range(4)])
case("away", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], [[0, 0, 1], [0, 1, 1], [1, 1, 1]])
case("away", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[0, 0, 1], [0, 1, 1], [1, 1, 1]])

# test_check_face_normals_after_transformation
for sx, sy, sz in ((1, 1, 1), (-1, 1, 1), (1, -1, 1), (1, 1, -1), (-1, -1, 1), (-1, -1, -1), (2, 0.5, -3)):
    m = Matrix44.scale(sx, sy, sz)
    script(["after_transform", list(m)])
for _ in range(10):
    script(["after_transform", [RNG.uniform(-2, 2) for _ in range(16)]])

# TestMergeConnectedPaths
P = [0, 1, 2, 3]
case("merge_connected_paths", [0, 1, 2, 3], [4, 5, 6, 7])
case("merge_connected_paths", [0, 1, 2, 3], [3, 2, 4, 5])
case("merge_connected_paths", [0, 1, 2, 3], [2, 1, 4, 5])
case("merge_connected_paths", [0, 1, 2, 3], [1, 0, 4, 5])
case("merge_connected_paths", [0, 1, 2, 3], [3, 2, 1, 0])
case("merge_connected_paths", [0, 1, 2, 3], [2, 3, 4, 5])
case("merge_connected_paths", [0, 1, 2, 3], [3, 4, 5, 6])
case("merge_connected_paths", [0, 1, 2, 3, 4], [4, 3, 5, 6])
case("merge_connected_paths", [0, 1, 2], [2, 1, 3])
case("merge_connected_paths", [0, 1, 2, 3, 4, 5], [3, 2, 6, 7, 8, 9])
case("merge_connected_paths", [0, 1, 2, 3], [6, 7, 2, 1])
case("merge_connected_paths", [0, 1, 2, 3], [])
for _ in range(60):
    case("merge_connected_paths", RNG.sample(range(8), RNG.randint(3, 6)), RNG.sample(range(8), RNG.randint(3, 6)))
# TestMergeFullPatch
for seg in range(3, 12):
    case("merge_full_patch", list(range(seg)), [0, 1, 2])
    case("merge_full_patch", list(range(seg)), list(range(seg)))
case("merge_full_patch", [0, 1, 2, 3, 4, 5], [5, 0, 1, 6])
for _ in range(30):
    case("merge_full_patch", RNG.sample(range(9), RNG.randint(3, 7)), RNG.sample(range(9), RNG.randint(3, 6)))

# TestRemoveColinearVertices
LIN = [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]]
case("remove_colinear", [])
case("remove_colinear", [[0, 0, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0]])
case("remove_colinear", [[0, 0, 0], [0, 0, 0], [0, 0, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0], [1, 0, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0], [1, 1, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]])
case("remove_colinear", LIN)
case("remove_colinear", LIN + [[3, 3, 0], [0, 3, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [3, 1, 0], [3, 2, 0], [3, 3, 0], [2, 3, 0], [1, 3, 0], [0, 3, 0], [0, 2, 0], [0, 1, 0]])
case("remove_colinear", [[0, 0, 0], [1, 0, 0], [0.5, 0, 0]])
case("remove_colinear", [[0, 0, 0], [0, 0, 0], [1, 0, 0], [2, 0, 0]])
for _ in range(40):
    n = RNG.randint(3, 9)
    case("remove_colinear", [[float(RNG.randint(0, 3)), float(RNG.randint(0, 3)), 0.0] for _ in range(n)])

# TestGetEdgeStats / all_edges / open_faces / normalize_faces
case("all_edges", cube_f)
case("all_edges", [[0, 1, 2, 0], [3, 4]])
case("edge_stats", cube_f)
case("edge_stats", [list(reversed(f)) for f in cube_f])
case("edge_stats", [cube_f[0], list(reversed(cube_f[0]))])
case("edge_stats", [[0, 1, 2], [0, 1, 2]])
case("edge_stats", [[0, 1, 2], [2, 1, 0], [0, 1, 3]])
case("edge_stats", cube_f[:3])
for _ in range(20):
    case("edge_stats", [[RNG.randrange(6) for _ in range(RNG.randint(2, 5))] for _ in range(RNG.randint(1, 6))])
case("open_faces", [[0, 1, 2, 0], [0, 1], [0, 1, 2], []])
case("normalize_faces", [[0, 0, 1, 1, 2, 2, 0], [0, 0, 0], [1, 2, 2], [0, 1, 2, 3]], False)
case("normalize_faces", [[0, 0, 1, 1, 2, 2, 0], [0, 0, 0], [1, 2, 2], [0, 1, 2, 3]], True)
script(["set", SQ, [[0, 0, 1, 1, 2, 3, 3], [0, 1, 1]]], ["normalize_faces"], ["emit"])
script(["cube", True], ["flip"], ["emit"])

# TestSeparateMeshes
script(["cube", True], ["separate"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["separate"])
script(["cube", True], ["add_other", True, [0.5, 0.5, 0.5]], ["separate"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["add_other", True, [0, 4, 0]], ["add_other", True, [3, 0, 0]], ["separate"])
script(["new", "plain", 6], ["separate"])
script(["new", "plain", 6], ["add_face", SQ], ["add_face", [[5, 5, 5], [6, 5, 5], [6, 6, 5]]], ["add_face", SQ], ["separate"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["separate_pick", 1], ["emit"])
for _ in range(8):
    s = ["cube", True]
    ops = [s]
    for _ in range(RNG.randint(1, 4)):
        ops.append(["add_other", True, [RNG.choice([0, 1, 3, 5]), RNG.choice([0, 1, 3]), 0]])
    ops.append(["separate"])
    script(*ops)

# test_mesh_subdivide / tessellation / test_concave_mesh_tessellation / subdivide_ngons
for lvl in (0, 1, 2, 3, 9):
    for quads in (True, False):
        if lvl < 4:
            script(["cube", True], ["subdivide", lvl, quads], ["emit"])
        else:
            script(["new", "plain", 6], ["add_face", SQ], ["subdivide", lvl, quads], ["emit"])
script(["new", "plain", 6], ["add_face", SQ[:3]], ["subdivide", 2, False], ["emit"])
script(["set", SQ, [[0, 1]]], ["subdivide", 1, True])
script(["cube", True], ["tessellation", 3], ["tessellation", 4], ["tessellation", 6])
script(["cube", True], ["mesh_tessellation", 3], ["emit"])
script(["cube", True], ["subdivide_ngons", 3], ["subdivide_ngons", 4])
CONC = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [2, 1, 0], [0, 4, 0]]
script(["new", "plain", 6], ["add_face", CONC], ["tessellation", 3], ["tessellation", 5], ["subdivide_ngons", 3], ["mesh_tessellation", 3], ["emit"])
script(["new", "plain", 6], ["add_face", CONC], ["mesh_tessellation", 4], ["emit"])
for _ in range(6):
    n = RNG.randint(5, 10)
    ring = [[math.cos(2 * math.pi * i / n) * RNG.uniform(1, 2), math.sin(2 * math.pi * i / n) * RNG.uniform(1, 2), 0.3] for i in range(n)]
    script(["new", "plain", 6], ["add_face", ring], ["rotate_axis", rv(0.1, 2), RNG.uniform(-3, 3)],
           ["tessellation", 3], ["subdivide_ngons", 4], ["mesh_tessellation", 3], ["emit"], ["diag"])
script(["new", "plain", 6], ["add_face", [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]]], ["tessellation", 3])

# optimize_vertices / merge_coplanar_faces (test_merge_coplanar_faces, test_merge_disk, two passes)
script(["cube", True], ["add_other", True, None], ["optimize", 6], ["emit"], ["diag"])
script(["set", SQ + SQ, [[0, 1, 2, 3, 0], [4, 5, 6, 7], [4, 5]]], ["optimize", 6], ["emit"])
for prec in (0, 2, 4):
    script(["cube", True], ["scale", [1.003, 1.0004, 0.9999]], ["optimize", prec], ["emit"])
script(["cube", True], ["merge_coplanar", 1], ["emit"])
script(["cube", True], ["subdivide", 1, True], ["merge_coplanar", 1], ["emit"])
script(["cube", True], ["subdivide", 2, True], ["merge_coplanar", 1], ["emit"], ["merge_coplanar", 1], ["emit"])
script(["cube", True], ["subdivide", 1, False], ["merge_coplanar", 2], ["emit"])
script(["cube", True], ["subdivide", 1, False], ["merge_coplanar", 0], ["emit"])
script(["cube", True], ["subdivide", 1, True], ["rotate_axis", [1, 2, 3], 0.4], ["merge_coplanar", 2], ["emit"], ["diag"])
script(["set", SQ, [[0, 1]]], ["merge_coplanar", 1])
script(["set", SQ + [[2, 0, 0], [2, 1, 0]], [[0, 1, 2, 3], [1, 4, 5, 2]]], ["merge_coplanar", 1], ["emit"])
script(["set", SQ + [[2, 0, 0], [2, 1, 0]], [[0, 1, 2, 3], [1, 4, 5, 2], [0, 0, 0], [0, 1, 2]]], ["merge_coplanar", 1], ["emit"])
script(["set", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[0, 1, 2], [2, 1, 0]]], ["merge_coplanar", 1], ["emit"])

# TestFaceOrientationDetector / unify normals
script(["cube", True], ["fod", 0, True])
script(["cube", True], ["fod", 3, True])
script(["cube", True], ["fod", 6, False])
script(["cube", True], ["flip"], ["fod", 0, True])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["fod", 0, False])
script(["set", CV, [list(reversed(cube_f[0]))] + cube_f[1:]], ["fod", 0, False], ["fod", 1, False])
script(["set", CV, [list(reversed(f)) if i in (0, 2, 3) else f for i, f in enumerate(cube_f)]], ["fod", 1, False])
script(["set", CV + [[0, 0, -1.5]], cube_f + [[0, 1, 8]]], ["fod", 0, False])
script(["set", SQ, [[0, 1, 2, 3]]], ["fod", 0, False])
script(["new", "plain", 6], ["fod", 0, False])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["fod", 7, False])
script(["set", CV, cube_f[:5]], ["fod", 0, False])
# unify
script(["set", CV, [list(reversed(f)) if i in (1, 4) else f for i, f in enumerate(cube_f)]], ["unify_ref", 0, False], ["emit"])
script(["set", CV, [list(reversed(f)) if i in (1, 4) else f for i, f in enumerate(cube_f)]], ["unify_ref", 1, False], ["emit"])
script(["set", CV, [list(reversed(f)) if i in (1, 4) else f for i, f in enumerate(cube_f)]], ["unify_ref", 1, True], ["emit"])
script(["set", CV, [list(reversed(f)) for f in cube_f]], ["unify_ref", 0, True], ["emit"])
script(["cube", True], ["unify_ref", 0, True], ["emit"])
script(["cube", True], ["flip"], ["unify_ref", 0, True], ["emit"])
script(["cube", True], ["unify_ref", 9, False])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["unify_ref", 0, False])
script(["set", CV + [[0, 0, -1.5]], cube_f + [[0, 1, 8]]], ["unify_ref", 0, False])
script(["set", CV, [list(reversed(f)) if i in (0, 1, 4) else f for i, f in enumerate(cube_f)]], ["unify_majority"], ["emit"])
script(["set", CV, [list(reversed(f)) if i in (0, 1, 2) else f for i, f in enumerate(cube_f)]], ["unify_majority"], ["emit"])
script(["set", CV, [list(reversed(f)) if i in (0, 1, 2, 5) else f for i, f in enumerate(cube_f)]], ["unify_majority"], ["emit"])
script(["cube", True], ["unify_majority"], ["emit"])
script(["new", "plain", 6], ["unify_majority"])
for _ in range(10):
    flips = {i for i in range(6) if RNG.random() < 0.5}
    f = [list(reversed(x)) if i in flips else x for i, x in enumerate(cube_f)]
    script(["set", CV, f], ["unify_majority"], ["emit"], ["diag"])
    script(["set", CV, f], ["unify_ref", RNG.randrange(6), RNG.random() < 0.5], ["emit"])
# normalize_mesh
script(["cube", True], ["normalize_mesh"], ["emit"])
script(["cube", True], ["flip"], ["normalize_mesh"], ["emit"])
script(["cube", True], ["add_other", True, [3, 0, 0]], ["normalize_mesh"], ["emit"])
script(["set", CV, [list(reversed(f)) if i in (1, 4) else f + [f[0]] for i, f in enumerate(cube_f)]], ["normalize_mesh"], ["emit"])
script(["set", CV + [[0, 0, -1.5]], cube_f + [[0, 1, 8]]], ["normalize_mesh"])
script(["set", SQ + SQ, [[0, 1, 2, 3], [4, 5, 6, 7]]], ["normalize_mesh"], ["emit"])
script(["set", SQ, [[0, 1, 2, 3], [3, 2, 1, 0]]], ["normalize_mesh"], ["emit"])


def python_expected(c: dict):
    try:
        return py_free(c["fn"], c["args"])
    except NotImplementedError:
        raise
    except (ValueError, TypeError, IndexError, ZeroDivisionError, M.MeshBuilderError) as e:
        return {"error": type(e).__name__}


def test_mesh_builder_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-render", "render_runner")
