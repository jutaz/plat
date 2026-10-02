# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document-dependent entity audit paths (MESH.audit, upstream
test_228_mesh); Python is the oracle."""
from __future__ import annotations

import pytest
import ezdxf
from ezdxf.audit import Auditor

from ._bridge import run_rust_runner

V = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
F = [[0, 1, 2, 3]]
E = [[0, 1], [1, 2], [2, 3]]

CASES = {
    "ok": dict(vertices=V, faces=F, edges=E, creases=[0.5, 1.0, 2.0]),
    "too_few_creases": dict(vertices=V, faces=F, edges=E, creases=[0.5]),
    "too_many_creases": dict(vertices=V, faces=F, edges=E[:1], creases=[0.5, 1.0, 2.0]),
    "no_edges_creases": dict(vertices=V, faces=F, edges=[], creases=[1.0]),
    "no_vertices": dict(vertices=[], faces=F, edges=[], creases=[]),
    "no_faces": dict(vertices=V, faces=[], edges=[], creases=[]),
    "empty": dict(vertices=[], faces=[], edges=[], creases=[1.0]),
}


def oracle(version, d):
    doc = ezdxf.new(version)
    mesh = doc.modelspace().new_entity("MESH", {})
    mesh.vertices = [tuple(v) for v in d["vertices"]]
    mesh.faces = [list(f) for f in d["faces"]]
    mesh.edges = [tuple(e) for e in d["edges"]]
    mesh.creases = list(d["creases"])
    auditor = Auditor(doc)
    mesh.audit(auditor)
    auditor.empty_trashcan()
    alive = mesh.is_alive
    return {
        "alive": alive,
        "creases": [float(c) for c in mesh.creases] if alive else [],
        "fixes": [[e.code, e.message] for e in auditor.fixes],
        "errors": [[e.code, e.message] for e in auditor.errors],
    }


def oracle_entity(version, dxftype, vertices):
    doc = ezdxf.new(version)
    e = doc.modelspace().new_entity(dxftype, {})
    if dxftype == "LEADER":
        e.vertices = [tuple(v) for v in vertices]
    if dxftype == "ATTRIB" and vertices == "tag":
        e.dxf.tag = "T"
    auditor = Auditor(doc)
    e.audit(auditor)
    auditor.empty_trashcan()
    return {
        "alive": e.is_alive,
        "fixes": [[x.code, x.message] for x in auditor.fixes],
        "errors": [[x.code, x.message] for x in auditor.errors],
    }


ENTITY_CASES = {
    "attrib_no_tag": ("ATTRIB", None),
    "attdef_no_tag": ("ATTDEF", None),
    "attrib_tag": ("ATTRIB", "tag"),
    "leader_0": ("LEADER", []),
    "leader_1": ("LEADER", [[0, 0, 0]]),
    "leader_2": ("LEADER", [[0, 0, 0], [1, 1, 0]]),
}


@pytest.mark.parametrize("version", ["R2000", "R2007"])
def test_attrib_leader_audit(version, tmp_path):
    cases = [
        {"id": k, "op": "entity", "version": version, "dxftype": t, "vertices": v}
        for k, (t, v) in ENTITY_CASES.items()
    ]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "entity_audit_runner")
    for key, (t, v) in ENTITY_CASES.items():
        assert "ok" in results[key], (key, results[key])
        assert results[key]["ok"] == oracle_entity(version, t, v), key


@pytest.mark.parametrize("version", ["R2000", "R2007"])
def test_mesh_audit(version, tmp_path):
    cases = [{"id": k, "version": version, "data": d} for k, d in CASES.items()]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "entity_audit_runner")
    for key, d in CASES.items():
        assert "ok" in results[key], (key, results[key])
        want = oracle(version, d)
        got = results[key]["ok"]
        if not want["alive"]:
            got["creases"] = []
        assert got == want, key
