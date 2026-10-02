# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: render leftovers.

* test_702 `forms._intersection_profiles` (private, exposed via render_runner)
* test_712 `TestDetectCloserDefpoints` (`detect_closer_defpoint`)
* test_811a `test_insert_*clipping*`: the push/pop call counts of the
  clipping pipeline (the frontend runner reports them for `count_clips`
  scenes), on top of the final stack depth compared elsewhere.
* test_715 `TestHatchBaseLine`: the exact error subclass names
  (`HatchLineDirectionError`, `DenseHatchingLinesError`).

Python is the oracle.
"""

from __future__ import annotations

import copy
import json

import pytest

from ezdxf.math import Vec2, Vec3
from ezdxf.render import forms, hatching
from ezdxf.addons.drawing.pipeline import RenderPipeline2d

from ._bridge import assert_parity
from . import test_drawing_frontend_draw_parity as fd

# ---------------------------------------------------------------- 702

P0 = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
P1 = [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)]
P2 = [(0, 0, 1), (0, 0, 2), (0, 1, 2), (0, 1, 1)]
P3 = [(-1, 0, 1), (-1, 0, 2), (-1, 1, 2), (-1, 1, 1)]
P4 = [(0, 0, 2), (1, 0, 2), (1, 1, 2), (0, 1, 2)]

FORMS = [
    {"id": "ip:0", "fn": "intersection_profiles", "args": [[P0, P2], [P1, P3]]},
    {"id": "ip:1", "fn": "intersection_profiles", "args": [[P0, P4], [P1, P1]]},  # parallel rays
    {"id": "ip:2", "fn": "intersection_profiles", "args": [[P0, P2, P4], [P1, P3, P0]]},
    {"id": "ip:3", "fn": "intersection_profiles", "args": [[P0], [P1]]},
    {"id": "ip:4", "fn": "intersection_profiles", "args": [[], []]},
]


def forms_expected(c):
    try:
        s, e = c["args"]
        conv = lambda ps: [Vec3.list(p) for p in ps]
        out = forms._intersection_profiles(conv(s), conv(e))
        return [[[v.x, v.y, v.z] for v in p] for p in out]
    except Exception as ex:
        return {"error": type(ex).__name__}


def test_intersection_profiles(tmp_path):
    assert_parity(FORMS, forms_expected, tmp_path, "dxf-render", "render_runner")


# ---------------------------------------------------------------- 712

DIRS = [(1, 0), (0, 1), (-1, 0), (0, -1), (2, -1)]
OFFS = [(0, 0), (1, -1), (-2, 3), (2, -4), (20, 45)]
BASES = [0, 0.5, 1.0, 1.5, 2.0, -0.5, -1.0, -100.0, 3.0, 7.5]
DEFS = []
for d, o in zip(DIRS, OFFS):
    for b in BASES:
        for p1, p2 in (((0, 0), (2, 0)), ((0, 0), (0, 2)), ((1, 1), (1, 1)), ((3, 0), (1, 0))):
            DEFS.append(
                {
                    "id": f"dc:{len(DEFS)}",
                    "fn": "detect_closer_defpoint",
                    "args": [list(d), [b * d[0] + o[0], b * d[1] + o[1]], [p1[0], p1[1]], [p2[0], p2[1]]],
                }
            )


def defs_expected(c):
    from ezdxf.render.dim_curved import detect_closer_defpoint

    a = c["args"]
    r = detect_closer_defpoint(Vec2(a[0]), Vec2(a[1]), Vec2(a[2]), Vec2(a[3]))
    return [r.x, r.y]


def test_detect_closer_defpoint(tmp_path):
    assert_parity(DEFS, defs_expected, tmp_path, "dxf-dimrender", "dimrender_runner")


# ---------------------------------------------------------------- 811a

_COUNTS = {"push": 0, "pop": 0}
_orig_push = RenderPipeline2d.push_clipping_shape
_orig_pop = RenderPipeline2d.pop_clipping_shape


def _push(self, shape, transform):
    _COUNTS["push"] += 1
    _orig_push(self, shape, transform)


def _pop(self):
    _COUNTS["pop"] += 1
    _orig_pop(self)


n0 = len(fd.CASES)
_BLK = {"C1": [fd.line((0, 0), (10, 10))], "C2": [fd.insert("C1", (0, 0))]}
for _policy in (2, 0):
    fd.case(
        f"count_clip_frame{_policy}",
        blocks=_BLK,
        header={"$XCLIPFRAME": _policy},
        entities=[fd.insert("C1", (0, 0))],
        clips={0: {"path": [(-1, -1), (2, 2)]}},
    )
fd.case("count_no_clip", blocks=_BLK, entities=[fd.insert("C1", (0, 0))])
fd.case(
    "count_nested_clip",
    blocks=_BLK,
    header={"$XCLIPFRAME": 0},
    entities=[fd.insert("C2", (0, 0))],
    clips={0: {"path": [(-2, -2), (20, 20)]}},
)
CLIP_CASES = [copy.deepcopy(c) for c in fd.CASES[n0:]]
CLIP_PREP = {c["id"]: fd.PREP[c["id"]] for c in CLIP_CASES}
del fd.CASES[n0:]
for _c in CLIP_CASES:
    _c["scene"]["count_clips"] = True


def test_clip_push_pop_counts(tmp_path, monkeypatch):
    monkeypatch.setattr(RenderPipeline2d, "push_clipping_shape", _push)
    monkeypatch.setattr(RenderPipeline2d, "pop_clipping_shape", _pop)
    saved = dict(fd.PREP)
    fd.PREP.update(CLIP_PREP)

    def expected(c):
        _COUNTS.update(push=0, pop=0)
        out = fd.oracle(c["id"])
        out["pushes"], out["pops"] = _COUNTS["push"], _COUNTS["pop"]
        want = {"count_no_clip": 0}.get(c["id"].split(":")[0], 1)
        assert out["pushes"] == out["pops"] == want
        return json.loads(json.dumps(out))

    try:
        assert_parity(CLIP_CASES, expected, tmp_path, fd.PKG, fd.BIN)
    finally:
        fd.PREP.clear()
        fd.PREP.update(saved)
    assert any(_c["id"].startswith("count_clip") for _c in CLIP_CASES)


# ---------------------------------------------------------------- 810

def test_inside_block_reference(tmp_path):
    from . import test_drawing_context_parity as cp

    steps = cp.CASES["block_push_pop"]
    probe = cp.attr("inside_block_reference")
    out = []
    for s in steps:
        out.append(s)
        if s.get("op") in ("push_state", "pop_state"):
            out.append(probe)
    cases = [{"id": "ibr", "version": cp.VERSION, "setup": ["linetypes"], "steps": [*out, probe]}]
    assert_parity(cases, cp.oracle_case, tmp_path, pkg="dxf-drawing", bin="context_runner")


# ---------------------------------------------------------------- 708a

def test_hatch_polyline_path_conversion(tmp_path):
    from . import test_path_hatch_state_parity as hs
    from .test_hatch_doc_parity import new, step

    sq = [[0, 0], [0, 1], [1, 1], [1, 0]]
    bulge = [[0, 0], [1, 0, 0.5], [2, 0], [3, 0]]
    bp = step("boundary_path", path=0)
    cases = {
        "no_bulge_open": [new(), step("polyline_path", vertices=sq, closed=False), bp],
        "no_bulge_closed": [new(), step("polyline_path", vertices=sq, closed=True), bp],
        "bulge_open": [new(), step("polyline_path", vertices=bulge, closed=False), bp],
        "bulge_closed": [new(), step("polyline_path", vertices=bulge, closed=True), bp],
    }
    cs = [{"id": k, "version": "AC1027", "steps": v} for k, v in cases.items()]
    assert_parity(cs, hs.oracle_case, tmp_path, pkg="dxf-doc", bin="hatch_doc_runner")
