# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_116_dictionary (Dictionary API, DictionaryWithDefault,
DictionaryVar, get_required_dict, hard owned copy, audit).

Each case is an op-script replayed on the Python oracle and on
`dict_api_runner`. Every step yields `{ok: value}` or `{error: ExcTypeName}`.
Entities are referred to by script names (`as`), the identity (`is`) asserts
are ported as name lookups (`getitem` returns `["ent", name]`, `["str", handle]`
for an unresolved handle) or `same` steps.

Every upstream test is ported (plus remove / clear / discard variants of the
hard owned loaded dictionaries). Notes:
- `DXFEntity()` as default / placeholder entries are `ACDBPLACEHOLDER` objects
  (the Rust entity database has no bare `DXFENTITY`); virtual entities
  (`factory.new`, `Dictionary.new`) are registered in the Rust entity
  database, so `in_db` is only asserted for bound entities.
- Dictionaries loaded from text carry the upstream `MockDoc` (`mock: true`) or
  no document; `MockDoc.Objects.delete_entity` does nothing.
- The Rust dictionary stores handle strings, an entry of a loaded dictionary
  without document reads back as the handle string, as in the oracle.
"""

from __future__ import annotations

import ezdxf
from ezdxf.audit import Auditor
from ezdxf.entities import Dictionary, DictionaryWithDefault, DXFEntity, factory

from ._bridge import assert_parity

VERSION = "AC1027"


class MockDoc:
    class Objects:
        def delete_entity(self, entity):
            pass

    class EntityDB:
        def __getitem__(self, item):
            return item

    def __init__(self):
        self.entitydb = MockDoc.EntityDB()
        self.dxfversion = "AC1015"
        self.objects = MockDoc.Objects()


def op(_op, **kw):
    return {"op": _op, **kw}


ROOTDICT = """0
DICTIONARY
5
C
330
0
100
AcDbDictionary
281
1
3
ACAD_COLOR
350
73
3
ACAD_GROUP
350
D
3
ACAD_LAYOUT
350
1A
3
ACAD_MATERIAL
350
72
3
ACAD_MLEADERSTYLE
350
D7
3
ACAD_MLINESTYLE
350
17
3
ACAD_PLOTSETTINGS
350
19
3
ACAD_PLOTSTYLENAME
350
E
3
ACAD_SCALELIST
350
B6
3
ACAD_TABLESTYLE
350
86
3
ACAD_VISUALSTYLE
350
99
3
ACDB_RECOMPOSE_DATA
350
40F
3
AcDbVariableDictionary
350
66
3
DWGPROPS
350
410
"""

EMPTY_DICT = """  0
DICTIONARY
  5
C
330
0
100
AcDbDictionary
281
     1
"""

DEFAULT_DICT = """  0
ACDBDICTIONARYWDFLT
  5
E
102
{ACAD_REACTORS
330
C
102
}
330
C
100
AcDbDictionary
281
     1
  3
Normal
350
F
100
AcDbDictionaryWithDefault
340
F
"""

WITHOUT_OWNER_TAG = """0
DICTIONARY
5
C
100
AcDbDictionary
281
1
"""

WITH_OWNER_TAG = """0
DICTIONARY
5
C
330
FEFE
100
AcDbDictionary
281
1
"""

XRECORD_TAGS = [[1, "String"], [40, 3.1415], [90, 4711]]


def load(text, as_="d", mock=True):
    return op("load", text=text, mock=mock, **{"as": as_})


def new_virtual(type_, as_, handle=None, owner=None):
    s = op("new_virtual", type=type_, **{"as": as_})
    if handle is not None:
        s["handle"] = handle
    if owner is not None:
        s["owner"] = owner
    return s


def getitem(d, key, as_=None):
    s = op("getitem", d=d, key=key)
    if as_:
        s["as"] = as_
    return s


def mock_root():
    return [load(ROOTDICT)]


def mock_empty():
    return [load(EMPTY_DICT)]


def mock_default():
    return [
        load(DEFAULT_DICT),
        new_virtual("ACDBPLACEHOLDER", "dflt", handle="FEFE"),
        op("set_private_default", d="d", ref="dflt"),
    ]


def hard_source():
    return [
        op("get_required_dict", d="root", key="COPYTEST", hard_owned=True, **{"as": "src"}),
        op("add_dict_var", d="src", key="DICTVAR", value="VarContent", **{"as": "var"}),
        op("add_xrecord", d="src", key="XRECORD", **{"as": "xr"}),
        op("xrecord_reset", ref="xr", tags=XRECORD_TAGS),
    ]


def soft_source():
    return hard_source() + [
        op("get_required_dict", d="root", key="COPYTEST2", hard_owned=False, **{"as": "src2"}),
        op("setitem", d="src2", key="DICTVAR", ref="var"),
        op("setitem", d="src2", key="XRECORD", ref="xr"),
    ]


def make_cases():
    cases = {}

    # ---- TestNoneEmptyDXFDict (MockDoc, hard owned loaded dictionary) ----
    R = mock_root()
    cases["none_empty_getitem"] = R + [getitem("d", "ACAD_PLOTSTYLENAME")]
    cases["none_empty_len"] = R + [op("len", d="d")]
    cases["none_empty_getitem_keyerror"] = R + [getitem("d", "MOZMAN")]
    cases["none_empty_owner"] = R + [op("attr", ref="d", key="owner")]
    cases["none_empty_handle"] = R + [op("attr", ref="d", key="handle")]
    cases["none_empty_get_default"] = R + [op("get", d="d", key="ACAD_MOZMAN", default="XXX")]
    cases["none_empty_get_entity"] = R + [op("get", d="d", key="ACAD_PLOTSTYLENAME")]
    cases["none_empty_get_none"] = R + [op("get", d="d", key="ACAD_MOZMAN")]
    cases["none_empty_contains"] = R + [op("contains", d="d", key="ACAD_PLOTSTYLENAME")]
    cases["none_empty_not_contains"] = R + [op("contains", d="d", key="MOZMAN")]
    cases["none_empty_delete_existing"] = R + [
        op("del", d="d", key="ACAD_PLOTSTYLENAME"), op("contains", d="d", key="ACAD_PLOTSTYLENAME"), op("len", d="d"),
    ]
    cases["none_empty_delete_missing"] = R + [op("del", d="d", key="MOZMAN")]
    cases["none_empty_remove_existing"] = R + [
        op("remove", d="d", key="ACAD_PLOTSTYLENAME"), op("contains", d="d", key="ACAD_PLOTSTYLENAME"), op("len", d="d"),
    ]
    cases["none_empty_remove_missing"] = R + [op("remove", d="d", key="MOZMAN")]
    cases["none_empty_discard_existing"] = R + [
        op("discard", d="d", key="ACAD_PLOTSTYLENAME"), op("contains", d="d", key="ACAD_PLOTSTYLENAME"), op("len", d="d"),
    ]
    cases["none_empty_discard_missing"] = R + [op("discard", d="d", key="MOZMAN"), op("len", d="d")]
    cases["none_empty_clear"] = R + [op("len", d="d"), op("clear", d="d"), op("len", d="d")]
    cases["none_empty_keys"] = R + [op("keys", d="d")]
    cases["none_empty_items"] = R + [op("items", d="d")]
    cases["none_empty_find_key"] = R + [
        getitem("d", "ACAD_COLOR"),
        op("find_key", d="d", key="ACAD_COLOR"),
    ]
    cases["none_empty_is_hard_owner"] = R + [op("is_hard_owner", d="d")]

    # ---- loaded without document: hard owned destruction needs `doc.objects` ----
    cases["nodoc_remove_hard_owned"] = [load(ROOTDICT, mock=False), op("remove", d="d", key="ACAD_COLOR"), op("len", d="d")]
    cases["nodoc_clear_hard_owned"] = [load(ROOTDICT, mock=False), op("clear", d="d"), op("len", d="d")]
    cases["nodoc_remove_missing"] = [load(ROOTDICT, mock=False), op("remove", d="d", key="MOZMAN")]
    cases["nodoc_discard"] = [load(ROOTDICT, mock=False), op("discard", d="d", key="ACAD_COLOR"), op("len", d="d")]
    cases["nodoc_getitem"] = [load(ROOTDICT, mock=False), getitem("d", "ACAD_COLOR")]

    # ---- TestEmptyDXFDict ----
    E = mock_empty()
    cases["empty_len"] = E + [op("len", d="d")]
    cases["empty_add_first_item"] = E + [
        op("setitem", d="d", key="TEST", handle="ABBA"), op("len", d="d"), getitem("d", "TEST"),
    ]
    cases["empty_add_first_item_2"] = E + [
        op("add", d="d", key="TEST", handle="ABBA"), op("len", d="d"), getitem("d", "TEST"),
    ]
    cases["empty_add_and_replace"] = E + [
        op("setitem", d="d", key="TEST", handle="ABBA"), op("len", d="d"), getitem("d", "TEST"),
        op("setitem", d="d", key="TEST", handle="FEFE"), op("len", d="d"), getitem("d", "TEST"),
    ]
    cases["empty_add_invalid_handle"] = E + [op("add", d="d", key="TEST", handle="XXX"), op("len", d="d")]
    cases["empty_clear"] = E + [op("len", d="d"), op("clear", d="d"), op("len", d="d")]

    # ---- owner tag loading ----
    cases["do_not_recover_owner_tag"] = [load(WITHOUT_OWNER_TAG, mock=False), op("hasattr", ref="d", key="owner")]
    cases["loads_owner_tag"] = [load(WITH_OWNER_TAG, mock=False), op("attr", ref="d", key="owner")]

    # ---- test_get_entity_invalid_handle ----
    cases["get_entity_invalid_handle"] = [
        new_virtual("ACDBPLACEHOLDER", "e", handle="FFFF", owner="ABBA"),
        op("setitem", d="root", key="TEST", ref="e"),
        getitem("root", "TEST", "t"),
        op("attr", ref="t", key="handle"), op("attr", ref="t", key="owner"),
        op("same", a="t", b="e"),
        op("setitem", d="root", key="TEST", handle="XXX"),
        getitem("root", "MOZMAN"),
        op("get_required_dict", d="root", key="TEST2", **{"as": "d2"}),
        op("dxftype", ref="d2"),
    ]

    # ---- test_add_sub_dict ----
    cases["add_sub_dict"] = [
        op("contains", d="root", key="MOZMAN_TEST"),
        op("get_required_dict", d="root", key="MOZMAN_TEST", **{"as": "nd"}),
        op("dxftype", ref="nd"),
        op("contains", d="root", key="MOZMAN_TEST"),
        op("owner_is_handle_of", ref="nd", of="root"),
        op("get_required_dict", d="root", key="MOZMAN_TEST", **{"as": "nd2"}),
        op("same", a="nd", b="nd2"),
    ]
    cases["get_required_dict_wrong_type"] = [
        op("add_dict_var", d="root", key="VAR", value="x"),
        op("get_required_dict", d="root", key="VAR"),
        op("add", d="root", key="STR", handle="ABBA"),
        op("get_required_dict", d="root", key="STR"),
    ]
    cases["add_new_dict_hard_owned"] = [
        op("add_new_dict", d="root", key="SUB", hard_owned=True, **{"as": "s"}),
        op("is_hard_owner", d="s"), op("owner_is_handle_of", ref="s", of="root"),
        op("in_objects", ref="s"), op("in_db", ref="s"),
    ]

    # ---- TestDictionaryVar ----
    cases["add_dict_var"] = [
        op("contains", d="root", key="MOZMAN_VAR"),
        op("add_dict_var", d="root", key="MOZMAN_VAR", value="Hallo", **{"as": "v"}),
        op("dxftype", ref="v"),
        op("contains", d="root", key="MOZMAN_VAR"),
        op("attr", ref="v", key="value"),
        op("owner_is_handle_of", ref="v", of="root"),
    ]
    cases["dict_var_value_property"] = [
        op("add_dict_var", d="root", key="MOZMAN_VAR2", value="", **{"as": "v"}),
        op("get_value", ref="v"), op("set_value", ref="v", value="Hello"), op("get_value", ref="v"),
    ]
    cases["set_or_add_dict_var"] = [
        op("set_or_add_dict_var", d="root", key="K", value="one", **{"as": "v"}),
        op("get_value", ref="v"),
        op("set_or_add_dict_var", d="root", key="K", value="two", **{"as": "v2"}),
        op("same", a="v", b="v2"), op("get_value", ref="v"),
        op("add", d="root", key="H", handle="ABBA"),
        op("set_or_add_dict_var", d="root", key="H", value="x"),
    ]

    # ---- xrecord ----
    cases["add_xrecord"] = [
        op("contains", d="root", key="MOZMAN_XRECORD"),
        op("add_xrecord", d="root", key="MOZMAN_XRECORD", **{"as": "x"}),
        op("dxftype", ref="x"),
        op("contains", d="root", key="MOZMAN_XRECORD"),
        op("owner_is_handle_of", ref="x", of="root"),
    ]

    # ---- graphical entities ----
    cases["cannot_add_graphical_entities"] = [
        op("add_line", a=[0, 0], b=[10, 0], **{"as": "line"}),
        op("setitem", d="root", key="LINE", ref="line"),
        op("contains", d="root", key="LINE"),
        op("link", d="root", key="LINE", ref="line"),
    ]

    # ---- audit ----
    cases["audit_fix_invalid_root_dict_owner"] = [
        op("auditor"), op("set_attr", ref="root", key="owner", value="FF"), op("run"),
        op("auditor_info"), op("attr", ref="root", key="owner"),
    ]
    cases["audit_ok"] = [
        op("auditor"), op("contains", d="root", key="TEST_VAR_1"),
        op("add_dict_var", d="root", key="TEST_VAR_1", value="Hallo", **{"as": "v"}),
        op("dxftype", ref="v"), op("audit", d="root"), op("auditor_info"),
    ]
    audit_setup = [
        op("auditor"),
        op("add_new_dict", d="root", key="TEST_AUDIT", **{"as": "d"}),
        op("add_dict_var", d="d", key="TEST_VAR", value="Hallo", **{"as": "e"}),
        op("set_attr", ref="e", key="handle", value="ABBA"),
        op("audit", d="d"),
    ]
    cases["audit_invalid_pointer"] = audit_setup + [op("auditor_info")]
    cases["audit_fix_invalid_pointer"] = audit_setup + [
        op("auditor_info"), op("len", d="d"), op("contains", d="d", key="TEST_VAR"),
    ]
    cases["audit_unknown_handle_string"] = [
        op("auditor"), op("add_new_dict", d="root", key="D", **{"as": "d"}),
        op("add", d="d", key="S", handle="ABBA"), op("audit", d="d"), op("auditor_info"), op("len", d="d"),
    ]

    # ---- link_dxf_object ----
    cases["link_dxf_object"] = [
        new_virtual("DICTIONARY", "dictionary", handle="ABBA"),
        new_virtual("ACDBPLACEHOLDER", "obj", handle="FEFE"),
        op("link", d="dictionary", key="MyEntry", ref="obj"),
        op("contains", d="dictionary", key="MyEntry"),
        op("attr", ref="obj", key="owner"),
    ]

    # ---- TestDXFDictWithDefault ----
    D = mock_default()
    cases["default_get_existing_value"] = D + [getitem("d", "Normal")]
    cases["default_get_not_existing_value"] = D + [getitem("d", "Mozman", "m"), op("attr", ref="m", key="handle")]
    cases["default_get_default_value"] = D + [op("attr", ref="d", key="default")]
    cases["default_set_default_value"] = D + [
        new_virtual("ACDBPLACEHOLDER", "e", handle="ABBA"),
        op("set_default", d="d", ref="e"),
        getitem("d", "Mozman", "m"), op("attr", ref="m", key="handle"),
        op("attr", ref="d", key="default"),
    ]
    cases["default_get_ignores_default_arg"] = D + [op("get", d="d", key="Mozman", default="XXX")]
    cases["default_contains"] = D + [op("contains", d="d", key="Mozman"), op("contains", d="d", key="Normal"), op("len", d="d")]
    cases["default_create_placeholder_for_invalid_default"] = [
        op("auditor"),
        op("objects_add_dict_default", owner_of="root", default="0", **{"as": "d"}),
        op("audit", d="d"),
        op("get", d="d", key="xxx", **{"as": "p"}),
        op("alive", ref="p"), op("dxftype", ref="p"),
        op("auditor_info"),
        op("owner_is_handle_of", ref="p", of="d"),
        op("attr", ref="d", key="default"),
    ]
    cases["default_audit_valid_default"] = [
        op("auditor"),
        op("objects_add_dict_default", owner_of="root", default="0", **{"as": "d"}),
        op("audit", d="d"), op("audit", d="d"), op("auditor_info"),
    ]

    # ---- TestCopyHardOwnerDictionary ----
    H = hard_source()
    cases["copy_hard_keys_are_copied"] = H + [
        op("copy", d="src", **{"as": "c"}), op("contains", d="c", key="DICTVAR"), op("contains", d="c", key="XRECORD"),
    ]
    cases["copy_hard_objects_exist"] = H + [
        op("copy", d="src", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("dxftype", ref="cv"),
        getitem("c", "XRECORD", "cx"), op("dxftype", ref="cx"),
    ]
    cases["copy_hard_objects_are_copied"] = H + [
        op("copy", d="src", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), getitem("src", "DICTVAR", "sv"), op("same", a="cv", b="sv"),
        getitem("c", "XRECORD", "cx"), getitem("src", "XRECORD", "sx"), op("same", a="cx", b="sx"),
    ]
    cases["copy_hard_copied_objects_not_bound"] = H + [
        op("copy", d="src", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("is_bound", ref="cv"),
        getitem("c", "XRECORD", "cx"), op("is_bound", ref="cx"),
    ]
    cases["copy_hard_fully_manual"] = H + [
        op("copy", d="src", **{"as": "c"}), op("bind_copy", ref="c"),
        op("in_objects", ref="c"), op("is_bound", ref="c"),
    ]
    for key in ("DICTVAR", "XRECORD"):
        cases[f"copy_hard_copied_data_is_bound_{key}"] = H + [
            op("duplicate", d="src", **{"as": "c"}),
            getitem("src", key, "s1"), op("handle", ref="s1"),
            getitem("c", key, "c1"), op("handle", ref="c1"),
            op("has_handle", ref="c1"), op("handle_eq", a="s1", b="c1"),
            op("in_db", ref="c1"), op("in_objects", ref="c1"), op("is_bound", ref="c1"),
        ]
    cases["copy_hard_copied_xrecord"] = H + [
        op("duplicate", d="src", **{"as": "c"}), getitem("c", "XRECORD", "cx"), op("xrecord_tags", ref="cx"),
    ]
    cases["copy_hard_copied_objects_owned_by_copy"] = H + [
        op("copy", d="src", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("owner_is_handle_of", ref="cv", of="c"),
        getitem("c", "XRECORD", "cx"), op("owner_is_handle_of", ref="cx", of="c"),
    ]
    cases["copy_hard_duplicate_owned_by_copy"] = H + [
        op("duplicate", d="src", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("owner_is_handle_of", ref="cv", of="c"),
        getitem("c", "XRECORD", "cx"), op("owner_is_handle_of", ref="cx", of="c"),
    ]
    cases["copy_hard_sub_dictionary"] = H + [
        op("duplicate", d="src", **{"as": "src_copy"}),
        op("add_new_dict", d="src_copy", key="SUBDICT", hard_owned=True, **{"as": "sub"}),
        op("add_dict_var", d="sub", key="SUBDICTVAR", value="SubVarContent", **{"as": "subvar"}),
        op("duplicate", d="src_copy", **{"as": "copy2"}),
        getitem("copy2", "SUBDICT", "subc"), op("same", a="sub", b="subc"),
        getitem("sub", "SUBDICTVAR", "a"), getitem("subc", "SUBDICTVAR", "b"), op("same", a="a", b="b"),
        op("is_bound", ref="subc"), op("is_bound", ref="b"),
    ]
    cases["hard_remove_destroys_entry"] = H + [
        op("remove", d="src", key="DICTVAR"), op("contains", d="src", key="DICTVAR"),
        op("alive", ref="var"), op("in_objects", ref="var"), op("in_db", ref="var"),
        op("remove", d="src", key="DICTVAR"),
    ]
    cases["hard_clear_destroys_entries"] = H + [
        op("clear", d="src"), op("len", d="src"), op("alive", ref="var"), op("alive", ref="xr"),
        op("in_objects", ref="xr"),
    ]
    cases["hard_discard_keeps_entry"] = H + [
        op("discard", d="src", key="DICTVAR"), op("contains", d="src", key="DICTVAR"), op("alive", ref="var"),
        op("in_objects", ref="var"),
    ]
    cases["find_key_entity"] = H + [
        getitem("src", "XRECORD", "x"), op("find_key", d="src", key="XRECORD"),
    ]

    # ---- TestCopyNotHardOwnerDictionary ----
    S = soft_source()
    cases["copy_soft_is_not_hard_owner"] = S + [op("is_hard_owner", d="src2")]
    cases["copy_soft_keys_are_copied"] = S + [
        op("copy", d="src2", **{"as": "c"}), op("contains", d="c", key="DICTVAR"), op("contains", d="c", key="XRECORD"),
    ]
    cases["copy_soft_objects_exist"] = S + [
        op("copy", d="src2", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("dxftype", ref="cv"),
        getitem("c", "XRECORD", "cx"), op("dxftype", ref="cx"),
    ]
    cases["copy_soft_objects_are_not_copied"] = S + [
        op("copy", d="src2", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), getitem("src2", "DICTVAR", "sv"), op("same", a="cv", b="sv"),
        getitem("c", "XRECORD", "cx"), getitem("src2", "XRECORD", "sx"), op("same", a="cx", b="sx"),
    ]
    cases["copy_soft_objects_not_owned_by_copy"] = S + [
        op("copy", d="src2", **{"as": "c"}),
        getitem("c", "DICTVAR", "cv"), op("owner_is_handle_of", ref="cv", of="c"),
        getitem("c", "XRECORD", "cx"), op("owner_is_handle_of", ref="cx", of="c"),
    ]
    cases["copy_soft_copied_dictionary_is_bound"] = S + [
        op("duplicate", d="src2", **{"as": "c"}), op("in_objects", ref="c"), op("is_bound", ref="c"),
        getitem("c", "DICTVAR", "cv"), op("same", a="cv", b="var"),
    ]
    cases["soft_remove_keeps_entry"] = S + [
        op("remove", d="src2", key="DICTVAR"), op("contains", d="src2", key="DICTVAR"), op("alive", ref="var"),
    ]

    return [{"id": name, "version": VERSION, "steps": steps} for name, steps in cases.items()]


# ---------------------------------------------------------------------------
# Python oracle
# ---------------------------------------------------------------------------


def _enc(names, entry):
    if entry is None:
        return None
    if isinstance(entry, str):
        return ["str", entry]
    for n, v in names.items():
        if v is entry:
            return ["ent", n]
    return ["ent", f"{entry.dxftype()}?"]


def _bind(names, s, entry):
    if "as" in s and isinstance(entry, DXFEntity):
        names[s["as"]] = entry


def _load(s, names):
    text = s["text"]
    cls = DictionaryWithDefault if "ACDBDICTIONARYWDFLT" in text else Dictionary
    doc = MockDoc() if s["mock"] else None
    names[s["as"]] = cls.from_text(text, doc=doc)


def step_run(doc, names, aud, s):
    o = s["op"]
    n = names
    if o == "load":
        _load(s, n)
    elif o == "new_virtual":
        e = factory.new(s["type"], {})
        if "handle" in s:
            e.dxf.handle = s["handle"]
        if "owner" in s:
            e.dxf.owner = s["owner"]
        n[s["as"]] = e
    elif o == "add_line":
        n[s["as"]] = doc.modelspace().add_line(tuple(s["a"]), tuple(s["b"]))
    elif o == "objects_add_dict_default":
        owner = n[s["owner_of"]].dxf.handle
        n[s["as"]] = doc.objects.add_dictionary_with_default(owner=owner, default=s["default"])
    elif o == "getitem":
        e = n[s["d"]][s["key"]]
        _bind(n, s, e)
        return _enc(n, e)
    elif o == "get":
        d = n[s["d"]]
        e = d.get(s["key"], s["default"]) if "default" in s else d.get(s["key"])
        if "default" in s and e == s["default"] and isinstance(e, str):
            return e
        _bind(n, s, e)
        return _enc(n, e)
    elif o == "contains":
        return s["key"] in n[s["d"]]
    elif o == "len":
        return len(n[s["d"]])
    elif o == "keys":
        return list(n[s["d"]].keys())
    elif o == "items":
        return [[k, _enc(n, v)] for k, v in n[s["d"]].items()]
    elif o == "remove":
        n[s["d"]].remove(s["key"])
    elif o == "del":
        del n[s["d"]][s["key"]]
    elif o == "discard":
        n[s["d"]].discard(s["key"])
    elif o == "clear":
        n[s["d"]].clear()
    elif o == "find_key":
        d = n[s["d"]]
        return d.find_key(d[s["key"]])
    elif o in ("add", "setitem"):
        d = n[s["d"]]
        value = s["handle"] if "handle" in s else n[s["ref"]]
        if o == "add":
            d.add(s["key"], value)
        else:
            d[s["key"]] = value
    elif o == "add_new_dict":
        n[s["as"]] = n[s["d"]].add_new_dict(s["key"], hard_owned=s.get("hard_owned", False))
    elif o == "get_required_dict":
        n[s["as"] if "as" in s else "_"] = n[s["d"]].get_required_dict(s["key"], hard_owned=s.get("hard_owned", False))
    elif o == "add_dict_var":
        n[s["as"] if "as" in s else "_"] = n[s["d"]].add_dict_var(s["key"], s["value"])
    elif o == "set_or_add_dict_var":
        n[s["as"] if "as" in s else "_"] = n[s["d"]].set_or_add_dict_var(s["key"], s["value"])
    elif o == "add_xrecord":
        n[s["as"] if "as" in s else "_"] = n[s["d"]].add_xrecord(s["key"])
    elif o == "link":
        n[s["d"]].link_dxf_object(s["key"], n[s["ref"]])
    elif o == "set_default":
        n[s["d"]].set_default(n[s["ref"]])
    elif o == "set_private_default":
        n[s["d"]]._default = n[s["ref"]]
    elif o == "is_hard_owner":
        return n[s["d"]].is_hard_owner
    elif o == "attr":
        return n[s["ref"]].dxf.get(s["key"])
    elif o == "hasattr":
        return n[s["ref"]].dxf.hasattr(s["key"])
    elif o == "set_attr":
        setattr(n[s["ref"]].dxf, s["key"], s["value"])
    elif o == "handle":
        return n[s["ref"]].dxf.handle
    elif o == "dxftype":
        return n[s["ref"]].dxftype()
    elif o == "alive":
        return n[s["ref"]].is_alive
    elif o == "in_objects":
        return n[s["ref"]] in doc.objects
    elif o == "in_db":
        return n[s["ref"]].dxf.handle in doc.entitydb
    elif o == "has_handle":
        return n[s["ref"]].dxf.handle is not None
    elif o == "handle_eq":
        return n[s["a"]].dxf.handle == n[s["b"]].dxf.handle
    elif o == "same":
        return n[s["a"]] is n[s["b"]]
    elif o == "owner_is_handle_of":
        return n[s["ref"]].dxf.owner == n[s["of"]].dxf.handle
    elif o == "get_value":
        return n[s["ref"]].value
    elif o == "set_value":
        n[s["ref"]].value = s["value"]
    elif o == "xrecord_reset":
        n[s["ref"]].reset([tuple(t) for t in s["tags"]])
    elif o == "xrecord_tags":
        return [[t.code, t.value] for t in n[s["ref"]].tags]
    elif o == "copy":
        n[s["as"]] = n[s["d"]].copy()
    elif o == "is_bound":
        return factory.is_bound(n[s["ref"]], doc)
    elif o == "bind_copy":
        factory.bind(n[s["ref"]], doc)
        doc.objects.add_object(n[s["ref"]])
    elif o == "duplicate":
        n[s["as"]] = doc.entitydb.duplicate_entity(n[s["d"]])
    elif o == "auditor":
        aud[0] = Auditor(doc)
    elif o == "audit":
        n[s["d"]].audit(aud[0])
    elif o == "run":
        aud[0].run()
    elif o == "auditor_info":
        a = aud[0]
        return {"len": len(a), "errors": len(a.errors), "fixes": [f.code for f in a.fixes]}
    else:
        raise NotImplementedError(o)
    return None


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {"root": doc.rootdict}
    aud = [None]
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": step_run(doc, names, aud, s)})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_116_dictionary_api(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="dict_api_runner")
