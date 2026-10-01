# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_413 (DXFGroup) and test_415 (layout management).

Op-scripts replayed on `ezdxf.new(version)` (oracle, shared with
test_doc_collections_parity) and on `collections_runner`. Every step yields
`{ok: value}` or `{error: ExcTypeName}`.

Every upstream test is ported. The `is` identity asserts become name lookups
(`layouts_get_is`) and `layout_info.alive` replaces `dxf_layout.is_alive`.
The module scoped `doc` fixtures are replayed as one stateful script per file,
in upstream test order. Group content is compared by length, dxftype and
handle membership (entity handles are deterministic on both sides).
"""

from __future__ import annotations

from ._bridge import assert_parity
from .test_doc_collections_parity import oracle_case

R2000 = "AC1015"
R2013 = "AC1027"


def op(_op, **kw):
    return {"op": _op, **kw}


def add(kind, as_, layout="msp", **kw):
    return op("add_entity", kind=kind, layout=layout, **{"as": as_}, **kw)


def group_new(name, as_):
    return op("groups_new", name=name, **{"as": as_})


GROUPS = [
    # test_new_group
    group_new("test1", "g1"),
    add("add_point", "p1", a=[0, 0]), add("add_line", "l1", a=[1, 1], b=[2, 2]),
    op("group_edit", group="g1", append=["p1", "l1"]),
    op("group_len", group="g1"), op("group_types", group="g1"), op("group_handles", group="g1"),
    op("group_contains", group="g1", ref="p1"),
    # test_unique_groups
    group_new("test2", "g2"), group_new("test2", "g2b"),
    # test_modify_group
    group_new("test3", "g3"),
    add("add_point", "p3", a=[0, 0]), add("add_line", "l3", a=[1, 1], b=[2, 2]),
    op("group_edit", group="g3", append=["p3", "l3"]), op("group_len", group="g3"),
    add("add_point", "p4", a=[3, 3]), add("add_point", "p5", a=[4, 4]),
    op("group_extend", group="g3", refs=["p4", "p5"]), op("group_len", group="g3"),
    op("group_extend", group="g3", refs=["p4"]), op("group_len", group="g3"),
    # test_can_not_add_invalid_block_entities
    group_new("test4", "g4"), op("new_block", name="Block4"),
    add("add_point", "bp4", layout="Block4", a=[0, 0]),
    op("group_edit", group="g4", append=["bp4"]), op("group_len", group="g4"),
    # test_can_not_add_invalid_table_entry
    group_new("test5", "g5"), op("layer", name="0", **{"as": "layer0"}),
    op("group_edit", group="g5", append=["layer0"]), op("group_len", group="g5"),
    # test_audit_filters_invalid_entities
    group_new("test6", "g6"), op("new_block", name="Block6"),
    add("add_point", "bp6", layout="Block6", a=[0, 0]),
    add("add_point", "mp6", a=[0, 0]), op("destroy", ref="mp6"),
    op("layer", name="0", **{"as": "layer6"}),
    op("group_push", group="g6", refs=["bp6", "mp6", "layer6"]),
    op("group_audit", group="g6"), op("group_len", group="g6"),
    # audit keeps valid same-layout entities
    group_new("keep", "gk"), add("add_point", "k1", a=[0, 0]),
    op("group_edit", group="gk", append=["k1"]), op("group_push", group="gk", refs=["k1"]),
    op("group_audit", group="gk"), op("group_len", group="gk"),
]


def n(name):
    return op("new_layout", name=name)


def lay(name, as_):
    return op("new_layout", name=name, **{"as": as_})


LAYOUTS = [
    # test_layout_dict_is_not_hard_owner
    op("layout_dict_hard_owner"),
    # test_create_new_layout
    lay("CreateNewLayout", "cnl"), n("CreateNewLayout"),
    op("layout_info", ref="cnl"), op("layout_attribs", ref="cnl"),
    # test_reserved_model_space_name
    *[
        s
        for name in ("Model", "MODEL", "model")
        for s in (
            n(name), op("layouts_delete", name=name),
            op("layouts_rename", old=name, new="XXX"), op("layouts_rename", old="XXX", new=name),
        )
    ],
    # test_case_insensitive_layout_names
    op("layouts_new", name="CaseInSensitive", **{"as": "cis"}),
    op("layout_info", ref="cis"), op("layouts_contains", name="CASEINSENSITIVE"),
    op("layouts_get_is", name="CASEINSENSITIVE", ref="cis"),
    op("layouts_new", name="CASEINSENSITIVE"),
    op("layouts_rename", old="CASEINSENSITIVE", new="CaseInSensitiveNewName"),
    op("layout_info", ref="cis"), op("layouts_contains", name="CaseInSensitive"),
    op("layouts_contains", name="CaseInSensitiveNewName"),
    op("layouts_delete", name="CASEINSENSITIVENEWNAME"), op("layouts_contains", name="CaseInSensitiveNewName"),
    # test_create_and_delete_new_layout
    lay("CreateAndDeleteNewLayout", "cad"), op("layout_info", ref="cad"),
    op("delete_layout", name="CreateAndDeleteNewLayout"),
    op("layout_gone", ref="cad", name="CreateAndDeleteNewLayout", block="*Paper_Space1"),
    op("delete_layout", name="CreateAndDeleteNewLayout"),
    # test_set_active_layout
    lay("SetActiveLayout", "sal"), op("set_active", name="SetActiveLayout"),
    op("layout_info", ref="sal"), op("set_active", name="Model"), op("set_active", name="Missing"),
    # test_rename_layout
    op("layouts_new", name="RenameMe", **{"as": "rm"}),
    op("layouts_rename", old="RenameMe", new="TheNewName"),
    op("layouts_contains", name="RenameMe"), op("layouts_contains", name="TheNewName"),
    op("layout_info", ref="rm"),
    # test_rename_not_existing_layout
    op("layouts_rename", old="LayoutDoesNotExist", new="XXX"),
    op("layouts_get_name", name="Missing"), op("layout_names"),
]


def test_413_415_layouts_groups(tmp_path):
    cases = [
        {"id": "413_groups", "version": R2013, "steps": GROUPS},
        {"id": "415_layouts", "version": R2000, "steps": LAYOUTS},
    ]
    assert_parity(cases, oracle_case, tmp_path, pkg="dxf-doc", bin="collections_runner")
