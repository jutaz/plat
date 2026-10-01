# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MeshBuilder entity-factory methods of test_703 against Rust.

`from_polyface` (POLYFACE / POLYMESH / wrong type), `render_mesh`,
`render_polyface` (PolyfaceBuilder vertex merging, 1-based face records),
`render_3dfaces` and `render_normals` are compared as pure data extracted from
a VirtualLayout. Not ported: `render_3dsolid` (writes ACIS SAT/SAB through the
DXF entity export; the ACIS body itself is covered by the acis parity tests).
"""

from __future__ import annotations

import random

from ezdxf import const
from ezdxf.layouts import VirtualLayout
from ezdxf.math import Matrix44, UCS, Vec3
from ezdxf.render import forms, mesh as M

from ._bridge import assert_parity

CASES: list[dict] = []
PKG = ("dxf-render", "render_runner")
RNG = random.Random(7031)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def vl(vs):
    return [list(Vec3(v).xyz) for v in vs]


def mesh_arg(m):
    return [vl(m.vertices), [list(f) for f in m.faces]]


def frame(u):
    return [list(u.ux.xyz), list(u.uy.xyz), list(u.uz.xyz), list(u.origin.xyz)]


def mk_mesh(kind, precision=6):
    if kind == "merger":
        return M.MeshVertexMerger(precision=precision)
    if kind == "average":
        return M.MeshAverageVertexMerger(precision=precision)
    return M.MeshTransformer()


def with_ngon():
    m = M.MeshTransformer()
    m.vertices = [Vec3(v) for v in [(0, 0, 0), (2, 0, 0), (3, 1, 0), (2, 2, 0), (0, 2, 0), (-1, 1, 0)]]
    m.faces = [(0, 1, 2, 3, 4, 5)]
    return m


MESHES = {
    "cube": forms.cube(),
    "cube_c": forms.cube(center=False),
    "cyl": forms.cylinder(8, 1, 2),
    "sphere": forms.sphere(6, 4, 1),
    "ngon": with_ngon(),
    "empty": M.MeshTransformer(),
}
MATS = [None, Matrix44.translate(1, 2, 3), Matrix44.z_rotate(0.7) @ Matrix44.scale(2, 1, 0.5)]
UCSS = [None, UCS(origin=(1, 2, 3), ux=(1, 1, 0), uz=(0, 0, 1)), UCS(origin=(-1, 0, 5), ux=(0, 1, 0), uy=(0, 0, 1))]

for name, m in MESHES.items():
    for mat in MATS:
        for ucs in UCSS[:2] if mat is not None else UCSS:
            tail = [None if mat is None else list(mat), None if ucs is None else frame(ucs)]
            case("mesh_render_mesh", *mesh_arg(m), *tail)
            case("mesh_render_polyface", *mesh_arg(m), *tail)
            case("mesh_render_3dfaces", *mesh_arg(m), *tail)
for name, m in MESHES.items():
    for length, rel in [(1, True), (1, False), (-0.5, True), (2.5, False), (0, True)]:
        case("mesh_render_normals", *mesh_arg(m), None, None, length, rel)
# degenerate faces for normals / 3dfaces
case("mesh_render_normals", vl([(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0)]), [[0, 1, 2], [0, 1, 3], [0, 1]], None, None, 1, True)
case("mesh_render_normals", vl([(0, 0, 0), (1, 0, 0), (2, 0, 0)]), [[0, 1, 2]], None, None, 1, True)
case("mesh_render_3dfaces", vl([(0, 0, 0), (1, 0, 0), (2, 0, 0)]), [[0, 1, 2]], None, None)
# random meshes
for _ in range(10):
    verts = [(RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.uniform(-3, 3)) for _ in range(8)]
    faces = [RNG.sample(range(8), RNG.choice([3, 4])) for _ in range(5)]
    for fn in ("mesh_render_mesh", "mesh_render_polyface", "mesh_render_3dfaces"):
        case(fn, vl(verts), faces, list(MATS[2]), None)


# ---- from_polyface sources
def polyface_source(p):
    vs, faces = p.indexed_faces()
    return [
        "polyface",
        vl([v.dxf.location for v in vs]),
        [[f.face_record.get_dxf_attrib(n, 0) for n in const.VERTEXNAMES] for f in faces],
    ]


def polymesh_source(p):
    return ["polymesh", p.dxf.m_count, p.dxf.n_count, vl(p.points())]


def build_polyface(layout, mesh):
    p = layout.add_polyface()
    p.append_faces(mesh.faces_as_vertices())
    return p


PY_ENTITIES: dict[str, object] = {}


def add_src(key, entity, src):
    PY_ENTITIES[key] = entity
    for kind, prec in [("plain", 6), ("merger", 6), ("average", 3)]:
        case("mesh_from_polyface", kind, prec, src, key)


lay = VirtualLayout()
for name in ("cube", "cyl", "sphere", "empty"):
    p = build_polyface(lay, MESHES[name])
    add_src(f"polyface_{name}", p, polyface_source(p))
p = lay.add_polyface()
p.append_faces([[(0, 0, 0), (1, 0, 0), (1, 1, 0)], [(1, 1, 0), (0, 1, 0), (0, 0, 0), (0.5, 0.5, 0)]])
add_src("polyface_tri_quad", p, polyface_source(p))

for size in [(4, 4), (2, 2), (3, 5)]:
    pm = lay.add_polymesh(size=size)
    for m in range(pm.dxf.m_count):
        for n in range(pm.dxf.n_count):
            pm.set_mesh_vertex((m, n), (m, n, RNG.uniform(-1, 1)))
    add_src(f"polymesh_{size}", pm, polymesh_source(pm))

for fixture, (m_count, n_count, flags) in {"181_1": (2, 6, 48), "181_2": (6, 3, 16)}.items():
    e = lay.new_entity("POLYLINE", dxfattribs={"flags": flags, "m_count": m_count, "n_count": n_count})
    for i in range(m_count * n_count):
        e.append_vertex((RNG.uniform(0, 100), RNG.uniform(0, 100), 50.0 * (i // n_count % 2)), dxfattribs={"flags": 64})
    add_src(f"polymesh_{fixture}", e, polymesh_source(e))

pl3 = lay.add_polyline3d([(0, 0, 0), (1, 0, 0)])
add_src("polyline3d", pl3, ["other"])
line = lay.add_line((0, 0, 0), (1, 0, 0))
add_src("line", line, ["other"])


def expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "mesh_from_polyface":
            cls = {"plain": M.MeshTransformer, "merger": M.MeshVertexMerger, "average": M.MeshAverageVertexMerger}[a[0]]
            kwargs = {} if a[0] == "plain" else {"precision": a[1]}
            mesh = _from_polyface_with(cls, kwargs, PY_ENTITIES[c["key"]])
            return {"vertices": vl(mesh.vertices), "faces": [list(f) for f in mesh.faces]}
        builder = M.MeshTransformer()
        builder.vertices = [Vec3(v) for v in a[0]]
        builder.faces = [tuple(f) for f in a[1]]
        layout = VirtualLayout()
        mat = None if a[2] is None else Matrix44(a[2])
        ucs = None if a[3] is None else UCS(origin=a[3][3], ux=a[3][0], uy=a[3][1], uz=a[3][2])
        if fn == "mesh_render_mesh":
            e = builder.render_mesh(layout, matrix=mat, ucs=ucs)
            return {"vertices": vl(e.vertices), "faces": [list(f) for f in e.faces]}
        if fn == "mesh_render_polyface":
            e = builder.render_polyface(layout, matrix=mat, ucs=ucs)
            vs, faces = e.indexed_faces()
            return {
                "vertices": vl([v.dxf.location for v in vs]),
                "faces": [[f.face_record.get_dxf_attrib(n, 0) for n in const.VERTEXNAMES[:len(f.indices)]] for f in faces],
            }
        if fn == "mesh_render_3dfaces":
            builder.render_3dfaces(layout, matrix=mat, ucs=ucs)
            return [vl([e.dxf.vtx0, e.dxf.vtx1, e.dxf.vtx2, e.dxf.vtx3]) for e in layout]
        if fn == "mesh_render_normals":
            builder.render_normals(layout, length=a[4], relative=a[5])
            return [[list(e.dxf.start.xyz), list(e.dxf.end.xyz)] for e in layout]
    except (ValueError, TypeError, IndexError, ZeroDivisionError, const.DXFError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def _from_polyface_with(cls, kwargs, ent):
    # from_polyface is a classmethod creating `cls()`; honor precision by
    # building the instance manually like the classmethod does.
    mesh = cls(**kwargs)
    if ent.dxftype() != "POLYLINE":
        raise TypeError(f"Unsupported DXF type: {ent.dxftype()}")
    if ent.is_poly_face_mesh:
        _, faces = ent.indexed_faces()
        for face in faces:
            mesh.add_face(face.points())
    elif ent.is_polygon_mesh:
        vertices = ent.get_mesh_vertex_cache()
        for m in range(ent.dxf.m_count - 1):
            for n in range(ent.dxf.n_count - 1):
                mesh.add_face((vertices[m, n], vertices[m, n + 1], vertices[m + 1, n + 1], vertices[m + 1, n]))
    else:
        raise TypeError("Not a polymesh or polyface.")
    return mesh


def test_meshbuilder_more_parity(tmp_path):
    # `key` selects the live Python entity for from_polyface cases; the Rust
    # runner only sees the extracted data, so strip it from the wire format.
    wire = []
    keys = {}
    for c in CASES:
        w = dict(c)
        if c["fn"] == "mesh_from_polyface":
            w["args"] = c["args"][:3]
            keys[c["id"]] = c["args"][3]
        wire.append(w)

    def exp(c):
        c = dict(c)
        if c["id"] in keys:
            c["key"] = keys[c["id"]]
        return expected(c)

    assert_parity(wire, exp, tmp_path, *PKG)
