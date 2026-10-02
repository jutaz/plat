# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ``render_line_with_tabs`` of test_517_text_layout (TestLeftLine tab tests).

``render_line_with_tabs`` is a test helper, not library API: every cell gets the
"TEXT" renderer, the cell following a Tabulator gets "TAB-TEXT" and is appended
with ``append_with_tab``. The Rust side replays the same sequence through the
``dxf-textlayout`` op-script driver (the harness of test_text_layout_parity) and the
upstream literal expectations are asserted on the Rust log as well.
"""

from __future__ import annotations

import pytest

from ._lldxf import make_expected, new_cases
from .test_text_layout_parity import layout_script, new, call, ref, rect, tab, LOG

CASES, case = new_cases()
TABLE = {"layout_script": layout_script}


def render_line_with_tabs(kind, width, stops, cells, content, space, tabw=0.0):
    head = new("line", kind, width, stops) if kind in ("LeftLine", "JustifiedLine") else new("line", kind, width)
    ops = [head, ["str2cells", "c", cells, content, space, tabw]]
    pending = None
    for i, ch in enumerate(cells):
        if pending is not None:
            ops.append(["set", f"c{i}", "renderer", rect("TAB-TEXT")])
            ops.append(call(None, "line", "append_with_tab", ref(f"c{i}"), ref(f"c{pending}")))
            pending = None
        elif ch == "#":
            pending = i
        else:
            if ch in "tf":
                ops.append(["set", f"c{i}", "renderer", rect("TEXT")])
            ops.append(call(None, "line", "append", ref(f"c{i}")))
    return ops + [call(None, "line", "place", 0, 0), call(None, "line", "render"), LOG]


UPSTREAM = {
    "left": (
        [tab(6, 0), tab(12, 0)], "t#t#t t", 0.0,
        ["TEXT(0.0, -1.0, 2.0, 0.0)", "TAB-TEXT(6.0, -1.0, 8.0, 0.0)",
         "TAB-TEXT(12.0, -1.0, 14.0, 0.0)", "TEXT(14.5, -1.0, 16.5, 0.0)"],
    ),
    "no_stops": (
        None, "t#t", 0.5,
        ["TEXT(0.0, -1.0, 2.0, 0.0)", "TAB-TEXT(2.5, -1.0, 4.5, 0.0)"],
    ),
    "center": (
        [tab(6, 2), tab(12, 2)], "t#t#t t", 0.0,
        ["TEXT(0.0, -1.0, 2.0, 0.0)", "TAB-TEXT(5.0, -1.0, 7.0, 0.0)",
         "TAB-TEXT(11.0, -1.0, 13.0, 0.0)", "TEXT(13.5, -1.0, 15.5, 0.0)"],
    ),
    "right": (
        [tab(6, 1), tab(12, 1)], "t#t#t t", 0.0,
        ["TEXT(0.0, -1.0, 2.0, 0.0)", "TAB-TEXT(4.0, -1.0, 6.0, 0.0)",
         "TAB-TEXT(10.0, -1.0, 12.0, 0.0)", "TEXT(12.5, -1.0, 14.5, 0.0)"],
    ),
}

for _name, (_stops, _cells, _tabw, _) in UPSTREAM.items():
    case("layout_script", render_line_with_tabs("LeftLine", 20, _stops, _cells, 2, 0.5, _tabw))
# variants beyond upstream
for _kind in ("JustifiedLine", "CenterLine", "RightLine"):
    case("layout_script", render_line_with_tabs(_kind, 20, [tab(6, 1)], "t#t#t t", 2, 0.5))
for _k in (0, 1, 2):
    case("layout_script", render_line_with_tabs("LeftLine", 20, [tab(3, _k), tab(9, _k)], "t#t#t", 3, 0.5, 0.25))
    case("layout_script", render_line_with_tabs("LeftLine", 5, [tab(2, _k)], "t#t#t", 3, 0.5, 0.25))


def test_text_layout_tabs_match_python(tmp_path):
    from ._bridge import assert_parity

    assert_parity(CASES, make_expected(TABLE), tmp_path, "dxf-textlayout", "textlayout_runner")


@pytest.mark.parametrize("name", list(UPSTREAM))
def test_rust_matches_upstream_literals(name, tmp_path):
    stops, cells, tabw, expected = UPSTREAM[name]
    c = {"id": "x", "fn": "layout_script",
         "args": [render_line_with_tabs("LeftLine", 20, stops, cells, 2, 0.5, tabw)]}
    case_ = [c]
    from ._bridge import assert_parity

    # python oracle must equal the upstream literal, and Rust must equal the oracle
    py = make_expected(TABLE)(c)
    assert py[-1] == expected
    assert_parity(case_, make_expected(TABLE), tmp_path, "dxf-textlayout", "textlayout_runner")
