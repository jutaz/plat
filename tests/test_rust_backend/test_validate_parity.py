# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: entity structure validation evaluated against Rust.

Mirrors `entity_structure_validator` (`test_015_*`). Python
`ezdxf.lldxf.validator` is the oracle, the `dxf-codec` validate module
recomputes through the JSON bridge. Valid entities cross back as
`[kind, code, value]` triples; broken ones as exception type names.
"""

from __future__ import annotations

from ezdxf import DXFAppDataError, DXFXDataError
from ezdxf.lldxf.tagger import internal_tag_compiler
from ezdxf.lldxf.validator import entity_structure_validator

from ._bridge import assert_parity
from ._tags import freeze_tags

VALID_ENTITY = "0\nLINE\n102\n{APP\n40\n1\n102\n}\n1001\nTEST\n1000\nSTRING\n"
NO_CLOSE = "0\nLINE\n102\n{APP\n40\n1\n1001\nTEST\n1000\nSTRING\n"
NO_OPEN = "0\nLINE\n102\n}\n40\n1\n1001\nTEST\n1000\nSTRING\n"
BAD_STRUCT_TAG = "0\nLINE\n102\nNOPE\n40\n1\n1001\nTEST\n1000\nSTRING\n"
NESTED_APPDATA = "0\nLINE\n102\n{A\n102\n{B\n102\n}\n102\n}\n"
XRECORD_102 = (
    "0\nXRECORD\n5\n4E6F\n102\n{ACAD_REACTORS\n330\n4E50\n102\n}\n"
    "330\n4E50\n100\nAcDbXrecord\n280\n1\n102\n{\n1\nx\n102\n}\n"
)
BAD_XDATA_CODE = "0\nLINE\n40\n1\n1001\nTEST\n1000\nSTRING\n1\nNOPE\n"
UNBALANCED_OPEN = "0\nLINE\n40\n1\n1001\nTEST\n1000\nSTRING\n1002\n{\n1002\n{\n1002\n}\n"
UNBALANCED_CLOSE = "0\nLINE\n40\n1\n1001\nTEST\n1000\nSTRING\n1002\n{\n1002\n}\n1002\n}\n1002\n{\n"
XDATA_THEN_APPDATA = "0\nLINE\n1001\nTEST\n102\n{A\n"
CIVIL3D = (
    "0\nBLOCKBASEPOINTPARAMETER\n5\n4C25\n100\nAcDbBlockParameter\n280\n1\n"
    "1071\n0\n1010\n-3.5\n1020\n-0.5\n1030\n0.0\n"
)
EMBEDDED_AFTER_XDATA = (
    "0\nLINE\n102\n{APP\n40\n1\n102\n}\n1001\nTEST\n1000\nSTRING\n"
    "101\nEmbedded Object\n1\nText\n"
)

def _up015():
    import importlib.util
    from pathlib import Path

    path = Path(__file__).parent.parent / "test_00_dxf_low_level_structs" / "test_015_entity_structure_validator.py"
    spec = importlib.util.spec_from_file_location("_up015", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


UP = _up015()

CASES = [
    {"id": "valid", "ty": "validate", "op": "check", "text": VALID_ENTITY},
    {"id": "no-close", "ty": "validate", "op": "check", "text": NO_CLOSE},
    {"id": "no-open", "ty": "validate", "op": "check", "text": NO_OPEN},
    {"id": "bad-struct-tag", "ty": "validate", "op": "check", "text": BAD_STRUCT_TAG},
    {"id": "nested", "ty": "validate", "op": "check", "text": NESTED_APPDATA},
    {"id": "xrecord", "ty": "validate", "op": "check", "text": XRECORD_102},
    {"id": "bad-xdata-code", "ty": "validate", "op": "check", "text": BAD_XDATA_CODE},
    {"id": "unbalanced-open", "ty": "validate", "op": "check", "text": UNBALANCED_OPEN},
    {"id": "unbalanced-close", "ty": "validate", "op": "check", "text": UNBALANCED_CLOSE},
    {"id": "xdata-then-appdata", "ty": "validate", "op": "check", "text": XDATA_THEN_APPDATA},
    {"id": "civil3d", "ty": "validate", "op": "check", "text": CIVIL3D},
    {"id": "embedded", "ty": "validate", "op": "check", "text": EMBEDDED_AFTER_XDATA},
]
# remaining test_015 fixtures, imported from the upstream module
for _name in (
    "VALID_ENTITY", "INVALID_APPDATA_NO_CLOSING_TAG", "INVALID_APPDATA_NO_OPENING_TAG",
    "INVALID_APPDATA_STRUCTURE_TAG", "XRECORD_WITH_GROUP_CODE_102",
    "XRECORD_APP_DATA_LONG_CLOSING_TAG", "INVALID_XDATA_STRUCTURE_TAG",
    "UNBALANCED_XDATA_LIST_1", "UNBALANCED_XDATA_LIST_2", "INVALID_XDATA_LIST_NESTING",
    "BLOCKBASEPOINTPARAMETER_CVIL_3D_2018", "ENTITY_W_EMBEDDED_OBJECT",
):
    CASES.append({"id": "up015-" + _name, "ty": "validate", "op": "check", "text": getattr(UP, _name)})

PKG = "dxf-codec"
BIN = "codec_runner"


def python_expected(case: dict) -> object:
    """Evaluate one case with the Python oracle (mirrors test_015)."""
    try:
        tags = list(entity_structure_validator(list(internal_tag_compiler(case["text"]))))
        return freeze_tags(tags)
    except (DXFAppDataError, DXFXDataError, ValueError, IndexError) as e:
        return {"error": type(e).__name__}


def test_rust_validate_matches_python_oracle(tmp_path):
    """Every case: Rust output == live Python validator result."""
    assert_parity(CASES, python_expected, tmp_path, PKG, BIN)
