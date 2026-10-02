# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.xref.Loader` conflict scenarios of test_536_xref_conflict.py.

Python is the oracle. Each case builds a source and a target document from a
small op script (same ops on both sides), runs one or more Loader passes and
compares the full `doc.write()` text of the target document (fixed metadata,
handles included) plus a summary of table sizes and modelspace entities.

The audit verdict (`document_has_no_errors`) is compared for every case. Other
entity types are covered by the sibling xref parity files.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf import xref

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items

POLICIES = {
    "keep": xref.ConflictPolicy.KEEP,
    "xref": xref.ConflictPolicy.XREF_PREFIX,
    "num": xref.ConflictPolicy.NUM_PREFIX,
}


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def build(doc, ops):
    msp = doc.modelspace()
    for op in ops:
        name, args = op[0], op[1:]
        if name == "layer":
            doc.layers.add(args[0], color=args[1])
        elif name == "ltype":
            doc.linetypes.add(args[0], [0.0], description=args[1])
        elif name == "style":
            doc.styles.add(args[0], font=args[1])
        elif name == "shx":
            doc.styles.add_shx(args[0])
        elif name == "complex_ltype":
            doc.styles.add_shx("ltypeshp.shx")
            doc.linetypes.add(
                "SQUARE",
                pattern="A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1],-.1,1",
                description="Square -[]-----[]-----[]-----[]----[]----",
                length=1.45,
            )
        elif name == "dimstyle":
            doc.dimstyles.add(args[0], dxfattribs={"dimpost": args[1]})
        elif name == "material":
            doc.materials.new(args[0]).dxf.description = args[1]
        elif name == "mline":
            style = doc.mline_styles.new(args[0])
            style.dxf.description = args[1]
            style.elements.append(1)
        elif name == "mleader":
            doc.mleader_styles.new(args[0]).dxf.default_text_content = args[1]
        elif name == "text":
            msp.add_text(args[0], dxfattribs={"style": args[1]})
        elif name == "line":
            attribs = {} if args[0] is None else {"linetype": args[0]}
            msp.add_line((0, 0), (1, 0), dxfattribs=attribs)
        elif name == "line_material":
            handle = doc.materials.get(args[0]).dxf.handle
            msp.add_line((0, 0), (1, 0), dxfattribs={"material_handle": handle})
        else:
            raise AssertionError(name)


def run_loader(sdoc, tdoc, policy, step):
    loader = xref.Loader(sdoc, tdoc, conflict_policy=POLICIES[policy])
    for cmd in step["commands"]:
        if cmd[0] == "load_modelspace":
            loader.load_modelspace()
        else:
            getattr(loader, cmd[0])(cmd[1])
    loader.execute(*step.get("xref_prefix", []))


def summary(doc):
    msp = []
    for e in doc.modelspace():
        d = e.dxf
        msp.append(
            [e.dxftype(), d.get("layer"), d.get("linetype"), d.get("style") if e.dxftype() == "TEXT" else None, d.get("material_handle")]
        )
    return {
        "layers": len(doc.layers),
        "linetypes": len(doc.linetypes),
        "styles": len(doc.styles),
        "dimstyles": len(doc.dimstyles),
        "materials": len(doc.materials),
        "mline_styles": len(doc.mline_styles),
        "mleader_styles": len(doc.mleader_styles),
        "msp": msp,
    }


def expected(case):
    sdoc = ezdxf.new()
    if case.get("sdoc_filename"):
        sdoc.filename = case["sdoc_filename"]
    build(sdoc, case["sdoc_ops"])
    tdoc = ezdxf.new()
    build(tdoc, case["tdoc_ops"])
    for step in case["steps"]:
        run_loader(sdoc, tdoc, case["policy"], step)
    out = io.StringIO()
    tdoc.write(out)
    value = {"text": sort_classes(sort_group_items(out.getvalue())), "summary": summary(tdoc)}
    if case.get("audit"):
        value["no_issues"] = not tdoc.audit().has_issues
    return value


def table_case(kind, policy, conflict, passes):
    ops = {
        "layers": (
            [["layer", "Layer0", 1], ["layer", "Layer1", 3], ["layer", "Layer2", 5]],
            [["layer", "Layer0", 4]] if conflict else [],
            ("load_layers", ["layer0", "layer1", "layer2"]),
        ),
        "linetypes": (
            [["ltype", "LType0", "xref0"], ["ltype", "LType1", "xref1"]],
            [["ltype", "LType0", "preserve"]] if conflict else [],
            ("load_linetypes", ["LType0", "LType1"]),
        ),
        "styles": (
            [["style", "Style0", "style0.ttf"], ["style", "Style1", "style1.ttf"]],
            [["style", "Style0", "preserve.ttf"]] if conflict else [],
            ("load_text_styles", ["Style0", "Style1", "Standard"]),
        ),
        "dimstyles": (
            [["dimstyle", "Style0", "xref"], ["dimstyle", "Style1", "xref"]],
            [["dimstyle", "Style0", "preserve"]] if conflict else [],
            ("load_dim_styles", ["Style0", "Style1", "Standard"]),
        ),
        "materials": (
            [["material", "Mat0", "XrefMat0"], ["material", "Mat1", "XrefMat1"]],
            [["material", "Mat0", "preserve"]] if conflict else [],
            ("load_materials", ["mat0", "mat1"]),
        ),
        "mline": (
            [["mline", "Style0", "XrefStyle0"], ["mline", "Style1", "XrefStyle1"]],
            [["mline", "Style0", "preserve"]] if conflict else [],
            ("load_mline_styles", ["style0", "style1"]),
        ),
        "mleader": (
            [["mleader", "Style0", "XrefStyle0"], ["mleader", "Style1", "XrefStyle1"]],
            [["mleader", "Style0", "preserve"]] if conflict else [],
            ("load_mleader_styles", ["style0", "style1"]),
        ),
    }[kind]
    return {
        "id": f"{kind}-{policy}-{'conflict' if conflict else 'clean'}-{passes}",
        "policy": policy,
        "sdoc_filename": "xref.dxf",
        "audit": True,
        "sdoc_ops": ops[0],
        "tdoc_ops": ops[1],
        "steps": [{"commands": [list(ops[2])]}] * passes,
    }


def modelspace_cases():
    def make(case_id, builder, policy, filename=True, extra=None):
        sdoc_ops, tdoc_ops = builder
        case = {
            "id": f"{case_id}-{policy}",
            "policy": policy,
            "audit": True,
            "sdoc_ops": sdoc_ops,
            "tdoc_ops": tdoc_ops,
            "steps": [{"commands": [["load_modelspace"]]}],
        }
        if filename:
            case["sdoc_filename"] = "xref.dxf"
        case.update(extra or {})
        return case

    def text(font):
        return [["style", "Style0", font], ["text", "MyText", "Style0"]]

    def line(desc):
        return [["ltype", "LType0", desc], ["line", "LType0"]]

    def mat(desc):
        return [["material", "Mat0", desc], ["line_material", "Mat0"]]

    cases = []
    for policy in POLICIES:
        cases.append(make("text", (text("arial.ttf"), text("times.ttf")), policy))
        cases.append(make("line", (line("source"), line("keep")), policy))
        cases.append(make("material", (mat("source"), mat("keep")), policy))
        cases.append(make("complex", ([["complex_ltype"], ["line", "SQUARE"]], [["complex_ltype"], ["line", "SQUARE"]]), policy))
        cases.append(make("text-nofile", (text("arial.ttf"), text("times.ttf")), policy, filename=False))
        cases.append(make("line-empty-target", (line("source"), []), policy))
        cases.append(make("text-prefix", (text("arial.ttf"), text("times.ttf")), policy, extra={"steps": [{"commands": [["load_modelspace"]], "xref_prefix": ["other"]}]}))
    return cases


CASES = [
    table_case(kind, policy, conflict, passes)
    for kind in ("layers", "linetypes", "styles", "dimstyles", "materials", "mline", "mleader")
    for policy in POLICIES
    for conflict in (True, False)
    for passes in (1, 2)
] + modelspace_cases()


def test_xref_conflict_matches_python(tmp_path):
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


def test_xref_unknown_names_are_skipped(tmp_path):
    case = {
        "id": "unknown",
        "policy": "keep",
        "sdoc_filename": "xref.dxf",
        "sdoc_ops": [],
        "tdoc_ops": [],
        "steps": [{"commands": [["load_layers", ["nope"]], ["load_linetypes", ["nope"]]]}],
    }
    results = run_rust_runner([case], tmp_path, "dxf-doc", "xref_runner")
    value = results["unknown"]["ok"]
    value["text"] = sort_classes(sort_group_items(value["text"]))
    assert value == expected(case)
