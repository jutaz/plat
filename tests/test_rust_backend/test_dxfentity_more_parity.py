# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: the parts of upstream test_110_dxfentity without a parity assertion:
uuid, set compatibility, `source_of_copy`, `source_block_reference`,
`get_dxf_default`, `ocs` and `get_layout`. Op-script on `xdict_runner`
(`dxf_doc::xdict_api`), reusing the session of test_extension_dict_api_parity.

Notes:
- `DXFEntity()` is a virtual `DXFENTITY` object in the Rust database;
  `Insert()` is a virtual INSERT.
- The uuid value itself is random, the case compares `[stable, distinct]`.
- Python object identity (`is`, set membership) is ported as record identity.
"""

from __future__ import annotations

from ._bridge import assert_parity
from .test_extension_dict_api_parity import BIN, PKG, VERSION, oracle_case, op


def virt(name, type_="DXFENTITY"):
    return op("new_virtual", type=type_, **{"as": name})


def make_cases():
    c = {}
    c["is_set_compatible"] = [
        virt("a"), virt("b"), virt("c"), op("set_len", refs=["a", "b", "c"]),
        op("set_len", refs=["a", "a", "b"]), op("eq", a="a", b="a"), op("eq", a="a", b="b"),
    ]
    c["default_constructor"] = [
        virt("e"), op("dxftype", ref="e"), op("handle", ref="e"), op("attr", ref="e", key="owner"),
        op("eq", a="e", b="e"),
    ]
    c["uuid"] = [virt("a"), virt("b"), op("handle", ref="a"), op("uuid", a="a", b="b")]
    c["is_alive_and_destroy"] = [
        virt("e"), op("alive", ref="e"), op("destroy", ref="e"), op("alive", ref="e"),
        op("destroy", ref="e"), op("destroy", ref="e"), op("alive", ref="e"),
    ]
    c["source_of_copy_none_for_new"] = [virt("e"), op("source_of_copy", ref="e")]
    c["set_source_of_copy"] = [
        virt("e"), op("set_source_of_copy", ref="e", source="e"), op("source_of_copy", ref="e"),
    ]
    c["set_source_of_copy_dead_source"] = [
        virt("e"), virt("s"), op("set_source_of_copy", ref="e", source="s"),
        op("source_of_copy", ref="e"), op("destroy", ref="s"), op("source_of_copy", ref="e"),
        op("set_source_of_copy", ref="e", source="s"), op("source_of_copy", ref="e"),
    ]
    c["del_missing_source_of_copy"] = [
        virt("e"), op("del_source_of_copy", ref="e"), op("source_of_copy", ref="e"),
        op("set_source_of_copy", ref="e", source="e"), op("del_source_of_copy", ref="e"),
        op("source_of_copy", ref="e"),
    ]
    c["copy_sets_source_of_copy"] = [
        op("add", kind="add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        op("copy", ref="l", **{"as": "c"}), op("source_of_copy", ref="c"),
        op("source_of_copy", ref="l"), op("handle", ref="c"),
    ]
    c["source_block_reference_none_for_new"] = [
        virt("e"), op("has_source_block_reference", ref="e"), op("source_block_reference", ref="e"),
    ]
    c["set_source_block_reference"] = [
        virt("e"), virt("i", "INSERT"), op("set_source_block_reference", ref="e", insert="i"),
        op("has_source_block_reference", ref="e"), op("source_block_reference", ref="e"),
    ]
    c["set_source_block_reference_twice"] = [
        virt("e"), virt("i1", "INSERT"), virt("i2", "INSERT"),
        op("set_source_block_reference", ref="e", insert="i1"),
        op("set_source_block_reference", ref="e", insert="i2"),
        op("source_block_reference", ref="e"),
    ]
    c["source_block_reference_dead_insert"] = [
        virt("e"), virt("i", "INSERT"), op("set_source_block_reference", ref="e", insert="i"),
        op("destroy", ref="i"), op("source_block_reference", ref="e"),
        op("has_source_block_reference", ref="e"),
    ]
    c["source_block_reference_needs_virtual"] = [
        op("add", kind="add_line", a=[0, 0], b=[1, 1], **{"as": "l"}), virt("i", "INSERT"),
        op("set_source_block_reference", ref="l", insert="i"), op("has_source_block_reference", ref="l"),
    ]
    c["do_not_copy_source_block_reference"] = [
        virt("e", "LINE"), virt("i", "INSERT"), op("set_source_block_reference", ref="e", insert="i"),
        op("copy", ref="e", **{"as": "c"}), op("has_source_block_reference", ref="c"),
        op("source_block_reference", ref="c"), op("source_of_copy", ref="c"),
    ]
    c["del_missing_source_block_reference"] = [
        virt("e"), op("del_source_block_reference", ref="e"),
        virt("i", "INSERT"), op("set_source_block_reference", ref="e", insert="i"),
        op("del_source_block_reference", ref="e"), op("has_source_block_reference", ref="e"),
    ]
    c["get_dxf_default"] = [
        op("add", kind="add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        op("get_default", ref="l", key="thickness"), op("attr", ref="l", key="thickness"),
        op("get_default", ref="l", key="layer"), op("get_default", ref="l", key="invalid"),
    ]
    c["ocs"] = [
        op("add", kind="add_line", a=[0, 0], b=[1, 1], **{"as": "l"}), op("ocs", ref="l"),
        op("add", kind="add_circle", a=[0, 0], b=1, attribs={"extrusion": [0, 1, 0]}, **{"as": "k"}),
        op("ocs", ref="k"),
    ]
    c["get_layout_model_space"] = [
        op("add", kind="add_circle", a=[0, 0], b=1, **{"as": "c"}), op("get_layout", ref="c"),
    ]
    c["get_layout_paper_space"] = [
        op("add", kind="add_circle", a=[0, 0], b=1, layout="psp", **{"as": "c"}), op("get_layout", ref="c"),
    ]
    c["get_layout_block"] = [
        op("new_block", name="TEST"),
        op("add", kind="add_circle", a=[0, 0], b=1, layout="TEST", **{"as": "c"}),
        op("get_layout", ref="c"),
    ]
    c["get_layout_without_layout"] = [
        op("add", kind="add_circle", a=[0, 0], b=1, **{"as": "c"}),
        op("unlink", layout="msp", ref="c"), op("get_layout", ref="c"),
    ]
    c["get_layout_virtual"] = [virt("v", "LINE"), op("get_layout", ref="v")]
    return [{"id": k, "version": VERSION, "steps": v} for k, v in c.items()]


def test_110_dxfentity_more(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg=PKG, bin=BIN)
