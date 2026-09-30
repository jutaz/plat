# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: OBJECTS section (`ObjectsSection`, typed DXF objects and
`DXFTagStorage`) evaluated against Rust.

Python is the oracle. The harness is shared with the BLOCKS section parity
test (`test_blocks_section_parity`): cases load an OBJECTS section (opt-in
`load_objects`) into the stand-in document and compare the export, the object
count and the state of every object.

Rust loads the object types listed in `object_defs.json` (typed) and keeps every
type Python does not register as tag storage; other registered types are
reported `Unsupported` (the corpus test filters them).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from ._bridge import REPO_ROOT, assert_parity
from .test_blocks_section_parity import BIN, PKG, blocks_supported, expected
from .test_tables_section_parity import ENDSEC, VERSIONS, case, corpus, file_facts, lines, step, tag_lists_of_file

OBJECT_DEFS = REPO_ROOT / "rust" / "crates" / "dxf-doc" / "data" / "object_defs.json"


def text_init(text, version="AC1015", seed="1000") -> dict:
    return {"kind": "text", "text": text, "version": version, "seed": seed, "load_entities": False, "load_objects": True}


def head(name="OBJECTS"):
    return lines((0, "SECTION"), (2, name))


def steps(version):
    return [step("objects_len"), step("objects_state"), step("objects_export", version=version), step("state")]


def section(*objects, name="OBJECTS") -> str:
    return head(name) + "".join(objects) + ENDSEC


def obj(dxftype, handle, owner, *subs, pre=(), post=()):
    """Object text: `subs` are (marker, [(code, value), ...])."""
    pairs = [(0, dxftype), (5, handle), *pre, (330, owner)]
    for marker, body in subs:
        pairs += body if marker is None else [(100, marker), *body]
    return lines(*pairs, *post)


def dictionary(handle="A0", owner="0", entries=(("K1", "B1"), ("K2", "B2")), code=350, flags=(), **kw):
    body = [*flags]
    for key, value in entries:
        body += [(3, key), (code, value)]
    return obj("DICTIONARY", handle, owner, ("AcDbDictionary", body), **kw)


def dictvar(handle="A1", value="Hello"):
    return obj("DICTIONARYVAR", handle, "A0", ("DictionaryVariables", [(280, 0), (1, value)]))


def raster(handle="A2"):
    return obj("RASTERVARIABLES", handle, "A0", ("AcDbRasterVariables", [(90, 0), (70, 1), (71, 1), (72, 0)]))


def wipeout(handle="A3"):
    return obj("WIPEOUTVARIABLES", handle, "A0", ("AcDbWipeoutVariables", [(70, 0)]))


def sun(handle="A4"):
    return obj(
        "SUN", handle, "A0",
        ("AcDbSun", [(90, 1), (290, 1), (63, 7), (421, 16777215), (40, 1.0), (291, 1), (91, 2456000), (92, 43200), (292, 0), (70, 0), (71, 1024), (280, 1)]),
    )


def placeholder(handle="A5"):
    return obj("ACDBPLACEHOLDER", handle, "A0")


def wdflt(handle="A6", default="A5", entries=(("Standard", "A5"),)):
    body = []
    for key, value in entries:
        body += [(3, key), (350, value)]
    return obj(
        "ACDBDICTIONARYWDFLT", handle, "A0",
        ("AcDbDictionary", [(281, 1), *body]),
        ("AcDbDictionaryWithDefault", [(340, default)]),
    )


def xrecord(handle="A7", cloning=1, payload=((102, "x"), (1, "text"), (40, 2.5), (90, 7))):
    return obj("XRECORD", handle, "A0", ("AcDbXrecord", [(280, cloning), *payload]))


def storage(handle="A8", dxftype="SCALE"):
    return obj(
        dxftype, handle, "A0",
        ("AcDbScale", [(70, 0), (300, "1:1"), (140, 1.0), (141, 1.0), (290, 0)]),
    )


def mleaderstyle(handle="A9"):
    return obj("MLEADERSTYLE", handle, "A0", ("AcDbMLeaderStyle", [(179, 2), (170, 2), (171, 1), (173, 1)]))


def layout(handle="AA", name="Layout1", plot=((70, 1024 + 688), (72, 1), (74, 5)), lay=((70, 1), (71, 1), (10, 0.0), (20, 0.0), (11, 420.0), (21, 297.0), (330, "1F"), (331, "2F"))):
    return obj(
        "LAYOUT", handle, "A0",
        ("AcDbPlotSettings", [(1, ""), (2, "none_device"), (4, "A3"), (40, 7.5), *plot, (7, "acad.ctb"), (142, 1.0), (143, 1.0), (333, "3F")]),
        ("AcDbLayout", [(1, name), *lay]),
    )


def mlinestyle(handle="AB", body=((2, "Standard"), (70, 1), (3, "desc"), (62, 5), (51, 90.0), (52, 90.0), (71, 2), (49, 0.5), (62, 1), (6, "BYLAYER"), (49, -0.5), (62, 2), (6, "DASHED"))):
    return obj("MLINESTYLE", handle, "A0", ("AcDbMlineStyle", [*body]))


def sortents(handle="AC", pairs=(("1F", "1F"), ("2F", "9"))):
    body = [(330, "1A")]
    for entity, sort in pairs:
        body += [(331, entity), (5, sort)]
    return obj("SORTENTSTABLE", handle, "A0", ("AcDbSortentsTable", body))


def fieldlist(handle="AD", handles=("1F", "2F")):
    return obj(
        "FIELDLIST", handle, "A0",
        ("AcDbIdSet", [(90, 3), *[(330, h) for h in handles]]),
        ("AcDbFieldList", []),
    )


def material(handle="AE", body=None, matrix43=16, matrix47=16, extra=()):
    body = body if body is not None else [(1, "Mat"), (2, "d"), (70, 1), (40, 0.5), (90, 5), (71, 1), (41, 0.25), (91, 77)]
    body = [*body, *[(43, float(i)) for i in range(matrix43)], (73, 2), *[(47, float(i) + 0.5) for i in range(matrix47)], *extra, (94, 12)]
    return obj("MATERIAL", handle, "A0", ("AcDbMaterial", body))


def visualstyle(handle="AF", body=((2, "desc"), (70, 1), (177, 0), (291, 1), (301, "x"), (1, "tail"))):
    return obj("VISUALSTYLE", handle, "A0", ("AcDbVisualStyle", [*body]))


def spatial(handle="B6", verts=((0.0, 0.0), (5.0, 3.0)), matrices=24, body=((210, 0.0), (220, 0.0), (230, 1.0), (71, 1), (72, 1), (40, 2.5), (73, 0), (41, 9.0))):
    vertices = [(10, v[0]) if i == 0 else (20, v[1]) for v in verts for i in range(2)]
    tags = [(70, len(verts)), *vertices, *body[:3], *body[3:]]
    tags = [t for t in tags if t[0] != 40] + [(40, float(i) + 0.25) for i in range(matrices)]
    return obj("SPATIAL_FILTER", handle, "A0", ("AcDbFilter", []), ("AcDbSpatialFilter", tags))


def group(handle="B7", handles=("1F", "2F", "1F")):
    return obj("GROUP", handle, "A0", ("AcDbGroup", [(300, "d"), (70, 1), (71, 0), *[(340, h) for h in handles]]))


TYPED = {
    "spatial": spatial(),
    "group": group(),
    "material": material(),
    "visualstyle": visualstyle(),
    "mlinestyle": mlinestyle(),
    "sortents": sortents(),
    "fieldlist": fieldlist(),
    "layout": layout(),
    "layout-model": layout(name="Model", plot=((70, 688),)),
    "layout-model-lower": layout(name="model"),
    "dictionary": dictionary(),
    "dictvar": dictvar(),
    "raster": raster(),
    "wipeout": wipeout(),
    "sun": sun(),
    "placeholder": placeholder(),
    "wdflt": wdflt(),
    "xrecord": xrecord(),
    "storage": storage(),
    "mleaderstyle": mleaderstyle(),
}


def test_generated_object_defs_are_current():
    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import export_object_defs

    assert export_object_defs.DEFAULT_TARGET.read_text() == export_object_defs.render()


def test_typed_objects(tmp_path):
    cases = []
    for v in VERSIONS:
        for label, text in TYPED.items():
            cases.append(case(f"objects/{v}/{label}", text_init(section(text), v), *steps(v)))
        cases.append(case(f"objects/{v}/all", text_init(section(*TYPED.values()), v), *steps(v)))
        cases.append(case(f"objects/{v}/empty", text_init(section(), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_layout_variants(tmp_path):
    variants = {
        "defaults": obj("LAYOUT", "AA", "A0", ("AcDbPlotSettings", []), ("AcDbLayout", [])),
        "no-layout-sub": obj("LAYOUT", "AA", "A0", ("AcDbPlotSettings", [(1, "x")])),
        "no-subs": obj("LAYOUT", "AA", "A0"),
        "bad-units": layout(plot=((72, 9),)),
        "bad-dpi": layout(plot=((78, 5),)),
        "bad-rotation": layout(plot=((73, 8),)),
        "bad-ucs-type": layout(lay=((76, 99),)),
        "null-axis": layout(lay=((16, 0.0), (26, 0.0), (36, 0.0))),
        "negative-unit-factor": layout(plot=((147, -1.0),)),
        "extents": layout(lay=((14, 1.0), (24, 2.0), (34, 3.0), (15, 4.0), (25, 5.0), (35, 6.0))),
        "reactors": layout().replace("330\nA0\n", "102\n{ACAD_REACTORS\n330\n1F\n102\n}\n330\nA0\n", 1),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"layout/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_mline_sort_field_variants(tmp_path):
    variants = {
        "mline-no-elements": mlinestyle(body=((2, "S"), (70, 0))),
        "mline-count-only": mlinestyle(body=((2, "S"), (71, 0))),
        "mline-defaults": mlinestyle(body=((2, "S"), (71, 1), (49, 1.5))),
        "mline-color-first": mlinestyle(body=((2, "S"), (71, 1), (62, 3), (49, 1.5))),
        "mline-linetype-first": mlinestyle(body=((2, "S"), (71, 1), (6, "X"), (49, 1.5))),
        "mline-attrs-after": mlinestyle(body=((71, 1), (49, 1.5), (2, "late"))),
        "mline-bad-fill": mlinestyle(body=((2, "S"), (62, 999))),
        "mline-missing-sub": obj("MLINESTYLE", "AB", "A0"),
        "mline-int-offset": mlinestyle(body=((2, "S"), (71, 1), (49, 1))),
        "sort-empty": sortents(pairs=()),
        "sort-dup": sortents(pairs=(("1F", "1"), ("2F", "2"), ("1F", "3"))),
        "sort-bad-code": obj("SORTENTSTABLE", "AC", "A0", ("AcDbSortentsTable", [(330, "1A"), (330, "1F"), (5, "1")])),
        "sort-bad-sort-code": obj("SORTENTSTABLE", "AC", "A0", ("AcDbSortentsTable", [(330, "1A"), (331, "1F"), (330, "1")])),
        "sort-odd": obj("SORTENTSTABLE", "AC", "A0", ("AcDbSortentsTable", [(330, "1A"), (331, "1F"), (5, "1"), (331, "2F")])),
        "sort-no-owner-tag": obj("SORTENTSTABLE", "AC", "A0", ("AcDbSortentsTable", [(331, "1F"), (5, "1")])),
        "sort-missing-sub": obj("SORTENTSTABLE", "AC", "A0"),
        "field-empty": fieldlist(handles=()),
        "field-one-sub": obj("FIELDLIST", "AD", "A0", ("AcDbIdSet", [(90, 3), (330, "1F")])),
        "field-no-flags": obj("FIELDLIST", "AD", "A0", ("AcDbIdSet", [(330, "1F")]), ("AcDbFieldList", [])),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"mix/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_material_visualstyle_variants(tmp_path):
    variants = {
        "mat-no-matrix": material(matrix43=0, matrix47=0),
        "mat-short-matrix": material(matrix43=15, matrix47=3),
        "mat-two-43": material(matrix43=32),
        "mat-three-43-runs": material(matrix43=40),
        "mat-other-matrices": material(matrix43=0, matrix47=0, extra=[(t, float(i)) for t in (49, 142, 144, 147) for i in range(16)]),
        "mat-defaults": obj("MATERIAL", "AE", "A0", ("AcDbMaterial", [])),
        "mat-missing-sub": obj("MATERIAL", "AE", "A0"),
        "vs-no-291": visualstyle(body=((2, "d"), (70, 1))),
        "vs-empty": obj("VISUALSTYLE", "AF", "A0", ("AcDbVisualStyle", [])),
        "vs-missing-sub": obj("VISUALSTYLE", "AF", "A0"),
        "vs-291-last": visualstyle(body=((2, "d"), (291, 0))),
        "vs-two-291": visualstyle(body=((2, "d"), (291, 0), (291, 1), (177, 7))),
        "vs-attrs-after": visualstyle(body=((291, 1), (2, "late"), (70, 3))),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"mv/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_spatial_group_variants(tmp_path):
    variants = {
        "spatial-no-matrix": spatial(matrices=0),
        "spatial-short-matrix": spatial(matrices=23),
        "spatial-long-matrix": spatial(matrices=30),
        "spatial-no-vertices": spatial(verts=()),
        "spatial-flags": spatial(body=((71, 0), (72, 0), (73, 1), (41, 4.0))),
        "spatial-null-extrusion": spatial(body=((210, 0.0), (220, 0.0), (230, 0.0))),
        "spatial-missing-sub": obj("SPATIAL_FILTER", "B6", "A0", ("AcDbFilter", [])),
        "spatial-no-filter-sub": obj("SPATIAL_FILTER", "B6", "A0", ("AcDbSpatialFilter", [(71, 0)])),
        "group-empty": group(handles=()),
        "group-missing-sub": obj("GROUP", "B7", "A0"),
        "group-bad-flag": obj("GROUP", "B7", "A0", ("AcDbGroup", [(70, 5), (71, 7)])),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"sg/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_dictionary_variants(tmp_path):
    variants = {
        "code360": dictionary(code=360),
        "flags": dictionary(flags=[(280, 1), (281, 3)]),
        "empty": dictionary(entries=()),
        "dup-key": dictionary(entries=(("K", "B1"), ("J", "B2"), ("K", "B3"))),
        "empty-key": dictionary(entries=(("", "B1"), ("K", "B2"))),
        "bad-cloning": dictionary(flags=[(281, 9)]),
        "bad-hard-owned": dictionary(flags=[(280, 7)]),
        "reactors": dictionary(pre=[(102, "{ACAD_REACTORS"), (330, "1F"), (330, "0F"), (102, "}")]),
        "appdata": dictionary(pre=[(102, "{APP"), (1, "x"), (102, "}")]),
        "xdict": dictionary(pre=[(102, "{ACAD_XDICTIONARY"), (360, "FF"), (102, "}")]),
        "bad-xdict": dictionary(pre=[(102, "{ACAD_XDICTIONARY"), (1, "FF"), (102, "}")]),
        "xdata": dictionary(post=[(1001, "APP"), (1000, "data"), (1070, 5)]),
        "no-owner-handle": obj("DICTIONARY", "A0", "0", ("AcDbDictionary", [(3, "K"), (350, "B")])).replace("  5\nA0\n", ""),
        "wdflt-default-missing": obj("ACDBDICTIONARYWDFLT", "A6", "A0", ("AcDbDictionary", [(3, "K"), (350, "B")])),
        "wdflt-no-entries": wdflt(entries=()),
        "two-dicts": dictionary("A0") + dictionary("B0", entries=(("X", "C1"),)),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"dict/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_xrecord_and_storage_variants(tmp_path):
    variants = {
        "no-cloning": xrecord(cloning=None, payload=((1, "a"), (10, (1.0, 2.0, 3.0)))),
        "bad-cloning": xrecord(cloning=9),
        "empty": obj("XRECORD", "A7", "A0", ("AcDbXrecord", [])),
        "cloning-only": obj("XRECORD", "A7", "A0", ("AcDbXrecord", [(280, 3)])),
        "missing-subclass": obj("XRECORD", "A7", "A0"),
        "binary": xrecord(payload=((310, "ABCD"), (1004, "0F0F"))),
        "storage-two-subs": obj(
            "SCALE", "A8", "A0", ("AcDbScale", [(70, 0)]), ("AcDbExtra", [(1, "a")]), post=[(1001, "APP"), (1000, "x")]
        ),
        "storage-entity": obj("ACAD_PROXY_OBJECT", "A8", "A0", ("AcDbProxyObject", [(90, 499), (91, 500)])),
        "storage-paperspace": obj("FOO", "A8", "A0", ("AcDbEntity", [(67, 1), (8, "0")]), ("AcDbFoo", [(1, "x")])),
        "storage-reactors": storage().replace("330\nA0\n", "102\n{ACAD_REACTORS\n330\n1F\n102\n}\n330\nA0\n", 1),
        "storage-xdict": storage().replace("330\nA0\n", "102\n{ACAD_XDICTIONARY\n360\nFF\n102\n}\n330\nA0\n", 1),
        "storage-appdata": storage().replace("330\nA0\n", "102\n{APP\n1\nx\n102\n}\n330\nA0\n", 1),
        "storage-embedded": storage() + lines((101, "Embedded Object"), (1, "e")),
        "storage-no-owner": storage().replace("330\nA0\n", ""),
    }
    cases = []
    for v in VERSIONS:
        for label, text in variants.items():
            cases.append(case(f"misc/{v}/{label}", text_init(section(text), v), *steps(v)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_section_structure(tmp_path):
    cases = []
    for v in ("AC1009", "AC1015", "AC1032"):
        cases += [
            case(f"struct/{v}/wrong-head", text_init(section(dictionary(), name="TABLES"), v), step("objects_len")),
            case(f"struct/{v}/head-only", text_init(section(), v), *steps(v)),
            case(f"struct/{v}/no-section", text_init(lines((0, "SECTION"), (2, "ENTITIES")) + ENDSEC, v), *steps(v)),
            case(f"struct/{v}/duplicate-handle", text_init(section(dictionary("A0"), dictvar("A0")), v), *steps(v)),
            case(f"struct/{v}/no-handle", text_init(section(placeholder("A5").replace("  5\nA5\n", "")), v), *steps(v)),
        ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def object_types(path: str) -> set[str] | None:
    try:
        sections = tag_lists_of_file(path)
    except Exception:  # noqa: BLE001 - rejected files compare the error instead
        return None
    return {e[0].value for e in sections.get("OBJECTS", [])}


def test_corpus_objects(tmp_path):
    defs = json.loads(OBJECT_DEFS.read_text())
    typed = {"SECTION", *defs["entries"]}
    registered = set(defs["registered"])
    cases = []
    for path in corpus():
        if not blocks_supported(path):
            continue
        types = object_types(path)
        if types is not None and any(t in registered and t not in typed for t in types):
            continue
        version, seed = file_facts(path)
        init = {"kind": "file", "path": path, "version": version, "seed": seed, "load_objects": True}
        steps_ = [step("objects_digest", version=version), step("objects_len"), step("digest", version=version)]
        case_ = case(f"corpus/{'/'.join(Path(path).parts[-2:])}", init, *steps_)
        want = expected(case_)
        if "ok" in want and {"error": "UnicodeEncodeError"} in want["ok"]["steps"]:
            continue
        cases.append(case_)
    assert len(cases) > 5
    assert_parity(cases, expected, tmp_path, PKG, BIN)
