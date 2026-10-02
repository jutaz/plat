# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document level DIMENSION rendering, explode and DimStyleOverride.

Upstream: test_715_issue_747_explode_3d_dim, test_524 (anonymous dimension
block references), the Drawing dependent parts of test_526 / test_215 /
test_216 / test_217 (factory methods, `render()`, `virtual_entities()`,
`explode()`, DSTYLE override commit) and the DIMENSION audit.

Each case is an op-script replayed on `ezdxf.new(version, setup=...)` (oracle)
and on the Rust `Drawing` plus `dxf-dimrender` (`dimdoc_runner`). Every step
yields `{ok: value}` or `{error: ExceptionName}`.
"""

from __future__ import annotations

import math

import ezdxf
from ezdxf.blkrefs import BlockReferenceCounter
from ezdxf.math import UCS, Vec3
from ezdxf.audit import Auditor

from ._bridge import assert_parity

HIDDEN = ("handle", "owner")


def _json(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, (tuple, list)):
        return [_json(x) for x in v]
    if isinstance(v, dict):
        return {k: _json(x) for k, x in v.items()}
    return v


def _tuples(v):
    if isinstance(v, list):
        return tuple(_tuples(x) for x in v)
    if isinstance(v, dict):
        return {k: _tuples(x) for k, x in v.items()}
    return v


def dump(e) -> dict:
    attribs = {k: _json(v) for k, v in e.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}
    if e.dxftype() == "MTEXT":
        attribs["text"] = e.text
    return {"type": e.dxftype(), "attribs": attribs}


def msp_dump(doc):
    return [dump(e) for e in doc.modelspace()]


def type_counts(entities):
    out: dict = {}
    for e in entities:
        out[e.dxftype()] = out.get(e.dxftype(), 0) + 1
    return out


def make_ucs(spec):
    if spec is None:
        return None
    ucs = UCS(origin=tuple(spec.get("origin", (0, 0, 0))))
    if "rotate_local_x_deg" in spec:
        ucs = ucs.rotate_local_x(math.radians(spec["rotate_local_x_deg"]))
    return ucs


def oracle_case(case):
    doc = ezdxf.new(case["version"], setup=case.get("setup", False))
    msp = doc.modelspace()
    names: dict = {}
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "add_dim":
                kwargs = _tuples(s.get("args", {}))
                if "override" in kwargs:
                    # ordered [k, v] pairs: JSON objects lose their order on the Rust side
                    kwargs["override"] = dict(kwargs["override"])
                style = getattr(msp, s["method"])(**kwargs)
                names[s["as"]] = style
            elif op == "render":
                names[s["ref"]].render(ucs=make_ucs(s.get("ucs")))
            elif op == "explode":
                names[s["ref"]].dimension.explode()
            elif op == "msp":
                value = msp_dump(doc)
            elif op == "dim":
                dxf = names[s["ref"]].dimension.dxf
                value = {k: _json(dxf.get(k, None)) for k in s["keys"]}
            elif op == "dim_all":
                value = dump(names[s["ref"]].dimension)["attribs"]
            elif op == "geometry":
                block = doc.blocks.get(names[s["ref"]].dimension.dxf.geometry)
                value = [dump(e) for e in block] if s.get("full") else type_counts(block)
            elif op == "geometry_exists":
                value = names[s["ref"]].dimension.dxf.geometry in doc.blocks
            elif op == "virtual":
                ents = list(names[s["ref"]].dimension.virtual_entities())
                value = [dump(e) for e in ents] if s.get("full") else len(ents)
            elif op == "alive":
                value = names[s["ref"]].dimension.is_alive
            elif op == "by_name":
                value = BlockReferenceCounter(doc).by_name(names[s["ref"]].dimension.dxf.geometry)
            elif op == "xdata":
                tags = names[s["ref"]].dimension.get_xdata("ACAD")
                value = [[t.code, _json(t.value)] for t in tags]
            elif op == "override_get":
                style = names[s["ref"]]
                value = {k: _json(style.get(k)) for k in s["keys"]}
            elif op == "override_set":
                names[s["ref"]].update(dict(_tuples(s["attribs"])))
            elif op == "override_arrows":
                names[s["ref"]].set_arrows(**s["args"])
            elif op == "commit":
                names[s["ref"]].commit()
            elif op == "dstyle":
                style = names[s["ref"]]
                value = _json(style.get_dstyle_dict())
            elif op == "audit":
                auditor = Auditor(doc)
                auditor.run()
                value = {"fixes": len(auditor.fixes), "errors": len(auditor.errors)}
            elif op == "delete_geometry":
                name = names[s["ref"]].dimension.dxf.geometry
                doc.blocks.delete_block(name, safe=False)
            elif op == "set_dim":
                for k, v in s["attribs"].items():
                    names[s["ref"]].dimension.dxf.set(k, _tuples(v))
            out.append({"ok": value})
        except Exception as e:  # noqa: BLE001 - the exception name crosses the bridge
            out.append({"error": type(e).__name__})
    return {"ok": out}


def add(method, as_="d", **args):
    return {"op": "add_dim", "method": method, "as": as_, "args": args}


def render(ucs=None, ref="d"):
    return {"op": "render", "ref": ref, "ucs": ucs}


LINEAR = dict(base=[3, 2, 0], p1=[0, 0, 0], p2=[3, 0, 0])

CASES: dict = {}


def case(name, version, steps, setup=False):
    CASES[name] = {"version": version, "setup": setup, "steps": steps}


# test_715_issue_747
case(
    "explode_3d_dim",
    "R2013",
    [
        add("add_angular_dim_2l", base=[0, 5], line1=[[-4, 3], [-1, 0]], line2=[[1, 0], [4, 3]], dimstyle="EZ_CURVED"),
        render({"origin": [5, 7, -3], "rotate_local_x_deg": 45}),
        {"op": "virtual", "ref": "d", "full": True},
        {"op": "explode", "ref": "d"},
        {"op": "msp"},
    ],
    setup=True,
)

# test_524 test_count_references_for_anonymous_dimension_block
case(
    "anonymous_dim_block_refs",
    "R2013",
    [
        add("add_linear_dim", base=[25, 10], p1=[0, 0], p2=[50, 0]),
        render(),
        {"op": "by_name", "ref": "d"},
    ],
)

# test_217 / test_526: linear dimension rendering, virtual entities, explode
for ver in ("R2000", "R2007", "R12"):
    case(
        f"linear_render_{ver}",
        ver,
        [
            add("add_linear_dim", **LINEAR),
            {"op": "dim_all", "ref": "d"},
            render(),
            {"op": "dim_all", "ref": "d"},
            {"op": "geometry", "ref": "d"},
            {"op": "geometry", "ref": "d", "full": True},
            {"op": "virtual", "ref": "d"},
            {"op": "virtual", "ref": "d", "full": True},
            {"op": "by_name", "ref": "d"},
            {"op": "xdata", "ref": "d"},
            {"op": "explode", "ref": "d"},
            {"op": "alive", "ref": "d"},
            {"op": "geometry_exists", "ref": "d"},
            {"op": "msp"},
        ],
        setup="all",
    )

case(
    "aligned_dim",
    "R2000",
    [add("add_aligned_dim", p1=[1, 1], p2=[6, 4], distance=2), render(), {"op": "dim_all", "ref": "d"}, {"op": "geometry", "ref": "d", "full": True}],
    setup=True,
)
case(
    "angular_3p",
    "R2000",
    [
        add("add_angular_dim_3p", base=[0, 5], center=[0, 0], p1=[3, 0], p2=[0, 3]),
        render(),
        {"op": "dim_all", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
    ],
    setup=True,
)
case(
    "arc_dim",
    "R2013",
    [
        add("add_arc_dim_3p", base=[0, 5], center=[0, 0], p1=[3, 0], p2=[0, 3]),
        render(),
        {"op": "dim_all", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
    ],
    setup=True,
)
case(
    "radius_dim",
    "R2000",
    [
        add("add_radius_dim", center=[0, 0], radius=5, angle=45),
        render(),
        {"op": "dim_all", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
        add("add_radius_dim", as_="e", center=[0, 0], location=[5, 5], radius=3),
        render(ref="e"),
        {"op": "dim_all", "ref": "e"},
        add("add_radius_dim", as_="f", center=[0, 0]),
        add("add_radius_dim", as_="g", center=[0, 0], location=[1, 1]),
    ],
    setup=True,
)
case(
    "diameter_dim",
    "R2000",
    [
        add("add_diameter_dim", center=[0, 0], radius=5, angle=45),
        render(),
        {"op": "dim_all", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
        add("add_diameter_dim", as_="e", center=[0, 0], mpoint=[3, 4]),
        render(ref="e"),
        {"op": "dim_all", "ref": "e"},
        add("add_diameter_dim", as_="f", center=[0, 0]),
    ],
    setup=True,
)
case(
    "ordinate_dim",
    "R2000",
    [
        add("add_ordinate_dim", feature_location=[2, 3], offset=[1, 1], dtype=0, origin=[0, 0], rotation=0),
        render(),
        {"op": "dim_all", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
        add("add_ordinate_dim", as_="e", feature_location=[2, 3], offset=[1, 1], dtype=1, origin=[1, 1], rotation=30),
        render(ref="e"),
        {"op": "dim_all", "ref": "e"},
        add("add_ordinate_dim", as_="f", feature_location=[2, 3], offset=[1, 1], dtype=2),
    ],
    setup=True,
)

# test_216 / test_217: DimStyleOverride + DSTYLE override commit
for ver in ("R12", "R2000", "R2007"):
    case(
        f"override_{ver}",
        ver,
        [
            add("add_linear_dim", **LINEAR),
            {"op": "override_get", "ref": "d", "keys": ["invalid", "dimtxt", "dimtxsty", "dimblk", "dimldrblk", "dimltype"]},
            {"op": "override_set", "ref": "d", "attribs": [["dimtxt", 0.5], ["dimgap", 0.25], ["invalid", 7], ["dimtxsty", "STANDARD"], ["dimblk", "OPEN"], ["dimblk1", "DOT"], ["dimldrblk", "closed_filled"], ["dimltype", "DASHED"], ["dimltex1", "DASHED"]]},
            {"op": "override_get", "ref": "d", "keys": ["invalid", "dimtxt", "dimtxsty", "dimblk", "dimldrblk", "dimltype"]},
            {"op": "commit", "ref": "d"},
            {"op": "xdata", "ref": "d"},
            {"op": "dstyle", "ref": "d"},
            {"op": "override_arrows", "ref": "d", "args": {"blk": "DOT", "ldrblk": "OPEN", "size": 0.3}},
            {"op": "commit", "ref": "d"},
            {"op": "dstyle", "ref": "d"},
            {"op": "xdata", "ref": "d"},
            {"op": "override_arrows", "ref": "d", "args": {"blk1": "NOSUCH_BLOCK"}},
            {"op": "commit", "ref": "d"},
            {"op": "override_set", "ref": "d", "attribs": [["dimtxsty", "NOSUCH_STYLE"]]},
            {"op": "commit", "ref": "d"},
        ],
        setup="all",
    )

case(
    "override_render",
    "R2007",
    [
        add("add_linear_dim", override=[["dimblk", "OPEN"], ["dimtxt", 0.4], ["dimclrd", 3]], **LINEAR),
        render(),
        {"op": "dstyle", "ref": "d"},
        {"op": "xdata", "ref": "d"},
        {"op": "geometry", "ref": "d", "full": True},
    ],
    setup="all",
)

# test_215 audit: dimension without existing geometry block / unknown dimstyle
case(
    "audit_clean",
    "R2000",
    [add("add_linear_dim", base=[5, 2], p1=[0, 0], p2=[10, 0]), render(), {"op": "audit"}],
)
case(
    "audit_missing_block",
    "R2000",
    [
        add("add_linear_dim", base=[5, 2], p1=[0, 0], p2=[10, 0]),
        render(),
        {"op": "delete_geometry", "ref": "d"},
        {"op": "audit"},
        {"op": "msp"},
    ],
)
case(
    "audit_unknown_dimstyle",
    "R2000",
    [
        add("add_linear_dim", base=[5, 2], p1=[0, 0], p2=[10, 0]),
        render(),
        {"op": "set_dim", "ref": "d", "attribs": {"dimstyle": "NOSUCH"}},
        {"op": "audit"},
        {"op": "dim", "ref": "d", "keys": ["dimstyle"]},
    ],
)

# test_240 / test_244 are load/export only; `large_radial` is unsupported upstream
case("large_radial", "R2000", [add("add_large_radial_dim")])


def make_cases():
    return [{"id": k, **v} for k, v in CASES.items()]


def test_dimension_doc_parity(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-dimrender", bin="dimdoc_runner")
