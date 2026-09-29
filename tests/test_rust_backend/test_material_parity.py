# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MATERIAL object evaluated against Rust.

Scoped to the MATERIAL entity: load/export (AcDbMaterial subclass,
83 flat scalars, 7 optional 16-float mapper matrices as side storage
at codes 43/47/49/142/144/147/43 interleaved in export order),
fresh-entity defaults. No validators/fixers on the oracle. No
transform. Python `Material` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.material import (
    Material,
    acdb_material,
    acdb_material_group_codes,
)
from ezdxf.lldxf.const import DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbMaterial"

CATCH = (ValueError, TypeError, AttributeError, DXFValueError)

# (attr name, matrix code) in oracle export order. Code 43 appears
# twice (diffuse first, normal last); fetch order matches.
MATRIX_SLOTS = [
    ("diffuse_mapper_matrix", 43),
    ("specular_mapper_matrix", 47),
    ("reflexion_mapper_matrix", 49),
    ("opacity_mapper_matrix", 142),
    ("bump_mapper_matrix", 144),
    ("refraction_mapper_matrix", 147),
    ("normal_mapper_matrix", 43),
]


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_material_codes = _merge_codes(acdb_material_group_codes)


def material_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_material)
    schema = {}
    for name in defs._attribs if hasattr(defs, "_attribs") else []:
        pass
    # DXFAttributes has no public key iterator; use the subclass dict.
    for name, dxfattrib in acdb_material.attribs.items():
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None,
            "fixer": None,
            "dxfversion": dxfattrib.dxfversion,
        }
    for name in ("handle", "owner"):
        dxfattrib = defs.get(name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None,
            "validator": None,
            "fixer": None,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def material_session(text, dxfattribs, matrices, steps) -> list:
    if text is not None:
        entity = Material.from_text(text)
    else:
        entity = Material.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if matrices is not None:
            from ezdxf.math import Matrix44

            for attr, values in matrices.items():
                setattr(entity, attr, Matrix44(values))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                mats = {}
                for attr, _ in MATRIX_SLOTS:
                    m = getattr(entity, attr)
                    mats[attr] = None if m is None else [float(v) for v in m]
                results.append(
                    {
                        "ok": {
                            "name": entity.dxf.name,
                            "description": entity.dxf.description,
                            "channel_flags": entity.dxf.channel_flags,
                            "diffuse_color_method": entity.dxf.diffuse_color_method,
                            "matrices": mats,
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
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


IDENTITY_16 = [1.0 if i in (0, 5, 10, 15) else 0.0 for i in range(16)]

MATERIAL_CASES = [
    {
        "id": "new-defaults",
        "ty": "material",
        "dxftype": "MATERIAL",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "matrices": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-with-matrices",
        "ty": "material",
        "dxftype": "MATERIAL",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "matrices": {
            "diffuse_mapper_matrix": IDENTITY_16,
            "normal_mapper_matrix": IDENTITY_16,
        },
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
]


# Oracle export layout: 8 scalar groups interleaved with 7 matrix
# slots. The payload subclass attrs encode this order with @slot
# markers; the runner splices matrix tags at those positions.
MATERIAL_GROUPS = [
    ["name", "description", "ambient_color_method", "ambient_color_factor",
     "ambient_color_value", "diffuse_color_method", "diffuse_color_factor",
     "diffuse_color_value", "diffuse_map_blend_factor", "diffuse_map_source",
     "diffuse_map_file_name", "diffuse_map_projection_method",
     "diffuse_map_tiling_method", "diffuse_map_auto_transform_method"],
    "@diffuse_mapper_matrix",
    ["specular_gloss_factor", "specular_color_method", "specular_color_factor",
     "specular_color_value", "specular_map_blend_factor", "specular_map_source",
     "specular_map_file_name", "specular_map_projection_method",
     "specular_map_tiling_method", "specular_map_auto_transform_method"],
    "@specular_mapper_matrix",
    ["reflection_map_blend_factor", "reflection_map_source",
     "reflection_map_file_name", "reflection_map_projection_method",
     "reflection_map_tiling_method", "reflection_map_auto_transform_method"],
    "@reflexion_mapper_matrix",
    ["opacity", "opacity_map_blend_factor", "opacity_map_source",
     "opacity_map_file_name", "opacity_map_projection_method",
     "opacity_map_tiling_method", "opacity_map_auto_transform_method"],
    "@opacity_mapper_matrix",
    ["bump_map_blend_factor", "bump_map_source", "bump_map_file_name",
     "bump_map_projection_method", "bump_map_tiling_method",
     "bump_map_auto_transform_method"],
    "@bump_mapper_matrix",
    ["refraction_index", "refraction_map_blend_factor", "refraction_map_source",
     "refraction_map_file_name", "refraction_map_projection_method",
     "refraction_map_tiling_method", "refraction_map_auto_transform_method"],
    "@refraction_mapper_matrix",
    ["normal_map_method", "normal_map_strength", "normal_map_blend_factor",
     "normal_map_source", "normal_map_file_name",
     "normal_map_projection_method", "normal_map_tiling_method",
     "normal_map_auto_transform_method"],
    "@normal_mapper_matrix",
    ["color_bleed_scale", "indirect_dump_scale", "reflectance_scale",
     "transmittance_scale", "two_sided_material", "luminance",
     "luminance_mode", "materials_anonymous", "global_illumination_mode",
     "final_gather_mode", "gen_proc_name", "gen_proc_val_bool",
     "gen_proc_val_int", "gen_proc_val_real", "gen_proc_val_text",
     "gen_proc_table_end", "gen_proc_val_color_index", "gen_proc_val_color_rgb",
     "gen_proc_val_color_name", "map_utile", "translucence",
     "self_illumination", "reflectivity", "illumination_model",
     "channel_flags"],
]

MATERIAL_LAYOUT = []
for _part in MATERIAL_GROUPS:
    if isinstance(_part, str):
        MATERIAL_LAYOUT.append(_part)
    else:
        MATERIAL_LAYOUT.extend(_part)


def material_payload(case: dict) -> dict:
    from ezdxf.entities.material import Material

    schema = material_schema()
    return {
        "id": case["id"],
        "ty": "material",
        "dxftype": case["dxftype"],
        "marker": SUBCLASS_MARKER,
        "schema": schema,
        "mapping": {str(k): v for k, v in merged_material_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": SUBCLASS_MARKER, "attrs": MATERIAL_LAYOUT},
        ],
        "text": case["text"],
        "default_attribs": dict(Material.DEFAULT_ATTRIBS),
        "dxfattribs": case["dxfattribs"],
        "matrices": case["matrices"],
        "matrix_slots": [
            {"attr": attr, "code": code} for attr, code in MATRIX_SLOTS
        ],
        "steps": case["steps"],
    }


def test_rust_material_matches_python_oracle(tmp_path):
    for case in MATERIAL_CASES:
        assert_parity(
            [material_payload(case)],
            lambda c: material_session(
                case["text"], case["dxfattribs"], case["matrices"], case["steps"]
            ),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
