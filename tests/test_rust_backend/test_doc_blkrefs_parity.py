# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.blkrefs` (upstream test_524_block_reference_manager.py).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and
on the Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

test_count_references_for_anonymous_dimension_block (needs
`add_linear_dim(...).render()`) is covered by
`test_render_dimension_doc_parity.py` (case `anonymous_dim_block_refs`).
"""

from __future__ import annotations

import ezdxf
from ezdxf.blkrefs import BlockReferenceCounter, find_unreferenced_blocks

from ._bridge import assert_parity

VERSION = "AC1027"


def blk(name):
    return {"$block": name}


def new_block(name):
    return {"op": "new_block", "name": name}


def blockref(layout, name, as_=None):
    s = {"op": "add_blockref", "layout": layout, "a": name, "b": [0, 0]}
    if as_:
        s["as"] = as_
    return s


def line(as_="l"):
    return {"op": "add_line", "layout": "msp", "a": [0, 0], "b": [1, 0], "as": as_}


def by_name(name):
    return {"op": "by_name", "name": name}


def by_block(name):
    return {"op": "by_handle", "block": name}


CASES = {
    "non_existing": [
        {"op": "by_handle", "handle": "xyz"}, by_name("xyz"),
    ],
    "access_interface": [new_block("First"), blockref("msp", "First"), by_block("First"), by_name("First")],
    "simple_references": [new_block("First")]
    + [blockref(layout, "First") for _ in range(10) for layout in ("msp", "psp")]
    + [by_name("First")],
    "nested": [new_block("First"), new_block("Second"), blockref("Second".replace("Second", "First"), "Second")]
    + [blockref("msp", "First") for _ in range(10)]
    + [by_name("First"), by_name("Second")],
    "xdata": [
        new_block("First"), line(),
        {"op": "set_xdata", "ref": "l", "appid": "ezdxf", "tags": [[1005, blk("First")]]},
        by_block("First"),
    ],
    "app_data": [
        new_block("First"), line(),
        {"op": "set_app_data", "ref": "l", "appid": "ezdxf", "tags": [[320, blk("First")], [480, blk("First")]]},
        by_block("First"),
    ],
    "xrecord": [
        new_block("First"),
        {"op": "xrecord", "name": "Test", "tags": [[320, blk("First")], [330, blk("First")], [480, blk("First")]]},
        by_block("First"),
    ],
    "header": [new_block("Arrow")]
    + [{"op": "header", "var": v, "value": "Arrow"} for v in ("$DIMBLK", "$DIMBLK1", "$DIMBLK2", "$DIMLDRBLK")]
    + [by_name("Arrow")],
    "dimstyle": [
        new_block("Arrow"),
        {"op": "dimstyle", "name": "Test", "dxfattribs": {k: "Arrow" for k in ("dimblk", "dimblk1", "dimblk2", "dimldrblk")}},
        by_name("Arrow"),
    ],
    "leader": [
        new_block("Arrow"),
        {"op": "add_leader", "layout": "msp", "vertices": [[0, 0], [1, 0]],
         "override": {"dimblk": "Arrow", "dimblk1": "Arrow", "dimblk2": "Arrow", "dimldrblk": "Arrow"}},
        by_name("Arrow"),
    ],
    "mleader_style": [
        new_block("Arrow"), new_block("Block"),
        {"op": "mleader_style", "name": "Test",
         "dxfattribs": {"arrow_head_handle": blk("Arrow"), "block_record_handle": blk("Block")}},
        by_block("Arrow"), by_block("Block"),
    ],
    "unreferenced_empty": [{"op": "unreferenced"}],
    "unreferenced_one": [new_block("DUMMY"), {"op": "unreferenced"}],
    "unreferenced_referenced": [new_block("DUMMY"), blockref("msp", "DUMMY"), {"op": "unreferenced"}],
}


def resolve(doc, v):
    if isinstance(v, dict) and "$block" in v:
        return doc.blocks.get(v["$block"]).block_record_handle
    return v


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "new_block":
                doc.blocks.new(s["name"])
            elif op in ("add_blockref", "add_line"):
                layout = doc.modelspace() if s["layout"] == "msp" else doc.blocks.get(s["layout"]) if s["layout"] not in ("psp",) else doc.layout()
                e = getattr(layout, op)(s["a"], s["b"])
                if "as" in s:
                    names[s["as"]] = e
            elif op in ("set_xdata", "set_app_data"):
                tags = [(c, resolve(doc, v)) for c, v in s["tags"]]
                getattr(names[s["ref"]], op)(s["appid"], tags)
            elif op == "xrecord":
                doc.rootdict.add_xrecord(s["name"]).reset([(c, resolve(doc, v)) for c, v in s["tags"]])
            elif op == "header":
                doc.header[s["var"]] = s["value"]
            elif op == "dimstyle":
                ds = doc.dimstyles.new(s["name"])
                for k, v in s["dxfattribs"].items():
                    setattr(ds.dxf, k, v)
            elif op == "add_leader":
                doc.modelspace().add_leader(vertices=[tuple(v) for v in s["vertices"]], override=s["override"])
            elif op == "mleader_style":
                style = doc.mleader_styles.new(s["name"])
                for k, v in s["dxfattribs"].items():
                    setattr(style.dxf, k, resolve(doc, v))
            elif op == "by_name":
                value = BlockReferenceCounter(doc).by_name(s["name"])
            elif op == "by_handle":
                handle = resolve(doc, {"$block": s["block"]}) if "block" in s else s["handle"]
                value = BlockReferenceCounter(doc).by_handle(handle)
            elif op == "unreferenced":
                value = sorted(find_unreferenced_blocks(doc))
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": k, "version": VERSION, "steps": steps} for k, steps in CASES.items()]


def test_524_blkrefs(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="doc_runner")
