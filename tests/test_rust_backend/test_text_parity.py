# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ASCII tag reading/writing evaluated against Rust.

Mirrors `Tags.from_text` / `TagWriter.write_tags` (`test_040_tags.py`).
Python `ezdxf.lldxf` is the oracle, the `dxf-codec` text module recomputes
through the JSON bridge. Compiled items cross the bridge as
`[kind, code, value]` triples with kind in `tag | vertex | binary`.
"""

from __future__ import annotations

from io import StringIO

from ezdxf.lldxf import types
from ezdxf.lldxf.tags import Tags
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import assert_parity

SECTION = "  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1018\n  0\nENDSEC\n  0\nEOF\n"
COMMENTS = "999\nComment0\n  0\nSECTION\n999\nComment1\n  0\nEOF\n"
VERTEX3D = "  0\nTEST\n 10\n1.0\n 20\n2.0\n 30\n3.0\n  0\nEOF\n"
VERTEX2D = "  0\nTEST\n 10\n4.5\n 20\n5.5\n  0\nEOF\n"
CASTS = " 70\n5\n 40\n2.5\n  8\nLayer\n"
BINARY = "310\n0a0b\n"
BAD_CODE = "abc\nx\n"
ODD_TAIL = "  0\n"

CASES = [
    {"id": "section", "ty": "text", "op": "compile", "text": SECTION},
    {"id": "comments", "ty": "text", "op": "compile", "text": COMMENTS},
    {"id": "vertex3d", "ty": "text", "op": "compile", "text": VERTEX3D},
    {"id": "vertex2d", "ty": "text", "op": "compile", "text": VERTEX2D},
    {"id": "casts", "ty": "text", "op": "compile", "text": CASTS},
    {"id": "binary", "ty": "text", "op": "compile", "text": BINARY},
    {"id": "bad-code", "ty": "text", "op": "compile", "text": BAD_CODE},
    {"id": "odd-tail", "ty": "text", "op": "compile", "text": ODD_TAIL},
    {"id": "roundtrip-section", "ty": "text", "op": "roundtrip", "text": SECTION},
    {"id": "roundtrip-vertex", "ty": "text", "op": "roundtrip", "text": VERTEX3D},
    {
        "id": "write-items",
        "ty": "text",
        "op": "write",
        "items": [
            ["tag", 0, "LINE"],
            ["tag", 8, "Layer"],
            ["tag", 70, 5],
            ["tag", 40, 2.5],
            ["vertex", 10, [1.0, 2.0, 3.0]],
            ["binary", 310, "0A0B"],
        ],
    },
]

PKG = "dxf-codec"
BIN = "codec_runner"


def freeze(tags: Tags) -> list:
    """Tags -> JSON-safe [kind, code, value] triples."""
    items = []
    for tag in tags:
        if isinstance(tag, types.DXFBinaryTag):
            items.append(["binary", tag.code, tag.tostring()])
        elif isinstance(tag, types.DXFVertex):
            items.append(["vertex", tag.code, list(tag.value)])
        else:
            items.append(["tag", tag.code, tag.value])
    return items


def thaw(items: list) -> list:
    """[kind, code, value] triples -> tag objects."""
    tags = []
    for kind, code, value in items:
        if kind == "vertex":
            tags.append(types.DXFVertex(code, value))
        elif kind == "binary":
            tags.append(types.DXFBinaryTag.from_string(code, value))
        else:
            tags.append(types.DXFTag(code, value))
    return tags


def write_all(tags: list) -> str:
    stream = StringIO()
    TagWriter(stream).write_tags(tags)
    result = stream.getvalue()
    stream.close()
    return result


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_040)."""
    op = case["op"]
    if op == "compile":
        try:
            return freeze(Tags.from_text(case["text"]))
        except (ValueError, IndexError) as e:
            return {"error": type(e).__name__}
    if op == "roundtrip":
        return write_all(Tags.from_text(case["text"]))
    if op == "write":
        return write_all(thaw(case["items"]))
    raise AssertionError(f"unknown op: {op}")


def test_rust_text_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python tagger/writer result."""
    assert_parity(CASES, python_expected, tmp_path, PKG, BIN)
