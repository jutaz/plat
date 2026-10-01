# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.addons.tablepainter` (upstream test_802_table_painter.py).

Each case is a list of operations on one TablePainter plus the block
definitions of a fresh document. Results of queries (cell state, style state,
visibility map, grid coordinates) and the dxfattribs of every entity rendered
into a block layout are compared; errors compare by exception type name.

`MockCell` based tests (`test_rendering`, `test_dxf_creation_span`) map to the
`mock_cell` op: Rust has `CellKind::Mock`, a render-counting `CustomCell`
whose `render` only increments a counter; the oracle uses a real `CustomCell`
subclass with the same counter.
Cell identity (`got[2] == should[2]`) has no JSON form; the cell state dump is
compared instead.
"""

from __future__ import annotations

import ezdxf
from ezdxf.addons.tablepainter import (
    CustomCell,
    BorderStyle,
    CellStyle,
    Grid,
    TablePainter,
    VisibilityMap,
)
from ezdxf.enums import MTextEntityAlignment

from ._bridge import assert_parity

BLOCKS = [{"name": "BLK", "attdefs": ["num", "label"]}, {"name": "EMPTY", "attdefs": []}]
SKIP = {"handle", "owner"}


def _new(nrows=3, ncols=3, **kw):
    return {"op": "new", "insert": [0, 0], "nrows": nrows, "ncols": ncols, **kw}


def _case(id, *ops, version="R2010", blocks=BLOCKS):
    return {"id": id, "suite": "tablepainter", "version": version, "blocks": blocks, "ops": list(ops)}


def _grid3():
    ops = [_new()]
    for i in range(3):
        ops.append({"op": "set_col_width", "index": i, "value": 3.0})
        ops.append({"op": "set_row_height", "index": i, "value": 3.0})
    return ops


CASES = [
    _case("init_no_grid", _new(10, 10, default_grid=False), {"op": "get_style", "name": "default"}),
    _case("init_grid", _new(10, 10), {"op": "get_style", "name": "default"}),
    _case(
        "setters",
        _new(10, 10),
        {"op": "set_col_width", "index": 0, "value": 3},
        {"op": "set_row_height", "index": 0, "value": 4},
        {"op": "set_col_width", "index": -1, "value": 7.5},
        {"op": "set_row_height", "index": 10, "value": 1},
        {"op": "state"},
    ),
    _case(
        "cell_index",
        _new(10, 10),
        {"op": "get_cell", "row": 10, "col": 10},
        {"op": "get_cell", "row": -1, "col": 10},
        {"op": "get_cell", "row": 9, "col": 9},
    ),
    _case("default_text_cell", _new(10, 10), {"op": "text_cell", "row": 0, "col": 0, "text": "test"}, {"op": "get_cell", "row": 0, "col": 0}),
    _case(
        "text_cell_span_style",
        _new(10, 10),
        {"op": "text_cell", "row": 8, "col": 8, "text": "test88", "span": [2, 2], "style": "extrastyle"},
        {"op": "text_cell", "row": 1, "col": 1, "text": "zero span", "span": [0, -3]},
        {"op": "text_cell", "row": 10, "col": 0, "text": "oob"},
        {"op": "state"},
    ),
    _case(
        "block_cell",
        _new(10, 10),
        {"op": "block_cell", "row": 1, "col": 1, "block": "EMPTY", "span": [3, 3]},
        {"op": "get_cell", "row": 1, "col": 1},
    ),
    _case("frame", _new(10, 10), {"op": "frame", "row": 0, "col": 0, "width": 10, "height": 2}, {"op": "state"}),
    _case(
        "cell_style",
        _new(10, 10),
        {"op": "new_cell_style", "name": "extra", "kwargs": {"text_color": 199}},
        {"op": "get_style", "name": "extra"},
        {"op": "get_style", "name": "extraextra"},
        {"op": "new_cell_style", "name": "bad", "kwargs": {"xxx": 1}},
        {"op": "set_style_item", "name": "extra", "key": "xxx", "value": 1},
        {"op": "set_style_item", "name": "extra", "key": "text_style", "value": "Arial"},
        {"op": "get_style", "name": "extra"},
    ),
    _case("border_style", _new(10, 10), {"op": "new_border_style", "kwargs": {"color": 1, "status": True, "linetype": "DOT", "priority": 99}}, {"op": "new_border_style", "kwargs": {}}),
    _case(
        "set_border_status_style",
        _new(),
        {"op": "set_border_status", "name": "default", "left": False, "right": True, "top": False, "bottom": True},
        {"op": "get_style", "name": "default"},
        {"op": "set_border_style", "name": "default", "border": {"color": 17}, "left": False, "right": True, "top": False, "bottom": True},
        {"op": "get_style", "name": "default"},
    ),
    _case(
        "visibility_map",
        _new(),
        {"op": "text_cell", "row": 0, "col": 0, "text": "text", "span": [2, 2]},
        {"op": "visible"},
    ),
    _case(
        "visibility_overlap",
        _new(4, 4),
        {"op": "text_cell", "row": 0, "col": 0, "text": "a", "span": [2, 2]},
        {"op": "text_cell", "row": 1, "col": 1, "text": "b", "span": [3, 3]},
        {"op": "text_cell", "row": 3, "col": 0, "text": "c", "span": [1, 4]},
        {"op": "visible"},
    ),
    _case("grid_coords", *_grid3(), {"op": "grid_coords", "row": 1, "col": 1, "span": [1, 1]}),
    _case("grid_coords_span", *_grid3(), {"op": "grid_coords", "row": 0, "col": 0, "span": [2, 2]}),
    _case("grid_coords_beyond", *_grid3(), {"op": "grid_coords", "row": 2, "col": 2, "span": [2, 1]}),
    _case(
        "background_solid",
        *_grid3(),
        {"op": "new_cell_style", "name": "fill", "kwargs": {"bg_color": 17}},
        {"op": "text_cell", "row": 0, "col": 0, "text": "", "style": "fill"},
        {"op": "render", "layout": "L1"},
    ),
    _case("render_empty_grid", *_grid3(), {"op": "render", "layout": "L1"}),
    _case("render_no_grid", _new(2, 2, default_grid=False), {"op": "render", "layout": "L1"}),
    _case(
        "render_texts",
        _new(3, 3, cell_width=4, cell_height=2),
        {"op": "text_cell", "row": 0, "col": 0, "text": "one"},
        {"op": "text_cell", "row": 1, "col": 1, "text": "two\nlines\nhere", "span": [2, 2]},
        {"op": "new_cell_style", "name": "mid", "kwargs": {"align": 5, "rotation": 30, "text_color": 3, "scale_x": 0.8, "char_height": 0.5}},
        {"op": "text_cell", "row": 0, "col": 2, "text": "m1\nm2", "style": "mid"},
        {"op": "new_cell_style", "name": "bot", "kwargs": {"align": 9, "line_spacing": 1.2, "margin_x": 0.3}},
        {"op": "text_cell", "row": 2, "col": 0, "text": "b1\nb2\nb3", "style": "bot"},
        {"op": "new_cell_style", "name": "stk", "kwargs": {"stacked": True, "rotation": 45, "align": 1}},
        {"op": "text_cell", "row": 0, "col": 1, "text": "ab\ncd", "style": "stk"},
        {"op": "render", "layout": "L1"},
    ),
    _case(
        "render_insert_override",
        _new(2, 2),
        {"op": "text_cell", "row": 0, "col": 0, "text": "x"},
        {"op": "render", "layout": "L1", "insert": [10.5, -3.25]},
        {"op": "render", "layout": "L2"},
    ),
    _case(
        "render_frames_borders",
        _new(3, 3),
        {"op": "new_cell_style", "name": "heavy", "kwargs": {}},
        {"op": "set_border_style", "name": "heavy", "border": {"color": 1, "priority": 120, "linetype": "DASHED", "lineweight": 50}, "left": True, "right": True, "top": True, "bottom": True},
        {"op": "frame", "row": 0, "col": 0, "width": 2, "height": 2, "style": "heavy"},
        {"op": "text_cell", "row": 0, "col": 0, "text": "", "span": [2, 2]},
        {"op": "render", "layout": "L1"},
    ),
    _case(
        "render_block_cell",
        _new(2, 2),
        {"op": "new_cell_style", "name": "bs", "kwargs": {"scale_x": 2, "scale_y": 0.5, "rotation": 15, "align": 5}},
        {"op": "block_cell", "row": 0, "col": 0, "block": "BLK", "attribs": {"num": "1", "other": "x"}, "style": "bs"},
        {"op": "block_cell", "row": 1, "col": 1, "block": "EMPTY"},
        {"op": "render", "layout": "L1"},
    ),
    _case("render_block_missing", _new(1, 1), {"op": "block_cell", "row": 0, "col": 0, "block": "NOPE"}, {"op": "render", "layout": "L1"}),
    _case(
        "span_beyond_table_borders",
        _new(),
        {"op": "text_cell", "row": 0, "col": 2, "text": "ERROR", "span": [1, 2]},
        {"op": "render", "layout": "L1"},
        {"op": "text_cell", "row": 2, "col": 0, "text": "ERROR", "span": [2, 1]},
        {"op": "render", "layout": "L1"},
    ),
    _case("render_missing_style", _new(1, 1), {"op": "text_cell", "row": 0, "col": 0, "text": "x", "style": "nostyle"}, {"op": "render", "layout": "L1"}),
    _case("render_r12", _new(2, 2), {"op": "text_cell", "row": 0, "col": 0, "text": "a\nb"}, {"op": "render", "layout": "L1"}, version="R12"),
]


class MockCell(CustomCell):
    counter = 0

    def render(self, layout, coords, layer):
        MockCell.counter += 1


def _mock_cases():
    full = [{"op": "mock_cell", "row": r, "col": c} for r in range(3) for c in range(3)]
    return [
        _case("mock_rendering", _new(), {"op": "mock_reset"}, *full, {"op": "render", "layout": "L1"}, {"op": "mock_counter"}),
        _case(
            "mock_span",
            _new(),
            {"op": "mock_reset"},
            *full,
            {"op": "mock_cell", "row": 0, "col": 0, "span": [2, 2]},
            {"op": "render", "layout": "L1"},
            {"op": "mock_counter"},
        ),
    ]


CASES += _mock_cases()


def _plain(v):
    if isinstance(v, (list, tuple)):
        return [_plain(x) for x in v]
    if hasattr(v, "xyz"):
        return [float(x) for x in v.xyz]
    if isinstance(v, dict):
        return {k: _plain(x) for k, x in v.items()}
    return v


def _dump_entity(e):
    return {
        "type": e.dxftype(),
        "attribs": {k: _plain(v) for k, v in e.dxfattribs().items() if k not in SKIP},
    }


def _dump_layout(layout):
    out = []
    for e in layout:
        d = _dump_entity(e)
        if e.dxftype() == "INSERT" and e.attribs:
            d["attribs_list"] = [_dump_entity(a) for a in e.attribs]
        out.append(d)
    return out


def _style_json(s):
    def border(b):
        return {"status": b.status, "color": b.color, "linetype": b.linetype, "lineweight": b.lineweight, "priority": b.priority}

    return {
        "text_style": s.text_style, "char_height": s.char_height, "line_spacing": s.line_spacing,
        "scale_x": s.scale_x, "scale_y": s.scale_y, "text_color": s.text_color,
        "rotation": s.rotation, "stacked": s.stacked, "align": int(s.align),
        "margin_x": s.margin_x, "margin_y": s.margin_y, "bg_color": s.bg_color,
        "left": border(s.left), "top": border(s.top), "right": border(s.right), "bottom": border(s.bottom),
    }


def _cell_json(c):
    d = {"span": list(c.span), "style": c.stylename}
    cls = type(c).__name__
    if cls == "TextCell":
        d.update(kind="text", text=c.text)
    elif cls == "BlockCell":
        d.update(kind="block", block=c.block_name, attribs=[[k, v] for k, v in c.attribs.items()])
    else:
        d["kind"] = "cell"
    return d


def _state(t):
    return {
        "col_widths": t.col_widths, "row_heights": t.row_heights,
        "table_width": t.table_width, "table_height": t.table_height,
        "cells": {f"{r},{c}": _cell_json(cell) for (r, c), cell in sorted(t._cells.items())},
        "styles": {k: _style_json(s) for k, s in sorted(t.styles.items())},
        "frames": [{"pos": list(f.pos), "span": list(f.span), "style": f.stylename} for f in t.frames],
    }


def _op(doc, t, op):
    name = op["op"]
    style = op.get("style", "default")
    span = tuple(op["span"]) if op.get("span") else (1, 1)
    row, col = op.get("row", 0), op.get("col", 0)
    if name == "new":
        return TablePainter(
            tuple(op["insert"]), op["nrows"], op["ncols"],
            cell_width=op.get("cell_width", 2.5), cell_height=op.get("cell_height", 1.0),
            default_grid=op.get("default_grid", True),
        ), None
    if name == "set_col_width":
        t.set_col_width(op["index"], op["value"])
    elif name == "set_row_height":
        t.set_row_height(op["index"], op["value"])
    elif name == "text_cell":
        t.text_cell(row, col, op["text"], span=span, style=style)
    elif name == "block_cell":
        block = doc.blocks.get(op["block"]) if op["block"] in doc.blocks else type("B", (), {"name": op["block"]})
        t.block_cell(row, col, block, span=span, attribs=op.get("attribs"), style=style)
    elif name == "mock_cell":
        t.set_cell(row, col, MockCell(t, style, span))
    elif name == "mock_reset":
        MockCell.counter = 0
    elif name == "mock_counter":
        return t, MockCell.counter
    elif name == "frame":
        t.frame(row, col, width=op.get("width", 1), height=op.get("height", 1), style=style)
    elif name == "new_cell_style":
        t.new_cell_style(op["name"], **{k: (MTextEntityAlignment(v) if k == "align" else v) for k, v in op["kwargs"].items()})
    elif name == "get_cell":
        return t, _cell_json(t.get_cell(row, col))
    elif name == "get_style":
        return t, _style_json(t.get_cell_style(op["name"]))
    elif name == "set_style_item":
        t.get_cell_style(op["name"])[op["key"]] = op["value"]
    elif name == "set_border_status":
        t.get_cell_style(op["name"]).set_border_status(op["left"], op["right"], op["top"], op["bottom"])
    elif name == "set_border_style":
        b = BorderStyle()
        for k, v in op["border"].items():
            setattr(b, k, v)
        t.get_cell_style(op["name"]).set_border_style(b, op["left"], op["right"], op["top"], op["bottom"])
    elif name == "new_border_style":
        b = t.new_border_style(**op["kwargs"])
        return t, {"status": b.status, "color": b.color, "linetype": b.linetype, "lineweight": b.lineweight, "priority": b.priority}
    elif name == "visible":
        return t, [list(x) for x in VisibilityMap(t)]
    elif name == "grid_coords":
        return t, list(Grid(t).cell_coords(row, col, span))
    elif name == "state":
        return t, _state(t)
    elif name == "render":
        layout = doc.blocks.get(op["layout"]) if op["layout"] in doc.blocks else doc.blocks.new(op["layout"])
        t.render(layout, insert=op.get("insert"))
        return t, _dump_layout(layout)
    else:
        raise AssertionError(name)
    return t, None


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    for blk in case["blocks"]:
        b = doc.blocks.new(blk["name"])
        for tag in blk["attdefs"]:
            b.add_attdef(tag)
    table = None
    out = []
    for op in case["ops"]:
        try:
            table, value = _op(doc, table, op)
        except Exception as e:  # noqa: BLE001 - error type name crosses the bridge
            out.append({"error": type(e).__name__})
            continue
        out.append(value)
    return {"ok": out}


def test_802_tablepainter(tmp_path):
    assert_parity(CASES, oracle_case, tmp_path, pkg="dxf-addons3", bin="addons3_runner")
