# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Exports the definitions of the DXF objects stored in the OBJECTS section
(schema, the `fast_load_dxfattribs` calls of the loader, minimum export
version and the recorded export layout) as JSON for the Rust port, plus the
names of all registered entity classes: object types outside that list are
kept as `DXFTagStorage` by Python.

Usage: python tools/export_object_defs.py [output.json]

Default output: rust/crates/dxf-doc/data/object_defs.json. The parity test
`tests/test_rust_backend/test_objects_section_parity.py` fails if the
checked-in file drifts from the oracle classes.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import ezdxf
from ezdxf.entities import factory
from ezdxf.entities.dxfns import SubclassProcessor
from ezdxf.lldxf.extendedtags import ExtendedTags

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export_entity_defs as entities  # noqa: E402
import export_table_defs as tabledefs  # noqa: E402

DEFAULT_TARGET = (
    Path(__file__).resolve().parent.parent
    / "rust"
    / "crates"
    / "dxf-doc"
    / "data"
    / "object_defs.json"
)

# Objects loaded by `fast_load_dxfattribs` calls with a static export. The
# DICTIONARY types additionally carry the entry table, see `DICTIONARY_TYPES`.
FLAT_TYPES = [
    "ACDBPLACEHOLDER",
    "DICTIONARYVAR",
    "RASTERVARIABLES",
    "WIPEOUTVARIABLES",
    "SUN",
    "MLEADERSTYLE",
    "LAYOUT",
    "PLOTSETTINGS",
]
DICTIONARY_TYPES = ["DICTIONARY", "ACDBDICTIONARYWDFLT"]
XRECORD_TYPES = ["XRECORD"]
# Loaded by fast_load_dxfattribs plus a hand-coded remainder in Rust: the
# entries after the first attribute event are inserted at export time.
FIELDLIST_TYPES = ["FIELDLIST"]
SORTENTS_TYPES = ["SORTENTSTABLE"]
MLINESTYLE_TYPES = ["MLINESTYLE"]
MATERIAL_TYPES = ["MATERIAL"]
VISUALSTYLE_TYPES = ["VISUALSTYLE"]
GROUP_TYPES = ["GROUP"]
SPATIAL_TYPES = ["SPATIAL_FILTER"]
# Handle lists in `IDBuffer.handles`: the 330 tags follow the markers.
IDBUFFER_TYPES = ["IDBUFFER", "LAYER_FILTER"]
VBA_TYPES = ["VBA_PROJECT"]
GEODATA_TYPES = ["GEODATA"]

# Closure validators (`is_in_integer_range`) by attribute name.
CLOSURE_VALIDATORS = {
    "cloning": "intrange:0:6",
    "units": "intrange:0:9",
}


def _range_name(validator, name: str) -> str:
    """`is_in_integer_range(lo, hi)` closures: the bounds are the cell contents."""
    if name in entities.CLOSURE_VALIDATORS:
        return entities.CLOSURE_VALIDATORS[name]
    cells = [c.cell_contents for c in validator.__closure__ or ()]
    if len(cells) == 2 and all(isinstance(c, int) for c in cells):
        return f"intrange:{min(cells)}:{max(cells)}"
    raise KeyError(name)


def _fit_name(fixer, name: str) -> str:
    """`fit_into_integer_range(lo, hi)` closures."""
    cells = [c.cell_contents for c in fixer.__closure__ or ()]
    if len(cells) == 2 and all(isinstance(c, int) for c in cells):
        return f"fitint:{min(cells)}:{max(cells)}"
    raise KeyError(name)


def _schema(cls) -> dict:
    from ezdxf.lldxf.attributes import XType

    schema = {}
    for name, attrib in cls.DXFATTRIBS._attribs.items():
        if attrib.xtype == XType.callback:
            continue
        validator = attrib.validator
        validator_name = None if validator is None else validator.__name__
        validator_name = entities.VALIDATOR_ALIASES.get(validator_name, validator_name)
        if validator_name == "_validator":
            validator_name = CLOSURE_VALIDATORS.get(name) or _range_name(validator, name)
        fixer = attrib.fixer
        if fixer is None:
            fixer_name = None
        elif fixer.__name__ == "_fixer":
            fixer_name = entities.CLOSURE_FIXERS.get(name) or _fit_name(fixer, name)
        else:
            fixer_name = entities.FIXERS[fixer.__name__]
        schema[name] = {
            "code": attrib.code,
            "default": tabledefs._freeze(attrib.default),
            "optional": bool(attrib.optional),
            "xtype": None if attrib.xtype is None else attrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_name,
            "dxfversion": attrib.dxfversion,
        }
    return schema


def _loads(cls) -> list:
    """`[subclass index, mapping pairs]` of every `fast_load_dxfattribs` call."""
    captured = []
    original = SubclassProcessor.fast_load_dxfattribs

    def recorder(self, dxf, mapping, subclass=0, *args, **kwargs):
        if not isinstance(subclass, int):
            raise AssertionError(f"{cls.DXFTYPE}: subclass by tags")
        captured.append([subclass, entities._mapping_pairs(mapping)])
        return original(self, dxf, mapping, subclass, *args, **kwargs)

    SubclassProcessor.fast_load_dxfattribs = recorder
    try:
        text = f"  0\n{cls.DXFTYPE}\n  5\n1\n330\n0\n100\nA\n100\nB\n100\nC\n"
        cls.load(ExtendedTags.from_text(text), None)
    finally:
        SubclassProcessor.fast_load_dxfattribs = original
    return captured


def _entry(cls) -> dict:
    return {
        "schema": _schema(cls),
        "loads": _loads(cls),
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": entities._record_static(cls),
    }


def _entry_without_loads(cls) -> dict:
    return {
        "schema": _schema(cls),
        "loads": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": entities._record_static(cls),
    }


def _entry_without_export(cls) -> dict:
    return {
        "schema": _schema(cls),
        "loads": _loads(cls),
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }


def export_objects() -> dict:
    entries = {}
    for dxftype in FLAT_TYPES:
        entries[dxftype] = {"kind": "flat", **_entry(factory.cls(dxftype))}
    for dxftype in DICTIONARY_TYPES:
        entries[dxftype] = {"kind": "dictionary", **_entry(factory.cls(dxftype))}
    for dxftype in XRECORD_TYPES:
        cls = factory.cls(dxftype)
        # the cloning tag is written dynamically
        entries[dxftype] = {
            "kind": "xrecord",
            "schema": _schema(cls),
            "loads": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }
    for dxftype in FIELDLIST_TYPES:
        entries[dxftype] = {"kind": "fieldlist", **_entry(factory.cls(dxftype))}
    for dxftype in SORTENTS_TYPES:
        entries[dxftype] = {"kind": "sortents", **_entry(factory.cls(dxftype))}
    for dxftype in MLINESTYLE_TYPES:
        from ezdxf.entities import mline

        cls = factory.cls(dxftype)
        # loaded with `fast_load_dxfattribs(..., tags)` after cutting off the
        # elements, exported with dynamic element tags
        names = list(mline.acdb_mline_style.attribs.keys())
        entries[dxftype] = {
            "kind": "mlinestyle",
            "schema": _schema(cls),
            "loads": [[1, entities._mapping_pairs(mline.acdb_mline_style_group_codes)]],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": {
                "r12": [],
                "r2000": [["m", mline.acdb_mline_style.name], ["n", names]],
                "r2007": [["m", mline.acdb_mline_style.name], ["n", names]],
            },
        }
    for dxftype in MATERIAL_TYPES:
        from ezdxf.entities import material

        # the mapper matrices follow the first seven attribute events
        original = material.export_matrix
        material.export_matrix = lambda *args: None
        try:
            entries[dxftype] = {"kind": "material", **_entry(factory.cls(dxftype))}
        finally:
            material.export_matrix = original
    for dxftype in VISUALSTYLE_TYPES:
        from ezdxf.entities import visualstyle

        # loaded with `fast_load_dxfattribs(..., tags)` after cutting off the
        # acad xdata behind the 291 tag
        cls = factory.cls(dxftype)
        entry = _entry_without_loads(cls)
        entry["loads"] = [[1, entities._mapping_pairs(visualstyle.acdb_visualstyle_group_codes)]]
        entries[dxftype] = {"kind": "visualstyle", **entry}
    for dxftype in GROUP_TYPES:
        # exports through `preprocess_export`, which needs `doc.layouts`
        cls = factory.cls(dxftype)
        entries[dxftype] = {"kind": "group", **_entry_without_export(cls)}
    for dxftype in SPATIAL_TYPES:
        from ezdxf.entities import spatial_filter

        # loaded with `fast_load_dxfattribs(..., subclass=<AcDbSpatialFilter tags>)`
        # (index 1 stands for the found subclass), dynamic export tail
        cls = factory.cls(dxftype)
        names = ["extrusion", "origin", "is_clipping_enabled"]
        events = [["m", "AcDbFilter"], ["m", "AcDbSpatialFilter"], ["n", names]]
        entries[dxftype] = {
            "kind": "spatialfilter",
            "schema": _schema(cls),
            "loads": [[1, entities._mapping_pairs(spatial_filter.acdb_spatial_filter_group_codes)]],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": {"r12": [], "r2000": events, "r2007": events},
        }
    for dxftype in IDBUFFER_TYPES:
        entries[dxftype] = {"kind": "idbuffer", **_entry_without_loads(factory.cls(dxftype))}
    for dxftype in VBA_TYPES:
        # the byte count and the 310 chunks are written dynamically
        cls = factory.cls(dxftype)
        events = [["m", "AcDbVbaProject"]]
        entries[dxftype] = {
            "kind": "vba",
            "schema": _schema(cls),
            "loads": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": {"r12": [], "r2000": events, "r2007": events},
        }
    for dxftype in GEODATA_TYPES:
        from ezdxf.entities import geodata

        # the definition string and the mesh data are written dynamically
        cls = factory.cls(dxftype)
        patched = {
            name: getattr(cls, name)
            for name in ("export_coordinate_system_definition", "export_mesh_data")
        }
        for name in patched:
            setattr(cls, name, lambda *args: None)
        min_version = cls.MIN_DXF_VERSION_FOR_EXPORT
        try:
            entry = _entry_without_export(cls)
            cls.MIN_DXF_VERSION_FOR_EXPORT = "AC1009"
            entry["export"] = entities._record_static(cls)
        finally:
            cls.MIN_DXF_VERSION_FOR_EXPORT = min_version
            for name, method in patched.items():
                setattr(cls, name, method)
        entry["loads"] = [[1, entities._mapping_pairs(geodata.acdb_geo_data_group_codes)]]
        entries[dxftype] = {"kind": "geodata", **entry}
    return {"registered": sorted(factory.ENTITY_CLASSES), "entries": entries}


def render() -> str:
    return json.dumps(export_objects(), indent=1, sort_keys=False) + "\n"


def main() -> None:
    ezdxf.new("R2018")  # registers all entity classes
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_TARGET
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(render())


if __name__ == "__main__":
    main()
