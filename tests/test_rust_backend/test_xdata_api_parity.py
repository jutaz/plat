# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.entities.xdata` evaluated against Rust.

Mirrors `test_105_xdata.py` (XData, XDataUserList, XDataUserDict,
transform_xdata_tags, encoded XDATA tags). The op-script session is replayed by
the Python oracle below and by `dxf-entity` runner `xdata_runner`.

The `XDataUserList.entity()` / `XDataUserDict.entity()` classmethods run on a
`DXFEntity` (`e_*` ops; the Rust side models the entity's `xdata` slot, `None`
until the context manager creates it). The instance context manager
(`with XDataUserList(xdata) as l:`) is covered via the `*_ctx_*` ops.
"""

from __future__ import annotations

import copy

import pytest

from ezdxf.entities import DXFEntity

from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tags import (
    Tags,
    find_begin_and_end_of_encoded_xdata_tags,
)
from ezdxf.lldxf.types import tuples_to_tags
from ezdxf.entities.xdata import (
    XData,
    XDataUserDict,
    XDataUserList,
    transform_xdata_tags,
)
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

PKG = "dxf-entity"
BIN = "xdata_runner"

XDATA_TEXT = """0
DXFENTITY
1001
MOZMAN
1000
DataStr1
1000
DataStr2
1040
3.14
1001
ACAD
1000
AutoDesk
1000
Revit
"""

SAFE_TEXT = """0
DXFENTITY
1001
MOZMAN
1000
DataStr1
1000
DataStr2
1007
XXX
1040
3.14
1001
ACAD
1000
AutoDesk
1000
Revit
"""

TRANSFORM_TEXT = """0
DXFENTITY
1001
EZDXF
1010
10
1010
20
1010
30
1011
11
1011
21
1011
31
1012
12
1012
22
1012
32
1013
13
1013
23
1013
33
1013
0
1013
0
1013
0
1041
2
1042
2
"""

COLUMNS_SPEC = """1001
ACAD
1000
ACAD_MTEXT_COLUMN_INFO_BEGIN
1000
ACAD_MTEXT_COLUMN_INFO_END
"""
WITHOUT_END_TAG = """1000
ACAD_MTEXT_COLUMN_INFO_BEGIN
"""
WITHOUT_BEGIN_TAG = """1000
ACAD_MTEXT_COLUMN_INFO_END
"""

LIST1 = """0
DXFENTITY
1001
EZDXF
1000
DefaultList
1002
{
1000
VALUE
1000
CONTENT
1002
}
"""
USER_LIST = LIST1.replace("EZDXF", "MyAppID").replace("DefaultList", "MyUserList")
DICT1 = """0
DXFENTITY
1001
EZDXF
1000
DefaultDict
1002
{
1000
Key0
1000
StringValue
1000
Float
1040
3.1415
1002
}
"""
USER_DICT = """0
DXFENTITY
1001
MyAppID
1000
MyUserDict
1002
{
1000
MyKey
1000
MyString
1000
Int
1071
65535
1002
}
"""


# ---------------------------------------------------------------- oracle


def _dec(v):
    if isinstance(v, dict) and "v" in v:
        return Vec3(v["v"])
    if isinstance(v, list):
        return tuple(_dec(x) for x in v)
    return v


def _enc(v):
    if isinstance(v, Vec3):
        return {"v": [v.x, v.y, v.z]}
    if isinstance(v, (list, tuple)):
        return [_enc(x) for x in v]
    return v


def _matrix(spec):
    a = spec["args"]
    return {
        "translate": Matrix44.translate,
        "scale": Matrix44.scale,
        "scale_uniform": Matrix44.scale,
        "rotate_z": Matrix44.z_rotate,
    }[spec["op"]](*a)


def _groups(text, safe):
    xtags = ExtendedTags.from_text(text)
    return XData.safe_init(xtags.xdata) if safe else XData(xtags.xdata)


def _pairs(pairs):
    return [(c, _dec(v)) for c, v in pairs]


def _step(st, step):
    op = step["op"]
    x = step.get("x", "x")
    X = st["x"]
    if op == "x_new":
        X[x] = _groups(step["text"], step.get("safe", False)) if "text" in step else XData()
        return None
    if op == "x_clone":
        X[step["into"]] = copy.deepcopy(X[x])
        return None
    if op == "x_len":
        return len(X[x])
    if op == "x_has":
        return step["appid"] in X[x]
    if op == "x_add":
        X[x].add(step["appid"], _pairs(step["tags"]))
        return None
    if op == "x_get":
        return freeze_tags(X[x].get(step["appid"]))
    if op == "x_discard":
        X[x].discard(step["appid"])
        return None
    if op == "x_export":
        return [freeze_tags(t) for t in X[x].data.values()]
    if op == "x_has_xlist":
        return X[x].has_xlist(step["appid"], step["name"])
    if op == "x_get_xlist":
        return freeze_tags(X[x].get_xlist(step["appid"], step["name"]))
    if op == "x_set_xlist":
        X[x].set_xlist(step["appid"], step["name"], _pairs(step["tags"]))
        return None
    if op == "x_replace_xlist":
        X[x].replace_xlist(step["appid"], step["name"], _pairs(step["tags"]))
        return None
    if op == "x_discard_xlist":
        X[x].discard_xlist(step["appid"], step["name"])
        return None
    if op == "x_transform":
        X[x].transform(_matrix(step["m"]))
        return None
    if op == "x_tags_transform":
        tags = Tags(tuples_to_tags([(c, _dec(v)) for c, v in step["tags"]]))
        return freeze_tags(Tags(transform_xdata_tags(tags, _matrix(step["m"]))))
    if op == "x_find_encoded":
        tags = Tags.from_text(step["text"])
        return list(find_begin_and_end_of_encoded_xdata_tags(step["name"], tags))
    if op == "e_new":
        e = DXFEntity()
        if "text" in step:
            e.xdata = _groups(step["text"], False)
        st["e"][step["e"]] = e
        return None
    if op == "e_has_xdata":
        return st["e"][step["e"]].xdata is not None
    if op == "e_get":
        return freeze_tags(st["e"][step["e"]].xdata.get(step["appid"]))
    if op in ("e_ctx_list", "e_ctx_dict"):
        e = st["e"][step["e"]]
        kw = {k: step[k] for k in ("name", "appid") if k in step}
        cls = XDataUserList if op == "e_ctx_list" else XDataUserDict
        with cls.entity(e, **kw) as c:
            if op == "e_ctx_list":
                c.extend(_dec(v) for v in step["values"])
            else:
                for k, v in step["items"]:
                    c[_dec(k)] = _dec(v)
            if step.get("fail"):
                raise RuntimeError("fail")
        return None
    if op == "l_new":
        name = step["l"]
        xname = step.get("x", "x")
        X.setdefault(xname, XData())
        kw = {k: step[k] for k in ("name", "appid") if k in step}
        st["l"][name] = XDataUserList(X[xname], **kw)
        return None
    if op.startswith("l_"):
        lst = st["l"][step["l"]]
        if op == "l_len":
            return len(lst)
        if op == "l_all":
            return _enc(list(lst))
        if op == "l_get":
            if "slice" in step:
                a, b = step["slice"]
                return _enc(lst[a:b])
            return _enc(lst[step["index"]])
        if op == "l_set":
            lst[step["index"]] = _dec(step["value"])
            return None
        if op == "l_insert":
            lst.insert(step["index"], _dec(step["value"]))
            return None
        if op == "l_del":
            del lst[step["index"]]
            return None
        if op == "l_append":
            lst.append(_dec(step["value"]))
            return None
        if op in ("l_extend", "l_ctx_extend"):
            lst.extend(_dec(v) for v in step["values"])
            if op == "l_ctx_extend":
                lst.__exit__(None, None, None)
            return None
        if op == "l_clear":
            lst.clear()
            return None
        if op == "l_commit":
            lst.commit()
            return None
    if op == "d_new":
        name = step["d"]
        xname = step.get("x", "x")
        X.setdefault(xname, XData())
        kw = {k: step[k] for k in ("name", "appid") if k in step}
        st["d"][name] = XDataUserDict(X[xname], **kw)
        return None
    if op.startswith("d_"):
        d = st["d"][step["d"]]
        if op == "d_len":
            return len(d)
        if op == "d_has":
            return _dec(step["key"]) in d
        if op == "d_get":
            return _enc(d[_dec(step["key"])])
        if op == "d_set":
            d[_dec(step["key"])] = _dec(step["value"])
            return None
        if op == "d_del":
            del d[_dec(step["key"])]
            return None
        if op == "d_discard":
            d.discard(_dec(step["key"]))
            return None
        if op == "d_clear":
            d.clear()
            return None
        if op == "d_keys":
            return _enc(list(d.keys()))
        if op == "d_values":
            return _enc(list(d.values()))
        if op in ("d_ctx_set", "d_update"):
            if op == "d_update":
                d.update({_dec(k): _dec(v) for k, v in step["items"]})
            else:
                for k, v in step["items"]:
                    d[_dec(k)] = _dec(v)
                d.__exit__(None, None, None)
            return None
        if op == "d_commit":
            d.commit()
            return None
    raise AssertionError(op)


def _session(case):
    st = {"x": {}, "l": {}, "d": {}, "e": {}}
    out = []
    for step in case["steps"]:
        try:
            out.append({"ok": _step(st, step)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


# ---------------------------------------------------------------- cases


def S(*steps):
    return {"steps": list(steps)}


def X_(text=XDATA_TEXT, **kw):
    return {"op": "x_new", "text": text, **kw}


CASES = {
    "empty": S({"op": "x_new"}, {"op": "x_len"}, {"op": "x_export"}),
    "add_data": S(
        X_(),
        {"op": "x_has", "appid": "XXX"},
        {"op": "x_add", "appid": "XXX", "tags": [[1000, "Extended Data String"]]},
        {"op": "x_has", "appid": "XXX"},
        {"op": "x_get", "appid": "XXX"},
    ),
    "safe_init": S(
        X_(SAFE_TEXT, safe=True),
        {"op": "x_get", "appid": "MOZMAN"},
        {"op": "x_has", "appid": "ACAD"},
    ),
    "unsafe_init_raises": S(X_(SAFE_TEXT), {"op": "x_len"}),
    **{
        f"invalid_{code}": S(
            {"op": "x_new"},
            {"op": "x_add", "appid": "INVALID", "tags": [[code, "String"]]},
            {"op": "x_has", "appid": "INVALID"},
        )
        for code in (1, 0, 1007)
    },
    "get_data": S(
        X_(),
        {"op": "x_has", "appid": "MOZMAN"},
        {"op": "x_get", "appid": "MOZMAN"},
        {"op": "x_get", "appid": "XXX"},
    ),
    "replace_xdata": S(
        X_(),
        {"op": "x_len"},
        {"op": "x_add", "appid": "MOZMAN", "tags": [[1000, "XXX"]]},
        {"op": "x_len"},
        {"op": "x_get", "appid": "MOZMAN"},
    ),
    "discard_xdata": S(
        X_(),
        {"op": "x_discard", "appid": "MOZMAN"},
        {"op": "x_len"},
        {"op": "x_has", "appid": "MOZMAN"},
        {"op": "x_discard", "appid": "xxx"},
        {"op": "x_len"},
    ),
    "cloning": S(
        X_(),
        {"op": "x_clone", "into": "y"},
        {"op": "x_len", "x": "y"},
        {"op": "x_get", "x": "y", "appid": "MOZMAN"},
        {"op": "x_discard", "x": "y", "appid": "MOZMAN"},
        {"op": "x_has", "appid": "MOZMAN"},
        {"op": "x_has", "x": "y", "appid": "MOZMAN"},
    ),
    "dxf_export": S(X_(), {"op": "x_export"}),
    "has_xlist": S(X_(), {"op": "x_has_xlist", "appid": "ACAD", "name": "DSTYLE"}),
    "get_xlist_exception": S(
        X_(),
        {"op": "x_get_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_get_xlist", "appid": "NOAPP", "name": "DSTYLE"},
    ),
    "set_xlist": S(
        X_(),
        {"op": "x_set_xlist", "appid": "ACAD", "name": "DSTYLE", "tags": [[1070, 1], [1000, "String"]]},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_set_xlist", "appid": "ACAD", "name": "MOZMAN", "tags": [[1070, 2], [1000, "mozman"]]},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "MOZMAN"},
        {"op": "x_get", "appid": "ACAD"},
        {"op": "x_set_xlist", "appid": "NEW", "name": "L", "tags": [[1070, 1]]},
        {"op": "x_get", "appid": "NEW"},
    ),
    "discard_xlist": S(
        X_(),
        {"op": "x_set_xlist", "appid": "ACAD", "name": "DSTYLE", "tags": [[1070, 1], [1000, "String"]]},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_discard_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_discard_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_discard_xlist", "appid": "NOAPP", "name": "DSTYLE"},
        {"op": "x_get", "appid": "ACAD"},
    ),
    "replace_xlist": S(
        X_(),
        {"op": "x_set_xlist", "appid": "ACAD", "name": "DSTYLE", "tags": [[1070, 1], [1000, "String"]]},
        {"op": "x_set_xlist", "appid": "ACAD", "name": "DSTYLE", "tags": [[1070, 2], [1000, "mozman"], [1000, "data"]]},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "DSTYLE"},
        {"op": "x_replace_xlist", "appid": "ACAD", "name": "MOZMAN", "tags": [[1070, 3], [1000, "new"]]},
        {"op": "x_get_xlist", "appid": "ACAD", "name": "MOZMAN"},
        {"op": "x_get", "appid": "ACAD"},
        {"op": "x_replace_xlist", "appid": "NOAPP", "name": "L", "tags": []},
    ),
    "xdata_transform": S(
        X_(TRANSFORM_TEXT),
        {"op": "x_transform", "m": {"op": "scale", "args": [2, -2, 2]}},
        {"op": "x_get", "appid": "EZDXF"},
        {"op": "x_transform", "m": {"op": "translate", "args": [1, 2, 3]}},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    # encoded tags
    "enc_found": S({"op": "x_find_encoded", "name": "ACAD_MTEXT_COLUMN_INFO", "text": COLUMNS_SPEC}),
    "enc_not_found": S({"op": "x_find_encoded", "name": "MOZMAN", "text": COLUMNS_SPEC}),
    "enc_no_end": S({"op": "x_find_encoded", "name": "ACAD_MTEXT_COLUMN_INFO", "text": WITHOUT_END_TAG}),
    "enc_no_begin": S({"op": "x_find_encoded", "name": "ACAD_MTEXT_COLUMN_INFO", "text": WITHOUT_BEGIN_TAG}),
    # user list
    "ul_not_existing": S({"op": "l_new", "l": "a", "x": "x"}, {"op": "l_len", "l": "a"}),
    "ul_existing": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_len", "l": "a"},
        {"op": "l_all", "l": "a"},
    ),
    "ul_user_list": S(
        X_(USER_LIST),
        {"op": "l_new", "l": "a", "name": "MyUserList", "appid": "MyAppID"},
        {"op": "l_all", "l": "a"},
    ),
    "ul_getitem": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_get", "l": "a", "index": -1},
        {"op": "l_get", "l": "a", "slice": [None, None]},
        {"op": "l_get", "l": "a", "index": 5},
    ),
    "ul_setitem": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_set", "l": "a", "index": 0, "value": 15},
        {"op": "l_get", "l": "a", "index": 0},
        {"op": "l_set", "l": "a", "index": 9, "value": 1},
    ),
    "ul_insert": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_insert", "l": "a", "index": 0, "value": 17},
        {"op": "l_get", "l": "a", "index": 0},
        {"op": "l_len", "l": "a"},
    ),
    "ul_delitem": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_del", "l": "a", "index": 0},
        {"op": "l_len", "l": "a"},
        {"op": "l_get", "l": "a", "index": 0},
    ),
    "ul_commit_creates": S(
        {"op": "l_new", "l": "a", "x": "x"},
        {"op": "l_extend", "l": "a", "values": ["String", {"v": [1, 2, 3]}, 3.1415, 256]},
        {"op": "l_commit", "l": "a"},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ul_commit_replaces": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_clear", "l": "a"},
        {"op": "l_extend", "l": "a", "values": ["String", {"v": [1, 2, 3]}, 3.1415, 256]},
        {"op": "l_commit", "l": "a"},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ul_modify_existing": S(
        X_(LIST1),
        {"op": "l_new", "l": "a"},
        {"op": "l_set", "l": "a", "index": 0, "value": 3.1415},
        {"op": "l_set", "l": "a", "index": 1, "value": 256},
        {"op": "l_commit", "l": "a"},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ul_modify_user_list": S(
        X_(USER_LIST),
        {"op": "l_new", "l": "a", "name": "MyUserList", "appid": "MyAppID"},
        {"op": "l_set", "l": "a", "index": 0, "value": 3.1415},
        {"op": "l_set", "l": "a", "index": 1, "value": 256},
        {"op": "l_commit", "l": "a"},
        {"op": "x_get", "appid": "MyAppID"},
    ),
    "ul_context": S(
        {"op": "x_new"},
        {"op": "l_new", "l": "a", "x": "x"},
        {"op": "l_ctx_extend", "l": "a", "values": ["String", {"v": [1, 2, 3]}, 3.1415, 256]},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ul_invalid_type": S(
        {"op": "l_new", "l": "a", "x": "x"},
        {"op": "l_append", "l": "a", "value": True},
        {"op": "l_commit", "l": "a"},
    ),
    **{
        f"ul_line_break_{n}": S(
            {"op": "l_new", "l": "a", "x": "x"},
            {"op": "l_append", "l": "a", "value": ch},
            {"op": "l_commit", "l": "a"},
        )
        for n, ch in (("lf", "\n"), ("cr", "\r"))
    },
    "ul_too_long": S(
        {"op": "l_new", "l": "a", "x": "x"},
        {"op": "l_append", "l": "a", "value": "0123456789" * 26},
        {"op": "l_commit", "l": "a"},
    ),
    "ul_max_len_ok": S(
        {"op": "l_new", "l": "a", "x": "x"},
        {"op": "l_append", "l": "a", "value": "0123456789" * 25 + "01234"},
        {"op": "l_commit", "l": "a"},
        {"op": "x_len"},
    ),
    # user dict
    "ud_not_existing": S({"op": "d_new", "d": "a", "x": "x"}, {"op": "d_len", "d": "a"}),
    "ud_existing": S(
        X_(DICT1),
        {"op": "d_new", "d": "a"},
        {"op": "d_len", "d": "a"},
        {"op": "d_get", "d": "a", "key": "Key0"},
        {"op": "d_get", "d": "a", "key": "Float"},
        {"op": "d_get", "d": "a", "key": "nope"},
    ),
    "ud_user_dict": S(
        X_(USER_DICT),
        {"op": "d_new", "d": "a", "name": "MyUserDict", "appid": "MyAppID"},
        {"op": "d_len", "d": "a"},
        {"op": "d_get", "d": "a", "key": "MyKey"},
        {"op": "d_get", "d": "a", "key": "Int"},
    ),
    "ud_dict_like": S(
        X_(DICT1),
        {"op": "d_new", "d": "a"},
        {"op": "d_len", "d": "a"},
        {"op": "d_has", "d": "a", "key": "Key0"},
        {"op": "d_keys", "d": "a"},
        {"op": "d_values", "d": "a"},
    ),
    "ud_setitem": S(
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_set", "d": "a", "key": "Test", "value": 17},
        {"op": "d_len", "d": "a"},
        {"op": "d_has", "d": "a", "key": "Test"},
    ),
    **{
        f"ud_only_strings_{n}": S(
            {"op": "d_new", "d": "a", "x": "x"},
            {"op": "d_set", "d": "a", "key": key, "value": "abc"},
            {"op": "d_len", "d": "a"},
        )
        for n, key in (("int", 0), ("float", 3.14), ("tuple", [1, 1]), ("vec3", {"v": [0, 0, 0]}))
    },
    "ud_del": S(
        X_(DICT1),
        {"op": "d_new", "d": "a"},
        {"op": "d_del", "d": "a", "key": "Key0"},
        {"op": "d_len", "d": "a"},
        {"op": "d_clear", "d": "a"},
        {"op": "d_len", "d": "a"},
        {"op": "d_del", "d": "a", "key": "Key0"},
    ),
    "ud_discard_missing": S(
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_discard", "d": "a", "key": "XXX"},
        {"op": "d_len", "d": "a"},
    ),
    "ud_commit": S(
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_set", "d": "a", "key": "Key0", "value": "StringValue"},
        {"op": "d_set", "d": "a", "key": "Float", "value": 3.1415},
        {"op": "d_commit", "d": "a"},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ud_context": S(
        {"op": "x_new"},
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_ctx_set", "d": "a", "items": [["Key1", 256], ["Key2", "Value2"]]},
        {"op": "x_get", "appid": "EZDXF"},
    ),
    "ud_update": S(
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_update", "d": "a", "items": [["a", 1], ["b", "str"]]},
        {"op": "d_get", "d": "a", "key": "a"},
        {"op": "d_get", "d": "a", "key": "b"},
    ),
    "ud_update_only_strings": S(
        {"op": "d_new", "d": "a", "x": "x"},
        {"op": "d_update", "d": "a", "items": [[0, 1]]},
        {"op": "d_len", "d": "a"},
    ),
}

TRANSFORM_TAGS = [
    [1001, "EZDXF"],
    [1010, [10, 20, 30]],
    [1011, [11, 21, 31]],
    [1012, [12, 22, 32]],
    [1013, [13, 23, 33]],
    [1013, [0, 0, 0]],
    [1041, 2],
    [1042, 2],
]
import math  # noqa: E402

for _name, _m in {
    "move": {"op": "translate", "args": [100, 100, 100]},
    "scale": {"op": "scale", "args": [2, 2, 2]},
    "mirror_x": {"op": "scale", "args": [-1, 1, 1]},
    "scale_and_mirror_y": {"op": "scale", "args": [2, -2, 2]},
    "rotate": {"op": "rotate_z", "args": [math.pi / 2]},
    "rotate_30": {"op": "rotate_z", "args": [0.5236]},
    "scale_uniform": {"op": "scale_uniform", "args": [3]},
}.items():
    CASES[f"transform_{_name}"] = S({"op": "x_tags_transform", "tags": TRANSFORM_TAGS, "m": _m})

CASES["transform_bad_tag"] = S(
    {"op": "x_tags_transform", "tags": [[1041, "abc"]], "m": {"op": "scale", "args": [2, 2, 2]}}
)

ROUNDTRIP = """102
ACAD_XXX
40
1.0
1
TEXT
102
ACAD_YYY
40
2.0
"""


def _rt_session(case):
    from ezdxf.entities import XRecord
    from ezdxf.entities.acad_xrec_roundtrip import RoundtripXRecord, find_section
    from ._tags import thaw_all

    recs = {}
    out = []
    for step in case["steps"]:
        op = step["op"]
        try:
            if op == "r_new":
                xrec = XRecord()
                if "text" in step:
                    xrec.tags = Tags.from_text(step["text"])
                recs[step["r"]] = RoundtripXRecord(xrec)
                res = None
            elif op == "r_has":
                res = recs[step["r"]].has_section(step["key"])
            elif op == "r_set":
                recs[step["r"]].set_section(step["key"], Tags(thaw_all(step["tags"])))
                res = None
            elif op == "r_get":
                res = freeze_tags(recs[step["r"]].get_section(step["key"]))
            elif op == "r_discard":
                recs[step["r"]].discard(step["key"])
                res = None
            elif op == "r_tags":
                res = freeze_tags(recs[step["r"]].xrecord.tags)
            elif op == "r_find":
                res = list(find_section(Tags.from_text(step["text"]), step["key"]))
            else:
                raise AssertionError(op)
            out.append({"ok": res})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


ENTITY_CASES = {
    "entity_list_creates_xdata": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_has_xdata", "e": "e"},
        {"op": "e_ctx_list", "e": "e", "values": ["String", {"v": [1, 2, 3]}, 3.5, 7]},
        {"op": "e_has_xdata", "e": "e"},
        {"op": "e_get", "e": "e", "appid": "EZDXF"},
    ),
    "entity_list_existing": S(
        {"op": "e_new", "e": "e", "text": XDATA_TEXT},
        {"op": "e_ctx_list", "e": "e", "name": "MyList", "appid": "MYAPP", "values": ["a"]},
        {"op": "e_get", "e": "e", "appid": "MYAPP"},
        {"op": "e_get", "e": "e", "appid": "MOZMAN"},
        {"op": "e_ctx_list", "e": "e", "name": "MyList", "appid": "MYAPP", "values": ["b"]},
        {"op": "e_get", "e": "e", "appid": "MYAPP"},
    ),
    "entity_list_loads_existing": S(
        {"op": "e_new", "e": "e", "text": LIST1},
        {"op": "e_ctx_list", "e": "e", "values": [9]},
        {"op": "e_get", "e": "e", "appid": "EZDXF"},
    ),
    "entity_list_error_no_commit": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_ctx_list", "e": "e", "values": ["x"], "fail": True},
        {"op": "e_has_xdata", "e": "e"},
        {"op": "e_get", "e": "e", "appid": "EZDXF"},
    ),
    "entity_list_bad_value": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_ctx_list", "e": "e", "values": ["x" * 300]},
        {"op": "e_has_xdata", "e": "e"},
    ),
    "entity_dict_creates_xdata": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_ctx_dict", "e": "e", "items": [["Key", "Value"], ["Num", 5]]},
        {"op": "e_has_xdata", "e": "e"},
        {"op": "e_get", "e": "e", "appid": "EZDXF"},
    ),
    "entity_dict_existing": S(
        {"op": "e_new", "e": "e", "text": DICT1},
        {"op": "e_ctx_dict", "e": "e", "items": [["Key0", "New"], ["K2", 1.5]]},
        {"op": "e_get", "e": "e", "appid": "EZDXF"},
    ),
    "entity_dict_user": S(
        {"op": "e_new", "e": "e", "text": USER_DICT},
        {"op": "e_ctx_dict", "e": "e", "name": "MyUserDict", "appid": "MyAppID", "items": [["MyKey", "X"]]},
        {"op": "e_get", "e": "e", "appid": "MyAppID"},
    ),
    "entity_dict_bad_key": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_ctx_dict", "e": "e", "items": [[1, "v"]]},
        {"op": "e_has_xdata", "e": "e"},
    ),
    "entity_dict_error_no_commit": S(
        {"op": "e_new", "e": "e"},
        {"op": "e_ctx_dict", "e": "e", "items": [["a", "b"]], "fail": True},
        {"op": "e_has_xdata", "e": "e"},
    ),
}

RT_CASES = {
    "rt_init": S({"op": "r_new", "r": "a"}, {"op": "r_tags", "r": "a"}),
    "rt_has_section": S(
        {"op": "r_new", "r": "a", "text": ROUNDTRIP},
        {"op": "r_has", "r": "a", "key": "ACAD_XXX"},
        {"op": "r_has", "r": "a", "key": "ACAD_AAA"},
    ),
    "rt_add_new": S(
        {"op": "r_new", "r": "a"},
        {"op": "r_set", "r": "a", "key": "ACAD_XXX", "tags": [["tag", 1, "TEXT"]]},
        {"op": "r_tags", "r": "a"},
    ),
    "rt_replace": S(
        {"op": "r_new", "r": "a", "text": ROUNDTRIP},
        {"op": "r_set", "r": "a", "key": "ACAD_XXX", "tags": [["tag", 70, 7]]},
        {"op": "r_tags", "r": "a"},
        {"op": "r_set", "r": "a", "key": "ACAD_YYY", "tags": [["vertex", 10, [1.0, 2.0, 3.0]]]},
        {"op": "r_tags", "r": "a"},
    ),
    "rt_get": S(
        {"op": "r_new", "r": "a", "text": ROUNDTRIP},
        {"op": "r_get", "r": "a", "key": "ACAD_XXX"},
        {"op": "r_get", "r": "a", "key": "ACAD_YYY"},
        {"op": "r_get", "r": "a", "key": "ACAD_AAA"},
    ),
    "rt_discard_existing": S(
        {"op": "r_new", "r": "a", "text": ROUNDTRIP},
        {"op": "r_discard", "r": "a", "key": "ACAD_XXX"},
        {"op": "r_tags", "r": "a"},
    ),
    "rt_discard_missing": S(
        {"op": "r_new", "r": "a", "text": ROUNDTRIP},
        {"op": "r_discard", "r": "a", "key": "ACAD_AAA"},
        {"op": "r_tags", "r": "a"},
    ),
    "rt_locate": S(
        {"op": "r_find", "text": ROUNDTRIP, "key": "ACAD"},
        {"op": "r_find", "text": ROUNDTRIP, "key": "ACAD_XXX"},
        {"op": "r_find", "text": ROUNDTRIP, "key": "ACAD_YYY"},
    ),
}


def _cases(table):
    return [{"id": name, **case} for name, case in table.items()]


def test_xdata_api_parity(tmp_path):
    assert_parity(_cases(CASES), _session, tmp_path, PKG, BIN)


def test_xdata_entity_classmethods_parity(tmp_path):
    assert_parity(_cases(ENTITY_CASES), _session, tmp_path, PKG, BIN)


def test_roundtrip_xrecord_api_parity(tmp_path):
    assert_parity(_cases(RT_CASES), _rt_session, tmp_path, PKG, BIN)


def test_oracle_sanity():
    # pin a few upstream expectations so a broken oracle script cannot pass silently
    res = _session(CASES["set_xlist"])
    assert res[2]["ok"][0] == ["tag", 1000, "DSTYLE"]
    assert _session(CASES["transform_rotate"])[0]["ok"][2][2] == pytest.approx([-21, 11, 31])
    assert _session(CASES["enc_found"])[0]["ok"] == [1, 3]
    assert _session(CASES["ul_too_long"])[2] == {"error": "DXFValueError"}
    assert _session(CASES["ud_only_strings_int"])[1] == {"error": "DXFTypeError"}
    assert _session(CASES["enc_not_found"])[0] == {"error": "NotFoundException"}
