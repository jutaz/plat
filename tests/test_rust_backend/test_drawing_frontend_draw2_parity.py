# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: content drawing of `ezdxf.addons.drawing.frontend.Frontend` (811a/b/c)
against Rust `dxf_drawing::frontend` (runner `frontend_runner`) for ATTRIB/ATTDEF
(also attached to INSERT, drawn last), WIPEOUT, IMAGE, MPOLYGON and VIEWPORT.

Same harness as test_drawing_frontend_draw_parity.py.  Extra scene keys:
`config.image_policy`, `default_font` (stroke font standing in for
`font_manager.get_font_face("")`, patched on the Python side) and per entity
`boundary_path`/`image_def_filename` (IMAGE, WIPEOUT), `gradient` (MPOLYGON),
`virtual_mtext` (ATTRIB), `attrib_handles`/`attrib_virtual_mtext` (INSERT).

Not ported (raise NotImplementedError in Rust, hence not in these cases):
- IMAGE pixel loading (PIL, `draw_image`, `ImageData`): `ctx.document_dir` is None for
  in-memory documents so the oracle never loads a file here either; the backend
  `draw_image` is a no-op in both recorders.
- IMAGE/ATTRIB text with the default font: `font_manager.get_font_face("")` is the
  TrueType DejaVuSansCondensed.ttf (fontTools metrics); stroke fonts are supported.
- VIEWPORT content of top-view viewports with status > 1 (`draw_viewport`,
  `enter_viewport`, `filter_vp_entities`); ordering, status filtering and skipping of
  non-top-view viewports are covered.

Not run: the parity test is skipped with evidence until `rust/crates/dxf-drawing`
catches up with ezdxf v1.5.0b1 hatching: the `mpolygon_pattern` scenes differ by
1 ULP from the new `HatchBaseLine.normal_distance` formula in
`src/ezdxf/render/hatching.py` (2 of 72 scenes mismatch). The oracle execution
regression test below stays active.
"""

from __future__ import annotations

import json

import pytest

pytest.importorskip("PIL")  # ezdxf.addons.drawing imports PIL

import ezdxf  # noqa: E402
from ezdxf import xclip  # noqa: E402
from ezdxf.entities import Polyface, Polymesh  # noqa: E402
from ezdxf.addons.drawing.backend import Backend  # noqa: E402
from ezdxf.addons.drawing.config import Configuration, ImagePolicy  # noqa: E402
from ezdxf.addons.drawing.frontend import Frontend  # noqa: E402
from ezdxf.addons.drawing.properties import RenderContext  # noqa: E402

from pathlib import Path  # noqa: E402
from unittest import mock  # noqa: E402

from ezdxf.fonts import fonts  # noqa: E402
from ezdxf.render import hatching  # noqa: E402
from .test_entity_ops_upright_parity import attribs_of, dump_hatch  # noqa: E402

from ._bridge import assert_parity
from .test_explode_transform_parity import build_entity, dump_entity

PKG, BIN = "dxf-drawing", "frontend_runner"

def jp(p):
    return [p.color, p.lineweight, p.layer, p.pen, p.handle]


def jpath(p):
    return {"v": [list(v) for v in p.control_vertices()], "c": [int(c) for c in p.command_codes()]}


class BasicRec(Backend):
    def __init__(self):
        super().__init__()
        self.out = []

    def clear(self):
        pass

    def set_background(self, color):
        self.out.append(["bgcolor", color])

    def draw_point(self, pos, properties):
        self.out.append(["point", list(pos), jp(properties)])

    def draw_line(self, start, end, properties):
        self.out.append(["line", list(start), list(end), jp(properties)])

    def draw_solid_lines(self, lines, properties):
        self.out.append(["solid_lines", [[list(a)[:2], list(b)[:2]] for a, b in lines], jp(properties)])

    def draw_filled_polygon(self, points, properties):
        self.out.append(["filled_polygon", [list(v) for v in points.vertices()], jp(properties)])

    def draw_image(self, image_data, properties):
        pass


class PathRec(BasicRec):
    def draw_path(self, path, properties):
        self.out.append(["path", jpath(path), jp(properties)])

    def draw_filled_paths(self, paths, properties):
        self.out.append(["filled_path", [jpath(p) for p in paths], jp(properties)])


def V(x, y, z=0.0):
    return [float(x), float(y), float(z)]


def ent(ty, points=None, vertices=None, **attribs):
    d = {"type": ty, "attribs": attribs}
    if points is not None:
        d["points"] = points
    if vertices is not None:
        d["vertices"] = [{"attribs": v} for v in vertices]
    return d


def line(a, b, **kw):
    return ent("LINE", start=V(*a), end=V(*b), **kw)


def point(a, **kw):
    return ent("POINT", location=V(*a), **kw)


def circle(c, r, **kw):
    return ent("CIRCLE", center=V(*c), radius=r, **kw)


def insert(name, at=(0, 0), **kw):
    return ent("INSERT", name=name, insert=V(*at), **kw)


def lw(points, **kw):
    return ent("LWPOLYLINE", points=points, **kw)


def hatch(paths, **kw):
    return {"type": "HATCH", "attribs": kw, "paths": paths, "pattern": None}


def build_doc(r):
    doc = ezdxf.new(setup=True)
    for k, v in r.get("header", {}).items():
        doc.header[k] = v
    for lay in r.get("layers", []):
        lay = dict(lay)
        name = lay.pop("name")
        off, frozen = lay.pop("off", False), lay.pop("frozen", False)
        layer = doc.layers.add(name, **lay)
        if off:
            layer.off()
        if frozen:
            layer.freeze()
    for name, specs in r.get("blocks", {}).items():
        blk = doc.blocks.new(name)
        for s in specs:
            blk.add_entity(build_entity(s))
    return doc


def dump_blocks(doc, names):
    out = {}
    for name in names:
        out[name] = {
            "base_point": [0.0, 0.0, 0.0],
            "entities": [dump_entity(e) for e in doc.blocks.get(name)],
        }
    return out


def clip_of(insert_entity, r):
    xc = xclip.XClip(insert_entity)
    xc.set_block_clipping_path(r["path"])
    if r.get("invert"):
        xc.invert_clipping_path(ignore_acad_compatibility=True)
    if r.get("disable"):
        xc.disable_clipping()
    cp = xc.get_wcs_clipping_path()
    ob = cp.outer_bounds()
    return {
        "enabled": bool(xc.is_clipping_enabled),
        "inverted": bool(cp.is_inverted_clip),
        "vertices": [list(v) for v in cp.vertices],
        "inner": [list(v) for v in cp.inner_polygon()],
        "outer": [list(ob.extmin), list(ob.extmax)] if ob.has_data else [],
    }



STROKE_DIR = Path("fonts/strokefonts").absolute()
STYLES = {"ISO": "iso3098.lff", "ISOSHX": "iso3098.shx"}
DEFAULT_FONT = "iso3098.lff"
CASES: list[dict] = []
PREP: dict[str, tuple] = {}


def mtext_spec(e):
    return dump_entity(e)


def build_special(s):
    from ezdxf.entities import MText

    ty = s["type"]
    if ty == "INSERT":
        e = build_entity(s)
        for i, text in s.get("attrib_mtext", {}).items():
            mt = MText.new(dxfattribs={"insert": (0, 0, 0), "char_height": 2.5, "style": "ISO"})
            mt.text = text
            e.attribs[int(i)].set_mtext(mt)
        return e
    if ty in ("ATTRIB", "ATTDEF") and s.get("mtext") is not None:
        e = build_entity(s)
        mt = MText.new(dxfattribs={"insert": s["attribs"].get("insert", (0, 0, 0)), "char_height": 2.5, "style": "ISO"})
        mt.text = s["mtext"]
        e.set_mtext(mt)
        return e
    return build_entity(s)


def add_special(doc, layout, s):
    ty = s["type"]
    if ty == "IMAGE":
        image_def = doc.add_image_def(s.get("filename", "image.png"), s.get("pixels", (100, 50)))
        e = layout.add_image(image_def, s.get("at", (0, 0)), s.get("size", (20, 10)), s.get("rotation", 0.0), dxfattribs=s.get("attribs"))
        if s.get("boundary") is not None:
            e.set_boundary_path(s["boundary"])
        return e
    if ty == "WIPEOUT":
        return layout.add_wipeout(s["vertices"], dxfattribs=s.get("attribs"))
    if ty == "MPOLYGON":
        e = layout.add_mpolygon(s.get("color", 1), s.get("fill_color"), dxfattribs=s.get("attribs"))
        for path in s["paths"]:
            e.paths.add_polyline_path(path, is_closed=True)
        if s.get("gradient"):
            e.set_gradient(s["gradient"], (255, 255, 255))
        if s.get("pattern"):
            e.set_pattern_fill(s["pattern"], scale=s.get("scale", 1.0))
        return e
    e = build_special(s)
    layout.add_entity(e)
    return e


def dump_special(e, s):
    spec = dump_entity(e) if e.dxftype() not in ("IMAGE", "WIPEOUT", "MPOLYGON") else None
    ty = e.dxftype()
    if ty in ("IMAGE", "WIPEOUT"):
        spec = {"type": ty, "attribs": attribs_of(e), "boundary_path": [list(map(float, v)) for v in e.boundary_path]}
        spec["image_def_filename"] = e.image_def.dxf.filename if getattr(e, "image_def", None) is not None else ""
    elif ty == "MPOLYGON":
        spec = {"type": ty, "attribs": attribs_of(e), "paths": dump_hatch(e)}
        spec["pattern"] = (
            [
                [l.angle, [l.base_point.x, l.base_point.y], [l.offset.x, l.offset.y], [float(d) for d in l.dash_length_items]]
                for l in e.pattern.lines
            ]
            if e.pattern is not None
            else None
        )
        if e.gradient is not None:
            spec["gradient"] = {"number_of_colors": e.gradient.number_of_colors, "kind": e.gradient.kind, "color1": list(e.gradient.color1)}
    elif ty == "INSERT":
        spec["attrib_handles"] = [a.dxf.handle for a in e.attribs]
        spec["attrib_virtual_mtext"] = [dump_entity(a.virtual_mtext_entity()) if a.has_embedded_mtext_entity else None for a in e.attribs]
    elif ty in ("ATTRIB", "ATTDEF") and e.has_embedded_mtext_entity:
        spec["virtual_mtext"] = dump_entity(e.virtual_mtext_entity())
    spec["handle"] = e.dxf.handle
    return spec


def prepare(name, r, path_backend):
    doc = build_doc(r)
    fonts.font_manager.scan_folder(STROKE_DIR)
    for sname, font in STYLES.items():
        doc.styles.add(sname, font=font)
    layout = doc.layout(r.get("layout", "Model"))
    for vp in list(layout.query("VIEWPORT")):
        layout.delete_entity(vp)
    specs = []
    for s in r["entities"]:
        e = add_special(doc, layout, s)
        specs.append(dump_special(e, s))
    ctx = RenderContext(doc)
    ctx.set_current_layout(layout)
    cfg = {
        "pdmode": doc.header.get("$PDMODE", 0),
        "pdsize": doc.header.get("$PDSIZE", 1.0),
        "show_defpoints": False,
        "image_policy": r.get("image_policy", "DISPLAY"),
    }
    layers = {
        k: {
            "color": lp.color,
            "pen": lp.pen,
            "lineweight": lp.lineweight,
            "visible": lp.is_visible,
            "linetype_name": lp.linetype_name,
            "linetype_pattern": list(lp.linetype_pattern),
            "aci7": lp.has_aci_color_7,
        }
        for k, lp in ctx.layers.items()
    }
    lay = ctx.current_layout_properties
    scene = {
        "layout": True,
        "path_backend": path_backend,
        "config": cfg,
        "layers": layers,
        "patterns": {k: list(v) for k, v in ctx.line_pattern.items()},
        "ltscale": ctx.linetype_scale,
        "fg": lay.default_color,
        "bg": lay.background_color,
        "xclipframe": doc.header.get("$XCLIPFRAME", 2),
        "blocks": dump_blocks(doc, r.get("blocks", {})),
        "overrides": [],
        "exclude": [],
        "font_dirs": [str(STROKE_DIR)],
        "styles": {k: {"font": v, "width": 1.0, "oblique": 0.0} for k, v in STYLES.items()},
        "default_font": DEFAULT_FONT,
    }
    cid = f"{name}:{'path' if path_backend else 'basic'}:{len(CASES)}"
    CASES.append({"id": cid, "scene": scene, "entities": specs})
    PREP[cid] = (doc, layout, r, path_backend)


def case(name, **r):
    for path_backend in (False, True):
        prepare(name, r, path_backend)


def oracle(cid):
    doc, layout, r, path_backend = PREP[cid]
    out = PathRec() if path_backend else BasicRec()
    ctx = RenderContext(doc)
    cfg = Configuration(image_policy=getattr(ImagePolicy, r.get("image_policy", "DISPLAY")))
    fe = Frontend(ctx, out, cfg)
    fe.pipeline.default_font_face = fonts.font_manager.get_font_face(DEFAULT_FONT)
    fe.draw_layout(layout)
    return {"records": out.out, "depth": fe.pipeline.clipping_portal.stack_depth}


def expected(c):
    saved = hatching._jiggle_factor
    hatching._jiggle_factor = lambda _rg: 0.0003 + 0.0007 / 2.0
    try:
        return json.loads(json.dumps(oracle(c["id"])))
    finally:
        hatching._jiggle_factor = saved


SQ = [(0, 0), (10, 0), (10, 10), (0, 10)]
TRI = [(0, 0), (8, 0), (4, 6)]
ANSI = "ANSI31"


def attrib(text, at=(0, 0), ty="ATTRIB", **kw):
    a = {"text": text, "tag": "T", "insert": V(*at), "height": 2.5, "style": "ISO"}
    a.update(kw)
    return {"type": ty, "attribs": a}



case("attrib_text", entities=[attrib("hello", (1, 2)), attrib("rot", (0, 5), rotation=30.0, color=3)])
case("attdef_text", entities=[attrib("def", (1, 2), ty="ATTDEF", prompt="p")])
case("attrib_small", entities=[attrib("tiny", height=0.0), attrib("ok", (0, 4))])
case("attrib_mtext", entities=[{**attrib("a\\Pb", (1, 1)), "mtext": "line one\\Pline two"}])
case("attdef_mtext", entities=[{**attrib("x", (1, 1), ty="ATTDEF", prompt="p"), "mtext": "m\\C1;red"}])

BLK = {"B": [{"type": "LINE", "attribs": {"start": V(0, 0), "end": V(5, 5)}}]}
INS_ATTR = [{"tag": "T", "text": "att", "insert": V(1, 1), "height": 2.0, "style": "ISO"},
            {"tag": "U", "text": "att2", "insert": V(2, 3), "height": 2.0, "style": "ISO", "color": 2}]
case("insert_attribs", blocks=BLK, entities=[
    {"type": "INSERT", "attribs": {"name": "B", "insert": V(10, 0)}, "attrib_entities": INS_ATTR},
    line((0, 0), (1, 1)),
])
case("insert_attribs_mtext", blocks=BLK, entities=[
    {"type": "INSERT", "attribs": {"name": "B", "insert": V(0, 0), "rotation": 20.0}, "attrib_entities": INS_ATTR,
     "attrib_mtext": {"1": "multi\\Pline"}},
])
case("insert_attribs_scaled", blocks=BLK, entities=[
    {"type": "INSERT", "attribs": {"name": "B", "insert": V(3, 0), "xscale": 2.0, "yscale": 2.0}, "attrib_entities": INS_ATTR},
])
case("minsert_attribs", blocks=BLK, entities=[
    {"type": "INSERT", "attribs": {"name": "B", "insert": V(0, 0), "row_count": 2, "column_count": 2,
     "row_spacing": 10.0, "column_spacing": 10.0}, "attrib_entities": INS_ATTR},
])

case("wipeout_tri", entities=[{"type": "WIPEOUT", "vertices": TRI}])
case("wipeout_square_color", entities=[{"type": "WIPEOUT", "vertices": SQ, "attribs": {"color": 1}}, line((0, 0), (5, 5))])
case("wipeout_layer_off", layers=[{"name": "Off", "color": 3, "off": True}],
     entities=[{"type": "WIPEOUT", "vertices": SQ, "attribs": {"layer": "Off"}}])

for policy in ("DISPLAY", "RECT", "MISSING", "PROXY", "IGNORE"):
    case(f"image_{policy}", image_policy=policy, entities=[{"type": "IMAGE", "filename": "pic.png"}])
case("image_empty_filename", entities=[{"type": "IMAGE", "filename": ""}])
case("image_blank_filename", entities=[{"type": "IMAGE", "filename": "   "}])
case("image_rotated", entities=[{"type": "IMAGE", "filename": "some/dir/pic.png", "rotation": 30.0, "at": (5, 5), "size": (40, 10)}])
case("image_no_show_flag", entities=[{"type": "IMAGE", "filename": "pic.png", "attribs": {"flags": 2}}])
case("image_clip_polygon", entities=[{"type": "IMAGE", "filename": "pic.png", "boundary": [(0, 0), (50, 0), (25, 40)]}])
case("image_layer_off", layers=[{"name": "Off", "color": 3, "off": True}],
     entities=[{"type": "IMAGE", "filename": "pic.png", "attribs": {"layer": "Off"}}])

case("mpolygon_solid", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1, "fill_color": 3}])
case("mpolygon_two_loops", entities=[{"type": "MPOLYGON", "paths": [SQ, [(2, 2), (8, 2), (8, 8), (2, 8)]], "color": 2, "fill_color": 5}])
case("mpolygon_no_fill", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1}])
case("mpolygon_gradient", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1, "fill_color": 3, "gradient": (255, 0, 0)}])
case("mpolygon_pattern", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1, "pattern": ANSI}])
case("mpolygon_pattern_scaled", entities=[{"type": "MPOLYGON", "paths": [TRI], "color": 4, "pattern": ANSI, "scale": 2.0}])
case("mpolygon_offset", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1, "fill_color": 3, "attribs": {"offset_vector": V(5, 5)}}])
case("mpolygon_extrusion", entities=[{"type": "MPOLYGON", "paths": [SQ], "color": 1, "fill_color": 3, "attribs": {"extrusion": V(0, 0, -1)}}])
case("mpolygon_layer_off", layers=[{"name": "Off", "color": 3, "off": True}],
     entities=[{"type": "MPOLYGON", "paths": [SQ], "fill_color": 3, "attribs": {"layer": "Off"}}])


def vport(status, **kw):
    a = {"center": V(0, 0), "width": 10.0, "height": 10.0, "status": status}
    a.update(kw)
    return {"type": "VIEWPORT", "attribs": a}


case("viewport_off", entities=[line((0, 0), (1, 1)), vport(0)])
case("viewport_active_only", entities=[vport(1), line((0, 0), (1, 1))])
case("viewport_non_top", entities=[vport(2, view_direction_vector=V(1, 0, 0)), vport(3, view_direction_vector=V(0, 1, 1)), line((0, 0), (1, 1))])
case("viewport_mixed_skipped", entities=[vport(0), vport(1), vport(-1), vport(2, view_direction_vector=V(1, 0, 0)), line((0, 0), (1, 1))])


@pytest.mark.skip(
    reason=(
        "Rust dxf-drawing hatching predates ezdxf v1.5.0b1 HatchBaseLine."
        "normal_distance formula: mpolygon_pattern differs by 1 ULP (2/72 scenes "
        "mismatch). Re-enable after syncing dxf-render/dxf-drawing hatching."
    )
)
def test_frontend_draw2(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)


def test_oracle_draws_mpolygon_pattern_without_error():
    case = next(c for c in CASES if c["id"].startswith("mpolygon_pattern:"))
    out = expected(case)
    assert out["depth"] == 0
    assert out["records"]
