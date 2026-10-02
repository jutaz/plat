# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document level remainder of upstream tests/test_02_dxf_graphics
(test_207/208 ATTRIB/ATTDEF embedded MTEXT, test_228 add_mesh/edit_data,
test_226 add_open_spline/add_rational_spline, test_235 add_leader and
LEADER.virtual_entities, HELIX/TOLERANCE/LIGHT new_entity defaults, the document
level part of test_245 WIPEOUT).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on
the Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Not ported:
- LEADER.virtual_entities with a user arrow block holding other content than
  LINE/CIRCLE/ARC/SOLID/LWPOLYLINE/MTEXT/TEXT (other entity types report
  Unsupported); `add_leader` arrow blocks (OPEN, CLOSED, ... via
  ARROWS.create_block) and INSERT explode of user blocks are covered.
- `set_text("new\\r\\ntext")`-like raw int content (`mtext.text = 123`) stores the raw
  int in Python, an oracle quirk.
"""

from __future__ import annotations

from ezdxf.entities import MText
from ezdxf.math import Matrix44, Vec3

import ezdxf

from ._bridge import assert_parity
from .test_blocks_section_parity import entity_view
from .test_tables_section_parity import view  # noqa: F401


def v(ref):
    return {"op": "view", "ref": ref}


def add_mesh(as_="m", layout="msp", **kw):
    return {"op": "add_mesh", "layout": layout, "as": as_, **kw}


def new_entity(type_, as_="e", layout="msp", **kw):
    return {"op": "new_entity", "type": type_, "layout": layout, "as": as_, **kw}


def edit(ref, *actions):
    return {"op": "mesh_edit", "ref": ref, "actions": list(actions)}


def spline(kind, points, as_="s", **kw):
    return {"op": "spline", "kind": kind, "points": points, "as": as_, **kw}


def helix(as_="h", radius=2, pitch=1, turns=3, ccw=True, **kw):
    return {"op": "helix", "as": as_, "radius": radius, "pitch": pitch, "turns": turns, "ccw": ccw, **kw}


def leader(vertices, as_="l", **kw):
    return {"op": "leader", "vertices": vertices, "as": as_, **kw}


def lvirt(ref="l"):
    return {"op": "leader_virtual", "ref": ref}


def attdef(tag="T", as_="a"):
    return {"op": "attdef", "tag": tag, "as": as_}


def attrib(as_="a", tag="T", text="txt"):
    return {"op": "attrib", "tag": tag, "text": text, "as": as_}


def set_mtext(ref="a", text="a\\Pb", graphic=True, **attribs):
    return {"op": "set_mtext", "ref": ref, "text": text, "attribs": attribs, "graphic": graphic}


def ref_op(op, ref="a", **kw):
    return {"op": op, "ref": ref, **kw}


def wipeout(vertices, as_="w", **kw):
    return {"op": "wipeout", "layout": "msp", "vertices": vertices, "as": as_, **kw}


SQUARE = [[0, 0], [10, 0], [10, 10], [0, 10]]
PTS = [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]]
TRI = [[0, 0], [1, 1], [2, 1]]
EDIT_CUBE = [
    ["add_face", [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]],
    ["add_face", [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]],
    ["add_edge_crease", 0, 1, 2.5],
]

CASES = {
    "mesh_defaults": ("R2018", [add_mesh(), v("m")]),
    "mesh_r2000": ("R2000", [add_mesh(), v("m")]),
    "mesh_r12": ("R12", [add_mesh()]),
    "mesh_attribs": ("R2018", [add_mesh(attribs={"layer": "X", "color": 3}), v("m")]),
    "mesh_edit": (
        "R2018",
        [add_mesh(), edit("m", *EDIT_CUBE), v("m"), edit("m", ["optimize"]), v("m")],
    ),
    "mesh_edit_error": (
        "R2018",
        [add_mesh(), edit("m", ["add_face", [[0, 0, 0], [1, 0, 0], [1, 1, 0]]]), edit("m", ["add_edge_crease", 0, 99, 1]), v("m")],
    ),
    "new_helix": ("R2018", [new_entity("HELIX"), v("e")]),
    "new_tolerance": ("R2018", [new_entity("TOLERANCE"), v("e")]),
    "new_light": ("R2018", [new_entity("LIGHT"), v("e")]),
    "new_helix_attribs": ("R2018", [new_entity("HELIX", attribs={"layer": "H", "radius": 2.5}), v("e")]),
    "new_light_r2000": ("R2000", [new_entity("LIGHT"), new_entity("TOLERANCE", "t"), v("e"), v("t")]),
    "open_spline": ("R2018", [spline("open", PTS), v("s")]),
    "open_spline_deg": ("R2018", [spline("open", PTS, degree=2), v("s"), spline("open", PTS, "s2", degree=5)]),
    "open_spline_knots": (
        "R2018",
        [spline("open", PTS, knots=[0, 0, 0, 0, 1, 1, 1, 1]), v("s")],
    ),
    "open_spline_r12": ("R12", [spline("open", PTS)]),
    "rational_spline": ("R2018", [spline("rational", PTS, weights=[1, 2, 2, 1]), v("s")]),
    "rational_spline_mismatch": ("R2018", [spline("rational", PTS, weights=[1, 2]), v("s")]),
    "helix_default": ("R2018", [helix(), v("h")]),
    "helix_cw": ("R2018", [helix(ccw=False, pitch=-1.5, turns=2.5), v("h")]),
    "helix_attribs": ("R2018", [helix(attribs={"layer": "HX"}), v("h")]),
    "helix_r12": ("R12", [helix()]),
    "leader_defaults": ("R2018", [leader(TRI), v("l")]),
    "leader_r12": ("R12", [leader(TRI)]),
    "leader_virtual": ("R2018", [leader(TRI), lvirt()]),
    "leader_virtual_arrow_none": (
        "R2018",
        [leader(TRI, override={"dimldrblk": ""}), v("l"), lvirt()],
    ),
    "leader_virtual_user_block": (
        "R2018",
        [{"op": "new_block", "name": "MYARROW"}, leader(TRI, override={"dimldrblk": "MYARROW"}), v("l"), lvirt()],
    ),
    **{
        f"leader_arrow_{name.lower()}": ("R2018", [leader(TRI, override={"dimldrblk": name}), v("l"), lvirt()])
        for name in ("OPEN", "CLOSED", "closed_filled", "ARCHTICK", "DATUMBLANK", "INTEGRAL", "BOXBLANK", "ORIGIN2", "DOTBLANK", "EZ_ARROW", "OPEN30", "NONE")
    },
    "leader_arrow_r2000": ("R2000", [leader(TRI, override={"dimldrblk": "OPEN"}), lvirt()]),
    "leader_arrow_bad_name": ("R2018", [leader(TRI, override={"dimldrblk": "NOT_AN_ARROW"})]),
    "leader_user_block_content": (
        "R2018",
        [
            {"op": "new_block", "name": "MYARROW", "content": True},
            leader(TRI, override={"dimldrblk": "MYARROW"}),
            v("l"),
            lvirt(),
        ],
    ),
    "leader_user_block_poly": (
        "R2018",
        [
            {"op": "new_block", "name": "MYARROW", "content": "poly"},
            leader([[0, 0], [1, 2], [2, 1]], override={"dimldrblk": "MYARROW"}, attribs={"color": 0, "block_color": 5}),
            lvirt(),
        ],
    ),
    "leader_virtual_missing_block": ("R2018", [leader(TRI, override={"dimldrblk": "NOPE"})]),
    "leader_virtual_one_vertex": ("R2018", [leader([[0, 0]]), lvirt()]),
    "leader_virtual_two": ("R2018", [leader([[0, 0], [3, 4]]), lvirt()]),
    "leader_no_arrow": ("R2018", [leader(TRI, attribs={"has_arrowhead": 0}), lvirt()]),
    "leader_spline": ("R2018", [leader([[0, 0], [1, 1], [2, 0]], attribs={"path_type": 1}), lvirt()]),
    "leader_spline_two": ("R2018", [leader([[0, 0], [1, 1]], attribs={"path_type": 1}), lvirt()]),
    "leader_hook": (
        "R2018",
        [
            leader(TRI[:2] + [[2, 0]], attribs={"annotation_type": 0, "has_hookline": 1, "text_width": 4}),
            lvirt(),
            leader(TRI[:2] + [[2, 0]], "l2", attribs={"annotation_type": 0, "has_hookline": 1, "text_width": 4, "hookline_direction": 1}),
            lvirt("l2"),
        ],
    ),
    "leader_attribs": (
        "R2018",
        [leader(TRI, attribs={"layer": "LD", "color": 3, "linetype": "DASHED", "lineweight": 50}), lvirt()],
    ),
    "leader_byblock": (
        "R2018",
        [leader(TRI, attribs={"color": 0, "block_color": 5}), lvirt()],
    ),
    "leader_dimstyle_missing": ("R2018", [leader(TRI, dimstyle="NOPE"), v("l")]),
    # -- ATTDEF / ATTRIB embedded MTEXT ------------------------------------------
    "attdef_set_mtext": ("R2018", [attdef(), set_mtext(insert=[1, 2, 3]), v("a")]),
    "attdef_set_mtext_attrs": (
        "R2018",
        [
            attdef(),
            set_mtext(insert=[1, 2], char_height=4, attachment_point=5, style="OpenSans", layer="ML", color=3, width=20,
                      line_spacing_factor=1.5, rotation=30),
            v("a"),
            ref_op("virtual_mtext"),
            ref_op("plain_mtext"),
        ],
    ),
    "attdef_set_mtext_no_graphic": (
        "R2018",
        [attdef(), set_mtext(graphic=False, layer="ML", color=3, insert=[1, 1]), v("a")],
    ),
    "attdef_set_mtext_extrusion": (
        "R2018",
        [attdef(), set_mtext(insert=[1, 2, 3], extrusion=[0, 1, 0], text_direction=[1, 0, 0]), v("a")],
    ),
    "attdef_set_mtext_direction": (
        "R2018",
        [attdef(), set_mtext(insert=[1, 2, 3], text_direction=[0, 1, 0]), v("a")],
    ),
    **{
        f"attdef_attach_{ap}": ("R2018", [attdef(), set_mtext(attachment_point=ap), v("a")])
        for ap in range(1, 10)
    },
    "attdef_set_mtext_twice": (
        "R2018",
        [attdef(), set_mtext(insert=[1, 2], char_height=5), set_mtext(text="x", insert=[3, 4]), v("a")],
    ),
    "attdef_empty_text": ("R2018", [attdef(), set_mtext(text="", insert=[1, 2]), v("a")]),
    "attdef_discard": ("R2018", [attdef(), set_mtext(), ref_op("discard_mtext"), v("a"), ref_op("virtual_mtext"), ref_op("plain_mtext")]),
    "attdef_virtual_no_mtext": ("R2018", [attdef(), ref_op("virtual_mtext"), ref_op("plain_mtext")]),
    "attdef_plain": (
        "R2018",
        [attdef(), set_mtext(text="{\\C1;red} \\Lunder\\l\\Pline2"), ref_op("plain_mtext"), v("a")],
    ),
    "attrib_set_mtext": ("R2018", [{"op": "insert_ref", "as": "i"}, attrib(), set_mtext(insert=[5, 6], char_height=3), v("a"), ref_op("virtual_mtext")]),
    "attdef_transform": (
        "R2018",
        [
            attdef(),
            set_mtext(insert=[1, 2, 0], char_height=2),
            ref_op("transform", m=[["translate", 3, 4, 5]]),
            v("a"),
            ref_op("transform", m=[["scale", 2, 2, 2]]),
            v("a"),
            ref_op("transform", m=[["z_rotate", 90]]),
            v("a"),
        ],
    ),
    "attdef_transform_plain": (
        "R2018",
        [attdef(), ref_op("transform", m=[["translate", 3, 4, 5]]), v("a")],
    ),
    # -- WIPEOUT -----------------------------------------------------------------
    "wipeout_boundary": (
        "R2000",
        [
            wipeout(SQUARE),
            {"op": "set_boundary", "ref": "w", "vertices": [[0, 0], [1, 1]]},
            v("w"),
            {"op": "reset_boundary", "ref": "w"},
            v("w"),
            {"op": "set_boundary", "ref": "w", "vertices": [[0, 0], [1, 0], [1, 1]]},
            v("w"),
        ],
    ),
    "wipeout_vars": (
        "R2000",
        [{"op": "wipeout_vars", "frame": 1}, {"op": "wipeout_vars", "frame": 0}, wipeout(SQUARE), v("w")],
    ),
}


def layout_of(doc, name):
    if name == "msp":
        return doc.modelspace()
    if name == "psp":
        return doc.layout()
    return doc.blocks.get(name)


def plain(value):
    if isinstance(value, Vec3):
        return [float(c) for c in value]
    if isinstance(value, (list, tuple)):
        return [plain(c) for c in value]
    return value


def virt_view(e) -> dict:
    out = {"type": e.dxftype(), "attribs": sorted([k, plain(val)] for k, val in e.dxf.all_existing_dxf_attribs().items() if k not in ("handle", "owner"))}
    if e.dxftype() == "LWPOLYLINE":
        out["lwpoints"] = [[float(x) for x in p] for p in e.get_points("xyseb")]
    if e.dxftype() == "SPLINE":
        out["spline"] = {
            "control": [[float(x) for x in p] for p in e.control_points],
            "knots": [float(x) for x in e.knots],
            "weights": [float(x) for x in e.weights],
        }
    return out


def matrix_of(ops):
    ms = []
    for name, *args in ops:
        if name == "translate":
            ms.append(Matrix44.translate(*args))
        elif name == "scale":
            ms.append(Matrix44.scale(*args))
        elif name == "z_rotate":
            ms.append(Matrix44.z_rotate(args[0] * 3.141592653589793 / 180))
        else:
            raise AssertionError(name)
    return Matrix44.chain(*ms)


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []

    def ent(name):
        return names[name]

    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "new_block":
                blk = doc.blocks.new(s["name"])
                if s.get("content") is True:
                    blk.add_line((-1, 0.5), (0, 0))
                    blk.add_circle((0.25, 0), 0.125)
                elif s.get("content") == "poly":
                    blk.add_lwpolyline([(-1, 0.5, 0, 0, 0), (0, 0, 0, 0, 0.5), (-1, -0.5, 0, 0, 0)], format="xyseb")
            elif op == "add_mesh":
                names[s["as"]] = layout_of(doc, s["layout"]).add_mesh(s.get("attribs"))
            elif op == "new_entity":
                names[s["as"]] = layout_of(doc, s["layout"]).new_entity(s["type"], s.get("attribs") or {})
            elif op == "mesh_edit":
                with ent(s["ref"]).edit_data() as data:
                    for a in s["actions"]:
                        if a[0] == "add_face":
                            data.add_face([tuple(p) for p in a[1]])
                        elif a[0] == "add_edge_crease":
                            data.add_edge_crease(a[1], a[2], a[3])
                        elif a[0] == "optimize":
                            data.optimize()
                        else:
                            raise AssertionError(a[0])
            elif op == "spline":
                msp = doc.modelspace()
                pts = [tuple(p) for p in s["points"]]
                kw = {"degree": s["degree"]} if "degree" in s else {}
                if "knots" in s:
                    kw["knots"] = s["knots"]
                if s["kind"] == "open":
                    e = msp.add_open_spline(pts, **kw)
                else:
                    e = msp.add_rational_spline(pts, s["weights"], **kw)
                names[s["as"]] = e
            elif op == "helix":
                names[s["as"]] = doc.modelspace().add_helix(
                    s["radius"], s["pitch"], s["turns"], s["ccw"], s.get("attribs")
                )
            elif op == "leader":
                kw = {}
                if "override" in s:
                    kw["override"] = s["override"]
                if "dimstyle" in s:
                    kw["dimstyle"] = s["dimstyle"]
                names[s["as"]] = doc.modelspace().add_leader(
                    [tuple(p) for p in s["vertices"]], dxfattribs=s.get("attribs"), **kw
                )
            elif op == "leader_virtual":
                value = [virt_view(e) for e in ent(s["ref"]).virtual_entities()]
            elif op == "attdef":
                names[s["as"]] = doc.modelspace().add_attdef(s["tag"])
            elif op == "insert_ref":
                names[s["as"]] = doc.modelspace().add_blockref("X", (0, 0))
            elif op == "attrib":
                names[s["as"]] = names["i"].add_attrib(s["tag"], s["text"])
            elif op == "set_mtext":
                attribs = {k: (tuple(x) if isinstance(x, list) else x) for k, x in s["attribs"].items()}
                m = MText.new(dxfattribs=attribs)
                m.text = s["text"]
                ent(s["ref"]).set_mtext(m, graphic_properties=s["graphic"])
            elif op == "discard_mtext":
                ent(s["ref"]).discard_mtext()
            elif op == "virtual_mtext":
                value = entity_view(ent(s["ref"]).virtual_mtext_entity())
            elif op == "plain_mtext":
                value = ent(s["ref"]).plain_mtext()
            elif op == "transform":
                ent(s["ref"]).transform(matrix_of(s["m"]))
            elif op == "wipeout":
                names[s["as"]] = layout_of(doc, s["layout"]).add_wipeout(s["vertices"], s.get("attribs"))
            elif op == "wipeout_vars":
                doc.set_wipeout_variables(frame=s["frame"])
            elif op == "set_boundary":
                ent(s["ref"]).set_boundary_path(s["vertices"])
            elif op == "reset_boundary":
                ent(s["ref"]).reset_boundary_path()
            elif op == "view":
                value = entity_view(ent(s["ref"]))
            else:
                raise AssertionError(op)
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": k, "version": version, "steps": steps} for k, (version, steps) in CASES.items()]


def test_gfx_misc_doc2(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="gfx_misc_doc2_runner")
