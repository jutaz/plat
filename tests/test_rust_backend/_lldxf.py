# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Shared helpers for the `dxf-lldxf` parity tests."""

from __future__ import annotations

import json
from typing import Callable

from ._bridge import assert_parity

PKG = "dxf-lldxf"
BIN = "lldxf_runner"


def new_cases() -> tuple[list[dict], Callable]:
    cases: list[dict] = []

    def case(fn: str, *args) -> None:
        cases.append({"id": f"{fn}:{len(cases)}", "fn": fn, "args": list(args)})

    return cases, case


def norm(value):
    """JSON round trip: tuples become lists, like the Rust side emits them."""
    return json.loads(json.dumps(value))


def make_expected(table: dict[str, Callable]) -> Callable[[dict], object]:
    def expected(c: dict):
        try:
            return norm(table[c["fn"]](*c["args"]))
        except Exception as e:  # the exception type name is the contract
            return {"error": type(e).__name__}

    return expected


def check(cases, table, tmp_path) -> None:
    assert_parity(cases, make_expected(table), tmp_path, PKG, BIN)


def pairs(tags) -> list:
    return [[t[0], t[1]] for t in tags]
