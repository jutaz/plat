# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: low-level DXF tag types evaluated against Rust.

Mirrors `test_001_dxf_types.py` plus `DXFVertex`/`DXFBinaryTag` basics.
Python `ezdxf.lldxf.types` is the oracle, the `dxf-codec` crate recomputes
through the JSON bridge.

Float rendering note: DXF strings render floats Python-style (`1.0`, not
`1`); cases stay within magnitudes where the Rust rendering agrees.
"""

from __future__ import annotations

from ezdxf.lldxf.types import (
    DXFBinaryTag,
    DXFTag,
    DXFVertex,
    cast_tag_value,
    get_xcode_for,
    is_valid_handle,
)

from ._bridge import assert_parity

CASES = [
    {"id": "make-str", "ty": "tag", "op": "make", "code": 1, "value": "text"},
    {"id": "make-int", "ty": "tag", "op": "make", "code": 70, "value": 5},
    {"id": "make-float", "ty": "tag", "op": "make", "code": 40, "value": 2.5},
    {"id": "eq-true", "ty": "tag", "op": "eq", "code": 1, "value": "text", "other": [1, "text"]},
    {"id": "eq-false", "ty": "tag", "op": "eq", "code": 1, "value": "text", "other": [1, "text2"]},
    {"id": "get0", "ty": "tag", "op": "get", "code": 1, "value": "text", "index": 0},
    {"id": "get1", "ty": "tag", "op": "get", "code": 1, "value": "text", "index": 1},
    {"id": "get-oob", "ty": "tag", "op": "get", "code": 1, "value": "text", "index": 2},
    {"id": "dxfstr-str", "ty": "tag", "op": "dxfstr", "code": 1, "value": "text"},
    {"id": "dxfstr-int", "ty": "tag", "op": "dxfstr", "code": 70, "value": 5},
    {"id": "dxfstr-float", "ty": "tag", "op": "dxfstr", "code": 40, "value": 2.5},
    {"id": "cast-int", "ty": "tag", "op": "cast", "code": 70, "raw": "5"},
    {"id": "cast-double", "ty": "tag", "op": "cast", "code": 40, "raw": "2.5"},
    {"id": "cast-str", "ty": "tag", "op": "cast", "code": 1, "raw": 5},
    {"id": "cast-bytes", "ty": "tag", "op": "cast", "code": 290, "raw": "1"},
    {"id": "cast-int32", "ty": "tag", "op": "cast", "code": 90, "raw": "17"},
    {"id": "xcode-str", "ty": "tag", "op": "xcode", "code": 3},
    {"id": "xcode-int", "ty": "tag", "op": "xcode", "code": 70},
    {"id": "xcode-double", "ty": "tag", "op": "xcode", "code": 40},
    {"id": "xcode-handle", "ty": "tag", "op": "xcode", "code": 5},
    {"id": "xcode-pointer", "ty": "tag", "op": "xcode", "code": 344},
    {"id": "handle-zero", "ty": "tag", "op": "handle", "value": "0"},
    {"id": "handle-hex", "ty": "tag", "op": "handle", "value": "ABBA"},
    {"id": "handle-bad", "ty": "tag", "op": "handle", "value": "X"},
    {"id": "handle-empty", "ty": "tag", "op": "handle", "value": ""},
    {"id": "handle-null", "ty": "tag", "op": "handle", "value": None},
    {"id": "handle-int", "ty": "tag", "op": "handle", "value": 1},
    {"id": "handle-float", "ty": "tag", "op": "handle", "value": 1.0},
    {"id": "vertex", "ty": "tag", "op": "vertex", "code": 10, "seq": [1, 2, 3]},
    {"id": "vertex-2d", "ty": "tag", "op": "vertex_tags", "code": 10, "seq": [4.5, 5.5]},
    {"id": "binary", "ty": "tag", "op": "binary", "code": 310, "hex": "0a0b"},
    {"id": "binary-str", "ty": "tag", "op": "binary_str", "code": 310, "hex": "0a0b"},
    {"id": "binary-bad", "ty": "tag", "op": "binary", "code": 310, "hex": "zz"},
]

PKG = "dxf-codec"
BIN = "codec_runner"


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_001 + siblings)."""
    op = case["op"]
    if op == "make":
        tag = DXFTag(case["code"], case["value"])
        return [tag.code, tag.value]
    if op == "eq":
        return bool(DXFTag(case["code"], case["value"]) == tuple(case["other"]))
    if op == "get":
        try:
            return DXFTag(case["code"], case["value"])[case["index"]]
        except IndexError as e:
            return {"error": type(e).__name__}
    if op == "dxfstr":
        return DXFTag(case["code"], case["value"]).dxfstr()
    if op == "cast":
        return cast_tag_value(case["code"], case["raw"])
    if op == "xcode":
        return get_xcode_for(case["code"])
    if op == "handle":
        return bool(is_valid_handle(case["value"]))
    if op == "vertex":
        return DXFVertex(case["code"], case["seq"]).dxfstr()
    if op == "vertex_tags":
        return [[t.code, t.value] for t in DXFVertex(case["code"], case["seq"]).dxftags()]
    if op == "binary":
        try:
            return DXFBinaryTag.from_string(case["code"], case["hex"]).dxfstr()
        except ValueError as e:
            return {"error": type(e).__name__}
    if op == "binary_str":
        return DXFBinaryTag.from_string(case["code"], case["hex"]).tostring()
    raise AssertionError(f"unknown op: {op}")


def test_rust_tag_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python lldxf.types result."""
    assert_parity(CASES, python_expected, tmp_path, PKG, BIN)
