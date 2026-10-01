# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: leftovers of upstream test_300 `test_create_layout`.

Replayed on `ezdxf.new()` (oracle, shared with test_doc_collections_parity) and
on `collections_runner`.

Ported here: `layouts.new` with invalid characters (DXFValueError), `Layouts.get`
for an unknown name (KeyError), the layout count / tab order of a new drawing.

Not ported yet (no Rust implementation, no runner op; portable in principle):
`Drawing.layout()` / `Drawing.paperspace()` lookups (`Layouts.get("")` returns
the first paperspace in tab order, src/ezdxf/layouts/layouts.py) and
`Layout.page_setup()` (src/ezdxf/layouts/layout.py:600). Covered elsewhere:
test_300 entity parts and gaps (test_layout_core_layouts_parity), reset_limits /
extents / viewports (test_limits_extents_parity), layout new/rename/delete
(test_doc_layouts_groups_parity), redraw order (test_313).
Not ported: test_308 regex relations (`?`, `!?`), the Rust workspace has no regex
engine.
"""

from __future__ import annotations

from ._bridge import assert_parity
from .test_doc_collections_parity import oracle_case

R2000 = "AC1015"


def op(_op, **kw):
    return {"op": _op, **kw}


STEPS = [
    op("layout_names"),
    op("layouts_new", name="ezdxf", **{"as": "ez"}),
    op("layouts_contains", name="ezdxf"),
    op("layout_attribs", ref="ez"),
    op("layouts_new", name='invalid characters: <>/":;?*|=`'),
    *[op("layouts_new", name=f"bad{c}name") for c in '<>/\\":;?*|=`'],
    op("layouts_contains", name='invalid characters: <>/":;?*|=`'),
    op("layouts_get_name", name="ezdxf"),
    op("layouts_get_name", name="EZDXF"),
    op("layouts_get_name", name="NoSuchLayout"),
    op("layout_names"),
]


def test_300_create_layout_leftovers(tmp_path):
    cases = [{"id": "300_create_layout", "version": R2000, "steps": STEPS}]
    assert_parity(cases, oracle_case, tmp_path, pkg="dxf-doc", bin="collections_runner")
