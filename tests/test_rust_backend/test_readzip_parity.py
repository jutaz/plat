# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.readzip` (upstream test_508_read_zip.py).

Each case yields `{lines, version}` (LINE count in the modelspace) or the
Python exception type name.
"""

from __future__ import annotations

from pathlib import Path

import ezdxf

from ._bridge import assert_parity

TOOLS = Path(__file__).resolve().parent.parent / "test_05_tools"
ZIP = str(TOOLS / "read_zip_test.zip")

CASES = [
    {"id": "ac1009", "fn": "readzip", "path": ZIP, "name": "AC1009.dxf"},
    {"id": "ac1015", "fn": "readzip", "path": ZIP, "name": "AC1015.dxf"},
    {"id": "ac1024", "fn": "readzip", "path": ZIP, "name": "AC1024.dxf"},
    {"id": "ac1027", "fn": "readzip", "path": ZIP, "name": "AC1027.dxf"},
    {"id": "first", "fn": "readzip", "path": ZIP},
    {"id": "missing", "fn": "readzip", "path": ZIP, "name": "NOPE.dxf"},
    {"id": "not_zip", "fn": "readzip", "path": str(Path(__file__))},
]


def expected(case):
    try:
        doc = ezdxf.readzip(case["path"], case.get("name"))
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    lines = len(doc.modelspace().query("LINE"))
    return {"ok": {"lines": lines, "version": doc.dxfversion}}


def test_508_readzip(tmp_path):
    assert expected(CASES[0])["ok"]["lines"] == 255
    assert_parity(CASES, expected, tmp_path, pkg="dxf-doc", bin="drawing_obj_runner")
