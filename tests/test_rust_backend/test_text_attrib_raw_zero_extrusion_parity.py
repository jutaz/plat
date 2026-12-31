# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: raw zero extrusion in TEXT/ATTRIB tx_text.

Exercises the real tx_text path via the public transform for both entity
types, with extrusion omitted vs explicitly zero and identity vs degenerate
matrices. Python bypasses the construction fixer (raw typed Vec3) so that
an explicitly stored null extrusion reaches transform and raises ValueError,
matching the Rust tx_text behavior at HEAD.
"""
from __future__ import annotations

import json

import pytest

from ezdxf.entities import Attrib, Text
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from .test_explode_transform_parity import build_entity as _build_entity, dump_entity as _dump_entity, f_transform
from .test_entity_ops_upright_parity import err

CLASSES = {"TEXT": Text, "ATTRIB": Attrib}


def _raw_expected(case):
    # Build the Python entity, bypassing the construction fixer for an
    # explicitly stored null extrusion so the raw pre-transform state is
    # preserved.
    e = _build_entity(case["entity"])
    attribs = case["entity"].get("attribs", {})
    if isinstance(attribs.get("extrusion"), list) and all(x == 0 for x in attribs["extrusion"]):
        e.dxf.__dict__["extrusion"] = Vec3(0, 0, 0)
    try:
        e.transform(Matrix44(case["matrix"]))
        return {"ok": _dump_entity(e)}
    except Exception as ex:
        return err(ex)


def _cases():
    out = []
    for ty in ("TEXT", "ATTRIB"):
        for extrusion in ("omitted", "explicit_zero"):
            for matrix_name, matrix in (("identity", Matrix44()), ("degenerate", Matrix44.scale(0, 1, 1))):
                attribs = {"insert": [1.0, -2.0, 0.5], "text": "x", "height": 1.0}
                if ty == "ATTRIB":
                    attribs["tag"] = "T"
                if extrusion == "explicit_zero":
                    attribs["extrusion"] = [0, 0, 0]
                entity = {"type": ty, "attribs": dict(attribs)}
                dumped = _dump_entity(_build_entity(entity))
                if extrusion == "explicit_zero":
                    dumped["attribs"]["extrusion"] = [0, 0, 0]
                out.append({
                    "ty": "transform",
                    "entity": dumped,
                    "matrix": [float(x) for x in matrix],
                    "name": matrix_name,
                })
    return out


def cases():
    return _cases()


@pytest.mark.parametrize("chunk", range(1))
def test_text_attrib_raw_zero_extrusion_parity(chunk, tmp_path):
    allc = cases()
    cs = [dict(c, id=f"rz{i}") for i, c in enumerate(allc) if i % 1 == chunk]
    assert_parity(cs, lambda case: json.loads(json.dumps(_raw_expected(case))), tmp_path, pkg="dxf-entity", bin="explode_runner")
