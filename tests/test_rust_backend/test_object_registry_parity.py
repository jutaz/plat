# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document bound IDBUFFER / LAYER_FILTER / VBA_PROJECT / GEODATA objects.

Covers the document parts of upstream test_130 (IDBUFFER), test_132 (LAYER_FILTER),
test_135 (`msp.new_geodata`, `setup_local_grid`, mesh data / definition string export)
and test_136 (VBA_PROJECT) through `doc.objects.new_entity`, plus the export of an
object without an owner (the oracle writes the literal `330 None`).

Each case is an op-script replayed on `ezdxf.new(version)` and on the Rust `Drawing`.

Not ported:
- `GeoData.get_crs` / `get_crs_transformation` / `decoded_units`: see
  `test_geodata_xml_parity.py`.
"""

from __future__ import annotations

import io

import ezdxf
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import assert_parity
from .test_tables_section_parity import view


def st(op, **kw):
    return {"op": op, **kw}


def new(type_, as_, **attribs):
    return st("new_object", type=type_, attribs=attribs, **{"as": as_})


def exp(ref, version="AC1027"):
    return st("export_obj", ref=ref, version=version)


def assign(ref, field, value):
    return st("obj_assign", ref=ref, field=field, value=value)


LONG_CSD = ("<a>\n" + "x" * 300 + "\n</a>\n") * 2
HANDLES = ["FF", "EE", "DD", "CC"]

CASES = {
    "idbuffer_new": ("R2007", [new("IDBUFFER", "b"), st("view", ref="b"), exp("b")]),
    "idbuffer_handles": (
        "R2007",
        [new("IDBUFFER", "b", owner="0"), assign("b", "handles", HANDLES), st("view", ref="b"), exp("b"), exp("b", "AC1015")],
    ),
    "idbuffer_r12": ("R12", [new("IDBUFFER", "b"), exp("b", "AC1009")]),
    "idbuffer_no_owner": ("R2007", [new("IDBUFFER", "b"), exp("b")]),
    "layer_filter_new": ("R2007", [new("LAYER_FILTER", "l", owner="0"), st("view", ref="l"), exp("l")]),
    "layer_filter_handles": (
        "R2007",
        [new("LAYER_FILTER", "l", owner="0"), assign("l", "handles", HANDLES[:3]), st("view", ref="l"), exp("l")],
    ),
    "layer_filter_no_owner": ("R2018", [new("LAYER_FILTER", "l"), exp("l")]),
    "vba_new": ("R2007", [new("VBA_PROJECT", "v", owner="0"), st("view", ref="v"), exp("v")]),
    "vba_data": (
        "R2007",
        [
            new("VBA_PROJECT", "v", owner="0"),
            assign("v", "data", list(b"abcdefghij" * 100)),
            st("view", ref="v"),
            exp("v"),
            exp("v", "AC1015"),
        ],
    ),
    "vba_exact_chunk": (
        "R2007",
        [new("VBA_PROJECT", "v", owner="0"), assign("v", "data", list(range(127))), exp("v"), assign("v", "data", list(range(254))), exp("v")],
    ),
    "vba_r12": ("R12", [new("VBA_PROJECT", "v"), exp("v", "AC1009")]),
    "dictvar_no_owner": ("R2007", [new("DICTIONARYVAR", "d"), exp("d")]),
    "xrecord_no_owner": ("R2007", [new("XRECORD", "x"), exp("x")]),
    "geodata_new": ("R2010", [new("GEODATA", "g", owner="0"), st("view", ref="g"), exp("g", "AC1024")]),
    "geodata_attribs": (
        "R2010",
        [
            new("GEODATA", "g", owner="0", coordinate_type=1, design_point=[1, 2, 3], horizontal_units=6, north_direction=[0.5, 0.5]),
            st("view", ref="g"),
            exp("g", "AC1024"),
        ],
    ),
    "geodata_export_gate": ("R2000", [new("GEODATA", "g", owner="0"), exp("g", "AC1015"), exp("g", "AC1024")]),
    "geodata_invalid_attrib": ("R2010", [new("GEODATA", "g", owner="0", coordinate_type=9), st("view", ref="g")]),
    "geodata_mesh": (
        "R2010",
        [
            new("GEODATA", "g", owner="0"),
            assign("g", "source", [[1, 1], [2, 2], [3, 3]]),
            assign("g", "target", [[4, 4], [5, 5], [6, 6]]),
            assign("g", "faces", [[0, 1, 2]]),
            st("view", ref="g"),
            exp("g", "AC1024"),
        ],
    ),
    "geodata_mesh_mismatch": (
        "R2010",
        [new("GEODATA", "g", owner="0"), assign("g", "source", [[1, 1]]), exp("g", "AC1024")],
    ),
    "geodata_bad_face": (
        "R2010",
        [
            new("GEODATA", "g", owner="0"),
            assign("g", "source", [[1, 1]]),
            assign("g", "target", [[1, 1]]),
            assign("g", "faces", [[0, 1]]),
            exp("g", "AC1024"),
        ],
    ),
    "geodata_csd_short": (
        "R2010",
        [new("GEODATA", "g", owner="0"), assign("g", "csd", "Text0Text1"), st("view", ref="g"), exp("g", "AC1024")],
    ),
    "geodata_csd_long": (
        "R2010",
        [new("GEODATA", "g", owner="0"), assign("g", "csd", LONG_CSD), exp("g", "AC1024")],
    ),
    "geodata_csd_caret_split": (
        "R2010",
        [new("GEODATA", "g", owner="0"), assign("g", "csd", "a" * 254 + "^" + "b" * 10), exp("g", "AC1024")],
    ),
    "geodata_csd_exact": (
        "R2010",
        [new("GEODATA", "g", owner="0"), assign("g", "csd", "z" * 255), exp("g", "AC1024"), assign("g", "csd", "z" * 510), exp("g", "AC1024")],
    ),
    "plotsettings_new": ("R2007", [new("PLOTSETTINGS", "p", owner="0"), st("view", ref="p"), exp("p"), exp("p", "AC1015")]),
    "plotsettings_attribs": (
        "R2007",
        [new("PLOTSETTINGS", "p", owner="0", page_setup_name="A", paper_width=210.0, plot_type=5, scale_numerator=2.0), st("view", ref="p"), exp("p")],
    ),
    "plotsettings_no_owner": ("R2007", [new("PLOTSETTINGS", "p"), exp("p")]),
    "plotsettings_r12": ("R12", [new("PLOTSETTINGS", "p"), exp("p", "AC1009")]),
    "msp_get_geodata_none": ("R2010", [st("get_geodata", layout="msp")]),
    "msp_new_geodata": (
        "R2010",
        [
            st("get_geodata", layout="msp"),
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("get_geodata", layout="msp"),
            st("view", ref="g"),
            exp("g", "AC1024"),
        ],
    ),
    "msp_new_geodata_r2000": ("R2000", [st("new_geodata", layout="msp", attribs={}, **{"as": "g"})]),
    "msp_new_geodata_attribs": (
        "R2013",
        [st("new_geodata", layout="msp", attribs={"coordinate_type": 2, "horizontal_units": 4}, **{"as": "g"}), st("view", ref="g"), exp("g", "AC1027")],
    ),
    "msp_new_geodata_replaces": (
        "R2010",
        [
            st("new_geodata", layout="msp", attribs={}, **{"as": "g1"}),
            st("new_geodata", layout="msp", attribs={}, **{"as": "g2"}),
            st("get_geodata", layout="msp"),
            exp("g2", "AC1024"),
        ],
    ),
    "setup_local_grid_cm": (
        "R2010",
        [
            st("set_units", value=5),
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("setup_local_grid", ref="g", design=[0, 0, 0], reference=[1718030, 5921664, 0]),
            st("view", ref="g"),
            exp("g", "AC1024"),
        ],
    ),
    "setup_local_grid_default_units": (
        "R2010",
        [
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("setup_local_grid", ref="g", design=[1, 2, 0], reference=[3, 4, 0], north=[1, 1]),
            st("view", ref="g"),
            exp("g", "AC1024"),
        ],
    ),
    "setup_local_grid_custom_crs": (
        "R2010",
        [
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("setup_local_grid", ref="g", design=[0, 0, 0], reference=[1, 1, 0], crs="<crs/>"),
            exp("g", "AC1024"),
        ],
    ),
    "setup_local_grid_unitless": (
        "R2010",
        [
            st("set_units", value=0),
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("setup_local_grid", ref="g", design=[0, 0, 0], reference=[1, 1, 0]),
        ],
    ),
    "setup_local_grid_unsupported_units": (
        "R2010",
        [
            st("set_units", value=8),
            st("new_geodata", layout="msp", attribs={}, **{"as": "g"}),
            st("setup_local_grid", ref="g", design=[0, 0, 0], reference=[1, 1, 0]),
        ],
    ),
}


def export_text(entity, version):
    stream = io.StringIO()
    entity.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def obj_view(e) -> dict:
    out = view(e)
    t = e.dxftype()
    if t in ("IDBUFFER", "LAYER_FILTER"):
        out["handles"] = list(e.handles)
    elif t == "VBA_PROJECT":
        out["data"] = list(e.data)
    elif t == "GEODATA":
        out["csd"] = e.coordinate_system_definition
        out["source"] = [list(map(float, v)) for v in e.source_vertices]
        out["target"] = [list(map(float, v)) for v in e.target_vertices]
        out["faces"] = [list(f) for f in e.faces]
    return out


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "new_object":
                names[s["as"]] = doc.objects.new_entity(s["type"], dxfattribs=dict(s.get("attribs") or {}))
            elif op == "obj_assign":
                e = names[s["ref"]]
                v = s["value"]
                if s["field"] == "csd":
                    e.coordinate_system_definition = v
                elif s["field"] == "source":
                    e.source_vertices.set(v)
                elif s["field"] == "target":
                    e.target_vertices.set(v)
                elif s["field"] == "faces":
                    e.faces = [tuple(f) for f in v]
                elif s["field"] == "data":
                    e.data = bytes(v)
                else:
                    e.handles = list(v)
            elif op == "export_obj":
                value = export_text(names[s["ref"]], s["version"])
            elif op == "view":
                value = obj_view(names[s["ref"]])
            elif op == "set_units":
                doc.units = s["value"]
            elif op == "new_geodata":
                names[s["as"]] = doc.modelspace().new_geodata(dxfattribs=dict(s.get("attribs") or {}))
            elif op == "get_geodata":
                g = doc.modelspace().get_geodata()
                value = None if g is None else g.dxf.handle
            elif op == "setup_local_grid":
                kw = {"design_point": s["design"], "reference_point": s["reference"]}
                if "north" in s:
                    kw["north_direction"] = s["north"]
                if "crs" in s:
                    kw["crs"] = s["crs"]
                names[s["ref"]].setup_local_grid(**kw)
            else:
                raise AssertionError(op)
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_object_registry(tmp_path):
    cases = [{"id": k, "version": v, "steps": steps} for k, (v, steps) in CASES.items()]
    assert_parity(cases, oracle_case, tmp_path, pkg="dxf-doc", bin="entity_doc_runner")
