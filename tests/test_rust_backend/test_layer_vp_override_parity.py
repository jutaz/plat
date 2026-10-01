# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `LayerOverrides` (upstream test_141_layer_vp_override.py).

Each case is an op-script replayed on `ezdxf.new(setup=["linetypes"])` (oracle)
and on the Rust `Drawing::new` + `setup_linetypes`. Every step yields
`{ok: value}` or `{error: Name}`. Viewports are referenced as `{"$vp": name}`
and resolve to the handle of the viewport created by `vp_add`.

All upstream tests are ported (module fixture state is replayed per case in the
same order as upstream, the module-scoped doc is shared by one script).
"""

from __future__ import annotations

import ezdxf
from ezdxf.lldxf import const

from ._bridge import assert_parity

VERSION = "AC1027"
RED, YELLOW = 1, 2


def layer_add(name, color=None):
    s = {"op": "layer_add", "name": name}
    if color is not None:
        s["color"] = color
    return s


def get_ovr(layer, as_="o"):
    return {"op": "get_ovr", "layer": layer, "as": as_}


def o(m, *args, ovr="o"):
    return {"op": "ovr", "ovr": ovr, "m": m, "args": list(args)}


def vp(name, status=2):
    return {
        "op": "vp_add", "layout": "Layout1", "as": name, "center": [2.5, 2.5],
        "size": [5, 5], "view_center_point": [7.5, 7.5], "view_height": 10,
        "status": status,
    }


def v(name):
    return {"$vp": name}


def set_all(vpname, color, alpha, ltype, lw, ovr="o"):
    return [
        o("set_color", v(vpname), color, ovr=ovr),
        o("set_transparency", v(vpname), alpha, ovr=ovr),
        o("set_linetype", v(vpname), ltype, ovr=ovr),
        o("set_lineweight", v(vpname), lw, ovr=ovr),
    ]


def get_all(vpname, ovr="o"):
    return [o(f"get_{k}", v(vpname), ovr=ovr) for k in ("color", "transparency", "linetype", "lineweight")]


def prop(layer, p, **kw):
    return {"op": "layer_prop", "layer": layer, "p": p, **kw}


BASE = [layer_add("LayerA", RED), layer_add("LayerB", YELLOW)]

CASES = {
    "doc_setup": BASE + [get_ovr("LayerA")],
    "has_overrides_none": BASE + [get_ovr("LayerA"), o("has_overrides"), o("has_overrides", "ABBA")],
    "defaults_for_missing": BASE + [
        get_ovr("LayerA"), o("has_overrides", "ABBA"), o("get_color", "ABBA"),
        o("get_rgb", "ABBA"), o("get_transparency", "ABBA"),
        o("get_linetype", "ABBA"), o("get_lineweight", "ABBA"),
    ],
    "set_color": BASE + [get_ovr("LayerA"), o("set_color", "FEFE", 6), o("get_color", "FEFE")],
    "invalid_color_300": BASE + [get_ovr("LayerA"), o("set_color", "FEFE", 300)],
    "invalid_color_bylayer": BASE + [get_ovr("LayerA"), o("set_color", "FEFE", 256)],
    "invalid_color_byblock": BASE + [get_ovr("LayerA"), o("set_color", "FEFE", 0)],
    "set_rgb": BASE + [get_ovr("LayerA"), o("set_rgb", "FEFE", [1, 2, 3]), o("get_rgb", "FEFE")],
    "invalid_rgb": BASE + [get_ovr("LayerA"), o("set_rgb", "FEFE", [1, 2, 300]), o("set_rgb", "FEFE", [1, 2])],
    "remove_rgb": BASE + [
        layer_add("LAYER_RGB"), {"op": "layer_rgb", "layer": "LAYER_RGB", "rgb": [1, 2, 3]},
        get_ovr("LAYER_RGB"), o("get_rgb", "FEFE"), o("set_rgb", "FEFE", None), o("get_rgb", "FEFE"),
        {"op": "layer_discard", "name": "LAYER_RGB"},
    ],
    "set_transparency": BASE + [get_ovr("LayerA"), o("set_transparency", "FEFE", 0.5), o("get_transparency", "FEFE")],
    "invalid_transparency": BASE + [get_ovr("LayerA"), o("set_transparency", "FEFE", 1.5), o("set_transparency", "FEFE", -0.1)],
    "set_linetype": BASE + [get_ovr("LayerA"), o("set_linetype", "FEFE", "DASHED"), o("get_linetype", "FEFE")],
    "linetype_missing": BASE + [get_ovr("LayerA"), o("set_linetype", "FEFE", "DoesNotExist")],
    "set_lineweight": BASE + [get_ovr("LayerA"), o("set_lineweight", "FEFE", 18), o("get_lineweight", "FEFE")],
    "invalid_lineweight_300": BASE + [get_ovr("LayerA"), o("set_lineweight", "FEFE", 300)],
    "invalid_lineweight_bylayer": BASE + [get_ovr("LayerA"), o("set_lineweight", "FEFE", const.LINEWEIGHT_BYLAYER)],
    "invalid_lineweight_byblock": BASE + [get_ovr("LayerA"), o("set_lineweight", "FEFE", const.LINEWEIGHT_BYBLOCK)],
    "discard_specific": BASE + [
        get_ovr("LayerA"), o("set_color", "FEFE", 6), o("has_overrides", "FEFE"),
        o("discard", "FEFE"), o("has_overrides", "FEFE"),
    ],
    "discard_all": BASE + [
        get_ovr("LayerA"), o("set_color", "FEFE", 6), o("set_color", "ABBA", 5),
        o("has_overrides"), o("discard"), o("has_overrides"),
    ],
    "discard_unknown_handle": BASE + [
        get_ovr("LayerA"), o("set_color", "FEFE", 6), o("discard", "xyz"), o("has_overrides"),
    ],
    "commit_creates_xdict": BASE + [
        vp("vp1"), layer_add("LS_001"), get_ovr("LS_001"),
        *set_all("vp1", 3, 0.4, "DASHED", 50), o("commit"),
        prop("LS_001", "has_extension_dict"),
        *[prop("LS_001", "xdict_contains", key=k) for k in (
            const.OVR_COLOR_KEY, const.OVR_ALPHA_KEY, const.OVR_LTYPE_KEY, const.OVR_LW_KEY)],
    ],
    "load_one_vp": BASE + [
        vp("vp1"), layer_add("LS_002"), get_ovr("LS_002"),
        *set_all("vp1", 3, 0.4, "DASHED", 50), o("commit"),
        get_ovr("LS_002", "o2"), o("has_overrides", ovr="o2"), o("has_overrides", v("vp1"), ovr="o2"),
        *get_all("vp1", "o2"),
    ],
    "load_two_vp": BASE + [
        vp("vp1"), vp("vp2", 3), layer_add("LS_003"), get_ovr("LS_003"),
        *set_all("vp1", 3, 0.4, "DASHED", 50), *set_all("vp2", 4, 0.2, "CENTER", 35), o("commit"),
        get_ovr("LS_003", "o2"), o("has_overrides", ovr="o2"),
        o("has_overrides", v("vp1"), ovr="o2"), *get_all("vp1", "o2"),
        o("has_overrides", v("vp2"), ovr="o2"), *get_all("vp2", "o2"),
    ],
    "commit_nothing_no_xdict": BASE + [
        layer_add("LS_004"), get_ovr("LS_004"), o("commit"), prop("LS_004", "has_extension_dict"),
    ],
    "reset_removes_entry": BASE + [
        vp("vp1"), layer_add("LS_005"), prop("LS_005", "color"), get_ovr("LS_005"),
        o("set_color", v("vp1"), 3), o("commit"),
        prop("LS_005", "xdict_contains", key=const.OVR_COLOR_KEY),
        o("set_color", v("vp1"), 7), o("commit"),
        prop("LS_005", "has_extension_dict"),
        prop("LS_005", "xdict_contains", key=const.OVR_COLOR_KEY),
    ],
    "commit_rgb_and_ignore_dead_vp": BASE + [
        vp("vp1"), layer_add("LS_006"), get_ovr("LS_006"),
        o("set_rgb", v("vp1"), [10, 20, 30]), o("set_color", "DEAD", 3), o("commit"),
        get_ovr("LS_006", "o2"), o("get_rgb", v("vp1"), ovr="o2"), o("has_overrides", "DEAD", ovr="o2"),
    ],
}


def resolve(args, handles):
    return [handles[a["$vp"]] if isinstance(a, dict) else a for a in args]


def oracle_case(case):
    doc = ezdxf.new(case["version"], setup=["linetypes"])
    handles, ovrs, out = {}, {}, []
    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "layer_add":
                kw = {"color": s["color"]} if "color" in s else {}
                doc.layers.add(s["name"], **kw)
            elif op == "layer_rgb":
                doc.layers.get(s["layer"]).rgb = tuple(s["rgb"])
            elif op == "layer_discard":
                doc.layers.discard(s["name"])
            elif op == "vp_add":
                e = doc.layout(s["layout"]).add_viewport(
                    center=tuple(s["center"]), size=tuple(s["size"]),
                    view_center_point=tuple(s["view_center_point"]),
                    view_height=s["view_height"], status=s["status"],
                )
                handles[s["as"]] = e.dxf.handle
                value = e.dxf.handle
            elif op == "get_ovr":
                ovrs[s["as"]] = doc.layers.get(s["layer"]).get_vp_overrides()
                value = "LayerOverrides"
            elif op == "ovr":
                args = resolve(s["args"], handles)
                if s["m"] in ("set_rgb",) and args[1] is not None:
                    args[1] = tuple(args[1])
                value = getattr(ovrs[s["ovr"]], s["m"])(*args)
                if isinstance(value, tuple):
                    value = list(value)
            elif op == "layer_prop":
                layer = doc.layers.get(s["layer"])
                if s["p"] == "has_extension_dict":
                    value = layer.has_extension_dict
                elif s["p"] == "color":
                    value = layer.get_color()
                else:
                    value = s["key"] in layer.get_extension_dict()
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def make_cases():
    return [{"id": k, "version": VERSION, "setup": ["linetypes"], "steps": steps} for k, steps in CASES.items()]


def test_141_layer_vp_override(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="layer_ovr_runner")
