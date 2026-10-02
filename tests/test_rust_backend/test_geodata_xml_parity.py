# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `GeoData.get_crs`, `get_crs_transformation` and `decoded_units`
(test_135_geo_data.py `test_interpreting_geodata`), including the XML error paths.

Each case builds a GEODATA object through `doc.objects.new_entity` (optionally
`setup_local_grid`, a definition string, mesh faces) and calls one helper.
Python is the oracle, the Rust side is `geodata_xml_runner`.

Not ported: DOCTYPE internal subsets (`<!DOCTYPE a [<!ENTITY ...>]>`) that `xml.etree`
expands; the Rust parser has no DTD support and reports a parse error. A plain
`<!DOCTYPE a>` is skipped like expat does.
"""

from __future__ import annotations

from pathlib import Path

import ezdxf

from ._bridge import assert_parity

HOUSES = Path(__file__).parents[1] / "test_01_dxf_entities" / "houses_of_parliament_georeferenced.dxf"

ALIAS = '<Alias id="{id}" type="CoordinateSystem"><ObjectId>X</ObjectId><Namespace>EPSG Code</Namespace></Alias>'
AXIS = "<Axis><CoordinateSystemAxis><AxisOrder>1</AxisOrder><AxisAbbreviation>{a}</AxisAbbreviation></CoordinateSystemAxis></Axis>"


def xml(id="27700", axis="E"):
    return f"<Dictionary xmlns=\"urn:x\">{ALIAS.format(id=id)}{AXIS.format(a=axis)}</Dictionary>"


def houses():
    doc = ezdxf.readfile(HOUSES)
    g = doc.modelspace().get_geodata()
    attribs = {k: (list(v) if hasattr(v, "__iter__") and not isinstance(v, str) else v) for k, v in g.dxf.all_existing_dxf_attribs().items() if k not in ("handle", "owner")}
    return attribs, g.coordinate_system_definition


H_ATTRIBS, H_CSD = houses()
GRID = {"design": [1, 2, 0], "reference": [100, 200, 0], "north": [1, 1]}

CASES = {
    "houses_crs": {"attribs": H_ATTRIBS, "csd": H_CSD, "call": "get_crs"},
    "houses_units": {"attribs": H_ATTRIBS, "csd": H_CSD, "call": "decoded_units"},
    "houses_transformation": {"attribs": H_ATTRIBS, "csd": H_CSD, "call": "get_crs_transformation"},
    "houses_transformation_nc": {"attribs": H_ATTRIBS, "csd": H_CSD, "call": "get_crs_transformation_nc"},
    "grid_default_crs": {"grid": GRID, "units": 6, "call": "get_crs"},
    "grid_default_transformation": {"grid": GRID, "units": 6, "call": "get_crs_transformation"},
    "grid_cm_transformation": {"grid": {**GRID, "north": [0, 1]}, "units": 5, "call": "get_crs_transformation"},
    "grid_units": {"grid": GRID, "units": 4, "call": "decoded_units"},
    "units_default": {"call": "decoded_units"},
    "units_unitless": {"attribs": {"horizontal_units": 0, "vertical_units": 25}, "call": "decoded_units"},
    "units_bad": {"attribs": {"horizontal_units": 99}, "call": "decoded_units"},
    "units_negative": {"attribs": {"horizontal_units": -3}, "call": "decoded_units"},
    "empty_csd": {"call": "get_crs"},
    "not_xml": {"csd": "not xml", "call": "get_crs"},
    "unclosed": {"csd": "<a><b></a>", "call": "get_crs"},
    "two_roots": {"csd": "<a/><b/>", "call": "get_crs"},
    "bad_entity": {"csd": "<a>&nope;</a>", "call": "get_crs"},
    "bad_attr": {"csd": "<a x=1/>", "call": "get_crs"},
    "dup_attr": {"csd": '<a x="1" x="2"/>', "call": "get_crs"},
    "prefix_unbound": {"csd": "<p:a/>", "call": "get_crs"},
    "prolog_comment": {"csd": "<?xml version='1.0'?><!-- c -->" + xml(), "call": "get_crs"},
    "xml_ok": {"csd": xml(), "call": "get_crs"},
    "xml_axis_n": {"csd": xml(axis="N"), "call": "get_crs"},
    "xml_axis_w": {"csd": xml(axis="W"), "call": "get_crs"},
    "xml_axis_s": {"csd": xml(axis="S"), "call": "get_crs"},
    "xml_axis_unknown": {"csd": xml(axis="Q"), "call": "get_crs"},
    "xml_axis_empty": {"csd": xml(axis=""), "call": "get_crs"},
    "xml_bad_id": {"csd": xml(id="abc"), "call": "get_crs"},
    "xml_id_spaces": {"csd": xml(id=" 42 "), "call": "get_crs"},
    "xml_id_underscore": {"csd": xml(id="4_2"), "call": "get_crs"},
    "xml_id_negative": {"csd": xml(id="-7"), "call": "get_crs"},
    "xml_id_empty": {"csd": xml(id=""), "call": "get_crs"},
    "xml_no_alias": {"csd": "<D>" + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_no_axis": {"csd": "<D>" + ALIAS.format(id="1") + "</D>", "call": "get_crs"},
    "xml_alias_without_id": {"csd": '<D><Alias type="CoordinateSystem"><Namespace>EPSG Code</Namespace></Alias></D>', "call": "get_crs"},
    "xml_alias_wrong_ns": {"csd": '<D><Alias id="1" type="CoordinateSystem"><Namespace>Other</Namespace></Alias>' + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_alias_wrong_type": {"csd": '<D><Alias id="1" type="Datum"><Namespace>EPSG Code</Namespace></Alias>' + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_alias_no_namespace": {"csd": '<D><Alias id="1" type="CoordinateSystem"/>' + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_second_alias_wins_first_match": {
        "csd": '<D><Alias id="1" type="Datum"/>' + ALIAS.format(id="2") + ALIAS.format(id="3") + AXIS.format(a="E") + "</D>",
        "call": "get_crs",
    },
    "xml_nested_alias_ignored": {"csd": "<D><X>" + ALIAS.format(id="5") + "</X>" + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_axis_order2_only": {"csd": "<D>" + ALIAS.format(id="1") + "<CoordinateSystemAxis><AxisOrder>2</AxisOrder><AxisAbbreviation>E</AxisAbbreviation></CoordinateSystemAxis></D>", "call": "get_crs"},
    "xml_axis_no_abbreviation": {"csd": "<D>" + ALIAS.format(id="1") + "<CoordinateSystemAxis><AxisOrder>1</AxisOrder></CoordinateSystemAxis></D>", "call": "get_crs"},
    "xml_cdata_entities": {"csd": '<D><Alias id="9" type="CoordinateSystem"><Namespace><![CDATA[EPSG Code]]></Namespace></Alias>' + AXIS.format(a="&#69;") + "</D>", "call": "get_crs"},
    "xml_text_after_child": {"csd": '<D><Alias id="9" type="CoordinateSystem"><Namespace>EPSG <b/>Code</Namespace></Alias>' + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_leading_text_wins": {"csd": '<D><Alias id="9" type="CoordinateSystem"><Namespace>EPSG Code<b/>tail</Namespace></Alias>' + AXIS.format(a="E") + "</D>", "call": "get_crs"},
    "xml_doctype": {"csd": "<!DOCTYPE a>" + xml(), "call": "get_crs"},
    "xml_axis_n_transformation": {"csd": xml(axis="N"), "attribs": {"coordinate_type": 1}, "call": "get_crs_transformation"},
    "xml_axis_n_transformation_nc": {"csd": xml(axis="N"), "attribs": {"coordinate_type": 1}, "call": "get_crs_transformation_nc"},
    "default_coordinate_type_untested": {"csd": xml(), "call": "get_crs_transformation"},
    "default_coordinate_type_nc": {"csd": xml(), "call": "get_crs_transformation_nc"},
    "grid_user_scale": {"grid": GRID, "attribs": {"user_scale_factor": 2.0}, "call": "get_crs_transformation"},
    "grid_scale_method": {"grid": GRID, "attribs": {"scale_estimation_method": 2}, "call": "get_crs_transformation"},
    "grid_sea_level": {"grid": GRID, "attribs": {"sea_level_correction": 1}, "call": "get_crs_transformation"},
    "grid_sea_elevation": {"grid": GRID, "attribs": {"sea_level_elevation": 5.0}, "call": "get_crs_transformation"},
    "grid_up_direction": {"grid": GRID, "attribs": {"up_direction": [0, 1, 0]}, "call": "get_crs_transformation"},
    "grid_tag": {"grid": GRID, "attribs": {"observation_coverage_tag": "x"}, "call": "get_crs_transformation"},
    "grid_tag_nc": {"grid": GRID, "attribs": {"observation_to_tag": "x"}, "call": "get_crs_transformation_nc"},
    "grid_faces": {"grid": GRID, "faces": [[0, 1, 2]], "call": "get_crs_transformation"},
    "grid_faces_nc": {"grid": GRID, "faces": [[0, 1, 2]], "call": "get_crs_transformation_nc"},
    "grid_custom_crs_err": {"grid": {**GRID, "crs": "<crs/>"}, "call": "get_crs_transformation"},
    "grid_unit_scales": {"grid": GRID, "attribs": {"vertical_unit_scale": 3.0}, "call": "get_crs_transformation"},
}


def rnd(v):
    if isinstance(v, (list, tuple)):
        return [rnd(x) for x in v]
    if isinstance(v, float):
        return round(v * 1e9) / 1e9 + 0.0
    return v


def oracle(case):
    try:
        doc = ezdxf.new(case.get("version", "R2010"))
        if "units" in case:
            doc.units = case["units"]
        attribs = dict(case.get("attribs") or {})
        g = doc.objects.new_entity("GEODATA", dxfattribs={**attribs, "owner": "0"})
        if "grid" in case:
            kw = {"design_point": case["grid"]["design"], "reference_point": case["grid"]["reference"]}
            if "north" in case["grid"]:
                kw["north_direction"] = case["grid"]["north"]
            if "crs" in case["grid"]:
                kw["crs"] = case["grid"]["crs"]
            g.setup_local_grid(**kw)
        if "csd" in case:
            g.coordinate_system_definition = case["csd"]
        if "faces" in case:
            g.faces = [tuple(f) for f in case["faces"]]
        call = case["call"]
        if call == "get_crs":
            value = list(g.get_crs())
        elif call.startswith("get_crs_transformation"):
            m, epsg = g.get_crs_transformation(no_checks=call.endswith("_nc"))
            value = [list(m), epsg]
        else:
            value = list(g.decoded_units())
        return {"ok": rnd(value)}
    except Exception as e:
        return {"error": type(e).__name__}


def test_geodata_xml(tmp_path):
    from ._bridge import run_rust_runner

    cases = [{"id": k, **v} for k, v in CASES.items()]
    actual = run_rust_runner(cases, tmp_path, "dxf-doc", "geodata_xml_runner")
    bad = []
    for case in cases:
        want = oracle(case)
        got = actual[case["id"]]
        if "ok" in got:
            got = {"ok": rnd(got["ok"])}
        if got != want:
            bad.append((case["id"], want, got))
    assert not bad, bad
