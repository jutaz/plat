# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `MeshBuilder.render_3dsolid` (test_703) through the acis_doc_runner.

The mesh becomes an ACIS body (`body_from_mesh`) that is exported into a 3DSOLID
of a document (SAT for < R2013, SAB for >= R2013); SAT lines / SAB bytes and the
error shape are compared with the oracle. The creation date is pinned like in
test_acis_doc_parity.
"""

from __future__ import annotations

from datetime import datetime

import ezdxf
from ezdxf.acis import api as acis, const, entities as E
from ezdxf.render import MeshBuilder, forms

from ._bridge import assert_parity
from .test_acis_doc_parity import DATE, js

TETRA = {
    "vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]],
    "faces": [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
}
OPEN = {"vertices": [[0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]], "faces": [[0, 1, 2, 3]]}


def render(spec, **kw):
    return {"op": "render_3dsolid", "as": "s", **spec, **kw}


CASES = []
for version in ("R2000", "R2007", "R2013", "R2018", "R12"):
    for name, spec in (("cube", {"cube": True}), ("cube_corner", {"cube": False}), ("tetra", TETRA), ("open", OPEN)):
        steps = [render(spec), {"op": "get_sat", "ref": "s"}, {"op": "get_sab", "ref": "s"}]
        CASES.append({"id": f"{name}:{version}", "version": version, "builder_id": const.EZDXF_BUILDER_ID, "date": DATE, "steps": steps})
CASES.append({
    "id": "attribs:R2000", "version": "R2000", "builder_id": const.EZDXF_BUILDER_ID, "date": DATE,
    "steps": [render({"cube": True}, dxfattribs={"layer": "mesh", "color": 3}),
              {"op": "get_dxf", "ref": "s", "key": "layer"}, {"op": "get_dxf", "ref": "s", "key": "color"}],
})


def mesh_of(step):
    if "cube" in step:
        return forms.cube(center=step["cube"])
    m = MeshBuilder()
    m.vertices = [tuple(v) for v in step["vertices"]]
    m.faces = [list(f) for f in step["faces"]]
    return m


def oracle_case(case):
    orig = E._setup_export_header

    def patched(version):
        header = orig(version)
        header.creation_date = datetime(*case["date"])
        return header

    E._setup_export_header = patched
    try:
        doc = ezdxf.new(case["version"])
        msp = doc.modelspace()
        names = {}
        out = []
        for step in case["steps"]:
            try:
                op = step["op"]
                if op == "render_3dsolid":
                    names[step["as"]] = mesh_of(step).render_3dsolid(msp, step.get("dxfattribs"))
                    out.append({"ok": None})
                elif op == "get_sat":
                    out.append({"ok": list(names[step["ref"]].sat)})
                elif op == "get_sab":
                    out.append({"ok": js(names[step["ref"]].sab)})
                else:
                    out.append({"ok": js(getattr(names[step["ref"]].dxf, step["key"]))})
            except Exception as e:
                out.append({"error": type(e).__name__})
        return {"ok": out}
    finally:
        E._setup_export_header = orig


def test_render_3dsolid_parity(tmp_path, monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)
    assert_parity(CASES, oracle_case, tmp_path, "dxf-doc", "acis_doc_runner")


# ---- LinearTrace.virtual_entities with a document (test_707) -------------------

STATIONS = [[[0, 0], 1, 1], [[1, 0], 0, 0]]
LONG = [[[0, 0], 1, 1], [[2, 0], 1, 1], [[2, 2], 1, 2]]


def trace_case(name, dxftype, stations, add, attribs=None):
    step = {"op": "trace_entities", "dxftype": dxftype, "stations": stations, "add": add}
    if attribs:
        step["dxfattribs"] = attribs
    return {"id": f"trace_{name}", "version": "R2000", "builder_id": "", "date": DATE, "steps": [step], "trace": True}


TRACE_CASES = [
    trace_case(f"{t.lower()}_{n}", t, st, a, {"layer": "TEST"})
    for t in ("SOLID", "TRACE", "3DFACE")
    for n, st, a in (("one", STATIONS, 1), ("three", LONG, 2), ("none", STATIONS, 0))
] + [trace_case("bad_type", "LINE", STATIONS, 1)]


def trace_oracle(case):
    from ezdxf.render.trace import LinearTrace

    doc = ezdxf.new(case["version"])
    msp = doc.modelspace()
    out = []
    for s in case["steps"]:
        try:
            t = LinearTrace()
            for st in s["stations"]:
                t.add_station(tuple(st[0]), st[1], st[2] if len(st) > 2 else None)
            ents = []
            for n, e in enumerate(t.virtual_entities(s["dxftype"], s.get("dxfattribs"), doc)):
                assert e.dxf.layer == "TEST"
                ents.append({"type": e.DXFTYPE, "in_db": e.dxf.handle in doc.entitydb})
                if n < s["add"]:
                    msp.add_entity(e)
            out.append({"ok": {"entities": ents, "msp_len": len(msp)}})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_trace_virtual_entities_parity(tmp_path):
    assert_parity(TRACE_CASES, trace_oracle, tmp_path, "dxf-doc", "acis_doc_runner")
