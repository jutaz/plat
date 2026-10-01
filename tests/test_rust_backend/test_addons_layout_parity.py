# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: drawing.layout number logic against Rust (mirrors 823).

Page / Margins / Settings / final_page_size / limit_page_size / fit_to_page /
placement_matrix / Layout (render box given as explicit corner points).
`Page.from_dxf_layout` needs a DXF layout object: not ported.
Python is the oracle.
"""

from __future__ import annotations

import itertools
import random

import importlib.util
import sys
from pathlib import Path

import ezdxf
from ezdxf.math import BoundingBox2d, Vec2

from ._bridge import assert_parity

# `ezdxf.addons.drawing/__init__` imports the frontend (needs Pillow, absent in the
# bare test env); layout.py itself only needs ezdxf.math, so load it by path.
_spec = importlib.util.spec_from_file_location(
    "ezdxf_drawing_layout_oracle",
    Path(ezdxf.__file__).parent / "addons" / "drawing" / "layout.py",
)
L = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = L  # dataclasses needs the module registered
_spec.loader.exec_module(L)

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# page spec: [width, height, units, [top, right, bottom, left], max_width, max_height]
# settings spec: [content_rotation, fit_page, scale, page_alignment, output_coordinate_space]
def page(w, h, units=4, margins=(0, 0, 0, 0), mw=0.0, mh=0.0):
    return [w, h, units, list(margins), mw, mh]


def settings(rot=0, fit=True, scale=1.0, align=5, ocs=1_000_000):
    return [rot, fit, scale, align, ocs]


# --- upstream test_823_drawing_layout.py ---------------------------------
for _name, (_w, _h, _u) in L.PAGE_SIZES.items():
    case("page_props", page(_w, _h, int(_u)))
case("page_props", page(800, 600, 2))  # px
case("final_page_size", [100, 200], page(0, 0), settings(scale=1))
case("final_page_size", [1000, 2000], page(0, 0), settings(scale=1 / 50))
case("final_page_size", [100, 200], page(0, 0, 4, (20, 50, 20, 50)), settings())
case("final_page_size", [1000, 2000], page(0, 0, 4, (20, 50, 20, 50)), settings(scale=1 / 50))
case("final_page_size", [1000, 2000], page(0, 0, 4, (0, 0, 0, 0), 0, 841), settings(scale=1))
case("final_page_size", [2000, 1000], page(0, 0, 4, (0, 0, 0, 0), 841, 0), settings(scale=1))
for _c in ([100, 10], [10, 20], [400, 10], [50, 200]):
    case("fit_to_page", _c, page(200, 100))
    case("fit_to_page", _c, page(220, 120, 4, (10, 10, 10, 10)))
case("settings", 90)
case("settings", 45)
case("settings", 0)
case("settings", 180)
case("settings", 270)
case("settings", -90)

# --- edge cases ------------------------------------------------------------
case("fit_to_page", [0, 10], page(200, 100))
case("fit_to_page", [10, 0], page(200, 100))
case("fit_to_page", [10, 10], page(100, 100))
case("fit_to_page", [10, 10], page(10, 10, 1, (1, 2, 3, 4)))
case("fit_to_page", [10, 10], page(5, 5, 4, (10, 10, 10, 10)))
case("limit_page_size", 100, 0, 0, 0)
case("limit_page_size", 100, 50, 0, 0)
case("limit_page_size", 100, 50, 0, 25)
case("limit_page_size", 100, 50, 60, 0)
case("limit_page_size", 100, 50, 60, 40)
case("limit_page_size", 100, 50, 300, 300)
case("limit_page_size", 0, 50, 10, 10)
case("final_page_size", [0, 0], page(0, 0), settings())
case("final_page_size", [10, 10], page(0, 100), settings())
case("final_page_size", [10, 10], page(100, 0, 1), settings())
case("final_page_size", [10, 10], page(0.04, 0.04), settings())
case("final_page_size", [10, 10], page(1.25, 1.35, 3), settings())
case("page_props", page(0.25, 0.35))
case("page_props", page(1, 1, 2, (1, 2, 3, 4), 10, 20))
case("page_props", page(5, 3, 3, (0.1, 0.2, 0.3, 0.4), 7, 9))
case("page_props", page(3, 5, 5, (1, 2, 3, 4)))
case("page_props", page(4, 4, 1))
case("page_output_scale_factor", settings(ocs=1000), page(0, 0))
case("page_output_scale_factor", settings(ocs=1000), page(10, 20, 5))

# --- placement matrices ------------------------------------------------------
_box = [[0.0, 0.0], [100.0, 50.0]]
for _align, _top, _rot, _flip in itertools.product(range(1, 10), (True, False), (0, 90), (False, True)):
    case("layout_matrix", _box, _flip, page(297, 210, 4, (10, 10, 10, 10)), settings(_rot, True, 1.0, _align), _top)
for _rot in (0, 90, 180, 270):
    for _flip in (False, True):
        case("layout_matrix", [[-5.5, 3.25], [40.75, 17.5]], _flip, page(11, 8.5, 1, (0.5, 0.25, 0.5, 0.25)),
             settings(_rot, True, 1 / 50, 5), True)
        case("layout_matrix", [[-5.5, 3.25], [40.75, 17.5]], _flip, page(11, 8.5, 1, (0.5, 0.25, 0.5, 0.25)),
             settings(_rot, False, 1 / 50, 7), False)
case("layout_matrix", [[0, 0], [0, 0]], False, page(100, 100), settings(), True)
case("layout_matrix", [[0, 0], [10, 0]], False, page(100, 100), settings(), True)
case("layout_matrix", [[0, 0], [0, 10]], False, page(100, 100), settings(), True)
case("layout_matrix", [[0, 0], [10, 10]], False, page(0, 0), settings(), True)
case("layout_matrix", [[0, 0], [10, 10]], False, page(100, 100), settings(45), True)
case("layout_matrix", [[0, 0], [10, 10]], False, page(100, 100), settings(0, True, 1e-12), True)

_rng = random.Random(823)
for _ in range(80):
    _lo = [_rng.uniform(-100, 100), _rng.uniform(-100, 100)]
    _hi = [_lo[0] + _rng.uniform(0.5, 500), _lo[1] + _rng.uniform(0.5, 500)]
    _pg = page(
        _rng.choice([0, 100, 210.5, 11]),
        _rng.choice([0, 297, 150.25, 8.5]),
        _rng.choice([1, 2, 3, 4, 5]),
        [_rng.choice([0, 5, 12.5]) for _ in range(4)],
        _rng.choice([0, 0, 400]),
        _rng.choice([0, 0, 300]),
    )
    _st = settings(_rng.choice([0, 90, 180, 270]), _rng.random() < 0.7, _rng.choice([1.0, 0.1, 1 / 50, 3.3]),
                   _rng.randint(1, 9), _rng.choice([1_000_000, 1000, 1.0]))
    case("layout_full", [_lo, _hi], _rng.random() < 0.5, _pg, _st, _rng.random() < 0.5)


def _page(spec) -> L.Page:
    w, h, units, m, mw, mh = spec
    return L.Page(w, h, L.Units(units), L.Margins(*m), mw, mh)


def _settings(spec) -> L.Settings:
    rot, fit, scale, align, ocs = spec
    return L.Settings(
        content_rotation=rot, fit_page=fit, scale=scale,
        page_alignment=L.PageAlignment(align), output_coordinate_space=ocs,
    )


def _page_json(p: L.Page):
    return [p.width, p.height, int(p.units), list(p.margins), p.max_width, p.max_height]


def _layout(box, flip) -> L.Layout:
    return L.Layout(BoundingBox2d([Vec2(*box[0]), Vec2(*box[1])]), flip_y=flip)


def python_expected(c: dict):
    name, a = c["fn"], c["args"]
    try:
        if name == "page_props":
            p = _page(a[0])
            m = p.margins_in_mm
            lc, pt = _page(a[0]), _page(a[0])
            lc.to_landscape()
            pt.to_portrait()
            return [
                p.width_in_mm, p.height_in_mm, p.max_width_in_mm, p.max_height_in_mm,
                list(m), p.is_landscape, p.is_portrait,
                [list(v) for v in p.get_margin_rect(True)],
                [list(v) for v in p.get_margin_rect(False)],
                [lc.width, lc.height], [pt.width, pt.height],
            ]
        if name == "final_page_size":
            return _page_json(L.final_page_size(Vec2(*a[0]), _page(a[1]), _settings(a[2])))
        if name == "fit_to_page":
            return L.fit_to_page(Vec2(*a[0]), _page(a[1]))
        if name == "limit_page_size":
            return list(L.limit_page_size(*a))
        if name == "settings":
            _settings(settings(a[0]))
            return True
        if name == "page_output_scale_factor":
            return _settings(a[0]).page_output_scale_factor(_page(a[1]))
        if name in ("layout_matrix", "layout_full"):
            lay = _layout(a[0], a[1])
            pg, st = _page(a[2]), _settings(a[3])
            if name == "layout_full":
                final = lay.get_final_page(pg, st)
                m = lay.get_placement_matrix(final, st, a[4])
                return [_page_json(final), list(m)]
            return list(lay.get_placement_matrix(pg, st, a[4]))
    except (ValueError, ZeroDivisionError, TypeError, IndexError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(name)


def test_layout_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
