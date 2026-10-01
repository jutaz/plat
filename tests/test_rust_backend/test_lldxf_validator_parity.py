# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: lldxf.validator predicates/fixers against Rust (dxf-lldxf).

Mirrors test_020_validators_and_fixer (the Layer-entity independent parts plus
`entities.layer` color/lineweight helpers, which are pure functions).
`entity_structure_validator` is already covered by test_validate_parity.py.
Python is the oracle; errors cross as {"error": <ExceptionTypeName>}.
"""

from __future__ import annotations

from ezdxf.entities import layer as L
from ezdxf.lldxf import validator as V

from ._lldxf import check, new_cases

CASES, case = new_cases()

NAMES = [
    "Layer Layer", "Layer/", "Layer=", "Layer;", "Layer:", "Layer<", "Layer>",
    "Layer`", "\\Layer`", '"Layer"', "*Layer", "*", "L*ayer", "Layer*",
    "tschüss mit \\U+00FC", "\\M+5D7DF\\M+5CFDF\\M+5BCDC", "Layer|Layer",
    "*adsk_xyz", "*ADSK_xyz", "ADSK_xyz*", "", "**", "*a*", "*Active",
    "*ACTIVE", "*active", "*Model_Space", "A?B", "a\\b", "\\U+", "\\M+x",
    "\\U+*", "straße", "İstanbul", "ΑΣ", "a,b", "a'b", "a.b", "[x]",
]
BAD_TYPES = [None, 5, 2.5, True, [], ["a"]]

for fn in ("is_valid_table_name", "is_valid_layer_name", "is_adsk_special_layer",
           "is_valid_block_name", "is_valid_vport_name"):
    for n in NAMES + BAD_TYPES:
        case(fn, n)
for n in NAMES + BAD_TYPES:
    case("make_table_key", n)

NUMS = [-300, -257, -256, -255, -4, -3, -2, -1, 0, 1, 2, 3, 5, 7, 9, 10, 13, 211,
        212, 255, 256, 257, 258, 0.0, 5.0, 10.0, 211.0, 0.5, -0.5, 1e-9, -1e-9,
        1e-12, -1e-12, 1e-13, 4.0, 4.01, 0.24, 0.25, 6, True, False, 2**40,
        1e300, -1e300]
ODD = [None, "A", "", [1], [], "5"]

for fn in ("is_valid_lineweight", "fix_lineweight", "is_valid_aci_color",
           "is_not_zero", "is_not_negative", "is_positive", "is_greater_zero",
           "is_greater_or_equal_zero", "is_integer_bool", "fix_integer_bool",
           "is_transparency", "is_handle", "is_valid_layer_color_index",
           "fix_layer_color", "is_valid_layer_lineweight", "fix_layer_lineweight"):
    for v in NUMS + ODD:
        case(fn, v)

for v in [0x02000000, 0x0200007F, 0x020000FF, 0x01000000, 0, 127, 255, 0x01000001,
          -1, 0x03000000, 2**33 | 0x02000000, 0x02000000 + 0.0]:
    case("is_transparency", v)
for v in ["0", "100", "FEFE", "xyz", "0x1f", " 1f ", "1_0", "_1", "1_", "1__0",
          "-1", "+a", "- 1", "", "0x", "0x_1f", "-0x1f", "0X1F", "1 f", "g",
          "\t12\n", "\u00a012", "١٢", "ff" * 10, 0x200000, None, 1.5]:
    case("is_handle", v)

for rgb in [[0, 0, 0], [255, 255, 255], [0, 0], [0, 0, 0, 0], [0], [], [-1, 0, 0],
            [256, 0, 0], ["0", 0, 0], [0.0, 0, 0], [True, False, 255], None, 1,
            1.0, "1", "123", "abc", [None, 0, 0], [[0], 0, 0], [1, 2, 3.5]]:
    case("is_valid_rgb", rgb)

for start, end in [(1, 10), (0, 6), (-5, 5), (3, 3), (5, 2)]:
    for v in [-6, -5, -1, 0, 1, 2, 3, 4, 5, 6, 9, 10, 11, 0.5, 5.5, 9.99, 10.0,
              True, None, "a", [1]]:
        case("is_in_integer_range", start, end, v)
        case("fit_into_integer_range", start, end, v)
for start, end in [(1, 10), (0.25, 4.0), (-1.5, 1.5), (2.0, 2.0), (3, 1)]:
    for v in [-2, 0, 0.24, 0.25, 0.5, 1, 1.5, 2, 3, 4.0, 4.01, 9, 10, 10.5, 1e300,
              True, None, "a", [1]]:
        case("is_in_float_range", start, end, v)
        case("fit_into_float_range", start, end, v)

for v in [[0, 0, 1], [0, 1, 0], [1, 0, 0], [0, 0, 0], [0, 0], [1, 1], [1e-12, 0, 0],
          [2e-12, 0, 0], [1e-13, -1e-13, 1e-13], [0, 0, 1e-9], [-1, 2, 3.5],
          [0.0, -0.0, 0.0], [1e300, 0, 0]]:
    case("is_not_null_vector", v)

for mask in (3, 0, 1, 0xFF, -1, 0b1010):
    for v in [0, 1, 2, 3, 4, 5, 7, 8, 255, 256, -1, True, 2**40, 1.0, None, "a"]:
        case("is_valid_bitmask", mask, v)
        case("fix_bitmask", mask, v)

for values in ([1, 3, 5], [], [0], [1.0, "a"], [None]):
    for v in [0, 1, 2, 3, 5, 1.0, 3.0, True, False, None, "a", "", [1], 4]:
        case("is_one_of", values, v)

TEXTS = ["test\ntext\r", "test\r\ntext", "testtext^", "test\ntext^", "test\ntext^\r",
         "", "plain", "^", "^^", "a^b", "a^b^", "x\n", "\r", "^\n^", "ä^", "A B"]
for fn in ("is_valid_one_line_text", "fix_one_line_text", "is_valid_attrib_tag",
           "fix_attrib_tag"):
    for t in TEXTS + [None, 5, ["a"]]:
        case(fn, t)

TABLE = {
    "is_valid_table_name": V.is_valid_table_name,
    "is_valid_layer_name": V.is_valid_layer_name,
    "is_adsk_special_layer": V.is_adsk_special_layer,
    "is_valid_block_name": V.is_valid_block_name,
    "is_valid_vport_name": V.is_valid_vport_name,
    "make_table_key": V.make_table_key,
    "is_valid_lineweight": V.is_valid_lineweight,
    "fix_lineweight": V.fix_lineweight,
    "is_valid_aci_color": V.is_valid_aci_color,
    "is_valid_rgb": V.is_valid_rgb,
    "is_not_zero": V.is_not_zero,
    "is_not_negative": V.is_not_negative,
    "is_greater_or_equal_zero": V.is_greater_or_equal_zero,
    "is_positive": V.is_positive,
    "is_greater_zero": V.is_greater_zero,
    "is_integer_bool": V.is_integer_bool,
    "fix_integer_bool": V.fix_integer_bool,
    "is_transparency": V.is_transparency,
    "is_handle": V.is_handle,
    "is_not_null_vector": V.is_not_null_vector,
    "is_valid_one_line_text": V.is_valid_one_line_text,
    "fix_one_line_text": V.fix_one_line_text,
    "is_valid_attrib_tag": V.is_valid_attrib_tag,
    "fix_attrib_tag": V.fix_attrib_tag,
    "is_valid_layer_color_index": L.is_valid_layer_color_index,
    "fix_layer_color": L.fix_layer_color,
    "is_valid_layer_lineweight": L.is_valid_layer_lineweight,
    "fix_layer_lineweight": L.fix_layer_lineweight,
    "is_in_integer_range": lambda s, e, v: V.is_in_integer_range(s, e)(v),
    "fit_into_integer_range": lambda s, e, v: V.fit_into_integer_range(s, e)(v),
    "is_in_float_range": lambda s, e, v: V.is_in_float_range(s, e)(v),
    "fit_into_float_range": lambda s, e, v: V.fit_into_float_range(s, e)(v),
    "is_valid_bitmask": lambda m, v: V.is_valid_bitmask(m)(v),
    "fix_bitmask": lambda m, v: V.fix_bitmask(m)(v),
    "is_one_of": lambda values, v: V.is_one_of(set(values))(v),
}


def test_lldxf_validator_matches_python(tmp_path):
    check(CASES, TABLE, tmp_path)
