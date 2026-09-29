# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: HEADER section (`HeaderSection`, `CustomVars`, `header_validator`,
`version_specific_group_code`) evaluated against Rust.

Python is the oracle. Each case is a scripted sequence of operations on a
header built from text, `new(version)` or nothing; both sides report every
step's result or exception type name plus the final variable/custom-property
state, with values type-tagged so `1` and `1.0` differ. HEADER variables of
all real-world corpus files are loaded and re-exported for every DXF version.
"""

from __future__ import annotations

import glob
import io
import json
from pathlib import Path

import pytest

from ezdxf.lldxf import loader, tagger
from ezdxf.lldxf.const import DXF12, DXF2000, DXF2004, DXF2007, DXF2010, DXF2013, DXF2018
from ezdxf.lldxf.tags import Tags
from ezdxf.lldxf.tagwriter import TagWriter
from ezdxf.lldxf.validator import header_validator, is_binary_dxf_file, is_dxf_file
from ezdxf.filemanagement import dxf_file_info
from ezdxf.sections.header import HeaderSection
from ezdxf.sections.headervars import HEADER_VAR_MAP, version_specific_group_code

from ._bridge import REPO_ROOT, assert_parity

PKG = "dxf-doc"
BIN = "header_runner"

ALL_VERSIONS = [
    DXF12,
    DXF2000,
    "AC1012",
    "AC1014",
    DXF2004,
    DXF2007,
    "AC1024",
    DXF2013,
    DXF2018,
]


def lines(*pairs) -> str:
    return "".join(f"{code:>3}\n{value}\n" for code, value in pairs)


HEADER_TESTHEADER = lines(
    (0, "SECTION"),
    (2, "HEADER"),
    (9, "$ACADVER"),
    (1, "AC1009"),
    (9, "$INSBASE"),
    (10, "0.0"),
    (20, "0.0"),
    (30, "0.0"),
    (9, "$EXTMIN"),
    (10, "1.0000000000000000E+020"),
    (20, "1.0000000000000000E+020"),
    (30, "1.0000000000000000E+020"),
    (9, "$EXTMAX"),
    (10, "-1.0000000000000000E+020"),
    (20, "-1.0000000000000000E+020"),
    (30, "-1.0000000000000000E+020"),
)

HEADER_CUSTOM = lines(
    (0, "SECTION"),
    (2, "HEADER"),
    (9, "$ACADVER"),
    (1, "AC1009"),
    (9, "$CUSTOMPROPERTYTAG"),
    (1, "Custom Property 1"),
    (9, "$CUSTOMPROPERTY"),
    (1, "Custom Value 1"),
    (9, "$CUSTOMPROPERTYTAG"),
    (1, "Custom Property 2"),
    (9, "$CUSTOMPROPERTY"),
    (1, "Custom Value 2"),
)

LOAD_TEXTS = {
    "testheader": HEADER_TESTHEADER,
    "custom": HEADER_CUSTOM,
    "header-only": lines((0, "SECTION"), (2, "HEADER")),
    "with-endsec": HEADER_TESTHEADER + lines((0, "ENDSEC")),
    "not-a-header": lines((0, "SECTION"), (2, "ENTITIES")),
    "not-a-section": lines((0, "LINE"), (2, "HEADER")),
    "empty": "",
    "only-section-tag": lines((0, "SECTION")),
    "invalid-structure": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (100, "$INSBASE")),
    "invalid-name": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (9, "INSBASE"), (10, "0.0"), (20, "0.0")),
    "name-without-value": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER")),
    "value-is-split-tag": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (9, "$INSBASE"), (10, "0.0"), (20, "0.0")),
    "leading-non-name": lines((0, "SECTION"), (2, "HEADER"), (1, "AC1009")),
    "invalid-name-after-error-in-group": lines((0, "SECTION"), (2, "HEADER"), (9, "$A"), (9, "$B"), (9, "bad")),
    "duplicate-var": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (9, "$DWGCODEPAGE"), (3, "ANSI_1252"), (9, "$ACADVER"), (1, "AC1015")),
    "unknown-vars": lines((0, "SECTION"), (2, "HEADER"), (9, "$FOO"), (70, "5"), (9, "$BAR"), (1, "text"), (9, "$LASTSAVEDBY"), (1, "me")),
    "dangling-custom-tag": lines((0, "SECTION"), (2, "HEADER"), (9, "$CUSTOMPROPERTYTAG"), (1, "T1"), (9, "$CUSTOMPROPERTY"), (1, "V1"), (9, "$CUSTOMPROPERTYTAG"), (1, "T2")),
    "custom-value-first": lines((0, "SECTION"), (2, "HEADER"), (9, "$CUSTOMPROPERTY"), (1, "V1"), (9, "$CUSTOMPROPERTYTAG"), (1, "T1")),
    "custom-non-string": lines((0, "SECTION"), (2, "HEADER"), (9, "$CUSTOMPROPERTYTAG"), (70, "5"), (9, "$CUSTOMPROPERTY"), (40, "2.5")),
    "custom-point": lines((0, "SECTION"), (2, "HEADER"), (9, "$CUSTOMPROPERTYTAG"), (10, "1"), (20, "2"), (9, "$CUSTOMPROPERTY"), (1, "x")),
    "point-2d-var": lines((0, "SECTION"), (2, "HEADER"), (9, "$LIMMAX"), (10, "420.0"), (20, "297.0"), (9, "$LIMMIN"), (10, "0"), (20, "0")),
    "hex-handle": lines((0, "SECTION"), (2, "HEADER"), (9, "$HANDSEED"), (5, "FF"), (9, "$CMATERIAL"), (347, "3A")),
    "binary-var": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (310, "0A0B")),
    "handles-off": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (9, "$HANDLING"), (70, "0"), (9, "$HANDSEED"), (5, "FF")),
    "maintver-r2018": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1032"), (9, "$ACADMAINTVER"), (90, "32"), (9, "$XCLIPFRAME"), (280, "2")),
    "maintver-r2013": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1027"), (9, "$ACADMAINTVER"), (70, "105"), (9, "$XCLIPFRAME"), (290, "1")),
    "wrong-group-code": lines((0, "SECTION"), (2, "HEADER"), (9, "$INSUNITS"), (40, "4.5"), (9, "$MEASUREMENT"), (1, "x")),
    "nan-inf-values": lines((0, "SECTION"), (2, "HEADER"), (9, "$LTSCALE"), (40, "inf"), (9, "$DIMSCALE"), (40, "nan"), (9, "$TDCREATE"), (40, "-inf")),
    "exponent-values": lines((0, "SECTION"), (2, "HEADER"), (9, "$LTSCALE"), (40, "1e-05"), (9, "$DIMSCALE"), (40, "1E+16"), (9, "$TDCREATE"), (40, "123456789012345678")),
}

SET_VALUES = [
    0,
    1,
    -1,
    5,
    2.5,
    -3.7,
    1e15,
    "",
    "abc",
    "5",
    " 7 ",
    "1.5",
    "1e3",
    "5.0",
    "1_0",
    "0x10",
    "nan",
    True,
    None,
    [1, 2],
    [1, 2, 3],
    [1, 2, 3, 4],
    [1.5, "x", 3],
    ["1", "2", "3"],
    {"tuple": [1, 2, 3]},
    {"tuple": [4.5, 5.5]},
    {"float": "inf"},
    {"float": "-inf"},
    {"float": "nan"},
]


def decode(v):
    """JSON value -> Python value as the runner decodes it."""
    if isinstance(v, dict):
        if "float" in v:
            return float(v["float"])
        if "tuple" in v:
            return tuple(decode(x) for x in v["tuple"])
        raise AssertionError(v)
    if isinstance(v, list):
        return [decode(x) for x in v]
    return v


def typed(v):
    if v is None:
        return ["none", ""]
    if isinstance(v, bool):
        return ["bool", "True" if v else "False"]
    if isinstance(v, int):
        return ["int", str(v)]
    if isinstance(v, float):
        return ["float", repr(v)]
    if isinstance(v, str):
        return ["str", v]
    if isinstance(v, bytes):
        return ["bytes", v.hex()]
    if isinstance(v, list):
        return ["list", [typed(x) for x in v]]
    if isinstance(v, tuple):
        return ["tuple", [typed(x) for x in v]]
    raise AssertionError(type(v))


def build(spec: dict) -> HeaderSection:
    kind = spec["kind"]
    if kind == "text":
        return HeaderSection.load(Tags.from_text(spec["text"]))
    if kind == "new":
        return HeaderSection.new(spec["version"])
    return HeaderSection.load(None)


def do_step(h: HeaderSection, s: dict):
    op = s["op"]
    if op == "get_item":
        return typed(h[s["key"]])
    if op == "get":
        return typed(h.get(s["key"], decode(s.get("default"))))
    if op == "set_item":
        h[s["key"]] = decode(s.get("value"))
        return None
    if op == "del_item":
        del h[s["key"]]
        return None
    if op == "contains":
        return s["key"] in h
    if op == "len":
        return len(h)
    if op == "varnames":
        return list(h.varnames())
    if op == "var_string":
        return str(h.hdrvars[s["key"]])
    if op == "reset_wcs":
        h.reset_wcs()
        return None
    if op == "export":
        stream = io.StringIO()
        h.export_dxf(TagWriter(stream, s["version"], s.get("write_handles", True)))
        return stream.getvalue()
    if op == "group_code":
        return version_specific_group_code(s["name"], s["version"])
    if op == "validator":
        return len(list(header_validator(Tags.from_text(s["text"]))))
    if op == "cv_len":
        return len(h.custom_vars)
    if op == "cv_append":
        h.custom_vars.append(decode(s.get("tag")), decode(s.get("value")))
        return None
    if op == "cv_get":
        return typed(h.custom_vars.get(decode(s.get("tag")), decode(s.get("default"))))
    if op == "cv_has":
        return h.custom_vars.has_tag(decode(s.get("tag")))
    if op == "cv_remove":
        h.custom_vars.remove(decode(s.get("tag")), s.get("all", False))
        return None
    if op == "cv_replace":
        h.custom_vars.replace(decode(s.get("tag")), decode(s.get("value")))
        return None
    if op == "cv_clear":
        h.custom_vars.clear()
        return None
    raise AssertionError(op)


def state(h: HeaderSection) -> dict:
    return {
        "vars": [[name, v.code, typed(v.value)] for name, v in h.hdrvars.items()],
        "custom": [[typed(t), typed(v)] for t, v in h.custom_vars.properties],
    }


def expected(case: dict):
    try:
        header = build(case["init"])
    except Exception as e:  # noqa: BLE001 - the bridge compares type names
        return {"error": type(e).__name__}
    steps = []
    for s in case["steps"]:
        try:
            steps.append({"ok": do_step(header, s)})
        except Exception as e:  # noqa: BLE001
            steps.append({"error": type(e).__name__})
    return {"ok": {"steps": steps, "state": state(header)}}


def step(op: str, **kw) -> dict:
    return {"op": op, **kw}


def text_init(text: str) -> dict:
    return {"kind": "text", "text": text}


def case(id: str, init: dict, *steps: dict) -> dict:
    return {"id": id, "init": init, "steps": list(steps)}


def export_steps() -> list[dict]:
    steps = []
    for version in ALL_VERSIONS:
        steps.append(step("export", version=version))
        steps.append(step("export", version=version, write_handles=False))
    return steps


def test_generated_table_is_current():
    import sys

    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import export_header_vars

    checked_in = export_header_vars.DEFAULT_TARGET.read_text()
    assert checked_in == export_header_vars.render(), (
        "run `python tools/export_header_vars.py` to refresh header_vars.json"
    )


def test_loaded_texts(tmp_path):
    cases = []
    for name, text in LOAD_TEXTS.items():
        cases.append(
            case(
                f"load/{name}",
                text_init(text),
                step("len"),
                step("varnames"),
                step("cv_len"),
                *export_steps(),
            )
        )
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_new_headers(tmp_path):
    cases = []
    for version in ALL_VERSIONS:
        cases.append(
            case(
                f"new/{version}",
                {"kind": "new", "version": version},
                step("len"),
                step("get_item", key="$ACADVER"),
                *export_steps(),
            )
        )
    cases.append(case("new/none", {"kind": "none"}, step("get_item", key="$ACADVER"), *export_steps()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_set_item_matrix(tmp_path):
    cases = []
    for name in HEADER_VAR_MAP:
        steps = []
        for i, value in enumerate(SET_VALUES):
            steps.append(step("set_item", key=name, value=value))
            steps.append(step("get_item", key=name))
            steps.append(step("var_string", key=name))
        cases.append(case(f"set/{name}", {"kind": "new", "version": DXF2018}, *steps, step("export", version=DXF2018)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_mapping_protocol(tmp_path):
    header = {"kind": "new", "version": DXF2018}
    cases = [
        case("map/unknown-get", header, step("get_item", key="$TEST")),
        case("map/unknown-set", header, step("set_item", key="$TEST", value="x")),
        case("map/unknown-del", header, step("del_item", key="$TEST")),
        case("map/get-default", header, step("get", key="$TEST", default="TEST"), step("get", key="$ACADVER", default="TEST")),
        case("map/get-none-default", header, step("get", key="$TEST")),
        case("map/contains", header, step("contains", key="$ACADVER"), step("contains", key="$MOZMAN")),
        case(
            "map/delete-then-export",
            header,
            step("del_item", key="$ACADVER"),
            step("contains", key="$ACADVER"),
            step("export", version=DXF2018),
            step("get_item", key="$ACADVER"),
        ),
        case(
            "map/delete-handseed",
            header,
            step("del_item", key="$HANDSEED"),
            step("export", version=DXF2018),
        ),
        case(
            "map/set-none-skips-export",
            header,
            step("get_item", key="$INTERFEREVPVS"),
            step("export", version=DXF2018),
            step("export", version=DXF2007),
        ),
        case("map/wcs", header, step("set_item", key="$UCSORG", value=[5, 6, 7]), step("reset_wcs"), step("get_item", key="$UCSORG"), step("get_item", key="$UCSXDIR"), step("get_item", key="$UCSNAME"), step("export", version=DXF2018)),
        case("map/wcs-deleted-var", header, step("del_item", key="$UCSORG"), step("reset_wcs"), step("contains", key="$UCSORG")),
        case("map/point-2d-truncates", header, step("set_item", key="$LIMMAX", value=[10, 20, 30]), step("get_item", key="$LIMMAX")),
        case("map/point-3d-too-short", header, step("set_item", key="$PUCSORG", value=[10, 20])),
        case("map/point-order-kept", header, step("del_item", key="$LIMMAX"), step("set_item", key="$LIMMAX", value=[1, 2]), step("varnames")),
        case("map/existing-keeps-position", header, step("set_item", key="$ACADVER", value="AC666"), step("varnames")),
        case("map/var-string-missing", header, step("var_string", key="$TEST")),
        case("map/var-string-point", header, step("var_string", key="$INSBASE"), step("var_string", key="$EXTMIN")),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_custom_vars(tmp_path):
    custom = text_init(HEADER_CUSTOM)
    cases = [
        case("cv/exists", custom, step("cv_has", tag="Custom Property 1"), step("cv_has", tag="nope")),
        case("cv/get", custom, step("cv_get", tag="Custom Property 1"), step("cv_get", tag="Custom Property 2"), step("cv_get", tag="nope", default="d")),
        case("cv/append", custom, step("cv_append", tag="Custom Property 3", value="Custom Value 3"), step("cv_len"), step("cv_get", tag="Custom Property 3"), step("export", version=DXF2018)),
        case("cv/append-str-cast", custom, step("cv_append", tag="t", value=5), step("cv_append", tag="f", value=2.5), step("cv_append", tag="n", value=None), step("cv_append", tag="l", value=[1, "a"]), step("cv_append", tag="b", value=True), step("cv_append", tag=7, value="int-tag")),
        case("cv/str-cast-quotes", custom, step("cv_append", tag="q", value=["it's"]), step("cv_append", tag="d", value=["say \"hi\"", "it's"]), step("cv_append", tag="e", value=["tab\t", "nl\n", "back\\"])),
        case("cv/remove", custom, step("cv_remove", tag="Custom Property 1"), step("cv_len")),
        case("cv/remove-missing", custom, step("cv_remove", tag="Does not Exist")),
        case("cv/replace", custom, step("cv_replace", tag="Custom Property 1", value="new value"), step("cv_get", tag="Custom Property 1")),
        case("cv/replace-missing", custom, step("cv_replace", tag="Does not Exist", value="x")),
        case("cv/replace-non-str", custom, step("cv_replace", tag="Custom Property 1", value=5)),
        case("cv/clear", custom, step("cv_clear"), step("cv_len"), step("export", version=DXF2018)),
        case(
            "cv/remove-all-skips-neighbour",
            {"kind": "new", "version": DXF2018},
            step("cv_append", tag="a", value="1"),
            step("cv_append", tag="a", value="2"),
            step("cv_append", tag="a", value="3"),
            step("cv_append", tag="b", value="4"),
            step("cv_append", tag="a", value="5"),
            step("cv_remove", tag="a", all=True),
        ),
        case(
            "cv/remove-all-mixed",
            {"kind": "new", "version": DXF2018},
            step("cv_append", tag="a", value="1"),
            step("cv_append", tag="b", value="2"),
            step("cv_append", tag="a", value="3"),
            step("cv_append", tag="a", value="1"),
            step("cv_remove", tag="a", all=True),
        ),
        case(
            "cv/remove-duplicates-once",
            {"kind": "new", "version": DXF2018},
            step("cv_append", tag="a", value="1"),
            step("cv_append", tag="a", value="1"),
            step("cv_remove", tag="a"),
            step("cv_len"),
        ),
        case(
            "cv/number-equality",
            {"kind": "new", "version": DXF2018},
            step("cv_append", tag=1, value="one"),
            step("cv_get", tag=1.0),
            step("cv_get", tag=True),
            step("cv_has", tag=1),
            step("cv_remove", tag=1.0),
        ),
        case("cv/export-position", custom, *export_steps()),
        case("cv/no-lastsavedby-before-2004", {"kind": "new", "version": DXF12}, step("cv_append", tag="t", value="v"), step("export", version=DXF12), step("export", version=DXF2004)),
        case("cv/lastsavedby-none", {"kind": "new", "version": DXF2018}, step("set_item", key="$LASTSAVEDBY", value=""), step("cv_append", tag="t", value="v"), step("export", version=DXF2018)),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_version_specific_group_codes(tmp_path):
    cases = []
    steps = []
    for name in HEADER_VAR_MAP:
        for version in ALL_VERSIONS:
            steps.append(step("group_code", name=name, version=version))
    steps.append(step("group_code", name="$MOZMAN", version=DXF2000))
    cases.append(case("group-code/all", {"kind": "none"}, *steps))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_validator(tmp_path):
    texts = {
        "valid": HEADER_TESTHEADER.split("HEADER\n", 1)[1],
        "invalid-structure": lines((9, "$ACADVER"), (1, "AC1009"), (100, "$INSBASE"), (10, "0.0")),
        "invalid-name": lines((9, "$ACADVER"), (1, "AC1009"), (9, "INSBASE"), (10, "0.0")),
        "empty": "",
        "name-only": lines((9, "$ACADVER")),
        "split-tag-as-value": lines((9, "$A"), (9, "$B"), (9, "$C"), (1, "x")),
        "endsec": lines((9, "$A"), (1, "x"), (0, "ENDSEC")),
        "name-not-string-var": lines((9, "$"), (70, "1")),
    }
    steps = [step("validator", text=t) for t in texts.values()]
    cases = [case("validator/all", {"kind": "none"}, *steps)]
    cases += [case(f"validator/{k}", {"kind": "none"}, step("validator", text=t)) for k, t in texts.items()]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def corpus() -> list[str]:
    found = set()
    for pattern in ("examples_dxf/*", "integration_tests/data/*"):
        for name in glob.glob(str(REPO_ROOT / pattern)):
            if name.lower().endswith(".dxf"):
                found.add(name)
    return sorted(found)


def header_text_of(path: str):
    """HEADER entity text of a corpus file, `None` for files without one,
    `False` for files the loader rejects (covered by the front-end test)."""
    if is_binary_dxf_file(path):
        with open(path, "rb") as fp:
            data = fp.read()
        tag_iter = tagger.tag_compiler(tagger.binary_tags_loader(data))
    else:
        if not is_dxf_file(path):
            return False
        info = dxf_file_info(path)
        fp = open(path, mode="rt", encoding=info.encoding, errors="surrogateescape")
        tag_iter = tagger.tag_compiler(tagger.ascii_tags_loader(fp))
    try:
        sections = loader.load_dxf_structure(tag_iter)
    except Exception:  # noqa: BLE001
        return False
    header = sections.get("HEADER")
    if not header:
        return None
    return "".join(tag.dxfstr() for tag in header[0])


def test_corpus_headers(tmp_path):
    cases = []
    for path in corpus():
        text = header_text_of(path)
        if text is False:
            continue
        rel = "/".join(Path(path).parts[-2:])
        init = {"kind": "none"} if text is None else text_init(text)
        cases.append(case(f"corpus/{rel}", init, step("len"), step("varnames"), step("cv_len"), *export_steps()))
    assert len(cases) > 70
    assert_parity(cases, expected, tmp_path, PKG, BIN)
