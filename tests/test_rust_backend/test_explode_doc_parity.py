# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document level leftovers of test_414_block_reference_content.py:
owner / handle of virtual entities, `source_block_reference` (also through nested
block references), `copy()` clearing it, `test_explode_xref` and
`Insert.explode()` into the layout.

Python is the oracle, the Rust side is `explode_doc_runner` (op-script sessions).
Not ported: `e.doc is blockref.doc` (the Rust entity records carry no document
pointer; every entity lives in the session document).
"""

from __future__ import annotations

import ezdxf

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import err

PKG = "dxf-doc"
BIN = "explode_doc_runner"


def rnd(v):
    if isinstance(v, (list, tuple)):
        return [rnd(x) for x in v]
    if isinstance(v, float):
        return round(v * 1e9) / 1e9 + 0.0
    return v


class Replay:
    def __init__(self):
        self.doc = ezdxf.new()
        self.ents = {}
        self.names = {}

    def name(self, e):
        for k, v in self.ents.items():
            if v is e:
                return k
        return "?"

    def info(self, e):
        d = e.dxf
        pos = None
        for key in ("start", "location", "insert"):
            if d.hasattr(key):
                pos = rnd(list(d.get(key)))
                break
        src = e.source_block_reference
        return {
            "type": e.dxftype(),
            "handle_none": d.handle is None,
            "owner_none": d.owner is None,
            "has_source": e.has_source_block_reference,
            "source": None if src is None else self.name(src),
            "pos": pos,
        }

    def step(self, s):
        doc, msp = self.doc, self.doc.modelspace()
        op = s["op"]
        if op == "block":
            blk = doc.blocks.new(s["name"])
            for item in s["entities"]:
                getattr(blk, item["kind"])(*[x for x in (item.get("a"), item.get("b")) if x is not None], dxfattribs=item.get("attribs", {}))
        elif op == "add":
            args = [x for x in (s.get("a"), s.get("b")) if x is not None]
            self.ents[s["as"]] = getattr(msp, s["kind"])(*args, dxfattribs=s.get("attribs", {}))
        elif op == "xref_def":
            doc.add_xref_def(s["file"], s["name"])
        elif op == "virtual":
            ents = list(self.ents[s["ref"]].virtual_entities())
            for i, e in enumerate(ents):
                self.ents[f"{s['as']}{i}"] = e
            return [self.info(e) for e in ents]
        elif op == "info":
            return self.info(self.ents[s["ref"]])
        elif op == "copy":
            self.ents[s["as"]] = self.ents[s["ref"]].copy()
        elif op == "is_xref":
            return self.ents[s["ref"]].is_xref()
        elif op == "explode":
            ins = self.ents[s["ref"]]
            result = ins.explode()
            return {"types": [e.dxftype() for e in result], "insert_alive": ins.is_alive}
        elif op == "msp_len":
            return len(msp)
        return None


def expected(case):
    r = Replay()
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": r.step(s)})
        except Exception as ex:
            out.append(err(ex))
    return {"ok": out}


def op(_op, **kw):
    return {"op": _op, **kw}


TEST1 = op(
    "block",
    name="Test1",
    entities=[{"kind": "add_line", "a": [0, 0], "b": [1, 0]}, {"kind": "add_line", "a": [0, 0], "b": [0, 1]}],
)
REFS = [
    op("add", kind="add_blockref", a="Test1", b=[10, 10], **{"as": "r0"}),
    op("add", kind="add_blockref", a="Test1", b=[20, 10], attribs={"xscale": 2}, **{"as": "r1"}),
]


def nested():
    return [
        op("block", name="BLK2", entities=[{"kind": "add_point", "a": [2, 2]}]),
        op("block", name="BLK1", entities=[{"kind": "add_point", "a": [1, 1]}, {"kind": "add_blockref", "a": "BLK2", "b": [2, 2]}]),
        op("block", name="BLK0", entities=[{"kind": "add_point", "a": [0, 0]}, {"kind": "add_blockref", "a": "BLK1", "b": [1, 1]}]),
        op("add", kind="add_blockref", a="BLK0", b=[0, 0], **{"as": "r0"}),
        op("virtual", ref="r0", **{"as": "v"}),
        op("info", ref="v0"),
        op("info", ref="v1"),
        op("virtual", ref="v1", **{"as": "w"}),
        op("info", ref="w1"),
        op("virtual", ref="w1", **{"as": "x"}),
    ]


CASES = [
    {"id": "owner-handle", "steps": [TEST1, *REFS, op("virtual", ref="r0", **{"as": "v"}), op("virtual", ref="r1", **{"as": "u"})]},
    {
        "id": "source-copy",
        "steps": [
            TEST1,
            *REFS,
            op("virtual", ref="r0", **{"as": "v"}),
            op("copy", ref="v0", **{"as": "c"}),
            op("info", ref="c"),
            op("info", ref="v1"),
        ],
    },
    {"id": "nested", "steps": nested()},
    {
        "id": "explode-xref",
        "steps": [
            op("xref_def", file="test.dxf", name="xref_test"),
            op("add", kind="add_blockref", a="xref_test", b=[0, 0], **{"as": "x"}),
            op("is_xref", ref="x"),
            op("explode", ref="x"),
            op("msp_len"),
        ],
    },
    {
        "id": "explode-plain",
        "steps": [TEST1, *REFS, op("is_xref", ref="r0"), op("explode", ref="r1"), op("msp_len"), op("virtual", ref="r1", **{"as": "d"})],
    },
    {"id": "missing-block", "steps": [op("add", kind="add_blockref", a="Nope", b=[0, 0], **{"as": "m"}), op("virtual", ref="m", **{"as": "d"}), op("is_xref", ref="m")]},
]


def test_explode_doc_matches_python(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
