# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `RenderContext` (upstream test_810_drawing_properties.py).

Each case is an op-script replayed on `ezdxf.new(setup=["linetypes"])` (oracle)
and on the Rust `Drawing::new` + `setup_linetypes`. Every step yields
`{ok: value}` or `{error: Name}`. Properties are dumped as JSON dicts.
"""

from __future__ import annotations

import ezdxf
from ezdxf.addons import acadctb
from ezdxf.addons.drawing import properties as P
from ezdxf.entities import Hatch

from ._bridge import assert_parity

VERSION = "AC1027"


def layer(name, **kw):
    return {"op": "layer_add", "name": name, **kw}


def lset(name, attr, value):
    return {"op": "layer_set", "name": name, "attr": attr, "value": value}


def add(as_, m, args, layout="msp", **attribs):
    return {"op": "add", "as": as_, "m": m, "args": args, "layout": layout, "dxfattribs": attribs}


def line(as_, layout="msp", **attribs):
    return add(as_, "add_line", [[0, 0], [1, 1]], layout, **attribs)


def ctx(as_="c", **kw):
    return {"op": "ctx_new", "as": as_, **kw}


def rc(m, ref=None, c="c", **kw):
    s = {"op": "rc", "ctx": c, "m": m, **kw}
    if ref is not None:
        s["ref"] = ref
    return s


def attr(name, c="c"):
    return {"op": "ctx_attr", "ctx": c, "name": name}


def dump(c="c"):
    return {"op": "layers_dump", "ctx": c}


def hdr(var, value):
    return {"op": "header", "var": var, "value": value}


def vp(name="vp1", status=2):
    return {
        "op": "vp_add", "layout": "Layout1", "as": name, "center": [2.5, 2.5],
        "size": [5, 5], "view_center_point": [7.5, 7.5], "view_height": 10, "status": status,
    }


ALL_ATTRS = [attr(n) for n in (
    "units", "linetype_scale", "pdsize", "pdmode", "measurement", "line_pattern", "fonts", "layout")]

LAYERS = [
    layer("L1", color=1, linetype="DASHED", lineweight=50),
    layer("L2", color=7),
    layer("L3", color=3, true_color=0x112233),
    layer("L4", color=5, plot=False),
    layer("L5", color=6, linetype="CENTER", lineweight=13),
    layer("Mixed", color=4),
]
LAYERS += [
    lset("L5", "color", -6),
    lset("L2", "flags", 1),
    {"op": "layer_transp", "name": "L1", "value": 0.5},
    {"op": "layer_transp", "name": "L4", "value": 0.25},
]


def all_(ref, c="c"):
    return rc("resolve_all", ref, c=c)


def entities_on_layers():
    steps = []
    for i, name in enumerate(["L1", "L2", "L3", "L4", "L5", "Mixed", "missing", "0"]):
        steps.append(line(f"e{i}", layer=name))
    return steps


def e_all(n=8, c="c"):
    return [all_(f"e{i}", c=c) for i in range(n)]


def acis():
    steps = []
    for i, a in enumerate([0, 1, 2, 7, 8, 255, 256, 257, -1, 300]):
        steps.append(line(f"a{i}", layer="L1", color=a))
        steps.append(rc("resolve_color", f"a{i}"))
        steps.append(rc("resolve_pen", f"a{i}"))
    steps.append(line("t0", color=1, true_color=0x123456))
    steps.append(line("t1", true_color=0x654321, transparency=0x020000A0))
    steps.append(line("t2", transparency=0x01000000))
    steps.append(line("t3", transparency=0x020000FF))
    steps += [all_("t0"), all_("t1"), all_("t2"), all_("t3")]
    for a in (0, 1, 7, 256, 257):
        steps.append({"op": "rc", "ctx": "c", "m": "resolve_aci_color", "aci": a, "layer": "l1"})
    return steps


def lt_lw():
    steps = []
    for i, (lt, lw) in enumerate([
        ("BYLAYER", -1), ("BYBLOCK", -2), ("Continuous", -3), ("DASHED", 0), ("dashed", 13),
        ("CENTER", 211), ("DOT", 5), ("MissingLT", 18),
    ]):
        steps.append(line(f"p{i}", layer="L5", linetype=lt, lineweight=lw))
        steps += [rc("resolve_linetype", f"p{i}"), rc("resolve_lineweight", f"p{i}"), all_(f"p{i}")]
    return steps


FONTS = [
    {"op": "style_add", "name": "ARIAL", "font": "arial.ttf"},
    {"op": "style_add", "name": "SHX", "font": "txt.shx"},
    {"op": "style_add", "name": "Ext", "font": "", "family": "Arial", "bold": True},
    {"op": "style_add", "name": "Ext2", "font": "", "family": "DejaVu Sans", "italic": True},
    {"op": "style_add", "name": "NoFam", "font": ""},
    {"op": "style_add", "name": "DejaVu", "font": "DejaVuSans.ttf"},
    {"op": "style_add", "name": "Lib", "font": "LiberationSans-Regular.ttf"},
    {"op": "style_add", "name": "Unknown", "font": "doesnotexist.ttf"},
]


def texts():
    steps = []
    for i, st in enumerate(["Standard", "arial", "SHX", "Ext", "ext2", "NoFam", "DejaVu", "Lib", "unknown", "nostyle"]):
        steps.append(add(f"x{i}", "add_text", ["abc"], style=st))
        steps += [rc("resolve_font", f"x{i}"), all_(f"x{i}")]
    return steps


BLOCK = [
    {"op": "new_block", "name": "B"},
    line("bl0", layout="B", layer="0", color=0, linetype="BYBLOCK", lineweight=-2),
    line("bl1", layout="B", layer="L3", color=0),
    line("bl2", layout="B", layer="0"),
    add("ins", "add_blockref", ["B", [0, 0]], layer="L1", color=1, linetype="DASHED", lineweight=35,
        transparency=0x020000C0),
    add("ins2", "add_blockref", ["B", [0, 0]], layer="L3", color=0, invisible=1),
]


def hatches():
    return [
        {"op": "add_hatch", "as": "h0", "layout": "msp"},
        {"op": "add_hatch", "as": "h1", "layout": "msp", "color": 3},
        {"op": "set_gradient", "ref": "h1", "color1": [1, 2, 3], "color2": [4, 5, 6], "rotation": 30,
         "centered": 0.5, "name": "SPHERICAL"},
        {"op": "add_hatch", "as": "h2", "layout": "msp"},
        {"op": "set_gradient", "ref": "h2", "color1": [10, 20, 30], "one_color": 1, "tint": 0.5},
        {"op": "add_hatch", "as": "h3", "layout": "msp"},
        {"op": "set_pattern_fill", "ref": "h3", "name": "ANSI31", "scale": 2.0, "angle": 30.0,
         "definition": [[45, [0, 0], [0, 1], [1, -1]]]},
        {"op": "add_hatch", "as": "h4", "layout": "msp"},
        {"op": "set_pattern_fill", "ref": "h4", "name": "ansi31", "scale": 1.0,
         "definition": [[0, [0, 0], [0, 2], [3, -1]]]},
        {"op": "add_hatch", "as": "h5", "layout": "msp"},
        {"op": "set_pattern_fill", "ref": "h5", "name": "ANSI32", "double": 1, "scale": 0.5, "angle": 10.0},
        {"op": "add_hatch", "as": "h6", "layout": "msp"},
        {"op": "set_solid_fill", "ref": "h6", "color": 2, "rgb": [9, 8, 7]},
        {"op": "ctx_new", "as": "c"},
        *[all_(f"h{i}") for i in range(7)],
        *[rc("resolve_filling", f"h{i}") for i in range(7)],
        rc("resolve_filling", "h3"),
        add("ln", "add_line", [[0, 0], [1, 0]]),
        rc("resolve_filling", "ln"),
    ]


def vp_ovr(**kw):
    return {"op": "ovr_commit", "layer": "L1", "vp": "vp1", **kw}


CASES = {
    "init_default": [ctx(), *ALL_ATTRS, dump()],
    "init_with_layers": [*LAYERS, ctx(), *ALL_ATTRS, dump()],
    "init_nodoc": [ctx(nodoc=True), *ALL_ATTRS, dump()],
    "init_header_metric": [
        hdr("$INSUNITS", 4), hdr("$MEASUREMENT", 1), hdr("$LTSCALE", 2.0), hdr("$PDMODE", 3),
        hdr("$PDSIZE", 5.0), ctx(), *ALL_ATTRS],
    "init_unitless_metric": [hdr("$INSUNITS", 0), hdr("$MEASUREMENT", 1), ctx(), *ALL_ATTRS],
    "init_unitless_imperial": [hdr("$INSUNITS", 0), hdr("$MEASUREMENT", 0), ctx(), *ALL_ATTRS],
    "ctb_missing_file": [*LAYERS, ctx(ctb="does_not_exist.ctb"), *ALL_ATTRS, *entities_on_layers(), *e_all(),
                         *acis()],
    "ctb_object": [
        {"op": "ctb_new", "as": "t", "styles": [[1, [22, 33, 44]], [2, [1, 1, 1]], [255, [7, 8, 9]]]},
        *LAYERS, ctx(ctb={"$ctb": "t"}), dump(), *acis()],
    "ctb_set_layout_object": [
        {"op": "ctb_new", "as": "t", "styles": [[1, [22, 33, 44]]]},
        *LAYERS, ctx(), {"op": "set_layout", "ctx": "c", "layout": "Layout1", "ctb": {"$ctb": "t"}},
        *ALL_ATTRS, dump(), *acis()],
    "visibility": [
        *LAYERS, *entities_on_layers(), ctx(), *e_all(),
        add("f0", "add_3dface", [[[0, 0], [1, 0], [1, 1], [0, 1]]], invisible_edges=15),
        add("f1", "add_3dface", [[[0, 0], [1, 0], [1, 1], [0, 1]]], invisible_edges=0),
        add("inv", "add_line", [[0, 0], [1, 1]], invisible=1),
        all_("f0"), all_("f1"), all_("inv"),
        rc("resolve_visible", "e1"), rc("resolve_visible", "e1", layer="l1"),
    ],
    "export_mode": [*LAYERS, *entities_on_layers(), ctx(export_mode=True), *e_all(), dump()],
    "attrib_visibility": [
        *LAYERS, {"op": "new_block", "name": "B"},
        add("ins", "add_blockref", ["B", [0, 0]], layer="L1"),
        {"op": "add_attrib", "as": "at0", "insert": "ins", "tag": "T", "text": "x", "dxfattribs": {"flags": 1}},
        {"op": "add_attrib", "as": "at1", "insert": "ins", "tag": "U", "text": "y", "dxfattribs": {}},
        {"op": "add_attrib", "as": "at2", "insert": "ins", "tag": "V", "text": "y", "dxfattribs": {"invisible": 1}},
        {"op": "add_attrib", "as": "at3", "insert": "ins", "tag": "W", "text": "y",
         "dxfattribs": {"layer": "L2"}},
        ctx(), all_("at0"), all_("at1"), all_("at2"), all_("at3"), all_("ins")],
    "colors": [*LAYERS, ctx(), *acis()],
    "colors_aci7_set_colors": [
        *LAYERS, ctx(), *acis(),
        {"op": "set_colors", "ctx": "c", "bg": "#ffffff"}, dump(), attr("layout"), *acis(),
        {"op": "set_colors", "ctx": "c", "bg": "#000000", "fg": "#ff0000"}, dump(), attr("layout"),
        {"op": "set_colors", "ctx": "c", "bg": "#12345680"}, attr("layout"),
        {"op": "set_colors", "ctx": "c", "bg": "xyz"},
        {"op": "set_colors", "ctx": "c", "bg": "#ffffff", "fg": "nope"},
    ],
    "transparency": [
        layer("T1", color=2), {"op": "layer_transp", "name": "T1", "value": 0.0},
        layer("T2", color=2), {"op": "layer_transp", "name": "T2", "value": 1.0},
        layer("T3", color=7), {"op": "layer_transp", "name": "T3", "value": 0.5},
        {"op": "layer_transp", "name": "T3", "value": 2.0},
        line("l0", layer="T1"), line("l1", layer="T2"), line("l2", layer="T3"),
        line("l3", layer="T3", transparency=0x020000FF), line("l4", layer="T3", transparency=0x01000000),
        ctx(), dump(), all_("l0"), all_("l1"), all_("l2"), all_("l3"), all_("l4"),
    ],
    "linetype_lineweight": [*LAYERS, ctx(), *lt_lw()],
    "linetype_custom_pattern": [
        {"op": "ltype_add", "name": "MyLT", "pattern": [12.0, 6.0, -3.0, 3.0, -3.0]},
        {"op": "ltype_add", "name": "Short", "pattern": [1.0]},
        {"op": "ltype_add", "name": "Gap", "pattern": [3.0, -1.0, -2.0]},
        layer("LL", linetype="MyLT"), line("m0", layer="LL"), line("m1", linetype="MyLT"),
        line("m2", linetype="Short"), line("m3", linetype="Gap"),
        ctx(), attr("line_pattern"), all_("m0"), all_("m1"), all_("m2"), all_("m3"),
    ],
    "fonts": [*FONTS, ctx(), attr("fonts"), *texts()],
    "block_push_pop": [
        *LAYERS, *BLOCK, ctx(), all_("bl0"),
        {"op": "push_state", "ctx": "c", "ref": "ins"},
        all_("bl0"), all_("bl1"), all_("bl2"),
        rc("resolve_visible", "bl0"), rc("resolve_layer", "bl2"), rc("resolve_color", "bl0"),
        {"op": "rc", "ctx": "c", "m": "resolve_aci_color", "aci": 0, "layer": "l1"},
        {"op": "push_state", "ctx": "c", "ref": "ins2"},
        all_("bl0"), all_("bl2"),
        {"op": "pop_state", "ctx": "c"}, all_("bl2"),
        {"op": "pop_state", "ctx": "c"}, all_("bl2"),
        {"op": "pop_state", "ctx": "c"},
    ],
    "viewport_overrides": [
        *LAYERS, vp(), vp("vp2", 3),
        vp_ovr(color=3, transparency=0.4, linetype="CENTER", lineweight=50),
        ctx(), {"op": "from_viewport", "ctx": "c", "vp": "vp1", "as": "v"}, dump("c"), dump("v"),
        *entities_on_layers(), *e_all(c="c"), *e_all(c="v"),
        {"op": "from_viewport", "ctx": "c", "vp": "vp2", "as": "v2"}, dump("v2"),
        all_("e0", c="v"),
    ],
    "viewport_rgb_override": [
        *LAYERS, vp(), vp_ovr(rgb=[10, 20, 30]), ctx(),
        {"op": "from_viewport", "ctx": "c", "vp": "vp1", "as": "v"}, dump("v"),
    ],
    "viewport_frozen": [
        *LAYERS, vp(), {"op": "vp_frozen", "vp": "vp1", "names": ["l3", "Mixed"]},
        *entities_on_layers(), ctx(), {"op": "from_viewport", "ctx": "c", "vp": "vp1", "as": "v"},
        dump("v"), *e_all(c="v"), all_("vp1"), all_("vp1", c="v"),
    ],
    "viewport_ctb": [
        {"op": "ctb_new", "as": "t", "styles": [[1, [22, 33, 44]]]},
        *LAYERS, vp(), ctx(ctb={"$ctb": "t"}),
        {"op": "from_viewport", "ctx": "c", "vp": "vp1", "as": "v"}, dump("v"),
    ],
    "viewport_visible_status": [
        vp("v0", 0), vp("v1", 1), vp("v2", 2), ctx(), all_("v0"), all_("v1"), all_("v2"),
    ],
    "layer_override_callback": [
        *LAYERS, ctx(), {"op": "override_off", "ctx": "c", "names": ["l1", "MIXED"]},
        {"op": "set_layout", "ctx": "c", "layout": "Model"}, dump(),
        vp(), {"op": "from_viewport", "ctx": "c", "vp": "vp1", "as": "v"}, dump("v"),
        {"op": "set_layout", "ctx": "c", "layout": "Layout1"}, dump(), attr("layout"),
    ],
    "set_current_layout": [
        *LAYERS, ctx(), {"op": "set_layout", "ctx": "c", "layout": "Layout1"}, attr("layout"), dump(),
        {"op": "set_layout", "ctx": "c", "layout": "Model", "ctb": "missing.ctb"}, attr("layout"),
        {"op": "set_layout", "ctx": "c", "layout": "Nope"},
    ],
    "ltscale": [
        hdr("$LTSCALE", 3.0), line("s0", ltscale=2.0), line("s1"), ctx(),
        rc("resolve_linetype_scale", "s0"), rc("resolve_linetype_scale", "s1"), all_("s0"),
    ],
    "units": [hdr("$INSUNITS", 6), ctx(), {"op": "rc", "ctx": "c", "m": "resolve_units"}],
    "is_valid_color": [
        {"op": "is_valid_color", "value": v} for v in (
            "#ffffff", "#FFFFFF", "#ffffff00", "#fff", "red", "", "#gggggg", "#ffffff0", 123, None, 1.5)
    ],
    "hatch_fills": hatches(),
}


def dump_font(f):
    return None if f is None else list(f)


def dump_pattern(p):
    if p is None:
        return None
    return [[ln[0], [float(ln[1][0]), float(ln[1][1])], [float(ln[2][0]), float(ln[2][1])], list(ln[3])]
            for ln in p]


def dump_filling(f):
    if f is None:
        return None
    return {
        "type": int(f.type), "name": f.name, "angle": f.angle, "color1": f.gradient_color1,
        "color2": f.gradient_color2, "centered": f.gradient_centered, "scale": f.pattern_scale,
        "pattern": dump_pattern(f.pattern),
    }


def dump_props(p):
    return {
        "color": p.color, "pen": p.pen, "linetype_name": p.linetype_name,
        "linetype_pattern": list(p.linetype_pattern), "linetype_scale": p.linetype_scale,
        "lineweight": p.lineweight, "is_visible": p.is_visible, "layer": p.layer,
        "font": dump_font(p.font), "filling": dump_filling(p.filling), "units": int(p.units),
    }


def dump_layer(p):
    return [p.layer, p.color, p.pen, p.is_visible, p.linetype_name, list(p.linetype_pattern),
            p.lineweight, p.has_aci_color_7]


def oracle_case(case):
    doc = ezdxf.new(case["version"], setup=case["setup"])
    ids, ctbs, ctxs, out = {}, {}, {}, []

    def layout_of(name):
        return doc.modelspace() if name == "msp" else doc.blocks.get(name)

    def ctb_arg(v):
        if v is None:
            return ""
        if isinstance(v, dict):
            return ctbs[v["$ctb"]]
        return v

    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "layer_add":
                kw = {k: s[k] for k in ("color", "linetype", "lineweight", "plot", "true_color") if k in s}
                doc.layers.add(s["name"], **kw)
            elif op == "layer_set":
                doc.layers.get(s["name"]).dxf.set(s["attr"], s["value"])
            elif op == "layer_transp":
                doc.layers.get(s["name"]).transparency = s["value"]
            elif op == "ltype_add":
                doc.linetypes.add(s["name"], s["pattern"], description=s.get("description", ""))
            elif op == "style_add":
                st = doc.styles.add(s["name"], font=s["font"])
                if "family" in s:
                    st.set_extended_font_data(
                        s["family"], italic=s.get("italic", False), bold=s.get("bold", False))
            elif op == "new_block":
                doc.blocks.new(s["name"])
            elif op == "add":
                ids[s["as"]] = getattr(layout_of(s["layout"]), s["m"])(
                    *[tuple(a) if isinstance(a, list) else a for a in s["args"]], dxfattribs=s["dxfattribs"])
            elif op == "add_attrib":
                ids[s["as"]] = ids[s["insert"]].add_attrib(s["tag"], s["text"], dxfattribs=s["dxfattribs"])
            elif op == "header":
                doc.header[s["var"]] = s["value"]
            elif op == "vp_add":
                ids[s["as"]] = doc.layout(s["layout"]).add_viewport(
                    center=tuple(s["center"]), size=tuple(s["size"]),
                    view_center_point=tuple(s["view_center_point"]), view_height=s["view_height"],
                    status=s["status"])
            elif op == "vp_frozen":
                ids[s["vp"]].frozen_layers = list(s["names"])
            elif op == "ovr_commit":
                o = doc.layers.get(s["layer"]).get_vp_overrides()
                h = ids[s["vp"]].dxf.handle
                if "color" in s:
                    o.set_color(h, s["color"])
                if "rgb" in s:
                    o.set_rgb(h, tuple(s["rgb"]))
                if "transparency" in s:
                    o.set_transparency(h, s["transparency"])
                if "linetype" in s:
                    o.set_linetype(h, s["linetype"])
                if "lineweight" in s:
                    o.set_lineweight(h, s["lineweight"])
                o.commit()
            elif op == "add_hatch":
                ids[s["as"]] = layout_of(s["layout"]).add_hatch(
                    color=s.get("color", 7), dxfattribs=s.get("dxfattribs") or {})
            elif op == "set_pattern_fill":
                d = s.get("definition")
                if d is not None:
                    d = [(a, tuple(b), tuple(o), list(dl)) for a, b, o, dl in d]
                ids[s["ref"]].set_pattern_fill(
                    s["name"], color=s.get("color", 7), angle=s.get("angle", 0.0), scale=s.get("scale", 1.0),
                    double=s.get("double", 0), style=s.get("style", 1), pattern_type=s.get("pattern_type", 1),
                    definition=d)
            elif op == "set_gradient":
                kw = {}
                if "name" in s:
                    kw["gradient_type"] = None
                h = ids[s["ref"]]
                gkw = dict(
                    color1=tuple(s.get("color1", (0, 0, 0))), color2=tuple(s.get("color2", (255, 255, 255))),
                    rotation=s.get("rotation", 0.0), centered=s.get("centered", 0.0),
                    one_color=s.get("one_color", 0), tint=s.get("tint", 0.0))
                if "name" in s:
                    gkw["name"] = s["name"]
                h.set_gradient(**gkw)
            elif op == "set_solid_fill":
                ids[s["ref"]].set_solid_fill(
                    color=s.get("color", 7), style=s.get("style", 1),
                    rgb=tuple(s["rgb"]) if s.get("rgb") else None)
            elif op == "ctb_new":
                t = acadctb.new_ctb()
                for aci, c in s["styles"]:
                    t.new_style(aci).color = tuple(c)
                ctbs[s["as"]] = t
            elif op == "ctx_new":
                d = None if s.get("nodoc") else doc
                ctxs[s["as"]] = P.RenderContext(
                    d, ctb=ctb_arg(s.get("ctb")), export_mode=s.get("export_mode", False))
            elif op == "set_layout":
                layout = doc.modelspace() if s["layout"] == "Model" else doc.layout(s["layout"])
                ctxs[s["ctx"]].set_current_layout(layout, ctb=ctb_arg(s.get("ctb")))
            elif op == "from_viewport":
                ctxs[s["as"]] = ctxs[s["ctx"]].from_viewport(ids[s["vp"]])
            elif op == "push_state":
                c = ctxs[s["ctx"]]
                c.push_state(c.resolve_all(ids[s["ref"]]))
            elif op == "pop_state":
                ctxs[s["ctx"]].pop_state()
            elif op == "set_colors":
                ctxs[s["ctx"]].current_layout_properties.set_colors(s["bg"], s.get("fg"))
            elif op == "is_valid_color":
                value = P.is_valid_color(s["value"])
            elif op == "override_off":
                names = list(s["names"])
                ctxs[s["ctx"]].set_layer_properties_override(
                    lambda layers, names=names: P.set_layers_state(layers, names, False))
            elif op == "rc":
                c = ctxs[s["ctx"]]
                m = s["m"]
                if m == "resolve_units":
                    value = int(c.resolve_units())
                elif m == "resolve_aci_color":
                    value = c.resolve_aci_color(s["aci"], s["layer"])
                else:
                    e = ids[s["ref"]]
                    lay = s.get("layer")
                    if m == "resolve_all":
                        value = dump_props(c.resolve_all(e))
                    elif m in ("resolve_visible", "resolve_color", "resolve_pen", "resolve_lineweight"):
                        value = getattr(c, m)(e, resolved_layer=lay)
                    elif m == "resolve_linetype":
                        n, pat = c.resolve_linetype(e, resolved_layer=lay)
                        value = [n, list(pat)]
                    elif m == "resolve_font":
                        value = dump_font(c.resolve_font(e))
                    elif m == "resolve_filling":
                        value = dump_filling(c.resolve_filling(e))
                    else:
                        value = getattr(c, m)(e)
            elif op == "layers_dump":
                value = {k: dump_layer(v) for k, v in ctxs[s["ctx"]].layers.items()}
            elif op == "ctx_attr":
                c = ctxs[s["ctx"]]
                n = s["name"]
                lp = c.current_layout_properties
                if n == "line_pattern":
                    value = {k: list(v) for k, v in c.line_pattern.items()}
                elif n == "fonts":
                    value = {k: dump_font(v) for k, v in c.fonts.items()}
                elif n == "layout":
                    value = [lp.name, int(lp.units), lp.background_color, lp.default_color,
                             lp.has_dark_background]
                elif n in ("units", "measurement"):
                    value = int(getattr(c, n))
                else:
                    value = getattr(c, n)
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": k, "version": VERSION, "setup": ["linetypes"], "steps": steps} for k, steps in CASES.items()]


def test_810_drawing_context(tmp_path):
    assert Hatch  # imported for the upstream class reference
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-drawing", bin="context_runner")
