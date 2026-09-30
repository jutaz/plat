# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `PassTroughUCS` against the default Rust `Ucs`.

Mirrors `test_612_ucs_pass_trough`: the passthrough system is the identity,
exactly what `Ucs::new` with all-`None` axes builds, so no runner change was
needed — only the oracle differs. The `points_*` variants loop the same code
path as the scalar queries. Python is the oracle.
"""

from __future__ import annotations

import random

from ezdxf.math import PassTroughUCS, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"ucs:{len(CASES)}", "fn": "ucs", "args": list(args)})


rnd = random.Random(23)
SPEC = [[0, 0, 0], None, None, None]
POINTS = [[1, 2, 3], [3, 4, 5], [0, 0, 0], [-1.5, 2.25, -3.75]] + [
    [round(rnd.uniform(-5, 5), 3) for _ in range(3)] for _ in range(4)
]

case(SPEC, [], "axes")
for p in POINTS:
    for q in ("to_wcs", "from_wcs", "direction_to_wcs", "direction_from_wcs", "to_ocs", "direction_to_ocs"):
        case(SPEC, [], q, p)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def _dispatch(a):
    u = PassTroughUCS()
    q = a[2]
    if q == "axes":
        return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
    arg = a[3]
    if q == "direction_to_ocs":
        return _v(u.ucs_direction_to_ocs_direction(Vec3(arg)))
    return _v(getattr(u, q)(Vec3(arg)))


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_passthrough_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
