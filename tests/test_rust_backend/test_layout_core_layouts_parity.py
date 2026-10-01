# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_300 (non-query parts), test_301 gaps, test_304 (EntitySpace
semantics as seen through a layout), test_305/306 edge cases.

Reuses the op-script oracle of `test_layout_core_entities_parity`.
"""

from __future__ import annotations

import pytest

from .test_layout_core_entities_parity import MSP, PSP, PTS, at, case, f, new, on, run, step


@pytest.mark.parametrize("version", ["AC1009", "AC1015", "AC1032"])
def test_300_layout_basics(tmp_path, version):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "m"}),
        on(PSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "p"}),
        at("$m", "entity"),
        at("$p", "entity"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "InvalidName*"}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "Ok", "color": 7, "linetype": "DASHED"}),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"extrusion": [0, 0, -1]}),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"paperspace": 1}),
        on(MSP, "len"),
        on(PSP, "len"),
        on(MSP, "handles"),
        on(MSP, "delete", handle="$m"),
        on(MSP, "len"),
        on(MSP, "handles"),
        on(PSP, "delete", handle="$m"),
        on(PSP, "delete", handle="$p"),
        on(PSP, "len"),
        on(PSP, "handles"),
        on(MSP, "delete_all"),
        on(MSP, "len"),
        on(MSP, "handles"),
        step("db_len"),
        step("purge"),
        step("db_len"),
        on(MSP, "add_point", a=[1, 1]),
        on(MSP, "len"),
        step("state"),
    ]
    run([case(f"basics-{version}", new(version, "1000"), *steps)], tmp_path)


def test_304_space_semantics(tmp_path):
    # len() counts destroyed entities until purge; membership by identity
    steps = [
        on(MSP, "add_point", a=[1, 1], **{"as": "a"}),
        on(MSP, "add_point", a=[2, 2], **{"as": "b"}),
        on(MSP, "add_point", a=[3, 3], **{"as": "c"}),
        on(MSP, "len"),
        on(MSP, "contains", handle="$a"),
        on(MSP, "delete", handle="$b"),
        on(MSP, "len"),
        on(MSP, "contains", handle="$b"),
        on(MSP, "handles"),
        step("purge"),
        on(MSP, "len"),
        on(MSP, "unlink", handle="$a"),
        on(MSP, "contains", handle="$a"),
        on(MSP, "add_existing", handle="$a"),
        on(MSP, "add_existing", handle="$a"),  # twice: duplicate in the space
        on(MSP, "len"),
        on(MSP, "handles"),
        on(MSP, "unlink", handle="$a"),
        on(MSP, "len"),
        on(MSP, "handles"),
        on(MSP, "delete_all"),
        on(MSP, "len"),
        step("state"),
    ]
    run([case("space", new("AC1015", "1000"), *steps)], tmp_path)


def test_305_copy_move_edges(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "add_attrib", tag="T", text="x"),
        step("copy_to_layout", handle="$l", target=PSP, **{"as": "l2"}),
        at("$l2", "entity"),
        step("entity_move", handle="$i", target=PSP),
        at("$i", "entity"),
        at("$i#0", "entity"),
        at("$i#s", "entity"),
        on(MSP, "len"),
        on(PSP, "len"),
        step("entity_move", handle="$i", target=MSP),
        at("$i#0", "entity"),
        on(MSP, "delete", handle="$l"),
        step("entity_move", handle="$l", target=PSP),
        step("copy_to_layout", handle="$l", target=PSP),
        step("duplicate", handle="$l"),
        step("move", layout=MSP, handle="$l2", target=PSP),
        step("move", layout=PSP, handle="$l2", target=PSP),
        step("move", layout=PSP, handle="$l2", target=MSP),
        step("state"),
    ]
    run([case("copy-move-edges", new("AC1015", "1000"), *steps)], tmp_path)


def test_306_duplicate_dead_and_nested(tmp_path):
    steps = [
        on(MSP, "add_polyline2d", a=[[0, 0], [1, 1]], **{"as": "p"}),
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "add_attrib", tag="T", text="x"),
        step("duplicate", handle="$i#0"),
        step("duplicate", handle="$p#s"),
        step("duplicate", handle="$i#s"),
        on(MSP, "delete", handle="$p"),
        step("duplicate", handle="$p"),
        step("db_len"),
        step("state"),
    ]
    run([case("duplicate-edges", new("AC1015", "1000"), *steps)], tmp_path)
