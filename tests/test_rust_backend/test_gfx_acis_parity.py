# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS text chunking (tags2textlines / textlines2tags) and SAT codec.

Mirrors the text-line helpers exercised by upstream test_232a/232d.
Not ported (no Rust counterpart exists in dxf-doc): document factories
add_body/add_region/add_3dsolid, entity copy() uid handling and
temporary_transformation / apply_transformation (INSERT of anonymous
block).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.acis import tags2textlines, textlines2tags
from ezdxf.tools import crypt

from ._bridge import assert_parity

PKG = "dxf-codec"
BIN = "acis_text_runner"

LONG = "x" * 600 + "A_@ y"
LINES = {
    "empty_list": [],
    "empty_line": [""],
    "short": ["body $1", "An A-test"],
    "exact255": ["a" * 255],
    "len256": ["a" * 256],
    "len510": ["b" * 510],
    "long": ["head", LONG, "tail"],
}

CASES = (
    [{"id": f"to_tags_{k}", "op": "to_tags", "lines": v} for k, v in LINES.items()]
    + [{"id": f"rt_{k}", "op": "roundtrip", "lines": v} for k, v in LINES.items()]
    + [{"id": f"enc_{k}", "op": "encode", "lines": v} for k, v in LINES.items()]
    + [
        {"id": f"dec_{k}", "op": "decode", "lines": list(crypt.encode(v))}
        for k, v in LINES.items()
    ]
    + [
        {
            "id": "to_lines_mixed",
            "op": "to_lines",
            "tags": [[1, "ab"], [3, "cd"], [3, "ef"], [1, "gh"]],
        }
    ]
)


def expected(case):
    op = case["op"]
    lines = case.get("lines", [])
    if op == "to_tags":
        return [[t.code, t.value] for t in textlines2tags(lines)]
    if op == "roundtrip":
        return list(tags2textlines(textlines2tags(lines)))
    if op == "encode":
        return list(crypt.encode(lines))
    if op == "decode":
        return list(crypt.decode(lines))
    if op == "to_lines":
        return list(tags2textlines([(c, v) for c, v in case["tags"]]))
    raise AssertionError(op)


def test_acis_text_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
