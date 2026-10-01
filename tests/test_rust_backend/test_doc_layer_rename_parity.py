# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_412 (`Layer.rename`) on the layout op-script runner."""

from __future__ import annotations

from .test_layout_core_entities_parity import MSP, at, new, on, run, step, case


def test_412_rename_layer(tmp_path):
    steps = [
        step("new_layer", name="test"),
        on(MSP, "add_text", a="A", dxfattribs={"layer": "test"}, **{"as": "t"}),
        step("new_block", name="TEST"),
        on("TEST", "add_text", a="A", dxfattribs={"layer": "TEST"}, **{"as": "b"}),
        on("TEST", "add_text", a="B", dxfattribs={"layer": "TeSt"}, **{"as": "c"}),
        step("rename_layer", name="test", new="XYZ"),
        step("layer_names"),
        at("$t", "entity"),
        at("$b", "entity"),
        at("$c", "entity"),
        step("state"),
    ]
    run([case("rename", new("AC1015", "1000"), *steps)], tmp_path)


def test_412_rename_layer_errors(tmp_path):
    steps = [
        step("new_layer", name="test"),
        step("new_layer", name="DEFPOINTS"),
        step("rename_layer", name="test", new="XXX*"),
        step("rename_layer", name="test", new="test"),
        step("rename_layer", name="test", new="TEST"),
        step("rename_layer", name="0", new="test"),
        step("rename_layer", name="DEFPOINTS", new="test"),
        step("rename_layer", name="nolayer", new="x"),
        step("rename_layer", name="test", new="ok"),
        step("layer_names"),
    ]
    run([case("rename-errors", new("AC1015", "1000"), *steps)], tmp_path)
