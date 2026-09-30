# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `OCS` and `UCS` against Rust (mirrors `test_610_ocs` / `test_611_ucs`).

Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import OCS, UCS, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(66)


def rv(scale=5):
    return [rnd.uniform(-scale, scale) for _ in range(3)]


EXTRUSIONS = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0], [1, 1, 1], [0, 0, 0], [0.01, 0.01, 1], [0.1, 0.2, 0.3]] + [rv() for _ in range(6)]
for e in EXTRUSIONS:
    case("ocs", e, "axes")
    for p in ([1, 2, 3], [0, 0, 0], rv()):
        case("ocs", e, "from_wcs", p)
        case("ocs", e, "to_wcs", p)

SPECS = [
    [[0, 0, 0], None, None, None],
    [[1, 2, 3], [1, 0, 0], [0, 1, 0], None],
    [[1, 2, 3], [1, 1, 0], None, [0, 0, 1]],
    [[1, 2, 3], None, [0, 1, 1], [1, 0, 0]],
    [[1, 2, 3], [1, 0, 0], [0, 1, 0], [0, 0, 1]],
    [[0, 0, 0], None, [0, 1, 0], None],
    [[0, 0, 0], [1, 0, 0], None, None],
    [[-1, 0, 4], [0, 0, 2], [0, 3, 0], None],
    [[0, 0, 0], [0, 0, 0], [0, 1, 0], None],
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 0]],
] + [[rv(), rv(), rv(), None] for _ in range(4)]
OPS = [
    [],
    [["rotate", [0, 0, 1], 0.5]],
    [["rotate", [1, 1, 1], -1.2]],
    [["rotate_local_x", 0.3]],
    [["rotate_local_y", 0.3]],
    [["rotate_local_z", 2.1]],
    [["shift", [1, -1, 2]]],
    [["rotate", [0, 0, 0], 1.0]],
    [["rotate_local_x", 0.4], ["rotate_local_z", 0.9], ["shift", [0.5, 0.5, 0.5]]],
]
for spec in SPECS:
    for ops in OPS:
        case("ucs", spec, ops, "axes")
        for p in ([1, 2, 3], rv()):
            for q in ("to_wcs", "from_wcs", "direction_to_wcs", "direction_from_wcs", "to_ocs", "direction_to_ocs"):
                case("ucs", spec, ops, q, p)
        for ang in (0, 30, 90, 200.5, -45):
            case("ucs", spec, ops, "to_ocs_angle_deg", ang)
            case("ucs", spec, ops, "to_ocs_angle_rad", math.radians(ang))


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def _opt(v):
    return None if v is None else Vec3(v)


def _dispatch(fn, a):
    if fn == "ocs":
        o = OCS(Vec3(a[0]))
        if a[1] == "axes":
            return [_v(o.ux), _v(o.uy), _v(o.uz), bool(o.transform)]
        return _v(getattr(o, a[1])(Vec3(a[2])))
    origin, ux, uy, uz = a[0]
    u = UCS(origin, _opt(ux), _opt(uy), _opt(uz))
    for name, *vals in a[1]:
        if name == "rotate":
            u = u.rotate(vals[0], vals[1])
        elif name == "shift":
            u = u.shift(vals[0])
        else:
            u = getattr(u, name)(*vals)
    q = a[2]
    if q == "axes":
        return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
    arg = a[3]
    if q == "direction_to_ocs":
        return _v(u.ucs_direction_to_ocs_direction(Vec3(arg)))
    if q in ("to_ocs_angle_deg", "to_ocs_angle_rad"):
        return getattr(u, q)(arg)
    return _v(getattr(u, q)(Vec3(arg)))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except TypeError:
        return {"error": "TypeError"}


def test_ucs_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
