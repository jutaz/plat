# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document level ACIS entities (upstream test_232a/b/d/e, 232c matrices).

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and
on the Rust `Drawing::new` (`acis_doc_runner`). Every step yields `{ok: value}`
or `{error: Name}`: layout.add_body/region/3dsolid and the surfaces, sat/sab
get/set, `copy()` (SAT sharing, new `uid`, SAB on demand), the temporary
transformation incl. the INSERT replacement of `*U` blocks, `acis.export_dxf` /
`load_dxf` per DXF version and the whole `doc.write()` (R2013+ SAB stored in
the document ACDSDATA section, written text compared after the same
class/group normalisation as `test_drawing_new_write_parity.py`).

Pinned/normalised nondeterminism: the ACIS creation date (`_setup_export_header`
is patched on the oracle side, Rust gets the same date), the DXF metadata
(`write_fixed_meta_data_for_testing`) and `guid()` (random in both languages,
so only its shape and inequality are compared, writes pass an explicit `uid`).

Not portable, oracle evidence: `copy.sat is SAT` (test_232d) is Python object
identity, the shared tuple is compared by value. `Matrix44 is not m`
(test_232d/e) is object identity, independence is checked through the values
after mutating the copy. `isinstance(tt, SupportsTemporaryTransformation)` is a
Python protocol check. The `MockDoc`/`from_text` special export (test_232b) has
no document, it is covered by `test_acis_entities_parity.py`. The product of
two temporary matrices is `np.matmul` in the oracle and a plain sum in Rust:
the cases use integer valued matrices, where both agree bit for bit.
"""

from __future__ import annotations

import importlib.util
import io
from datetime import datetime
from pathlib import Path

import pytest

import ezdxf
from ezdxf.acis import api as acis, const, entities as E
from ezdxf.entities import Body
from ezdxf.math import Matrix44

from ._bridge import assert_parity, run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items

_cp = Path(__file__).resolve().parent.parent / "test_05_tools" / "conftest.py"
_spec = importlib.util.spec_from_file_location("_acis_doc_conftest", _cp)
_conf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_conf)

PRISM = _conf.PRISM.splitlines()
CUBE_SAB = bytes(_conf.CUBE777_SAB_R2013).hex()
DATE = [2022, 4, 23, 14, 32, 4]
UID = "{12345678-1234-1234-1234-123456789ABC}"
SAT = ["INVALID", "DUMMY", "SAT", "DATA"]
SAB = b"INVALID_DUMMY_SAB_DATA".hex()
TEST_DATA = """21200 115 2 26
16 Autodesk AutoCAD 19 ASM 217.0.0.4503 NT 0
1 9.9999999999999995e-007 1e-010
asmheader $-1 -1 @12 217.0.0.4503 #
body $2 -1 $-1 $3 $-1 $-1 #
ref_vt-eye-attrib $-1 -1 $-1 $-1 $1 $4 $5 #
lump $6 -1 $-1 $-1 $7 $1 #
eye_refinement $-1 -1 @5 grid  1 @3 tri 1 @4 surf 0 @3 adj 0 @4 grad 0 @9 postcheck 0 @4 stol 0.020115179941058159 @4 ntol 30 @4 dsil 0 @8 flatness 0 @7 pixarea 0 @4 hmax 0 @6 gridar 0 @5 mgrid 3000 @5 ugrid 0 @5 vgrid 0 @10 end_fields #
vertex_template $-1 -1 3 0 1 8 #""".splitlines()
CHECK = [float(i) for i in range(1, 17)]
IDENTITY = list(map(float, Matrix44()))
SHEAR = [1.0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
TRANSLATE = list(map(float, Matrix44.translate(10, 20, 30)))
TRANSLATE_2 = list(map(float, Matrix44.translate(1, 2, 3)))

ALL_VERSIONS = ["R12", "R2000", "R2004", "R2007", "R2010", "R2013", "R2018"]
SAT_VERSIONS = ["R2000", "R2004", "R2007", "R2010"]
SAB_VERSIONS = ["R2013", "R2018"]


def add(op, as_, **attribs):
    s = {"op": op, "layout": "msp", "as": as_}
    if attribs:
        s["dxfattribs"] = attribs
    return s


def get(ref, key):
    return {"op": "get_dxf", "ref": ref, "key": key}


def op(_op, /, **kw):
    return {"op": _op, **kw}


def sat_data(version):
    return PRISM if version in SAT_VERSIONS else TEST_DATA


# -- cases ----------------------------------------------------------------------

CASES: list[dict] = []
WRITE_IDS: set[str] = set()


def case(name, version, steps, write=False):
    cid = f"{name}:{version}"
    CASES.append({"id": cid, "version": version, "builder_id": const.EZDXF_BUILDER_ID, "date": DATE, "steps": steps})
    if write:
        WRITE_IDS.add(cid)


# 232a: defaults and SAT access
case("body_defaults", "R2007", [add("add_body", "b"), get("b", "layer")])
case("region_defaults", "R2007", [add("add_region", "r"), get("r", "layer")])
case("solid_defaults", "R2007", [add("add_3dsolid", "s"), get("s", "layer"), get("s", "history_handle")])
for _t, _name in (("add_body", "b"), ("add_region", "r"), ("add_3dsolid", "s")):
    case(
        f"sat_roundtrip_{_t}", "R2007",
        [add(_t, _name), op("set_sat", ref=_name, lines=TEST_DATA), op("tostring", ref=_name), op("get_sat", ref=_name)],
    )
case("custom_attribs", "R2007", [add("add_body", "b", color=7, layer="Test"), get("b", "color"), get("b", "layer")])
case("sab_doc_tostring", "R2013", [add("add_body", "b"), op("set_sab", ref="b", hex=SAB), op("tostring", ref="b"), op("has_binary", ref="b")])
case("sat_doc_has_binary", "R2007", [add("add_body", "b"), op("has_binary", ref="b")])
for _v in ALL_VERSIONS:
    case(
        "add_versions", _v,
        [add(t, t) for t in (
            "add_body", "add_region", "add_3dsolid", "add_surface", "add_extruded_surface",
            "add_lofted_surface", "add_revolved_surface", "add_swept_surface",
        )],
    )
for _v in ("R2013", "R2018"):
    case("uid_flags_defaults", _v, [add("add_body", "b"), get("b", "flags"), op("uid_check", ref="b")])
    case("uid_flags_explicit", _v, [add("add_body", "b", uid=UID, flags=3), get("b", "flags"), get("b", "uid")])
case("no_uid_before_2013", "R2010", [add("add_body", "b"), op("has_dxf", ref="b", key="uid"), op("has_dxf", ref="b", key="flags")])

# 232c: matrices of the surfaces
case(
    "surface_matrices", "R2007",
    [
        add("add_surface", "s"), op("get_sat", ref="s"),
        add("add_extruded_surface", "e"), op("get_sat", ref="e"),
        op("get_matrix", ref="e", name="transformation_matrix_extruded_entity"),
        op("get_matrix", ref="e", name="sweep_entity_transformation_matrix"),
        op("get_matrix", ref="e", name="path_entity_transformation_matrix"),
        op("set_matrix", ref="e", name="transformation_matrix_extruded_entity", m=CHECK),
        op("get_matrix", ref="e", name="transformation_matrix_extruded_entity"),
        add("add_lofted_surface", "l"), op("get_matrix", ref="l", name="transformation_matrix_lofted_entity"),
        add("add_revolved_surface", "r"), op("get_matrix", ref="r", name="transformation_matrix_revolved_entity"),
        add("add_swept_surface", "w"),
        op("get_matrix", ref="w", name="transformation_matrix_sweep_entity"),
        op("get_matrix", ref="w", name="transformation_matrix_path_entity"),
        op("get_matrix", ref="w", name="sweep_entity_transformation_matrix"),
        op("get_matrix", ref="w", name="path_entity_transformation_matrix"),
        op("get_matrix", ref="s", name="transformation_matrix_extruded_entity"),
        op("get_matrix", ref="w", name="no_such_matrix"),
    ],
)

# 232d: copy
for _t, _name in (("add_body", "b"), ("add_region", "r")):
    case(f"copy_{_t}", "R2007", [add(_t, _name), op("set_sat", ref=_name, lines=SAT), op("copy", ref=_name, **{"as": "c"}), op("get_sat", ref="c")])
case(
    "copy_3dsolid", "R2007",
    [
        add("add_3dsolid", "s"), op("set_dxf", ref="s", key="history_handle", value="FEFE"), op("set_sat", ref="s", lines=SAT),
        op("copy", ref="s", **{"as": "c"}), get("c", "history_handle"), op("get_sat", ref="c"),
    ],
)
case(
    "copy_extruded", "R2007",
    [
        add("add_extruded_surface", "e"), op("set_sat", ref="e", lines=SAT),
        op("set_matrix", ref="e", name="transformation_matrix_extruded_entity", m=CHECK),
        op("copy", ref="e", **{"as": "c"}), op("get_sat", ref="c"),
        op("set_matrix", ref="c", name="transformation_matrix_extruded_entity", m=IDENTITY),
        op("get_matrix", ref="c", name="transformation_matrix_extruded_entity"),
        op("get_matrix", ref="e", name="transformation_matrix_extruded_entity"),
        op("get_matrix", ref="c", name="sweep_entity_transformation_matrix"),
    ],
)
case(
    "copy_swept", "R2007",
    [
        add("add_swept_surface", "w"), op("set_sat", ref="w", lines=SAT),
        op("set_dxf", ref="w", key="swept_entity_id", value=1234), op("set_dxf", ref="w", key="path_entity_id", value=5678),
        op("copy", ref="w", **{"as": "c"}), get("c", "swept_entity_id"), get("c", "path_entity_id"), op("get_sat", ref="c"),
        op("get_matrix", ref="c", name="path_entity_transformation_matrix"),
    ],
)
for _v in SAB_VERSIONS:
    case(
        "copy_sab", _v,
        [
            add("add_body", "b"), op("set_sab", ref="b", hex=SAB), op("copy", ref="b", **{"as": "c"}),
            op("get_sab", ref="c"), op("uid_check", ref="c", other="b"), op("copy", ref="c", **{"as": "d"}),
            op("uid_check", ref="d", other="c"), op("uid_check", ref="d", other="b"),
        ],
    )
case(
    "copy_sab_on_demand", "R2013",
    [
        add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB), op("write"), op("copy", ref="b", **{"as": "c"}),
        op("get_sab", ref="c"), op("uid_check", ref="c", other="b"),
    ],
    write=True,
)
case("copy_virtual", "R2013", [op("virtual_body", **{"as": "v"}), op("set_sat", ref="v", lines=SAT), op("copy", ref="v", **{"as": "c"}), op("get_sat", ref="c"), op("get_sab", ref="c")])

# 232e: temporary transformation
case("tt_set_get", "R2007", [add("add_body", "b"), op("tt_get", ref="b"), op("tt_set", ref="b", m=TRANSLATE), op("tt_get", ref="b")])
case(
    "tt_apply", "R2007",
    [
        add("add_body", "b"), op("tt_apply", ref="b"), op("tt_set", ref="b", m=TRANSLATE), op("tt_apply", ref="b"),
        op("last_insert"), op("tt_get", ref="b"), op("msp_len"), op("blocks_u"),
    ],
)
case("tt_apply_twice", "R2007", [add("add_body", "b"), op("tt_set", ref="b", m=TRANSLATE), op("tt_apply", ref="b"), op("tt_apply", ref="b"), op("msp_len")])
case(
    "tt_transform_compose", "R2007",
    [add("add_body", "b"), op("tt_transform", ref="b", m=TRANSLATE), op("tt_transform", ref="b", m=TRANSLATE_2), op("tt_get", ref="b"), op("tt_apply", ref="b"), op("last_insert")],
)
case(
    "tt_copy", "R2007",
    [add("add_body", "b"), op("tt_set", ref="b", m=TRANSLATE), op("copy", ref="b", **{"as": "c"}), op("tt_get", ref="c")],
)
case(
    "tt_copy_independent", "R2007",
    [
        add("add_body", "b"), op("copy", ref="b", **{"as": "c"}),
        op("tt_transform", ref="c", m=TRANSLATE), op("tt_get", ref="b"), op("tt_get", ref="c"),
    ],
)
case(
    "tt_invalid", "R2007",
    [add("add_body", "b"), op("tt_set", ref="b", m=SHEAR), op("tt_apply", ref="b"), op("msp_len"), op("blocks_u"), op("tt_get", ref="b")],
)
case("tt_unbound_copy", "R2007", [add("add_body", "b"), op("copy", ref="b", **{"as": "c"}), op("tt_set", ref="c", m=TRANSLATE), op("tt_apply", ref="c"), op("msp_len")])
case("tt_virtual", "R2007", [op("virtual_body", **{"as": "v"}), op("tt_set", ref="v", m=TRANSLATE), op("tt_apply", ref="v")])
case("tt_two_bodies", "R2007", [add("add_body", "a"), add("add_body", "b"), op("tt_set", ref="a", m=TRANSLATE), op("tt_set", ref="b", m=TRANSLATE_2), op("tt_apply", ref="a"), op("tt_apply", ref="b"), op("blocks_u"), op("msp_len")])

# acis export modes
for _v in ALL_VERSIONS:
    sat_src = {"src": "sat", "data": PRISM}
    case(
        "export_dxf_sat_src", _v,
        [
            op("new_entity", type="BODY", **{"as": "b"}), op("export_dxf", ref="b", **sat_src),
            op("get_sat", ref="b"), op("get_sab", ref="b"), op("load_dxf", ref="b"),
        ],
    )
    case(
        "export_dxf_sab_src", _v,
        [
            op("new_entity", type="BODY", **{"as": "b"}), op("export_dxf", ref="b", src="sab", data=CUBE_SAB),
            op("get_sat", ref="b"), op("get_sab", ref="b"), op("load_dxf", ref="b"),
        ],
    )
for _v in ("R2000", "R2010", "R2013", "R2018"):
    case(
        "export_dxf_entities", _v,
        [
            add("add_body", "b"), op("load_dxf", ref="b"),
            add("add_3dsolid", "s"), op("export_dxf", ref="s", src="sat", data=PRISM), op("load_dxf", ref="s"),
            add("add_region", "r"), op("export_dxf", ref="r", src="sab", data=CUBE_SAB), op("load_dxf", ref="r"),
        ],
    )
case(
    "export_dxf_errors", "R2013",
    [
        {"op": "add_line", "layout": "msp", "a": [0, 0], "b": [1, 0], "as": "l"},
        op("export_dxf", ref="l", src="sat", data=PRISM), op("load_dxf", ref="l"),
        op("virtual_body", **{"as": "v"}), op("export_dxf", ref="v", src="sat", data=PRISM), op("load_dxf", ref="v"),
        op("export_dxf", ref="v", src="sat", data=["not", "an", "acis", "file"]),
    ],
)
case(
    "export_dxf_errors", "R12",
    [op("new_entity", type="BODY", **{"as": "b"}), op("export_dxf", ref="b", src="sat", data=PRISM), op("load_dxf", ref="b")],
)

# doc.write() incl. ACDSDATA at R2013+
for _v in SAT_VERSIONS:
    case(
        "write_sat", _v,
        [
            add("add_body", "b"), op("set_sat", ref="b", lines=TEST_DATA), add("add_region", "r"), op("set_sat", ref="r", lines=SAT),
            add("add_3dsolid", "s", history_handle="ABBA"), op("set_sat", ref="s", lines=TEST_DATA),
            add("add_surface", "x") if _v not in ("R2000", "R2004") else add("add_body", "x"), op("write"),
        ],
        write=True,
    )
    case("write_empty_skipped", _v, [add("add_body", "b"), add("add_3dsolid", "s"), op("write")], write=True)
for _v in SAB_VERSIONS:
    case(
        "write_sab", _v,
        [
            op("acds_data", ref="none"), add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB),
            add("add_3dsolid", "s", uid=UID, history_handle="ABBA"), op("set_sab", ref="s", hex=CUBE_SAB),
            op("write"), op("acds_data", ref="b"), op("acds_data", ref="s"), op("get_sab", ref="b"),
        ],
        write=True,
    )
    case("write_empty_skipped", _v, [add("add_body", "b", uid=UID), add("add_3dsolid", "s", uid=UID), op("write")], write=True)
    case(
        "write_update_twice", _v,
        [
            add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB), op("write"),
            op("set_sab", ref="b", hex=CUBE_SAB), op("write"), op("acds_data", ref="b"),
        ],
        write=True,
    )
    case(
        "delete_removes_acds", _v,
        [
            add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB), op("write"), op("acds_data", ref="b"),
            op("delete", ref="b"), op("acds_data", ref="b"), op("write"),
        ],
        write=True,
    )
    case(
        "write_export_dxf", _v,
        [add("add_body", "b", uid=UID), op("export_dxf", ref="b", src="sat", data=PRISM), op("write"), op("acds_data", ref="b")],
        write=True,
    )
case(
    "write_tt_sat", "R2007",
    [add("add_body", "b"), op("set_sat", ref="b", lines=TEST_DATA), op("tt_set", ref="b", m=TRANSLATE), op("write"), op("tt_get", ref="b"), op("blocks_u")],
    write=True,
)
case(
    "write_tt_sab", "R2013",
    [
        add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB), op("tt_set", ref="b", m=TRANSLATE),
        add("add_region", "r", uid=UID), op("set_sab", ref="r", hex=CUBE_SAB), op("tt_set", ref="r", m=TRANSLATE_2),
        op("write"), op("acds_data", ref="b"), op("acds_data", ref="r"), op("blocks_u"),
    ],
    write=True,
)
case(
    "write_tt_copy", "R2013",
    [
        add("add_body", "b", uid=UID), op("set_sab", ref="b", hex=SAB), op("tt_set", ref="b", m=TRANSLATE),
        op("copy", ref="b", **{"as": "c"}), op("write"), op("tt_get", ref="c"),
    ],
    write=True,
)


# -- oracle ---------------------------------------------------------------------


def js(value):
    if isinstance(value, Matrix44):
        return [float(x) for x in value]
    if isinstance(value, (bytes, bytearray)):
        return bytes(value).hex()
    if hasattr(value, "xyz"):
        return [float(x) for x in value]
    return value


class Oracle:
    def __init__(self, case):
        self.doc = ezdxf.new(case["version"])
        self.msp = self.doc.modelspace()
        self.names: dict[str, object] = {}
        self.handles: dict[str, str] = {}

    def ref(self, step, key="ref"):
        return self.names[step[key]]

    def run(self, step):
        name = step["op"]
        if name.startswith("add_") and name != "add_line":
            e = getattr(self.msp, name)(dxfattribs=step.get("dxfattribs"))
            self.names[step["as"]] = e
            self.handles[step["as"]] = e.dxf.handle
            return None
        if name == "add_line":
            self.names[step["as"]] = self.msp.add_line(step["a"], step["b"])
            return None
        if name == "new_entity":
            self.names[step["as"]] = self.msp.new_entity(step["type"], step.get("dxfattribs", {}))
            return None
        if name == "virtual_body":
            self.names[step["as"]] = Body.new()
            return None
        if name == "get_dxf":
            return js(getattr(self.ref(step).dxf, step["key"]))
        if name == "has_dxf":
            return self.ref(step).dxf.hasattr(step["key"])
        if name == "set_dxf":
            setattr(self.ref(step).dxf, step["key"], step["value"])
            return None
        if name == "set_sat":
            self.ref(step).sat = step["lines"]
            return None
        if name == "get_sat":
            return list(self.ref(step).sat)
        if name == "tostring":
            return self.ref(step).tostring()
        if name == "set_sab":
            self.ref(step).sab = bytes.fromhex(step["hex"])
            return None
        if name == "get_sab":
            return js(self.ref(step).sab)
        if name == "has_binary":
            return bool(self.ref(step).has_binary_data)
        if name == "copy":
            self.names[step["as"]] = self.ref(step).copy()
            return None
        if name == "uid_check":
            e = self.ref(step)
            uid = e.dxf.uid
            other = self.names[step["other"]].dxf.uid if "other" in step else None
            shape = len(uid) == 38 and uid[0] == "{" and uid[-1] == "}"
            return [isinstance(uid, str), shape, None if other is None else uid != other]
        if name == "get_matrix":
            return js(getattr(self.ref(step), step["name"]))
        if name == "set_matrix":
            setattr(self.ref(step), step["name"], Matrix44(step["m"]))
            return None
        if name == "tt_get":
            return js(self.ref(step).temporary_transformation().get_matrix())
        if name == "tt_set":
            self.ref(step).temporary_transformation().set_matrix(Matrix44(step["m"]))
            return None
        if name == "tt_transform":
            self.ref(step).transform(Matrix44(step["m"]))
            return None
        if name == "tt_apply":
            e = self.ref(step)
            return e.temporary_transformation().apply_transformation(e)
        if name == "last_insert":
            insert = self.msp[-1]
            block = insert.block()
            first = None
            if block is not None and len(block):
                first = next((n for n, e in self.names.items() if e is block[0]), "?")
            return {
                "dxftype": insert.dxftype(),
                "name_u": insert.dxf.name.startswith("*U"),
                "insert": js(insert.dxf.insert),
                "scale": [insert.dxf.xscale, insert.dxf.yscale, insert.dxf.zscale],
                "rotation": insert.dxf.rotation,
                "extrusion": js(insert.dxf.extrusion),
                "block0": first,
            }
        if name == "msp_len":
            return len(self.msp)
        if name == "blocks_u":
            return [b.name for b in self.doc.blocks if b.name.startswith("*U")]
        if name == "export_dxf":
            e = self.ref(step)
            data = bytes.fromhex(step["data"]) if step["src"] == "sab" else step["data"]
            acis.export_dxf(e, acis.load(data))
            return None
        if name == "load_dxf":
            return len(acis.load_dxf(self.ref(step)))
        if name == "acds_data":
            handle = self.handles.get(step["ref"])
            return js(self.doc.acdsdata.get_acis_data(handle)) if handle is not None else ""
        if name == "delete":
            self.msp.delete_entity(self.ref(step))
            return None
        if name == "write":
            out = io.StringIO()
            self.doc.write(out)
            return out.getvalue()
        raise AssertionError(name)


def oracle_case(case):
    orig = E._setup_export_header

    def patched(version):
        header = orig(version)
        header.creation_date = datetime(*case["date"])
        return header

    E._setup_export_header = patched
    try:
        o = Oracle(case)
        out = []
        for step in case["steps"]:
            try:
                out.append({"ok": o.run(step)})
            except Exception as e:
                out.append({"error": type(e).__name__})
        return {"ok": out}
    finally:
        E._setup_export_header = orig


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def normalize(case, value):
    steps = case["steps"]
    out = []
    for step, result in zip(steps, value["ok"]):
        if step["op"] == "write" and isinstance(result.get("ok"), str):
            result = {"ok": sort_classes(sort_group_items(result["ok"]))}
        out.append(result)
    return {"ok": out}


def test_acis_doc_parity(tmp_path):
    cases = [c for c in CASES if c["id"] not in WRITE_IDS]
    assert_parity(cases, oracle_case, tmp_path, "dxf-doc", "acis_doc_runner")


def test_acis_doc_write_parity(tmp_path):
    cases = [c for c in CASES if c["id"] in WRITE_IDS]
    actual = run_rust_runner(cases, tmp_path, "dxf-doc", "acis_doc_runner")
    mismatches = []
    for c in cases:
        want = normalize(c, oracle_case(c))
        got = actual[c["id"]]
        if "ok" in got:
            got = normalize(c, got)
        if want != got:
            bad = [(s, w, g) for s, w, g in zip(c["steps"], want["ok"], got.get("ok", [])) if w != g]
            mismatches.append((c["id"], bad[:2] if bad else (want, got)))
    assert not mismatches, mismatches


def test_oracle_self_check():
    """The scripted oracle must exercise the real paths (no step errors by accident)."""
    expected_errors = {
        "add_versions:R12", "add_versions:R2000", "add_versions:R2004", "surface_matrices:R2007",
        "export_dxf_errors:R2013", "export_dxf_errors:R12", "tt_virtual:R2007", "tt_invalid:R2007",
    }
    for c in CASES:
        res = oracle_case(c)["ok"]
        errors = [r for r in res if "error" in r]
        if c["id"].startswith(("export_dxf_sat_src", "export_dxf_sab_src", "export_dxf_entities")):
            continue
        if c["id"] in expected_errors or c["id"].startswith("add_versions"):
            continue
        assert not errors, (c["id"], errors)
