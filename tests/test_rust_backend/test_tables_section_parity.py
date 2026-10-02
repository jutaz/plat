# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TABLES section (`TablesSection`, `Table`, `TableHead` and the nine
table entry types) evaluated against Rust.

Python is the oracle. Each case builds a section against a stand-in document
(a bare `Drawing` with an entity database, version, handle seed, a `Global`
material and a `Normal` plot style), replays scripted steps and reports every
step plus the final state as a result or exception type name.

Needs a real `Drawing` and is therefore covered elsewhere (see rust/README.md):
complex LTYPE patterns and Layer transparency (test_table_entries_more_parity),
DIMSTYLE `set_handles` (test_entity_doc_binding_parity), table audit
(test_audit_parity), extension-dict export (test_extension_dict_api_parity).
"""

from __future__ import annotations

import glob
import hashlib
import io
import sys
from pathlib import Path

import pytest

from ezdxf.document import Drawing, _validate_handle_seed
from ezdxf.entities import factory
from ezdxf.filemanagement import dxf_file_info
from ezdxf.lldxf import loader, tagger
from ezdxf.lldxf.attributes import XType
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagWriter
from ezdxf.lldxf.tags import internal_tag_compiler
from ezdxf.lldxf.validator import is_binary_dxf_file
from ezdxf.math import Vec2, Vec3
from ezdxf.sections.header import HeaderSection
from ezdxf.sections.tables import TablesSection

from ._bridge import REPO_ROOT, assert_parity
from ._pyval import decode, typed
from ._tags import freeze_tags

PKG = "dxf-doc"
BIN = "tables_runner"

TABLE_ATTR = {
    "VPORT": "viewports",
    "LTYPE": "linetypes",
    "LAYER": "layers",
    "STYLE": "styles",
    "VIEW": "views",
    "UCS": "ucs",
    "APPID": "appids",
    "DIMSTYLE": "dimstyles",
    "BLOCK_RECORD": "block_records",
}
STATE_ORDER = ["LAYER", "LTYPE", "APPID", "DIMSTYLE", "STYLE", "UCS", "VIEW", "VPORT", "BLOCK_RECORD"]
VERSIONS = ["AC1009", "AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"]


def lines(*pairs) -> str:
    return "".join(f"{code:>3}\n{value}\n" for code, value in pairs)


# -- stand-in document ------------------------------------------------------


def standin(spec: dict) -> Drawing:
    doc = Drawing("R2000")
    doc._dxfversion = spec["version"]
    doc.entitydb.handles.reset(spec.get("seed", "1"))
    doc.materials = {"Global": "AA"}  # type: ignore
    doc.rootdict = {"ACAD_PLOTSTYLENAME": {"Normal": "BB"}}  # type: ignore
    return doc


def bind_all(doc: Drawing, tag_lists) -> list:
    entities = []
    for tags in tag_lists:
        entity = factory.load(tags, doc)
        factory.bind(entity, doc)
        entities.append(entity)
    return entities


def tag_lists_of_file(path: str):
    if is_binary_dxf_file(path):
        with open(path, "rb") as fp:
            data = fp.read()
        tag_iter = tagger.tag_compiler(tagger.binary_tags_loader(data))
    else:
        info = dxf_file_info(path)
        fp = open(path, mode="rt", encoding=info.encoding, errors="surrogateescape")
        tag_iter = tagger.tag_compiler(tagger.ascii_tags_loader(fp))
    return loader.load_dxf_structure(tag_iter)


def build(spec: dict) -> TablesSection:
    doc = standin(spec)
    kind = spec["kind"]
    if kind == "new":
        doc.tables = TablesSection(doc)
        return doc.tables
    if kind == "entities":
        texts = [ExtendedTags.from_text(t) for t in spec["entities"]]
        doc.is_loading = True
        entities = bind_all(doc, texts)
    else:
        if kind == "text":
            sections = loader.load_dxf_structure(internal_tag_compiler(spec["text"]), ignore_missing_eof=True)
        else:
            assert kind == "file", kind
            sections = tag_lists_of_file(spec["path"])
        raw = sections.get("TABLES")
        if raw is None:
            doc.is_loading = True
            doc.tables = TablesSection(doc, None)
            return doc.tables
        doc.is_loading = True
        entities = bind_all(doc, [ExtendedTags(e) for e in raw])
    doc.tables = TablesSection(doc, entities)
    return doc.tables


# -- views -------------------------------------------------------------------


def freeze_value(entity, name, value):
    if isinstance(value, (Vec2, Vec3)):
        attrib = entity.DXFATTRIBS.get(name)
        parts = [value.x, value.y]
        if isinstance(value, Vec3) and not (attrib and attrib.xtype == XType.point2d):
            parts.append(value.z)
        return typed([float(x) for x in parts])
    return typed(value)


def view(e) -> dict:
    dxf = e.dxf
    attribs = [
        [name, freeze_value(e, name, value)]
        for name, value in sorted(dxf.all_existing_dxf_attribs().items())
        if name not in ("handle", "owner")
    ]
    xdict = e.extension_dict._xdict if e.extension_dict is not None else None
    return {
        "type": e.dxftype(),
        "handle": typed(dxf.handle),
        "owner": typed(dxf.owner),
        "attribs": attribs,
        "reactors": sorted(e.reactors.get()) if e.reactors is not None else [],
        "xdict": typed(xdict),
        "appdata": [[k, freeze_tags(v)] for k, v in e.appdata.data.items()] if e.appdata is not None else [],
        "xdata": [[k, freeze_tags(v)] for k, v in e.xdata.data.items()] if e.xdata is not None else [],
        "pattern": freeze_tags(e.pattern_tags.tags) if e.dxftype() == "LTYPE" else None,
    }


def table_view(table) -> dict:
    out = {
        "head": view(table.head),
        "keys": list(table.entries.keys()),
        "entries": [view(e) for e in table],
    }
    shx = getattr(table, "shx_files", None)
    out["shx"] = [[k, view(e)] for k, e in shx.items()] if shx is not None else []
    return out


def state(section: TablesSection) -> dict:
    doc = section.doc
    return {
        "tables": {name: table_view(getattr(section, TABLE_ATTR[name])) for name in STATE_ORDER},
        "db": [[h, e.dxftype()] for h, e in doc.entitydb.items()],
        "seed": str(doc.entitydb.handles),
    }


# -- steps -------------------------------------------------------------------


def export_text(section: TablesSection, version: str, table=None) -> str:
    stream = io.StringIO()
    writer = TagWriter(stream, dxfversion=version)
    if table is None:
        section.export_dxf(writer)
    else:
        getattr(section, TABLE_ATTR[table]).export_dxf(writer)
    return stream.getvalue()


def dict_of(value) -> dict:
    return {k: decode(v) for k, v in (value or {}).items()}


def kwargs_of(s: dict, names) -> dict:
    kw = {n: decode(s[n]) for n in names if n in s}
    if "dxfattribs" in s:
        kw["dxfattribs"] = dict_of(s["dxfattribs"])
    return kw


def do_step(section: TablesSection, s: dict):
    op = s["op"]
    if op == "create_handles":
        section.create_table_handles()
        return None
    if op == "export":
        return export_text(section, s["version"])
    if op == "digest":
        text = export_text(section, s["version"])
        return [len(text), hashlib.sha256(text.encode("utf-8")).hexdigest()]
    table = getattr(section, TABLE_ATTR[s["table"]])
    name = decode(s["name"]) if "name" in s else None
    if op == "export_table":
        return export_text(section, s["version"], s["table"])
    if op == "len":
        return len(table)
    if op == "keys":
        return list(table.entries.keys())
    if op == "head":
        return view(table.head)
    if op == "has":
        return table.has_entry(name)
    if op == "get":
        entry = table.get(name)
        return [view(e) for e in entry] if isinstance(entry, list) else view(entry)
    if op == "handle_of":
        return typed(table.get_handle_of_entry(name))
    if op == "by_handle":
        entry = table.get_entry_by_handle(decode(s["handle"]))
        return None if entry is None else view(entry)
    if op == "new":
        return view(table.new(name, dict_of(s.get("attribs"))))
    if op == "add_layer":
        return view(table.add(name, **kwargs_of(s, ["color", "linetype", "lineweight", "plot", "true_color"])))
    if op == "add_ltype":
        return view(table.add(name, decode(s["pattern"]), **kwargs_of(s, ["description"])))
    if op == "add_style":
        return view(table.add(name, font=decode(s["font"]), **kwargs_of(s, [])))
    if op == "add":
        return view(table.add(name, **kwargs_of(s, [])))
    if op == "add_shx":
        return view(table.add_shx(name, **kwargs_of(s, [])))
    if op == "get_shx":
        return view(table.get_shx(name))
    if op == "find_shx":
        entry = table.find_shx(name)
        return None if entry is None else view(entry)
    if op == "discard_shx":
        table.discard_shx(name)
        return None
    if op == "remove":
        table.remove(name)
        return None
    if op == "discard":
        table.discard(name)
        return None
    if op == "duplicate":
        return view(table.duplicate_entry(name, decode(s["new_name"])))
    if op == "get_config":
        return [view(e) for e in table.get_config(name)]
    raise AssertionError(op)


def expected(case: dict):
    try:
        section = build(case["init"])
    except Exception as e:  # noqa: BLE001 - the bridge compares type names
        return {"error": type(e).__name__}
    steps = []
    for s in case["steps"]:
        try:
            steps.append({"ok": do_step(section, s)})
        except Exception as e:  # noqa: BLE001
            steps.append({"error": type(e).__name__})
    try:
        final = {"ok": state(section)}
    except Exception as e:  # noqa: BLE001
        final = {"error": type(e).__name__}
    return {"ok": {"steps": steps, "state": final}}


# -- case helpers -------------------------------------------------------------


def step(op: str, **kw) -> dict:
    return {"op": op, **kw}


def case(id: str, init: dict, *steps: dict) -> dict:
    return {"id": id, "init": init, "steps": list(steps)}


def new(version="AC1015", seed="1") -> dict:
    return {"kind": "new", "version": version, "seed": seed}


def text_init(text, version="AC1015", seed="1") -> dict:
    return {"kind": "text", "text": text, "version": version, "seed": seed}


def entities_init(*texts, version="AC1015", seed="1") -> dict:
    return {"kind": "entities", "entities": list(texts), "version": version, "seed": seed}


def export_steps(versions=VERSIONS) -> list[dict]:
    return [step("export", version=v) for v in versions]


# -- sample data ---------------------------------------------------------------


def head2000(name, handle, count, owner="0"):
    return lines((0, "TABLE"), (2, name), (5, handle), (330, owner), (100, "AcDbSymbolTable"), (70, count))


def rec2000(dxftype, marker, handle, owner, *body, handle_code=5):
    return lines(
        (0, dxftype), (handle_code, handle), (330, owner),
        (100, "AcDbSymbolTableRecord"), (100, marker), *body,
    )


SECTION_HEAD = lines((0, "SECTION"), (2, "TABLES"))
ENDTAB = lines((0, "ENDTAB"))
ENDSEC = lines((0, "ENDSEC"))


def tables2000() -> str:
    out = SECTION_HEAD
    out += head2000("VPORT", "8", 2)
    out += rec2000("VPORT", "AcDbViewportTableRecord", "9", "8", (2, "*Active"), (70, 0), (10, 0.0), (20, 0.0), (11, 1.0), (21, 1.0), (12, 5.5), (22, 6.5), (40, 100.0), (41, 1.5))
    out += rec2000("VPORT", "AcDbViewportTableRecord", "A", "8", (2, "*Active"), (70, 0), (10, 0.5), (20, 0.5), (11, 1.0), (21, 1.0))
    out += ENDTAB
    out += head2000("LTYPE", "5", 3)
    out += rec2000("LTYPE", "AcDbLinetypeTableRecord", "14", "5", (2, "ByBlock"), (70, 0), (3, ""), (72, 65), (73, 0), (40, 0.0))
    out += rec2000("LTYPE", "AcDbLinetypeTableRecord", "15", "5", (2, "ByLayer"), (70, 0), (3, ""), (72, 65), (73, 0), (40, 0.0))
    out += rec2000("LTYPE", "AcDbLinetypeTableRecord", "16", "5", (2, "DASHED"), (70, 0), (3, "Dashed __ __"), (72, 65), (73, 2), (40, 0.75), (49, 0.5), (74, 0), (49, -0.25), (74, 0))
    out += ENDTAB
    out += head2000("LAYER", "2", 2)
    out += rec2000("LAYER", "AcDbLayerTableRecord", "10", "2", (2, "0"), (70, 0), (62, 7), (6, "Continuous"), (370, -3), (390, "F"))
    out += lines((0, "LAYER"), (5, "11"), (102, "{ACAD_REACTORS"), (330, "2"), (102, "}"), (330, "2"), (100, "AcDbSymbolTableRecord"), (100, "AcDbLayerTableRecord"), (2, "Walls"), (70, 4), (62, -3), (6, "DASHED"), (290, 0), (1001, "APP"), (1000, "layer data"), (1070, 7))
    out += ENDTAB
    out += head2000("STYLE", "3", 3)
    out += rec2000("STYLE", "AcDbTextStyleTableRecord", "12", "3", (2, "Standard"), (70, 0), (40, 0.0), (41, 1.0), (50, 0.0), (71, 0), (42, 2.5), (3, "txt"), (4, ""))
    out += rec2000("STYLE", "AcDbTextStyleTableRecord", "17", "3", (2, ""), (70, 1), (40, 0.0), (41, 1.0), (50, 0.0), (71, 0), (42, 2.5), (3, "gdt.shx"), (4, ""))
    out += rec2000("STYLE", "AcDbTextStyleTableRecord", "18", "3", (2, "Big"), (70, 0), (40, 4.0), (41, 1.0), (50, 15.0), (71, 0), (42, 2.5), (3, "arial.ttf"), (4, ""))
    out += ENDTAB
    out += head2000("VIEW", "6", 1)
    out += rec2000("VIEW", "AcDbViewTableRecord", "19", "6", (2, "v1"), (70, 0), (40, 10.0), (10, 1.0), (20, 2.0), (41, 20.0), (11, 0.0), (21, 0.0), (31, 1.0), (12, 3.0), (22, 4.0), (32, 5.0))
    out += ENDTAB
    out += head2000("UCS", "7", 1)
    out += rec2000("UCS", "AcDbUCSTableRecord", "1A", "7", (2, "u1"), (70, 0), (10, 1.0), (20, 2.0), (30, 3.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0))
    out += ENDTAB
    out += head2000("APPID", "9F", 2)
    out += rec2000("APPID", "AcDbRegAppTableRecord", "1B", "9F", (2, "ACAD"), (70, 0))
    out += rec2000("APPID", "AcDbRegAppTableRecord", "1C", "9F", (2, "EZDXF"), (70, 0))
    out += ENDTAB
    out += head2000("DIMSTYLE", "1D0", 1)
    out += lines((100, "AcDbDimStyleTable"))
    out += rec2000("DIMSTYLE", "AcDbDimStyleTableRecord", "1D", "1D0", (2, "Standard"), (70, 0), (3, ""), (40, 1.0), (41, 0.18), (42, 0.0625), (140, 0.18), (77, 1), (340, "12"), handle_code=105)
    out += ENDTAB
    out += head2000("BLOCK_RECORD", "1", 2)
    out += rec2000("BLOCK_RECORD", "AcDbBlockTableRecord", "1E", "1", (2, "*Model_Space"), (340, "0"))
    out += rec2000("BLOCK_RECORD", "AcDbBlockTableRecord", "1F", "1", (2, "*Paper_Space"), (340, "0"))
    out += ENDTAB
    return out + ENDSEC


def head12(name, count):
    return lines((0, "TABLE"), (2, name), (70, count))


def tables12() -> str:
    out = SECTION_HEAD
    out += head12("VPORT", 1)
    out += lines((0, "VPORT"), (2, "*ACTIVE"), (70, 0), (10, 0.0), (20, 0.0), (11, 1.0), (21, 1.0), (12, 5.0), (22, 6.0), (40, 100.0))
    out += ENDTAB
    out += head12("LTYPE", 2)
    out += lines((0, "LTYPE"), (2, "CONTINUOUS"), (70, 0), (3, "Solid line"), (72, 65), (73, 0), (40, 0.0))
    out += lines((0, "LTYPE"), (2, "DASHED"), (70, 0), (3, "Dashed"), (72, 65), (73, 2), (40, 0.75), (49, 0.5), (74, 0), (49, -0.25), (74, 0))
    out += ENDTAB
    out += head12("LAYER", 2)
    out += lines((0, "LAYER"), (2, "0"), (70, 0), (62, 7), (6, "CONTINUOUS"))
    out += lines((0, "LAYER"), (2, "Walls"), (70, 1), (62, 1), (6, "DASHED"))
    out += ENDTAB
    out += head12("STYLE", 1)
    out += lines((0, "STYLE"), (2, "STANDARD"), (70, 0), (40, 0.0), (41, 1.0), (50, 0.0), (71, 0), (42, 2.5), (3, "txt"), (4, ""))
    out += ENDTAB
    out += head12("APPID", 1)
    out += lines((0, "APPID"), (2, "ACAD"), (70, 0))
    out += ENDTAB
    out += head12("DIMSTYLE", 1)
    out += lines((0, "DIMSTYLE"), (2, "STANDARD"), (70, 0), (3, ""), (40, 1.0), (41, 0.18))
    out += ENDTAB
    return out + ENDSEC


def inspect_steps() -> list[dict]:
    return [step("len", table=t) for t in STATE_ORDER] + [step("keys", table=t) for t in STATE_ORDER] + [step("head", table=t) for t in STATE_ORDER]


def loaded_steps(versions) -> list[dict]:
    return [*inspect_steps(), step("create_handles"), *export_steps(versions), *[step("export_table", table=t, version="AC1015") for t in STATE_ORDER]]


# -- tests ------------------------------------------------------------------


def test_generated_table_is_current():
    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import export_table_defs

    assert export_table_defs.DEFAULT_TARGET.read_text() == export_table_defs.render()


def test_new_section(tmp_path):
    cases = []
    for version in VERSIONS:
        cases.append(case(f"new/{version}", new(version), *inspect_steps(), *export_steps(), step("create_handles"), *export_steps()))
    for seed in ("FF", "0", "1000", "-5", " 7 ", "0x10", "1_0", "xyz", ""):
        cases.append(case(f"new/seed/{seed!r}", new("AC1015", seed), step("create_handles"), *export_steps(["AC1015"])))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_load_text_r2000(tmp_path):
    cases = [
        case(f"load/r2000/{v}", text_init(tables2000(), v), *loaded_steps(["AC1015", "AC1018", "AC1021", "AC1032", "AC1009"]))
        for v in ("AC1015", "AC1018", "AC1021", "AC1032")
    ]
    lookups = [step("get", table=t, name=n) for t, n in [
        ("LAYER", "walls"), ("LAYER", "WALLS"), ("LAYER", "0"), ("LAYER", "nope"), ("LTYPE", "dashed"),
        ("VPORT", "*ACTIVE"), ("STYLE", "standard"), ("STYLE", ""), ("STYLE", 5), ("VIEW", "V1"), ("UCS", "U1"),
        ("APPID", "acad"), ("DIMSTYLE", "STANDARD"), ("BLOCK_RECORD", "*model_space"),
    ]]
    lookups += [step("has", table="LAYER", name=n) for n in ("Walls", "x", None, 5)]
    lookups += [step("handle_of", table="LAYER", name=n) for n in ("Walls", "zzz")]
    lookups += [step("by_handle", table="LAYER", handle=h) for h in ("11", "12", "zzz", None)]
    cases.append(case("load/r2000/lookups", text_init(tables2000()), *lookups))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_load_text_r12(tmp_path):
    cases = []
    for version in ("AC1009",):
        cases.append(case(f"load/r12/{version}", text_init(tables12(), version), *inspect_steps(), *export_steps(), step("create_handles"), *export_steps(), step("export", version="AC1009")))
    cases.append(case("load/r12/seed", text_init(tables12(), "AC1009", "20"), step("create_handles"), *export_steps(["AC1009", "AC1015"])))
    cases.append(case("load/r12-as-2000", text_init(tables12(), "AC1015"), step("create_handles"), *export_steps(["AC1015", "AC1009"])))
    cases.append(case("load/2000-as-r12", text_init(tables2000(), "AC1009"), step("create_handles"), *export_steps(["AC1015", "AC1009"])))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_load_structure_errors(tmp_path):
    layer = rec2000("LAYER", "AcDbLayerTableRecord", "10", "2", (2, "A"), (70, 0))
    table = head2000("LAYER", "2", 1) + layer
    texts = {
        "no-tables-section": lines((0, "SECTION"), (2, "HEADER"), (0, "ENDSEC")),
        "empty-text": "",
        "empty-section": SECTION_HEAD + ENDSEC,
        "missing-endtab": SECTION_HEAD + table + ENDSEC,
        "missing-endsec": SECTION_HEAD + table + ENDTAB,
        "unknown-table": SECTION_HEAD + head2000("FOO", "2", 0) + ENDTAB + ENDSEC,
        "table-without-name": SECTION_HEAD + lines((0, "TABLE"), (5, "2")) + ENDTAB + ENDSEC,
        "endtab-first": SECTION_HEAD + ENDTAB + ENDSEC,
        "entries-before-table": SECTION_HEAD + layer + ENDSEC,
        "entries-after-endtab": SECTION_HEAD + table + ENDTAB + layer + ENDSEC,
        "two-tables-no-endtab": SECTION_HEAD + table + head2000("LTYPE", "3", 0) + ENDTAB + ENDSEC,
        "table-twice": SECTION_HEAD + table + ENDTAB + table + ENDTAB + ENDSEC,
        "foreign-entry": SECTION_HEAD + table + lines((0, "LINE"), (5, "50"), (8, "0")) + ENDTAB + ENDSEC,
        "wrong-entry-type": SECTION_HEAD + table + rec2000("LTYPE", "AcDbLinetypeTableRecord", "51", "2", (2, "X"), (70, 0)) + ENDTAB + ENDSEC,
        "nameless-layer": SECTION_HEAD + head2000("LAYER", "2", 1) + rec2000("LAYER", "AcDbLayerTableRecord", "10", "2", (70, 0)) + ENDTAB + ENDSEC,
        "nameless-style": SECTION_HEAD + head2000("STYLE", "2", 1) + rec2000("STYLE", "AcDbTextStyleTableRecord", "10", "2", (70, 0)) + ENDTAB + ENDSEC,
        "nameless-ltype": SECTION_HEAD + head2000("LTYPE", "2", 1) + rec2000("LTYPE", "AcDbLinetypeTableRecord", "10", "2", (70, 0)) + ENDTAB + ENDSEC,
        "duplicate-names": SECTION_HEAD + head2000("LAYER", "2", 2) + layer + rec2000("LAYER", "AcDbLayerTableRecord", "11", "2", (2, "a"), (70, 1)) + ENDTAB + ENDSEC,
        "duplicate-handles": SECTION_HEAD + head2000("LAYER", "2", 2) + layer + rec2000("LAYER", "AcDbLayerTableRecord", "10", "2", (2, "B"), (70, 1)) + ENDTAB + ENDSEC,
        "bad-handle": SECTION_HEAD + head2000("LAYER", "2", 1) + rec2000("LAYER", "AcDbLayerTableRecord", "zz", "2", (2, "B")) + ENDTAB + ENDSEC,
        "zero-handle": SECTION_HEAD + head2000("LAYER", "2", 1) + rec2000("LAYER", "AcDbLayerTableRecord", "0", "2", (2, "B")) + ENDTAB + ENDSEC,
        "head-no-handle": SECTION_HEAD + lines((0, "TABLE"), (2, "LAYER"), (70, 0)) + ENDTAB + ENDSEC,
        "bad-tag": lines((0, "SECTION"), ("x", "y")),
        "section-too-short": lines((0, "SECTION")) + ENDSEC,
        "unterminated-appdata": SECTION_HEAD + table + lines((0, "LAYER"), (102, "{APP"), (1, "x")) + ENDTAB + ENDSEC,
        "with-eof": SECTION_HEAD + table + ENDTAB + ENDSEC + lines((0, "EOF")),
        "vport-dxftype-mismatch": SECTION_HEAD + head2000("VPORT", "2", 0) + layer + ENDTAB + ENDSEC,
    }
    steps = [*inspect_steps(), step("create_handles"), *export_steps(["AC1015", "AC1009"])]
    cases = [case(f"structure/{k}", text_init(t), *steps) for k, t in texts.items()]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_load_from_entities(tmp_path):
    head = SECTION_HEAD
    lay_head = head2000("LAYER", "2", 1)
    lay = rec2000("LAYER", "AcDbLayerTableRecord", "10", "2", (2, "A"), (70, 0))
    lay2 = lines((0, "LAYER"), (2, "B"), (70, 0), (62, 3))
    cases = {
        "ok": [head, lay_head, lay, ENDTAB],
        "head-only": [head],
        "empty-list": [],
        "wrong-section": [lines((0, "SECTION"), (2, "CLASSES")), lay_head, lay],
        "not-section": [lay_head, lay],
        "section-without-name": [lines((0, "SECTION")), lay_head],
        "no-handle-entry": [head, lay_head, lay2, ENDTAB],
        "no-endtab": [head, lay_head, lay],
        "empty-entity": [head, ""],
        "unknown-type": [head, lines((0, "FOO"), (5, "33"))],
        "unknown-type-nohandle": [head, lines((0, "FOO"), (1, "x"))],
        "first-tag-not-zero": [head, lines((1, "LAYER"), (2, "x"))],
        "bad-int": [head, lay_head, lines((0, "LAYER"), (2, "A"), (70, "x")), ENDTAB],
        "appdata-and-xdata": [head, lay_head, lines((0, "LAYER"), (5, "10"), (102, "{APP"), (1, "in"), (102, "}"), (330, "2"), (2, "A"), (1001, "X"), (1000, "d"), (1040, 1.5), (1010, 1.0), (1020, 2.0), (1030, 3.0)), ENDTAB],
        "reactors": [head, lay_head, lines((0, "LAYER"), (5, "10"), (102, "{ACAD_REACTORS"), (330, "BB"), (330, "AA"), (330, "20"), (102, "}"), (330, "2"), (2, "A")), ENDTAB],
        "xdict": [head, lay_head, lines((0, "LAYER"), (5, "10"), (102, "{ACAD_XDICTIONARY"), (360, "AB"), (102, "}"), (330, "2"), (2, "A")), ENDTAB],
        "lowercase-handle": [head, lay_head, rec2000("LAYER", "AcDbLayerTableRecord", "abc", "2", (2, "A")), ENDTAB],
        "float-values": [head, lay_head, lines((0, "LAYER"), (5, "10"), (2, "A"), (62, "5.7"), (70, "3")), ENDTAB],
    }
    steps = [*inspect_steps(), step("create_handles"), *export_steps(["AC1015", "AC1009"])]
    all_cases = [case(f"entities/{k}", entities_init(*texts), *steps) for k, texts in cases.items()]
    assert_parity(all_cases, expected, tmp_path, PKG, BIN)


def test_new_entries(tmp_path):
    attribs = {
        "VPORT": {"lower_left": [0.5, 0.25, 9.0], "center": [1, 2], "flags": 1, "ucs_origin": [1, 2, 3]},
        "LTYPE": {"description": "d", "pattern": [1.0, 0.5, -0.5]},
        "LAYER": {"color": 3, "linetype": "DASHED", "flags": 1, "plot": 0},
        "STYLE": {"font": "arial.ttf", "width": 0.8, "flags": 0},
        "VIEW": {"height": 4.0, "center": [1, 2], "target": [0, 0, 1]},
        "UCS": {"origin": [1, 2, 3], "xaxis": [1, 0, 0], "yaxis": [0, 1, 0]},
        "APPID": {"flags": 0},
        "DIMSTYLE": {"dimscale": 2.0, "dimtad": 1, "dimpost": "<>mm"},
        "BLOCK_RECORD": {"layout": "AB", "explode": 1},
    }
    cases = []
    for version in ("AC1009", "AC1015", "AC1021", "AC1032"):
        steps = []
        for t in STATE_ORDER:
            steps.append(step("new", table=t, name="N1", attribs=attribs[t]))
            steps.append(step("new", table=t, name="n1", attribs={}))
            steps.append(step("new", table=t, name="N2"))
            steps.append(step("get", table=t, name="n1"))
        cases.append(case(f"new/{version}", new(version), *steps, *inspect_steps(), *export_steps([version, "AC1015", "AC1009"])))
    bad = [
        step("new", table="LAYER", name="A", attribs={"bogus": 1}),
        step("new", table="LAYER", name="B", attribs={"flags": "x"}),
        step("new", table="LAYER", name="C", attribs={"color": 300}),
        step("new", table="LAYER", name=5),
        step("new", table="LAYER", name=None),
        step("new", table="LAYER", name="D", attribs={"handle": "AAA"}),
        step("new", table="LAYER", name="E", attribs={"linetype": None}),
        step("new", table="LAYER", name="F", attribs={"true_color": 5, "plot": 2}),
        step("new", table="LAYER", name="G", attribs={"lineweight": 25}),
        step("new", table="LAYER", name="H", attribs={"lineweight": 26}),
        step("new", table="LAYER", name="I", attribs={"name": "X"}),
        step("new", table="APPID", name="A", attribs={"flags": [1]}),
        step("new", table="STYLE", name="S", attribs={"font": 5}),
    ]
    cases.append(case("new/bad", new(), *bad, *inspect_steps()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_specialised_adds(tmp_path):
    steps = [
        step("add_layer", table="LAYER", name="a"),
        step("add_layer", table="LAYER", name="a"),
        step("add_layer", table="LAYER", name="b", color=5, linetype="DASHED", lineweight=25, plot=False, true_color=0xFF00FF),
        step("add_layer", table="LAYER", name="c", color=-1),
        step("add_layer", table="LAYER", name="d", color=258),
        step("add_layer", table="LAYER", name="e", lineweight=26),
        step("add_layer", table="LAYER", name="f", color=257, lineweight=-3),
        step("add_layer", table="LAYER", name="g", dxfattribs={"flags": 1}),
        step("add_layer", table="LAYER", name="h", color="1"),
        step("add_layer", table="LAYER", name="i", true_color="x"),
        step("add_layer", table="LAYER", name=7),
        step("add_ltype", table="LTYPE", name="dash", pattern=[1.0, 0.5, -0.5], description="Dash"),
        step("add_ltype", table="LTYPE", name="dash", pattern=[1.0]),
        step("add_ltype", table="LTYPE", name="dot", pattern=[0.5, 0.0, -0.5]),
        step("add_ltype", table="LTYPE", name="solid", pattern=[0.0]),
        step("add_ltype", table="LTYPE", name="empty", pattern=[]),
        step("add_ltype", table="LTYPE", name="ints", pattern=[2, 1, -1]),
        step("add_ltype", table="LTYPE", name="strs", pattern=["1", "2"]),
        step("add_ltype", table="LTYPE", name="none", pattern=[None]),
        step("add_ltype", table="LTYPE", name="nested", pattern=[[1]]),
        step("add_ltype", table="LTYPE", name="bool", pattern=[True, False]),
        step("add_style", table="STYLE", name="st", font="arial.ttf"),
        step("add_style", table="STYLE", name="st", font="x.ttf"),
        step("add_style", table="STYLE", name="st2", font="simplex.shx", dxfattribs={"width": 0.5}),
        step("add_shx", table="STYLE", name="gdt.shx"),
        step("add_shx", table="STYLE", name="gdt.shx"),
        step("add_shx", table="STYLE", name="GDT.SHX"),
        step("find_shx", table="STYLE", name="GDT.shx"),
        step("find_shx", table="STYLE", name="none.shx"),
        step("get_shx", table="STYLE", name="gdt.shx"),
        step("get_shx", table="STYLE", name="new.shx"),
        step("discard_shx", table="STYLE", name="gdt.shx"),
        step("discard_shx", table="STYLE", name="gdt.shx"),
        step("add", table="APPID", name="MYAPP"),
        step("add", table="APPID", name="MYAPP"),
        step("add", table="VIEW", name="v", dxfattribs={"height": 3.0}),
        step("add", table="UCS", name="u"),
        step("add", table="DIMSTYLE", name="dim", dxfattribs={"dimtxt": 0.35}),
        step("add", table="BLOCK_RECORD", name="blk"),
        step("add", table="VPORT", name="*Active", dxfattribs={"center": [1, 2]}),
        step("add", table="VPORT", name="*ACTIVE"),
        step("get_config", table="VPORT", name="*active"),
        step("get_config", table="VPORT", name="none"),
        step("get", table="VPORT", name="*Active"),
    ]
    cases = [
        case(f"add/{version}", new(version), *steps, *inspect_steps(), *export_steps([version, "AC1009", "AC1015"]))
        for version in ("AC1009", "AC1015", "AC1021", "AC1032")
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_remove_discard_duplicate(tmp_path):
    def base():
        return text_init(tables2000())

    steps_layers = [
        step("duplicate", table="LAYER", name="walls", new_name="Copy"),
        step("duplicate", table="LAYER", name="walls", new_name="copy"),
        step("duplicate", table="LAYER", name="walls", new_name="0"),
        step("duplicate", table="LAYER", name="nope", new_name="x"),
        step("duplicate", table="LAYER", name="walls", new_name=5),
        step("duplicate", table="LAYER", name="walls", new_name="bad<name>"),
        step("duplicate", table="LTYPE", name="dashed", new_name="dashed2"),
        step("duplicate", table="STYLE", name="big", new_name="big2"),
        step("duplicate", table="VPORT", name="*active", new_name="x"),
        step("remove", table="LAYER", name="Copy"),
        step("remove", table="LAYER", name="Copy"),
        step("remove", table="LAYER", name="walls"),
        step("remove", table="LTYPE", name="ByBlock"),
        step("remove", table="VPORT", name="*ACTIVE"),
        step("remove", table="VPORT", name="*ACTIVE"),
        step("discard", table="APPID", name="ACAD"),
        step("discard", table="APPID", name="ACAD"),
        step("discard", table="APPID", name=None),
        step("add", table="APPID", name="ACAD"),
        step("new", table="LAYER", name="afterwards"),
        step("create_handles"),
    ]
    cases = [case("dup-remove/loaded", base(), *steps_layers, *inspect_steps(), *export_steps(["AC1015", "AC1009"]))]
    cases.append(case("dup-remove/new", new(), step("add_layer", table="LAYER", name="a"), step("duplicate", table="LAYER", name="a", new_name="b"), step("remove", table="LAYER", name="a"), step("new", table="LAYER", name="c"), *inspect_steps(), *export_steps(["AC1015"])))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_export_table_and_owner_handles(tmp_path):
    steps = [step("export_table", table=t, version=v) for t in STATE_ORDER for v in ("AC1009", "AC1015", "AC1021")]
    cases = [
        case("export-table/new", new(), *steps),
        case("export-table/loaded", text_init(tables2000()), *steps),
        case("export-table/r12-no-handles", text_init(tables12(), "AC1009"), *steps, step("create_handles"), *steps),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def corpus() -> list[str]:
    found = set()
    for pattern in ("examples_dxf/*", "integration_tests/data/*"):
        for name in glob.glob(str(REPO_ROOT / pattern)):
            if name.lower().endswith(".dxf"):
                found.add(name)
    return sorted(found)


def file_facts(path: str) -> tuple[str, str]:
    """DXF version and handle seed as `Drawing` derives them."""
    version, seed = "AC1009", "1"
    try:
        sections = tag_lists_of_file(path)
        header_entities = sections.get("HEADER", [])
        if header_entities:
            header = HeaderSection.load(header_entities[0])
            version = header.get("$ACADVER", "AC1009")
            seed = _validate_handle_seed(header.get("$HANDSEED", "1"))
    except Exception:  # noqa: BLE001 - rejected files are covered by the front-end test
        pass
    if version in ("AC1012", "AC1014"):
        version = "AC1015"
    if version < "AC1009":
        version = "AC1009"
    return version, seed


def test_corpus_tables(tmp_path):
    cases = []
    for path in corpus():
        version, seed = file_facts(path)
        init = {"kind": "file", "path": path, "version": version, "seed": seed}
        steps = [step("create_handles"), step("digest", version=version)]
        case_ = case(f"corpus/{'/'.join(Path(path).parts[-2:])}", init, *steps)
        want = expected(case_)
        # Rust strings cannot hold lone surrogates from undecodable bytes
        if "ok" in want and want["ok"]["steps"][1] == {"error": "UnicodeEncodeError"}:
            continue
        cases.append(case_)
    assert len(cases) > 60
    assert_parity(cases, expected, tmp_path, PKG, BIN)
