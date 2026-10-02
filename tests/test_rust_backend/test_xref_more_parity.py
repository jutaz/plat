# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.xref.Loader` for IMAGE, WIPEOUT, UNDERLAY and MLINE entities
(TestLoadImage, TestLoadWipeout, TestUnderlay, TestLoadMLine of
test_535_xref_basic.py). Python is the oracle; the written text of the target
document, a summary and the audit verdict are compared, errors compare by
exception type name.
"""

from __future__ import annotations

import io

import pytest

import ezdxf
from ezdxf import xref
from ezdxf.entities import MLineVertex

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items
from .test_xref_basic_parity import SOURCE_BLOCK, build as build_basic, make, run_loader, summary
from .test_xref_conflict_parity import POLICIES


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def last_viewport(doc, layout):
    return list(doc.paperspace(layout).viewports())[-1]


def run_more(sdoc, tdoc, policy, step):
    loader = xref.Loader(sdoc, tdoc, conflict_policy=POLICIES[policy])
    for cmd in step["commands"]:
        if cmd[0] == "load_paperspace":
            loader.load_paperspace_layout(sdoc.paperspace(cmd[1]))
        elif cmd[0] == "load_paperspace_into":
            loader.load_paperspace_layout_into(sdoc.paperspace(cmd[1]), tdoc.layouts.get(cmd[2]))
        elif cmd[0] == "load_modelspace":
            loader.load_modelspace()
        elif cmd[0] == "load_block_layout":
            loader.load_block_layout(sdoc.blocks.get(cmd[1]))
        else:
            getattr(loader, cmd[0])(cmd[1])
    loader.execute(*step.get("xref_prefix", []))


def build(doc, ops):
    msp = doc.modelspace()
    for op in ops:
        name, args = op[0], op[1:]
        if name == "layout":
            doc.new_layout(args[0])
        elif name == "psp_line":
            doc.paperspace(args[0]).add_line((0, 0), (1, 0))
        elif name == "psp_setup":
            doc.paperspace(args[0]).page_setup()
        elif name == "psp_viewport":
            doc.paperspace(args[0]).add_viewport((5, 5), (4, 3), (0, 0), 10)
        elif name == "ucs":
            doc.ucs.new(args[0])
        elif name == "vp_link":
            psp = doc.paperspace(args[0])
            vp = last_viewport(doc, args[0])
            if args[1] == "ucs":
                handle = doc.ucs.get(args[2]).dxf.handle
                vp.dxf.ucs_handle = handle
                psp.dxf_layout.dxf.ucs_handle = handle
            elif args[1] == "visualstyle":
                from ezdxf.tools import standards

                standards.setup_visual_styles(doc)
                vp.dxf.visual_style_handle = doc.rootdict.get_required_dict("ACAD_VISUALSTYLE").get("Basic").dxf.handle
            elif args[1] == "sun":
                sun = doc.objects.new_entity("SUN", {"owner": doc.rootdict.dxf.handle})
                vp.dxf.sun_handle = sun.dxf.handle
            elif args[1] == "frozen":
                vp.frozen_layers = [args[2]]
            elif args[1] == "clip":
                line = psp.add_line((0, 0), (2, 2))
                vp.dxf.clipping_boundary_handle = line.dxf.handle
        elif name == "image_def":
            doc.add_image_def(filename=args[0], size_in_pixel=tuple(args[1]))
        elif name == "image":
            d = doc.add_image_def(filename=args[0], size_in_pixel=tuple(args[1]))
            msp.add_image(image_def=d, insert=(4, 5), size_in_units=(3.2, 1.8), rotation=30)
            msp.add_image(image_def=d, insert=(10, 5), size_in_units=(6.4, 3.6), rotation=0)
        elif name == "raster_vars":
            doc.set_raster_variables(frame=args[0], quality=args[1], units=args[2])
        elif name == "wipeout":
            msp.add_wipeout(vertices=[(0, 0), (2, 1), (1, 1)])
        elif name == "wipeout_vars":
            doc.set_wipeout_variables(frame=args[0])
        elif name == "underlay":
            d = doc.add_underlay_def(filename=args[0], fmt=args[1], name="1")
            msp.add_underlay(d, insert=(0, 0, 0), scale=1.0)
            msp.add_underlay(d, insert=(10, 0, 0), scale=2.0)
        elif name == "underlay_def":
            doc.add_underlay_def(filename=args[0], fmt=args[1], name="1")
        elif name == "mline_entity":
            style = doc.mline_styles.get(args[0])
            m = msp.new_entity(
                "MLINE",
                {"style_name": style.dxf.name, "style_handle": style.dxf.handle, "justification": 2},
            )
            for x in range(3):
                m.vertices.append(
                    MLineVertex.new((x * 5, 0, 0), (1, 0, 0), (0, 1, 0), [(0.5, -0.5)] * len(style.elements), [()] * len(style.elements))
                )
        elif name == "dimension":
            attribs = {"dimstyle": args[0], "geometry": args[1], "text_midpoint": (0, 0, 0)}
            attribs.update({k: tuple(v) for k, v in (args[3] if len(args) > 3 else {}).items()})
            dim = msp.new_entity("DIMENSION", attribs)
            if args[2]:
                handle = doc.block_records.get(args[2]).dxf.handle
                dim.set_xdata("ACAD", [(1000, "DSTYLE"), (1002, "{"), (1070, 342), (1005, handle), (1002, "}")])
        elif name == "mleader_entity":
            from ezdxf.entities.mleader import AttribData, ArrowHeadData, BlockData, MTextData

            style = doc.mleader_styles.get(args[0])
            text_style = doc.styles.get(args[1]).dxf.handle
            ml = msp.new_entity(
                "MULTILEADER",
                {
                    "style_handle": style.dxf.handle,
                    "text_style_handle": text_style,
                    "leader_linetype_handle": doc.linetypes.get("CONTINUOUS").dxf.handle,
                },
            )
            block_handle = doc.blocks.get(args[2]).block_record_handle if args[2] else None
            if block_handle:
                ml.dxf.arrow_head_handle = block_handle
                ml.arrow_heads = [ArrowHeadData(0, block_handle)]
            if args[3] == "mtext":
                ml.context.mtext = MTextData()
                ml.context.mtext.style_handle = text_style
                ml.context.mtext.default_content = "TEXT"
            else:
                ml.context.block = BlockData()
                ml.context.block.block_record_handle = block_handle
                ml.dxf.block_record_handle = block_handle
            ml.block_attribs = [AttribData("FEFE", 0, 1.0, "x")]
        else:
            build_basic(doc, [op])


def expected(case):
    sdoc = ezdxf.new()
    if case.get("sdoc_filename"):
        sdoc.filename = case["sdoc_filename"]
    build(sdoc, case["sdoc_ops"])
    tdoc = ezdxf.new()
    build(tdoc, case["tdoc_ops"])
    for step in case["steps"]:
        run_more(sdoc, tdoc, case["policy"], step)
    out = io.StringIO()
    tdoc.write(out)
    value = {"text": sort_classes(sort_group_items(out.getvalue())), "summary": summary(tdoc)}
    if case.get("audit"):
        value["no_issues"] = not tdoc.audit().has_issues
    return value


def cases():
    out = []
    load = [["load_modelspace"]]
    for policy in POLICIES:
        out.append(make("image", [["image", "example.jpg", [640, 360]]], [], policy, load))
        out.append(make("image-conflict", [["image", "example.jpg", [640, 360]]], [["image_def", "example.jpg", [10, 10]]], policy, load))
        out.append(make("image-twice", [["image", "example.jpg", [640, 360]]], [], policy, load * 1, steps=[{"commands": load}, {"commands": load}]))
        out.append(make("image-vars", [["raster_vars", 1, 0, "mm"], ["image", "a.jpg", [8, 8]]], [], policy, load))
        out.append(make("image-vars-target", [["raster_vars", 1, 0, "mm"], ["image", "a.jpg", [8, 8]]], [["raster_vars", 0, 1, "cm"]], policy, load))
        out.append(make("wipeout", [["wipeout"]], [], policy, load))
        out.append(make("wipeout-vars", [["wipeout_vars", 1], ["wipeout"]], [], policy, load))
        out.append(make("wipeout-vars-target", [["wipeout_vars", 1], ["wipeout"]], [["wipeout_vars", 0]], policy, load))
        out.append(make("underlay", [["underlay", "underlay.pdf", "pdf"]], [], policy, load))
        out.append(make("underlay-dwf", [["underlay", "underlay.dwf", "dwf"]], [], policy, load))
        out.append(make("underlay-dgn", [["underlay", "underlay.dgn", "dgn"]], [], policy, load))
        out.append(make("underlay-existing", [["underlay", "a.pdf", "pdf"]], [["underlay_def", "b.pdf", "pdf"]], policy, load))
        out.append(make("underlay-twice", [["underlay", "a.pdf", "pdf"]], [], policy, load, steps=[{"commands": load}, {"commands": load}]))
        out.append(make("mline", [["mline", "above", "XrefStyle"], ["mline_entity", "above"]], [], policy, load))
        out.append(make("mline-conflict", [["mline", "above", "XrefStyle"], ["mline_entity", "above"]], [["mline", "above", "preserve"]], policy, load))
        out.append(make("mline-standard", [["mline_entity", "Standard"]], [], policy, load))
        ml = [["style", "OpenSans", "OpenSans-Regular.ttf"], ["block", "BLK", None, None], ["mleader", "ML", "text"]]
        for mode in ("mtext", "block"):
            out.append(make(f"mleader-{mode}", ml + [["mleader_entity", "ML", "OpenSans", "BLK", mode]], [], policy, load))
            out.append(make(f"mleader-{mode}-conflict", ml + [["mleader_entity", "ML", "OpenSans", "BLK", mode]], [["mleader", "ML", "other"]], policy, load))
        out.append(make("mleader-standard", [["mleader_entity", "Standard", "Standard", None, "mtext"]], [], policy, load))
        dim = [["dimstyle", "DS", "<>"], ["block", "*D1", None, None], ["block", "ARROW", None, None]]
        out.append(make("dimension", dim + [["dimension", "DS", "*D1", None]], [], policy, load))
        out.append(make("dimension-override", dim + [["dimension", "DS", "*D1", "ARROW"]], [], policy, load))
        out.append(make("dimension-conflict", dim + [["dimension", "DS", "*D1", "ARROW"]], [["dimstyle", "DS", "other"], ["block", "ARROW", None, None]], policy, load))
        for tag, extra in (
            ("insert", {"insert": [3, 4, 0]}),
            ("extrusion", {"extrusion": [0, 1, 0], "text_midpoint": [0, 0, 2]}),
            ("both", {"insert": [3, 4, 5], "extrusion": [1, 1, 1], "text_midpoint": [1, 2, 3]}),
            ("zero-insert", {"insert": [0, 0, 0]}),
        ):
            out.append(make(f"dimension-{tag}", dim + [["dimension", "DS", "*D1", None, extra]], [], policy, load))
            out.append(make(f"dimension-{tag}-twice", dim + [["dimension", "DS", "*D1", None, extra]], [], policy, load, steps=[{"commands": load}, {"commands": load}]))
        out.append(make("dimension-standard", [["block", "*D1", None, None], ["dimension", "Standard", "*D1", None]], [], policy, load))
        psp = [["layout", "MyLayout"], ["psp_line", "MyLayout"]]
        setup = psp + [["psp_setup", "MyLayout"]]
        load_psp = [["load_paperspace", "MyLayout"]]
        out.append(make("psp", psp, [], policy, load_psp))
        out.append(make("psp-conflict", psp, [["layout", "MyLayout"]], policy, load_psp))
        out.append(make("psp-twice", psp, [], policy, load_psp, steps=[{"commands": load_psp}, {"commands": load_psp}]))
        out.append(make("psp-setup", setup, [], policy, load_psp))
        vps = setup + [["psp_viewport", "MyLayout"], ["ucs", "U1"], ["layer", "FZ", 3]]
        for link in (["ucs", "U1"], ["visualstyle"], ["sun"], ["frozen", "FZ"], ["clip"]):
            out.append(make(f"psp-vp-{link[0]}", vps + [["vp_link", "MyLayout", *link]], [], policy, load_psp))
        out.append(make("psp-vp-existing-layer", vps + [["vp_link", "MyLayout", "frozen", "FZ"]], [["layer", "FZ", 5]], policy, load_psp))
        out.append(make("psp-ucs-target", vps + [["vp_link", "MyLayout", "ucs", "U1"]], [["ucs", "U1"]], policy, load_psp))
        out.append(make("psp-into-layout", setup, [], policy, [["load_paperspace_into", "MyLayout", "Layout1"]]))
        out.append(make("psp-into-model", setup, [], policy, [["load_paperspace_into", "MyLayout", "Model"]]))
        out.append(make("psp-model-and-psp", setup + [["line", None]], [], policy, [["load_modelspace"], *load_psp]))
    return out


CASES = cases()


def test_xref_more_matches_python(tmp_path):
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
