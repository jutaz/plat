# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: genetic `Log.dump/load` (817), `binpacking.export_dxf` (816) and
`R12Spline.render` (801) against Rust.

Python writes/reads real files; Rust works on the same text. Export/render
cases compare every entity (type, attributes, sub entities) of the layout
except handle/owner.
"""

from __future__ import annotations

import random

import ezdxf
from ezdxf.addons import binpacking as bp
from ezdxf.addons import genetic_algorithm as ga
from ezdxf.math import UCS, Vec3
from ezdxf.render import R12Spline

from ._bridge import assert_parity

CASES: list[dict] = []

DUMPS = [
    [],
    [[0.0, 0.5, 0.25]],
    [[1.5, -2.0, 1e-7], [1e16, 3.0, 0.1], [123456.789, 1e22, -0.0]],
]
for i, d in enumerate(DUMPS):
    CASES.append({"id": f"dump:{i}", "fn": "log_dump", "args": [d]})

LOADS = [
    "[]",
    "[[1, 2.5, 3]]",
    "[[0.5, 0.25, 0.125], [1, 2, 3]]",
    "[[1, 2]]",
    "[[1, 2, 3, 4]]",
    "[1]",
    "{}",
    '{"abc": 1}',
    '["abc"]',
    '["ab"]',
    "5",
    "not json",
    "",
    '[{"a":1,"b":2,"c":3}]',
]
for i, t in enumerate(LOADS):
    CASES.append({"id": f"load:{i}", "fn": "log_load", "args": [t]})


PACKS = [
    (False, [["B0", 3, 3, 1]], [["I0", 1, 1, 1, 1], ["I1", 2, 1, 1, 1], ["I2", 3, 1, 1, 1]], "BIGGER_FIRST", (1, 0, 0)),
    (False, [["B0", 4, 4, 4]], [[f"I{i}", 1, 2, 1, 1] for i in range(3)], "BIGGER_FIRST", (3, 0, 0)),
    (False, [["B0", 4, 4, 4]], [[f"I{i}", 1, 1 + i % 3, 1, 1] for i in range(8)], "SMALLER_FIRST", (1.5, 2, 3)),
    (True, [["E0", 11.5, 6.125, 10]], [["a", 2, 3, 1], ["b", 3, 1, 1]], "BIGGER_FIRST", (1, 0, 0)),
    (False, [["B0", 1, 1, 1]], [["I0", 1, 1, 1, 1]], "BIGGER_FIRST", (1, 0, 0)),
    (False, [["B0", 1, 1, 1]], [], "BIGGER_FIRST", (1, 0, 0)),
]
for i, p in enumerate(PACKS):
    CASES.append({"id": f"export:{i}", "fn": "bp_export", "args": [*p, "R2000"]})

CPS = [[8.55, 2.96, 0], [8.55, -0.03, 0], [2.75, -0.03, 0], [2.76, 3.05, 0], [4.29, 1.78, 0], [6.79, 3.05, 0]]
UCSS = [None, [[1, 2, 3], [1, 0, 0], [0, 1, 0]], [[0, 0, 5], [0, 1, 0], [-1, 0, 0]]]
for deg in (2, 3, 4):
    for closed in (False, True):
        for u in UCSS:
            CASES.append({"id": f"r12:{len(CASES)}", "fn": "r12spline_render", "args": [CPS, deg, closed, 40, u, None]})
CASES.append({"id": "r12:layer", "fn": "r12spline_render", "args": [CPS, 3, False, 5, None, "SPL"]})


def _norm(v):
    if isinstance(v, (Vec3, tuple, list)):
        return [_norm(x) for x in v]
    return v


def _dump(layout):
    def one(e):
        return {
            "type": e.dxftype(),
            "attribs": {k: _norm(v) for k, v in e.dxf.all_existing_dxf_attribs().items() if k not in ("handle", "owner")},
        }

    out = []
    for e in layout:
        d = one(e)
        if e.dxftype() == "POLYLINE":
            d["subs"] = [one(v) for v in e.vertices]
        out.append(d)
    return out


def _export(c):
    flat, bins, items, pick, offset, version = c["args"]
    random.seed(0)
    p = bp.FlatPacker() if flat else bp.Packer()
    for b in bins:
        p.add_bin(*b)
    for i in items:
        p.add_item(*i)
    p.pack(bp.PickStrategy[pick])
    doc = ezdxf.new(version)
    bp.export_dxf(doc.modelspace(), p.bins, offset)
    return _dump(doc.modelspace())


def _r12(c):
    cps, deg, closed, seg, u, layer = c["args"]
    try:
        doc = ezdxf.new("R12")
        ucs = UCS(origin=u[0], ux=u[1], uy=u[2]) if u else None
        attribs = {"layer": layer} if layer else None
        R12Spline(cps, degree=deg, closed=closed).render(doc.modelspace(), seg, ucs, attribs)
        return _dump(doc.modelspace())
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def expected(c):
    import tempfile, os

    fn = c["fn"]
    if fn == "bp_export":
        return _export(c)
    if fn == "r12spline_render":
        return _r12(c)
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "log.json")
        if fn == "log_dump":
            log = ga.Log()
            for e in c["args"][0]:
                log.add(*e)
            log.dump(path)
            return open(path).read()
        with open(path, "wt") as fp:
            fp.write(c["args"][0])
        try:
            log = ga.Log.load(path)
        except Exception as e:
            return {"error": type(e).__name__.replace("JSONDecodeError", "JSONDecodeError")}
        return [[e.runtime, e.fitness, e.avg_fitness] for e in log.entries]


def test_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, pkg="dxf-addons", bin="addons_runner")
