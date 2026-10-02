# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.MTextSurrogate (test_800) against Rust.

Each case builds a surrogate, runs a sequence of ops (render / subscript get /
set / `in`) and compares the TEXT entity attributes created by `render()` in a
real R12 layout against the attribute sets computed by Rust.

Not ported yet: `ezdxf.addons.mtxpl.MTextExplode` (portable with monospace
fonts, but needs a reusable `tools.text_layout` port that does not exist in
Rust; the one in dxf-lldxf is a private log-only script port). `__getitem__` of
method names (`render`) returns a bound method which has no JSON form.
"""

from __future__ import annotations

import ezdxf
import pytest
from ezdxf.addons import MTextSurrogate
from ezdxf.enums import MTextEntityAlignment

from ._bridge import run_rust_runner

CASES: list[dict] = []
ATTRS = [
    "text", "insert", "align_point", "layer", "color", "style", "height", "width",
    "text_generation_flag", "rotation", "oblique", "halign", "valign",
]
DATA_ATTRS = [
    "content", "insert", "line_spacing", "align", "char_height", "style", "oblique",
    "rotation", "width_factor", "mirror", "layer", "color", "line_height",
]


def case(text, insert, kwargs=None, ops=None) -> None:
    CASES.append(
        {
            "id": f"s:{len(CASES)}",
            "fn": "mtext_surrogate",
            "args": [text, list(insert), kwargs or {}, ops or [["render"]]],
        }
    )


for al in range(1, 10):
    for rot in (0, 45, -30, 90, 123.456):
        case("lineA\nlineB\nlineC", (1.5, -2.25, 3), {"align": al, "rotation": rot, "char_height": 2.5})
case("lineA\nlineB", (0, 0, 0), {"line_spacing": 1.0})
case("lineA\nlineB", (0, 0), {"align": 7, "line_spacing": 1.0})
case("lineA\nlineB", (0, 0), {"align": 4, "line_spacing": 1.0})
case("OneLine", (0, 0, 0))
case("OneLine", (3, 4), {"align": 5, "rotation": 30, "oblique": 15, "width_factor": 0.8, "layer": "L", "color": 3, "style": "S"})
case("", (0, 0))
case("a\n\nb\n", (1, 1), {"align": 6, "rotation": 17})
case("A\nB\nC", (0, 0), {"mirror": 4}, [["render"], ["render"]])
case("A\nB\nC", (0, 0), {"mirror": 2, "align": 8, "rotation": 10})
case("A\nB", (0.1, 0.2), {"rotation": 1e-7, "line_spacing": 3.3333333333})
case("Test\nTest", (0, 0), None, [["get", n] for n in DATA_ATTRS] + [["get", "nope"]])
case(
    "Test\nTest",
    (0, 0),
    None,
    [
        ["set", "layer", "modified"],
        ["get", "layer"],
        ["set", "rotation", 90.0],
        ["set", "nope", 1],
        ["set", "line_height", 1.0],
        ["contains", "layer"],
        ["contains", "nope"],
        ["render"],
    ],
)


def _attrs(e):
    return {k: (list(e.dxf.get(k)) if k in ("insert", "align_point") else e.dxf.get(k)) for k in ATTRS}


def expected(c):
    text, insert, kw, ops = c["args"]
    kw = dict(kw)
    if "align" in kw:
        kw["align"] = MTextEntityAlignment(kw["align"])
    mt = MTextSurrogate(text, tuple(insert), **kw)
    doc = ezdxf.new("R12")
    out = []
    for op in ops:
        try:
            if op[0] == "render":
                layout = doc.blocks.new(f"B{len(doc.blocks)}")
                mt.render(layout)
                out.append([_attrs(e) | {"text": e.dxf.text} for e in layout])
            elif op[0] == "get":
                v = mt[op[1]]
                out.append(list(v) if op[1] == "insert" else int(v) if op[1] == "align" else v)
            elif op[0] == "set":
                mt[op[1]] = op[2]
                out.append(None)
            elif op[0] == "contains":
                out.append(op[1] in mt)
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


def test_mtext_surrogate_parity(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-addons4", "addons4_runner")
    bad = []
    for c in CASES:
        want = expected(c)
        got = actual[c["id"]]
        if want != got:
            bad.append((c["id"], c["args"], want, got))
    assert not bad, str(bad)[:5000]
