# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: STYLE table shape file entries on a `Drawing` (test_404a
`TestTextStyleTable`): add_shx / get_shx / find_shx / discard_shx,
`Textstyle.is_shape_file`, entry identity, exported font names.
"""

from __future__ import annotations

import ezdxf
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity

PKG = "dxf-doc"
BIN = "shape_files_runner"
VERSIONS = ["AC1027", "AC1015", "AC1009"]


def op(o, **kw):
    return {"op": o, **kw}


def oracle_case(case):
    try:
        doc = ezdxf.new(case["version"])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    n = {}
    out = []
    for s in case["steps"]:
        try:
            out.append({"ok": run_step(doc, n, s)})
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return {"ok": out}


def run_step(doc, n, s):
    o = s["op"]
    styles = doc.styles
    if o == "add_shx":
        e = styles.add_shx(s["name"])
        if "as" in s:
            n[s["as"]] = e
    elif o == "get_shx":
        n[s["as"]] = styles.get_shx(s["name"])
    elif o == "find_shx":
        e = styles.find_shx(s["name"])
        if e is not None and "as" in s:
            n[s["as"]] = e
        return e is not None
    elif o == "discard_shx":
        styles.discard_shx(s["name"])
    elif o == "attr":
        return n[s["ref"]].dxf.get(s["key"])
    elif o == "is_shape_file":
        return n[s["ref"]].is_shape_file
    elif o == "same":
        return n[s["a"]] is n[s["b"]]
    elif o == "style_fonts":
        tw = TagCollector()
        styles.export_dxf(tw)
        return [t.value for t in tw.tags if t.code == 3]
    else:
        raise AssertionError(o)


def cases():
    scripts = {
        "add_new": [
            op("add_shx", name="shapes1.shx", **{"as": "a"}),
            op("attr", ref="a", key="name"), op("attr", ref="a", key="font"),
            op("attr", ref="a", key="flags"), op("attr", ref="a", key="last_height"),
            op("is_shape_file", ref="a"),
            op("add_shx", name="shapes1.shx"),
            op("add_shx", name="SHAPES1.SHX"),
        ],
        "add_multiple": [
            op("add_shx", name="shapes4.shx", **{"as": "a"}),
            op("add_shx", name="shapes5.shx", **{"as": "b"}),
            op("find_shx", name="shapes4.shx"), op("find_shx", name="Shapes5.SHX"),
        ],
        "get": [
            op("get_shx", name="shapes2.shx", **{"as": "a"}),
            op("attr", ref="a", key="name"), op("attr", ref="a", key="font"), op("attr", ref="a", key="flags"),
            op("get_shx", name="shapes2.shx", **{"as": "b"}),
            op("same", a="a", b="b"),
            op("get_shx", name="SHAPES2.shx", **{"as": "c"}),
            op("same", a="a", b="c"),
        ],
        "find": [
            op("add_shx", name="shapes3.shx"),
            op("find_shx", name="shapes3.shx", **{"as": "a"}), op("attr", ref="a", key="font"),
            op("find_shx", name="unknown.shx"),
        ],
        "discard": [
            op("add_shx", name="shapes6.shx"), op("add_shx", name="shapes7.shx"),
            op("discard_shx", name="shapes6.shx"), op("discard_shx", name="shapes7.shx"),
            op("find_shx", name="shapes6.shx"), op("find_shx", name="shapes7.shx"),
            op("discard_shx", name="shapes6.shx"),
            op("add_shx", name="shapes6.shx"),
        ],
        "discard_missing": [
            op("find_shx", name="shapes8.shx"), op("discard_shx", name="shapes8.shx"),
        ],
        "export": [
            op("add_shx", name="export1.shx"), op("add_shx", name="export2.shx"),
            op("style_fonts"),
        ],
        "unbound": [op("attr", ref="nope", key="font"), op("same", a="x", b="y")],
    }
    return [{"id": f"{v}/{k}", "version": v, "steps": s} for v in VERSIONS for k, s in scripts.items()]


def test_shape_files(tmp_path):
    assert_parity(cases(), oracle_case, tmp_path, pkg=PKG, bin=BIN)
