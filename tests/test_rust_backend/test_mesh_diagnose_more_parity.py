# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_703 TestMeshDiagnose watertight fixtures (cube, cylinder,
cone, sphere via ezdxf.render.forms) against Rust: euler_characteristic,
is_edge_balance_broken, is_closed_surface, normals direction estimate."""

from __future__ import annotations

from ezdxf.render import forms

from ._bridge import assert_parity
from .test_mesh_builder_parity import py_script, vl

CASES: list[dict] = []


def script(*ops) -> None:
    CASES.append({"id": f"script:{len(CASES)}", "fn": "script", "args": [list(ops)]})


def faces(m):
    return [list(f) for f in m.faces]


SURFACES = {
    "cube_c": forms.cube(),
    "cube": forms.cube(center=False),
    "cylinder": forms.cylinder(),
    "cone": forms.cone(),
    "sphere": forms.sphere(),
}
for _name, _m in SURFACES.items():
    script(["set", vl(_m.vertices), faces(_m)], ["diag"])

cube = forms.cube(center=False)
rev = faces(cube)
rev[-1] = list(reversed(rev[-1]))
script(["set", vl(cube.vertices), rev], ["diag"])

sep_faces = [[i * 4 + k for k in range(4)] for i in range(len(cube.faces))]
sep_vertices = [v for f in cube.faces_as_vertices() for v in f]
script(["set", vl(sep_vertices), sep_faces], ["diag"])


def test_mesh_diagnose_more_parity(tmp_path):
    def expected(c):
        return py_script(c["args"][0])

    assert_parity(CASES, expected, tmp_path, "dxf-render", "render_runner")
