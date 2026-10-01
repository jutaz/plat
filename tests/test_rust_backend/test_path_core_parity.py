# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.path.Path core (mirrors 708a path-class tests) against Rust.

Path objects cross as {start:[x,y,z], commands:[[type, end, ctrl...]]}.
The `path` fn takes `(start, ops)`: a builder op-script on a fresh Path.
Mutating ops change the path, query ops append to `out`, the first error
aborts and is compared by exception name. Python (Cython) is the oracle.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import OCS, Matrix44, Vec3
from ezdxf.path import Path

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v(p) -> list[float]:
    return [float(c) for c in p]


def enc(path: Path) -> dict:
    cmds = []
    for e in path.commands():
        t = int(e.type)
        if t in (1, 4):
            cmds.append([t, v(e.end)])
        elif t == 2:
            cmds.append([t, v(e.end), v(e.ctrl)])
        else:
            cmds.append([t, v(e.end), v(e.ctrl1), v(e.ctrl2)])
    return {"start": v(path.start), "commands": cmds}


def dec(d: dict) -> Path:
    p = Path(d["start"])
    for c in d["commands"]:
        t = c[0]
        if t == 1:
            p.line_to(c[1])
        elif t == 4:
            p.move_to(c[1])
        elif t == 2:
            p.curve3_to(c[1], c[2])
        else:
            p.curve4_to(c[1], c[2], c[3])
    return p


def run_script(start, ops):
    path = Path(start)
    out: list = []
    try:
        for op in ops:
            name, a = op[0], op[1:]
            if name == "line_to":
                path.line_to(a[0])
            elif name == "move_to":
                path.move_to(a[0])
            elif name == "curve3_to":
                path.curve3_to(a[0], a[1])
            elif name == "curve4_to":
                path.curve4_to(a[0], a[1], a[2])
            elif name == "close":
                path.close()
            elif name == "close_sub_path":
                path.close_sub_path()
            elif name == "start":
                path.start = a[0]
            elif name == "append_path":
                path.append_path(dec(a[0]))
            elif name == "extend_multi_path":
                path.extend_multi_path(dec(a[0]))
            elif name == "to_wcs":
                path.to_wcs(OCS(a[0]), a[1])
            elif name == "transform":
                path = path.transform(Matrix44(a[0]))
            elif name == "reversed":
                path = path.reversed()
            elif name == "clockwise":
                path = path.clockwise()
            elif name == "counter_clockwise":
                path = path.counter_clockwise()
            elif name == "is_closed":
                out.append(path.is_closed)
            elif name == "has_lines":
                out.append(path.has_lines)
            elif name == "has_curves":
                out.append(path.has_curves)
            elif name == "has_sub_paths":
                out.append(path.has_sub_paths)
            elif name == "has_cw":
                out.append(path.has_clockwise_orientation())
            elif name == "len":
                out.append(len(path))
            elif name == "start_q":
                out.append(v(path.start))
            elif name == "end_q":
                out.append(v(path.end))
            elif name == "control_vertices":
                out.append([v(p) for p in path.control_vertices()])
            elif name == "command_codes":
                out.append([int(c) for c in path.command_codes()])
            elif name == "bbox":
                b = path.bbox()
                out.append([v(b.extmin), v(b.extmax)] if b.has_data else None)
            elif name == "approximate":
                out.append([v(p) for p in path.approximate(a[0])])
            elif name == "flattening":
                out.append([v(p) for p in path.flattening(a[0], a[1])])
            elif name == "sub_paths":
                out.append([enc(p) for p in path.sub_paths()])
            else:
                raise AssertionError(name)
    except Exception as e:  # compared by exception type name
        return {"error": type(e).__name__}
    return {"path": enc(path), "out": out}


def expected(c: dict):
    assert c["fn"] == "path"
    return run_script(*c["args"])


def mat(m: Matrix44) -> list[float]:
    return [float(x) for x in m]


QUERIES = [
    ["is_closed"], ["has_lines"], ["has_curves"], ["has_sub_paths"], ["len"],
    ["start_q"], ["end_q"], ["control_vertices"], ["command_codes"], ["bbox"],
    ["approximate", 4], ["approximate", 1],
    ["flattening", 0.1, 4], ["flattening", 0.01, 2],
    ["sub_paths"],
    # error queries last: the first error aborts the script
    ["approximate", 0], ["flattening", 0.0, 4],
]


def S(start, *ops):
    case("path", start, list(ops) + QUERIES)


SQUARE = [["line_to", [1, 0, 0]], ["line_to", [1, 1, 0]], ["line_to", [0, 1, 0]]]

# empty / start handling
S([0, 0, 0])
S([1, 2, 3])
S([1, 2], ["move_to", [5, 5, 5]])
S([0, 0, 0], ["move_to", [5, 5, 5]], ["move_to", [6, 6, 6]])
S([0, 0, 0], ["start", [3, 3, 3]])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["start", [3, 3, 3]])
# lines
S([0, 0, 0], ["line_to", [1, 0, 0]])
S([0, 0, 0], *SQUARE)
S([0, 0, 0], *SQUARE, ["close"], ["close"])
S([0, 0, 0], *SQUARE, ["has_cw"], ["clockwise"], ["has_cw"])
S([0, 0, 0], *SQUARE, ["close"], ["has_cw"], ["counter_clockwise"], ["has_cw"])
S([0, 0, 0], *SQUARE, ["reversed"], ["has_cw"])
S([0, 0, 0], *SQUARE, ["counter_clockwise"], ["clockwise"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["has_cw"])
S([0, 0, 0], ["has_cw"])
# curves
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]])
S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["line_to", [2, 2, 0]], ["close"], ["reversed"])
S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]], ["curve3_to", [3, 3, 3], [4, 0, 1]], ["reversed"], ["has_cw"])
# sub paths
MP = [["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["curve3_to", [7, 7, 0], [7, 5, 0]]]
S([0, 0, 0], *MP)
S([0, 0, 0], *MP, ["close_sub_path"])
S([0, 0, 0], *MP, ["close_sub_path"], ["close_sub_path"])
S([0, 0, 0], *MP, ["has_cw"])
S([0, 0, 0], *MP, ["clockwise"])
S([0, 0, 0], *MP, ["reversed"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["reversed"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["sub_paths"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["move_to", [8, 8, 8]])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["close_sub_path"])
# append_path / extend_multi_path
P1 = {"start": [0, 0, 0], "commands": [[1, [1, 0, 0]], [2, [2, 1, 0], [2, 0, 0]]]}
P2 = {"start": [5, 5, 0], "commands": [[1, [6, 5, 0]], [3, [8, 8, 0], [7, 5, 0], [8, 6, 1]]]}
P3 = {"start": [1, 0, 0], "commands": [[1, [1, 1, 0]]]}
PE = {"start": [3, 3, 3], "commands": []}
S([0, 0, 0], ["append_path", P1])
S([0, 0, 0], ["append_path", P2])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["append_path", P3])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["append_path", P2])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["append_path", PE])
S([0, 0, 0], ["append_path", PE])
S([0, 0, 0], ["extend_multi_path", P1])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["extend_multi_path", P3])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["extend_multi_path", P2], ["extend_multi_path", P1])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["extend_multi_path", PE])
# transform / to_wcs
S([0, 0, 0], *SQUARE, ["curve3_to", [2, 2, 0], [2, 0, 1]], ["transform", mat(Matrix44.translate(1, 2, 3))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.scale(2, 3, 4))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.z_rotate(0.7) @ Matrix44.translate(0.1, 0.2, 0.3))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.x_rotate(1.1) @ Matrix44.y_rotate(-0.4))])
S([1, 2, 3], *MP, ["to_wcs", [0, 0, 1], 5])
S([1, 2, 3], *MP, ["to_wcs", [0, 0, -1], 5.5])
S([1, 2, 3], *MP, ["to_wcs", [1, 1, 1], 2.5])
S([1, 2, 3], *MP, ["to_wcs", [0.3, -0.4, 0.5], -1.25])

# randomized scripts
rng = random.Random(708)


def rp():
    return [round(rng.uniform(-100, 100), rng.choice([0, 3, 12])) for _ in range(3)]


def rand_ops(n):
    ops = []
    for _ in range(n):
        k = rng.choice(["line_to"] * 4 + ["curve3_to"] * 2 + ["curve4_to"] * 2 + ["move_to", "close", "close_sub_path"])
        if k == "line_to" or k == "move_to":
            ops.append([k, rp()])
        elif k == "curve3_to":
            ops.append([k, rp(), rp()])
        elif k == "curve4_to":
            ops.append([k, rp(), rp(), rp()])
        else:
            ops.append([k])
    return ops


for _ in range(150):
    ops = rand_ops(rng.randint(0, 9))
    tail = rng.choice([
        [["reversed"]],
        [["transform", mat(Matrix44.translate(*rp()) @ Matrix44.z_rotate(rng.uniform(-3, 3)) @ Matrix44.scale(*[rng.uniform(-3, 3)] * 3))]],
        [["to_wcs", rp(), rng.uniform(-5, 5)]],
        [["has_cw"], ["clockwise"], ["has_cw"]],
        [["counter_clockwise"], ["has_cw"]],
        [["append_path", enc(dec({"start": rp(), "commands": [[1, rp()], [3, rp(), rp(), rp()]]}))]],
        [["extend_multi_path", {"start": rp(), "commands": [[2, rp(), rp()]]}]],
    ])
    S(rp(), *ops, *tail, ["has_cw"], ["flattening", rng.choice([0.5, 0.01, 1e-4]), rng.randint(1, 8)], ["approximate", rng.randint(1, 12)])


def test_path_core_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
