# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.entities.factory` (upstream test_114_factory.py).

Flat cases check the `ENTITY_CLASSES` registry, op-scripts replay the
new/load/bind/unbind lifecycle on `ezdxf.new()` (oracle) and `Drawing::new`
(Rust, `dxf-doc` `copy_factory_runner`). Every upstream test is ported; the
module-scoped `doc` fixture (shared handle sequence) becomes one script per
test on a fresh document, `e.doc is doc` becomes a `doc` step.
"""

from __future__ import annotations

from ezdxf.entities.factory import ENTITY_CLASSES

from ._copy_factory_oracle import check, script

POINT = "0\nPOINT\n5\nFEFE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n"

STRUCTURAL = ["CLASS", "TABLE", "BLOCK", "ENDBLK"]
TABLE_ENTRIES = [
    "LAYER", "LTYPE", "STYLE", "DIMSTYLE", "APPID", "UCS", "VIEW", "VPORT", "BLOCK_RECORD",
]


def step(op, ref="e", **kw):
    return {"op": op, "ref": ref, **kw}


NEW = {"op": "new", "type": "POINT", "as": "e"}
CREATED = {"op": "create_db_entry", "type": "POINT", "as": "e"}


def cases():
    out = [{"id": "registry", "fn": "registry", "args": []}]
    for name in STRUCTURAL + TABLE_ENTRIES + ["POINT", "LINE", "NOPE", "", "point"]:
        out.append({"id": f"registered_{name or 'empty'}", "fn": "is_registered", "args": [name]})
    for name in ["POINT", "NOPE", "LAYER"]:
        out.append({"id": f"class_{name}", "fn": "class_dxftype", "args": [name]})
    out += [
        script(
            "new",
            NEW,
            step("doc"),
            step("attr", key="handle"),
            step("attr", key="owner"),
            step("is_alive"),
            step("is_virtual"),
        ),
        script(
            "load",
            {"op": "load", "text": POINT, "as": "e"},
            step("dxftype"),
            step("doc"),
            step("attr", key="handle"),
            step("attr", key="owner"),
            step("is_alive"),
            step("is_virtual"),
        ),
        script(
            "bind_entity_to_doc",
            NEW,
            step("bind"),
            step("doc"),
            step("attr", key="handle"),
            step("in_db"),
            step("attr", key="owner"),
            step("is_virtual"),
        ),
        script(
            "bind_entity_with_existing_handle",
            NEW,
            step("set", key="handle", value="ABBA"),
            step("bind"),
            step("doc"),
            step("attr", key="handle"),
            step("in_db"),
        ),
        script("bind_dead_entity", NEW, step("destroy"), step("bind")),
        script("is_bound_true", NEW, step("bind"), step("is_bound")),
        script("is_bound_false", NEW, step("is_bound")),
        script("destroyed_entity_is_bound", NEW, step("bind"), step("destroy"), step("is_bound")),
        script(
            "create_db_entry",
            CREATED,
            step("doc"),
            step("attr", key="handle"),
            step("in_db"),
            step("attr", key="owner"),
            step("is_virtual"),
        ),
        script(
            "unbind_bound_entity",
            CREATED,
            step("add_entity"),
            step("attr", key="owner"),
            step("unbind"),
            step("is_alive"),
            step("is_virtual"),
            step("doc"),
            step("attr", key="owner"),
            step("attr", key="handle"),
        ),
        script("unbind_unbound_entity", NEW, step("unbind"), step("is_alive")),
        script("unbind_destroyed_entity", NEW, step("destroy"), step("unbind"), step("is_alive")),
        script(
            "create_db_entry_attribs",
            {"op": "create_db_entry", "type": "LINE", "as": "e", "dxfattribs": {"layer": "L"}},
            step("attr", key="layer"),
            step("dxftype"),
        ),
        script("create_db_entry_unknown_attrib", {"op": "create_db_entry", "type": "POINT", "as": "e", "dxfattribs": {"bogus": 1}}),
    ]
    return out


def test_registered_python_count():
    assert len(ENTITY_CLASSES) == 93


def test_114_factory(tmp_path):
    check(cases(), tmp_path)
