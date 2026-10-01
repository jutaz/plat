# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MLEADER context tree (upstream test_236_multileader) vs Rust.

Ported: LeaderLine / LeaderData / MLeaderContext / MTextData / BlockData
load, export_dxf (R2000/R2010), transform (WCSTransform, rotation, scale,
reflections), set_scale, BlockData matrix44 get/set (transposed storage) and
apply_conversion_factor. Python is the oracle; the Rust runner is
`dxf-mleader/mleader_runner`.

The live-Drawing tests (`test_new_multileader`, `test_synonym_mleader`, the
three `TestMLeaderStyle` audit tests) are ported at the bottom of this file
as op-scripts for `dxf-mleader/mline_doc_runner` (dxf-doc `Drawing`). The
MULTILEADER entity-level load/export is covered by
test_multileader_parity.py.
"""

from __future__ import annotations

import importlib.util
from io import StringIO
import math
from math import radians
from pathlib import Path

from ezdxf.entities.mleader import (
    BlockData,
    LeaderData,
    LeaderLine,
    MLeaderContext,
    MTextData,
    MultiLeader,
    compile_context_tags,
)
from ezdxf.lldxf.tagwriter import TagWriter
from ezdxf.lldxf.tags import Tags
from ezdxf.math import Matrix44, Vec3, WCSTransform

from ._bridge import assert_parity

PKG = "dxf-mleader"
BIN = "mleader_runner"

_UPSTREAM = Path(__file__).parent.parent / "test_02_dxf_graphics" / "test_236_multileader.py"
_spec = importlib.util.spec_from_file_location("_upstream_236", _UPSTREAM)
_up = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_up)

MTEXT_TEXT = _up.MTEXT_MLEADER_R2010
BLOCK_TEXT = _up.BLOCK_MLEADER_R2010
LEADER_TEXT = _up.LEADER_1
LEADER_LINE_TEXT = _up.LEADER_LINE_1

R2000 = "AC1015"
R2010 = "AC1024"


def matrix(scale=1.0, rotate=0, tx=0, ty=0, tz=0) -> Matrix44:
    return (
        Matrix44.scale(scale)
        @ Matrix44.z_rotate(radians(rotate))
        @ Matrix44.translate(tx, ty, tz)
    )


M_PLAIN = matrix(scale=3.0, rotate=30, tx=7, ty=9)
M_ROT = matrix(rotate=30, tx=7, ty=9)
M_X_REFL = Matrix44.scale(-1, 1, 1)
M_Y_REFL = Matrix44.scale(1, -1, 1)
M_XY_REFL = Matrix44.scale(-1, -1, 1)


def mlist(m: Matrix44) -> list[float]:
    return list(m)


def _vec(v) -> list[float]:
    return [float(x) for x in Vec3(v)]


def dump_line(line: LeaderLine) -> dict:
    return {
        "vertices": [_vec(v) for v in line.vertices],
        "breaks": [_vec(b) if isinstance(b, Vec3) else b for b in line.breaks],
        "index": line.index,
        "color": line.color,
    }


def dump_leader(ld: LeaderData) -> dict:
    return {
        "lines": [dump_line(x) for x in ld.lines],
        "has_last_leader_line": ld.has_last_leader_line,
        "has_dogleg_vector": ld.has_dogleg_vector,
        "last_leader_point": _vec(ld.last_leader_point),
        "dogleg_vector": _vec(ld.dogleg_vector),
        "dogleg_length": float(ld.dogleg_length),
        "index": ld.index,
        "attachment_direction": ld.attachment_direction,
        "breaks": [_vec(b) for b in ld.breaks],
    }


def dump_mtext(m: MTextData) -> dict:
    return {
        "default_content": m.default_content,
        "extrusion": _vec(m.extrusion),
        "style_handle": m.style_handle,
        "insert": _vec(m.insert),
        "text_direction": _vec(m.text_direction),
        "rotation": float(m.rotation),
        "width": float(m.width),
        "defined_height": float(m.defined_height),
        "line_spacing_factor": float(m.line_spacing_factor),
        "line_spacing_style": m.line_spacing_style,
        "color": m.color,
        "alignment": m.alignment,
        "flow_direction": m.flow_direction,
        "bg_color": m.bg_color,
        "bg_scale_factor": float(m.bg_scale_factor),
        "bg_transparency": m.bg_transparency,
        "use_window_bg_color": m.use_window_bg_color,
        "has_bg_fill": m.has_bg_fill,
        "column_type": m.column_type,
        "use_auto_height": m.use_auto_height,
        "column_width": float(m.column_width),
        "column_gutter_width": float(m.column_gutter_width),
        "column_flow_reversed": m.column_flow_reversed,
        "column_sizes": [float(x) for x in m.column_sizes],
        "use_word_break": m.use_word_break,
    }


def dump_block(b: BlockData) -> dict:
    return {
        "block_record_handle": b.block_record_handle,
        "extrusion": _vec(b.extrusion),
        "insert": _vec(b.insert),
        "scale": _vec(b.scale),
        "rotation": float(b.rotation),
        "color": b.color,
        "_matrix": [float(x) for x in b._matrix],
        "matrix44": [float(x) for x in b.matrix44],
    }


def dump_context(c: MLeaderContext) -> dict:
    return {
        "leaders": [dump_leader(x) for x in c.leaders],
        "scale": float(c.scale),
        "base_point": _vec(c.base_point),
        "char_height": float(c.char_height),
        "arrow_head_size": float(c.arrow_head_size),
        "landing_gap_size": float(c.landing_gap_size),
        "left_attachment": c.left_attachment,
        "right_attachment": c.right_attachment,
        "text_align_type": c.text_align_type,
        "attachment_type": c.attachment_type,
        "mtext": dump_mtext(c.mtext) if c.mtext is not None else None,
        "block": dump_block(c.block) if c.block is not None else None,
        "plane_origin": _vec(c.plane_origin),
        "plane_x_axis": _vec(c.plane_x_axis),
        "plane_y_axis": _vec(c.plane_y_axis),
        "plane_normal_reversed": c.plane_normal_reversed,
        "top_attachment": c.top_attachment,
        "bottom_attachment": c.bottom_attachment,
        "plane_z_axis": _vec(c.plane_z_axis),
    }


def _apply_line(line: LeaderLine, s: dict) -> None:
    for k, val in s.items():
        if k in ("vertices",):
            line.vertices = [Vec3(v) for v in val]
        elif k == "breaks":
            line.breaks = [Vec3(b) if isinstance(b, list) else b for b in val]
        else:
            setattr(line, k, val)


def _apply_leader(ld: LeaderData, s: dict) -> None:
    for k, val in s.items():
        if k == "lines":
            for item in val:
                line = LeaderLine()
                _apply_line(line, item)
                ld.lines.append(line)
        elif k in ("last_leader_point", "dogleg_vector"):
            setattr(ld, k, Vec3(val))
        elif k == "breaks":
            ld.breaks = [Vec3(b) for b in val]
        else:
            setattr(ld, k, val)


def _apply_mtext(m: MTextData, s: dict) -> None:
    for k, val in s.items():
        if k in ("extrusion", "insert", "text_direction"):
            setattr(m, k, Vec3(val))
        else:
            setattr(m, k, val)


def _apply_block(b: BlockData, s: dict) -> None:
    for k, val in s.items():
        if k in ("extrusion", "insert", "scale"):
            setattr(b, k, Vec3(val))
        elif k == "matrix44":
            b.matrix44 = Matrix44(val)
        else:
            setattr(b, k, val)


def _apply_context(c: MLeaderContext, s: dict) -> None:
    for k, val in s.items():
        if k == "mtext":
            c.mtext = MTextData()
            _apply_mtext(c.mtext, val)
        elif k == "block":
            c.block = BlockData()
            _apply_block(c.block, val)
        elif k == "leaders":
            for item in val:
                ld = LeaderData()
                _apply_leader(ld, item)
                c.leaders.append(ld)
        elif k in ("base_point", "plane_origin", "plane_x_axis", "plane_y_axis"):
            setattr(c, k, Vec3(val))
        else:
            setattr(c, k, val)


def _export(subject, version: str) -> str:
    stream = StringIO()
    writer = TagWriter(stream, dxfversion=version)
    subject.export_dxf(writer)
    return stream.getvalue()


def _build(case: dict):
    kind = case["kind"]
    s = case.get("set", {})
    text = case.get("text")
    if text is not None:
        tags = Tags.from_text(text)
        if kind == "context":
            data = MultiLeader.extract_context_data(tags)
            return MLeaderContext.load(compile_context_tags(data, 301))
        if kind == "leader":
            return LeaderData.load(compile_context_tags(tags, 303))
        if kind == "leader_line":
            return LeaderLine.load(tags)
        raise ValueError(kind)
    if kind == "context":
        obj = MLeaderContext()
        _apply_context(obj, s)
    elif kind == "mtext":
        obj = MTextData()
        _apply_mtext(obj, s)
    elif kind == "block":
        obj = BlockData()
        _apply_block(obj, s)
    elif kind == "leader":
        obj = LeaderData()
        _apply_leader(obj, s)
    else:
        obj = LeaderLine()
        _apply_line(obj, s)
    return obj


def expected(case: dict):
    try:
        obj = _build(case)
        for op in case.get("ops", []):
            if op["op"] == "transform":
                obj.transform(WCSTransform(Matrix44(op["m"])))
            elif op["op"] == "set_scale":
                obj.set_scale(op["value"])
            elif op["op"] == "conversion":
                obj.apply_conversion_factor(op["factor"])
            else:
                raise ValueError(op)
        if isinstance(obj, MLeaderContext):
            attrs = dump_context(obj)
        elif isinstance(obj, MTextData):
            attrs = dump_mtext(obj)
        elif isinstance(obj, BlockData):
            attrs = dump_block(obj)
        elif isinstance(obj, LeaderData):
            attrs = dump_leader(obj)
        else:
            attrs = dump_line(obj)
        return {"attrs": attrs, "text": _export(obj, case.get("version", R2010))}
    except Exception as e:  # noqa: BLE001 - error name is the contract
        return {"error": type(e).__name__}


def _case(id_, kind, **kw) -> dict:
    return {"id": id_, "kind": kind, **kw}


def _t(m: Matrix44) -> list[dict]:
    return [{"op": "transform", "m": mlist(m)}]


CASES = [
    # TestLeaderLine
    _case("line_parse", "leader_line", text=LEADER_LINE_TEXT),
    _case("line_export_r2000", "leader_line", text=LEADER_LINE_TEXT, version=R2000),
    _case(
        "line_transform",
        "leader_line",
        set={"vertices": [[2, 3, 0]], "breaks": [[2, 3, 0]], "index": 777, "color": 777},
        ops=_t(M_ROT),
    ),
    _case(
        "line_transform_mixed_breaks",
        "leader_line",
        set={"vertices": [[2, 3, 0], [4, 5, 0]], "breaks": [3, [2, 3, 0], [4, 1, 0], 5]},
        ops=_t(M_PLAIN),
    ),
    # TestLeader
    _case("leader_parse", "leader", text=LEADER_TEXT),
    _case("leader_export_r2000", "leader", text=LEADER_TEXT, version=R2000),
    _case(
        "leader_transform",
        "leader",
        set={
            "last_leader_point": [2, 3, 0],
            "dogleg_vector": [2, 3, 0],
            "dogleg_length": 1.0,
            "breaks": [[2, 3, 0]],
            "has_last_leader_line": 777,
            "has_dogleg_vector": 777,
        },
        ops=_t(M_ROT),
    ),
    _case("leader_scaling", "leader", set={"dogleg_length": 2.0}, ops=_t(matrix(scale=3.0, rotate=30, tx=7, ty=9))),
    _case("leader_null_dogleg", "leader", set={"dogleg_vector": [0, 0, 0], "dogleg_length": 2.0}, ops=_t(M_PLAIN)),
    _case("leader_with_lines_transform", "leader", text=LEADER_TEXT, ops=_t(M_PLAIN)),
    # TestMTextContext
    _case("mtext_ctx_load", "context", text=MTEXT_TEXT),
    _case("mtext_ctx_export_r2000", "context", text=MTEXT_TEXT, version=R2000),
    _case("mtext_ctx_transform_loaded", "context", text=MTEXT_TEXT, ops=_t(M_PLAIN)),
    _case(
        "transform_context",
        "context",
        set={
            "base_point": [2, 3, 0],
            "char_height": 1.0,
            "arrow_head_size": 1.0,
            "landing_gap_size": 1.0,
            "left_attachment": 777,
            "right_attachment": 777,
            "top_attachment": 777,
            "bottom_attachment": 777,
            "text_align_type": 777,
            "attachment_type": 777,
        },
        ops=_t(M_PLAIN),
    ),
    _case("transform_context_reversed_extrusion", "context", ops=_t(M_X_REFL)),
    _case("transform_context_set_scale", "context", ops=[{"op": "set_scale", "value": 2.5}]),
    _case(
        "transform_context_set_scale_zero_div",
        "context",
        set={"scale": 0.0},
        ops=[{"op": "set_scale", "value": 2.5}],
    ),
    _case(
        "transform_mtext_data",
        "mtext",
        set={
            "insert": [2, 3, 0],
            "width": 1.5,
            "defined_height": 1.5,
            "column_width": 1.5,
            "column_gutter_width": 1.5,
            "column_sizes": [1.5],
        },
        ops=_t(M_PLAIN),
    ),
    _case("transform_mtext_extrusion", "mtext", ops=_t(M_X_REFL)),
    _case(
        "transform_mtext_inline_height",
        "mtext",
        set={"default_content": "\\H2.5;abc\\H1x;def", "width": 4.0},
        ops=_t(Matrix44.scale(2.0)),
    ),
    _case(
        "mtext_conversion_factor",
        "mtext",
        set={"default_content": "\\H2.5;abc", "width": 4.0, "column_sizes": [1.0, 2.0]},
        ops=[{"op": "conversion", "factor": 2.0}],
    ),
    _case("mtext_conversion_factor_one", "mtext", set={"width": 4.0}, ops=[{"op": "conversion", "factor": 1.0}]),
    # TestBlockContext
    _case("block_ctx_load", "context", text=BLOCK_TEXT),
    _case("block_ctx_export_r2000", "context", text=BLOCK_TEXT, version=R2000),
    _case("set_transformation_matrix", "block", set={"matrix44": mlist(Matrix44([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 4, 3, 2, 1]))}),
    _case("block_default_export", "block"),
    _case(
        "transform_block_data",
        "block",
        set={"insert": [2, 3, 0]},
        ops=_t(M_PLAIN),
    ),
    _case("transform_block_data_x_reflection", "block", ops=_t(M_X_REFL)),
    _case("transform_block_data_y_reflection", "block", ops=_t(M_Y_REFL)),
    _case("transform_block_data_xy_reflection", "block", ops=_t(M_XY_REFL)),
    _case("block_ctx_transform_loaded", "context", text=BLOCK_TEXT, ops=_t(M_PLAIN)),
    _case("block_conversion_factor", "block", set={"scale": [1, 2, 3]}, ops=[{"op": "conversion", "factor": 2.0}]),
]


def test_mleader_context_tree_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, pkg=PKG, bin=BIN)



# ---------------------------------------------------------------------------
# test_237_mline: MLINE geometry (extend, generate_geometry, justification,
# scale factor, close, transform) and MLineVertex.new/export_dxf.
#
# TestMLineStyle / TestMLineAudit / test_unbounded_mline / test_set_style /
# virtual_entities are ported as Drawing op-scripts (see DOC_CASES below).
# Vertex load and MLINE load/export/attrs are covered by test_mline_parity.py.
# The MagicMock-based tests (justification, scale factor, close) assert that
# update_geometry is called; they are ported as end-state geometry checks.
# ---------------------------------------------------------------------------

import ezdxf  # noqa: E402

MLINE_BIN = "mline_runner"
STD_STYLE = {"offsets": [0.5, -0.5], "start_angle": 90.0, "end_angle": 90.0}
_DOC = None


def _doc():
    global _DOC
    if _DOC is None:
        _DOC = ezdxf.new()
    return _DOC


def _py_mline(case: dict):
    doc = _doc()
    style = case["style"]
    name = "S_" + case["id"]
    st = doc.mline_styles.new(name)
    for off in style["offsets"]:
        st.elements.append(off)
    st.dxf.start_angle = style["start_angle"]
    st.dxf.end_angle = style["end_angle"]
    return doc.modelspace().add_mline(
        close=case.get("close", False),
        dxfattribs={
            "style_name": name,
            "extrusion": case["extrusion"],
            "scale_factor": case["scale_factor"],
            "justification": case["justification"],
        },
    )


def _dump_mline(mline) -> dict:
    stream = StringIO()
    writer = TagWriter(stream)
    mline.export_vertices(writer)
    return {
        "count": len(mline),
        "start_location": _vec(mline.start_location()),
        "extrusion": _vec(mline.dxf.extrusion),
        "scale_factor": float(mline.dxf.scale_factor),
        "justification": mline.dxf.justification,
        "flags": mline.dxf.flags,
        "is_closed": mline.is_closed,
        "vertices": [
            {
                "location": _vec(v.location),
                "line_direction": _vec(v.line_direction),
                "miter_direction": _vec(v.miter_direction),
                "line_params": [[float(x) for x in p] for p in v.line_params],
                "fill_params": [[float(x) for x in p] for p in v.fill_params],
            }
            for v in mline.vertices
        ],
        "text": stream.getvalue(),
    }


def expected_mline(case: dict):
    try:
        if case["kind"] == "vertex_new":
            from ezdxf.entities.mline import MLineVertex

            v = MLineVertex.new(
                case["location"],
                case["line_direction"],
                case["miter_direction"],
                [tuple(p) for p in case["line_params"]],
                [tuple(p) for p in case["fill_params"]],
            )
            stream = StringIO()
            v.export_dxf(TagWriter(stream))
            return {"location": _vec(v.location), "text": stream.getvalue()}
        mline = _py_mline(case)
        for op in case.get("ops", []):
            name = op["op"]
            if name == "extend":
                mline.extend(op["vertices"])
            elif name == "set_justification":
                mline.set_justification(op["value"])
            elif name == "set_scale_factor":
                mline.set_scale_factor(op["value"])
            elif name == "close":
                mline.close(op["state"])
            elif name == "transform":
                mline.transform(Matrix44(op["m"]))
        return _dump_mline(mline)
    except Exception as e:  # noqa: BLE001 - error name is the contract
        return {"error": type(e).__name__}


def _mcase(id_, ops, style=None, **kw) -> dict:
    return {
        "id": id_,
        "kind": "mline",
        "style": style or STD_STYLE,
        "extrusion": kw.pop("extrusion", [0, 0, 1]),
        "scale_factor": kw.pop("scale_factor", 1.0),
        "justification": kw.pop("justification", 0),
        "ops": ops,
        **kw,
    }


def _ext(*pts) -> dict:
    return {"op": "extend", "vertices": [list(map(float, p)) + [0.0] * (3 - len(p)) for p in pts]}


MLINE_CASES = [
    _mcase("empty", []),
    _mcase("add_first_vertex", [_ext((0, 0, 0))]),
    _mcase("add_two_vertices", [_ext((0, 0), (10, 0))]),
    _mcase("x_rotation", [_ext((0, 5), (10, 5)), {"op": "transform", "m": mlist(Matrix44.x_rotate(math.pi / 2))}]),
    _mcase("translate", [_ext((0, 5), (10, 5)), {"op": "transform", "m": mlist(Matrix44.translate(1, 1, 1))}]),
    _mcase("uniform_scale", [_ext((0, 5), (10, 5)), {"op": "transform", "m": mlist(Matrix44.scale(2, 2, 2))}]),
    _mcase("non_uniform_scale", [_ext((1, 2, 3), (3, 4, 3)), {"op": "transform", "m": mlist(Matrix44.scale(2, 1, 3))}]),
    _mcase("extend_twice", [_ext((0, 0), (10, 0)), _ext((10, 10), (0, 10))]),
    _mcase("close_state", [_ext((0, 0), (10, 0), (10, 10)), {"op": "close", "state": True}]),
    _mcase("close_state_toggle", [_ext((0, 0), (10, 0), (10, 10)), {"op": "close", "state": True}, {"op": "close", "state": False}]),
    _mcase("closed_on_creation", [_ext((0, 0), (10, 0), (10, 10), (0, 10))], close=True),
    _mcase("set_justification_bottom", [_ext((0, 0), (10, 0), (10, 10)), {"op": "set_justification", "value": 2}]),
    _mcase("set_justification_zero", [_ext((0, 0), (10, 0), (10, 10)), {"op": "set_justification", "value": 1}]),
    _mcase("set_justification_invalid", [_ext((0, 0), (10, 0)), {"op": "set_justification", "value": 7}]),
    _mcase("set_scale_factor", [_ext((0, 0), (10, 0), (10, 10)), {"op": "set_scale_factor", "value": 17}]),
    _mcase("set_scale_factor_zero", [_ext((0, 0), (10, 0)), {"op": "set_scale_factor", "value": 0.0}]),
    _mcase("set_scale_factor_same", [_ext((0, 0), (10, 0)), {"op": "set_scale_factor", "value": 1.0}]),
    _mcase("close_vertices_filtered", [_ext((0, 0), (0, 0), (10, 0), (10, 0.0000005), (10, 10))]),
    _mcase("tilted_plane", [_ext((0, 0, 0), (10, 0, 5), (10, 10, 5)), ], extrusion=[0, 0, 1]),
    _mcase("custom_extrusion", [_ext((0, 0, 0), (0, 10, 0), (0, 10, 10))], extrusion=[1, 0, 0]),
    _mcase(
        "three_elements_top",
        [_ext((0, 0), (5, 5), (10, 0))],
        style={"offsets": [1.0, 0.0, -2.0], "start_angle": 60.0, "end_angle": 120.0},
        justification=0,
    ),
    _mcase(
        "three_elements_bottom_scaled",
        [_ext((0, 0), (5, 5), (10, 0))],
        style={"offsets": [1.0, 0.0, -2.0], "start_angle": 60.0, "end_angle": 120.0},
        justification=2,
        scale_factor=2.5,
    ),
    _mcase("no_elements", [_ext((0, 0), (10, 0))], style={"offsets": [], "start_angle": 90.0, "end_angle": 90.0}),
    _mcase("no_elements_single_vertex", [_ext((0, 0))], style={"offsets": [], "start_angle": 90.0, "end_angle": 90.0}),
    _mcase("collinear_back", [_ext((0, 0), (10, 0), (0, 0))]),
    {
        "id": "vertex_new",
        "kind": "vertex_new",
        "location": [1, 1, 0],
        "line_direction": [1, 0, 0],
        "miter_direction": [0, 1, 0],
        "line_params": [[0.5, 0.0], [0.0, 0.0]],
        "fill_params": [[], []],
    },
    {
        "id": "vertex_new_count_mismatch",
        "kind": "vertex_new",
        "location": [1, 1, 0],
        "line_direction": [1, 0, 0],
        "miter_direction": [0, 1, 0],
        "line_params": [[0.5, 0.0]],
        "fill_params": [[], []],
    },
]


def test_mline_geometry_parity(tmp_path):
    assert_parity(MLINE_CASES, expected_mline, tmp_path, pkg=PKG, bin=MLINE_BIN)


# ---------------------------------------------------------------------------
# Live-Drawing parts of test_236 / test_237: replayed as op-scripts on a Python
# `ezdxf.new()` document (oracle) and on `dxf_doc::Drawing::new` in the Rust
# runner `mline_doc_runner`. After every step the result, the auditor
# fixes/errors and a state dump of all named entities are compared.
# ---------------------------------------------------------------------------

from ezdxf.audit import Auditor  # noqa: E402
from ezdxf.entities.mline import MLine, MLineStyle  # noqa: E402
from ezdxf.layouts import VirtualLayout  # noqa: E402

DOC_BIN = "mline_doc_runner"


def _dump_entity(e) -> dict:
    if not e.is_alive:
        return {"alive": False}
    out = {"alive": True, "type": e.dxftype()}
    dxf = e.dxf
    if e.dxftype() == "MLINE":
        for key in (
            "style_name",
            "style_handle",
            "style_element_count",
            "scale_factor",
            "justification",
            "flags",
        ):
            out[key] = dxf.get(key, dxf.get_default(key))
        out["extrusion"] = list(dxf.get("extrusion", Vec3(0, 0, 1)))
        out["count"] = len(e.vertices)
        out["start_location"] = list(e.start_location())
        out["vertices"] = [
            {
                "location": list(v.location),
                "line_direction": list(v.line_direction),
                "miter_direction": list(v.miter_direction),
                "line_params": [list(p) for p in v.line_params],
                "fill_params": [list(p) for p in v.fill_params],
            }
            for v in e.vertices
        ]
    elif e.dxftype() == "MLINESTYLE":
        for key in ("name", "flags", "start_angle", "end_angle"):
            out[key] = dxf.get(key, dxf.get_default(key))
        out["elements"] = [list(el) for el in e.elements]
    elif e.dxftype() == "MLEADERSTYLE":
        for key in ("text_style_handle", "arrow_head_handle", "block_record_handle"):
            out[key] = dxf.get(key, None)
    else:
        out["style_handle"] = dxf.get("style_handle", None)
    return out


def _dump_virtual(e, source) -> dict:
    t = e.dxftype()
    dxf = e.dxf
    if t == "LINE":
        out = {
            "type": t,
            "start": list(dxf.start),
            "end": list(dxf.end),
            "color": dxf.color,
            "linetype": dxf.linetype,
        }
    elif t == "ARC":
        out = {
            "type": t,
            "center": list(dxf.center),
            "radius": dxf.radius,
            "color": dxf.color,
            "start_angle": dxf.start_angle,
            "end_angle": dxf.end_angle,
        }
    else:
        out = {
            "type": t,
            "color": dxf.color,
            "elevation": list(dxf.elevation),
            "extrusion": list(dxf.extrusion),
            "vertices": [list(v) for v in e.paths.paths[0].vertices],
        }
    out["source"] = e.source_of_copy.dxf.handle
    return out


def _doc_step(st: dict, step: dict):
    doc = st["doc"]
    names = st["names"]
    op = step["op"]
    if op == "mline_style":
        style = doc.mline_styles.new(step["name"])
        for offset in step.get("offsets", []):
            style.elements.append(offset)
        names[step["as"]] = style
    elif op == "get_mline_style":
        names[step["as"]] = doc.mline_styles.get(step["name"])
    elif op == "mleader_style":
        names[step["as"]] = doc.mleader_styles.new(step["name"])
    elif op == "add_mline":
        names[step["as"]] = doc.modelspace().add_mline(
            step.get("vertices"),
            close=step.get("close", False),
            dxfattribs=step.get("attribs"),
        )
    elif op == "new_virtual":
        names[step["as"]] = VirtualLayout().new_entity(
            step["type"], step.get("attribs", {})
        )
    elif op == "set_style":
        names[step["ref"]].set_style(step["name"])
    elif op == "set_attr":
        names[step["ref"]].dxf.set(step["key"], step["value"])
    elif op == "set_vertex":
        vertex = names[step["ref"]].vertices[step["index"]]
        value = step["value"]
        if step["field"] == "line_params":
            vertex.line_params = value
        else:
            setattr(vertex, step["field"], Vec3(value))
    elif op == "new_auditor":
        st["auditor"] = Auditor(doc)
    elif op == "audit":
        names[step["ref"]].audit(st["auditor"])
    elif op == "style_is_none":
        return names[step["ref"]].style is None
    elif op == "ordered_indices":
        style = MLineStyle()
        for offset in step["offsets"]:
            style.elements.append(offset)
        return style.ordered_indices()
    elif op == "virtual_entities":
        mline = names[step["ref"]]
        return [_dump_virtual(e, mline) for e in mline.virtual_entities()]
    else:
        raise AssertionError(op)
    return None


def expected_doc(case: dict):
    st = {
        "doc": ezdxf.new(case["version"]),
        "names": {},
    }
    st["auditor"] = Auditor(st["doc"])
    out = []
    for step in case["steps"]:
        try:
            result = {"ok": _doc_step(st, step)}
        except Exception as e:  # noqa: BLE001
            result = {"error": type(e).__name__}
        a = st["auditor"]
        out.append(
            {
                "result": result,
                "fixes": [[f.code, f.message] for f in a.fixes],
                "errors": [[f.code, f.message] for f in a.errors],
                "state": {k: _dump_entity(v) for k, v in sorted(st["names"].items())},
            }
        )
    return out


def _dcase(id_, *steps, version="R2000") -> dict:
    return {"id": id_, "version": version, "steps": list(steps)}


STD = {"op": "get_mline_style", "name": "Standard", "as": "std"}
V2 = [[0, 0], [1, 1]]

DOC_CASES = [
    # test_236
    _dcase(
        "mleader_new",
        {"op": "new_virtual", "type": "MULTILEADER", "as": "m"},
        {"op": "new_virtual", "type": "MLEADER", "as": "s"},
    ),
    _dcase(
        "mleader_style_audit",
        {"op": "mleader_style", "name": "TEST1", "as": "st"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "st", "key": "text_style_handle", "value": "ABBA"},
        {"op": "audit", "ref": "st"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "st", "key": "arrow_head_handle", "value": "ABBA"},
        {"op": "audit", "ref": "st"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "st", "key": "block_record_handle", "value": "ABBA"},
        {"op": "audit", "ref": "st"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "st", "key": "block_record_handle", "value": "0"},
        {"op": "audit", "ref": "st"},
        version="R2007",
    ),
    # test_237 TestMLine
    _dcase(
        "unbounded_mline",
        {"op": "new_virtual", "type": "MLINE", "as": "m"},
        {"op": "style_is_none", "ref": "m"},
        {"op": "set_style", "ref": "m", "name": "Standard"},
    ),
    _dcase("generic_mline", {"op": "add_mline", "as": "m"}),
    _dcase(
        "add_two_vertices",
        {"op": "add_mline", "vertices": [[0, 0], [10, 0]], "as": "m"},
        {"op": "style_is_none", "ref": "m"},
    ),
    _dcase(
        "add_closed_mline",
        {"op": "add_mline", "vertices": [[0, 0], [10, 0], [10, 5]], "close": True, "as": "m"},
    ),
    _dcase(
        "add_mline_attribs",
        {"op": "mline_style", "name": "Wide", "offsets": [1.5, 0.5, -0.5, -1.5], "as": "w"},
        {
            "op": "add_mline",
            "vertices": [[0, 0, 0], [3, 1, 0], [5, 5, 0]],
            "attribs": {"style_name": "Wide", "justification": 2, "scale_factor": 2.5},
            "as": "m",
        },
    ),
    # TestMLineStyle
    _dcase("standard_style", STD),
    _dcase(
        "set_defined_style",
        {"op": "mline_style", "name": "DefinedStyle", "as": "s"},
        {"op": "add_mline", "as": "m"},
        {"op": "set_style", "ref": "m", "name": "DefinedStyle"},
    ),
    _dcase(
        "set_undefined_style",
        {"op": "add_mline", "as": "m"},
        {"op": "set_style", "ref": "m", "name": "UndefinedStyle"},
    ),
    _dcase(
        "set_style_resets_geometry",
        {"op": "mline_style", "name": "Four", "offsets": [1, 0.5, -0.5, -1], "as": "f"},
        {"op": "add_mline", "vertices": [[0, 0], [4, 0], [4, 4]], "as": "m"},
        {"op": "set_style", "ref": "m", "name": "Four"},
        {"op": "set_style", "ref": "m", "name": "Standard"},
    ),
    _dcase("ordered_indices", {"op": "ordered_indices", "offsets": [5, -5, 0, 1]}),
    _dcase(
        "invalid_element_count",
        {"op": "mline_style", "name": "InvalidMLineStyle", "as": "s"},
        {"op": "new_auditor"},
        {"op": "audit", "ref": "s"},
    ),
    # TestMLineAudit
    _dcase(
        "audit_valid",
        {"op": "mline_style", "name": "NewStyle1", "offsets": [0.5, 0], "as": "n"},
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_style_name",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "m", "key": "style_name", "value": "test"},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_style_handle",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "m", "key": "style_name", "value": "test"},
        {"op": "set_attr", "ref": "m", "key": "style_handle", "value": "0"},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_style_handle_by_name",
        {"op": "mline_style", "name": "NewStyle1", "offsets": [0.5, 0], "as": "n"},
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "m", "key": "style_name", "value": "NewStyle1"},
        {"op": "set_attr", "ref": "m", "key": "style_handle", "value": "0"},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_line_direction",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_vertex", "ref": "m", "index": 0, "field": "line_direction", "value": [0, 0, 0]},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_miter_direction",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_vertex", "ref": "m", "index": 0, "field": "miter_direction", "value": [0, 0, 0]},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_line_params",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_vertex", "ref": "m", "index": 0, "field": "line_params", "value": []},
        {"op": "audit", "ref": "m"},
    ),
    _dcase(
        "audit_element_count_silent",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "new_auditor"},
        {"op": "set_attr", "ref": "m", "key": "style_element_count", "value": 7},
        {"op": "audit", "ref": "m"},
    ),
    # virtual_entities (render/mline.py)
    _dcase(
        "virtual_entities_protocol",
        {"op": "add_mline", "vertices": [[1, 2, 3], [3, 4, 3]], "as": "m"},
        {"op": "virtual_entities", "ref": "m"},
    ),
]


def _virtual_case(id_, flags, vertices, offsets, colors=None, close=False, justification=1):
    return _dcase(
        id_,
        {"op": "mline_style", "name": "V", "offsets": offsets, "as": "s"},
        {"op": "set_attr", "ref": "s", "key": "flags", "value": flags},
        {
            "op": "add_mline",
            "vertices": vertices,
            "close": close,
            "attribs": {"style_name": "V", "justification": justification},
            "as": "m",
        },
        {"op": "virtual_entities", "ref": "m"},
    )


_FILL, _MITER = 1, 2
_SS, _SI, _SR, _ES, _EI, _ER = 16, 32, 64, 256, 512, 1024
_PATH = [[0, 0], [4, 0], [4, 3], [0, 3]]
for _name, _flags, _offs, _close in [
    ("plain", 0, [0.5, -0.5], False),
    ("fill_miter", _FILL | _MITER, [0.5, -0.5], False),
    ("fill_closed", _FILL | _MITER, [0.5, -0.5], True),
    ("square_caps", _SS | _ES, [0.5, -0.5], False),
    ("round_caps", _SR | _ER | _FILL, [0.5, -0.5], False),
    ("inner_arcs", _SI | _EI, [1, 0.5, -0.5, -1], False),
    ("all_caps", _SS | _SR | _SI | _ES | _ER | _EI | _FILL | _MITER, [1, 0.25, -0.25, -1], False),
    ("unordered", _SS | _SR | _ES | _ER, [-1, 1, 0.3], False),
]:
    DOC_CASES.append(_virtual_case("virtual_" + _name, _flags, _PATH, _offs, close=_close))
DOC_CASES.append(
    _virtual_case("virtual_3d", _FILL | _SR, [[0, 0, 1], [3, 0, 1], [3, 0, 4]], [0.5, -0.5])
)
DOC_CASES.append(
    _dcase(
        "virtual_single_vertex",
        {"op": "add_mline", "vertices": [[1, 1]], "as": "m"},
        {"op": "virtual_entities", "ref": "m"},
    )
)
DOC_CASES.append(
    _dcase(
        "virtual_bad_params",
        {"op": "add_mline", "vertices": V2, "as": "m"},
        {"op": "set_vertex", "ref": "m", "index": 0, "field": "line_params", "value": []},
        {"op": "virtual_entities", "ref": "m"},
    )
)


def test_mline_doc_parity(tmp_path):
    assert_parity(DOC_CASES, expected_doc, tmp_path, pkg=PKG, bin=DOC_BIN)
