# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_302 / test_303 block references with attributes
(`add_auto_blockref`, `add_auto_attribs`, `place`, `grid`, `get_attrib*`,
`has_attdef`, `get_attdef*`)."""

from __future__ import annotations

from .test_layout_core_entities_parity import MSP, PSP, at, case, new, on, run, step


def block_with_attdefs(name="BLK"):
    return [
        step("new_block", name=name),
        on(name, "add_attdef", a="TAG1", b=[1, 2], c="default1", **{"as": "d1"}),
        on(name, "add_attdef", a="TAG2", b=[3, 4], c="d2", dxfattribs={"flags": 2}, **{"as": "d2"}),
        on(name, "add_attdef", a="TAG3", b=[0, 0], c="x", dxfattribs={"layer": "L1", "color": 3}, height=2.5, rotation=30.0),
        on(name, "add_line", a=[0, 0], b=[1, 1]),
    ]


def test_303_attdef_queries(tmp_path):
    steps = [
        *block_with_attdefs(),
        on("BLK", "has_attdef", tag="TAG1"),
        on("BLK", "has_attdef", tag="NOPE"),
        on("BLK", "get_attdef", tag="TAG2"),
        on("BLK", "get_attdef", tag="NOPE"),
        on("BLK", "get_attdef_text", tag="TAG1"),
        on("BLK", "get_attdef_text", tag="NOPE"),
        on("BLK", "get_attdef_text", tag="NOPE", default="dflt"),
        on("BLK", "attdefs"),
        on(MSP, "attdefs"),
        on(MSP, "has_attdef", tag="TAG1"),
        on("BLK", "delete", handle="$d1"),
        on("BLK", "has_attdef", tag="TAG1"),
        on("BLK", "attdefs"),
        step("state"),
    ]
    run([case("attdef-queries", new("AC1015", "1000"), *steps)], tmp_path)


def test_303_add_auto_blockref(tmp_path):
    steps = [
        *block_with_attdefs(),
        on(MSP, "add_auto_blockref", a="BLK", b=[5, 5], values={"TAG1": "v1", "TAG3": "v3"}, **{"as": "i"}),
        on(MSP, "len"),
        at("$i", "entity"),
        on("*U1", "handles"),
        on("*U1", "len"),
        step("layout_view", layout="*U1"),
        step("entity", handle="@*U1"),
        at("$i", "attribs_follow"),
        on(MSP, "add_auto_blockref", a="BLK", b=[1, 1, 1], values={}, dxfattribs={"layer": "X", "xscale": 2.0}, **{"as": "j"}),
        at("$j", "entity"),
        on(PSP, "add_auto_blockref", a="BLK", b=[0, 0], values={"TAG2": "p"}),
        on("*U2", "export", version="AC1015"),
        on(MSP, "export", version="AC1015"),
        on(MSP, "export", version="AC1032"),
        step("state"),
    ]
    run([case("auto-blockref", new("AC1015", "1000"), *steps)], tmp_path)


def test_303_add_auto_blockref_errors(tmp_path):
    steps = [
        *block_with_attdefs(),
        on(MSP, "add_auto_blockref", a=1, b=[0, 0], values={}),
        on(MSP, "add_auto_blockref", a="MISSING", b=[0, 0], values={}),
        on(MSP, "add_auto_blockref", a="BLK", b="x", values={}),
        on(MSP, "add_auto_blockref", a="BLK", b=[0, 0], values={"TAG1": "ok"}, **{"as": "i"}),
        step("new_block", name="NOTAG"),
        on("NOTAG", "add", type="ATTDEF", dxfattribs={"insert": [0, 0]}),
        on(MSP, "add_auto_blockref", a="NOTAG", b=[0, 0], values={}),
        step("new_block", name="NOINS"),
        on("NOINS", "add", type="ATTDEF", dxfattribs={"tag": "T"}),
        on(MSP, "add_auto_blockref", a="NOINS", b=[0, 0], values={}),
        step("new_block", name="EMPTY"),
        on(MSP, "add_auto_blockref", a="EMPTY", b=[0, 0], values={}, **{"as": "e"}),
        on(MSP, "len"),
        step("db_len"),
        step("state"),
    ]
    run([case("auto-blockref-errors", new("AC1015", "1000"), *steps)], tmp_path)


def test_303_add_auto_attribs(tmp_path):
    steps = [
        *block_with_attdefs(),
        on(MSP, "add_blockref", a="BLK", b=[10, 20], **{"as": "i"}),
        at("$i", "add_auto_attribs", values={"TAG1": "one", "TAG2": "two"}),
        at("$i", "attribs_follow"),
        at("$i", "entity"),
        at("$i#0", "entity"),
        at("$i#1", "entity"),
        at("$i#2", "entity"),
        on(MSP, "add_blockref", a="BLK", b=[1, 2, 3], dxfattribs={"xscale": 2.0, "yscale": 2.0, "zscale": 2.0, "rotation": 90.0}, **{"as": "r"}),
        at("$r", "add_auto_attribs", values={"TAG3": "rot"}),
        at("$r#0", "entity"),
        at("$r#2", "entity"),
        on(MSP, "add_blockref", a="BLK", b=[0, 0], dxfattribs={"xscale": 2.0, "yscale": 2.0, "zscale": 1.0}, **{"as": "u"}),
        at("$u", "add_auto_attribs", values={}),
        at("$u#1", "entity"),
        on(MSP, "add_blockref", a="NOBLK", b=[0, 0], **{"as": "n"}),
        at("$n", "add_auto_attribs", values={"TAG1": "z"}),
        at("$n", "attribs_follow"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "add_auto_attribs", values={}),
        at("$i", "add_auto_attribs", values={"TAG1": "again"}),
        at("$i", "entity"),
        on(MSP, "export", version="AC1015"),
        step("state"),
    ]
    run([case("auto-attribs", new("AC1015", "1000"), *steps)], tmp_path)


def test_303_add_auto_attribs_skips_incomplete(tmp_path):
    steps = [
        step("new_block", name="B"),
        on("B", "add", type="ATTDEF", dxfattribs={"insert": [0, 0]}),
        on("B", "add", type="ATTDEF", dxfattribs={"tag": "T"}),
        on("B", "add_attdef", a="OK", b=[1, 1], c="t"),
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "add_auto_attribs", values={"OK": "v"}),
        at("$i", "attribs_follow"),
        at("$i#0", "entity"),
        step("state"),
    ]
    run([case("auto-attribs-skip", new("AC1015", "1000"), *steps)], tmp_path)


def test_302_place(tmp_path):
    steps = [
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "place", insert=[1, 2, 3]),
        at("$i", "entity"),
        at("$i", "place", scale=[2, 3, 4], rotation=45.0),
        at("$i", "entity"),
        at("$i", "place"),
        at("$i", "place", insert=[7, 8]),
        at("$i", "place", scale=[1, 2]),
        at("$i", "place", scale=5),
        at("$i", "place", insert="bad"),
        at("$i", "place", rotation="bad"),
        at("$i", "place", insert=[9, 9, 9], scale=[1, 1]),
        at("$i", "entity"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "place", insert=[1, 1]),
        step("state"),
    ]
    run([case("place", new("AC1015", "1000"), *steps)], tmp_path)


def test_302_grid(tmp_path):
    steps = [
        on(MSP, "add_blockref", a="B", b=[0, 0], **{"as": "i"}),
        at("$i", "grid"),
        at("$i", "entity"),
        at("$i", "grid", size=[3, 4], spacing=[2.5, 5]),
        at("$i", "entity"),
        at("$i", "grid", size=[2, 2, 2]),
        at("$i", "grid", size=[1]),
        at("$i", "grid", size=[5, 5], spacing=[1]),
        at("$i", "entity"),
        at("$i", "grid", size=[0, 1]),
        at("$i", "grid", size=7),
        at("$i", "entity"),
        on(MSP, "export", version="AC1015"),
        step("state"),
    ]
    run([case("grid", new("AC1015", "1000"), *steps)], tmp_path)


def test_302_get_attrib(tmp_path):
    steps = [
        *block_with_attdefs(),
        on(MSP, "add_blockref", a="BLK", b=[0, 0], **{"as": "i"}),
        at("$i", "add_attrib", tag="TAG1", text="t1", insert=[0, 1], **{"as": "a1"}),
        at("$i", "add_attrib", tag="OTHER", text="t2", **{"as": "a2"}),
        at("$i", "get_attrib", tag="TAG1"),
        at("$i", "get_attrib", tag="OTHER"),
        at("$i", "get_attrib", tag="NOPE"),
        at("$i", "get_attrib", tag="TAG2"),
        at("$i", "get_attrib", tag="TAG2", search_const=True),
        at("$i", "get_attrib", tag="TAG1", search_const=True),
        at("$i", "get_attrib", tag="TAG3", search_const=True),
        at("$i", "get_attrib_text", tag="TAG1"),
        at("$i", "get_attrib_text", tag="NOPE"),
        at("$i", "get_attrib_text", tag="NOPE", default="dflt"),
        at("$i", "get_attrib_text", tag="TAG2", default="dflt"),
        at("$i", "get_attrib_text", tag="TAG2", default="dflt", search_const=True),
        at("$i", "has_attrib", tag="TAG2"),
        at("$i", "has_attrib", tag="TAG2", search_const=True),
        on(MSP, "add_blockref", a="NOBLK", b=[0, 0], **{"as": "n"}),
        at("$n", "get_attrib", tag="X"),
        at("$n", "get_attrib", tag="X", search_const=True),
        at("$n", "has_attrib", tag="X", search_const=True),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "get_attrib", tag="X"),
        at("$l", "get_attrib_text", tag="X"),
        step("state"),
    ]
    run([case("get-attrib", new("AC1015", "1000"), *steps)], tmp_path)


ALIEN_ENTITY = "0\nPOINT\n100\nAcDbEntity\n8\n0\n100\nAcDbPoint\n10\n0.0\n20\n0.0\n30\n0.0\n"
ALIEN_NO_ENTITY = "0\nACAD_THING\n100\nAcDbThing\n70\n3\n"
ALIEN_FOREIGN_HANDLE = "0\nACAD_THING\n5\nABC\n330\n1F\n100\nAcDbEntity\n8\n0\n"
ALIEN_APPDATA = (
    "0\nACAD_TABLE\n102\n{ACAD_REACTORS\n330\nAB2\n102\n}\n"
    "100\nAcDbEntity\n8\nL\n67\n1\n100\nAcDbBlockReference\n2\nBLK\n"
)


def test_301_tag_storage(tmp_path):
    steps = [
        on(MSP, "len"),
        step("add_tag_storage", text=ALIEN_ENTITY, **{"as": "alien"}),
        at("$alien", "entity"),
        on(MSP, "add_existing", handle="$alien"),
        at("$alien", "entity"),
        on(MSP, "len"),
        on(MSP, "handles"),
        on(MSP, "unlink", handle="$alien"),
        on(MSP, "len"),
        at("$alien", "alive"),
        at("$alien", "entity"),
        on(MSP, "unlink", handle="$alien"),
        on(PSP, "add_existing", handle="$alien"),
        at("$alien", "entity"),
        on(PSP, "delete", handle="$alien"),
        at("$alien", "alive"),
        on(PSP, "len"),
        at("$alien", "entity"),
        step("db_len"),
        step("purge"),
        step("db_len"),
        step("state"),
    ]
    run([case("tag-storage", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_tag_storage_delete(tmp_path):
    steps = [
        step("add_tag_storage", text=ALIEN_ENTITY, **{"as": "alien"}),
        on(MSP, "add_existing", handle="$alien"),
        on(MSP, "delete", handle="$alien"),
        on(MSP, "len"),
        at("$alien", "alive"),
        on(MSP, "delete", handle="$alien"),
        step("state"),
    ]
    run([case("tag-storage-delete", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_cannot_add_invalid_dxf_objects(tmp_path):
    steps = [
        step("add_tag_storage", **{"as": "empty"}),
        on(MSP, "add_existing", handle="$empty"),
        at("$empty", "entity"),
        step("add_tag_storage", text=ALIEN_NO_ENTITY, **{"as": "obj"}),
        on(MSP, "add_existing", handle="$obj"),
        at("$obj", "entity"),
        step("add_tag_storage", text=ALIEN_APPDATA, **{"as": "gfx"}),
        on(PSP, "add_existing", handle="$gfx"),
        at("$gfx", "entity"),
        on(PSP, "len"),
        on(MSP, "len"),
        step("add_tag_storage", text=ALIEN_FOREIGN_HANDLE, **{"as": "foreign"}),
        on(MSP, "add_existing", handle="$foreign"),
        step("db_len"),
        step("state"),
    ]
    run([case("tag-storage-invalid", new("AC1015", "1000"), *steps)], tmp_path)


def test_300_units(tmp_path):
    steps = [
        on(MSP, "units"),
        on(MSP, "set_units", value=6),
        on(MSP, "units"),
        on(MSP, "set_units", value=0),
        on(MSP, "units"),
        on(PSP, "set_units", value=4),
        on(PSP, "units"),
        on(MSP, "set_units", value=9999),
        on(MSP, "set_units", value="x"),
        on(MSP, "units"),
        step("new_block", name="B"),
        on("B", "units"),
        on("B", "set_units", value=1),
        on("B", "units"),
        step("entity", handle="@B"),
        step("state"),
    ]
    run([case("units", new("AC1015", "1000"), *steps)], tmp_path)


def test_300_get_layout_for_entity(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "m"}),
        on(PSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "p"}),
        step("new_block", name="B"),
        on("B", "add_line", a=[0, 0], b=[1, 1], **{"as": "b"}),
        step("layout_for_entity", handle="$m"),
        step("layout_for_entity", handle="$p"),
        step("layout_for_entity", handle="$b"),
        on(MSP, "unlink", handle="$m"),
        step("layout_for_entity", handle="$m"),
        on(MSP, "add_polyline2d", a=[[0, 0], [1, 1]], **{"as": "pl"}),
        step("layout_for_entity", handle="$pl#0"),
        step("layout_for_entity", handle="@B"),
        step("state"),
    ]
    run([case("layout-for-entity", new("AC1015", "1000"), *steps)], tmp_path)


def test_300_dxfattribs_checks(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "entity"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "InvalidName*"}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"color": 300}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"unknown_attr": 1}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "lay_lines", "linetype": "DASHED", "lineweight": 25}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"extrusion": [0, 0, 0]}),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"paperspace": 1}),
        on(MSP, "len"),
        step("db_len"),
        step("state"),
    ]
    run([case("dxfattribs-checks", new("AC1015", "1000"), *steps)], tmp_path)
