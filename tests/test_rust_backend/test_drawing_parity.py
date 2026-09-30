# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: whole-file loading (`ezdxf.readfile`) evaluated against Rust.

Python is the oracle. Every DXF file of the repository is loaded by both
sides; the TABLES, BLOCKS, ENTITIES and OBJECTS sections as exported after
loading (including the `_finalize_setup` work: layouts, object collections,
required table entries) are compared by length and sha256 digest.

Rust reports `Unsupported` for content it does not model yet (see
`rust/README.md`); the test skips those files but pins a lower bound of
compared files so the comparison can not go vacuous.
"""

from __future__ import annotations

import hashlib
import io
from pathlib import Path

import pytest

import ezdxf
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import run_rust_runner
from .test_tables_section_parity import corpus

SECTIONS = ("tables", "blocks", "entities", "objects")
MIN_COMPARED_FILES = 64


def digest(text: str) -> list:
    return [len(text), hashlib.sha256(text.encode()).hexdigest()]


GROUP_ITEM_CODE = "340"


def sort_group_items(text: str) -> str:
    """The entities of a GROUP come from iterating a set of handle strings:
    the oracle order depends on the hash seed, Rust writes them sorted."""
    lines = text.split("\n")
    pairs = [(lines[i], lines[i + 1]) for i in range(0, len(lines) - 1, 2)]
    out, i, in_group = [], 0, False
    while i < len(pairs):
        code, value = pairs[i]
        if code.strip() == "0":
            in_group = value == "GROUP"
        if in_group and code.strip() == GROUP_ITEM_CODE:
            j = i
            while j < len(pairs) and pairs[j][0].strip() == GROUP_ITEM_CODE:
                j += 1
            out.extend(sorted(pairs[i:j], key=lambda p: p[1]))
            i = j
            continue
        out.append(pairs[i])
        i += 1
    tail = lines[len(pairs) * 2 :]
    return "\n".join([x for p in out for x in p] + tail)


def export(doc, name: str) -> str:
    out = io.StringIO()
    writer = TagWriter(out, write_handles=True, dxfversion=doc.dxfversion)
    getattr(doc, name).export_dxf(writer)
    return sort_group_items(out.getvalue())


def test_readfile_sections_match(tmp_path: Path):
    paths = corpus()
    results = run_rust_runner(
        [{"id": p, "path": p} for p in paths], tmp_path, "dxf-doc", "drawing_runner"
    )
    compared = 0
    mismatches = []
    for path in paths:
        got = results[path]
        try:
            doc = ezdxf.readfile(path)
        except Exception as e:  # noqa: BLE001 - the error type is compared
            assert got == {"error": type(e).__name__}, path
            compared += 1
            continue
        if got.get("error") == "Unsupported":
            continue
        assert "ok" in got, (path, got)
        got = got["ok"]
        try:
            want = {name: digest(export(doc, name)) for name in SECTIONS}
        except UnicodeEncodeError:
            continue
        compared += 1
        for name in SECTIONS:
            if got[name] != want[name]:
                mismatches.append((Path(path).name, name))
    assert not mismatches, mismatches[:10]
    assert compared >= MIN_COMPARED_FILES, compared


MIN_WRITTEN_FILES = 64
CLASS_HEAD = "  0\nSECTION\n  2\nCLASSES\n"


def sort_classes(text: str) -> str:
    """Python registers required classes from a set: the CLASS order depends
    on the hash seed, Rust writes them sorted."""
    if CLASS_HEAD not in text:
        return text
    start = text.index(CLASS_HEAD)
    end = text.index("  0\nENDSEC\n", start)
    body = sorted(x for x in text[start + len(CLASS_HEAD) : end].split("  0\nCLASS\n") if x)
    return text[:start] + CLASS_HEAD + "".join("  0\nCLASS\n" + x for x in body) + text[end:]


def test_write_whole_file_matches(tmp_path: Path, monkeypatch):
    """`Drawing.write` (ASCII, R2000+) with the fixed test metadata."""
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)
    paths = corpus()
    results = run_rust_runner(
        [{"id": p, "path": p, "write": True, "text": 1} for p in paths],
        tmp_path,
        "dxf-doc",
        "drawing_runner",
    )
    compared = 0
    mismatches = []
    for path in paths:
        got = results[path]
        try:
            doc = ezdxf.readfile(path)
        except Exception:  # noqa: BLE001 - covered by the loading test
            continue
        if got.get("error") == "Unsupported":
            continue
        assert "ok" in got, (path, got)
        out = io.StringIO()
        doc.write(out)
        want = sort_classes(sort_group_items(out.getvalue()))
        if sort_classes(sort_group_items(got["ok"])) != want:
            mismatches.append(Path(path).name)
        compared += 1
    assert not mismatches, mismatches
    assert compared >= MIN_WRITTEN_FILES
