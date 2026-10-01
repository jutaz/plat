# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `add_entity` / `replace_entity` and `to_ellipse` / `to_spline`
(upstream test_243_replace_entity.py).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on
the Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Entity handles are not comparable across implementations, so the steps expose
structure and booleans only (alive, in layout, in database, equal handles, entity
order in the modelspace and the converted geometry bit for bit).

Everything in the upstream test is ported. Additional cases cover ARC sources,
OCS extrusions, graphic properties, partial ellipses and the error branches.
Nothing is left out as non-portable.
"""

from __future__ import annotations

import ezdxf
from ezdxf.entities import factory

from ._bridge import assert_parity

VERSIONS = ("AC1027", "AC1015")


def add(kind, args, as_, **dxfattribs):
    return {"op": "add", "type": kind, "args": args, "as": as_, "dxfattribs": dxfattribs}


def virtual(kind, as_, **dxfattribs):
    return {"op": "virtual", "type": kind, "as": as_, "dxfattribs": dxfattribs}


def info(ref):
    return {"op": "info", "ref": ref}


def data(ref):
    return {"op": "data", "ref": ref}


def convert(op, ref, as_, replace):
    return {"op": op, "ref": ref, "as": as_, "replace": replace}


def same_handle(a, b):
    return {"op": "same_handle", "a": a, "b": b}


MSP = {"op": "msp_types"}


def convert_case(kind, args, op, replace, **dxfattribs):
    return [
        add(kind, args, "src", **dxfattribs),
        convert(op, "src", "dst", replace),
        info("src"), info("dst"), data("dst"), MSP,
    ] + ([] if replace else [data("src")]) + ([same_handle("src", "dst")] if not replace else [])


CIRCLE = ("circle", [[3, 3], 2])
ARC = ("arc", [[1, 2, 3], 4.5, 30, 250])
ELLIPSE = ("ellipse", [[3, 3], [2, 0], 0.5])
PARTIAL_ELLIPSE = ("ellipse", [[1, 2, 3], [0, 3, 0], 0.25, 0.5, 4.0])
STYLED = {"layer": "LAYER_X", "color": 3, "lineweight": 25, "ltscale": 2.5, "linetype": "ByBlock"}

CASES = {
    "add_entity": [
        add("point", [[0, 0]], "point"),
        virtual("POINT", "new_point", location=[3, 3]),
        info("new_point"),
        {"op": "add_entity", "ref": "new_point"},
        info("point"), info("new_point"), same_handle("point", "new_point"), MSP,
    ],
    "replace_entity": [
        add("point", [[0, 0]], "point"),
        virtual("POINT", "new_point", location=[3, 3]),
        {"op": "replace_entity", "source": "point", "target": "new_point"},
        info("point"), info("new_point"), data("new_point"), MSP,
    ],
    "replace_entity_without_layout": [
        virtual("POINT", "point", location=[3, 3]),
        {"op": "db_add", "ref": "point"},
        info("point"),
        virtual("POINT", "new_point", location=[3, 3]),
        {"op": "replace_entity", "source": "point", "target": "new_point"},
        info("point"), info("new_point"), MSP,
    ],
    "replace_twice": [
        add("point", [[0, 0]], "point"),
        virtual("POINT", "a", location=[1, 1]),
        virtual("POINT", "b", location=[2, 2]),
        {"op": "replace_entity", "source": "point", "target": "a"},
        {"op": "replace_entity", "source": "point", "target": "b"},
        {"op": "replace_entity", "source": "a", "target": "b"},
        info("a"), info("b"), MSP,
    ],
    "replace_with_bound_target": [
        add("point", [[0, 0]], "a"),
        add("point", [[1, 1]], "b"),
        {"op": "replace_entity", "source": "a", "target": "b"},
        {"op": "add_entity", "ref": "b"},
        info("a"), info("b"), MSP,
    ],
    "add_entity_twice": [
        virtual("POINT", "p", location=[3, 3]),
        {"op": "add_entity", "ref": "p"},
        {"op": "add_entity", "ref": "p"},
        info("p"), MSP,
    ],
    "replace_keeps_order": [
        add("point", [[0, 0]], "a"),
        add("point", [[1, 1]], "b"),
        add("circle", [[1, 1], 1], "c"),
        virtual("LINE", "line", start=[0, 0], end=[1, 1]),
        {"op": "replace_entity", "source": "a", "target": "line"},
        MSP, info("line"),
    ],
    "convert_circle_to_ellipse": convert_case(*CIRCLE, "to_ellipse", False),
    "replace_circle_by_ellipse": convert_case(*CIRCLE, "to_ellipse", True),
    "convert_circle_to_spline": convert_case(*CIRCLE, "to_spline", False),
    "replace_circle_by_spline": convert_case(*CIRCLE, "to_spline", True),
    "convert_ellipse_to_spline": convert_case(*ELLIPSE, "to_spline", False),
    "replace_ellipse_by_spline": convert_case(*ELLIPSE, "to_spline", True),
    # beyond upstream
    "convert_arc_to_ellipse": convert_case(*ARC, "to_ellipse", False),
    "replace_arc_by_ellipse": convert_case(*ARC, "to_ellipse", True),
    "convert_arc_to_spline": convert_case(*ARC, "to_spline", False),
    "replace_arc_by_spline": convert_case(*ARC, "to_spline", True),
    "convert_partial_ellipse_to_spline": convert_case(*PARTIAL_ELLIPSE, "to_spline", False),
    "replace_partial_ellipse_by_spline": convert_case(*PARTIAL_ELLIPSE, "to_spline", True),
    "styled_circle_to_ellipse": convert_case(*CIRCLE, "to_ellipse", True, **STYLED),
    "styled_arc_to_spline": convert_case(*ARC, "to_spline", True, **STYLED),
    "styled_ellipse_to_spline": convert_case(*ELLIPSE, "to_spline", False, **STYLED),
    "extrusion_circle_to_ellipse": convert_case(*CIRCLE, "to_ellipse", False, extrusion=[0, 0, -1]),
    "extrusion_arc_to_spline": convert_case(*ARC, "to_spline", False, extrusion=[1, 1, 1]),
    "thickness_circle_to_ellipse": convert_case(*CIRCLE, "to_ellipse", False, thickness=2.5),
    "negative_radius_circle_to_spline": convert_case("circle", [[0, 0], -3], "to_spline", False),
    "full_arc_to_ellipse": convert_case("arc", [[0, 0], 2, 0, 360], "to_ellipse", False),
    "wrapping_arc_to_spline": convert_case("arc", [[0, 0], 2, 300, 60], "to_spline", False),
    "to_ellipse_on_point": [add("point", [[0, 0]], "p"), convert("to_ellipse", "p", "e", True), MSP],
    "to_spline_on_point": [add("point", [[0, 0]], "p"), convert("to_spline", "p", "e", True), MSP],
    "to_ellipse_on_ellipse": [add(*ELLIPSE[:1], ELLIPSE[1], "e"), convert("to_ellipse", "e", "x", True), MSP],
    "virtual_circle_conversions": [
        virtual("CIRCLE", "c", center=[0, 0], radius=1),
        convert("to_ellipse", "c", "e", True),
        convert("to_spline", "c", "s", False),
        MSP,
    ],
    "virtual_ellipse_to_spline": [
        virtual("ELLIPSE", "e", center=[0, 0], major_axis=[2, 0, 0], ratio=0.5),
        convert("to_spline", "e", "s", True),
        convert("to_spline", "e", "s", False),
        MSP,
    ],
    "converted_twice": [
        add(*CIRCLE[:1], CIRCLE[1], "c"),
        convert("to_ellipse", "c", "e", True),
        convert("to_spline", "e", "s", True),
        convert("to_spline", "e", "t", True),
        info("c"), info("e"), info("s"), data("s"), MSP,
    ],
}


def norm(value):
    if isinstance(value, (tuple, list)) or hasattr(value, "__iter__") and not isinstance(value, (str, bytes)):
        return [norm(x) for x in value] if not hasattr(value, "x") else [float(x) for x in value]
    return value


COMMON = ("layer", "color", "lineweight", "ltscale", "linetype")
GEOMETRY = {
    "ELLIPSE": ("center", "major_axis", "extrusion", "ratio", "start_param", "end_param"),
    "POINT": ("location",),
    "SPLINE": ("degree", "flags"),
}


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    msp = doc.modelspace()
    db = doc.entitydb
    refs = {}
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "add":
                e = getattr(msp, "add_" + s["type"])(*s["args"], dxfattribs=s["dxfattribs"])
                refs[s["as"]] = e
            elif op == "virtual":
                refs[s["as"]] = factory.new(s["type"], dxfattribs=s["dxfattribs"])
            elif op == "add_entity":
                from ezdxf.entities.dxfgfx import add_entity

                add_entity(refs[s["ref"]], msp)
            elif op == "replace_entity":
                from ezdxf.entities.dxfgfx import replace_entity

                replace_entity(refs[s["source"]], refs[s["target"]], msp)
            elif op == "db_add":
                db.add(refs[s["ref"]])
            elif op in ("to_ellipse", "to_spline"):
                refs[s["as"]] = getattr(refs[s["ref"]], op)(replace=s["replace"])
            elif op == "same_handle":
                value = refs[s["a"]].dxf.handle == refs[s["b"]].dxf.handle
            elif op == "msp_types":
                value = [e.dxftype() for e in msp]
            elif op == "info":
                e = refs[s["ref"]]
                if e.is_alive:
                    handle = e.dxf.handle
                    value = {
                        "alive": True,
                        "type": e.dxftype(),
                        "in_msp": e in msp,
                        "in_db": handle is not None and handle in db,
                        "handle_none": handle is None,
                    }
                else:
                    value = {"alive": False}
            elif op == "data":
                e = refs[s["ref"]]
                dxf = e.dxf
                value = {k: norm(dxf.get(k)) for k in COMMON + GEOMETRY.get(e.dxftype(), ())}
                if e.dxftype() == "SPLINE":
                    value["control_points"] = [[float(c) for c in p] for p in e.control_points]
                    value["knots"] = [float(k) for k in e.knots]
                    value["weights"] = [float(w) for w in e.weights]
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [
        {"id": f"{name}:{version}", "version": version, "steps": steps}
        for name, steps in CASES.items()
        for version in VERSIONS
    ]


def test_243_replace_entity(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="misc_doc_runner")
