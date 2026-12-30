# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MULTILEADER RenderEngine virtual_entities vs Rust.

Python is the oracle. Both sides load the same DXF text and compare the
rendered virtual entities (type, all attributes, order) and the arrow
blocks created/referenced by INSERT entities.
"""

from __future__ import annotations

import io
import math
import random
from unittest import mock

import pytest

import ezdxf
from ezdxf.entities import MPolygon
from ezdxf.fonts import fonts
from ezdxf.math import Vec2, Vec3
from ezdxf.render import mleader as mleader_render
from ezdxf.render.mleader import (
    BlockAlignment,
    ConnectionSide,
    HorizontalConnection,
    LeaderType,
    MultiLeaderBlockBuilder,
    MultiLeaderMTextBuilder,
    TextAlignment,
    VerticalConnection,
)

from ._bridge import REPO_ROOT, assert_parity

FONT = REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "data" / "DejaVuSans.ttf"

PKG = "dxf-mleader"
BIN = "mleader_render_runner"

RAND = random.Random(0x5EED_714)


def conv(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, Vec2):
        return [v.x, v.y, 0.0]
    if hasattr(v, "tolist"):
        return v.tolist()
    return v


def dump_attribs(e):
    out = {}
    for k, v in e.dxf.all_existing_dxf_attribs().items():
        if k in ("handle", "owner", "source_of_copy"):
            continue
        out[k] = conv(v)
    return out


def dump_entity(e):
    out = {"type": e.dxftype(), "attribs": dump_attribs(e)}
    if e.dxftype() == "MTEXT":
        out["text"] = e.text
    if e.dxftype() == "SPLINE":
        out["control_points"] = [conv(v) for v in e.control_points]
        out["knots"] = list(e.knots)
        out["weights"] = list(e.weights) if len(e.weights) else []
        out["fit_points"] = [conv(v) for v in e.fit_points]
        try:
            out["start_tangent"] = conv(e.dxf.start_tangent)
        except Exception:
            out["start_tangent"] = None
        try:
            out["end_tangent"] = conv(e.dxf.end_tangent)
        except Exception:
            out["end_tangent"] = None
    if e.dxftype() == "LWPOLYLINE":
        with e.points("xyseb") as pts:
            out["points"] = [list(p) for p in pts]
    if e.dxftype() == "INSERT":
        out["attrib_entities"] = [dump_entity(a) for a in e.attribs]
        seqend = e.seqend
        if seqend is not None:
            out["seqend"] = {"attribs": dump_attribs(seqend)}
    return out


def dump_arrow_blocks(doc, entities):
    blocks = {}
    for e in entities:
        if e.dxftype() != "INSERT":
            continue
        name = e.dxf.name
        if name in blocks:
            continue
        if name not in doc.blocks:
            blocks[name] = None
            continue
        blk = doc.blocks.get(name)
        ents = [dump_entity(x) for x in blk]
        blocks[name] = {
            "name": blk.name,
            "base_point": conv(blk.block.dxf.base_point),
            "entities": ents,
        }
    return blocks



def _with_gauss_solver(fn):
    from ezdxf.math import linalg
    from tests.test_rust_backend._legacy_linalg import gauss_matrix_solver

    real = linalg.NumpySolver

    class _Gauss(linalg.NumpySolver):
        def solve_matrix(self, B):
            super().solve_matrix(B)
            return gauss_matrix_solver(self.mat_A.tolist(), [list(map(float, r)) for r in B])

        def solve_vector(self, B):
            B = list(B)
            super().solve_vector(B)
            return [r[0] for r in gauss_matrix_solver(self.mat_A.tolist(), [[float(v)] for v in B]).rows()]

    linalg.NumpySolver = _Gauss
    try:
        return fn()
    finally:
        linalg.NumpySolver = real


def run_python(case):
    try:
        return _run_python_ttf(case)
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}


def _run_python_ttf(case):
    from fontTools.ttLib import TTFont

    real_make_font = fonts.make_font

    def make_font(name, cap_height, width_factor=1.0):
        if name == fonts.MONOSPACE:
            return fonts.MonospaceFont(cap_height, width_factor)
        return real_make_font("DejaVuSans.ttf", cap_height, width_factor)

    with mock.patch.object(fonts, "find_font_file_name", lambda face: "DejaVuSans.ttf"), mock.patch.object(
        fonts, "make_font", make_font
    ), mock.patch.object(fonts.font_manager, "get_ttf_font", lambda name: TTFont(str(FONT), fontNumber=0)), mock.patch.dict(
        fonts.TrueTypeFont._glyph_caches, clear=True
    ):
        doc = ezdxf.read(io.StringIO(case["dxf"]))
        entity = doc.entitydb.get(case["handle"])
        if entity is None:
            return {"error": "DXFStructureError"}
        result = _with_gauss_solver(lambda: list(mleader_render.virtual_entities(entity, proxy_graphic=False)))
        return {
            "entities": [dump_entity(e) for e in result],
            "arrow_blocks": dump_arrow_blocks(doc, result),
        }


def wdoc(doc):
    stream = io.StringIO()
    doc.write(stream)
    return stream.getvalue()


def new_doc():
    doc = ezdxf.new("R2010", setup=True)
    # ensure a named linetype exists for some cases
    if "DASHED" not in doc.linetypes:
        try:
            doc.linetypes.add("DASHED", pattern=[0.5, 0.2, -0.1])
        except Exception:
            pass
    return doc


def add_mtext_mleader(doc, **kw):
    msp = doc.modelspace()
    ml = msp.add_multileader_mtext("Standard")
    return ml


def add_block_mleader(doc, block_name="Box", **kw):
    msp = doc.modelspace()
    ml = msp.add_multileader_block("Standard")
    return ml


def ensure_block(doc, name="Box", base=(0, 0, 0)):
    if name in doc.blocks:
        return doc.blocks.get(name)
    blk = doc.blocks.new(name, base_point=base)
    blk.add_line((0, 0), (2, 0))
    blk.add_line((2, 0), (2, 1))
    blk.add_line((2, 1), (0, 1))
    blk.add_line((0, 1), (0, 0))
    return blk


def ensure_block_with_attdef(doc, name="BoxAtt", base=(0, 0, 0)):
    if name in doc.blocks:
        return doc.blocks.get(name)
    blk = doc.blocks.new(name, base_point=base)
    blk.add_line((0, 0), (2, 0))
    blk.add_line((2, 0), (2, 1))
    blk.add_attdef("TAG1", insert=(0.2, 0.2), dxfattribs={"height": 0.2})
    blk.add_attdef("TAG2", insert=(0.2, 0.6), dxfattribs={"height": 0.2})
    return blk


def case_from_mleader(doc, ml, name):
    return {"id": name, "dxf": wdoc(doc), "handle": ml.dxf.handle}


CASES = []


def build_mtext_case(name, *, content="Hello", leader_type=1, dogleg=True, leaders=1, lines_per_leader=1,
                     attachment_side='left', attachment_type=1, arrow_size=0.18, arrow_name="",
                     line_color=None, entity_color=None, line_linetype="BYLAYER",
                     extrusion=(0,0,1), scale=1.0, scale_entity=1.0,
                     bg_fill=False, use_window_bg=False, bg_color=None,
                     columns=False, no_style=False, missing_linetype=False,
                     style_override=None, block_attrs=False, zero_arrow=False,
                     arrow_handle=None, line_index_arrows=None,
                     two_equal=False, no_vertices=False, short_segment=False,
                     long_segment=True, style_text_attachment_direction=None,
                     right_attachment=None, left_attachment=None, top_attachment=None, bottom_attachment=None,
                     default_content_override=None, char_height=0.2, landing_gap=0.2,
                     dogleg_length=1.0, content_none=False, block_name="Box",
                     mleader_style_char_height=None,
                     block_with_attdef=False, attach_left=1, attach_right=1,
                     attach_top=9, attach_bottom=9, block_alignment=BlockAlignment.center_extents,
                     use_insert_point=False, insert_point=(5,5), rotation=0.0):
    doc = new_doc()
    ensure_block(doc, "Box")
    ensure_block_with_attdef(doc, "BoxAtt")
    # custom arrow block
    if "MyArrow" not in doc.blocks:
        b = doc.blocks.new("MyArrow")
        b.add_line((0, 0), (-1, -0.2))
        b.add_line((0, 0), (-1, 0.2))

    if mleader_style_char_height is not None:
        doc.mleader_styles.get("Standard").dxf.char_height = mleader_style_char_height
    msp = doc.modelspace()
    builder = msp.add_multileader_mtext("Standard")
    ml = builder.multileader
    builder.set_content(content, alignment=TextAlignment.left)
    builder.set_overall_scaling(scale_entity)
    builder.context.char_height = char_height * scale_entity
    builder.set_connection_properties(landing_gap=landing_gap, dogleg_length=dogleg_length)
    builder.set_leader_properties(
        color=entity_color if entity_color is not None else 256,
        linetype=line_linetype,
        leader_type=LeaderType(leader_type),
    )
    builder.set_arrow_properties(name=arrow_name, size=0.0 if zero_arrow else arrow_size)

    style = doc.mleader_styles.get("Standard")
    if attachment_side in ("left", "right"):
        left_val = left_attachment if left_attachment is not None else attach_left
        right_val = right_attachment if right_attachment is not None else attach_right
        left_enum = HorizontalConnection(left_val) if left_val in (-1,0,1,2,3,4,5,6,7,8) else HorizontalConnection.middle_of_top_line
        right_enum = HorizontalConnection(right_val) if right_val in (-1,0,1,2,3,4,5,6,7,8) else HorizontalConnection.middle_of_top_line
        builder.set_connection_types(left=left_enum, right=right_enum)
        side = ConnectionSide.left if attachment_side == "left" else ConnectionSide.right
        pt = (0, 0)
        if short_segment:
            pt2 = (-0.1, 0) if side == ConnectionSide.left else (0.1, 0)
        else:
            pt2 = (-2, 0) if side == ConnectionSide.left else (2, 0)
        if two_equal:
            pts = [Vec2(pt), Vec2(pt)]
        elif no_vertices:
            pts = []
        else:
            pts = [Vec2(pt), Vec2(pt2)]
        nleaders = max(leaders, 0)
        for leader_i in range(nleaders):
            for li in range(lines_per_leader):
                off = leader_i * 2.0 + li * 0.5
                ppts = [Vec2(p.x, p.y + off) for p in pts] if pts else []
                builder.add_leader_line(side, ppts)
    else:
        top_val = top_attachment if top_attachment is not None else attach_top
        bot_val = bottom_attachment if bottom_attachment is not None else attach_bottom
        # builder validates enum; use valid enum then override raw values
        top_enum = VerticalConnection(top_val) if top_val in (0,9,10) else VerticalConnection.center
        bot_enum = VerticalConnection(bot_val) if bot_val in (0,9,10) else VerticalConnection.center
        builder.set_connection_types(top=top_enum, bottom=bot_enum)
        side = ConnectionSide.top if attachment_side == 'top' else ConnectionSide.bottom
        pt = (0, 0)
        if short_segment:
            pt2 = (0, 0.1) if side == ConnectionSide.top else (0, -0.1)
        else:
            pt2 = (0, 2) if side == ConnectionSide.top else (0, -2)
        if two_equal:
            pts = [Vec2(pt), Vec2(pt)]
        elif no_vertices:
            pts = []
        else:
            pts = [Vec2(pt), Vec2(pt2)]
        nleaders = max(leaders, 0)
        for leader_i in range(nleaders):
            for li in range(lines_per_leader):
                off = leader_i * 2.0 + li * 0.5
                ppts = [Vec2(p.x + off, p.y) for p in pts] if pts else []
                builder.add_leader_line(side, ppts)

    if not dogleg:
        style.dxf.has_dogleg = 0
        ml.dxf.has_dogleg = 0

    builder.build(insert=Vec2(insert_point), rotation=rotation)
    # force raw attachment type values when requested (builder validates enums)
    if attachment_side in ("top","bottom"):
        top_val = top_attachment if top_attachment is not None else attach_top
        bot_val = bottom_attachment if bottom_attachment is not None else attach_bottom
        ml.dxf.text_top_attachment_type = top_val
        ml.dxf.text_bottom_attachment_type = bot_val
        ctx2 = ml.context
        ctx2.top_attachment = top_val
        ctx2.bottom_attachment = bot_val
    if attachment_side in ("left","right"):
        left_val = left_attachment if left_attachment is not None else attach_left
        right_val = right_attachment if right_attachment is not None else attach_right
        ml.dxf.text_left_attachment_type = left_val
        ml.dxf.text_right_attachment_type = right_val
        ctx2 = ml.context
        ctx2.left_attachment = left_val
        ctx2.right_attachment = right_val

    ctx = ml.context
    if content_none:
        ctx.mtext = None
    if default_content_override is not None and ctx.mtext is not None:
        ctx.mtext.default_content = default_content_override
    if extrusion != (0, 0, 1) and ctx.mtext is not None:
        ctx.mtext.extrusion = Vec3(extrusion)
    if line_color is not None and ctx.leaders:
        for leader in ctx.leaders:
            for line in leader.lines:
                line.color = line_color
    if bg_fill and ctx.mtext is not None:
        ctx.mtext.has_bg_fill = True
        if bg_color is not None:
            ctx.mtext.bg_color = bg_color
        ctx.mtext.bg_scale_factor = 1.5
        ctx.mtext.bg_transparency = 0
        ctx.mtext.use_window_bg_color = use_window_bg
    if columns and ctx.mtext is not None:
        ctx.mtext.column_type = 1
        ctx.mtext.column_width = 20.0
        ctx.mtext.column_gutter_width = 5.0
        ctx.mtext.column_heights = []
        ctx.mtext.column_sizes = [10.0, 10.0]
        ctx.mtext.use_auto_height = False
    if no_style:
        ml.dxf.style_handle = "DEAD"
    if missing_linetype:
        ml.dxf.leader_linetype_handle = "DEAD"
    if arrow_handle is not None:
        ml.dxf.arrow_head_handle = arrow_handle
        ml.arrow_heads = []
    if line_index_arrows is not None:
        from ezdxf.entities.mleader import ArrowHeadData
        ml.arrow_heads = [ArrowHeadData(index=i, handle=h) for i, h in line_index_arrows.items()]
    if style_override:
        for k, v in style_override.items():
            setattr(style.dxf, k, v)
    if scale == 0:
        ctx.scale = 0.0
        ml.dxf.scale = 0.0
    elif scale < 0:
        ctx.scale = scale
        ml.dxf.scale = scale
    elif scale != 1.0:
        ctx.scale = scale
        ml.dxf.scale = scale
    if not dogleg:
        style.dxf.has_dogleg = 0
        ml.dxf.has_dogleg = 0
    return case_from_mleader(doc, ml, name)


def build_block_case(name, *, block_name="Box", with_attdef=False, leader_type=1, dogleg=True, leaders=1,
                     attachment_side='left', arrow_size=0.18, arrow_name="", line_color=None,
                     extrusion=(0,0,1), scale=1.0, no_style=False, missing_linetype=False,
                     style_override=None, arrow_handle=None, line_index_arrows=None,
                     no_vertices=False, two_equal=False, short_segment=False,
                     scale_entity=1.0, content_none=False, attach_left=1, attach_right=1,
                     attach_top=9, attach_bottom=9, block_alignment=BlockAlignment.center_extents,
                     char_height=0.2, landing_gap=0.2, dogleg_length=1.0, insert_point=(5,5)):
    doc = new_doc()
    ensure_block(doc, "Box")
    ensure_block_with_attdef(doc, "BoxAtt")
    if "MyArrow" not in doc.blocks:
        b = doc.blocks.new("MyArrow")
        b.add_line((0, 0), (-1, -0.2))
        b.add_line((0, 0), (-1, 0.2))

    msp = doc.modelspace()
    builder = msp.add_multileader_block("Standard")
    ml = builder.multileader
    builder.set_content("BoxAtt" if with_attdef else block_name, alignment=block_alignment)
    if with_attdef:
        builder.set_attribute("TAG1", "VAL1")
        builder.set_attribute("TAG2", "VAL2")
    builder.set_overall_scaling(scale_entity)
    builder.context.char_height = char_height * scale_entity
    builder.set_connection_properties(landing_gap=landing_gap, dogleg_length=dogleg_length)
    builder.set_leader_properties(color=256, linetype="BYLAYER", leader_type=LeaderType(leader_type))
    builder.set_arrow_properties(name=arrow_name, size=arrow_size)

    style = doc.mleader_styles.get("Standard")
    if attachment_side in ("left", "right"):
        builder.set_connection_types(
            left=HorizontalConnection(attach_left),
            right=HorizontalConnection(attach_right),
        )
        side = ConnectionSide.left if attachment_side == "left" else ConnectionSide.right
        pt = (0, 0)
        pt2 = (-0.1, 0) if (side == ConnectionSide.left and short_segment) else ((0.1, 0) if (side == ConnectionSide.right and short_segment) else ((-2, 0) if side == ConnectionSide.left else (2, 0)))
        pts = [] if no_vertices else ([Vec2(pt), Vec2(pt)] if two_equal else [Vec2(pt), Vec2(pt2)])
        for leader_i in range(leaders):
            for li in range(1):
                off = leader_i * 2.0 + li * 0.5
                ppts = [Vec2(p.x, p.y + off) for p in pts] if pts else []
                builder.add_leader_line(side, ppts)
    else:
        builder.set_connection_types(top=VerticalConnection(attach_top), bottom=VerticalConnection(attach_bottom))
        side = ConnectionSide.top if attachment_side == 'top' else ConnectionSide.bottom
        pt = (0, 0)
        pt2 = (0, 0.1) if (side == ConnectionSide.top and short_segment) else ((0, -0.1) if (side == ConnectionSide.bottom and short_segment) else ((0, 2) if side == ConnectionSide.top else (0, -2)))
        pts = [] if no_vertices else ([Vec2(pt), Vec2(pt)] if two_equal else [Vec2(pt), Vec2(pt2)])
        for leader_i in range(leaders):
            off = leader_i * 2.0
            ppts = [Vec2(p.x + off, p.y) for p in pts] if pts else []
            builder.add_leader_line(side, ppts)

    if not dogleg:
        style.dxf.has_dogleg = 0
        ml.dxf.has_dogleg = 0
    builder.build(insert=Vec2(insert_point))
    ctx = ml.context
    if content_none:
        ctx.block = None
    if extrusion != (0, 0, 1) and ctx.block is not None:
        ctx.block.extrusion = Vec3(extrusion)
    if line_color is not None and ctx.leaders:
        for leader in ctx.leaders:
            for line in leader.lines:
                line.color = line_color
    if no_style:
        ml.dxf.style_handle = "DEAD"
    if missing_linetype:
        ml.dxf.leader_linetype_handle = "DEAD"
    if arrow_handle is not None:
        ml.dxf.arrow_head_handle = arrow_handle
        ml.arrow_heads = []
    if line_index_arrows is not None:
        from ezdxf.entities.mleader import ArrowHeadData
        ml.arrow_heads = [ArrowHeadData(index=i, handle=h) for i, h in line_index_arrows.items()]
    if style_override:
        for k, v in style_override.items():
            setattr(style.dxf, k, v)
    if scale == 0:
        ctx.scale = 0.0
        ml.dxf.scale = 0.0
    elif scale < 0:
        ctx.scale = scale
        ml.dxf.scale = scale
    elif scale != 1.0:
        ctx.scale = scale
        ml.dxf.scale = scale
    if not dogleg:
        style.dxf.has_dogleg = 0
        ml.dxf.has_dogleg = 0
    return case_from_mleader(doc, ml, name)


# --- content types ---
CASES.append(build_mtext_case("content_mtext_basic"))
CASES.append(build_block_case("content_block_basic", block_name="Box"))
CASES.append(build_block_case("content_block_none", content_none=True))
CASES.append(build_mtext_case("content_mtext_none", content_none=True))

# --- leader types 0,1,2 with/without dogleg ---
for lt in (0, 1, 2):
    for dog in (True, False):
        CASES.append(build_mtext_case(f"leader_type_{lt}_dogleg_{int(dog)}", leader_type=lt, dogleg=dog))

# --- horizontal/vertical attachment sides ---
for side in ("left", "right", "top", "bottom"):
    CASES.append(build_mtext_case(f"side_{side}_basic", attachment_side=side))

# --- horizontal attachment types 0-8 left and right ---
for atype in range(0, 9):
    CASES.append(build_mtext_case(f"attach_left_{atype}", attachment_side="left", attach_left=atype, attach_right=atype))
    CASES.append(build_mtext_case(f"attach_right_{atype}", attachment_side="right", attach_left=atype, attach_right=atype))

# --- vertical attachment types 9,10 top and bottom ---
for atype in (9, 10):
    CASES.append(build_mtext_case(f"attach_top_{atype}", attachment_side="top", attach_top=atype, attach_bottom=atype))
    CASES.append(build_mtext_case(f"attach_bottom_{atype}", attachment_side="bottom", attach_top=atype, attach_bottom=atype))

# attachment type 11 on top/bottom (raw value)
for atype in (11,):
    CASES.append(build_mtext_case(f"attach_top_{atype}", attachment_side="top", attach_top=atype, attach_bottom=atype))
    CASES.append(build_mtext_case(f"attach_bottom_{atype}", attachment_side="bottom", attach_top=atype, attach_bottom=atype))

# --- leaders count / lines / vertices ---
CASES.append(build_mtext_case("leaders_0", leaders=0))
CASES.append(build_mtext_case("leaders_1", leaders=1))
CASES.append(build_mtext_case("leaders_2", leaders=2))
CASES.append(build_mtext_case("leaders_1_two_lines", leaders=1, lines_per_leader=2))
CASES.append(build_mtext_case("leaders_2_two_lines", leaders=2, lines_per_leader=2))
CASES.append(build_mtext_case("no_vertices", no_vertices=True))
CASES.append(build_mtext_case("two_equal_vertices", two_equal=True))

# --- arrow size / segment length ---
CASES.append(build_mtext_case("arrow_size_0", zero_arrow=True, arrow_size=0.0))
CASES.append(build_mtext_case("arrow_short_segment", short_segment=True, arrow_size=0.5))
CASES.append(build_mtext_case("arrow_long_segment", short_segment=False, arrow_size=0.1))

# --- arrow kinds ---
CASES.append(build_mtext_case("arrow_predefined_dot", arrow_name="Dot"))
CASES.append(build_mtext_case("arrow_predefined_closed_blank", arrow_name="ClosedBlank"))
CASES.append(build_mtext_case("arrow_user_block", arrow_name="MyArrow"))
# missing handle -> falls back to closed filled (warning)
CASES.append(build_mtext_case("arrow_missing_handle", arrow_handle="DEADBEEF"))
# per-line index arrows
# need handles for block records
# We'll set after build by using known handle names; easier to use arrow_name then override line index mapping


# per-line index arrows
_doc = new_doc(); ensure_block(_doc, "Box"); ensure_block(_doc, "BoxAtt")
if "MyArrow" not in _doc.blocks:
    b = _doc.blocks.new("MyArrow"); b.add_line((0,0),(-1,-0.2)); b.add_line((0,0),(-1,0.2))
_b = _doc.modelspace().add_multileader_mtext("Standard")
_ml = _b.multileader
_b.set_content("idx arrows")
_b.set_leader_properties(leader_type=LeaderType.straight_lines)
_b.set_arrow_properties(name="", size=0.18)
_b.set_connection_types(left=HorizontalConnection.middle_of_top_line)
_b.add_leader_line(ConnectionSide.left, [Vec2(0,0), Vec2(-2,0)])
_b.add_leader_line(ConnectionSide.left, [Vec2(0,1), Vec2(-2,1)])
_b.build(insert=Vec2(5,5))
# map line indices to different arrows
from ezdxf.entities.mleader import ArrowHeadData
my_handle = _doc.blocks.get("MyArrow").block_record.dxf.handle
# also use a predefined block handle
from ezdxf.render.arrows import ARROWS
dot_name = ARROWS.create_block(_doc.blocks, ARROWS.dot)
dot_handle = _doc.blocks.get(dot_name).block_record.dxf.handle
_ml.arrow_heads = [ArrowHeadData(index=0, handle=dot_handle), ArrowHeadData(index=1, handle=my_handle)]
CASES.append(case_from_mleader(_doc, _ml, "arrow_per_line_index"))

# missing handle for a specific line index falls back
_doc2 = new_doc(); ensure_block(_doc2, "Box")
_b2 = _doc2.modelspace().add_multileader_mtext("Standard")
_ml2 = _b2.multileader
_b2.set_content("bad idx")
_b2.set_leader_properties(leader_type=LeaderType.straight_lines)
_b2.set_arrow_properties(name="", size=0.18)
_b2.set_connection_types(left=HorizontalConnection.middle_of_top_line)
_b2.add_leader_line(ConnectionSide.left, [Vec2(0,0), Vec2(-2,0)])
_b2.build(insert=Vec2(5,5))
_ml2.arrow_heads = [ArrowHeadData(index=0, handle="DEAD00")]
CASES.append(case_from_mleader(_doc2, _ml2, "arrow_line_index_missing_handle"))

# --- colors ---
# entity line color BYLAYER/BYBLOCK/ACI/RGB
from ezdxf.colors import encode_raw_color
for label, color in [("bylayer", 256), ("byblock", 0), ("aci_3", 3), ("rgb", (10, 20, 30))]:
    CASES.append(build_mtext_case(f"entity_color_{label}", entity_color=color))

# line color (per line) BYLAYER/BYBLOCK/ACI/RGB
for label, raw in [("bylayer", -1073741824), ("byblock", 0), ("aci_1", 1), ("rgb", encode_raw_color((255,0,0)))]:
    CASES.append(build_mtext_case(f"line_color_{label}", line_color=raw))

# --- overridden style value vs MLEADERSTYLE value ---
# override: set mleader dxf leader_lineweight different from style
CASES.append(build_mtext_case("style_override_mleader_wins", style_override={"leader_lineweight": 13}))
# style value used when mleader doesn't have override - but IGNORE_OVERRIDE_FLAGS is True so mleader wins anyway
# still make a case where style has a specific value
_doc3 = new_doc(); ensure_block(_doc3, "Box")
_style3 = _doc3.mleader_styles.get("Standard")
_style3.dxf.landing_gap_size = 0.77
_b3 = _doc3.modelspace().add_multileader_mtext("Standard")
_ml3 = _b3.multileader
_b3.set_content("style gap")
_b3.set_leader_properties(leader_type=LeaderType.straight_lines)
_b3.set_arrow_properties(size=0.18)
_b3.set_connection_types(left=HorizontalConnection.middle_of_top_line)
_b3.add_leader_line(ConnectionSide.left, [Vec2(0,0), Vec2(-2,0)])
_b3.build(insert=Vec2(5,5))
CASES.append(case_from_mleader(_doc3, _ml3, "style_value_from_mleaderstyle"))

# --- no style ---
CASES.append(build_mtext_case("no_style_dead_handle", no_style=True))

# --- missing linetype handle ---
CASES.append(build_mtext_case("missing_linetype_handle", missing_linetype=True))

# --- extrusion other than z-axis ---
CASES.append(build_mtext_case("extrusion_x_axis", extrusion=(1,0,0), attachment_side="left"))
CASES.append(build_mtext_case("extrusion_custom", extrusion=(0,1,1), attachment_side="top"))

# --- scale 0, tiny, negative ---
CASES.append(build_mtext_case("scale_zero", scale=0.0))
CASES.append(build_mtext_case("scale_tiny", scale=0.0001))
CASES.append(build_mtext_case("scale_negative", scale=-1.0))

# --- block attributes with and without ATTDEF ---
CASES.append(build_block_case("block_no_attdef", block_name="Box", with_attdef=False))
CASES.append(build_block_case("block_with_attdef", block_name="BoxAtt", with_attdef=True))

# --- background fill and columns ---
CASES.append(build_mtext_case("mtext_bg_fill", bg_fill=True, bg_color=encode_raw_color((10,20,30))))
CASES.append(build_mtext_case("mtext_bg_fill_window", bg_fill=True, use_window_bg=True))
CASES.append(build_mtext_case("mtext_columns", columns=True, content="col1\\Pcol2"))


# --- error cases (need >=5) ---
def _break_mleader_style(doc, ml):
    std = doc.mleader_styles.get("Standard")
    try:
        doc.mleader_styles.remove("Standard")
    except Exception:
        pass
    try:
        doc.entitydb.delete_entity(std)
    except Exception:
        pass
    ml.dxf.style_handle = "DEADDEAD"

def _break_text_style(doc, ml):
    std = doc.styles.get("Standard")
    try:
        doc.styles.remove("Standard")
    except Exception:
        pass
    try:
        doc.entitydb.delete_entity(std)
    except Exception:
        pass
    if ml.context.mtext:
        ml.context.mtext.style_handle = "DEADTXT"

for i in range(5):
    _d = new_doc(); ensure_block(_d, "Box")
    _b = _d.modelspace().add_multileader_mtext("Standard")
    _ml = _b.multileader
    _b.set_content(f"err{i}")
    _b.add_leader_line(ConnectionSide.left, [Vec2(0,0), Vec2(-2,0)])
    _b.build(insert=Vec2(5,5))
    if i < 3:
        _break_mleader_style(_d, _ml)
    else:
        _break_text_style(_d, _ml)
    CASES.append(case_from_mleader(_d, _ml, f"error_case_{i}"))


# more attachment type coverage 0-11 across sides
for atype in range(0, 12):
    CASES.append(build_mtext_case(f"left_attach_{atype}_extra", attachment_side="left", attach_left=atype, attach_right=min(atype,8)))
for atype in range(0, 12):
    CASES.append(build_mtext_case(f"right_attach_{atype}_extra", attachment_side="right", attach_left=min(atype,8), attach_right=atype))
for atype in range(0, 12):
    CASES.append(build_mtext_case(f"top_attach_{atype}_extra", attachment_side="top", attach_top=max(9,atype) if atype>=9 else 9, attach_bottom=9))
for atype in range(0, 12):
    CASES.append(build_mtext_case(f"bottom_attach_{atype}_extra", attachment_side="bottom", attach_top=9, attach_bottom=max(9,atype) if atype>=9 else 9))

# dogleg/no dogleg with different leader types and sides
for lt in (0,1,2):
    for side in ("left","right","top","bottom"):
        CASES.append(build_mtext_case(f"lt{lt}_{side}_nodog", leader_type=lt, dogleg=False, attachment_side=side))
        CASES.append(build_mtext_case(f"lt{lt}_{side}_dog", leader_type=lt, dogleg=True, attachment_side=side))

# more leader/line combos
for leaders in (0,1,2):
    for lines in (1,2):
        CASES.append(build_mtext_case(f"combo_leaders{leaders}_lines{lines}", leaders=leaders, lines_per_leader=lines))
CASES.append(build_mtext_case("two_equal_vertices_nodog", two_equal=True, dogleg=False))
CASES.append(build_mtext_case("no_vertices_nodog", no_vertices=True, dogleg=False))

# arrow size variations
CASES.append(build_mtext_case("arrow_size_zero_nodog", zero_arrow=True, dogleg=False))
CASES.append(build_mtext_case("arrow_short_segment_type2", short_segment=True, arrow_size=1.0, leader_type=2))
CASES.append(build_mtext_case("arrow_long_segment_type2", short_segment=False, arrow_size=0.1, leader_type=2))

# more arrow names
for name in ["DotSmall", "DotBlank", "Origin", "Open", "Closed", "Oblique", "ArchTick", "None"]:
    CASES.append(build_mtext_case(f"arrow_{name.lower()}", arrow_name=name))

# more color combos
for label, raw in [("byblock_line", -1056964608), ("aci_7", 7), ("rgb2", encode_raw_color((0,255,0)))]:
    CASES.append(build_mtext_case(f"linecolor_{label}", line_color=raw))

# extrusion variants
CASES.append(build_mtext_case("extrusion_y_axis", extrusion=(0,1,0), attachment_side="right"))
CASES.append(build_mtext_case("extrusion_neg_z", extrusion=(0,0,-1), attachment_side="left"))

# block cases
CASES.append(build_block_case("block_left", attachment_side="left"))
CASES.append(build_block_case("block_right", attachment_side="right"))
CASES.append(build_block_case("block_top", attachment_side="top"))
CASES.append(build_block_case("block_bottom", attachment_side="bottom"))
CASES.append(build_block_case("block_no_dogleg", dogleg=False))
CASES.append(build_block_case("block_leader_type0", leader_type=0))
CASES.append(build_block_case("block_leader_type2", leader_type=2))
CASES.append(build_block_case("block_scale0", scale=0.0))
CASES.append(build_block_case("block_scale_tiny", scale=0.001))
CASES.append(build_block_case("block_scale_neg", scale=-2.0))
CASES.append(build_block_case("block_missing_style", no_style=True))
CASES.append(build_block_case("block_missing_linetype", missing_linetype=True))
CASES.append(build_block_case("block_extrusion_x", extrusion=(1,0,0)))
CASES.append(build_block_case("block_short_segment", short_segment=True, arrow_size=1.0))
CASES.append(build_block_case("block_two_equal", two_equal=True))
CASES.append(build_block_case("block_no_vertices", no_vertices=True))

# random combinations
def rand_color():
    choice = RAND.randint(0,3)
    if choice == 0: return 256
    if choice == 1: return 0
    if choice == 2: return RAND.randint(1,255)
    return (RAND.randint(0,255), RAND.randint(0,255), RAND.randint(0,255))

for i in range(80):
    lt = RAND.choice([0,1,2])
    dog = RAND.choice([True, False])
    side = RAND.choice(["left","right","top","bottom"])
    leaders = RAND.choice([0,1,2])
    lpl = RAND.choice([1,2])
    at = RAND.randint(0,11)
    arrow = RAND.choice(["", "Dot", "ClosedBlank", "Oblique", "MyArrow"])
    asize = RAND.choice([0.0, 0.05, 0.18, 0.5])
    sc = RAND.choice([0.001, 0.5, 1.0, 2.0, -1.0])
    extr = RAND.choice([(0,0,1),(1,0,0),(0,1,0),(0,0,-1)])
    short = RAND.choice([True, False])
    nv = RAND.choice([False, False, False, True])
    teq = RAND.choice([False, False, False, True])
    content = RAND.choice(["Hi", "Line1\\PLine2", "A"])
    bg = RAND.choice([False, False, True])
    cols = RAND.choice([False, False, True])
    kw = dict(leader_type=lt, dogleg=dog, attachment_side=side, leaders=leaders, lines_per_leader=lpl,
              arrow_name=arrow, arrow_size=asize, short_segment=short, no_vertices=nv, two_equal=teq,
              content=content, bg_fill=bg, columns=cols, scale=sc, extrusion=extr)
    if side in ("left","right"):
        kw["attach_left"] = min(at,8)
        kw["attach_right"] = min(at,8)
    else:
        kw["attach_top"] = 9 if at < 9 else at
        kw["attach_bottom"] = 9 if at < 9 else at
    CASES.append(build_mtext_case(f"rnd_{i}", **kw))

# random block cases
for i in range(30):
    side = RAND.choice(["left","right","top","bottom"])
    lt = RAND.choice([0,1,2])
    dog = RAND.choice([True,False])
    leaders = RAND.choice([0,1,2])
    sc = RAND.choice([0.001,1.0,-1.0])
    extr = RAND.choice([(0,0,1),(1,0,0),(0,0,-1)])
    CASES.append(build_block_case(f"rnd_block_{i}", block_name="Box", with_attdef=RAND.choice([False,True]),
                                  leader_type=lt, dogleg=dog, leaders=leaders, attachment_side=side,
                                  scale=sc, extrusion=extr, short_segment=RAND.choice([True,False]),
                                  no_vertices=RAND.choice([False,False,True]), two_equal=RAND.choice([False,False,True])))



# --- part 1: mtext extents (font-based) ---
# Text with different character widths
_mtext_extent_texts = [
    "W" * 10,
    "i" * 10,
    "l" * 10,
    "WWWWiiillll",
    "spaces   here",
    "digits 0123456789",
    "umlauts äöü ÄÖÜ ß",
    "Chinese 你好世界",
    "line1\\Pline2\\Pline3",
    "inline {\\fArial|b1|i0;bold} text",
    "mixed \\Pline {\\C3;red} end",
    "",
    "A",
    "AB",
    "ABCDEFGHIJ",
    "narrow iiiii vs wide WWWWW",
    "tabs\tand spaces",
    "paren (x) [y] {z}",
    "long text " * 5,
]
for _i, _txt in enumerate(_mtext_extent_texts):
    CASES.append(build_mtext_case(f"ext_text_{_i}", content=_txt, attachment_side="left"))

# char heights
for _ch in (0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0):
    CASES.append(build_mtext_case(f"ext_charh_{str(_ch).replace('.', '_')}", content="WidthTest W i l", char_height=_ch))

# width 0 / small / large
for _w, _label in ((0.0, "w0"), (0.0001, "wsmall"), (50.0, "wlarge")):
    doc = new_doc(); ensure_block(doc, "Box")
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content("wrapped text " * 10, alignment=TextAlignment.left)
    b.context.char_height = 0.2
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    b.add_leader_line(ConnectionSide.left, [Vec2(0, 0), Vec2(-2, 0)])
    b.build(insert=Vec2(5, 5))
    b.context.mtext.width = _w
    CASES.append(case_from_mleader(doc, b.multileader, f"ext_{_label}"))

# style with width factor
for _wf, _label in ((0.5, "wf05"), (0.8, "wf08"), (1.5, "wf15"), (2.0, "wf20")):
    doc = new_doc(); ensure_block(doc, "Box")
    style_name = f"Wide_{_label}"
    doc.styles.add(style_name, font="DejaVuSans.ttf", dxfattribs={"width": _wf})
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content("WidthFactor W i l 0123", alignment=TextAlignment.left)
    b.context.char_height = 0.2
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    b.add_leader_line(ConnectionSide.left, [Vec2(0, 0), Vec2(-2, 0)])
    b.build(insert=Vec2(5, 5))
    st = doc.styles.get(style_name)
    b.multileader.context.mtext.style_handle = st.dxf.handle
    CASES.append(case_from_mleader(doc, b.multileader, f"ext_{_label}"))

# missing/nonexistent style handle
doc = new_doc(); ensure_block(doc, "Box")
msp = doc.modelspace()
b = msp.add_multileader_mtext("Standard")
b.set_content("No style", alignment=TextAlignment.left)
b.context.char_height = 0.2
b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
b.add_leader_line(ConnectionSide.left, [Vec2(0, 0), Vec2(-2, 0)])
b.build(insert=Vec2(5, 5))
b.multileader.context.mtext.style_handle = "DEADBEEF"
CASES.append(case_from_mleader(doc, b.multileader, "ext_missing_style"))

# style name not found but handle points nowhere
for _i, _txt in enumerate(["X", "WW", "il", "mixed \\P text", "ümlaut"]):
    doc = new_doc(); ensure_block(doc, "Box")
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content(_txt, alignment=TextAlignment.left)
    b.context.char_height = 0.3
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    b.add_leader_line(ConnectionSide.left, [Vec2(0, 0), Vec2(-2, 0)])
    b.build(insert=Vec2(5, 5))
    b.multileader.context.mtext.style_handle = "0"
    CASES.append(case_from_mleader(doc, b.multileader, f"ext_deadstyle_{_i}"))

# --- part 2: spline leaders ---
for _npts, _label in ((2, "2pt"), (3, "3pt"), (4, "4pt"), (6, "6pt")):
    for _dog in (True, False):
        doc = new_doc(); ensure_block(doc, "Box")
        msp = doc.modelspace()
        b = msp.add_multileader_mtext("Standard")
        b.set_content(f"spline {_label}", alignment=TextAlignment.left)
        b.set_leader_properties(leader_type=LeaderType.splines)
        b.context.char_height = 0.2
        b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
        if not _dog:
            b.multileader.dxf.has_dogleg = 0
            doc.mleader_styles.get("Standard").dxf.has_dogleg = 0
        pts = [Vec2(-i * 1.5, i * 0.3) for i in range(_npts)]
        b.add_leader_line(ConnectionSide.left, pts)
        b.build(insert=Vec2(5, 5))
        CASES.append(case_from_mleader(doc, b.multileader, f"spline_{_label}_dog{int(_dog)}"))

# equal points / near-equal
for _i, _pts in enumerate([
    [Vec2(0, 0), Vec2(0, 0), Vec2(-2, 0)],
    [Vec2(0, 0), Vec2(-1, 0), Vec2(-1, 0)],
    [Vec2(1, 1), Vec2(1, 1), Vec2(1, 1)],
    [Vec2(0, 0), Vec2(-2, 0)],
]):
    doc = new_doc(); ensure_block(doc, "Box")
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content("eq", alignment=TextAlignment.left)
    b.set_leader_properties(leader_type=LeaderType.splines)
    b.context.char_height = 0.2
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    b.add_leader_line(ConnectionSide.left, _pts)
    b.build(insert=Vec2(5, 5))
    CASES.append(case_from_mleader(doc, b.multileader, f"spline_equal_{_i}"))

# with/without dogleg and different sides
for _side in ("left", "right", "top", "bottom"):
    for _dog in (True, False):
        doc = new_doc(); ensure_block(doc, "Box")
        msp = doc.modelspace()
        b = msp.add_multileader_mtext("Standard")
        b.set_content("side", alignment=TextAlignment.left)
        b.set_leader_properties(leader_type=LeaderType.splines)
        b.context.char_height = 0.2
        if _side in ("left", "right"):
            b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
            side = ConnectionSide.left if _side == "left" else ConnectionSide.right
            pts = [Vec2(0, 0), Vec2(-2, 1), Vec2(-4, 0)] if side == ConnectionSide.left else [Vec2(0, 0), Vec2(2, 1), Vec2(4, 0)]
        else:
            b.set_connection_types(top=VerticalConnection.center, bottom=VerticalConnection.center)
            side = ConnectionSide.top if _side == "top" else ConnectionSide.bottom
            pts = [Vec2(0, 0), Vec2(1, 2), Vec2(0, 4)] if side == ConnectionSide.top else [Vec2(0, 0), Vec2(1, -2), Vec2(0, -4)]
        b.add_leader_line(side, pts)
        b.build(insert=Vec2(5, 5))
        if not _dog:
            b.multileader.dxf.has_dogleg = 0
            doc.mleader_styles.get("Standard").dxf.has_dogleg = 0
        CASES.append(case_from_mleader(doc, b.multileader, f"spline_side_{_side}_dog{int(_dog)}"))

# spline with breaks-like: multiple leader lines / leaders
for _nleaders in (1, 2):
    doc = new_doc(); ensure_block(doc, "Box")
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content("multi", alignment=TextAlignment.left)
    b.set_leader_properties(leader_type=LeaderType.splines)
    b.context.char_height = 0.2
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    for li in range(_nleaders):
        b.add_leader_line(ConnectionSide.left, [Vec2(0, li), Vec2(-1 - li, li + 0.5), Vec2(-3, li)])
    b.build(insert=Vec2(5, 5))
    CASES.append(case_from_mleader(doc, b.multileader, f"spline_multileaders_{_nleaders}"))

# more spline shapes
for _i, _pts in enumerate([
    [Vec2(0,0), Vec2(-1,2), Vec2(-2,0), Vec2(-3,2), Vec2(-4,0), Vec2(-5,1)],
    [Vec2(0,0), Vec2(-2,0), Vec2(-4,0)],
    [Vec2(0,0), Vec2(0,1), Vec2(-2,1), Vec2(-2,0)],
    [Vec2(0,0), Vec2(-0.5,0.5)],
    [Vec2(0,0), Vec2(-3,1), Vec2(-1,2), Vec2(-4,3)],
]):
    doc = new_doc(); ensure_block(doc, "Box")
    msp = doc.modelspace()
    b = msp.add_multileader_mtext("Standard")
    b.set_content("shape", alignment=TextAlignment.left)
    b.set_leader_properties(leader_type=LeaderType.splines)
    b.context.char_height = 0.2
    b.set_connection_types(left=HorizontalConnection.middle_of_top_line, right=HorizontalConnection.middle_of_top_line)
    b.add_leader_line(ConnectionSide.left, _pts)
    b.build(insert=Vec2(5, 5))
    CASES.append(case_from_mleader(doc, b.multileader, f"spline_shape_{_i}"))


# --- char_height fallback (nondefault style, MTEXT default 2.5) ---
import math as _math
for _val, _label in (
    (0.0, "zero"),
    (-1.0, "neg"),
    (1.5, "pos"),
):
    CASES.append(build_mtext_case(
        f"ch_fallback_{_label}",
        content="fallback height",
        char_height=_val,
        mleader_style_char_height=7.0,
    ))

# ensure unique ids
_seen = set()
for _c in CASES:
    if _c["id"] in _seen:
        raise SystemExit(f"duplicate case id: {_c['id']}")
    _seen.add(_c["id"])


def test_mleader_render_upstream(tmp_path):
    assert_parity(CASES, run_python, tmp_path, PKG, BIN)
