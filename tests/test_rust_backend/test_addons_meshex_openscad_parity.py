# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.meshex (818) and addons.openscad (820) against Rust.

Covers the loaders (STL ascii/binary, OFF, OBJ), the exporters (STL ascii/binary,
OFF, OBJ, OpenSCAD polyhedron, PLY binary, IFC4), the IFC GUID compression,
`Records` and the OpenSCAD script builder (pure text).

Not ported (non-portable, oracle evidence): file/zip IO (`*_readfile`,
`export_ifcZIP`: filesystem + zipfile) and `openscad.run/is_installed/
get_openscad_path` (spawn the external OpenSCAD executable). `ifc4_dumps` and
`ifc_guid` embed the current time / random UUIDs: the test normalises header
date and GUIDs and compares everything else.
"""

from __future__ import annotations

import re
import struct

import pytest

from ezdxf.addons import meshex, openscad
from ezdxf.math import Matrix44, Vec3
from ezdxf.render import MeshBuilder
from ezdxf.render.forms import cube

from ._bridge import assert_parity

PKG, BIN = "dxf-addons4", "addons4_runner"

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def jm(mesh) -> dict:
    return {
        "vertices": [list(v) for v in mesh.vertices],
        "faces": [list(f) for f in mesh.faces],
    }


def mk(vertices, faces) -> MeshBuilder:
    m = MeshBuilder()
    m.vertices = [Vec3(v) for v in vertices]
    m.faces = [tuple(f) for f in faces]
    return m


def tri() -> dict:
    m = MeshBuilder()
    m.add_face([(0, 0), (1, 0), (1, 1)])
    return jm(m)


def cube_mesh(flip=False) -> dict:
    m = cube()
    if flip:
        m.flip_normals()
    return jm(m)


def pentagon() -> dict:
    return jm(
        mk(
            [(0, 0, 0), (2, 0, 0), (3, 1.5, 0), (1, 3, 0), (-1, 1.5, 0)],
            [(0, 1, 2, 3, 4)],
        )
    )


def concave() -> dict:
    return jm(
        mk(
            [(0, 0, 0), (4, 0, 0), (4, 4, 0), (2, 1, 0), (0, 4, 0)],
            [(0, 1, 2, 3, 4)],
        )
    )


def big_face() -> dict:
    n = 300
    import math

    v = [(math.cos(i * math.tau / n), math.sin(i * math.tau / n), 0.1234567891) for i in range(n)]
    return jm(mk(v, [tuple(range(n))]))


STL_TRI = "vertex 0 0 0\nvertex 1 0 0\nvertex 1 1 0\nendloop\n"
OFF_1 = """OFF
# just a comment
8 6 0
-0.500000 -0.500000 0.500000  #  ignor this
0.500000 -0.500000 0.500000
-0.500000 0.500000 0.500000
0.500000 0.500000 0.500000
-0.500000 0.500000 -0.500000
0.500000 0.500000 -0.500000
-0.500000 -0.500000 -0.500000
0.500000 -0.500000 -0.500000
4 0 1 3 2  # ignore this
4 2 3 5 4
4 4 5 7 6
4 6 7 1 0
4 1 7 5 3
4 6 0 2 4
"""
OFF_2 = OFF_1.replace("OFF\n# just a comment\n8 6 0", "OFF 8 6 0  # ignore this")

for s in [
    "",
    STL_TRI,
    "vertex 0 0",
    "vertex 0, 0, 0",
    "vertex 0 0 z",
    "solid x\n facet normal 0 0 1\n outer loop\n vertex 0 0 0\r\n vertex 1 0 0\n vertex 1 1 0\n endloop\n"
    " outer loop\n vertex 0 0 0\n vertex 1 0 0\n vertex 1 1 0\n vertex 2 2 2\n endloop\n"
    " outer loop\n vertex 0 0 0\n vertex 1 0 0\n vertex 0 1 0\n endloop\n",
    "vertex 1e3 -2.5 7\nvertex 1e-9 0 0\nvertex 1 1 1\nendloop",
    "vertexx 1 2 3 4\nvertex 1 2 3\nvertex 4 5 6\nvertex 7 8 9\nendloop",
]:
    case("stl_loads", s)

b_cube = meshex.stl_dumpb(cube())
for data in [b_cube, meshex.stl_dumpb(MeshBuilder()), b_cube[:-1], b_cube[:84], b_cube[:60], b""]:
    case("stl_loadb", data.hex())

for s in [
    OFF_1,
    OFF_2,
    "3 1 0\n0 0 0\n 0 1 0\n1 1 0\n3 0 1 2",
    "",
    "OFF",
    "OFF 8 6 0",
    "OFF 8 6 0\n1 2 3",
    "OFF 3 1 0\n0 0 0\n 0 0 0\n0 0 Z\n3 0 1 2\n ",
    "OFF 3 1 0\n0 0 0\n 0 0 0\n0 0\n3 0 1 2\n ",
    "OFF 3 1 0\n0 0 0\n 0 0 0\n0 0 0\n3 0 1\n ",
    "OFF 3 1 0\n0 0 0\n 0 0 0\n0 0 0\n3 0 1 z\n ",
    "OFF 3 1 0\n0 0 0\n 0 0 0\n0 0 0\nx 0 1 2\n ",
    "OFF 3\n0 0 0",
    "OFF a b",
    "OFF x\n",
    "# c\n\n  3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2 3 4\n",
    "OFF 3 2 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n0\n",
    "OFF 3 1 0\n0 0 0\n1 0 0\n0 1 0\n0\n",
    "OFFSET 3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n",
]:
    case("off_loads", s)

OBJ_TRI = "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n"
for s in [
    "",
    OBJ_TRI,
    "g\nv 0 0 0\nv 1 0 0\nv 1 1 0\ng\nf 1 2 3\n",
    "v 0 0",
    "v 0, 0, 0",
    "v 0 0 z",
    "v",
    "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1/1/1 2//2 3\ng a\nv 0 0 1\nv 5 5 5\nv 6 5 5\nf 4 5 6\nf 1 2 3\n",
    "v 0 0 0\nf 1 2 3\n",
    "v 0 0 0\nf 1 -1 x\n",
    "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -1 -2 -3\n",
    "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n",
    "v 1 1 1\r\nvn 0 0 1\nvt 0 0 1\nf 1\n",
    "v 1 1 1\nf\n",
    "v 1 1 1\nv 1 1 1\nv 2 2 2\nf 1 2 3\n",
    "g\ng\nv 1 1 1\nv 2 2 2\nv 3 3 4\nf 1 2 3\ng\ng\n",
]:
    case("obj_loads", s)

meshes = {
    "tri": tri(),
    "cube": cube_mesh(),
    "cube_flipped": cube_mesh(True),
    "pentagon": pentagon(),
    "concave": concave(),
    "empty": jm(MeshBuilder()),
    "closed_face": jm(mk([(0, 0, 0), (1, 0, 0), (1, 1, 0)], [(0, 1, 2, 0)])),
    "degenerate": jm(mk([(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 0, 0)], [(0, 1, 2), (0, 1, 3, 2)])),
    "short_face": jm(mk([(0, 0, 0), (1, 0, 0), (1, 1, 0)], [(0, 1), (0, 1, 2)])),
    "round": jm(mk([(0.1234565, 1e-7, -0.0), (1e20, 2.5, 1 / 3), (1, 1e-5, 123456.7890123)], [(0, 1, 2)])),
    "negative": jm(mk([(-1.5, -2, -3), (4, -5.25, 6), (7, 8, -9)], [(0, 1, 2)])),
    "big_face": big_face(),
    "f32_overflow": jm(mk([(0, 0, 0), (1e300, 0, 0), (0, 1, 0)], [(0, 1, 2)])),
}
for name, m in meshes.items():
    for fn in ("stl_dumps", "stl_dumpb", "off_dumps", "obj_dumps", "scad_dumps", "ply_dumpb"):
        case(fn, m)

for g in [
    "a1207e36d39f4c629e6544dc9d6e27c9",
    "00000000000000000000000000000000",
    "ffffffffffffffffffffffffffffffff",
    "0123456789abcdef0123456789abcdef",
    "abc",
    "zz07e36d39f4c629e6544dc9d6e27c9",
    "a1207e36d39f4c629e6544dc9d6e27c9aa",
]:
    case("guid_compress", g)

for name in ("tri", "cube", "pentagon", "negative", "empty"):
    for et in ("POLY_FACE_SET", "CLOSED_SHELL", "OPEN_SHELL"):
        case("ifc4_dumps", meshes[name], et, "MeshExport", [1.0, 0.5, 0.25])
case("ifc4_dumps", meshes["cube"], "POLY_FACE_SET", "Layer7", [0.12345, 0.9996, 0.0004])

case(
    "records",
    [
        ["add", "IFCSHAPEREPRESENTATION(#31,'Body','Brep',#32);", 0],
        ["nums"],
        ["add", "IFCSHAPEREPRESENTATION(#31,'Body','Brep',#32);", 7],
        ["add", "IFCSHAPEREPRESENTATION($ENTITY$,$XREF$);", 0],
        ["add", "IFCENTITY();", 0],
        ["add", "IFCXREF();", 0],
        ["update_all", "$ENTITY$", "#5"],
        ["update_all", "$XREF$", "#6"],
        ["get", 4],
        ["get", 0],
        ["get", 99],
        ["add_dummy"],
        ["update_record", 5, "IFC", "X"],
        ["update_record", 99, "IFC", "X"],
        ["dumps"],
    ],
)

M = {
    "translate": Matrix44.translate(20, 30, 40),
    "identity": Matrix44(),
    "rot": Matrix44.z_rotate(0.7),
    "scale": Matrix44.scale(2, 3, 0.5),
}
for name, m in M.items():
    case("str_matrix44", list(m))

for path, holes in [
    ([(0, 0), (0, 0)], None),
    ([(0, 0), (1, 0)], None),
    ([(0, 0), (0, 0)], [[[1, 1], [1, 1]], [[2, 2], [2, 2]]]),
    ([(0, 0), (1, 0), (1, 1), (0, 0)], None),
    ([(0, 0), (1.123456789, 0), (1e-7, 123456789.5)], [[(0.25, 0.25), (0.5, 0.25), (0.5, 0.5)]]),
    ([(0, 0), (1e-12, 0)], []),
    ([(0, 0), (1, 1), (0, 1)], [[(1, 1), (2, 2)], [(0, 0), (1e-13, 0)]]),
    ([], None),
]:
    case("str_polygon", [list(p) for p in path], None if holes is None else [[list(p) for p in h] for h in holes])

case("script", [["multmatrix", list(M["translate"])]])
case("script", [["translate", [10, 20, 30]]])
case("script", [["translate", [1.5, 1e-7, 123456789]]])
case("script", [["rotate", 10, 20, 30]])
case("script", [["rotate", 0.1, 1e6, -2.5]])
case("script", [["rotate_about_axis", 40, [10, 20, 30]]])
case("script", [["scale", 10, 20, 30]])
case("script", [["scale", 0.000012345, 1234567.0, 1 / 3]])
case("script", [["resize", 10, 20, 30, None]])
case("script", [["resize", 10, 0, 0, True]])
case("script", [["resize", 10, 0, 0, False]])
case("script", [["resize", 10, 0, 0, [False, True, False]]])
case("script", [["mirror", [10, 0, 0]]])
case("script", [["mirror", [1, 2, 3]]])
case("script", [["mirror", [0, 0, 0]]])
case("script", [["polygon", [[0, 0], [1, 0], [1, 1]], None], ["add", "x"]])
case(
    "script",
    [
        ["polyhedron", meshes["tri"]],
        ["translate", [1, 2, 3]],
        ["polyhedron", meshes["cube_flipped"]],
        ["multmatrix", list(M["rot"])],
    ],
)
case("script", [])
for op in ("union", "difference", "intersection"):
    case("boolean_operation", op, meshes["empty"], meshes["empty"])
    case("boolean_operation", op, meshes["tri"], meshes["cube_flipped"])


def _mesh(v):
    return mk([tuple(p) for p in v["vertices"]], v["faces"])


def _err(exc: Exception):
    return {"error": type(exc).__name__}


_DATE = re.compile(r"FILE_NAME\('undefined.ifc','[^']*'")
_GUID = re.compile(r"'[0-9A-Za-z_$]{22}'")


def norm_ifc(s: str) -> str:
    return _GUID.sub("'GUID'", _DATE.sub("FILE_NAME('undefined.ifc','DATE'", s))


def _jm_all(m):
    return jm(m)


def expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "stl_loads":
            return jm(meshex.stl_loads(a[0]))
        if fn == "stl_loadb":
            return jm(meshex.stl_loadb(bytes.fromhex(a[0])))
        if fn == "off_loads":
            return jm(meshex.off_loads(a[0]))
        if fn == "obj_loads":
            return [jm(m) for m in meshex.obj_loads(a[0])]
        if fn in ("stl_dumps", "off_dumps", "obj_dumps", "scad_dumps"):
            return getattr(meshex, fn)(_mesh(a[0]))
        if fn in ("stl_dumpb", "ply_dumpb"):
            return getattr(meshex, fn)(_mesh(a[0])).hex()
        if fn == "guid_compress":
            return meshex._guid_compress(a[0])
        if fn == "ifc4_dumps":
            return norm_ifc(
                meshex.ifc4_dumps(
                    _mesh(a[0]),
                    meshex.IfcEntityType(a[1]),
                    layer=a[2],
                    color=tuple(a[3]),
                )
            )
        if fn == "records":
            r = meshex.Records()
            out = []
            for op in a[0]:
                try:
                    k = op[0]
                    if k == "add":
                        out.append(r.add(op[1], op[2]))
                    elif k == "add_dummy":
                        r.add_dummy()
                        out.append(None)
                    elif k == "get":
                        out.append(r.get(op[1]))
                    elif k == "update_all":
                        r.update_all(op[1], op[2])
                        out.append(None)
                    elif k == "update_record":
                        r.update_record(op[1] - 1, op[2], op[3])
                        out.append(None)
                    elif k == "nums":
                        out.append([r.prev_num, r.last_num, r.next_num])
                    elif k == "dumps":
                        out.append(r.dumps())
                except Exception as e:  # noqa: BLE001
                    out.append(_err(e))
            return out
        if fn == "str_matrix44":
            return openscad.str_matrix44(Matrix44(a[0]))
        if fn == "str_polygon":
            return openscad.str_polygon(a[0], a[1])
        if fn == "script":
            s = openscad.Script()
            for op in a[0]:
                k = op[0]
                if k == "polyhedron":
                    s.add_polyhedron(_mesh(op[1]))
                elif k == "polygon":
                    s.add_polygon(op[1], op[2])
                elif k == "multmatrix":
                    s.add_multmatrix(Matrix44(op[1]))
                elif k == "translate":
                    s.add_translate(op[1])
                elif k == "rotate":
                    s.add_rotate(*op[1:])
                elif k == "rotate_about_axis":
                    s.add_rotate_about_axis(op[1], op[2])
                elif k == "scale":
                    s.add_scale(*op[1:])
                elif k == "resize":
                    auto = op[4]
                    if isinstance(auto, list):
                        auto = tuple(auto)
                    s.add_resize(op[1], op[2], op[3], auto=auto)
                elif k == "mirror":
                    s.add_mirror(op[1])
                elif k == "add":
                    s.add(op[1])
            return s.get_string()
        if fn == "boolean_operation":
            return openscad.boolean_operation(
                openscad.Operation[a[0]], _mesh(a[1]), _mesh(a[2])
            )
    except meshex.ParsingError:
        return {"error": "ParsingError"}
    except Exception as e:  # noqa: BLE001
        return _err(e)
    raise AssertionError(fn)


def test_meshex_openscad_parity(tmp_path):
    import json

    from ._bridge import run_rust_runner

    actual = run_rust_runner(CASES, tmp_path, PKG, BIN)
    mismatches = []
    for c in CASES:
        want = expected(c)
        got = actual[c["id"]]
        if c["fn"] == "ifc4_dumps" and isinstance(got, str):
            got = norm_ifc(got)
        if want != got:
            mismatches.append((c["id"], want, got))
    assert not mismatches, json.dumps(mismatches, default=str)[:6000]


def test_upstream_818_expectations_hold_in_rust(tmp_path):
    """The literal expectations of test_818/test_820 (version string aside)."""
    from ._bridge import run_rust_runner

    cases = [
        {"id": "a", "fn": "scad_dumps", "args": [tri()]},
        {"id": "b", "fn": "guid_compress", "args": ["a1207e36d39f4c629e6544dc9d6e27c9"]},
    ]
    out = run_rust_runner(cases, tmp_path, PKG, BIN)
    assert out["a"].startswith("polyhedron(points = [\n  [0.0, 0.0, 0.0],")
    assert out["b"] == "2X87usqvzCOfvbHDoTRYV9"
