# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: private `_fmt_*` helpers of `ezdxf.addons.dxf2code` (upstream
test_803_entities_to_code.py) called directly: Rust `dxf_addons3::dxf2code::fmt_*`
(runner `helpers_runner`).

The 802 helpers (`render_cell_background`, `VisibilityMap`, `set_border_style`) are
compared in test_addons_tablepainter_parity.py and the 806 `_write_*` helpers in
test_addons2_acadctb_parity.py. Vec3 values cross as 3-element arrays.
"""

from __future__ import annotations

from ezdxf.addons.dxf2code import _fmt_api_call, _fmt_dxf_tags, _fmt_list, _fmt_mapping
from ezdxf.lldxf.types import dxftag
from ezdxf.math import Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def vec(v):
    return [float(c) for c in v]


MAPPINGS = [
    [("a", 1), ("b", "str"), ("c", [0.0, 0.0, 0.0]), ("d", "xxx \"yyy\" 'zzz'")],
    [("k", 1.5), ("u", "\u00e4\u20ac"), ("n", None), ("t", True), ("f", 1e-7), ("big", 1e22)],
    [],
]
for m in MAPPINGS:
    case("fmt_mapping", m, 0)
    case("fmt_mapping", m, 8)

for lst in ([1, 2, 3], [1.0, 2.0, 3.0], [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0]], ["a", "b'c"], [[1.5, 2.5]], []):
    case("fmt_list", lst, 0)
    case("fmt_list", lst, 4)

case("fmt_api_call", "msp.add_line(", ["start", "end"], [("start", [0, 0]), ("end", [1, 0]), ("color", 7)])
case("fmt_api_call", "msp.add_text(", ["text"], [("text", 'a"b'), ("height", 2.5), ("layer", "L")])
case("fmt_api_call", "x(", ["missing"], [("color", 7)])
case("fmt_api_call", "x(", [], [])

case("fmt_dxf_tags", [(1, "TEXT"), (10, [1.0, 2.0, 3.0])], 0)
case("fmt_dxf_tags", [(1, 'q"uote'), (40, 2.5), (70, 3)], 4)
case("fmt_dxf_tags", [], 0)


def _py(v):
    return tuple(v) if isinstance(v, list) else v


def _vec_or(v):
    return Vec3(v) if isinstance(v, list) and len(v) == 3 else (tuple(v) if isinstance(v, list) else v)


def expected(c):
    fn, a = c["fn"], c["args"]
    if fn == "fmt_mapping":
        return list(_fmt_mapping({k: _vec_or(v) for k, v in a[0]}, a[1]))
    if fn == "fmt_list":
        return list(_fmt_list([_vec_or(v) if isinstance(v, list) else v for v in a[0]], a[1]))
    if fn == "fmt_api_call":
        return _fmt_api_call(a[0], a[1], {k: _vec_or(v) if k != "start" and k != "end" else tuple(v) for k, v in a[2]})
    return list(_fmt_dxf_tags([dxftag(code, _vec_or(v)) for code, v in a[0]], a[1]))


def test_dxf2code_private_helpers(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-addons3", "helpers_runner")
