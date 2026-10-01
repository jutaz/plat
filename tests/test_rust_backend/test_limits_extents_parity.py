# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: layout limits, extents and viewports (upstream test_425_limits_and_extents.py).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on
the Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Everything in the upstream test is ported (R12 and R2000 for the module level
fixture, R2013 for the reset_main_viewport test). Additional cases cover the
paper unit / scale / margin branches of `reset_paper_limits` and
`default_viewport_config`, which the upstream test leaves untouched.

Nothing is left out as non-portable.
"""

from __future__ import annotations

import ezdxf
from ezdxf.math import Vec2, Vec3

from ._bridge import assert_parity

VERSIONS = {"r12": "AC1009", "r2000": "AC1015", "r2013": "AC1027"}


def hget(var):
    return {"op": "header_get", "var": var}


def lattr(layout, attr):
    return {"op": "layout_attr", "layout": layout, "attr": attr}


def lset(layout, attr, value):
    return {"op": "set_layout_attr", "layout": layout, "attr": attr, "value": value}


def reset_extents(layout, lo=None, hi=None):
    return {"op": "reset_extents", "layout": layout, "min": lo, "max": hi}


def reset_limits(layout, lo=None, hi=None):
    return {"op": "reset_limits", "layout": layout, "min": lo, "max": hi}


PAPER = [lattr("Layout1", k) for k in ("limmin", "limmax")]

PAPER_SETUP = [
    lset("Layout1", "left_margin", 7.5),
    lset("Layout1", "right_margin", 3.25),
    lset("Layout1", "bottom_margin", 2.0),
    lset("Layout1", "top_margin", 1.5),
    lset("Layout1", "plot_origin_x_offset", 12.5),
    lset("Layout1", "plot_origin_y_offset", -4.0),
]

CASES = {
    "new_doc_extents": [hget("$EXTMIN"), hget("$EXTMAX")],
    "new_doc_limits": [hget("$LIMMIN"), hget("$LIMMAX")],
    "default_modelspace_extents": [lattr("Model", "extmin"), lattr("Model", "extmax")],
    "default_modelspace_limits": [lattr("Model", "limmin"), lattr("Model", "limmax")],
    "default_layout1_extents": [lattr("Layout1", "extmin"), lattr("Layout1", "extmax")],
    "default_layout1_limits": PAPER + [{"op": "reset_paper_limits", "layout": "Layout1"}] + PAPER,
    "reset_modelspace_extents": [
        reset_extents("Model", [-100, -100, -100], [100, 100, 100]),
        lattr("Model", "extmin"), lattr("Model", "extmax"),
        {"op": "update_extents"},
        hget("$EXTMIN"), hget("$EXTMAX"),
        reset_extents("Model"),
        lattr("Model", "extmin"), lattr("Model", "extmax"),
    ],
    "reset_modelspace_limits": [
        reset_limits("Model", [-10, -10], [300, 50]),
        lattr("Model", "limmin"), lattr("Model", "limmax"),
        {"op": "update_limits"},
        hget("$LIMMIN"), hget("$LIMMAX"),
        reset_limits("Model"),
        lattr("Model", "paper_width"), lattr("Model", "paper_height"),
        lattr("Model", "limmin"), lattr("Model", "limmax"),
    ],
    "default_active_msp_vport_config": [{"op": "vport_active"}],
    "default_active_layout1_viewport": [{"op": "viewports", "layout": "Layout1"}],
    "reset_layout1_active_viewport": [
        {"op": "reset_main_viewport", "layout": "Layout1"},
        lattr("Layout1", "paper_width"), lattr("Layout1", "paper_height"),
        {"op": "viewports", "layout": "Layout1"},
    ],
    # beyond upstream
    "paper_limits_inch": [lset("Layout1", "plot_paper_units", 0)] + PAPER_SETUP
    + [{"op": "reset_paper_limits", "layout": "Layout1"}] + PAPER,
    "paper_limits_mm": [lset("Layout1", "plot_paper_units", 1)] + PAPER_SETUP
    + [{"op": "reset_paper_limits", "layout": "Layout1"}] + PAPER,
    "paper_limits_reset_defaults": PAPER_SETUP
    + [reset_limits("Layout1"), lattr("Layout1", "limmin"), lattr("Layout1", "limmax")],
    "viewport_config_scaled": [
        lset("Layout1", "plot_paper_units", 0),
        lset("Layout1", "scale_numerator", 1.0),
        lset("Layout1", "scale_denominator", 2.0),
    ] + PAPER_SETUP + [
        {"op": "reset_main_viewport", "layout": "Layout1"},
        {"op": "reset_main_viewport", "layout": "Layout1"},
        {"op": "viewports", "layout": "Layout1"},
        {"op": "reset_main_viewport", "layout": "Layout1", "center": [10, 20], "size": [30, 40]},
        {"op": "viewports", "layout": "Layout1"},
    ],
    "viewport_zero_scale": [
        lset("Layout1", "scale_numerator", 0.0),
        {"op": "reset_main_viewport", "layout": "Layout1"},
        {"op": "viewports", "layout": "Layout1"},
    ],
    "zero_extents_keep_header": [
        reset_extents("Model", [0, 0, 0], [0, 0, 0]),
        {"op": "update_extents"},
        hget("$EXTMIN"), hget("$EXTMAX"),
    ],
    "paperspace_extents_and_limits": [
        reset_extents("Layout1", [1, 2, 3], [4, 5, 6]),
        reset_limits("Layout1", [-1, -2], [7, 8]),
        {"op": "update_extents"}, {"op": "update_limits"},
        hget("$PEXTMIN"), hget("$PEXTMAX"), hget("$PLIMMIN"), hget("$PLIMMAX"),
        hget("$EXTMIN"), hget("$LIMMAX"),
    ],
    "missing_layout": [lattr("Nope", "extmin"), reset_extents("Nope"), {"op": "viewports", "layout": "Nope"}],
}


def norm(value):
    if isinstance(value, (Vec2, Vec3, tuple, list)):
        return [float(x) for x in value]
    return value


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "header_get":
                value = norm(doc.header[s["var"]])
            elif op == "layout_attr":
                value = norm(doc.layout(s["layout"]).dxf.get(s["attr"]))
            elif op == "set_layout_attr":
                setattr(doc.layout(s["layout"]).dxf, s["attr"], s["value"])
            elif op == "reset_extents":
                lo, hi = s["min"], s["max"]
                lay = doc.layout(s["layout"])
                lay.reset_extents(*([lo, hi] if lo is not None else []))
            elif op == "reset_limits":
                doc.layout(s["layout"]).reset_limits(s["min"], s["max"])
            elif op == "reset_paper_limits":
                doc.layout(s["layout"]).reset_paper_limits()
            elif op == "update_extents":
                doc.update_extents()
            elif op == "update_limits":
                doc.update_limits()
            elif op == "vport_active":
                config = doc.viewports.get("*ACTIVE")
                value = {"count": len(config), "center": norm(config[0].dxf.center), "height": config[0].dxf.height}
            elif op == "viewports":
                value = len(doc.layout(s["layout"]).viewports())
            elif op == "reset_main_viewport":
                vp = doc.layout(s["layout"]).reset_main_viewport(s.get("center"), s.get("size"))
                value = {"center": norm(vp.dxf.center), "width": vp.dxf.width, "height": vp.dxf.height}
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [
        {"id": f"{name}:{label}", "version": version, "steps": steps}
        for name, steps in CASES.items()
        for label, version in VERSIONS.items()
    ]


def test_425_limits_and_extents(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="misc_doc_runner")
