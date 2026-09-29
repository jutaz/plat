# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TABLESTYLE behavior evaluated against Rust.

Scoped to TABLESTYLE: the factory has no registered class, so the
oracle is generic DXFTagStorage — the dxf namespace stays empty and
all subclass tags ride through as opaque verbatim triples, re-emitted
in order at export (object head 0/handle/330-owner first). Fresh
entities are out of scope (the oracle news up a bare DXFENTITY with
None handle/owner). No transform (oracle raises NotImplementedError).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFTagStorage
from ezdxf.entities.factory import new as new_entity
from ezdxf.entities.acad_table import TableStyle
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

TABLESTYLE_TEXT = """0
TABLESTYLE
5
ABBA
330
0
100
AcDbTableStyle
280
0
3
Standard
7
0
7
0
40
0.06
41
0.06
280
0
281
0
7
STANDARD
140
2.5
170
0
"""


def tablestyle_session(text, steps) -> list:
    # TABLESTYLE has no registered oracle class: the factory resolves
    # to generic DXFTagStorage, which keeps every subclass as raw tags.
    entity = DXFTagStorage.load(ExtendedTags.from_text(text))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                raw = [freeze_tags(s) for s in entity.xtags.subclasses[1:]]
                results.append({"ok": {"raw": raw}})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


TABLESTYLE_CASES = [
    {
        "id": "load-r2007",
        "ty": "tablestyle",
        "dxftype": "TABLESTYLE",
        "text": TABLESTYLE_TEXT,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "export", "writer_version": DXF12},
        ],
    },
]


def tablestyle_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "tablestyle",
        "dxftype": case["dxftype"],
        "schema": {},
        "mapping": {},
        "subclasses": [{"marker": None, "attrs": []}],
        "text": case["text"],
        "dxfattribs": None,
        "steps": case["steps"],
    }


def test_rust_tablestyle_matches_python_oracle(tmp_path):
    for case in TABLESTYLE_CASES:
        assert_parity(
            [tablestyle_payload(case)],
            lambda c: tablestyle_session(case["text"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
