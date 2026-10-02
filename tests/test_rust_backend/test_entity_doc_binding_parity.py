# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document bound parts of upstream test_124 (DimStyle), test_131 (FieldList)
and test_137 (SortEntsTable) plus `BaseLayout.entities_in_redraw_order`.

Each case is an op-script replayed on a fresh `ezdxf.new(version)` (oracle) and on the
Rust `Drawing::new`. Every step yields `{ok: value}` or `{error: Name}`.

Not ported:
- Export of an object without an owner: the oracle writes the literal `330 None`, Rust
  `export_typed` writes `330 0`; the cases set `owner` explicitly (objects.rs is another
  lane's file).
- IDBUFFER (test_130), LAYER_FILTER (test_132), VBA_PROJECT (test_136) through
  `doc.objects.new_entity`, `msp.new_geodata` / `setup_local_grid` (test_135): the Rust
  object registry (`data/object_defs.json`, `new_object`) has no schema for these types
  (`new_entity("IDBUFFER")` yields `Unsupported`); the registry is owned by another lane.
  Their entity-level behaviour (attributes, handles, export) is covered by the
  entity parity tests.
- test_143 (SPATIAL_FILTER), the image / pdf definitions of test_125/126/128: covered by
  existing entity and test_image_doc_parity tests.
"""

from __future__ import annotations

import io

import ezdxf
from ezdxf.entities import Dictionary
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import assert_parity
from .test_blocks_section_parity import entity_view
from .test_tables_section_parity import view


def st(op, **kw):
    return {"op": op, **kw}


def ds(as_="d", name="DS", **attribs):
    return st("dimstyle_new", name=name, **{"as": as_}, attribs=attribs)


def fmt(op, ref="d", **args):
    return st(op, ref=ref, args=args)


def v(ref="d"):
    return st("view", ref=ref)


def attr(key, ref="d"):
    return st("get_attr", ref=ref, key=key)


BLOCKS = st("block_names")

CASES = {
    # -- DimStyle.set_arrows -------------------------------------------------------
    "arrows_default": ("R2000", [ds(), st("set_arrows", ref="d"), v(), BLOCKS]),
    "arrows_acad": (
        "R2000",
        [ds(), st("set_arrows", ref="d", blk="OPEN", blk1="DOT", blk2="OBLIQUE", ldrblk="BOXFILLED"), v(), BLOCKS],
    ),
    "arrows_acad_lower": ("R2000", [ds(), st("set_arrows", ref="d", blk="open"), v(), BLOCKS]),
    "arrows_ezdxf": ("R2000", [ds(), st("set_arrows", ref="d", blk="EZ_ARROW"), v(), BLOCKS]),
    "arrows_user_block": (
        "R2000",
        [st("new_block", name="MYARROW"), ds(), st("set_arrows", ref="d", blk="MYARROW", ldrblk="MYARROW"), v(), BLOCKS],
    ),
    "arrows_missing_block": ("R2000", [ds(), st("set_arrows", ref="d", blk="NOPE"), v(), BLOCKS]),
    "arrows_missing_second": ("R2000", [ds(), st("set_arrows", ref="d", blk="OPEN", blk2="NOPE"), v(), BLOCKS]),
    "arrows_clears_tick": ("R2000", [ds(dimtsz=2.5), st("set_arrows", ref="d", blk="DOT"), attr("dimtsz")]),
    "arrows_r12": ("R12", [ds(), st("set_arrows", ref="d", blk="OPEN"), v(), BLOCKS]),
    # -- DimStyle.set_handles / export ----------------------------------------------
    "handles_none": ("R2000", [ds(), st("set_handles", ref="d"), v()]),
    "handles_arrows": (
        "R2000",
        [ds(), st("set_arrows", ref="d", blk="OPEN", blk1="DOT"), st("set_handles", ref="d"), v(), BLOCKS],
    ),
    "handles_set_without_arrows_call": (
        "R2000",
        [ds(dimblk="DOT", dimblk1="OPEN"), st("set_handles", ref="d"), v(), BLOCKS],
    ),
    "handles_closed_filled": ("R2000", [ds(dimblk=""), st("set_handles", ref="d"), v()]),
    "handles_closed_filled_discards": (
        "R2000",
        [ds(dimblk="DOT"), st("set_handles", ref="d"), st("set_attr", ref="d", key="dimblk", value=""), st("set_handles", ref="d"), v()],
    ),
    "handles_user_block": (
        "R2000",
        [st("new_block", name="MYARROW"), ds(dimldrblk="MYARROW"), st("set_handles", ref="d"), v()],
    ),
    "handles_missing_block": ("R2000", [ds(dimblk="NOPE"), st("set_handles", ref="d"), v()]),
    "handles_text_style": (
        "R2000",
        [st("style_new", name="MYSTYLE"), ds(dimtxsty="MYSTYLE"), st("set_handles", ref="d"), v()],
    ),
    "handles_missing_text_style": ("R2000", [ds(dimtxsty="NOPE"), st("set_handles", ref="d")]),
    "handles_standard_text_style": ("R2000", [ds(dimtxsty="Standard"), st("set_handles", ref="d"), v()]),
    "handles_linetypes": (
        "R2007",
        [ds(dimltype="DASHED", dimltex1="CENTER", dimltex2="CONTINUOUS"), st("set_handles", ref="d"), v()],
    ),
    "handles_missing_linetype": ("R2007", [ds(dimltex1="NOPE"), st("set_handles", ref="d")]),
    "export_r2000": (
        "R2000",
        [ds(), st("set_arrows", ref="d", blk="OPEN", blk1="DOT"), st("export_dimstyles", version="AC1015"), v(), BLOCKS],
    ),
    "export_r2007": (
        "R2007",
        [ds(dimltype="DASHED", dimblk="OBLIQUE"), st("export_dimstyles", version="AC1021"), v()],
    ),
    "export_r12": ("R12", [ds(dimblk="OPEN"), st("export_dimstyles", version="AC1009"), v(), BLOCKS]),
    "export_missing_block": ("R2000", [ds(dimblk="NOPE"), st("export_dimstyles", version="AC1015")]),
    # -- post_load ---------------------------------------------------------------
    "post_load_roundtrip": (
        "R2000",
        [
            ds(dimblk="OPEN", dimldrblk="DOT"),
            st("set_handles", ref="d"),
            st("set_attr", ref="d", key="dimblk", value=""),
            st("post_load"),
            v(),
        ],
    ),
    "post_load_no_handles": ("R2000", [ds(), st("post_load"), v()]),
    # -- text / line setters -------------------------------------------------------
    "tick": ("R2000", [ds(), fmt("set_tick"), attr("dimtsz"), fmt("set_tick", size=2.5), attr("dimtsz")]),
    "text_align_valign": (
        "R2000",
        [ds(), fmt("set_text_align", valign="above"), v(), fmt("set_text_align", valign="BELOW"), v()],
    ),
    "text_align_center_shift": ("R2000", [ds(), fmt("set_text_align", valign="center", vshift=0.5), v()]),
    "text_align_shift_ignored": ("R2000", [ds(), fmt("set_text_align", valign="above", vshift=0.5), v()]),
    "text_align_invalid": ("R2000", [ds(), fmt("set_text_align", valign="top")]),
    **{
        f"text_align_h_{h}": ("R2000", [ds(), fmt("set_text_align", halign=h), v()])
        for h in ("left", "right", "center", "above1", "ABOVE2", "bad")
    },
    "text_format_default": ("R2000", [ds(), fmt("set_text_format"), v()]),
    "text_format_prefix": ("R2000", [ds(), fmt("set_text_format", prefix="~", postfix=" mm"), v()]),
    "text_format_only_postfix": ("R2000", [ds(), fmt("set_text_format", postfix="mm"), v()]),
    "text_format_zeros": (
        "R2000",
        [
            ds(),
            fmt("set_text_format", leading_zeros=False),
            attr("dimzin"),
            fmt("set_text_format", trailing_zeros=False),
            attr("dimzin"),
            fmt("set_text_format", leading_zeros=False, trailing_zeros=False),
            attr("dimzin"),
            fmt("set_text_format", leading_zeros=None, trailing_zeros=None),
            attr("dimzin"),
        ],
    ),
    "text_format_numbers": ("R2000", [ds(), fmt("set_text_format", rnd=0.25, dec=3, sep=","), v()]),
    "text_format_bad_sep": ("R2000", [ds(), fmt("set_text_format", sep=",,")]),
    "dimline_format": (
        "R2007",
        [
            ds(),
            fmt("set_dimline_format", color=3, linetype="DASHED", lineweight=25, extension=0.5, disable1=True, disable2=False),
            v(),
        ],
    ),
    "dimline_format_none": ("R2000", [ds(), fmt("set_dimline_format"), v()]),
    "extline_format": (
        "R2000",
        [ds(), fmt("set_extline_format", color=2, lineweight=18, extension=0.3, offset=0.1, fixed_length=1.5), v()],
    ),
    "extline_format_plain": ("R2000", [ds(), fmt("set_extline_format", color=2), v()]),
    "extline1": ("R2007", [ds(), fmt("set_extline1", linetype="DASHED", disable=True), v()]),
    "extline1_default": ("R2007", [ds(), fmt("set_extline1"), v()]),
    "extline2": ("R2007", [ds(), fmt("set_extline2", linetype="CENTER"), v(), fmt("set_extline2", disable=True), v()]),
    # -- doc.objects.new_entity: SORTENTSTABLE / FIELDLIST (test_131, test_137) --------
    "sort_new": ("R2000", [st("new_object", type="SORTENTSTABLE", **{"as": "t"}), v("t")]),
    "sort_new_attribs": (
        "R2000",
        [st("new_object", type="SORTENTSTABLE", attribs={"block_record_handle": "ABC"}, **{"as": "t"}), v("t")],
    ),
    "sort_append": (
        "R2000",
        [
            st("new_object", type="SORTENTSTABLE", **{"as": "t"}),
            st("sort_append", ref="t", handle="FF", sort="1"),
            st("sort_append", ref="t", handle="AA", sort="2"),
            st("sort_append", ref="t", handle="FF", sort="3"),
            st("sort_len", ref="t"),
            st("sort_iter", ref="t"),
            v("t"),
        ],
    ),
    "sort_clear": (
        "R2000",
        [
            st("new_object", type="SORTENTSTABLE", **{"as": "t"}),
            st("sort_append", ref="t", handle="FF", sort="1"),
            st("sort_clear", ref="t"),
            st("sort_len", ref="t"),
        ],
    ),
    "sort_set_handles": (
        "R2000",
        [
            st("new_object", type="SORTENTSTABLE", **{"as": "t"}),
            st("sort_append", ref="t", handle="1", sort="1"),
            st("sort_set_handles", ref="t", pairs=[["A", "B"], ["C", "D"], ["A", "E"]]),
            st("sort_iter", ref="t"),
            st("sort_set_handles", ref="t", pairs=[]),
            st("sort_len", ref="t"),
        ],
    ),
    "sort_remove_handle": (
        "R2000",
        [
            st("new_object", type="SORTENTSTABLE", **{"as": "t"}),
            st("sort_set_handles", ref="t", pairs=[["A", "B"], ["C", "D"]]),
            st("sort_remove_handle", ref="t", handle="A"),
            st("sort_remove_handle", ref="t", handle="ZZ"),
            st("sort_iter", ref="t"),
        ],
    ),
    "sort_remove_invalid": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 1], **{"as": "l"}),
            st("new_object", type="SORTENTSTABLE", **{"as": "t"}),
            st("sort_set_handles", ref="t", pairs=[["$l", "7"], ["FFFF0", "8"], ["$t", "9"]]),
            st("sort_remove_invalid", ref="t"),
            st("sort_iter", ref="t"),
        ],
    ),
    "sort_export": (
        "R2000",
        [
            st("new_object", type="SORTENTSTABLE", attribs={"block_record_handle": "1F", "owner": "0"}, **{"as": "t"}),
            st("sort_set_handles", ref="t", pairs=[["A", "B"], ["C", "D"]]),
            st("export_obj", ref="t", version="AC1015"),
            st("export_obj", ref="t", version="AC1024"),
        ],
    ),
    "fieldlist_new": ("R2000", [st("new_object", type="FIELDLIST", **{"as": "f"}), v("f")]),
    "fieldlist_handles": (
        "R2000",
        [
            st("new_object", type="FIELDLIST", attribs={"owner": "0"}, **{"as": "f"}),
            st("set_handles_list", ref="f", handles=["10", "20", "30"]),
            v("f"),
            st("export_obj", ref="f", version="AC1015"),
            st("export_obj", ref="f", version="AC1027"),
        ],
    ),
    "fieldlist_r12": ("R12", [st("new_object", type="FIELDLIST", **{"as": "f"})]),
    # -- BaseLayout.entities_in_redraw_order ----------------------------------------
    "redraw_no_table": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("add_line", layout="msp", a=[0, 0], b=[2, 0], **{"as": "b"}),
            st("add_line", layout="msp", a=[0, 0], b=[3, 0], **{"as": "c"}),
            st("entities_in_redraw_order", layout="msp"),
            st("entities_in_redraw_order", layout="msp", reverse=True),
            st("get_redraw_order", layout="msp"),
        ],
    ),
    "redraw_custom": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("add_line", layout="msp", a=[0, 0], b=[2, 0], **{"as": "b"}),
            st("add_line", layout="msp", a=[0, 0], b=[3, 0], **{"as": "c"}),
            st("set_redraw_order", layout="msp", pairs=[["$a", "$c"], ["$c", "$a"]]),
            st("get_redraw_order", layout="msp"),
            st("entities_in_redraw_order", layout="msp"),
            st("entities_in_redraw_order", layout="msp", reverse=True),
        ],
    ),
    "redraw_zero_is_last": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("add_line", layout="msp", a=[0, 0], b=[2, 0], **{"as": "b"}),
            st("set_redraw_order", layout="msp", pairs=[["$a", "0"]]),
            st("entities_in_redraw_order", layout="msp"),
            st("entities_in_redraw_order", layout="msp", reverse=True),
        ],
    ),
    "redraw_equal_sort_handles": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("add_line", layout="msp", a=[0, 0], b=[2, 0], **{"as": "b"}),
            st("add_line", layout="msp", a=[0, 0], b=[3, 0], **{"as": "c"}),
            st("set_redraw_order", layout="msp", pairs=[["$a", "5"], ["$b", "5"], ["$c", "5"]]),
            st("entities_in_redraw_order", layout="msp"),
            st("entities_in_redraw_order", layout="msp", reverse=True),
        ],
    ),
    "redraw_invalid_sort_handle": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("set_redraw_order", layout="msp", pairs=[["$a", "XYZ"]]),
            st("entities_in_redraw_order", layout="msp"),
        ],
    ),
    "redraw_psp": (
        "R2000",
        [
            st("add_line", layout="psp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("add_line", layout="psp", a=[0, 0], b=[2, 0], **{"as": "b"}),
            st("set_redraw_order", layout="psp", pairs=[["$a", "$b"], ["$b", "$a"]]),
            st("entities_in_redraw_order", layout="psp"),
            st("entities_in_redraw_order", layout="msp"),
        ],
    ),
    "redraw_table_object": (
        "R2000",
        [
            st("add_line", layout="msp", a=[0, 0], b=[1, 0], **{"as": "a"}),
            st("set_redraw_order", layout="msp", pairs=[["$a", "5"]]),
            st("redraw_order_table", layout="msp", **{"as": "t"}),
            st("sort_append", ref="t", handle="$a", sort="1"),
            st("entities_in_redraw_order", layout="msp"),
            v("t"),
        ],
    ),
}


# -- oracle ------------------------------------------------------------------------


def layout_of(doc, name):
    if name == "msp":
        return doc.modelspace()
    if name == "psp":
        return doc.layout()
    return doc.blocks.get(name)


def obj_view(e) -> dict:
    out = view(e)
    if isinstance(e, Dictionary):
        out["dict"] = [[k, h if isinstance(h, str) else h.dxf.handle] for k, h in e._data.items()]
    if e.dxftype() == "SORTENTSTABLE":
        out["table"] = [list(p) for p in e.table.items()]
    if e.dxftype() == "FIELDLIST":
        out["handles"] = list(e.handles)
    return out


def export_text(entity, version) -> str:
    stream = io.StringIO()
    entity.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def oracle_case(case):
    doc = ezdxf.new(case["version"])
    names = {}
    out = []

    def ent(name):
        return names[name]

    def resolve(text):
        if text.startswith("$"):
            return ent(text[1:]).dxf.handle
        return text

    def pairs(s):
        return [(resolve(a), resolve(b)) for a, b in s["pairs"]]

    for s in case["steps"]:
        op = s["op"]
        try:
            value = None
            if op == "new_block":
                doc.blocks.new(s["name"])
            elif op == "style_new":
                doc.styles.new(s["name"])
            elif op == "dimstyle_new":
                names[s["as"]] = doc.dimstyles.new(s["name"], dxfattribs=s.get("attribs") or {})
            elif op == "set_arrows":
                kw = {k: s[k] for k in ("blk", "blk1", "blk2", "ldrblk") if k in s}
                ent(s["ref"]).set_arrows(**kw)
            elif op == "set_handles":
                ent(s["ref"]).set_handles()
            elif op == "post_load":
                for e in doc.dimstyles:
                    e.post_load_hook(doc)
            elif op in (
                "set_tick",
                "set_text_align",
                "set_text_format",
                "set_dimline_format",
                "set_extline_format",
                "set_extline1",
                "set_extline2",
            ):
                getattr(ent(s["ref"]), op)(**s["args"])
            elif op == "set_attr":
                ent(s["ref"]).dxf.set(s["key"], s["value"])
            elif op == "get_attr":
                value = ent(s["ref"]).dxf.get(s["key"], None)
            elif op == "export_dimstyles":
                stream = io.StringIO()
                doc.dimstyles.export_dxf(TagWriter(stream, dxfversion=s["version"]))
                value = stream.getvalue()
            elif op == "new_object":
                names[s["as"]] = doc.objects.new_entity(s["type"], dxfattribs=s.get("attribs") or {})
            elif op == "sort_append":
                ent(s["ref"]).append(resolve(s["handle"]), resolve(s["sort"]))
            elif op == "sort_clear":
                ent(s["ref"]).clear()
            elif op == "sort_set_handles":
                ent(s["ref"]).set_handles(pairs(s))
            elif op == "sort_remove_handle":
                ent(s["ref"]).remove_handle(resolve(s["handle"]))
            elif op == "sort_remove_invalid":
                ent(s["ref"]).remove_invalid_handles()
            elif op == "sort_len":
                value = len(ent(s["ref"]))
            elif op == "sort_iter":
                value = [list(p) for p in ent(s["ref"])]
            elif op == "set_handles_list":
                ent(s["ref"]).handles = [resolve(h) for h in s["handles"]]
            elif op == "export_obj":
                value = export_text(ent(s["ref"]), s["version"])
            elif op == "add_line":
                e = layout_of(doc, s["layout"]).add_line(s["a"], s["b"])
                names[s["as"]] = e
                value = e.dxf.handle
            elif op == "set_redraw_order":
                layout_of(doc, s["layout"]).set_redraw_order(pairs(s))
            elif op == "get_redraw_order":
                value = [list(p) for p in layout_of(doc, s["layout"]).get_redraw_order()]
            elif op == "redraw_order_table":
                names[s["as"]] = layout_of(doc, s["layout"]).get_extension_dict()["ACAD_SORTENTS"]
            elif op == "entities_in_redraw_order":
                layout = layout_of(doc, s["layout"])
                value = [e.dxf.handle for e in layout.entities_in_redraw_order(s.get("reverse", False))]
            elif op == "view":
                e = ent(s["ref"])
                value = obj_view(e) if e.dxftype() in ("SORTENTSTABLE", "FIELDLIST") else entity_view_or_view(e)
            elif op == "block_names":
                value = sorted(b.dxf.name for b in doc.block_records)
            else:
                raise AssertionError(op)
            out.append({"ok": value})
        except Exception as e:
            out.append({"error": type(e).__name__})
    return {"ok": out}


def entity_view_or_view(e):
    return view(e)


def make_cases():
    return [{"id": k, "version": version, "steps": steps} for k, (version, steps) in CASES.items()]


def test_124_131_137_entity_doc(tmp_path):
    assert_parity(make_cases(), oracle_case, tmp_path, pkg="dxf-doc", bin="entity_doc_runner")
