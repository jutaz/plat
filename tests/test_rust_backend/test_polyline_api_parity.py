# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: POLYLINE / POLYMESH / POLYFACE API (upstream tests 210 and 218).

Python `Polyline` (+ `Polymesh`, `Polyface`) on a `VirtualLayout` is the
oracle: vertex creation and propagation, list-like vertex access, mesh
vertex access, polyface building, `DXFVertex.format`, export markers,
transform and `points_in_wcs`.
"""

from __future__ import annotations

from ezdxf.layouts import VirtualLayout
from ezdxf.lldxf.const import DXF12, DXF2000
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.entities.polyline import DXFVertex, vertex_attribs
from ezdxf.math import Matrix44

from ._bridge import assert_parity
from ._tags import freeze_tags
from .test_polyline_parity import (
    ACDBPOLYLINE_ATTRS,
    ENTITY_ATTRS,
    freeze,
    merged_polyline_group_codes,
    merged_vertex_group_codes,
    polyline_schema,
    vertex_schema,
)

PKG = "dxf-entity"
BIN = "poly_viewport_runner"

VERTEX_DUMP = [
    "layer", "linetype", "flags", "location", "start_width", "end_width", "bulge",
    "color", "paperspace", "tangent", "vtx0", "vtx1", "vtx2", "vtx3",
    "vertex_identifier", "lineweight", "ltscale",
]
VERTEX_ATTRS = [
    "location", "start_width", "end_width", "bulge", "flags", "tangent",
    "vtx0", "vtx1", "vtx2", "vtx3", "vertex_identifier",
]
ACDBVERTEX_EXTRA = ["vtx0", "vtx1", "vtx2", "vtx3", "vertex_identifier"]
VERTEXNAMES = ("vtx0", "vtx1", "vtx2", "vtx3")


def full_vertex_schema() -> dict:
    from ezdxf.entities.dxfentity import DXFAttributes, base_class
    from ezdxf.entities.dxfgfx import acdb_entity
    from ezdxf.entities.polyline import acdb_vertex
    import ezdxf.entities.polyline as pm

    defs = DXFAttributes(base_class, acdb_entity, acdb_vertex)
    schema = vertex_schema()
    for name in ACDBVERTEX_EXTRA + ["lineweight", "ltscale", "color"]:
        if name in schema:
            continue
        a = defs.get(name)
        assert a is not None, name
        fixer = a.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer_kind, fixer_kind
        )
        v = a.validator
        schema[name] = {
            "code": a.code,
            "default": freeze(a.default),
            "optional": bool(a.optional),
            "xtype": None if a.xtype is None else a.xtype.name,
            "validator": None if v is None else getattr(v, "__name__", None),
            "fixer": fixer_kind,
            "dxfversion": a.dxfversion,
        }
    return schema


def dump_vertex(v: DXFVertex) -> dict:
    out = {}
    for name in VERTEX_DUMP:
        if v.dxf.hasattr(name):
            out[name] = freeze(v.dxf.get(name))
    out["is_2d_polyline_vertex"] = bool(v.is_2d_polyline_vertex)
    out["is_3d_polyline_vertex"] = bool(v.is_3d_polyline_vertex)
    out["is_polygon_mesh_vertex"] = bool(v.is_polygon_mesh_vertex)
    out["is_poly_face_mesh_vertex"] = bool(v.is_poly_face_mesh_vertex)
    out["is_face_record"] = bool(v.is_face_record)
    return out


def make(spec):
    layout = VirtualLayout()
    kind = spec["kind"]
    attribs = dict(spec.get("dxfattribs") or {})
    if kind == "polyline2d":
        return layout.add_polyline2d(
            spec.get("points", []), spec.get("format"),
            close=spec.get("close", False), dxfattribs=attribs,
        )
    if kind == "polyline3d":
        return layout.add_polyline3d(
            spec.get("points", []), close=spec.get("close", False), dxfattribs=attribs
        )
    if kind == "polymesh":
        return layout.add_polymesh(tuple(spec.get("size", (3, 3))), dxfattribs=attribs)
    if kind == "polyface":
        return layout.add_polyface(dxfattribs=attribs)
    raise AssertionError(kind)


def py_slice(step):
    return slice(step.get("start"), step.get("stop"))


def run_py_step(p, step):
    op = step["op"]
    attribs = step.get("dxfattribs")
    if op == "state":
        return {
            "flags": p.dxf.flags, "mode": p.get_mode(),
            "is_2d_polyline": p.is_2d_polyline, "is_3d_polyline": p.is_3d_polyline,
            "is_polygon_mesh": p.is_polygon_mesh, "is_poly_face_mesh": p.is_poly_face_mesh,
            "is_closed": p.is_closed, "is_m_closed": p.is_m_closed,
            "is_n_closed": p.is_n_closed, "has_arc": p.has_arc, "has_width": p.has_width,
            "len": len(p), "m_count": p.dxf.m_count, "n_count": p.dxf.n_count,
            "vertex_flags": p.get_vertex_flags(),
        }
    if op == "vertices":
        return [dump_vertex(v) for v in p.vertices]
    if op == "points":
        return [freeze(x) for x in list(p.points())[py_slice(step)]]
    if op == "points_wcs":
        return [freeze(x) for x in p.points_in_wcs()]
    if op == "append_vertices":
        p.append_vertices(step["points"], dxfattribs=attribs)
        return None
    if op == "append_formatted":
        p.append_formatted_vertices(step["points"], format=step.get("format", "xy"), dxfattribs=attribs)
        return None
    if op == "append_vertex":
        p.append_vertex(step["point"], dxfattribs=attribs)
        return None
    if op == "insert_vertices":
        p.insert_vertices(step["pos"], step["points"], dxfattribs=attribs)
        return None
    if op == "get_vertex":
        return dump_vertex(p.vertices[step["index"]])
    if op == "slice_vertices":
        return [dump_vertex(v) for v in p.vertices[py_slice(step)]]
    if op == "del_vertex":
        del p.vertices[step["index"]]
        return None
    if op == "del_slice":
        del p.vertices[py_slice(step)]
        return None
    if op == "set_attr":
        setattr(p.dxf, step["key"], step["value"])
        return None
    if op == "m_close":
        p.m_close(step.get("status", True))
        return None
    if op == "n_close":
        p.n_close(step.get("status", True))
        return None
    if op == "close":
        p.close(step.get("m", True), step.get("n", False))
        return None
    if op == "cast_class":
        return type(p.cast()).__name__ if hasattr(p, "cast") else type(p).__name__
    if op == "set_mesh_vertex":
        p.set_mesh_vertex(tuple(step["pos"]), step["point"], dxfattribs=attribs)
        return None
    if op == "get_mesh_vertex":
        return dump_vertex(p.get_mesh_vertex(tuple(step["pos"])))
    if op == "cache_get":
        return freeze(p.get_mesh_vertex_cache()[tuple(step["pos"])])
    if op == "cache_set":
        p.get_mesh_vertex_cache()[tuple(step["pos"])] = step["location"]
        return None
    if op == "append_face":
        p.append_face(step["face"], dxfattribs=attribs)
        return None
    if op == "append_faces":
        p.append_faces(step["faces"], dxfattribs=attribs)
        return None
    if op == "optimize":
        p.optimize(step.get("precision", 6))
        return None
    if op == "faces":
        return [[dump_vertex(v) for v in face] for face in p.faces()]
    if op == "indexed_faces":
        vertices, faces = p.indexed_faces()
        return {
            "vertices": [dump_vertex(v) for v in vertices],
            "faces": [
                {
                    "indices": list(f.indices), "len": len(f),
                    "points": [freeze(x) for x in f.points()],
                    "record": dump_vertex(f.face_record),
                }
                for f in faces
            ],
        }
    if op in ("face_edge_visible", "face_vertex"):
        _, faces = p.indexed_faces()
        face = list(faces)[step["face"]]
        if op == "face_vertex":
            return dump_vertex(face[step["pos"]])
        return face.is_edge_visible(step["pos"])
    if op == "format":
        return [freeze(x) for x in p.vertices[step["index"]].format(step["format"])]
    if op == "vertex_attribs":
        return {k: freeze(v) for k, v in vertex_attribs(step["data"], step.get("format", "xyseb")).items()}
    if op == "export":
        c = TagCollector(dxfversion=step.get("writer_version", DXF12), optional=True)
        p.export_dxf(c)
        return freeze_tags(c.tags)
    if op == "transform":
        p.transform(Matrix44(step["matrix"]))
        return {
            "vertices": [dump_vertex(v) for v in p.vertices],
            "elevation": freeze(p.dxf.elevation),
            "extrusion": freeze(p.dxf.extrusion),
            "thickness": p.dxf.thickness,
        }
    raise AssertionError(op)


def py_case(case):
    try:
        p = make(case["create"])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    out = []
    for step in case["steps"]:
        try:
            out.append({"ok": run_py_step(p, step)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


def flat(m):
    return [x for row in m.rows() for x in row]


SQUARE = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
CUBE_FACES = [
    [(0, 0, 0), (0, 1, 0), (1, 1, 0), (1, 0, 0)],
    [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)],
    [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)],
    [(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)],
    [(1, 1, 0), (0, 1, 0), (0, 1, 1), (1, 1, 1)],
    [(0, 1, 0), (0, 0, 0), (0, 0, 1), (0, 1, 1)],
]
S = [{"op": "state"}, {"op": "vertices"}]


def case(id_, create, steps):
    return {"id": id_, "ty": "poly", "create": create, "steps": steps}


CASES = [
    case("2d-create", {"kind": "polyline2d", "points": [(0, 0), (3, 0), (3, 4)], "dxfattribs": {"layer": "L", "linetype": "DASHED"}}, S + [{"op": "points"}, {"op": "points_wcs"}]),
    case("2d-closed-format", {"kind": "polyline2d", "points": [(0, 0, 1, 2, 0.5), (3, 0, 0, 0, 0)], "format": "xyseb", "close": True}, S + [{"op": "format", "index": 0, "format": "xyseb"}]),
    case("2d-insert", {"kind": "polyline2d", "points": [(0, 0), (1, 1)]}, [
        {"op": "insert_vertices", "pos": 1, "points": [(5, 5), (6, 6)]},
        {"op": "insert_vertices", "pos": -1, "points": [(7, 7)], "dxfattribs": {"bulge": 1.0}},
        {"op": "points"}, {"op": "state"},
    ]),
    case("2d-delete-slice", {"kind": "polyline2d", "points": [(i, i) for i in range(6)]}, [
        {"op": "del_vertex", "index": 0}, {"op": "del_slice", "start": 1, "stop": 3},
        {"op": "del_vertex", "index": -1}, {"op": "points"},
        {"op": "slice_vertices", "start": 0, "stop": 1}, {"op": "get_vertex", "index": 10},
        {"op": "get_vertex", "index": -1},
    ]),
    case("2d-append", {"kind": "polyline2d", "points": []}, [
        {"op": "append_vertex", "point": (1, 2), "dxfattribs": {"start_width": 1.0, "flags": 8}},
        {"op": "append_formatted", "points": [(1, 2, 3)], "format": "xys"},
        {"op": "append_formatted", "points": [(1, 2, 3)], "format": "q"},
        {"op": "vertices"}, {"op": "state"},
    ]),
    case("2d-layer-propagation", {"kind": "polyline2d", "points": [(0, 0), (1, 1)]}, [
        {"op": "set_attr", "key": "layer", "value": "NEW"},
        {"op": "set_attr", "key": "linetype", "value": "CENTER"},
        {"op": "vertices"},
    ]),
    case("2d-wcs", {"kind": "polyline2d", "points": [(1, 0), (0, 1)], "dxfattribs": {"extrusion": (0, 0, -1), "elevation": (0, 0, 2)}}, [{"op": "points_wcs"}, {"op": "points"}]),
    case("2d-elevation-only", {"kind": "polyline2d", "points": [(1, 0), (0, 1)], "dxfattribs": {"elevation": (0, 0, 3)}}, [{"op": "points_wcs"}]),
    case("2d-has-arc-width", {"kind": "polyline2d", "points": [(0, 0), (1, 1)], "dxfattribs": {"default_start_width": 0.5}}, [{"op": "state"}]),
    case("3d-create", {"kind": "polyline3d", "points": [(0, 0, 1), (1, 2, 3)], "close": True}, S + [{"op": "points_wcs"}, {"op": "cast_class"}]),
    case("3d-transform", {"kind": "polyline3d", "points": [(0, 0, 1), (1, 2, 3)]}, [
        {"op": "transform", "matrix": flat(Matrix44.translate(1, 2, 3))},
        {"op": "transform", "matrix": flat(Matrix44.z_rotate(1.2))},
    ]),
    case("2d-transform", {"kind": "polyline2d", "points": [(0, 0), (1, 2)], "dxfattribs": {"thickness": 2.0, "default_start_width": 1.0}}, [
        {"op": "transform", "matrix": flat(Matrix44.scale(2, 2, 2) @ Matrix44.translate(1, 2, 3))},
    ]),
    case("2d-export", {"kind": "polyline2d", "points": [(0, 0), (1, 1)], "dxfattribs": {"layer": "L"}}, [
        {"op": "export", "writer_version": DXF12}, {"op": "export", "writer_version": DXF2000},
    ]),
    case("3d-export", {"kind": "polyline3d", "points": [(0, 0, 1)]}, [{"op": "export", "writer_version": DXF2000}]),
    case("mesh-create", {"kind": "polymesh", "size": (3, 4)}, S + [{"op": "cast_class"}, {"op": "export", "writer_version": DXF2000}]),
    case("mesh-clamp", {"kind": "polymesh", "size": (0, 1)}, [{"op": "state"}]),
    case("mesh-close", {"kind": "polymesh", "size": (3, 3), "dxfattribs": {"m_close": True, "n_close": True}}, [
        {"op": "state"}, {"op": "n_close", "status": False}, {"op": "m_close", "status": False}, {"op": "state"},
    ]),
    case("mesh-set-get", {"kind": "polymesh", "size": (3, 3)}, [
        {"op": "set_mesh_vertex", "pos": (0, 0), "point": (1, 2, 3)},
        {"op": "set_mesh_vertex", "pos": (2, 1), "point": (4, 5, 6), "dxfattribs": {"color": 3}},
        {"op": "get_mesh_vertex", "pos": (0, 0)}, {"op": "get_mesh_vertex", "pos": (2, 1)},
        {"op": "get_mesh_vertex", "pos": (3, 0)}, {"op": "get_mesh_vertex", "pos": (0, -1)},
        {"op": "set_mesh_vertex", "pos": (5, 5), "point": (1, 1, 1)},
    ]),
    case("mesh-cache", {"kind": "polymesh", "size": (2, 3)}, [
        {"op": "cache_set", "pos": (1, 2), "location": (7, 8, 9)},
        {"op": "cache_get", "pos": (1, 2)}, {"op": "cache_get", "pos": (0, 0)},
        {"op": "cache_get", "pos": (2, 0)}, {"op": "cache_set", "pos": (0, 3), "location": (1, 1, 1)},
        {"op": "get_mesh_vertex", "pos": (1, 2)},
    ]),
    case("mesh-class-gating", {"kind": "polyline2d", "points": [(0, 0)]}, [
        {"op": "set_mesh_vertex", "pos": (0, 0), "point": (1, 1, 1)},
        {"op": "append_face", "face": SQUARE}, {"op": "get_mesh_vertex", "pos": (0, 0)},
    ]),
    case("face-create", {"kind": "polyface"}, S + [{"op": "cast_class"}]),
    case("face-add", {"kind": "polyface"}, [
        {"op": "append_face", "face": SQUARE}, {"op": "state"}, {"op": "vertices"},
        {"op": "faces"}, {"op": "indexed_faces"},
        {"op": "export", "writer_version": DXF2000},
    ]),
    case("face-dedup-color", {"kind": "polyface"}, [
        {"op": "append_face", "face": SQUARE, "dxfattribs": {"color": 1}},
        {"op": "append_face", "face": [(0, 0, 0), (1, 0, 0), (0.5, 0.5, 1)], "dxfattribs": {"color": 2}},
        {"op": "state"}, {"op": "indexed_faces"},
    ]),
    case("face-triangle", {"kind": "polyface", "dxfattribs": {"layer": "F"}}, [
        {"op": "append_face", "face": [(0, 0, 0), (1, 0, 0), (1, 1, 0)]}, {"op": "faces"},
    ]),
    case("face-cube", {"kind": "polyface"}, [
        {"op": "append_faces", "faces": CUBE_FACES}, {"op": "state"},
        {"op": "optimize"}, {"op": "state"}, {"op": "indexed_faces"},
        {"op": "optimize", "precision": 2}, {"op": "state"},
    ]),
    case("face-edge-visible", {"kind": "polyface"}, [
        {"op": "append_face", "face": [(0, 0, 0), (1, 0, 0), (1, 1, 0)]},
        {"op": "face_edge_visible", "face": 0, "pos": 0},
        {"op": "face_edge_visible", "face": 0, "pos": 3},
        {"op": "face_edge_visible", "face": 0, "pos": 4},
        {"op": "face_vertex", "face": 0, "pos": 1},
        {"op": "face_vertex", "face": 0, "pos": 5},
        {"op": "face_vertex", "face": 3, "pos": 0},
    ]),
    case("face-on-polymesh", {"kind": "polymesh", "size": (2, 2)}, [{"op": "append_face", "face": SQUARE}, {"op": "faces"}]),
    case("vertex-attribs", {"kind": "polyline2d", "points": []}, [
        {"op": "vertex_attribs", "data": [1, 2, 0.5, 0.6, 1.0], "format": "xyseb"},
        {"op": "vertex_attribs", "data": [(1, 2, 3), 0.5], "format": "vb"},
        {"op": "vertex_attribs", "data": [1, 2], "format": "XY"},
    ]),
    case("bad-create-attr", {"kind": "polyline2d", "points": [(0, 0)], "dxfattribs": {"bogus": 1}}, [{"op": "state"}]),
]


def payload(c):
    schema = polyline_schema()
    return {
        **c,
        "dxftype": "POLYLINE",
        "schema": schema,
        "vertex_schema": full_vertex_schema(),
        "mapping": {str(k): v for k, v in merged_polyline_group_codes.items()},
        "vertex_mapping": {str(k): v for k, v in merged_vertex_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDb2dPolyline", "attrs": ACDBPOLYLINE_ATTRS},
        ],
        "vertex_subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbVertex", "attrs": VERTEX_ATTRS},
        ],
    }


def test_rust_polyline_api_matches_python_oracle(tmp_path):
    by_id = {c["id"]: c for c in CASES}
    assert_parity(
        [payload(c) for c in CASES],
        lambda c: py_case(by_id[c["id"]]),
        tmp_path, PKG, BIN,
    )
