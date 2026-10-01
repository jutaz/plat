# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_403 (EntityDB), test_404b (object collections) and
test_409 (create objects).

Each case is an op-script replayed on the Python oracle (`EntityDB()` for
version "db", else `ezdxf.new(version)`) and on `collections_runner`. Every step
yields `{ok: value}` or `{error: ExcTypeName}`. Entities are referred to by
script names; the identity (`is`) asserts are ported as name lookups or
handle / alive comparisons.

Every upstream test is ported. Notes:
- 404b `collection_ro` locks the entity database as a read-only guard; locking
  is a debugging aid and has no Rust counterpart, the getter checks run on an
  unlocked document (the getters do not write).
- 404b module scoped `collection_rw` is replayed as one stateful script in the
  upstream test order.
"""

from __future__ import annotations

import ezdxf
from ezdxf.entities import is_dxf_object
from ezdxf.entitydb import EntityDB
from ezdxf.entities.dxfentity import DXFEntity
from ezdxf.audit import Auditor

from ._bridge import assert_parity

DB = "db"
R2000 = "AC1015"
R2013 = "AC1027"

_OBJECT_TABLE_NAMES = [
    "ACAD_COLOR", "ACAD_GROUP", "ACAD_LAYOUT", "ACAD_MATERIAL", "ACAD_MLEADERSTYLE",
    "ACAD_MLINESTYLE", "ACAD_PLOTSETTINGS", "ACAD_PLOTSTYLENAME", "ACAD_SCALELIST",
    "ACAD_TABLESTYLE", "ACAD_VISUALSTYLE",
]


def new(name, handle=None):
    s = {"op": "new", "as": name}
    if handle is not None:
        s["handle"] = handle
    return s


def op(_op, **kw):
    return {"op": _op, **kw}


def fixture_db():
    return [new("E", "FFFF"), op("set", ref="E", handle="FEFE")]


DB_CASES = {
    "get_value": fixture_db() + [op("getitem", handle="FEFE")],
    "set_value": fixture_db() + [new("N", "FEFE"), op("set", ref="N", handle="FEFE"), op("getitem", handle="FEFE")],
    "del_value": fixture_db() + [op("del", handle="FEFE"), op("getitem", handle="FEFE"), op("len")],
    "delete_entity": [new("E"), op("add", ref="E"), op("len"), op("delete_entity", ref="E"), op("len")],
    "delete_dead_entity": [
        new("E", "FEFE"), op("add", ref="E"), op("len"), op("destroy", ref="E"),
        op("delete_entity", ref="E"), op("contains", handle="FEFE"), op("len"),
    ],
    "keys": fixture_db() + [op("keys")],
    "values": fixture_db() + [op("values")],
    "items": fixture_db() + [op("items")],
    "get": fixture_db() + [op("get", handle="ABCD"), op("get", handle="FEFE")],
    "add_tags": [new("E", "FFFF"), op("add", ref="E"), op("contains", handle="FFFF")],
    "len": fixture_db() + [op("len")],
    "restore_integrity_purge": [
        new("E"), op("add", ref="E"), op("len"), op("audit"), op("len"),
        op("destroy", ref="E"), op("audit"), op("len"),
    ],
    "restore_integrity_recover": [
        new("E", "ABBA"), op("add", ref="E"), op("len"), op("set_handle", ref="E", value="FEFE"),
        op("contains", handle="ABBA"), op("contains", handle="FEFE"), op("audit"), op("len"),
        op("contains", handle="FEFE"), op("contains", handle="ABBA"),
    ],
    "restore_integrity_remove_invalid_none": [
        new("E"), op("add", ref="E"), op("len"), op("set_handle", ref="E", value=None), op("audit"), op("len"),
    ],
    "restore_integrity_remove_invalid_handle": [
        new("E", "ABBA"), op("add", ref="E"), op("len"), op("set_handle", ref="E", value="XFFF"),
        op("audit"), op("len"),
    ],
    "add_entity_multiple_times": [
        new("E"), op("add", ref="E"), op("handle", ref="E"), op("len"),
        op("add", ref="E"), op("handle", ref="E"), op("len"),
    ],
    "discard_contained_entity": [
        new("E"), op("add", ref="E"), op("len"), op("discard", ref="E"), op("len"), op("handle", ref="E"),
    ],
    "discard_entity_with_none_handle": [
        new("E"), op("handle", ref="E"), op("discard", ref="E"), op("discard", ref="E"),
    ],
    "discard_entity_with_handle_not_in_database": [
        new("E"), op("set_handle", ref="E", value="ABBA"), op("contains", handle="ABBA"),
        op("discard", ref="E"), op("discard", ref="E"), op("handle", ref="E"),
    ],
    "trashcan_context_manager": [new(f"E{i}") for i in range(5)]
    + [op("add", ref=f"E{i}") for i in range(5)]
    + [op("trashcan", indices=[0, 1]), op("len"), op("alive", ref="E0"), op("alive", ref="E1")],
    "reset_entity_handle": [
        new("E"), op("add", ref="E"), op("reset_handle", ref="E", handle="FEFE"),
        op("handle", ref="E"), op("contains", handle="FEFE"),
    ],
    "can_not_reset_entity_handle": [
        new("E1"), new("E2"), op("add", ref="E1"), op("add", ref="E2"), op("handle", ref="E1"),
        op("reset_handle", ref="E1", handle_of="E2"), op("handle", ref="E1"),
    ],
    "query_method_exist": [new("E1"), new("E2"), op("add", ref="E1"), op("add", ref="E2"), op("query_len")],
}

M = {"coll": "mleader"}


def c(_op, **kw):
    return {"op": _op, **M, **kw}


RO = [
    c("coll_len"), c("coll_iter_len"), c("coll_unique", name="STANDARD"),
    c("coll_contains", name="Standard"), c("coll_contains", name="STANDARD"),
    c("coll_getitem_name", name="Standard"), c("coll_getitem_name", name="STANDARD"),
    c("coll_get_name", name="Standard"), c("coll_get_name", name="STANDARD"),
    c("coll_getitem_name", name="Missing"), c("coll_get_name", name="Missing"),
]

RW = [
    c("coll_new", name="New1"),
    c("coll_len"), c("coll_new", name="New2"), c("coll_len"), c("coll_contains", name="NEW2"),
    c("coll_new", name="New3"), c("coll_new", name="NEW3"), c("coll_new", name="New:"),
    c("coll_len"), c("coll_new", name="Del1"), c("coll_delete", name="DEL1"), c("coll_len"),
    c("coll_delete", name="DEL2"), c("coll_len"),
    c("coll_dup", name="STANDARD", new="Dup1"), c("coll_len"),
    c("coll_dup", name="NON_EXISTING_ENTRY", new="Dup1"),
    c("coll_len"), c("coll_dup", name="STANDARD", new="Dup2", **{"as": "obj1"}),
    c("coll_dup", name="Standard", new="DUP2", **{"as": "obj2"}),
    {"op": "ref_same", "a": "obj1", "b": "obj2"}, c("coll_get_is", name="Dup2", ref="obj2"), c("coll_len"),
    c("coll_bind", name="Standard", **{"as": "obj0"}),
    c("coll_dup", name="STANDARD", new="Dup3", **{"as": "obj3"}),
    {"op": "same_content", "a": "obj0", "b": "obj3"},
    c("coll_dup", name="STANDARD", new="Dup4", **{"as": "obj4"}), {"op": "in_objects", "ref": "obj4"},
    c("coll_dup", name="Standard", new="New:"),
]

CASES_404B = {
    "collection_ro": RO,
    "collection_rw": RW,
    "clear": [c("coll_clear"), c("coll_len")],
}

CASES_409 = {
    "setup_rootdict": [op("rootdict_type")],
    "add_new_sub_dict": [op("rootdict_add_dict", key="A_SUB_DICT")],
    "required_tables": [op("rootdict_contains", key=n) for n in _OBJECT_TABLE_NAMES],
    "plot_style_name_table": [op("plotstyle")],
}


def make_cases():
    cases = [{"id": f"403_{k}", "version": DB, "steps": v} for k, v in DB_CASES.items()]
    cases += [{"id": f"404b_{k}", "version": R2013, "steps": v} for k, v in CASES_404B.items()]
    cases += [{"id": f"409_{k}", "version": R2000, "steps": v} for k, v in CASES_409.items()]
    return cases


def _name_of(names, entity):
    for k, v in names.items():
        if v is entity:
            return k
    return None


def db_step(db, names, s):
    o = s["op"]
    if o == "new":
        names[s["as"]] = DXFEntity.new(handle=s["handle"]) if "handle" in s else DXFEntity()
    elif o == "set":
        db[s["handle"]] = names[s["ref"]]
    elif o == "getitem":
        return _name_of(names, db[s["handle"]])
    elif o == "get":
        return _name_of(names, db.get(s["handle"]))
    elif o == "del":
        del db[s["handle"]]
    elif o == "len":
        return len(db)
    elif o == "keys":
        return list(db.keys())
    elif o == "values":
        return [_name_of(names, e) for e in db.values()]
    elif o == "items":
        return [[h, _name_of(names, e)] for h, e in db.items()]
    elif o == "contains":
        return s["handle"] in db
    elif o == "add":
        db.add(names[s["ref"]])
    elif o == "delete_entity":
        db.delete_entity(names[s["ref"]])
    elif o == "destroy":
        names[s["ref"]].destroy()
    elif o == "discard":
        db.discard(names[s["ref"]])
    elif o == "audit":
        db.audit(Auditor(ezdxf.new()))
    elif o == "trashcan":
        handles = list(db.keys())
        with db.trashcan() as trashcan:
            for i in s["indices"]:
                trashcan.add(handles[i])
    elif o == "reset_handle":
        handle = names[s["handle_of"]].dxf.handle if "handle_of" in s else s["handle"]
        return db.reset_handle(names[s["ref"]], handle)
    elif o == "handle":
        return names[s["ref"]].dxf.handle
    elif o == "set_handle":
        names[s["ref"]].dxf.handle = s["value"]
    elif o == "alive":
        return names[s["ref"]].is_alive
    elif o == "query_len":
        return len(db.query())
    else:
        raise NotImplementedError(o)
    return None


def _coll(doc, s):
    return doc.mleader_styles if s["coll"] == "mleader" else doc.groups


def _attribs(obj):
    a = obj.dxf.all_existing_dxf_attribs()
    del a["handle"]
    del a["name"]
    return a


def doc_step(doc, names, s):
    o = s["op"]
    if o in ("coll_len", "coll_iter_len"):
        coll = _coll(doc, s)
        return len(coll) if o == "coll_len" else len(list(coll))
    if o == "coll_unique":
        return _coll(doc, s).is_unique_name(s["name"])
    if o == "coll_contains":
        return s["name"] in _coll(doc, s)
    if o == "coll_getitem_name":
        return _coll(doc, s)[s["name"]].dxf.name
    if o == "coll_get_name":
        return _coll(doc, s).get(s["name"]).dxf.name
    if o == "coll_get_is":
        return _coll(doc, s).get(s["name"]) is names[s["ref"]]
    if o in ("coll_new", "coll_dup"):
        coll = _coll(doc, s)
        obj = coll.new(s["name"]) if o == "coll_new" else coll.duplicate_entry(s["name"], s["new"])
        if "as" in s:
            names[s["as"]] = obj
        return {"is_object": is_dxf_object(obj), "name": obj.dxf.name}
    if o == "coll_bind":
        names[s["as"]] = _coll(doc, s)[s["name"]]
    elif o == "coll_delete":
        _coll(doc, s).delete(s["name"])
    elif o == "coll_clear":
        _coll(doc, s).clear()
    elif o == "ref_same":
        return names[s["a"]] is names[s["b"]]
    elif o == "same_content":
        a, b = names[s["a"]], names[s["b"]]
        return {
            "count_gt_1": len(_attribs(a)) > 1,
            "attribs": _attribs(a) == _attribs(b),
            "reactors": a.get_reactors() == b.get_reactors(),
        }
    elif o == "in_objects":
        return names[s["ref"]].dxf.handle in doc.objects
    elif o == "rootdict_type":
        return doc.rootdict.dxftype()
    elif o == "rootdict_add_dict":
        root = doc.rootdict
        d = root.add_new_dict(s["key"])
        return {"type": d.dxftype(), "len": len(d), "in_root": s["key"] in root,
                "owner_ok": root.dxf.handle == d.dxf.owner}
    elif o == "rootdict_contains":
        return s["key"] in doc.rootdict
    elif o == "plotstyle":
        table = doc.rootdict["ACAD_PLOTSTYLENAME"]
        holder = table["Normal"]
        return [table.dxftype(), holder.dxftype(), holder.dxf.owner == table.dxf.handle]
    elif o == "layout_dict_hard_owner":
        return doc.rootdict["ACAD_LAYOUT"].is_hard_owner
    else:
        return layout_group_step(doc, names, s)
    return None


def layout_group_step(doc, names, s):
    o = s["op"]
    layouts = names.setdefault("$layouts", {})
    if o in ("new_layout", "layouts_new"):
        layout = doc.new_layout(s["name"]) if o == "new_layout" else doc.layouts.new(s["name"])
        if "as" in s:
            layouts[s["as"]] = layout
    elif o == "delete_layout":
        doc.delete_layout(s["name"])
    elif o == "layouts_delete":
        doc.layouts.delete(s["name"])
    elif o == "layouts_rename":
        doc.layouts.rename(s["old"], s["new"])
    elif o == "set_active":
        doc.layouts.set_active_layout(s["name"])
    elif o == "layouts_contains":
        return s["name"] in doc.layouts
    elif o == "layouts_get_is":
        return doc.layouts.get(s["name"]) is layouts[s["ref"]]
    elif o == "layouts_get_name":
        return doc.layouts.get(s["name"]).name
    elif o == "layout_names":
        return doc.layouts.names_in_taborder()
    elif o == "layout_info":
        layout = layouts[s["ref"]]
        rec = layout.block_record
        return {
            "name": layout.name,
            "in_objects": layout.dxf_layout in doc.objects,
            "in_dict": layout.name in doc.rootdict["ACAD_LAYOUT"],
            "rec_in_records": rec.dxf.name in doc.block_records,
            "rec_in_blocks": rec.dxf.name in doc.blocks,
            "record_name": layout.block_record_name,
            "key_is_psp": layout.layout_key == doc.block_records.get("*Paper_Space").dxf.handle,
            "alive": layout.dxf_layout.is_alive,
        }
    elif o == "layout_gone":
        layout = layouts[s["ref"]]
        return [
            layout.dxf_layout in doc.objects,
            s["name"] in doc.rootdict["ACAD_LAYOUT"],
            layout.block_record.is_alive,
            s["block"] in doc.blocks,
        ]
    elif o == "layout_attribs":
        layout = layouts[s["ref"]]
        dxf = layout.dxf_layout.dxf
        return {
            "owner_ok": dxf.owner == doc.rootdict["ACAD_LAYOUT"].dxf.handle,
            "taborder": dxf.taborder,
            "limmin": [float(x) for x in dxf.limmin],
            "limmax": [float(x) for x in dxf.limmax],
        }
    elif o == "new_block":
        doc.blocks.new(s["name"])
    elif o == "add_entity":
        layout = doc.modelspace() if s["layout"] == "msp" else doc.blocks.get(s["layout"])
        args = [s[k] for k in ("a", "b") if k in s]
        e = getattr(layout, s["kind"])(*args)
        names[s["as"]] = e
    elif o == "layer":
        names[s["as"]] = doc.layers.get(s["name"])
    elif o == "destroy":
        names[s["ref"]].destroy()
    elif o == "groups_new":
        names[s["as"]] = doc.groups.new(s["name"])
    elif o == "group_edit":
        with names[s["group"]].edit_data() as g:
            for n in s["append"]:
                g.append(names[n])
    elif o == "group_extend":
        names[s["group"]].extend([names[n] for n in s["refs"]])
    elif o == "group_push":
        names[s["group"]]._data.extend([names[n] for n in s["refs"]])
    elif o == "group_audit":
        names[s["group"]].audit(Auditor(doc))
    elif o == "group_len":
        return len(names[s["group"]])
    elif o == "group_types":
        return [e.dxftype() for e in names[s["group"]]]
    elif o == "group_handles":
        return len(list(names[s["group"]].handles()))
    elif o == "group_contains":
        return names[s["ref"]].dxf.handle in names[s["group"]]
    else:
        raise NotImplementedError(o)
    return None


def oracle_case(case):
    names: dict = {}
    if case["version"] == DB:
        target = EntityDB()
        step = db_step
    else:
        target = ezdxf.new(case["version"])
        step = doc_step
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": step(target, names, s)})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_403_404b_409_collections(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="collections_runner")
