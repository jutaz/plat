# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Shared oracle for the copy-strategy / factory parity tests.

Cases are flat (`fn` + `args`) or op-scripts (`version` + `steps`) replayed on
`ezdxf.new(version)`. Every step yields `{ok: value}` or `{error: ExcName}`;
the Rust side is `dxf-doc` `copy_factory_runner`.
"""

from __future__ import annotations

from ezdxf import new as new_doc
from ezdxf.entities import DXFObject
from ezdxf.entities import factory
from ezdxf.entities.copy import (
    CopyNotSupported,
    CopySettings,
    CopyStrategy,
    default_copy,
)
from ezdxf.lldxf.extendedtags import ExtendedTags

from ._tags import freeze_tags
from ._bridge import assert_parity

PKG = "dxf-doc"
BIN = "copy_factory_runner"
VERSION = "AC1027"


class UnknownEntity(DXFObject):
    def copy(self, copy_strategy=default_copy):
        raise CopyNotSupported()


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        return [value.x, value.y, value.z]
    return value


def _step(doc, names, s):
    op = s["op"]
    e = names[s["ref"]] if "ref" in s else None
    if op in ("add_line", "add_point"):
        msp = doc.modelspace()
        attribs = s.get("dxfattribs", {})
        if op == "add_line":
            ent = msp.add_line(tuple(s["a"]), tuple(s["b"]), dxfattribs=attribs)
        else:
            ent = msp.add_point(tuple(s["a"]), dxfattribs=attribs)
        names[s["as"]] = ent
        return None
    if op == "new":
        names[s["as"]] = factory.new(s["type"])
        return None
    if op == "load":
        names[s["as"]] = factory.load(ExtendedTags.from_text(s["text"]))
        return None
    if op == "create_db_entry":
        names[s["as"]] = factory.create_db_entry(s["type"], s.get("dxfattribs", {}), doc)
        return None
    if op == "bind":
        factory.bind(e, doc)
        return None
    if op == "add_entity":
        doc.modelspace().add_entity(e)
        return None
    if op == "unbind":
        factory.unbind(e)
        return None
    if op == "destroy":
        e.destroy()
        return None
    if op == "doc":
        return e.doc is not None
    if op == "is_alive":
        return e.is_alive
    if op == "is_virtual":
        return e.is_virtual
    if op == "is_bound":
        return factory.is_bound(e, doc) is True and e.is_bound is True
    if op == "in_db":
        return e.dxf.handle in doc.entitydb
    if op == "dxftype":
        return e.dxftype()
    if op == "attr":
        return _freeze(getattr(e.dxf, s["key"]))
    if op == "set":
        setattr(e.dxf, s["key"], s["value"])
        return None
    if op == "same":
        return names[s["a"]] is names[s["b"]]
    if op == "copy":
        strategy = CopyStrategy(CopySettings(**s.get("settings", {})))
        clone = e.copy(strategy)
        names[s["as"]] = clone
        return None
    if op == "is_copy":
        return e.is_copy
    if op == "source_is":
        return e.source_of_copy is names[s["other"]]
    if op == "new_xdict":
        e.new_extension_dict()
        return None
    if op == "has_extension_dict":
        return e.has_extension_dict
    if op == "xdict_add_unknown":
        e.get_extension_dict().dictionary[s["key"]] = UnknownEntity()
        return None
    if op == "xdict_add":
        e.get_extension_dict().add_xrecord(s["key"])
        return None
    if op == "xdict_keys":
        return list(e.get_extension_dict().keys())
    if op == "set_xdata":
        e.set_xdata(s["appid"], [tuple(t) for t in s["tags"]])
        return None
    if op == "set_app_data":
        e.set_app_data(s["appid"], [tuple(t) for t in s["tags"]])
        return None
    if op == "has_xdata":
        return bool(e.has_xdata(s["appid"]))
    if op == "get_xdata":
        return freeze_tags(e.get_xdata(s["appid"]))
    if op == "has_app_data":
        return bool(e.has_app_data(s["appid"]))
    if op == "get_app_data":
        return freeze_tags(e.get_app_data(s["appid"]))
    if op == "set_reactors":
        e.set_reactors(s["handles"])
        return None
    if op == "get_reactors":
        return e.get_reactors()
    raise NotImplementedError(op)


def oracle_script(case):
    doc = new_doc(case["version"])
    names = {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": _step(doc, names, s)})
        except Exception as exc:
            out.append({"error": type(exc).__name__})
    return {"ok": out}


def oracle_flat(case):
    fn, args = case["fn"], case["args"]
    try:
        if fn == "is_registered":
            return {"ok": args[0] in factory.ENTITY_CLASSES}
        if fn == "class_dxftype":
            return {"ok": factory.cls(args[0]).DXFTYPE}
        if fn == "registry":
            return {"ok": sorted(factory.ENTITY_CLASSES)}
        if fn == "settings":
            return {"ok": list(CopySettings(**args[0]))}
    except Exception as exc:
        return {"error": type(exc).__name__}
    raise NotImplementedError(fn)


def oracle(case):
    return oracle_flat(case) if "fn" in case else oracle_script(case)


def script(case_id, *steps, version=VERSION):
    return {"id": case_id, "version": version, "steps": list(steps)}


def check(cases, tmp_path):
    assert_parity(cases, oracle, tmp_path, pkg=PKG, bin=BIN)
