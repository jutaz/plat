# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity gap closers: ClippingPortal.foreach_stage callables, AcisCache counters,
`body_from_mesh` of an empty mesh.

`foreach_stage(command)` takes a callable. Callables cross the bridge as a named
registry: `["all"]` visits every stage, `["stop_at", n]` returns False on the n-th
visit, `["probe", [x, y]]` clips a probe point by each stage's shape and stops
when the point is clipped away. Each visit is reported as
`[shape type, transform | None, probe result | None]`, so stage order, shape
identity and transforms are all observable.
"""

from __future__ import annotations

from ezdxf.acis.cache import AcisCache
from ezdxf.math import Matrix44, Vec2

from ._bridge import assert_parity
from .test_acis_mesh_parity import CACHE_ITEMS, expected_mesh, py_data
from .test_clipping_portal_parity import (
    CONCAVE_C, CONVEX_HEX, CONVEX_TRI, INV_SQ, RECT2, RECT_FLOAT, ROT, ST, T, make_shape,
)
from .test_npshapes_parity import v2

CLIP = "dxf-shapes", "shapes_runner"
ACIS = "dxf-acis", "acis_runner"

STACKS = [
    [],
    [[RECT2, None]],
    [[RECT2, T], [CONVEX_HEX, ST]],
    [[RECT_FLOAT, T], [CONVEX_TRI, ROT], [CONCAVE_C, None], [INV_SQ, ST]],
    [[CONVEX_HEX, None], [RECT2, None], [CONVEX_TRI, T]],
]
CALLABLES = [["all"], ["stop_at", 1], ["stop_at", 2], ["stop_at", 9], ["probe", [0.5, 0.5]],
             ["probe", [-1.2, 0.3]], ["probe", [9, 9]]]


def run_callable(portal, spec):
    visits = []

    def command(stage):
        probe = None
        if spec[0] == "probe":
            probe = stage.portal.clip_point(Vec2(*spec[1]))
        visits.append([type(stage.portal).__name__,
                       None if stage.transform is None else list(stage.transform),
                       None if probe is None else v2(probe)])
        if spec[0] == "all":
            return True
        if spec[0] == "stop_at":
            return len(visits) < spec[1]
        return probe is not None

    portal.foreach_stage(command)
    return visits


def portal_expected(case):
    from ezdxf.tools.clipping_portal import ClippingPortal

    out = []
    for stack, spec in case["args"]:
        portal = ClippingPortal()
        for shape, tf in stack:
            portal.push(make_shape(shape), None if tf is None else Matrix44(tf))
        out.append(run_callable(portal, spec))
    return out


def test_foreach_stage_callables(tmp_path):
    cases = [{"id": f"fe:{i}:{j}", "fn": "portal",
              "args": [[["push", shape, tf] for shape, tf in stack] + [["foreach_stage", c]]]}
             for i, stack in enumerate(STACKS) for j, c in enumerate(CALLABLES)]

    def expected(case):
        ops = case["args"][0]
        stack = [[o[1], o[2]] for o in ops[:-1]]
        portal = __import__("ezdxf.tools.clipping_portal", fromlist=["x"]).ClippingPortal()
        for shape, tf in stack:
            portal.push(make_shape(shape), None if tf is None else Matrix44(tf))
        return [None] * len(stack) + [run_callable(portal, ops[-1][1])]

    assert_parity(cases, expected, tmp_path, *CLIP)


def test_foreach_stage_is_not_vacuous():
    portal = __import__("ezdxf.tools.clipping_portal", fromlist=["x"]).ClippingPortal()
    for shape, tf in STACKS[3]:
        portal.push(make_shape(shape), None if tf is None else Matrix44(tf))
    assert len(run_callable(portal, ["all"])) == 4
    assert len(run_callable(portal, ["stop_at", 2])) == 2


COUNTER_STEPS = [
    ["sat_str", "sat_str", "sat_list", "sat_tuple"],
    ["empty_list", "empty_str", "empty_bytes"],
    ["sab_bytes", "sab_bytearray", "prism", "sat_str", "prism"],
    [],
]


def test_cache_counters(tmp_path):
    cases = [{"id": f"cnt:{i}", "fn": "cache_counters",
              "args": [{"steps": [CACHE_ITEMS[k] for k in steps]}]}
             for i, steps in enumerate(COUNTER_STEPS)]

    def expected(case):
        cache = AcisCache()
        for item in case["args"][0]["steps"]:
            cache.get_bodies(py_data(item))
        return [cache.hits, cache.misses]

    assert_parity(cases, expected, tmp_path, *ACIS)


def test_body_from_empty_mesh(tmp_path):
    cases = [{"id": "empty", "fn": "mesh_case", "args": [{"vertices": [], "faces": []}]}]
    def expected(case):
        want = expected_mesh(case["args"][0])
        # JSON has no NaN: the oracle's NaN translation (empty bbox centre) crosses as null
        want["transform"] = [None if x != x else x for x in want["transform"]]
        return want

    assert_parity(cases, expected, tmp_path, *ACIS)
