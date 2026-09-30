# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: pure-Python linear solvers against Rust.

Mirrors `test_604_linalg` (legacy gauss/LU/tridiagonal solvers) and
`test_604_banded_matrix` (detect/compact/banded-LU). The numpy-backed
`Matrix` container and `NumpySolver` are out of scope: solver inputs and
outputs cross the bridge as plain row lists, and `Matrix` construction
semantics are not compared. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math.legacy import (
    LUDecomposition,
    gauss_jordan_inverse,
    gauss_jordan_solver,
    gauss_matrix_solver,
    gauss_vector_solver,
)
from ezdxf.math.linalg import (
    BandedMatrixLU,
    banded_matrix,
    binomial_coefficient,
    compact_banded_matrix,
    cubic_equation,
    detect_banded_matrix,
    quadratic_equation,
    tridiagonal_matrix_solver,
    tridiagonal_vector_solver,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


A = [
    [2, 3, 2, 5, 6],
    [5, 1, 4, 5, 3],
    [1, 12, 3, 1, 12],
    [7, 3, 2, 2, 6],
    [9, 4, 2, 13, 6],
]
B1 = [6, 9, 5, 4, 8]
B2 = [5, 10, 6, 3, 2]
B3 = [1, 7, 3, 9, 12]
TRI = [
    [2, 3, 0, 0, 0],
    [5, 1, 4, 0, 0],
    [0, 9, 3, 1, 0],
    [0, 0, 2, 2, 6],
    [0, 0, 0, 4, 6],
]
BANDED = [
    [3, 1, 0, 0, 0, 0, 0],
    [4, 1, 5, 0, 0, 0, 0],
    [9, 2, 6, 5, 0, 0, 0],
    [0, 3, 5, 8, 9, 0, 0],
    [0, 0, 7, 9, 3, 2, 0],
    [0, 0, 0, 3, 8, 4, 6],
    [0, 0, 0, 0, 2, 4, 4],
]
BB1 = [5, 3, 2, 6, 8, 2, 1]
BB2 = [9, 1, 7, 6, 4, 5, 0]
BB3 = [0, 9, 3, 7, 1, 9, 9]

rnd = random.Random(107)


def rmat(n, lo=-9, hi=9):
    return [[round(rnd.uniform(lo, hi), 3) for _ in range(n)] for _ in range(n)]


def rvec(n):
    return [round(rnd.uniform(-9, 9), 3) for _ in range(n)]


# --- legacy gauss / LU ---
for b in (B1, B2, B3):
    case("linalg_gauss_vector", A, b)
case("linalg_gauss_matrix", A, [list(B1), list(B2), list(B3)])
case("linalg_gauss_jordan", A, [[b] for b in B1])
case("linalg_gauss_jordan", A, [list(B1), list(B2), list(B3)])
case("linalg_gauss_jordan_inverse", A)
for op, arg in (("matrix", None), ("index", None), ("nrows", None),
                ("solve_vector", B1), ("solve_vector", B2),
                ("solve_matrix", [list(B1), list(B2), list(B3)]), ("inverse", None), ("determinant", None)):
    case("linalg_lu", A, op, arg)
case("linalg_lu", [[2, 3, 2, 5], [5, 1, 4, 5], [1, 12, 3, 1], [7, 3, 2, 2]], "determinant", None)
case("linalg_gauss_vector", [[1, 2], [2, 4]], [3, 6])
case("linalg_gauss_vector", [[1, 2, 3], [4, 5, 6]], [1, 2])
case("linalg_gauss_vector", A, [1, 2])
case("linalg_lu", [[0, 0], [0, 0]], "matrix", None)
case("linalg_lu", A, "solve_vector", [1, 2])
for _ in range(6):
    n = rnd.choice([2, 3, 4, 5])
    case("linalg_gauss_vector", rmat(n), rvec(n))
    case("linalg_gauss_jordan_inverse", rmat(n))

# --- tridiagonal ---
a = [0, 5, 9, 2, 4]
b = [2, 1, 3, 2, 6]
c = [3, 4, 1, 6]
case("linalg_tridiag_vector", a, b, c, B1)
case("linalg_tridiag_matrix", a, b, c, [list(B1), list(B2), list(B3)])
case("linalg_tridiag_vector", [0, 0], [0, 1], [5], [1, 2])
case("linalg_tridiag_vector", a, b, c, [1, 2])

# --- banded ---
for m, check in ((BANDED, True), (BANDED, False)):
    case("linalg_detect_banded", m, check)
case("linalg_detect_banded", [[0] * 10 for _ in range(10)], True)
case("linalg_detect_banded", [[1 if i == j else 0 for j in range(10)] for i in range(10)], True)
case("linalg_compact_banded", BANDED, 2, 1)
case("linalg_banded_lu", BANDED, 2, 1)
for bb in (BB1, BB2, BB3):
    case("linalg_banded_solve", BANDED, bb)
case("linalg_banded_solve", [[1, 2], [3, 4]], [1, 2])

# --- scalar equations ---
for a_, b_, c_ in ((1, -3, 2), (1, 2, 1), (1, 0, 1), (0, 2, -4), (0, 0, 5),
                   (2.5, -1.5, 0.25), (1, 1e-13, 1)):
    case("linalg_quadratic", a_, b_, c_)
    case("linalg_quadratic", a_, b_, c_, 1e-9)
for a_, b_, c_, d_ in ((1, -6, 11, -6), (1, 0, 0, -8), (1, 3, 3, 1), (0, 1, -3, 2),
                       (2, -4, -22, 24), (1, 0, -3, 2), (0, 0, 0, 5)):
    case("linalg_cubic", a_, b_, c_, d_)
for k, i in ((5, 2), (10, 3), (4, 5), (0, 0), (20, 10)):
    case("linalg_binom", k, i)


def _dispatch(fn, a):
    if fn == "linalg_gauss_vector":
        return list(gauss_vector_solver(a[0], a[1]))
    if fn == "linalg_gauss_matrix":
        return [list(r) for r in gauss_matrix_solver(a[0], [list(r) for r in a[1]]).rows()]
    if fn == "linalg_gauss_jordan":
        ra, rb = gauss_jordan_solver(a[0], a[1])
        return [[list(r) for r in ra.rows()], [list(r) for r in rb.rows()]]
    if fn == "linalg_gauss_jordan_inverse":
        return [list(r) for r in gauss_jordan_inverse(a[0]).rows()]
    if fn == "linalg_lu":
        lu = LUDecomposition(a[0])
        if a[1] == "matrix":
            return [list(r) for r in lu.matrix]
        if a[1] == "index":
            return list(lu.index)
        if a[1] == "nrows":
            return lu.nrows
        if a[1] == "solve_vector":
            return list(lu.solve_vector(a[2]))
        if a[1] == "solve_matrix":
            return [list(r) for r in lu.solve_matrix(a[2]).rows()]
        if a[1] == "inverse":
            return [list(r) for r in lu.inverse().rows()]
        if a[1] == "determinant":
            return lu.determinant()
    if fn == "linalg_tridiag_vector":
        return list(tridiagonal_vector_solver([a[0], a[1], a[2]], a[3]))
    if fn == "linalg_tridiag_matrix":
        return [list(r) for r in tridiagonal_matrix_solver([a[0], a[1], a[2]], a[3]).rows()]
    if fn == "linalg_detect_banded":
        from ezdxf.math.linalg import Matrix as _M

        return list(detect_banded_matrix(_M(matrix=a[0]), check_all=a[1]))
    if fn == "linalg_compact_banded":
        from ezdxf.math.linalg import Matrix as _M

        return [list(r) for r in compact_banded_matrix(_M(matrix=a[0]), a[1], a[2]).rows()]
    if fn == "linalg_banded_lu":
        from ezdxf.math.linalg import Matrix as _M

        m, m1, m2 = banded_matrix(_M(matrix=a[0]))
        lu = BandedMatrixLU(m, m1, m2)
        return [[list(r) for r in lu.upper.tolist()], [list(r) for r in lu.lower.tolist()],
                [int(v) for v in lu.index.tolist()]]
    if fn == "linalg_banded_solve":
        from ezdxf.math.linalg import Matrix as _M

        m, m1, m2 = banded_matrix(_M(matrix=a[0]))
        lu = BandedMatrixLU(m, m1, m2)
        return list(lu.solve_vector(a[1]))
    if fn == "linalg_quadratic":
        return list(quadratic_equation(*a))
    if fn == "linalg_cubic":
        return list(cubic_equation(*a))
    if fn == "linalg_binom":
        return binomial_coefficient(*a)
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except IndexError:
        return {"error": "IndexError"}


def test_linalg_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
