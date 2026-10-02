# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_410 `test_create_vport_table` (multi-viewport configuration).

The invalid table entry load (`test_load_table_with_invalid_table_entry`) is the
`wrong-entry-type` case of test_tables_section_parity.
"""
from __future__ import annotations

from ._bridge import assert_parity
from .test_tables_section_parity import BIN, PKG, case, expected, new, step


def test_vport_config(tmp_path):
    steps = [
        step("len", table="VPORT"),
        step("has", table="VPORT", name="*Active"),
        step("new", table="VPORT", name="V1"),
        step("new", table="VPORT", name="V1"),
        step("len", table="VPORT"),
        step("get_config", table="VPORT", name="V1"),
        step("has", table="VPORT", name="Test"),
        step("get_config", table="VPORT", name="test"),
        step("remove", table="VPORT", name="test"),
        step("remove", table="VPORT", name="V1"),
        step("len", table="VPORT"),
        step("keys", table="VPORT"),
    ]
    cases = [case(f"vport/{v}", new(v), *steps) for v in ("AC1009", "AC1015", "AC1032")]
    assert_parity(cases, expected, tmp_path, PKG, BIN)
