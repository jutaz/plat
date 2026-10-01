# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.xclip.XClip` (upstream test_429_xclip.py).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on
the Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Entity handles are not comparable across implementations, so the steps expose
structure and booleans (SPATIAL_FILTER owner / reactors / hard ownership /
membership of the objects section, extension dictionary state) and the clipping
geometry bit for bit.

Everything in the upstream test is ported. Additional cases cover rotated, scaled
and base point shifted INSERT entities for the WCS paths, a non-invertible
INSERT matrix, non-INSERT entities, explicit and automatic inversion extents,
re-using a clipper for a second path, and the `ignore_acad_compatibility=False`
no-op. Nothing is left out as non-portable.
"""

from __future__ import annotations

import ezdxf
from ezdxf import xclip
from ezdxf.entities import factory, Dictionary
from ezdxf.entities.acad_xrec_roundtrip import RoundtripXRecord

from ._bridge import assert_parity

VERSIONS = ("AC1027", "AC1015")
TEST_BLK = "TEST_BLK"
EMPTY_BLK = "EMPTY_BLK"
BASE_BLK = "BASE_BLK"
INVERTED = "ACAD_INVERTEDCLIP_ROUNDTRIP"
COMPARE = "ACAD_INVERTEDCLIP_ROUNDTRIP_COMPARE"


def insert(as_="i", at=(10, 10), block=TEST_BLK, **dxfattribs):
    return {"op": "insert", "as": as_, "block": block, "at": list(at), "dxfattribs": dxfattribs}


def clip(ref="i", as_="c"):
    return {"op": "clip", "ref": ref, "as": as_}


def set_block(vertices, c="c"):
    return {"op": "set_block", "clip": c, "vertices": vertices}


def set_wcs(vertices, c="c"):
    return {"op": "set_wcs", "clip": c, "vertices": vertices}


def invert(c="c", extents=None, flag=True):
    return {"op": "invert", "clip": c, "extents": extents, "flag": flag}


def call(op, c="c"):
    return {"op": op, "clip": c}


def get(what, c="c"):
    return {"op": what, "clip": c}


BASIC = [insert(), clip()]
INFO = ["props", "block_path", "wcs_path", "structure", "sf_data", "sections", "insert_xdict"]


def dump(c="c"):
    return [get(w, c) for w in INFO]


CASES = {
    "new_clipping_path_dxf_structure": BASIC + [
        set_block([(-1, -1), (2, 2)]), get("structure"), get("sf_data"), get("props"),
    ],
    "new_clipping_path_geometry": BASIC + [
        set_block([(-2, -1), (2, -1), (0, 2)]), get("block_path"),
    ],
    "invalid_clipping_path_empty": BASIC + [set_block([]), get("props"), get("structure")],
    "invalid_clipping_path_single": BASIC + [set_block([(0, 0)]), get("props"), get("structure")],
    "rectangular_clipping_path_geometry": BASIC + [set_block([(-1, 2), (2, -1)]), get("block_path")],
    "new_spatial_filter_parameters": BASIC + [
        set_block([(-1, -1), (2, 2)]), get("props"), get("sf_data"),
    ],
    "enable_clipping_without_path": BASIC + [
        call("enable"), get("props"), call("disable"), get("props"), get("structure"), get("insert_xdict"),
    ],
    "toggle_clipping_state": BASIC + [
        set_block([(0, 0), (1, 1)]), get("props"),
        call("disable"), get("props"), get("sf_data"),
        call("enable"), get("props"),
    ],
    "discard_clipping_path": BASIC + [
        set_block([(0, 0), (1, 1)]),
        {"op": "capture_sf", "clip": "c", "as": "sf"},
        call("discard"),
        get("props"), {"op": "sf_info", "ref": "sf"}, get("insert_xdict"), get("block_path"), get("structure"),
    ],
    "discard_without_clipping_path": BASIC + [call("discard"), get("props"), get("insert_xdict")],
    "cleanup_base_entity": BASIC + [
        set_block([(0, 0), (1, 1)]),
        call("cleanup"), get("insert_xdict"),
        call("discard"), get("insert_xdict"),
        call("cleanup"), get("insert_xdict"),
    ],
    "cleanup_without_xdict": BASIC + [call("cleanup"), get("insert_xdict")],
    "get_wcs_clipping_path": BASIC + [set_block([(0, 0), (1, 1)]), get("wcs_path")],
    "set_wcs_clipping_path": BASIC + [set_wcs([(10, 10), (11, 11)]), get("block_path"), get("wcs_path")],
    "invert_clip_without_clipping_path": BASIC + [invert(), get("props"), get("insert_xdict")],
    "cannot_invert_clipping_path_twice": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), invert(), get("props"),
    ],
    "invert_clipping_path_properties": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), get("props"), get("block_path"), get("wcs_path"),
    ],
    "invert_clipping_path_dxf_structure": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), get("structure"), get("sections"), get("sf_data"),
    ],
    # beyond upstream
    "clipper_for_non_insert": [{"op": "add_line", "as": "line"}, clip("line")],
    "second_clipper_sees_path": BASIC + [
        set_block([(0, 0), (4, 4)]), clip("i", "d"), get("props", "d"), get("block_path", "d"), get("structure", "d"),
        call("discard", "d"), get("props", "c"), get("props", "d"),
    ],
    "clipper_before_and_after": BASIC + [
        clip("i", "d"), set_block([(0, 0), (4, 4)], "d"), get("props", "c"), clip("i", "e"), get("props", "e"),
    ],
    "set_twice_reuses_structure": BASIC + [
        set_block([(0, 0), (4, 4)]), set_block([(-5, -5), (0, 3), (5, 5)]), get("block_path"), get("structure"),
        {"op": "objects_len"},
    ],
    "rotated_scaled_insert_wcs": [
        insert(at=(5, -3), rotation=30, xscale=2, yscale=3), clip(),
        set_block([(0, 0), (1, 1)]), get("wcs_path"), get("block_path"),
        set_wcs([(3, 4), (9, 8)]), get("block_path"), get("wcs_path"),
        set_wcs([(3, 4), (9, 8), (0, 12)]), get("block_path"), get("wcs_path"),
    ],
    "extrusion_insert_wcs": [
        insert(at=(1, 2, 3), extrusion=(0, 0, -1), rotation=15), clip(),
        set_block([(0, 0), (2, 2)]), get("wcs_path"),
        set_wcs([(1, 1), (4, 3), (2, 6)]), get("block_path"),
    ],
    "base_point_insert_wcs": [
        insert(block=BASE_BLK, at=(7, 8), rotation=90), clip(),
        set_block([(0, 0), (2, 2)]), get("wcs_path"),
        set_wcs([(0, 0), (5, 5)]), get("block_path"),
    ],
    "non_invertible_insert_matrix": [
        insert(xscale=0), clip(), set_wcs([(0, 0), (1, 1)]), get("props"), get("insert_xdict"),
    ],
    "set_wcs_invalid_vertices": BASIC + [set_wcs([]), get("props"), set_wcs([(1, 1)]), get("props")],
    "invert_with_explicit_extents": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(extents=[(-10, -10), (30, 40)]), get("block_path"), get("sections"),
    ],
    "invert_polygon_path": BASIC + [
        set_block([(2, 2), (8, 2), (5, 8)]), invert(), get("block_path"), get("sections"), get("props"),
    ],
    "invert_closed_polygon_path": BASIC + [
        set_block([(2, 2), (8, 2), (5, 8), (2, 2)]), invert(), get("block_path"), get("sections"),
    ],
    "invert_with_empty_block": [
        insert(block=EMPTY_BLK), clip(), set_block([(2, 2), (8, 8)]), invert(), get("block_path"),
    ],
    "invert_path_outside_block": BASIC + [
        set_block([(20, 20), (30, 35)]), invert(), get("block_path"),
    ],
    "invert_with_base_point_block": [
        insert(block=BASE_BLK, at=(0, 0)), clip(), set_block([(2, 2), (8, 8)]), invert(), get("block_path"),
    ],
    "invert_flag_false_is_noop": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(flag=False), get("props"), get("sections"),
        invert(flag=False), invert(), invert(flag=False), get("props"),
    ],
    "set_block_after_invert": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), get("props"), set_block([(0, 0), (3, 3)]),
        get("props"), get("block_path"), get("sections"), get("structure"),
    ],
    "invert_after_set_block_again": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), set_block([(1, 1), (4, 4)]), invert(), get("block_path"), get("sections"),
    ],
    "discard_inverted_clip": BASIC + [
        set_block([(2, 2), (8, 8)]), invert(), {"op": "capture_sf", "clip": "c", "as": "sf"},
        call("discard"), get("props"), {"op": "sf_info", "ref": "sf"}, get("insert_xdict"),
        call("cleanup"), get("insert_xdict"),
        set_block([(0, 0), (1, 1)]), get("structure"), get("props"),
    ],
    "two_inserts_independent": [
        insert("i"), insert("j", at=(0, 0)), clip("i", "c"), clip("j", "d"),
        set_block([(0, 0), (1, 1)], "c"), get("props", "c"), get("props", "d"),
        set_block([(5, 5), (6, 7)], "d"), get("block_path", "c"), get("block_path", "d"), get("wcs_path", "d"),
    ],
}


def vlist(vertices):
    return [[float(v.x), float(v.y)] for v in vertices]


def path_dump(p):
    return {
        "vertices": vlist(p.vertices),
        "inverted_clip": vlist(p.inverted_clip),
        "inverted_clip_compare": vlist(p.inverted_clip_compare),
        "is_inverted_clip": p.is_inverted_clip,
    }


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    blk = doc.blocks.new(TEST_BLK)
    blk.add_line((0, 0), (10, 10))
    doc.blocks.new(EMPTY_BLK)
    base = doc.blocks.new(BASE_BLK, base_point=(3, 4))
    base.add_line((0, 0), (10, 10))
    msp = doc.modelspace()
    refs, clips = {}, {}
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            c = clips.get(s.get("clip"))
            if op == "insert":
                refs[s["as"]] = msp.add_blockref(s["block"], s["at"], dxfattribs=s["dxfattribs"])
            elif op == "add_line":
                refs[s["as"]] = msp.add_line((0, 0), (1, 1))
            elif op == "clip":
                clips[s["as"]] = xclip.XClip(refs[s["ref"]])
            elif op == "set_block":
                c.set_block_clipping_path(s["vertices"])
            elif op == "set_wcs":
                c.set_wcs_clipping_path(s["vertices"])
            elif op == "invert":
                c.invert_clipping_path(s["extents"], ignore_acad_compatibility=s["flag"])
            elif op == "enable":
                c.enable_clipping()
            elif op == "disable":
                c.disable_clipping()
            elif op == "discard":
                c.discard_clipping_path()
            elif op == "cleanup":
                c.cleanup()
            elif op == "capture_sf":
                refs[s["as"]] = c.get_spatial_filter()
            elif op == "sf_info":
                sf = refs[s["ref"]]
                value = {"alive": sf.is_alive, "in_objects": sf in doc.objects}
            elif op == "props":
                value = {
                    "has": c.has_clipping_path,
                    "enabled": c.is_clipping_enabled,
                    "inverted": c.is_inverted_clip,
                }
            elif op == "block_path":
                value = path_dump(c.get_block_clipping_path())
            elif op == "wcs_path":
                value = path_dump(c.get_wcs_clipping_path())
            elif op == "structure":
                sf = c.get_spatial_filter()
                if sf is None:
                    value = {"sf": False}
                else:
                    af = doc.entitydb.get(sf.dxf.owner)
                    value = {
                        "sf": True,
                        "bound": factory.is_bound(sf, doc),
                        "owner_is_dict": isinstance(af, Dictionary),
                        "hard_owned": af.dxf.hard_owned == 1,
                        "spatial_is_sf": af.get("SPATIAL") is sf,
                        "reactor": sf.reactors is not None and af.dxf.handle in sf.reactors,
                        "xdict_ok": c._insert.get_extension_dict()["ACAD_FILTER"] is af,
                        "in_objects": sf in doc.objects,
                    }
            elif op == "sf_data":
                sf = c.get_spatial_filter()
                if sf is None:
                    value = None
                else:
                    d = sf.dxf
                    value = {
                        "origin": [float(x) for x in d.origin],
                        "extrusion": [float(x) for x in d.extrusion],
                        "front": d.has_front_clipping_plane,
                        "front_distance": d.front_clipping_plane_distance,
                        "back": d.has_back_clipping_plane,
                        "back_distance": d.back_clipping_plane_distance,
                        "enabled": d.is_clipping_enabled,
                        "inverse": list(sf.inverse_insert_matrix),
                        "transform": list(sf.transform_matrix),
                        "boundary": vlist(sf.boundary_vertices),
                    }
            elif op == "sections":
                sf = c.get_spatial_filter()
                xrec = None
                if sf is not None and sf.has_extension_dict:
                    xrec = sf.get_extension_dict().get("ACAD_XREC_ROUNDTRIP")
                if xrec is None:
                    value = None
                else:
                    rtr = RoundtripXRecord(xrec)
                    value = {
                        "inverted": len(rtr.get_section(INVERTED)),
                        "compare": len(rtr.get_section(COMPARE)),
                        "reactor": sf.get_extension_dict().handle in xrec.reactors,
                    }
            elif op == "insert_xdict":
                value = c._insert.has_extension_dict
            elif op == "objects_len":
                value = len([e for e in doc.objects])
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [
        {"id": f"{name}:{version}", "version": version, "steps": steps}
        for name, steps in CASES.items()
        for version in VERSIONS
    ]


def test_429_xclip(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="misc_doc_runner")
