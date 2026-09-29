# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: CLASSES section (`ClassesSection`, `DXFClass`) evaluated against Rust.

Python is the oracle. Each case builds a section (empty, from section text,
from entity texts or from a corpus file), replays scripted steps and reports
every step's result or exception type name plus the final state. Sections
are loaded lazily through `factory.load` exactly like `Drawing` does.

The document is a stand-in exposing `dxfversion` and the two `entitydb`
methods the section uses; `dxf_types_in_use()` returns a sorted list because
the real set iterates in hash-seed dependent order, which no port can match.
"""

from __future__ import annotations

import glob
import sys
from pathlib import Path

import pytest

from ezdxf.entities import factory
from ezdxf.entities.dxfclass import DXFClass
from ezdxf.filemanagement import dxf_file_info
from ezdxf.lldxf import loader, tagger
from ezdxf.lldxf.const import DXF12, DXF2000, DXF2004, DXF2007, DXF2010, DXF2013, DXF2018
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagWriter
from ezdxf.lldxf.tags import internal_tag_compiler
from ezdxf.lldxf.validator import is_binary_dxf_file, is_dxf_file
from ezdxf.sections import classes as classes_module
from ezdxf.sections.classes import ClassesSection

from ._bridge import REPO_ROOT, assert_parity
from ._pyval import decode, typed

PKG = "dxf-doc"
BIN = "classes_runner"

ALL_VERSIONS = [DXF12, DXF2000, "AC1012", "AC1014", DXF2004, DXF2007, DXF2010, DXF2013, DXF2018]
ATTR_NAMES = ["name", "cpp_class_name", "app_name", "flags", "instance_count", "was_a_proxy", "is_an_entity"]


def lines(*pairs) -> str:
    return "".join(f"{code:>3}\n{value}\n" for code, value in pairs)


def class_entity(name, cpp="AcDbFoo", app="App", flags=0, count=None, proxy=0, entity=0, extra=()):
    pairs = [(0, "CLASS"), (1, name), (2, cpp), (3, app), (90, flags)]
    if count is not None:
        pairs.append((91, count))
    pairs += [(280, proxy), (281, entity)]
    return lines(*pairs, *extra)


SECTION_HEAD = lines((0, "SECTION"), (2, "CLASSES"))

TESTCLASSES = (
    SECTION_HEAD
    + class_entity("ACDBDICTIONARYWDFLT", "AcDbDictionaryWithDefault", "ObjectDBX Classes", 0, 1)
    + class_entity("DICTIONARYVAR", "AcDbDictionaryVar", "ObjectDBX Classes", 0, 13)
    + class_entity("TABLESTYLE", "AcDbTableStyle", "ObjectDBX Classes", 4095, 1)
    + lines((0, "ENDSEC"))
)

EMPTYSEC = SECTION_HEAD + lines((0, "ENDSEC"))


class FakeEntity:
    def __init__(self, dxftype: str):
        self._type = dxftype

    def dxftype(self) -> str:
        return self._type


class FakeEntityDB:
    def __init__(self, types):
        self._types = list(types)

    def values(self):
        return [FakeEntity(t) for t in self._types]

    def dxf_types_in_use(self):
        return sorted(set(self._types))


class FakeDoc:
    def __init__(self, spec: dict):
        self.dxfversion = spec["version"]
        self.entitydb = FakeEntityDB(spec.get("types", []))


def entities_of_text(text: str, doc):
    sections = loader.load_dxf_structure(internal_tag_compiler(text), ignore_missing_eof=True)
    entities = sections.get("CLASSES")
    if entities is None:
        return None
    return (factory.load(ExtendedTags(e), doc) for e in entities)


def entities_of_file(path: str, doc):
    if is_binary_dxf_file(path):
        with open(path, "rb") as fp:
            data = fp.read()
        tag_iter = tagger.tag_compiler(tagger.binary_tags_loader(data))
    else:
        info = dxf_file_info(path)
        fp = open(path, mode="rt", encoding=info.encoding, errors="surrogateescape")
        tag_iter = tagger.tag_compiler(tagger.ascii_tags_loader(fp))
    sections = loader.load_dxf_structure(tag_iter)
    entities = sections.get("CLASSES")
    if entities is None:
        return None
    return (factory.load(ExtendedTags(e), doc) for e in entities)


def build(spec: dict) -> ClassesSection:
    doc = FakeDoc(spec["doc"]) if spec.get("doc") else None
    kind = spec["kind"]
    if kind == "new":
        return ClassesSection(doc)
    if kind == "text":
        return ClassesSection(doc, entities_of_text(spec["text"], doc))
    if kind == "file":
        return ClassesSection(doc, entities_of_file(spec["path"], doc))
    assert kind == "entities", kind
    entities = (factory.load(ExtendedTags.from_text(t), doc) for t in spec["entities"])
    return ClassesSection(doc, entities)


def attrs_of(dxfclass) -> list:
    return [[name, typed(dxfclass.dxf.get(name))] for name in ATTR_NAMES if dxfclass.dxf.hasattr(name)]


def make_class(pairs) -> DXFClass:
    dxfclass = DXFClass()
    dxfclass.update_dxf_attribs({k: decode(v) for k, v in pairs})
    return dxfclass


def export_text(section: ClassesSection, version: str) -> str:
    import io

    stream = io.StringIO()
    section.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def do_step(section: ClassesSection, s: dict):
    op = s["op"]
    if op == "len":
        return len(section.classes)
    if op == "keys":
        return [[typed(a), typed(b)] for a, b in section.classes.keys()]
    if op == "classes":
        return [attrs_of(c) for c in section]
    if op == "get":
        return attrs_of(section.get(s["name"]))
    if op == "add_class":
        section.add_class(s["name"])
        return None
    if op == "add_required":
        section.add_required_classes(s["version"])
        return None
    if op == "register":
        section.register([make_class(pairs) for pairs in s["classes"]])
        return None
    if op == "register_single":
        section.register(make_class(s["attrs"]))
        return None
    if op == "register_none":
        section.register(None)
        return None
    if op == "export":
        return export_text(section, s["version"])
    if op == "update_counters":
        section.update_instance_counters()
        return None
    raise AssertionError(op)


def state(section: ClassesSection) -> dict:
    return {
        "keys": [[typed(a), typed(b)] for a, b in section.classes.keys()],
        "classes": [attrs_of(c) for c in section],
    }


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
    return {"ok": {"steps": steps, "state": state(section)}}


def step(op: str, **kw) -> dict:
    return {"op": op, **kw}


def case(id: str, init: dict, *steps: dict) -> dict:
    return {"id": id, "init": init, "steps": list(steps)}


def new(doc=None) -> dict:
    return {"kind": "new", "doc": doc}


def entities_init(*texts, doc=None) -> dict:
    return {"kind": "entities", "entities": list(texts), "doc": doc}


def export_steps() -> list[dict]:
    return [step("export", version=v) for v in ALL_VERSIONS]


def inspect_steps() -> list[dict]:
    return [step("len"), step("keys"), step("classes")]


def test_generated_table_is_current():
    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import export_class_defs

    assert export_class_defs.DEFAULT_TARGET.read_text() == export_class_defs.render()


def test_class_definitions_are_all_known():
    assert len(classes_module.CLASS_DEFINITIONS) > 40


def test_add_class_and_export(tmp_path):
    names = list(classes_module.CLASS_DEFINITIONS) + ["UNKNOWN", "", "sun"]
    steps = [step("add_class", name=n) for n in names]
    steps += [step("add_class", name="SUN")]  # duplicate key is ignored
    cases = [case("add/all", new(), *steps, *inspect_steps(), *export_steps())]
    cases += [case(f"add/{n or 'empty'}", new(), step("add_class", name=n), *inspect_steps()) for n in names[:8]]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_required_classes(tmp_path):
    types_all = [
        "IMAGE", "PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY", "EXTRUDEDSURFACE",
        "LOFTEDSURFACE", "REVOLVEDSURFACE", "SWEPTSURFACE", "LINE", "HELIX", "WIPEOUT",
        "MPOLYGON", "ACAD_TABLE", "FOO", "LAYOUT", "SUN",
    ]
    cases = []
    for version in ALL_VERSIONS + ["", "R2000", "AC9999"]:
        cases.append(case(f"req/nodoc/{version}", new(), step("add_required", version=version), *inspect_steps(), step("export", version=DXF2018)))
        doc = {"version": DXF2018, "types": []}
        cases.append(case(f"req/doc-empty/{version}", new(doc), step("add_required", version=version), *inspect_steps()))
        doc = {"version": DXF2018, "types": types_all}
        cases.append(case(f"req/doc-all/{version}", new(doc), step("add_required", version=version), *inspect_steps(), step("export", version=DXF2018)))
    for t in types_all:
        doc = {"version": DXF2018, "types": [t]}
        cases.append(case(f"req/doc-{t}", new(doc), step("add_required", version=DXF2004), *inspect_steps()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_register_and_keys(tmp_path):
    sun1 = [["name", "SUN"], ["cpp_class_name", "AcDbSun1"]]
    sun2 = [["name", "SUN"], ["cpp_class_name", "AcDbSun2"]]
    cases = [
        case("reg/double-keys", new(), step("register", classes=[sun1, sun2]), *inspect_steps(), step("get", name="SUN")),
        case("reg/same-key-first-wins", new(), step("register", classes=[sun1, sun1 + [["flags", 5]]]), *inspect_steps()),
        case("reg/single", new(), step("register_single", attrs=sun1), *inspect_steps()),
        case("reg/none", new(), step("register_none"), *inspect_steps()),
        case("reg/empty-list", new(), step("register", classes=[]), *inspect_steps()),
        case("reg/no-name", new(), step("register", classes=[[["cpp_class_name", "X"]], [["flags", 1]], []]), *inspect_steps(), *export_steps()),
        case("reg/get-missing", new(), step("get", name="NOPE"), step("register", classes=[sun1]), step("get", name="SUN"), step("get", name="AcDbSun1")),
        case("reg/get-first-match", new(), step("register", classes=[sun2, sun1]), step("get", name="SUN")),
        case("reg/unknown-attr", new(), step("register", classes=[sun1, [["name", "A"], ["bogus", 1]]]), *inspect_steps()),
        case("reg/handle-not-settable", new(), step("register", classes=[[["handle", "AB"]]]), *inspect_steps()),
        case("reg/cast-int-from-str", new(), step("register", classes=[[["name", "A"], ["flags", "12"], ["was_a_proxy", " 1 "]]]), *inspect_steps(), *export_steps()),
        case("reg/cast-int-from-float", new(), step("register", classes=[[["name", "A"], ["flags", 2.9], ["is_an_entity", True]]]), *inspect_steps()),
        case("reg/cast-bad-int", new(), step("register", classes=[[["name", "A"], ["flags", "x"]]]), *inspect_steps()),
        case("reg/cast-list-int", new(), step("register", classes=[[["name", "A"], ["flags", [1]]]]), *inspect_steps()),
        case("reg/cast-inf", new(), step("register", classes=[[["name", "A"], ["flags", {"float": "inf"}]]]), step("register", classes=[[["name", "B"], ["flags", {"float": "nan"}]]]), *inspect_steps()),
        case("reg/cast-str-from-int", new(), step("register", classes=[[["name", 5], ["cpp_class_name", 2.5], ["app_name", True]]]), *inspect_steps(), *export_steps()),
        case("reg/cast-str-from-list", new(), step("register", classes=[[["name", [1, "a"]], ["app_name", {"tuple": [1, 2]}]]]), *inspect_steps(), *export_steps()),
        case("reg/none-values", new(), step("register", classes=[[["name", None], ["flags", None], ["instance_count", None]]]), *inspect_steps(), *export_steps()),
        case("reg/newline-in-name", new(), step("register", classes=[[["name", "a\nb"]]]), *export_steps()),
        case("reg/cr-in-name", new(), step("register", classes=[[["name", "a\rb"]]]), *export_steps()),
        case("reg/negative-and-large-ints", new(), step("register", classes=[[["name", "A"], ["flags", -5], ["instance_count", 4294967296]]]), *export_steps()),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_update_instance_counters(tmp_path):
    types = ["IMAGE", "IMAGE", "LINE", "SUN", "IMAGEDEF"]
    classes = ["IMAGE", "IMAGEDEF", "IMAGEDEF_REACTOR", "RASTERVARIABLES", "SUN", "LAYOUT"]
    add = [step("add_class", name=n) for n in classes]
    cases = []
    for version in (DXF12, DXF2000, DXF2004, DXF2018):
        doc = {"version": version, "types": types}
        cases.append(case(f"count/{version}", new(doc), *add, step("update_counters"), *inspect_steps(), *export_steps()))
    cases.append(case("count/nodoc", new(), *add, step("update_counters"), *inspect_steps()))
    doc = {"version": DXF2004, "types": types}
    cases.append(case("count/nameless", new(doc), step("register", classes=[[["cpp_class_name", "X"]]]), step("update_counters"), *inspect_steps()))
    cases.append(case("count/twice", new(doc), *add, step("update_counters"), step("update_counters"), *inspect_steps()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_export_versions(tmp_path):
    reg = step("register", classes=[
        [["name", "A"], ["cpp_class_name", "AcDbA"], ["app_name", "APP"], ["flags", 3], ["instance_count", 7], ["was_a_proxy", 1], ["is_an_entity", 1]],
        [["name", "B"]],
        [["cpp_class_name", "OnlyCpp"]],
    ])
    cases = [case("export/versions", new(), reg, *export_steps()), case("export/empty", new(), *export_steps())]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_load_from_entities(tmp_path):
    a = class_entity("A", "AcDbA")
    b = class_entity("B", "AcDbB", count=3)
    head = SECTION_HEAD
    foo = lines((0, "FOO"), (1, "text"))
    line = lines((0, "LINE"), (8, "0"))
    cases = {
        "ok": [head, a, b],
        "head-only": [head],
        "empty-list": [],
        "wrong-section": [lines((0, "SECTION"), (2, "TABLES")), a],
        "not-section": [lines((0, "CLASS"), (1, "X")), a],
        "section-without-name": [lines((0, "SECTION")), a],
        "section-name-code": [lines((0, "SECTION"), (3, "CLASSES")), a],
        "section-extra-tags": [lines((0, "SECTION"), (2, "CLASSES"), (5, "1")), a],
        "ignored-foreign": [head, foo, a, line, b],
        "duplicate": [head, a, a, class_entity("A", "AcDbA", flags=9)],
        "same-name-two-cpp": [head, class_entity("SUN", "AcDbSun1"), class_entity("SUN", "AcDbSun2")],
        "missing-name": [head, lines((0, "CLASS"), (2, "AcDbX"), (90, 1))],
        "missing-all": [head, lines((0, "CLASS"))],
        "unknown-codes": [head, class_entity("A", extra=[(300, "extra"), (999, "comment"), (40, "1.5"), (10, "1"), (20, "2")])],
        "duplicate-codes": [head, lines((0, "CLASS"), (1, "FIRST"), (1, "SECOND"), (2, "cpp"), (90, 1), (90, 2))],
        "with-subclass-marker": [head, lines((0, "CLASS"), (1, "A"), (100, "AcDbClass"), (2, "cpp"), (90, 5))],
        "with-xdata": [head, class_entity("A", extra=[(1001, "APP"), (1000, "data")])],
        "with-appdata": [head, lines((0, "CLASS"), (102, "{APP"), (1, "inner"), (102, "}"), (1, "A"), (2, "cpp"))],
        "unterminated-appdata": [head, lines((0, "CLASS"), (102, "{APP"), (1, "A"))],
        "first-tag-not-zero": [head, lines((1, "CLASS"), (2, "cpp"))],
        "bad-int": [head, lines((0, "CLASS"), (1, "A"), (90, "x"))],
        "bad-order-error": [lines((0, "CLASS"), (1, "X")), lines((0, "CLASS"), (102, "{APP"), (1, "A"))],
        "error-after-head": [head, lines((0, "CLASS"), (102, "{APP"), (1, "A"))],
        "empty-entity": [head, ""],
        "no-values": [head, lines((0, "CLASS"), (1, "A")), lines((0, "CLASS"), (2, "B"), (280, 1))],
    }
    steps = [*inspect_steps(), *export_steps()]
    docs = [None, {"version": DXF2018, "types": ["IMAGE"]}]
    all_cases = []
    for name, texts in cases.items():
        for i, doc in enumerate(docs):
            all_cases.append(case(f"load/{name}/{i}", entities_init(*texts, doc=doc), *steps))
    assert_parity(all_cases, expected, tmp_path, PKG, BIN)


def test_load_from_section_text(tmp_path):
    texts = {
        "testclasses": TESTCLASSES,
        "emptysec": EMPTYSEC,
        "no-classes-section": lines((0, "SECTION"), (2, "HEADER"), (0, "ENDSEC")),
        "empty-text": "",
        "no-endsec": SECTION_HEAD + class_entity("A"),
        "endsec-only": lines((0, "ENDSEC")),
        "nested-section": SECTION_HEAD + lines((0, "SECTION"), (2, "X")),
        "two-classes-sections": TESTCLASSES + EMPTYSEC,
        "with-eof": TESTCLASSES + lines((0, "EOF")),
        "bad-tag": lines((0, "SECTION"), ("x", "y")),
        "point-tag": SECTION_HEAD + class_entity("A", extra=[(10, "1.0"), (20, "2.0")]),
    }
    steps = [*inspect_steps(), *export_steps(), step("update_counters")]
    docs = [None, {"version": DXF2004, "types": ["TABLESTYLE", "TABLESTYLE", "SUN"]}]
    cases = [case(f"text/{k}/{i}", {"kind": "text", "text": t, "doc": d}, *steps) for k, t in texts.items() for i, d in enumerate(docs)]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_round_trip_of_python_test_data(tmp_path):
    # `test_402_classessection.test_write`: export equals the compiled input
    doc = {"version": DXF2004, "types": []}
    cases = [
        case("round-trip/testclasses", {"kind": "text", "text": TESTCLASSES, "doc": doc}, step("export", version=DXF2004)),
        case("round-trip/empty", {"kind": "text", "text": EMPTYSEC, "doc": doc}, step("export", version=DXF2004)),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)
    assert expected(cases[0])["ok"]["steps"][0]["ok"] == TESTCLASSES
    assert expected(cases[1])["ok"]["steps"][0]["ok"] == EMPTYSEC


def corpus() -> list[str]:
    found = set()
    for pattern in ("examples_dxf/*", "integration_tests/data/*"):
        for name in glob.glob(str(REPO_ROOT / pattern)):
            if name.lower().endswith(".dxf"):
                found.add(name)
    return sorted(found)


def test_corpus_classes(tmp_path):
    cases = []
    for path in corpus():
        init = {"kind": "file", "path": path, "doc": None}
        try:
            build(init)
        except Exception:  # noqa: BLE001 - rejected files are covered by the front-end test
            continue
        rel = "/".join(Path(path).parts[-2:])
        doc = {"version": DXF2018, "types": ["IMAGE", "LINE"]}
        cases.append(case(f"corpus/{rel}", init, *inspect_steps(), *export_steps()))
        cases.append(case(f"corpus-doc/{rel}", {**init, "doc": doc}, step("update_counters"), step("add_required", version=DXF2018), *inspect_steps(), step("export", version=DXF2018)))
    assert len(cases) > 100
    assert_parity(cases, expected, tmp_path, PKG, BIN)
