# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.audit.Auditor` on a new drawing (upstream test_424_audit.py).

Each case is an op-script replayed against a fresh `ezdxf.new(version)` (the
oracle) and the Rust `Auditor`. After every step the auditor's fixes and errors
(`[code, message]`, messages contain entity handles) and the requested entity
attributes are compared.

Everything in test_424 is ported (the handle-less `DXFTagStorage` is injected
into the entity space via the `inject_tag_storage` op). For the destroyed-layout cases only `errors`
and fixes are compared (a destroyed layout yields errors, no fixes).
"""

from __future__ import annotations

import pytest

import ezdxf
from ezdxf.audit import Auditor, BlockCycleDetector
from ezdxf.entities import factory, Attrib, DXFTagStorage

from ._bridge import run_rust_runner

MSP = "msp"


def add(op, as_, *args, layout=MSP, **attribs):
    step = {"op": op, "as": as_, "layout": layout}
    for key, value in zip("ab", args):
        step[key] = value
    if attribs:
        step["dxfattribs"] = attribs
    return step


def line(as_="e"):
    return add("add_line", as_, [0, 0], [100, 0])


def bypass(key, value, ref="e"):
    return {"op": "bypass", "ref": ref, "key": key, "value": value}


def check(name, ref="e", keys=()):
    return {"op": "check", "name": name, "ref": ref, "keys": list(keys)}


CASES = {
    "color_index": [
        line(), bypass("color", -1), check("color_index"),
        {"op": "reset"}, bypass("color", 258), check("color_index"),
    ],
    "lineweight_small": [line(), bypass("lineweight", -5), check("lineweight", keys=["lineweight"])],
    "lineweight_big": [line(), bypass("lineweight", 212), check("lineweight", keys=["lineweight"])],
    "lineweight_invalid": [line(), bypass("lineweight", 10), check("lineweight", keys=["lineweight"])],
    "layer_name": [line(), bypass("layer", "Invalid/"), check("layer_name")],
    "layer_name_star": [line(), bypass("layer", "*Ok"), check("layer_name"), bypass("layer", "*Bad:"), check("layer_name")],
    "layer_linetype": [
        {"op": "add_layer", "name": "Layer0", "linetype": "DoesNotExist"}, {"op": "doc_audit"},
    ],
    "owner": [
        line(), bypass("owner", "FFFFFF"), check("owner", keys=["owner"]),
        {"op": "empty_trashcan", "ref": "e", "keys": []},
    ],
    "insert_undefined_block": [
        add("add_blockref", "i", "TEST_INVALID_INSERT", [0, 0]),
        {"op": "audit_entity", "ref": "i", "keys": ["name"]}, {"op": "empty_trashcan", "ref": "i", "keys": ["name"]},
    ],
    "insert_scale": [
        {"op": "new_block", "name": "TEST_INSERT"},
        add("add_blockref", "i", "TEST_INSERT", [0, 0], xscale=0, yscale=0, zscale=0),
        {"op": "audit_entity", "ref": "i", "keys": ["xscale", "yscale", "zscale"]},
    ],
    "transparency": [
        line(), bypass("transparency", 0x10000000),
        {"op": "audit_entity", "ref": "e", "keys": ["transparency"]},
    ],
    "owner_in_block": [
        line(), {"op": "new_block", "name": "TEST"},
        {"op": "add_entity", "layout": "TEST", "ref": "e"}, {"op": "doc_audit"},
        {"op": "len", "layout": "TEST"}, {"op": "len", "layout": MSP, "ref": "e", "keys": ["owner"]},
    ],
    "standalone_attrib": [
        {"op": "new_entity", "type": "ATTRIB", "as": "a", "nodoc": True, "dxfattribs": {"tag": "test"}},
        {"op": "add_entity", "layout": MSP, "ref": "a"}, {"op": "doc_audit"}, {"op": "len", "layout": MSP},
    ],
    "tag_storage_in_block": [
        {"op": "inject_tag_storage", "layout": MSP}, {"op": "doc_audit"}, {"op": "len", "layout": MSP},
    ],
    "leader_invalid": [
        {"op": "new_entity", "type": "LEADER", "as": "l"},
        {"op": "add_entity", "layout": MSP, "ref": "l"},
        {"op": "audit_entity", "ref": "l", "keys": ["dimstyle"]},
    ],
    "dup_head_handle_layer": [{"op": "dup_head_handle", "table": "LAYER"}, {"op": "doc_audit"}],
    "dup_head_handle_ltype": [{"op": "dup_head_handle", "table": "LTYPE"}, {"op": "doc_audit"}],
    "dup_head_handle_style": [{"op": "dup_head_handle", "table": "STYLE"}, {"op": "doc_audit"}],
    "cycle_setup": [
        {"op": "new_block", "name": "a"}, {"op": "new_block", "name": "b"}, {"op": "new_block", "name": "c"},
        add("add_blockref", "i1", "b", [0, 0], layout="a"), add("add_blockref", "i2", "c", [0, 0], layout="a"),
        add("add_blockref", "i3", "c", [0, 0], layout="b"), add("add_blockref", "i4", "a", [0, 0], layout="c"),
        {"op": "cycles"},
    ],
}
for TYPE in ("TEXT", "MTEXT", "ATTRIB", "ATTDEF"):
    CASES[f"text_style_{TYPE}"] = [
        {"op": "new_entity", "type": TYPE, "as": "t", "dxfattribs": {"style": "UNDEFINED"}},
        check("text_style", ref="t", keys=["style"]),
    ]

ERRORS_ONLY = {
    "destroyed_msp": [{"op": "destroy_layout", "which": "msp"}, {"op": "doc_audit"}],
    "destroyed_paperspace": [{"op": "destroy_layout", "which": "paper"}, {"op": "doc_audit"}],
}

ERRORS_ONLY["root_owner"] = [{"op": "root_owner", "value": "FFFF"}, {"op": "doc_audit"}]

DETECTOR = {
    "a": ["b", "c", "d"], "b": [], "c": ["x"], "d": ["x", "y"], "e": ["e"],
    "f": ["g"], "g": ["h"], "h": ["i"], "i": ["f"], "j": ["k"], "k": ["j"], "x": [], "y": [],
}
BROKEN = {"a": ["b", "c", "d"], "b": [], "c": []}


class Oracle:
    def __init__(self, version):
        self.doc = ezdxf.new(version)
        self.auditor = Auditor(self.doc)
        self.names = {}

    def layout(self, name):
        return self.doc.modelspace() if name == MSP else self.doc.blocks.get(name)

    def step(self, s):
        op, doc = s["op"], self.doc
        if op == "new_block":
            doc.blocks.new(s["name"])
        elif op.startswith("add_") and op not in ("add_entity", "add_layer"):
            args = [s[k] for k in "ab" if k in s]
            self.names[s["as"]] = getattr(self.layout(s["layout"]), op)(*args, dxfattribs=s.get("dxfattribs"))
        elif op == "new_entity":
            if s.get("nodoc"):
                self.names[s["as"]] = Attrib.new(dxfattribs=s.get("dxfattribs"))
            else:
                self.names[s["as"]] = factory.new(s["type"], dxfattribs=s.get("dxfattribs"), doc=doc)
        elif op == "inject_tag_storage":
            self.layout(s["layout"]).entity_space.add(DXFTagStorage())
        elif op == "add_entity":
            self.layout(s["layout"]).add_entity(self.names[s["ref"]])
        elif op == "bypass":
            self.names[s["ref"]].dxf.__dict__[s["key"]] = s["value"]
        elif op == "add_layer":
            doc.layers.add(s["name"], linetype=s["linetype"])
        elif op == "check":
            getattr(self.auditor, {
                "color_index": "check_entity_color_index", "lineweight": "check_entity_lineweight",
                "layer_name": "check_for_valid_layer_name", "owner": "check_owner_exist",
                "text_style": "check_text_style",
            }[s["name"]])(self.names[s["ref"]])
        elif op == "audit_entity":
            self.names[s["ref"]].audit(self.auditor)
        elif op == "empty_trashcan":
            self.auditor.empty_trashcan()
        elif op == "reset":
            self.auditor.reset()
        elif op == "doc_audit":
            self.auditor = doc.audit()
        elif op == "cycles":
            self.auditor.check_block_reference_cycles()
        elif op == "root_owner":
            doc.rootdict.dxf.owner = s["value"]
        elif op == "dup_head_handle":
            table = {"LAYER": doc.layers, "LTYPE": doc.linetypes, "STYLE": doc.styles}[s["table"]]
            table.head.dxf.handle = doc.rootdict.dxf.handle
        elif op == "len":
            return len(list(self.layout(s["layout"])))
        elif op == "destroy_layout":
            if s["which"] == "msp":
                doc.modelspace().block_record.destroy()
            else:
                for block in doc.blocks:
                    if block.is_any_paperspace:
                        block.block_record.destroy()
        else:
            raise AssertionError(op)
        return None

    def values(self, s):
        keys = s.get("keys")
        if not keys:
            return None
        entity = self.names[s["ref"]]
        out = {"alive": entity.is_alive}
        for key in keys:
            out[key] = entity.dxf.get(key) if entity.is_alive else None
        return out


def expected(steps, version="R2000", errors_only=False):
    oracle = Oracle(version)
    out = []
    for s in steps:
        result = oracle.step(s)
        out.append({
            "result": {"ok": result},
            "fixes": [[e.code, e.message] for e in oracle.auditor.fixes],
            "errors": [[e.code, e.message] for e in oracle.auditor.errors],
            "values": oracle.values(s),
        })
    return out


def compare(want, got, errors_only=False):
    assert len(want) == len(got)
    for w, g in zip(want, got):
        assert g["result"] == w["result"], (w, g)
        assert g["errors"] == w["errors"], (w, g)
        assert g["values"] == w["values"], (w, g)
        if not errors_only:
            assert g["fixes"] == w["fixes"], (w, g)


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


@pytest.mark.parametrize("version", ["R2000", "R12"])
def test_audit_scripts_match(tmp_path, version):
    cases = [{"id": k, "version": version, "steps": v} for k, v in CASES.items()]
    cases += [{"id": k, "version": version, "steps": v} for k, v in ERRORS_ONLY.items()]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "audit_runner")
    for key, steps in CASES.items():
        assert "ok" in results[key], (key, results[key])
        compare(expected(steps, version), results[key]["ok"])
    for key, steps in ERRORS_ONLY.items():
        assert "ok" in results[key], (key, results[key])
        compare(expected(steps, version), results[key]["ok"])


@pytest.mark.parametrize("data", [DETECTOR, BROKEN])
def test_block_cycle_detector_matches(tmp_path, data):
    names = sorted(data)
    step = {"op": "detector", "data": data, "query": names}
    results = run_rust_runner(
        [{"id": "d", "version": "R2000", "steps": [step]}], tmp_path, "dxf-doc", "audit_runner"
    )
    detector = BlockCycleDetector(ezdxf.new("R2000"))
    detector.blocks = {k: set(v) for k, v in data.items()}
    want = {n: detector.has_cycle(n) for n in names}
    assert results["d"]["ok"][0]["result"] == {"ok": want}
    assert any(want.values()) == (data is DETECTOR)


def _loaded_docs():
    """Documents with broken groups / layouts / OBJECTS content, as DXF text."""
    import io

    def dump(doc):
        out = io.StringIO()
        doc.write(out)
        return out.getvalue()

    docs = {}
    doc = ezdxf.new("R2000")
    msp = doc.modelspace()
    a, b = msp.add_line((0, 0), (1, 0)), msp.add_line((0, 1), (1, 1))
    doc.groups.new("good").extend([a, b])
    doc.groups.new("empty")
    docs["groups_empty"] = dump(doc)

    doc = ezdxf.new("R2000")
    msp = doc.modelspace()
    a = msp.add_line((0, 0), (1, 0))
    paper = doc.layout("Layout1")
    b = paper.add_line((0, 1), (1, 1))
    c = msp.add_line((0, 2), (1, 2))
    doc.groups.new("mixed").extend([a, c])
    text = dump(doc)
    docs["groups_mixed_layouts"] = text.replace(f"340\n{c.dxf.handle}\n", f"340\n{b.dxf.handle}\n")

    doc = ezdxf.new("R2000")
    msp = doc.modelspace()
    a = msp.add_line((0, 0), (1, 0))
    g = doc.groups.new("noreactor")
    g.extend([a])
    b = msp.add_line((0, 1), (1, 1))
    g.extend([b])
    text = dump(doc)
    docs["groups_invalid_handle"] = text.replace(f"340\n{b.dxf.handle}\n", "340\nFFFF\n")

    doc = ezdxf.new("R2000")
    doc.layouts.new("Orphan")
    doc.rootdict["ACAD_LAYOUT"].discard("Orphan")
    docs["layout_orphan_entity"] = dump(doc)

    doc = ezdxf.new("R2000")
    d = doc.rootdict.dxf.handle
    doc.rootdict["BROKEN"] = doc.objects.add_dictionary()
    doc.rootdict.get("BROKEN").dxf.owner = "FFFF"
    doc.rootdict["GHOST"] = doc.objects.new_entity("DICTIONARY", {})
    doc.objects.new_entity("DICTIONARY", {"owner": d})
    docs["objects_dictionaries"] = dump(doc)

    doc = ezdxf.new("R2000")
    doc.rootdict["ACAD_GROUP"]["bad"] = doc.objects.new_entity("DICTIONARY", {})
    docs["objects_known_dict_type"] = dump(doc)

    doc = ezdxf.new("R2000")
    doc.rootdict["ACAD_GROUP"]["ghost"] = "FFFFF"
    docs["dict_invalid_handle"] = dump(doc)
    return docs


@pytest.mark.parametrize("key", list(_loaded_docs()))
def test_audit_loaded_documents_match(tmp_path, key):
    import io

    text = _loaded_docs()[key]
    step = [{"op": "doc_audit"}]
    case = {"id": key, "version": "R2000", "dxf": text, "steps": step}
    results = run_rust_runner([case], tmp_path, "dxf-doc", "audit_runner")
    assert "ok" in results[key], results[key]
    oracle = Oracle("R2000")
    oracle.doc = ezdxf.read(io.StringIO(text))
    oracle.auditor = Auditor(oracle.doc)
    want = expected_from(oracle, step)
    compare(want, results[key]["ok"])


def expected_from(oracle, steps):
    out = []
    for s in steps:
        result = oracle.step(s)
        out.append({
            "result": {"ok": result},
            "fixes": [[e.code, e.message] for e in oracle.auditor.fixes],
            "errors": [[e.code, e.message] for e in oracle.auditor.errors],
            "values": oracle.values(s),
        })
    return out
