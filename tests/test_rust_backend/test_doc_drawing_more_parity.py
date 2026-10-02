# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_422 `test_min_r12_entity_section` and removing (non-)existing
layers beyond the cases of test_doc_drawing_object_parity.py: R2000 / R12
variants, case-insensitive names, double removal, ENTITIES section size of the
minimal R12 document and of fresh documents."""

from __future__ import annotations

import ezdxf

from ._bridge import assert_parity
from .test_doc_drawing_object_parity import MINIMALISTIC_DXF12, TEST_HEADER, lay, oracle, s


def remove_steps():
    return [
        lay("table_remove", "TEST_LAYER_NOT_EXISTS"),
        lay("table_new", "TEST_NEW_LAYER_2"),
        lay("table_has", "test_new_layer_2"),
        lay("table_remove", "test_new_layer_2"),
        lay("table_has", "TEST_NEW_LAYER_2"),
        lay("table_remove", "TEST_NEW_LAYER_2"),
        lay("table_new", "TEST_NEW_LAYER_2"),
        lay("table_remove", "TEST_NEW_LAYER_2"),
        lay("table_has", "TEST_NEW_LAYER_2"),
        lay("table_get", "TEST_NEW_LAYER_2"),
        s("table_len", table="layers"),
    ]


CASES = {
    "remove_r12": ({"new": "AC1009"}, remove_steps()),
    "remove_r2000": ({"new": "AC1015"}, remove_steps()),
    "remove_r2018": ({"new": "AC1032"}, remove_steps()),
    "remove_loaded_r12": ({"tags": MINIMALISTIC_DXF12}, remove_steps()),
    "min_r12_entities": (
        {"tags": MINIMALISTIC_DXF12},
        [s("entities_len"), s("msp_add_line", a=[0, 0], b=[1, 1]), s("entities_len"), s("blocks_len")],
    ),
    "min_r12_header_tables": (
        {"tags": MINIMALISTIC_DXF12},
        [
            s("table_len", table="layers"),
            s("table_len", table="styles"),
            s("table_len", table="linetypes"),
            s("table_has", table="linetypes", name="CONTINUOUS"),
            s("table_has", table="linetypes", name="BYLAYER"),
            s("table_has", table="linetypes", name="bylock"),
            s("table_has", table="styles", name="standard"),
            s("blocks_has", name="*model_space"),
            s("blocks_has", name="*PAPER_SPACE"),
        ],
    ),
    "header_r12_entities": ({"tags": TEST_HEADER}, [s("entities_len"), s("blocks_len"), s("table_len", table="layers")]),
    "new_r12_entities": ({"new": "AC1009"}, [s("entities_len"), s("blocks_len")]),
    "new_r2000_entities": ({"new": "AC1015"}, [s("entities_len"), s("blocks_len")]),
}


def make_cases():
    return [{"id": k, "init": init, "steps": steps} for k, (init, steps) in CASES.items()]


def test_422_drawing_more(tmp_path, monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", False)
    assert_parity(make_cases(), oracle(tmp_path), tmp_path, pkg="dxf-doc", bin="drawing_obj_runner")
