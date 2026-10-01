# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: low-level tag helpers against Rust (dxf-lldxf).

Mirrors tests/test_00_dxf_low_level_structs: 002 (DXFVertex), 004 (HeaderVar),
014 (multi tags text), 021 (coordinate fixing), 022 (set_flag_state),
024 (render_tag), 043 (filter_invalid_point_codes), 057 (group_code_mapping),
058 (json_tag_loader, the pure part).
Python is the oracle; errors cross as {"error": <ExceptionTypeName>}.
"""

from __future__ import annotations

from io import StringIO

from ezdxf.lldxf.attributes import (
    DXFAttr,
    DefSubclass,
    XType,
    group_code_mapping,
    merge_group_code_mappings,
)
from ezdxf.lldxf.repair import (
    filter_invalid_handles,
    filter_invalid_point_codes,
    filter_invalid_xdata_group_codes,
    fix_coordinate_order,
    tag_reorder_layer,
)
from ezdxf.lldxf.tagger import ascii_tags_loader, json_tag_loader
from ezdxf.lldxf.tags import (
    DXFTag,
    Tags,
    multi_tags_to_text,
    text_to_multi_tags,
)
from ezdxf.lldxf.types import (
    DXFVertex,
    dxftag,
    render_tag,
    tag_type,
    tag_type_str,
)
from ezdxf.sections.header import HeaderVar
from ezdxf.tools import set_flag_state

from ._lldxf import check, new_cases, pairs

CASES, case = new_cases()

# --- 002 DXFVertex ---------------------------------------------------------
for code, coords in [
    (10, [1, 2, 3]),
    (10, [1, 2]),
    (1011, [1, 2, 3]),
    (11, [0.1 + 0.2, -0.0, 1e-5]),
    (10, [1e16, 1e22, 123456789.123456789]),
    (10, []),
    (10, [5]),
    (10, [1, 2, 3, 4]),
    (210, [0, 0, 1]),
]:
    case("vertex", code, coords)

# --- 004 HeaderVar ---------------------------------------------------------
case("header_var", 0, "SECTION")
case("header_var", 9, "$ACADVER")
case("header_var", 70, 3)
case("header_var", 40, 2.5)
case("header_var", 10, [1, 1])
case("header_var", 10, [1, 2, 3])
case("header_var", 10, [1.5, 2.5, 3.5])
case("header_var", 10, [])
case("header_var", 10, 5)
case("header_var", 10, None)

# --- 024 render_tag --------------------------------------------------------
for code, value in [
    (1, "text"), (70, 1), (40, 1.1), (5, "ABBA"), (330, "ABBA"), (0, "LINE"),
    (10, [1, 2, 3]), (310, "FEFE"), (10, [1.5, 2]), (10, [7]), (10, []),
    (62, "5"), (62, "x"), (40, "2.5"), (40, "abc"), (1, 5), (1, 2.5),
    (100, "AcDb"), (1005, "AB"), (1004, "00FF"), (1010, [1, 2, 3]),
    (290, 1), (999, "comment"), (-1, "x"), (1071, 5), (160, 123), (10, 5),
    (10, "abc"), (10, None), (40, None), (1, None), (70, 1.9),
]:
    for col in (0, 1, 2):
        case("render_tag", code, value, col)
case("render_tag", 1, "text", 3)
case("render_tag", 1, "text", -1)
case("render_tag", 10, [1, 2, 3], 3)
case("tag_type_sweep", -10, 1100)

# --- 022 set_flag_state ----------------------------------------------------
for args in [
    (0, 1, True), (0b10, 1, True), (0b111, 0b010, False), (0b010, 0b111, True),
    (0b1111, 0b1001, False), (0, 0, False), (-1, 4, False), (5, -1, True),
    (2**40, 2**41, True), (2**40 | 7, 2**40, False),
]:
    case("set_flag_state", *args)

# --- 014 multi tags text ---------------------------------------------------
TEST_TEXT = """Lorem ipsum dolor sit amet, consetetur sadipscing elitr, 
sed diam nonumy eirmod tempor invidunt ut labore et dolore 
magna aliquyam erat, sed diam voluptua. At vero eos et accusam 
et justo duo dolores et ea rebum. Stet clita kasd 
gubergren, no sea takimata sanctus est Lorem ipsum dolor sit amet. 
Lorem ipsum dolor sit amet, consetetur sadipscing 
elitr, sed diam nonumy eirmod tempor invidunt ut labore et dolore magna 
aliquyam erat, sed diam voluptua. At vero 
eos et accusam et justo duo dolores et ea rebum. Stet clita kasd gubergren, no sea 
takimata sanctus est Lorem ipsum dolor sit amet.
"""
case("text_to_multi_tags", TEST_TEXT, 303, 40, "^J")
case("multi_roundtrip", TEST_TEXT, 303, 40, "^J")
case("text_to_multi_tags", "", 303, 255, "^J")
case("text_to_multi_tags", "abc", 1, 1, "^J")
case("text_to_multi_tags", "a\nb\nc", 3, 2, "^J")
case("text_to_multi_tags", "a\nb", 3, 100, "|")
case("text_to_multi_tags", "äöü€𝄞x", 3, 2, "^J")
case("multi_roundtrip", "äöü€𝄞x\nü", 3, 3, "^J")
case("multi_roundtrip", "x^Jy\n", 3, 2, "^J")
case("multi_tags_to_text", ["a^J", "b^", "Jc"], "^J")
case("multi_tags_to_text", [], "^J")
case("multi_tags_to_text", ["a|b"], "|")

# --- 043 filter_invalid_point_codes ---------------------------------------
for tags in [
    [(10, 1), (20, 2), (30, 3), (20, 0)],
    [(10, 1), (20, 2), (21, 2)],
    [(10, 1), (20, 2), (30, 3), (30, 0)],
    [(10, 1), (20, 2), (1, "Text"), (30, 0), (1, "xxx")],
    [(10, 1), (20, 2), (10, 1), (20, 0)],
    [(10, 1), (20, 2), (10, 1)],
    [(0, "SECTION"), (10, 1), (20, 2)],
    [(10, 1), (20, 2), (38, 0)],
    [],
    [(10, 1)],
    [(10, 1), (1, "x")],
    [(20, 1), (30, 2), (10, 1)],
    [(110, 1), (120, 2), (130, 3), (130, 4)],
    [(1010, 1), (1020, 2), (1030, 3), (1020, 4), (1011, 1), (1021, 2)],
    [(210, 0), (220, 0), (230, 1), (10, 5), (20, 6)],
    [(10, 1), (10, 2), (20, 3)],
    [(18, 1), (28, 2), (38, 3)],
    [(5, "ABC"), (10, 1), (21, 2), (20, 3)],
    [(10, 1), (20, 2), (30, 3), (10, 4), (20, 5), (30, 6)],
    [(11, 1), (21, 2), (12, 3), (22, 4), (32, 5)],
]:
    case("filter_invalid_point_codes", [list(t) for t in tags])

# --- 021 fix line coordinates ---------------------------------------------
LINE_HEAD = "  0\nLINE\n  5\n45\n100\nAcDbEntity\n  8\n4\n  6\nBYLAYER\n 62\n  256\n370\n   -1\n100\nAcDbLine\n"
TEST_LINE1 = LINE_HEAD + " 10\n1000.\n 11\n1100.\n 20\n2000.\n 21\n2100.\n1000\nExtData\n  0\nEOF\n"
TEST_INVALID = LINE_HEAD + " 10\n1000.\n 11\n1100.\n 21\n2100.\n1000\nExtData\n  0\nEOF\n"
TEST_3D = LINE_HEAD + " 10\n1000.\n 11\n1100.\n 20\n2000.\n 21\n2100.\n 30\n3000.\n 31\n3100.\n1000\nExtData\n  0\nEOF\n"
TEST_TWO = (
    TEST_LINE1.replace("  0\nEOF\n", "")
    + TEST_LINE1
)
NO_COORDS = "  0\nLINE\n  5\n45\n  0\nEOF\n"
NO_TRAILING_0 = "  0\nLINE\n 10\n1\n 11\n2\n 20\n3\n 21\n4\n"
POINT_THEN_CIRCLE = "  0\nCIRCLE\n 10\n1\n 20\n2\n  0\nLINE\n 11\n1\n 10\n3\n 21\n2\n 20\n4\n  0\nEOF\n"


def loaded(text: str) -> list:
    return [[t.code, t.value] for t in ascii_tags_loader(StringIO(text))]


for text in (TEST_LINE1, TEST_INVALID, TEST_3D, TEST_TWO, NO_COORDS,
             NO_TRAILING_0, POINT_THEN_CIRCLE):
    tags = loaded(text)
    case("tag_reorder_layer", tags)
    case("fix_coordinate_order", tags[:], [10, 11])
case("fix_coordinate_order", loaded(TEST_LINE1), [10, 11])
case("fix_coordinate_order", loaded(TEST_LINE1), [11, 10])
case("fix_coordinate_order", loaded(TEST_LINE1), [10])
case("fix_coordinate_order", loaded(TEST_LINE1), [])
case("fix_coordinate_order", [[10, "1"], [10, "9"], [20, "2"]], [10])
case("fix_coordinate_order", [[0, "X"], [20, "2"], [1, "t"], [10, "1"]], [10])
case("tag_reorder_layer", [])
case("tag_reorder_layer", [[1, "a"], [10, "1"]])

# --- repair: handles / xdata codes ----------------------------------------
case("filter_invalid_handles", [[0, "LINE"], [5, "1F"], [5, "XYZ"], [8, "0"]])
case("filter_invalid_handles", [[0, "DIMSTYLE"], [5, "XYZ"], [105, "XYZ"], [105, "A"]])
case("filter_invalid_handles", [[0, "LINE"], [5, " 1f "], [5, "0x1f"], [5, "1_0"], [5, ""], [5, "-1"], [5, "+a"]])
case("filter_invalid_handles", [[0, "LINE"], [5, 5]])
case("filter_invalid_handles", [[0, "DIMSTYLE"], [0, "LINE"], [105, "Q"], [5, "Q"]])
case("filter_invalid_xdata_group_codes", [[c, "x"] for c in
                                         [0, 1000, 1001, 1002, 1003, 1004, 1005,
                                          1010, 1011, 1012, 1013, 1014, 1040,
                                          1041, 1042, 1043, 1070, 1071, 1072, 999]])

# --- 057 group code mapping ------------------------------------------------
UNIQUE = [["n1", 1, False], ["n2", 2, False], ["n3", 3, False],
          ["n4", 4, False], ["n5", 5, True]]
DUPES = [["n1", 1, False], ["n2", 1, False], ["n3", 1, False],
         ["n4", 2, False], ["n5", 2, False], ["n6", 3, False]]
case("group_code_mapping", UNIQUE, None)
case("group_code_mapping", UNIQUE, [1, 2])
case("group_code_mapping", UNIQUE, [99])
case("group_code_mapping", UNIQUE, [])
case("group_code_mapping", DUPES, None)
case("group_code_mapping", DUPES, [2])
case("group_code_mapping", [["a", 1, True], ["b", 1, False], ["c", 1, True]], None)
case("group_code_mapping", [], None)
case("group_code_mapping", [], [5])
case("merge_group_code_mappings", [[[1, "a"], [2, "b"]], [[3, "c"]]])
case("merge_group_code_mappings", [[[1, "a"]], [[1, "c"]]])
case("merge_group_code_mappings", [[[1, ["a", "b"]]]])
case("merge_group_code_mappings", [[[1, "a"]], [[2, ["b", "c"]]]])
case("merge_group_code_mappings", [])

# --- 058 json_tag_loader (pure part) ---------------------------------------
for data, skip in [
    ([[10, [1, 3, 5]]], True),
    ([[10, [1, 3]], [0, "EOF"], [1, "after"]], True),
    ([[0, "SECTION"], [999, "comment"], [2, "HEADER"]], True),
    ([[0, "SECTION"], [999, "comment"], [2, "HEADER"]], False),
    ([[0, "EOF"]], True),
    ([[999, "c"], [0, "EOF"]], False),
    ([[10, []], [0, "EOF"], [1, "x"]], True),
    ([[10, []], [1, "x"]], True),
    ([[10, 1.5], [20, 2], [30, "3"]], True),
    ([[1010, [1, 2, 3, 4]]], True),
    ([[110, [1.5, 2.5]], [210, [0, 0, 1]]], True),
    ([[10.0, 1]], True),
    ([["10", 1]], True),
    ([[None, 1]], True),
    ([[10]], True),
    ([[10, 1, 2]], True),
    ([[]], True),
    ([5], True),
    ([None], True),
    ([], True),
    ([[0, "EOF"], [10, 2.5]], True),
    ([[0, "eof"], [1, "x"]], True),
    ([[1, None], [70, [1, 2]]], True),
]:
    case("json_tag_loader", data, skip)


# --- oracle table ------------------------------------------------------------
def _vertex(code, coords):
    v = DXFVertex(code, coords)
    return [list(v.value), pairs(v.dxftags()), v.dxfstr()]


def _header_var(code, value):
    v = HeaderVar((code, value))
    return [v.code, v.value, v.ispoint, str(v)]


def _render(code, value, col):
    return render_tag(dxftag(code, value), col)


def _multi_roundtrip(text, code, size, le):
    tags = text_to_multi_tags(text, code, size, le)
    return [pairs(tags), multi_tags_to_text(tags, le)]


def _tags(raw):
    return [DXFTag(c, v) for c, v in raw]


def _group_code_mapping(attribs, ignore):
    sub = DefSubclass(
        "X",
        {n: DXFAttr(c, xtype=XType.callback if cb else None) for n, c, cb in attribs},
    )
    return group_code_mapping(sub, ignore=ignore)


def _merge(mappings):
    return merge_group_code_mappings(
        *({int(c): v for c, v in m} for m in mappings)
    )


TABLE = {
    "vertex": _vertex,
    "header_var": _header_var,
    "render_tag": _render,
    "tag_type_sweep": lambda lo, hi: [
        [tag_type_str(c), tag_type(c).__name__] for c in range(lo, hi)
    ],
    "set_flag_state": set_flag_state,
    "text_to_multi_tags": lambda *a: pairs(text_to_multi_tags(*a)),
    "multi_roundtrip": _multi_roundtrip,
    "multi_tags_to_text": lambda parts, le: multi_tags_to_text(
        Tags(DXFTag(303, p) for p in parts), le
    ),
    "filter_invalid_point_codes": lambda tags: pairs(
        filter_invalid_point_codes([tuple(t) for t in tags])
    ),
    "tag_reorder_layer": lambda tags: pairs(tag_reorder_layer(_tags(tags))),
    "fix_coordinate_order": lambda tags, codes: pairs(
        fix_coordinate_order(_tags(tags), codes)
    ),
    "filter_invalid_handles": lambda tags: pairs(filter_invalid_handles(_tags(tags))),
    "filter_invalid_xdata_group_codes": lambda tags: pairs(
        filter_invalid_xdata_group_codes(_tags(tags))
    ),
    "group_code_mapping": _group_code_mapping,
    "merge_group_code_mappings": _merge,
    "json_tag_loader": lambda data, skip: pairs(json_tag_loader(data, skip)),
}


def test_lldxf_tags_match_python(tmp_path):
    check(CASES, TABLE, tmp_path)
