# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: small low-level modules against Rust (Python is the oracle).

Ports tests/test_00_dxf_low_level_structs/
- test_010_binary_data.py   (`hex_strings_to_bytes`, `bytes_to_hexstr`)
- test_011_codepage.py      (`toencoding`, `tocodepage`)
- test_023_fix_invalid_located_group_codes.py (LWPOLYLINE loaded from text with
  AcDbEntity group codes behind AcDbPolyline; runs in the dxf-doc audit runner)
- test_054_dxfattr.py       (`DXFAttr` with `RETURN_DEFAULT` fixer)
- test_058_json_tags.py     (`export_json_tags` / `load_json_tags`; the pure
  `json_tag_loader` is covered by test_lldxf_tags_parity.py)

Not ported: nothing; `export_json_tags` is `export_json` in the dxf-doc audit
runner (the written DXF text re-read as tags and rendered as JSON tags), and
`load_json_tags` is checked through `json_tag_loader` + `Drawing.load` version.
Only R12/R2000 are compared: `Drawing::new("R2018")` in Rust differs from the
oracle in OBJECTS content (placeholder vs LAYOUT, a dxf-doc gap, not JSON).
"""

from __future__ import annotations

import json

import pytest

import ezdxf
from ezdxf.document import export_json_tags, load_json_tags
from ezdxf.lldxf.tagger import json_tag_loader
from ezdxf.lldxf.attributes import DXFAttr, RETURN_DEFAULT
from ezdxf.tools.binarydata import bytes_to_hexstr, hex_strings_to_bytes
from ezdxf.tools.codepage import toencoding, tocodepage

from ._bridge import assert_parity, run_rust_runner

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


for _data in [
    ["FFFF"], ["F0F0", "1A1C"], [], [""], ["ff", "0a"], ["abc"], ["zz"],
    ["00", "7f", "80", "FF"], ["é"], ["0 "], ["FF", "F"],
]:
    case("hex_strings_to_bytes", _data)

for _data in [[255, 255], [], [0], [1, 171, 205], list(range(256)), [256], [-1]]:
    case("bytes_to_hexstr", _data)

for _name in [
    "ansi_1250", "xyz", "", "ANSI_1252", "ansi_936", "ansi_874", "1258",
    "ansi_932", "ansi_12500", "cp1250", "ansi_949", "ansi_950", "ansi_1251",
    "ansi_1361", "ANSI_1200", "UTF-8",
]:
    case("toencoding", _name)

for _enc in [
    "cp1252", "gbk", "cp874", "cp932", "cp949", "cp950", "cp1250", "cp1251",
    "cp1253", "cp1254", "cp1255", "cp1256", "cp1257", "cp1258", "utf-8", "", "gb2312",
]:
    case("tocodepage", _enc)

for _default, _arg in [(12, 7), (13, 7), (0, None), (None, "x")]:
    case("dxfattr_return_default_fixer", _default, _arg)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "hex_strings_to_bytes":
            return list(hex_strings_to_bytes(a[0]))
        if fn == "bytes_to_hexstr":
            return bytes_to_hexstr(bytes(a[0]))
        if fn == "toencoding":
            return toencoding(a[0])
        if fn == "tocodepage":
            return tocodepage(a[0])
        if fn == "dxfattr_return_default_fixer":
            attr = DXFAttr(
                code=62, default=a[0], validator=lambda x: False, fixer=RETURN_DEFAULT
            )
            return attr.fixer(a[1])
    except Exception as e:  # noqa: BLE001 - exception names cross the bridge
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def test_upstream_values():
    assert hex_strings_to_bytes(["FFFF"]) == b"\xff\xff"
    assert hex_strings_to_bytes(["F0F0", "1A1C"]) == b"\xf0\xf0\x1a\x1c"
    assert bytes_to_hexstr(b"\xff\xff") == "FFFF"
    assert toencoding("ansi_1250") == "cp1250"
    assert toencoding("xyz") == "cp1252"
    assert tocodepage("cp1252") == "ANSI_1252"
    assert tocodepage("gbk") == "ANSI_936"


def test_lldxf_smallmods_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-lldxf", "lldxf_runner")


# --- test_023: misplaced AcDbEntity group codes ---------------------------
LWPOLYLINE = """  0
LWPOLYLINE
  5
20000
  8
Offline
 62
3 
100
AcDbEntity
100
AcDbPolyline
 70
0
 90
2
 10
1
 20
2
 10
1
 20
3
"""


def test_fix_invalid_located_group_codes(tmp_path):
    from ezdxf.entities import LWPolyline

    polyline = LWPolyline.from_text(LWPOLYLINE)
    assert polyline.dxf.layer == "Offline"
    assert polyline.dxf.color == 3

    keys = ["layer", "color", "handle", "flags", "count"]
    steps = [
        {"op": "load_text", "as": "p", "text": LWPOLYLINE},
        {"op": "get", "ref": "p", "keys": keys},
    ]
    results = run_rust_runner(
        [{"id": "p", "version": "R2000", "steps": steps}], tmp_path, "dxf-doc", "audit_runner"
    )
    values = results["p"]["ok"][1]["values"]
    assert values["alive"] is True
    for key in ("layer", "color", "handle"):
        assert values[key] == polyline.dxf.get(key), key


# --- test_058: export_json_tags on ezdxf.new() ----------------------------
@pytest.mark.parametrize("version", ["R2000", "R12"])
@pytest.mark.parametrize("compact", [True, False])
def test_export_json_tags(tmp_path, monkeypatch, version, compact):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)
    doc = ezdxf.new(version)
    data = json.loads(export_json_tags(doc, compact=compact))
    assert data[0] == [0, "SECTION"]
    assert data[-1] == [0, "EOF"]
    assert len(list(json_tag_loader(data))) >= len(data)
    assert load_json_tags(data).dxfversion == doc.dxfversion

    steps = [{"op": "export_json", "compact": compact}]
    results = run_rust_runner(
        [{"id": "j", "version": version, "steps": steps}], tmp_path, "dxf-doc", "audit_runner"
    )
    got = results["j"]["ok"][0]["result"]["ok"]
    assert got == data
