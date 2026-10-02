# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Drawing-free pure modules against Rust.

* `ezdxf.queryparser.EntityQueryParser` (mirrors test_309): the parse
  result crosses as {"entity": [...], "attrib": <nested lists>|"",
  "opts": ""|"i"} built identically on both sides. Quirk reproduced: the
  number regex `(:?` typo accepts "1:.5" and float() then raises ValueError.
* `ezdxf.query` pieces on plain data: `name_query`/`name_matcher` and
  `entity_matcher` driven by stand-in entities (`dxftype()` +
  `dxf.get_default()`); the regex relations ("?", "!?") are covered with real
  entities in test_layout_query_parity.
* `R12NameTranslator` (mirrors test_428) as a name script.
* `ezdxf.reorder.ascending/descending` (mirrors test_513) with handle
  stand-ins.
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

from pyparsing import ParseResults

from ezdxf import query as q
from ezdxf import reorder
from ezdxf.queryparser import EntityQueryParser
from ezdxf.r12strict import R12NameTranslator

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


QUERIES = [
    "LINE",
    "LINE CIRCLE",
    "*",
    "LIN*",
    "* !LINE",
    "* !LINE !CIRCLE",
    "*!LINE",
    "!LINE *",
    "* LINE",
    "",
    "   ",
    "LINE[]",
    'LINE[layer=="0"]',
    "LINE[layer=='0']",
    "HATCH[solid_fill==0]",
    '*[layer<"0"]',
    '*[layer<="0"]',
    '*[layer!="0"]',
    '*[layer>="0"]',
    '*[layer>"0"]',
    '*[layer?"0"]',
    '*[layer!?"0"]',
    '*[layer=="IgnoreCase"]i',
    '*[layer=="IgnoreCase"] i',
    '*[layer=="x"]j',
    '*[layer=="x"]ii',
    "*[!a!=1]",
    "*[a != 1 & b != 2]",
    "*[a != 1 | b != 2]",
    "*[!(a!=1)]",
    "*[(a != 1) & (b != 2)]",
    "*[((a != 1) & (b != 2))]",
    "*[!!a==1]",
    "*[a==1&b==2&c==3]",
    "*[a==1|b==2&c==3]",
    "*[a==1&b==2|c==3]",
    "*[a==1 & (b==2 | c==3) | d==4]i",
    "*[!a==1&b==2]",
    "*[!(a==1&b==2)]",
    "*[(!a==1)]",
    "*[a==1&]",
    "*[&a==1]",
    "*[(a==1]",
    "*[a==1))]",
    "*[a==1",
    "*[a==]",
    "*[==1]",
    "*[a=1]",
    "*[a=<1]",
    "*[a==-1.5]",
    "*[a==+3]",
    "*[a==1.]",
    "*[a==-1.e2]",
    "*[a==1e5]",
    "*[a==1E-2]",
    "*[a==.5]",
    "*[a==1:.5]",
    "*[a==1:e5]",
    "*[a==1:]",
    "*[a==1.5:e2]",
    '*[a=="x\\"y"]',
    '*[a=="x""y"]',
    "*[a=='it''s']",
    '*[a=="it\'s"]',
    '*[a=="unterminated]',
    '*[a=="a\\x41"]',
    '*[a=="a\\xZ"]',
    '*[a==""]',
    '*[a=="x y z"]',
    "*[ ! (a==1) ]",
    "LINE[a==1]garbage",
    "LINE[a==1][b==2]",
    "LINE [a==1]",
    "LINE_2 CIRCLE3[a_b==1]",
    "LÍNE",
    "*[a==1:.5 & b==]",
    "*[a== & b==1:.5]",
]
for s in QUERIES:
    case("qparse", s)

NAME_QUERIES = ["*", "LINE", "line", "LINE CIRCLE", "* !CIRCLE", "!CIRCLE", "", "  ", "* !line !arc", "ARC !ARC"]
NAMES = ["LINE", "CIRCLE", "ARC", "TEXT", "line", "Circle"]
for s in NAME_QUERIES:
    case("qnames", NAMES, s)

ENTS = [
    {"type": "LINE", "attribs": {"layer": "construction", "color": 1, "ltscale": 2.5}},
    {"type": "CIRCLE", "attribs": {"layer": "Construction", "color": 7}},
    {"type": "ARC", "attribs": {"layer": "0", "color": 256, "text": None}},
    {"type": "TEXT", "attribs": {"layer": "Walls", "color": 3, "text": "Hello"}},
    {"type": "LINE", "attribs": {"color": 5}},
]
MATCH_QUERIES = [
    "*",
    "LINE",
    "LINE CIRCLE",
    "* !LINE",
    'LINE CIRCLE[layer=="construction"]',
    'LINE CIRCLE[layer=="construction"]i',
    '*[!(layer=="construction" & color<7)]',
    '*[!(layer=="construction" & color<7)]i',
    "*[color<7]",
    "*[color<=7]",
    "*[color>7]",
    "*[color>=7]",
    "*[color==7]",
    "*[color!=7]",
    "*[color==7.0]",
    "*[ltscale>2]",
    '*[layer!="0"]',
    '*[layer<"d"]',
    '*[layer>="Walls"]i',
    '*[text=="Hello"]',
    '*[text!="Hello"]',
    "*[text==1]",
    "*[text!=1]",
    "*[missing==1]",
    '*[color=="1"]',
    '*[color!="1"]',
    '*[color<"1"]',
    '*[layer<1]',
    "*[color==1 | color==7 | color==3]",
    "*[color>1 & color<7 & layer!=\"x\"]",
    "*[!color==1]",
    "*[!!color==1]",
    "*[(color==1 | color==7) & !(layer==\"Construction\")]i",
    "*[missing==1 | color==1]",
    "*[color==1 & text==1]",
    "*[color==1 & text<1]",
    "*[color==1 | text<1]",
    "*[color==5]",
]
for s in MATCH_QUERIES:
    case("qmatch", s, ENTS)
case("qmatch", "*[a==1:.5]", ENTS)
case("qmatch", "LIN*", ENTS)

R12_SCRIPTS = [
    [""],
    ["", ""],
    ["ABCDEFGHIJKLMNOPQRSTUVWXYZ"],
    ["abcdefghijklmnopqrstuvwxyz"],
    ["0123456789"],
    ["$_-"],
    ["*Active"],
    [".,;:!?\\/*"],
    ["  "],
    ["+abc;"],
    ["+abc;", "+abc;"],
    ["+abc", "#abc", "-abc", "$abc"],
    ["Continuous", "CONTINUOUS"],
    ["abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"],
    [
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#",
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!",
    ],
    ["*" + "x" * 40, "*" + "x" * 41],
    ["x" * 31, "x" * 32, "x" * 33, "X" * 31],
    ["a#" + "b" * 40] + ["a$" + "b" * 40] + ["a%" + "b" * 40],
    ["#" * 40] * 2 + ["%" * 40] * 11,
    ["äöü", "ÄÖÜ", "straße", "ß"],
    ["*", "**", "*a*"],
    ["_ABC", "+abc", "#abc", "_ABC0", "%abc"],
]
for s in R12_SCRIPTS:
    case("r12", s)

H = ["A", "D", "B", "C"]
for order in ("asc", "desc"):
    for handles, mapping in [
        (H, []),
        (H, [["B", "D"]]),
        (H, [["A", "0"]]),
        (H, [["A", "A"], ["B", "A"], ["C", "A"], ["D", "A"]]),
        (H, [["A", "0"], ["B", "0"], ["C", "0"]]),
        (["10", "9", "a0", "FF", "ff", "0"], []),
        (["10", "9", "a0", "FF"], [["10", "0"], ["9", "a0"]]),
        (["0x1F", " 1f ", "1_0", "+5", "000"], []),
        (["A", "B"], [["A", "-1"]]),
        (["FFFFFFFFFFFFFFFF", "0", "1"], []),
        ([], []),
        (["A"], [["A", "B"], ["A", "C"]]),
        (["A", "B"], [["X", "Y"]]),
        (["G"], []),
        (["A"], [["A", "zz"]]),
        (["", "A"], []),
        (["1__0"], []),
        (["_10"], []),
    ]:
        case("reorder", order, handles, mapping, False)
        case("reorder", order, handles, mapping, True)


class _Dxf:
    def __init__(self, attribs):
        self._a = attribs

    def get_default(self, name):
        if name not in self._a:
            raise AttributeError(name)
        value = self._a[name]
        if value is None:
            raise ValueError(name)
        return value


class _Entity:
    def __init__(self, d):
        self._type = d["type"]
        self.dxf = _Dxf(d["attribs"])

    def dxftype(self):
        return self._type


def _jsonable(x):
    if isinstance(x, ParseResults):
        return [_jsonable(i) for i in x]
    return x


def _attrib_groups(x):
    # pyparsing < 3.3 returns the attribute query flat, >= 3.3 wrapped in one group
    items = _jsonable(x)
    if isinstance(items, list) and len(items) > 1:
        return [items]
    return items


def _err(e):
    return {"error": type(e).__name__}


def python_expected(c):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "qparse":
            r = EntityQueryParser.parse_string(a[0], parse_all=True)
            return {
                "entity": _jsonable(r.EntityQuery),
                "attrib": _attrib_groups(r.AttribQuery),
                "opts": r.AttribQueryOptions,
            }
        if fn == "qnames":
            return list(q.name_query(a[0], a[1]))
        if fn == "qmatch":
            m = q.entity_matcher(a[0])
            return [m(_Entity(e)) for e in a[1]]
        if fn == "r12":
            tr = R12NameTranslator()
            return {
                "out": [tr.translate(n) for n in a[0]],
                "used": len(tr.used_r12_names),
                "translated": len(tr.translated_names),
            }
        if fn == "reorder":
            order, handles, mapping, as_dict = a
            ents = []
            for h in handles:
                e = type("E", (), {})()
                e.dxf = type("D", (), {"handle": h})()
                ents.append(e)
            mp = dict(mapping) if as_dict else [tuple(p) for p in mapping]
            f = reorder.ascending if order == "asc" else reorder.descending
            return [e.dxf.handle for e in f(ents, mp)]
    except Exception as e:  # noqa: BLE001 - oracle error names cross the bridge
        return _err(e)
    raise AssertionError(c)


def test_pure_tools_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
