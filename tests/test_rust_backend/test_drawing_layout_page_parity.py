# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `layout.Page.from_dxf_layout` (823) against Rust `dxf-drawing`.

The oracle reads the plot settings of real paperspace/modelspace LAYOUT
entities (ezdxf.new()); attributes not given keep the DXF defaults. All
rotations 0..3 plus invalid rotation values (treated as 0), values needing
`round(x, 1)`. The rest of 823 (Page/final_page_size/fit_to_page/Settings)
is covered by test_addons_layout_parity.py.
Python is the oracle.
"""

from __future__ import annotations

import pytest

pytest.importorskip("PIL")

import ezdxf  # noqa: E402
from ezdxf.addons.drawing import layout  # noqa: E402

from ._bridge import assert_parity

PKG, BIN = "dxf-drawing", "drawing_runner"

CASES: list[dict] = []


def case(attribs, space="Layout1"):
    CASES.append({"id": f"page:{len(CASES)}", "fn": "page_from_layout", "args": [attribs, space]})


case({})
case({}, "Model")
for rot in [0, 1, 2, 3, 4, -1]:
    case({"plot_rotation": rot, "paper_width": 297, "paper_height": 210, "top_margin": 1.5,
          "right_margin": 2.25, "bottom_margin": 3.35, "left_margin": 4.45})
case({"paper_width": 210.04, "paper_height": 296.96, "top_margin": 0.05, "right_margin": 0.15,
      "bottom_margin": 0.25, "left_margin": 0.35, "plot_rotation": 1})
case({"paper_width": 841.0, "paper_height": 1189.0, "plot_rotation": 3})
case({"paper_width": 279.4, "paper_height": 215.9, "plot_rotation": 2})
case({"paper_width": 0, "paper_height": 0})


def expected(c):
    attribs, space = c["args"]
    doc = ezdxf.new()
    lay = doc.layout(space)
    for k, v in attribs.items():
        lay.dxf.set(k, v)
    page = layout.Page.from_dxf_layout(lay)
    m = page.margins
    return [page.width, page.height, int(page.units), [m.top, m.right, m.bottom, m.left],
            page.max_width, page.max_height]


def test_page_from_dxf_layout_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
