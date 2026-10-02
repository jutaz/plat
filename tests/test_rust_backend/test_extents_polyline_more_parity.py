# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: bbox / disassemble of wide 2D POLYLINE (TraceBuilder) and
polyface / polymesh POLYLINE (MeshVertexMerger.from_polyface). Python is the
oracle; the Rust side is `extents_runner`."""
from __future__ import annotations

import pytest

from ._bridge import assert_parity
from .test_extents_all_parity import cases_for, ent, expected, vtx

PF_POINTS = [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 1], [2, 5, 2]]


def pf_vertex(loc):
    return vtx(loc, flags=192)


def pf_face(*idx):
    return vtx([0, 0, 0], flags=128, **{f"vtx{i}": v for i, v in enumerate(idx)})


def wide(attribs, verts):
    return ent("POLYLINE", {"flags": 0, **attribs}, vertices=verts)


SPECS = {
    "wide_vertex": wide({}, [vtx([0, 0, 0], start_width=0.5, end_width=0.5), vtx([4, 0, 0]), vtx([4, 3, 0])]),
    "wide_default": wide(
        {"default_start_width": 0.4, "default_end_width": 0.2},
        [vtx([0, 0, 0]), vtx([4, 0, 0]), vtx([4, 3, 0]), vtx([0, 3, 0])],
    ),
    "wide_closed": wide(
        {"flags": 1, "default_start_width": 0.3, "default_end_width": 0.3},
        [vtx([0, 0, 0]), vtx([4, 0, 0]), vtx([4, 3, 0]), vtx([0, 3, 0])],
    ),
    "wide_bulge": wide(
        {"default_start_width": 0.3, "default_end_width": 0.3},
        [vtx([0, 0, 0], 0.5), vtx([4, 0, 0]), vtx([4, 3, 0], -1), vtx([0, 3, 0])],
    ),
    "wide_bulge_closed": wide(
        {"flags": 1, "default_start_width": 0.2, "default_end_width": 0.4},
        [vtx([0, 0, 0], 0.5), vtx([4, 0, 0]), vtx([4, 3, 0], 0.3), vtx([0, 3, 0], -0.4)],
    ),
    "wide_ext_elev": wide(
        {"elevation": [0, 0, 2], "extrusion": [1, 1, 1], "default_start_width": 0.5, "default_end_width": 0.5},
        [vtx([0, 0, 2]), vtx([4, 0, 2]), vtx([4, 3, 2])],
    ),
    "wide_neg_ext": wide(
        {"elevation": [0, 0, 3], "extrusion": [0, 0, -1], "default_start_width": 0.5, "default_end_width": 0.5},
        [vtx([0, 0, 3]), vtx([4, 0, 3]), vtx([4, 3, 3], 0.5)],
    ),
    "wide_spline_frame_skipped": wide(
        {"default_start_width": 0.5, "default_end_width": 0.5},
        [vtx([0, 0, 0]), vtx([2, 9, 0], flags=16), vtx([4, 0, 0], flags=1), vtx([4, 3, 0])],
    ),
    "wide_empty": wide({"default_start_width": 0.5}, []),
    "wide_empty_closed": wide({"flags": 1, "default_start_width": 0.5}, []),
    "wide_single": wide({"default_start_width": 0.5}, [vtx([1, 1, 0])]),
    "polyface": ent(
        "POLYLINE",
        {"flags": 64, "m_count": 5, "n_count": 2},
        vertices=[pf_vertex(p) for p in PF_POINTS] + [pf_face(1, 2, 3, 4), pf_face(-2, 3, 5)],
    ),
    "polyface_shared_merge": ent(
        "POLYLINE",
        {"flags": 64},
        vertices=[pf_vertex([0, 0, 0]), pf_vertex([1, 0, 0]), pf_vertex([1, 1e-9, 0]), pf_vertex([1, 1, 0]),
                  pf_face(1, 2, 4), pf_face(1, 3, 4)],
    ),
    "polyface_no_faces": ent("POLYLINE", {"flags": 64}, vertices=[pf_vertex(p) for p in PF_POINTS]),
    "polyface_empty": ent("POLYLINE", {"flags": 64}, vertices=[]),
    "polyface_bad_index": ent(
        "POLYLINE", {"flags": 64}, vertices=[pf_vertex(p) for p in PF_POINTS[:3]] + [pf_face(1, 2, 9)]
    ),
    "polymesh": ent(
        "POLYLINE",
        {"flags": 16, "m_count": 3, "n_count": 3},
        vertices=[vtx([x, y, (x * y) % 3], flags=64) for x in range(3) for y in range(3)],
    ),
    "polymesh_2x3": ent(
        "POLYLINE",
        {"flags": 16, "m_count": 2, "n_count": 3},
        vertices=[vtx([x, y * 2, x + y], flags=64) for x in range(2) for y in range(3)],
    ),
    "polymesh_too_few_vertices": ent(
        "POLYLINE", {"flags": 16, "m_count": 3, "n_count": 3}, vertices=[vtx([0, 0, 0], flags=64)] * 4
    ),
    "polymesh_degenerate": ent("POLYLINE", {"flags": 16, "m_count": 1, "n_count": 4}, vertices=[vtx([0, 0, 0], flags=64)] * 4),
    "polymesh_zero_counts": ent("POLYLINE", {"flags": 16}, vertices=[vtx([0, 0, 0], flags=64)]),
}
SINGLES = {k: [v] for k, v in SPECS.items()}


def run(tmp_path, cases):
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="extents_runner")


@pytest.mark.parametrize("fast", [False, True])
@pytest.mark.parametrize("ty", ["extents", "multi_flat", "multi_recursive"])
def test_bbox(tmp_path, ty, fast):
    run(tmp_path, cases_for(ty, SINGLES, fast=fast))


def test_primitive(tmp_path):
    run(tmp_path, cases_for("primitive", SINGLES))


@pytest.mark.parametrize("ty", ["to_vertices", "to_control_vertices", "to_paths"])
def test_disassemble_streams(tmp_path, ty):
    run(tmp_path, cases_for(ty, SINGLES))
