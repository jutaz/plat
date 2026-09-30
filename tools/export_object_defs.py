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
]
DICTIONARY_TYPES = ["DICTIONARY", "ACDBDICTIONARYWDFLT"]
XRECORD_TYPES = ["XRECORD"]

# Closure validators (`is_in_integer_range`) by attribute name.
CLOSURE_VALIDATORS = {
    "cloning": "intrange:0:6",
    "units": "intrange:0:9",
}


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
            validator_name = CLOSURE_VALIDATORS.get(name) or entities.CLOSURE_VALIDATORS[name]
        fixer = attrib.fixer
        if fixer is None:
            fixer_name = None
        elif fixer.__name__ == "_fixer":
            fixer_name = entities.CLOSURE_FIXERS[name]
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
