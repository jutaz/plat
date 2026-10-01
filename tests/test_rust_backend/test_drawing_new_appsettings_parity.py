# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.appsettings.set_current_*` on a new drawing (upstream
test_427_appsettings.py). Each op returns the header value it set or the
exception type name; ops run in sequence on one drawing, like the module
scoped fixture upstream. `restore_wcs`/`update_extents`/`show_lineweight` are
not covered by test_427 and are not ported."""

from __future__ import annotations

import ezdxf
from ezdxf import appsettings

from ._bridge import run_rust_runner

OPS = [
    ["layer", "0"],
    ["layer", "INVALID"],
    ["color", 7],
    ["color", 300],
    ["color", -1],
    ["add_linetype", "TEST"],
    ["linetype", "TEST"],
    ["linetype", "INVALID"],
    ["lineweight", 50],
    ["lineweight", 300],
    ["lineweight", -3],
    ["lineweight", 10],
    ["ltscale", 2.0],
    ["ltscale", 0.0],
    ["add_textstyle", "TEST"],
    ["textstyle", "TEST"],
    ["textstyle", "INVALID"],
    ["add_dimstyle", "TEST"],
    ["dimstyle", "TEST"],
    ["dimstyle", "INVALID"],
]
VARS = {
    "layer": "$CLAYER", "color": "$CECOLOR", "linetype": "$CELTYPE",
    "lineweight": "$CELWEIGHT", "ltscale": "$CELTSCALE",
    "textstyle": "$TEXTSTYLE", "dimstyle": "$DIMSTYLE",
}


def py_op(doc, name, arg):
    try:
        if name == "add_linetype":
            doc.linetypes.add(arg, [0.0])
            return {"ok": None}
        if name == "add_textstyle":
            doc.styles.add(arg, font="arial.ttf")
            return {"ok": None}
        if name == "add_dimstyle":
            doc.dimstyles.add(arg)
            return {"ok": None}
        getattr(appsettings, f"set_current_{ {'ltscale': 'linetype_scale'}.get(name, name)}")(doc, arg)
        return {"ok": doc.header[VARS[name]]}
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def test_appsettings_match(tmp_path):
    versions = ["R12", "R2000", "R2018"]
    cases = [{"id": v, "version": v, "ops": OPS} for v in versions]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "drawing_new_runner")
    for v in versions:
        doc = ezdxf.new(v)
        want = [py_op(doc, n, a) for n, a in OPS]
        assert results[v]["ok"] == want, v
