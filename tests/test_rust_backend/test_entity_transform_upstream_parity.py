import json
import math

import pytest

from ezdxf.entities import Arc, Circle, Line, LWPolyline, MText, Shape, Text
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from .test_explode_transform_parity import (
    build_entity,
    dump_entity,
    f_transform,
    mat,
)

CLASSES = {
    "SHAPE": Shape,
    "TEXT": Text,
    "MTEXT": MText,
    "LINE": Line,
    "CIRCLE": Circle,
    "ARC": Arc,
    "LWPOLYLINE": LWPolyline,
}

EXTRUSIONS = [(0, 0, 1), (0, 0, -1), (1, 2, 3), (0, 0, 0)]

def make_matrix(name):
    if name == "identity":
        return Matrix44()
    if name == "translation":
        return Matrix44.translate(1.5, -2.0, 3.25)
    if name == "rot_z":
        return Matrix44.z_rotate(0.7)
    if name == "rot_axis":
        return Matrix44.axis_rotate((1, 2, 3), 0.5)
    if name == "uniform":
        return Matrix44.scale(2.5, 2.5, 2.5)
    if name == "nonuniform":
        return Matrix44.scale(2, 3, 1)
    if name == "mirrored":
        return Matrix44.scale(-1, 1, 1)
    if name == "x_zero":
        return Matrix44.scale(0, 1, 1)
    if name == "y_zero":
        return Matrix44.scale(1, 0, 1)
    if name == "all_zero":
        return Matrix44.scale(0, 0, 0)
    raise ValueError(name)

MATRIX_NAMES = ["identity", "translation", "rot_z", "rot_axis", "uniform",
                "nonuniform", "mirrored", "x_zero", "y_zero", "all_zero"]

MTEXT_CONTENTS = [
    "\\H2.5;", "\\H2.5x", "\\\\H2.5", "\\H-1e3", "\\H.5", "\\H5.",
    "\\H1e", "\\Habc", "\\H1e400",
    "\\H2.5;\\H3.0",
]

def base_attribs(ty, extrusion, oblique=None):
    e = list(extrusion)
    if ty == "LINE":
        return {"start": [0.0, 0.0, 0.0], "end": [1.0, 2.0, 3.0], "extrusion": e}
    if ty == "CIRCLE":
        return {"center": [0.0, 0.0, 0.0], "radius": 1.5, "extrusion": e}
    if ty == "ARC":
        return {"center": [0.0, 0.0, 0.0], "radius": 1.5, "start_angle": 10.0,
                "end_angle": 60.0, "extrusion": e}
    if ty == "LWPOLYLINE":
        return {"extrusion": e}
    if ty == "TEXT":
        a = {"insert": [0.0, 0.0, 0.0], "text": "hello", "height": 1.0, "extrusion": e}
        if oblique is not None:
            a["oblique"] = oblique
        return a
    if ty == "SHAPE":
        a = {"insert": [0.0, 0.0, 0.0], "name": "BOX", "size": 1.0, "extrusion": e}
        if oblique is not None:
            a["oblique"] = oblique
        return a
    if ty == "MTEXT":
        return {"insert": [0.0, 0.0, 0.0], "char_height": 1.0, "extrusion": e}
    raise ValueError(ty)

# Values which are neither zero nor a default, so that every attribute has to go
# through the transformation.
RICH = {
    "LINE": {"start": [1.0, -2.0, 0.5], "end": [4.0, 2.0, 3.0], "thickness": 0.7},
    "CIRCLE": {"center": [1.0, -2.0, 0.5], "thickness": 0.7},
    "ARC": {"center": [1.0, -2.0, 0.5], "start_angle": 350.0, "end_angle": 20.0, "thickness": -0.7},
    "LWPOLYLINE": {"elevation": 1.5, "thickness": 0.7, "const_width": 0.2},
    "TEXT": {"insert": [1.0, -2.0, 0.5], "align_point": [3.0, 1.0, 0.5], "halign": 1,
             "rotation": 33.0, "oblique": 15.0, "width": 0.8, "height": 2.5, "thickness": 0.7},
    "SHAPE": {"insert": [1.0, -2.0, 0.5], "rotation": 33.0, "oblique": 15.0, "xscale": 0.8,
              "size": 2.5, "thickness": 0.7},
    "MTEXT": {"insert": [1.0, -2.0, 0.5], "rotation": 33.0, "char_height": 2.5, "width": 7.0},
}


def build_for(ty, extrusion, matrix_name, oblique=None, content=None, rich=False):
    attribs = base_attribs(ty, extrusion, oblique)
    if rich:
        attribs.update(RICH[ty])
    if ty == "LWPOLYLINE":
        entity = {"type": ty, "attribs": attribs, "points": [[0.0, 0.0], [1.0, 2.0], [2.0, 0.0]]}
    elif ty == "MTEXT":
        entity = {"type": ty, "attribs": attribs, "text": content or ""}
    else:
        entity = {"type": ty, "attribs": attribs}
    dump = dump_entity(build_entity(entity))
    m = make_matrix(matrix_name)
    return {"ty": "transform", "entity": dump, "matrix": mat(m), "name": matrix_name}

def transform_cases():
    out = []
    for ty in ["SHAPE", "TEXT", "MTEXT", "LINE", "CIRCLE", "ARC", "LWPOLYLINE"]:
        for ext in EXTRUSIONS:
            for mn in MATRIX_NAMES:
                out.append(build_for(ty, ext, mn))
                out.append(build_for(ty, ext, mn, content="\\H2.5;a\\H.5x;b", rich=True))
            if ty in ("SHAPE", "TEXT"):
                for oblique in (180.0, -180.0):
                    for mn in MATRIX_NAMES:
                        out.append(build_for(ty, ext, mn, oblique=oblique))
        # MTEXT contents
        if ty == "MTEXT":
            for content in MTEXT_CONTENTS:
                for ext in EXTRUSIONS:
                    for mn in MATRIX_NAMES:
                        out.append(build_for(ty, ext, mn, content=content))
    return out

def expected(case):
    return json.loads(json.dumps(f_transform(case)))

@pytest.mark.parametrize("chunk", range(4))
def test_entity_transform_upstream_parity(chunk, tmp_path):
    allc = transform_cases()
    cases = [dict(c, id=f"t{i}") for i, c in enumerate(allc) if i % 4 == chunk]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="explode_runner")
