# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: leftovers of upstream test_418 (copy / duplicate of entities with an
extension dictionary, `origin_of_copy` chains), test_312 (move/copy of virtual
entities) and test_219 (default attributes and setters of entities created in a
`VirtualLayout`) on the `misc_doc3_runner` op-script harness. Every case is
replayed on `ezdxf.new(version)` and on `dxf_doc::misc_doc3`.

Not ported: `Insert.virtual_entities()` keeping the extension dictionary of the
block entity (explode rebuilds entities from attribute dumps); the equivalent
virtual copy is covered with `copy`.
"""

from __future__ import annotations

import ezdxf
from ezdxf.layouts import VirtualLayout
from ezdxf.math import Vec3

from ._bridge import assert_parity

PKG = "dxf-doc"
BIN = "misc_doc3_runner"


def op(_op, **kw):
    return {"op": _op, **kw}


def line(name="e", layout="msp", **kw):
    return op("add", kind="add_line", a=[0, 0], b=[10, 0], layout=layout, **{"as": name}, **kw)


def vline(name="v", vl="vl", **kw):
    return op("add", kind="add_line", a=[0, 0], b=[10, 0], vl=vl, **{"as": name}, **kw)


def _layout(doc, name):
    return doc.modelspace() if name == "msp" else doc.layout()


def _enc(n, e):
    if e is None:
        return None
    for k, v in n.items():
        if v is e:
            return k
    return "?"


def _val(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, tuple):
        return list(v)
    return v


def _xdict_info(doc, n, s):
    e = n[s["ref"]]
    if not e.has_extension_dict:
        return None
    d = e.get_extension_dict().dictionary
    if not d.is_alive:
        return None
    owner = d.dxf.owner
    if owner is None:
        state = None
    elif owner == e.dxf.handle:
        state = "self"
    else:
        state = "other"
    keys = list(d.keys())
    entries = [d[k] for k in keys]
    other = None
    if "other" in s:
        o = n[s["other"]]
        other = o.has_extension_dict and o.get_extension_dict().dictionary is d
    return {
        "owner": state,
        "keys": keys,
        "types": [x.dxftype() for x in entries],
        "same_dict": other,
        "dict_in_objects": d.is_alive and d in doc.objects,
        "entries_in_objects": [x.is_alive and x in doc.objects for x in entries],
    }


def step_run(doc, n, vls, s):
    o = s["op"]
    if o == "add":
        args = [tuple(s[k]) if isinstance(s[k], list) else s[k] for k in ("a", "b", "c") if k in s]
        kw = {"dxfattribs": s["attribs"]} if s.get("attribs") else {}
        if "vl" in s:
            lay = vls.setdefault(s["vl"], VirtualLayout())
        else:
            lay = _layout(doc, s.get("layout", "msp"))
        n[s["as"]] = getattr(lay, s["kind"])(*args, **kw)
    elif o == "new_xdict":
        n[s["ref"]].new_extension_dict()
    elif o == "xdict_add":
        xd = n[s["ref"]].get_extension_dict()
        if s["kind"] == "xrecord":
            n[s["as"]] = xd.add_xrecord(s["name"])
        else:
            n[s["as"]] = xd.add_placeholder(s["name"])
    elif o == "duplicate":
        n[s["as"]] = doc.entitydb.duplicate_entity(n[s["ref"]])
    elif o == "copy":
        n[s["as"]] = n[s["ref"]].copy()
    elif o == "add_entity":
        _layout(doc, s.get("layout", "msp")).add_entity(n[s["ref"]])
    elif o == "xdict_info":
        return _xdict_info(doc, n, s)
    elif o == "is_virtual":
        return n[s["ref"]].is_virtual
    elif o == "source_of_copy":
        return _enc(n, n[s["ref"]].source_of_copy)
    elif o == "origin_of_copy":
        return _enc(n, n[s["ref"]].origin_of_copy)
    elif o == "attr":
        return _val(getattr(n[s["ref"]].dxf, s["key"]))
    elif o == "has":
        return n[s["ref"]].dxf.hasattr(s["key"])
    elif o == "set":
        setattr(n[s["ref"]].dxf, s["key"], s["value"])
    elif o == "db_len":
        return len(doc.entitydb)
    elif o == "len":
        return len(_layout(doc, s.get("layout", "msp")))
    elif o == "last":
        n[s["as"]] = list(_layout(doc, s.get("layout", "msp")))[-1]
    elif o == "owner_is_layout":
        lay = _layout(doc, s.get("layout", "msp"))
        return n[s["ref"]].dxf.owner == lay.layout_key
    elif o == "in_db":
        return n[s["ref"]].dxf.handle in doc.entitydb
    elif o == "vl_len":
        return len(vls.get(s["vl"], []))
    elif o == "vl_copy_all":
        vls[s["vl"]].copy_all_to_layout(_layout(doc, s.get("layout", "msp")))
    elif o == "vl_move_all":
        vls[s["vl"]].move_all_to_layout(_layout(doc, s.get("layout", "msp")))
    else:
        raise NotImplementedError(o)
    return None


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    n, vls = {}, {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": step_run(doc, n, vls, s)})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def newx(name="e"):
    return op("new_xdict", ref=name)


def ph(name="p", key="TEST", ref="e"):
    return op("xdict_add", ref=ref, name=key, kind="placeholder", **{"as": name})


def make_cases(version="AC1027"):
    c = {}
    c["origin_chain"] = [
        line(), op("copy", ref="e", **{"as": "c1"}), op("copy", ref="c1", **{"as": "c2"}),
        op("source_of_copy", ref="c1"), op("source_of_copy", ref="c2"),
        op("origin_of_copy", ref="c1"), op("origin_of_copy", ref="c2"),
        op("add_entity", ref="c1"), op("origin_of_copy", ref="c2"),
        op("origin_of_copy", ref="e"), op("source_of_copy", ref="e"),
    ]
    c["origin_chain_bound_first"] = [
        line(), op("copy", ref="e", **{"as": "c1"}), op("add_entity", ref="c1"),
        op("copy", ref="c1", **{"as": "c2"}), op("origin_of_copy", ref="c2"),
        op("copy", ref="c2", **{"as": "c3"}), op("origin_of_copy", ref="c3"),
        op("source_of_copy", ref="c3"),
    ]
    c["duplicate_with_xdict"] = [
        line(), newx(), ph(), ph("q", "OTHER"), op("db_len"),
        op("duplicate", ref="e", **{"as": "d"}), op("db_len"),
        op("xdict_info", ref="e"), op("xdict_info", ref="d", other="e"),
        op("source_of_copy", ref="d"), op("is_virtual", ref="d"), op("in_db", ref="d"),
    ]
    c["duplicate_without_xdict"] = [
        line(), op("duplicate", ref="e", **{"as": "d"}), op("xdict_info", ref="d"),
        op("in_db", ref="d"), op("source_of_copy", ref="d"), op("len"),
    ]
    c["virtual_copy_with_xdict"] = [
        line(), newx(), ph(), op("copy", ref="e", **{"as": "c"}),
        op("is_virtual", ref="c"), op("xdict_info", ref="c", other="e"),
        op("xdict_info", ref="e"), op("add_entity", ref="c"),
        op("is_virtual", ref="c"), op("xdict_info", ref="c", other="e"),
        op("in_db", ref="c"), op("owner_is_layout", ref="c"), op("len"),
    ]
    c["virtual_line_defaults"] = [
        vline(), op("attr", ref="v", key="layer"), op("attr", ref="v", key="color"),
        op("attr", ref="v", key="linetype"), op("attr", ref="v", key="ltscale"),
        op("attr", ref="v", key="invisible"), op("attr", ref="v", key="extrusion"),
        op("has", ref="v", key="true_color"), op("has", ref="v", key="color_name"),
        op("has", ref="v", key="transparency"), op("has", ref="v", key="shadow_mode"),
        op("has", ref="v", key="layer"), op("has", ref="v", key="owner"),
        op("is_virtual", ref="v"), op("attr", ref="v", key="start"),
    ]
    c["virtual_line_setters"] = [
        vline(), op("set", ref="v", key="true_color", value=0x0A0B0C),
        op("attr", ref="v", key="true_color"), op("has", ref="v", key="true_color"),
        op("set", ref="v", key="transparency", value=0x02000080),
        op("attr", ref="v", key="transparency"),
        op("set", ref="v", key="color", value=3), op("attr", ref="v", key="color"),
        op("set", ref="v", key="layer", value="X"), op("attr", ref="v", key="layer"),
    ]
    c["virtual_defaults_other_types"] = [
        op("add", kind="add_point", a=[1, 2], vl="vl", **{"as": "p"}),
        op("attr", ref="p", key="location"), op("attr", ref="p", key="color"),
        op("add", kind="add_circle", a=[1, 2], b=3, vl="vl", **{"as": "ci"}),
        op("attr", ref="ci", key="radius"), op("attr", ref="ci", key="center"),
        op("vl_len", vl="vl"),
    ]
    c["virtual_copy_move_all"] = [
        vline("v1"), vline("v2"), op("vl_len", vl="vl"),
        op("vl_copy_all", vl="vl"), op("len"), op("vl_len", vl="vl"),
        op("vl_move_all", vl="vl"), op("len"), op("vl_len", vl="vl"),
        op("db_len"),
    ]
    c["virtual_copy_move_all_paperspace"] = [
        vline("v1"), op("vl_move_all", vl="vl", layout="psp"), op("len", layout="psp"),
        op("last", layout="psp", **{"as": "l"}), op("owner_is_layout", ref="l", layout="psp"),
        op("owner_is_layout", ref="l"),
    ]
    c["unsupported_attr"] = [
        line(), op("attr", ref="e", key="no_such_attr"), op("has", ref="e", key="no_such_attr"),
    ]
    return [{"id": k, "version": version, "steps": v} for k, v in c.items()]


def test_418_219_312_misc_ac1027(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg=PKG, bin=BIN)


def test_219_misc_ac1018(tmp_path):
    assert_parity(make_cases("AC1018"), oracle_case, tmp_path, pkg=PKG, bin=BIN)


def test_219_misc_ac1015(tmp_path):
    assert_parity(make_cases("AC1015"), oracle_case, tmp_path, pkg=PKG, bin=BIN)


def test_oracle_sanity():
    res = {c["id"]: oracle_case(c)["ok"] for c in make_cases()}
    assert res["origin_chain"][5] == {"ok": "e"}
    assert res["origin_chain"][6] == {"ok": "e"}
    assert res["origin_chain"][8] == {"ok": "c1"}
    assert res["virtual_copy_with_xdict"][5]["ok"]["owner"] is None
