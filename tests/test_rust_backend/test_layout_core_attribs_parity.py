# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_302 / test_303 gaps (attrib flags, ATTDEF creation)."""

from __future__ import annotations

from .test_layout_core_entities_parity import MSP, PSP, at, case, new, on, run, step


def test_302_attrib_flags(tmp_path):
    steps = [
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "add_attrib", tag="T1", text="a", dxfattribs={"flags": 1}, **{"as": "a1"}),
        at("$i", "add_attrib", tag="T2", text="b", dxfattribs={"flags": 2 | 4 | 8}, **{"as": "a2"}),
        at("$i", "add_attrib", tag="T3", text="c", dxfattribs={"layer": "L", "color": 3, "height": 2.5}),
        at("$i", "add_attrib", tag="T4", text="d", insert=[1, 2], dxfattribs={"rotation": 45.0}),
        at("$a1", "entity"),
        at("$a2", "entity"),
        at("$i", "entity"),
        at("$i", "has_attrib", tag="T3"),
        at("$i", "delete_attrib", tag="T2"),
        at("$i", "has_attrib", tag="T2"),
        at("$i", "add_attrib", tag="T2", text="again"),
        on(MSP, "export", version="AC1015"),
        on(MSP, "export", version="AC1032"),
        on(MSP, "delete", handle="$i"),
        at("$a1", "alive"),
        at("$i", "add_attrib", tag="Z", text="z"),
        step("state"),
    ]
    run([case("attrib-flags", new("AC1015", "1000"), *steps)], tmp_path)


def test_303_attdef(tmp_path):
    steps = [
        on(MSP, "add", type="ATTDEF", dxfattribs={"tag": "T", "text": "x", "insert": [0, 0]}, **{"as": "d"}),
        at("$d", "entity"),
        on(MSP, "add_attdef", a="TAG", b=[1, 1], **{"as": "d2"}),
        on(MSP, "add_attdef", a="TAG", b=[1, 1], c="prompt", dxfattribs={"layer": "X"}),
        on(MSP, "len"),
        on(MSP, "export", version="AC1015"),
        on(PSP, "add_attdef", a="TAG"),
        step("state"),
    ]
    run([case("attdef", new("AC1015", "1000"), *steps)], tmp_path)
