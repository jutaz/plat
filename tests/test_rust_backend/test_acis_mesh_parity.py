# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS mesh <-> body conversion (532) and AcisCache (545) against Rust.

``mesh_case`` builds a body from a mesh spec (cube / non-manifold cube / Menger
sponge / explicit vertices+faces) or loads SAT/SAB data and reports entity type
counts, the body transform, manifold flag, per-face ``double_sided``, vertex
``ref_count``, ``mesh_from_body`` (merged and per lump) and ``vertices_from_body``.
Floats are rounded to 9 digits. Loaded bodies are additionally converted
mesh -> body again.

``cache_case`` replays ``get_bodies`` calls: ``(len(bodies), len(cache))`` per step.
Python hash values are CPython specific, so ``hash_data`` is compared through its
equality relation (same hash <=> same key) between data pairs.

Empty-mesh ``body_from_mesh`` and the cache ``hits``/``misses`` counters are covered in
test_tools_gaps_parity.py. Not covered: ``from_dxf_entity`` (needs DXF entities).
"""

from __future__ import annotations

import importlib.util
from collections import Counter
from pathlib import Path

from ezdxf.acis import entities as E
from ezdxf.acis.api import AcisCache, body_from_mesh, mesh_from_body, vertices_from_body
from ezdxf.addons import MengerSponge
from ezdxf.math import Vec3
from ezdxf.render import MeshBuilder, forms

from ._bridge import assert_parity

_cp = Path(__file__).resolve().parent.parent / "test_05_tools" / "conftest.py"
_spec = importlib.util.spec_from_file_location("_acis_conftest_mesh", _cp)
_conf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_conf)
SAT = _conf.CUBE777_SAT_700
PRISM = _conf.PRISM
SAB = bytes(_conf.CUBE777_SAB_R2013)

TWO_TETS = {
    "vertices": [
        [0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1],
        [5, 5, 5], [6, 5, 5], [5, 6, 5], [5, 5, 6],
    ],
    "faces": [
        [0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2],
        [4, 6, 5], [4, 5, 7], [5, 6, 7], [4, 7, 6],
    ],
}
OPEN_QUAD = {"vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]], "faces": [[0, 1, 2, 3]]}
OFFSET_TRI = {"vertices": [[10, 0, 0], [11, 0, 0], [10, 1, 0]], "faces": [[0, 1, 2]]}
DEGENERATE = {"vertices": [[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0]], "faces": [[0, 1, 2], [0, 1, 3]]}

MESH_SPECS = {
    "cube_centered": {"cube": True},
    "cube_corner": {"cube": False},
    "cube_nonmanifold": {"cube": False, "dup_last": True},
    "menger1": {"menger": 1},
    "two_tets": TWO_TETS,
    "open_quad": OPEN_QUAD,
    "offset_tri": OFFSET_TRI,
    "degenerate": DEGENERATE,
    "sat_cube": {"sat": SAT},
    "sat_prism": {"sat": PRISM},
    "sab_cube": {"sab": SAB.hex()},
}

CACHE_ITEMS = {
    "sat_str": {"t": "str", "v": SAT},
    "sat_list": {"t": "list", "v": SAT.splitlines()},
    "sat_tuple": {"t": "tuple", "v": SAT.splitlines()},
    "prism": {"t": "str", "v": PRISM},
    "sab_bytes": {"t": "bytes", "v": SAB.hex()},
    "sab_bytearray": {"t": "bytearray", "v": SAB.hex()},
    "empty_list": {"t": "list", "v": []},
    "empty_str": {"t": "str", "v": ""},
    "empty_bytes": {"t": "bytes", "v": ""},
}
CACHE_STEPS = [
    ["sat_str"],
    ["sat_str", "sat_str"],
    ["sat_str", "sat_list", "sat_tuple"],
    ["empty_list", "empty_str", "empty_bytes"],
    ["empty_list", "sab_bytes", "sab_bytearray", "prism", "sat_str", "prism"],
    [],
]
HASH_PAIRS = [
    ("empty_str", "empty_bytes"), ("empty_str", "empty_list"), ("sat_list", "sat_tuple"),
    ("sat_str", "sat_list"), ("sab_bytes", "sab_bytearray"), ("sab_bytes", "sat_str"),
    ("sat_str", "prism"), ("empty_list", "empty_list"),
]


def r9(x):
    return round(float(x), 9) + 0.0


def p3(v):
    return [r9(v[0]), r9(v[1]), r9(v[2])]


def py_data(item):
    t, v = item["t"], item["v"]
    if t == "tuple":
        return tuple(v)
    if t == "bytes":
        return bytes.fromhex(v)
    if t == "bytearray":
        return bytearray.fromhex(v)
    return v


def py_mesh(spec):
    if "cube" in spec:
        m = forms.cube(center=spec["cube"])
        if spec.get("dup_last"):
            m.faces.append(m.faces[-1])
        return m
    if "menger" in spec:
        return MengerSponge(level=spec["menger"]).mesh()
    m = MeshBuilder()
    m.vertices = [Vec3(v) for v in spec["vertices"]]
    m.faces = [list(f) for f in spec["faces"]]
    return m


def reachable(root):
    seen, order, queue = {id(root)}, [root], [root]
    while queue:
        n = queue.pop(0)
        for s in n.entities():
            if id(s) not in seen:
                seen.add(id(s))
                order.append(s)
                queue.append(s)
    return order


def meshes_json(body, merge):
    out = []
    for m in mesh_from_body(body, merge_lumps=merge):
        faces = [[p3(v) for v in f] for f in m.faces_as_vertices()]
        out.append({"nv": len(m.vertices), "faces": faces})
    return out


def summary(body):
    ents = reachable(body)
    transform = None
    if not body.transform.is_none:
        transform = [r9(x) for x in body.transform.matrix]
    return {
        "counts": dict(Counter(e.type for e in ents)),
        "transform": transform,
        "manifold": all(len(e.partner_coedges()) <= 1 for e in ents if e.type == "coedge"),
        "double_sided": [e.double_sided for e in ents if e.type == "face"],
        "ref_counts": [e.ref_count for e in ents if e.type == "vertex"],
        "merged": meshes_json(body, True),
        "split": meshes_json(body, False),
        "vertices": [p3(v) for v in vertices_from_body(body)],
    }


def expected_mesh(spec):
    if "sat" in spec or "sab" in spec:
        data = spec["sat"] if "sat" in spec else bytes.fromhex(spec["sab"])
        body = E.load(data)[0]
        again = body_from_mesh(mesh_from_body(body)[0])
        return {"loaded": summary(body), "roundtrip": summary(again)}
    return summary(body_from_mesh(py_mesh(spec)))


def expected_cache(spec):
    if "pairs" in spec:
        return [
            AcisCache.hash_data(py_data(a)) == AcisCache.hash_data(py_data(b))
            for a, b in spec["pairs"]
        ]
    cache = AcisCache()
    out = []
    for item in spec["steps"]:
        out.append([len(cache.get_bodies(py_data(item))), len(cache)])
    return out


CASES = [
    {"id": f"mesh:{name}", "fn": "mesh_case", "args": [spec]} for name, spec in MESH_SPECS.items()
]
CASES += [
    {
        "id": f"cache:{i}",
        "fn": "cache_case",
        "args": [{"steps": [CACHE_ITEMS[k] for k in steps]}],
    }
    for i, steps in enumerate(CACHE_STEPS)
]
CASES.append(
    {
        "id": "hash:pairs",
        "fn": "cache_case",
        "args": [{"pairs": [[CACHE_ITEMS[a], CACHE_ITEMS[b]] for a, b in HASH_PAIRS]}],
    }
)


def test_acis_mesh_and_cache_parity(tmp_path):
    cases = {c["id"]: c for c in CASES}

    def expected(case):
        spec = case["args"][0]
        if case["fn"] == "mesh_case":
            return expected_mesh(spec)
        return expected_cache(spec)

    assert len(cases) == len(CASES)
    assert_parity(CASES, expected, tmp_path, "dxf-acis", "acis_runner")
