# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS BODY family (SAT path) evaluated against Rust.

Scoped to the pre-2013 SAT entity-tag path, which is doc-free:
BODY, REGION, 3DSOLID, SURFACE, EXTRUDEDSURFACE, LOFTEDSURFACE,
REVOLVEDSURFACE, SWEPTSURFACE. SAT lines travel encoded (crypt) as
code 1/3 tags; the oracle decodes on load and re-encodes on export.
Matrices are instance side storage (always 16 tags on export,
identity default; !=16 tags on load is DXFStructureError). The
R2013/SAB path needs doc.acdsdata and is out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities import acis
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.lldxf.const import (
    DXF12,
    DXF2004,
    DXF2007,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.tools import crypt

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SAT_LINES = ["body $1", "An A-test"]
WIRE = list(crypt.encode(SAT_LINES))


def _body_text(dxftype, extra=""):
    return (
        f"0\n{dxftype}\n5\nABBA\n330\n0\n100\nAcDbEntity\n8\n0\n"
        f"100\nAcDbModelerGeometry\n70\n7\n"
        + "".join(f"1\n{line}\n" for line in WIRE)
        + extra
    )


BODY_TEXT = _body_text("BODY")
REGION_TEXT = _body_text("REGION")
SOLID3D_TEXT = _body_text("3DSOLID")
SURFACE_TEXT = _body_text("SURFACE", "100\nAcDbSurface\n71\n3\n72\n4\n")
EXTRUDED_TEXT = _body_text(
    "EXTRUDEDSURFACE",
    "100\nAcDbSurface\n100\nAcDbExtrudedSurface\n"
    + "".join(f"40\n{float(i)}\n" for i in range(16))
    + "42\n0.5\n70\n5\n71\n6\n290\n1\n"
    + "".join(f"46\n{100 + i}\n" for i in range(16))
    + "".join(f"47\n{200 + i}\n" for i in range(16)),
)
LOFTED_TEXT = _body_text(
    "LOFTEDSURFACE",
    "100\nAcDbSurface\n100\nAcDbLoftedSurface\n"
    + "".join(f"40\n{float(i)}\n" for i in range(16))
    + "70\n11\n",
)
REVOLVED_TEXT = _body_text(
    "REVOLVEDSURFACE",
    "100\nAcDbSurface\n100\nAcDbRevolvedSurface\n90\n36\n"
    + "".join(f"42\n{400 + i}\n" for i in range(16)),
)
SWEPT_TEXT = _body_text(
    "SWEPTSURFACE",
    "100\nAcDbSurface\n100\nAcDbSweptSurface\n"
    + "".join(f"40\n{float(i)}\n" for i in range(16))
    + "".join(f"41\n{300 + i}\n" for i in range(16))
    + "".join(f"46\n{100 + i}\n" for i in range(16))
    + "".join(f"47\n{200 + i}\n" for i in range(16)),
)
BAD_MATRIX_TEXT = _body_text(
    "EXTRUDEDSURFACE",
    "100\nAcDbSurface\n100\nAcDbExtrudedSurface\n" + "40\n1.0\n" * 15,
)

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]
MODELER_ATTRS = ["version", "flags", "uid"]
SOLID3D_ATTRS = ["history_handle"]
SURFACE_ATTRS = ["u_count", "v_count"]
EXTRUDED_ATTRS = [
    "class_id", "sweep_vector", "draft_angle", "draft_start_distance",
    "draft_end_distance", "twist_angle", "scale_factor", "align_angle",
    "solid", "sweep_alignment_flags", "unknown1", "align_start", "bank",
    "base_point_set", "sweep_entity_transform_computed",
    "path_entity_transform_computed",
    "reference_vector_for_controlling_twist",
]
LOFTED_ATTRS = [
    "plane_normal_lofting_type", "start_draft_angle", "end_draft_angle",
    "start_draft_magnitude", "end_draft_magnitude",
    "arc_length_parameterization", "no_twist", "align_direction",
    "simple_surfaces", "closed_surfaces", "solid", "ruled_surface",
    "virtual_guide",
]
REVOLVED_ATTRS = [
    "class_id", "axis_point", "axis_vector", "revolve_angle",
    "start_angle", "draft_angle", "start_draft_distance",
    "end_draft_distance", "twist_angle", "solid", "close_to_axis",
]
SWEPT_ATTRS = [
    "swept_entity_id", "path_entity_id", "draft_angle",
    "draft_start_distance", "draft_end_distance", "twist_angle",
    "scale_factor", "align_angle", "solid", "sweep_alignment",
    "unknown1", "align_start", "bank", "base_point_set",
    "sweep_entity_transform_computed", "path_entity_transform_computed",
    "reference_vector_for_controlling_twist",
]

_CLASSES = {
    "BODY": acis.Body,
    "REGION": acis.Region,
    "3DSOLID": acis.Solid3d,
    "SURFACE": acis.Surface,
    "EXTRUDEDSURFACE": acis.ExtrudedSurface,
    "LOFTEDSURFACE": acis.LoftedSurface,
    "REVOLVEDSURFACE": acis.RevolvedSurface,
    "SWEPTSURFACE": acis.SweptSurface,
}

_SUB_ATTRS = {
    "BODY": [],
    "REGION": [],
    "3DSOLID": SOLID3D_ATTRS,
    "SURFACE": SURFACE_ATTRS,
    "EXTRUDEDSURFACE": SURFACE_ATTRS + EXTRUDED_ATTRS,
    "LOFTEDSURFACE": SURFACE_ATTRS + LOFTED_ATTRS,
    "REVOLVEDSURFACE": SURFACE_ATTRS + REVOLVED_ATTRS,
    "SWEPTSURFACE": SURFACE_ATTRS + SWEPT_ATTRS,
}

_SUB_DEFS = {
    "BODY": [acis.acdb_modeler_geometry],
    "REGION": [acis.acdb_modeler_geometry],
    "3DSOLID": [acis.acdb_modeler_geometry, acis.acdb_3dsolid],
    "SURFACE": [acis.acdb_modeler_geometry, acis.acdb_surface],
    "EXTRUDEDSURFACE": [
        acis.acdb_modeler_geometry, acis.acdb_surface,
        acis.acdb_extruded_surface,
    ],
    "LOFTEDSURFACE": [
        acis.acdb_modeler_geometry, acis.acdb_surface,
        acis.acdb_lofted_surface,
    ],
    "REVOLVEDSURFACE": [
        acis.acdb_modeler_geometry, acis.acdb_surface,
        acis.acdb_revolved_surface,
    ],
    "SWEPTSURFACE": [
        acis.acdb_modeler_geometry, acis.acdb_surface,
        acis.acdb_swept_surface,
    ],
}

_SUB_NAMES = {
    "BODY": ["AcDbModelerGeometry"],
    "REGION": ["AcDbModelerGeometry"],
    "3DSOLID": ["AcDbModelerGeometry", "AcDb3dSolid"],
    "SURFACE": ["AcDbModelerGeometry", "AcDbSurface"],
    "EXTRUDEDSURFACE": ["AcDbModelerGeometry", "AcDbSurface", "AcDbExtrudedSurface"],
    "LOFTEDSURFACE": ["AcDbModelerGeometry", "AcDbSurface", "AcDbLoftedSurface"],
    "REVOLVEDSURFACE": ["AcDbModelerGeometry", "AcDbSurface", "AcDbRevolvedSurface"],
    "SWEPTSURFACE": ["AcDbModelerGeometry", "AcDbSurface", "AcDbSweptSurface"],
}

_MATRICES = {
    "BODY": [],
    "REGION": [],
    "3DSOLID": [],
    "SURFACE": [],
    "EXTRUDEDSURFACE": [
        ("m40", "transformation_matrix_extruded_entity"),
        ("m46", "sweep_entity_transformation_matrix"),
        ("m47", "path_entity_transformation_matrix"),
    ],
    "LOFTEDSURFACE": [("m40", "transformation_matrix_lofted_entity")],
    "REVOLVEDSURFACE": [("m42", "transformation_matrix_revolved_entity")],
    "SWEPTSURFACE": [
        ("m40", "transformation_matrix_sweep_entity"),
        ("m41", "transformation_matrix_path_entity"),
        ("m46", "sweep_entity_transformation_matrix"),
        ("m47", "path_entity_transformation_matrix"),
    ],
}

_TEXTS = {
    "BODY": BODY_TEXT,
    "REGION": REGION_TEXT,
    "3DSOLID": SOLID3D_TEXT,
    "SURFACE": SURFACE_TEXT,
    "EXTRUDEDSURFACE": EXTRUDED_TEXT,
    "LOFTEDSURFACE": LOFTED_TEXT,
    "REVOLVEDSURFACE": REVOLVED_TEXT,
    "SWEPTSURFACE": SWEPT_TEXT,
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


def acis_schema(dxftype) -> dict:
    from ezdxf.entities.solid import acdb_entity

    defs = DXFAttributes(base_class, acdb_entity, *_SUB_DEFS[dxftype])
    schema = {}
    for name in ENTITY_ATTRS + MODELER_ATTRS + _SUB_ATTRS[dxftype]:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, (dxftype, name)
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer_kind, fixer_kind
        )
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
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


def acis_session(dxftype, text, steps) -> list:
    cls = _CLASSES[dxftype]
    try:
        from ezdxf.lldxf.const import DXFStructureError

        _STRUCT = DXFStructureError
    except ImportError:
        _STRUCT = ()
    try:
        entity = cls.from_text(text)
    except (ValueError, TypeError, AttributeError, DXFValueError, _STRUCT) as e:
        return [{"error": type(e).__name__} for _ in steps]
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {
                    name: _freeze(entity.dxf.get(name, None))
                    for name in ENTITY_ATTRS + MODELER_ATTRS + _SUB_ATTRS[dxftype]
                }
                view["sat"] = list(entity.sat)
                for _key, prop in _MATRICES[dxftype]:
                    m = getattr(entity, prop)
                    view[prop] = [list(m.get_row(i)) for i in range(4)]
                results.append({"ok": view})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                if not entity.preprocess_export(collector):
                    results.append({"ok": []})
                else:
                    entity.export_dxf(collector)
                    results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError, _STRUCT) as e:
            results.append({"error": type(e).__name__})
    return results


ACIS_CASES = [
    {"id": f"load-{t.lower()}", "ty": "acis", "dxftype": t, "text": _TEXTS[t]}
    for t in _TEXTS
] + [
    {
        "id": "solid3d-r2004",
        "ty": "acis",
        "dxftype": "3DSOLID",
        "text": SOLID3D_TEXT,
        "writer_version": DXF2004,
    },
    {
        "id": "body-below-gate",
        "ty": "acis",
        "dxftype": "BODY",
        "text": BODY_TEXT,
        "writer_version": DXF12,
    },
    {
        "id": "extruded-bad-matrix",
        "ty": "acis",
        "dxftype": "EXTRUDEDSURFACE",
        "text": BAD_MATRIX_TEXT,
    },
]


def acis_payload(case: dict) -> dict:
    from ezdxf.entities.solid import acdb_entity, acdb_entity_group_codes

    dxftype = case["dxftype"]
    codes = dict(acdb_entity_group_codes)
    for mod in _SUB_DEFS[dxftype]:
        from ezdxf.lldxf.attributes import group_code_mapping

        for code, name in group_code_mapping(mod).items():
            codes.setdefault(code, name)
    markers = [{"marker": None, "attrs": []}]
    markers.append({"marker": "AcDbEntity", "attrs": ENTITY_ATTRS})
    for marker, mod in zip(_SUB_NAMES[dxftype], _SUB_DEFS[dxftype]):
        from ezdxf.lldxf.attributes import group_code_mapping

        _ = group_code_mapping(mod)
        markers.append({"marker": marker, "attrs": []})
    # Fill per-subclass attr lists in payload order.
    markers[2]["attrs"] = MODELER_ATTRS
    if dxftype == "3DSOLID":
        markers[3]["attrs"] = SOLID3D_ATTRS
    elif dxftype in ("SURFACE", "EXTRUDEDSURFACE", "LOFTEDSURFACE",
                     "REVOLVEDSURFACE", "SWEPTSURFACE"):
        markers[3]["attrs"] = SURFACE_ATTRS
        if dxftype != "SURFACE":
            markers[4]["attrs"] = _SUB_ATTRS[dxftype][len(SURFACE_ATTRS):]
    steps = [
        {"op": "attrs"},
        {
            "op": "export",
            "writer_version": case.get("writer_version", DXF2007),
        },
    ]
    return {
        "id": case["id"],
        "ty": "acis",
        "dxftype": dxftype,
        "schema": acis_schema(dxftype),
        "mapping": {str(k): v for k, v in codes.items()},
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": None,
        "steps": steps,
    }


def test_rust_acis_match_oracle(tmp_path):
    for case in ACIS_CASES:
        writer = case.get("writer_version", DXF2007)
        steps = [
            {"op": "attrs"},
            {"op": "export", "writer_version": writer},
        ]
        assert_parity(
            [acis_payload(case)],
            lambda c, _case=case, _steps=steps: acis_session(
                _case["dxftype"], _case["text"], _steps
            ),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
