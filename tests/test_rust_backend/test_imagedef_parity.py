# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: IMAGEDEF / IMAGEDEF_REACTOR / underlay definitions vs Rust.

Scoped to three DXFObject lanes, all R2000-gated: IMAGEDEF
(AcDbRasterImageDef scalar group; filename/image_size omitted when
absent), IMAGEDEF_REACTOR (AcDbRasterImageDefReactor marker, then 90
and 330 written literally — an unset image_handle exports the string
"None"), and PDF/DWF/DGNDEFINITION (AcDbUnderlayDefinition with
filename/name; fresh entities seed reactors=[owner] like
post_new_hook). Python `ImageDef`/`ImageDefReactor`/`PdfDefinition`
(and siblings) are the oracles.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.image import (
    ImageDef,
    ImageDefReactor,
    acdb_image_def,
    acdb_image_def_group_codes,
    acdb_image_def_reactor,
    acdb_image_def_reactor_group_codes,
)
from ezdxf.entities.underlay import (
    DgnDefinition,
    DwfDefinition,
    PdfDefinition,
    UnderlayDefinition,
    acdb_underlay_def,
    acdb_underlay_def_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

IMAGEDEF_TEXT = """0
IMAGEDEF
5
AB
330
0
100
AcDbRasterImageDef
90
1
1
a.png
10
100.0
20
200.0
11
0.02
21
0.02
280
1
281
2
"""

REACTOR_TEXT = """0
IMAGEDEF_REACTOR
5
AB
330
0
100
AcDbRasterImageDefReactor
90
2
330
FF
"""

UNDERLAY_TEXT = """0
PDFDEFINITION
5
D0
330
0
100
AcDbUnderlayDefinition
1
x.pdf
2
1
"""

IMAGEDEF_ATTRS = [
    "class_version",
    "filename",
    "image_size",
    "pixel_size",
    "loaded",
    "resolution_units",
]

REACTOR_ATTRS = ["class_version", "image_handle"]

UNDERLAYDEF_ATTRS = ["filename", "name"]


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _schema(subclasses, names, remap=None) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = (remap or {}).get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def imagedef_schema() -> dict:
    return _schema([acdb_image_def], IMAGEDEF_ATTRS, {"resolution_units": "resunits:0:2:5"})


def reactor_schema() -> dict:
    return _schema([acdb_image_def_reactor], REACTOR_ATTRS)


def underlaydef_schema() -> dict:
    return _schema([acdb_underlay_def], UNDERLAYDEF_ATTRS)


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def imagedef_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = ImageDef.from_text(text)
    else:
        entity = ImageDef.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            name: _freeze(entity.dxf.get(name, None))
                            for name in IMAGEDEF_ATTRS
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


def reactor_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = ImageDefReactor.from_text(text)
    else:
        entity = ImageDefReactor.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "class_version": _freeze(entity.dxf.get("class_version", None)),
                            "image_handle": _freeze(entity.dxf.get("image_handle", None)),
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


_UNDERLAY_CLASSES = {
    "PDFDEFINITION": PdfDefinition,
    "DWFDEFINITION": DwfDefinition,
    "DGNDEFINITION": DgnDefinition,
    "UNDERLAYDEFINITION": UnderlayDefinition,
}


def underlaydef_session(dxftype, text, dxfattribs, steps) -> list:
    cls = _UNDERLAY_CLASSES[dxftype]
    if text is not None:
        entity = cls.from_text(text)
    else:
        entity = cls.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                # Loaded entities without an ACAD_REACTORS group carry
                # reactors=None; normalize to [] like the Rust empty set.
                reactors = entity.reactors
                results.append(
                    {
                        "ok": {
                            "filename": _freeze(entity.dxf.get("filename", None)),
                            "name": _freeze(entity.dxf.get("name", None)),
                            "reactors": sorted(reactors.get()) if reactors is not None else [],
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


IMAGEDEF_CASES = [
    {
        "id": "load-imagedef",
        "ty": "imagedef",
        "dxftype": "IMAGEDEF",
        "text": IMAGEDEF_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-imagedef-defaults",
        "ty": "imagedef",
        "dxftype": "IMAGEDEF",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-imagedef-full",
        "ty": "imagedef",
        "dxftype": "IMAGEDEF",
        "text": None,
        "dxfattribs": {"filename": "a.png", "image_size": [100, 200], "resolution_units": 5},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-imagedef-bad-resunits",
        "ty": "imagedef",
        "dxftype": "IMAGEDEF",
        "text": None,
        "dxfattribs": {"filename": "a.png", "image_size": [100, 200], "resolution_units": 7},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "imagedef-below-gate",
        "ty": "imagedef",
        "dxftype": "IMAGEDEF",
        "text": IMAGEDEF_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]

REACTOR_CASES = [
    {
        "id": "load-reactor",
        "ty": "imagedef_reactor",
        "dxftype": "IMAGEDEF_REACTOR",
        "text": REACTOR_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-reactor-defaults",
        "ty": "imagedef_reactor",
        "dxftype": "IMAGEDEF_REACTOR",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "reactor-below-gate",
        "ty": "imagedef_reactor",
        "dxftype": "IMAGEDEF_REACTOR",
        "text": REACTOR_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]

UNDERLAYDEF_CASES = [
    {
        "id": "load-pdfdefinition",
        "ty": "underlaydef",
        "dxftype": "PDFDEFINITION",
        "text": UNDERLAY_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-dwfdefinition",
        "ty": "underlaydef",
        "dxftype": "DWFDEFINITION",
        "text": None,
        "dxfattribs": {"filename": "x.dwf", "name": "Model"},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-dgndefinition-empty",
        "ty": "underlaydef",
        "dxftype": "DGNDEFINITION",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "underlaydef-below-gate",
        "ty": "underlaydef",
        "dxftype": "PDFDEFINITION",
        "text": UNDERLAY_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        # Unregistered virtual base: same shape, reactors seeded.
        "id": "load-underlaydefinition-base",
        "ty": "underlaydef",
        "dxftype": "UNDERLAYDEFINITION",
        "text": UNDERLAY_TEXT.replace("PDFDEFINITION", "UNDERLAYDEFINITION"),
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
]

ALL_CASES = IMAGEDEF_CASES + REACTOR_CASES + UNDERLAYDEF_CASES


def obj_payload(case: dict) -> dict:
    if case["ty"] == "imagedef":
        schema = imagedef_schema()
        codes = _merge_codes(acdb_image_def_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbRasterImageDef", "attrs": IMAGEDEF_ATTRS},
        ]
    elif case["ty"] == "imagedef_reactor":
        schema = reactor_schema()
        codes = _merge_codes(acdb_image_def_reactor_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbRasterImageDefReactor", "attrs": REACTOR_ATTRS},
        ]
    else:
        schema = underlaydef_schema()
        codes = _merge_codes(acdb_underlay_def_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbUnderlayDefinition", "attrs": UNDERLAYDEF_ATTRS},
        ]
    return {
        "id": case["id"],
        "ty": case["ty"],
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": {str(k): v for k, v in codes.items()},
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "imagedef":
        return imagedef_session(case["text"], case["dxfattribs"], case["steps"])
    if case["ty"] == "imagedef_reactor":
        return reactor_session(case["text"], case["dxfattribs"], case["steps"])
    return underlaydef_session(case["dxftype"], case["text"], case["dxfattribs"], case["steps"])


def test_rust_imagedef_underlaydef_match_oracle(tmp_path):
    for case in ALL_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
