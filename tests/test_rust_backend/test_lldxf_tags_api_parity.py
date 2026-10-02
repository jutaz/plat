# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `Tags` API and `encoding.encode` against Rust (dxf-lldxf).

Ports tests/test_00_dxf_low_level_structs/test_040_tags.py (update, set_first,
get_first_value, get_handle, find_all, tag_index, clone, replace_handle,
remove_tags, strip, has_tag, pop_tags, pointer classes, collect_consecutive_tags)
and test_016_encoding.py (ascii encoding, surrogateescape support, XRECORD
byte round trips). Every case is an op-script over one Tags object; Rust
returns [per-op results, final tags] and Python is the oracle.
"""

from __future__ import annotations

import codecs
from pathlib import Path

import pytest

from ezdxf.lldxf import types
from ezdxf.lldxf.const import DXFValueError
from ezdxf.lldxf.encoding import dxf_backslash_replace, encode
from ezdxf.lldxf.tags import DXFTag, Tags

from ._lldxf import check, new_cases, norm
from ._tags import freeze_tag, freeze_tags

codecs.register_error("dxfreplace", dxf_backslash_replace)

TEST_TAGREADER = (
    "  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1018\n"
    "  9\n$DWGCODEPAGE\n  3\nANSI_1252\n  0\nENDSEC\n  0\nEOF\n"
)
TESTHANDLE5 = " 0\nTEST\n  5\nF5\n"
TESTHANDLE105 = " 0\nTEST\n105\nF105\n"
TESTFINDALL = "  0\nTEST0\n  0\nTEST1\n  0\nTEST2\n"
TAGS_WITH_VERTEX = "  0\nTEST\n 10\n1.0\n 20\n2.0\n 30\n3.0\n"
COLLECT_1 = "  0\nZERO\n  1\nONE\n  2\nTWO\n  3\nTHREE\n  4\nFOUR\n" * 2
POINTERS = [
    (0, "Entity"), (5, "1"), (105, "2"), (330, "100"), (339, "101"),
    (350, "102"), (359, "103"), (340, "200"), (349, "202"), (360, "203"),
    (369, "205"), (390, "206"), (399, "207"), (480, "208"), (481, "209"),
    (320, "300"), (329, "301"), (1005, "400"),
]
POP = [(1, "name1"), (40, 1), (40, 2), (1, "name2"), (40, 3), (1, "name3"),
       (40, 4), (1, "name4")]
SWEEP = [(c, "x") for c in (0, 5, 105, 319, 320, 329, 330, 339, 340, 349, 350,
                            359, 360, 369, 370, 389, 390, 399, 400, 479, 480,
                            481, 482, 1004, 1005, 1006)]

CASES, case = new_cases()


def script(src: dict, *ops) -> None:
    case("tags_ops", src, [list(o) for o in ops])


def text(t):
    return {"text": t}


def tuples(t):
    return {"tuples": [list(x) for x in t]}


NEW = ["tag", 2, "XHEADER"]
for ops in [
    (("len",), ("dxftype",), ("get_first_value", 9), ("get_first_tag", 9)),
    (("update", NEW), ("find_all", 2)),
    (("update", ["tag", 999, "DOESNOTEXIST"]),),
    (("set_first", ["tag", 999, "NEWTAG"]), ("get_first_value", 999)),
    (("set_first", NEW),),
    (("get_first_value", 9), ("get_first_value", 1234),
     ("get_first_value_default", 1234, 999), ("get_first_value_default", 9, 999),
     ("get_first_tag", 1234)),
    (("get_handle",), ("replace_handle", "AA"), ("get_handle",)),
    (("has_tag", 2), ("has_tag", 7), ("has_embedded_objects",)),
    (("remove_tags", [0]), ("len",)),
    (("remove_tags", [0]), ("strip", [0]), ("remove_tags_except", [9]), ("len",)),
    (("strip", [0, 9]), ("filter", [0, 2]), ("clone",)),
    (("pop_tags", [0, 1]), ("len",)),
    (("tag_index", 0), ("tag_index", 0, 1), ("tag_index", 9, 2, 3),
     ("tag_index", 1234), ("tag_index", 0, -1), ("tag_index", 0, 20)),
    (("collect", [1, 2], 2), ("collect", [0, 1], 0, 1), ("collect", [9], 20)),
]:
    script(text(TEST_TAGREADER), *ops)

for t in (TESTHANDLE5, TESTHANDLE105):
    script(text(t), ("get_handle",), ("replace_handle", "AA"), ("get_handle",),
           ("dxftype",))
script(tuples([]), ("get_handle",), ("dxftype",), ("len",), ("replace_handle", "A"))
script(text("  0\nT\n  8\nL\n  5\nAB\n"), ("get_handle",), ("replace_handle", "CC"),
       ("get_handle",))
script(text("  0\nT\n105\nAB\n  5\nCD\n"), ("get_handle",), ("replace_handle", "EE"),
       ("get_handle",))

script(text(TESTFINDALL), ("find_all", 0), ("tag_index", 0),
       ("tag_index", 0, 1), ("tag_index", 1), ("tag_index", 0, 3), ("len",))
script(text(TAGS_WITH_VERTEX), ("len",), ("get_first_value", 10), ("clone",),
       ("get_first_tag", 10))
script(text("  0\nT\n101\nEmbedded Object\n"), ("has_embedded_objects",))
script(text("  0\nT\n101\nOther\n"), ("has_embedded_objects",))

script(tuples(POP), ("pop_tags", [40]), ("len",), ("dxftype",), ("get_first_value", 1))
script(tuples(POP), ("remove_tags", [40]), ("len",))
script(tuples(POP), ("remove_tags_except", [40]), ("len",))
script(tuples(POP), ("clone",), ("pop_tags", [1, 40]), ("len",))
script(tuples(POP), ("pop_tags", []), ("len",), ("remove_tags", []), ("len",))
script(tuples([]), ("collect", [0, 1, 2, 3, 4]), ("len",), ("dxftype",))
script(text(""), ("len",))

script(tuples(POINTERS), ("get_handle",), ("soft_pointers",), ("soft_owners",),
       ("hard_pointers",), ("hard_owners",), ("translatable_pointers",),
       ("has_translatable_pointers",))
script(tuples(SWEEP), ("soft_pointers",), ("soft_owners",), ("hard_pointers",),
       ("hard_owners",), ("translatable_pointers",), ("has_translatable_pointers",))
for c, expect in [(5, False), (330, True), (320, False), (1005, True)]:
    script(tuples([(c, "100")]), ("has_translatable_pointers",))

for start, end in [(1, None), (0, 3), (6, 9), (0, None), (9, None), (2, 2), (-2, None)]:
    script(text(COLLECT_1), ("collect", [1, 2, 3], start, end))
script(text(COLLECT_1), ("collect", [0, 1, 2, 3], 0, 3))
script(text(COLLECT_1), ("collect", [7, 8, 9]), ("collect", [0, 1, 2, 3, 4]))
script(text(COLLECT_1), ("collect", [0, 1, 2, 3, 4], 0, 99))

# --- 016 encoding ----------------------------------------------------------
ENC_SAMPLES = [
    ("123改", "ascii"),
    ("300\n\udcb7\udc9e\udcff\n", "ascii"),
    ("\udcb7\udc9e\udcff", "utf8"),
    ("\udcb7改", "ascii"),
    ("改\udcb7", "ascii"),
    ("é\udcb7", "ascii"),
    ("\udcb7é", "ascii"),
    ("\udc80\udc7f", "ascii"),
    ("\ud800", "utf8"),
    ("\udc80\ud800", "utf8"),
    ("\ud800\udc80", "utf8"),
    ("\U0001f600", "ascii"),
    ("\U0001f600x", "utf8"),
    ("aéb", "ascii"),
    ("aéb", "latin1"),
    ("a改b", "latin1"),
    ("a\udc80b", "latin1"),
    ("a\udc80b", "utf8"),
    ("改\udcb7", "latin1"),
    ("", "ascii"),
    ("plain", "ascii"),
    ("\u00ff\u0100\uffff", "ascii"),
    ("é", "utf8"),
    ("x", "nope"),
]
for s, enc in ENC_SAMPLES:
    case("dxf_encode", [ord(c) for c in s], enc)

XRECORD_DIR = Path(__file__).parent.parent / "test_00_dxf_low_level_structs"
for n in range(3):
    data = (XRECORD_DIR / f"XRECORD_{n}.bin").read_bytes()
    s = data.decode("utf8", errors="surrogateescape")
    case("dxf_encode", [ord(c) for c in s], "utf8")


def _apply(tags: Tags, op: list):
    name = op[0]
    if name == "len":
        return len(tags)
    if name == "dxftype":
        return tags.dxftype()
    if name == "get_handle":
        return tags.get_handle()
    if name == "replace_handle":
        return tags.replace_handle(op[1])
    if name == "has_tag":
        return tags.has_tag(op[1])
    if name == "get_first_value":
        return tags.get_first_value(op[1])
    if name == "get_first_value_default":
        return tags.get_first_value(op[1], default=op[2])
    if name == "get_first_tag":
        return freeze_tag(tags.get_first_tag(op[1]))
    if name == "find_all":
        return freeze_tags(tags.find_all(op[1]))
    if name == "tag_index":
        return tags.tag_index(*op[1:])
    if name in ("update", "set_first"):
        _, code, value = op[1]
        getattr(tags, name)(DXFTag(code, value))
        return None
    if name == "remove_tags":
        return tags.remove_tags(op[1])
    if name == "remove_tags_except":
        return tags.remove_tags_except(op[1])
    if name == "pop_tags":
        return freeze_tags(list(tags.pop_tags(op[1])))
    if name == "filter":
        return freeze_tags(list(tags.filter(op[1])))
    if name == "strip":
        result = Tags.strip(tags, op[1])
        assert isinstance(result, Tags)
        return freeze_tags(result)
    if name == "collect":
        return freeze_tags(tags.collect_consecutive_tags(*op[1:]))
    if name == "has_embedded_objects":
        return tags.has_embedded_objects()
    if name == "clone":
        clone = tags.clone()
        assert clone is not tags and clone == tags
        return freeze_tags(clone)
    simple = {
        "soft_pointers": tags.get_soft_pointers,
        "soft_owners": tags.get_soft_owner_handles,
        "hard_pointers": tags.get_hard_pointers,
        "hard_owners": tags.get_hard_owner_handles,
        "translatable_pointers": tags.get_translatable_pointers,
    }
    if name in simple:
        return freeze_tags(simple[name]())
    if name == "has_translatable_pointers":
        return tags.has_translatable_pointers()
    raise AssertionError(name)


def _expected(c: dict):
    if c["fn"] == "dxf_encode":
        s = "".join(chr(x) for x in c["args"][0])
        try:
            return norm(list(encode(s, c["args"][1])))
        except Exception as e:
            return {"error": type(e).__name__}
    src, ops = c["args"]
    try:
        if "text" in src:
            tags = Tags.from_text(src["text"])
        else:
            tags = Tags.from_tuples(src["tuples"])
    except Exception as e:
        return {"error": type(e).__name__}
    results = []
    for op in ops:
        try:
            results.append(norm(_apply(tags, op)))
        except (DXFValueError, IndexError) as e:
            results.append({"error": type(e).__name__})
    return norm([results, freeze_tags(tags)])


def test_tags_api_matches_python_oracle(tmp_path):
    from ._bridge import assert_parity

    assert_parity(CASES, _expected, tmp_path, "dxf-lldxf", "lldxf_runner")


def test_upstream_tag_assertions():
    """The literal upstream assertions hold on the oracle (guards the scripts)."""
    tags = Tags.from_text(TEST_TAGREADER)
    assert tags.get_first_value(9) == "$ACADVER"
    with pytest.raises(DXFValueError):
        tags.get_handle()
    assert encode("123改", "ascii") == b"123\\U+6539"
    assert types.is_soft_pointer(DXFTag(1005, "1"))
