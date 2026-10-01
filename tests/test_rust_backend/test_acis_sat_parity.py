# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS SAT header / record parsing / dump against Rust (mirrors 529).

Object graphs (SatEntity pointer webs) cross the bridge as normalized
records: ``{"name", "id", "attr", "attr_ptr", "data"}`` where pointers are
``{"ptr": index | None}`` (None = NULL_PTR) and indices refer to the
entity list. Dates cross as ``[Y, m, d, H, M, S]`` (parsed headers whose
date was not parsed report ``"now"``, because the default is
``datetime.now()``). Non-finite floats cross as strings. Python is the
oracle, exceptions by name.

Documented non-portable bits: ``\\d`` in ``strptime`` regexes also matches
non-ASCII digits in Python (not tested, not mirrored); integers beyond i64.
"""

from __future__ import annotations

import re
from datetime import datetime
from pathlib import Path

from ezdxf.acis import const, hdr, sat

from ._bridge import assert_parity

CASES: list[dict] = []

BUILDER_ID = const.EZDXF_BUILDER_ID
_conftest = (
    Path(__file__).resolve().parent.parent / "test_05_tools" / "conftest.py"
).read_text()
PRISM = re.search(r'PRISM = """(.*?)"""', _conftest, re.S).group(1)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def date_list(dt: datetime):
    return [dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second]


def fnum(v: float):
    if v != v or v in (float("inf"), float("-inf")):
        return repr(v)
    return v


def norm_header(h: hdr.AcisHeader):
    now = datetime.now()
    cd = h.creation_date
    return {
        "version": h.version,
        "n_records": h.n_records,
        "n_entities": h.n_entities,
        "flags": h.flags,
        "product_id": h.product_id,
        "acis_version": h.acis_version,
        "creation_date": "now" if abs((cd - now).total_seconds()) < 86400 else date_list(cd),
        "units_in_mm": fnum(h.units_in_mm),
        "asm_version": h.asm_version,
    }


def norm_builder(b: sat.SatBuilder):
    idx = {id(e): i for i, e in enumerate(b.entities)}

    def ptr(e):
        return {"ptr": None if e is sat.NULL_PTR else idx[id(e)]}

    def tok(t):
        return ptr(t) if isinstance(t, sat.SatEntity) else t

    return {
        "header": norm_header(b.header),
        "bodies": [idx[id(e)] for e in b.bodies],
        "entities": [
            {
                "name": e.name,
                "id": e.id,
                "attr": ptr(e.attributes),
                "attr_ptr": e.attr_ptr,
                "data": [tok(t) for t in e.data],
            }
            for e in b.entities
        ],
    }


def make_header(spec: dict) -> hdr.AcisHeader:
    h = hdr.AcisHeader()
    h.set_version(spec["version"])
    h.creation_date = datetime(*spec["date"])
    h.units_in_mm = spec.get("units", 1.0)
    h.product_id = spec.get("product_id", BUILDER_ID)
    h.flags = spec.get("flags", 0)
    h.asm_end_marker = spec.get("asm_end_marker", False)
    return h


def make_entities(specs: list[dict]) -> list[sat.SatEntity]:
    ents = [sat.new_entity(s["name"], id=s.get("id", -1)) for s in specs]
    ext = {}
    for e, s in zip(ents, specs):
        if isinstance(s.get("attr"), int):
            e.attributes = ents[s["attr"]]
        data = []
        for t in s.get("data", []):
            if isinstance(t, dict):
                if "ext" in t:
                    data.append(ext.setdefault(t["ext"], sat.new_entity(t["ext"])))
                elif t["ptr"] is None:
                    data.append(sat.NULL_PTR)
                else:
                    data.append(ents[t["ptr"]])
            else:
                data.append(t)
        e.data = data
    for e, s in zip(ents, specs):
        if isinstance(s.get("attr"), dict):
            e.attributes = ext.setdefault(s["attr"]["ext"], sat.new_entity(s["attr"]["ext"]))
    return ents


# --- header dumps (test_dump_header_string + defaults) ---
case("default_header")
for ver in (400, 700, 20800, 21800, 22300, 123, 0):
    case("header_dumps", ver, [2022, 1, 1, 10, 0, 0], 1, 1.0, BUILDER_ID, 0)
for dt in (
    [2022, 1, 1, 10, 0, 0], [2024, 2, 29, 23, 59, 59], [1970, 1, 1, 0, 0, 0],
    [9999, 12, 31, 12, 30, 5], [1, 1, 1, 0, 0, 0], [2000, 2, 29, 1, 2, 3],
    [1900, 3, 1, 4, 5, 6], [2022, 4, 23, 14, 32, 4], [2026, 10, 1, 9, 9, 9],
):
    case("header_dumps", 700, dt, 3, 1.0, BUILDER_ID, 1)
for units in (0.001, 25.4, 1e-7, 1e10, 1234567.0, 123456.0, 0.0, -0.0, 0.0001,
              0.00001, 1e100, 12345.678912, 999999.5, 1e-5, 2.5e-300):
    case("header_dumps", 21800, [2022, 1, 1, 10, 0, 0], 1, units, BUILDER_ID, 0)
case("header_dumps", 400, [2022, 1, 1, 10, 0, 0], 2, 1.0, "Üñí", 0)

# --- parse_header_str ---
for s in (
    "18 ezdxf ACIS Builder 14 ACIS 208.00 NT 24 Sat Jan  1 10:00:00 2022 ",
    "@18 ezdxf ACIS Builder @14 ACIS 208.00 NT @24 Sat Jan  1 10:00:00 2022 ",
    "", "   ", "5 abc", "3 abc", "@3 ab", "3 a12 2 b", "2 äö 1 x", "0 x",
    "1 a 1 b 1 c 1 d", "12", "@@@5 hello 1 w   ", "x 3 abc", "3 a c", "10 a b c d e",
):
    case("parse_header_str", s)

# --- parse_header ---
ph = hdr.AcisHeader()
ph.creation_date = datetime(2022, 1, 1, 10)
ph.n_entities = 1
for ver in (400, 700, 21800):
    h = hdr.AcisHeader()
    h.set_version(ver)
    h.creation_date = datetime(2022, 1, 1, 10)
    h.n_entities = 1
    case("parse_header", h.dumps(), BUILDER_ID)
case("parse_header", [], BUILDER_ID)
case("parse_header", [""], BUILDER_ID)
case("parse_header", ["abc"], BUILDER_ID)
case("parse_header", ["700"], BUILDER_ID)
case("parse_header", ["700", "", ""], BUILDER_ID)
case("parse_header", ["700 5", "@3 abc", "2.5"], BUILDER_ID)
case("parse_header", ["700 5 x 7", "@3 abc @2 de", "2.5 1 2"], BUILDER_ID)
case("parse_header", ["700 5 6 7 8", "@3 abc @2 de @24 Sat Jan  1 10:00:00 2022", "2.5 1 2"], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", "x"], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", ""], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", "inf"], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", "nan"], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", "1_0.5"], BUILDER_ID)
case("parse_header", ["700 5 6 7", "@3 abc", "1__0"], BUILDER_ID)
case("parse_header", ["+700 +5 -6 1_0", "@3 abc", "1e-3"], BUILDER_ID)
case("parse_header", ["700 0 1 0", "@3 abc @2 de @24 Sat Jan  1 10:00:00 2022", "1 2"], BUILDER_ID)
for d in (
    "Sat Jan  1 10:00:00 2022", "Sat Jan 1 10:00:00 2022", "sat JAN 01 10:00:00 2022",
    "Foo Jan  1 10:00:00 2022", "Sat Foo  1 10:00:00 2022", "Sat Jan 32 10:00:00 2022",
    "Sat Jan 31 24:00:00 2022", "Sat Jan 31 23:60:00 2022", "Sat Jan 31 23:59:60 2022",
    "Sat Jan 31 23:59:61 2022", "Sat Jan 31 23:59:62 2022", "Sat Feb 30 10:00:00 2022",
    "Sat Feb 29 10:00:00 2024", "Sat Feb 29 10:00:00 2023", "Sat Jan  1 1:2:3 2022",
    "Sat Jan  1 10:00:00 22", "Sat Jan  1 10:00:00 0000", "Sat Jan  1 10:00:00 0001",
    "Sat Jan  1 10:00:00 2022 x", "Sat Jan  1 10:00:00 2022  ", "Sat Jan  1 10:00 2022",
    "Sat  Jan  1 10:00:00 2022", "SatJan  1 10:00:00 2022", "Sat Jan 0 10:00:00 2022",
    "Sat Jan 00 10:00:00 2022", "Sat Jan 10 10:00:00 2022", "Sat Jan 3 3:3:3 3333",
    "Sat Jan 31 9:5:7 2022", "Mon Jan 1 10:00:00 2022", "Sat Jan  1 10:00:00 12345",
    "Sat January  1 10:00:00 2022", "Sat Jan 1 100:00:00 2022",
):
    case("parse_header", ["700 0 1 0", f"@3 abc @2 de @{len(d)} {d}", "1"], BUILDER_ID)

# --- merge_record_strings (TestMergeRecordStrings) ---
for data in (
    ["test 1 2 3 #", "End-of-ACIS-data", "test 4 5 6"],
    ["test 4 5 6 #", "Begin-of-ACIS-History-data", "test 4 5 6"],
    ["test 1 2 3 #", "test 1 2 3 #"],
    ["test 4 5 6 ", "1 2 3 #", "test 1 2 3 #"],
    ["test 4 5 6 #", "test 1 2 3 ", "4 5 6 #"],
    ["eye_refinement ... end_fields #",
     "integer_attrib-name_attrib-gen-attrib ... #torus-surface ...", "I I I I #"],
    [], [""], ["#"], ["# # #"], ["a #", "End-of-ASM-data", "b #"], ["  a  #  b  "],
    ["End-of-ACIS-data x", "a #"], [" End-of-ACIS-data", "a #"], ["a\x1cb # c\u00a0d"],
    ["a\tb #", "c\x0bd #"], ["a#b#c"], ["a##b"],
):
    case("merge_record_strings", data)

# --- parse_records (TestParseRecords) ---
for data in (
    ["test 1 2 3 #", "test 4 5 6 #"],
    ["-0 test 1 2 3 #", " -1 test 4 5 6 #"],
    ["-0 test 1 2 3 #", " -2 test 4 5 6 #"],
    ["sentinel 7 #", "test 1 2 3 4 5 6 #", "sentinel 8 #"],
    ["sentinel 7 #", "test 1 2 3", " 4 5 6 #", "sentinel 8 #"],
    ["sentinel 7 #", "test", "1", "2", "3", "4", "5", "6", "#", "sentinel 8 #"],
    [], ["-1 a #"], ["-0 #"], ["-x a #"], ["- a #"], ["--0 a #"], ["-00 a #", "-1 b #"],
    ["a #", "-1 b #"], ["a #", "-0 b #"], ["-0 a #", "b #", "-2 c #"], ["-+0 a #"],
    ["-0_0 a #"], ["-1_0 a #"], ["-0 -1 a #"],
):
    case("parse_records", data)

# --- build_entities ---
case("build_entities", [["body", "$-1", "5", "$1"], ["lump", "$0", "6"]], 700)
case("build_entities", [["body", "$-1", "$1"], ["lump", "$0"]], 400)
case("build_entities", [["body", "$-1", "x", "$1"]], 700)
case("build_entities", [["body", "$-1"]], 700)
case("build_entities", [["body"]], 700)
case("build_entities", [[]], 700)
case("build_entities", [], 700)
case("build_entities", [["body", "$-1"]], 400)
case("build_entities", [["body", "$-1", "-1"]], 699)
case("build_entities", [["body", "$-1", " 7 "]], 700)

# --- parse_sat (TestAcisBuilder) + dump roundtrips ---
case("parse_sat", PRISM, BUILDER_ID)
case("parse_sat", PRISM.splitlines(), BUILDER_ID)
case("sat_roundtrip", PRISM, BUILDER_ID)
case("sat_roundtrip", PRISM.splitlines(), BUILDER_ID)
SAT400 = [
    "400 0 2 0 ", "11 Test Maker 12 ACIS 4.00 NT 24 Sat Jan  1 10:00:00 2022 ",
    "25.4 9.9999999999999995e-007 1e-010 ",
    "body $-1 $1 $-1 $-1 #", "lump $-1 $-1 $-1 $0 #", "body $-1 $-1 $1 $-1 #",
    "End-of-ACIS-data ",
]
case("parse_sat", SAT400, BUILDER_ID)
case("sat_roundtrip", SAT400, BUILDER_ID)
case("sat_roundtrip", "\r\n".join(SAT400), BUILDER_ID)
# wrapped records, history marker, asmheader reorder, attributes
SAT700 = [
    "700 3 1 0 ", "@3 abc @12 ACIS 32.0 NT @24 Sat Jan  1 10:00:00 2022 ",
    "1 9.9999999999999995e-007 1e-010 ",
    "lump $-1 7 $-1 $-1 $1 $2 #", "attrib $0 8 $2",
    " @4 text 1.5 #", "body $2 9 $0 $-1 $-1 #",
    "Begin-of-ACIS-History-data", "junk 1 2 3 #",
]
case("parse_sat", SAT700, BUILDER_ID)
case("sat_roundtrip", SAT700, BUILDER_ID)
case("sat_roundtrip", ["700 0 0 0 ", "@1 a @1 b @24 Sat Jan  1 10:00:00 2022 ", "1 1 1 "], BUILDER_ID)
case("sat_roundtrip", ["700 0 0 0 ", "@1 a @1 b @24 Sat Jan  1 10:00:00 2022 ", "1 1 1 ",
                       "asmheader $-1 -1 @12 208.0.4.7009 #", "body $-1 -1 $-1 $-1 #"], BUILDER_ID)
case("sat_roundtrip", SAT700[:3] + ["body $-2 -1 $-2 #", "lump $-1 -1 $-1 #"], BUILDER_ID)
# link errors
case("parse_sat", SAT700[:3] + ["body $5 -1 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-1 -1 $5 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-1 -1 $x #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body x -1 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-1 x #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-3 -1 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-1 -1 $ #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["body $-1 -1 $1_0 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["-0 body $-1 -1 $-1 #", "-1 lump $-1 -1 $0 #"], BUILDER_ID)
case("parse_sat", SAT700[:3] + ["-0 body $-1 -1 $-1 #", "-5 lump $-1 -1 $0 #"], BUILDER_ID)
case("parse_sat", [], BUILDER_ID)
case("parse_sat", "", BUILDER_ID)
case("parse_sat", SAT700[:3], BUILDER_ID)

# --- dump_sat from entity specs ---
HDR = {"version": 700, "date": [2022, 1, 1, 10, 0, 0], "product_id": BUILDER_ID}
ENTS = [
    {"name": "lump", "data": [{"ptr": 1}, 1, 2.5, True, "x"]},
    {"name": "body", "id": 4, "attr": 0, "data": [{"ptr": 0}, {"ptr": None}, 1e22, 1e-7, -0.0]},
    {"name": "asmheader", "id": 5, "data": ["@12", "208.0.4.7009"]},
    {"name": "body", "id": 6, "data": []},
]
case("dump_sat", HDR, ENTS)
case("dump_sat", {**HDR, "version": 400}, ENTS)
case("dump_sat", {**HDR, "version": 21800}, ENTS)
case("dump_sat", {**HDR, "version": 21800, "asm_end_marker": True}, ENTS)
case("dump_sat", {**HDR, "version": 22300, "flags": 1, "units": 0.5}, ENTS)
case("dump_sat", HDR, [])
case("dump_sat", {**HDR, "version": 21800}, [])
case("dump_sat", HDR, [{"name": "body", "data": [{"ext": "stray"}]}])
case("dump_sat", HDR, [{"name": "body", "attr": {"ext": "stray"}}])
case("dump_sat", HDR, [{"name": "lump"}, {"name": "body", "data": [{"ptr": 0}]}])

# --- build_str_records (test_build_str_records) ---
case("build_str_records", 700, [
    {"name": "test1", "data": [{"ptr": None}, 1]},
    {"name": "test2", "id": 7, "data": [{"ptr": 0}, 2.0]},
    {"name": "test3", "data": [{"ptr": 0}, {"ptr": 1}]},
])
case("build_str_records", 400, [
    {"name": "test1", "data": [{"ptr": None}, 1]},
    {"name": "test2", "id": 7, "data": [{"ptr": 0}, 2.0], "attr": 0},
])
case("build_str_records", 700, [{"name": "a", "data": [{"ext": "q"}]}])
case("build_str_records", 700, [])
case("build_str_records", 699, [{"name": "a", "id": 3}])
case("build_str_records", 700, [{"name": "a", "data": [1e16, 1e15, 123456789.123456789, 0.1, 1e-4, 1e-5,
                                                    1.5e300, float(2**53), -1.0, 100, -7, "$3", None]}])


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return _expected(fn, a)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def _expected(fn: str, a: list):
    if fn == "default_header":
        h = hdr.AcisHeader()
        return {
            "version": h.version,
            "n_entities": h.n_entities,
            "n_records": h.n_records,
            "has_date": isinstance(h.creation_date, datetime),
        }
    if fn == "header_dumps":
        ver, dt, n, units, pid, flags = a
        h = hdr.AcisHeader()
        h.set_version(ver)
        h.creation_date = datetime(*dt)
        h.n_entities = n
        h.units_in_mm = units
        h.product_id = pid
        h.flags = flags
        return h.dumps()
    if fn == "parse_header_str":
        return list(sat.parse_header_str(a[0]))
    if fn == "parse_header":
        header, rest = sat.parse_header(a[0])
        out = norm_header(header)
        out["rest"] = list(rest)
        return out
    if fn == "merge_record_strings":
        return list(sat.merge_record_strings(a[0]))
    if fn == "parse_records":
        return sat.parse_records(a[0])
    if fn == "build_entities":
        ents = sat.build_entities(a[0], a[1])
        return [{"name": e.name, "attr_ptr": e.attr_ptr, "id": e.id, "data": e.data} for e in ents]
    if fn == "parse_sat":
        return norm_builder(sat.parse_sat(a[0]))
    if fn == "sat_roundtrip":
        return sat.parse_sat(a[0]).dump_sat()
    if fn == "dump_sat":
        b = sat.SatBuilder()
        b.header = make_header(a[0])
        b.set_entities(make_entities(a[1]))
        return b.dump_sat()
    if fn == "build_str_records":
        return list(sat.build_str_records(make_entities(a[1]), a[0]))
    raise AssertionError(fn)


def test_acis_sat_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-acis", "acis_runner")
