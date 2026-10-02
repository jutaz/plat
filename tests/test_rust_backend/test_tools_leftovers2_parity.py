# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: GfxAttribs document/entity glue (test_527); Python is the oracle."""
from __future__ import annotations

import ezdxf
from ezdxf.entities import factory
from ezdxf.gfxattribs import GfxAttribs, TRANSPARENCY_BYBLOCK

from ._bridge import run_rust_runner


def run(steps, tmp_path):
    cases = [{"id": "x", "version": "R2013", "steps": steps}]
    return run_rust_runner(cases, tmp_path, "dxf-doc", "misc_doc2_runner")["x"]["ok"]


def snap(g):
    return {
        "layer": g.layer,
        "color": g.color,
        "rgb": None if g.rgb is None else list(g.rgb),
        "linetype": g.linetype,
        "lineweight": g.lineweight,
        "transparency": g.transparency,
        "ltscale": g.ltscale,
        "str": str(g),
        "repr": repr(g),
        "items": [[k, v] for k, v in g.items()],
        "items_all": [[k, v] for k, v in g.items(default_values=True)],
    }


def test_load_header_defaults(tmp_path):
    got = run([{"op": "gfx_load_header"}], tmp_path)
    assert got[0] == {"ok": snap(GfxAttribs.load_from_header(ezdxf.new()))}


def test_write_back_header(tmp_path):
    doc = ezdxf.new()
    doc.layers.new("Test")
    doc.linetypes.new("SOLID")
    d = dict(layer="Test", color=1, linetype="SOLID", lineweight=50, ltscale=2)
    GfxAttribs(**d).write_to_header(doc)
    want = {k: doc.header[f"${k}"] for k in ("CLAYER", "CECOLOR", "CELTYPE", "CELWEIGHT", "CELTSCALE")}
    steps = [
        {"op": "new_layer", "name": "Test"},
        {"op": "new_linetype", "name": "SOLID"},
        {"op": "gfx_write_header", "attribs": d},
    ]
    assert run(steps, tmp_path)[2] == {"ok": want}


def test_write_header_skips_missing_layer_and_linetype(tmp_path):
    doc = ezdxf.new()
    d = dict(layer="Nope", color=3, linetype="NOPE", lineweight=25, ltscale=0.5)
    GfxAttribs(**d).write_to_header(doc)
    want = {k: doc.header[f"${k}"] for k in ("CLAYER", "CECOLOR", "CELTYPE", "CELWEIGHT", "CELTSCALE")}
    assert run([{"op": "gfx_write_header", "attribs": d}], tmp_path)[0] == {"ok": want}


def test_from_entity(tmp_path):
    attribs = GfxAttribs(
        layer="Test", color=3, rgb=(10, 20, 30), transparency=0.3019607843137255,
        linetype="SOLID", lineweight=50, ltscale=3.0,
    )
    line = factory.new("LINE", dict(attribs))
    want = snap(GfxAttribs.from_entity(line))
    steps = [
        {"op": "gfx_entity", "type": "LINE", "attribs": dict(attribs), "as": "l"},
        {"op": "gfx_from_entity", "ref": "l"},
    ]
    got = run(steps, tmp_path)[1]["ok"]
    assert got["layer"] == want["layer"] and got["color"] == want["color"]
    assert got["rgb"] == want["rgb"] and got["linetype"] == want["linetype"]
    assert got["transparency"] == want["transparency"] and got["ltscale"] == want["ltscale"]
    assert got["lineweight"] == want["lineweight"]


def test_update_dxf_attribs(tmp_path):
    attribs = GfxAttribs(
        layer="Test", color=3, rgb=(10, 20, 30), transparency=0.3019607843137255,
        linetype="SOLID", lineweight=50, ltscale=3.0,
    )
    line = factory.new("LINE")
    line.update_dxf_attribs(dict(attribs))
    want = {k: line.dxf.get(k) for k in ("layer", "color", "true_color", "transparency", "linetype", "lineweight", "ltscale")}
    steps = [
        {"op": "gfx_entity", "type": "LINE", "attribs": {}, "as": "l"},
        {"op": "update_from_gfx", "ref": "l", "attribs": dict(attribs)},
    ]
    assert run(steps, tmp_path)[1] == {"ok": want}


def test_update_transparency_by_block(tmp_path):
    attribs = GfxAttribs(transparency=TRANSPARENCY_BYBLOCK)
    line = factory.new("LINE")
    line.dxf.update(dict(attribs))
    steps = [
        {"op": "gfx_entity", "type": "LINE", "attribs": {}, "as": "l"},
        {"op": "update_from_gfx", "ref": "l", "attribs": dict(attribs)},
    ]
    got = run(steps, tmp_path)[1]["ok"]
    assert got["transparency"] == line.dxf.transparency


# ---- test_547: edgesmith chain builders + SPLINE is_closed_entity ----
from ezdxf import edgesmith as es  # noqa: E402
from ezdxf.entities import Spline  # noqa: E402
from ezdxf.math import fit_points_to_cad_cv  # noqa: E402

from .test_edgesmith_parity import CHAINS, arc, line, make_edges  # noqa: E402
from ._bridge import assert_parity  # noqa: E402

SPLINES = {
    "closed": [(0, 0), (10, 0), (10, 10), (0, 0)],
    "open": [(0, 0), (10, 0), (10, 10), (0, 10)],
    "empty": [],
}
CHAIN_CASES = dict(CHAINS)
CHAIN_CASES["arcs_only"] = [arc([0, 0], 1, 0, 90), arc([0, 0], 1, 90, 180, reversed=True)]
CHAIN_CASES["single_line"] = [line([0, 0], [1, 1])]
CHAIN_CASES = {k: v for k, v in CHAIN_CASES.items() if k in (
    "box", "box_rev", "arc_rev", "gap", "empty", "single_line", "arcs_only")}


def edge_json(e):
    if e.type == 1:
        return ["line", e.start.x, e.start.y, e.end.x, e.end.y]
    return ["arc", e.center.x, e.center.y, e.radius, e.start_angle, e.end_angle, e.ccw]


def chain_expected(case):
    try:
        ty = case["ty"]
        if ty == "spline_closed":
            spline = Spline()
            if case["fit_points"]:
                spline.apply_construction_tool(fit_points_to_cad_cv(case["fit_points"]))
            return {"ok": es.is_closed_entity(spline)}
        edges = make_edges(case["entities"])
        if ty == "polyline2d":
            pl = es.polyline2d_from_chain(edges)
            return {"ok": [[v.dxf.location.x, v.dxf.location.y, v.dxf.bulge] for v in pl.vertices]}
        if ty == "polyline_path":
            p = es.polyline_path_from_chain(edges)
            return {"ok": {"vertices": [list(v) for v in p.vertices], "is_closed": p.is_closed,
                           "flags": p.path_type_flags}}
        if ty == "edge_path":
            p = es.edge_path_from_chain(edges)
            return {"ok": {"flags": p.path_type_flags, "edges": [edge_json(e) for e in p.edges]}}
        if ty == "path2d":
            p = es.path2d_from_chain(edges)
            return {"ok": {
                "commands": p.command_codes(),
                "vertices": [list(v) for v in p.control_vertices()],
                "start": list(p.start), "is_closed": p.is_closed,
                "has_curves": p.has_curves, "has_lines": p.has_lines}}
        raise AssertionError(ty)
    except Exception as exc:
        return {"error": type(exc).__name__}


def test_edgesmith_chain_builders_parity(tmp_path):
    cases = []
    for name, pts in SPLINES.items():
        cases.append({"id": f"spline:{name}", "ty": "spline_closed", "fit_points": pts})
    for k, ents in CHAIN_CASES.items():
        for ty in ("polyline2d", "polyline_path", "edge_path", "path2d"):
            cases.append({"id": f"{ty}:{k}", "ty": ty, "entities": ents})
    for c in cases:
        c["lane"] = "edge_chain"
    assert_parity(cases, chain_expected, tmp_path, pkg="dxf-select", bin="select_runner")
