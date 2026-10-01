# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `Drawing.layout()/paperspace()/layouts.active_layout()`,
`Paperspace.page_setup()` (layouts/layout.py) and `ARROWS.create_block()` /
`arrow_handle()` (test_701_arrows: R12 POLYLINE vs R2000 LWPOLYLINE blocks).

Replayed as an op-script on `ezdxf.new(version)` (oracle) and on
`layout_api_runner`. Layout attributes, viewports, block entities (geometry
and attributes) are compared; errors cross as exception type names.

Not ported: `Layout.page_setup_r12` for R12 documents (R12 has no LAYOUT
objects; the oracle's `page_setup` raises there as well, see `r12_*` cases).
Other `set_plot_*` helpers are plain flag/attribute setters on LAYOUT
attributes, exercised through `page_setup` (plot_layout_flags).
Python is the oracle.
"""

from __future__ import annotations

import pytest

import ezdxf
from ezdxf.render.arrows import ARROWS

from ._bridge import run_rust_runner

PKG, BIN = "dxf-doc", "layout_api_runner"

LAYOUT_ATTRS = [
    "plot_layout_flags", "page_setup_name", "plot_configuration_file", "paper_size", "left_margin",
    "bottom_margin", "right_margin", "top_margin", "paper_width", "paper_height", "scale_numerator",
    "scale_denominator", "plot_paper_units", "plot_rotation", "plot_origin_x_offset",
    "plot_origin_y_offset", "standard_scale_type", "unit_factor", "limmin", "limmax", "extmin", "extmax",
    "viewport_handle", "taborder",
]
ENTITY_ATTRS = [
    "layer", "color", "linetype", "const_width", "flags", "start", "end", "center", "radius", "start_angle",
    "end_angle", "vtx0", "vtx1", "vtx2", "vtx3", "default_start_width", "default_end_width", "bulge",
    "location", "width", "height", "id",
]


def norm(v):
    if isinstance(v, (list, tuple)) or hasattr(v, "__iter__") and not isinstance(v, str):
        return [norm(x) for x in v]
    if isinstance(v, (int, float)) and not isinstance(v, bool):
        return float(v)
    return v


def attrs(e, keys):
    dxf = e.dxf
    return {k: norm(dxf.get(k)) for k in keys if dxf.is_supported(k)}


def entity_dump(e):
    out = attrs(e, ENTITY_ATTRS)
    out["type"] = e.dxftype()
    if e.dxftype() == "LWPOLYLINE":
        out["lw"] = [[float(x) for x in p] for p in e.lwpoints]
    if e.dxftype() == "POLYLINE":
        out["vertices"] = [attrs(v, ENTITY_ATTRS) for v in e.vertices]
    return out


def layout_info(layout):
    return {"name": layout.name, "record": layout.block_record.dxf.name}


def replay(doc, s):
    o = s["op"]
    name = s.get("name", "")
    if o == "layout":
        return layout_info(doc.layout(name))
    if o == "paperspace":
        return layout_info(doc.paperspace(name))
    if o == "active_layout":
        return layout_info(doc.active_layout())
    if o == "layouts_new":
        return doc.layouts.new(name).name
    if o == "set_active":
        doc.layouts.set_active_layout(name)
        return None
    if o == "page_setup":
        kw = {k: (tuple(v) if isinstance(v, list) else v) for k, v in s.items() if k not in ("op", "layout")}
        doc.layout(s["layout"]).page_setup(**kw)
        return None
    if o == "layout_attrs":
        return attrs(doc.layout(name).dxf_layout, LAYOUT_ATTRS)
    if o == "layout_entities":
        return [entity_dump(e) for e in doc.layout(name)]
    if o == "create_block":
        return ARROWS.create_block(doc.blocks, name)
    if o == "arrow_handle":
        return doc.blocks.get(ARROWS.block_name(ARROWS.arrow_name(name))).block_record_handle == ARROWS.arrow_handle(
            doc.blocks, name
        )
    if o == "block_entities":
        return [entity_dump(e) for e in doc.blocks.get(name)]
    if o == "block_names":
        return [b.name.lower() for b in doc.blocks]  # Rust lists table keys
    raise AssertionError(o)


def oracle(case):
    doc = ezdxf.new(case["version"])
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": replay(doc, s)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


def op(_op, **kw):
    return {"op": _op, **kw}


CASES: list[dict] = []


def case(cid, version, *steps):
    CASES.append({"id": cid, "version": version, "steps": list(steps)})


for v in ("AC1015", "AC1024", "AC1032"):
    case(f"lookup-{v}", v, op("layout"), op("layout", name="Layout1"), op("layout", name="LAYOUT1"),
         op("layout", name="Model"), op("layout", name="nope"), op("paperspace"),
         op("paperspace", name="Layout1"), op("paperspace", name="Model"), op("paperspace", name="nope"),
         op("active_layout"))
    case(f"lookup2-{v}", v, op("layouts_new", name="B"), op("layouts_new", name="A"),
         op("layout"), op("set_active", name="A"), op("active_layout"), op("paperspace"),
         op("paperspace", name="B"), op("layout_attrs", name="A"))

SETUPS = [
    {},
    {"size": [210, 297], "margins": [1, 2, 3, 4], "rotation": 1, "scale": [1, 50]},
    {"size": [8.5, 11], "units": "inch", "margins": [0.25, 0.5, 0.75, 1], "offset": [0.1, 0.2], "scale": 16},
    {"size": [420, 297], "units": "INCHES", "scale": 25, "name": "A3", "device": "HP.pc3"},
    {"scale": 1}, {"scale": 32}, {"scale": 0}, {"scale": 99}, {"scale": 5, "rotation": 3},
    {"rotation": 4}, {"rotation": -1}, {"rotation": 2.5}, {"scale": [0, 1]}, {"scale": [1, 0]},
    {"units": "cm"}, {"scale": "1:50"}, {"scale": 2.5}, {"size": [297.123456, 210.987654], "units": "mm"},
    {"scale": [2.5, 7], "offset": [10, -5], "margins": [5, 5, 5, 5]},
]
for i, setup in enumerate(SETUPS):
    for v in ("AC1015", "AC1032"):
        case(f"page_setup-{i}-{v}", v, op("page_setup", layout="Layout1", **setup),
             op("layout_attrs", name="Layout1"), op("layout_entities", name="Layout1"))

case("page_setup-twice", "AC1015", op("page_setup", layout="Layout1", scale=[1, 20]),
     op("page_setup", layout="Layout1", size=[100, 100], scale=[1, 2]), op("layout_entities", name="Layout1"),
     op("layout_attrs", name="Layout1"))
case("page_setup-model", "AC1015", op("page_setup", layout="Model"))
case("page_setup-new-layout", "AC1015", op("layouts_new", name="X"),
     op("page_setup", layout="X", size=[100, 50], scale=[2, 1]), op("layout_attrs", name="X"),
     op("layout_entities", name="X"))
case("page_setup-unknown", "AC1015", op("page_setup", layout="nope"))
case("r12-layout", "AC1009", op("layout"), op("layout", name="Layout1"), op("paperspace"), op("active_layout"))

ARROW_NAMES = [
    "", "DOT", "DOTSMALL", "DOTBLANK", "ORIGIN", "ORIGIN2", "OPEN", "OPEN90", "OPEN30", "CLOSED", "SMALL",
    "NONE", "OBLIQUE", "BOXFILLED", "BOXBLANK", "CLOSEDBLANK", "DATUMFILLED", "DATUMBLANK", "INTEGRAL",
    "ARCHTICK", "EZ_ARROW", "EZ_ARROW_BLANK", "EZ_ARROW_FILLED", "dot", "ez_arrow", "UNKNOWN", "_DOT",
]
for v in ("AC1009", "AC1015", "AC1032"):
    for n in ARROW_NAMES:
        block = ARROWS.block_name(n)
        case(f"arrow-{v}-{n or 'closed_filled'}", v, op("create_block", name=n), op("create_block", name=n),
             op("block_entities", name=block), op("arrow_handle", name=n))
    case(f"arrow-{v}-names", v, op("create_block", name="DOT"), op("create_block", name="CLOSED"),
         op("block_names"))


def test_layout_api_parity(tmp_path):
    results = run_rust_runner(CASES, tmp_path, PKG, BIN)
    mismatches = [(c["id"], oracle(c), results[c["id"]]) for c in CASES]
    mismatches = [m for m in mismatches if m[2] != {"ok": m[1]}]
    assert not mismatches, [m[0] for m in mismatches]


@pytest.mark.parametrize("version", ["R12", "R2000"])
def test_arrow_block_polyline_kind(version):
    doc = ezdxf.new(version, setup=True)
    name = ARROWS.create_block(doc.blocks, ARROWS.closed)
    assert doc.blocks.get(name)[0].dxftype() == ("POLYLINE" if version == "R12" else "LWPOLYLINE")
