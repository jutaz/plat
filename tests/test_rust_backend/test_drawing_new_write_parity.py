# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.new(version)` + `doc.write()` evaluated against Rust.

Python is the oracle. Exact text equality of the whole written document with
`write_fixed_meta_data_for_testing` (timestamps/GUIDs are constants). Only the
hash-seed dependent order of CLASS entries is normalised (sorted on both
sides), as in `test_drawing_parity.py`.

Normalised/pinned nondeterministic fields: $TDCREATE, $TDUPDATE, $TDUCREATE,
$TDUUPDATE, $VERSIONGUID, $FINGERPRINTGUID and the EZDXF_META marker strings
are pinned by the option on the Python side; Rust writes the same constants.
"""

from __future__ import annotations

import io

import pytest

import ezdxf

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items

VERSIONS = ["R12", "AC1009", "R2000", "AC1015", "R2004", "R2007", "R2010", "R2013", "R2018", "AC1032"]
INVALID = ["AC1012", "AC1014", "R13", "bogus", "AC1006"]


def write_text(version: str) -> str:
    doc = ezdxf.new(version)
    out = io.StringIO()
    doc.write(out)
    return sort_classes(sort_group_items(out.getvalue()))


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def test_new_drawing_write_matches(tmp_path):
    results = run_rust_runner(
        [{"id": v, "version": v} for v in VERSIONS], tmp_path, "dxf-doc", "drawing_new_runner"
    )
    for v in VERSIONS:
        assert "ok" in results[v], (v, results[v])
        assert sort_classes(sort_group_items(results[v]["ok"])) == write_text(v), v


def test_new_drawing_invalid_versions(tmp_path):
    results = run_rust_runner(
        [{"id": v, "version": v} for v in INVALID], tmp_path, "dxf-doc", "drawing_new_runner"
    )
    for v in INVALID:
        with pytest.raises(Exception) as exc:
            ezdxf.new(v)
        assert results[v] == {"error": type(exc.value).__name__}, v
