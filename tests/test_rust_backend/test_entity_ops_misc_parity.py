# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.urecord (139_user_record) and DXFGraphic hyperlink
(241_hyperlink). Python is the live oracle; Rust side is `entity_ops_runner`.

Python values cross the bridge tagged: ["str", s], ["int", i], ["float", f],
["vec3", [x, y, z]], ["list", [...]], ["dict", [[k, v], ...]].
"""
from __future__ import annotations

import json

import pytest

from ezdxf import urecord
from ezdxf.entities import DXFGraphic, XRecord
from ezdxf.lldxf.tags import Tags, binary_data_to_dxf_tags
from ezdxf.lldxf.types import dxftag
from ezdxf.math import Vec2, Vec3

from ._bridge import assert_parity


def err(exc):
    return {"error": type(exc).__name__}


def untag(t):
    kind, v = t
    if kind in ("str", "int", "float"):
        return v
    if kind == "vec3":
        return Vec3(v)
    if kind == "vec2":
        return Vec2(v)
    if kind == "list":
        return [untag(i) for i in v]
    if kind == "tuple":
        return tuple(untag(i) for i in v)
    if kind == "dict":
        return {untag(k): untag(x) for k, x in v}
    if kind == "obj":
        return object()
    raise ValueError(kind)


def tag(v):
    if isinstance(v, str):
        return ["str", v]
    if isinstance(v, int):
        return ["int", v]
    if isinstance(v, float):
        return ["float", v]
    if isinstance(v, Vec3):
        return ["vec3", [v.x, v.y, v.z]]
    if isinstance(v, list):
        return ["list", [tag(i) for i in v]]
    if isinstance(v, dict):
        return ["dict", [[tag(k), tag(x)] for k, x in v.items()]]
    raise TypeError(type(v))


def tags_json(tags):
    out = []
    for t in tags:
        v = t.value
        if isinstance(v, Vec3):
            v = [v.x, v.y, v.z]
        out.append([t.code, v])
    return out


def make_tags(raw):
    return Tags(
        dxftag(c, bytes.fromhex(v) if c == 310 else v) for c, v in raw
    )


def f_parse_items(case):
    try:
        return {"ok": [tag(x) for x in urecord.parse_items(make_tags(case["tags"]))]}
    except Exception as e:
        return err(e)


def f_compile(case):
    try:
        data = [untag(x) for x in case["data"]]
        return {"ok": tags_json(urecord.compile_user_record(case["name"], data))}
    except Exception as e:
        return err(e)


def f_parse_xrecord(case):
    try:
        xr = XRecord.new()
        xr.tags = make_tags(case["tags"])
        return {"ok": [tag(x) for x in urecord.parse_xrecord(xr, case["name"])]}
    except Exception as e:
        return err(e)


def f_binary_parse(case):
    try:
        data = urecord.parse_binary_data(make_tags(case["tags"]))
        return {"ok": data.hex().upper()}
    except Exception as e:
        return err(e)


def f_binary_tags(case):
    try:
        tags = binary_data_to_dxf_tags(
            bytes.fromhex(case["data"]),
            length_group_code=160,
            value_group_code=310,
            value_size=127,
        )
        out = []
        for t in tags:
            v = t.value
            if isinstance(v, (bytes, bytearray)):
                v = v.hex().upper()
            out.append([t.code, v])
        return {"ok": out}
    except Exception as e:
        return err(e)


def f_hyperlink(case):
    e = DXFGraphic()
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            if op == "set":
                e.set_hyperlink(s["link"], s.get("description", ""), s.get("location", ""))
                r = None
            elif op == "has":
                r = e.has_hyperlink()
            elif op == "get":
                r = list(e.get_hyperlink())
            elif op == "xdata":
                r = (
                    [[t.code, t.value] for t in e.get_xdata("PE_URL")]
                    if e.has_xdata("PE_URL")
                    else None
                )
            else:
                raise ValueError(op)
            out.append({"ok": r})
        except Exception as ex:
            out.append(err(ex))
    return {"ok": out}


def t(kind, v):
    return [kind, v]


STR, INT, FLT, V3, LST, DCT = "str", "int", "float", "vec3", "list", "dict"

PARSE_ITEMS = [
    [],
    [[1, "a"], [90, 7], [40, 1.5], [10, [1, 2, 3]]],
    [[302, "["], [1, "x"], [90, 1], [302, "]"]],
    [[302, "{"], [1, "k"], [90, 1], [1, "j"], [40, 2.0], [302, "}"]],
    [[302, "["], [302, "["], [90, 1], [302, "]"], [302, "{"], [1, "a"], [90, 2], [302, "}"], [302, "]"]],
    [[302, "]"]],
    [[302, "["]],
    [[302, "{"], [1, "odd"], [302, "}"]],
    [[302, "{"], [90, 1], [90, 2], [40, 1.0], [90, 3], [302, "}"]],
    [[302, "{"], [302, "["], [302, "]"], [90, 1], [302, "}"]],
    [[999, "c"]],
    [[302, "("]],
    [[1, ""], [1, "ünï"]],
    [[90, 2**31 - 1], [90, -5], [40, -0.0]],
]

COMPILE = [
    ("UserRecord", []),
    ("N", [t(STR, "a"), t(INT, 3), t(FLT, 2.5), t(V3, [1, 2, 3])]),
    ("N", [t(LST, [t(INT, 1), t(LST, [t(STR, "x")])])]),
    ("N", [t(DCT, [[t(STR, "k"), t(INT, 1)], [t(INT, 2), t(LST, [t(FLT, 1.0)])]])]),
    ("N", [t(STR, "x" * 2049)]),
    ("N", [t(STR, "x" * 2050)]),
    ("N", [t(STR, "a\nb")]),
    ("N", [t(STR, "a\rb")]),
    ("N", [t("obj", None)]),
    ("N", [t("vec2", [1, 2])]),
    ("N", [t("tuple", [t(INT, 1), t(STR, "s")])]),
    ("N", [t(DCT, [])]),
    ("N", [t(LST, [])]),
    ("N", [t(INT, 2**40)]),
]

PARSE_XRECORD = [
    ("UserRecord", [[2, "UserRecord"], [1, "a"], [90, 1]]),
    ("UserRecord", []),
    ("UserRecord", [[2, "Other"], [90, 1]]),
    ("UserRecord", [[1, "Other"], [90, 1]]),
    ("UserRecord", [[1, "UserRecord"], [90, 1]]),
    ("UserRecord", [[2, "UserRecord"]]),
    ("N", [[2, "N"], [302, "["], [90, 1], [302, "]"]]),
    ("N", [[2, "N"], [302, "]"]]),
]

BIN_PARSE = [
    [],
    [[160, 3], [310, "010203"]],
    [[160, 4], [310, "0102"], [310, "ff00"]],
    [[310, "0102"]],
    [[1, "x"], [160, 1], [310, "aa"]],
    [[160, 0]],
]

BIN_TAGS = ["", "00", "0102030405", "ab" * 127, "ab" * 128, "cd" * 300]

HL = [
    [{"op": "has"}, {"op": "get"}, {"op": "xdata"}],
    [{"op": "set", "link": "https://x.org"}, {"op": "has"}, {"op": "get"}, {"op": "xdata"}],
    [{"op": "set", "link": "https://x.org", "description": "desc"}, {"op": "get"}, {"op": "xdata"}],
    [{"op": "set", "link": "l", "description": "d", "location": "loc"}, {"op": "get"}, {"op": "xdata"}],
    [{"op": "set", "link": "l", "location": "loc"}, {"op": "get"}, {"op": "xdata"}],
    [
        {"op": "set", "link": "a", "description": "b", "location": "c"},
        {"op": "set", "link": "z"},
        {"op": "get"},
        {"op": "xdata"},
    ],
    [{"op": "set", "link": "5"}, {"op": "get"}],
]


def build_cases():
    cases = []
    for i, tags in enumerate(PARSE_ITEMS):
        cases.append({"id": f"pi{i}", "ty": "parse_items", "tags": tags})
    for i, (name, data) in enumerate(COMPILE):
        cases.append({"id": f"cu{i}", "ty": "compile_user_record", "name": name, "data": data})
    for i, (name, tags) in enumerate(PARSE_XRECORD):
        cases.append({"id": f"px{i}", "ty": "parse_xrecord", "name": name, "tags": tags})
    for i, tags in enumerate(BIN_PARSE):
        cases.append({"id": f"bp{i}", "ty": "parse_binary_data", "tags": tags})
    for i, data in enumerate(BIN_TAGS):
        cases.append({"id": f"bt{i}", "ty": "binary_record_tags", "data": data})
    for i, steps in enumerate(HL):
        cases.append({"id": f"hl{i}", "ty": "hyperlink", "steps": steps})
    return cases


FUNCS = {
    "parse_items": f_parse_items,
    "compile_user_record": f_compile,
    "parse_xrecord": f_parse_xrecord,
    "parse_binary_data": f_binary_parse,
    "binary_record_tags": f_binary_tags,
    "hyperlink": f_hyperlink,
}


def expected(case):
    return json.loads(json.dumps(FUNCS[case["ty"]](case)))


@pytest.mark.parametrize("ty", sorted(FUNCS))
def test_entity_ops_misc(ty, tmp_path):
    cases = [c for c in build_cases() if c["ty"] == ty]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")
