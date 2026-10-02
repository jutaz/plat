# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_414 rotated/reflected/stretched curves and skipped_entities_callback.

Reuses the `explode_runner` harness of test_explode_insert_parity.
"""
from __future__ import annotations

import math

import pytest

from ._bridge import assert_parity
from .test_explode_insert_parity import (
    ARC0,
    LINE,
    expected,
    ent,
    block,
    insert,
    norm,
)

ARC_Q = ent("ARC", {"center": [0, 0, 0], "radius": 1, "start_angle": 0, "end_angle": math.degrees(math.pi / 2)})
ELL_Q = ent(
    "ELLIPSE",
    {"center": [0, 0, 0], "major_axis": [1, 0, 0], "ratio": 1, "start_param": 0, "end_param": math.pi / 2},
)
P1 = ent("POINT", {"location": [1, 0, 0]})
P2 = ent("POINT", {"location": [0, 1, 0]})
HATCH_ARC = {
    "type": "HATCH",
    "attribs": {"pattern_scale": 1},
    "paths": [
        {
            "type": "edge",
            "edges": [{"type": "arc", "center": [0, 0], "radius": 1, "start_angle": 0, "end_angle": 90, "ccw": True}],
            "flags": 1,
        }
    ],
}


def cases():
    out = []

    def add(name, ins, blocks):
        out.append(
            {
                "ty": "virtual_block_ref",
                "name": name,
                "insert": norm(ins),
                "blocks": {k: dict(v, entities=[norm(e) for e in v["entities"]]) for k, v in blocks.items()},
            }
        )

    rots = [0.0, math.pi / 2, math.pi, 3 * math.pi / 2]
    scales = []
    for zs in (1, 0.5, -1):
        for sx in (1, -1):
            for sy in (1, -1):
                scales.append((sx, sy, zs))
    for st in (0.5,):
        for sx in (1, -1):
            for sy in (st, -st):
                scales.append((sx, sy, 1))
    for curve in (ARC_Q, ELL_Q):
        for sx, sy, sz in scales:
            for r in rots:
                add(
                    f"{curve['type']}_{sx}_{sy}_{sz}_{r:.3f}",
                    insert(
                        "block",
                        {"insert": [0, 0, 0], "xscale": sx, "yscale": sy, "zscale": sz, "rotation": math.degrees(r)},
                    ),
                    {"block": block([curve, P1, P2])},
                )
    return out


def hatch_skip_case():
    return {
        "ty": "virtual_block_ref",
        "name": "skipped_cb",
        "insert": norm(insert("test_block", {"insert": [0, 0, 0], "xscale": 1, "yscale": 2, "zscale": 3})),
        "blocks": {
            "test_block": dict(block([]), entities=[norm(HATCH_ARC), norm(LINE)]),
        },
    }


@pytest.mark.parametrize("chunk", range(2))
def test_explode_more_parity(chunk, tmp_path):
    all_ = cases() + [hatch_skip_case()]
    cs = [dict(c, id=f"m{i}") for i, c in enumerate(all_) if i % 2 == chunk]
    assert_parity(cs, expected, tmp_path, pkg="dxf-entity", bin="explode_runner")
