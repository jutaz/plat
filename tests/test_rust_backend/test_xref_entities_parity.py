# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: entity loading scenarios of test_535_xref_basic.py (second part).

Covered: MTEXT, ATTDEF with embedded MTEXT, polyface, TOLERANCE, LEADER with
annotation handle, associative HATCH, an empty POLYLINE in a block and a layer
with a custom default material. Python is the oracle; the written text of the
target document, a summary and the audit verdict are compared.

Also covered: MTEXT with R2000 linked columns (ACAD_MTEXT_COLUMN_INFO XDATA;
load, conflict, round trip, double load). DIMENSION, IMAGE, UNDERLAY, WIPEOUT,
MLINE, MULTILEADER and paperspace are in test_xref_more_parity.py.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf import xref
from ezdxf.entities import Polyline

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items
from .test_xref_basic_parity import make, run_loader, summary
from .test_xref_conflict_parity import POLICIES, build as build_base


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def build(doc, ops):
    msp = doc.modelspace()
    for op in ops:
        name, args = op[0], op[1:]
        if name == "mtext":
            msp.add_mtext(args[0], dxfattribs={"style": args[1]})
        elif name == "mtext_columns":
            mtext = msp.add_mtext_static_columns(
                ["mtext0", "column1", "column2"], width=5, gutter_width=1, height=5, dxfattribs={"style": args[0]}
            )
            mtext.columns.linked_columns[1].dxf.style = args[1]
        elif name == "attdef_embedded":
            attdef = msp.add_attdef("TEST", insert=(0, 0))
            mtext = msp.add_mtext("TEST", dxfattribs={"style": args[0]})
            attdef.embed_mtext(mtext)
            attdef.dxf.style = "Standard"
        elif name == "polyface":
            msp.add_polyface().append_face([(0, 0), (1, 0), (1, 1)])
        elif name == "tolerance":
            from ezdxf.entities import Tolerance

            msp.add_entity(Tolerance.new(dxfattribs={"dimstyle": args[0]}, doc=doc))
        elif name == "leader":
            text = msp.add_text("LEADER").set_placement((3, 1))
            msp.add_leader(
                vertices=[(0, 0), (1, 1), (2, 1)],
                dimstyle=args[0],
                dxfattribs={"annotation_type": 0, "annotation_handle": text.dxf.handle},
            )
        elif name == "hatch_assoc":
            lines = [msp.add_line((0, 0), (2, 1)), msp.add_line((2, 1), (1, 2)), msp.add_line((1, 2), (0, 0))]
            path = msp.add_hatch().paths.add_polyline_path([(0, 0), (2, 1), (1, 2)])
            path.source_boundary_objects = [e.dxf.handle for e in lines]
        elif name == "empty_polyline":
            blk = doc.blocks.new("TEST")
            blk.add_entity(Polyline())
            msp.add_blockref("TEST", (0, 0))
        elif name == "layer_material":
            layer = doc.layers.add(args[0])
            layer.dxf.material_handle = doc.materials.get(args[1]).dxf.handle
        else:
            build_base(doc, [op])


def columns_summary(doc):
    out = []
    for e in doc.modelspace():
        if e.dxftype() == "MTEXT" and e.has_columns:
            cols = e.columns
            out.append([cols.count, [[m.dxf.style, m.dxf.owner is None, m.is_alive] for m in cols.linked_columns]])
    return out


def expected(case):
    version = case.get("version")
    sdoc = ezdxf.new(version) if version else ezdxf.new()
    if case.get("sdoc_filename"):
        sdoc.filename = case["sdoc_filename"]
    build(sdoc, case["sdoc_ops"])
    if case.get("roundtrip"):
        text = io.StringIO()
        sdoc.write(text)
        text.seek(0)
        sdoc = ezdxf.read(text)
        sdoc.filename = case.get("sdoc_filename")
    tdoc = ezdxf.new(version) if version else ezdxf.new()
    build(tdoc, case["tdoc_ops"])
    for step in case["steps"]:
        run_loader(sdoc, tdoc, case["policy"], step)
    out = io.StringIO()
    tdoc.write(out)
    value = {"text": sort_classes(sort_group_items(out.getvalue())), "summary": summary(tdoc)}
    if case.get("columns"):
        value["columns"] = columns_summary(tdoc)
    if case.get("audit"):
        value["no_issues"] = not tdoc.audit().has_issues
    return value


STYLE = ["style", "ARIAL", "Arial.ttf"]


def cases():
    out = []
    for policy in POLICIES:
        load = [["load_modelspace"]]
        out.append(make("mtext", [STYLE, ["mtext", "MyText", "ARIAL"]], [], policy, load))
        out.append(make("mtext-conflict", [STYLE, ["mtext", "MyText", "ARIAL"]], [["style", "ARIAL", "other.ttf"]], policy, load))
        cols = [STYLE, ["style", "ARIAL2", "Arial2.ttf"], ["mtext_columns", "ARIAL", "ARIAL2"]]
        extra = {"version": "AC1015", "columns": True}
        out.append(make("mtext-columns", cols, [], policy, load, **extra))
        out.append(make("mtext-columns-conflict", cols, [["style", "ARIAL", "other.ttf"]], policy, load, **extra))
        out.append(make("mtext-columns-roundtrip", cols, [], policy, load, roundtrip=True, **extra))
        out.append(make("mtext-columns-twice", cols, [], policy, [["load_modelspace"], ["load_modelspace"]], **extra))
        out.append(make("attdef-embedded", [STYLE, ["attdef_embedded", "ARIAL"]], [], policy, load, audit=False))
        out.append(make("polyface", [["polyface"]], [], policy, load))
        out.append(make("tolerance", [["dimstyle", "EZDXF", "x"], ["tolerance", "EZDXF"]], [], policy, load))
        out.append(make("leader", [["dimstyle", "EZDXF", "x"], ["leader", "EZDXF"]], [], policy, load))
        out.append(make("hatch-assoc", [["hatch_assoc"]], [], policy, load))
        out.append(make("empty-polyline", [["empty_polyline"]], [], policy, load, audit=False))
        out.append(
            make(
                "layer-material",
                [["material", "ExoticBlue", "d"], ["layer_material", "Layer_with_material", "ExoticBlue"]],
                [],
                policy,
                [["load_layers", ["Layer_with_material"]]],
            )
        )
    return out


CASES = cases()


def test_xref_entities_match_python(tmp_path):
    results = run_rust_runner(CASES, tmp_path, "dxf-doc", "xref_runner")
    failures = []
    for case in CASES:
        got = results[case["id"]]
        try:
            want = expected(case)
        except Exception as e:  # noqa: BLE001 - exception type name is the oracle
            want = type(e).__name__
            if got.get("error") != want:
                failures.append((case["id"], "error", want, got))
            continue
        if "ok" not in got:
            failures.append((case["id"], got))
            continue
        value = got["ok"]
        value["text"] = sort_classes(sort_group_items(value["text"]))
        if value != want:
            failures.append((case["id"], "mismatch"))
    assert not failures, failures[:10]
