# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity for issue 589 (virtual 3DFACE of a polyface mesh must not contain the
NULLVEC 4th vertex; MeshBuilder.from_polyface of that mesh has one triangle).
The POLYMESH fixture is the R12 file of test_issue_589; Python is the oracle.
"""
from __future__ import annotations

import io

import ezdxf
import pytest
from ezdxf import bbox
from ezdxf.entities import factory

from ._bridge import assert_parity
from .test_entity_ops_polyline_parity import dump
from .test_extents_all_parity import benc
from .test_render_meshbuilder_more_parity import _from_polyface_with, polyface_source
from ezdxf.render import MeshTransformer

FIXTURE = [
    (59416.31455091119, 21790.91531877725),
    (59361.25307228302, 21813.84830555742),
    (59380.16605928067, 21806.95449032696),
]


def polymesh_dxf() -> str:
    rows = ["0", "SECTION", "2", "ENTITIES", "0", "POLYLINE", "8", "0", "66", "1",
            "10", "0.0", "20", "0.0", "30", "0.0", "70", "64", "71", "3", "72", "1"]
    for x, y in FIXTURE:
        rows += ["0", "VERTEX", "8", "0", "10", repr(x), "20", repr(y), "30", "0.0", "70", "192"]
    rows += ["0", "VERTEX", "8", "0", "10", "0.0", "20", "0.0", "30", "0.0",
             "70", "128", "71", "1", "72", "2", "73", "3",
             "0", "SEQEND", "8", "0", "0", "ENDSEC", "0", "EOF"]
    return "\n".join(rows) + "\n"


def load():
    return ezdxf.read(io.StringIO(polymesh_dxf())).modelspace()[0]


def vertices_spec(pl):
    return [
        {"attribs": {k: (list(v) if hasattr(v, "xyz") else v)
                     for k, v in v_.dxf.all_existing_dxf_attribs().items()
                     if k in ("location", "flags", "vtx0", "vtx1", "vtx2", "vtx3")}}
        for v_ in pl.vertices
    ]


def test_python_oracle_sanity():
    pl = load()
    assert pl.is_poly_face_mesh
    face = list(pl.virtual_entities())[0]
    assert len(face.wcs_vertices()) == 3


def test_virtual_polyline_589(tmp_path):
    pl = load()
    case = {"id": "v", "ty": "virtual_polyline", "attribs": {"flags": 64},
            "vertices": vertices_spec(pl)}

    def exp(c):
        return {"ok": [dump(e) for e in pl.virtual_entities()]}

    assert_parity([case], exp, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")


def test_extents_of_virtual_face_589(tmp_path):
    face = list(load().virtual_entities())[0]
    attribs = {f"vtx{i}": list(face.dxf.get(f"vtx{i}")) for i in range(3)}
    case = {"id": "e", "ty": "extents", "entities": [{"type": "3DFACE", "attribs": attribs}]}

    def exp(c):
        e = factory.new("3DFACE", dxfattribs=attribs)
        return {"ok": benc(bbox.extents([e]))}

    assert_parity([case], exp, tmp_path, pkg="dxf-entity", bin="extents_runner")


def test_mesh_from_polyface_589(tmp_path):
    pl = load()
    src = polyface_source(pl)
    case = {"id": "m", "fn": "mesh_from_polyface", "args": ["plain", 6, src]}

    def exp(c):
        mesh = _from_polyface_with(MeshTransformer, {}, pl)
        assert len(mesh.vertices) == 3 and len(mesh.faces) == 1
        return {"vertices": [list(v.xyz) for v in mesh.vertices],
                "faces": [list(f) for f in mesh.faces]}

    assert_parity([case], exp, tmp_path, pkg="dxf-render", bin="render_runner")
