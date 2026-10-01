# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Cython `Matrix44` helpers (mirrors test_903_acc_matrix44).

set_row/set_col (short + long value lists, bad index), get_col, copy
independence, origin and the 2D/3D array transforms. Oracle is the live
Cython class (`ezdxf.acc.matrix44`).
"""

from __future__ import annotations

import random

import numpy as np
import pytest

from ._bridge import assert_parity

cymat = pytest.importorskip("ezdxf.acc.matrix44")
Matrix44 = cymat.Matrix44

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


IDENT = [float(x) for x in Matrix44()]
SEQ = [float(i) for i in range(16)]
rng = random.Random(3)
RND = [rng.uniform(-3, 3) for _ in range(16)]

for m in (IDENT, SEQ, RND):
    case("mat44_ops", m, [["set_row", 0, [2, 3, 4, 5]], ["get_row", 0], ["get_col", 0]])
    case("mat44_ops", m, [["set_row", 1, [2]], ["get_row", 1], ["set_row", 2, [1, 2, 3, 4, 5, 6]],
                          ["all"]])
    case("mat44_ops", m, [["set_col", 0, [2, 3, 4, 5]], ["get_col", 0]])
    case("mat44_ops", m, [["set_col", 1, [2]], ["get_col", 1], ["set_col", 3, [9, 8, 7, 6, 5]],
                          ["all"]])
    case("mat44_ops", m, [["set_row", 4, [1]], ["set_row", -1, [1]], ["set_col", 4, [1]],
                          ["set_col", -1, [1]], ["get_col", 4], ["get_row", 4], ["all"]])
    case("mat44_ops", m, [["set_row", 3, [7, 8, 9]], ["origin"]])
    case("mat44_ops", m, [["copy"], ["set_row", 0, [20, 30, 40, 50]], ["get_row", 0], ["all"]])
    pts2 = [[rng.uniform(-5, 5), rng.uniform(-5, 5)] for _ in range(6)]
    case("mat44_ops", m, [["fast_2d_transform", pts2], ["fast_2d_transform", []]])
    arr3 = [[rng.uniform(-5, 5) for _ in range(3)] for _ in range(5)]
    arr5 = [[rng.uniform(-5, 5) for _ in range(5)] for _ in range(5)]
    case("mat44_ops", m, [["transform_array_inplace", arr3, 3],
                          ["transform_array_inplace", arr5, 2],
                          ["transform_array_inplace", arr5, 3],
                          ["transform_array_inplace", arr3, 4]])
    case("mat44_ops", m, [["transform_array_inplace", [[1.0, 2.0]], 3],
                          ["transform_array_inplace", [[1.0, 2.0]], 2]])
case("mat44_ops", list(range(15)), [["all"]])
case("mat44_ops", [float(x) for x in Matrix44.translate(1, 2, 0)],
     [["fast_2d_transform", [[0, 0], [1, 1], [2, 2]]],
      ["transform_array_inplace", [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]], 2]])


def _mat44_expected(a):
    try:
        m = Matrix44(a[0])
    except ValueError as e:
        return {"error": type(e).__name__}
    out = []
    for op in a[1]:
        n = op[0]
        try:
            if n == "set_row":
                m.set_row(op[1], op[2]); out.append(None)
            elif n == "set_col":
                m.set_col(op[1], op[2]); out.append(None)
            elif n == "get_row":
                out.append([float(v) for v in m.get_row(op[1])])
            elif n == "get_col":
                out.append([float(v) for v in m.get_col(op[1])])
            elif n == "copy":
                m2 = m.copy()
                out.append([float(v) for v in m2])
            elif n == "origin":
                o = m.origin
                out.append([o.x, o.y, o.z])
            elif n == "all":
                out.append([float(v) for v in m])
            elif n == "fast_2d_transform":
                out.append([[v.x, v.y] for v in m.fast_2d_transform(op[1])])
            elif n == "transform_array_inplace":
                arr = np.array(op[1], dtype=np.float64)
                m.transform_array_inplace(arr, op[2])
                out.append(arr.tolist())
        except (IndexError, ValueError, AssertionError) as e:
            out.append({"error": type(e).__name__})
    return out


def python_expected(c: dict):
    return _mat44_expected(c["args"])


def test_cython_matrix44_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
