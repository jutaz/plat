# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: remaining TestLoadResourcesWithoutNamingConflicts scenarios of
test_535_xref_basic.py: shape / text linetypes (pattern style handle, with
shifted target handles), a layer with a complex linetype, a DIMSTYLE with text
style, linetype and arrow block, and a TEXT entity loading its text style.
The other xref functions of test_535/test_536 are asserted by the sibling
test_xref_*_parity.py files. Python is the oracle; the written target text
(handles included), a summary and the audit verdict are compared.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf import xref

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items
from .test_xref_basic_parity import build as build_basic, summary
from .test_xref_conflict_parity import POLICIES

SQUARE = "A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1],-.1,1"
GAS = 'A,.5,-.2,["GAS",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.25'


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def build(doc, ops):
    for op in ops:
        name, args = op[0], op[1:]
        if name == "fwd":
            for _ in range(args[0]):
                doc.entitydb.next_handle()
        elif name == "ltype_pat":
            doc.linetypes.add(args[0], pattern=args[1], description=args[2], length=args[3])
        elif name == "layer_lt":
            doc.layers.add(args[0], linetype=args[1])
        elif name == "dimstyle_full":
            doc.dimstyles.new(args[0], dxfattribs={"dimtxsty": args[1], "dimltype": args[2], "dimblk": args[3]})
        else:
            build_basic(doc, [op])


def expected(case):
    sdoc = ezdxf.new()
    sdoc.filename = "xref.dxf"
    build(sdoc, case["sdoc_ops"])
    tdoc = ezdxf.new()
    build(tdoc, case["tdoc_ops"])
    loader = xref.Loader(sdoc, tdoc, conflict_policy=POLICIES[case["policy"]])
    for cmd in case["steps"][0]["commands"]:
        getattr(loader, cmd[0])(*cmd[1:]) if cmd[0] != "load_modelspace" else loader.load_modelspace()
    loader.execute()
    out = io.StringIO()
    tdoc.write(out)
    return {
        "text": sort_classes(sort_group_items(out.getvalue())),
        "summary": summary(tdoc),
        "no_issues": not tdoc.audit().has_issues,
    }


def make(case_id, sdoc_ops, tdoc_ops, policy, command):
    return {
        "id": f"{case_id}-{policy}",
        "policy": policy,
        "sdoc_filename": "xref.dxf",
        "sdoc_ops": sdoc_ops,
        "tdoc_ops": tdoc_ops,
        "steps": [{"commands": [command]}],
        "audit": True,
        "blocks": True,
    }


SRC = [
    ["shx", "ltypeshp.shx"],
    ["ltype_pat", "SQUARE", SQUARE, "Square -[]-----[]-----[]-----[]----[]----", 1.45],
    ["ltype_pat", "GAS", GAS, "Gas ----GAS----GAS----GAS----GAS----GAS----GAS--", 1],
    ["style", "ARIAL", "Arial.ttf"],
    ["layer_lt", "SECOND", "SQUARE"],
    ["dimstyle_full", "TestDimStyle", "ARIAL", "GAS", "DOT"],
]


def cases():
    out = []
    for policy in POLICIES:
        out.append(make("shape-ltype", SRC, [["fwd", 7]], policy, ["load_linetypes", ["square"]]))
        out.append(make("text-ltype", SRC, [["fwd", 11]], policy, ["load_linetypes", ["gas"]]))
        out.append(make("layer-complex", SRC, [], policy, ["load_layers", ["second"]]))
        out.append(make("dimstyle", SRC, [], policy, ["load_dim_styles", ["TestDimStyle"]]))
        out.append(make("dimstyle-conflict", SRC, [["dimstyle", "TestDimStyle", "x"]], policy, ["load_dim_styles", ["TestDimStyle"]]))
        out.append(
            make("text-entity", [["style", "ARIAL", "Arial.ttf"], ["text", "MyText", "ARIAL"]], [], policy, ["load_modelspace"])
        )
    return out


CASES = cases()


def test_xref_remainder_matches_python(tmp_path):
    results = run_rust_runner(CASES, tmp_path, "dxf-doc", "xref_runner")
    failures = []
    for case in CASES:
        want = expected(case)
        got = results[case["id"]]
        if "ok" not in got:
            failures.append((case["id"], got))
            continue
        value = got["ok"]
        value["text"] = sort_classes(sort_group_items(value["text"]))
        if value != want:
            failures.append((case["id"], "mismatch"))
    assert not failures, failures[:10]
