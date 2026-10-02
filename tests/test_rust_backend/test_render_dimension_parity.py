# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.dim_base` / `dim_linear` (test_704, test_704a,
test_215 format_text/apply_dimpost, test_216/217 linear rendering) against Rust.

The Rust crate `dxf-dimrender` is driven by a self-contained description of
the document state the renderer reads (DXF version, text styles, block names,
resolved DIMSTYLE attributes, override dict, DIMENSION attributes, UCS). The
Python oracle renders the real DIMENSION via `DimStyleOverride.render()`; the
geometry-layout entities and the DIMENSION attributes written back are
compared bit-for-bit.

Also covered: curved dimensions (test_712: angular 2L/3P/CRA, arc length) via
`dim_curved`, including UCS, R12/R2000, tolerances/limits and error names.

Radius/diameter/ordinate rendering lives in `test_render_dimension_radial_parity.py`;
the Drawing level path (factory methods, `render()`, `virtual_entities()`,
`explode()`, DSTYLE override commit, test_715/747) lives in
`test_render_dimension_doc_parity.py`. `apply_dimpost` only supports plain
`{}`/`{{`/`}}` format syntax (no `{0}`/`{name}` fields).
"""

from __future__ import annotations

import random

import pytest

import ezdxf
from ezdxf.math import UCS, Vec3
from ezdxf.render.dim_base import apply_dimpost, compile_mtext, format_text

from ._bridge import assert_parity

PKG, BIN = "dxf-dimrender", "dimrender_runner"

CASES: list[dict] = []
RECIPES: dict[str, object] = {}


def _doc(version: str, setup: bool):
    doc = ezdxf.new(version, setup=setup)
    if "MYBLK" not in doc.blocks:
        doc.blocks.new("MYBLK")
    return doc


DOCS = {
    "R2007": _doc("R2007", True),
    "R2000": _doc("R2000", True),
    "R12": _doc("R12", True),
    "plain": _doc("R2013", False),
}


def L3(v):
    return [v.x, v.y, v.z]


def _json(v):
    if isinstance(v, Vec3):
        return L3(v)
    if isinstance(v, dict):
        return {k: _json(x) for k, x in v.items()}
    return v


def doc_info(doc) -> dict:
    return {
        "version": doc.dxfversion,
        "styles": [
            {
                "name": s.dxf.name,
                "height": s.dxf.get("height", 0.0),
                "width": s.dxf.get("width", 1.0),
            }
            for s in doc.styles
        ],
        "blocks": [b.name for b in doc.blocks],
    }


def _ent(e) -> dict:
    d = {
        k: _json(v)
        for k, v in e.dxf.all_existing_dxf_attribs().items()
        if k not in ("handle", "owner")
    }
    if e.dxftype() == "MTEXT":
        d["text"] = e.text
    return {"type": e.dxftype(), "attribs": d}


def _opt(dxf, name):
    v = dxf.get(name, None)
    return None if v is None else L3(Vec3(v))


def python_expected(c: dict):
    fn = c["fn"]
    if fn == "format_text":
        return _guard(lambda: format_text(*c["args"][:1], *c["args"][1:]))
    if fn == "apply_dimpost":
        return _guard(lambda: apply_dimpost(*c["args"]))
    return _guard(RECIPES[c["id"]])


def _guard(fn):
    try:
        return fn()
    except Exception as e:  # noqa: BLE001 - oracle error name crosses the bridge
        return {"error": type(e).__name__}


def add_format_case(*args):
    CASES.append({"id": f"format_text:{len(CASES)}", "fn": "format_text", "args": list(args)})


def add_dimpost_case(text, post):
    CASES.append({"id": f"apply_dimpost:{len(CASES)}", "fn": "apply_dimpost", "args": [text, post]})


def add_linear(
    ver="R2007",
    *,
    kind="linear",
    base=(0, 10),
    p1=(0, 0),
    p2=(100, 0),
    override=None,
    ucs=None,
    render=True,
    **kw,
):
    doc = DOCS[ver]
    msp = doc.modelspace()
    cid = f"linear:{len(CASES)}"
    override = dict(override or {})
    if kind == "aligned":
        dl = msp.add_aligned_dim(p1=p1, p2=p2, distance=kw.pop("distance"), override=override, **kw)
    else:
        dl = msp.add_linear_dim(base=base, p1=p1, p2=p2, override=override, **kw)
    dim = dl.dimension
    dxf = dim.dxf
    dim_json = {
        "layer": dxf.layer,
        "color": dxf.color,
        "text": dxf.text,
        "defpoint": L3(dxf.defpoint),
        "defpoint2": L3(dxf.defpoint2),
        "defpoint3": L3(dxf.defpoint3),
        "angle": dxf.angle,
        "oblique_angle": dxf.get("oblique_angle", None),
        "text_rotation": dxf.get("text_rotation", None),
    }
    style_name = dxf.dimstyle
    dimstyle = {
        k: _json(v)
        for k, v in doc.dimstyles.get(style_name).dxf.all_existing_dxf_attribs().items()
    }
    ucs_json = None
    ucs_obj = None
    if ucs is not None:
        ucs_json = {k: list(v) for k, v in ucs.items()}
        ucs_obj = UCS(**ucs)
    info = doc_info(doc)
    CASES.append(
        {
            "id": cid,
            "fn": "linear",
            "args": [info, dimstyle, _json(dict(dl.dimstyle_attribs)), dim_json, ucs_json, render],
        }
    )

    def run():
        if render:
            r = dl.render(ucs=ucs_obj)
        else:
            from ezdxf.render.dimension import LinearDimension

            r = LinearDimension(dl.dimension, ucs_obj, dl)
        m = r.measurement
        dd = dim.dxf
        return {
            "entities": [_ent(e) for e in r.geometry.layout] if render else [],
            "dimension": {
                "defpoint": L3(dd.defpoint),
                "defpoint2": L3(dd.defpoint2),
                "defpoint3": L3(dd.defpoint3),
                "angle": dd.angle,
                "text_midpoint": _opt(dd, "text_midpoint"),
                "extrusion": _opt(dd, "extrusion") if dd.hasattr("extrusion") else None,
            },
            "measurement": {
                "text": m.text,
                "value": m.value,
                "text_location": [m.text_location.x, m.text_location.y],
                "text_rotation": m.text_rotation,
                "is_wide_text": m.is_wide_text,
                "text_is_outside": m.text_is_outside,
                "tol_text": r.tol.text,
                "tol_upper": r.tol.text_upper,
                "tol_lower": r.tol.text_lower,
                "tol_valign": r.tol.valign,
                "tol_decimal_places": r.tol.decimal_places,
                "decimal_separator": m.decimal_separator,
                "mtext": compile_mtext(m, r.tol),
            },
        }

    RECIPES[cid] = run


def add_curved(kind, ver="R2007", *, override=None, ucs=None, render=True, **kw):
    """kind: angular_dim_2l | angular_dim_3p | angular_dim_cra | arc_dim_3p | arc_dim_cra"""
    doc = DOCS[ver]
    msp = doc.modelspace()
    cid = f"curved:{len(CASES)}"
    override = dict(override or {})
    dl = getattr(msp, "add_" + kind)(override=override, **kw)
    dim = dl.dimension
    dxf = dim.dxf
    dim_json = {
        "layer": dxf.layer,
        "color": dxf.color,
        "text": dxf.text,
        "text_rotation": dxf.get("text_rotation", None),
    }
    for name in ("defpoint", "defpoint2", "defpoint3", "defpoint4", "defpoint5"):
        dim_json[name] = L3(dxf.get(name, Vec3())) if dxf.is_supported(name) else None
    dim_json["is_arc"] = dim.dxftype() == "ARC_DIMENSION"
    dim_json["dimtype"] = dim.dimtype
    dimstyle = {
        k: _json(v)
        for k, v in doc.dimstyles.get(dxf.dimstyle).dxf.all_existing_dxf_attribs().items()
    }
    ucs_json = None
    ucs_obj = None
    if ucs is not None:
        ucs_json = {k: list(v) for k, v in ucs.items()}
        ucs_obj = UCS(**ucs)
    CASES.append(
        {
            "id": cid,
            "fn": "curved",
            "args": [doc_info(doc), dimstyle, _json(dict(dl.dimstyle_attribs)), dim_json, ucs_json, render],
        }
    )

    def run():
        if render:
            r = dl.render(ucs=ucs_obj)
        else:
            from ezdxf.render.dimension import DimensionRenderer

            r = DimensionRenderer().dispatch(dl, ucs_obj)
        m = r.measurement
        dd = dim.dxf
        return {
            "entities": [_ent(e) for e in r.geometry.layout] if render else [],
            "dimension": {
                **{
                    n: L3(Vec3(dd.get(n, Vec3()))) if dd.is_supported(n) else None
                    for n in ("defpoint", "defpoint2", "defpoint3", "defpoint4", "defpoint5")
                },
                "text_midpoint": _opt(dd, "text_midpoint"),
                "extrusion": _opt(dd, "extrusion") if dd.hasattr("extrusion") else None,
            },
            "measurement": {
                "text": m.text,
                "value": m.value,
                "text_location": [m.text_location.x, m.text_location.y],
                "text_rotation": m.text_rotation,
                "is_wide_text": m.is_wide_text,
                "text_is_outside": m.text_is_outside,
                "tol_text": r.tol.text,
                "tol_upper": r.tol.text_upper,
                "tol_lower": r.tol.text_lower,
                "tol_valign": r.tol.valign,
                "tol_decimal_places": r.tol.decimal_places,
                "decimal_separator": m.decimal_separator,
                "mtext": compile_mtext(m, r.tol),
                "arrows_outside": r.arrows_outside,
            },
        }

    RECIPES[cid] = run


# ---- pure helpers (test_215) ------------------------------------------------
for args in [
    (0, 0, 1, 0, "."),
    (0, 0, 1, 4, "."),
    (0, 0, 1, 8, "."),
    (100, 0.0, 0, 8, "."),
    (100, None, 0, 8, "."),
    (100, None, None, 8, "."),
    (1.23, 0.5, 1, 0, "."),
    (1.23, 0.5, 1, 8, "."),
    (1.23, 0.5, 1, 12, "."),
    (10.51, 0.5, 2, 0, "."),
    (10.51, 0.5, 2, 8, "."),
    (0.51, 0.5, 2, 4, "."),
    (-0.51, 0.5, 2, 4, "."),
    (-0.11, 0.1, 2, 4, "."),
    (-0.51, None, 2, 0, ","),
    (2.5, None, 0, 0, "."),
    (3.5, None, 0, 0, "."),
    (0.125, None, 2, 0, "."),
    (-0.001, None, 2, 0, "."),
    (12345.6789, None, 3, 12, "."),
    (0.0, None, None, 0, "."),
]:
    add_format_case(*args)
_rng = random.Random(704)
for _ in range(200):
    add_format_case(
        _rng.uniform(-500, 500),
        _rng.choice([None, 0.0, 0.1, 0.5, 0.25, 5.0]),
        _rng.choice([None, 0, 1, 2, 3, 5]),
        _rng.choice([0, 4, 8, 12]),
        _rng.choice([".", ",", ";"]),
    )
for text, post in [
    ("0°", "<>"),
    ("30°", "x <>"),
    ("30°", "<> x"),
    ("30°", "x <> x"),
    ("-0,51", "! <> m"),
    ("-0,51", "><>"),
    ("-0,51", "<><>"),
    ("x", ""),
    ("x", "<"),
    ("x", "{{<>}}"),
    ("x", "<> }"),
    ("x", "<> {"),
    ("x", "{} <>"),
]:
    add_dimpost_case(text, post)

# ---- test_704 / 704a --------------------------------------------------------
add_linear(override={"dimlfac": 1, "dimtol": 1, "dimtfac": 0.5, "dimtolj": 0, "dimtp": 0.01, "dimtm": 0.01}, render=False)
add_linear(p2=(101, 0), override={"dimlfac": 1, "dimtol": 1, "dimtfac": 0.5, "dimtolj": 1, "dimtp": 0.02, "dimtm": 0.03}, render=False)
add_linear(p2=(101, 0), override={"dimlfac": 1, "dimlim": 1, "dimtfac": 0.5, "dimtp": 0.02, "dimtm": 0.03}, render=False)
add_linear(p2=(101, 0), override={"dimlfac": 1, "dimlim": 1, "dimtfac": 0.5, "dimtp": 0.02, "dimtm": 0.03})
add_linear(base=(0, 10), p1=(0, 0), p2=(100, 0))
add_linear("plain")
add_linear(kind="aligned", p1=(250235.3373553778, 99368), p2=(250235.3373553779, 99412), distance=20)
add_linear("plain", kind="aligned", p1=(250235.3373553778, 99368), p2=(250235.3373553779, 99412), distance=20)
for color in (1, 7):
    add_linear("plain", override={"dimclrt": color, "dimclrd": color, "dimclre": color})
for text in ("", "<>", " ", "Ø <>", "<> cm", "[ <> ]", "<> <>", "abc"):
    add_linear(base=(0, 2), p1=(0, 0), p2=(3, 0), text=text)

# ---- test_216 / 217 style ---------------------------------------------------
for ver in ("R12", "R2000", "R2007"):
    add_linear(ver)
    add_linear(ver, base=(3, 2, 0), p1=(0, 0, 0), p2=(3, 0, 0), override={"dimexe": 0.777, "dimblk": "DOT"})
    add_linear(ver, override={"dimblk": "OPEN", "dimclre": 3, "dimltex1": "DASHED", "dimltex2": "DOT", "dimltype": "DASHDOT"})
    add_linear(ver, override={"dimlwe": 25, "dimlwd": 35, "dimclrd": 5})
    add_linear(ver, override={"dimsah": 1, "dimblk1": "CLOSED", "dimblk2": "BOXFILLED"})
    add_linear(ver, override={"dimblk": "ZZZ"})
    add_linear(ver, override={"dimblk": "MYBLK"})
    add_linear(ver, override={"dimsah": 1, "dimblk1": "MYBLK", "dimblk2": "myblk"})
    add_linear(ver, override={"dimtsz": 0.2})
    add_linear(ver, override={"dimtol": 1, "dimtp": 0.1, "dimtm": 0.1})
    add_linear(ver, override={"dimtol": 1, "dimtp": 0.1, "dimtm": 0.25, "dimtolj": 2, "dimtdec": 3, "dimtzin": 8})
    add_linear(ver, p2=(55.5, 0), override={"dimlim": 1, "dimtp": 0.1, "dimtm": 0.25})

# ---- wide text / arrows outside / tick/dle ----------------------------------
for ver in ("R2007", "R12"):
    for p2 in ((3, 0), (0.5, 0), (1.2, 0), (10, 0)):
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2)
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtix": 1})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtix": 1, "dimjust": 1})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtad": 0})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtad": 0, "dimtvp": 0.8})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtad": 4, "dimblk": "OPEN"})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimtsz": 0.1, "dimdle": 0.3})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimsd1": 1})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimsd2": 1, "dimse1": 1})
        add_linear(ver, base=(0, 2), p1=(0, 0), p2=p2, override={"dimsd1": 1, "dimsd2": 1, "dimse2": 1})
for just in range(5):
    for tad in (0, 1, 4):
        add_linear(base=(5, 10), p1=(0, 0), p2=(40, 20), angle=0, override={"dimjust": just, "dimtad": tad})
        add_linear(base=(5, 10), p1=(0, 0), p2=(40, 20), angle=90, override={"dimjust": just, "dimtad": tad, "dimtih": 1})
        add_linear(base=(5, 10), p1=(0, 0), p2=(40, 20), angle=30, override={"dimjust": just, "dimtad": tad, "dimtoh": 1})
        add_linear(base=(5, 10), p1=(0, 0), p2=(40, 20), angle=30, override={"dimjust": just, "dimexe": 1, "dimexo": 0.5, "dimfxlon": 1, "dimfxl": 2})

# ---- number formatting ------------------------------------------------------
for ov in (
    {"dimlfac": 0.37, "dimdec": 4, "dimzin": 0},
    {"dimlfac": 0.37, "dimdec": 4, "dimzin": 4},
    {"dimlfac": 0.01, "dimdec": 1, "dimzin": 12, "dimrnd": 0.5},
    {"dimlfac": 1, "dimdsep": 44},
    {"dimlfac": 1, "dimdec": 3, "dimdsep": 0},
    {"dimlfac": 1, "dimpost": "<> mm"},
    {"dimlfac": 1, "dimpost": "no marker"},
    {"dimscale": 2.5},
    {"dimscale": 0},
    {"dimtxt": 0.5, "dimgap": 0.2, "dimasz": 0.4},
    {"dimtfill": 1},
    {"dimtfill": 2, "dimtfillclr": 4},
    {"dimtxsty": "Standard"},
    {"dimtxsty": "NoSuchStyle"},
    {"dimtxsty": "OpenSans"},
    {"dimtmove": 0},
):
    for ver in ("R2007", "R12"):
        add_linear(ver, p1=(1.5, 2.25), p2=(88.123, 5.5), base=(10, 20), override=ov)

# ---- text placement overrides ----------------------------------------------
add_linear(location=(30, 15))
add_linear(location=(30, 15), override={"dimtmove": 1})
add_linear(location=(5, 5), base=(0, 10), override={"relative_user_location": True})
add_linear(override={"text_shift_h": 3, "text_shift_v": 2})
add_linear(angle=30, base=(0, 10), override={"text_shift_h": 3, "text_shift_v": -2})
add_linear(text_rotation=33)
add_linear(text_rotation=33, location=(20, 30))
add_linear(override={"multi_point_mode": True, "move_wide_text": 1, "dimtix": 1, "dimtad": 0, "dimtvp": 1.2}, p2=(0.5, 0))
add_linear(override={"multi_point_mode": True, "move_wide_text": 2, "dimtix": 1}, p2=(0.5, 0))
add_linear(override={"multi_point_mode": True, "move_wide_text": 1}, p2=(0.5, 0), p1=(0, 0))
add_linear(override={"suppress_arrow1": True, "suppress_arrow2": True, "dimblk": "OPEN"}, p2=(0.5, 0))
add_linear(override={"suppress_arrow1": True, "dimtsz": 0.2})

# ---- degenerate geometry ----------------------------------------------------
add_linear(p1=(0, 0), p2=(0, 0), base=(0, 5))
add_linear(p1=(0, 0), p2=(0, 0), base=(0, 5), angle=45)
add_linear(p1=(0, 0), p2=(10, 0), base=(0, 5), angle=90)
add_linear(p1=(0, 0), p2=(10, 10), base=(0, 5), angle=45)
add_linear(p1=(0, 0), p2=(10, 10), base=(0, 5), angle=0, dxfattribs={"oblique_angle": 60})
add_linear(p1=(0, 0), p2=(10, 10), base=(0, 5), angle=0, dxfattribs={"oblique_angle": 0})
add_linear(p1=(0, 0), p2=(10, 0), base=(5, 5), dxfattribs={"oblique_angle": 90, "layer": "DIM", "color": 3})
add_linear(kind="aligned", p1=(0, 0), p2=(10, 4), distance=3)
add_linear(kind="aligned", p1=(10, 4), p2=(0, 0), distance=-3)

# ---- UCS --------------------------------------------------------------------
UCSES = [
    {"origin": (1, 2, 3), "ux": (1, 1, 0), "uz": (0, 0, 1)},
    {"origin": (0, 0, 0), "ux": (1, 0, 0), "uz": (0, 1, 0)},
    {"origin": (5, -2, 1), "ux": (0, 1, 0), "uz": (1, 1, 1)},
    {"origin": (0, 0, 7), "ux": (1, 0, 0), "uz": (0, 0, 1)},
    {"origin": (1, 2, 3), "uy": (0, 1, 1), "uz": (1, 0, 0)},
    {"origin": (0, 0, 0)},
]
for u in UCSES:
    for ver in ("R2007", "R12"):
        add_linear(ver, ucs=u)
        add_linear(ver, ucs=u, p1=(3, 4), p2=(40, 22), base=(10, 30), angle=15, override={"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2})
        add_linear(ver, ucs=u, location=(12, 7), override={"dimtmove": 1})
        add_linear(ver, ucs=u, text=" ")
        add_linear(ver, ucs=u, p2=(2, 0), base=(0, 3), override={"dimblk": "OPEN"})

# ---- curved dimensions (test_712) -------------------------------------------
for _tad, _ydist in [(0, 0), (1, 20), (4, 40)]:
    for _ang in (3, 6, 9, 20, 90, 200):
        for _count in range(8):
            _c = (15 * _count, _ydist)
            _main = 45.0 * _count
            add_curved(
                "angular_dim_cra",
                center=_c,
                radius=3,
                start_angle=_main - _ang / 2,
                end_angle=_main + _ang / 2,
                distance=1,
                override={"dimtad": _tad},
            )
for _s, _e in [(60, 120), (300, 240), (240, 300), (300, 30), (0, 90), (350, 10)]:
    add_curved("angular_dim_cra", center=(0, 0), radius=5, start_angle=_s, end_angle=_e, distance=2, override={"dimtad": 0})
    add_curved("arc_dim_cra", center=(1, 1), radius=5, start_angle=_s, end_angle=_e, distance=2)
add_curved("angular_dim_cra", center=(0, 0), radius=5, distance=2, start_angle=0, end_angle=90,
           override={"dimfxlon": 1, "dimexe": 0.7, "dimfxl": 0.5})
add_curved("angular_dim_2l", base=(3, 3), line1=((0, 0), (5, 0)), line2=((0, 0), (0, 5)))
add_curved("angular_dim_2l", base=(3, 3), line1=((1, 0), (5, 0)), line2=((0, 1), (0, 5)))
add_curved("angular_dim_2l", base=(8, 8), line1=((6, 1), (2, 1)), line2=((3, 7), (3, 2)), override={"dimtad": 1})
add_curved("angular_dim_2l", base=(8, 8), line1=((0, 0), (5, 0)), line2=((0, 1), (5, 1)))  # parallel
add_curved("angular_dim_2l", base=(8, 8), line1=((0, 0), (0, 0)), line2=((0, 1), (5, 1)))
add_curved("angular_dim_2l", base=(0, 0), line1=((0, 0), (5, 0)), line2=((0, 0), (0, 5)))
add_curved("angular_dim_3p", base=(3, 3), center=(0, 0), p1=(5, 0), p2=(0, 5))
add_curved("angular_dim_3p", base=(0, 0), center=(0, 0), p1=(5, 0), p2=(0, 5))
add_curved("angular_dim_3p", base=(3, 3), center=(0, 0), p1=(0, 0), p2=(0, 5))
add_curved("arc_dim_3p", base=(3, 3), center=(0, 0), p1=(5, 0), p2=(0, 5))
add_curved("arc_dim_3p", base=(3, 3), center=(0, 0), p1=(5, 0), p2=(0, 5), override={"dimarcsym": 0})
add_curved("arc_dim_3p", base=(3, 3), center=(0, 0), p1=(5, 0), p2=(0, 5), override={"dimarcsym": 1})
add_curved("arc_dim_3p", base=(3, 3), center=(0, 0), p1=(5, 0), p2=(0, 5), override={"dimarcsym": 0, "dimpost": "<> mm", "dimdec": 3})
for _ver in ("R2007", "R2000", "R12"):
    for _kind, _kw in (
        ("angular_dim_cra", dict(center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)),
        ("arc_dim_cra", dict(center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)),
        ("angular_dim_2l", dict(base=(6, 6), line1=((2, 3), (9, 3)), line2=((2, 3), (4, 9)))),
    ):
        add_curved(_kind, _ver, **_kw)
        for _ov in (
            {"dimaunit": 0, "dimadec": 0}, {"dimaunit": 1, "dimadec": 0}, {"dimaunit": 1, "dimadec": 2},
            {"dimaunit": 1, "dimadec": 4}, {"dimaunit": 1, "dimadec": 6, "dimazin": 0},
            {"dimaunit": 2, "dimadec": 3}, {"dimaunit": 3, "dimadec": 5}, {"dimaunit": 7},
            {"dimadec": 4, "dimazin": 0}, {"dimadec": 4, "dimazin": 1}, {"dimadec": 4, "dimazin": 2},
            {"dimadec": 4, "dimazin": 3}, {"dimrnd": 0.5, "dimdec": 1},
            {"dimtol": 1, "dimtp": 1, "dimtm": 1}, {"dimtol": 1, "dimtp": 0.5, "dimtm": 0.25, "dimtdec": 3},
            {"dimtol": 1, "dimtp": 1, "dimtm": 1, "dimaunit": 3}, {"dimtol": 1, "dimtp": 2, "dimtm": 1, "dimaunit": 1, "dimtdec": 5},
            {"dimlim": 1, "dimtp": 1, "dimtm": 2}, {"dimlim": 1, "dimtp": 0.1, "dimtm": 0.2, "dimaunit": 2},
            {"dimpost": "<> deg"}, {"dimpost": "no marker"}, {"dimdsep": 44}, {"dimtad": 4}, {"dimtad": 1, "dimjust": 2},
            {"dimtsz": 0.1}, {"dimblk": "OPEN"}, {"dimblk": "DOT"}, {"dimblk": "ARCHTICK"}, {"dimblk": "EZ_ARROW"},
            {"suppress_arrow1": True}, {"suppress_arrow2": True, "dimblk": "OPEN"},
            {"dimse1": 1}, {"dimse2": 1, "dimsd1": 1}, {"dimsd2": 1}, {"dimdle": 0.3},
            {"dimscale": 2}, {"dimtxt": 0.8, "dimgap": 0.3, "dimasz": 0.5}, {"dimtfill": 1},
            {"text_shift_h": 0.5, "text_shift_v": 0.3}, {"text_shift_v": -0.4, "dimtad": 0},
            {"dimtmove": 0}, {"dimtmove": 1}, {"dimtmove": 2},
            {"dimfxlon": 1, "dimfxl": 0.4, "dimexe": 0.6}, {"dimexo": 0.3, "dimexe": 0.2},
            {"dimtix": 1, "dimtih": 1, "dimtoh": 1},
        ):
            add_curved(_kind, _ver, override=_ov, **_kw)
for _loc, _mv in [((3, 8), 0), ((3, 8), 1), ((3, 8), 2), ((-6, -2), 1), ((0, 0), 0), ((2, 3), 2)]:
    for _kind, _kw in (
        ("angular_dim_cra", dict(center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)),
        ("arc_dim_cra", dict(center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)),
        ("angular_dim_2l", dict(base=(6, 6), line1=((2, 3), (9, 3)), line2=((2, 3), (4, 9)))),
    ):
        for _tad in (0, 1, 4):
            add_curved(_kind, location=_loc, override={"dimtmove": _mv, "dimtad": _tad}, **_kw)
        add_curved(_kind, location=_loc, override={"dimtmove": _mv}, text_rotation=25, **_kw)
        add_curved(_kind, location=_loc, override={"dimtmove": _mv, "relative_user_location": True}, **_kw)
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, text_rotation=33)
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, text=" ")
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, text="x <> y")
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=110, end_angle=250, distance=2, dxfattribs={"layer": "DIM", "color": 3})
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, override={"dimtxsty": "NoSuchStyle"})
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, override={"dimblk": "NoSuchBlock"})
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, override={"dimblk": "MYBLK"})
add_curved("angular_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, render=False)
add_curved("arc_dim_cra", center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2, render=False)
for _u in UCSES:
    for _ver in ("R2007", "R12"):
        add_curved("angular_dim_cra", _ver, ucs=_u, center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)
        add_curved("angular_dim_cra", _ver, ucs=_u, center=(2, 3), radius=4, start_angle=-170, end_angle=100, distance=2,
                   override={"dimtad": 0})
        add_curved("arc_dim_cra", _ver, ucs=_u, center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2)
        add_curved("angular_dim_2l", _ver, ucs=_u, base=(6, 6), line1=((2, 3), (9, 3)), line2=((2, 3), (4, 9)))
        add_curved("angular_dim_cra", _ver, ucs=_u, center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2,
                   location=(5, 9), override={"dimtmove": 1})
        add_curved("angular_dim_cra", _ver, ucs=_u, center=(2, 3), radius=4, start_angle=10, end_angle=75, distance=2,
                   override={"dimtol": 1, "dimtp": 1, "dimtm": 2})

# ---- randomized -------------------------------------------------------------
_rng = random.Random(1704)
for _ in range(150):
    ov = {}
    for k, vals in {
        "dimjust": range(5),
        "dimtad": (0, 1, 4),
        "dimtih": (0, 1),
        "dimtoh": (0, 1),
        "dimtix": (0, 1),
        "dimdec": (0, 1, 2, 4),
        "dimzin": (0, 4, 8, 12),
        "dimblk": ("", "DOT", "OPEN", "ARCHTICK", "CLOSEDBLANK", "OBLIQUE", "EZ_ARROW"),
        "dimtsz": (0, 0.1),
        "dimscale": (0.5, 1, 3),
        "dimse1": (0, 1),
        "dimsd2": (0, 1),
        "dimtol": (0, 1),
        "dimlim": (0, 1),
        "dimtolj": (0, 1, 2),
        "dimtp": (0.01, 0.2),
        "dimtm": (0.01, 0.3),
        "dimdle": (0, 0.2),
    }.items():
        if _rng.random() < 0.4:
            ov[k] = _rng.choice(list(vals))
    ucs = _rng.choice([None, None, UCSES[0], UCSES[2]])
    p1 = (round(_rng.uniform(-30, 30), 3), round(_rng.uniform(-30, 30), 3))
    p2 = (round(_rng.uniform(-30, 30), 3), round(_rng.uniform(-30, 30), 3))
    base = (round(_rng.uniform(-30, 30), 3), round(_rng.uniform(-30, 30), 3))
    add_linear(
        _rng.choice(["R2007", "R2007", "R12", "R2000"]),
        p1=p1,
        p2=p2,
        base=base,
        angle=_rng.choice([0, 90, 30, 123.4]),
        ucs=ucs,
        override=ov,
    )


@pytest.mark.parametrize("chunk", range(0, len(CASES), 400))
def test_render_dimension_matches_python(tmp_path, chunk):
    assert_parity(CASES[chunk : chunk + 400], python_expected, tmp_path, PKG, BIN)
