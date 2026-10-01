# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons.binpacking against Rust (mirrors 816).

Packers are stateful, so cases are op-scripts (first error aborts the script).
Scripts without an explicit ("seed", n) op run under random.seed(0) on both sides.
`export_dxf` needs a layout and render.forms: not ported.
"""

from __future__ import annotations

import random

from ezdxf.addons import binpacking as bp
from ezdxf.math import Matrix44

from ._bridge import assert_parity

CASES: list[dict] = []


def script(*ops) -> None:
    CASES.append({"id": f"script:{len(CASES)}", "fn": "bp_script", "args": [list(ops)]})


def matrix(dims, pos, rot, flat=False) -> None:
    CASES.append({"id": f"matrix:{len(CASES)}", "fn": "item_matrix", "args": [dims, pos, rot, flat]})


SMALL_ENVELOPE = ["small-envelope", 11.5, 6.125, 0.25, 10]
LARGE_ENVELOPE = ["large-envelope", 15.0, 12.0, 0.75, 15]
SMALL_BOX = ["small-box", 8.625, 5.375, 1.625, 70.0]
MEDIUM_BOX = ["medium-box", 11.0, 8.5, 5.5, 70.0]
MEDIUM_BOX2 = ["medium-box-2", 13.625, 11.875, 3.375, 70.0]
LARGE_BOX = ["large-box", 12.0, 12.0, 5.5, 70.0]
LARGE_BOX2 = ["large-box-2", 23.6875, 11.75, 3.0, 70.0]
ALL_BINS = [SMALL_ENVELOPE, LARGE_ENVELOPE, SMALL_BOX, MEDIUM_BOX, MEDIUM_BOX2, LARGE_BOX, LARGE_BOX2]
STRATEGIES = ["SMALLER_FIRST", "BIGGER_FIRST", "SHUFFLE"]

POWDER = (
    [[f"50g [powder {i}]", 3.9370, 1.9685, 1.9685, i] for i in (1, 2, 3)]
    + [[f"250g [powder {i}]", 7.8740, 3.9370, 1.9685, i] for i in range(4, 10)]
)


def powder_ops(p=0):
    return [["add_item", p, it] for it in POWDER]


# --- upstream test_816_bin_packing.py -------------------------------------
script(["packer", False], ["add_bin", 0, ["B0", 1, 1, 1]], ["add_item", 0, ["I0", 1, 1, 1, 1]],
       ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
for _dims in ((3, 1, 1), (1, 3, 1), (1, 1, 3)):
    script(["packer", False], ["add_bin", 0, ["B0", *_dims]],
           *[["add_item", 0, [f"I{i}", 1, 1, 1, 1]] for i in range(max(_dims))],
           ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
script(["packer", False], ["add_bin", 0, ["B0", 3, 3, 1]], ["add_item", 0, ["I0", 1, 1, 1, 1]],
       ["add_item", 0, ["I1", 2, 1, 1, 1]], ["add_item", 0, ["I2", 3, 1, 1, 1]],
       ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
script(["packer", False], ["stats", 0], ["dump", 0])
script(["packer", True], ["stats", 0], ["dump", 0])
script(["packer", False], ["add_bin", 0, ["box", 1, 1, 1]], ["stats", 0], ["dump", 0])
script(["packer", False], ["add_bin", 0, ["box", 0, 2, 3]])
script(["packer", False], ["add_bin", 0, ["box", 1, 0, 3]])
script(["packer", False], ["add_bin", 0, ["box", 1, 2, 0]])
script(["packer", False], ["add_bin", 0, ["box", -1, 2, 3]])
script(["packer", True], ["add_bin", 0, ["env", 0, 2]])
script(["packer", True], ["add_bin", 0, ["env", 2, 0]])
script(["packer", False], ["add_bin", 0, ["box", 1, 2, 3]], ["force_width", 0, 0, 0.0], ["stats", 0], ["dump", 0])

for _b in ALL_BINS:
    for _s in STRATEGIES[:2]:
        script(["packer", False], *powder_ops(), ["add_bin", 0, _b], ["pack", 0, _s], ["stats", 0], ["dump", 0])
for _b in ALL_BINS:
    script(["packer", False], *powder_ops(), ["add_bin", 0, _b], ["pack", 0, "SHUFFLE"], ["stats", 0], ["dump", 0])
    script(["seed", 12345], ["packer", False], *powder_ops(), ["add_bin", 0, _b], ["pack", 0, "SHUFFLE"], ["dump", 0])
script(["packer", False], *powder_ops(), *[["add_bin", 0, b] for b in ALL_BINS], ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
script(["packer", False], *powder_ops(), *[["add_bin", 0, b] for b in ALL_BINS], ["pack", 0, "SMALLER_FIRST"], ["dump", 0])
script(["seed", 7], ["packer", False], *powder_ops(), *[["add_bin", 0, b] for b in ALL_BINS], ["pack", 0, "SHUFFLE"], ["dump", 0])

for _dims, _pos in (([2, 3, 4], [3, 2, 1]),):
    for _rot in ("WHD", "HWD", "HDW", "DHW", "DWH", "WDH"):
        matrix(_dims, _pos, _rot)
        matrix(_dims, _pos, _rot, True)
        matrix([1.5, 0.25, 7.125], [-4.5, 0.1, 9.9], _rot)

# copy semantics
script(["packer", False], *powder_ops(), ["add_bin", 0, LARGE_BOX], ["copy", 0], ["dump", 0], ["dump", 1],
       ["pack", 1, "BIGGER_FIRST"], ["dump", 0], ["dump", 1])
script(["packer", False], *powder_ops(), ["pack", 0, "BIGGER_FIRST"], ["copy", 0])
script(["packer", False], *powder_ops(), ["append_bin", 0, "bin", LARGE_BOX, True], ["copy", 0])
script(["packer", False], *powder_ops(), ["pack", 0, "BIGGER_FIRST"], ["append_bin", 0, "box", LARGE_BOX, False])
script(["packer", False], *powder_ops(), ["append_bin", 0, "bin", LARGE_BOX, True])
script(["packer", False], *powder_ops(), ["append_bin", 0, "bin", LARGE_BOX, False], ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
script(["packer", False], *powder_ops(), ["pack", 0, "BIGGER_FIRST"], ["append_item", 0, ["x", 0, 0, 0]])
script(["packer", False], *powder_ops(), ["append_item", 0, ["x", 0, 0, 0]], ["add_bin", 0, LARGE_BOX],
       ["pack", 0, "BIGGER_FIRST"], ["dump", 0])
script(["packer", True], ["add_bin", 0, ["e", 10, 10]], ["add_item", 0, ["a", 4, 3, 1]], ["copy", 0],
       ["pack", 1, "BIGGER_FIRST"], ["dump", 1])

# shuffle_pack / pack_item_subset
script(["packer", False], *powder_ops(), ["add_bin", 0, LARGE_BOX2], ["shuffle_pack", 0, 2], ["stats", 1], ["dump", 1], ["dump", 0])
for _n in (1, 3, 5, 10):
    script(["seed", _n], ["packer", False], *powder_ops(), ["add_bin", 0, MEDIUM_BOX2], ["shuffle_pack", 0, _n],
           ["stats", 1], ["dump", 1])
script(["packer", False], *powder_ops(), ["shuffle_pack", 0, 0])
script(["packer", False], *powder_ops(), ["shuffle_pack", 0, -3])
script(["packer", False], *powder_ops(), ["add_bin", 0, SMALL_BOX], ["shuffle_pack", 0, 3], ["same", 1, 0])
script(["packer", False], *powder_ops(), ["pack", 0, "BIGGER_FIRST"], ["shuffle_pack", 0, 2])
script(["packer", False], *powder_ops(), ["add_bin", 0, LARGE_BOX], ["subset", 0, [0, 1, 1, 1], "BIGGER_FIRST"],
       ["stats", 0], ["dump", 0])
for _picker in ([], [1], [1] * 9, [1] * 20, [0] * 9, [1, 0, 1, 0, 1, 0, 1, 0, 1], [True, False, True]):
    for _s in STRATEGIES:
        script(["packer", False], *powder_ops(), ["add_bin", 0, MEDIUM_BOX], ["subset", 0, _picker, _s], ["dump", 0])
script(["packer", False], *powder_ops(), ["add_bin", 0, LARGE_BOX], ["pack", 0, "BIGGER_FIRST"],
       ["subset", 0, [1, 1], "BIGGER_FIRST"])

# flat packer
for _s in STRATEGIES:
    script(["packer", True], ["add_bin", 0, ["e1", 20, 10]], ["add_bin", 0, ["e2", 8, 8, 5]],
           *[["add_item", 0, [f"f{i}", 1 + i % 4, 2 + i % 3, i % 5]] for i in range(14)],
           ["pack", 0, _s], ["stats", 0], ["dump", 0])

# --- fuzz ----------------------------------------------------------------
_rng = random.Random(816)
for _ in range(120):
    _flat = _rng.random() < 0.35
    _ops = [["seed", _rng.randint(0, 10**6)], ["packer", _flat]]
    for _i in range(_rng.choice([1, 1, 1, 2, 3])):  # >1 bin often hits the list.remove ValueError quirk
        _dim = [_rng.choice([3, 5.5, 8, 10.25, 12]) for _ in range(2 if _flat else 3)]
        _mw = [] if _rng.random() < 0.5 else [_rng.choice([5, 20, 60.5])]
        _ops.append(["add_bin", 0, [f"b{_i}", *_dim, *_mw]])
    for _i in range(_rng.randint(1, 14)):
        _dim = [_rng.choice([0.5, 1, 1.5, 2, 3.25, 4]) for _ in range(2 if _flat else 3)]
        _ops.append(["add_item", 0, [f"i{_i}", *_dim, _rng.choice([0, 1, 2.5, 7])]])
    _kind = _rng.choice(["pack", "pack", "shuffle", "subset"])
    _p = 0
    if _kind == "pack":
        _ops.append(["pack", 0, _rng.choice(STRATEGIES)])
    elif _kind == "shuffle":
        _ops.append(["shuffle_pack", 0, _rng.randint(1, 6)])
        _p = 1
    else:
        _ops.append(["subset", 0, [_rng.random() < 0.6 for _ in range(_rng.randint(0, 16))], _rng.choice(STRATEGIES)])
    _ops += [["stats", _p], ["dump", _p]]
    script(*_ops)


# --- oracle driver ---------------------------------------------------------
def _f(v):
    return float(v)


def _item_json(i: bp.Item):
    return [i.payload, [_f(v) for v in i.position], i.rotation_type.name, [_f(v) for v in i.get_dimension()],
            [_f(v) for v in i.get_transformation()]]


def _bin_json(b: bp.Bin):
    return [b.name, _f(b.width), _f(b.height), _f(b.depth), _f(b.max_weight), _f(b.get_total_weight()),
            _f(b.get_total_volume()), _f(b.get_fill_ratio()), [_item_json(i) for i in b.items]]


def run_script(ops):
    random.seed(0)
    packers: list[bp.AbstractPacker] = []
    out = []
    for op in ops:
        name = op[0]
        if name == "seed":
            random.seed(op[1])
            out.append(None)
        elif name == "packer":
            packers.append(bp.FlatPacker() if op[1] else bp.Packer())
            out.append(len(packers) - 1)
        elif name == "add_bin":
            packers[op[1]].add_bin(*op[2])
            out.append(None)
        elif name == "add_item":
            packers[op[1]].add_item(*op[2])
            out.append(None)
        elif name == "force_width":
            packers[op[1]].bins[op[2]].width = op[3]
            out.append(None)
        elif name == "pack":
            packers[op[1]].pack(bp.PickStrategy[op[2]])
            out.append(None)
        elif name == "copy":
            packers.append(packers[op[1]].copy())
            out.append(len(packers) - 1)
        elif name == "append_bin":
            kind, args, prefill = op[2], op[3], op[4]
            cls = bp.Envelope if packers[op[1]].__class__ is bp.FlatPacker else bp.Box
            b = bp.Bin(*args) if kind == "bin" else cls(*args)
            if prefill:
                b.items.append(bp.Item("dummy", 1, 1, 1))
            packers[op[1]].append_bin(b)
            out.append(None)
        elif name == "append_item":
            packers[op[1]].append_item(bp.Item(*op[2]))
            out.append(None)
        elif name == "shuffle_pack":
            packers.append(bp.shuffle_pack(packers[op[1]], op[2]))
            out.append(len(packers) - 1)
        elif name == "same":
            out.append(packers[op[1]] is packers[op[2]])
        elif name == "subset":
            bp.pack_item_subset(packers[op[1]], op[2], bp.PickStrategy[op[3]])
            out.append(None)
        elif name == "stats":
            p = packers[op[1]]
            out.append([_f(p.get_capacity()), _f(p.get_total_weight()), _f(p.get_total_volume()),
                        _f(p.get_unfitted_volume()), _f(p.get_fill_ratio()), len(p.bins), len(p.items),
                        p.is_packed])
        elif name == "dump":
            p = packers[op[1]]
            out.append([[_bin_json(b) for b in p.bins], [i.payload for i in p.items], p.is_packed])
        else:
            raise AssertionError(name)
    return out


def python_expected(c: dict):
    try:
        if c["fn"] == "bp_script":
            return run_script(c["args"][0])
        dims, pos, rot, flat = c["args"]
        i = bp.FlatItem("x", dims[0], dims[1]) if flat else bp.Item("x", *dims)
        i.position = tuple(pos)
        i.rotation_type = bp.RotationType[rot]
        m: Matrix44 = i.get_transformation()
        return [_f(v) for v in m]
    except (ValueError, TypeError, AssertionError, ZeroDivisionError, IndexError) as e:
        return {"error": type(e).__name__}


def test_binpacking_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
