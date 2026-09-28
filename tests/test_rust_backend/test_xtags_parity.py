# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: extended tag structures evaluated against Rust.

Mirrors `ExtendedTags` splitting/flattening/access (`test_050_*`).
Python `ezdxf.lldxf.extendedtags` is the oracle, the `dxf-codec` xtags
module recomputes through the JSON bridge. Structures cross as
`{subclasses, appdata, xdata, embedded}` of `[kind, code, value]` triples.
"""

from __future__ import annotations

from ezdxf.lldxf.const import DXFStructureError
from ezdxf.lldxf.extendedtags import ExtendedTags

from ._bridge import assert_parity
from ._tags import freeze_struct, freeze_tags, thaw_all, write_all

ENTITY = (
    "  0\nLINE\n  5\nAB\n102\n{ACAD_REACTORS\n330\n1A\n102\n}\n"
    "100\nAcDbEntity\n  8\nLayer\n"
    "100\nAcDbLine\n 10\n1.0\n 20\n2.0\n 30\n3.0\n 11\n4.0\n 21\n5.0\n 31\n6.0\n"
    "1001\nTESTAPP\n1000\nhello\n1001\nOTHER\n1002\n{\n1000\nnested\n1002\n}\n"
)

EMBEDDED = (
    "  0\nTEST\n101\nEmbedded Object\n 90\n1\n"
    "101\nEmbedded Object\n 90\n2\n"
    "1001\nAPP\n1000\nx\n"
)

UNTERMINATED = "  0\nX\n102\n{A\n330\n1A\n"

CASES = [
    {"id": "split", "ty": "xtags", "op": "split", "text": ENTITY},
    {"id": "split-embedded", "ty": "xtags", "op": "split", "text": EMBEDDED},
    {"id": "flatten", "ty": "xtags", "op": "flatten", "text": ENTITY},
    {"id": "flatten-embedded", "ty": "xtags", "op": "flatten", "text": EMBEDDED},
    {"id": "roundtrip", "ty": "xtags", "op": "roundtrip", "text": ENTITY},
    {"id": "roundtrip-embedded", "ty": "xtags", "op": "roundtrip", "text": EMBEDDED},
    {"id": "unterminated", "ty": "xtags", "op": "split", "text": UNTERMINATED},
    {"id": "subclass", "ty": "xtags", "op": "get_subclass", "text": ENTITY, "name": "AcDbLine"},
    {"id": "subclass-missing", "ty": "xtags", "op": "get_subclass", "text": ENTITY, "name": "Nope"},
    {"id": "xdata", "ty": "xtags", "op": "get_xdata", "text": ENTITY, "appid": "TESTAPP"},
    {"id": "xdata-missing", "ty": "xtags", "op": "get_xdata", "text": ENTITY, "appid": "NOPE"},
    {"id": "has-xdata", "ty": "xtags", "op": "has_xdata", "text": ENTITY, "appid": "OTHER"},
    {"id": "has-no-xdata", "ty": "xtags", "op": "has_xdata", "text": ENTITY, "appid": "NOPE"},
    {"id": "appdata", "ty": "xtags", "op": "get_app_data", "text": ENTITY, "appid": "{ACAD_REACTORS"},
    {"id": "appdata-missing", "ty": "xtags", "op": "get_app_data", "text": ENTITY, "appid": "{NOPE"},
]

PKG = "dxf-codec"
BIN = "codec_runner"


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_050)."""
    op = case["op"]
    if op == "split":
        try:
            return freeze_struct(ExtendedTags.from_text(case["text"]))
        except (ValueError, KeyError, DXFStructureError) as e:
            return {"error": type(e).__name__}
    if op == "flatten":
        return freeze_tags(list(ExtendedTags.from_text(case["text"])))
    if op == "roundtrip":
        return write_all(list(ExtendedTags.from_text(case["text"])))
    xtags = ExtendedTags.from_text(case["text"])
    if op == "get_subclass":
        try:
            return freeze_tags(xtags.get_subclass(case["name"]))
        except KeyError as e:
            return {"error": type(e).__name__}
    if op == "get_xdata":
        try:
            return freeze_tags(xtags.get_xdata(case["appid"]))
        except ValueError as e:
            return {"error": type(e).__name__}
    if op == "has_xdata":
        return bool(xtags.has_xdata(case["appid"]))
    if op == "get_app_data":
        try:
            return freeze_tags(xtags.get_app_data(case["appid"]))
        except ValueError as e:
            return {"error": type(e).__name__}
    raise AssertionError(f"unknown op: {op}")


def test_rust_xtags_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python ExtendedTags result."""
    assert_parity(CASES, python_expected, tmp_path, PKG, BIN)
