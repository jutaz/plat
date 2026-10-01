# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: dwg crc8/crc32 against Rust (mirrors test_807 crc parts)."""

from __future__ import annotations

from ezdxf.addons.dwg.crc import crc8, crc32

from ._bridge import assert_parity

CASES: list[dict] = []
DATA = [b"", b"mozman", b"\x00", b"\xff" * 5, bytes(range(256))]
SEEDS = [0, 1, 0xFFFF, 0xC0C1, 0xFFFFFFFF, 0x12345678]

for d in DATA:
    for s in SEEDS:
        for fn in ("crc8", "crc32"):
            CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": [d.hex(), s]})


def expected(c: dict):
    f = {"crc8": crc8, "crc32": crc32}[c["fn"]]
    return f(bytes.fromhex(c["args"][0]), c["args"][1])


def test_crc_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-backends", "backends_runner")
