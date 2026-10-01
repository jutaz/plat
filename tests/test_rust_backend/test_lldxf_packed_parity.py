# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: lldxf.packedtags (TagList/TagArray/VertexArray) against Rust.

Mirrors test_005_packed_tags. Stateful objects cross as op-scripts: the
oracle replays the script on a live object and records one result per op;
an op that raises records {"error": <name>} and the script continues on the
unchanged object. Python quirks are kept on purpose (``del a[-1]`` deletes
nothing, deleting every vertex leaves a flat ``(0,)`` array, ...).
"""

from __future__ import annotations

from ezdxf.lldxf.packedtags import TagArray, TagList, VertexArray
from ezdxf.lldxf.types import DXFTag
from ezdxf.math import UCS, Matrix44

from ._lldxf import check, new_cases, norm

CASES, case = new_cases()


class Vertex2(VertexArray):
    VERTEX_SIZE = 2


class Vertex4(VertexArray):
    VERTEX_SIZE = 4


class ArrI(TagArray):
    DTYPE = "i"


class ArrD(TagArray):
    DTYPE = "d"


class ArrH(TagArray):
    DTYPE = "H"


VCLASSES = {2: Vertex2, 3: VertexArray, 4: Vertex4}
ACLASSES = {"i": ArrI, "d": ArrD, "H": ArrH}

SPLINE = [[0.0, 0.0, 0.0], [10.0, 10.0, 10.0], [20.0, 20.0, 20.0], [30.0, 30.0, 30.0],
          [40.0, 40.0, 40.0], [50.0, 50.0, 50.0], [60.0, 60.0, 60.0]]
TRANSLATE = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1]
SCALE = [2, 0, 0, 0, 0, 0.5, 0, 0, 0, 0, 4, 0, 1, 2, 3, 1]
SWAP = [0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1]

V3_SCRIPTS = [
    # test_vertex_array_basics
    [["len"], ["get", 0], ["get", 1], ["get", -1], ["get", -7], ["get", -8], ["get", 7],
     ["get", 8], ["iter"], ["slice", 1, 4, None], ["slice", None, None, -1],
     ["slice", -2, None, None], ["slice", 5, 2, None], ["slice", 0, 7, 3],
     ["slice", 0, 7, 0]],
    # test_vertex_array_advanced
    [["append", [70, 70, 70]], ["len"], ["get", -1], ["set", 0, [7, 6, 5]], ["get", 0],
     ["len"], ["clear"], ["len"], ["extend", [[0, 0, 0], [1, 2, 3], [4, 5, 6]]],
     ["len"], ["get", 1], ["get", 2]],
    # test_vertex_array_delete (+ negative / out-of-range quirks)
    [["del", 0], ["get", 0], ["len"], ["del", 1], ["get", 1], ["len"], ["del", -1],
     ["len"], ["del", 99], ["len"], ["del", 4], ["len"]],
    # delete slices
    [["delslice", None, 2, None], ["len"], ["get", 0]],
    [["delslice", None, None, 2], ["len"], ["values"]],
    [["delslice", None, None, -1], ["len"], ["values"], ["get", 0]],
    [["delslice", 2, 100, None], ["values"], ["delslice", -1, None, None], ["values"]],
    [["delslice", 0, 7, 0], ["len"]],
    # delete everything -> flat (0,) array
    [["delslice", None, None, None], ["len"], ["values"], ["get", 0], ["iter"],
     ["transform", TRANSLATE], ["insert", 0, [1, 2, 3]], ["append", [4, 5, 6]],
     ["len"], ["values"], ["clear"], ["insert", 0, [1, 2, 3]], ["values"]],
    [["del", 0], ["del", 0], ["del", 0], ["del", 0], ["del", 0], ["del", 0], ["del", 0],
     ["len"], ["extend", [[1, 1, 1]]], ["values"]],
    # insert
    [["insert", 1, [-1, -2, -3]], ["get", 0], ["get", 1], ["get", 2], ["len"]],
    [["insert", 0, [9, 9, 9]], ["insert", 100, [8, 8, 8]], ["insert", -1, [7, 7, 7]],
     ["insert", -100, [6, 6, 6]], ["values"]],
    [["insert", 1, [1, 2]], ["insert", 1, [1, 2, 3, 4]], ["insert", 1, []], ["len"]],
    [["append", [1, 2]], ["append", [1, 2, 3, 4]], ["append", []], ["len"]],
    # set / setitem validation
    [["set", 0, [1, 2]], ["set", 0, [1, 2, 3, 4]], ["set", 9, [1, 2, 3]],
     ["set", -8, [1, 2, 3]], ["set", -1, [1, 2, 3]], ["values"]],
    [["setslice", 0, 2, [1, 2, 3]], ["len"]],
    [["extend", [[1, 2]]], ["extend", [[1, 2, 3], [1, 2]]], ["extend", []],
     ["extend", [1, 2, 3]], ["extend", [[1, 2, 3, 4]]], ["len"]],
    [["replace", [[1, 2, 3]]], ["values"], ["replace", []], ["replace", [[1, 2]]],
     ["replace", [[1, 2, 3], [4, 5]]], ["values"], ["replace", [[1, 2, 3], [4, 5, 6]]],
     ["values"]],
    [["extend", [[1.5, 2.5, 3.5]]], ["extend", [[-0.5, 1e300, 1e-300]]], ["values"]],
    # transform (translate / scale / swap), test_vertext_transform
    [["transform", TRANSLATE], ["values"], ["transform", SCALE], ["values"],
     ["transform", SWAP], ["values"]],
    [["export", 10], ["export", 11]],
    [["transform_ucs", [0, 0, 1]], ["values"]],
    [["transform", [1] * 15], ["transform", [1] * 17], ["transform", []]],
]

for script in V3_SCRIPTS:
    case("vertex_array_script", 3, SPLINE, script)
    case("vertex_array_script", 3, None, script)
case("vertex_array_script", 3, None,
     [["extend", [(0, 0, 0), (1, 0, 0), (1, 1, 0)]], ["transform_ucs", [0, 0, 1]],
      ["values"], ["get", 0], ["get", 1], ["get", 2]])
case("vertex_array_script", 3, None,
     [["extend", [(0, 0, 0), (1, 0, 0), (1, 1, 0)]], ["transform", TRANSLATE],
      ["values"]])

# 2D and 4D vertex sizes
for script in ([["len"], ["get", 0], ["append", [5, 6]], ["append", [1, 2, 3]],
                ["insert", 1, [7, 8]], ["values"], ["transform", TRANSLATE],
                ["values"], ["transform", SCALE], ["values"], ["export", 10],
                ["del", 0], ["delslice", None, None, 2], ["values"]],
               [["transform", SWAP], ["values"], ["export", 20]]):
    case("vertex_array_script", 2, [[1, 2], [3, 4], [5, 6]], script)
    case("vertex_array_script", 4, [[1, 2, 3, 4], [5, 6, 7, 8]], script)
    case("vertex_array_script", 4, None, script)
    case("vertex_array_script", 2, None, script)

# constructor shapes
for data in ([], None, [[1, 2, 3]], [[1, 2]], [[1, 2, 3, 4]], [1, 2, 3], [[1, 2, 3], [1, 2]],
             [(1, 2), (1, 2, 3)], [[]], [[], []], [[1, 2, 3], [4, 5, 6]], [(1, 2, 3)],
             [1, [2, 3, 4]], [[1, 2, 3], 4], [True, 2, 3], [[True, False, 1]], [[1, 2, "a"]],
             [[1e300, -1e-300, 0.1]], [[2**40, 2, 3]], [5], [[[1, 2, 3]]],
             [[1, 2, 3.0]], [0]):
    for size in (2, 3, 4):
        case("vertex_array_script", size, data, [["len"], ["values"], ["clone"]])


def _run_vertex(size, data, ops):
    cls = VCLASSES[size]
    try:
        arr = cls(data)
    except Exception as e:
        return {"error": type(e).__name__}
    out = []
    for op in ops:
        name, args = op[0], op[1:]
        try:
            if name == "len":
                res = len(arr)
            elif name == "get":
                res = arr[args[0]].tolist()
            elif name == "slice":
                res = arr[slice(*args)].tolist()
            elif name == "iter":
                res = [v.tolist() for v in arr]
            elif name == "values":
                res = arr.values.tolist()
            elif name == "set":
                arr[args[0]] = args[1]
                res = None
            elif name == "setslice":
                arr[slice(args[0], args[1])] = args[2]
                res = None
            elif name == "del":
                del arr[args[0]]
                res = None
            elif name == "delslice":
                del arr[slice(*args)]
                res = None
            elif name == "insert":
                arr.insert(args[0], args[1])
                res = None
            elif name == "append":
                arr.append(args[0])
                res = None
            elif name == "extend":
                arr.extend(args[0])
                res = None
            elif name == "clear":
                arr.clear()
                res = None
            elif name == "replace":
                arr.set(args[0])
                res = None
            elif name == "transform":
                arr.transform(Matrix44(args[0]))
                res = None
            elif name == "transform_ucs":
                arr.transform(UCS(origin=tuple(args[0])).matrix)
                res = None
            elif name == "clone":
                c = arr.clone()
                res = {"values": c.values.tolist(), "independent": c.values is not arr.values}
            elif name == "export":
                res = _export(arr, args[0])
            else:
                raise AssertionError(name)
        except Exception as e:
            res = {"error": type(e).__name__}
        out.append(res)
    return out


def _export(arr, code):
    from ezdxf.lldxf.tagwriter import TagCollector

    collector = TagCollector()
    arr.export_dxf(collector, code)
    return [[t[0], t[1]] for t in collector.tags]


for dtype in ("i", "d", "H"):
    for data in ([], None, [1, 2, 3], [0, -1, 65535], [65536], [-1], [2**31], [2**31 - 1],
                 [-(2**31)], [-(2**31) - 1], [2**40], [1.5], [1.0], [True, False], ["a"], [None],
                 [[1]], [1e300], [-0.0], [0.1, 0.25], [1, 2.5]):
        case("tag_array_script", dtype, data,
             [["values"], ["clone"], ["set_values", [7, 8]], ["values"],
              ["set_values", [1.5]], ["values"], ["set_values", []], ["values"],
              ["set_values", [2**40]], ["values"], ["set_values", [3, 4, 5]], ["clear"],
              ["values"]])


def _run_array(dtype, data, ops):
    cls = ACLASSES[dtype]
    try:
        arr = cls(data)
    except Exception as e:
        return {"error": type(e).__name__}
    out = []
    for op in ops:
        name, args = op[0], op[1:]
        try:
            if name == "values":
                res = arr.values.tolist()
            elif name == "clone":
                c = arr.clone()
                res = {"values": c.values.tolist(), "independent": c.values is not arr.values}
            elif name == "set_values":
                arr.set_values(args[0])
                res = None
            elif name == "clear":
                arr.clear()
                res = None
            else:
                raise AssertionError(name)
        except Exception as e:
            res = {"error": type(e).__name__}
        out.append(res)
    return out


for data in ([], None, [1, 2, 3], ["a", None, 1.5], [[1], [2]], [True]):
    case("tag_list_script", data, [["values"], ["clone"], ["clear"], ["values"]])
for tags in ([[10, "a"], [20, "b"], [10, "c"]], [], [[10, 1], [10, 2], [11, 3]],
             [[10, "x"]]):
    for code in (10, 20, 99):
        case("tag_list_from_tags", tags, code)


def _run_list(data, ops):
    try:
        lst = TagList(data)
    except Exception as e:
        return {"error": type(e).__name__}
    out = []
    for op in ops:
        name = op[0]
        if name == "values":
            res = list(lst.values)
        elif name == "clone":
            c = lst.clone()
            res = {"values": list(c.values), "independent": c.values is not lst.values}
        else:
            lst.clear()
            res = None
        out.append(res)
    return out


def _list_from_tags(tags, code):
    return list(TagList.from_tags([DXFTag(c, v) for c, v in tags], code).values)


TABLE = {
    "vertex_array_script": lambda size, data, ops: norm(_run_vertex(size, data, ops)),
    "tag_array_script": lambda dtype, data, ops: norm(_run_array(dtype, data, ops)),
    "tag_list_script": lambda data, ops: norm(_run_list(data, ops)),
    "tag_list_from_tags": _list_from_tags,
}


def test_lldxf_packed_matches_python(tmp_path):
    check(CASES, TABLE, tmp_path)
