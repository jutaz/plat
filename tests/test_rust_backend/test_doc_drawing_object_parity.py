# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Drawing object + ezdxf metadata (upstream test_422_drawing_object.py,
test_426_ezdxf_metadata.py).

Each case is an op-script replayed on the Python oracle and on the Rust
`drawing_obj::run_case`. Every step yields `{ok: value}` or `{error: Name}`.
Metadata marker values (`startswith(ezdxf.__version__)`) cross as booleans
"non-empty"; Python asserts the version prefix itself in the oracle.

Not ported: test_422 TESTCOPY fixture (unused upstream).
"""

from __future__ import annotations

import ezdxf
from ezdxf import decode_base64
from ezdxf.document import Drawing, CREATED_BY_EZDXF, WRITTEN_BY_EZDXF
from ezdxf.lldxf.tagger import internal_tag_compiler

from ._bridge import assert_parity

MINIMALISTIC_DXF12 = "  0\nSECTION\n  2\nENTITIES\n  0\nENDSEC\n  0\nEOF\n"

TEST_HEADER = """  0
SECTION
  2
HEADER
  9
$ACADVER
  1
AC1009
  9
$DWGCODEPAGE
  3
ANSI_1252
  9
$HANDSEED
  5
FF
  0
ENDSEC
  0
SECTION
  2
ENTITIES
  0
ENDSEC
  0
EOF
"""

TABLES = {
    "layers": "layers",
    "linetypes": "linetypes",
    "styles": "styles",
}


def s(op, **kw):
    return {"op": op, **kw}


def lay(op, name):
    return s(op, table="layers", name=name)


CASES = {
    "dxfversion_from_tags": ({"tags": TEST_HEADER}, [s("dxfversion")]),
    "r12_basic": (
        {"new": "AC1009"},
        [
            s("dxfversion"),
            s("acad_release"),
            lay("table_get", "0"),
            lay("table_get", "TEST_NOT_EXISTING_LAYER"),
            lay("table_new", "TEST_NEW_LAYER"),
            lay("table_new", "0"),
            lay("table_has", "0"),
            lay("table_has", "TEST_LAYER_NOT_EXISTS"),
            lay("table_new", "TEST_NEW_LAYER_2"),
            lay("table_has", "TEST_NEW_LAYER_2"),
            lay("table_remove", "TEST_NEW_LAYER_2"),
            lay("table_has", "TEST_NEW_LAYER_2"),
            lay("table_remove", "TEST_LAYER_NOT_EXISTS"),
            s("units_set", value=6),
            s("header_get", key="$INSUNITS"),
            s("units_set", value=5),
            s("header_get", key="$INSUNITS"),
            s("units_set", value=99),
            s("header_get", key="$INSUNITS"),
        ],
    ),
    "r2000_basic": ({"new": "AC1015"}, [s("dxfversion"), s("acad_release")]),
    "min_r12": (
        {"tags": MINIMALISTIC_DXF12},
        [
            s("header_get", key="$ACADVER"),
            s("header_get", key="$DWGCODEPAGE"),
            s("table_len", table="layers"),
            lay("table_has", "0"),
            lay("table_has", "Defpoints"),
            s("table_len", table="styles"),
            s("table_has", table="styles", name="Standard"),
            s("table_len", table="linetypes"),
            s("table_has", table="linetypes", name="continuous"),
            s("table_has", table="linetypes", name="ByLayer"),
            s("table_has", table="linetypes", name="ByBlock"),
            s("blocks_len"),
            s("blocks_has", name="*Model_Space"),
            s("blocks_has", name="*Paper_Space"),
            s("entities_len"),
        ],
    ),
    "chain_r12": (
        {"new": "AC1009"},
        [
            s("msp_add_line", a=[0, 0], b=[1, 1]),
            s("block_new", name="TEST_CHAIN"),
            s("block_add_line", name="TEST_CHAIN", a=[0, 0], b=[1, 1]),
            s("chain_handles"),
        ],
    ),
    "chain_r2000": (
        {"new": "AC1015"},
        [
            s("msp_add_line", a=[0, 0], b=[1, 1]),
            s("block_new", name="TEST_CHAIN"),
            s("block_add_line", name="TEST_CHAIN", a=[0, 0], b=[1, 1]),
            s("chain_handles"),
        ],
    ),
    "base64_r12": ({"new": "AC1009"}, [s("encode_base64")]),
    "base64_r2000": ({"new": "AC1015"}, [s("encode_base64")]),
}

CUSTOM = "CUSTOM"
for ver_name, ver in (("r12", "AC1009"), ("r2000", "AC1015")):
    CASES[f"meta_created_{ver_name}"] = (
        {"new": ver},
        [s("meta_contains", key=CREATED_BY_EZDXF), s("meta_marker", key=CREATED_BY_EZDXF)],
    )
    CASES[f"meta_written_{ver_name}"] = (
        {"new": ver},
        [
            s("saveas"),
            s("meta_contains", key=WRITTEN_BY_EZDXF),
            s("meta_marker", key=WRITTEN_BY_EZDXF),
        ],
    )
    CASES[f"meta_custom_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_set", key=CUSTOM, value=CUSTOM),
            s("meta_contains", key=CUSTOM),
            s("meta_get", key=CUSTOM),
        ],
    )
    CASES[f"meta_missing_{ver_name}"] = ({"new": ver}, [s("meta_get", key="XY_UNKNOWN")])
    CASES[f"meta_modify_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_set", key=CREATED_BY_EZDXF, value="MODIFIED"),
            s("meta_get", key=CREATED_BY_EZDXF),
        ],
    )
    CASES[f"meta_delete_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_del", key=CREATED_BY_EZDXF),
            s("meta_get_default", key=CREATED_BY_EZDXF, default=""),
            s("meta_contains", key=CREATED_BY_EZDXF),
            s("meta_del", key="XY_UNKNOWN"),
        ],
    )
    CASES[f"meta_discard_{ver_name}"] = (
        {"new": ver},
        [s("meta_discard", key="XY_UNKNOWN"), s("meta_contains", key="XY_UNKNOWN")],
    )
    CASES[f"meta_write_read_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_del", key=CREATED_BY_EZDXF),
            s("meta_set", key=CUSTOM, value=CUSTOM),
            s("saveas_reload"),
            s("meta_marker", key=WRITTEN_BY_EZDXF),
            s("meta_contains", key=CREATED_BY_EZDXF),
            s("meta_get", key=CUSTOM),
        ],
    )
    long_key = "CUSTOM" * 60
    CASES[f"meta_255_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_set", key=long_key, value=long_key),
            s("meta_contains", key=long_key),
            s("meta_get", key=long_key[:255]),
        ],
    )
    CASES[f"meta_escape_{ver_name}"] = (
        {"new": ver},
        [
            s("meta_set", key="CUSTOM\n", value="CUSTOM\n"),
            s("meta_contains", key="CUSTOM\n"),
            s("meta_get", key="CUSTOM\n"),
        ],
    )


def make_cases():
    return [{"id": k, "init": init, "steps": steps} for k, (init, steps) in CASES.items()]


def run_step(doc, step, tmp_path):
    op = step["op"]
    tbl = lambda: getattr(doc, step["table"]) if "table" in step else None  # noqa: E731
    md = lambda: doc.ezdxf_metadata()  # noqa: E731
    if op == "dxfversion":
        return doc.dxfversion
    if op == "acad_release":
        return doc.acad_release
    if op == "header_get":
        return doc.header[step["key"]]
    if op == "units_set":
        doc.units = step["value"]
        return None
    if op == "table_len":
        return len(tbl())
    if op == "table_has":
        return step["name"] in tbl()
    if op == "table_get":
        return tbl().get(step["name"]).dxf.name
    if op == "table_new":
        return tbl().new(step["name"]).dxf.name
    if op == "table_remove":
        tbl().remove(step["name"])
        return None
    if op == "blocks_len":
        return len(doc.blocks)
    if op == "blocks_has":
        return step["name"] in doc.blocks
    if op == "entities_len":
        return len(doc.entities)
    if op == "block_new":
        doc.blocks.new(step["name"])
        return None
    if op == "msp_add_line":
        return doc.modelspace().add_line(step["a"], step["b"]).dxf.handle
    if op == "block_add_line":
        return doc.blocks.get(step["name"]).add_line(step["a"], step["b"]).dxf.handle
    if op == "chain_handles":
        return [e.dxf.handle for e in doc.chain_layouts_and_blocks()]
    if op == "encode_base64":
        return decode_base64(doc.encode_base64()).acad_release
    if op == "saveas":
        doc.saveas(tmp_path / "ez.dxf")
        return None
    if op == "meta_contains":
        return step["key"] in md()
    if op == "meta_get":
        return md()[step["key"]]
    if op == "meta_get_default":
        return md().get(step["key"], step["default"])
    if op == "meta_marker":
        value = md()[step["key"]]
        assert value.startswith(ezdxf.__version__)
        return bool(value)
    if op == "meta_set":
        md()[step["key"]] = step["value"]
        return None
    if op == "meta_del":
        del md()[step["key"]]
        return None
    if op == "meta_discard":
        md().discard(step["key"])
        return None
    raise AssertionError(op)


def oracle(tmp_path):
    def expected(case):
        init = case["init"]
        if "new" in init:
            doc = ezdxf.new(init["new"])
        else:
            doc = Drawing.from_tags(internal_tag_compiler(init["tags"]))
        out = []
        for step in case["steps"]:
            try:
                if step["op"] == "saveas_reload":
                    doc.saveas(tmp_path / "ez.dxf")
                    doc = ezdxf.readfile(tmp_path / "ez.dxf")
                    out.append({"ok": None})
                else:
                    out.append({"ok": run_step(doc, step, tmp_path)})
            except Exception as e:  # noqa: BLE001
                out.append({"error": type(e).__name__})
        return {"ok": out}

    return expected


def test_422_426_drawing_object(tmp_path, monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", False)
    # Rust writes constant metadata; the marker checks cross as booleans.
    # Python sidesteps the version-prefix assert only for the Rust side.
    assert_parity(
        make_cases(), oracle(tmp_path), tmp_path, pkg="dxf-doc", bin="drawing_obj_runner"
    )
