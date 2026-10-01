# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: face-normal orientation against Rust (mirrors 661).

Covers `front_faces_intersect_face_normal` (exact count) and
`is_face_normal_pointing_outwards` (bool) over cube/torus/cone
meshes in both orientations. The port needs the freshly ported
`earcut_3d` (`any_vertex_inside_face`) and a `round(v, 6)`
replication (format/parse, probed equivalent over 200k values).
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

from ezdxf.math import Vec3
from ezdxf.math.construct3d import (
    front_faces_intersect_face_normal,
    is_face_normal_pointing_outwards,
)
from ezdxf.render import forms

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def faces_of(mesh):
    return [[[p.x, p.y, p.z] for p in f] for f in mesh.faces_as_vertices()]


CUBE = faces_of(forms.cube())
_flipped = forms.cube()
_flipped.flip_normals()
CUBE_FLIP = faces_of(_flipped)
TORUS = faces_of(forms.torus(minor_count=11))
_cone = forms.cone(3)
_cone.flip_normals()
CONE_FLIP = faces_of(_cone)

MESHES = [CUBE, CUBE_FLIP, TORUS, CONE_FLIP]
for faces in MESHES:
    for idx in (0, len(faces) // 2, len(faces) - 1):
        for tol in (1e-9, 1e-6):
            case("face_normal", faces, idx, tol, "count")
            case("face_normal", faces, idx, tol, "outwards")

TORUS_FLIP_MESH = forms.torus(minor_count=11)
TORUS_FLIP_MESH.flip_normals()
TORUS_FLIP = faces_of(TORUS_FLIP_MESH)
for idx in (0, len(TORUS_FLIP) // 2):
    case("face_normal", TORUS_FLIP, idx, 1e-9, "count")
    case("face_normal", TORUS_FLIP, idx, 1e-9, "outwards")

# Degenerate query face (collinear): oracle raises ValueError via the
# normal calculation on both sides.
DEGEN = CUBE + [[[0, 0, 0], [1, 0, 0], [0, 0, 0]]]
case("face_normal", DEGEN, len(DEGEN) - 1, 1e-9, "count")
case("face_normal", DEGEN, len(DEGEN) - 1, 1e-9, "outwards")


def python_expected(c: dict):
    faces, idx, tol, query = c["args"]
    try:
        vecs = [Vec3.list(f) for f in faces]
        face = vecs[idx] if faces else []
        if query == "count":
            return front_faces_intersect_face_normal(vecs, face, abs_tol=tol)
        return is_face_normal_pointing_outwards(vecs, face, abs_tol=tol)
    except (ValueError, ZeroDivisionError, AssertionError) as e:
        return {"error": type(e).__name__}


def test_face_normal_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
