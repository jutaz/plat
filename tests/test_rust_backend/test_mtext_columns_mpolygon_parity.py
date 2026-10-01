# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MTEXT columns (test_247 / test_248 linked columns) and MPOLYGON
(test_248_mpolygon.py) evaluated against Rust.

MTEXT columns (Python `MText` / `MTextColumns` is the oracle, Rust runner is
`dxf-mleader/mtext_columns_runner`): embedded-object load + export (R2018),
ACAD XDATA load + `set_column_xdata`, `setup_columns` (static / linked),
translate / scale, `sync_common_attribs_of_linked_columns`,
`preprocess_export`, `all_columns_raw_content` / `all_columns_plain_text`.
Not ported, evidence: entitydb add / delete / discard / destroy, msp add,
`remove_dependencies(doc)` and `copy()` identity checks need a live Drawing /
EntityDB (`ezdxf.new("R2013")` fixture; the Rust side has no MText entity
owned by an entitydb); `destroy()` is covered as the `destroy_col` op.

MPOLYGON:

Ported (Python `MPolygon` is the oracle, Rust `entity_runner` mpolygon case):
default_new, load_from_text, write_dxf (no fill / solid fill, R2000 / R2004
gradient tags), polyline path tag order.

Not ported, evidence: the shared `entity_runner` mpolygon case implements only
the ops attrs/paths/export/transform (rust/crates/dxf-entity/src/bin/
entity_runner.rs `run_mpolygon_step`). It has no `set_pattern_fill`,
`paths.add_edge_path` or `preprocess_export` op, so
`test_write_dxf_with_pattern_fill` and `test_do_not_export_mpolygon_with_edge_paths`
cannot be driven through it, and edge paths do not exist in Rust's
`HatchData` for MPOLYGON. `test_if_registered` / `test_default_init` need the
Python `ENTITY_CLASSES` registry. `has_solid_fill` / `has_pattern_fill` are
Python properties; they are checked here through `dxf.solid_fill`.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

import pytest

from ezdxf.lldxf.const import DXF2000, DXF2004

from ._bridge import assert_parity
from .test_mpolygon_parity import mpolygon_payload, mpolygon_session

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

_SRC = Path(__file__).resolve().parents[1] / "test_02_dxf_graphics" / "test_248_mpolygon.py"
_spec = importlib.util.spec_from_file_location("_upstream_test_248_mpolygon", _SRC)
_upstream = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_upstream)
MPOLYGON_NO_FILL = _upstream.MPOLYGON_NO_FILL

SOLID_FILL_TEXT = MPOLYGON_NO_FILL.replace("71\n0\n", "71\n1\n", 1)
SOLID_FILL_COLOR_TEXT = SOLID_FILL_TEXT.replace("71\n1\n", "71\n1\n63\n163\n", 1)

_ATTRS = {"op": "attrs"}
_PATHS = {"op": "paths"}


def _export(version):
    return {"op": "export", "writer_version": version, "full_tail": True}


CASES = [
    {
        "id": "default_new",
        "text": None,
        "dxfattribs": {"color": 7},
        "paths": None,
        "steps": [_ATTRS, _export(DXF2000)],
    },
    {
        "id": "default_new_solid_fill",
        "text": None,
        "dxfattribs": {"solid_fill": 1},
        "paths": None,
        "steps": [_ATTRS],
    },
    {
        "id": "default_new_no_solid_fill",
        "text": None,
        "dxfattribs": {"solid_fill": 0},
        "paths": None,
        "steps": [_ATTRS],
    },
    {
        "id": "load_from_text",
        "text": MPOLYGON_NO_FILL,
        "dxfattribs": None,
        "paths": None,
        "steps": [_ATTRS, _PATHS],
    },
    {
        "id": "write_no_fill_r2000",
        "text": MPOLYGON_NO_FILL,
        "dxfattribs": None,
        "paths": None,
        "steps": [_export(DXF2000)],
    },
    {
        "id": "write_no_fill_r2004",
        "text": MPOLYGON_NO_FILL,
        "dxfattribs": None,
        "paths": None,
        "steps": [_export(DXF2004)],
    },
    {
        "id": "write_solid_fill_r2000",
        "text": SOLID_FILL_COLOR_TEXT,
        "dxfattribs": None,
        "paths": None,
        "steps": [_ATTRS, _export(DXF2000)],
    },
    {
        "id": "write_solid_fill_r2004",
        "text": SOLID_FILL_COLOR_TEXT,
        "dxfattribs": None,
        "paths": None,
        "steps": [_export(DXF2004)],
    },
    {
        "id": "polyline_path_tag_order",
        "text": MPOLYGON_NO_FILL,
        "dxfattribs": None,
        "paths": None,
        "steps": [_PATHS, _export(DXF2000)],
    },
]


@pytest.mark.parametrize("case", CASES, ids=[c["id"] for c in CASES])
def test_mpolygon_upstream_cases_parity(case, tmp_path):
    assert_parity(
        [mpolygon_payload(case)],
        lambda c: mpolygon_session(case["text"], case["dxfattribs"], case["paths"], case["steps"]),
        tmp_path,
        ENTITY_PKG,
        ENTITY_BIN,
    )


# --------------------------------------------------------------------------
# MTEXT columns
# --------------------------------------------------------------------------

from ezdxf.entities.mtext import (
    MText,
    MTextColumns,
    load_columns_from_embedded_object,
    load_columns_from_xdata,
)
from ezdxf.entities.xdata import XData
from ezdxf.lldxf import const
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.lldxf.tags import Tags
from ezdxf.math import Matrix44, Vec3

COL_PKG = "dxf-mleader"
COL_BIN = "mtext_columns_runner"

_SRC247 = Path(__file__).resolve().parents[1] / "test_02_dxf_graphics" / "test_247_mtext_columns_R2018.py"
_SRC248 = Path(__file__).resolve().parents[1] / "test_02_dxf_graphics" / "test_248_mtext_linked_columns_R2000_to_R2013.py"


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


_u247 = _load("_upstream_test_247", _SRC247)
_u248 = _load("_upstream_test_248", _SRC248)


def _jv(value):
    if isinstance(value, Vec3):
        return list(value.xyz)
    if hasattr(value, "xyz"):
        return list(value.xyz)
    return value


def _tags_json(tags):
    return [[t[0], _jv(t[1])] for t in tags]


def _vec(v):
    return list(Vec3(v).xyz)


def _dump_cols(cols, linked):
    return {
        "column_type": int(cols.column_type),
        "count": cols.count,
        "auto_height": cols.auto_height,
        "reversed_column_flow": cols.reversed_column_flow,
        "defined_height": cols.defined_height,
        "width": cols.width,
        "gutter_width": cols.gutter_width,
        "total_width": cols.total_width,
        "total_height": cols.total_height,
        "linked_handles": cols.linked_handles,
        "linked_columns": linked,
        "heights": list(cols.heights),
    }


def _dump_mtext(m):
    if not m.is_alive:
        return {"alive": False}
    dxf = m.dxf
    cols = m._columns
    return {
        "insert": _vec(dxf.get("insert", Vec3())),
        "has_insert": dxf.hasattr("insert"),
        "text_direction": _vec(dxf.get("text_direction", Vec3(1, 0, 0))),
        "has_text_direction": dxf.hasattr("text_direction"),
        "rotation": dxf.get("rotation"),
        "width": dxf.get("width"),
        "defined_height": dxf.get("defined_height"),
        "style": dxf.get("style", "Standard"),
        "char_height": dxf.get("char_height", 2.5),
        "extrusion": _vec(dxf.get("extrusion", Vec3(0, 0, 1))),
        "text": m.text,
        "columns": _dump_cols(cols, len(cols.linked_columns)) if cols else None,
        "linked": [_dump_mtext(c) for c in (cols.linked_columns if cols else [])],
    }


def _guard(fn):
    try:
        return fn()
    except Exception as e:  # oracle error shape of the bridge
        return {"error": type(e).__name__}


def _py_embedded(case):
    def run():
        m = MText()
        if case.get("rotation") is not None:
            m.dxf.rotation = case["rotation"]
        tags = Tags.from_text(case["text"])
        m._columns = load_columns_from_embedded_object(m.dxf, tags)
        out = _dump_mtext(m)
        c = TagCollector(dxfversion=const.DXF2018)
        m.export_embedded_object(c)
        out["export"] = [[t[0], _jv(t[1])] for t in c.tags]
        return out

    return _guard(run)


def _py_xdata(case):
    def run():
        xd = XData(ExtendedTags.from_text(case["text"]).xdata)
        m = MText()
        m._columns = load_columns_from_xdata(m.dxf, xd)
        out = _dump_mtext(m)
        if m._columns is not None:
            m.set_column_xdata()
            out["xdata"] = _tags_json(m.xdata.get("ACAD"))
        return out

    return _guard(run)


def _py_linked(case):
    def run():
        c = MTextColumns()
        c.count = case["count"]
        c.width = case["width"]
        c.gutter_width = case["gutter"]
        c.defined_height = case["defined_height"]
        m = MText.new()
        if case.get("insert") is not None:
            m.dxf.insert = case["insert"]
        m.setup_columns(c, linked=case.get("linked", True))
        log = []
        for op in case.get("ops", []):
            kind = op["op"]
            if kind == "transform":
                m.transform(Matrix44(op["m"]))
            elif kind == "style":
                m.dxf.style = op["value"]
            elif kind == "sync":
                m.sync_common_attribs_of_linked_columns()
            elif kind == "texts":
                m.text = op["main"]
                for col, t in zip(m._columns.linked_columns, op["cols"]):
                    col.text = t
            elif kind == "handles":
                for col, h in zip(m._columns.linked_columns, op["values"]):
                    col.dxf.handle = h
            elif kind == "preprocess":
                log.append(m.preprocess_export(TagCollector(dxfversion=op["version"])))
            elif kind == "destroy_col":
                m._columns.linked_columns[op["index"]].destroy()
            elif kind == "set_count":
                m._columns.count = op["value"]
            elif kind == "raw":
                log.append(m.all_columns_raw_content())
            elif kind == "plain":
                log.append(m.all_columns_plain_text(split=op["split"]))
            elif kind == "xdata":
                m.set_column_xdata()
                log.append(_tags_json(m.xdata.get("ACAD")))
            elif kind == "copy":
                log.append(_dump_mtext(m.copy()))
        out = _dump_mtext(m)
        out["log"] = log
        return out

    return _guard(run)


_PY = {"embedded": _py_embedded, "xdata": _py_xdata, "linked": _py_linked}


def _embedded_case(cid, text, rotation=None):
    tags = _tags_json(Tags.from_text(text))
    return {"id": cid, "kind": "embedded", "text": text, "tags": tags, "rotation": rotation}


def _xdata_case(cid, text):
    xd = XData(ExtendedTags.from_text(text).xdata)
    acad = xd.get("ACAD") if "ACAD" in xd else None
    return {"id": cid, "kind": "xdata", "text": text, "acad": _tags_json(acad) if acad is not None else None}


def _lcase(cid, ops=(), count=3, linked=True, insert=None, width=10.0, gutter=0.5, height=50.0):
    return {
        "id": cid, "kind": "linked", "count": count, "width": width, "gutter": gutter,
        "defined_height": height, "linked": linked, "insert": insert, "ops": list(ops),
    }


_TEXTS = {"op": "texts", "main": "Line1\\PLine2\\P", "cols": ["Line3\\PLine4\\P", "Line5\\PLine6\\P"]}

COLUMN_CASES = [
    _embedded_case("emb_dyn_manual", _u247.DYNAMIC_MANUAL_HEIGHT, rotation=45.0),
    _embedded_case("emb_dyn_auto", _u247.DYNAMIC_AUTO_HEIGHT, rotation=45.0),
    _embedded_case("emb_static", _u247.STATIC, rotation=45.0),
    _embedded_case("emb_static_no_rotation", _u247.STATIC),
    _embedded_case("emb_invalid_column_type", _u247.STATIC.replace("71\n1\n", "71\n7\n")),
    _embedded_case(
        "emb_count_from_total_width",
        _u247.DYNAMIC_AUTO_HEIGHT,
    ),
    _xdata_case("xd_dyn_manual", _u248.DYNAMIC_MANUAL_HEIGHT),
    _xdata_case("xd_dyn_auto", _u248.DYNAMIC_AUTO_HEIGHT),
    _xdata_case("xd_static", _u248.STATIC),
    _xdata_case("xd_no_column_info", _u248.NO_COLUMN_INFO),
    _lcase("static_not_linked", linked=False),
    _lcase("linked_new"),
    _lcase("linked_new_insert", insert=[1.0, 2.0, 3.0]),
    _lcase("linked_translate", [{"op": "transform", "m": list(Matrix44.translate(1, 2, 3))}]),
    _lcase("linked_scale", [{"op": "transform", "m": list(Matrix44.scale(2, 3, 1))}]),
    _lcase("linked_style_sync", [{"op": "style", "value": "NewStyle"}, {"op": "sync"}]),
    _lcase("linked_setup_zero_count", count=0),
    _lcase("linked_setup_zero_width", width=0.0),
    _lcase("linked_setup_negative_gutter", gutter=-1.0),
    _lcase("preprocess_ok", [{"op": "preprocess", "version": "AC1015"}]),
    _lcase("preprocess_count_mismatch", [{"op": "set_count", "value": 4}, {"op": "preprocess", "version": "AC1015"}]),
    _lcase("preprocess_destroyed", [{"op": "destroy_col", "index": 0}, {"op": "preprocess", "version": "AC1015"}]),
    _lcase("preprocess_r2018_destroyed", [{"op": "destroy_col", "index": 0}, {"op": "preprocess", "version": "AC1032"}]),
    _lcase("raw_content", [_TEXTS, {"op": "raw"}]),
    _lcase("plain_joined", [_TEXTS, {"op": "plain", "split": False}]),
    _lcase("plain_split", [_TEXTS, {"op": "plain", "split": True}]),
    _lcase("xdata_without_handles", [{"op": "xdata"}]),
    _lcase("xdata_with_handles", [{"op": "handles", "values": ["A1", "A2"]}, {"op": "xdata"}]),
    _lcase("copy", [_TEXTS, {"op": "copy"}]),
]


@pytest.mark.parametrize("case", COLUMN_CASES, ids=[c["id"] for c in COLUMN_CASES])
def test_mtext_columns_parity(case, tmp_path):
    assert_parity([case], lambda c: _PY[c["kind"]](c), tmp_path, COL_PKG, COL_BIN)
