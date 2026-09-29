# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Python-value encoding shared by the document-layer parity tests: JSON
inputs to Python values and Python values to the type-tagged form the Rust
runners emit (`1` and `1.0` stay distinguishable)."""

from __future__ import annotations


def decode(v):
    """JSON value -> Python value as the runner decodes it."""
    if isinstance(v, dict):
        if "float" in v:
            return float(v["float"])
        if "tuple" in v:
            return tuple(decode(x) for x in v["tuple"])
        raise AssertionError(v)
    if isinstance(v, list):
        return [decode(x) for x in v]
    return v


def typed(v):
    if v is None:
        return ["none", ""]
    if isinstance(v, bool):
        return ["bool", "True" if v else "False"]
    if isinstance(v, int):
        return ["int", str(v)]
    if isinstance(v, float):
        return ["float", repr(v)]
    if isinstance(v, str):
        return ["str", v]
    if isinstance(v, bytes):
        return ["bytes", v.hex()]
    if isinstance(v, list):
        return ["list", [typed(x) for x in v]]
    if isinstance(v, tuple):
        return ["tuple", [typed(x) for x in v]]
    raise AssertionError(type(v))
