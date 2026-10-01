# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.geo (test_813) against Rust.

Covers parse / _parse_polygon / _is_coordinate_sequence, __geo_interface__
rebuild (places rounding, 3D-if-any-z), GeoProxy iteration / filter / apply /
crs_to_wcs / wcs_to_crs / globe_to_map / map_to_globe, iter_features,
linear_ring / polygon_mapping / join_multi_single_type_mappings, mapping() and
collection() for DXF entity specs, dxf_entities() (compared as DXF attribute
dumps of the created entities), the WGS84 projections and dms2dd / dd2dms.

Not ported (oracle evidence only): none of geo.py is left out. Entities cross the
bridge as `{"type", "attribs", ...}` specs, so `mapping()` is limited to the
types the Rust `dxf-entity` extents port can construct: POINT, LINE, LWPOLYLINE,
POLYLINE, CIRCLE, ARC, ELLIPSE, SPLINE, SOLID, TRACE, 3DFACE, polyline-path
HATCH/MPOLYGON. Edge-path hatches have no Rust boundary-path converter
(`from_hatch_edge_path`), and the SPLINE fit-point branch is not part of the
spec format; both are not exercised.
"""

from __future__ import annotations

import copy

import pytest
from ezdxf.addons import geo
from ezdxf.entities import factory
from ezdxf.entities.polyline import DXFVertex
from ezdxf.math import Matrix44, Vec3

from ._bridge import run_rust_runner

CASES: list[dict] = []

EXTERIOR = [(0, 0), (10, 0), (10, 10), (0, 10), (0, 0)]
EXTERIOR_Z = [(0, 0, 1), (10, 0, 1), (10, 10, 1), (0, 10, 1), (0, 0, 1)]
HOLE1 = [(1, 1), (1, 2), (2, 2), (2, 1), (1, 1)]
HOLE2 = [(3, 3), (3, 4), (4, 4), (4, 3), (3, 3)]
POINT = {"type": "Point", "coordinates": (0, 0)}
POINT_Z = {"type": "Point", "coordinates": (0, 0, 1)}
LINE_STRING = {"type": "LineString", "coordinates": EXTERIOR}
LINE_STRING_Z = {"type": "LineString", "coordinates": EXTERIOR_Z}
POLYGON_0 = {"type": "Polygon", "coordinates": [EXTERIOR]}
POLYGON_0_Z = {"type": "Polygon", "coordinates": [EXTERIOR_Z]}
POLYGON_1 = {"type": "Polygon", "coordinates": [EXTERIOR, HOLE1]}
POLYGON_2 = {"type": "Polygon", "coordinates": [EXTERIOR, HOLE1, HOLE2]}
MULTI_POINT = {"type": "MultiPoint", "coordinates": EXTERIOR}
MULTI_LINE_STRING = {"type": "MultiLineString", "coordinates": [EXTERIOR, HOLE1, HOLE2]}
MULTI_POLYGON = {
    "type": "MultiPolygon",
    "coordinates": [[EXTERIOR], [EXTERIOR, HOLE1], [EXTERIOR, HOLE1, HOLE2]],
}
GEOMETRY_COLLECTION = {"type": "GeometryCollection", "geometries": [POINT, LINE_STRING, POLYGON_0]}
FEATURE_1 = {"type": "Feature", "prop0": "property", "geometry": LINE_STRING}
FEATURE_2 = {"type": "Feature", "prop0": "property", "geometry": LINE_STRING}
FEATURE_COLLECTION = {"type": "FeatureCollection", "features": [FEATURE_1, FEATURE_2]}
FEATURE_PROPERTIES = {"type": "Feature", "properties": {"layer": "GeoJSON"}, "geometry": LINE_STRING}
FEATURE_PROPERTIES_GC = {
    "type": "Feature",
    "properties": {"layer": "GeoJSON"},
    "geometry": GEOMETRY_COLLECTION,
}
VALID = [
    POINT, POINT_Z, LINE_STRING, LINE_STRING_Z, POLYGON_0, POLYGON_0_Z, POLYGON_1, POLYGON_2,
    GEOMETRY_COLLECTION, FEATURE_1, FEATURE_COLLECTION, MULTI_POINT, MULTI_LINE_STRING,
    MULTI_POLYGON, FEATURE_PROPERTIES, FEATURE_PROPERTIES_GC,
    {"type": "MultiPoint", "coordinates": [(0, 0), (0, 1, 1)]},
    {"type": "LineString", "coordinates": [(0, 0), (0, 1, 1)]},
    {"type": "MultiLineString", "coordinates": [[(0, 0), (0, 1, 1)]]},
    {"type": "Polygon", "coordinates": [[(0, 0), (0, 1, 1)]]},
    {"type": "MultiPolygon", "coordinates": [[[(0, 0), (0, 1, 1)]]]},
    {"type": "Point", "coordinates": (0.123456789, 1.987654321, 2.5555555)},
    {"type": "LineString", "coordinates": [(0.1234565, 0.0000005), (1e-7, 2.5)]},
    {"type": "Feature", "geometry": {}},
    {"type": "Feature", "geometry": None},
    {"type": "Point", "coordinates": [True, 2]},
]
INVALID = [
    {"type": "XXX"}, {"type": 5}, {"type": None}, {}, {"type": "Point"},
    {"type": "Point", "coordinates": None}, {"type": "Point", "coordinates": [1]},
    {"type": "Point", "coordinates": [1, 2, 3, 4]}, {"type": "Point", "coordinates": "ab"},
    {"type": "Point", "coordinates": ["1", "2"]}, {"type": "Point", "coordinates": 5},
    {"type": "Feature"}, {"type": "GeometryCollection"}, {"type": "FeatureCollection"},
    {"type": "FeatureCollection", "features": []}, {"type": "GeometryCollection", "geometries": []},
    {"type": "FeatureCollection", "features": 5}, {"type": "GeometryCollection", "geometries": "ab"},
    {"type": "Feature", "geometry": {"type": "XXX"}},
    {"type": "LineString", "coordinates": 5}, {"type": "LineString", "coordinates": [[1], [2]]},
    {"type": "LineString", "coordinates": []}, {"type": "MultiPoint", "coordinates": [1, 2]},
    {"type": "Polygon", "coordinates": []}, {"type": "Polygon", "coordinates": 5},
    {"type": "Polygon", "coordinates": [[]]}, {"type": "Polygon", "coordinates": [5]},
    {"type": "Polygon", "coordinates": [[(0, 0)], 5]},
    {"type": "MultiPolygon", "coordinates": [[]]}, {"type": "MultiPolygon", "coordinates": 5},
    {"type": "MultiLineString", "coordinates": [5]}, {"type": "MultiLineString", "coordinates": 5},
    {"type": "LineString", "coordinates": [(0, 0), (1, 2, 3, 4)]},
]


def add(fn, *args):
    CASES.append({"id": f"g:{len(CASES)}", "fn": "geo", "args": [fn, *args]})


for m in VALID + INVALID:
    add("parse", m)
    add("rebuild", m, 6)
for m in VALID[:8]:
    add("rebuild", m, 2)
    add("iter", m)
    add("iter_features", m)
for m in (
    FEATURE_PROPERTIES_GC, FEATURE_COLLECTION,
    {"type": "FeatureCollection", "features": [FEATURE_PROPERTIES, POINT]},
):
    add("iter", m)
    add("iter_features", m)
for c in (
    [], 5, "abc", [5], [[]], None, [None], [(0, 0), (1, 0)], [[(0, 0), (1, 0)], [(2, 0), (3, 0)]],
    [[(1,)]], [["ab"]], [[{}]], ["ab"],
):
    add("is_coordinate_sequence", c)
    add("parse_polygon", c)
for e in (POINT, LINE_STRING, POLYGON_0, MULTI_POINT, MULTI_LINE_STRING, MULTI_POLYGON, FEATURE_1):
    add("filter", e)
add("filter", GEOMETRY_COLLECTION)
add("filter", {"type": "GeometryCollection", "geometries": [LINE_STRING, POLYGON_0]})
add("filter", {"type": "FeatureCollection", "features": [FEATURE_1, {**FEATURE_1, "geometry": POINT}]})
add("filter", FEATURE_COLLECTION)
add("filter", {"type": "Feature", "geometry": None})

MATRICES = [
    list(Matrix44()),
    list(Matrix44.translate(1.5, -2, 3)),
    list(Matrix44.z_rotate(0.7)),
    list(Matrix44.chain(Matrix44.z_rotate(1.1), Matrix44.translate(10, 20, 30))),
    list(Matrix44.scale(2, 3, 4)),
]
GLOBE = {"type": "LineString", "coordinates": [(15, 47), (-15, 47), (15, -47), (-15, -47), (0, 0)]}
for e in (POINT_Z, POLYGON_2, MULTI_POLYGON, GEOMETRY_COLLECTION, FEATURE_COLLECTION, GLOBE, MULTI_LINE_STRING):
    for i, mx in enumerate(MATRICES):
        add("transform", e, "crs_to_wcs", mx)
        add("transform", e, "wcs_to_crs", mx)
    add("transform", e, "globe_to_map")
    add("transform", e, "map_to_globe")

for deg in [(15, 47), (-15, 47), (15, -47), (-15, -47), (0, 0), (179.9, 84.5), (12.345678, 6.789)]:
    p = (deg[0], deg[1], 0.0)
    add("wgs84_4326_to_3395", p)
    add("wgs84_3395_to_4326", [a * 111319.49 for a in p], 1e-6)
    add("wgs84_3395_to_4326", [a * 111319.49 for a in p], 1e-12)
for d, m_, s in [(47, 30, 15.5), (-12, 5, 3), (0, 0, 0), (180, 59, 59.999), (1, 0, 0)]:
    add("dms2dd", d, m_, s)
for dd in [47.5, -12.0847, 0.0, 179.9999, 15.123456789, -0.5, 1e-9, 359.99999999]:
    add("dd2dms", dd)

R = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
for pts in (R, R[::-1], R + [(0, 0, 0)], R[:2], R[:3], [(0, 0, 0), (2, 0, 1), (1, 3, 2)]):
    for ccw in (True, False):
        add("linear_ring", pts, ccw)
    add("polygon_mapping", pts, [])
    add("polygon_mapping", pts, [[(2, 2, 0), (2, 3, 0), (3, 3, 0), (3, 2, 0)]])
add("polygon_mapping", [], [])
add("polygon_mapping", [(0, 0, 0)], [])
add("polygon_mapping", [(0, 0, 0), (1, 0, 0)], [])
add("polygon_mapping", R, [[(0, 0, 0), (1, 0, 0)]])
add("join", [])
add("join", [POINT, POINT])
add("join", [{"type": "LineString", "coordinates": [1]}])
add("join", [POINT, LINE_STRING])

# ---- entity specs -------------------------------------------------------------
SQ = [(0, 0, 0, 0, 0), (4, 0, 0, 0, 0), (4, 4, 0, 0, 0), (0, 4, 0, 0, 0)]


def ent(type_, **attribs):
    return {"type": type_, "attribs": attribs}


def lw(points, **attribs):
    return {"type": "LWPOLYLINE", "attribs": attribs, "points": points}


def poly(vertices, **attribs):
    return {"type": "POLYLINE", "attribs": attribs, "vertices": [{"attribs": v} for v in vertices]}


def hatch(paths, type_="HATCH", **attribs):
    return {"type": type_, "attribs": attribs, "paths": paths}


def hp(vertices, flags=1, closed=True):
    return {"flags": flags, "closed": closed, "vertices": vertices}


def sq(size, dx=0, dy=0):
    return [(dx, dy), (dx + size, dy), (dx + size, dy + size), (dx, dy + size), (dx, dy)]


ENTITIES = [
    ent("POINT", location=(1, 2, 3)), ent("POINT"),
    ent("LINE", start=(0, 0), end=(1, 0)), ent("LINE", start=(0, 0, 1), end=(5, 5, 5)),
    ent("LINE"),
    lw(SQ, flags=1), lw(SQ), lw(SQ + [(0, 0, 0, 0, 0)]), lw(SQ, flags=1, elevation=2.5),
    lw([(0, 0, 0, 0, 0.5), (4, 0, 0, 0, -0.5), (4, 4, 0, 0, 0)], flags=1),
    lw([(0, 0, 0, 0, 1), (4, 0, 0, 0, 0)]), lw([(0, 0, 0, 0, 0)]), lw([]),
    lw(SQ, flags=1, extrusion=(0, 0, -1)), lw(SQ, flags=1, extrusion=(1, 1, 1)),
    poly([{"location": (0, 0)}, {"location": (1, 0)}, {"location": (1, 1)}], flags=1),
    poly([{"location": (0, 0)}, {"location": (1, 0)}, {"location": (1, 1)}]),
    poly([{"location": (0, 0), "bulge": 0.5}, {"location": (2, 0)}, {"location": (2, 2)}], flags=1),
    poly([{"location": (0, 0, 0), "flags": 32}, {"location": (1, 2, 3), "flags": 32},
          {"location": (3, 3, 1), "flags": 32}], flags=9),
    poly([{"location": (0, 0, 0), "flags": 32}, {"location": (1, 2, 3), "flags": 32}], flags=8),
    poly([{"location": (0, 0)}, {"location": (1, 0)}, {"location": (1, 1)}], elevation=(0, 0, 3), flags=1),
    poly([{"location": (0, 0)}, {"location": (1, 0)}], flags=16),
    poly([{"location": (0, 0)}, {"location": (1, 0)}], flags=64),
    poly([]),
    ent("CIRCLE"), ent("CIRCLE", radius=100), ent("CIRCLE", radius=0.01), ent("CIRCLE", radius=0),
    ent("CIRCLE", center=(1, 2, 3), radius=-5, extrusion=(0, 0, -1)),
    ent("CIRCLE", center=(1, 2, 3), radius=5, extrusion=(1, 1, 1)),
    ent("ARC", start_angle=0, end_angle=90), ent("ARC", start_angle=0, end_angle=360),
    ent("ARC", start_angle=90, end_angle=0), ent("ARC", start_angle=45, end_angle=45),
    ent("ARC", radius=0), ent("ARC", radius=0.04999999, start_angle=0, end_angle=90),
    ent("ARC", radius=0.05, start_angle=0, end_angle=90),
    ent("ARC", radius=0.05000001, start_angle=0, end_angle=90),
    ent("ARC", center=(1, 2, 3), radius=7, start_angle=10, end_angle=300, extrusion=(0, 1, 0)),
    ent("ARC", center=(1, 2, 3), radius=7, start_angle=-30, end_angle=300),
    ent("ELLIPSE", major_axis=(5, 0, 0), ratio=0.5),
    ent("ELLIPSE", major_axis=(5, 1, 0), ratio=0.3, start_param=0.5, end_param=2.0),
    {"type": "SPLINE", "attribs": {"degree": 3},
     "control_points": [(0, 0, 0), (1, 3, 0), (4, 3, 0), (5, 0, 0), (7, 2, 0)]},
    {"type": "SPLINE", "attribs": {"degree": 2},
     "control_points": [(0, 0, 0), (1, 3, 0), (4, 3, 0), (0, 0, 0)]},
    ent("SOLID", vtx0=(0, 0), vtx1=(1, 0), vtx2=(0, 1)),
    ent("SOLID", vtx0=(0, 0), vtx1=(1, 0), vtx2=(0, 1), vtx3=(1, 1)),
    ent("SOLID", vtx0=(0, 0), vtx1=(1, 0), vtx2=(0, 1), vtx3=(1, 1), extrusion=(0, 0, -1)),
    ent("SOLID"),
    ent("TRACE", vtx0=(0, 0), vtx1=(1, 0), vtx2=(0, 1), vtx3=(1, 1)),
    ent("3DFACE", vtx0=(0, 0, 0), vtx1=(1, 0, 0), vtx2=(0, 1, 1)),
    ent("3DFACE", vtx0=(0, 0, 0), vtx1=(1, 0, 0), vtx2=(1, 1, 1), vtx3=(0, 1, 2)),
    ent("3DFACE", vtx0=(0, 0, 0), vtx1=(1, 0, 0), vtx2=(1, 1, 1), vtx3=(1, 1, 1)),
    ent("3DFACE"),
    ent("TEXT"), ent("MTEXT"), ent("INSERT", name="X"),
]
HATCHES = [
    hatch([hp(sq(10), 1), hp(sq(1, 1, 1), 0), hp(sq(1, 3, 3), 0)], hatch_style=0),
    hatch([hp(sq(10), 1), hp(sq(1, 1, 1), 0), hp(sq(1, 3, 3), 0)], "MPOLYGON", hatch_style=0),
    hatch([hp(sq(10), 1), hp(sq(8, 1, 1), 0), hp(sq(6, 2, 2), 0)]),
    hatch([hp(sq(10), 1), hp(sq(8, 1, 1), 0), hp(sq(6, 2, 2), 0)], hatch_style=1),
    hatch([hp(sq(10), 1), hp(sq(8, 1, 1), 0), hp(sq(6, 2, 2), 0)], hatch_style=2),
    hatch([hp(sq(1), 1), hp(sq(1, 3, 1), 1), hp(sq(1, 6, 2), 1)]),
    hatch([hp(sq(1), 1), hp(sq(1, 3, 1), 1)]),
    hatch([hp(sq(10), 16), hp(sq(1, 1, 1), 0), hp(sq(1, 3, 3), 16)], hatch_style=1),
    hatch([hp(sq(10), 0), hp(sq(1, 1, 1), 16)]),
    hatch([hp(sq(10), 1)]),
    hatch([hp([(0, 0), (4, 0), (4, 4)], 1)]),
    hatch([hp([(0, 0, 1), (4, 0, 0), (4, 4, 0)], 1)]),
    hatch([hp([(0, 0), (4, 0), (4, 4)], 1, closed=False)]),
    hatch([hp(sq(10), 1, closed=False)]),
    hatch([hp(sq(10), 1), hp(sq(1, 1, 1), 0)], elevation=(0, 0, 2), extrusion=(0, 0, -1)),
    hatch([hp(sq(10), 1), hp(sq(1, 1, 1), 0)], extrusion=(1, 1, 1)),
    hatch([]),
    hatch([], "MPOLYGON"),
    hatch([hp([(0, 0), (4, 0)], 1)]),
]
for e in ENTITIES + HATCHES:
    for fls in (False, True):
        add("mapping", e, 0.1, fls)
    add("proxy", e, 0.1, False)
    add("proxy", e, 0.5, False)
add("mapping", ent("ARC", radius=50, start_angle=0, end_angle=200), 0.001, False)
add("mapping", ent("CIRCLE", radius=50), 0.001, False)
add("mapping", ent("CIRCLE", radius=50), 0.0, False)
add("mapping", ent("CIRCLE", radius=50), 1000.0, False)
for group in (
    [ENTITIES[2], ENTITIES[3]], [ENTITIES[0], ENTITIES[0]], [ENTITIES[0], ENTITIES[2]],
    [ENTITIES[5], ENTITIES[20]], [ENTITIES[5], ENTITIES[6], ENTITIES[7]],
    HATCHES[:3], [HATCHES[2], HATCHES[5]], [], [ENTITIES[0], ENTITIES[-1]],
    [ENTITIES[23], ENTITIES[24], ENTITIES[2]],
):
    add("collection", group, 0.1, False)
    add("collection", group, 0.1, True)
    add("proxy", group, 0.1, False)

ATTRS = {"layer": "L1", "color": 2}
for m in (
    POINT, POINT_Z, LINE_STRING, POLYGON_0, POLYGON_1, POLYGON_2, MULTI_POINT, MULTI_LINE_STRING,
    MULTI_POLYGON, GEOMETRY_COLLECTION, FEATURE_1, FEATURE_COLLECTION, FEATURE_PROPERTIES,
    FEATURE_PROPERTIES_GC, {"type": "Feature", "properties": None, "geometry": POINT},
    {"type": "Feature", "properties": {"layer": ""}, "geometry": POINT},
    {"type": "Feature", "properties": {"x": 1}, "geometry": POINT},
):
    for polygon in (1, 2, 3, 4):
        add("dxf_entities", m, polygon, {}, False)
    add("dxf_entities", m, 1, ATTRS, True)
    add("dxf_entities", m, 3, None, True)
    add("dxf_entities", m, 4, {"color": 2, "fill_color": 3}, True)
add("dxf_entities", POINT, 0, {}, False)
add("dxf_entities", POINT, 5, {}, False)
add("dxf_entities", POLYGON_0, -1, {}, False)


# ---- oracle -------------------------------------------------------------------
def norm(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, dict):
        return {k: norm(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [norm(x) for x in v]
    return v


def build(spec):
    t = spec["type"]
    e = factory.new(t, dxfattribs=dict(spec.get("attribs", {})))
    if t == "LWPOLYLINE":
        e.set_points(spec["points"])
    elif t == "POLYLINE":
        for v in spec["vertices"]:
            e.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    elif t == "SPLINE":
        e.control_points = spec["control_points"]
    elif t in ("HATCH", "MPOLYGON"):
        for p in spec["paths"]:
            e.paths.add_polyline_path(p["vertices"], is_closed=p["closed"], flags=p["flags"])
    return e


def build_all(spec):
    if isinstance(spec, list):
        return [build(s) for s in spec]
    return build(spec)


def dump_entity(e):
    t = e.dxftype()
    d = {"type": t, "layer": e.dxf.layer, "color": e.dxf.color}
    if t == "MPOLYGON":
        d["fill_color"] = e.dxf.get("fill_color")
    if t == "POINT":
        d["location"] = norm(e.dxf.location)
    elif t == "LWPOLYLINE":
        d["points"] = [[p[0], p[1]] for p in e.lwpoints]
    else:
        d["hatch_style"] = e.dxf.hatch_style
        d["paths"] = [
            {"flags": p.path_type_flags, "closed": bool(p.is_closed), "vertices": norm(p.vertices)}
            for p in e.paths
        ]
    return d


def oracle(op, *a):
    if op == "parse":
        return norm(geo.parse(a[0]))
    if op == "parse_polygon":
        return norm(geo._parse_polygon(a[0]))
    if op == "is_coordinate_sequence":
        return geo._is_coordinate_sequence(a[0])
    if op == "rebuild":
        p = geo.GeoProxy(geo.parse(a[0]), a[1])
        return norm(p.__geo_interface__)
    if op == "iter":
        return norm(list(geo.GeoProxy.parse(a[0])))
    if op == "iter_features":
        return norm([[f, g] for f, g in geo.iter_features(geo.parse(a[0]))])
    if op == "filter":
        p = geo.GeoProxy(copy.deepcopy(a[0]))
        p.filter(lambda g: g.geotype == "Point")
        return norm(p.root)
    if op == "transform":
        p = geo.GeoProxy.parse(a[0])
        if a[1] == "crs_to_wcs":
            p.crs_to_wcs(Matrix44(a[2]))
        elif a[1] == "wcs_to_crs":
            p.wcs_to_crs(Matrix44(a[2]))
        elif a[1] == "globe_to_map":
            p.globe_to_map()
        else:
            p.map_to_globe()
        return norm(p.root)
    if op == "wgs84_4326_to_3395":
        return norm(geo.wgs84_4326_to_3395(Vec3(a[0])))
    if op == "wgs84_3395_to_4326":
        return norm(geo.wgs84_3395_to_4326(Vec3(a[0]), a[1]))
    if op == "dms2dd":
        return geo.dms2dd(*a)
    if op == "dd2dms":
        return list(geo.dd2dms(a[0]))
    if op == "linear_ring":
        return norm(geo.linear_ring(Vec3.list(a[0]), a[1]))
    if op == "polygon_mapping":
        return norm(geo.polygon_mapping(Vec3.list(a[0]), [Vec3.list(h) for h in a[1]]))
    if op == "join":
        return norm(geo.join_multi_single_type_mappings(a[0]))
    if op == "mapping":
        return norm(geo.mapping(build(a[0]), a[1], a[2]))
    if op == "collection":
        return norm(geo.collection(build_all(a[0]), a[1], a[2]))
    if op == "proxy":
        return norm(geo.proxy(build_all(a[0]), a[1], a[2]).__geo_interface__)
    if op == "dxf_entities":
        post = geo.assign_layers if a[3] else None
        res = geo.dxf_entities(a[0], polygon=a[1], dxfattribs=a[2], post_process=post)
        return [dump_entity(e) for e in res]
    raise AssertionError(op)


def expected(c):
    try:
        return oracle(*c["args"])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def test_geo_parity(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-addons4", "addons4_runner")
    bad = []
    for c in CASES:
        want = expected(c)
        got = actual[c["id"]]
        if want != got:
            bad.append((c["id"], c["args"], want, got))
    assert not bad, f"{len(bad)}/{len(CASES)} mismatches: " + str(bad)[:6000]


if __name__ == "__main__":
    pytest.main([__file__])
