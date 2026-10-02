# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: the layout add path does not validate linetypes.

`DXFGraphic.post_new_hook` raises `DXFInvalidLineType` only for entities
created with a `doc`; `factory.create_db_entry` (used by `new_entity` and every
`add_*`) calls `new()` without one, so adding entities with an undefined
linetype succeeds. The check lives in the `factory.new(..., doc=doc)` callers
(render helpers), which is not part of the layout add path.
"""

from __future__ import annotations

import pytest

from ._bridge import assert_parity
from .test_layout_core_entities_parity import BIN, MSP, PKG, PSP, expected, on
from .test_tables_section_parity import case, new

UNDEFINED = {"linetype": "NOPE"}


@pytest.mark.parametrize("version", ["AC1015", "AC1032"])
def test_undefined_linetype_is_accepted_on_add(tmp_path, version):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs=UNDEFINED, **{"as": "l"}),
        on(PSP, "add_circle", a=[0, 0], b=1, dxfattribs=UNDEFINED),
        on(MSP, "add_polyline3d", a=[[0, 0, 0], [1, 2, 3]], dxfattribs=UNDEFINED),
        on(MSP, "add_ellipse", a=[0, 0], b=[1, 0], c={"float": "0.5"}, dxfattribs=UNDEFINED),
        on(MSP, "add", type="POINT", dxfattribs=UNDEFINED),
        on(MSP, "add", type="LINE", dxfattribs={"linetype": "BYBLOCK"}),
        on(MSP, "add", type="LINE", dxfattribs={"linetype": "continuous"}),
        on(MSP, "len"),
        on(MSP, "layout_view"),
        on(MSP, "export", version=version),
    ]
    assert_parity([case(f"linetype-{version}", new(version, "1000"), *steps)], expected, tmp_path, PKG, BIN)
