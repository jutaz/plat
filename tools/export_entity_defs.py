# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Exports the definitions of the graphic entities stored in BLOCKS/ENTITIES
(schema, simple loader group codes, R12 elevation folding, minimum export
version and, for entities with a static export, the recorded export layout)
as JSON for the Rust port.

Usage: python tools/export_entity_defs.py [output.json]

Default output: rust/crates/dxf-doc/data/entity_defs.json. The parity test
`tests/test_rust_backend/test_blocks_section_parity.py` fails if the
checked-in file drifts from the oracle classes.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import ezdxf
from ezdxf.entities import factory
from ezdxf.entities.dxfns import DXFNamespace, SubclassProcessor
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagCollector

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export_table_defs as tabledefs  # noqa: E402

DEFAULT_TARGET = (
    Path(__file__).resolve().parent.parent
    / "rust"
    / "crates"
    / "dxf-doc"
    / "data"
    / "entity_defs.json"
)

# Entities using the simple loader whose export is a static sequence of
# subclass markers and attribute lists.
STATIC_TYPES = [
    "3DFACE",
    "ARC",
    "CIRCLE",
    "ELLIPSE",
    "LINE",
    "POINT",
    "SEQEND",
    "SHAPE",
    "SOLID",
    "TEXT",
    "TRACE",
]

# `fast_load_dxfattribs(dxf, mapping, subclass=2, recover=True)` after the
# `DXFGraphic` loader, static export.
GFX2_TYPES = ["XLINE", "RAY", "TOLERANCE", "LIGHT"]

# Simple loader entities with a state dependent export; the Rust port
# implements their export by hand.
CUSTOM_TYPES = ["BLOCK", "ENDBLK", "INSERT", "POLYLINE", "VERTEX"]

# Types with the ATTRIB/ATTDEF loader (text + attribute subclass mappings,
# XRECORD and embedded MTEXT); the Rust port implements the export by hand.
ATTRIB_TYPES = ["ATTRIB", "ATTDEF"]

UNDERLAY_TYPES = ["PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY", "PDFREFERENCE"]

UNDERLAY_VALIDATORS = {"contrast": "intrange:20:101", "fade": "intrange:0:81"}
UNDERLAY_FIXERS = {"contrast": "fitint:20:101", "fade": "fitint:0:81"}

DIMENSION_TYPES = ["DIMENSION", "ARC_DIMENSION", "LARGE_RADIAL_DIMENSION"]

EXPORT_VERSIONS = {"r12": "AC1009", "r2000": "AC1015", "r2007": "AC1021"}


# Closure validators of the graphic entities, identified by (attribute name).
CLOSURE_VALIDATORS = {
    "brightness": "pctrange:0:101",
    "contrast": "pctrange:0:101",
    "fade": "pctrange:0:101",
    "clipping_boundary_type": "clipb:1,2",
    "halign": "halign:0:6",
    "valign": "valign:0:4",
    "text_generation_flag": "textgen:0,2,4,6",
    "smooth_type": "smooth:0,5,6,8",
    "attachment_point": "attach:1:10",
    "flow_direction": "flow:1,3,5",
    "line_spacing_style": "linespace:1,2",
    "line_spacing_factor": "floatrange:0.25:4.0",
    "bg_fill": "bitmask:19",
    "attribute_type": "attribtype:1,2,4",
    "render_mode": "intrange:0:7",
    "ucs_ortho_type": "intrange:0:7",
    "shade_plot_mode": "intrange:0:4",
    "hatch_style": "intrange:0:3",
    "pattern_type": "intrange:0:3",
    "type": "intrange:1:4",
    "constrain": "intrange:0:3",
    "justification": "intrange:0:3",
    "annotation_type": "intrange:0:4",
    "attenuation_type": "intrange:0:3",
}

CLOSURE_FIXERS = {
    "brightness": "pctrange:0:101",
    "contrast": "pctrange:0:101",
    "fade": "pctrange:0:101",
    "line_spacing_factor": "floatrange:0.25:4.0",
    "bg_fill": "bitmask:19",
}

# The ATTRIB tag shares the one line text predicates.
VALIDATOR_ALIASES = {"is_valid_attrib_tag": "is_valid_one_line_text"}

FIXERS = {
    "fix_attrib_tag": "fix_text",
    "_return_default": "default",
    "fix_lineweight": "lineweight",
    "clamp_axis_ratio": "clamp_ratio",
    "fix_one_line_text": "fix_text",
    "fix_integer_bool": "int_bool",
}


# DIMENSION types reuse the names of the MTEXT closures with other bounds.
DIMENSION_CLOSURE_VALIDATORS = {
    "attachment_point": "valign:0:10",
    "line_spacing_style": "linespace2:1:3",
}


def _schema(cls) -> dict:
    """Like export_table_defs._schema() with the names of the closure
    validators of the graphic entities."""
    from ezdxf.lldxf.attributes import XType

    schema = {}
    for name, attrib in cls.DXFATTRIBS._attribs.items():
        if attrib.xtype == XType.callback:
            continue
        validator = attrib.validator
        validator_name = None if validator is None else validator.__name__
        validator_name = VALIDATOR_ALIASES.get(validator_name, validator_name)
        if validator_name == "_validator":
            table = DIMENSION_CLOSURE_VALIDATORS if cls.DXFTYPE in DIMENSION_TYPES else CLOSURE_VALIDATORS
            if cls.DXFTYPE in UNDERLAY_TYPES and name in UNDERLAY_VALIDATORS:
                table = UNDERLAY_VALIDATORS
            validator_name = table.get(name) or CLOSURE_VALIDATORS[name]
        fixer = attrib.fixer
        if fixer is None:
            fixer_name = None
        elif fixer.__name__ == "_fixer":
            fixer_name = (UNDERLAY_FIXERS if cls.DXFTYPE in UNDERLAY_TYPES and name in UNDERLAY_FIXERS else CLOSURE_FIXERS)[name]
        else:
            fixer_name = FIXERS[fixer.__name__]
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


def _elevation_names() -> dict[str, list[str]]:
    """Names passed to elevation_to_z_axis() by the loader of each type."""
    import importlib
    import pkgutil

    import ezdxf.entities as entities

    calls: list[list[str]] = []
    modules = []
    for info in pkgutil.iter_modules(entities.__path__):
        module = importlib.import_module(f"ezdxf.entities.{info.name}")
        if hasattr(module, "elevation_to_z_axis"):
            modules.append(module)
    original = modules[0].elevation_to_z_axis

    def recorder(dxf, names):
        names = list(names)
        calls.append(names)
        return original(dxf, names)

    for module in modules:
        module.elevation_to_z_axis = recorder
    result = {}
    try:
        for dxftype in STATIC_TYPES + CUSTOM_TYPES + ATTRIB_TYPES:
            calls.clear()
            text = f"  0\n{dxftype}\n"
            factory.cls(dxftype).load(ExtendedTags.from_text(text), None)
            result[dxftype] = list(calls[0]) if calls else []
    finally:
        for module in modules:
            module.elevation_to_z_axis = original
    return result


def _simple_mapping(cls) -> list:
    captured = []
    original = SubclassProcessor.simple_dxfattribs_loader

    def recorder(self, dxf, mapping):
        captured.append(mapping)
        return original(self, dxf, mapping)

    SubclassProcessor.simple_dxfattribs_loader = recorder
    try:
        cls.load(ExtendedTags.from_text(f"  0\n{cls.DXFTYPE}\n"), None)
    finally:
        SubclassProcessor.simple_dxfattribs_loader = original
    assert len(captured) == 1, cls.DXFTYPE
    return [[code, name] for code, name in captured[0].items()]


def _record_static(cls) -> dict:
    """Ordered ("m", marker) and ("n", names) events per writer version."""
    events: list = []
    original = DXFNamespace.export_dxf_attribs

    def recorder(self, tagwriter, names):
        events.append(["n", [names] if isinstance(names, str) else list(names)])
        return original(self, tagwriter, names)

    class Collector(TagCollector):
        depth = 0

        def write_tag2(self, code, value):
            if code == 100 and not Collector.depth:
                events.append(["m", value])
            elif code not in (0, 5, 330) and not Collector.depth:
                raise AssertionError(f"{cls.DXFTYPE}: dynamic tag {code}")
            return super().write_tag2(code, value)

    result = {}
    DXFNamespace.export_dxf_attribs = recorder
    try:
        for key, version in EXPORT_VERSIONS.items():
            events.clear()
            entity = cls.new(handle="ABC", owner="1", dxfattribs={}, doc=None)
            entity.export_dxf(Collector(dxfversion=version))
            result[key] = list(events)
    finally:
        DXFNamespace.export_dxf_attribs = original
    return result


def _mapping_pairs(mapping: dict) -> list:
    return [[code, name] for code, name in mapping.items()]


def _graphic_mappings() -> dict:
    """Entity subclass group code mappings of the types using the complex
    `DXFGraphic` loader (AcDbEntity subclass + one entity subclass)."""
    from ezdxf.entities import dxfgfx, lwpolyline, mtext

    return {
        "LWPOLYLINE": lwpolyline.acdb_lwpolyline_group_codes,
        "MTEXT": mtext.acdb_mtext_group_codes,
    }, dxfgfx.acdb_entity_group_codes


def export_entities() -> dict:
    elevation = _elevation_names()
    entries = {}
    for dxftype in STATIC_TYPES + CUSTOM_TYPES:
        cls = factory.cls(dxftype)
        static = dxftype in STATIC_TYPES
        entries[dxftype] = {
            "schema": _schema(cls),
            "mapping": _simple_mapping(cls),
            "elevation": elevation[dxftype],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": _record_static(cls) if static else None,
        }
    subclass_mappings, entity_mapping = _graphic_mappings()
    for dxftype, mapping in subclass_mappings.items():
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "graphic",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(mapping),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }
    from ezdxf.entities import image, spline, xline

    for dxftype, mapping in (("IMAGE", image.acdb_image_group_codes), ("WIPEOUT", image.acdb_wipeout_group_codes)):
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "image",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(mapping),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    entries["SPLINE"] = {
        "loader": "spline",
        "schema": _schema(factory.cls("SPLINE")),
        "mapping": _mapping_pairs(spline.acdb_spline_group_codes),
        "elevation": [],
        "min_version": factory.cls("SPLINE").MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    from ezdxf.entities import acis, mesh

    sub3 = {
        "BODY": {},
        "REGION": {},
        "3DSOLID": acis.acdb_3dsolid_group_codes,
        "SURFACE": acis.acdb_surface_group_codes,
    }
    for dxftype, mapping in sub3.items():
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "modeler",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(acis.acdb_modeler_geometry_group_codes),
            "text_mapping": _mapping_pairs(mapping),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    # SURFACE subclasses: subclass 4 mapping and the codes of the 16 float
    # transformation matrices in load order.
    surfaces = {
        "EXTRUDEDSURFACE": (acis.acdb_extruded_surface_group_codes, [40, 46, 47]),
        "LOFTEDSURFACE": (acis.acdb_lofted_surface_group_codes, [40]),
        "REVOLVEDSURFACE": (acis.acdb_revolved_surface_group_codes, [42]),
        "SWEPTSURFACE": (acis.acdb_swept_surface_group_codes, [40, 41, 46, 47]),
    }
    for dxftype, (mapping4, matrices) in surfaces.items():
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "modeler",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(acis.acdb_modeler_geometry_group_codes),
            "text_mapping": _mapping_pairs(acis.acdb_surface_group_codes),
            "mapping4": _mapping_pairs(mapping4),
            "matrix_codes": matrices,
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    entries["MESH"] = {
        "loader": "mesh",
        "schema": _schema(factory.cls("MESH")),
        "mapping": _mapping_pairs(mesh.acdb_mesh_group_codes),
        "elevation": [],
        "min_version": factory.cls("MESH").MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    from ezdxf.entities import helix, leader, mline, underlay

    entries["MLINE"] = {
        "loader": "mline",
        "schema": _schema(factory.cls("MLINE")),
        "mapping": _mapping_pairs(mline.acdb_mline_group_codes),
        "elevation": [],
        "min_version": factory.cls("MLINE").MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    from ezdxf.entities import mleader

    for dxftype in ("MULTILEADER", "MLEADER"):
        entries[dxftype] = {
            "loader": "mleader",
            "schema": _schema(factory.cls(dxftype)),
            "mapping": _mapping_pairs(mleader.acdb_mleader_group_codes),
            "elevation": [],
            "min_version": factory.cls(dxftype).MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    for dxftype in ("OLE2FRAME", "ACAD_PROXY_ENTITY"):
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "rawsub",
            "schema": _schema(cls),
            "mapping": [],
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    for dxftype in UNDERLAY_TYPES:
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "underlay",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(underlay.acdb_underlay_group_codes),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    entries["LEADER"] = {
        "loader": "leader",
        "schema": _schema(factory.cls("LEADER")),
        "mapping": _mapping_pairs(leader.acdb_leader_group_codes),
        "elevation": [],
        "min_version": factory.cls("LEADER").MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    entries["HELIX"] = {
        "loader": "spline",
        "schema": _schema(factory.cls("HELIX")),
        "mapping": _mapping_pairs(spline.acdb_spline_group_codes),
        "text_mapping": _mapping_pairs(helix.acdb_helix_group_codes),
        "elevation": [],
        "min_version": factory.cls("HELIX").MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    from ezdxf.entities import dimension

    sub3 = {
        "DIMENSION": dimension.acdb_dimension_dummy_group_codes,
        "ARC_DIMENSION": dimension.acdb_arc_dimension_group_codes,
        "LARGE_RADIAL_DIMENSION": dimension.acdb_radial_dimension_large_group_codes,
    }
    for dxftype in DIMENSION_TYPES:
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "dimension",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(sub3[dxftype]),
            "text_mapping": _mapping_pairs(dimension.acdb_dimension_group_codes),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }

    from ezdxf.entities import acad_table

    cls = factory.cls("ACAD_TABLE")
    entries["ACAD_TABLE"] = {
        "loader": "tagstorage",
        "schema": _schema(cls),
        "mapping": _mapping_pairs(acad_table.acdb_table_group_codes),
        "text_mapping": _mapping_pairs(acad_table.acdb_block_reference_group_codes),
        "elevation": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }

    from ezdxf.entities import light, tolerance

    gfx2_mappings = {
        "XLINE": xline.acdb_xline_group_codes,
        "RAY": xline.acdb_xline_group_codes,
        "TOLERANCE": tolerance.acdb_tolerance_group_codes,
        "LIGHT": light.acdb_light_group_codes,
    }
    for dxftype in GFX2_TYPES:
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "gfx2",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(gfx2_mappings[dxftype]),
            "elevation": [],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": _record_static(cls),
        }
    from ezdxf.entities import attrib, text

    for dxftype, mapping in (
        ("ATTRIB", attrib.acdb_attrib_group_codes),
        ("ATTDEF", attrib.acdb_attdef_group_codes),
    ):
        cls = factory.cls(dxftype)
        entries[dxftype] = {
            "loader": "attrib",
            "schema": _schema(cls),
            "mapping": _mapping_pairs(mapping),
            "text_mapping": _mapping_pairs(text.acdb_text_group_codes),
            "elevation": elevation[dxftype],
            "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
            "export": None,
        }
    from ezdxf.entities import viewport

    cls = factory.cls("VIEWPORT")
    entries["VIEWPORT"] = {
        "loader": "viewport",
        "schema": _schema(cls),
        "mapping": _mapping_pairs(viewport.acdb_viewport_group_codes),
        "elevation": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }
    from ezdxf.entities import hatch

    cls = factory.cls("HATCH")
    entries["HATCH"] = {
        "loader": "hatch",
        "schema": _schema(cls),
        "mapping": _mapping_pairs(hatch.acdb_hatch_group_code),
        "elevation": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }
    from ezdxf.entities import mpolygon

    cls = factory.cls("MPOLYGON")
    entries["MPOLYGON"] = {
        "loader": "hatch",
        "schema": _schema(cls),
        "mapping": _mapping_pairs(mpolygon.acdb_mpolygon_group_code),
        "elevation": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }
    # PLANESURFACE is a plain Surface subclass without an extra subclass
    # mapping; derive its schema and mappings like SURFACE.
    cls = factory.cls("PLANESURFACE")
    entries["PLANESURFACE"] = {
        "loader": "modeler",
        "schema": _schema(cls),
        "mapping": _mapping_pairs(acis.acdb_modeler_geometry_group_codes),
        "text_mapping": _mapping_pairs(acis.acdb_surface_group_codes),
        "elevation": [],
        "min_version": cls.MIN_DXF_VERSION_FOR_EXPORT,
        "export": None,
    }
    return {"graphic_mapping": _mapping_pairs(entity_mapping), "entries": entries}


def render() -> str:
    return json.dumps(export_entities(), indent=1, sort_keys=False) + "\n"


def main() -> None:
    ezdxf.new("R2018")  # registers all entity classes
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_TARGET
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(render())


if __name__ == "__main__":
    main()
