# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: remaining upstream entity-test helpers, Python oracle vs Rust.

* 227_mesh_packed_data: `create_vertex_array/face_list/edge_array/
  create_crease_array`, `face_to_array`
* 249_boundary_paths: `BoundaryPaths.all_to_spline_edges`, spline `is_valid`,
  `BoundaryPaths.is_valid`
* 101_dxfnamespace: `SubclassProcessor.detect_implementation_version`
* 102_appdata / 103_reactors: `AppData`, `Reactors`
* 110_dxfentity: `DXFEntity.*_xdata_list` helpers

Rust side: `dxf-entity` runner `entity_more_runner`.
"""
from __future__ import annotations

import copy
import json
import math
import re
from pathlib import Path

import pytest

from ezdxf.entities import BoundaryPaths, DXFEntity
from ezdxf.entities.appdata import AppData, Reactors
from ezdxf.entities.boundary_paths import PolylinePath
from ezdxf.entities.dxfns import SubclassProcessor
from ezdxf.entities.mesh import (
    create_crease_array,
    create_edge_array,
    create_face_list,
    create_vertex_array,
    face_to_array,
)
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.lldxf.tags import Tags

from ._bridge import run_rust_runner
from ._tags import freeze_tags, thaw_all

PKG = "dxf-entity"
BIN = "entity_more_runner"

_UPSTREAM = Path(__file__).resolve().parent.parent / "test_02_dxf_graphics"
MESH = re.search(
    r'^MESH = """(.*?)"""',
    (_UPSTREAM / "test_227_mesh_packed_data.py").read_text(),
    re.S | re.M,
).group(1)

GEODATA_V1 = """0
GEODATA
5
395
330
1C5
100
AcDbGeoData
90
1
70
0
"""

TEST_1 = """0
DXFENTITY
5
FFFF
330
ABBA
"""

APPDATA = """0
DXFENTITY
5
FFFF
102
{MOZMAN
40
1.0
70
9
102
}
"""


def err(exc) -> dict:
    return {"error": type(exc).__name__}


def run_py(fn):
    try:
        return {"ok": fn()}
    except Exception as ex:
        return err(ex)


def approx_equal(a, b, tol=1e-9) -> bool:
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(approx_equal(a[k], b[k], tol) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(approx_equal(x, y, tol) for x, y in zip(a, b))
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if isinstance(a, bool) or isinstance(b, bool):
            return a is b
        return math.isclose(a, b, rel_tol=tol, abs_tol=tol)
    return a == b


def check(cases, expected, tmp_path):
    actual = run_rust_runner(cases, tmp_path, PKG, BIN)
    bad = []
    for case in cases:
        want = json.loads(json.dumps(expected(case)))
        got = actual[case["id"]]
        if not approx_equal(want, got):
            bad.append((case["id"], want, got))
    assert not bad, f"Rust/Python mismatches: {bad}"


# ------------------------------------------------------------------ mesh


def mesh_expected(case):
    op = case["op"]

    def body():
        if op == "face_to_array":
            a = face_to_array(case["face"])
            return {"typecode": a.typecode, "values": list(a)}
        tags = ExtendedTags.from_text(case["text"]).subclasses[2]
        if op == "vertex_array":
            va = create_vertex_array(tags, tags.tag_index(92) + 1)
            return {
                "len": len(va),
                "values": [[float(x) for x in v] for v in va],
                "tags": [[t.code, t.value] for t in TagCollector.dxftags(va)],
            }
        if op == "face_list":
            fl = create_face_list(tags, tags.tag_index(93) + 1)
            return {
                "len": len(fl),
                "tag_count": fl.tag_count(),
                "faces": [{"typecode": f.typecode, "values": list(f)} for f in fl],
                "tags": [[t.code, t.value] for t in TagCollector.dxftags(fl)],
            }
        if op == "edge_array":
            ea = create_edge_array(tags, tags.tag_index(94) + 1)
            return {
                "len": len(ea),
                "values": list(ea.values),
                "tags": [[t.code, t.value] for t in TagCollector.dxftags(ea)],
            }
        ca = create_crease_array(tags, tags.tag_index(95) + 1)
        return {"len": len(ca), "values": list(ca)}

    return run_py(body)


MESH_CASES = [
    {"op": "vertex_array", "text": MESH},
    {"op": "face_list", "text": MESH},
    {"op": "edge_array", "text": MESH},
    {"op": "crease_array", "text": MESH},
    {"op": "face_to_array", "face": [0, 1, 2, 3]},
    {"op": "face_to_array", "face": [0, 1, 2, 255]},
    {"op": "face_to_array", "face": [0, 1, 2, 256]},
    {"op": "face_to_array", "face": [0, 1, 2, 512]},
    {"op": "face_to_array", "face": [0, 1, 2, 65535]},
    {"op": "face_to_array", "face": [0, 1, 2, 100000]},
    {"op": "face_to_array", "face": []},
    {"op": "face_to_array", "face": [-1, 5]},
]


@pytest.mark.parametrize("i", range(len(MESH_CASES)))
def test_mesh_packed_data_parity(i, tmp_path):
    case = dict(MESH_CASES[i], id=f"m{i}", ty="mesh")
    check([case], mesh_expected, tmp_path)


def test_mesh_oracle_sanity():
    tags = ExtendedTags.from_text(MESH).subclasses[2]
    assert len(create_vertex_array(tags, tags.tag_index(92) + 1)) == 56
    assert len(create_face_list(tags, tags.tag_index(93) + 1)) == 54


# -------------------------------------------------------------- boundary


def build(paths_in):
    bp = BoundaryPaths()
    for p in paths_in:
        if p["type"] == "polyline":
            bp.add_polyline_path(
                [tuple(v) for v in p["vertices"]], is_closed=p.get("closed", True)
            )
            continue
        path = bp.add_edge_path()
        for e in p["edges"]:
            t = e["type"]
            if t == "line":
                path.add_line(e["start"], e["end"])
            elif t == "arc":
                path.add_arc(
                    e["center"], e["radius"], e["start_angle"], e["end_angle"], e["ccw"]
                )
            elif t == "ellipse":
                path.add_ellipse(
                    e["center"], e["major_axis"], e["ratio"],
                    e["start_angle"], e["end_angle"], e["ccw"],
                )
            else:
                spline = path.add_spline(
                    fit_points=e.get("fit_points"),
                    control_points=e.get("control_points"),
                    knot_values=e.get("knot_values"),
                    weights=e.get("weights"),
                    degree=e.get("degree", 3),
                )
                for k, v in e.get("set", {}).items():
                    setattr(spline, k, v)
    return bp


def v2(v):
    return [float(v[0]), float(v[1])]


def dump(bp):
    out = []
    for p in bp:
        if isinstance(p, PolylinePath):
            out.append(
                {
                    "type": "polyline",
                    "vertices": [[float(x) for x in v] for v in p.vertices],
                    "closed": bool(p.is_closed),
                }
            )
            continue
        edges = []
        for e in p.edges:
            n = e.type.name
            if n == "LINE":
                edges.append({"type": "line", "start": v2(e.start), "end": v2(e.end)})
            elif n == "SPLINE":
                edges.append(
                    {
                        "type": "spline",
                        "degree": e.degree,
                        "control_points": [v2(c) for c in e.control_points],
                        "knot_values": [float(k) for k in e.knot_values],
                        "weights": [float(w) for w in e.weights],
                        "fit_points": [v2(f) for f in e.fit_points],
                    }
                )
            else:
                raise AssertionError(f"unexpected edge {n}")
        out.append({"type": "edge", "edges": edges})
    return out


def boundary_expected(case):
    def body():
        bp = build(case["paths"])
        for op in case["ops"]:
            bp.all_to_spline_edges(num=op.get("num", 64))
        flags = [
            [e.is_valid() for e in p.edges]
            for p in bp
            if not isinstance(p, PolylinePath)
        ]
        return {"paths": dump(bp), "edge_valid": flags, "valid": bp.is_valid()}

    return run_py(body)


def poly(vertices, closed=True):
    return {"type": "polyline", "vertices": vertices, "closed": closed}


def spl(**kw):
    return dict(type="spline", **kw)


def edge_path(*edges):
    return {"type": "edge", "edges": list(edges)}


ALL = [{"op": "all_to_spline_edges", "num": 32}]
SQ = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
CPS4 = [[0, 0], [1, 1], [2, 0], [3, 1]]

BOUNDARY_CASES = [
    {"paths": [poly([[0, 0, 1], [10, 0, 0], [10, 10, -0.5], [0, 10, 0]])], "ops": ALL},
    {"paths": [poly([[0, 0, 1], [10, 0, 0], [10, 10, -0.5], [0, 10, 0]])], "ops": [{"op": "all_to_spline_edges"}]},
    {"paths": [poly([[0, 0, 1], [10, 0, 0], [10, 10, -0.5], [0, 10, 0]], False)], "ops": [{"op": "all_to_spline_edges", "num": 8}]},
    {"paths": [poly(SQ)], "ops": ALL},
    {"paths": [edge_path(
        {"type": "line", "start": [0, 0], "end": [1, 0]},
        {"type": "arc", "center": [1, 0], "radius": 1, "start_angle": 0, "end_angle": 180, "ccw": True},
        {"type": "arc", "center": [2, 2], "radius": 3, "start_angle": 30, "end_angle": 330, "ccw": False},
        {"type": "ellipse", "center": [1, 2], "major_axis": [3, 1], "ratio": 0.4,
         "start_angle": 20, "end_angle": 250, "ccw": True},
        {"type": "ellipse", "center": [1, 2], "major_axis": [3, 1], "ratio": 0.4,
         "start_angle": 20, "end_angle": 250, "ccw": False},
    )], "ops": ALL},
    {"paths": [edge_path(
        {"type": "ellipse", "center": [0, 0], "major_axis": [2, 0], "ratio": 0.5,
         "start_angle": 0, "end_angle": 5, "ccw": True},
    )], "ops": [{"op": "all_to_spline_edges", "num": 4}]},
    # spline validity (test_spline_edge_has_valid_knot_count)
    {"paths": [edge_path(spl(control_points=CPS4, knot_values=[1, 2, 3, 4, 5, 6, 7, 8]))], "ops": []},
    {"paths": [edge_path(spl(control_points=CPS4, knot_values=[1, 2, 3, 4, 5, 6, 7, 8],
                             set={"knot_values": [0] * 18}))], "ops": []},
    {"paths": [edge_path(spl(control_points=CPS4, knot_values=[1, 2, 3, 4, 5, 6, 7, 8],
                             set={"knot_values": [0, 0, 0, 0]}))], "ops": []},
    # too few control points
    {"paths": [edge_path(spl(control_points=[[0, 0], [1, 1], [2, 0]],
                             knot_values=[1, 2, 3, 4, 5, 6, 7]))], "ops": []},
    # fit points
    {"paths": [edge_path(spl(fit_points=[[0, 0], [1, 1], [2, 0]]))], "ops": []},
    {"paths": [edge_path(spl(fit_points=[[0, 0], [1, 1], [2, 0]], set={"fit_points": [[0, 0]]}))], "ops": []},
    # default open uniform knots, weights, lower degree, mixed with conversions
    {"paths": [edge_path(spl(control_points=CPS4))], "ops": []},
    {"paths": [edge_path(spl(control_points=CPS4, degree=2, weights=[1, 2, 3, 4]))], "ops": []},
    {"paths": [poly(SQ), edge_path(spl(control_points=CPS4, knot_values=[0] * 3))], "ops": ALL},
]


@pytest.mark.parametrize("i", range(len(BOUNDARY_CASES)))
def test_boundary_all_to_spline_and_valid_parity(i, tmp_path):
    case = dict(BOUNDARY_CASES[i], id=f"b{i}", ty="boundary")
    check([case], boundary_expected, tmp_path)


# ---------------------------------------------------------------- detect


def detect_expected(case):
    def body():
        p = SubclassProcessor(ExtendedTags.from_text(case["text"]), dxfversion="AC1015")
        return p.detect_implementation_version(
            subclass_index=case["subclass_index"],
            group_code=case["group_code"],
            default=case["default"],
        )

    return run_py(body)


DETECT_CASES = [
    {"text": GEODATA_V1, "subclass_index": 1, "group_code": 90, "default": 2},
    {"text": TEST_1, "subclass_index": 1, "group_code": 90, "default": 2},
    {"text": GEODATA_V1, "subclass_index": 1, "group_code": 70, "default": 5},
    {"text": GEODATA_V1, "subclass_index": 0, "group_code": 5, "default": 9},
    {"text": GEODATA_V1, "subclass_index": 7, "group_code": 90, "default": 3},
    {"text": GEODATA_V1, "subclass_index": -1, "group_code": 90, "default": 3},
    {"text": "", "subclass_index": 1, "group_code": 90, "default": 3},
]


@pytest.mark.parametrize("i", range(len(DETECT_CASES)))
def test_detect_implementation_version_parity(i, tmp_path):
    case = dict(DETECT_CASES[i], id=f"d{i}", ty="detect")
    check([case], detect_expected, tmp_path)


# --------------------------------------------------------------- sessions


def appdata_session(case):
    slots: dict[str, AppData] = {}
    out = []
    for step in case["steps"]:
        name = step.get("x", "a")

        def body():
            op = step["op"]
            if op == "new":
                slots[name] = AppData()
                return None
            if op == "clone":
                slots[step["into"]] = copy.deepcopy(slots[name])
                return None
            a = slots[name]
            if op == "set":
                a.set(Tags(thaw_all(step["tags"])))
                return None
            if op == "add":
                a.add(step["appid"], [tuple(p) for p in step["data"]])
                return None
            if op == "get":
                return freeze_tags(a.get(step["appid"]))
            if op == "contains":
                return step["appid"] in a
            if op == "len":
                return len(a)
            if op == "discard":
                a.discard(step["appid"])
                return None
            if op == "export":
                return [freeze_tags(t) for t in a.tags()]
            raise ValueError(op)

        out.append(run_py(body))
    return out


def reactors_session(case):
    slots: dict[str, Reactors] = {}
    out = []
    for step in case["steps"]:
        name = step.get("x", "r")

        def body():
            op = step["op"]
            if op == "new":
                slots[name] = Reactors(step.get("handles"))
                return None
            if op == "copy":
                slots[step["into"]] = slots[name].copy()
                return None
            if op == "from_tags":
                t = step.get("tags")
                slots[name] = Reactors.from_tags(
                    None if t is None else Tags(thaw_all(t))
                )
                return None
            r = slots[name]
            if op == "len":
                return len(r)
            if op == "contains":
                return step["handle"] in r
            if op == "get":
                return r.get()
            if op == "iter":
                return list(r)
            if op == "set":
                r.set(step.get("handles"))
                return None
            if op == "add":
                r.add(step["handle"])
                return None
            if op == "discard":
                r.discard(step["handle"])
                return None
            if op == "export":

                class W:
                    def __init__(self):
                        self.tags = []

                    def write_tag2(self, code, value):
                        self.tags.append([code, value])

                w = W()
                r.export_dxf(w)
                return w.tags
            raise ValueError(op)

        out.append(run_py(body))
    return out


def xlist_session(case):
    entity = DXFEntity()
    out = []
    for step in case["steps"]:

        def body():
            op = step["op"]
            appid = step["appid"]
            name = step.get("name", "")
            tags = [tuple(p) for p in step.get("tags", [])]
            if op == "has_xdata":
                return entity.has_xdata(appid)
            if op == "get_xdata":
                return freeze_tags(entity.get_xdata(appid))
            if op == "set_xdata":
                entity.set_xdata(appid, tags)
                return None
            if op == "discard_xdata":
                entity.discard_xdata(appid)
                return None
            if op == "has_xdata_list":
                return entity.has_xdata_list(appid, name)
            if op == "get_xdata_list":
                return freeze_tags(entity.get_xdata_list(appid, name))
            if op == "set_xdata_list":
                entity.set_xdata_list(appid, name, tags)
                return None
            if op == "discard_xdata_list":
                entity.discard_xdata_list(appid, name)
                return None
            if op == "replace_xdata_list":
                entity.replace_xdata_list(appid, name, tags)
                return None
            raise ValueError(op)

        out.append(run_py(body))
    return out


def S(op, **kw):
    return dict(op=op, **kw)


MOZMAN_TAGS = freeze_tags(ExtendedTags.from_text(APPDATA).appdata[0])
STR = [[1000, "Extended Data String"]]
DS = [[1070, 1], [1000, "String"]]

APPDATA_CASES = [
    [S("new"), S("set", tags=MOZMAN_TAGS), S("get", appid="MOZMAN"), S("get", appid="{MOZMAN"),
     S("contains", appid="MOZMAN"), S("len")],
    [S("new"), S("add", appid="XXX", data=[[40, 3], [70, 19], [1, "Text"]]), S("contains", appid="XXX"),
     S("get", appid="XXX"), S("len")],
    [S("new"), S("add", appid="{XXX", data=[[102, "{XXX"], [40, 1.5], [102, "}"]]), S("get", appid="XXX")],
    [S("new"), S("set", tags=MOZMAN_TAGS), S("contains", appid="MOZMAN"), S("discard", appid="MOZMAN"),
     S("contains", appid="MOZMAN"), S("discard", appid="MOZMAN"), S("len")],
    [S("new"), S("set", tags=MOZMAN_TAGS), S("add", appid="XXX", data=[[40, 3], [70, 19], [1, "Text"]]),
     S("len"), S("export")],
    [S("new"), S("set", tags=MOZMAN_TAGS), S("clone", into="b"),
     S("add", x="b", appid="MOZMAN", data=[[1, "Text"]]),
     S("get", x="a", appid="MOZMAN"), S("get", x="b", appid="MOZMAN")],
    [S("new"), S("get", appid="NOPE"), S("add", appid="X", data=[]), S("add", appid="", data=[[1, "a"]]),
     S("contains", appid=""), S("set", tags=[]), S("len")],
]

REACTOR_CASES = [
    [S("new", handles=["DDDD", "AA", "CCCC", "BBB"]), S("len"), S("get"), S("iter")],
    [S("new", handles=["DDDD", "AA", "CCCC", "BBB"]), S("copy", into="c"), S("len", x="c"), S("get", x="c"),
     S("add", x="c", handle="1"), S("len", x="r"), S("len", x="c")],
    [S("new", handles=["AA", "BBB", "CCCC"]), S("add", handle="AA"), S("len"), S("add", handle="0"), S("len"),
     S("contains", handle="0"), S("contains", handle="zz")],
    [S("new"), S("len"), S("set", handles=["0", "1", "2"]), S("len"), S("set", handles=["0"]), S("len"),
     S("set", handles=[]), S("len"), S("set", handles=None), S("len")],
    [S("new", handles=["AA", "BBB", "CCCC"]), S("discard", handle="AA"), S("len"), S("discard", handle="abcd"),
     S("len")],
    [S("new", handles=["AA", "BBB", "CCCC"]), S("export")],
    [S("new", handles=["AA", "AA", "0x10"]), S("len"), S("get"), S("export")],
    [S("new", handles=["AA", "xyz"]), S("len"), S("get"), S("iter"), S("export")],
    [S("from_tags", tags=freeze_tags(Tags.from_text("102\n{ACAD_REACTORS\n330\nD000\n330\nC000\n330\nE000\n102\n}\n"))),
     S("get"), S("len")],
    [S("from_tags", tags=None), S("len"), S("get")],
    [S("from_tags", tags=freeze_tags(Tags.from_text("102\n{ACAD_REACTORS\n"))), S("len")],
    [S("from_tags", tags=freeze_tags(Tags.from_text("102\n{ACAD_REACTORS\n102\n}\n"))), S("len"), S("export")],
    [S("get")],
]

XLIST_CASES = [
    # test_get_xdata_list_exception / test_has_xdata_list
    [S("get_xdata_list", appid="ACAD", name="DSTYLE"), S("has_xdata_list", appid="ACAD", name="DSTYLE"),
     S("set_xdata", appid="ACAD", tags=STR), S("get_xdata_list", appid="ACAD", name="DSTYLE"),
     S("has_xdata_list", appid="ACAD", name="DSTYLE")],
    # test_set_xdata_list
    [S("set_xdata_list", appid="ACAD", name="DSTYLE", tags=DS), S("get_xdata_list", appid="ACAD", name="DSTYLE"),
     S("set_xdata_list", appid="ACAD", name="MOZMAN", tags=[[1070, 2], [1000, "mozman"]]),
     S("get_xdata_list", appid="ACAD", name="MOZMAN"), S("get_xdata", appid="ACAD"),
     S("has_xdata_list", appid="ACAD", name="MOZMAN")],
    # test_discard_xdata_list
    [S("discard_xdata_list", appid="ACAD", name="DSTYLE"),
     S("set_xdata_list", appid="ACAD", name="DSTYLE", tags=DS), S("get_xdata_list", appid="ACAD", name="DSTYLE"),
     S("discard_xdata_list", appid="ACAD", name="DSTYLE"), S("get_xdata_list", appid="ACAD", name="DSTYLE"),
     S("discard_xdata_list", appid="ACAD", name="DSTYLE")],
    # test_replace_xdata_list
    [S("set_xdata_list", appid="ACAD", name="DSTYLE", tags=DS),
     S("set_xdata_list", appid="ACAD", name="DSTYLE", tags=[[1070, 1], [1000, "String"], [1070, 2]]),
     S("get_xdata_list", appid="ACAD", name="DSTYLE"),
     S("replace_xdata_list", appid="ACAD", name="MOZMAN", tags=[[1070, 3], [1000, "new"]]),
     S("get_xdata_list", appid="ACAD", name="MOZMAN"),
     S("replace_xdata_list", appid="ACAD", name="DSTYLE", tags=[[1070, 9], [1000, "x"]]),
     S("get_xdata_list", appid="ACAD", name="DSTYLE"), S("get_xdata", appid="ACAD")],
    # replace without xdata, discard on empty, plain xdata
    [S("replace_xdata_list", appid="ACAD", name="DSTYLE", tags=DS), S("discard_xdata", appid="ACAD"),
     S("has_xdata", appid="ACAD"), S("get_xdata", appid="ACAD"),
     S("set_xdata", appid="MOZMAN", tags=STR), S("has_xdata", appid="MOZMAN"), S("get_xdata", appid="MOZMAN"),
     S("get_xdata", appid="XYZ"), S("discard_xdata", appid="MOZMAN"), S("has_xdata", appid="MOZMAN"),
     S("get_xdata", appid="MOZMAN")],
    # replace with xdata present but other appid
    [S("set_xdata", appid="MOZMAN", tags=STR), S("replace_xdata_list", appid="ACAD", name="X", tags=DS),
     S("get_xdata", appid="ACAD")],
]


def _session_test(kind, expected, cases, i, tmp_path):
    case = {"id": f"{kind}{i}", "ty": kind, "steps": cases[i]}
    check([case], lambda c: expected(c), tmp_path)


@pytest.mark.parametrize("i", range(len(APPDATA_CASES)))
def test_appdata_parity(i, tmp_path):
    _session_test("appdata", appdata_session, APPDATA_CASES, i, tmp_path)


@pytest.mark.parametrize("i", range(len(REACTOR_CASES)))
def test_reactors_parity(i, tmp_path):
    _session_test("reactors", reactors_session, REACTOR_CASES, i, tmp_path)


@pytest.mark.parametrize("i", range(len(XLIST_CASES)))
def test_xdata_list_helpers_parity(i, tmp_path):
    _session_test("xlist", xlist_session, XLIST_CASES, i, tmp_path)
