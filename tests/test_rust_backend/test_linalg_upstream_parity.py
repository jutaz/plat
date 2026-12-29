# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream linalg.py (and legacy solvers) against Rust."""

from __future__ import annotations

import math
import os
import random
import sys

from ezdxf.math.linalg import (
    BandedMatrixLU,
    Matrix,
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
from ._legacy_linalg import (
    LUDecomposition,
    gauss_jordan_inverse,
    gauss_jordan_solver,
    gauss_matrix_solver,
    gauss_vector_solver,
)

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


INF_MAP = {"inf": float("inf"), "-inf": float("-inf"), "nan": float("nan")}


def _to_num(v):
    if isinstance(v, str) and v in INF_MAP:
        return INF_MAP[v]
    if isinstance(v, list):
        return [_to_num(x) for x in v]
    if isinstance(v, tuple):
        return [_to_num(x) for x in v]
    return v


def _norm(v):
    if isinstance(v, float):
        if math.isnan(v):
            return "nan"
        if math.isinf(v):
            return "inf" if v > 0 else "-inf"
        return v
    if isinstance(v, list):
        return [_norm(x) for x in v]
    if isinstance(v, tuple):
        return [_norm(x) for x in v]
    return v


# matrices
I2 = [[1.0, 0.0], [0.0, 1.0]]
SING = [[1.0, 2.0], [2.0, 4.0]]
NEAR = [[1.0, 1.0], [1.0, 1.0 + 1e-15]]
HUGE = [[1e300, 0.0], [0.0, 1e300]]
TINY = [[1e-300, 0.0], [0.0, 1e-300]]
INF_M = [["inf", 0.0], [0.0, 1.0]]
NAN_M = [["nan", 0.0], [0.0, 1.0]]

rnd = random.Random(7)
def rmat(n):
    return [[round(rnd.uniform(-5, 5), 3) for _ in range(n)] for _ in range(n)]


def rvec(n):
    return [round(rnd.uniform(-5, 5), 3) for _ in range(n)]


# --- gauss vector ---
for n in (1, 2, 5):
    A = rmat(n) if n > 1 else [[2.0]]
    if n == 1:
        A = [[2.0]]
    b = rvec(n)
    case("linalg_gauss_vector", A, b)
case("linalg_gauss_vector", [[2.0, 3.0], [5.0, 1.0]], [6.0, 9.0])
case("linalg_gauss_vector", SING, [1.0, 2.0])
case("linalg_gauss_vector", NEAR, [1.0, 2.0])
case("linalg_gauss_vector", HUGE, [1.0, 2.0])
case("linalg_gauss_vector", TINY, [1.0, 2.0])
case("linalg_gauss_vector", INF_M, [1.0, 2.0])
case("linalg_gauss_vector", NAN_M, [1.0, 2.0])
case("linalg_gauss_vector", [], [])
case("linalg_gauss_vector", [[1.0, 2.0], [3.0, 4.0]], [1.0])  # wrong shape
rg = random.Random(3)
for _ in range(60):
    n = rg.choice([1, 2, 3])
    A = [[rg.uniform(-5, 5) for _ in range(n)] for _ in range(n)]
    b = [rg.uniform(-5, 5) for _ in range(n)]
    case("linalg_gauss_vector", A, b)
    case("linalg_gauss_matrix", A, [ [rg.uniform(-5,5) for _ in range(n)] for _ in range(n)])
    case("linalg_gauss_jordan", A, [ [rg.uniform(-5,5) for _ in range(n)] for _ in range(n)])
    case("linalg_gauss_jordan_inverse", A)
    case("linalg_lu", A, "matrix")
    case("linalg_lu", A, "determinant")

# --- gauss matrix ---
for n in (1, 2, 5):
    A = rmat(n) if n > 1 else [[2.0]]
    if n == 1:
        A = [[2.0]]
    B = [rvec(n) for _ in range(n)]
    case("linalg_gauss_matrix", A, B)
case("linalg_gauss_matrix", SING, [[1.0, 2.0], [2.0, 4.0]])
case("linalg_gauss_matrix", NEAR, [[1.0, 2.0], [2.0, 4.0]])
case("linalg_gauss_matrix", [], [])
case("linalg_gauss_matrix", [[1.0, 2.0], [3.0, 4.0]], [[1.0]])  # wrong shape

# --- gauss jordan ---
for n in (1, 2, 5):
    A = rmat(n) if n > 1 else [[2.0]]
    if n == 1:
        A = [[2.0]]
    B = [rvec(n) for _ in range(n)]
    case("linalg_gauss_jordan", A, B)
case("linalg_gauss_jordan", SING, [[1.0, 0.0], [0.0, 1.0]])
case("linalg_gauss_jordan", NEAR, [[1.0, 0.0], [0.0, 1.0]])
case("linalg_gauss_jordan", [], [])

# --- gauss jordan inverse ---
for n in (1, 2, 5):
    A = rmat(n) if n > 1 else [[2.0]]
    if n == 1:
        A = [[2.0]]
    case("linalg_gauss_jordan_inverse", A)
case("linalg_gauss_jordan_inverse", SING)
case("linalg_gauss_jordan_inverse", NEAR)
case("linalg_gauss_jordan_inverse", [])

# --- LU ---
for n in (1, 2, 5):
    A = rmat(n) if n > 1 else [[2.0]]
    if n == 1:
        A = [[2.0]]
    case("linalg_lu", A, "matrix")
    case("linalg_lu", A, "index")
    case("linalg_lu", A, "nrows")
    case("linalg_lu", A, "determinant")
    b = rvec(n)
    case("linalg_lu", A, "solve_vector", b)
    B = [rvec(n) for _ in range(n)]
    case("linalg_lu", A, "solve_matrix", B)
    case("linalg_lu", A, "inverse")
case("linalg_lu", SING, "matrix")
case("linalg_lu", SING, "determinant")
case("linalg_lu", NEAR, "matrix")
case("linalg_lu", [], "matrix")

# --- tridiag vector ---
a = [0, 5, 9, 2, 4]
b = [2, 1, 3, 2, 6]
c = [3, 4, 1, 6]
case("linalg_tridiag_vector", a, b, c, [6, 9, 5, 4, 8])
case("linalg_tridiag_vector", [0, 0], [0, 1], [5], [1, 2])
case("linalg_tridiag_vector", a, b, c, [1, 2])  # wrong len
case("linalg_tridiag_vector", [0, 0], [1, 0], [5], [1, 2])  # singular
# empty diagonals are not distinguishable at the Rust boundary; skipped
case("linalg_tridiag_vector", [1e300, 2], [3, 4], [5], [6, 7])
case("linalg_tridiag_vector", ["inf", 2], [3, 4], [5], [6, 7])
case("linalg_tridiag_vector", ["nan", 2], [3, 4], [5], [6, 7])

# --- tridiag matrix ---
case("linalg_tridiag_matrix", a, b, c, [[6, 9, 5, 4, 8], [5, 10, 6, 3, 2]])
case("linalg_tridiag_matrix", [0, 0], [0, 1], [5], [[1, 2], [3, 4]])
case("linalg_tridiag_matrix", a, b, c, [[1, 2]])  # wrong rows
case("linalg_tridiag_matrix", [0, 1], [2, 3], [4], [[1, 2], [3, 4], [5, 6]])
case("linalg_tridiag_matrix", [0, 1, 2], [3, 4, 5], [6, 7], [[1, 0, 0], [0, 1, 0], [0, 0, 1]])
case("linalg_tridiag_matrix", [0, 2], [1e300, 1], [2], [[1, 2]])
case("linalg_tridiag_matrix", [0, "inf"], [1, 2], [3], [[1, 2]])

# --- detect/compact banded ---
BANDED = [
    [3, 1, 0, 0, 0, 0, 0],
    [4, 1, 5, 0, 0, 0, 0],
    [9, 2, 6, 5, 0, 0, 0],
    [0, 3, 5, 8, 9, 0, 0],
    [0, 0, 7, 9, 3, 2, 0],
    [0, 0, 0, 3, 8, 4, 6],
    [0, 0, 0, 0, 2, 4, 4],
]
for check in (True, False):
    case("linalg_detect_banded", BANDED, check)
case("linalg_detect_banded", [[0] * 10 for _ in range(10)], True)
case("linalg_detect_banded", [[1 if i == j else 0 for j in range(10)] for i in range(10)], True)
case("linalg_detect_banded", [], True)
case("linalg_detect_banded", [[1, 2, 0], [3, 4, 5], [0, 6, 7]], True)
case("linalg_detect_banded", [[1, 2, 0], [3, 4, 5], [0, 6, 7]], False)
case("linalg_detect_banded", [[1, 0, 2], [0, 1, 0], [3, 0, 1]], True)
case("linalg_detect_banded", [[1, 0, 0], [0, 1, 0], [0, 0, 1]], False)
case("linalg_detect_banded", [[1e300, 1, 0], [2, 3, 4], [0, 5, 6]], True)
case("linalg_detect_banded", [[1, 2, 3], [4, 5, 6], [7, 8, 9]], True)
case("linalg_compact_banded", BANDED, 2, 1)
case("linalg_compact_banded", BANDED, 10, 10)
case("linalg_compact_banded", BANDED, -1, 1)  # error
case("linalg_compact_banded", [], 1, 1)

# --- banded lu/solve ---
case("linalg_banded_lu", BANDED, 2, 1)
case("linalg_banded_lu", [[1, 2, 0], [3, 4, 5], [0, 6, 7]], 1, 1)
case("linalg_banded_lu", [[2, 1, 0, 0], [1, 2, 1, 0], [0, 1, 2, 1], [0, 0, 1, 2]], 1, 1)
case("linalg_banded_lu", [[1e300, 1, 0], [2, 3, 4], [0, 5, 6]], 1, 1)
case("linalg_banded_lu", [[1, 0, 0], [0, 1, 0], [0, 0, 1]], 0, 0)
case("linalg_banded_solve", BANDED, [5, 3, 2, 6, 8, 2, 1])
case("linalg_banded_solve", [[1, 2], [3, 4]], [1, 2])  # not banded? still run
case("linalg_banded_solve", BANDED, ["inf", 1, 2, 3, 4, 5, 6])

# --- binomial ---
for k in (0, 1, 2, 5, 10, 30, 60):
    for i in (0, 1, 2, k // 2, k - 1, k, k + 1):
        case("linalg_binom", k, i)
# k above 2**53 and near 2**63 with small i (overflow / integer rounding)
for k in (2**53 + 1, 2**53 + 3, 2**60, 2**62, 2**63 - 1, 2**63 - 2):
    for i in (0, 1, 2, 3, 4, 5, 7, 17, 20):
        case("linalg_binom", k, i)
case("linalg_binom", -1, 0)
case("linalg_binom", 5, -1)
case("linalg_binom", 0, 0)
case("linalg_binom", 1, 1)
case("linalg_binom", 10, 11)

# --- quadratic ---
for a_, b_, c_ in ((1, -3, 2), (1, 2, 1), (1, 0, 1), (0, 2, -4), (0, 0, 5),
                   (2.5, -1.5, 0.25), (1, 1e-13, 1)):
    case("linalg_quadratic", a_, b_, c_)
    case("linalg_quadratic", a_, b_, c_, 1e-9)
case("linalg_quadratic", 0, 0, 0)
case("linalg_quadratic", 1, 0, 0)
case("linalg_quadratic", 1e300, 1e300, 1e300)
case("linalg_quadratic", 1e-300, 1e-300, 1e-300)
case("linalg_quadratic", "inf", 1, 1)
case("linalg_quadratic", "nan", 1, 1)
case("linalg_quadratic", 1, 1, 1, -1)  # bad tol
case("linalg_quadratic", 0, 2, -4, 1e-9)  # leading ~0
# double/triple roots handled above
# random
rr = random.Random(1)
for _ in range(120):
    case("linalg_quadratic", rr.uniform(-5, 5), rr.uniform(-5, 5), rr.uniform(-5, 5))

# --- cubic ---
for a_, b_, c_, d_ in ((1, -6, 11, -6), (1, 0, 0, -8), (1, 3, 3, 1), (0, 1, -3, 2),
                       (2, -4, -22, 24), (1, 0, -3, 2), (0, 0, 0, 5)):
    case("linalg_cubic", a_, b_, c_, d_)
case("linalg_cubic", 0, 0, 0, 0)
case("linalg_cubic", 1, 0, 0, 0)
case("linalg_cubic", 1e300, 1e300, 1e300, 1e300)
case("linalg_cubic", 1e-300, 1e-300, 1e-300, 1e-300)
case("linalg_cubic", "inf", 1, 1, 1)
case("linalg_cubic", "nan", 1, 1, 1)
case("linalg_cubic", 0, 0, 1, -1)  # leading zeros -> quadratic
# random
rr2 = random.Random(2)
for _ in range(120):
    case("linalg_cubic", rr2.uniform(-5, 5), rr2.uniform(-5, 5), rr2.uniform(-5, 5), rr2.uniform(-5, 5))

# extra inf/nan and error cases
for i in range(30):
    case("linalg_quadratic", "inf", float(i), float(i))
    case("linalg_quadratic", "nan", float(i), float(i))
    case("linalg_cubic", "inf", float(i), float(i), float(i))
    case("linalg_cubic", "nan", float(i), float(i), float(i))
    case("linalg_tridiag_vector", ["inf", 2], [3, 4], [5], [6, 7])
    case("linalg_banded_solve", BANDED, ["inf", 1, 2, 3, 4, 5, 6])
    case("linalg_binom", -1, i)
    case("linalg_binom", i, -1)

# --- binom ---
for k, i in ((5, 2), (10, 3), (4, 5), (0, 0), (20, 10)):
    case("linalg_binom", k, i)
case("linalg_binom", -1, 0)
case("linalg_binom", 5, -1)
case("linalg_binom", 34, 17)
case("linalg_binom", 0, 5)


# --- extra cubic upstream cases (double/triple roots, D around 0, large/small) ---
rc = random.Random(99)
for _ in range(300):
    a_ = rc.choice([rc.uniform(-5, 5), 1.0, 0.0, 1e300, 1e-300, rc.uniform(-1e-6, 1e-6)])
    b_ = rc.choice([rc.uniform(-5, 5), 2.0, 0.0, 1e300, 1e-300])
    c_ = rc.choice([rc.uniform(-5, 5), 3.0, 0.0, 1e300, 1e-300])
    d_ = rc.choice([rc.uniform(-5, 5), 4.0, 0.0, 1e300, 1e-300])
    case("linalg_cubic", a_, b_, c_, d_)

# --- binom all k 0..40 with several i ---
for k in range(0, 41):
    for i in (0, 1, k // 2, k):
        case("linalg_binom", k, i)
case("linalg_binom", 100, 50)
case("linalg_binom", 1000, 500)
case("linalg_binom", 1100, 550)

# --- empty matrices for every function ---
case("linalg_gauss_vector", [], [])
case("linalg_gauss_matrix", [], [])
case("linalg_gauss_jordan", [], [])
case("linalg_gauss_jordan_inverse", [])
case("linalg_lu", [], "matrix")
case("linalg_tridiag_matrix", [], [], [], [])
case("linalg_detect_banded", [], True)
case("linalg_compact_banded", [], 1, 1)
case("linalg_quadratic", 0, 0, 0)
case("linalg_cubic", 0, 0, 0, 0)

# --- tridiagonal diagonals wrong length ---
case("linalg_tridiag_vector", [1, 2, 3], [1, 2], [1, 2], [1, 2, 3])
case("linalg_tridiag_vector", [1, 2, 3], [1, 2, 3], [1, 2, 3, 4], [1, 2, 3])
case("linalg_tridiag_vector", [1, 2, 3], [1, 2, 3], [1, 2], [1, 2, 3, 4])

# --- band widths negative or too large ---
case("linalg_compact_banded", BANDED, -1, 1)
case("linalg_compact_banded", BANDED, 1, -1)
case("linalg_compact_banded", BANDED, 100, 1)
case("linalg_compact_banded", BANDED, 1, 100)

# --- more error cases ---
for i in range(20):
    case("linalg_compact_banded", BANDED, -i - 1, 1)
    case("linalg_compact_banded", BANDED, 1, -i - 1)
    case("linalg_tridiag_vector", [1, 2, 3], [1, 2, 3], [1, 2], [1, 2, 3, 4])
    case("linalg_quadratic", 1, 1, 1, -1)
def _dispatch(fn, a):
    a = [_to_num(x) for x in a]
    if fn == "linalg_gauss_vector":
        return list(gauss_vector_solver(a[0], a[1]))
    if fn == "linalg_gauss_matrix":
        r = gauss_matrix_solver(a[0], a[1])
        return [list(row) for row in r.rows()] if hasattr(r, "rows") else [list(row) for row in r.matrix.tolist()]
    if fn == "linalg_gauss_jordan":
        ra, rb = gauss_jordan_solver(a[0], a[1])
        return [[list(r) for r in ra.matrix.tolist()], [list(r) for r in rb.matrix.tolist()]]
    if fn == "linalg_gauss_jordan_inverse":
        r = gauss_jordan_inverse(a[0])
        return [list(row) for row in r.matrix.tolist()]
    if fn == "linalg_lu":
        lu = LUDecomposition(a[0])
        op = a[1]
        if op == "matrix":
            return [list(r) for r in lu.matrix]
        if op == "index":
            return [int(v) for v in lu.index]
        if op == "nrows":
            return len(lu.matrix)
        if op == "solve_vector":
            return list(lu.solve_vector(a[2]))
        if op == "solve_matrix":
            r = lu.solve_matrix(a[2])
            return [list(row) for row in r.matrix.tolist()]
        if op == "inverse":
            r = lu.inverse()
            return [list(row) for row in r.matrix.tolist()]
        if op == "determinant":
            return lu.determinant()
    if fn == "linalg_tridiag_vector":
        return list(tridiagonal_vector_solver([a[0], a[1], a[2]], a[3]))
    if fn == "linalg_tridiag_matrix":
        r = tridiagonal_matrix_solver([a[0], a[1], a[2]], a[3])
        return [list(row) for row in r.matrix.tolist()]
    if fn == "linalg_detect_banded":
        from ezdxf.math.linalg import Matrix as _M
        return list(detect_banded_matrix(_M(matrix=a[0]), check_all=a[1]))
    if fn == "linalg_compact_banded":
        from ezdxf.math.linalg import Matrix as _M
        r = compact_banded_matrix(_M(matrix=a[0]), a[1], a[2])
        return [list(row) for row in r.matrix.tolist()]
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
        return _norm(_dispatch(c["fn"], c["args"]))
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except IndexError:
        return {"error": "IndexError"}
    except TypeError:
        return {"error": "TypeError"}
    except OverflowError:
        return {"error": "OverflowError"}


def test_linalg_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
