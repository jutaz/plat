# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.addons.dxf2code` (upstream test_803_entities_to_code.py).

Each case builds a document with ezdxf, writes it to DXF text and ships that
text to both sides: the oracle reloads it with `ezdxf.read`, the Rust runner
with `Drawing::load`. The generated source text is compared bit for bit
together with the sorted `imports`, `layers`, `linetypes`, `styles`,
`dimstyles` and `blocks` sets.

Not ported: `Code.black_code_str` / `black()` (external formatter).
"""

from __future__ import annotations

import io

import ezdxf
from ezdxf.addons import dxf2code

from ._bridge import assert_parity

VERSION = "R2010"


def _modelspace(doc, ignore=None):
    return list(doc.modelspace())


def _build_entities():
    doc = ezdxf.new(VERSION)
    doc.layers.add("A")
    doc.styles.add("Mono", font="mono.ttf")
    doc.blocks.new("BLK")
    msp = doc.modelspace()
    msp.add_line((1, 2), (3, 4), dxfattribs={"layer": "A", "color": 3})
    msp.add_point((1, 2, 3))
    msp.add_circle((1, 2), 3.5, dxfattribs={"linetype": "DASHED"})
    msp.add_arc((0, 0), 2, 15, 180)
    msp.add_text('te"xt\u00e4', height=2, dxfattribs={"style": "Mono"})
    msp.add_solid([(0, 0), (1, 0), (1, 1), (0, 1)])
    msp.add_trace([(0, 0), (1, 0), (1, 1), (0, 1)])
    msp.add_3dface([(0, 0), (1, 0), (1, 1), (0, 1)])
    msp.add_ellipse((0, 0), (2, 0), 0.5, 0.1, 3)
    msp.add_shape("SH", (1, 1), 2)
    ins = msp.add_blockref("BLK", (1, 1), dxfattribs={"layer": "A"})
    ins.add_attrib("TAG", "value", (2, 2))
    ins.add_attrib("TAG2", "v2", (3, 3))
    return doc


def _build_complex():
    doc = ezdxf.new(VERSION)
    msp = doc.modelspace()
    msp.add_attdef("T", (1, 2), "def", dxfattribs={"height": 1.5})
    mt = msp.new_entity("MTEXT", dxfattribs={"layer": "M"})
    mt.text = 'a\\Pb\nc"q'
    lw = msp.add_lwpolyline([(0, 0), (1, 1, 0.1, 0.2, 0.5), (3, 1)])
    sp = msp.add_spline(fit_points=[(0, 0, 0), (1, 1, 0), (2, 0, 0)])
    sp2 = msp.new_entity("SPLINE", dxfattribs={"degree": 2})
    sp2.control_points = [(0, 0, 0), (1, 1, 0), (2, 0, 0)]
    sp2.knots = [0, 0, 0, 1, 1, 1]
    sp2.weights = [1, 2, 1]
    pl = msp.add_polyline3d([(0, 0, 0), (1, 1, 1), (2, 0, 5)])
    pl2 = msp.add_polyline2d([(0, 0), (1, 1), (2, 0)], format="xyb")
    msp.add_leader([(0, 0), (1, 1), (2, 1)])
    mesh = msp.new_entity("MESH", dxfattribs={"layer": "M"})
    mesh.vertices = [(0, 0, 0), (1, 0, 0), (1, 1, 0)]
    mesh.edges = [(0, 1), (1, 2)]
    mesh.faces = [(0, 1, 2)]
    mesh.creases = [0.5, 1.0]
    return doc


def _build_hatch():
    doc = ezdxf.new(VERSION)
    msp = doc.modelspace()
    h = msp.new_entity("HATCH", dxfattribs={"layer": "H", "color": 3})
    h.set_seed_points([(1.0, 2.0), (3.5, 4.0)])
    h.set_pattern_definition(
        [[45, (0, 0), (1, 1), [0.5, -0.5]], [90, (0.5, 0.5), (1, 0), []]]
    )
    h.set_gradient((1, 2, 3), (250, 251, 252), rotation=30.0)
    h.paths.add_polyline_path(
        [(0, 0), (10, 0, 0.5), (10, 10)], is_closed=True, flags=3
    )
    ep = h.paths.add_edge_path(flags=1)
    ep.add_line((0, 0), (5, 5))
    ep.add_arc((1, 1), 2.0, 0, 90, ccw=False)
    ep.add_ellipse((1, 1), (2, 0), 0.5, 0, 180, ccw=True)
    ep.add_spline(
        fit_points=[(0, 0), (1, 1)],
        control_points=[(0, 0), (1, 1), (2, 0)],
        knot_values=[0, 0, 1, 1],
        weights=[1, 1, 1],
        degree=2,
        periodic=0,
        start_tangent=(1, 0),
        end_tangent=(0, 1),
    )
    ep.add_spline(control_points=[(0, 0), (1, 1), (2, 0)], degree=2)
    solid = msp.add_hatch(color=2)
    solid.paths.add_polyline_path([(0, 0), (1, 0), (1, 1)], is_closed=False)
    return doc


def _build_tables():
    doc = ezdxf.new(VERSION)
    doc.layers.add("Lay", color=5, linetype="DASHED", lineweight=35)
    doc.layers.add("Other", plot=False)
    doc.styles.add("Mono", font="mono.ttf")
    doc.linetypes.add("Custom", pattern=[1.0, 0.5, -0.5], description="a \"desc\"")
    doc.dimstyles.new("DS", dxfattribs={"dimtxt": 1.5, "dimexe": 0.5})
    doc.appids.add("MYAPP")
    return doc


def _build_block():
    doc = ezdxf.new(VERSION)
    blk = doc.blocks.new("TB", base_point=(1, 2), dxfattribs={"layer": "A"})
    blk.add_line((0, 0), (1, 1))
    blk.add_circle((1, 1), 2)
    blk.add_text("hi", height=1)
    blk.add_blockref("OTHER", (0, 0))
    return doc


BUILDERS = {
    "entities": _build_entities,
    "complex": _build_complex,
    "hatch": _build_hatch,
    "tables": _build_tables,
    "block": _build_block,
}


def _dxf(name):
    doc = BUILDERS[name]()
    out = io.StringIO()
    doc.write(out)
    return out.getvalue()


def _case(cid, builder, kind, **kw):
    return {"suite": "dxf2code", "id": cid, "dxf": _dxf(builder), "kind": kind, **kw}


CASES = [
    _case("entities", "entities", "entities", layout="layout"),
    _case("entities_layout_name", "entities", "entities", layout="msp"),
    _case("entities_ignore", "entities", "entities", layout="layout", ignore=["LINE", "ELLIPSE", "INSERT"]),
    _case("complex", "complex", "entities", layout="layout"),
    _case("complex_ignore", "complex", "entities", layout="layout", ignore=["MTEXT", "MESH"]),
    _case("hatch", "hatch", "entities", layout="layout"),
    _case("table_layers", "tables", "table", table="layers"),
    _case("table_linetypes", "tables", "table", table="linetypes"),
    _case("table_styles", "tables", "table", table="styles"),
    _case("table_dimstyles", "tables", "table", table="dimstyles"),
    _case("table_appids", "tables", "table", table="appids"),
    _case("block", "block", "block", block="TB"),
    _case("block_ignore", "block", "block", block="TB", ignore=["CIRCLE"]),
]


def oracle_case(case):
    doc = ezdxf.read(io.StringIO(case["dxf"]))
    ignore = case.get("ignore")
    kind = case["kind"]
    if kind == "entities":
        code = dxf2code.entities_to_code(
            doc.modelspace(), layout=case["layout"], ignore=ignore
        )
    elif kind == "block":
        code = dxf2code.block_to_code(doc.blocks.get(case["block"]), ignore=ignore)
    else:
        code = dxf2code.table_entries_to_code(getattr(doc, case["table"]))
    return {
        "ok": {
            "code": str(code),
            "imports": sorted(code.imports),
            "layers": sorted(code.layers),
            "linetypes": sorted(code.linetypes),
            "styles": sorted(code.styles),
            "dimstyles": sorted(code.dimstyles),
            "blocks": sorted(code.blocks),
        }
    }


def test_803_dxf2code(tmp_path):
    assert_parity(CASES, oracle_case, tmp_path, pkg="dxf-addons3", bin="addons3_runner")
