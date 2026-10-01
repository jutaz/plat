# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.browser pure data model (test_815) against Rust.

Covers the tag compiler (`compile_tags`), `load_dxf_structure` as used by the
browser, `EntityIndex` / `DXFDocument` (dummy handles, line numbers, ENDSEC
offset, next/previous, entity at line), `get_row_from_line_number`,
`EntityHistory`, `SearchIndex` (cursor, find / find_forward / find_backwards,
case_insensitive / whole_words / numbers), `Bookmarks` and
`reflinks.get_reference_link` (every table entry).

Not ported (oracle evidence): `DXFTagsModel`, `DXFStructureModel`, the Qt
`Qt` / `QModelIndex` proxies, `find_dialog` and `browser.py` are Qt widgets;
test_815 itself starts with `pytest.importorskip("PySide6")` and PySide6 is not
installed here (`import PySide6` -> ModuleNotFoundError), so they cannot be run
as an oracle. `DXFDocument.load()` / `loader.load_section_dict()` read files and
are covered only through `load_dxf_structure`. Integers that do not fit an i64
are not exercised (Rust has no bigint tag values).

The oracle imports the submodules without the package `__init__`, which pulls in
the Qt models.
"""

from __future__ import annotations

import importlib
import math
import sys
import types
from io import StringIO
from pathlib import Path

import pytest

import ezdxf
from ezdxf.lldxf.loader import load_dxf_structure
from ezdxf.lldxf.tagger import ascii_tags_loader
from ezdxf.lldxf.tags import Tags
from ezdxf.lldxf.types import DXFTag, DXFVertex

from ._bridge import run_rust_runner

_PKG = "ezdxf.addons.browser"
if _PKG not in sys.modules:
    _stub = types.ModuleType(_PKG)
    _stub.__path__ = [str(Path(ezdxf.__file__).parent / "addons" / "browser")]
    sys.modules[_PKG] = _stub
    import ezdxf.addons as _addons

    _addons.browser = _stub
data = importlib.import_module(f"{_PKG}.data")
btags = importlib.import_module(f"{_PKG}.tags")
bookmarks = importlib.import_module(f"{_PKG}.bookmarks")
reflinks = importlib.import_module(f"{_PKG}.reflinks")

CASES: list[dict] = []


def add(fn, *args):
    CASES.append({"id": f"{len(CASES)}:{fn}", "fn": fn, "args": list(args)})


def mk(tags):
    return Tags(DXFTag(c, v) for c, v in tags)


def fl(x):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return x


# ------------------------------------------------------------ compile_tags
COMPILE = [
    [[70, "3"]],
    [[70, "x"]],
    [[70, " 7 "]],
    [[70, "1_0"]],
    [[40, "3.14"]],
    [[40, "x.14"]],
    [[40, "nan"]],
    [[40, "-inf"]],
    [[40, " 2.5 "]],
    [[10, "1.2"], [20, "2.3"]],
    [[10, "1.1"], [20, "1.2"], [10, "2.1"], [20, "2.2"]],
    [[10, "x.2"], [20, "2.3"]],
    [[10, "1.2"], [20, "2.3"], [30, "3.4"]],
    [[10, "1"], [20, "2"], [30, "x"]],
    [[10, "1.1"]],
    [[10, "1.1"], [10, "2.2"]],
    [[20, "2.2"], [10, "1.1"]],
    [[10, "1"], [20, "2"], [31, "3"]],
    [[110, "1"], [120, "2"], [130, "3"]],
    [[210, "1"], [220, "2"], [230, "3"], [10, "5"]],
    [[1010, "1"], [1020, "2"], [1030, "3"]],
    [[11, "4"], [21, "5"], [30, "6"]],
    [[0, "  LINE \n"], [5, "FF"], [8, " Layer "]],
    [[0, "POINT"], [100, "AcDbEntity"], [62, "7"], [370, "-1"], [290, "1"], [90, "12"], [160, "9"]],
    [[999, "comment"], [1071, "5"], [1070, "x"], [450, "3"], [460, "1.5"], [1040, "2e3"]],
    [[310, "ABCD"], [5, "1A"], [330, "1B"], [1000, "text"]],
    [],
]
for _t in COMPILE:
    add("compile_tags", _t)


def oracle_compile(t):
    out = []
    for tag in btags.compile_tags(mk(t)):
        if isinstance(tag, DXFVertex):
            out.append([tag.code, "pt", [fl(x) for x in tag.value]])
        elif isinstance(tag.value, int):
            out.append([tag.code, "int", tag.value])
        elif isinstance(tag.value, float):
            out.append([tag.code, "float", fl(tag.value)])
        else:
            out.append([tag.code, "str", tag.value])
    return out


# --------------------------------------------------------------- structure
def txt(s):
    return [[t.code, t.value] for t in ascii_tags_loader(StringIO(s), skip_comments=False)]


ENTITIES = "0\nSECTION\n2\nENTITIES\n0\nLINE\n5\n100\n0\nLINE\n5\n101\n0\nENDSEC\n0\nEOF\n"
SECTIONS = (
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n"
    "0\nSECTION\n2\nENTITIES\n0\nLINE\n5\n100\n0\nENDSEC\n0\nEOF\n"
)
STRUCT = {
    "entities": (ENTITIES, False),
    "sections": (SECTIONS, False),
    "no_eof": (ENTITIES.replace("0\nEOF\n", ""), False),
    "no_eof_ok": (ENTITIES.replace("0\nEOF\n", ""), True),
    "missing_endsec": ("0\nSECTION\n2\nENTITIES\n0\nLINE\n0\nEOF\n", False),
    "missing_endsec2": ("0\nSECTION\n2\nA\n0\nSECTION\n2\nB\n0\nENDSEC\n0\nEOF\n", False),
    "endsec_alone": ("0\nENDSEC\n0\nEOF\n", False),
    "no_name": ("0\nSECTION\n0\nENDSEC\n0\nEOF\n", False),
    "bad_name_code": ("0\nSECTION\n9\nx\n0\nENDSEC\n0\nEOF\n", False),
    "outside": ("0\nLINE\n0\nSECTION\n2\nA\n0\nENDSEC\n0\nEOF\n", False),
    "two_eof": ("0\nSECTION\n2\nA\n0\nENDSEC\n0\nEOF\n0\nEOF\n", False),
    "dup_names": ("0\nSECTION\n2\nA\n0\nPT\n0\nENDSEC\n0\nSECTION\n2\nB\n0\nENDSEC\n0\nSECTION\n2\nA\n0\nENDSEC\n0\nEOF\n", False),
    "leading": ("5\nx\n0\nSECTION\n2\nA\n0\nENDSEC\n0\nEOF\n", False),
    "empty": ("", True),
    "empty_strict": ("", False),
}
for _k, (_s, _ig) in STRUCT.items():
    add("structure", txt(_s), _ig)


def oracle_structure(tags, ignore):
    sections = load_dxf_structure(mk(tags), ignore_missing_eof=ignore)
    return [[n, [[[t.code, t.value] for t in e] for e in ents]] for n, ents in sections.items()]


# ------------------------------------------------------------- entity index
INDEX_DATA = {
    "sections": [
        [
            "ENTITIES",
            [
                [[0, "ENTITY1"], [5, "F001"]],
                [[0, "ENTITY2"], [5, "F002"]],
                [[0, "ENTITY3"], [5, "F003"]],
                [[0, "ENTITY4"], [5, "F004"]],
                [[0, "ENTITY5"], [1, "DATA"]],
            ],
        ]
    ]
}
INDEX_OPS = [
    ["contains", "F001"], ["contains", "f001"], ["contains", "*1"], ["contains", "*2"], ["contains", "XXX"],
    ["get", "F001"], ["get", "f003"], ["get", "*1"], ["get", "nope"],
    ["handle", 0], ["handle", 4],
    ["next", 0], ["next", 4], ["next", 2], ["prev", 1], ["prev", 0], ["prev", 4],
    ["max_line"],
    ["start", 0], ["start", 2], ["start", 4],
    ["at_line", 9], ["at_line", 10], ["at_line", 17], ["at_line", 19], ["at_line", 20], ["at_line", 0], ["at_line", 1], ["at_line", 99],
    ["doc_max"], ["doc_get", "F002"], ["doc_line", 2, 0], ["doc_line", 2, 3], ["doc_at_line", 9], ["doc_at_line", 99],
    ["doc_handle", 4],
]
add("index", INDEX_DATA, False, INDEX_OPS)
add("index", INDEX_DATA, True, INDEX_OPS)

# several sections, ENDSEC offsets, two dummy handles, lowercase handles, no handle at index 1
MULTI = {
    "sections": [
        ["A", [[[0, "SECTION"], [2, "A"]], [[0, "X"], [1, "v"], [5, "ab1"]], [[0, "Y"]]]],
        ["B", [[[0, "SECTION"], [2, "B"]], [[0, "Z"], [8, "0"], [105, "c2"]], [[0, "W"], [5, "AB1"]]]],
    ]
}
MULTI_OPS = [["contains", "AB1"], ["get", "ab1"], ["max_line"]] + [
    [op, i] for op in ("handle", "next", "prev", "start") for i in range(6)
] + [["at_line", n] for n in range(0, 40, 3)] + [["doc_line", 3, 2], ["doc_handle", 5]]
add("index", MULTI, False, MULTI_OPS)
add("index", MULTI, True, MULTI_OPS)
add("index", {"sections": []}, True, [["doc_max"], ["doc_get", "x"], ["doc_at_line", 3], ["max_line"], ["at_line", 1]])
add("index", {"sections": []}, False, [["max_line"], ["at_line", 5], ["contains", "a"]])
add("index", {"sections": [["A", [[]]]]}, False, [["max_line"]])
add("index", {"tags": txt(SECTIONS)}, False, [["at_line", 15], ["start", 2], ["handle", 2], ["max_line"], ["at_line", 1], ["at_line", 11]])
add("index", {"tags": txt(ENTITIES)}, True, [["doc_get", "100"], ["doc_line", 2, 0], ["doc_at_line", 9], ["doc_at_line", 10], ["doc_at_line", 99], ["get", "XXX"]])
add("index", {"tags": txt("0\nSECTION\n2\nA\n0\nENDSEC\n")}, False, [["max_line"]])


def oracle_index(src, with_doc, ops):
    if "sections" in src:
        sections = {n: [mk(t) for t in ents] for n, ents in src["sections"]}
    else:
        sections = load_dxf_structure(mk(src["tags"]), ignore_missing_eof=True)
    flat = [e for s in sections.values() for e in s]
    ids = {id(e): i for i, e in enumerate(flat)}

    def ident(e):
        return None if e is None else ids[id(e)]

    ix = data.EntityIndex(sections)
    doc = data.DXFDocument(sections) if with_doc else None
    results = []
    for op in ops:
        name = op[0]
        try:
            if name == "contains":
                r = op[1] in ix
            elif name == "get":
                r = ident(ix.get(op[1]))
            elif name == "handle":
                r = ix.get_handle(Tags(flat[op[1]]))
            elif name == "next":
                r = ident(ix.next_entity(flat[op[1]]))
            elif name == "prev":
                r = ident(ix.previous_entity(flat[op[1]]))
            elif name == "max_line":
                r = ix.max_line_number
            elif name == "start":
                r = ix.get_start_line_for_entity(flat[op[1]])
            elif name == "at_line":
                r = ident(ix.get_entity_at_line(op[1]))
            elif name == "doc_max":
                r = doc.max_line_number
            elif name == "doc_get":
                r = ident(doc.get_entity(op[1]))
            elif name == "doc_line":
                r = doc.get_line_number(flat[op[1]], op[2])
            elif name == "doc_at_line":
                r = ident(doc.get_entity_at_line(op[1]))
            elif name == "doc_handle":
                r = doc.get_handle(flat[op[1]])
            else:
                raise AssertionError(name)
        except Exception as e:  # noqa: BLE001
            r = {"error": type(e).__name__}
        results.append(r)
    return {"entities": [[[t.code, t.value] for t in e] for e in flat], "results": results}


# ------------------------------------------------------------------ row
ROW_CASES = [
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 1),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 3),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 5),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 9),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 11),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 1, 99),
    ([[0, None], [5, None], [10, 3], [20, None], [30, None]], 5, 1),
    ([[10, 2], [0, None]], 10, 10),
    ([[10, 2], [0, None]], 10, 11),
    ([[10, 2], [0, None]], 10, 14),
    ([], 1, 5),
]
for _e, _s, _l in ROW_CASES:
    add("row", _e, _s, _l)


def oracle_row(entity, start, select):
    tags = Tags(DXFTag(c, v) if v is None else DXFVertex(c, tuple(float(i) for i in range(v))) for c, v in entity)
    return data.get_row_from_line_number(tags, start, select)


# -------------------------------------------------------------- history
HIST = [
    [["len"], ["index"], ["back"], ["forward"]],
    [["append", 0], ["len"], ["index"]],
    [["append", 0], ["append", 1], ["len"], ["index"]],
    [["append", 0], ["append", 0], ["len"], ["index"], ["content"]],
    [["append", 0], ["append", 1], ["index"], ["back"], ["len"], ["index"]],
    [["append", 0], ["append", 1], ["back"], ["forward"], ["index"]],
    [["append", 0], ["append", 1], ["back"], ["forward"], ["append", 2], ["index"], ["content"]],
    [["append", 0], ["append", 1], ["back"], ["back"], ["back"], ["index"], ["forward"], ["forward"], ["forward"], ["index"], ["content"]],
    [["append", 0], ["back"], ["forward"], ["index"], ["append", 1], ["content"], ["back"], ["append", 1], ["content"], ["index"]],
    [["append", 0], ["append", 1], ["back"], ["clear"], ["len"], ["index"], ["back"], ["append", 2], ["content"]],
    [["append", 0], ["append", 1], ["append", 2], ["back"], ["back"], ["append", 2], ["content"], ["index"]],
]
for _h in HIST:
    add("history", _h)


def oracle_history(ops):
    pool = [Tags([DXFTag(i, f"e{i}")]) for i in range(8)]
    ids = {id(e): i for i, e in enumerate(pool)}
    h = data.EntityHistory()
    out = []
    for op in ops:
        n = op[0]
        if n == "append":
            h.append(pool[op[1]])
            out.append(None)
        elif n in ("back", "forward"):
            e = getattr(h, n)()
            out.append(None if e is None else ids[id(e)])
        elif n == "clear":
            h.clear()
            out.append(None)
        elif n == "len":
            out.append(len(h))
        elif n == "index":
            out.append(h.index)
        elif n == "content":
            out.append([ids[id(e)] for e in h.content()])
    return out


# --------------------------------------------------------------- search
S1 = [[0, "SEARCH1"], [8, "LayerName1"], [62, "7"]]
S2 = [[0, "SEARCH2"], [8, "LayerName2"], [62, "6"]]
S3 = [[0, "Two Words"], [1, "the quick brown fox"], [10, "1.5"], [70, "12"]]
S4 = [[0, "X"]]
SEARCH_SETS = {"basic": [S1, S2], "mixed": [S1, S3, S4, S2], "single": [S4], "empty": []}


def flags(ci=None, ww=None, nums=None):
    ops = []
    if ci is not None:
        ops.append(["case_insensitive", ci])
    if ww is not None:
        ops.append(["whole_words", ww])
    if nums is not None:
        ops.append(["numbers", nums])
    return ops


SEARCH_OPS = [
    [["end"], ["cursor"]],
    [["reset", False], ["cursor"], ["end"]],
    [["reset", False], ["forward", 1], ["cursor"]],
    [["reset", False], ["forward", 3], ["cursor"]],
    [["reset", False], ["forward", 10], ["end"], ["cursor"]],
    [["reset", True], ["cursor"], ["end"]],
    [["reset", True], ["backward", 1], ["cursor"]],
    [["reset", True], ["backward", 3], ["cursor"]],
    [["reset", False], ["backward", 10], ["end"], ["cursor"]],
    [["find", "XDATA", False, True], ["end"]],
    [["find", "SEARCH1", False, True]],
    [["find", "SEARCH", False, True], ["find_forward"], ["find_forward"], ["find_forward"]],
    [["find", "LayerName1", False, True]],
    [["find", "LayerName", False, True], ["find_forward"], ["find_forward"]],
    [["find_forward"]],
    [["find_backwards"]],
    [["find", "LAYERNAME1", False, True]],
    [["find", "XXX", False, True], ["end"]],
    [["find", "XXX", True, True], ["end"]],
    [["find", "LayerName", True, True], ["find_backwards"], ["find_backwards"]],
    [["find", "", False, True], ["term"], ["cursor"]],
    [["find", "SEARCH", False, False], ["find", "SEARCH", False, False], ["cursor"]],
    [["find", "a", False, True], ["current"], ["term"]],
    [["find", "Search", False, True], ["current"], ["set_current", S2, 1], ["cursor"], ["set_current", [[0, "nope"]], 2], ["cursor"], ["update", [S2, S1]], ["cursor"], ["current"]],
    [["find", "LayerName", False, True], ["update", []], ["end"], ["current"]],
    [["find", "SEARCH", False, True], ["update", [S2, S1, S3]], ["cursor"], ["find_forward"]],
    [["find", "é", False, True], ["find", "\u00c9", False, True]],
]
FLAG_SETS = [
    [],
    flags(ci=False),
    flags(ww=True),
    flags(ci=False, ww=True),
    flags(nums=True),
    flags(nums=True, ww=True),
    flags(nums=True, ci=False),
]
TERMS = ["6", "7", "12", "1.5", "quick", "the quick", "brown", "two", "Two", "words", "Words", "layername2", "LayerName2", "x", "X", "1", "e", "fox", "search2"]
for _name, _ents in SEARCH_SETS.items():
    for _ops in SEARCH_OPS:
        add("search", _ents, _ops)
    for _fs in FLAG_SETS:
        for _t in TERMS:
            add("search", _ents, _fs + [["find", _t, False, True], ["find_forward"], ["find_forward"], ["find", _t, True, True], ["find_backwards"], ["find_backwards"], ["cursor"], ["end"]])
    add("search", _ents, [["find", "e", False, True], ["find", "e", False, False], ["find", "e", False, False]])
    add("search", _ents, [["find", "e", True, True], ["find", "e", True, False], ["find", "e", True, False]])


def oracle_search(entities, ops):
    s = data.SearchIndex([mk(e) for e in entities])

    def ident(e):
        return None if e is None else next(i for i, x in enumerate(s.entities) if x is e)

    def found(t):
        return [ident(t[0]), t[1]]

    out = []
    for op in ops:
        n = op[0]
        try:
            if n == "find":
                r = found(s.find(op[1], op[2], op[3]))
            elif n == "find_forward":
                r = found(s.find_forward())
            elif n == "find_backwards":
                r = found(s.find_backwards())
            elif n == "reset":
                s.reset_cursor(op[1])
                r = None
            elif n == "forward":
                for _ in range(op[1]):
                    s.move_cursor_forward()
                r = None
            elif n == "backward":
                for _ in range(op[1]):
                    s.move_cursor_backward()
                r = None
            elif n == "cursor":
                r = list(s.cursor())
            elif n == "end":
                r = s.is_end_of_index
            elif n == "current":
                r = found(s.current_entity())
            elif n == "term":
                r = s.search_term
            elif n in ("case_insensitive", "whole_words", "numbers"):
                setattr(s, n, op[1])
                r = None
            elif n == "set_current":
                s.set_current_entity(mk(op[1]), op[2])
                r = None
            elif n == "update":
                s.update_entities([mk(e) for e in op[1]])
                r = None
            else:
                raise AssertionError(n)
        except Exception as e:  # noqa: BLE001
            r = {"error": type(e).__name__}
        out.append(r)
    return out


# ------------------------------------------------------------ bookmarks
BM = [
    [["names"], ["get", "a"], ["discard", "a"], ["clear"], ["names"]],
    [["add", "a", "1F", 3], ["get", "a"], ["names"]],
    [["add", "a", "1F", 3], ["add", "b", "2", 0], ["add", "a", "9", -1], ["names"], ["get", "a"], ["get", "b"]],
    [["add", "a", "1", 1], ["add", "b", "2", 2], ["discard", "a"], ["names"], ["discard", "zz"], ["add", "a", "3", 3], ["names"]],
    [["add", "a", "1", 1], ["clear"], ["names"], ["get", "a"]],
]
for _b in BM:
    add("bookmarks", _b)


def oracle_bookmarks(ops):
    b = bookmarks.Bookmarks()
    out = []
    for op in ops:
        n = op[0]
        if n == "add":
            b.add(op[1], op[2], op[3])
            out.append(None)
        elif n == "get":
            r = b.get(op[1])
            out.append(None if r is None else list(r))
        elif n == "names":
            out.append(b.names())
        elif n == "discard":
            b.discard(op[1])
            out.append(None)
        elif n == "clear":
            b.clear()
            out.append(None)
    return out


# ------------------------------------------------------------- reflinks
for _n in list(reflinks.reference_guids) + ["", "unknown", "line", "Line", "HEADER ", "*D1"]:
    add("reflink", _n)


def oracle(fn, *a):
    if fn == "compile_tags":
        return oracle_compile(*a)
    if fn == "structure":
        return oracle_structure(*a)
    if fn == "index":
        return oracle_index(*a)
    if fn == "row":
        return oracle_row(*a)
    if fn == "history":
        return oracle_history(*a)
    if fn == "search":
        return oracle_search(*a)
    if fn == "bookmarks":
        return oracle_bookmarks(*a)
    if fn == "reflink":
        return reflinks.get_reference_link(*a)
    raise AssertionError(fn)


def expected(c):
    try:
        return oracle(c["fn"], *c["args"])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def test_browser_parity(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-addons4", "addons4_runner")
    bad = []
    for c in CASES:
        want = expected(c)
        got = actual[c["id"]]
        if want != got:
            bad.append((c["id"], c["args"], want, got))
    assert not bad, f"{len(bad)}/{len(CASES)} mismatches: " + str(bad)[:6000]


if __name__ == "__main__":
    pytest.main([__file__])
