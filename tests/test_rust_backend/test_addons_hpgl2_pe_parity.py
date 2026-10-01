# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: hpgl2 polyline-encoded (PE) tokenizer helpers against Rust (mirrors 821).

`pe_encode`, `pe_decode`, `fractional_bits` including the upstream cases
(10525 in base 64/32, fractional round trip) plus seeded random probes.
Python is the oracle.
"""

from __future__ import annotations

import random

from ezdxf.addons.hpgl2.tokenizer import fractional_bits, pe_decode, pe_encode

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# upstream test_821_hpgl2_polygon_encoded.py
case("pe_encode", 10525, 0, 64)
case("pe_encode", 10525, 0, 32)
case("pe_encode", -10525, 0, 64)
case("pe_encode", -10525, 0, 32)
case("pe_decode", list(pe_encode(10525) + pe_encode(-10525)), 0, 64, 0)
case("pe_decode", list(pe_encode(10525, base=32) + pe_encode(-10525, base=32)), 0, 32, 0)
_n = fractional_bits(3)
case("fractional_bits", 3)
case("pe_encode", 10.525, _n, 64)
case("pe_decode", list(pe_encode(10.525, frac_bits=_n) + pe_encode(-10.525, frac_bits=_n)), _n, 64, 0)

# edge cases
for _v in (0, 0.0, -0.0, 1, -1, 0.5, 1.5, 2.5, -0.5, -1.5, -2.5, 31, 32, 63, 64, 4095, 4096):
    case("pe_encode", _v, 0, 64)
    case("pe_encode", _v, 0, 32)
    case("pe_encode", _v, 3, 64)
case("pe_encode", 1, -1, 64)  # negative shift count
case("pe_encode", 0, -1, 64)
case("pe_encode", 5, 0, 0)  # divmod by zero
case("pe_encode", 5, 0, 128)
case("pe_encode", 5000, 0, 200)  # byte out of range
case("pe_encode", "inf", 0, 64)
case("pe_encode", "-inf", 0, 64)
case("pe_encode", "nan", 0, 64)
case("fractional_bits", 0)
case("fractional_bits", 1)
case("fractional_bits", 2.5)
case("fractional_bits", -1)
case("fractional_bits", 0.15)
case("pe_decode", [], 0, 64, 0)
case("pe_decode", [62], 0, 64, 0)
case("pe_decode", [63, 64, 191], 0, 64, 0)
case("pe_decode", [200, 62, 200], 0, 64, 0)
case("pe_decode", [200, 201, 202], 0, 64, 1)
case("pe_decode", [200, 201, 202], 0, 64, 5)
case("pe_decode", [200, 201, 202], 0, 64, -1)
case("pe_decode", [200, 201, 202], 0, 64, -3)
case("pe_decode", [200, 201, 202], 0, 64, -4)
case("pe_decode", [100, 101, 102], 0, 32, 0)
case("pe_decode", [100, 70, 120], 4, 32, 0)
case("pe_decode", [200], -1, 64, 0)

_rng = random.Random(821)
for _ in range(120):
    _fb = _rng.choice([0, 0, 1, 3, 7, 10])
    _base = _rng.choice([64, 64, 32])
    _val = _rng.choice([
        _rng.uniform(-1e4, 1e4),
        float(_rng.randint(-10**6, 10**6)),
        _rng.randint(-10**6, 10**6),
        _rng.randint(-100, 100) + 0.5,
    ])
    case("pe_encode", _val, _fb, _base)
for _ in range(80):
    _fb = _rng.choice([0, 0, 1, 3, 7])
    _base = _rng.choice([64, 32])
    _vals = [_rng.uniform(-5e3, 5e3) for _ in range(_rng.randint(0, 6))]
    _s = b"".join(pe_encode(v, _fb, _base) for v in _vals)
    _s += bytes(_rng.choice([b"", b";", b"\x01"]))
    case("pe_decode", list(_s), _fb, _base, _rng.choice([0, 0, 0, 1, 2]))
for _ in range(60):
    _base = _rng.choice([64, 32])
    case("pe_decode", [_rng.randint(0, 255) for _ in range(_rng.randint(0, 12))], 0, _base, 0)


def python_expected(c: dict):
    name, a = c["fn"], c["args"]
    if name == "pe_encode" and isinstance(a[0], str):
        a = [float(a[0])] + a[1:]
    try:
        if name == "pe_encode":
            return list(pe_encode(a[0], a[1], a[2]))
        if name == "pe_decode":
            values, index = pe_decode(bytes(a[0]), frac_bits=a[1], base=a[2], start=a[3])
            return [values, index]
        if name == "fractional_bits":
            return fractional_bits(a[0])
    except (ValueError, ZeroDivisionError, OverflowError, IndexError, TypeError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(name)


def test_hpgl2_pe_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
