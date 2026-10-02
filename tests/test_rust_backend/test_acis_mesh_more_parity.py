# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_532 `PolyhedronFaceBuilder` structure (coedge partners, edges, vertices,
points, independent rebuilds) and `AcisCache.from_dxf_entity` (545).

The non-manifold detection of test_532 is `cube_nonmanifold` in test_acis_mesh_parity.
"""
from __future__ import annotations

import ezdxf
from ezdxf.acis.api import AcisCache
from ezdxf.acis.mesh import PolyhedronFaceBuilder
from ezdxf.render import forms

from ._bridge import assert_parity
from .test_acis_mesh_parity import PRISM, SAT


def py_builder():
    b = PolyhedronFaceBuilder(forms.cube())
    faces = b.acis_faces()

    def coedges(fs):
        return {c for f in fs for c in f.loop.coedges()}

    def edges(fs):
        return {c.edge for f in fs for c in f.loop.coedges()}

    def verts(fs):
        return {v for f in fs for c in f.loop.coedges() for v in (c.edge.start_vertex, c.edge.end_vertex)}

    def points(fs):
        return {v.point for v in verts(fs)}

    cos, eds = coedges(faces), edges(faces)
    faces2 = b.acis_faces()
    return {
        "faces": len(faces),
        "planes": len({id(f.surface) for f in faces}),
        "all_plane_surfaces": all(f.surface.type == "plane-surface" for f in faces),
        "single_loop": all(f.loop.next_loop.is_none for f in faces),
        "coedges": len(cos),
        "loop_set": all(not c.loop.is_none for c in cos),
        "partner_ok": all(
            not c.partner_coedge.is_none
            and c.sense is not c.partner_coedge.sense
            and c.partner_coedge.partner_coedge is c
            for c in cos
        ),
        "edges": len(eds),
        "parent_coedge": all(e.coedge.type == "coedge" for e in eds),
        "straight": all(e.curve.type == "straight-curve" for e in eds),
        "unit_dirs": all(abs(e.curve.direction.magnitude - 1.0) < 1e-9 for e in eds),
        "vertices": len(verts(faces)),
        "points": len(points(faces)),
        "independent": all(
            a.isdisjoint(b2)
            for a, b2 in (
                (set(faces), set(faces2)),
                (cos, coedges(faces2)),
                (eds, edges(faces2)),
                (verts(faces), verts(faces2)),
                (points(faces), points(faces2)),
            )
        ),
    }


def py_from_entity(spec):
    doc = ezdxf.new("R2000")
    msp = doc.modelspace()
    cache = AcisCache()
    if spec["body"]:
        e = msp.add_body()
        if spec["sat"]:
            e.sat = spec["sat"]
    else:
        e = msp.add_line((0, 0), (1, 1))
    return len(cache.from_dxf_entity(e))


FROM_ENTITY = {
    "body_sat": {"body": True, "sat": SAT.splitlines()},
    "body_prism": {"body": True, "sat": PRISM.splitlines()},
    "body_empty": {"body": True, "sat": []},
    "line": {"body": False, "sat": []},
}

CASES = [{"id": "builder", "fn": "builder_case", "args": [{}]}] + [
    {"id": f"entity:{k}", "fn": "from_entity_case", "args": [v]} for k, v in FROM_ENTITY.items()
]


def test_acis_mesh_more_parity(tmp_path):
    cases = {c["id"]: c for c in CASES}

    def expected(case):
        if case["fn"] == "builder_case":
            return py_builder()
        return py_from_entity(case["args"][0])

    assert_parity(CASES, expected, tmp_path, "dxf-acis", "acis_runner")
