# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: AcDsDataSection (upstream test_411_acds_data.py) against Rust.

Op-scripts over one section built from text (or default/empty). Every
upstream test is an op-script here: loader, has_records, record sections and
the 310 length check, write_dxf round trips (compared tag by tag against the
oracle's TagCollector output, plus the upstream `== basic_tags_from_text`
assertion), empty R2013 section export (``default`` op with a document
version), get/del/set/new acis data. Python is the oracle.

Not ported: ``ezdxf.new("R2013")`` document creation itself (that is
new_acds_data_section, covered by the ``default`` op for AC1015/1024/1027/1032).
"""

from __future__ import annotations

import ezdxf
import pytest
from ezdxf.lldxf.const import DXFError
from ezdxf.lldxf.tags import group_tags, internal_tag_compiler
from ezdxf.lldxf.tagwriter import TagCollector, basic_tags_from_text
from ezdxf.sections.acdsdata import (
    AcDsDataSection,
    new_acds_data_section,
)

from ._bridge import assert_parity

HERE = __import__("pathlib").Path(__file__).resolve().parent.parent
UPSTREAM = (HERE / "test_04_dxf_high_level_structs" / "test_411_acds_data.py").read_text()
ACDSSECTION = UPSTREAM.split('ACDSSECTION = """', 1)[1].split('"""', 1)[0]
HANDLE = "339"
DATA = (b"0123456789" * 100).hex().upper()

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def script(text, *ops) -> None:
    case("acds_script", text, [list(o) for o in ops])


# upstream tests
script(ACDSSECTION, ["is_valid"], ["n_entities"], ["entity_types"])
script(None, ["has_records"], ["is_valid"], ["export"])
script(ACDSSECTION, ["has_records"])
script(ACDSSECTION, ["records"], ["has_section", 0, "ASM_Data"],
       ["has_section", 0, "AcDbDs::ID"], ["has_section", 0, "mozman"],
       ["get_section", 0, "mozman"])
script(ACDSSECTION, ["get_section", 0, "ASM_Data"], ["asm_check", 0])
script(ACDSSECTION, ["export"])
script(None, ["default", "AC1027"], ["export"], ["is_valid"], ["has_records"])
for _v in ("AC1015", "AC1024", "AC1027", "AC1032"):
    script(None, ["default", _v], ["is_valid"], ["n_entities"], ["export"])
script(ACDSSECTION, ["get_acis", HANDLE])
script(ACDSSECTION, ["n_entities"], ["del", HANDLE], ["n_entities"], ["find", HANDLE])
script(ACDSSECTION, ["set", HANDLE, DATA], ["get_acis", HANDLE])
script(ACDSSECTION, ["set", "ABBA", DATA], ["get_acis", "ABBA"], ["n_entities"])
script(ACDSSECTION, ["new", "ABBA", DATA], ["get_acis", "ABBA"], ["find", "ABBA"])
script(ACDSSECTION, ["get_acis", HANDLE], ["del", HANDLE], ["new", HANDLE, "00"],
       ["export"])
# extras: edge paths
script(ACDSSECTION, ["find", "nope"], ["get_acis", "nope"], ["del", "nope"],
       ["n_entities"])
script(ACDSSECTION, ["set", HANDLE, ""], ["get_acis", HANDLE], ["export"])
script(ACDSSECTION, ["set", HANDLE, "AB" * 127], ["get_section", 0, "ASM_Data"])
script(ACDSSECTION, ["set", HANDLE, "AB" * 128], ["get_section", 0, "ASM_Data"])
script(ACDSSECTION, ["new", HANDLE, DATA], ["find", HANDLE], ["get_acis", HANDLE])
script(ACDSSECTION, ["records"])
script(ACDSSECTION, ["has_section", 5, "ASM_Data"])
script(ACDSSECTION, ["has_section", -1, "ASM_Data"], ["has_section", 1, "ASM_Data"])
script(ACDSSECTION, ["set", "FF", DATA], ["export"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nENDSEC\n", ["is_valid"], ["has_records"],
       ["export"], ["entity_types"])
script("  0\nSECTION\n  2\nACDSDATA\n", ["is_valid"], ["export"], ["n_entities"])
script("  0\nSECTION\n  2\nHEADER\n", ["is_valid"])
script("  0\nSECTION\n", ["is_valid"])
script("  0\nENDSEC\n", ["is_valid"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n", ["is_valid"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n 90\n1\n", ["records"], ["export"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n 90\n1\n  2\nASM_Data\n"
       "280\n15\n 94\n2\n310\nABCD\n  2\nAcDbDs::ID\n320\n1F\n",
       ["get_acis", "1F"], ["export"], ["asm_check", 0])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n 90\n1\n  2\nASM_Data\n"
       "280\n15\n 94\n3\n310\nABCD\n", ["asm_check", 0])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n 90\n1\n  2\nASM_Data\n"
       "280\n15\n", ["asm_check", 0])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nACDSRECORD\n 90\n1\n  2\nAcDbDs::ID\n"
       "280\n10\n", ["get_acis", ""], ["find", ""])
script("junk\n", ["is_valid"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nOTHER\n 90\n1\n", ["entity_types"], ["export"])
script("  0\nSECTION\n  2\nACDSDATA\n  0\nOTHER\n 90\n1\n", ["has_records"],
       ["export"])

for _text in (ACDSSECTION, "", "  0\nA\n  1\nx\n"):
    case("group_tags", _text, 0)
case("group_tags", ACDSSECTION, 2)
case("group_tags", ACDSSECTION, 90)
case("group_tags", ACDSSECTION, 101)


def _flat(tags) -> list:
    out = []
    for tag in tags:
        if hasattr(tag, "dxftags"):
            out.extend([t.code, t.value] for t in tag.dxftags())
        elif isinstance(tag.value, bytes):
            out.append([tag.code, tag.tostring()])
        else:
            out.append([tag.code, tag.value])
    return out


def _load(text):
    if text is None:
        return AcDsDataSection(None)
    return AcDsDataSection(None, group_tags(internal_tag_compiler(text)))


def _record(s, i):
    return list(s.acdsrecords)[i]


def _op(s: AcDsDataSection, op):
    name = op[0]
    if name == "default":
        class D:
            dxfversion = op[1]

        return None, new_acds_data_section(D)
    if name == "is_valid":
        return s.is_valid, s
    if name == "has_records":
        return s.has_records, s
    if name == "n_entities":
        return len(s.entities), s
    if name == "entity_types":
        return [e.dxftype() for e in s.entities], s
    if name == "export":
        return _flat(TagCollector.dxftags(s)), s
    if name == "records":
        return [
            [_flat([r.flags]), [sec.name for sec in r.sections], len(r)]
            for r in s.acdsrecords
        ], s
    if name == "has_section":
        return _record(s, op[1]).has_section(op[2]), s
    if name == "get_section":
        return _flat(_record(s, op[1]).get_section(op[2])), s
    if name == "asm_check":
        asm = _record(s, op[1]).get_section("ASM_Data")
        length = sum(len(t.value) for t in asm if t.code == 310)
        return asm[2].value == length, s
    if name == "get_acis":
        return s.get_acis_data(op[1]).hex().upper(), s
    if name == "find":
        rec = s.find_acis_record(op[1])
        return (None if rec is None else s.entities.index(rec)), s
    if name == "del":
        s.del_acis_data(op[1])
        return None, s
    if name == "set":
        s.set_acis_data(op[1], bytes.fromhex(op[2]))
        return None, s
    if name == "new":
        s.new_acis_data(op[1], bytes.fromhex(op[2]))
        return None, s
    raise AssertionError(op)


def python_expected(c: dict):
    fn, args = c["fn"], c["args"]
    try:
        if fn == "group_tags":
            return [_flat(g) for g in group_tags(internal_tag_compiler(args[0]), args[1])]
        s = _load(args[0])
        out = []
        for op in args[1]:
            res, s = _op(s, op)
            out.append(res)
        return out
    except ezdxf.DXFKeyError:
        return {"error": "DXFKeyError"}
    except DXFError as e:
        return {"error": type(e).__name__}
    except (ValueError, TypeError, IndexError, StopIteration) as e:
        return {"error": type(e).__name__}


def test_upstream_write_dxf_equals_basic_tags():
    s = _load(ACDSSECTION)
    assert TagCollector.dxftags(s)[:-1] == basic_tags_from_text(ACDSSECTION)


def test_acds_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-lldxf", "lldxf_runner")
