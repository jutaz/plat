# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_117 (Layer description / transparency / malformed),
test_120 (Textstyle extended font data, `get_textstyle`, malformed) and
test_121 (complex LTYPE, `compile_line_pattern`, `simplified_line_pattern`).

Each case is an op-script replayed on `ezdxf.new(version)` (oracle) and on the
Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Not ported: `Textstyle.make_font` (font file lookup depends on the host).
"""

from __future__ import annotations

import ezdxf
from ezdxf.fonts import fonts
from ezdxf.entities.layer import Layer
from ezdxf.entities.ltype import Linetype, compile_line_pattern
from ezdxf.entities.textstyle import Textstyle, get_textstyle
from ezdxf.entities import DXFEntity

from ._bridge import assert_parity
from ._pyval import typed
from ._tags import freeze_tags

PKG = "dxf-doc"
BIN = "table_entries_runner"


def st(op, **kw):
    return {"op": op, **kw}


def layer(ref="L"):
    return st("layer_new", name="LY", **{"as": ref})


def style(ref="S", name="STY"):
    return st("style_new", name=name, **{"as": ref})


def xd(ref, appid, *tags):
    return st("set_xdata", ref=ref, appid=appid, tags=[["tag", c, v] for c, v in tags])


MALFORMED_LAYER = """0
LAYER
2
LY_EZDXF
5
FEFE
100
AcDbLayerTableRecord
70
0
62
7
6
CONTINUOUS
100
AcDbSymbolTableRecord
"""

MALFORMED_STYLE = """0
STYLE
5
FEFE
100
AcDbTextStyleTableRecord
2
STY_EZDXF
70
0
40
0.0
41
1.5
50
30.0
71
0
42
0.0
3
txt
4

100
AcDbSymbolTableRecord
"""

GAS = 'A,.5,-.2,["GAS",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.25'
SHAPE = "A,.25,-.1,[BOX,ltypeshp.shx,x=-.1,s=.1],-.1,1"
SHAPE_IDX = "A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1,r=90],-.1"

CASES = {
    "layer_default_description": [layer(), st("get_description", ref="L"), st("has_appid", name="AcAecLayerStandard")],
    "layer_description_other_xdata": [layer(), xd("L", "mozman", (1000, "test")), st("get_description", ref="L")],
    "layer_description_unusual": [
        layer(), xd("L", "AcAecLayerStandard", (1000, "test")), st("get_description", ref="L"),
        st("set_xdata", ref="L", appid="AcAecLayerStandard", tags=[]), st("get_description", ref="L"),
    ],
    "layer_set_description": [
        layer(), st("set_description", ref="L", value="my Layer"), st("get_description", ref="L"),
        st("has_xdata_key", ref="L", appid="AcAecLayerStandard"), st("get_xdata", ref="L", appid="AcAecLayerStandard"),
        st("has_appid", name="AcAecLayerStandard"),
    ],
    "layer_replace_description": [
        layer(), st("set_description", ref="L", value="my Layer"), st("set_description", ref="L", value="new Description"),
        st("get_description", ref="L"), st("get_xdata", ref="L", appid="AcAecLayerStandard"),
    ],
    "layer_default_transparency": [layer(), st("get_transparency", ref="L")],
    "layer_fully_transparent": [layer(), xd("L", "AcCmTransparency", (1071, 0x02000000)), st("get_transparency", ref="L")],
    "layer_half_transparent": [layer(), xd("L", "AcCmTransparency", (1071, 0x0200007F)), st("get_transparency", ref="L")],
    "layer_opaque": [layer(), xd("L", "AcCmTransparency", (1071, 0x020000FF)), st("get_transparency", ref="L")],
    "layer_invalid_transparency": [layer(), xd("L", "AcCmTransparency", (1071, 0)), st("get_transparency", ref="L")],
    "layer_transparency_byblock": [layer(), xd("L", "AcCmTransparency", (1071, 0x01000000)), st("get_transparency", ref="L")],
    "layer_empty_transparency_xdata": [layer(), st("set_xdata", ref="L", appid="AcCmTransparency", tags=[]), st("get_transparency", ref="L")],
    "layer_set_transparency": [
        layer(), st("set_transparency", ref="L", value=0.11), st("get_transparency", ref="L"),
        st("get_xdata", ref="L", appid="AcCmTransparency"), st("has_appid", name="AcCmTransparency"),
    ],
    "layer_replace_transparency": [
        layer(), st("set_transparency", ref="L", value=0.11), st("set_transparency", ref="L", value=0.77),
        st("get_transparency", ref="L"), st("get_xdata", ref="L", appid="AcCmTransparency"),
    ],
    "layer_transparency_bounds": [
        layer(), st("set_transparency", ref="L", value=0.0), st("get_transparency", ref="L"),
        st("set_transparency", ref="L", value=1.0), st("get_transparency", ref="L"),
        st("set_transparency", ref="L", value=1.5), st("set_transparency", ref="L", value=-0.1),
    ],
    "layer_malformed": [st("load_text", kind="LAYER", text=MALFORMED_LAYER)],
    "style_no_extended_font": [style(), st("has_ext_font", ref="S"), st("get_ext_font", ref="S")],
    "style_extended_font": [
        style(), xd("S", "ACAD", (1000, "Open Sans"), (1071, 50331682)),
        st("has_ext_font", ref="S"), st("get_ext_font", ref="S"),
    ],
    "style_discard_extended_font": [
        style(), xd("S", "ACAD", (1000, "Open Sans"), (1071, 50331682)),
        st("discard_ext_font", ref="S"), st("has_ext_font", ref="S"), st("discard_ext_font", ref="S"),
    ],
    "style_set_extended_font": [
        style(), st("set_ext_font", ref="S", family="Arial", italic=True, bold=True), st("get_ext_font", ref="S"),
        st("get_xdata", ref="S", appid="ACAD"),
    ],
    "style_set_extended_font_variants": [
        style(), st("set_ext_font", ref="S", family="A"), st("get_xdata", ref="S", appid="ACAD"),
        st("set_ext_font", ref="S", family="B", italic=True), st("get_ext_font", ref="S"),
        st("set_ext_font", ref="S", family="C", bold=True), st("get_ext_font", ref="S"),
    ],
    "style_short_extended_font": [style(), xd("S", "ACAD", (1000, "x")), st("get_ext_font", ref="S")],
    "style_malformed": [st("load_text", kind="STYLE", text=MALFORMED_STYLE)],
    "textstyle_detached": [st("get_textstyle")],
    "textstyle_unknown": [st("get_textstyle", style="Unknown")],
    "textstyle_defined": [
        style(name="MyStyle"), st("style_set_attr", ref="S", key="width", value=2),
        st("style_set_attr", ref="S", key="oblique", value=75), st("get_textstyle", style="MyStyle"),
        st("get_textstyle", style="mystyle"),
    ],
    "ltype_simple_pattern": [
        st("ltype_add", name="TEST", pattern=[0.2, 0.1, -0.1], **{"as": "T"}), st("ltype_pattern", ref="T"),
        st("ltype_is_complex", ref="T"), st("ltype_style_handle", ref="T"),
    ],
    "ltype_complex_detached": [
        st("ltype_detached", pattern=GAS, length=3.0), st("ltype_detached", pattern=SHAPE), st("ltype_detached", pattern=SHAPE_IDX, length=1),
    ],
    "ltype_complex_in_doc": [
        st("ltype_add", name="GASLEITUNG", pattern=GAS, length=3.0, **{"as": "G"}),
        st("ltype_pattern", ref="G"), st("ltype_is_complex", ref="G"), st("ltype_style_handle", ref="G"),
        st("ltype_simplified", ref="G"),
    ],
    "ltype_complex_shape_in_doc": [
        st("ltype_add", name="BOXED", pattern=SHAPE_IDX, length=1.0, **{"as": "B"}), st("ltype_pattern", ref="B"),
        st("ltype_add", name="BOXED2", pattern=SHAPE, **{"as": "B2"}),
    ],
    "ltype_complex_existing_style": [
        style(name="STANDARD"),
        st("ltype_add", name="G2", pattern=GAS, length=3.0, **{"as": "G"}), st("ltype_pattern", ref="G"),
    ],
    "ltype_complex_errors": [
        st("ltype_detached", pattern='A,.5,["GAS,STANDARD]'),
        st("ltype_detached", pattern="A,.5,[[BOX,x]"),
        st("ltype_detached", pattern="A,.5,[BOX,ltypeshp.shx]"),
        st("ltype_detached", pattern="A,.5,[BOX,ltypeshp.shx,x=1]"),
        st("ltype_detached", pattern='A,.5,["T",STANDARD,s=x],1'),
        st("ltype_detached", pattern='A,.5,["T",STANDARD,s],1'),
        st("ltype_detached", pattern="A,.5,x=2],1"),
        st("ltype_detached", pattern="A,.5,-.25"),
        st("ltype_detached", pattern=""),
    ],
    "ltype_complex_unusual_keys": [
        st("ltype_detached", pattern='A,.5,["T",STANDARD,Z=2,S=1,s=3],1'),
        st("ltype_detached", pattern='A,["T"],1'),
        st("ltype_detached", pattern='A,.5,["T",FONT],1', length=2),
    ],
    "compile_pattern": [
        st("compile_pattern", total=0, elements=[0.0]),
        st("compile_pattern", total=2.0, elements=[1.25, -0.25, 0.25, -0.25]),
        st("compile_pattern", total=3.5, elements=[2.5, -0.25, 0.5, -0.25]),
        st("compile_pattern", total=1.4, elements=[1.0, -0.2, 0.0, -0.2]),
        st("compile_pattern", total=0.2, elements=[0.0, -0.2]),
        st("compile_pattern", total=2.6, elements=[2.0, -0.2, 0.0, -0.2, 0.0, -0.2]),
        st("compile_pattern", total=None, elements=[-0.5, 1.0, -0.5]),
        st("compile_pattern", total=None, elements=[-0.5, 1.0]),
        st("compile_pattern", total=None, elements=[1.0]),
        st("compile_pattern", total=5.0, elements=[-1.0, 1.0, -1.0]),
        st("compile_pattern", total=5.0, elements=[]),
    ],
    "simplified_line_pattern": [
        st("ltype_add", name="DASHDOT", pattern=[1.4, 0.5, 0.5, -0.1, -0.1, 0.0, 0.0, -0.1, -0.1], **{"as": "D"}),
        st("ltype_simplified", ref="D"),
        st("ltype_add", name="CONT", pattern=[0.0], **{"as": "C"}), st("ltype_simplified", ref="C"),
        st("ltype_add", name="ONE", pattern=[1.0, 1.0], **{"as": "O"}), st("ltype_simplified", ref="O"),
        st("ltype_add", name="GAPFIRST", pattern=[2.0, -0.5, 1.0, -0.5], **{"as": "G"}), st("ltype_simplified", ref="G"),
    ],
}


def oracle_step(doc, names, s):
    op = s["op"]
    if op == "layer_new":
        names[s["as"]] = doc.layers.new(s["name"])
        return None
    if op == "style_new":
        names[s["as"]] = doc.styles.new(s["name"])
        return None
    if op == "set_xdata":
        names[s["ref"]].set_xdata(s["appid"], [(t[1], t[2]) for t in s["tags"]])
        return None
    if op == "get_xdata":
        return freeze_tags(names[s["ref"]].get_xdata(s["appid"]))
    if op == "has_xdata_key":
        return s["appid"] in names[s["ref"]].xdata.data
    if op == "has_appid":
        return s["name"] in doc.appids
    if op == "get_description":
        return typed(names[s["ref"]].description)
    if op == "set_description":
        names[s["ref"]].description = s["value"]
        return None
    if op == "get_transparency":
        return typed(float(names[s["ref"]].transparency))
    if op == "set_transparency":
        names[s["ref"]].transparency = s["value"]
        return None
    if op == "has_ext_font":
        return names[s["ref"]].has_extended_font_data
    if op == "get_ext_font":
        return list(names[s["ref"]].get_extended_font_data())
    if op == "set_ext_font":
        names[s["ref"]].set_extended_font_data(s["family"], italic=s.get("italic", False), bold=s.get("bold", False))
        return None
    if op == "discard_ext_font":
        names[s["ref"]].discard_extended_font_data()
        return None
    if op == "style_set_attr":
        names[s["ref"]].dxf.set(s["key"], s["value"])
        return None
    if op == "get_textstyle":
        if "style" in s:
            ent = doc.modelspace().add_text("T", dxfattribs={"style": s["style"]})
            style = get_textstyle(ent)
        else:
            style = get_textstyle(DXFEntity())
        return [typed(getattr(style.dxf, k)) for k in ("name", "width", "oblique", "height")]
    if op == "fm_scan":
        fonts.font_manager.scan_all(s["folders"])
        return None
    if op == "make_font":
        f = names[s["ref"]].make_font(s.get("cap"), s.get("width"))
        return [type(f).__name__, f.name]
    if op == "load_text":
        cls = Layer if s["kind"] == "LAYER" else Textstyle
        e = cls.from_text(s["text"])
        keys = ("name", "color", "linetype") if s["kind"] == "LAYER" else ("name", "width", "oblique")
        return [typed(e.dxf.handle)] + [typed(getattr(e.dxf, k)) for k in keys]
    if op == "ltype_add":
        pattern = s["pattern"]
        names[s["as"]] = doc.linetypes.add(s["name"], pattern, length=s.get("length", 0.0))
        return None
    if op == "ltype_pattern":
        return freeze_tags(names[s["ref"]].pattern_tags.tags)
    if op == "ltype_detached":
        lt = Linetype.new("FFFF", dxfattribs={"name": "X"})
        lt.setup_pattern(s["pattern"], s.get("length", 0))
        return freeze_tags(lt.pattern_tags.tags)
    if op == "ltype_is_complex":
        return names[s["ref"]].pattern_tags.is_complex_type()
    if op == "ltype_style_handle":
        return names[s["ref"]].pattern_tags.get_style_handle()
    if op == "ltype_simplified":
        return [typed(float(v)) for v in names[s["ref"]].simplified_line_pattern()]
    if op == "compile_pattern":
        return [typed(float(v)) for v in compile_line_pattern(s["total"], s["elements"])]
    raise AssertionError(op)


def expected(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": oracle_step(doc, names, s)})
        except Exception as e:  # noqa: BLE001 - the bridge compares type names
            out.append({"error": type(e).__name__})
    return {"ok": out}


def cases_for(versions):
    return [
        {"id": f"{name}/{v}", "version": v, "steps": steps}
        for name, steps in CASES.items()
        for v in versions
    ]


def test_table_entries_more(tmp_path):
    assert_parity(cases_for(["AC1027", "AC1015"]), expected, tmp_path, PKG, BIN)


def make_font_cases(scan_dirs):
    def scan(key):
        return [st("fm_scan", folders=[str(scan_dirs[key])])] if key else []

    def mk(**kw):
        return st("make_font", ref="S", **kw)

    sets = {
        "plain": [],
        "ext_family": [st("set_ext_font", ref="S", family="Open Sans", italic=True)],
        "ext_bold": [st("set_ext_font", ref="S", family="DejaVu Sans", bold=True)],
        "ext_both": [st("set_ext_font", ref="S", family="Liberation Sans", italic=True, bold=True)],
        "ext_unknown": [st("set_ext_font", ref="S", family="No Such Family")],
        "ext_empty": [st("set_ext_font", ref="S", family="")],
        "ext_generic": [st("set_ext_font", ref="S", family="monospace")],
        "font_attr": [st("style_set_attr", ref="S", key="font", value="OpenSans-Light.ttf")],
        "font_missing": [st("style_set_attr", ref="S", key="font", value="gone.ttf")],
        "font_empty": [st("style_set_attr", ref="S", key="font", value="")],
        "font_shx": [st("style_set_attr", ref="S", key="font", value="txt.shx")],
        "font_lff": [st("style_set_attr", ref="S", key="font", value="standard.lff")],
        "font_noext": [st("style_set_attr", ref="S", key="font", value="txt")],
        "font_bad": [st("style_set_attr", ref="S", key="font", value="bad.ttf")],
        "bigfont": [st("style_set_attr", ref="S", key="font", value="OpenSans-Light.ttf"),
                    st("style_set_attr", ref="S", key="bigfont", value="txt.shx")],
        "auto_height": [st("style_set_attr", ref="S", key="height", value=0.0)],
        "fixed_height": [st("style_set_attr", ref="S", key="height", value=3.5),
                         st("style_set_attr", ref="S", key="width", value=0.5)],
    }
    cases = []
    for scan_key in (None, "full", "single", "no_default", "shapes"):
        for name, setup in sets.items():
            for cap, width in ((None, None), (0.0, 0.0), (2.5, 1.5)):
                steps = [style()] + scan(scan_key) + setup + [mk(cap=cap, width=width)]
                cases.append({"id": f"mkfont/{scan_key}/{name}/{cap}/{width}", "version": "AC1027", "steps": steps})
    return cases


def test_textstyle_make_font(tmp_path):
    from ezdxf.fonts.font_manager import FontManager

    from .test_fonts_scan_parity import scenarios

    cases = make_font_cases(scenarios(tmp_path))

    def expected_font(case):
        old = fonts.font_manager
        fonts.font_manager = FontManager()
        fonts._CachedFont._glyph_caches.clear()
        try:
            return expected(case)
        finally:
            fonts.font_manager = old
            fonts._CachedFont._glyph_caches.clear()

    assert_parity(cases, expected_font, tmp_path, PKG, BIN)
