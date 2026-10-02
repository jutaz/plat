# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.xref.Loader` scenarios of test_535_xref_basic.py.

Covered: INSERT with ATTRIB, block layouts (`load_block_layout`,
`load_block_layout_into`, LayoutError checks), anonymous blocks, POLYLINE
with VERTEX sub-entities, a layer without table entry, XDATA (1005 handle
mapping, unmappable -> "0", appid registration), reactors, extension
dictionaries (DICTIONARYVAR, hard-owned XRECORD) and hard-owned XRECORD in an
APP data section. Python is the oracle; the written text of the target
document, a summary and the audit verdict are compared.

MTEXT, ATTDEF with embedded MTEXT, polyface, TOLERANCE, LEADER, associative
HATCH, empty POLYLINE and layer materials live in test_xref_entities_parity.py.

IMAGE, WIPEOUT, UNDERLAY, MLINE, MULTILEADER, DIMENSION (plain attribs plus an
explicit geometry block; `dim.render()` needs dxf-dimrender) and paperspace
layouts / viewports are covered by test_xref_more_parity.py; the module
functions by test_xref_ops_parity.py.

MTEXT with R2000 linked columns is covered by test_xref_entities_parity.py.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf import xref

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items
from .test_xref_conflict_parity import POLICIES, build as build_base


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def build(doc, ops):
    msp = doc.modelspace()
    for op in ops:
        name, args = op[0], op[1:]
        if name == "block":
            block = doc.blocks.new(args[0])
            attribs = {}
            if args[1] is not None:
                attribs["linetype"] = args[1]
            if args[2] is not None:
                attribs["layer"] = args[2]
            block.add_line((0, 0), (1, 1), dxfattribs=attribs)
        elif name == "anon_block":
            block = doc.blocks.new_anonymous_block(args[0])
            msp.add_blockref(block.dxf.name, insert=(0, 0))
        elif name == "bump_anon":
            for _ in range(args[1]):
                doc.blocks.anonymous_block_name(args[0])
        elif name == "blockref":
            ref = msp.add_blockref(args[0], insert=(0, 0))
            if args[1] is not None:
                ref.add_attrib(args[1], "Content")
        elif name == "polyline":
            pl = msp.add_polyline2d([(0, 0), (1, 0), (1, 1)])
            pl.vertices[0].dxf.linetype = args[0]
        elif name == "point":
            msp.add_point((0, 0), dxfattribs={"layer": args[0]})
        elif name == "xdata_points":
            p0 = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            p1 = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            p0.set_xdata("TEST_ID", [(1000, "some text"), (1005, p1.dxf.handle), (1005, "FEFE")])
        elif name == "xdict_var":
            p = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            p.new_extension_dict().add_dictionary_var("Test0", "Content0")
        elif name == "group":
            a = msp.add_line((0, 0), (1, 0))
            b = msp.add_line((0, 0), (2, 1))
            doc.groups.new(args[0]).extend([a, b])
        elif name == "xdict_nested":
            p = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            xdict = p.new_extension_dict()
            xdict.add_dictionary_var("Test0", "Content0")
            xdict.add_xrecord("Rec").extend([(3, "Content")])
            xdict.add_dictionary("Sub", hard_owned=True).add_dict_var("Inner", "X")
        elif name == "xrec_appdata":
            line = msp.add_line((0, 0), (1, 0))
            xrec = doc.objects.add_xrecord(line.dxf.handle)
            line.set_app_data("EZDXF", [(360, xrec.dxf.handle)])
        elif name == "xrec_xdict":
            line = msp.add_line((0, 0), (1, 0))
            line.new_extension_dict().add_xrecord("EZDXF").extend([(3, "Content")])
        elif name == "reactor_points":
            p0 = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            p1 = msp.add_point((0, 0), dxfattribs={"layer": "Layer0"})
            p0.set_reactors([p1.dxf.handle, "FEFE"])
        elif name == "style_ext":
            style = doc.styles.add(args[0], font=args[1])
            style.set_extended_font_data(family=args[2], italic=args[3], bold=args[4])
        elif name == "xref_def":
            doc.add_xref_def(args[0], args[1])
            msp.add_blockref(args[1], insert=(0, 0))
        else:
            build_base(doc, [op])


def run_loader(sdoc, tdoc, policy, step):
    loader = xref.Loader(sdoc, tdoc, conflict_policy=POLICIES[policy])
    for cmd in step["commands"]:
        name = cmd[0]
        if name == "load_modelspace":
            loader.load_modelspace()
        elif name == "load_block_layout":
            loader.load_block_layout(sdoc.blocks.get(cmd[1]))
        elif name == "load_block_layout_into":
            loader.load_block_layout_into(sdoc.blocks.get(cmd[1]), tdoc.blocks.get(cmd[2]))
        elif name == "load_block_layout_modelspace":
            loader.load_block_layout(sdoc.modelspace())
        elif name == "load_block_layout_none":
            loader.load_block_layout(None)
        else:
            getattr(loader, name)(cmd[1])
    loader.execute(*step.get("xref_prefix", []))


def summary(doc):
    msp = []
    for e in doc.modelspace():
        d = e.dxf
        is_insert = e.dxftype() == "INSERT"
        msp.append(
            [
                e.dxftype(),
                d.get("layer"),
                d.get("linetype"),
                d.get("style") if e.dxftype() == "TEXT" else None,
                d.get("material_handle"),
                d.get("name") if is_insert else None,
                len(e.attribs) if is_insert else (len(e.vertices) if e.dxftype() == "POLYLINE" else 0),
            ]
        )
    blocks = []
    for record in doc.block_records:
        content = [[e.dxftype(), e.dxf.get("layer"), e.dxf.get("linetype")] for e in record.entity_space]
        blocks.append([record.dxf.name, record.block_layout is not None, content])
    return {
        "blocks": blocks,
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
    if case.get("roundtrip"):
        text = io.StringIO()
        sdoc.write(text)
        text.seek(0)
        sdoc = ezdxf.read(text)
        sdoc.filename = case.get("sdoc_filename")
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


SOURCE_BLOCK = [
    ["layer", "Layer0", 1],
    ["ltype", "LType0", "xref0"],
    ["block", "TestBlock", "LType0", "Layer0"],
]


def make(case_id, sdoc_ops, tdoc_ops, policy, commands, **extra):
    case = {
        "id": f"{case_id}-{policy}",
        "policy": policy,
        "sdoc_filename": "xref.dxf",
        "sdoc_ops": sdoc_ops,
        "tdoc_ops": tdoc_ops,
        "steps": [{"commands": commands}],
        "audit": True,
        "blocks": True,
    }
    case.update(extra)
    return case


def cases():
    out = []
    for policy in POLICIES:
        refs = SOURCE_BLOCK + [["blockref", "TestBlock", "TestTag"]]
        out.append(make("block-layout", SOURCE_BLOCK, [], policy, [["load_block_layout", "TestBlock"]]))
        out.append(make("block-layout-conflict", SOURCE_BLOCK, [["block", "TestBlock", None, None]], policy, [["load_block_layout", "TestBlock"]]))
        out.append(make("block-layout-twice", SOURCE_BLOCK, [], policy, [["load_block_layout", "TestBlock"], ["load_block_layout", "TestBlock"]]))
        out.append(make("block-layout-into", SOURCE_BLOCK, [["block", "Target", None, None]], policy, [["load_block_layout_into", "TestBlock", "Target"]]))
        out.append(make("block-ref", refs, [], policy, [["load_modelspace"]]))
        out.append(make("block-ref-conflict", refs, [["block", "TestBlock", None, None]], policy, [["load_modelspace"]]))
        out.append(make("block-ref-prefix", refs, [["block", "TestBlock", None, None]], policy, [["load_modelspace"]], steps=[{"commands": [["load_modelspace"]], "xref_prefix": ["other"]}]))
        out.append(make("block-ref-plain", SOURCE_BLOCK + [["blockref", "TestBlock", None]], [], policy, [["load_modelspace"]]))
        out.append(make("block-ref-missing", [["blockref", "NoSuchBlock", None]], [], policy, [["load_modelspace"]], audit=False))
        out.append(make("anonymous", [["anon_block", "U"]], [["bump_anon", "U", 3]], policy, [["load_modelspace"]]))
        out.append(make("anonymous-clean", [["anon_block", "U"]], [], policy, [["load_modelspace"]]))
        out.append(make("polyline", [["layer", "Layer0", 1], ["ltype", "LType0", "x"], ["polyline", "LType0"]], [], policy, [["load_modelspace"]], audit=False))
        out.append(make("layout-error-msp", SOURCE_BLOCK, [], policy, [["load_block_layout_modelspace"]]))
        out.append(make("layout-error-none", SOURCE_BLOCK, [], policy, [["load_block_layout_none"]]))
        out.append(make("layer-no-entry", [["point", "POINT"]], [], policy, [["load_modelspace"]]))
        out.append(make("xdata", [["xdata_points"]], [], policy, [["load_modelspace"]]))
        out.append(make("xdict-var", [["xdict_var"]], [], policy, [["load_modelspace"]]))
        out.append(make("xrecord-appdata", [["xrec_appdata"]], [], policy, [["load_modelspace"]]))
        out.append(make("xrecord-xdict", [["xrec_xdict"]], [], policy, [["load_modelspace"]]))
        out.append(make("reactors", [["reactor_points"]], [], policy, [["load_modelspace"]]))
        for name, ops in (
            ("xdict-var", [["xdict_var"]]),
            ("xrecord-xdict", [["xrec_xdict"]]),
            ("xrecord-appdata", [["xrec_appdata"]]),
            ("xdict-twice", [["xdict_var"], ["xrec_xdict"]]),
            ("group", [["group", "G1"]]),
            ("group-xdict", [["xdict_var"], ["group", "G1"]]),
            ("xdict-nested", [["xdict_nested"]]),
        ):
            out.append(make(f"loaded-{name}", ops, [], policy, [["load_modelspace"]], roundtrip=True))
            out.append(make(f"loaded-{name}-twice", ops, [], policy, [["load_modelspace"]], steps=[{"commands": [["load_modelspace"]]}] * 2, roundtrip=True))
        out.append(make("style-extended-font", [["style_ext", "ARIAL", "Arial.ttf", "Arial", False, True]], [], policy, [["load_text_styles", ["arial"]]]))
        out.append(make("style-extended-font-italic", [["style_ext", "ARIAL", "Arial.ttf", "Arial", True, False]], [], policy, [["load_text_styles", ["arial"]]]))
        out.append(make("xref-def", [["xref_def", "my.dxf", "my_xref"]], [], policy, [["load_modelspace"]]))
        out.append(make("group-live", [["group", "G1"]], [], policy, [["load_modelspace"]]))
        out.append(make("xdict-nested-live", [["xdict_nested"]], [], policy, [["load_modelspace"]]))
    return out


CASES = cases()


def test_xref_basic_matches_python(tmp_path):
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
