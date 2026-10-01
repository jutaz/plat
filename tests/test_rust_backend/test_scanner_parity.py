# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TextScanner against Rust (mirrors 522).

Op-scripts over a fresh scanner; results or the first error name.
The scanner struct itself was already ported as parser machinery in
the 519/520/521 lane — this pins its public surface exactly,
including the ValueError/IndexError paths. Python is the oracle.
"""

from __future__ import annotations

from ezdxf.tools.text import TextScanner

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


case("scanner", "", [["props"], ["peek"], ["get"]])
case("scanner", "word", [["props"], ["peek"], ["peek", 1], ["peek", 2],
                         ["peek", 4], ["peek", -1], ["get"], ["peek"]])
case("scanner", "word", [["consume"], ["peek"]])
case("scanner", "word", [["consume", 2], ["peek"]])
case("scanner", "w", [["get"], ["props"]])
case("scanner", "w", [["consume", 0]])
case("scanner", "w", [["consume", -1]])
case("scanner", ";", [["find", ";", False]])
case("scanner", "word;", [["find", ";", False]])
case("scanner", "word;;", [["find", ";", False]])
case("scanner", "word\\;;", [["find", ";", True]])
case("scanner", "word\\n;", [["find", ";", True]])
case("scanner", "word\\;\\;;", [["find", ";", True]])
case("scanner", "\\", [["find", "\\", False]])
case("scanner", "a\\", [["find", "\\", False]])
case("scanner", "a\\", [["find", "\\", True]])
case("scanner", "a\\\\", [["find", "\\", True]])
case("scanner", "a\\\\\\", [["find", "\\", True]])
case("scanner", "", [["find", ";", False]])
case("scanner", "word", [["find", ";", False]])
case("scanner", "\\;", [["find", ";", True]])
case("scanner", "", [["substr", 0]])
case("scanner", "a", [["substr", 1]])
case("scanner", "ab", [["substr", 1]])
case("scanner", "ab", [["substr", 2]])
case("scanner", "ab", [["substr", 3]])
case("scanner", "abcdef", [["consume", 2], ["substr", 2], ["substr", 3],
                           ["substr", 4], ["substr", 10]])
case("scanner", "", [["substr", -1]])
case("scanner", "abcd", [["consume", 2], ["substr", 1]])
case("scanner", "abcdef", [["consume", 2], ["substr2", 2, 5], ["tail"], ["index"]])


def python_expected(c: dict):
    text, ops = c["args"]
    try:
        s = TextScanner(text)
        out = []
        for op in ops:
            out.append(_op(s, op))
        return out
    except (ValueError, TypeError, IndexError) as e:
        return {"error": type(e).__name__}


def _op(s, op):
    name = op[0]
    if name == "props":
        return [s.is_empty, s.has_data, s.index()]
    if name == "peek":
        return s.peek(*op[1:])
    if name == "get":
        return s.get()
    if name == "consume":
        s.consume(*op[1:])
        return None
    if name == "find":
        return s.find(op[1], escape=op[2])
    if name == "substr":
        return s.substr(op[1])
    if name == "substr2":
        return s.substr2(op[1], op[2])
    if name == "tail":
        return s.tail()
    if name == "index":
        return s.index()
    raise AssertionError(op)


def test_scanner_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
