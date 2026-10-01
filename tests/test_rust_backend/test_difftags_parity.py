# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.tools.difftags` (diff_tags, round_tags, print_diff) vs Rust.

Mirrors `test_528_difftags.py` and adds randomized sequences (including
>= 200 element sequences that trigger difflib's autojunk heuristic),
vertex/binary tags and rounding. Tags cross the bridge as
`[kind, code, value]` triples (`_tags.freeze_tags`).
"""

from __future__ import annotations

import random
from contextlib import redirect_stdout
from io import StringIO

from ezdxf.lldxf.tags import Tags
from ezdxf.tools import difftags

from ._bridge import assert_parity
from ._tags import freeze_tags, thaw_all

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def t(code, value):
    return ["tag", code, value]


A, B, C, D = (t(0, f"Tag{c}") for c in "ABCD")
VERT = ["vertex", 10, [1.0, 2.0, 3.0]]
VERT2 = ["vertex", 10, [1.0, 2.0]]
BIN = ["binary", 310, "0A0B"]

# --- upstream test_528 sequences
PAIRS = [
    ([A, B], [A, B]),
    ([A, VERT], [A, VERT]),
    ([A, B], [C, A, B]),
    ([A, B], [A, C, B]),
    ([A, B], [A, B, C]),
    ([A, B], [A, C]),
    ([A, B, C], [A, D, C]),
    ([A, B, C], [A, B]),
    ([A, B, C], [A, C]),
    ([], []),
    ([], [A, B]),
    ([A, B], []),
    ([A, B, C, D], [D, C, B, A]),
    ([A, VERT, BIN], [A, VERT2, BIN]),
    ([t(40, 1), t(70, 5)], [t(40, 1.0), t(70, 5)]),
]
for a, b in PAIRS:
    case("diff_tags", a, b, None)
    case("diff_tags", a, b, 3)
    case("print_diff", a, b, None)

F1 = [t(40, 1.0001), t(40, 2.0001)]
F2 = [t(40, 1.0002), t(40, 2.0002)]
case("round_tags", F1, 3)
case("diff_tags", F1, F2, 3)
case("diff_tags", F1, F2, None)
case("print_diff", F1, F2, 3)
case("round_tags", [t(40, 2.5), t(40, 0.125), t(40, -1.0005), t(70, 7), t(1, "x")], 0)
case("round_tags", [t(40, 2.675), t(40, 1234.56789), VERT, BIN, ["vertex", 11, [0.00049, 0.0005]]], 3)
case("print_diff", [t(1, "it's"), t(1, 'say "x"'), t(1, "a\\b"), t(40, 1e-7)], [t(1, "z"), t(40, 2.5), VERT2], None)

# --- randomized sequences, incl. autojunk (>= 200 items)
rng = random.Random(528)
ALPHABET = [t(0, "L"), t(0, "M"), t(8, "0"), t(10, 1.0), t(70, 1), VERT, VERT2, BIN, t(40, 0.1234), t(40, 0.1239)]
for n, m, alpha in [(8, 9, 3), (20, 25, 5), (40, 35, 10), (60, 60, 4), (250, 260, 6), (300, 280, 3), (220, 210, 10)]:
    for _ in range(3):
        a = [rng.choice(ALPHABET[:alpha]) for _ in range(n)]
        b = [rng.choice(ALPHABET[:alpha]) for _ in range(m)]
        case("diff_tags", a, b, None)
        case("diff_tags", a, b, 2)
case("print_diff", [rng.choice(ALPHABET) for _ in range(30)], [rng.choice(ALPHABET) for _ in range(30)], 2)


def run(fn: str, a, b=None, nd=None):
    pa = Tags(thaw_all(a))
    if fn == "round_tags":
        return freeze_tags(difftags.round_tags(pa, b))
    pb = Tags(thaw_all(b))
    ops = list(difftags.diff_tags(pa, pb, nd))
    if fn == "diff_tags":
        return [[o.opcode.name, o.i1, o.i2, o.j1, o.j2] for o in ops]
    buf = StringIO()
    with redirect_stdout(buf):
        difftags.print_diff(pa, pb, ops)
    return buf.getvalue()


def python_expected(c: dict):
    a = c["args"]
    if c["fn"] == "round_tags":
        return run("round_tags", a[0], a[1])
    return run(c["fn"], a[0], a[1], a[2])


def test_difftags_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
