# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.dim_radius` / `dim_diameter` / `dim_ordinate`
(radius, diameter and ordinate DIMENSION rendering, test_216/217 style) against
the Rust crate `dxf-dimrender`.

Same bridge as `test_render_dimension_parity.py`: the Python oracle renders the
real DIMENSION via `DimStyleOverride.render()`, geometry-layout entities and the
DIMENSION attributes written back are compared bit-for-bit, errors cross as
exception names.

Not covered: LARGE_RADIAL_DIMENSION has no renderer in the oracle
(`DimensionRenderer.large_radial` raises NotImplementedError; test_244 only
covers load/export in dxf-entity); explode()/virtual_entities of rendered
dimensions (test_715_issue_747) is entity/layout machinery, see
test_explode_*_parity.
"""

from __future__ import annotations

import random

import pytest

import ezdxf
from ezdxf.math import UCS, Vec3
from ezdxf.render.dim_base import compile_mtext

from ._bridge import assert_parity
from .test_render_dimension_parity import DOCS, UCSES, L3, _ent, _guard, _json, _opt, doc_info

PKG, BIN = "dxf-dimrender", "dimrender_runner"

CASES: list[dict] = []
RECIPES: dict[str, object] = {}


def python_expected(c):
    return _guard(RECIPES[c["id"]])


def _add(fn, ver, factory, override, ucs, render, post=None):
    doc = DOCS[ver]
    msp = doc.modelspace()
    cid = f"{fn}:{len(CASES)}"
    override = dict(override or {})
    dl = factory(msp, override)
    if post:
        post(dl)
    dim = dl.dimension
    dxf = dim.dxf
    dim_json = {
        "layer": dxf.layer,
        "color": dxf.color,
        "text": dxf.text,
        "text_rotation": dxf.get("text_rotation", None),
        "dimtype": dim.dimtype if fn == "radial" else dxf.dimtype,
        "defpoint": L3(dxf.get("defpoint", Vec3())),
        "defpoint2": L3(dxf.get("defpoint2", Vec3())),
        "defpoint3": L3(dxf.get("defpoint3", Vec3())),
        "defpoint4": L3(dxf.get("defpoint4", Vec3())) if dxf.hasattr("defpoint4") else None,
        "present": [dxf.hasattr(n) for n in ("defpoint", "defpoint2", "defpoint3")],
        "horizontal_direction": dxf.get("horizontal_direction", 0.0),
    }
    dimstyle = {
        k: _json(v) for k, v in doc.dimstyles.get(dxf.dimstyle).dxf.all_existing_dxf_attribs().items()
    }
    ucs_json = None
    ucs_obj = None
    if ucs is not None:
        ucs_json = {k: list(v) for k, v in ucs.items()}
        ucs_obj = UCS(**ucs)
    CASES.append(
        {"id": cid, "fn": fn, "args": [doc_info(doc), dimstyle, _json(dict(dl.dimstyle_attribs)), dim_json, ucs_json, render]}
    )

    def run():
        if render:
            r = dl.render(ucs=ucs_obj)
        else:
            from ezdxf.render.dimension import DimensionRenderer

            r = DimensionRenderer().dispatch(dl, ucs_obj)
        m = r.measurement
        dd = dim.dxf
        names = ("defpoint", "defpoint4") if fn == "radial" else ("defpoint", "defpoint2", "defpoint3")
        d = {n: L3(Vec3(dd.get(n, Vec3()))) for n in names}
        if fn == "ordinate":
            d["horizontal_direction"] = dd.get("horizontal_direction", 0.0)
        d["text_midpoint"] = _opt(dd, "text_midpoint")
        d["extrusion"] = _opt(dd, "extrusion") if dd.hasattr("extrusion") else None
        return {
            "entities": [_ent(e) for e in r.geometry.layout] if render else [],
            "dimension": d,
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


def add_radial(kind, ver="R2007", *, override=None, ucs=None, render=True, post=None, **kw):
    """kind: radius_dim | radius_dim_2p | radius_dim_cra | diameter_dim | diameter_dim_2p | diameter_dim_cra"""
    _add("radial", ver, lambda msp, ov: getattr(msp, "add_" + kind)(override=ov, **kw), override, ucs, render, post)


def add_ordinate(ver="R2007", *, override=None, ucs=None, render=True, post=None, **kw):
    _add("ordinate", ver, lambda msp, ov: msp.add_ordinate_dim(override=ov, **kw), override, ucs, render, post)


OVERRIDES = [
    {}, {"dimtmove": 0}, {"dimtmove": 1}, {"dimtmove": 2},
    {"dimtix": 1}, {"dimtix": 1, "dimtih": 1}, {"dimtix": 1, "dimtih": 1, "dimtmove": 1},
    {"dimtoh": 1}, {"dimtoh": 0}, {"dimtih": 1}, {"dimtad": 0}, {"dimtad": 1}, {"dimtad": 4},
    {"dimtad": 0, "dimtvp": 0.8}, {"dimtofl": 0}, {"dimtofl": 0, "dimcen": 0.5}, {"dimtofl": 0, "dimcen": -0.5},
    {"dimcen": -1, "dimtix": 1}, {"dimcen": 0.3, "dimtix": 1, "dimtmove": 1}, {"dimcen": -0.3, "dimtix": 1, "dimtih": 1, "dimtmove": 1},
    {"dimtsz": 0.2}, {"dimblk": "OPEN"}, {"dimblk": "DOT"}, {"dimblk": "ARCHTICK"}, {"dimblk": "EZ_ARROW"},
    {"dimblk": "MYBLK"}, {"dimblk": "ZZZ"}, {"dimsah": 1, "dimblk1": "CLOSED", "dimblk2": "BOXFILLED"},
    {"suppress_arrow1": True}, {"suppress_arrow2": True}, {"dimsd1": 1}, {"dimsd2": 1}, {"dimsd1": 1, "dimsd2": 1},
    {"dimscale": 2}, {"dimscale": 0.5, "dimtix": 1}, {"dimtxt": 0.8, "dimgap": 0.3, "dimasz": 0.5},
    {"dimlfac": 2.5}, {"dimdec": 0}, {"dimdec": 4, "dimzin": 0}, {"dimrnd": 0.5, "dimdec": 1}, {"dimdsep": 46},
    {"dimpost": "<> mm"}, {"dimpost": "R<>"}, {"dimpost": "x"},
    {"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2}, {"dimlim": 1, "dimtp": 0.1, "dimtm": 0.2},
    {"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2, "dimtolj": 0}, {"dimtfill": 1}, {"dimtfill": 2},
    {"text_shift_h": 0.5, "text_shift_v": 0.3}, {"dimclrd": 3, "dimclrt": 4}, {"dimlwd": 25, "dimltype": "DASHED"},
    {"dimtxsty": "NoSuchStyle"}, {"dimblk": "NoSuchBlock"}, {"dimjust": 1}, {"dimtvp": 0.5},
]
RADIAL_BASE = {
    "radius_dim": [dict(center=(3, 4), mpoint=(8, 4)), dict(center=(3, 4), radius=4, angle=135), dict(center=(3, 4), radius=0.4, angle=200),
                   dict(center=(3, 4), mpoint=(3, 9), text="x <> y"), dict(center=(3, 4), mpoint=(3, 9), text=" ")],
    "radius_dim_2p": [dict(center=(0, 0), mpoint=(5, 5))],
    "radius_dim_cra": [dict(center=(0, 0), radius=5, angle=-30), dict(center=(1, 1), radius=3, angle=270)],
    "diameter_dim": [dict(center=(3, 4), mpoint=(8, 4)), dict(center=(3, 4), radius=4, angle=135), dict(center=(3, 4), radius=0.4, angle=200),
                     dict(center=(3, 4), mpoint=(3, 9), text="x <> y")],
    "diameter_dim_2p": [dict(p1=(-2, -2), p2=(6, 6)), dict(p1=(0, 5), p2=(0, -5))],
}
LOCS = [(12, 9), (-8, 9), (5, 4.5), (3, 20), (-3, -3), (7, 4), (3, 4.2)]

for _ver in ("R2007", "R2000", "R12"):
    for _kind, _kws in RADIAL_BASE.items():
        for _kw in _kws[:2]:
            for _ov in OVERRIDES:
                add_radial(_kind, _ver, override=_ov, **_kw)
for _kind in ("radius_dim", "diameter_dim"):
    for _ver in ("R2007", "R12"):
        for _loc in LOCS:
            for _ov in ({}, {"dimtmove": 0}, {"dimtmove": 1}, {"dimtmove": 2}, {"dimtih": 1}, {"dimtoh": 1}, {"dimtih": 1, "dimtmove": 1},
                        {"dimtoh": 1, "dimtmove": 2}, {"dimtad": 0}, {"dimtad": 0, "dimtmove": 1}, {"dimtad": 4, "dimtih": 1}, {"dimcen": -0.5},
                        {"dimtofl": 0, "dimcen": 0.4}, {"dimtmove": 1, "dimcen": -0.4, "dimtih": 1}):
                add_radial(_kind, _ver, override=_ov, center=(3, 4), radius=4, location=_loc)
                add_radial(_kind, _ver, override=_ov, center=(3, 4), radius=4, location=_loc, text="abc")
for _kind, _kws in RADIAL_BASE.items():
    for _kw in _kws:
        add_radial(_kind, **_kw)
        add_radial(_kind, "plain", **_kw)
        add_radial(_kind, render=False, **_kw)
        add_radial(_kind, dxfattribs={"layer": "DIM", "color": 3}, **_kw)
add_radial("radius_dim", center=(3, 4), mpoint=(3, 4))
add_radial("diameter_dim", center=(3, 4), mpoint=(3, 4))
add_radial("diameter_dim_2p", p1=(3, 4), p2=(3, 4))
add_radial("radius_dim", center=(3, 4), mpoint=(8, 4), post=lambda dl: setattr(dl.dimension.dxf, "dimtype", 7))
for _u in UCSES:
    for _ver in ("R2007", "R12"):
        for _kind in ("radius_dim", "diameter_dim"):
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), mpoint=(8, 6))
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), mpoint=(8, 6), override={"dimtix": 1, "dimtih": 1, "dimtmove": 1})
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), radius=4, location=(12, 9))
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), radius=4, location=(-6, 9), override={"dimtmove": 1, "dimtih": 1})
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), mpoint=(1, 4), override={"dimtoh": 1, "dimcen": -0.5, "dimtofl": 0})
            add_radial(_kind, _ver, ucs=_u, center=(3, 4), mpoint=(8, 6), override={"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2})

# ---- ordinate ---------------------------------------------------------------
ORD_OVERRIDES = [
    {}, {"dimtad": 0}, {"dimtad": 1}, {"dimtad": 4}, {"dimtad": 0, "dimtvp": 0.7}, {"dimtxt": 0.8, "dimgap": 0.3},
    {"dimasz": 0.5}, {"dimexo": 0.3}, {"dimclre": 3, "dimltex1": "DASHED", "dimlwe": 25}, {"dimscale": 2},
    {"dimdec": 0}, {"dimlfac": 2}, {"dimpost": "<> mm"}, {"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2},
    {"dimlim": 1, "dimtp": 0.1, "dimtm": 0.2}, {"dimtfill": 1}, {"dimtxsty": "NoSuchStyle"}, {"dimclrt": 5},
]
for _ver in ("R2007", "R2000", "R12"):
    for _dt in (0, 1):
        for _rot in (0, 30, -45, 90):
            for _fl, _off in (((3, 4), (2, 3)), ((3, 4), (-2, 3)), ((3, 4), (2, -3)), ((-3, 4), (-2, -3)), ((3, 4), (0, 0)), ((3, 4), (0, 3)), ((3, 4), (3, 0))):
                add_ordinate(_ver, feature_location=_fl, offset=_off, dtype=_dt, rotation=_rot)
            add_ordinate(_ver, feature_location=(13, 7), offset=(2, 3), dtype=_dt, origin=(10, 5), rotation=_rot)
        for _ov in ORD_OVERRIDES:
            add_ordinate(_ver, feature_location=(3.5, 4.25), offset=(2, 3), dtype=_dt, override=_ov)
            add_ordinate(_ver, feature_location=(3.5, 4.25), offset=(-2, -3), dtype=_dt, origin=(1, 1), rotation=20, override=_ov)
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, text=" ")
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=0, text="abc <> d")
add_ordinate("plain", feature_location=(3, 4), offset=(2, 3), dtype=1)
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, render=False)
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, dxfattribs={"layer": "DIM", "color": 3})
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, post=lambda dl: dl.dimension.dxf.discard("defpoint2"))
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, post=lambda dl: dl.dimension.dxf.discard("defpoint3"))
add_ordinate(feature_location=(3, 4), offset=(2, 3), dtype=1, post=lambda dl: dl.dimension.dxf.discard("defpoint"))
for _u in UCSES:
    for _ver in ("R2007", "R12"):
        for _dt in (0, 1):
            add_ordinate(_ver, ucs=_u, feature_location=(3, 4), offset=(2, 3), dtype=_dt)
            add_ordinate(_ver, ucs=_u, feature_location=(13, 7), offset=(-2, 3), dtype=_dt, origin=(10, 5), rotation=30)
            add_ordinate(_ver, ucs=_u, feature_location=(3, 4), offset=(2, 3), dtype=_dt, override={"dimtol": 1, "dimtp": 0.1, "dimtm": 0.2})

_rng = random.Random(2747)
for _ in range(200):
    _kind = _rng.choice(["radius_dim", "diameter_dim"])
    _ov = {}
    for _k, _vals in {
        "dimtad": (0, 1, 4), "dimtih": (0, 1), "dimtoh": (0, 1), "dimtix": (0, 1), "dimtmove": (0, 1, 2), "dimtofl": (0, 1),
        "dimcen": (0, 0.5, -0.5, 1), "dimblk": ("", "DOT", "OPEN", "ARCHTICK"), "dimtsz": (0, 0.1), "dimscale": (0.5, 1, 3),
        "dimsd1": (0, 1), "dimtol": (0, 1), "dimjust": (0, 1, 2), "dimdec": (0, 2, 4),
    }.items():
        if _rng.random() < 0.35:
            _ov[_k] = _rng.choice(_vals)
    _c = (round(_rng.uniform(-10, 10), 2), round(_rng.uniform(-10, 10), 2))
    _u = _rng.choice([None, None, UCSES[0], UCSES[2]])
    _ver = _rng.choice(["R2007", "R2000", "R12"])
    if _rng.random() < 0.5:
        add_radial(_kind, _ver, ucs=_u, override=_ov, center=_c, radius=round(_rng.uniform(0.5, 9), 2), angle=_rng.uniform(0, 360))
    else:
        add_radial(_kind, _ver, ucs=_u, override=_ov, center=_c, radius=round(_rng.uniform(0.5, 9), 2),
                   location=(round(_rng.uniform(-20, 20), 2), round(_rng.uniform(-20, 20), 2)))
for _ in range(100):
    _ov = {k: _rng.choice(v) for k, v in {"dimtad": (0, 1, 4), "dimexo": (0, 0.3), "dimasz": (0.25, 0.6), "dimtxt": (0.5, 1), "dimscale": (1, 2)}.items() if _rng.random() < 0.4}
    add_ordinate(
        _rng.choice(["R2007", "R12"]), ucs=_rng.choice([None, None, UCSES[0], UCSES[2]]), override=_ov,
        feature_location=(round(_rng.uniform(-20, 20), 2), round(_rng.uniform(-20, 20), 2)),
        offset=(round(_rng.uniform(-8, 8), 2), round(_rng.uniform(-8, 8), 2)), dtype=_rng.choice([0, 1]),
        origin=(round(_rng.uniform(-5, 5), 2), round(_rng.uniform(-5, 5), 2)), rotation=_rng.choice([0, 15, 90, -33.3]),
    )


@pytest.mark.parametrize("chunk", range(0, len(CASES), 400))
def test_render_radial_ordinate_matches_python(tmp_path, chunk):
    assert_parity(CASES[chunk : chunk + 400], python_expected, tmp_path, PKG, BIN)
