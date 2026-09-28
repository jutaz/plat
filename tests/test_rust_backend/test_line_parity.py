# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LINE graphic-entity behavior evaluated against Rust.

Mirrors `test_200_line.py`: entity load (R12 + R2000 text), write-back
round-trips, `transform` (translate/rotate/scale incl. thickness and
extrusion handling), and `translate`. Python `Line` is the oracle, the
`dxf-entity` crate recomputes through the JSON bridge.

The bridge carries the matrix as a 16-list plus a constructor tag so the
Rust side builds the identical matrix: {"make": "translate", "args": [...]}
or {"make": "raw", "matrix": [...]}.
"""

from __future__ import annotations

import math

from ezdxf.entities.line import Line
from ezdxf.lldxf.const import DXF12, DXF2000, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector, basic_tags_from_text
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags
from .test_entity_parity import entity_payload

PKG = "dxf-entity"
BIN = "entity_runner"

ENTITY_R12 = """0
LINE
5
0
8
0
10
0.0
20
0.0
30
0.0
11
1.0
21
1.0
31
1.0
"""

ENTITY_R2000 = """0
LINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbLine
10
0.0
20
0.0
30
0.0
11
1.0
21
1.0
31
1.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def as_floats(m: Matrix44) -> list[float]:
    return [float(v) for v in m]


def line_session(text: str, dxfattribs: dict, steps: list) -> list:
    if text is not None:
        line = Line.from_text(text)
    else:
        line = Line.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "layer": freeze(line.dxf.layer),
                            "color": freeze(line.dxf.color),
                            "start": freeze(line.dxf.start),
                            "end": freeze(line.dxf.end),
                            "thickness": freeze(line.dxf.thickness),
                            "extrusion": freeze(line.dxf.extrusion),
                            "has_extrusion": line.dxf.hasattr("extrusion"),
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                line.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "roundtrip_text":
                # The bridge returns its export; pytest compares against the
                # oracle export here so vertex/int/float shapes match exactly.
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                line.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "transform":
                line.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "start": freeze(line.dxf.start),
                            "end": freeze(line.dxf.end),
                            # hasattr distinguishes "never written" (None)
                            # from an explicit 0, like the oracle stores it.
                            "thickness": freeze(line.dxf.thickness)
                            if line.dxf.hasattr("thickness")
                            else None,
                            "extrusion": freeze(line.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                line.translate(*step["args"])
                results.append(
                    {
                        "ok": {
                            "start": freeze(line.dxf.start),
                            "end": freeze(line.dxf.end),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


CASES = [
    {
        "id": "load-r2000",
        "text": ENTITY_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "text": ENTITY_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "roundtrip-r2000",
        "text": ENTITY_R2000,
        "dxfattribs": None,
        "steps": [{"op": "roundtrip_text", "text": ENTITY_R2000, "writer_version": DXF2000}],
    },
    {
        "id": "roundtrip-r12",
        "text": ENTITY_R12,
        "dxfattribs": None,
        "steps": [{"op": "roundtrip_text", "text": ENTITY_R12, "writer_version": DXF12}],
    },
    {
        "id": "transform-translate",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "extrusion": (0, 1, 0)},
        "steps": [
            {"op": "transform", "matrix": as_floats(Matrix44.translate(1, 2, 3))},
        ],
    },
    {
        "id": "transform-thickness0",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "thickness": 0},
        "steps": [
            {"op": "transform", "matrix": as_floats(Matrix44.translate(1, 2, 3))},
        ],
    },
    {
        "id": "transform-invalid-extrusion",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "extrusion": (0, 0, 0)},
        "steps": [
            {"op": "transform", "matrix": as_floats(Matrix44.translate(1, 2, 3))},
        ],
    },
    {
        "id": "translate",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "extrusion": (0, 1, 0)},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
    {
        "id": "transform-rotate",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "extrusion": (0, 1, 0)},
        "steps": [
            {"op": "transform", "matrix": as_floats(Matrix44.z_rotate(math.pi / 4))},
        ],
    },
    {
        "id": "transform-scale",
        "text": None,
        "dxfattribs": {"start": (0, 0, 0), "end": (1, 0, 0), "extrusion": (0, 1, 0), "thickness": 2},
        "steps": [
            {"op": "transform", "matrix": as_floats(Matrix44.scale(2, 2, 0))},
        ],
    },
]


def python_expected(case: dict) -> object:
    return line_session(case["text"], case["dxfattribs"], case["steps"])


def payload(case: dict) -> dict:
    base = entity_payload(case["text"]) if case["text"] else entity_payload("")
    base.update(
        {
            "id": case["id"],
            "ty": "line",
            "dxfattribs": case["dxfattribs"],
            "steps": case["steps"],
        }
    )
    if not case["text"]:
        # Fresh entities carry no text: drop the key so the runner takes
        # the Line.new() path instead of loading ENTITY_R2000.
        del base["text"]
    return base


def test_rust_line_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python Line result."""
    for case in CASES:
        assert_parity([payload(case)], lambda c: python_expected(case), tmp_path, PKG, BIN)
