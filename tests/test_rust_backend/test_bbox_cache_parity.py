# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.bbox.Cache` hit/miss accounting (test_417) against Rust.

Entities carry an optional `handle`; entities without handle are keyed by a
per-entity UUID when the cache is created with `uuid=True`. Virtual entities
created by INSERT decomposition get a fresh UUID on every decomposition, exactly
like Python. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import ezdxf
from ezdxf import bbox, disassemble
from ezdxf.entities import factory
from ezdxf.math import Vec3

from ._bridge import assert_parity

PKG, BIN = "dxf-entity", "text_bbox_runner"
CASES: list[dict] = []

SQUARE = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]


def solid(dx, dy):
    a = {f"vtx{i}": [p[0] + dx, p[1] + dy, 0] for i, p in enumerate(SQUARE)}
    return {"type": "SOLID", "attribs": a}


def point(p, handle=None):
    return {"type": "POINT", "attribs": {"location": p}, "handle": handle}


def insert(name, p, handle=None):
    return {"type": "INSERT", "attribs": {"name": name, "insert": p}, "handle": handle}


def line(a, b, handle=None):
    return {"type": "LINE", "attribs": {"start": a, "end": b}, "handle": handle}


POINTS = [point([-1, -2, -3]), point([4, 5, 6])]
LINES = [line([0, 0, 0], [10, 0, 0]), line([0, 1, 0], [10, 1, 0])]
SOLIDS = [dict(solid(-10, -10), handle=None), dict(solid(10, 10), handle=None)]
BLOCKREFS = [insert("Solid", [-10, -10, 0], "A1"), insert("Solid", [10, 10, 0], "A2")]
BLOCKS = {"Solid": {"base_point": [0, 0, 0], "entities": [solid(0, 0)]}}
HATCH = {"type": "HATCH", "attribs": {}, "handle": "H1"}

WORLDS = {
    "points": POINTS,
    "points_handles": [point([-1, -2, -3], "P1"), point([4, 5, 6], "P2")],
    "lines": LINES,
    "solids": SOLIDS,
    "blockrefs": BLOCKREFS,
    "zero_handle": [point([1, 1, 1], "0"), point([2, 2, 2], "0")],
    "hatch": [HATCH, point([1, 1, 1], "P1")],
    "mixed": BLOCKREFS + [point([3, 3, 3], "P9"), point([5, 5, 5])],
    "same_handle": [point([1, 1, 1], "SAME"), point([9, 9, 9], "SAME")],
    "empty": [],
}
OPS = ("extents", "multi_flat", "multi_recursive")

for wname, ents in WORLDS.items():
    for uuid in (False, True):
        for flatten in (False, True):
            for op in OPS:
                for repeat in (1, 10):
                    CASES.append({
                        "id": f"cache:{len(CASES)}",
                        "fn": "bbox_cache",
                        "world": wname,
                        "entities": ents,
                        "blocks": BLOCKS,
                        "uuid": uuid,
                        "flatten": flatten,
                        "ops": [{"op": op}] * repeat,
                    })

for uuid in (False, True):
    CASES.append({
        "id": f"cache:{len(CASES)}",
        "fn": "bbox_cache",
        "world": "invalidate",
        "entities": WORLDS["mixed"],
        "blocks": BLOCKS,
        "uuid": uuid,
        "flatten": False,
        "ops": [
            {"op": "multi_flat"},
            {"op": "invalidate", "indices": [0, 2]},
            {"op": "multi_flat"},
            {"op": "invalidate", "indices": [3]},
            {"op": "extents"},
        ],
    })
CASES.append({
    "id": f"cache:{len(CASES)}",
    "fn": "bbox_cache",
    "world": "no_cache",
    "entities": BLOCKREFS,
    "blocks": BLOCKS,
    "uuid": False,
    "flatten": False,
    "use_cache": False,
    "ops": [{"op": "extents"}, {"op": "multi_recursive"}],
})
CASES.append({
    "id": f"cache:{len(CASES)}",
    "fn": "bbox_cache",
    "world": "missing_block",
    "entities": [insert("Nope", [0, 0, 0], "M1")],
    "blocks": BLOCKS,
    "uuid": True,
    "flatten": False,
    "ops": [{"op": "extents"}],
})


def v3(p):
    p = Vec3(p)
    return [p.x, p.y, p.z]


def benc(b):
    return [v3(b.extmin), v3(b.extmax)] if b.has_data else None


def build(spec, doc):
    e = factory.new(spec["type"], dxfattribs=spec.get("attribs", {}), doc=doc)
    e.dxf.handle = spec.get("handle")
    return e


def expected(c: dict):
    try:
        doc = ezdxf.new()
        for name, b in c["blocks"].items():
            blk = doc.blocks.new(name, base_point=b["base_point"])
            for s in b["entities"]:
                e = factory.new(s["type"], dxfattribs=s["attribs"], doc=doc)
                blk.add_entity(e)
        ents = [build(s, doc) for s in c["entities"]]
        if c["flatten"]:
            ents = list(disassemble.recursive_decompose(ents))
        cache = bbox.Cache(uuid=c["uuid"]) if c.get("use_cache", True) else None
        last = None
        for o in c["ops"]:
            op = o["op"]
            if op == "invalidate":
                cache.invalidate([ents[i] for i in o["indices"]])
            elif op == "extents":
                last = benc(bbox.extents(ents, cache=cache))
            elif op == "multi_flat":
                last = [benc(b) for b in bbox.multi_flat(ents, cache=cache)]
            else:
                last = [benc(b) for b in bbox.multi_recursive(ents, cache=cache)]
        return {
            "ok": {
                "hits": cache.hits if cache else None,
                "misses": cache.misses if cache else None,
                "has_data": cache.has_data if cache else None,
                "last": last,
            }
        }
    except Exception as exc:  # noqa: BLE001
        return {"error": type(exc).__name__}


def test_bbox_cache_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
