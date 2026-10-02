# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: the exact upstream test_012_crypt corpus through Rust encode/decode."""

from __future__ import annotations

import importlib.util
from pathlib import Path

from ezdxf.tools import crypt

from ._bridge import assert_parity, run_rust_runner

_SRC = next(
    (Path(__file__).resolve().parent.parent).glob("test_00*/test_012_crypt.py")
)
_spec = importlib.util.spec_from_file_location("_upstream_test_012_crypt", _SRC)
_up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_up)

DECODED = list(_up.DECODED_LINES)
ENCODED = list(_up.ENCODED_LINES)

CASES = [
    {"id": "decode", "op": "decode", "lines": ENCODED},
    {"id": "encode", "op": "encode", "lines": DECODED},
    {"id": "decode_empty", "op": "decode", "lines": []},
    {"id": "encode_empty", "op": "encode", "lines": [""]},
]


def expected(c):
    fn = crypt.decode if c["op"] == "decode" else crypt.encode
    return list(fn(c["lines"]))


def test_crypt_corpus_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-codec", "acis_text_runner")


def test_crypt_corpus_upstream_expectations(tmp_path):
    out = run_rust_runner(CASES, tmp_path, "dxf-codec", "acis_text_runner")
    assert len(ENCODED) == len(DECODED)
    assert out["decode"] == DECODED
    assert out["encode"] == ENCODED
