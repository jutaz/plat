# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document level IMAGE / WIPEOUT / UNDERLAY behaviour (upstream
test_230a_image_as_virtual_entity.py, test_230b_image_in_layout_context.py and the
document level parts of test_245_wipeout.py, test_231_underlay.py,
test_231_underlay_2.py).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on the
Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`; views of
entities and of the whole OBJECTS section compare handles, owners, reactors,
attributes and boundary paths bit for bit.

Not ported:
- `add_wipeout([])`: the empty bounding box has infinite extents, which a JSON
  attribute value cannot hold (Rust raises `Unsupported`, never matching the oracle).
- The virtual-entity parts of test_230a/test_245 (`Image.new`/`Wipeout.new` without a
  document, attribute defaults, DXF export tags): entity-level, covered by the entity
  parity tests.
- The post_load fixers are replayed through `image_post_load`/`image_run_fixer`; a
  loaded document is not needed.
"""

from __future__ import annotations

import json
from pathlib import Path

import ezdxf
from ezdxf.entities import Dictionary

from ._bridge import REPO_ROOT, assert_parity
from .test_blocks_section_parity import entity_view
from .test_tables_section_parity import view

DEFS_JSON = REPO_ROOT / "rust" / "crates" / "dxf-doc" / "data" / "image_doc_defs.json"
OBJECT_DEFS = REPO_ROOT / "rust" / "crates" / "dxf-doc" / "data" / "object_defs.json"


# -- step builders -------------------------------------------------------------


def raster(**kw):
    return {"op": "raster", **kw}


def image_def(as_="d", filename="mycat.jpg", size=(640, 360), name=None):
    s = {"op": "image_def", "filename": filename, "size": list(size), "as": as_}
    if name is not None:
        s["name"] = name
    return s


def image(as_="i", d="d", layout="msp", **kw):
    return {"op": "image", "layout": layout, "def": d, "as": as_, **kw}


def wipeout(vertices, as_="w", layout="msp", **kw):
    return {"op": "wipeout", "layout": layout, "vertices": vertices, "as": as_, **kw}


def underlay_def(as_="u", filename="x.pdf", **kw):
    return {"op": "underlay_def", "filename": filename, "as": as_, **kw}


def underlay(as_="p", d="u", layout="msp", **kw):
    return {"op": "underlay", "layout": layout, "def": d, "as": as_, **kw}


def v(ref):
    return {"op": "view", "ref": ref}


def name_ref(ref, attr, as_):
    return {"op": "name_ref", "ref": ref, "attr": attr, "as": as_}


def reactor_of(ref="i", as_="r"):
    return name_ref(ref, "image_def_reactor_handle", as_)


def def_of(ref="i", as_="d2"):
    return name_ref(ref, "image_def_handle", as_)


def ref_op(op, ref, **kw):
    return {"op": op, "ref": ref, **kw}


OBJECTS = {"op": "view_objects"}
BLOCK = {"op": "new_block", "name": "TEST"}
SQUARE = [[0, 0], [10, 0], [10, 10], [0, 10]]
TRIANGLE = [[0, 0], [640, 180], [320, 360]]


def ids(*steps):
    return list(steps)


CASES = {
    # -- RASTERVARIABLES -------------------------------------------------------
    "raster_new": ("R2000", [raster(), OBJECTS]),
    "raster_update": (
        "R2000",
        [raster(frame=0, quality=1, units="m"), OBJECTS, raster(frame=1, quality=0, units="km"), OBJECTS],
    ),
    "raster_fixer": ("R2000", [raster(frame=2, quality=5, units="cm"), OBJECTS, raster(frame=7, quality=-1), OBJECTS]),
    **{
        f"raster_units_{u}": ("R2000", [raster(units=u), OBJECTS])
        for u in ("none", "mm", "cm", "m", "km", "in", "ft", "yd", "mi", "parsec")
    },
    # -- IMAGEDEF ----------------------------------------------------------------
    "imagedef_new": ("R2000", [image_def(), v("d"), OBJECTS]),
    "imagedef_named": ("R2000", [image_def(name="cat"), image_def("d2", "dog.png", (10, 20)), v("d2"), OBJECTS]),
    "imagedef_same_name": ("R2000", [image_def(), image_def("d2", "mycat.jpg", (1, 2)), OBJECTS]),
    "imagedef_empty_name": ("R2000", [image_def(name=""), OBJECTS]),
    "imagedef_after_raster": ("R2000", [raster(frame=1, quality=0, units="km"), image_def(), OBJECTS]),
    "imagedef_r2018": ("R2018", [image_def(), v("d"), OBJECTS]),
    # -- IMAGE -------------------------------------------------------------------
    "image_basic": (
        "R2000",
        [
            image_def(),
            image(insert=[0, 0], size=[3.2, 1.8]),
            v("i"),
            reactor_of(),
            v("r"),
            v("d"),
            OBJECTS,
            {"op": "len_layout", "layout": "msp"},
        ],
    ),
    "image_defaults": ("R2000", [image_def(size=(10, 20)), image(), v("i"), v("d")]),
    **{
        f"image_rotation_{int(r * 10)}": (
            "R2000",
            [image_def(size=(7, 3)), image(insert=[1, 2, 3], size=[2.5, 5], rotation=r), v("i")],
        )
        for r in (30, 90, 45.5, 180, -17.25, 360)
    },
    "image_attribs": (
        "R2000",
        [
            image_def(),
            image(
                insert=[1, 1],
                size=[2, 1],
                attribs={"layer": "IMG", "flags": 7, "brightness": 80, "contrast": 20, "fade": 10, "color": 3,
                         "image_size": [10, 10], "insert": [9, 9, 9]},
            ),
            v("i"),
        ],
    ),
    "image_psp": ("R2000", [image_def(), image(layout="psp", size=[1, 1]), v("i"), {"op": "len_layout", "layout": "psp"}]),
    "image_block": ("R2000", [BLOCK, image_def(), image(layout="TEST", size=[1, 1]), v("i"), OBJECTS]),
    "image_two_same_def": (
        "R2000",
        [image_def(), image("i1", size=[1, 1]), image("i2", size=[2, 2]), v("d"), OBJECTS],
    ),
    "image_r12": (
        "R12",
        [image_def(), image(size=[1, 1]), {"op": "len_layout", "layout": "msp"}],
    ),
    "image_r2000_boundary": ("R2013", [image_def(), image(size=[1, 1]), v("i")]),
    "image_zero_size": (
        "R2000",
        [
            image_def("d0", "a.png", (0, 10)),
            image(d="d0", size=[1, 1]),
            image_def("d1", "b.png", (10, 0)),
            image(d="d1", size=[1, 1]),
            {"op": "len_layout", "layout": "msp"},
            OBJECTS,
        ],
    ),
    # -- boundary path -----------------------------------------------------------
    "boundary_set": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            ref_op("set_boundary", "i", vertices=[[0, 0], [640, 360]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=TRIANGLE),
            v("i"),
            ref_op("set_boundary", "i", vertices=TRIANGLE + [[0, 0]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=TRIANGLE + [[1e-13, -1e-13]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=TRIANGLE + [[1e-9, 0]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=[[5, 5]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=[[1, 2, 3], [4, 5, 6], [7, 8, 9]]),
            v("i"),
            ref_op("set_boundary", "i", vertices=[]),
            v("i"),
        ],
    ),
    "boundary_reset": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            ref_op("set_boundary", "i", vertices=TRIANGLE),
            ref_op("reset_boundary", "i"),
            v("i"),
        ],
    ),
    # -- life cycle (test_230b) --------------------------------------------------
    "delete_purge": (
        "R2000",
        [
            image_def(),
            image(insert=[0, 0], size=[3.2, 1.8]),
            reactor_of(),
            def_of(),
            {"op": "delete", "layout": "msp", "ref": "i"},
            ref_op("alive", "i"),
            ref_op("alive", "r"),
            ref_op("in_db", "r"),
            ref_op("in_objects", "r"),
            v("d"),
            {"op": "len_objects"},
            {"op": "purge"},
            ref_op("in_db", "r"),
            ref_op("in_db", "i"),
            ref_op("in_objects", "r"),
            {"op": "purge_objects"},
            ref_op("in_objects", "r"),
            {"op": "len_objects"},
            {"op": "len_layout", "layout": "msp"},
            OBJECTS,
        ],
    ),
    "copy_image": (
        "R2000",
        [
            image_def(),
            image(insert=[0, 0], size=[3.2, 1.8]),
            ref_op("set_boundary", "i", vertices=[[0, 0], [1, 1], [2, 2], [3, 3]]),
            reactor_of(),
            {"op": "copy", "ref": "i", "layout": "msp", "as": "c"},
            reactor_of("c", "rc"),
            ref_op("in_db", "r"),
            ref_op("in_db", "rc"),
            v("c"),
            v("i"),
            v("d"),
            OBJECTS,
            {"op": "len_layout", "layout": "msp"},
        ],
    ),
    "copy_to_block": (
        "R2000",
        [
            BLOCK,
            image_def(),
            image(size=[1, 1]),
            {"op": "copy", "ref": "i", "layout": "TEST", "as": "c"},
            v("c"),
            v("d"),
            {"op": "len_layout", "layout": "TEST"},
        ],
    ),
    "move_layout": (
        "R2000",
        [
            BLOCK,
            image_def(),
            image(size=[1, 1]),
            reactor_of(),
            {"op": "move", "ref": "i", "source": "msp", "target": "TEST"},
            v("i"),
            v("r"),
            v("d"),
            {"op": "len_layout", "layout": "msp"},
            {"op": "len_layout", "layout": "TEST"},
            {"op": "move", "ref": "i", "source": "msp", "target": "TEST"},
        ],
    ),
    "duplicate_unlink": (
        "R2000",
        [
            BLOCK,
            image_def(),
            image(size=[1, 1]),
            {"op": "duplicate", "ref": "i", "as": "c"},
            v("c"),
            reactor_of("c", "rc"),
            v("rc"),
            {"op": "add_entity", "layout": "TEST", "ref": "c"},
            {"op": "unlink", "layout": "TEST", "ref": "c"},
            v("c"),
            {"op": "add_entity", "layout": "TEST", "ref": "c"},
            v("c"),
            v("d"),
            {"op": "unlink", "layout": "msp", "ref": "c"},
            OBJECTS,
        ],
    ),
    "unlink_delete": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            reactor_of(),
            {"op": "unlink", "layout": "msp", "ref": "i"},
            ref_op("alive", "i"),
            ref_op("alive", "r"),
            v("d"),
        ],
    ),
    # -- post_load_hook (test_230b) ---------------------------------------------
    "postload_ok": ("R2000", [image_def(), image(size=[1, 1]), ref_op("post_load", "i"), OBJECTS]),
    "postload_fix": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            reactor_of(),
            ref_op("set_attr", "i", key="image_def_reactor_handle", value=None),
            ref_op("post_load", "i", fix="none"),
            v("i"),
            ref_op("post_load", "i", fix="run"),
            reactor_of("i", "r2"),
            v("i"),
            v("r2"),
            v("d"),
            OBJECTS,
        ],
    ),
    "postload_sabotage": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            ref_op("set_attr", "i", key="image_def_reactor_handle", value=None),
            ref_op("post_load", "i", fix="sabotage"),
            ref_op("alive", "i"),
            v("d"),
            {"op": "len_layout", "layout": "msp"},
            OBJECTS,
        ],
    ),
    "postload_no_def": (
        "R2000",
        [
            image_def(),
            image(size=[1, 1]),
            reactor_of(),
            ref_op("set_attr", "i", key="image_def_handle", value=None),
            ref_op("post_load", "i"),
            ref_op("alive", "i"),
            ref_op("alive", "r"),
            v("d"),
            OBJECTS,
        ],
    ),
    # -- WIPEOUT -----------------------------------------------------------------
    "wipeout_basic": ("R2000", [wipeout(SQUARE), v("w"), OBJECTS, {"op": "len_layout", "layout": "msp"}]),
    "wipeout_two": ("R2000", [wipeout(SQUARE), wipeout(TRIANGLE, "w2"), v("w2"), OBJECTS]),
    "wipeout_negative": ("R2000", [wipeout([[-5, -3], [4, -3], [4, 8.5], [-5, 8.5]]), v("w")]),
    "wipeout_rect": ("R2000", [wipeout([[1, 2], [4, 7]]), v("w")]),
    "wipeout_closed": ("R2000", [wipeout(SQUARE + [[0, 0]]), v("w")]),
    "wipeout_vertices_3d": ("R2000", [wipeout([[0, 0, 5], [3, 1, 7], [1, 9, 2]]), v("w")]),
    "wipeout_attribs": (
        "R2000",
        [wipeout(SQUARE, attribs={"layer": "WIPE", "color": 3, "flags": 1, "brightness": 10}), v("w")],
    ),
    "wipeout_psp": ("R2000", [wipeout(SQUARE, layout="psp"), v("w"), OBJECTS]),
    "wipeout_degenerate": (
        "R2000",
        [
            wipeout([[0, 0], [0, 0]]),
            {"op": "len_layout", "layout": "msp"},
            OBJECTS,
            wipeout([[1, 1], [1, 5]], "w2"),
            wipeout([[1, 1], [5, 1]], "w3"),
            {"op": "len_layout", "layout": "msp"},
            OBJECTS,
        ],
    ),
    "wipeout_vars": (
        "R2000",
        [
            {"op": "wipeout_vars", "frame": 0},
            OBJECTS,
            {"op": "wipeout_vars", "frame": 1},
            OBJECTS,
            {"op": "wipeout_vars", "frame": 5},
            OBJECTS,
            wipeout(SQUARE),
            OBJECTS,
        ],
    ),
    "wipeout_vars_then_wipeout": (
        "R2000",
        [{"op": "wipeout_vars", "frame": 1}, wipeout(SQUARE), OBJECTS],
    ),
    "wipeout_boundary": (
        "R2000",
        [
            wipeout(SQUARE),
            ref_op("set_boundary", "w", vertices=[[0, 0], [1, 1]]),
            v("w"),
            ref_op("reset_boundary", "w"),
            v("w"),
        ],
    ),
    "wipeout_copy_delete": (
        "R2000",
        [
            wipeout(SQUARE),
            {"op": "copy", "ref": "w", "layout": "msp", "as": "c"},
            v("c"),
            {"op": "delete", "layout": "msp", "ref": "w"},
            ref_op("alive", "w"),
            {"op": "purge"},
            ref_op("in_db", "w"),
            OBJECTS,
        ],
    ),
    "wipeout_r12": ("R12", [wipeout(SQUARE), {"op": "len_layout", "layout": "msp"}]),
    # -- UNDERLAYDEF -------------------------------------------------------------
    "underlay_def_ext": (
        "R2000",
        [
            underlay_def("a", "x.pdf"),
            underlay_def("b", "y.dwf"),
            underlay_def("c", "z.dgn"),
            underlay_def("d", "w.PDF"),
            v("a"),
            v("b"),
            v("c"),
            OBJECTS,
        ],
    ),
    "underlay_def_fmt": (
        "R2000",
        [
            underlay_def("a", "x.dat", fmt="pdf"),
            underlay_def("b", "x.pdf", fmt="DWF"),
            underlay_def("c", "x.dat", fmt="xyz"),
            underlay_def("d", "ab"),
            underlay_def("e", "x.dat"),
            OBJECTS,
        ],
    ),
    "underlay_def_names": (
        "R2000",
        [underlay_def("a", "x.pdf", name="3"), underlay_def("b", "x.dgn", name="n"), underlay_def("c", "x.dwf", name=""), OBJECTS],
    ),
    "underlay_def_keys": (
        "R2000",
        [underlay_def(f"u{i}", f"f{i}.{ext}") for i, ext in enumerate(("pdf", "pdf", "dwf", "dgn", "pdf"))] + [OBJECTS],
    ),
    # -- UNDERLAY ----------------------------------------------------------------
    "underlay_basic": (
        "R2000",
        [
            underlay_def(),
            underlay(insert=[1, 2, 3], scale=2, rotation=15),
            v("p"),
            v("u"),
            OBJECTS,
        ],
    ),
    "underlay_defaults": ("R2000", [underlay_def(), underlay(), v("p"), v("u")]),
    "underlay_scale_tuple": (
        "R2000",
        [underlay_def(), underlay(scale=[1, 2.5, 3]), v("p"), underlay("p0", scale=0), v("p0"), underlay("p1", scale=[1, 2])],
    ),
    "underlay_dwf_dgn": (
        "R2000",
        [
            underlay_def("a", "x.dwf"),
            underlay_def("b", "x.dgn"),
            underlay("pa", "a", rotation=90),
            underlay("pb", "b", layout="psp"),
            v("pa"),
            v("pb"),
            v("a"),
            v("b"),
            OBJECTS,
        ],
    ),
    "underlay_attribs": (
        "R2000",
        [underlay_def(), underlay(attribs={"layer": "UL", "flags": 3, "contrast": 50, "fade": 10, "rotation": 99, "scale_x": 5}), v("p")],
    ),
    "underlay_boundary": (
        "R2000",
        [
            underlay_def(),
            underlay(),
            ref_op("set_boundary", "p", vertices=[[0, 0], [1, 0], [1, 1]]),
            v("p"),
            ref_op("set_boundary", "p", vertices=[[3, 4]]),
            v("p"),
            ref_op("reset_boundary", "p"),
            v("p"),
            ref_op("set_boundary", "p", vertices=[[1, 1], [2, 2]]),
            ref_op("set_boundary", "p", vertices=[]),
            v("p"),
        ],
    ),
    "underlay_delete": (
        "R2000",
        [
            underlay_def(),
            underlay("p1"),
            underlay("p2"),
            v("u"),
            {"op": "delete", "layout": "msp", "ref": "p1"},
            v("u"),
            ref_op("alive", "p1"),
            {"op": "purge"},
            ref_op("in_db", "p1"),
            OBJECTS,
        ],
    ),
    "underlay_copy": (
        "R2000",
        [
            BLOCK,
            underlay_def(),
            underlay(),
            {"op": "copy", "ref": "p", "layout": "TEST", "as": "c"},
            v("c"),
            {"op": "duplicate", "ref": "p", "as": "d1"},
            v("u"),
            {"op": "add_entity", "layout": "TEST", "ref": "d1"},
            {"op": "move", "ref": "d1", "source": "TEST", "target": "msp"},
            v("d1"),
            v("u"),
        ],
    ),
    "underlay_r12": (
        "R12",
        [underlay_def(), underlay(), {"op": "len_layout", "layout": "msp"}],
    ),
    "underlay_postload_def": (
        "R2000",
        [underlay_def(), underlay(), name_ref("p", "underlay_def_handle", "u2"), v("u2")],
    ),
}


# -- oracle ------------------------------------------------------------------------


def layout_of(doc, name):
    if name == "msp":
        return doc.modelspace()
    if name == "psp":
        return doc.layout()
    return doc.blocks.get(name)


def obj_view(e) -> dict:
    out = view(e)
    if isinstance(e, Dictionary):
        out["dict"] = [[k, h if isinstance(h, str) else h.dxf.handle] for k, h in e._data.items()]
        out["value_code"] = e._value_code
    if e.dxftype() == "DICTIONARYVAR" and " @ 20" in e.dxf.value:
        # EZDXF_META stamp: version and time differ per run (the runner masks it, too)
        out["attribs"] = [["value", ["str", "<stamp>"]]]
    return out


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []

    def ent(name):
        return names[name][0]

    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "new_block":
                doc.blocks.new(s["name"])
            elif op == "raster":
                doc.set_raster_variables(
                    frame=s.get("frame", 0), quality=s.get("quality", 1), units=s.get("units", "m")
                )
            elif op == "image_def":
                e = doc.add_image_def(s["filename"], tuple(s["size"]), s.get("name"))
                names[s["as"]] = (e, e.dxf.handle)
            elif op == "image":
                layout = layout_of(doc, s["layout"])
                e = layout.add_image(
                    ent(s["def"]), s.get("insert", [0, 0]), s.get("size", [1, 1]), s.get("rotation", 0), s.get("attribs")
                )
                names[s["as"]] = (e, e.dxf.handle)
            elif op == "wipeout":
                e = layout_of(doc, s["layout"]).add_wipeout(s["vertices"], s.get("attribs"))
                names[s["as"]] = (e, e.dxf.handle)
            elif op == "wipeout_vars":
                doc.set_wipeout_variables(frame=s["frame"])
            elif op == "underlay_def":
                kw = {k: s[k] for k in ("fmt", "name") if k in s}
                e = doc.add_underlay_def(s["filename"], **kw)
                names[s["as"]] = (e, e.dxf.handle)
            elif op == "underlay":
                e = layout_of(doc, s["layout"]).add_underlay(
                    ent(s["def"]), s.get("insert", (0, 0, 0)), s.get("scale", (1, 1, 1)), s.get("rotation", 0.0), s.get("attribs")
                )
                names[s["as"]] = (e, e.dxf.handle)
            elif op == "set_boundary":
                ent(s["ref"]).set_boundary_path(s["vertices"])
            elif op == "reset_boundary":
                ent(s["ref"]).reset_boundary_path()
            elif op == "name_ref":
                handle = ent(s["ref"]).dxf.get(s["attr"], None)
                e = doc.entitydb.get(handle) if handle is not None else None
                if e is None:
                    raise KeyError(s["attr"])
                names[s["as"]] = (e, handle)
            elif op == "set_attr":
                ent(s["ref"]).dxf.set(s["key"], s["value"])
            elif op == "post_load":
                image_ = ent(s["ref"])
                command = image_.post_load_hook(doc)
                fix = s.get("fix", "none")
                if command is not None and fix == "run":
                    command()
                elif command is not None and fix == "sabotage":
                    image_.doc = None
                    command()
                value = command is not None
            elif op == "delete":
                layout_of(doc, s["layout"]).delete_entity(ent(s["ref"]))
            elif op == "purge":
                doc.entitydb.purge()
            elif op == "purge_objects":
                doc.objects.purge()
            elif op == "copy":
                c = ent(s["ref"]).copy()
                layout_of(doc, s["layout"]).add_entity(c)
                names[s["as"]] = (c, c.dxf.handle)
            elif op == "duplicate":
                c = doc.entitydb.duplicate_entity(ent(s["ref"]))
                names[s["as"]] = (c, c.dxf.handle)
            elif op == "add_entity":
                layout_of(doc, s["layout"]).add_entity(ent(s["ref"]))
            elif op == "unlink":
                layout_of(doc, s["layout"]).unlink_entity(ent(s["ref"]))
            elif op == "move":
                layout_of(doc, s["source"]).move_to_layout(ent(s["ref"]), layout_of(doc, s["target"]))
            elif op == "view":
                value = entity_view(ent(s["ref"]))
            elif op == "view_objects":
                value = [obj_view(e) for e in doc.objects]
            elif op == "alive":
                value = ent(s["ref"]).is_alive
            elif op == "in_db":
                value = names[s["ref"]][1] in doc.entitydb
            elif op == "in_objects":
                value = ent(s["ref"]) in doc.objects
            elif op == "len_objects":
                value = len(doc.objects)
            elif op == "len_layout":
                value = len(layout_of(doc, s["layout"]))
            else:
                raise AssertionError(op)
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": k, "version": version, "steps": steps} for k, (version, steps) in CASES.items()]


def test_230_245_231_image_doc(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="image_doc_runner")


def test_image_doc_defs_are_current():
    from ezdxf.entities import factory

    from .test_imagedef_parity import imagedef_schema, reactor_schema, underlaydef_schema

    ezdxf.new("R2018")
    base = json.loads(OBJECT_DEFS.read_text())["entries"]["RASTERVARIABLES"]["schema"]
    head = {k: base[k] for k in ("handle", "owner")}
    assert set(factory.ENTITY_CLASSES) >= {"IMAGEDEF", "IMAGEDEF_REACTOR", "PDFDEFINITION"}
    schemas = {"IMAGEDEF": imagedef_schema(), "IMAGEDEF_REACTOR": reactor_schema()}
    for name in ("PDFDEFINITION", "DWFDEFINITION", "DGNDEFINITION"):
        schemas[name] = underlaydef_schema()
    expected = {k: {**head, **s} for k, s in schemas.items()}
    assert DEFS_JSON.read_text() == json.dumps(expected, indent=1) + "\n"
