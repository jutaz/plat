# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_104_extension_dict (ExtensionDict / DXFEntity extension
dict API) on the `xdict_runner` op-script harness. Every case is replayed on
`ezdxf.new(version)` and on `dxf_doc::xdict_api`; a step yields `{ok: v}` or
`{error: ExcTypeName}`. Entities and extension dicts are addressed by script
names (`as`); identity asserts are ported as name lookups.

All 13 upstream tests are ported (the module scoped doc fixture is a fresh
document per case, `factory.bind(entity, doc)` is a no-op for entities added by
`msp.add_line`), plus error paths (absent dict, destroyed dict, graphic entries),
entry removal, xrecord / dictionary var entries and the copy of an entity with an
extension dictionary.
"""

from __future__ import annotations

import ezdxf
from ezdxf.entities import DXFEntity, factory
from ezdxf.entities.xdict import ExtensionDict

from ._bridge import assert_parity

VERSION = "AC1027"
PKG = "dxf-doc"
BIN = "xdict_runner"


def op(_op, **kw):
    return {"op": _op, **kw}


def line(name="e", layout="msp"):
    return op("add", kind="add_line", a=[0, 0], b=[10, 0], layout=layout, **{"as": name})


def newx(name="e", xd="x"):
    return op("new_extension_dict", ref=name, **{"as": xd})


def _layout(doc, name):
    if name == "msp":
        return doc.modelspace()
    if name == "psp":
        return doc.layout()
    return doc.blocks.get(name)


def _enc(n, e):
    if e is None:
        return None
    if isinstance(e, str):
        return ["str", e]
    for k, v in n.items():
        if v is e:
            return ["ent", k]
    return ["ent", e.dxftype() + "?"]


def _bind(n, s, e):
    if "as" in s and e is not None and not isinstance(e, str):
        n[s["as"]] = e


def step_run(doc, n, xds, s):
    o = s["op"]
    if o == "add":
        lay = _layout(doc, s.get("layout", "msp"))
        args = [tuple(s[k]) if isinstance(s[k], list) else s[k] for k in ("a", "b") if k in s]
        kw = {}
        if s.get("attribs"):
            kw["dxfattribs"] = s["attribs"]
        n[s["as"]] = getattr(lay, s["kind"])(*args, **kw)
    elif o == "new_block":
        doc.blocks.new(s["name"])
    elif o == "new_virtual":
        n[s["as"]] = DXFEntity() if s["type"] == "DXFENTITY" else factory.new(s["type"], {})
    elif o == "new_virtual_object":
        e = factory.new(s["type"], {})
        if s.get("handle"):
            e.dxf.handle = s["handle"]
        n[s["as"]] = e
    elif o == "unlink":
        _layout(doc, s["layout"]).unlink_entity(n[s["ref"]])
    elif o == "delete":
        _layout(doc, s["layout"]).delete_entity(n[s["ref"]])
    elif o == "destroy":
        n[s["ref"]].destroy()
    elif o == "purge_objects":
        doc.objects.purge()
    elif o == "in_objects":
        return n[s["ref"]] in doc.objects
    elif o == "alive":
        return n[s["ref"]].is_alive
    elif o == "handle":
        return n[s["ref"]].dxf.handle
    elif o == "dxftype":
        return n[s["ref"]].dxftype()
    elif o == "attr":
        return n[s["ref"]].dxf.get(s["key"])
    elif o == "get_default":
        return n[s["ref"]].dxf.get_default(s["key"])
    elif o == "has_app_data":
        return n[s["ref"]].has_app_data(s["appid"])
    elif o == "ocs":
        ocs = n[s["ref"]].ocs()
        uz = ocs.uz
        return {"uz": [round(uz.x, 12), round(uz.y, 12), round(uz.z, 12)], "transform": ocs.transform}
    elif o == "uuid":
        a, b = n[s["a"]], n[s["b"]]
        return [a.uuid == a.uuid, a.uuid != b.uuid]
    elif o == "set_len":
        return len({n[r] for r in s["refs"]})
    elif o == "eq":
        return n[s["a"]] == n[s["b"]]
    elif o == "copy":
        n[s["as"]] = n[s["ref"]].copy()
    elif o == "source_of_copy":
        return _enc(n, n[s["ref"]].source_of_copy)
    elif o == "set_source_of_copy":
        n[s["ref"]].set_source_of_copy(n[s["source"]])
    elif o == "del_source_of_copy":
        n[s["ref"]].del_source_of_copy()
    elif o == "has_source_block_reference":
        return n[s["ref"]].has_source_block_reference
    elif o == "source_block_reference":
        return _enc(n, n[s["ref"]].source_block_reference)
    elif o == "set_source_block_reference":
        n[s["ref"]].set_source_block_reference(n[s["insert"]])
    elif o == "del_source_block_reference":
        n[s["ref"]].del_source_block_reference()
    elif o == "get_layout":
        layout = n[s["ref"]].get_layout()
        return None if layout is None else layout.block_record.dxf.name
    elif o == "has_extension_dict":
        return n[s["ref"]].has_extension_dict
    elif o == "new_extension_dict":
        xds[s["as"]] = n[s["ref"]].new_extension_dict()
    elif o == "get_extension_dict":
        xds[s["as"]] = n[s["ref"]].get_extension_dict()
    elif o == "discard_extension_dict":
        n[s["ref"]].discard_extension_dict()
    elif o == "discard_empty_extension_dict":
        n[s["ref"]].discard_empty_extension_dict()
    elif o == "xd_new":
        xds[s["as"]] = ExtensionDict.new(s["owner"], doc)
    elif o == "xd_wrap":
        xds[s["as"]] = ExtensionDict(doc.objects.add_dictionary())
    elif o == "xd_dictionary":
        n[s["as"]] = xds[s["xd"]].dictionary
    elif o == "xd_dictionary_type":
        return xds[s["xd"]].dictionary.dxftype()
    elif o == "xd_handle":
        return xds[s["xd"]].handle
    elif o == "xd_is_alive":
        return xds[s["xd"]].is_alive
    elif o == "xd_has_valid_dictionary":
        return xds[s["xd"]].has_valid_dictionary
    elif o == "xd_owner_is_dict_handle":
        return n[s["ref"]].dxf.owner == xds[s["xd"]].dictionary.dxf.handle
    elif o == "xd_len":
        return len(xds[s["xd"]])
    elif o == "xd_keys":
        return list(xds[s["xd"]].keys())
    elif o == "xd_contains":
        return s["key"] in xds[s["xd"]]
    elif o == "xd_get":
        e = xds[s["xd"]].get(s["key"])
        _bind(n, s, e)
        return _enc(n, e)
    elif o == "xd_setitem":
        xds[s["xd"]][s["key"]] = n[s["ref"]]
    elif o == "xd_delitem":
        del xds[s["xd"]][s["key"]]
    elif o == "xd_discard":
        xds[s["xd"]].discard(s["key"])
    elif o == "xd_link":
        xds[s["xd"]].link_dxf_object(s["key"], n[s["ref"]])
    elif o == "xd_destroy":
        xds[s["xd"]].destroy()
    elif o == "xd_add_placeholder":
        n[s["as"]] = xds[s["xd"]].add_placeholder(s["name"])
    elif o == "xd_add_xrecord":
        n[s["as"]] = xds[s["xd"]].add_xrecord(s["name"])
    elif o == "xd_add_dictionary":
        n[s["as"]] = xds[s["xd"]].add_dictionary(s["name"], hard_owned=s.get("hard_owned", True))
    elif o == "xd_add_dictionary_var":
        n[s["as"]] = xds[s["xd"]].add_dictionary_var(s["name"], s["value"])
    else:
        raise NotImplementedError(o)
    return None


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    n, xds = {}, {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": step_run(doc, n, xds, s)})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def placeholder(name="p", xd="x", key="TEST"):
    return op("xd_add_placeholder", xd=xd, name=key, **{"as": name})


def make_cases():
    c = {}
    c["new_extension_dict"] = [
        line(), op("has_extension_dict", ref="e"), newx(),
        op("xd_dictionary_type", xd="x"), op("xd_len", xd="x"),
        placeholder(), op("xd_len", xd="x"),
        op("xd_dictionary", xd="x", **{"as": "d"}), op("attr", ref="p", key="owner"),
        op("xd_owner_is_dict_handle", xd="x", ref="p"),
        op("handle", ref="d"), op("xd_contains", xd="x", key="TEST"),
        op("xd_keys", xd="x"), op("has_extension_dict", ref="e"),
    ]
    c["direct_interface"] = [
        line(), newx(), placeholder(), op("xd_contains", xd="x", key="TEST"),
        op("xd_get", xd="x", key="TEST", **{"as": "p2"}),
        op("xd_setitem", xd="x", key="TEST2", ref="p"),
        op("xd_keys", xd="x"), op("xd_len", xd="x"),
    ]
    c["get_returns_none_for_non_existing"] = [
        op("xd_wrap", **{"as": "x"}), op("xd_get", xd="x", key="ABC"),
        op("xd_len", xd="x"),
    ]
    c["supports_handle_property"] = [
        op("xd_new", owner="ABBA", **{"as": "x"}), op("xd_handle", xd="x"),
        op("xd_dictionary", xd="x", **{"as": "d"}), op("attr", ref="d", key="owner"),
        op("attr", ref="d", key="hard_owned"),
    ]
    c["line_new_extension_dict"] = [
        line(), op("has_extension_dict", ref="e"), newx(), op("xd_dictionary", xd="x", **{"as": "d"}),
        op("dxftype", ref="d"), op("attr", ref="d", key="owner"), op("handle", ref="e"),
        op("has_app_data", ref="e", appid="{ACAD_XDICTIONARY"),
        op("has_extension_dict", ref="e"),
        op("get_extension_dict", ref="e", **{"as": "x2"}),
        op("xd_handle", xd="x"), op("xd_handle", xd="x2"),
    ]
    c["del_entity_with_ext_dict"] = [
        line(), newx(), op("xd_dictionary", xd="x", **{"as": "d"}),
        op("in_objects", ref="d"), op("delete", layout="msp", ref="e"),
        op("purge_objects"), op("xd_is_alive", xd="x"), op("in_objects", ref="d"),
        op("alive", ref="d"), op("alive", ref="e"), op("has_extension_dict", ref="e"),
    ]
    c["del_entity_with_ext_dict_entries"] = [
        line(), newx(), placeholder(), op("xd_add_xrecord", xd="x", name="XR", **{"as": "r"}),
        op("delete", layout="msp", ref="e"), op("alive", ref="p"), op("alive", ref="r"),
        op("in_objects", ref="p"), op("purge_objects"), op("in_objects", ref="p"),
        op("in_objects", ref="r"),
    ]
    c["discard_existing"] = [
        line(), newx(), op("xd_dictionary", xd="x", **{"as": "d"}), placeholder(),
        op("discard_extension_dict", ref="e"), op("alive", ref="p"), op("alive", ref="d"),
        op("xd_is_alive", xd="x"), op("has_extension_dict", ref="e"),
        op("xd_len", xd="x"),
    ]
    c["discard_non_existing"] = [
        line(), op("discard_extension_dict", ref="e"), op("has_extension_dict", ref="e"),
        op("discard_extension_dict", ref="e"),
    ]
    c["discard_empty"] = [
        line(), op("discard_empty_extension_dict", ref="e"), op("has_extension_dict", ref="e"),
        newx(), op("discard_empty_extension_dict", ref="e"),
        op("has_extension_dict", ref="e"), op("xd_is_alive", xd="x"),
    ]
    c["do_not_discard_non_empty"] = [
        line(), newx(), op("xd_add_placeholder", xd="x", name="PLACEHOLDER_KEY", **{"as": "p"}),
        op("discard_empty_extension_dict", ref="e"), op("has_extension_dict", ref="e"),
        op("xd_contains", xd="x", key="PLACEHOLDER_KEY"), op("xd_is_alive", xd="x"),
    ]
    c["multiple_destroy_calls"] = [
        line(), op("xd_new", owner="ABBA", **{"as": "x"}),
        op("xd_destroy", xd="x"), op("xd_destroy", xd="x"), op("xd_is_alive", xd="x"),
        op("has_extension_dict", ref="e"), op("xd_has_valid_dictionary", xd="x"),
    ]
    c["link_dxf_object"] = [
        op("xd_new", owner="ABBA", **{"as": "x"}), op("xd_handle", xd="x"),
        op("new_virtual_object", type="ACDBPLACEHOLDER", handle="FEFE", **{"as": "o"}),
        op("xd_link", xd="x", key="MyEntry", ref="o"), op("xd_contains", xd="x", key="MyEntry"),
        op("xd_owner_is_dict_handle", xd="x", ref="o"), op("attr", ref="o", key="owner"),
    ]
    c["link_graphic_entity_raises"] = [
        line(), op("xd_new", owner="ABBA", **{"as": "x"}),
        op("xd_link", xd="x", key="L", ref="e"), op("xd_setitem", xd="x", key="L", ref="e"),
        op("xd_contains", xd="x", key="L"),
    ]
    c["add_new_dictionary_to_xdict"] = [
        line(), newx(), op("xd_add_dictionary", xd="x", name="TEST", **{"as": "nd"}),
        op("attr", ref="nd", key="owner"), op("xd_handle", xd="x"),
        op("xd_owner_is_dict_handle", xd="x", ref="nd"), op("attr", ref="nd", key="hard_owned"),
        op("xd_add_dictionary", xd="x", name="SOFT", hard_owned=False, **{"as": "sd"}),
        op("attr", ref="sd", key="hard_owned"), op("xd_keys", xd="x"),
    ]
    c["add_xrecord_and_dictionary_var"] = [
        line(), newx(), op("xd_add_xrecord", xd="x", name="XR", **{"as": "r"}),
        op("dxftype", ref="r"), op("xd_owner_is_dict_handle", xd="x", ref="r"),
        op("xd_add_dictionary_var", xd="x", name="DV", value="hello", **{"as": "v"}),
        op("dxftype", ref="v"), op("attr", ref="v", key="value"),
        op("xd_get", xd="x", key="XR", **{"as": "r2"}), op("handle", ref="r2"),
        op("xd_keys", xd="x"), op("xd_len", xd="x"),
    ]
    c["delitem_and_discard"] = [
        line(), newx(), placeholder(key="A", name="a"), placeholder(key="B", name="b"),
        op("xd_delitem", xd="x", key="A"), op("alive", ref="a"), op("xd_keys", xd="x"),
        op("xd_delitem", xd="x", key="A"), op("xd_discard", xd="x", key="B"),
        op("alive", ref="b"), op("xd_keys", xd="x"), op("xd_discard", xd="x", key="B"),
    ]
    c["get_extension_dict_absent"] = [
        line(), op("get_extension_dict", ref="e", **{"as": "x"}),
        newx(), op("discard_extension_dict", ref="e"),
        op("get_extension_dict", ref="e", **{"as": "x"}),
    ]
    c["destroyed_dictionary_access"] = [
        line(), newx(), op("discard_extension_dict", ref="e"),
        op("xd_handle", xd="x"), op("xd_len", xd="x"), op("xd_dictionary", xd="x", **{"as": "d"}),
        op("xd_add_placeholder", xd="x", name="T", **{"as": "p"}),
    ]
    c["new_extension_dict_twice"] = [
        line(), newx(xd="x1"), placeholder(xd="x1"), newx(xd="x2"), op("xd_len", xd="x2"),
        op("get_extension_dict", ref="e", **{"as": "x3"}), op("xd_handle", xd="x3"),
        op("xd_handle", xd="x2"), op("xd_is_alive", xd="x1"), op("xd_len", xd="x1"),
    ]
    c["new_extension_dict_virtual_entity"] = [
        op("new_virtual", type="LINE", **{"as": "v"}), op("new_extension_dict", ref="v", **{"as": "x"}),
        op("has_extension_dict", ref="v"),
    ]
    c["destroy_entity_with_xdict"] = [
        line(), newx(), placeholder(), op("destroy", ref="e"), op("xd_is_alive", xd="x"),
        op("alive", ref="p"), op("alive", ref="e"), op("destroy", ref="e"),
    ]
    c["copy_entity_with_xdict"] = [
        line(), newx(), placeholder(), op("copy", ref="e", **{"as": "c"}),
        op("has_extension_dict", ref="c"), op("get_extension_dict", ref="c", **{"as": "cx"}),
        op("xd_keys", xd="cx"), op("xd_handle", xd="cx"), op("handle", ref="c"),
        op("has_extension_dict", ref="e"), op("xd_keys", xd="x"),
    ]
    c["paperspace_and_block_entities"] = [
        line("p", "psp"), newx("p"), placeholder(), op("delete", layout="psp", ref="p"),
        op("xd_is_alive", xd="x"), op("alive", ref="p"),
        op("new_block", name="TEST"), line("b", "TEST"), newx("b", "xb"),
        placeholder("pb", "xb"), op("delete", layout="TEST", ref="b"),
        op("xd_is_alive", xd="xb"), op("alive", ref="pb"),
    ]
    return [{"id": k, "version": VERSION, "steps": v} for k, v in c.items()]


def test_104_extension_dict_api(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg=PKG, bin=BIN)


def test_oracle_sanity():
    res = {c["id"]: oracle_case(c)["ok"] for c in make_cases()}
    steps = {c["id"]: c["steps"] for c in make_cases()}

    def find(case, opname, **kw):
        for s, r in zip(steps[case], res[case]):
            if s["op"] == opname and all(s.get(k) == v for k, v in kw.items()):
                return r
        raise KeyError

    assert find("discard_existing", "alive", ref="p") == {"ok": False}
    assert find("discard_empty", "has_extension_dict")["ok"] is False
    assert find("do_not_discard_non_empty", "has_extension_dict") == {"ok": True}
    assert find("get_extension_dict_absent", "get_extension_dict") == {"error": "AttributeError"}
    assert find("del_entity_with_ext_dict", "xd_is_alive") == {"ok": False}
