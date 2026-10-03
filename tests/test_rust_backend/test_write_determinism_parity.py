# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `Drawing.write` after edits (adds, deletes, arrow blocks).

Python is the oracle. Both sides write with `write_fixed_meta_data_for_testing`
(constant timestamps/GUIDs). Real saves stamp wall-clock $TDCREATE/$TDUPDATE
and fresh GUIDs, so byte identity with an unpinned oracle save is impossible
by construction; the verifiable contract is byte identity with the oracle under
fixed metadata, which includes `$HANDSEED` (`str(entitydb.handles)`, the next
free handle after all edits and after the arrow blocks created at export).

Only the hash-seed dependent order of CLASS entries and GROUP items is
normalised, as in `test_drawing_parity.py`.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf.entities import DimStyle  # noqa: F401 - oracle API reference

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items
from .test_tables_section_parity import corpus

CORPUS_FILES = 4


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def normalise(text: str) -> str:
    return sort_classes(sort_group_items(text))


def py_apply(doc, ops) -> str:
    msp = doc.modelspace()
    added = []
    for op in ops:
        if op[0] == "line":
            added.append(msp.add_line((0, 0), (1, 2), dxfattribs={"layer": "0"}))
        elif op[0] == "circle":
            added.append(msp.add_circle((1, 1), 2, dxfattribs={"layer": "0"}))
        elif op[0] == "delete_last":
            msp.delete_entity(added.pop())
        elif op[0] == "dimstyle":
            style = doc.dimstyles.new(op[1])
            style.set_arrows(blk=op[2])
    out = io.StringIO()
    doc.write(out)
    return normalise(out.getvalue())


NEW_SCENARIOS = {
    "new_one_line": ("R2018", [["line"]]),
    "new_many": ("R2000", [["line"], ["circle"], ["line"]]),
    "new_r12": ("R12", [["line"], ["circle"]]),
    "new_add_delete": ("R2013", [["line"], ["circle"], ["delete_last"]]),
    "new_add_delete_add": ("R2018", [["line"], ["delete_last"], ["circle"]]),
    "new_arrow_dimstyle": ("R2018", [["dimstyle", "ARROWS", "CLOSEDBLANK"], ["line"]]),
    "new_arrow_dimstyle_r2000": ("R2000", [["line"], ["dimstyle", "TICKS", "OPEN"]]),
}


def test_new_doc_edits_match(tmp_path):
    cases = [{"id": k, "version": v, "ops": ops} for k, (v, ops) in NEW_SCENARIOS.items()]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "write_adds_runner")
    for key, (version, ops) in NEW_SCENARIOS.items():
        assert "ok" in results[key], (key, results[key])
        assert normalise(results[key]["ok"]) == py_apply(ezdxf.new(version), ops), key


LOADED_OPS = [
    ("loaded_one_line", [["line"]]),
    ("loaded_add_delete", [["line"], ["circle"], ["delete_last"]]),
    ("loaded_arrow_dimstyle", [["dimstyle", "ARROWS_G1", "CLOSEDBLANK"], ["line"]]),
]


def loadable_files():
    out = []
    for path in corpus():
        try:
            doc = ezdxf.readfile(path)
        except Exception:  # noqa: BLE001 - covered by the loading test
            continue
        if doc.dxfversion >= "AC1015":
            out.append(path)
    return out


def test_loaded_corpus_edits_match(tmp_path):
    paths = []
    probe = run_rust_runner(
        [{"id": p, "path": p, "ops": []} for p in loadable_files()],
        tmp_path,
        "dxf-doc",
        "write_adds_runner",
    )
    for path, got in probe.items():
        if "ok" not in got:
            continue
        doc = ezdxf.readfile(path)
        out = io.StringIO()
        try:
            doc.write(out)
        except UnicodeEncodeError:
            continue
        if normalise(got["ok"]) == normalise(out.getvalue()):
            paths.append(path)
        if len(paths) == CORPUS_FILES:
            break
    assert len(paths) == CORPUS_FILES, paths

    cases = [{"id": f"{name}|{p}", "path": p, "ops": ops} for p in paths for name, ops in LOADED_OPS]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "write_adds_runner")
    mismatches = []
    for case in cases:
        got = results[case["id"]]
        assert "ok" in got, (case["id"], got)
        want = py_apply(ezdxf.readfile(case["path"]), case["ops"])
        if normalise(got["ok"]) != want:
            mismatches.append(case["id"])
    assert not mismatches, mismatches
