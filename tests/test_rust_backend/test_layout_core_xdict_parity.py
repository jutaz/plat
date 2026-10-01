# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_418_copy_entities (extension dict copies), test_313 redraw
order, test_311 foreign entities. Reuses the op-script oracle of
`test_layout_core_entities_parity`."""

from __future__ import annotations

from .test_layout_core_entities_parity import MSP, PSP, at, case, new, on, run, step


def test_418_copy_with_extension_dict(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "new_xdict"),
        at("$l", "xdict_add", name="Test", kind="placeholder", **{"as": "ph"}),
        at("$l", "xdict_add", name="Rec", kind="xrecord"),
        at("$l", "entity"),
        step("objects"),
        step("copy_to_layout", handle="$l", target=PSP, **{"as": "c"}),
        at("$c", "entity"),
        step("objects"),
        step("duplicate", handle="$l", **{"as": "d"}),
        at("$d", "entity"),
        step("objects"),
        on(MSP, "export", version="AC1015"),
        on(PSP, "export", version="AC1015"),
        on(MSP, "delete", handle="$d"),
        step("objects"),
        step("db_len"),
        step("state"),
    ]
    run([case("xdict-copy", new("AC1015", "1000"), *steps)], tmp_path)


def test_418_copy_polyline_with_xdict(tmp_path):
    pts = [[0, 0, 0], [1, 2, 3], [4, 5, 6]]
    steps = [
        on(MSP, "add_polyline3d", a=pts, **{"as": "p"}),
        at("$p", "new_xdict"),
        at("$p", "xdict_add", name="K", kind="placeholder"),
        step("duplicate", handle="$p", **{"as": "p2"}),
        at("$p2", "entity"),
        step("objects"),
        at("$l", "new_xdict"),  # KeyError: unknown name
        at("$p", "xdict_add", name="K2", kind="xrecord"),
        step("state"),
    ]
    run([case("xdict-copy-polyline", new("AC1015", "1000"), *steps)], tmp_path)


def test_313_redraw_order(tmp_path):
    steps = [
        on(MSP, "get_redraw_order"),
        on(MSP, "add_point", a=[0, 0], **{"as": "p1"}),
        on(MSP, "add_point", a=[0, 0], **{"as": "p2"}),
        on(MSP, "add_point", a=[0, 0], **{"as": "p3"}),
        on(MSP, "get_redraw_order"),
        on(MSP, "set_redraw_order", pairs=[["$p1", "F"], ["$p2", "E"], ["$p3", "D"]]),
        on(MSP, "get_redraw_order"),
        on(MSP, "get_redraw_order"),
        step("objects"),
        on(MSP, "set_redraw_order", pairs=[["$p1", "A"], ["$p1", "B"], ["$p3", "0"]]),  # replaces the table
        on(MSP, "get_redraw_order"),
        on(MSP, "set_redraw_order", pairs=[]),
        on(MSP, "get_redraw_order"),
        on(PSP, "get_redraw_order"),
        on(PSP, "set_redraw_order", pairs=[["$p2", "$p1"]]),
        on(PSP, "get_redraw_order"),
        on(MSP, "get_redraw_order"),
        step("new_block", name="B1"),
        on("B1", "set_redraw_order", pairs=[["1", "2"]]),
        on("B1", "get_redraw_order"),
        on("NoBlock", "set_redraw_order", pairs=[]),
        step("objects"),
        step("state"),
    ]
    run([case("redraw-order", new("AC1015", "1000"), *steps)], tmp_path)


def foreign_world(layer_lt=True):
    pts = [[0, 0], [1, 1], [2, 2]]
    steps = [
        step("new_world_b", version="AC1015", seed="2000"),
        step("new_linetype", name="EXTRA_LT", world="b"),
        on(MSP, "add_line", a=[0, 0], b=[1, 0], dxfattribs={"linetype": "EXTRA_LT", "layer": "EXTRA_LAYER"}, world="b", **{"as": "line"}),
        on(MSP, "add_text", a="Text", dxfattribs={"layer": "EXTRA_LAYER", "style": "EXTRA_STYLE"}, world="b", **{"as": "text"}),
        on(MSP, "add_polyline2d", a=pts, dxfattribs={"linetype": "EXTRA_LT"}, world="b", **{"as": "poly"}),
        on(MSP, "add_blockref", a="B", b=[0, 0], world="b", **{"as": "ins"}),
        on(MSP, "add_circle", a=[0, 0], b=1, world="b", **{"as": "circle"}),
    ]
    for _ in range(10):  # for different handles
        steps.append(step("db_len"))
    return steps


def test_311_add_foreign_entity(tmp_path):
    steps = foreign_world() + [
        on(MSP, "add_foreign_entity", handle="$line", src="b", **{"as": "l2"}),  # copy, linetype reset
        on(MSP, "len"),
        on(MSP, "add_foreign_entity", handle="$text", src="b", copy=False, **{"as": "t2"}),  # moved
        on(MSP, "len"),
        on(MSP, "handles", world="b"),
        at("$t2", "entity"),  # the moved entity is the same Python object
        on(PSP, "add_foreign_entity", handle="$poly", src="b", **{"as": "p2"}),
        on(PSP, "add_foreign_entity", handle="$poly", src="b", copy=False, **{"as": "p3"}),
        on(MSP, "handles", world="b"),
        on(MSP, "add_foreign_entity", handle="$ins", src="b"),  # DXFTypeError
        on(MSP, "add_foreign_entity", handle="$l2", src="a"),  # DXFValueError
        on(MSP, "add_foreign_entity", handle="$ins", src="a"),  # DXFTypeError first
        step("new_linetype", name="EXTRA_LT"),
        on(MSP, "add_foreign_entity", handle="$circle", src="b", **{"as": "c2"}),
        on(MSP, "add_foreign_entity", handle="$line", src="b", **{"as": "l3"}),  # linetype is known now
        on(MSP, "add_foreign_entity", handle="$text", src="b", copy=False),  # virtual: already unbound
        on(MSP, "add_foreign_entity", handle="$nope", src="b"),
        step("db_len"),
        step("db_len", world="b"),
        step("state"),
        step("state", world="b"),
    ]
    run([case("foreign", new("AC1015", "1000"), *steps)], tmp_path)
