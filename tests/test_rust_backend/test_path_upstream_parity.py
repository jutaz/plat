# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream path/commands rules (5e3dc6c95) against Rust.

Covers segment checks, nan/inf in every kind of vertex, empty/single-point/
multi-path behavior, reversing, closing, sub-paths, transform, and the new
offset curve points. Compare exactly, without tolerances.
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


def enc_tok(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return float(x)


def vtok(p) -> list:
    return [enc_tok(float(c)) for c in p]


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


def num(x):
    if x == "nan":
        return float("nan")
    if x == "inf":
        return float("inf")
    if x == "-inf":
        return float("-inf")
    return x


def nvec(v):
    return [num(x) for x in v]


def nmat(m):
    return [num(x) for x in m]


def dec(d: dict) -> Path:
    p = Path(nvec(d["start"]))
    for c in d["commands"]:
        t = c[0]
        if t == 1:
            p.line_to(nvec(c[1]))
        elif t == 4:
            p.move_to(nvec(c[1]))
        elif t == 2:
            p.curve3_to(nvec(c[1]), nvec(c[2]))
        else:
            p.curve4_to(nvec(c[1]), nvec(c[2]), nvec(c[3]))
    return p


def run_script(start, ops):
    out: list = []
    try:
        path = Path(nvec(start))
        for op in ops:
            name, a = op[0], op[1:]
            if name == "line_to":
                path.line_to(nvec(a[0]))
            elif name == "move_to":
                path.move_to(nvec(a[0]))
            elif name == "curve3_to":
                path.curve3_to(nvec(a[0]), nvec(a[1]))
            elif name == "curve4_to":
                path.curve4_to(nvec(a[0]), nvec(a[1]), nvec(a[2]))
            elif name == "close":
                path.close()
            elif name == "close_sub_path":
                path.close_sub_path()
            elif name == "start":
                path.start = nvec(a[0])
            elif name == "append_path":
                path.append_path(dec(a[0]))
            elif name == "extend_multi_path":
                path.extend_multi_path(dec(a[0]))
            elif name == "to_wcs":
                path.to_wcs(OCS(nvec(a[0])), num(a[1]))
            elif name == "transform":
                path = path.transform(Matrix44(nmat(a[0])))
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
                out.append([v(p) for p in path.flattening(num(a[0]), a[1])])
            elif name == "sub_paths":
                out.append([enc(p) for p in path.sub_paths()])
            else:
                raise AssertionError(name)
    except Exception as e:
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
    ["approximate", 4], ["flattening", 0.1, 4], ["sub_paths"],
    # error queries last: first error aborts script
    ["approximate", 0], ["flattening", 0.0, 4],
]


def S(start, *ops):
    case("path", start, list(ops) + QUERIES)


SQUARE = [["line_to", [1, 0, 0]], ["line_to", [1, 1, 0]], ["line_to", [0, 1, 0]]]

# --- empty / single point / basic
S([0, 0, 0])
S([1, 2, 3])
S([0, 0, 0], ["start", [3, 3, 3]])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["start", [3, 3, 3]])
S([0, 0, 0], ["move_to", [5, 5, 5]])
S([0, 0, 0], ["move_to", [5, 5, 5]], ["move_to", [6, 6, 6]])

# --- closing
S([0, 0, 0], *SQUARE, ["close"], ["close"])
S([0, 0, 0], *SQUARE, ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["close_sub_path"])

# --- reversing
S([0, 0, 0], *SQUARE, ["reversed"])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["reversed"])
S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["move_to", [6, 6, 0]], ["reversed"])

# --- sub-paths / multi-paths
MP = [["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["curve3_to", [7, 7, 0], [7, 5, 0]]]
S([0, 0, 0], *MP)
S([0, 0, 0], *MP, ["close_sub_path"], ["close_sub_path"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["reversed"], ["sub_paths"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["move_to", [8, 8, 8]], ["sub_paths"])

# --- transform
S([1, 2, 3], *MP, ["transform", mat(Matrix44.translate(1, 2, 3))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.scale(2, 3, 4))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.z_rotate(0.7) @ Matrix44.translate(0.1, 0.2, 0.3))])

# --- segment checks (0, negative, too large)
for bad in [0, -1, -100, 1_000_001, 2_000_000]:
    S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["approximate", bad])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]], ["flattening", 0.1, bad])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", -0.1, 4])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", 0.0, 4])

# --- nan/inf in every kind of vertex
BAD = ["nan", "inf", "-inf"]
for bad in BAD:
    bv = [bad, 0.0, 0.0]
    S(bv)  # start
    S([0, 0, 0], ["line_to", bv])
    S([0, 0, 0], ["move_to", bv])
    S([0, 0, 0], ["curve3_to", bv, [1, 1, 0]])
    S([0, 0, 0], ["curve3_to", [2, 0, 0], bv])
    S([0, 0, 0], ["curve4_to", bv, [1, 1, 0], [2, -1, 0]])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], bv, [2, -1, 0]])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], bv])
    S([0, 0, 0], ["start", bv])
    S([0, 0, 0], ["to_wcs", [0, 0, 1], bad])

# nan/inf in transform matrix entries
for bad in BAD:
    m = mat(Matrix44())
    m[5] = bad
    S([0, 0, 0], ["line_to", [1, 0, 0]], ["transform", m])

# nan/inf in flattening distance
for bad in BAD:
    S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", bad, 4])

# --- offset curve points (curve approximation points offset behavior)
# use curves where local-vs-absolute and end-point forcing can differ
S([10, 10, 10], ["curve3_to", [12, 10, 10], [11, 11, 10]], ["approximate", 4])
S([10, 10, 10], ["curve4_to", [13, 10, 10], [11, 11, 10], [12, 9, 10.5]], ["approximate", 7])
S([100, 100, 0], ["curve4_to", [103, 100, 0], [101, 101, 0], [102, 99, 0]], ["flattening", 0.01, 4])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["curve4_to", [4, 0, 0], [2, 1, 0], [3, -1, 0]], ["curve3_to", [6, 0, 0], [5, 1, 0]], ["approximate", 9])
S([1e6, 1e6, 1e6], ["curve3_to", [1e6 + 2, 1e6, 1e6], [1e6 + 1, 1e6 + 1, 1e6]], ["approximate", 8])
S([1e-6, 1e-6, 0], ["curve4_to", [1e-6 + 3, 1e-6, 0], [1e-6 + 1, 1e-6 + 1, 0], [1e-6 + 2, 1e-6 - 1, 0]], ["flattening", 1e-9, 4])

rng = random.Random(0x5E3D)


def rvec(rng):
    return [rng.uniform(-50, 50), rng.uniform(-50, 50), rng.uniform(-5, 5)]


def rbad(rng):
    bad = rng.choice(BAD)
    v = rvec(rng)
    v[rng.randrange(3)] = bad
    return v


# deterministic random scripts covering all rules
for i in range(180):
    start = rvec(rng) if i % 7 else [0.0, 0.0, 0.0]
    ops = []
    # build a path with mixed commands
    ncmd = 1 + (i % 6)
    for j in range(ncmd):
        kind = (i + j) % 5
        if kind == 0:
            ops.append(["line_to", rvec(rng)])
        elif kind == 1:
            ops.append(["curve3_to", rvec(rng), rvec(rng)])
        elif kind == 2:
            ops.append(["curve4_to", rvec(rng), rvec(rng), rvec(rng)])
        elif kind == 3:
            ops.append(["move_to", rvec(rng)])
        else:
            ops.append(["line_to", rvec(rng)])
            ops.append(["close_sub_path"])
    # exercise transforms/reverse/subpaths/approx/flatten
    if i % 3 == 0:
        ops.append(["transform", mat(Matrix44.scale(rng.uniform(0.5, 2.0), rng.uniform(0.5, 2.0), 1.0))])
    if i % 4 == 0:
        ops.append(["reversed"])
    if i % 5 == 0:
        ops.append(["close"])
    ops.append(["approximate", 1 + (i % 12)])
    ops.append(["flattening", 0.05 + (i % 5) * 0.01, 2 + (i % 5)])
    ops.append(["sub_paths"])
    case("path", start, ops)

# random error cases: bad segments / bad distance
for i in range(60):
    start = rvec(rng)
    bad_seg = rng.choice([0, -1, -3, 1_000_001, 10_000_000])
    bad_dist = rng.choice([0.0, -0.1, -10.0, float('inf'), float('-inf'), float('nan')])
    if i % 2 == 0:
        case("path", start, [["curve3_to", rvec(rng), rvec(rng)], ["approximate", bad_seg]])
    else:
        # distance bad as token string when nan/inf
        d = enc_tok(bad_dist) if isinstance(bad_dist, float) and (math.isnan(bad_dist) or math.isinf(bad_dist)) else bad_dist
        case("path", start, [["curve4_to", rvec(rng), rvec(rng), rvec(rng)], ["flattening", d, 4]])

# random nan/inf vertex cases
for i in range(80):
    start = rvec(rng)
    bv = rbad(rng)
    kind = i % 8
    if kind == 0:
        case("path", bv, [["line_to", rvec(rng)]])
    elif kind == 1:
        case("path", start, [["line_to", bv]])
    elif kind == 2:
        case("path", start, [["move_to", bv]])
    elif kind == 3:
        case("path", start, [["curve3_to", bv, rvec(rng)]])
    elif kind == 4:
        case("path", start, [["curve3_to", rvec(rng), bv]])
    elif kind == 5:
        case("path", start, [["curve4_to", bv, rvec(rng), rvec(rng)]])
    elif kind == 6:
        case("path", start, [["curve4_to", rvec(rng), bv, rvec(rng)]])
    else:
        case("path", start, [["curve4_to", rvec(rng), rvec(rng), bv]])


def test_path_upstream_matches_python(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
