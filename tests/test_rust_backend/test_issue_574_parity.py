# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_issue_574_flattening_error.

All five upstream tests are ported as a chain where each step consumes the
*Rust* output of the previous step and is compared with the Python oracle:
LWPOLYLINE.virtual_entities() (entity_ops_runner) -> ARC.flattening(0.01)
(math_runner "arc") -> Ellipse.from_arc + Ellipse.flattening (math_runner),
LWPOLYLINE make_path (extents_runner) -> Path.flattening (path_runner), and
the standalone ELLIPSE fixture (start ~= end param) flattening.
Upstream only asserts `len(points) > 0`; here the points must be identical.
"""
from __future__ import annotations

import json

from ezdxf.entities import Ellipse, LWPolyline
from ezdxf.math import Vec3
from ezdxf.path import make_path

from ._bridge import run_rust_runner

MAX_SAGITTA = 0.01
LW_ATTRIBS = {
    "layer": "0", "linetype": "Continuous", "color": 0, "flags": 0,
    "const_width": 0.0, "elevation": 2.999999999999999e99, "extrusion": (0.0, 0.0, 1.0),
}
LW_POINTS = [
    (297888, 108770, 0.0, 0.0, 0.0512534542487669),
    (297930, 108335, 0.0, 0.0, 0.0),
]
ELLIPSE_ATTRIBS = {
    "center": (298998.9237372455, 105908.98587737791, 0.0218015606544459),
    "major_axis": (-2.005925505480262, 9.590684825374422e-13, 0.0),
    "ratio": 0.6052078628034204,
    "start_param": 7.898e-13,
    "end_param": 7.878142582740111e-13,
    "extrusion": (0.0, -0.0, 1.0),
}


def v3(p):
    p = Vec3(p)
    return [p.x, p.y, p.z]


def lw():
    e = LWPolyline.new(dxfattribs=dict(LW_ATTRIBS))
    e.set_points(LW_POINTS)
    return e


def one(cases, tmp_path, pkg, bin):
    return run_rust_runner(cases, tmp_path, pkg, bin)


def spec_of(e):
    d = e.dxf
    return [v3(d.center), v3(d.major_axis), v3(d.extrusion), d.ratio, d.start_param, d.end_param]


def ell_flat_case(i, spec):
    return {"id": i, "fn": "ellipse", "args": [spec, [], "flattening", [MAX_SAGITTA, 8]]}


def test_issue_574(tmp_path):
    # 1. virtual_entities
    py_arcs = [e for e in lw().virtual_entities() if e.dxftype() == "ARC"]
    assert py_arcs
    (tmp_path / "a").mkdir()
    rs = one(
        [{"id": "v", "ty": "virtual_lwpolyline", "attribs": json.loads(json.dumps(LW_ATTRIBS)),
          "points": [list(p) for p in LW_POINTS]}],
        tmp_path / "a", "dxf-entity", "entity_ops_runner",
    )
    rs_arcs = [e for e in rs["v"]["ok"] if e["type"] == "ARC"]
    assert len(rs_arcs) == len(py_arcs)

    # 2./3. ARC.flattening and Ellipse.from_arc(...).flattening, both on Rust-made arcs
    cases, want = [], {}
    for i, (pa, ra) in enumerate(zip(py_arcs, rs_arcs)):
        at = ra["attribs"]
        assert at["center"] == v3(pa.dxf.center)
        assert at["radius"] == pa.dxf.radius
        assert at["start_angle"] == pa.dxf.start_angle and at["end_angle"] == pa.dxf.end_angle
        cases.append({"id": f"arc{i}", "fn": "arc", "args": [
            [at["center"][:2], at["radius"], at["start_angle"], at["end_angle"]], [], "flattening", MAX_SAGITTA]})
        pts = list(pa.flattening(MAX_SAGITTA))
        assert pts
        want[f"arc{i}"] = [v3(p)[:2] for p in pts]

        cases.append({"id": f"efa{i}", "fn": "ellipse_from_arc", "args": [
            at["center"], at["radius"], at.get("extrusion", [0, 0, 1]), at["start_angle"], at["end_angle"]]})
        ell = Ellipse.from_arc(pa)
        want[f"efa{i}"] = spec_of(ell)
        cases.append(ell_flat_case(f"efl{i}", spec_of(ell)))
        epts = list(ell.flattening(MAX_SAGITTA))
        assert epts
        want[f"efl{i}"] = [v3(p) for p in epts]

    # 5. standalone ELLIPSE
    ell1 = Ellipse.new(dxfattribs=dict(ELLIPSE_ATTRIBS))
    cases.append(ell_flat_case("ell1", spec_of(ell1)))
    pts = list(ell1.flattening(MAX_SAGITTA))
    assert pts
    want["ell1"] = [v3(p) for p in pts]

    (tmp_path / "b").mkdir()
    got = one(cases, tmp_path / "b", "dxf-math", "math_runner")
    for k, w in want.items():
        g = got[k]
        if k.startswith("arc"):
            g = [list(p)[:2] for p in g]
        assert g == w, k

    # 4. make_path(LWPOLYLINE) + Path.flattening
    p = make_path(lw())
    spec = {"type": "LWPOLYLINE", "attribs": json.loads(json.dumps(LW_ATTRIBS)), "points": [list(x) for x in LW_POINTS]}
    (tmp_path / "c").mkdir()
    rp = one([{"id": "mp", "ty": "make_path", "entities": [spec]}], tmp_path / "c", "dxf-entity", "extents_runner")
    rust_path = rp["mp"]["ok"]
    assert rust_path == json.loads(json.dumps(_penc(p)))
    ops = []
    for c in rust_path["commands"]:
        name = {1: "line_to", 4: "move_to", 2: "curve3_to", 3: "curve4_to"}[c[0]]
        ops.append([name, *c[1:]])
    (tmp_path / "d").mkdir()
    rf = one([{"id": "pf", "fn": "path", "args": [rust_path["start"], ops + [["flattening", MAX_SAGITTA, 4]]]}],
             tmp_path / "d", "dxf-path", "path_runner")
    ppts = list(p.flattening(distance=MAX_SAGITTA))
    assert ppts
    assert rf["pf"]["out"][0] == [v3(q) for q in ppts]


def _penc(path):
    cmds = []
    for e in path.commands():
        t = int(e.type)
        if t in (1, 4):
            cmds.append([t, v3(e.end)])
        elif t == 2:
            cmds.append([t, v3(e.end), v3(e.ctrl)])
        else:
            cmds.append([t, v3(e.end), v3(e.ctrl1), v3(e.ctrl2)])
    return {"start": v3(path.start), "commands": cmds}
