"""Builds the oracle fixture for the Node tests: fixture.dxf + expected.json.

Run from the repo root (ezdxf comes from ./src):
    uv run --with numpy --with pyparsing --with typing_extensions \
        --with fonttools --with pyparsing python node/tests/make_fixtures.py
Both outputs are checked in; the Node suite never talks to Python.
"""
import hashlib
import io
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "src"))

import ezdxf
from ezdxf import bbox
from ezdxf.math import Vec2

HERE = Path(__file__).parent
SELECTORS = ['LINE', '*[layer=="Walls"]', 'CIRCLE ARC[layer=="Doors"]']


def build():
    doc = ezdxf.new("R2018")
    doc.layers.add("Walls", color=3, linetype="Continuous", lineweight=25)
    doc.layers.add("Doors", color=5)
    doc.linetypes.add("DASHED", [0.75, 0.5, -0.25], description="Dashed")
    doc.styles.add("Arial", font="Arial.ttf")
    doc.styles.get("Standard").dxf.font = "*monospace"  # portable text metrics
    doc.header["$INSUNITS"] = 4

    blk = doc.blocks.new("BOX", base_point=(0, 0, 0))
    blk.add_line((0, 0), (1, 0))

    msp = doc.modelspace()
    msp.add_line((0, 0), (10, 0), dxfattribs={"layer": "Walls"})
    msp.add_line((10, 0), (10, 5), dxfattribs={"layer": "Walls", "color": 1})
    msp.add_circle((5, 5), 2, dxfattribs={"layer": "Doors"})
    msp.add_arc((0, 0), 3, 10, 90, dxfattribs={"layer": "Doors"})
    msp.add_point((4, 5), dxfattribs={"layer": "Walls"})
    msp.add_ellipse((0, 10), (4, 0, 0), 0.5)
    msp.add_text("hello", height=2.5, dxfattribs={"insert": (1, 2), "layer": "Walls"})
    msp.add_mtext("multi", dxfattribs={"insert": (3, 4), "char_height": 1.5, "layer": "Walls"})
    msp.add_lwpolyline([(0, 0), (4, 0), (4, 3)], close=True, dxfattribs={"layer": "Doors"})
    msp.add_spline(fit_points=[(0, 0, 0), (1, 1, 0), (2, 0, 0)])
    msp.add_blockref("BOX", (20, 20))
    msp.add_solid([(0, 0), (1, 0), (0, 1), (1, 1)])
    msp.add_trace([(0, 0), (1, 0), (0, 1), (1, 1)])
    msp.add_3dface([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)])

    paper = doc.layout("Layout1")
    paper.add_line((0, 0), (5, 5), dxfattribs={"layer": "Walls"})
    paper.add_circle((1, 1), 1)

    # builders live in their own layout so the extents expectations above stay untouched
    bl = doc.layouts.new("Builders")
    d1 = bl.add_linear_dim(base=(3, 2), p1=(0, 0), p2=(6, 0), dxfattribs={"layer": "Walls"})
    d1.render()
    d2 = bl.add_radius_dim(center=(0, 0), mpoint=(3, 4))
    d2.render()
    h = bl.add_hatch(color=2, dxfattribs={"layer": "Doors"})
    h.paths.add_polyline_path([(0, 0), (4, 0), (4, 3), (0, 3)], is_closed=True)
    ml = bl.add_multileader_mtext("Standard")
    ml.quick_leader("note", target=Vec2(5, 5), segment1=Vec2(4, 3))
    return doc


def view(e):
    attribs = {k: v for k, v in e.dxf.all_existing_dxf_attribs().items() if k != "handle"}
    if e.dxftype() == "LWPOLYLINE":
        attribs["points"] = [list(p) for p in e.get_points("xyseb")]
    if e.dxftype() == "MTEXT":
        attribs["text"] = e.text
    return {"dxftype": e.dxftype(), "handle": e.dxf.handle, "attribs": attribs}


def plain(v):
    return json.loads(json.dumps(v, default=lambda o: list(o) if hasattr(o, "__iter__") else str(o)))


def box(b):
    return {"min": list(b.extmin), "max": list(b.extmax)}


def fixed_meta_roundtrip():
    """Oracle bytes of fixture.dxf loaded and written again, with the constant
    timestamps/GUIDs of `write_fixed_meta_data_for_testing` (real saves stamp
    wall-clock times, so only this form can be compared byte for byte)."""
    ezdxf.options.write_fixed_meta_data_for_testing = True
    try:
        out = io.StringIO()
        ezdxf.readfile(HERE / "fixture.dxf").write(out)
    finally:
        ezdxf.options.write_fixed_meta_data_for_testing = False
    return out.getvalue()


def main():
    doc = build()
    text_io = __import__("io").StringIO()
    doc.write(text_io)
    text = text_io.getvalue()
    (HERE / "fixture.dxf").write_text(text, encoding="utf-8", newline="")
    (HERE / "roundtrip.dxf").write_text(fixed_meta_roundtrip(), encoding="utf-8", newline="")

    msp, paper = doc.modelspace(), doc.layout("Layout1")
    types = lambda layout: [e.dxftype() for e in layout]
    expected = {
        "layouts": [l.name for l in doc.layouts],
        "modelspace": [view(e) for e in msp],
        "paper": [view(e) for e in paper],
        "block_box_types": types(doc.blocks.get("BOX")),
        "query": {s: [view(e) for e in msp.query(s)] for s in SELECTORS},
        "extents": {
            "Model": box(bbox.extents(msp)),
            "Layout1": box(bbox.extents(paper)),
        },
        "extents_per_type": {
            e.dxftype(): box(bbox.extents([e])) for e in msp
        },
        "header": {k: plain(doc.header[k]) for k in ["$ACADVER", "$INSUNITS"]},
        "layers": {n: {k: v for k, v in doc.layers.get(n).dxf.all_existing_dxf_attribs().items() if k in ("name", "color", "linetype", "lineweight")} for n in ("Walls", "Doors")},
        "builders": {"layout": "Builders", "entities": [view(e) for e in doc.layout("Builders")]},
        "layer_names": [l.dxf.name for l in doc.layers],
        "linetype": {"name": "DASHED", "description": doc.linetypes.get("DASHED").dxf.description},
        "style": {"name": "Arial", "font": doc.styles.get("Arial").dxf.font},
        "roundtrip_sha256": hashlib.sha256(fixed_meta_roundtrip().encode("utf-8")).hexdigest(),
        "fixture_sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
    }
    (HERE / "expected.json").write_text(json.dumps(plain(expected), indent=1) + "\n")
    print("wrote", len(text), "bytes;", {k: len(v) for k, v in expected["query"].items()})


if __name__ == "__main__":
    main()
