# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS entity model / loaders / exporters against Rust (mirrors 531).

Entity graphs are object-identity based in Python. They cross the bridge as
*op-scripts* run against an object table: ``objs[i]`` is an entity, new
entities get the next index on first sight (identity de-duplicated), NONE_REF
is ``null``. The first error aborts a script and the case compares the
exception name. Graph dumps (``graph`` op) list entities in BFS first-visit
order with ``type``, ``id``, the instance-attribute entity slots in
``vars()`` order (this order drives the exporter BFS and therefore the record
order!) and the scalar attributes of the type.

Non-finite floats cross as strings (``"inf"``/``"nan"``). ``setv`` floats are
always passed as ``float`` (the SAB ``Encoder`` asserts ``float``).

Export dates: ``export_sat``/``export_sab`` use ``datetime.now()`` in the
header. Dated cases patch the header date through the real ``export_*`` entry
points; undated cases mask the date (SAT: text after the last ``@`` of header
line 2, SAB: the third STR token) on both sides.

Not covered (documented, not mirrored): ``read_str`` returning a pointer for
ACIS < 700 (Python hands a SatEntity on as ``version``/``convexity``), field
access of undeclared attributes (AttributeError), cyclic ``next_*`` chains
(Python hangs), ``Entity.export`` into a hand-made exporter other than
``Transform`` (needs exporter record state), ``mesh`` interplay
(``mesh_from_body`` lives in 532).
"""

from __future__ import annotations

import importlib.util
import re
import struct
from datetime import datetime
from pathlib import Path

from ezdxf.acis import const, entities as E, hdr, sab, sat
from ezdxf.math import Matrix44

from ._bridge import assert_parity

CASES: list[dict] = []
OK_IDS: set[str] = set()  # scripts which must not raise in Python (self check)

_cp = Path(__file__).resolve().parent.parent / "test_05_tools" / "conftest.py"
_spec = importlib.util.spec_from_file_location("_acis_conftest", _cp)
_conf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_conf)
SAT_700 = _conf.CUBE777_SAT_700
SAT_400 = _conf.CUBE777_SAT_400
PRISM = _conf.PRISM
SAB_2013 = bytes(_conf.CUBE777_SAB_R2013).hex()
SAB_2018 = bytes(_conf.CUBE777_SAB_R2018).hex()
BUILDER_ID = const.EZDXF_BUILDER_ID
T = const.Tags
DATE = [2022, 4, 23, 14, 32, 4]


def case(fn: str, *args, ok: bool = False) -> None:
    cid = f"{fn}:{len(CASES)}"
    CASES.append({"id": cid, "fn": fn, "args": list(args)})
    if ok:
        OK_IDS.add(cid)


def script(ops: list, ok: bool = False) -> None:
    case("script", ops, BUILDER_ID, ok=ok)


def fnum(v):
    if isinstance(v, float) and (v != v or v in (float("inf"), float("-inf"))):
        return repr(v)
    return v


def dec(v):
    return float(v) if isinstance(v, str) else v


NEW = {
    "body": E.Body, "lump": E.Lump, "shell": E.Shell, "face": E.Face,
    "loop": E.Loop, "coedge": E.Coedge, "edge": E.Edge, "vertex": E.Vertex,
    "plane-surface": E.Plane, "surface": E.Surface, "curve": E.Curve,
    "straight-curve": E.StraightCurve, "point": E.Point,
    "transform": E.Transform, "asmheader": E.AsmHeader, "wire": E.Wire,
    "pattern": E.Pattern, "subshell": E.Subshell, "pcurve": E.PCurve,
    "unsupported": E.AcisEntity,
}

SCALARS = {
    "transform": ["matrix"],
    "asmheader": ["version"],
    "face": ["sense", "double_sided", "containment"],
    "surface": ["u_bounds", "v_bounds"],
    "plane-surface": ["u_bounds", "v_bounds", "origin", "normal", "u_dir", "v_dir", "reverse_v"],
    "coedge": ["sense", "unknown"],
    "edge": ["start_param", "end_param", "sense", "convexity"],
    "vertex": ["ref_count"],
    "curve": ["bounds"],
    "straight-curve": ["bounds", "origin", "direction"],
    "point": ["location"],
}


def norm_scalar(v):
    if isinstance(v, (bool, int, str)):
        return v
    if isinstance(v, float):
        return fnum(v)
    return [fnum(float(x)) for x in v]  # tuple / Vec3 / Matrix44


def decode_scalar(field, v):
    if field == "matrix":
        return Matrix44([dec(x) for x in v])
    if field.endswith("bounds"):
        return (dec(v[0]), dec(v[1]))
    if field in ("origin", "normal", "u_dir", "v_dir", "direction", "location"):
        from ezdxf.math import Vec3

        return Vec3(*[dec(x) for x in v])
    if field in ("start_param", "end_param"):
        return float(dec(v))
    return v


def norm_graph(roots):
    order, idx = [], {}

    def visit(e):
        if id(e) in idx:
            return False
        idx[id(e)] = len(order)
        order.append(e)
        return True

    for r in roots:
        if visit(r):
            q = [r]
            while q:
                n = q.pop(0)
                for s in n.entities():
                    if visit(s):
                        q.append(s)
    out = []
    for e in order:
        slots = [
            [k, None if v.is_none else idx[id(v)]]
            for k, v in vars(e).items()
            if isinstance(v, E.NoneEntity)
        ]
        scalars = {f: norm_scalar(getattr(e, f)) for f in SCALARS.get(e.type, [])}
        out.append({"type": e.type, "id": e.id, "slots": slots, "scalars": scalars})
    return out


def mask_sat(lines):
    lines = list(lines)
    i = lines[1].rfind("@")
    lines[1] = lines[1][:i] + "<date>"
    return lines


def mask_sab(data: bytes) -> str:
    pos = 15 + 16
    for _ in range(2):
        pos += 2 + data[pos + 1]
    n = data[pos + 1]
    return (data[: pos + 2] + b"#" * n + data[pos + 2 + n :]).hex()


def dated(fn, bodies, version, date):
    orig = E._setup_export_header

    def patched(v):
        h = orig(v)
        h.creation_date = datetime(*date)
        return h

    E._setup_export_header = patched
    try:
        return fn(bodies, version)
    finally:
        E._setup_export_header = orig


def run_script(ops):
    objs: list = []
    out: list = []

    def ref(o):
        if o.is_none:
            return None
        for i, x in enumerate(objs):
            if x is o:
                return i
        objs.append(o)
        return len(objs) - 1

    for op in ops:
        name = op[0]
        if name == "load_sat":
            r = [ref(b) for b in E.load(op[1])]
        elif name == "load_sab":
            r = [ref(b) for b in E.load(bytes.fromhex(op[1]))]
        elif name == "new":
            o = NEW[op[1]]()
            if op[1] == "asmheader" and len(op) > 2:
                o = E.AsmHeader(op[2])
            objs.append(o)
            r = len(objs) - 1
        elif name == "get":
            r = ref(getattr(objs[op[1]], op[2]))
        elif name == "set":
            setattr(objs[op[1]], op[2], E.NONE_REF if op[3] is None else objs[op[3]])
            r = None
        elif name == "setv":
            setattr(objs[op[1]], op[2], decode_scalar(op[2], op[3]))
            r = None
        elif name == "getv":
            r = norm_scalar(getattr(objs[op[1]], op[2]))
        elif name == "type":
            r = objs[op[1]].type
        elif name == "id":
            r = objs[op[1]].id
        elif name == "setid":
            objs[op[1]].id = op[2]
            r = None
        elif name in ("lumps", "shells", "faces", "loops", "coedges", "partner_coedges"):
            r = [ref(x) for x in getattr(objs[op[1]], name)()]
        elif name == "append_lump":
            objs[op[1]].append_lump(objs[op[2]]); r = None
        elif name == "append_shell":
            objs[op[1]].append_shell(objs[op[2]]); r = None
        elif name == "append_face":
            objs[op[1]].append_face(objs[op[2]]); r = None
        elif name == "append_loop":
            objs[op[1]].append_loop(objs[op[2]]); r = None
        elif name == "set_coedges":
            objs[op[1]].set_coedges([objs[i] for i in op[2]], close=op[3]); r = None
        elif name == "add_partner_coedge":
            objs[op[1]].add_partner_coedge(objs[op[2]]); r = None
        elif name == "graph":
            r = norm_graph([objs[i] for i in op[1]])
        elif name == "export_sat":
            bodies = [objs[i] for i in op[1]]
            if op[3] is None:
                r = mask_sat(E.export_sat(bodies, op[2]))
            else:
                r = dated(E.export_sat, bodies, op[2], op[3])
        elif name == "export_sab":
            bodies = [objs[i] for i in op[1]]
            if op[3] is None:
                r = mask_sab(E.export_sab(bodies, op[2]))
            else:
                r = dated(E.export_sab, bodies, op[2], op[3]).hex()
        elif name == "reload_sat":
            r = [ref(b) for b in E.load(E.export_sat([objs[i] for i in op[1]], op[2]))]
        elif name == "reload_sab":
            r = [ref(b) for b in E.load(E.export_sab([objs[i] for i in op[1]], op[2]))]
        elif name == "transform_sat":
            header = hdr.AcisHeader()
            header.version = op[2]
            data: list = []
            objs[op[1]].export(sat.SatDataExporter(sat.SatExporter(header), data))
            r = " ".join(data)
        elif name == "transform_sab":
            header = hdr.AcisHeader()
            header.version = op[2]
            data = []
            objs[op[1]].export(sab.SabDataExporter(sab.SabExporter(header), data))
            r = [[int(t.tag), t.value] for t in data]
        else:
            raise AssertionError(op)
        out.append(r)
    return out


# --------------------------------------------------------------------------
# fixtures: load + graph + upstream navigation tests (TestBody ... TestPoint)
# --------------------------------------------------------------------------
def nav(load_op):
    return [
        load_op,                      # 0: [0]
        ["get", 0, "transform"],      # 1
        ["getv", 1, "matrix"],
        ["get", 0, "wire"],           # None
        ["get", 0, "lump"],           # 2
        ["lumps", 0],
        ["get", 2, "body"],
        ["get", 2, "next_lump"],
        ["get", 2, "shell"],          # 3
        ["shells", 2],
        ["get", 3, "lump"],
        ["get", 3, "next_shell"],
        ["get", 3, "face"],           # 4
        ["get", 4, "shell"],
        ["get", 4, "surface"],        # 5
        ["type", 5],
        ["getv", 4, "sense"],
        ["getv", 4, "double_sided"],
        ["getv", 4, "containment"],
        ["getv", 5, "origin"],
        ["getv", 5, "normal"],
        ["getv", 5, "u_dir"],
        ["getv", 5, "v_dir"],
        ["getv", 5, "u_bounds"],
        ["getv", 5, "v_bounds"],
        ["get", 4, "loop"],           # 6
        ["loops", 4],
        ["get", 6, "next_loop"],
        ["get", 6, "face"],
        ["get", 6, "coedge"],         # 7
        ["get", 7, "partner_coedge"],  # 8
        ["get", 8, "partner_coedge"],
        ["getv", 7, "sense"],
        ["get", 7, "loop"],
        ["get", 7, "edge"],           # 9
        ["get", 9, "start_vertex"],   # 10
        ["get", 9, "end_vertex"],
        ["getv", 9, "sense"],
        ["getv", 9, "start_param"],
        ["getv", 9, "end_param"],
        ["getv", 9, "convexity"],
        ["get", 9, "curve"],
        ["type", 9],
        ["get", 10, "edge"],
        ["get", 10, "point"],
        ["type", 10],
        ["faces", 3],
        ["coedges", 6],
        ["partner_coedges", 7],
        ["graph", [0]],
    ]


for name, load_op in (
    ("SAT_400", ["load_sat", SAT_400]),
    ("SAT_700", ["load_sat", SAT_700]),
    ("SAB_R2013", ["load_sab", SAB_2013]),
    ("SAB_R2018", ["load_sab", SAB_2018]),
    ("PRISM", ["load_sat", PRISM]),
):
    if name != "PRISM":  # PRISM has no transform: object table indices differ
        script(nav(load_op), ok=True)
    script([load_op, ["graph", [0]]], ok=True)

# upstream: load via list of lines
script([["load_sat", SAT_700.splitlines()], ["graph", [0]]], ok=True)

# --------------------------------------------------------------------------
# builders (upstream append_* / set_coedges tests)
# --------------------------------------------------------------------------
script([["new", "body"], ["lumps", 0], ["new", "lump"], ["append_lump", 0, 1], ["lumps", 0],
        ["new", "lump"], ["append_lump", 0, 2], ["lumps", 0], ["get", 2, "body"], ["graph", [0]]], ok=True)
script([["new", "body"], ["new", "lump"], ["append_lump", 0, 1], ["shells", 1],
        ["new", "shell"], ["append_shell", 1, 2], ["shells", 1],
        ["new", "shell"], ["append_shell", 1, 3], ["shells", 1], ["graph", [0]]], ok=True)
script([["new", "body"], ["new", "lump"], ["new", "shell"], ["append_lump", 0, 1], ["append_shell", 1, 2],
        ["faces", 2], ["new", "face"], ["append_face", 2, 3], ["faces", 2],
        ["new", "face"], ["append_face", 2, 4], ["faces", 2], ["graph", [0]]], ok=True)
script([["new", "face"], ["new", "loop"], ["new", "loop"], ["new", "loop"],
        ["append_loop", 0, 1], ["append_loop", 0, 2], ["append_loop", 0, 3], ["loops", 0], ["graph", [0]]], ok=True)
for close in (True, False):
    script([["new", "loop"], ["new", "coedge"], ["new", "coedge"], ["new", "coedge"],
            ["set_coedges", 0, [1, 2, 3], close], ["coedges", 0], ["get", 1, "prev_coedge"],
            ["get", 3, "next_coedge"], ["get", 2, "loop"], ["graph", [0]]], ok=True)
    script([["new", "loop"], ["new", "coedge"], ["set_coedges", 0, [1], close], ["coedges", 0],
            ["graph", [0]]], ok=True)
script([["new", "loop"], ["set_coedges", 0, [], True]])  # AssertionError
script([["new", "loop"], ["new", "coedge"], ["new", "coedge"], ["set_coedges", 0, [1, 2, 1], True],
        ["coedges", 0], ["graph", [0]]])
script([["new", "coedge"], ["partner_coedges", 0]], ok=True)
script([["new", "coedge"], ["new", "coedge"], ["new", "coedge"],
        ["add_partner_coedge", 0, 1], ["partner_coedges", 0], ["partner_coedges", 1],
        ["add_partner_coedge", 0, 2], ["partner_coedges", 0], ["partner_coedges", 1],
        ["partner_coedges", 2], ["graph", [0]]], ok=True)
script([["new", "coedge"], ["new", "coedge"], ["add_partner_coedge", 0, 1], ["add_partner_coedge", 0, 1]])
script([["new", "plane-surface"], ["getv", 0, "origin"], ["getv", 0, "v_dir"], ["getv", 0, "u_bounds"],
        ["type", 0], ["id", 0], ["graph", [0]]], ok=True)
for t in NEW:
    script([["new", t], ["type", 0], ["id", 0], ["graph", [0]]], ok=True)

# --------------------------------------------------------------------------
# export (TestExportSat / TestExportSab21800)
# --------------------------------------------------------------------------
def exports(load_op, tag, can=True):
    for ver in (400, 700, 20800, 21800, 22300, 21801, 0, -5, 699):
        good = can and ver in (700, 20800, 21800, 22300)
        script([load_op, ["export_sat", [0], ver, None]], ok=good)
        script([load_op, ["export_sab", [0], ver, None]], ok=good)
        if ver in (700, 21800, 22300, 20800):
            script([load_op, ["export_sat", [0], ver, DATE]], ok=can)
            script([load_op, ["export_sab", [0], ver, DATE]], ok=can)
    script([load_op, ["reload_sat", [0], 700], ["graph", [0]], ["graph", [1]]], ok=can)
    script([load_op, ["reload_sab", [0], 21800], ["graph", [0]], ["graph", [1]]], ok=can)
    script([load_op, ["reload_sat", [0], 21800], ["graph", [1]]], ok=can)
    script([load_op, ["reload_sab", [0], 700], ["graph", [1]]], ok=can)


exports(["load_sat", PRISM], "prism")
exports(["load_sat", SAT_700], "cube700", can=False)
exports(["load_sat", SAT_400], "cube400", can=False)
exports(["load_sab", SAB_2013], "sab2013", can=False)
exports(["load_sab", SAB_2018], "sab2018", can=False)

# multiple bodies / empty / twice (shared entity records get their data appended again)
PR = ["load_sat", PRISM]
script([PR, ["export_sat", [0, 0], 700, DATE]], ok=True)
script([PR, ["export_sab", [0, 0], 21800, DATE]], ok=True)
script([PR, ["export_sat", [], 700, DATE]], ok=True)
script([PR, ["export_sat", [], 21800, DATE]], ok=True)
script([PR, ["export_sab", [], 21800, DATE]], ok=True)
script([["load_sat", SAT_700], ["load_sat", PRISM], ["export_sat", [0, 1], 700, DATE]], ok=False)
script([["new", "body"], ["new", "body"], ["export_sat", [0, 1], 700, DATE],
        ["export_sab", [0, 1], 22300, DATE]], ok=True)

# unsupported / not exportable entities
script([["new", "body"], ["new", "unsupported"], ["set", 0, "wire", 1], ["export_sat", [0], 700, DATE]])
script([["new", "body"], ["new", "pattern"], ["set", 0, "pattern", 1], ["export_sab", [0], 21800, DATE]])
script([["new", "body"], ["new", "wire"], ["set", 0, "wire", 1], ["export_sat", [0], 700, DATE]], ok=True)
script([["new", "body"], ["new", "wire"], ["new", "subshell"], ["new", "pcurve"], ["set", 0, "wire", 1],
        ["set", 1, "pattern", 2], ["set", 2, "pattern", 3], ["export_sab", [0], 21800, DATE],
        ["graph", [0]]], ok=True)
script([["new", "unsupported"], ["export_sat", [0], 700, DATE]])
script([["new", "unsupported"], ["new", "body"], ["set", 1, "attributes", 0], ["export_sat", [1], 700, DATE]])

# attributes on exported entities
script([["new", "body"], ["new", "wire"], ["set", 0, "attributes", 1], ["export_sat", [0], 700, DATE],
        ["export_sab", [0], 21800, DATE], ["graph", [0]]], ok=True)

# built model: full pyramid-ish cube-less graph with all kinds
FULL = [
    ["new", "body"], ["new", "lump"], ["new", "shell"], ["new", "face"], ["new", "plane-surface"],
    ["new", "loop"], ["new", "coedge"], ["new", "coedge"], ["new", "edge"], ["new", "vertex"],
    ["new", "point"], ["new", "straight-curve"], ["new", "transform"],
    ["append_lump", 0, 1], ["append_shell", 1, 2], ["append_face", 2, 3],
    ["set", 3, "surface", 4], ["append_loop", 3, 5], ["set_coedges", 5, [6, 7], True],
    ["add_partner_coedge", 6, 7], ["set", 6, "edge", 8], ["set", 7, "edge", 8], ["set", 8, "coedge", 6],
    ["set", 8, "start_vertex", 9], ["set", 8, "end_vertex", 9], ["set", 9, "edge", 8], ["set", 9, "point", 10],
    ["set", 8, "curve", 11], ["set", 0, "transform", 12],
    ["setv", 10, "location", [1.5, -2.25, 1e-7]],
    ["setv", 11, "origin", [0.1, 0.2, 0.3]], ["setv", 11, "direction", [0, 0, 1]],
    ["setv", 11, "bounds", [0.0, "inf"]],
    ["setv", 4, "origin", [1, 2, 3]], ["setv", 4, "normal", [0, 0, 1]], ["setv", 4, "u_dir", [1, 0, 0]],
    ["setv", 4, "reverse_v", True], ["setv", 4, "u_bounds", [-1.5, 2.5]], ["setv", 4, "v_bounds", ["-inf", "inf"]],
    ["setv", 3, "sense", True], ["setv", 3, "double_sided", True], ["setv", 3, "containment", True],
    ["setv", 6, "sense", False], ["setv", 8, "start_param", 0.25], ["setv", 8, "end_param", 3.5],
    ["setv", 8, "sense", True], ["setv", 8, "convexity", "convex"], ["setv", 9, "ref_count", 3],
    ["setv", 12, "matrix", [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 5, 6, 7, 1]],
    ["setid", 0, 4], ["setid", 3, 9],
]
script(FULL + [["graph", [0]]], ok=True)
for ver in (700, 20800, 21800, 22300):
    script(FULL + [["export_sat", [0], ver, DATE]], ok=True)
    script(FULL + [["export_sab", [0], ver, DATE]], ok=True)
script(FULL + [["reload_sat", [0], 700], ["graph", [13]]], ok=True)
script(FULL + [["reload_sab", [0], 21800], ["graph", [13]]], ok=True)
script(FULL + [["setv", 12, "matrix", [1.0] * 15], ["export_sat", [0], 700, DATE]])  # ValueError
script(FULL + [["setv", 9, "ref_count", 2**40], ["export_sab", [0], 21800, DATE]])  # struct.error
script(FULL + [["setv", 9, "ref_count", 2**40], ["export_sat", [0], 700, DATE]], ok=True)
script(FULL + [["setv", 8, "convexity", "x" * 300], ["export_sab", [0], 21800, DATE]])
script(FULL + [["setv", 8, "convexity", "ü€"], ["export_sat", [0], 700, DATE], ["export_sab", [0], 21800, DATE]],
       ok=True)
script(FULL + [["setv", 11, "bounds", ["nan", 1.0]], ["export_sat", [0], 700, DATE],
               ["export_sab", [0], 21800, DATE]], ok=True)
script(FULL + [["setv", 4, "origin", [1e22, -0.0, 123456.789]], ["export_sat", [0], 700, DATE]], ok=True)

# --------------------------------------------------------------------------
# Transform export (TestExportTransform) + load
# --------------------------------------------------------------------------
IDENT = [1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, 1.0]
MATRICES = {
    "identity": IDENT,
    "scale2": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1],
    "scale_third": [1 / 3, 0, 0, 0, 0, 1 / 3, 0, 0, 0, 0, 1 / 3, 0, 0, 0, 0, 1],
    "translate": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 388.5, -388.5, 1e-5, 1],
    "rot_z90": [0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "rot_z45": [0.7071067811865476, 0.7071067811865475, 0, 0, -0.7071067811865475, 0.7071067811865476, 0, 0,
                0, 0, 1, 0, 0, 0, 0, 1],
    "tie_half_even": [0.0078125, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "tie2": [0.0234375, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "tiny": [1e-9, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "huge": [1e300, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1e-300, 0, 0, 1],
    "negx": [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "zero_x": [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "all_zero": [0.0] * 16,
    "shear": [1, 0.5, 0, 0, 0.5, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
    "fraction": [0.1, 0.2, 0.30000000000000004, 0, 1234567.0, 12345678.0, 1.5e-5, 0, 100000.0, 999999.5, 0.0001, 0,
                 0.00001234, -0.0, 5e-324, 1],
    "nan": ["nan"] + [0.0] * 15,
    "inf": ["inf", 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
}
for mname, mat in MATRICES.items():
    for ver in (700, 21800):
        script([["new", "transform"], ["setv", 0, "matrix", mat], ["transform_sat", 0, ver],
                ["transform_sab", 0, ver]], ok=mname not in ("all_zero", "zero_x", "nan", "inf"))
    script([["new", "transform"], ["setv", 0, "matrix", mat], ["transform_sat", 0, 700]])
script([["new", "transform"], ["transform_sat", 0, 700], ["transform_sab", 0, 700], ["graph", [0]]], ok=True)
script([["new", "transform"], ["setv", 0, "matrix", [1.0] * 12]])  # ValueError

# --------------------------------------------------------------------------
# synthetic SAT loading incl. error paths
# --------------------------------------------------------------------------
SAT_HDR700 = [
    "700 0 1 0 ",
    "@33 Open Design Alliance ACIS Builder @12 ACIS 32.0 NT @24 Sat Apr 23 14:32:04 2022 ",
    "1 9.9999999999999995e-007 1e-010 ",
]
SAT_HDR400 = [
    "400 0 1 0 ",
    "33 Open Design Alliance ACIS Builder 12 ACIS 32.0 NT 24 Thu May 12 15:03:31 2022 ",
    "1 9.9999999999999995e-007 1e-010 ",
]
SAT_HDR500 = ["500 0 1 0 "] + SAT_HDR400[1:]


def sat700(*recs, hdr_=SAT_HDR700):
    return "\n".join(hdr_ + list(recs) + ["End-of-ACIS-data "]) + "\n"


def load_graph(text, ok=False):
    script([["load_sat", text], ["graph", [0]]], ok=ok)


BODY = "body $-1 -1 $-1 $1 $-1 $-1 #"
CHAIN = [
    "body $-1 -1 $-1 $1 $-1 $-1 #",
    "lump $-1 -1 $-1 $-1 $2 $0 #",
    "shell $-1 -1 $-1 $-1 $-1 $3 $-1 $1 #",
    "face $-1 -1 $-1 $-1 $4 $2 $-1 $5 forward single #",
    "loop $-1 -1 $-1 $-1 $6 $3 #",
    "plane-surface $-1 -1 $-1 0 0 388.5 0 0 1 1 0 0 forward_v I I I I #",
    "coedge $-1 -1 $-1 $6 $6 $-1 $7 forward $4 $-1 #",
    "edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 forward @7 unknown #",
    "vertex $-1 -1 $-1 $7 $10 #",
    "straight-curve $-1 -1 $-1 1 2 3 0 0 1 F 0 I #",
    "point $-1 -1 $-1 1 2 3 #",
]
load_graph(sat700(*CHAIN), ok=True)
load_graph(sat700(BODY, "lump $-1 -1 $-1 $-1 $-1 $0 #"), ok=True)
load_graph(sat700(BODY, "lump $-1 -1 $-1 $-1 $-1 $0 #", hdr_=SAT_HDR700), ok=True)
load_graph(sat700("body $-1 7 $-1 $-1 $-1 $-1 #"), ok=True)
# variants of the chain
for idx, repl in (
    (3, "face $-1 -1 $-1 $-1 $4 $2 $-1 $5 reversed double in #"),
    (3, "face $-1 -1 $-1 $-1 $4 $2 $-1 $5 reversed double out #"),
    (3, "face $-1 -1 $-1 $-1 $4 $2 $-1 $5 forward double out #"),
    (5, "plane-surface $-1 -1 $-1 0 0 388.5 0 0 1 1 0 0 reverse_v F 1.5 F -2 I F 1e300 #"),
    (5, "plane-surface $-1 -1 $-1 0 0 0 0 0 0 0 0 0 reverse_v I I I I #"),
    (5, "plane-surface $-1 -1 $-1 nan inf -inf 0 0 1 1 0 0 forward_v F nan I I I #"),
    (6, "coedge $-1 -1 $-1 $6 $6 $-1 $7 reversed $4 $-1 #"),
    (7, "edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 reversed @9 tangent  #"),
    (7, "edge $-1 -1 $-1 $-1 -3 $-1 1e-20 $6 $-1 forward @0  #"),
    (9, "straight-curve $-1 -1 $-1 1 2 3 0 0 0 F 0 F 1 #"),
    (10, "point $-1 -1 $-1 1e400 -0 0x10 #"),
):
    recs = list(CHAIN)
    recs[idx] = repl
    load_graph(sat700(*recs))
# 5-token floats python accepts
load_graph(sat700(*(CHAIN[:10] + ["point $-1 -1 $-1 1_0 .5 5. #"])))
load_graph(sat700(*(CHAIN[:10] + ["point $-1 -1 $-1 +1 -.5e1 Infinity #"])))
load_graph(sat700(*(CHAIN[:10] + ["point $-1 -1 $-1 1,5 2 3 #"])))
# type mismatch -> ParsingError
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "face $-1 -1 $-1 $-1 $-1 $-1 $-1 $-1 forward single #"))
load_graph(sat700("body $-1 -1 $-1 $-1 $1 $-1 #", "face $-1 -1 $-1 #"))  # wire ptr -> face
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $1 #", "transform $-1 -1 " + "1 " * 12 + "#"), ok=True)
# endswith quirk: "plane-surface".endswith("surface"), "curve" etc.
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "x-lump $-1 -1 $-1 $-1 $-1 $0 #"), ok=True)
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "lump-x $-1 -1 $-1 $-1 $-1 $0 #"))
# Shell.next_shell is restored with expected type "next_shell" -> always ParsingError (oracle quirk)
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "lump $-1 -1 $-1 $-1 $2 $0 #",
                  "shell $-1 -1 $-1 $3 $-1 $-1 $-1 $1 #", "shell $-1 -1 $-1 $-1 $-1 $-1 $-1 $1 #"))
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "lump $-1 -1 $-1 $-1 $2 $0 #",
                  "shell $-1 -1 $-1 $-1 $3 $-1 $-1 $1 #", "subshell $-1 -1 $-1 #"), ok=True)
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "lump $-1 -1 $-1 $2 $-1 $0 #", "lump $-1 -1 $-1 $-1 $-1 $0 #"), ok=True)
# truncated / wrong tokens
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 #"))  # IndexError
load_graph(sat700("body $-1 -1 $-1 $-1 #"))
load_graph(sat700("body $-1 -1 #"))
load_graph(sat700("body $-1 -1 foo $-1 $-1 $-1 #"))  # expected pointer
load_graph(sat700(*(CHAIN[:3] + ["face $-1 -1 $-1 $-1 $4 $2 $-1 $5 forward #"] + CHAIN[4:])))
load_graph(sat700(*(CHAIN[:3] + ["face $-1 -1 $-1 $-1 $4 $2 $-1 $5 fwd single #"] + CHAIN[4:])))
load_graph(sat700(*(CHAIN[:3] + ["face $-1 -1 $-1 $-1 $4 $2 $-1 $5 forward double #"] + CHAIN[4:])))
load_graph(sat700(*(CHAIN[:3] + ["face $-1 -1 $-1 $-1 $4 $2 $-1 $5 forward double maybe #"] + CHAIN[4:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 abc 0 0 1 1 0 0 forward_v I I I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 $2 0 0 1 1 0 0 forward_v I I I I #"] + CHAIN[6:])))  # TypeError
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 1 0 0 1 1 0 0 forward_v I I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 1 0 0 1 1 0 0 forward_v F I I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 1 0 0 1 1 0 0 forward_v F 1 I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 1 0 0 1 1 0 0 forward_v F x I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:5] + ["plane-surface $-1 -1 $-1 0 0 1 0 0 1 1 0 0 forward_v F -inf I I #"] + CHAIN[6:])))
load_graph(sat700(*(CHAIN[:7] + ["edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 forward #"] + CHAIN[8:])))  # IndexError (str)
load_graph(sat700(*(CHAIN[:7] + ["edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 forward unknown x #"] + CHAIN[8:])))  # not "@"
load_graph(sat700(*(CHAIN[:7] + ["edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 forward $8 x #"] + CHAIN[8:])))  # AttributeError
load_graph(sat700(*(CHAIN[:7] + ["edge $-1 -1 $-1 $8 q $8 1.5 $6 $9 forward @7 unknown #"] + CHAIN[8:])))
load_graph(sat700(*(CHAIN[:7] + ["edge $-1 -1 $-1 $8 0 $8 1.5 $6 $9 reversed @-1 u #"] + CHAIN[8:])))
# transform data
load_graph(sat700(BODY.replace("$-1 $-1 #", "$-1 $2 #"), "lump $-1 -1 $-1 $-1 $-1 $0 #",
                  "transform $-1 -1 1 0 0 0 1 0 0 0 1 0 0 #"))  # ParsingError at no_...: 12th = "#"? -> see oracle
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $1 #", "transform $-1 -1 1 0 0 0 1 0 0 0 1 0 0 0 1 no_rotate #"), ok=True)
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $1 #", "transform $-1 -1 1 0 0 0 1 0 0 0 1 0 0 x #"))
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $1 #", "transform $-1 -1 1 0 0 #"))
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $1 #", "transform $-1 -1 #"))
# asmheader / attributes / unknown entity types
load_graph(sat700("asmheader $-1 -1 @12 208.0.4.7009 #", BODY.replace("$1", "$-1"), ), ok=True)
load_graph(sat700("asmheader $-1 -1 @12 208.0.4.7009 #", "body $-1 -1 $-1 $-1 $-1 $-1 #"), ok=True)
script([["load_sat", sat700("asmheader $-1 -1 @12 208.0.4.7009 #", "body $-1 -1 $-1 $-1 $-1 $-1 #")],
        ["graph", [0]], ["load_sat", sat700("asmheader $-1 -1 @3 abc #")]], ok=True)
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $-1 #", "asmheader $-1 -1 foo bar #"))
load_graph(sat700("asmheader $-1 -1 foo bar #"))
load_graph(sat700("asmheader $-1 -1 $0 #"))  # AttributeError
load_graph(sat700("asmheader $-1 -1 #"))  # IndexError
load_graph(sat700("asmheader $-1 -1 @1 #"))  # IndexError
load_graph(sat700("body $1 -1 $-1 $-1 $-1 $-1 #", "ref_vt-eye-attrib $-1 -1 $0 $-1 x y #"), ok=True)
load_graph(sat700("body $1 -1 $-1 $2 $-1 $-1 #", "foo-attrib $-1 -1 $-1 #", "lump $1 -1 $-1 $-1 $-1 $0 #"), ok=True)
load_graph(sat700("body $-1 -1 $-1 $1 $-1 $-1 #", "lump $-1 -1 $-1 $-1 $-1 $0 #", "foo $-1 -1 $0 $1 #"), ok=True)
load_graph(sat700("unsupported-entity $-1 -1 #", "body $-1 -1 $-1 $-1 $-1 $-1 #"), ok=True)
script([["load_sat", sat700("point $-1 -1 $-1 1 2 3 #")]], ok=True)  # no body -> []
load_graph(sat700("lump $-1 -1 $-1 $-1 $-1 $1 #", "body $-1 -1 $-1 $0 $-1 $-1 #"), ok=True)  # body found through lump
load_graph(sat700("wire $-1 -1 $-1 $0 foo #", "body $-1 -1 $-1 $-1 $0 $-1 #"), ok=True)
load_graph(sat700("pattern $-1 -1 x y z #", "body $-1 -1 $0 $-1 $-1 $-1 #"), ok=True)
load_graph(sat700("body $-1 -1 $-1 $-1 $-1 $-1 #", "body $-1 -1 $-1 $-1 $-1 $-1 #"), ok=True)
load_graph(sat700("lump $-1 -1 $-1 $-1 $-1 $2 #", "lump $-1 -1 $-1 $-1 $-1 $3 #", "body $-1 -1 $-1 $0 $-1 $-1 #",
                  "body $-1 -1 $-1 $1 $-1 $-1 #"), ok=True)  # bodies() order = creation order
load_graph(sat700())  # no records
script([["load_sat", sat700()]], ok=True)
# versions < 700 (no pattern, no ids) and 500 (TOL_MODELING: edge params)
V400 = "\n".join(SAT_HDR400 + [
    "body $-1 $1 $-1 $-1 #", "lump $-1 $-1 $-1 $0 #",
    "End-of-ACIS-data "]) + "\n"
script([["load_sat", V400], ["graph", [0]]], ok=True)
V400_BAD = "\n".join(SAT_HDR400 + ["body $-1 $1 $-1 #", "End-of-ACIS-data "]) + "\n"
script([["load_sat", V400_BAD]])
V400_ASM = "\n".join(SAT_HDR400 + ["asmheader $-1 12 208.0.4.7009 #", "body $-1 $-1 $-1 $-1 #",
                                    "End-of-ACIS-data "]) + "\n"
script([["load_sat", V400_ASM], ["graph", [0]]], ok=True)
V500 = "\n".join(SAT_HDR500 + [
    "body $-1 $1 $-1 $2 #", "lump $-1 $-1 $-1 $0 #",
    "transform $-1 1 0 0 0 1 0 0 0 1 0 0 0 1 no_rotate no_reflect no_shear #",
    "End-of-ACIS-data "]) + "\n"
script([["load_sat", V500], ["graph", [0]]], ok=True)
# edge in 500 reads params and convexity but no pattern/ids
V500E = "\n".join(SAT_HDR500 + [
    "body $-1 $1 $-1 $-1 #", "lump $-1 $-1 $2 $0 #", "shell $-1 $-1 $-1 $-1 $-1 $1 #",
    "End-of-ACIS-data "]) + "\n"
script([["load_sat", V500E]])  # Shell: next_shell etc. is ok
script([["load_sat", V400.replace("lump $-1 $-1 $-1 $0", "lump $-1 $-1 $-1 $3")]])

# --------------------------------------------------------------------------
# synthetic SAB loading incl. error paths
# --------------------------------------------------------------------------
def b_t(tag, payload=b""):
    return bytes([tag]) + payload


def b_int(v):
    return struct.pack("<Bi", T.INT, v)


def b_ptr(v):
    return struct.pack("<Bi", T.POINTER, v)


def b_dbl(v):
    return struct.pack("<Bd", T.DOUBLE, v)


def b_str(s):
    d = s.encode()
    return struct.pack("<BB", T.STR, len(d)) + d


def b_lit(s):
    d = s.encode()
    return struct.pack("<Bi", T.LITERAL_STR, len(d)) + d


def b_vec(x, y, z, tag=T.LOCATION_VEC):
    return struct.pack("<B3d", tag, x, y, z)


B_TRUE = bytes([T.BOOL_TRUE])
B_FALSE = bytes([T.BOOL_FALSE])


def b_type(name):
    parts = name.split("-")
    out = b"".join(struct.pack("<BB", T.ENTITY_TYPE_EX, len(p)) + p.encode() for p in parts[:-1])
    return out + struct.pack("<BB", T.ENTITY_TYPE, len(parts[-1])) + parts[-1].encode()


def sab_rec(name, *toks, attr=-1, id_=-1):
    return b_type(name) + b_ptr(attr) + b_int(id_) + b"".join(toks) + bytes([T.RECORD_END])


def sab_file(*recs, version=21800):
    h = hdr.AcisHeader()
    h.version = version
    h.acis_version = const.ACIS_VERSION[21800]
    h.creation_date = datetime(2022, 4, 23, 14, 32, 4)
    return (h.dumpb() + b"".join(recs) + const.END_OF_ACIS_DATA_SAB).hex()


def sab_graph(*recs, version=21800, ok=False):
    script([["load_sab", sab_file(*recs, version=version)], ["graph", [0]]], ok=ok)


NP = b_ptr(-1)
SCHAIN = [
    sab_rec("body", NP, b_ptr(1), NP, NP, id_=0),
    sab_rec("lump", NP, NP, b_ptr(2), b_ptr(0), id_=1),
    sab_rec("shell", NP, NP, NP, b_ptr(3), NP, b_ptr(1), id_=2),
    sab_rec("face", NP, NP, b_ptr(4), b_ptr(2), NP, b_ptr(5), B_FALSE, B_FALSE, id_=3),
    sab_rec("loop", NP, NP, b_ptr(6), b_ptr(3), id_=4),
    sab_rec("plane-surface", NP, b_vec(0, 0, 388.5), b_vec(0, 0, 1, T.DIRECTION_VEC),
            b_vec(1, 0, 0, T.DIRECTION_VEC), B_FALSE, B_FALSE, B_FALSE, B_FALSE, B_FALSE, id_=5),
    sab_rec("coedge", NP, b_ptr(6), b_ptr(6), NP, b_ptr(7), B_FALSE, b_ptr(4), b_int(0), NP, id_=6),
    sab_rec("edge", NP, b_ptr(8), b_dbl(0.0), b_ptr(8), b_dbl(1.5), b_ptr(6), b_ptr(9), B_FALSE,
            b_str("unknown"), id_=7),
    sab_rec("vertex", NP, b_ptr(7), b_int(2), b_ptr(10), id_=8),
    sab_rec("straight-curve", NP, b_vec(1, 2, 3), b_vec(0, 0, 1, T.DIRECTION_VEC), B_TRUE, b_dbl(0.0),
            B_FALSE, id_=9),
    sab_rec("point", NP, b_vec(1, 2, 3), id_=10),
]
sab_graph(*SCHAIN, ok=True)
script([["load_sab", sab_file(*SCHAIN)], ["export_sat", [0], 700, DATE], ["export_sab", [0], 21800, DATE]], ok=True)
sab_graph(*SCHAIN, version=22300, ok=True)
sab_graph(SCHAIN[0], ok=False)  # lump ptr 1 out of range -> IndexError in resolve
sab_graph(sab_rec("body", NP, NP, NP, NP), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_lit("1 0 0 0 1 0 0 0 1 0 0 0 1 no_rotate no_reflect no_shear ")), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_str("1 0 0 0 1 0 0 0 1 2 3 4 1 x")), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_str("1 0 0 0 1 0 0 0 1 2 3")))  # ValueError
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_str("1  0 0 0 1 0 0 0 1 2 3 4")))  # float('')
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_str("1 0 0 0 1 0 0 0 1 2 3 q")))  # ValueError
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform", b_int(3)))  # ParsingError
sab_graph(sab_rec("body", NP, NP, NP, b_ptr(1)), sab_rec("transform"))  # IndexError
sab_graph(sab_rec("body", NP, NP, NP, NP, NP))  # extra token ignored
sab_graph(sab_rec("body", NP, NP, NP), ok=False)  # IndexError
sab_graph(sab_rec("body", b_int(1), NP, NP, NP))  # expected pointer
sab_graph(sab_rec("body", NP, b_ptr(1), NP, NP), sab_rec("face", NP, NP, NP, NP, NP, NP, B_FALSE, B_FALSE))  # type mismatch
sab_graph(sab_rec("point", NP, b_vec(1, 2, 3, T.DIRECTION_VEC)), sab_rec("body", NP, NP, NP, NP), ok=True)
sab_graph(sab_rec("point", b_vec(1, 2, 3)), sab_rec("body", NP, NP, NP, NP))  # pattern ptr missing -> ParsingError
sab_graph(sab_rec("point", NP, b_dbl(1.0)), sab_rec("body", NP, NP, NP, NP))
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("point", NP, b_vec(1, 2, 3)), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("coedge", NP, NP, NP, NP, NP, B_FALSE, NP, b_dbl(1.0), NP))
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("coedge", NP, NP, NP, NP, NP, b_int(1), NP, b_int(5), NP))  # bool vs int
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("vertex", NP, NP, NP, NP))  # ref_count expects int
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("vertex", NP, NP, b_int(-7), NP), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("asmheader", b_str("208.0.4.7009")), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("asmheader", b_lit("lit")), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("asmheader", b_int(1)))
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("edge", NP, NP, b_int(1), NP, b_dbl(1.0), NP, NP, B_FALSE, b_str("c")))
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("straight-curve", NP, b_vec(1, 2, 3), b_vec(0, 0, 1), B_FALSE, B_TRUE))
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("straight-curve", NP, b_vec(1, 2, 3), b_vec(0, 0, 1), B_FALSE, B_TRUE, b_dbl(2.0)), ok=True)
sab_graph(sab_rec("foo-bar-attrib", NP, NP, id_=3), sab_rec("body", NP, NP, NP, NP, attr=0, id_=4), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("point", NP, b_vec(float("nan"), float("inf"), -0.0)), ok=True)
sab_graph(sab_rec("body", NP, NP, NP, NP), sab_rec("plane-surface", NP, b_vec(1, 2, 3), b_vec(0, 0, 0, T.DIRECTION_VEC),
                                                   b_vec(0, 0, 0, T.DIRECTION_VEC), B_TRUE, B_TRUE, b_dbl(1.0), B_FALSE, B_FALSE, B_FALSE), ok=True)

# explicit round trip through both exporters of an arbitrary loaded SAT/SAB graph
script([["load_sab", sab_file(*SCHAIN)], ["reload_sat", [0], 700], ["graph", [1]],
        ["reload_sab", [0], 22300], ["graph", [2]]], ok=True)
script([["load_sat", sat700(*CHAIN)], ["export_sat", [0], 21800, DATE], ["export_sab", [0], 700, DATE]], ok=True)


# --------------------------------------------------------------------------
def python_expected(c: dict):
    try:
        out = _expected(c["fn"], c["args"])
        if c["id"] in OK_IDS and isinstance(out, dict) and "error" in out:
            raise AssertionError(f"{c['id']}: script expected to succeed: {out}")
        return out
    except AssertionError as e:
        if c["id"] in OK_IDS:
            raise
        return {"error": type(e).__name__}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def _expected(fn, a):
    if fn == "script":
        try:
            return run_script(a[0])
        except Exception as e:  # noqa: BLE001
            return {"error": type(e).__name__}
    raise AssertionError(fn)


def test_acis_entities_parity(tmp_path):
    # upstream literal facts (test_531): transform row, face count, sense flags
    out = run_script(nav(["load_sat", SAT_700]))
    assert out[2][12:16] == [388.5, 388.5, 388.5, 1.0]
    assert len(out[-4]) == 6
    assert out[15] == "plane-surface"
    assert_parity(CASES, python_expected, tmp_path, "dxf-acis", "acis_runner")
