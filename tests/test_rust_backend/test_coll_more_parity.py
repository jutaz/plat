# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_410 table stragglers (standalone `Table.load`, VPORT
multi-configuration `new` / `get_config` / `delete_config`)."""

from __future__ import annotations

import ezdxf
from ezdxf.sections.table import AppIDTable, Table
from ezdxf.tools.test import load_entities

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import err

APPIDS = ["ACAD", "ACADANNOPO", "ACADANNOTATIVE", "ACAD_DSTYLE_DIMJAG", "ACAD_DSTYLE_DIMTALN",
          "ACAD_MLEADERVER", "ACAECLAYERSTANDARD", "ACAD_EXEMPT_FROM_CAD_STANDARDS",
          "ACAD_DSTYLE_DIMBREAK", "ACAD_PSEXT"]


def tables_text(table: str, entry: str, names: list[str]) -> str:
    body = "".join(f"0\n{entry}\n2\n{n}\n70\n0\n" for n in names)
    return f"0\nSECTION\n2\nTABLES\n0\nTABLE\n2\n{table}\n70\n{len(names)}\n{body}0\nENDTAB\n0\nENDSEC\n"


LOAD_CASES = [
    ("appid_r12", "AC1009", "APPID", tables_text("APPID", "APPID", APPIDS)),
    ("appid_r2010", "AC1024", "APPID", tables_text("APPID", "APPID", APPIDS)),
    ("invalid_entry", "AC1009", "UNKNOWN", tables_text("LAYERS", "APPID", ["ACAD"])),
    ("layers_in_appid", "AC1009", "APPID", tables_text("APPID", "LAYER", ["A", "B"])),
    ("empty", "AC1009", "APPID", tables_text("APPID", "APPID", [])),
]

VPORT_STEPS = [
    {"op": "len", "name": ""},
    {"op": "has", "name": "*Active"},
    {"op": "new", "name": "V1"},
    {"op": "new", "name": "V1"},
    {"op": "len", "name": ""},
    {"op": "get_config", "name": "V1"},
    {"op": "has", "name": "Test"},
    {"op": "get_config", "name": "test"},
    {"op": "delete_config", "name": "test"},
    {"op": "delete_config", "name": "V1"},
    {"op": "len", "name": ""},
    {"op": "get_config", "name": "V1"},
]


def py_load(case):
    doc = ezdxf.new("R12" if case["version"] == "AC1009" else "R2010")
    entities = list(load_entities(case["text"], "TABLES"))
    table = AppIDTable() if case["table_type"] == "APPID" else Table()
    try:
        table.load(doc, iter(entities[1:-1]))
        return {"ok": len(table)}
    except Exception as e:
        return err(e)


def py_vport(case):
    vp = ezdxf.new().viewports
    out = []
    for s in case["steps"]:
        try:
            op, name = s["op"], s["name"]
            if op == "new":
                vp.new(name)
                v = None
            elif op == "len":
                v = len(vp)
            elif op == "has":
                v = name in vp
            elif op == "get_config":
                v = len(vp.get_config(name))
            else:
                vp.delete_config(name)
                v = None
            out.append({"ok": v})
        except Exception as e:
            out.append(err(e))
    return {"ok": out}


def cases():
    out = [
        {"id": f"load-{n}", "ty": "table_load", "version": v, "table_type": t, "text": x}
        for n, v, t, x in LOAD_CASES
    ]
    out.append({"id": "vport", "ty": "vport_config", "steps": VPORT_STEPS})
    return out


def test_coll_more_parity(tmp_path):
    assert_parity(
        cases(),
        lambda c: py_load(c) if c["ty"] == "table_load" else py_vport(c),
        tmp_path,
        pkg="dxf-doc",
        bin="coll_more_runner",
    )
