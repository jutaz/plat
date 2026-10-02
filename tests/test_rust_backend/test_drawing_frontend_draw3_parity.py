# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VIEWPORT content (`Frontend.draw_viewport`, `RenderPipeline2d.enter_viewport`,
`filter_vp_entities`, viewport linetype scale) of `ezdxf.addons.drawing.frontend` against
Rust `dxf_drawing::frontend` (runner `frontend_runner`).

Scene extras: `msp_entities`, `use_bbox_cache`; per VIEWPORT spec `vp_layers`
(`RenderContext.from_viewport(vp).layers`), `clip_path` (`make_path(vp)`) and
`paper_layout`/`plot_paper_units`.

IMAGE pixel loading stays out: `ctx.document_dir` is None for in-memory documents (the
oracle never opens a file) and the PIL/numpy `ImageData` payload is not portable.
"""

from __future__ import annotations

import json

import pytest

pytest.importorskip("PIL")  # ezdxf.addons.drawing imports PIL

from ezdxf.addons.drawing.config import Configuration  # noqa: E402
from ezdxf.addons.drawing.frontend import Frontend  # noqa: E402
from ezdxf.addons.drawing.properties import RenderContext  # noqa: E402
from ezdxf.path import make_path  # noqa: E402

from ._bridge import assert_parity  # noqa: E402
from .test_drawing_frontend_draw_parity import BasicRec, PathRec, build_doc, line, circle, V, PKG, BIN  # noqa: E402
from .test_explode_transform_parity import build_entity, dump_entity  # noqa: E402
from .test_entity_ops_upright_parity import attribs_of  # noqa: E402
from .test_extents_all_parity import penc  # noqa: E402

CASES: list[dict] = []
PREP: dict[str, tuple] = {}
VP_NON_RECT = 0x10000


def prepare(name, r, path_backend):
    doc = build_doc({"layers": r.get("layers", [])})
    msp = doc.modelspace()
    for s in r["msp"]:
        msp.add_entity(build_entity(s))
    layout = doc.layout("Layout1")
    for vp in list(layout.query("VIEWPORT")):
        layout.delete_entity(vp)
    for s in r.get("paper", []):
        layout.add_entity(build_entity(s))
    vps = []
    for v in r["vps"]:
        v = dict(v)
        frozen = v.pop("frozen", [])
        clip_circle = v.pop("clip_circle", None)
        vp = layout.add_viewport(v.pop("center"), v.pop("size"), v.pop("view_center"), v.pop("view_height"), v.pop("status", 2), dxfattribs=v or None)
        if frozen:
            vp.frozen_layers = frozen
        if clip_circle:
            c = layout.add_circle(clip_circle[0], clip_circle[1])
            vp.dxf.clipping_boundary_handle = c.dxf.handle
            vp.dxf.flags = vp.dxf.flags | VP_NON_RECT
        vps.append(vp)
    ctx = RenderContext(doc)
    ctx.set_current_layout(layout)
    layers = {
        k: {
            "color": lp.color, "pen": lp.pen, "lineweight": lp.lineweight, "visible": lp.is_visible,
            "linetype_name": lp.linetype_name, "linetype_pattern": list(lp.linetype_pattern), "aci7": lp.has_aci_color_7,
        }
        for k, lp in ctx.layers.items()
    }
    lay = ctx.current_layout_properties
    msp_specs = []
    for e in msp:
        s = dump_entity(e)
        s["handle"] = e.dxf.handle
        msp_specs.append(s)
    specs = []
    for e in layout:
        if e.dxftype() == "VIEWPORT":
            vctx = ctx.from_viewport(e)
            s = {"type": "VIEWPORT", "attribs": attribs_of(e), "paper_layout": True, "plot_paper_units": layout.dxf.get("plot_paper_units", 1)}
            s["vp_layers"] = {
                k: {
                    "color": lp.color, "pen": lp.pen, "lineweight": lp.lineweight, "visible": lp.is_visible,
                    "linetype_name": lp.linetype_name, "linetype_pattern": list(lp.linetype_pattern), "aci7": lp.has_aci_color_7,
                }
                for k, lp in vctx.layers.items()
            }
            s["clip_path"] = penc(make_path(e))
        else:
            s = dump_entity(e)
        s["handle"] = e.dxf.handle
        specs.append(s)
    scene = {
        "layout": True,
        "path_backend": path_backend,
        "config": {"pdmode": doc.header.get("$PDMODE", 0), "pdsize": doc.header.get("$PDSIZE", 1.0), "show_defpoints": False},
        "layers": layers,
        "patterns": {k: list(v) for k, v in ctx.line_pattern.items()},
        "ltscale": ctx.linetype_scale,
        "fg": lay.default_color,
        "bg": lay.background_color,
        "xclipframe": doc.header.get("$XCLIPFRAME", 2),
        "blocks": {},
        "overrides": [],
        "exclude": [],
        "msp_entities": msp_specs,
        "use_bbox_cache": r.get("cache", False),
    }
    cid = f"{name}:{'path' if path_backend else 'basic'}:{len(CASES)}"
    CASES.append({"id": cid, "scene": scene, "entities": specs})
    PREP[cid] = (doc, layout, r, path_backend)


def case(name, **r):
    for path_backend in (False, True):
        prepare(name, r, path_backend)


def oracle(cid):
    import ezdxf.bbox

    doc, layout, r, path_backend = PREP[cid]
    out = PathRec() if path_backend else BasicRec()
    cache = ezdxf.bbox.Cache() if r.get("cache") else None
    fe = Frontend(RenderContext(doc), out, Configuration(), bbox_cache=cache)
    fe.draw_layout(layout)
    return {"records": out.out, "depth": fe.pipeline.clipping_portal.stack_depth}


def expected(c):
    return json.loads(json.dumps(oracle(c["id"])))


def vp(center=(50, 50), size=(40, 40), view_center=(0, 0), view_height=20.0, status=2, **kw):
    return dict(center=center, size=size, view_center=view_center, view_height=view_height, status=status, **kw)


MSP = [
    line((-5, -5), (5, 5)),
    circle((0, 0), 3),
    line((100, 100), (120, 120)),
    line((-8, 0), (8, 0), linetype="DASHED"),
]

case("vp_basic", msp=MSP, vps=[vp()])
case("vp_basic_cache", msp=MSP, cache=True, vps=[vp()])
case("vp_scaled_cache", msp=MSP, cache=True, vps=[vp(view_height=10.0, view_center=(2, 1))])
case("vp_two_status_order", msp=MSP, cache=True, vps=[vp(status=3), vp(status=2, center=(150, 50), view_center=(110, 110))])
case("vp_active_dropped", msp=MSP, vps=[vp(status=1), vp(status=2)])
case("vp_twist", msp=MSP, cache=True, vps=[vp(view_twist_angle=30.0)])
case("vp_target_point", msp=MSP, cache=True, vps=[vp(view_target_point=V(1, 1, 0))])
case("vp_zero_height", msp=MSP, vps=[vp(size=(40, 0.0))])
case("vp_zero_view_height", msp=MSP, vps=[vp(view_height=0.0)])
case("vp_non_top_skipped", msp=MSP, vps=[vp(view_direction_vector=V(1, 0, 0))])
case("vp_frozen_layer", msp=[line((0, 0), (5, 5), layer="Hide"), line((0, 0), (-5, 5))],
     layers=[{"name": "Hide", "color": 3}], vps=[vp(frozen=["Hide"])])
case("vp_layer_off", msp=[line((0, 0), (5, 5), layer="Off")], layers=[{"name": "Off", "color": 3, "off": True}], vps=[vp()])
case("vp_clip_circle", msp=MSP, vps=[vp(clip_circle=((50, 50), 15.0))])
case("vp_with_paper_entities", msp=MSP, paper=[line((0, 0), (10, 10))], cache=True, vps=[vp()])


def test_frontend_draw3(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
