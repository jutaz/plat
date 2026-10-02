# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ExtendedTags` API against Rust (dxf-lldxf).

Ports tests/test_00_dxf_low_level_structs/test_050_extended_tags.py: init,
getitem/noclass, tag counts, subclass lookup (pos, empty subclass, KeyError),
xdata (get/set/new/append), appdata (get/content/new/set), clone, handle,
legacy mode, group code 1000 outside XDATA and XRECORD with group code 102.
Cases are op-scripts over one ExtendedTags; Rust returns
[per-op results, final structure]. The fixtures are the upstream texts.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

from ezdxf.lldxf.const import DXFError
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tags import DXFTag, Tags
from ezdxf.lldxf.types import tuples_to_tags

from ._bridge import assert_parity
from ._lldxf import new_cases, norm
from ._tags import freeze_struct, freeze_tag, freeze_tags, write_all

_UP = Path(__file__).parent.parent / "test_00_dxf_low_level_structs" / "test_050_extended_tags.py"
_spec = importlib.util.spec_from_file_location("_up050", _UP)
up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(up)

CASES, case = new_cases()
REACTORS = "{ACAD_REACTORS"


def script(src: dict, *ops) -> None:
    case("xtags_ops", src, [list(o) for o in ops])


def text(t, legacy=False):
    return {"text": t, "legacy": legacy}


STRUCT = ("struct",)
ITER = ("iter",)

# test_050 part 1 (XTAGS1)
script(text(up.XTAGS1), ("get_app_data", "{ACAD_XDICTIONARY"), ("get_xdata", "RAK"),
       ("subclass_count",), ("getitem", 0), ("getitem", 2), ("getitem", 3),
       ("getitem", -1), ("getitem", 99), ("noclass_len",),
       ("noclass_first_value", 360), ("noclass_first_value", 1000), ITER,
       ("write",), ("get_subclass", "AcDbSymbolTableRecord"),
       ("get_subclass", "AcDbLayerTableRecord"), ("get_subclass", "Nope"),
       ("has_subclass", "AcDbLayerTableRecord"), ("has_subclass", "x"),
       ("has_xdata", "RAK"), ("has_app_data", "{ACAD_XDICTIONARY"),
       ("has_app_data", "x"), ("get_app_data_content", "{ACAD_XDICTIONARY"),
       ("get_app_data_content", "{x"), ("dxftype",), ("clone",),
       ("replace_handle", "AA"), ("get_handle",), STRUCT)
script(text(up.XTAGS1), ("get_xdata", "RAK"))
# init with tags (not text)
script({"tuples": [[0, "SECTION"]]}, ("getitem", 0), ("noclass_len",), STRUCT)
script({"tuples": [[0, "T"], [5, "A"], [100, "AcDbX"], [1, "x"], [1001, "APP"], [1000, "y"]]},
       STRUCT, ITER, ("subclass_count",))
script({"tuples": [[0, "T"], [102, "{X"]]}, STRUCT)
script({"tuples": [[0, "T"], [100, "A"], [102, "{X"]]}, STRUCT)
script({"tuples": [[0, "T"], [1001, "A"], [100, "B"]]}, STRUCT)
script({"empty": True}, ("noclass_len",), ("dxftype",), ("get_handle",),
       ("new_app_data", REACTORS), STRUCT)
script({"tuples": []}, ("subclass_count",), STRUCT, ("get_handle",))

# part 2 (XTAGS2): xdata
script(text(up.XTAGS2), ("struct",), ("noclass_len",), ("get_xdata", "XDATA3"),
       ("new_xdata", "NEWXDATA", [[1000, "TEXT"]]), ("has_xdata", "NEWXDATA"),
       ("get_xdata", "NEWXDATA"),
       ("new_xdata", "NEWXDATA2", [[1000, "Extended Data String"]]),
       ("new_xdata", "EMPTY"), ("get_xdata", "EMPTY"),
       ("get_xdata", "MOZMAN"), ("xdata_append", "MOZMAN", ["tag", 1000, "Extended Data String"]),
       ("get_xdata", "MOZMAN"), ("set_xdata", "RAK", [[1000, "set"], [1070, 7]]),
       ("get_xdata", "RAK"), ("set_xdata", "NOPE", [[1000, "x"]]),
       ("new_xdata", "PT", [[1010, [1, 2, 3]]]), ("get_xdata", "PT"),
       ("new_xdata", "BIN", [[1004, "ABCD"]]), ("get_xdata", "BIN"), ("write",))

# part 3 (SPECIALCASE_TEXT): read_tags / key_error / empty subclass
script(text(up.SPECIALCASE_TEXT), ("get_subclass", "AcDbText"),
       ("get_subclass", "AcDbText", 3), ("get_subclass", "AcDbText", 4),
       ("get_subclass", "AcDbText", 99), ("get_subclass", "AcDbEntity", 2),
       ("subclass_count",), ("set_subclass_empty", 1),
       ("get_subclass", "AcDbText"), ("has_subclass", "AcDbEntity"),
       ("get_subclass", "AcDbEntity"), ITER)

# part 4 (NO_REACTORS): reactors
script(text(up.NO_REACTORS), ("get_app_data", REACTORS), ("has_app_data", REACTORS),
       ("new_app_data", REACTORS), ("noclass",), ("get_app_data", REACTORS), STRUCT)
script(text(up.NO_REACTORS), ("new_app_data", REACTORS, [[330, "DEAD"]]),
       ("get_app_data_content", REACTORS),
       ("set_app_data_content", REACTORS, [[330, "DEAD"], [330, "DEAD2"]]),
       ("get_app_data_content", REACTORS), ("write",))
script(text(up.NO_REACTORS), ("new_app_data", "ACAD"), ("new_app_data", "{A", None, "AcDbEntity"),
       ("new_app_data", "{B", [[330, "1"]], "AcDbText"), ("new_app_data", "{C", None, "Nope"),
       STRUCT, ITER)
script(text(up.NO_REACTORS), ("set_app_data_content", REACTORS, [[330, "1"]]),
       ("new_app_data", REACTORS, [[330, "A"], [330, "B"]]),
       ("set_app_data_content", REACTORS, []), ("get_app_data", REACTORS))

# legacy mode, group code 1000 outside XDATA, XRECORD with 102
script(text(up.LEICA_DISTO_TAGS, True), ("noclass_len",), ("subclass_count",),
       ("getitem", 0), ("getitem", 1), ("getitem", -1), STRUCT, ITER)
script(text(up.LEICA_DISTO_TAGS, False), ("subclass_count",), ("noclass_len",))
script(text(up.BLOCKBASEPOINTPARAMETER_CVIL_3D_2018), ("dxftype",),
       ("subclass_count",), ("get_subclass", "AcDbBlockBasepointParameter"),
       ("get_subclass", "AcDbBlockElement"), ("write",), STRUCT)
script(text(up.XRECORD_WITH_GROUP_CODE_102), ("dxftype",), ("struct",),
       ("getitem", 2), ("get_subclass", "AcDbXrecord"), ("write",), ITER)
script(text(up.XRECORD_APP_DATA_LONG_CLOSING_TAG), ("dxftype",), ("subclass_count",),
       ("get_subclass", "AcDbXrecord"), ("write",), STRUCT)
script(text("  0\nX\n101\nEmbedded Object\n 90\n1\n1001\nA\n1000\nx\n"),
       STRUCT, ("clone",), ITER)
script(text("  0\nX\n102\n{A\n330\n1\n"), ("noclass",))
script(text("  0\nX\n102\n{A\n330\n1\n102\nA}\n102\n}\n"), STRUCT)
script(text(""), ("noclass_len",), ("dxftype",))
script(text("  0\nX\n  5\nF\n"), ("get_handle",), ("replace_handle", "7"), ("get_handle",))


def _plain(tags):
    return freeze_tags(tags)


def _apply(x: ExtendedTags, op: list):
    name = op[0]
    if name == "struct":
        return freeze_struct(x)
    if name == "iter":
        return freeze_tags(list(x))
    if name == "write":
        return write_all(list(x))
    if name == "noclass":
        return freeze_tags(x.noclass)
    if name == "noclass_len":
        return len(x.noclass)
    if name == "getitem":
        return freeze_tag(x[op[1]])
    if name == "noclass_first_value":
        return x.noclass.get_first_value(op[1])
    if name == "subclass_count":
        return len(x.subclasses)
    if name == "get_subclass":
        return freeze_tags(x.get_subclass(*op[1:]))
    if name == "has_subclass":
        return x.has_subclass(op[1])
    if name == "set_subclass_empty":
        x.subclasses[op[1]] = Tags()
        return None
    if name == "get_handle":
        return x.get_handle()
    if name == "dxftype":
        return x.dxftype()
    if name == "replace_handle":
        return x.replace_handle(op[1])
    if name == "has_xdata":
        return x.has_xdata(op[1])
    if name == "get_xdata":
        return freeze_tags(x.get_xdata(op[1]))
    if name == "set_xdata":
        return x.set_xdata(op[1], [tuple(t) for t in op[2]])
    if name == "new_xdata":
        tags = None if len(op) < 3 or op[2] is None else [tuple(t) for t in op[2]]
        return freeze_tags(x.new_xdata(op[1], tags))
    if name == "xdata_append":
        _, appid, (_, code, value) = op
        x.get_xdata(appid).append(DXFTag(code, value))
        return None
    if name == "has_app_data":
        return x.has_app_data(op[1])
    if name == "get_app_data":
        return freeze_tags(x.get_app_data(op[1]))
    if name == "get_app_data_content":
        return freeze_tags(x.get_app_data_content(op[1]))
    if name == "set_app_data_content":
        return x.set_app_data_content(op[1], [tuple(t) for t in op[2]])
    if name == "new_app_data":
        tags = None if len(op) < 3 or op[2] is None else [tuple(t) for t in op[2]]
        sub = op[3] if len(op) > 3 else None
        return freeze_tags(x.new_app_data(op[1], tags, sub))
    if name == "clone":
        clone = x.clone()
        assert clone is not x and clone.appdata is not x.appdata
        assert list(clone) == list(x)
        return freeze_struct(clone)
    raise AssertionError(name)


def _expected(c: dict):
    src, ops = c["args"]
    try:
        if "empty" in src:
            x = ExtendedTags()
        elif "text" in src:
            x = ExtendedTags.from_text(src["text"], legacy=src["legacy"])
        else:
            x = ExtendedTags(tuples_to_tags([tuple(t) for t in src["tuples"]]))
    except Exception as e:
        return {"error": type(e).__name__}
    results = []
    for op in ops:
        try:
            results.append(norm(_apply(x, op)))
        except (DXFError, KeyError, IndexError, ValueError) as e:
            results.append({"error": type(e).__name__})
    return norm([results, freeze_struct(x)])


def test_xtags_api_matches_python_oracle(tmp_path):
    assert_parity(CASES, _expected, tmp_path, "dxf-lldxf", "lldxf_runner")
