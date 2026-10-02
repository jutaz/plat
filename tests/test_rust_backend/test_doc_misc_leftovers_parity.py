# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.new() versions (test_421), load round trip (test_420), safe
block deletion (test_406) and the OBJECTS section audit (test_408).
Python is the oracle.

Not ported: test_423 (ProE_AC1018.dxf is an external file that is not part of
the repository, EZDXF_TEST_FILES is empty); test_301 post_bind_hook (needs a
user defined DXFGraphic subclass, which has no Rust analogue).
"""
from __future__ import annotations

import pytest
import ezdxf
from ezdxf.sections.blocks import BlocksSection  # noqa: F401

from ._bridge import run_rust_runner


def run(cases, tmp_path):
    return run_rust_runner(cases, tmp_path, "dxf-doc", "misc_doc2_runner")


def ok(v=None):
    return {"ok": v}


VERSIONS = ["R12", "R2000", "R2004", "R2007", "R2010", "R2013", "R2018"]
BAD = ["R13", "R14", "XYZ", "AC1012", "AC1013", "AC1014"]


def test_new_versions(tmp_path):
    cases = [{"id": v, "version": v, "steps": [{"op": "dxfversion"}]} for v in VERSIONS + BAD]
    got = run(cases, tmp_path)
    for v in VERSIONS:
        assert got[v] == ok([ok(ezdxf.new(v).dxfversion)])
    for v in BAD:
        with pytest.raises(ezdxf.const.DXFVersionError):
            ezdxf.new(v)
        assert got[v] == {"error": "DXFVersionError"}


@pytest.mark.parametrize("target", ["R12", "R2000"])
def test_load_dxf(target, tmp_path):
    doc = ezdxf.new()
    doc.modelspace().add_line((0, 0), (1, 0))
    doc.layout().add_circle((0, 0), 1)
    doc.dxfversion = target
    path = tmp_path / "t.dxf"
    doc.saveas(path)
    loaded = ezdxf.readfile(path)
    want = {
        "msp": [e.dxftype() for e in loaded.modelspace()],
        "psp": [e.dxftype() for e in loaded.layout()],
    }
    got = run([{"id": "x", "version": "R2013", "steps": [{"op": "roundtrip", "to": target}]}], tmp_path)
    assert got["x"] == ok([ok(want)])


def block_doc():
    doc = ezdxf.new()
    doc.blocks.new("_ARCHTICK")
    doc.blocks.new("_OPEN30")
    return doc


def err(exc):
    return {"error": type(exc).__name__}


def py_delete(doc, name, safe):
    try:
        doc.blocks.delete_block(name, safe=safe)
    except Exception as e:
        return err(e)
    return ok()


SETUP = [{"op": "new_block", "name": "_ARCHTICK"}, {"op": "new_block", "name": "_OPEN30"}]


@pytest.mark.parametrize("name", ["*Model_Space", "*Paper_Space", "_ARCHTICK", "_OPEN30", "nope"])
def test_delete_block_safe(name, tmp_path):
    want = py_delete(block_doc(), name, True)
    got = run([{"id": "x", "version": "R2013", "steps": SETUP + [{"op": "delete_block", "name": name}]}], tmp_path)
    assert got["x"]["ok"][-1] == want


def test_delete_block_referenced_and_unsafe(tmp_path):
    doc = ezdxf.new()
    doc.blocks.new("Mine")
    doc.blocks.new("Free")
    doc.modelspace().add_blockref("MINE", (0, 0))
    wants = [py_delete(doc, "Mine", True), py_delete(doc, "Free", True), py_delete(doc, "Mine", False)]
    steps = [
        {"op": "new_block", "name": "Mine"},
        {"op": "new_block", "name": "Free"},
        {"op": "add_insert", "block": "MINE"},
        {"op": "delete_block", "name": "Mine"},
        {"op": "delete_block", "name": "Free"},
        {"op": "delete_block", "name": "Mine", "safe": False},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    assert got["x"]["ok"][3:] == wants


def test_delete_all_blocks(tmp_path):
    doc = block_doc()
    doc.blocks.new("Drop")
    doc.blocks.new("Keep")
    doc.modelspace().add_blockref("keep", (0, 0))
    doc.blocks.delete_all_blocks()
    want = sorted(b.name for b in doc.blocks)
    steps = SETUP + [
        {"op": "new_block", "name": "Drop"},
        {"op": "new_block", "name": "Keep"},
        {"op": "add_insert", "block": "keep"},
        {"op": "delete_all_blocks"},
        {"op": "block_names"},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    assert sorted(n.upper() for n in got["x"]["ok"][-1]["ok"]) == sorted(n.upper() for n in want)
    base = run([{"id": "y", "version": "R2013", "steps": SETUP + [{"op": "delete_all_blocks"}, {"op": "block_count"}]}], tmp_path)
    plain = block_doc()
    plain.blocks.delete_all_blocks()
    assert base["y"]["ok"][-1] == ok(len(plain.blocks)) == ok(4)


def test_audit_removes_invalid_entities(tmp_path):
    from ezdxf.entities import Point

    doc = ezdxf.new()
    count = len(doc.objects)
    doc.objects._entity_space.add(Point())
    auditor = doc.audit()
    steps = [{"op": "objects_len"}, {"op": "stray_point"}, {"op": "audit"}, {"op": "objects_len"}]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    r = got["x"]["ok"]
    assert r[2] == ok(len(auditor.fixes)) == ok(1)
    assert r[3] == ok(len(doc.objects)) == r[0] == ok(count)


def test_audit_restores_owner(tmp_path):
    steps = [
        {"op": "root", "as": "root"},
        {"op": "add_new_dict", "d": "root", "key": "TestMe", "as": "d"},
        {"op": "discard_owner", "ref": "d"},
        {"op": "audit"},
        {"op": "owner_is_root", "ref": "d"},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    assert got["x"]["ok"][-1] == ok(True)


def test_validate_known_dictionaries(tmp_path):
    steps = [
        {"op": "root", "as": "root"},
        {"op": "required_dict", "d": "root", "key": "ACAD_MATERIAL", "as": "mat"},
        {"op": "add_dict_var", "d": "mat", "key": "X", "value": "VAR1", "as": "v1"},
        {"op": "add_dict_var", "d": "mat", "key": "Y", "value": "VAR2", "as": "v2"},
        {"op": "dict_len", "d": "mat"},
        {"op": "audit"},
        {"op": "dict_len", "d": "mat"},
        {"op": "alive", "ref": "v1"},
        {"op": "alive", "ref": "v2"},
    ]
    doc = ezdxf.new()
    mat = doc.rootdict.get_required_dict("ACAD_MATERIAL")
    mat.add_dict_var("X", "VAR1")
    mat.add_dict_var("Y", "VAR2")
    assert len(doc.materials) == 5
    assert len(doc.audit().fixes) == 2
    assert len(doc.materials) == 3
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    r = got["x"]["ok"]
    assert r[4] == ok(5) and r[5] == ok(2) and r[6] == ok(3)
    assert r[7] == ok(False) and r[8] == ok(False)


def test_orphaned_dictionary(tmp_path):
    steps = [
        {"op": "objects_add_dictionary", "as": "orphan"},
        {"op": "add_dict_var", "d": "orphan", "key": "D1", "value": "VAR1", "as": "d1"},
        {"op": "audit"},
        {"op": "alive", "ref": "orphan"},
        {"op": "alive", "ref": "d1"},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    assert got["x"]["ok"][-2:] == [ok(False), ok(False)]


def test_orphaned_dictionary_preserves_shared_entries(tmp_path):
    steps = [
        {"op": "root", "as": "root"},
        {"op": "add_new_dict", "d": "root", "key": "MyDict", "as": "valid"},
        {"op": "add_dict_var", "d": "valid", "key": "D1", "value": "VAR1", "as": "d1"},
        {"op": "objects_add_dictionary", "as": "orphan"},
        {"op": "set_entry", "d": "orphan", "key": "D1", "ref": "d1"},
        {"op": "audit"},
        {"op": "alive", "ref": "orphan"},
        {"op": "alive", "ref": "d1"},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)
    assert got["x"]["ok"][-2:] == [ok(False), ok(True)]


@pytest.mark.parametrize("verts", [[(0, 0), (1, 0), (1, 1), (0, 1)], [(0, 0), (0, 1), (1, 1), (1, 0)]])
def test_revcloud_add_entity(verts, tmp_path):
    from ezdxf import revcloud

    doc = ezdxf.new()
    lwp = revcloud.add_entity(doc.modelspace(), verts, 0.1)
    want_pts = [list(p) for p in lwp.get_points("xyseb")]
    steps = [
        {"op": "revcloud", "vertices": verts, "segment_length": 0.1, "as": "r"},
        {"op": "has_appid", "name": revcloud.REVCLOUD_PROPS},
        {"op": "is_revcloud", "ref": "r"},
        {"op": "lw_points", "ref": "r"},
    ]
    got = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)["x"]["ok"]
    assert got[0] == ok(), got[0]
    assert got[1] == ok(doc.appids.has_entry(revcloud.REVCLOUD_PROPS)) == ok(True)
    assert got[2] == ok(revcloud.is_revcloud(lwp)) == ok(True)
    assert len(got[3]["ok"]) == len(want_pts)
    for a, b in zip(got[3]["ok"], want_pts):
        assert a == pytest.approx(b)


def test_multi_line_attribs(tmp_path):
    from ezdxf.entities import MText

    doc = ezdxf.new()
    block = doc.blocks.new("TEST")
    attdef = block.add_attdef("TAG1")
    attdef.embed_mtext(MText.new(dxfattribs={"insert": (1, 1), "text": "default\ntext"}))
    insert = doc.modelspace().add_blockref("TEST", insert=(2, 3))
    insert.add_auto_attribs({"TAG1": "MultiLine\nAttribute"})
    attrib = insert.attribs[0]
    mt = attrib.virtual_mtext_entity()
    dmt = attdef.virtual_mtext_entity()

    steps = [
        {"op": "new_block", "name": "TEST"},
        {"op": "add_attdef", "block": "TEST", "tag": "TAG1", "as": "ad"},
        {"op": "embed_mtext", "ref": "ad", "insert": [1, 1, 0], "text": "default\ntext"},
        {"op": "text_info", "ref": "ad"},
        {"op": "add_blockref", "block": "TEST", "at": [2, 3], "as": "i"},
        {"op": "auto_attribs", "ref": "i", "values": {"TAG1": "MultiLine\nAttribute"}},
        {"op": "attrib_info", "ref": "i", "index": 0},
    ]
    r = run([{"id": "x", "version": "R2013", "steps": steps}], tmp_path)["x"]["ok"]
    ad, at = r[3]["ok"], r[6]["ok"]
    assert ad["has_embedded"] is attdef.has_embedded_mtext_entity
    assert ad["attribute_type"] == attdef.dxf.attribute_type
    assert ad["insert"] == list(attdef.dxf.insert) and ad["text"] == attdef.dxf.text == "default"
    assert ad["mtext"]["text"] == dmt.dxf.text and ad["mtext"]["insert"] == list(dmt.dxf.insert)
    assert at["insert"] == list(attrib.dxf.insert) == [3, 4, 0]
    assert at["text"] == attrib.dxf.text == "MultiLine"
    assert at["has_embedded"] is attrib.has_embedded_mtext_entity
    assert at["attribute_type"] == attrib.dxf.attribute_type
    assert at["mtext"]["text"] == mt.dxf.text == "MultiLine\nAttribute"
    assert at["mtext"]["insert"] == list(mt.dxf.insert)
