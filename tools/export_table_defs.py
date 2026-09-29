# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Exports the TABLES section entry definitions (schema, group codes, load
strategy, export layout) as JSON for the Rust port.

Usage: python tools/export_table_defs.py [output.json]

Default output: rust/crates/dxf-doc/data/table_defs.json. The parity test
`tests/test_rust_backend/test_tables_section_parity.py` fails if the
checked-in file drifts from the oracle classes.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import ezdxf
from ezdxf.entities import factory
from ezdxf.entities.dxfns import DXFNamespace
from ezdxf.lldxf.attributes import XType
from ezdxf.lldxf.tagwriter import TagCollector

DEFAULT_TARGET = (
    Path(__file__).resolve().parent.parent
    / "rust"
    / "crates"
    / "dxf-doc"
    / "data"
    / "table_defs.json"
)

# (dxftype, table name, loader kind)
TABLE_TYPES = [
    ("VPORT", "VPORT", "fast"),
    ("LTYPE", "LTYPE", "fast"),
    ("LAYER", "LAYER", "simple"),
    ("STYLE", "STYLE", "simple"),
    ("VIEW", "VIEW", "simple"),
    ("UCS", "UCS", "simple"),
    ("APPID", "APPID", "fast"),
    ("DIMSTYLE", "DIMSTYLE", "fast"),
    ("BLOCK_RECORD", "BLOCKS", "simple"),
]

# writer versions probing the three export layouts (R12, R2000..R2004, R2007+)
EXPORT_VERSIONS = {"r12": "AC1009", "r2000": "AC1015", "r2007": "AC1021"}

FIXERS = {
    "_return_default": "default",
    "fix_lineweight": "lineweight",
    "fix_layer_color": "fix_layer_color",
    "fix_layer_lineweight": "fix_layer_lineweight",
}


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _validator_name(attrib) -> str | None:
    validator = attrib.validator
    if validator is None:
        return None
    name = getattr(validator, "__name__", None)
    if name != "_validator":
        return name
    # is_in_integer_range() closure: cells are (max, min)
    cells = [c.cell_contents for c in validator.__closure__]
    hi, lo = cells[0], cells[1]
    return f"intrange:{lo}:{hi}"


def _fixer_name(attrib) -> str | None:
    fixer = attrib.fixer
    if fixer is None:
        return None
    name = getattr(fixer, "__name__", None)
    if name == "<lambda>":
        # the only lambda fixer is `lambda x: 0` (VIEW.ucs_ortho_type)
        assert fixer(1) == 0
        return "zero"
    return FIXERS.get(name, name)


def _schema(cls) -> dict:
    schema = {}
    for name, attrib in cls.DXFATTRIBS._attribs.items():
        if attrib.xtype == XType.callback:
            continue
        schema[name] = {
            "code": attrib.code,
            "default": _freeze(attrib.default),
            "optional": bool(attrib.optional),
            "xtype": None if attrib.xtype is None else attrib.xtype.name,
            "validator": _validator_name(attrib),
            "fixer": _fixer_name(attrib),
            "dxfversion": attrib.dxfversion,
        }
    return schema


def _subclass_group_codes(cls) -> list:
    """Group code mappings of the loaded subclass definitions in load order."""
    from ezdxf.entities import (
        appid,
        blockrecord,
        dimstyle,
        layer,
        ltype,
        textstyle,
        ucs,
        view,
        vport,
    )

    modules = {
        "LAYER": layer.acdb_layer_table_record_group_codes,
        "LTYPE": ltype.acdb_linetype_group_codes,
        "STYLE": textstyle.acdb_style_group_codes,
        "DIMSTYLE": dimstyle.acdb_dimstyle_group_codes,
        "APPID": appid.acdb_appid_group_codes,
        "VPORT": vport.acdb_vport_group_codes,
        "VIEW": view.acdb_view_group_codes,
        "UCS": ucs.acdb_ucs_group_codes,
        "BLOCK_RECORD": blockrecord.acdb_blockrec_group_codes,
    }
    return modules[cls.DXFTYPE]


def _mapping(codes: dict) -> list:
    out = []
    for code, name in codes.items():
        out.append([code, name])
    return out


def _record_exports(cls, doc) -> dict:
    """Records the attribute name lists passed to export_dxf_attribs() and
    the subclass markers for each writer version."""
    calls: list[list[str]] = []
    original = DXFNamespace.export_dxf_attribs

    def recorder(self, tagwriter, names):
        calls.append(list(names) if not isinstance(names, str) else [names])
        return original(self, tagwriter, names)

    result = {}
    DXFNamespace.export_dxf_attribs = recorder
    try:
        for key, version in EXPORT_VERSIONS.items():
            calls.clear()
            entity = cls.new(handle="ABC", owner="1", dxfattribs={"name": "X"}, doc=doc)
            writer = TagCollector(dxfversion=version)
            try:
                entity.export_dxf(writer)
            except Exception:
                result[key] = None
                continue
            markers = [t.value for t in writer.tags if t.code == 100]
            names: list[str] = []
            for chunk in calls:
                names.extend(chunk)
            result[key] = {"markers": markers, "names": names}
    finally:
        DXFNamespace.export_dxf_attribs = original
    return result


def _ltype_exports() -> dict:
    # Linetype.export_entity() passes a literal list and appends the pattern
    # tags; the recorder cannot see it because preprocess_export skips
    # entries without a pattern.
    names = ["name", "flags", "description"]
    markers = ["AcDbSymbolTableRecord", "AcDbLinetypeTableRecord"]
    return {
        "r12": {"markers": [], "names": names},
        "r2000": {"markers": markers, "names": names},
        "r2007": {"markers": markers, "names": names},
    }


def export_table() -> dict:
    doc = ezdxf.new("R2018")
    entries = {}
    for dxftype, table_name, loader in TABLE_TYPES:
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "table_name": table_name,
            "loader": loader,
            "handle_code": 105 if dxftype == "DIMSTYLE" else 5,
            "schema": _schema(cls),
            "group_codes": _mapping(_subclass_group_codes(cls)),
            "export": (
                _ltype_exports()
                if dxftype == "LTYPE"
                else _record_exports(cls, doc)
            ),
            "default_attribs": {"name": "0"} if dxftype == "LAYER" else {},
        }
    head = factory.cls("TABLE")
    return {"entries": entries, "head_schema": _schema(head)}


def render() -> str:
    return json.dumps(export_table(), indent=1, sort_keys=False) + "\n"


def main() -> None:
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_TARGET
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(render())


if __name__ == "__main__":
    main()
